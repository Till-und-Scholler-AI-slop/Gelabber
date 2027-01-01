//! The app frame: the session bootstrap (GET /api/auth/session), route
//! guards like web/src/routes.tsx (`requireAnonymous`, `requireUser`),
//! navigation with a back stack, the page background, toasts, and dispatch
//! to the screens.

mod accounts;
mod navigation;
mod session;

pub use accounts::{AccountChange, change_account, origin};

pub use navigation::{Location, Nav, Then, is_invite_redirect, safe_redirect, with_query};
use session::mail_check;
pub use session::{Session, SessionStatus, account_locale, account_time_format};
pub(crate) use session::{retry_wait, unanswered};

use std::time::{Duration, Instant};

use egui::Ui;
use gelabber_client::store::conversation_call;
use gelabber_client::{ApiError, Client};
use serde_json::Value;

use crate::images::Images;
use crate::route::Route;
use crate::screens::shell::overlays::shortcut_sheet;
use crate::screens::{self, ScreenState};
use crate::task::{Pending, poll};
use crate::theme::{self, Theme};
use crate::toasts::Toasts;

/// A call or the microphone test holds the devices: no dialog opens over
/// it.
fn call_busy(call: &gelabber_call::Call) -> bool {
    use gelabber_call::{CallStatus, MicTestPhase};
    let in_call = call.with_state(|s| {
        s.channel.is_some()
            || matches!(
                s.status,
                CallStatus::Connecting | CallStatus::Connected | CallStatus::Reconnecting
            )
    });
    in_call
        || matches!(
            call.mic_test().phase,
            MicTestPhase::Pending | MicTestPhase::Active
        )
}

/// What a screen gets each frame.
pub struct AppCtx<'a> {
    pub client: &'a Client,
    /// The voice call (desktop/call).
    pub call: &'a gelabber_call::Call,
    pub images: &'a Images,
    pub nav: &'a mut Nav,
    pub session: &'a mut Session,
    /// GET /api/auth/mail: whether the server sends account mail; `None`
    /// until known.
    pub account_mail: Option<bool>,
    pub toasts: &'a mut Toasts,
    /// `/public-pages.json`: the legal pages under the sign-in card; `None`
    /// until known, which shows none.
    pub public_pages: Option<gelabber_client::PublicPages>,
}

pub struct GelabberApp {
    client: Client,
    call: gelabber_call::Call,
    images: Images,
    nav: Nav,
    session: Session,
    screen: ScreenState,
    mail_check: Option<Pending<Result<Value, ApiError>>>,
    /// A failed mail check is asked again then, on the session's backoff.
    mail_retry: Option<(usize, f64)>,
    account_mail: Option<bool>,
    toasts: Toasts,
    /// The client's workspace (lists, gateway) was started for this
    /// sign-in, at this epoch of the client's state: a client signed out
    /// since then has let the account go, however briefly it was signed in.
    workspace: Option<u64>,
    /// The server ended the session: the way to the login page says why.
    ended: Option<gelabber_client::SessionEnd>,
    /// The video tiles' pipeline is installed in the renderer.
    video_ready: bool,
    /// The theme's page colour, for the window's clear colour.
    background: std::cell::Cell<egui::Color32>,
    /// The signed-in account and the language it was last seen with.
    account_locale: Option<(String, String)>,
    /// This run asked for the notice after an update ([`Self::show_whats_new`]).
    whats_new_asked: bool,
    username_prompt: screens::shell::username_prompt::State,
    /// A switch to this waiting account (GEL-281) until its session is
    /// known: none means the server no longer knows it.
    switching: Option<uuid::Uuid>,
    /// The account in use as last written to the instance's accounts.
    recorded: Option<crate::platform::accounts::Account>,
    /// For [`Self::busy`]: the sign-in pages' artwork decodes per context.
    ctx: egui::Context,
}

impl GelabberApp {
    pub fn new(cc: &eframe::CreationContext<'_>, client: Client, route: Option<String>) -> Self {
        Self::with_context(&cc.egui_ctx, client, route)
    }

