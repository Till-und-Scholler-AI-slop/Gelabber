//! "Server beitreten": a link or code in the field shows its server under
//! it, and one click joins it, or asks to where new members need approval
//! (GEL-153). An invite link opened in the app leads here too; without a
//! session its page is `auth/invite.rs`.

use egui::{Id, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{
    ApiError, InviteApproval, InvitePreview, RequestAnswer, RequestState, Server,
};
use gelabber_i18n::{auth, common, discovery, servers};
use uuid::Uuid;

use super::dialogs::{self, InviteError, Linked};
use super::overlays;
use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message, format_day, shown_reference};
use crate::screens::chat::invite_card;
use crate::screens::discover::request_message::RequestMessage;
use crate::screens::discover::{requests_changed, requests_version};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, FormError, Modal, TextField, filled, modal, motion, travel};

const TILE: f32 = 48.0;

#[derive(Default)]
pub struct Form {
    typed: String,
    /// Why what was typed is no invite, once the user asked to join.
    error: Option<InviteError>,
    /// It was chosen in "Server hinzufügen", where "Zurück" leads.
    chosen: bool,
    /// The invite in the field.
    invite: Option<Invite>,
    /// The server last shown, for as long as it fades out.
    shown: Option<InvitePreview>,
}

/// One invite link as the server answers for it.
struct Invite {
    code: String,
    load: Option<Pending<Result<InvitePreview, ApiError>>>,
    preview: Option<Result<InvitePreview, Failure>>,
    join: Option<Pending<Result<Server, ApiError>>>,
    refused: Option<Failure>,
    message: RequestMessage,
    send: Option<Pending<Result<RequestAnswer, ApiError>>>,
    withdraw: Option<Pending<Result<(), ApiError>>>,
    /// The [`requests_version`] the preview is from.
    requests: u64,
}

/// What the dialog's main button does.
#[derive(Clone, PartialEq)]
enum Main {
    /// Joins, or says what is wrong with the field.
    Join,
    /// A template link's page.
    Next(Linked),
    Retry,
    Open(Uuid),
    Ask,
    Withdraw(Uuid),
    Nothing,
}

/// "Server beitreten" with an empty field.
pub fn open(ctx: &egui::Context) {
    show_form(ctx, Form::default());
}

/// The same from "Server hinzufügen", with a way back there.
pub(super) fn open_chosen(ctx: &egui::Context) {
    let chosen = Form {
        chosen: true,
        ..Form::default()
    };
    show_form(ctx, chosen);
}

/// An invite link opened in the app: its server, ready to join.
pub fn open_code(ctx: &egui::Context, http: &gelabber_client::Http, code: &str) {
    let form = Form {
        typed: http.invite_link(code),
        ..Form::default()
    };
    show_form(ctx, form);
}

fn show_form(ctx: &egui::Context, form: Form) {
    overlays::opened(ctx);
    state::with(ctx, |s| s.dialog = Some(Dialog::Join(Box::new(form))));
}

/// A server's picture between the dialog and its place on the rail.
pub(super) fn journey(server: Uuid) -> Id {
    Id::unique(("joined-server", server))
}

/// An answer that says the link itself is no good, not that asking failed.
fn dead(code: &str) -> bool {
    matches!(
        code,
        "not_found" | "invite_invalid" | "banned" | "server_blocked"
    )
}

