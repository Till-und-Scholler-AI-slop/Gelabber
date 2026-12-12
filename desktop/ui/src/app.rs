//! The app frame: the session bootstrap (GET /api/auth/session), route
//! guards like web/src/routes.tsx (`requireAnonymous`, `requireUser`),
//! navigation with a back stack, the page background, toasts, and dispatch
//! to the screens.

use std::time::Duration;

use egui::Ui;
use gelabber_client::{ApiError, Client};
use serde_json::Value;
use uuid::Uuid;

use crate::images::Images;
use crate::route::Route;
use crate::screens::{self, ScreenState};
use crate::task::{Pending, poll};
use crate::theme::{self, Theme};
use crate::toasts::Toasts;

/// Where the app is: a route plus the query and fragment of its href.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub route: Route,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub fragment: String,
}

impl Location {
    pub fn parse(href: &str) -> Self {
        let (rest, fragment) = href.split_once('#').unwrap_or((href, ""));
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let path = if path.is_empty() { "/" } else { path };
        let query = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (decode(k), decode(v))
            })
            .collect();
        Self {
            // With its query: `/discover` keeps its search in the route.
            route: Route::parse(rest),
            path: path.to_owned(),
            query,
            fragment: fragment.to_owned(),
        }
    }

    /// Path and query, as the web's `location.href` relative to the origin.
    pub fn href(&self) -> String {
        let mut href = self.path.clone();
        if !self.query.is_empty() {
            href.push('?');
            let parts: Vec<String> = self
                .query
                .iter()
                .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
                .collect();
            href.push_str(&parts.join("&"));
        }
        href
    }

    /// This location's query and fragment on `path`: where an old address
    /// forwards to, keeping what the link carries.
    pub fn moved_to(&self, path: &str) -> String {
        let mut href = Self {
            path: path.to_owned(),
            ..self.clone()
        }
        .href();
        if !self.fragment.is_empty() {
            href.push('#');
            href.push_str(&self.fragment);
        }
        href
    }

    pub fn query(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `?redirect=`, only when it stays inside the app (`safeRedirect`).
    pub fn redirect(&self) -> Option<String> {
        self.query("redirect").and_then(safe_redirect)
    }
}

/// `safeRedirect`: same-app paths only.
pub fn safe_redirect(value: &str) -> Option<String> {
    (value.starts_with('/') && !value.starts_with("//") && !value.starts_with("/\\"))
        .then(|| value.to_owned())
}

/// `isInviteRedirect`.
pub fn is_invite_redirect(target: Option<&str>) -> bool {
    target.is_some_and(|t| {
        t.strip_prefix("/invite/")
            .and_then(|code| code.chars().next())
            .is_some_and(|c| !matches!(c, '/' | '?' | '#'))
    })
}