    /// Like [`Self::new`], for a context that already runs (the setup
    /// screen hands over to the app once a server is chosen).
    pub fn with_context(ctx: &egui::Context, client: Client, route: Option<String>) -> Self {
        crate::fonts::install(ctx);
        theme::ensure(ctx);
        // A new server's account: its own theme document.
        screens::settings::forget_account(ctx);
        // The old call's video windows would keep it and its client alive.
        screens::voice::window::forget(ctx);
        let repaint_ctx = ctx.clone();
        client.set_repaint(std::sync::Arc::new(move || {
            repaint_ctx.request_repaint();
            // A video's own window keeps up while the main one is hidden.
            screens::voice::window::wake(&repaint_ctx);
        }));
        // Files fetched to open or play are this run's only (GEL-271).
        if let Some(folder) = crate::platform::paths::media_dir() {
            client.media().set_folder(folder);
            client.media().clear();
        }
        let call = gelabber_call::Call::new(client.clone());
        let picture_ctx = ctx.clone();
        call.set_picture_repaint(std::sync::Arc::new(move || {
            // `request_repaint` draws twice, for a layout that settles in
            // two passes; the next picture in the same place needs one.
            picture_ctx.request_repaint_after(Duration::from_nanos(1));
            screens::voice::window::wake(&picture_ctx);
        }));
        let images = Images::new(client.clone());
        let mut session = Session::new();
        session.check(&client);
        let mail_check = Some(mail_check(&client));
        // The legal links under the sign-in card.
        client.load_public_pages();
        Self {
            nav: Nav::new(route.as_deref().unwrap_or("/")),
            call,
            client,
            images,
            session,
            screen: ScreenState::None,
            mail_check,
            mail_retry: None,
            account_mail: None,
            toasts: Toasts::default(),
            workspace: None,
            ended: None,
            video_ready: false,
            background: std::cell::Cell::new(Theme::dark().c.bg),
            account_locale: None,
            whats_new_asked: false,
            username_prompt: Default::default(),
            switching: None,
            recorded: None,
            ctx: ctx.clone(),
        }
    }

    /// True while data or images are still loading.
    pub fn busy(&self) -> bool {
        self.client.busy()
            || self.images.busy()
            || self.call.busy()
            || crate::images::bundled_loading(&self.ctx)
    }

    pub fn nav(&self) -> &Nav {
        &self.nav
    }

    pub(crate) fn nav_mut(&mut self) -> &mut Nav {
        &mut self.nav
    }

    /// For the desktop platform (notifications, sign-in, tray).
    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn call(&self) -> &gelabber_call::Call {
        &self.call
    }

    /// Tests: the toasts shown now, oldest first.
    #[cfg(test)]
    pub(crate) fn toast_texts(&self) -> Vec<&str> {
        self.toasts.texts()
    }

    /// Joins the call a crash or an update restart ended and says so, with
    /// "Verlassen" (GEL-290).
    pub fn resume_call(&mut self, intent: &gelabber_call::logic::CallIntent) {
        self.call.resume(intent);
        let name = &intent.channel_name;
        self.toasts
            .call_resumed(if conversation_call(intent.server_id, intent.channel_id) {
                gelabber_i18n::voice::call_resumed_conversation(name)
            } else {
                gelabber_i18n::voice::call_resumed(name)
            });
    }

    /// Every pass, also while no page is drawn: pictures unseen for long go,
    /// sooner while the window is `away` (minimised or in the tray). Asks for
    /// no pass of its own. Without a connection all stay, as none could be
    /// loaded again.
    pub fn drop_unseen_pictures(
        &self,
        ctx: &egui::Context,
        away: bool,
        now: Instant,
        renderer: Option<&eframe::egui_wgpu::RenderState>,
    ) {
        if self.client.with_state(|s| s.gateway) != gelabber_client::GatewayStatus::Open {
            return;
        }
        let textures = self.images.drop_unseen(ctx, away, now);
        // egui frees textures with the next frame, and a window that is not
        // visible draws none.
        let drawn = ctx.input(|i| i.viewport().visible()) != Some(false);
        if let Some(renderer) = renderer.filter(|_| !drawn && !textures.is_empty()) {
            let mut renderer = renderer.renderer.write();
            for id in &textures {
                renderer.free_texture(id);
            }
        }
    }

    pub fn navigate(&mut self, href: &str) {
        self.nav.navigate(href);
    }

    pub fn back(&mut self) -> bool {
        self.nav.back()
    }