/// Why the link leads nowhere, for under the field. A ban says why, and
/// that a new link would not help (GEL-118).
fn dead_text(failure: &Failure) -> String {
    match failure.code.as_str() {
        "not_found" => auth::invite_not_found().to_owned(),
        "banned" => {
            let reason = failure.ban_reason.as_deref().map(auth::measure_reason);
            let said = failure_message(failure, chrono::Utc::now());
            [Some(said), reason, Some(auth::invite_banned_lift().into())]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => failure_message(failure, chrono::Utc::now()),
    }
}

impl Invite {
    fn new(code: String) -> Self {
        Self {
            code,
            load: None,
            preview: None,
            join: None,
            refused: None,
            message: RequestMessage::default(),
            send: None,
            withdraw: None,
            requests: 0,
        }
    }

    fn load(&mut self, app: &AppCtx) {
        let (http, code) = (app.client.http().clone(), self.code.clone());
        self.load = Some(Pending::spawn(app.client, async move {
            http.invite_preview(&code).await
        }));
    }

    fn server(&self) -> Option<&InvitePreview> {
        self.preview.as_ref()?.as_ref().ok()
    }

    /// The account's request as the server just answered, without waiting
    /// for the preview to say so.
    fn requested(&mut self, ctx: &egui::Context, request: Option<RequestState>) {
        if let Some(Ok(preview)) = &mut self.preview
            && let Some(approval) = &mut preview.approval
        {
            approval.request = request;
        }
        requests_changed(ctx);
    }

    /// Takes the answers that came in; the server once it is joined.
    fn settle(&mut self, ctx: &egui::Context, app: &mut AppCtx) -> Option<Uuid> {
        let requests = requests_version(ctx);
        if self.load.is_none() && (self.preview.is_none() || self.requests != requests) {
            self.requests = requests;
            self.load(app);
        }
        if let Some(result) = poll(&mut self.load) {
            let result = result.map_err(|e| Failure::from_api(&e));
            // A failed refresh leaves what is shown, unless the link is dead.
            let refreshing = self.server().is_some();
            if !matches!(&result, Err(f) if refreshing && !dead(&f.code)) {
                self.preview = Some(result);
            }
        }
        match poll(&mut self.send) {
            Some(Ok(answer)) => self.requested(ctx, Some(answer.request)),
            Some(Err(error)) => {
                self.message.refused(&error);
                // Declined, let in or banned meanwhile: the preview says so.
                self.load(app);
            }
            None => {}
        }
        match poll(&mut self.withdraw) {
            Some(Ok(())) => self.requested(ctx, None),
            Some(Err(error)) => {
                app.toasts.api_error(&error);
                self.load(app);
            }
            None => {}
        }
        match poll(&mut self.join) {
            Some(Ok(server)) => return Some(server.id),
            Some(Err(error)) => {
                let failure = Failure::from_api(&error);
                if dead(&failure.code) {
                    self.preview = Some(Err(failure));
                } else {
                    // The approval was switched on since: the preview has
                    // the form.
                    if failure.code == "join_request_required" {
                        self.load(app);
                    }
                    self.refused = Some(failure);
                }
            }
            None => {}
        }
        None
    }

    fn main(&self) -> Main {
        match &self.preview {
            None => Main::Join,
            Some(Err(failure)) if dead(&failure.code) => Main::Join,
            Some(Err(_)) => Main::Retry,
            Some(Ok(preview)) if preview.member => Main::Open(preview.server.id),
            Some(Ok(preview)) => match &preview.approval {
                None => Main::Join,
                Some(InviteApproval { request, .. }) => match request {
                    None => Main::Ask,
                    Some(RequestState::Pending) => Main::Withdraw(preview.server.id),
                    Some(RequestState::Declined) => Main::Nothing,
                },
            },
        }
    }

    /// The label while the main button's request runs.
    fn busy(&self) -> Option<&'static str> {
        if self.join.is_some() {
            Some(auth::invite_joining())
        } else if self.send.is_some() {
            Some(discovery::request_sending())
        } else if self.withdraw.is_some() {
            Some(discovery::actions_withdraw())
        } else if self.load.is_some() && self.server().is_none() {
            Some(common::loading())
        } else {
            None
        }
    }

    fn join(&mut self, app: &AppCtx) {
        self.refused = None;
        let (http, code) = (app.client.http().clone(), self.code.clone());
        self.join = Some(Pending::spawn(app.client, async move {
            http.join_invite(&code).await
        }));
    }

    /// Whether the server wants a message with the request.
    fn message_required(&self) -> bool {
        self.server()
            .and_then(|p| p.approval.as_ref())
            .is_some_and(|a| a.message_required)
    }

    /// Whether the message the server wants is there.
    fn asked_for(&self) -> bool {
        self.message.there(self.message_required())
    }

    fn ask(&mut self, app: &AppCtx) {
        let required = self.message_required();
        if self.message.errors.cooldown() == 0
            && let Some(message) = self.message.checked(required)
        {
            let (http, code) = (app.client.http().clone(), self.code.clone());
            self.send = Some(Pending::spawn(app.client, async move {
                http.request_invite(&code, &message).await
            }));
        }
    }

    fn withdraw(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.withdraw = Some(Pending::spawn(app.client, async move {
            http.withdraw_request(server).await
        }));
    }
}