/// `path?key=value` with the value encoded.
pub fn with_query(path: &str, query: &[(&str, &str)]) -> String {
    let parts: Vec<String> = query
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    if parts.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", parts.join("&"))
    }
}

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

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            // Hex digits from the bytes: slicing the &str could split a
            // multi-byte character and panic on hrefs like `%aé`.
            b'%' if i + 2 < bytes.len() => {
                match (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi << 4 | lo);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_digit(b: u8) -> Option<u8> {
    char::from(b).to_digit(16).map(|d| d as u8)
}

/// The navigation state: the current location and a back stack.
#[derive(Debug)]
pub struct Nav {
    current: Location,
    back: Vec<Location>,
    /// Entries left by going back, for Alt+→ and the mouse's forward button.
    forward: Vec<Location>,
    /// How many entries of `back` are from before a sign-in page that was
    /// replaced in place: maybe another account's.
    before_sign_in: usize,
    changed: bool,
    /// The message a link asked for (`?m=`, GEL-310) and its conversation,
    /// until the frame hands it to the chat.
    jump: Option<(Uuid, Uuid)>,
}

impl Nav {
    pub fn new(href: &str) -> Self {
        let mut nav = Self {
            current: Location::parse("/"),
            back: Vec::new(),
            forward: Vec::new(),
            before_sign_in: 0,
            changed: true,
            jump: None,
        };
        nav.current = nav.arrive(href);
        nav
    }

    /// `href`'s location. A message link's `?m=` is taken off and kept as
    /// the request to open that message (`requestMessageJump`), so the
    /// address, the way back and the "last place" stay the conversation's.
    fn arrive(&mut self, href: &str) -> Location {
        let mut next = Location::parse(href);
        if let Some(message) = crate::route::message_in(href)
            && let Some(conversation) = next.route.conversation()
        {
            next.query.retain(|(key, _)| key != "m");
            self.jump = Some((conversation, message));
        }
        next
    }

    /// The message a link asked for since the last call, with its
    /// conversation.
    pub fn take_jump(&mut self) -> Option<(Uuid, Uuid)> {
        self.jump.take()
    }

    pub fn location(&self) -> &Location {
        &self.current
    }

    pub fn route(&self) -> &Route {
        &self.current.route
    }

    /// Goes to `href` (`/s/…`, `/login?redirect=…`), keeping a way back.
    pub fn navigate(&mut self, href: &str) {
        let next = self.arrive(href);
        if next != self.current {
            self.back.push(std::mem::replace(&mut self.current, next));
            self.forward.clear();
            self.changed = true;
        }
    }

    pub fn navigate_route(&mut self, route: &Route) {
        self.navigate(&route.path());
    }

    /// Goes to `href` in place of the current entry (`replace: true`).
    pub fn replace(&mut self, href: &str) {
        let next = self.arrive(href);
        if next != self.current {
            if !is_workspace(&self.current.route) {
                self.before_sign_in = self.back.len();
            }
            self.current = next;
            self.changed = true;
        }
    }

    /// Back one entry; false when there is none.
    pub fn back(&mut self) -> bool {
        match self.back.pop() {
            Some(previous) => {
                self.before_sign_in = self.before_sign_in.min(self.back.len());
                self.forward
                    .push(std::mem::replace(&mut self.current, previous));
                self.changed = true;
                true
            }
            None => false,
        }
    }

    /// Forward one entry after [`Self::back`]; false when there is none.
    pub fn forward(&mut self) -> bool {
        match self.forward.pop() {
            Some(next) => {
                self.back.push(std::mem::replace(&mut self.current, next));
                self.changed = true;
                true
            }
            None => false,
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Where settings were opened from: the newest way back that is not a
    /// settings page, if it is a place of the workspace and no older than
    /// the sign-in.
    pub fn settings_origin(&self) -> Option<String> {
        self.back[self.before_sign_in..]
            .iter()
            .rev()
            .find(|l| !matches!(l.route, Route::Settings(_) | Route::ServerSettings(_)))
            .filter(|l| {
                matches!(
                    l.route,
                    Route::Server(_)
                        | Route::Channel(_, _)
                        | Route::Dms
                        | Route::Friends
                        | Route::DmRequests
                        | Route::Dm(_)
                        | Route::Discover(_)
                        | Route::Operator(_)
                )
            })
            .map(Location::href)
    }

    /// True once after every change; screens reset their state on it.
    fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// `useSession` status.
#[derive(Clone, Debug, PartialEq)]
pub enum SessionStatus {
    /// Not asked yet, or the check failed (see [`Session::failed`]).
    Unknown,
    Anonymous,
    /// The signed-in user (`User` of GET /api/auth/session).
    Authenticated(Value),
}

/// GET /api/auth/mail: whether the server sends account mail.
fn mail_check(client: &Client) -> Pending<Result<Value, ApiError>> {
    let http = client.http().clone();
    Pending::spawn(client, async move { http.get::<Value>("/auth/mail").await })
}

/// `SESSION_RETRY_MS` (session.ts).
const RETRY: [f64; 4] = [2.0, 5.0, 15.0, 30.0];

pub struct Session {
    pub status: SessionStatus,
    check: Option<Pending<Result<Value, ApiError>>>,
    failures: usize,
    retry_at: Option<f64>,
    /// `SessionResponse.operator`: the account may open "Betrieb".
    operator: bool,
}

impl Session {
    pub(crate) fn new() -> Self {
        Self {
            status: SessionStatus::Unknown,
            check: None,
            failures: 0,
            retry_at: None,
            operator: false,
        }
    }

    /// Signed in as an instance operator (the session store's `operator`).
    pub fn operator(&self) -> bool {
        self.operator && self.user().is_some()
    }

    pub fn user(&self) -> Option<&Value> {
        match &self.status {
            SessionStatus::Authenticated(user) => Some(user),
            _ => None,
        }
    }

    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// The last check failed (network, 5xx): the recovery notice shows.
    pub fn failed(&self) -> bool {
        self.failures > 0 && self.status == SessionStatus::Unknown
    }

    /// Seconds until the next automatic check, when one is planned.
    pub fn retry_in(&self, now: f64) -> Option<f64> {
        self.retry_at.map(|at| (at - now).max(0.0))
    }

    /// Starts GET /api/auth/session unless one is running.
    pub fn check(&mut self, client: &Client) {
        if self.check.is_some() {
            return;
        }
        self.retry_at = None;
        let http = client.http().clone();
        self.check = Some(Pending::spawn(client, async move { http.session().await }));
    }

    /// Adopts a `SessionResponse` (login, register, reset, verify).
    pub fn adopt(&mut self, response: &Value) {
        self.failures = 0;
        let id = |user: Option<&Value>| user.and_then(|u| u.get("id")).cloned();
        let same = id(self.user()).is_some() && id(self.user()) == id(response.get("user"));
        self.operator = match response.get("operator").and_then(Value::as_bool) {
            Some(operator) => operator,
            // A changed profile (`{"user": …}` alone) keeps the account's flag.
            None => same && self.operator,
        };
        self.status = match response.get("user") {
            Some(user) if !user.is_null() => SessionStatus::Authenticated(user.clone()),
            _ => SessionStatus::Anonymous,
        };
    }

    fn poll(&mut self, now: f64) {
        match poll(&mut self.check) {
            Some(Ok(response)) => self.adopt(&response),
            Some(Err(_)) => {
                self.failures += 1;
                let wait = RETRY[self.failures.clamp(1, 4) - 1];
                self.retry_at = Some(now + wait);
            }
            None => {}
        }
    }
}

/// The signed-in account's id and language as the server last confirmed
/// it; `None` signed out. The client's
/// user follows the `lc` frames and saves; the session's answer is there
/// before the client knows the account.
pub fn account_locale(session: &Session, client: &Client) -> Option<(String, String)> {
    let user = session.user()?;
    let id = user.get("id").and_then(Value::as_str)?.to_owned();
    let locale = client
        .with_state(|s| {
            s.me()
                .filter(|me| me.id.to_string() == id)
                .map(|me| me.locale.clone())
        })
        .or_else(|| {
            user.get("locale")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })?;
    Some((id, locale))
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
        let images = Images::new(client.clone());
        let mut session = Session::new();
        session.check(&client);
        let mail_check = Some(mail_check(&client));
        // The legal links under the sign-in card.
        client.load_public_pages();
        Self {
            nav: Nav::new(route.as_deref().unwrap_or("/")),
            call: gelabber_call::Call::new(client.clone()),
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
        self.toasts.call_resumed(&intent.channel_name);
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
            Route::Invite(_) if !signed_in => {
                self.nav
                    .replace(&with_query("/register", &[("redirect", &location.href())]));
            }
            route if is_workspace(route) && !signed_in => {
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
        let (client_signed_in, epoch, ended, deleted) = self.client.with_state(|s| {
            (
                matches!(s.session, gelabber_client::Session::Authenticated(_)),
                s.epoch(),
                s.session_ended,
                s.account_deleted,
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
            // Deleted from Sicherheit (`deleteAndLeave`): the call ends and
            // the sign-in page says why.
            if deleted {
                self.call.leave();
                self.nav.navigate("/login?reason=deleted");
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
        crate::style::scroll_activity(&ctx);
        self.session.poll(now);
        match poll(&mut self.mail_check) {
            // Unknown, not "no mail" (offline, server restarting): asked
            // again on the session's backoff; "Passwort vergessen?" waits.
            Some(Err(e)) if e.status().is_none_or(|s| s >= 500 || s == 429) => {
                let failures = self.mail_retry.map_or(0, |(n, _)| n) + 1;
                self.mail_retry = Some((failures, now + RETRY[failures.min(4) - 1]));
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
        let ptt = screens::voice::call_bar::ptt_side_button(&ctx, &self.call);
        // While the settings record a key, a side button is the key.
        let recording = screens::settings::media::recording_key(&ctx);
        let side =
            |i: &egui::InputState, b| !recording && ptt != Some(b) && i.pointer.button_pressed(b);
        let (back, forward) = ctx.input(|i| {
            (
                side(i, egui::PointerButton::Extra1)
                    || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)),
                side(i, egui::PointerButton::Extra2)
                    || (i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)),
            )
        });
        if back {
            self.nav.back();
        } else if forward {
            self.nav.forward();
        }

        // The account's theme (or the one stored for the first paint), text
        // size and motion, on every page.
        screens::settings::apply_preferences(&ctx, &self.client);
        let theme = Theme::of(&ctx);
        self.background.set(theme.c.bg);
        let screen = ctx.content_rect();
        ui.painter().rect_filled(screen, 0.0, theme.c.bg);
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
        screens::settings::appearance::settle_language(&ctx, &self.client, || {
            account_locale(&self.session, &self.client).map(|(_, l)| l)
        });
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
        hand_over_jump(&ctx, &mut self.nav);
        skip.paint(ui);
        if signed_in {
            let (status, refused) = self
                .client
                .with_state(|s| (s.gateway, s.gateway_refused.clone()));
            screens::shell::connection::show(ui, status, refused.as_deref());
            // The operator's word to everyone (GEL-308).
            let notice = self.client.with_state(|s| s.notice.clone());
            screens::shell::operator_notice::show(&ctx, notice.as_ref());
        } else {
            screens::shell::connection::show(ui, gelabber_client::GatewayStatus::Idle, None);
        }
        logout_failed(ui, &self.client, signed_in);
        // This app and the server too far apart: who has to update.
        screens::shell::version_notice::show(&ctx, &self.client);
        // A file choice that no desktop chooser took: the path field.
        crate::platform::files::show_in_app(&ctx);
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
                "/settings/about",
            );
        }
    }

    /// The toasts, with the notices queued on the context since the last
    /// pass: where a save went or why not, a link the system could not
    /// open. A toast's action opens its page ("Ansehen") or leaves the
    /// call ("Verlassen").
    fn show_toasts(&mut self, ui: &mut Ui) {
        self.toasts.take_queued(ui.ctx());
        match self.toasts.show(ui, !is_workspace(self.nav.route())) {
            Some(crate::toasts::Acted::Open(href)) => self.nav.navigate(&href),
            Some(crate::toasts::Acted::LeaveCall) => self.call.leave(),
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
    let style = crate::text::TextStyle::new(16.0, 400.0, 1.5);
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
pub fn focus_anchor(ui: &Ui, id: egui::Id, at: egui::Pos2, take: bool) {
    if !take && !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let rect = egui::Rect::from_min_size(at, egui::vec2(1.0, 1.0));
    ui.interact(rect, id, egui::Sense::focusable_noninteractive());
    if take {
        ui.memory_mut(|m| m.request_focus(id));
    }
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
        painter.rect_filled(self.rect, theme::corner(theme.radius.md), theme.c.accent);
        crate::widgets::focus_ring(&painter, self.rect, theme.radius.md, &theme);
        let block = crate::text::Block::single(
            ui,
            gelabber_i18n::app::skip_link(),
            crate::text::TextStyle::new(16.0, 400.0, 1.5),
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
                theme::corner(theme.radius.md),
                c.elevated,
                egui::Stroke::new(1.0, c.border),
                egui::StrokeKind::Inside,
            );
            painter
                .with_clip_rect(egui::Rect::from_min_max(
                    outer.min,
                    egui::pos2(outer.left() + 3.0, outer.bottom()),
                ))
                .rect_filled(outer, theme::corner(theme.radius.md), c.warning);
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
            | Route::Settings(_)
            | Route::Dms
            | Route::Friends
            | Route::DmRequests
            | Route::Dm(_)
            | Route::Profile
            | Route::Discover(_)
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
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(self.background.get()).to_array()
    }
}

#[cfg(test)]
pub(crate) mod testkit;

#[cfg(test)]
mod tests {
    use super::*;

    /// The app on a server that does not answer.
    fn app_on(ctx: &egui::Context) -> GelabberApp {
        let client = Client::new("http://127.0.0.1:9").expect("client");
        GelabberApp::with_context(ctx, client, None)
    }

    fn seen(ctx: &egui::Context) -> Option<String> {
        screens::settings::prefs::get(ctx).whats_new_seen
    }

    /// GEL-286: after an update the notice waits while a call holds the app
    /// (the version stays unseen), then comes once, in the interface's
    /// language, with the newest version that has notes.
    #[test]
    fn the_notice_after_an_update_waits_out_a_call_and_comes_once() {
        let config = crate::platform::paths::testing::TempConfig::new("whats-new-update");
        std::fs::write(
            config.dir.join("settings.json"),
            r#"{"whatsNewSeen": "0.0.1"}"#,
        )
        .unwrap();
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let ctx = egui::Context::default();
        let mut app = app_on(&ctx);
        app.show_whats_new(&ctx, false);
        assert_eq!(app.toasts.texts(), Vec::<&str>::new());
        assert_eq!(seen(&ctx).as_deref(), Some("0.0.1"));

        app.show_whats_new(&ctx, true);
        let current = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let newest = crate::whats_new::entries()
            .iter()
            .map(|e| &e.version)
            .filter(|v| **v <= current)
            .max()
            .expect("notes up to this version");
        assert_eq!(app.toasts.texts(), [format!("Neu in Gelabber {newest}")]);
        assert_eq!(seen(&ctx).as_deref(), Some(env!("CARGO_PKG_VERSION")));
        app.show_whats_new(&ctx, true);
        assert_eq!(app.toasts.texts().len(), 1);

        // The next start of this version: seen.
        let mut next = app_on(&ctx);
        next.show_whats_new(&ctx, true);
        assert_eq!(next.toasts.texts(), Vec::<&str>::new());
    }

    /// GEL-286: a device that never kept a version (a fresh install) shows
    /// nothing and keeps this one, so the next update has a baseline.
    #[test]
    fn a_fresh_install_shows_no_notice_and_keeps_its_version() {
        let _config = crate::platform::paths::testing::TempConfig::new("whats-new-fresh");
        let ctx = egui::Context::default();
        let mut app = app_on(&ctx);
        app.show_whats_new(&ctx, true);
        assert_eq!(app.toasts.texts(), Vec::<&str>::new());
        assert_eq!(seen(&ctx).as_deref(), Some(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn locations() {
        let l = Location::parse("/login?redirect=%2Finvite%2Fabc&reason=expired#token=x");
        assert_eq!(l.route, Route::Login);
        assert_eq!(l.redirect().as_deref(), Some("/invite/abc"));
        assert_eq!(l.query("reason"), Some("expired"));
        assert_eq!(l.fragment, "token=x");
        // Malformed escapes stay as typed, also next to multi-byte text.
        assert_eq!(
            Location::parse("/x?q=%aé%zz%e2%82%ac").query("q"),
            Some("%aé%zz€")
        );
        assert!(is_invite_redirect(Some("/invite/abc")));
        assert!(!is_invite_redirect(Some("/invite/")));
        assert_eq!(safe_redirect("//evil"), None);
        assert_eq!(
            with_query("/login", &[("redirect", "/s/1?x=1")]),
            "/login?redirect=/s/1%3Fx%3D1"
        );
        assert_eq!(
            Location::parse(&with_query("/login", &[("redirect", "/s/1?x=1")]))
                .redirect()
                .as_deref(),
            Some("/s/1?x=1")
        );
    }

    #[test]
    fn navigation() {
        let mut nav = Nav::new("/login");
        nav.navigate("/register");
        assert_eq!(nav.route(), &Route::Register);
        assert!(nav.back());
        assert_eq!(nav.route(), &Route::Login);
        assert!(!nav.back());
        // Forward returns until a new navigation drops the way forward.
        assert!(nav.forward());
        assert_eq!(nav.route(), &Route::Register);
        assert!(!nav.forward());
        assert!(nav.back());
        nav.navigate("/forgot-password");
        assert!(!nav.forward());
    }

    const PLACE: &str = "00000000-0000-0000-0000-0000000000a1";
    const ROOM: &str = "00000000-0000-0000-0000-0000000000b1";

    /// A message link opens its conversation and asks for the message
    /// once; the address and the way back keep the conversation alone.
    #[test]
    fn a_message_link_asks_for_its_message_once() {
        let message = "00000000-0000-0000-0000-0000000000e1";
        let channel = format!("/s/{PLACE}/c/{ROOM}");
        let mut nav = Nav::new("/d");
        nav.navigate(&format!("{channel}?m={message}"));
        assert_eq!(nav.location().href(), channel);
        let room = Uuid::parse_str(ROOM).expect("id");
        let id = Uuid::parse_str(message).expect("id");
        assert_eq!(nav.take_jump(), Some((room, id)));
        assert_eq!(nav.take_jump(), None);
        // Again from the same conversation: no second entry to go back to.
        nav.navigate(&format!("{channel}?m={message}"));
        assert_eq!(nav.take_jump(), Some((room, id)));
        assert!(nav.back());
        assert_eq!(nav.location().href(), "/d");
        // On arrival and in place too; elsewhere `m` is no message.
        let mut nav = Nav::new(&format!("/d/{ROOM}?m={message}"));
        assert_eq!(nav.take_jump(), Some((room, id)));
        nav.replace(&format!("/s/{PLACE}?m={message}"));
        assert_eq!(nav.take_jump(), None);
        assert_eq!(nav.location().query("m"), Some(message));
    }

    #[test]
    fn settings_return_to_the_place_they_were_opened_from() {
        let channel = format!("/s/{PLACE}/c/{ROOM}");
        let mut nav = Nav::new(&channel);
        nav.navigate("/settings/audio");
        nav.navigate("/settings/video");
        nav.replace("/settings/appearance");
        assert_eq!(nav.settings_origin(), Some(channel));
        let dm = format!("/d/{ROOM}");
        nav.navigate(&dm);
        nav.navigate(&format!("/s/{PLACE}/settings"));
        assert_eq!(nav.settings_origin(), Some(dm));
        // The search is part of the place.
        let mut nav = Nav::new("/discover?q=rust");
        nav.navigate("/settings");
        assert_eq!(nav.settings_origin().as_deref(), Some("/discover?q=rust"));
    }

    #[test]
    fn a_settings_page_opened_first_has_no_origin() {
        assert_eq!(Nav::new("/settings/audio").settings_origin(), None);
    }

    /// After a sign-in, the place before it may be another account's.
    #[test]
    fn the_login_page_is_no_origin() {
        let mut nav = Nav::new(&format!("/s/{PLACE}/c/{ROOM}"));
        nav.navigate("/login");
        nav.navigate("/settings/security");
        assert_eq!(nav.settings_origin(), None);
    }

    /// A session that ends on a settings page puts the sign-in page in its
    /// place (`guard`), and signing in puts the settings page back.
    #[test]
    fn a_sign_in_in_place_of_settings_leaves_no_origin() {
        let channel = format!("/s/{PLACE}/c/{ROOM}");
        let mut nav = Nav::new(&channel);
        nav.navigate("/settings/security");
        nav.replace("/login?redirect=/settings/security");
        nav.replace("/settings/security");
        assert_eq!(nav.settings_origin(), None);
        // What was opened since counts again.
        let dm = format!("/d/{ROOM}");
        nav.navigate(&dm);
        nav.navigate("/settings/audio");
        assert_eq!(nav.settings_origin(), Some(dm));
        // So does the old place once the way back led there.
        assert!(nav.back() && nav.back() && nav.back());
        nav.navigate("/settings/audio");
        assert_eq!(nav.settings_origin(), Some(channel));
    }

    /// A toast in a call sits above the call bar, which keeps taking
    /// clicks while it shows (GEL-480, as the web's toasts keep off the
    /// call dock, #375).
    #[test]
    fn a_toast_leaves_the_call_bar_free() {
        use egui_kittest::kittest::{NodeT, Queryable};
        use testkit::{FakeApi, HOME, click, launcher, wait_for, workspace};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-toast-call-bar");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/");
        wait_for(&mut harness, "the shell", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
        });
        let app = harness.state_mut().app().expect("app");
        app.navigate(&format!("/s/{HOME}/settings"));
        app.call().set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(uuid::Uuid::from_u128(0xb1)),
            ..gelabber_call::CallState::default()
        });
        app.client().fail_op(
            "server_update:1",
            gelabber_client::ApiError::Api {
                status: 403,
                code: "forbidden".into(),
                message: "x".into(),
                fields: serde_json::Value::Null,
                retry_after: None,
                request_id: None,
                scope: None,
            },
        );
        let toast = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_role(egui::accesskit::Role::Label)
                // egui gives a label's text as its value.
                .find(|n| {
                    n.accesskit_node()
                        .value()
                        .is_some_and(|v| v.starts_with("Server nicht gespeichert."))
                })
                .map(|n| n.rect())
        };
        wait_for(&mut harness, "the toast and the call bar", |h| {
            toast(h).is_some() && h.query_by_label("Verlassen").is_some()
        });
        // The click helper fails unless egui's hit test finds "Verlassen"
        // under the pointer; it found nothing while the toast lay over it.
        click(&mut harness, "Verlassen");
        let button = harness.get_by_label("Verlassen").rect();
        let shown = toast(&harness).expect("the toast");
        assert!(shown.bottom() < button.top(), "{shown:?} over {button:?}");
    }

    /// The shell keeps a Live in view off the call's page (GEL-147): on a
    /// text channel's page the floating view shows it, "Zurück zu
    /// Wohnzimmer" opens the call's page, and there the stage has the pictures and the
    /// view is gone.
    #[test]
    fn the_shell_keeps_a_live_in_view_off_the_calls_page() {
        use egui_kittest::kittest::{By, Queryable};
        use gelabber_call::{CallState, CallStatus, Participant, VideoKey};
        use testkit::{
            ALLGEMEIN, FakeApi, HOME, LENA, click, launcher, wait_for, wait_for_path, wait_until,
            workspace,
        };
        // "Live von … in der schwebenden Ansicht".
        let view = || By::new().label_contains("in der schwebenden Ansicht");
        // The voice channel Wohnzimmer of the fixture.
        const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-floating-live");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/");
        wait_for(
            &mut harness,
            "the shell and its server's voice topic",
            |h| {
                h.query_all_by_label("Wohnzimmer").next().is_some()
                    && api.gateway.subscribed(HOME, None)
            },
        );
        // Lena is in Wohnzimmer and watches another member's Live there.
        let lena: uuid::Uuid = LENA.parse().unwrap();
        let other = uuid::Uuid::from_u128(0x38);
        api.gateway.push(
            serde_json::json!({"op": "sig", "t": "r", "s": HOME, "snap": [
                {"u": LENA, "c": SOFA},
                {"u": other, "c": SOFA, "s": true},
            ]}),
        );
        wait_until(&mut harness, "the other member's seat", |h| {
            let app = h.state_mut().app().expect("app");
            app.client().with_state(|s| {
                s.voice_occupants(HOME.parse().unwrap(), SOFA.parse().unwrap())
                    .len()
                    == 2
            })
        });
        let app = harness.state_mut().app().expect("app");
        app.navigate(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
        app.call().set_state(CallState {
            status: CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(SOFA.parse().unwrap()),
            participants: vec![
                Participant {
                    user: lena,
                    me: true,
                    ..Participant::default()
                },
                Participant {
                    user: other,
                    live: Some(VideoKey::live(other)),
                    watching: true,
                    ..Participant::default()
                },
            ],
            ..CallState::default()
        });
        wait_for(&mut harness, "the view on a text channel's page", |h| {
            h.query(view()).is_some()
        });
        let view = harness.get(view()).rect();
        let live = harness
            .query_all(By::new().predicate(|n| n.label().is_some_and(|l| l.ends_with(" — Live"))))
            .map(|n| n.rect())
            .find(|r| view.contains_rect(*r));
        assert!(live.is_some(), "the watched Live in {view:?}");

        click(&mut harness, "Zurück zu Wohnzimmer");
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{SOFA}"));
        // The stage's view switcher shows that the call's page drew its
        // pictures; the view is gone there.
        wait_for(&mut harness, "the stage on the call's page", |h| {
            h.query_by_label("Kino").is_some()
                && h.query(By::new().label_contains("in der schwebenden Ansicht"))
                    .is_none()
        });
    }

    /// GEL-513: in a narrow window a channel's page says who is live in a
    /// strip under its header, and tells the toasts where it ends, so a
    /// new message's toast starts under it, as a phone's pop-up does.
    #[test]
    fn a_narrow_channel_page_keeps_the_toasts_under_its_live_strip() {
        use egui_kittest::kittest::Queryable;
        use testkit::{ALLGEMEIN, FakeApi, HOME, launcher, wait_for, workspace};
        const SOFA: &str = "00000000-0000-4000-8000-0000000000c2";
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-narrow-live-strip");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/");
        harness.set_size(egui::vec2(480.0, 700.0));
        wait_for(
            &mut harness,
            "the shell and its server's voice topic",
            |h| {
                h.query_all_by_label("Wohnzimmer").next().is_some()
                    && api.gateway.subscribed(HOME, None)
            },
        );
        let app = harness.state_mut().app().expect("app");
        app.navigate(&format!("/s/{HOME}/c/{ALLGEMEIN}"));
        // Another member is live in Wohnzimmer.
        api.gateway.push(
            serde_json::json!({"op": "sig", "t": "r", "s": HOME, "snap": [
                {"u": uuid::Uuid::from_u128(0x38), "c": SOFA, "s": true},
            ]}),
        );
        wait_for(&mut harness, "the strip under the header", |h| {
            h.query_by_label("Zuschauen").is_some()
        });
        harness.run_steps(2);
        let watch = harness.get_by_label("Zuschauen").rect();
        let under = crate::screens::shell::top_notices::bottom_over(
            &harness.ctx,
            egui::Rangef::new(0.0, 480.0),
        )
        .expect("the strip says where it is");
        assert!(
            under >= watch.bottom() && under < watch.bottom() + 16.0,
            "the strip ends at {under}, its button at {watch:?}"
        );
    }

    /// A call goes on outside the workspace, and its bar with it, as the
    /// web mounts its dock for every signed-in user (GEL-487): on the
    /// invite page the page's end scrolls clear of the bar, on the
    /// not-found page a toast keeps above it, and "Verlassen" takes the
    /// click on both.
    #[test]
    fn the_call_bar_shows_on_the_invite_and_not_found_pages() {
        use egui_kittest::kittest::{NodeT, Queryable};
        use testkit::{FakeApi, HOME, Reply, click, launcher, wait_for, workspace};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-call-bar-outside");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/invites/abc") => Some(Reply::json(serde_json::json!({
                "server": {
                    "id": "00000000-0000-4000-8000-0000000000f1",
                    "name": "Spielwiese", "icon_url": null, "member_count": 3
                },
                "member": false
            }))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, "/");
        wait_for(&mut harness, "the shell", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
        });
        let in_call = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
            let app = h.state_mut().app().expect("app");
            app.call().set_state(gelabber_call::CallState {
                status: gelabber_call::CallStatus::Connected,
                server: Some(HOME.parse().unwrap()),
                channel: Some(uuid::Uuid::from_u128(0xb1)),
                ..gelabber_call::CallState::default()
            });
        };

        // Short, so the invite card reaches the bottom: without the bar's
        // room the page's last button ends under the bar.
        harness.set_size(egui::vec2(1280.0, 420.0));
        in_call(&mut harness);
        harness
            .state_mut()
            .app()
            .expect("app")
            .navigate("/invite/abc");
        wait_for(&mut harness, "the invite", |h| {
            h.query_by_label("Beitreten").is_some()
        });
        wait_for(&mut harness, "the call bar on the invite page", |h| {
            h.query_by_label("Verlassen").is_some()
        });
        harness.event(egui::Event::PointerMoved(egui::pos2(640.0, 100.0)));
        for _ in 0..10 {
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -200.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(30);
        // At the page's end the card (its last button, then its padding
        // and border) ends above the bar's top edge.
        let card_end =
            harness.get_by_label("Abbrechen").rect().bottom() + crate::theme::space::S8 + 1.0;
        let bar_top = harness.ctx.content_rect().bottom() - crate::theme::layout::DOCK_HEIGHT;
        assert!(
            card_end <= bar_top,
            "the card ends at {card_end}, the bar starts at {bar_top}"
        );
        click(&mut harness, "Verlassen");

        harness.set_size(egui::vec2(1280.0, 800.0));
        in_call(&mut harness);
        harness
            .state_mut()
            .app()
            .expect("app")
            .navigate("/gibt-es-nicht");
        wait_for(&mut harness, "the not-found page", |h| {
            h.query_by_label("Zur Startseite").is_some()
        });
        wait_for(&mut harness, "the call bar on the not-found page", |h| {
            h.query_by_label("Verlassen").is_some()
        });
        let app = harness.state_mut().app().expect("app");
        app.toasts.error("Etwas ging schief.");
        let toast = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
            h.query_all_by_role(egui::accesskit::Role::Label)
                .find(|n| {
                    n.accesskit_node()
                        .value()
                        .is_some_and(|v| v.starts_with("Etwas ging schief."))
                })
                .map(|n| n.rect())
        };
        wait_for(&mut harness, "the toast", |h| toast(h).is_some());
        let toast = toast(&harness).expect("the toast");
        let leave = harness.get_by_label("Verlassen").rect();
        assert!(toast.bottom() < leave.top(), "{toast:?} over {leave:?}");
        click(&mut harness, "Verlassen");
    }

    /// Signed out, no call bar: a call lost before the sign-out offers no
    /// rejoin on the sign-in page, as the web mounts its dock only for a
    /// signed-in user (GEL-487).
    #[test]
    fn a_lost_call_shows_no_bar_when_signed_out() {
        use egui_kittest::kittest::Queryable;
        use testkit::{FakeApi, HOME, launcher, wait_for, workspace};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-lost-call-signed-out");
        let api = FakeApi::start(false, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/login");
        harness
            .state_mut()
            .app()
            .expect("app")
            .call()
            .set_state(gelabber_call::CallState {
                lost_call: Some(gelabber_call::LostCall {
                    server: HOME.parse().unwrap(),
                    channel: uuid::Uuid::from_u128(0xb1),
                    cause: gelabber_call::logic::LostCause::ConnectionLost,
                }),
                ..gelabber_call::CallState::default()
            });
        wait_for(&mut harness, "the sign-in page", |h| {
            h.query_by_label("E-Mail-Adresse").is_some()
        });
        // The bar would draw in the page's own frame.
        harness.run_steps(3);
        assert!(
            harness.query_by_label("Erneut versuchen").is_none(),
            "the lost call's bar shows on the sign-in page"
        );
    }

    /// Maustaste 4 bound to push-to-talk talks in a call and does not also
    /// go back; outside the call it goes back as before.
    #[test]
    fn the_push_to_talk_side_button_does_not_go_back_in_a_call() {
        use crate::screens::settings::prefs;
        use egui_kittest::kittest::Queryable;
        use testkit::{FakeApi, HOME, launcher, wait_for, workspace};
        let _config = crate::platform::paths::testing::TempConfig::new("app-ptt-mouse");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, "/");
        wait_for(&mut harness, "the shell", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
        });
        let page = format!("/s/{HOME}/settings");
        let app = harness.state_mut().app().expect("app");
        app.navigate(&page);
        let call = app.call().clone();
        prefs::update(&harness.ctx, |p| {
            p.voice_input = "ptt".into();
            p.ptt_key = "Mouse4".into();
        });
        call.set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(HOME.parse().unwrap()),
            channel: Some(uuid::Uuid::from_u128(0xb1)),
            ..gelabber_call::CallState::default()
        });
        let press = |harness: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
            for pressed in [true, false] {
                harness.event(egui::Event::PointerButton {
                    pos: egui::pos2(640.0, 400.0),
                    button: egui::PointerButton::Extra1,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
                harness.run_steps(2);
            }
        };
        let path = |harness: &mut egui_kittest::Harness<'_, crate::setup::Launcher>| {
            let app = harness.state_mut().app().expect("app");
            app.nav().location().path.clone()
        };
        press(&mut harness);
        assert_eq!(path(&mut harness), page, "talking, not going back");
        call.set_state(gelabber_call::CallState::default());
        press(&mut harness);
        assert_ne!(path(&mut harness), page, "without a call it goes back");
    }

    /// A session the server ends leads to the login page with "Sitzung
    /// abgelaufen" (RequireUser.tsx); signing out there does not.
    #[test]
    fn a_session_the_server_ends_says_so_on_the_login_page() {
        use egui_kittest::kittest::Queryable;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use testkit::{FakeApi, HOME, Reply, launcher, wait_for_label, wait_until, workspace};
        let _config = crate::platform::paths::testing::TempConfig::new("app-expired");
        let ended = Arc::new(AtomicBool::new(false));
        let gone = ended.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if gone.load(Ordering::SeqCst) {
                return Some(Reply::error(401, "unauthenticated"));
            }
            workspace(method, path)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        // The shell shows on the app's own session check; the session ends
        // once the client is signed in, as only then does a 401 end it.
        wait_until(&mut harness, "the shell, the client signed in", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
                && h.state_mut().app().is_some_and(|app| {
                    app.client.with_state(|s| {
                        matches!(s.session, gelabber_client::Session::Authenticated(_))
                    })
                })
        });
        ended.store(true, Ordering::SeqCst);
        let app = harness.state_mut().app().expect("app");
        // Any request now answers 401.
        app.client.load_mail_status();
        wait_for_label(&mut harness, "Sitzung abgelaufen. Melde dich erneut an.");
        let app = harness.state_mut().app().expect("app");
        assert_eq!(app.nav().route(), &Route::Login);
        // The banner goes with the next page, as the query does.
        app.navigate("/register");
        harness.run_steps(2);
        let app = harness.state_mut().app().expect("app");
        app.navigate("/login");
        harness.run_steps(4);
        assert!(
            harness
                .query_by_label("Sitzung abgelaufen. Melde dich erneut an.")
                .is_none()
        );
    }

    /// A session that ends before the app draws a frame with the client
    /// signed in still leads to the login page with "Sitzung abgelaufen",
    /// and signing in there again keeps the workspace (GEL-553).
    #[test]
    fn a_session_that_ends_between_two_frames_says_so_on_the_login_page() {
        use egui_kittest::kittest::Queryable;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use testkit::{
            FakeApi, HOME, Reply, eventually, launcher, lena, wait_for, wait_for_label, wait_until,
            workspace,
        };
        let _config = crate::platform::paths::testing::TempConfig::new("app-ended-unseen");
        let checks = Arc::new(AtomicUsize::new(0));
        // The client's session check waits while `held`; while `gone`
        // every other request answers 401.
        let held = Arc::new(AtomicBool::new(true));
        let gone = Arc::new(AtomicBool::new(false));
        let (counted, holding, ending) = (checks.clone(), held.clone(), gone.clone());
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => {
                // The app's own check comes first; the client's after it.
                if counted.fetch_add(1, Ordering::SeqCst) > 0 {
                    while holding.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                }
                None
            }
            ("POST", "/auth/login") => Some(Reply::json(
                serde_json::json!({"user": lena(), "csrf_token": "csrf", "operator": false}),
            )),
            _ if ending.load(Ordering::SeqCst) => Some(Reply::error(401, "unauthenticated")),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_until(&mut harness, "the client's session check", |_| {
            checks.load(Ordering::SeqCst) > 1
        });
        // No frame runs from here until the session has ended: the client
        // signs in and loses the session between two of the app's frames.
        let client = harness.state_mut().app().expect("app").client().clone();
        gone.store(true, Ordering::SeqCst);
        held.store(false, Ordering::SeqCst);
        eventually("the client to lose the session", || {
            api.answering() == 0
                && !client.busy()
                && client
                    .with_state(|s| s.session_ended == Some(gelabber_client::SessionEnd::Expired))
        });
        wait_for_label(&mut harness, "Sitzung abgelaufen. Melde dich erneut an.");
        let app = harness.state_mut().app().expect("app");
        assert_eq!(app.nav().route(), &Route::Login);

        // Signing in again: the end of the last session is no new one.
        gone.store(false, Ordering::SeqCst);
        crate::screens::auth::tests::type_into(&mut harness, "E-Mail-Adresse", "lena@example.test");
        crate::screens::auth::tests::type_into(&mut harness, "Passwort", "parity-pass-123");
        testkit::click_role(&mut harness, egui::accesskit::Role::Button, "Anmelden");
        wait_for(&mut harness, "the shell", |h| {
            h.query_all_by_label("Wohnzimmer").next().is_some()
        });
        testkit::wait_until_idle(&mut harness);
        let app = harness.state_mut().app().expect("app");
        assert_ne!(app.nav().route(), &Route::Login);
    }

    /// The app's session check finds the user and the client's check just
    /// after it finds none: the app follows the client to the login page
    /// (GEL-553).
    #[test]
    fn a_session_the_clients_check_does_not_find_leads_to_the_login_page() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use testkit::{FakeApi, HOME, Reply, wait_for_path};
        let _config = crate::platform::paths::testing::TempConfig::new("app-ended-unfound");
        let checks = Arc::new(AtomicUsize::new(0));
        let counted = checks.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("GET", "/auth/session")
                && counted.fetch_add(1, Ordering::SeqCst) > 0
            {
                return Some(Reply::json(
                    serde_json::json!({"user": null, "csrf_token": "csrf", "operator": false}),
                ));
            }
            testkit::workspace(method, path)
        });
        let mut harness = testkit::launcher(&api, &format!("/s/{HOME}"));
        wait_for_path(&mut harness, "/login");
    }

    /// The app on a stand-in API whose session answer names `version`
    /// (signed out), at the login page.
    fn on_server_of_version(
        version: Option<&'static str>,
        config: &str,
    ) -> (
        crate::platform::paths::testing::TempConfig,
        testkit::FakeApi,
        egui_kittest::Harness<'static, crate::setup::Launcher>,
    ) {
        use testkit::{FakeApi, Reply, launcher};
        let config = crate::platform::paths::testing::TempConfig::new(config);
        let api = FakeApi::start(false, move |method, path, _| {
            let mut session =
                serde_json::json!({"user": null, "csrf_token": "csrf", "operator": false});
            if let Some(version) = version {
                session["server_version"] = version.into();
            }
            (method == "GET" && path == "/auth/session").then(|| Reply::json(session))
        });
        let harness = launcher(&api, "/login");
        (config, api, harness)
    }

    /// A server more than one minor version ahead: the app says it is too
    /// old and leads to the download (GEL-283).
    #[test]
    fn an_app_too_old_for_its_server_says_so() {
        use egui_kittest::kittest::Queryable;
        let (_config, _api, mut harness) = on_server_of_version(Some("99.0.0"), "app-version-old");
        testkit::wait_for_label(&mut harness, "Update herunterladen");
        assert!(
            harness
                .query_by_label_contains("Diese App ist zu alt für diesen Server")
                .is_some()
        );
        let recording = crate::platform::open_testing::Recording::start();
        harness.get_by_label("Update herunterladen").click();
        harness.run_steps(2);
        assert_eq!(
            recording.opened(),
            vec![crate::platform::update::latest_release_page()]
        );
        // "Später" puts it away.
        harness.get_by_label("Später").click();
        harness.run_steps(2);
        assert!(harness.query_by_label("Update herunterladen").is_none());
    }

    /// A server more than one minor version behind: the server has to
    /// update, so there is nothing to download.
    #[test]
    fn a_server_too_old_for_its_app_says_so() {
        use egui_kittest::kittest::Queryable;
        let (_config, _api, mut harness) =
            on_server_of_version(Some("0.1.0"), "app-version-server-old");
        testkit::wait_for_label(&mut harness, "Später");
        assert!(
            harness
                .query_by_label_contains("Dieser Server ist zu alt für diese App")
                .is_some()
        );
        assert!(harness.query_by_label("Update herunterladen").is_none());
    }

    /// A server of a supported version, or one from before v0.15 that
    /// names none: no notice.
    #[test]
    fn a_supported_or_unnamed_server_version_shows_nothing() {
        use egui_kittest::kittest::Queryable;
        for (version, config) in [
            (
                Some(gelabber_client::version::APP_VERSION),
                "app-version-same",
            ),
            (None, "app-version-none"),
        ] {
            let (_config, api, mut harness) = on_server_of_version(version, config);
            testkit::wait_for(&mut harness, "the login page", |h| {
                h.query_by_label("Anmelden").is_some()
            });
            testkit::eventually("the session answer", || {
                api.seen.lock().iter().any(|r| r == "GET /auth/session")
            });
            harness.run_steps(4);
            assert!(harness.query_by_label("Später").is_none(), "{version:?}");
        }
    }

    /// "Server antwortet nicht" links to the status page the instance
    /// names (`status_url` of `/public-pages.json`, GEL-308), in the
    /// browser; without one there is no link.
    #[test]
    fn the_unanswered_session_check_links_to_the_status_page() {
        use egui_kittest::kittest::Queryable;
        use testkit::{FakeApi, Reply, launcher, wait_for_label};
        for (status_url, config) in [
            (
                Some("https://status.example.org/gelabber"),
                "app-status-link",
            ),
            (None, "app-status-none"),
        ] {
            let _config = crate::platform::paths::testing::TempConfig::new(config);
            let api = FakeApi::start(false, move |method, path, _| match (method, path) {
                ("GET", "/auth/session") => Some(Reply::error(503, "upstream_unavailable")),
                ("GET", "/public-pages.json") => Some(Reply::json(
                    serde_json::json!({"version": 1, "status_url": status_url}),
                )),
                _ => None,
            });
            let mut harness = launcher(&api, "/");
            wait_for_label(&mut harness, "Jetzt erneut versuchen");
            testkit::eventually("the public pages", || {
                harness
                    .state_mut()
                    .app()
                    .expect("app")
                    .client()
                    .with_state(|s| s.public_pages.is_some())
            });
            harness.run_steps(2);
            let Some(status_url) = status_url else {
                assert!(harness.query_by_label("Status ansehen").is_none());
                continue;
            };
            let recording = crate::platform::open_testing::Recording::start();
            harness.get_by_label("Status ansehen").click();
            harness.run_steps(2);
            assert_eq!(recording.opened(), vec![status_url.to_owned()]);
        }
    }

    /// The operator's notice (GEL-308) shows once signed in, and `nt`
    /// brings its removal and the next one at once.
    #[test]
    fn the_operator_notice_follows_the_gateway() {
        use egui_kittest::kittest::Queryable;
        use testkit::{FakeApi, Reply, launcher, wait_for};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = crate::platform::paths::testing::TempConfig::new("app-operator-notice");
        let notice = |n: u128, kind: &str, text: &str| {
            serde_json::json!({
                "id": uuid::Uuid::from_u128(n), "kind": kind,
                "text_de": text, "text_en": "English",
                "starts_at": null, "ends_at": null,
                "published_at": "2026-12-12T10:00:00Z",
            })
        };
        let up = std::sync::Arc::new(parking_lot::Mutex::new(notice(
            1,
            "maintenance",
            "Heute Abend Wartung.",
        )));
        let answer = up.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            (method == "GET" && path == "/notice")
                .then(|| Reply::json(serde_json::json!({"notice": *answer.lock()})))
        });
        let mut harness = launcher(&api, "/");
        wait_for(&mut harness, "the notice up at the start", |h| {
            h.query_by_label("Heute Abend Wartung.").is_some()
        });
        assert!(harness.query_by_label("Wartung").is_some());

        *up.lock() = serde_json::Value::Null;
        api.gateway.push(serde_json::json!({"op": "nt"}));
        wait_for(&mut harness, "the notice removed", |h| {
            h.query_by_label("Heute Abend Wartung.").is_none()
        });

        *up.lock() = notice(2, "outage", "Anrufe brechen ab.");
        api.gateway.push(serde_json::json!({"op": "nt"}));
        wait_for(&mut harness, "the next notice", |h| {
            h.query_by_label("Anrufe brechen ab.").is_some()
        });
        assert!(harness.query_by_label("Störung").is_some());
    }

    /// A server that no longer supports this version (`426
    /// update_required`) gets one notice with the download link in place
    /// of the pages, not an error per action (GEL-419).
    #[test]
    fn a_server_that_refuses_this_version_asks_for_an_update() {
        use egui_kittest::kittest::Queryable;
        use testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label};
        let _config = crate::platform::paths::testing::TempConfig::new("app-update-required");
        let api = FakeApi::start(true, |_, _, _| Some(Reply::error(426, "update_required")));
        let mut harness = launcher(&api, "/");
        // The heading "Update nötig" is painted; its button is in the tree.
        wait_for_label(&mut harness, "Update herunterladen");
        // Not the page for a server that does not answer.
        assert!(harness.query_by_label("Jetzt erneut versuchen").is_none());
        let recording = crate::platform::open_testing::Recording::start();
        harness.get_by_label("Update herunterladen").click();
        harness.run_steps(2);
        assert_eq!(
            recording.opened(),
            vec![crate::platform::update::latest_release_page()]
        );
        drop(recording);
        // A browser that does not start: the page says so (GEL-270).
        let _failing = crate::platform::open_testing::Recording::failing();
        harness.get_by_label("Update herunterladen").click();
        wait_for(&mut harness, "the toast", |h| {
            h.query_by_label_contains("Der Browser ließ sich nicht öffnen.")
                .is_some()
        });
    }

    /// The click on "Abmelden" runs in a frame whose page session is still
    /// signed in. A refusal that the client has by the end of that frame
    /// stays: only a sign-in the client has too ends it (GEL-369).
    #[test]
    fn a_refused_logout_outlasts_the_frame_of_its_click() {
        let client = gelabber_client::Client::new("http://127.0.0.1:9").unwrap();
        client.fail_op(
            "logout",
            gelabber_client::ApiError::network(
                gelabber_client::NetworkFault::Unreachable,
                "refused",
            ),
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            logout_failed(ui, &client, true);
        });
        output.textures_delta.clear();
        assert!(matches!(
            client.with_state(|s| s.op("logout").cloned()),
            Some(gelabber_client::OpState::Failed(_))
        ));
    }

    /// A sign-in the client has too ends a failed logout, as applySession
    /// does.
    #[test]
    fn a_new_sign_in_ends_a_failed_logout() {
        use testkit::FakeApi;
        let api = FakeApi::start(true, |_, _, _| None);
        let client = gelabber_client::Client::new(&api.origin).unwrap();
        client.restore_session();
        testkit::eventually("the session", || {
            client.with_state(|s| matches!(s.session, gelabber_client::Session::Authenticated(_)))
        });
        client.fail_op(
            "logout",
            gelabber_client::ApiError::network(
                gelabber_client::NetworkFault::Unreachable,
                "refused",
            ),
        );
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            logout_failed(ui, &client, true);
        });
        output.textures_delta.clear();
        // The client clears it on its runtime.
        testkit::eventually("the failure to go", || {
            client.with_state(|s| s.op("logout").is_none())
        });
    }

    /// The window shows the shell on its own session check, so the page can
    /// load a server before the client's check answers. That answer names
    /// the same account: what was loaded stays (no "Navigation wird geladen").
    #[test]
    fn the_clients_session_check_keeps_what_the_page_loaded() {
        use testkit::{FakeApi, HOME, workspace};
        let _config = crate::platform::paths::testing::TempConfig::new("app-session");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let client = gelabber_client::Client::new(&api.origin).unwrap();
        let home: uuid::Uuid = HOME.parse().unwrap();
        client.open_server(home);
        testkit::eventually("the server", || {
            client.with_state(|s| s.detail(home).is_some())
        });
        client.restore_session();
        testkit::eventually("the workspace", || {
            client.with_state(|s| s.servers_loaded && s.me().is_some())
        });
        assert!(
            client.with_state(|s| s.detail(home).is_some()),
            "the loaded server was thrown away"
        );
    }
    /// The directory's search lives in the address, and the page is for
    /// signed-in people only.
    #[test]
    fn discover_keeps_its_search_in_the_location() {
        let l = Location::parse("/discover?q=rust&lang=en");
        assert_eq!(
            l.route,
            Route::Discover(crate::route::DiscoverSearch::new(Some("rust"), Some("en")))
        );
        assert_eq!(l.href(), "/discover?q=rust&lang=en");
        assert!(is_workspace(&l.route));
        let mut nav = Nav::new("/discover");
        nav.navigate_route(&Route::Discover(crate::route::DiscoverSearch::new(
            Some("film"),
            None,
        )));
        assert_eq!(nav.location().query("q"), Some("film"));
    }

    /// The session keeps `operator` next to the user (auth/session.ts): a
    /// profile change keeps it, another account or a sign-out drops it.
    #[test]
    fn the_session_keeps_the_operator_flag() {
        let lena = serde_json::json!({"id": "a", "name": "Lena"});
        let mut session = Session::new();
        assert!(!session.operator());
        session.adopt(&serde_json::json!({"user": lena, "csrf_token": "x", "operator": true}));
        assert!(session.operator());
        session.adopt(&serde_json::json!({"user": {"id": "a", "name": "Lena B."}}));
        assert!(session.operator());
        session.adopt(&serde_json::json!({"user": {"id": "b", "name": "Tom"}}));
        assert!(!session.operator());
        session.adopt(&serde_json::json!({"user": lena, "operator": true}));
        session.adopt(&Value::Null);
        assert!(!session.operator());
        session.adopt(&serde_json::json!({"user": lena}));
        assert!(!session.operator());
        // An explicit `false` takes it away.
        session.adopt(&serde_json::json!({"user": lena, "operator": false}));
        assert!(!session.operator());
    }
}