    /// The route guards of routes.tsx, once the session is known.
    fn guard(&mut self) {
        let location = self.nav.location().clone();
        let signed_in = matches!(self.session.status, SessionStatus::Authenticated(_));
        match &location.route {
            Route::Login | Route::Register | Route::ForgotPassword if signed_in => {
                self.nav
                    .replace(&location.redirect().unwrap_or_else(|| "/".into()));
            }
            // A friend code's link (GEL-285): "Hinzufügen" with the code
            // in its field; signed out, the sign-in comes first.
            Route::Friend(code) if signed_in => {
                screens::shell::add_friend::open_code(&self.ctx, code);
                self.nav.replace(&Route::Friends.path());
            }
            // An invite opens over the page the person was on.
            Route::Invite(code) if signed_in => {
                screens::shell::join::open_code(&self.ctx, self.client.http(), code);
                self.nav.step_aside();
            }
            // A template link is for accounts only (GEL-142).
            route if (is_workspace(route) || matches!(route, Route::Template(_))) && !signed_in => {
                let href = location.href();
                let redirect = if href == "/" { String::new() } else { href };
                let reason = self.ended.take().map_or("", |end| end.as_str());
                self.nav.replace(&with_query(
                    "/login",
                    &[("redirect", &redirect), ("reason", reason)],
                ));
            }
            Route::Profile if signed_in => self.nav.replace("/settings/profile"),
            // The operator area's old address (GEL-257) forwards with its
            // `?q=` or `?entry=`, for operators only, as on the web.
            Route::Operator(_)
                if self.session.operator() && location.path.starts_with("/betrieb") =>
            {
                self.nav.replace(&location.moved_to(&location.route.path()));
            }
            _ => {}
        }
    }

    /// Starts the client's workspace once signed in (`bootstrap`, or the
    /// session check first when the client does not know the account yet),
    /// and follows the client when the server ends the session.
    fn sync_workspace(&mut self) {
        let signed_in = matches!(self.session.status, SessionStatus::Authenticated(_));
        let (client_signed_in, epoch, ended, closed, due) = self.client.with_state(|s| {
            (
                matches!(s.session, gelabber_client::Session::Authenticated(_)),
                s.epoch(),
                s.session_ended,
                s.account_closed,
                s.deletion_due,
            )
        });
        // Every sign-out of the client resets its account, which moves the
        // epoch: one that came and went between two frames counts too, and
        // so does a session check that finds no user (GEL-553).
        let lost = self.workspace.is_some_and(|started| started != epoch);
        if signed_in && lost && !client_signed_in {
            self.session.adopt(&Value::Null);
            self.workspace = None;
            self.ended = ended;
            // Deleted or deactivated from Sicherheit (`deleteAndLeave`):
            // the call ends and the sign-in page says why, and until when
            // a deletion can be undone (GEL-291).
            if let Some(closed) = closed {
                self.call.leave();
                let until = due.map(|at| at.to_rfc3339()).unwrap_or_default();
                self.nav.navigate(&with_query(
                    "/login",
                    &[("reason", closed.as_str()), ("until", &until)],
                ));
            }
        } else if signed_in && self.workspace.is_none() {
            self.workspace = Some(epoch);
            self.ended = None;
            if client_signed_in {
                self.client.bootstrap();
            } else {
                self.client.restore_session();
            }
        } else if !signed_in {
            self.workspace = None;
        }
    }