/// The dialog; false once it closes.
pub(super) fn dialog(ui: &mut Ui, app: &mut AppCtx, form: &mut Form) -> bool {
    let ctx = ui.ctx().clone();
    let linked = dialogs::read_link(app.client.http(), &form.typed);
    match &linked {
        Ok(Linked::Invite(code)) if form.invite.as_ref().is_none_or(|i| i.code != *code) => {
            form.invite = Some(Invite::new(code.clone()));
        }
        Ok(Linked::Invite(_)) => {}
        _ => form.invite = None,
    }
    let joined = match &mut form.invite {
        Some(invite) => invite.settle(&ctx, app),
        None => None,
    };
    if let Some(server) = joined {
        if let Some(from) = ctx.data(|d| d.get_temp::<Rect>(tile_id())) {
            travel::leave(&ctx, journey(server), from);
        }
        app.nav.navigate(&format!("/s/{server}"));
        return false;
    }
    if let Some(preview) = form.invite.as_ref().and_then(Invite::server) {
        form.shown = Some(preview.clone());
    }
    let main = match (&linked, &form.invite) {
        (_, Some(invite)) => invite.main(),
        (Ok(template), None) => Main::Next(template.clone()),
        (Err(_), None) => Main::Join,
    };
    let busy = form.invite.as_ref().and_then(Invite::busy);
    let cooldown = match (&main, &form.invite) {
        (Main::Ask, Some(invite)) => invite.message.errors.cooldown(),
        _ => 0,
    };

    let started = form.invite.as_ref().is_some_and(|i| i.message.started());
    let mut close = false;
    let output = Modal::new("add-server", servers::join_title())
        .step(1)
        .dirty(started)
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let submitted = body(ui, app, form, &linked, &mut close);
                let there = match (&main, &form.invite) {
                    (Main::Ask, Some(invite)) => invite.asked_for(),
                    _ => filled(&[&form.typed]),
                };
                let mut pressed = footer(ui, &main, there, busy, cooldown, form.chosen);
                pressed.main |= submitted;
                pressed
            },
            None,
        );
    let pressed = output.inner;
    if pressed.back {
        dialogs::open_add(&ctx);
        return false;
    }
    if pressed.main && busy.is_none() {
        close |= act(app, form, main, linked);
    }
    close |= pressed.cancel;
    !(close || output.close_requested)
}

/// Where the server's picture is in the dialog, for its way to the rail.
fn tile_id() -> Id {
    Id::unique("join-tile")
}