    /// Shows the account's language whenever the signed-in account or its
    /// language changes: signing in, the `lc` frame of another device, a
    /// saved change (`followAccountLocale`). Signing out keeps the last one.
    fn follow_account_locale(&mut self, ctx: &egui::Context) {
        if self.session.user().is_none() {
            self.account_locale = None;
            return;
        }
        let Some(seen) = account_locale(&self.session, &self.client) else {
            return;
        };
        if self.account_locale.as_ref() == Some(&seen) {
            return;
        }
        if let Some(locale) = gelabber_i18n::Locale::parse(&seen.1) {
            screens::settings::prefs::show_locale(ctx, locale);
        }
        self.account_locale = Some(seen);
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.session.poll(now);
        self.follow_accounts(&ctx);
        match poll(&mut self.mail_check) {
            // Unknown, not "no mail" (offline, server restarting): asked
            // again on the session's backoff; "Passwort vergessen?" waits.
            Some(Err(e)) if unanswered(&e) => {
                let failures = self.mail_retry.map_or(0, |(n, _)| n) + 1;
                self.mail_retry = Some((failures, now + retry_wait(failures)));
            }
            Some(result) => {
                self.mail_retry = None;
                self.account_mail = Some(
                    result
                        .ok()
                        .and_then(|v| v.get("enabled").and_then(Value::as_bool))
                        .unwrap_or(false),
                );
            }
            None => {}
        }
        if let Some((_, at)) = self.mail_retry
            && self.mail_check.is_none()
        {
            if now >= at {
                self.mail_check = Some(mail_check(&self.client));
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64((at - now).min(1.0)));
            }
        }
        if let Some(wait) = self.session.retry_in(now) {
            if wait <= 0.0 {
                self.session.check(&self.client);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(wait.min(1.0)));
            }
        }
        // The mouse's back and forward buttons and Alt+←/→, as in the browser.
        let taken = screens::voice::call_bar::taken_side_buttons(&ctx, &self.call);
        // While the settings record a key, a side button is the key.
        let recording = screens::settings::shortcuts::recording_key(&ctx);
        let side = |i: &egui::InputState, b| {
            !recording && !taken.contains(&b) && i.pointer.button_pressed(b)
        };
        let (held, arrows) = shortcut_sheet::keys_of(shortcut_sheet::Row::History);
        let arrow =
            |i: &egui::InputState, n: usize| i.modifiers.contains(held) && i.key_pressed(arrows[n]);
        let (back, forward) = ctx.input(|i| {
            (
                side(i, egui::PointerButton::Extra1) || arrow(i, 0),
                side(i, egui::PointerButton::Extra2) || arrow(i, 1),
            )
        });
        if back {
            self.nav.back();
        } else if forward {
            self.nav.forward();
        }

        // Strg+Plus, Strg+Minus and Strg+0, before any page takes the keys.
        if let Some(said) = screens::settings::text_size::keys(&ctx) {
            self.toasts.text_size(said);
        }
        // The account's theme (or the one stored for the first paint), text
        // size and motion, on every page. A server's accent colour (GEL-232)
        // stays off its settings, like every settings page.
        let server = match self.nav.route() {
            Route::ServerSettings(_) => None,
            route => route.server(),
        };
        screens::settings::apply_preferences(&ctx, &self.client, server);
        let theme = Theme::of(&ctx);
        self.background.set(theme.c.bg);
        let screen = ctx.content_rect();
        crate::gradient::paint_page(ui.painter(), screen);
        let page = crate::widgets::scroll::surface_of(theme.page_fill());
        let ui = &mut crate::widgets::scroll::surface_ui(ui, page);
        // The first Tab stop of every page.
        let skip = skip_link(ui);

        // A server that no longer supports this app: one notice, not a
        // failure per page and action. A call ends with it: its bar is gone.
        if self.client.with_state(|s| s.update_required) {
            if self.call.with_state(|s| s.channel.is_some()) {
                self.call.leave();
            }
            let mut app = AppCtx {
                client: &self.client,
                call: &self.call,
                images: &self.images,
                nav: &mut self.nav,
                session: &mut self.session,
                account_mail: self.account_mail,
                toasts: &mut self.toasts,
                public_pages: self.client.with_state(|s| s.public_pages.clone()),
            };
            screens::auth::update_required::show(ui, &mut app);
            screens::chat::voice_left(&ctx, &self.call, self.nav.route());
            self.show_toasts(ui);
            return;
        }

        if self.session.status == SessionStatus::Unknown {
            let mut app = AppCtx {
                client: &self.client,
                call: &self.call,
                images: &self.images,
                nav: &mut self.nav,
                session: &mut self.session,
                account_mail: self.account_mail,
                toasts: &mut self.toasts,
                public_pages: self.client.with_state(|s| s.public_pages.clone()),
            };
            if app.session.failed() {
                screens::auth::recovery::show(ui, &mut app);
            } else {
                screens::auth::layout::placeholder(ui);
            }
            self.show_toasts(ui);
            return;
        }

        self.sync_workspace();
        self.follow_account_locale(&ctx);
        screens::settings::locale::settle_language(&ctx, &self.client, || {
            account_locale(&self.session, &self.client).map(|(_, l)| l)
        });
        screens::settings::locale::show_time_format(&ctx, &self.client, &self.session);
        let signed_in = matches!(self.session.status, SessionStatus::Authenticated(_));
        screens::voice::sync::sync(&ctx, &self.call, &mut self.toasts, signed_in);
        let in_call = call_busy(&self.call);
        self.show_whats_new(&ctx, signed_in && !in_call);
        self.guard();
        if self.nav.take_changed() {
            self.screen = ScreenState::for_location(self.nav.location());
            crate::widgets::field::remount(&ctx);
        }
        let mut app = AppCtx {
            client: &self.client,
            call: &self.call,
            images: &self.images,
            nav: &mut self.nav,
            session: &mut self.session,
            account_mail: self.account_mail,
            toasts: &mut self.toasts,
            public_pages: self.client.with_state(|s| s.public_pages.clone()),
        };
        if !is_workspace(app.nav.route()) {
            content_anchor(ui, screen.min);
        }
        hand_over_jump(&ctx, app.nav);
        screens::show(ui, &mut app, &mut self.screen);
        if signed_in {
            screens::settings::themes::over_pages(ui, &mut app);
        }
        let ready = signed_in && !in_call && is_workspace(app.nav.route());
        screens::shell::username_prompt::show(ui, &mut app, &mut self.username_prompt, ready);
        hand_over_jump(&ctx, &mut self.nav);
        screens::chat::voice_left(&ctx, &self.call, self.nav.route());
        skip.paint(ui);
        if signed_in {
            let (status, refused) = self.client.with_state(|s| (s.gateway, s.gateway_refused));
            screens::shell::connection::show(ui, status, refused);
            // The operator's word to everyone (GEL-308).
            let notice = self.client.with_state(|s| s.notice.clone());
            screens::shell::operator_notice::show(ui, notice.as_ref());
        } else {
            screens::shell::connection::show(ui, gelabber_client::GatewayStatus::Idle, None);
        }
        logout_failed(ui, &self.client, signed_in);
        // This app and the server too far apart: who has to update.
        screens::shell::version_notice::show(ui, &self.client);
        // A file choice that no desktop chooser took: the path field.
        crate::platform::files::show_in_app(&ctx);
        if signed_in {
            crate::drops::show(ui, &mut self.toasts);
        }
        self.show_toasts(ui);
        crate::widgets::opener::restore(&ctx);
    }

    /// After an update, once per run: "Neu in Gelabber 0.18.0" with
    /// "Ansehen", which opens Über (GEL-286). It waits until `ready`
    /// (signed in, as Über is, and no call or microphone test holds the
    /// app, as for the update notice); until then the version stays unseen.
    fn show_whats_new(&mut self, ctx: &egui::Context, ready: bool) {
        if self.whats_new_asked || !ready {
            return;
        }
        self.whats_new_asked = true;
        if let Some(entry) = screens::settings::prefs::take_whats_new(ctx) {
            self.toasts.notify_action(
                gelabber_i18n::app::whats_new_notice(&entry.version.to_string()),
                gelabber_i18n::app::whats_new_view(),
                "/settings/app#about",
            );
        }
    }

    /// The toasts, with the notices queued on the context since the last
    /// pass: where a save went or why not, a link the system could not
    /// open. A toast's action opens its page ("Ansehen"), leaves the call
    /// ("Verlassen"), turns the camera on without its background effect or undoes a notification change, a mark read
    /// or a closed conversation ("Rückgängig").
    fn show_toasts(&mut self, ui: &mut Ui) {
        self.toasts.take_queued(ui.ctx());
        let client = &self.client;
        self.toasts
            .while_deletable(|id| client.with_state(|s| s.can_undo_delete(id)));
        let acted = self.toasts.show(ui);
        crate::notices::finish(ui.ctx());
        match acted {
            Some(crate::toasts::Acted::Open(href)) => self.nav.navigate(&href),
            Some(crate::toasts::Acted::LeaveCall) => self.call.leave(),
            Some(crate::toasts::Acted::CameraWithoutBackground) => {
                crate::screens::voice::sync::camera_without_background(ui.ctx(), &self.call);
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::Notifications(before))) => {
                screens::shell::overlays::notify::undo(&self.client, &before)
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::Read(positions))) => {
                self.client.restore_read(&positions)
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::ClosedDm { peer })) => {
                self.client.reopen_dm(peer)
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::Declined(request))) => {
                self.client.keep_request(request)
            }
            Some(crate::toasts::Acted::ShowSteps(server)) => {
                screens::shell::first_steps::show_again(ui.ctx(), &self.client, server);
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::Deleted(id))) => {
                self.client.undo_delete(id)
            }
            Some(crate::toasts::Acted::Undo(gelabber_client::Undo::Pinned {
                channel,
                message,
            })) => self.client.set_pin(channel, message, false),
            None => {}
        }
    }
}

/// A message link's message (GEL-310), from where the app arrived or from
/// a link clicked in this pass: the conversation's pane opens it when it
/// shows, also one that already does.
fn hand_over_jump(ctx: &egui::Context, nav: &mut Nav) {
    if let Some((conversation, message)) = nav.take_jump() {
        screens::chat::open_at(ctx, conversation, message);
        ctx.request_repaint();
    }
}

/// "Zum Inhalt springen" (`.shell-skip-link`, AppShell.tsx): off screen
/// until it has focus, then in the top left corner over the page.
struct SkipLink {
    focused: bool,
    rect: egui::Rect,
}

fn skip_link(ui: &mut Ui) -> SkipLink {
    let id = egui::Id::unique("gelabber-skip-link");
    // A jump no page took up (a screen without content) does not linger.
    ui.ctx().data_mut(|d| d.remove_temp::<bool>(skip_target()));
    let focused = ui.memory(|m| m.has_focus(id));
    let label = gelabber_i18n::app::skip_link();
    let style = crate::text::BODY;
    let block = crate::text::Block::single(ui, label, style, egui::Color32::PLACEHOLDER);
    // padding 12px 18px at left 12px, top 12px.
    let rect = egui::Rect::from_min_size(
        ui.ctx().content_rect().min + egui::vec2(12.0, 12.0),
        egui::vec2(18.0 + block.width() + 18.0, 12.0 + block.height() + 12.0),
    );
    // Only clickable while shown; otherwise it takes no pointer.
    let sense = if focused {
        egui::Sense::click()
    } else {
        egui::Sense::focusable_noninteractive()
    };
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, label));
    if response.clicked() {
        // To the content: [`content_anchor`] takes the focus this frame.
        ui.ctx().data_mut(|d| d.insert_temp(skip_target(), true));
    }
    SkipLink { focused, rect }
}