/// The field, then its server; true when Enter asks for the main button.
fn body(
    ui: &mut Ui,
    app: &mut AppCtx,
    form: &mut Form,
    linked: &Result<Linked, InviteError>,
    close: &mut bool,
) -> bool {
    let dead_link = match &form.invite {
        Some(invite) => match &invite.preview {
            Some(Err(failure)) => Some(if dead(&failure.code) {
                dead_text(failure)
            } else {
                failure_message(failure, chrono::Utc::now())
            }),
            _ => None,
        },
        None => None,
    };
    let error = form.error.as_ref().map(|e| e.message().to_owned());
    let error = dead_link.or(error);
    let field = TextField::new("join-invite", &mut form.typed)
        .label(servers::join_input_label())
        .autofocus(true)
        .error(error.as_deref())
        .show(ui);
    let mut submit = field.submitted;
    if field.response.changed() {
        form.error = None;
    }
    if let (Some(_), Err(InviteError::Foreign(Some(foreign)))) = (&form.error, linked) {
        ui.add_space(space::S3);
        let label = servers::join_open_foreign(&foreign.host);
        let button = Button::new(&label)
            .external()
            .max_width(ui.available_width());
        if ui.add(button).clicked() {
            crate::platform::open_link(ui.ctx(), &foreign.url);
        }
    }
    let open = form.invite.as_ref().is_some_and(|i| i.server().is_some());
    if !open {
        ui.add_space(space::S3);
        *close |= dialogs::discover_link(ui, app);
    }
    let Form { invite, shown, .. } = form;
    // The dialog's own height makes the room for it.
    let there = motion::presence(ui.ctx(), "join-preview", open);
    if let Some(preview) = shown.as_ref().filter(|_| there > 0.0) {
        ui.scope(|ui| {
            ui.multiply_opacity(there);
            ui.add_space(space::S4);
            server(ui, app, preview);
            if let Some(invite) = invite.as_mut().filter(|_| open) {
                submit |= question(ui, invite, preview);
            }
        });
    }
    submit
}

/// Its picture, name, description and how many are there.
fn server(ui: &mut Ui, app: &AppCtx, preview: &InvitePreview) {
    let c = Theme::of(ui.ctx()).c;
    let server = &preview.server;
    let width = ui.available_width() - TILE - space::S3;
    let name = Block::wrapped(ui, &server.name, text::TITLE_SM, c.text, width);
    let about = server
        .description
        .as_deref()
        .filter(|d| !d.is_empty())
        .map(|d| Block::wrapped(ui, d, text::BODY, c.text, width));
    let people = auth::invite_members(server.member_count.max(0).unsigned_abs());
    let count = Block::single(ui, &people, text::META, c.muted);
    let about_h = about.as_ref().map_or(0.0, |b| b.height() + space::S1 / 2.0);
    let height = name.height() + about_h + space::S1 / 2.0 + count.height();
    let size = vec2(ui.available_width(), height.max(TILE));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let tile = Rect::from_min_size(rect.min, Vec2::splat(TILE));
    let icon = server.icon_url.as_deref();
    invite_card::paint_tile(ui, app.images, tile, server.id, &server.name, icon);
    ui.data_mut(|d| d.insert_temp(tile_id(), tile));
    let x = tile.right() + space::S3;
    let mut y = rect.center().y - height / 2.0;
    let lines = [
        (Some(&name), server.name.as_str()),
        (
            about.as_ref(),
            server.description.as_deref().unwrap_or_default(),
        ),
        (Some(&count), people.as_str()),
    ];
    for (i, (block, said)) in lines.into_iter().enumerate() {
        let Some(block) = block else { continue };
        let at = Rect::from_min_size(pos2(x, y), block.size());
        block.paint(ui.painter(), at.min);
        let read = ui.interact(at, Id::unique(("join-server", i)), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, said);
        y = at.bottom() + space::S1 / 2.0;
    }
}