fn skip_target() -> egui::Id {
    egui::Id::unique("gelabber-skip-target")
}

/// `#workspace-content` / `#app-content` (tabIndex -1): the page's start,
/// called right before the page draws. "Zum Inhalt springen" focuses it,
/// so the next Tab reaches the page's first control.
pub fn content_anchor(ui: &Ui, at: egui::Pos2) {
    let jump = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(skip_target()))
        .unwrap_or(false);
    focus_anchor(ui, egui::Id::unique("gelabber-content-anchor"), at, jump);
}

/// An element with `tabIndex={-1}` at `at` that takes the focus when
/// `take` (a skip target, a heading focused on mount). It is a Tab stop
/// only while it holds the focus, so the next Tab reaches what follows it.
pub fn focus_anchor(ui: &Ui, id: egui::Id, at: egui::Pos2, take: bool) -> Option<egui::Response> {
    if !take && !ui.memory(|m| m.has_focus(id)) {
        return None;
    }
    let rect = egui::Rect::from_min_size(at, egui::vec2(1.0, 1.0));
    let anchor = ui.interact(rect, id, egui::Sense::focusable_noninteractive());
    if take {
        ui.memory_mut(|m| m.request_focus(id));
    }
    Some(anchor)
}

impl SkipLink {
    /// Over everything else of the page.
    fn paint(&self, ui: &Ui) {
        if !self.focused {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("gelabber-skip-layer"),
        ));
        theme.accent_fill().paint(
            &painter,
            self.rect,
            theme::corner(theme.radius.sm),
            egui::Stroke::NONE,
        );
        crate::widgets::focus_ring(&painter, self.rect, theme.radius.sm, &theme);
        let block = crate::text::Block::single(
            ui,
            gelabber_i18n::app::skip_link(),
            crate::text::BODY,
            theme.c.accent_ink,
        );
        block.paint(&painter, self.rect.min + egui::vec2(18.0, 12.0));
    }
}

/// `LogoutFailed` (SessionRecoveryNotice.tsx): the server did not confirm
/// the sign-out; a strip above the page offers "Erneut abmelden".
fn logout_failed(ui: &mut Ui, client: &Client, signed_in: bool) {
    use gelabber_client::OpState;
    let state = client.with_state(|s| s.op("logout").cloned());
    // A new sign-in ends the old problem, as applySession does. The page's
    // session follows the client's a frame later, so in the frame of the
    // click it is still signed in: only a sign-in the client has too counts.
    if signed_in {
        let client_signed_in =
            client.with_state(|s| matches!(s.session, gelabber_client::Session::Authenticated(_)));
        if client_signed_in && matches!(state, Some(OpState::Failed(_))) {
            client.clear_op("logout");
        }
        return;
    }
    let pending = matches!(state, Some(OpState::Pending));
    let shown = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("gelabber-logout-failed")))
        .unwrap_or(false);
    let failed = matches!(state, Some(OpState::Failed(_)));
    if !failed && !(pending && shown) {
        ui.ctx()
            .data_mut(|d| d.remove::<bool>(egui::Id::unique("gelabber-logout-failed")));
        return;
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::unique("gelabber-logout-failed"), true));
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let message = gelabber_i18n::auth::session_logout_unconfirmed();
    let screen = ui.ctx().content_rect();
    // margin 12px 16px, padding 12px 16px, the 3px warning bar on the left.
    let outer = egui::Rect::from_min_max(
        egui::pos2(screen.left() + 16.0, screen.top() + 12.0),
        egui::pos2(screen.right() - 16.0, screen.top() + 12.0 + 56.0),
    );
    egui::Area::new(egui::Id::unique("gelabber-logout-failed-strip"))
        .order(egui::Order::Foreground)
        .fixed_pos(outer.min)
        .show(ui.ctx(), |ui| {
            let painter = ui.painter();
            painter.rect(
                outer,
                theme::corner(theme.radius.sm),
                c.elevated,
                egui::Stroke::new(1.0, c.border),
                egui::StrokeKind::Inside,
            );
            painter
                .with_clip_rect(egui::Rect::from_min_max(
                    outer.min,
                    egui::pos2(outer.left() + 3.0, outer.bottom()),
                ))
                .rect_filled(outer, theme::corner(theme.radius.sm), c.warning);
            let block = crate::text::Block::single(ui, message, crate::text::UI, c.text);
            let at = egui::pos2(outer.left() + 19.0, outer.center().y - block.height() / 2.0);
            block.paint(painter, at);
            let alert = ui.interact(
                egui::Rect::from_min_size(at, block.size()),
                egui::Id::unique("gelabber-logout-failed-text"),
                egui::Sense::hover(),
            );
            crate::widgets::announce(&alert, egui::Role::Alert, message);
            let button = egui::Rect::from_min_size(
                egui::pos2(outer.right() - 16.0 - 140.0, outer.center().y - 16.0),
                egui::vec2(140.0, 32.0),
            );
            let retry = ui.put(
                button,
                crate::widgets::Button::new(gelabber_i18n::app::recovery_sign_out_again())
                    .small()
                    .pending(pending.then_some(gelabber_i18n::app::recovery_signing_out())),
            );
            if retry.clicked() && !pending {
                client.logout();
            }
        });
}

/// Routes inside the signed-in workspace (`workspaceLayout`).
pub fn is_workspace(route: &Route) -> bool {
    matches!(
        route,
        Route::Home
            | Route::Server(_)
            | Route::Channel(_, _)
            | Route::ServerSettings(_)
            | Route::Whiteboard(_)
            | Route::Settings(_)
            | Route::Dms
            | Route::Friends
            | Route::Friend(_)
            | Route::OperatorMessages
            | Route::Dm(_)
            | Route::Profile
            | Route::Discover(_)
            | Route::OwnRequests
            | Route::Operator(_)
    )
}

impl eframe::App for GelabberApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        // Video tiles draw through the renderer's wgpu device.
        if !self.video_ready
            && let Some(render_state) = frame.wgpu_render_state()
        {
            screens::voice::video::install(render_state);
            self.video_ready = true;
        }
        if let Some(render_state) = frame.wgpu_render_state() {
            screens::voice::video::sweep_gpu(render_state);
        }
        self.frame(ui);
        // After every kind of frame, also one with a notice in place of the
        // pages: what no page holds must not hold the window.
        self.nav.settle_unsaved();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(self.background.get()).to_array()
    }
}

#[cfg(test)]
pub(crate) mod testkit;

#[cfg(test)]
mod tests;