/// What the server asks before it lets someone in, how a request stands and
/// why joining failed; true when Enter sends the message.
fn question(ui: &mut Ui, invite: &mut Invite, preview: &InvitePreview) -> bool {
    let theme = Theme::of(ui.ctx());
    if preview.member {
        return false;
    }
    if let Some(failure) = &invite.refused {
        ui.add_space(space::S4);
        let message = failure_message(failure, chrono::Utc::now());
        ui.add(
            FormError::new(&message)
                .on(theme.c.panel)
                .reference(shown_reference(failure)),
        );
    }
    let Some(approval) = &preview.approval else {
        return false;
    };
    ui.add_space(space::S4);
    let note = |ui: &mut Ui, line: &str| {
        let shown = text::label(ui, line, text::BODY, theme.c.text);
        crate::widgets::announce(&shown, egui::Role::Label, line);
    };
    match approval.request {
        Some(RequestState::Pending) => note(ui, auth::invite_requested()),
        Some(RequestState::Declined) => {
            let declined = discovery::actions_declined();
            match approval.retry_at {
                Some(at) => {
                    let again = discovery::actions_declined_until(&format_day(at));
                    note(ui, &format!("{declined}. {again}"));
                }
                None => note(ui, declined),
            }
        }
        None => {
            note(ui, auth::invite_needs_approval());
            ui.add_space(space::S3);
            let prompt = approval.request_prompt.as_deref();
            let sent = invite
                .message
                .field(ui, prompt, approval.message_required, false);
            if let Some(message) = &invite.message.errors.form {
                ui.add_space(space::S3);
                ui.add(
                    FormError::new(message)
                        .on(theme.c.panel)
                        .reference(invite.message.errors.reference.as_deref()),
                );
            }
            return sent;
        }
    }
    false
}

/// What was pressed in the footer.
struct Pressed {
    main: bool,
    cancel: bool,
    back: bool,
}

/// The dialog's buttons: the one for `main`, which waits until what it
/// needs is `there`, "Abbrechen" and, where the
/// dialog was `chosen` in "Server hinzufügen", the way back there.
fn footer(
    ui: &mut Ui,
    main: &Main,
    there: bool,
    busy: Option<&str>,
    cooldown: u64,
    chosen: bool,
) -> Pressed {
    let label = match main {
        Main::Join => auth::invite_join(),
        Main::Next(_) => common::next(),
        Main::Retry => common::try_again(),
        Main::Open(_) => auth::invite_to_server(),
        Main::Ask => discovery::actions_request(),
        Main::Withdraw(_) => discovery::actions_withdraw(),
        // Declined: there is nothing to do but leave.
        Main::Nothing => return without_main(ui, chosen),
    };
    let waiting;
    let button = if cooldown > 0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
        waiting = gelabber_i18n::app::submit_cooldown(cooldown);
        Button::new(&waiting).disabled(true)
    } else {
        Button::new(label).needs(there).pending(busy)
    };
    let button = match main {
        Main::Withdraw(_) => button,
        _ => button.primary(),
    };
    let pressed = modal::buttons(ui, button, chosen.then(back));
    Pressed {
        main: pressed.main.clicked(),
        cancel: pressed.cancel.clicked(),
        back: pressed.side.is_some_and(|back| back.clicked()),
    }
}

fn back<'a>() -> Button<'a> {
    Button::new(common::back()).ghost()
}

fn without_main(ui: &mut Ui, chosen: bool) -> Pressed {
    modal::footer(ui, |ui| Pressed {
        main: false,
        cancel: ui.add(Button::new(common::close())).clicked(),
        back: chosen && modal::side(ui, back()).clicked(),
    })
}

/// Does what the main button says; true when the dialog is done.
fn act(app: &mut AppCtx, form: &mut Form, main: Main, linked: Result<Linked, InviteError>) -> bool {
    match (main, &mut form.invite) {
        (Main::Next(template), _) => {
            app.nav.navigate(&template.path());
            return true;
        }
        (Main::Open(server), _) => {
            app.nav.navigate(&format!("/s/{server}"));
            return true;
        }
        (Main::Join, Some(invite)) if invite.server().is_some() => invite.join(app),
        // A dead link says so under the field already.
        (Main::Join, _) => form.error = linked.err(),
        (Main::Retry, Some(invite)) => invite.load(app),
        (Main::Ask, Some(invite)) => invite.ask(app),
        (Main::Withdraw(server), Some(invite)) => invite.withdraw(app, server),
        (Main::Retry | Main::Ask | Main::Withdraw(_) | Main::Nothing, _) => {}
    }
    false
}
