//! Bots (GEL-292; web pages/ServerBots.tsx): creating a bot, its name,
//! picture and roles, a new token, and deleting it. A token shows once, in
//! the dialog of the call that made it.

use egui::{Id, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Bot, BotToken, Member, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::{Load, list_top, medium_date, medium_date_time, roles, row_frame};
use crate::app::AppCtx;
use crate::bot_label::BotLabel;
use crate::icons::Icon;
use crate::platform::update::REPOSITORY;
use crate::rules::{Failure, FormErrors, failure_message, field_message, validate_name};
use crate::screens::settings::controls::{self, Confirm, ImageEvent, ImageFlow, Status};
use crate::screens::settings::me;
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::crop::CropTarget;
use crate::widgets::{
    Avatar, AvatarSize, Button, ButtonVariant, FormError, IconButton, InlineStatus, Link, Modal,
    TextField, copy_button,
};

/// How many a server may have.
const BOTS_MAX: usize = 10;

/// The keys of the questions before a bot's token ends.
const NEW_TOKEN: &str = "server-bot-token";
const DELETE: &str = "server-bot-delete";

/// The section's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Bots {
    list: Option<Vec<Bot>>,
    load: Load<Vec<Bot>>,
    /// The last answer to the list was an error.
    failed: bool,
    status: Status,
    /// The bot the open question is about.
    asking: Option<Uuid>,
    /// A new token on its way, and the name of its bot.
    token: Option<(String, Pending<Result<BotToken, ApiError>>)>,
    deleting: Load<()>,
    dialog: Option<Dialog>,
    secret: Option<Secret>,
}

/// Whether the server knows bots: each member row says whether it is one.
/// A v0.31 server's do not (remove in v0.33).
pub(super) fn known(detail: &ServerDetail) -> bool {
    detail.members.iter().any(|m| m.bot.is_some())
}

/// Whether the actor may change a bot: one without roles, or one they
/// outrank (web `mayChangeBot`).
fn may_change(app: &AppCtx, detail: &ServerDetail, bot: &Member) -> bool {
    bot.role_ids.is_empty()
        || me(app)
            .is_some_and(|me| gelabber_client::rank::outranks_member(me.id, bot.user_id, detail))
}

impl Bots {
    fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            http.bots(server).await
        }));
    }

    /// Reads the list once the section shows, and takes up what the
    /// questions and the server answered.
    pub(super) fn poll(&mut self, ui: &Ui, app: &AppCtx, server: Uuid, shown: bool) {
        if !shown {
            return;
        }
        if self.list.is_none() && self.load.is_none() && !self.failed {
            self.reload(app, server);
        }
        match poll(&mut self.load) {
            Some(Ok(list)) => {
                self.failed = false;
                self.list = Some(list);
            }
            Some(Err(_)) => self.failed = true,
            None => {}
        }
        for key in [NEW_TOKEN, DELETE] {
            if let Some(answer) = controls::answer(ui.ctx(), key)
                && let Some(bot) = self.asking.take()
                && answer
            {
                self.confirmed(app, server, key, bot);
            }
        }
        if let Some((name, pending)) = self.token.take() {
            match pending.take() {
                None => self.token = Some((name, pending)),
                Some(Ok(made)) => {
                    self.secret = Some(Secret::new(name, made));
                    self.reload(app, server);
                }
                Some(Err(e)) if e.code() == "permission_not_held" => {
                    self.status.error(ui, texts::bots_token_refused());
                }
                Some(Err(e)) => self.refused(ui, &e),
            }
        }
        match poll(&mut self.deleting) {
            Some(Ok(())) => {
                self.reload(app, server);
                app.client.refresh_server(server);
            }
            Some(Err(e)) => self.refused(ui, &e),
            None => {}
        }
    }

    fn confirmed(&mut self, app: &AppCtx, server: Uuid, key: &str, bot: Uuid) {
        self.status.clear();
        let http = app.client.http().clone();
        if key == DELETE {
            self.deleting = Some(Pending::spawn(app.client, async move {
                http.delete_bot(server, bot).await
            }));
            return;
        }
        let Some(name) = self.bot(bot).map(|b| b.name.clone()) else {
            return;
        };
        let made = Pending::spawn(
            app.client,
            async move { http.new_bot_token(server, bot).await },
        );
        self.token = Some((name, made));
    }

    fn refused(&mut self, ui: &Ui, error: &ApiError) {
        let failure = Failure::from_api(error);
        self.status
            .error(ui, failure_message(&failure, chrono::Utc::now()));
    }

    fn bot(&self, id: Uuid) -> Option<&Bot> {
        self.list.as_ref()?.iter().find(|b| b.user_id == id)
    }

    /// The open dialog: a name, or a token just made.
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
        if let Some(mut dialog) = self.dialog.take() {
            // The bot as the list has it now; deleted meanwhile, it closes.
            let bot = dialog.bot.and_then(|id| self.bot(id).cloned());
            if dialog.bot.is_none() || bot.is_some() {
                match dialog.show(ctx, app, server, bot.as_ref()) {
                    Next::Stay => self.dialog = Some(dialog),
                    Next::Changed => {
                        self.reload(app, server);
                        app.client.refresh_server(server);
                        self.dialog = Some(dialog);
                    }
                    Next::Done(made) => {
                        self.secret = made.map(|made| Secret::new(dialog.name, made));
                        self.reload(app, server);
                        app.client.refresh_server(server);
                    }
                    Next::Close => {}
                }
            }
        }
        if let Some(secret) = &mut self.secret
            && !secret.show(ctx)
        {
            self.secret = None;
        }
    }
}

/// True when "Rollen verwalten" of a row's picker asks for Rollen.
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut Bots,
    chips: &mut roles::Roles,
    detail: &ServerDetail,
) -> bool {
    let Some(list) = s.list.clone() else {
        if !s.failed {
            controls::hint(ui, texts::bots_loading());
        } else if crate::widgets::load_error(ui, texts::bots_load_failed(), s.load.is_some()) {
            s.reload(app, detail.server.id);
        }
        return false;
    };
    let full = list.len() >= BOTS_MAX;
    controls::row(ui, 12.0, 36.0, |ui| {
        let create = Button::new(texts::bots_create()).small().disabled(full);
        if ui.add(create).clicked() {
            s.status.clear();
            s.dialog = Some(Dialog::new(None));
        }
        let said = if full {
            texts::bots_full().to_owned()
        } else {
            texts::bots_count(list.len(), BOTS_MAX)
        };
        let muted = Theme::of(ui.ctx()).c.muted;
        let block = Block::single(ui, &said, controls::HINT, muted);
        let (rect, read) = ui.allocate_exact_size(block.size(), Sense::hover());
        block.paint(ui.painter(), rect.min);
        crate::widgets::announce(&read, egui::Role::Label, &said);
        let docs = Link::new(texts::bots_docs())
            .style(controls::HINT)
            .external();
        if ui.add(docs).clicked() {
            let url = format!("{REPOSITORY}/blob/main/docs/native/bot-api.md");
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    });
    if let Some((m, t)) = s.status.current(ui) {
        ui.add_space(space::S2);
        ui.add(InlineStatus::new(Some(&m), t));
    }
    ui.add_space(14.0);
    if list.is_empty() {
        controls::hint(ui, texts::bots_empty());
        return false;
    }
    list_top(ui);
    let mut manage = false;
    for bot in &list {
        manage |= row(ui, app, s, chips, detail, bot);
    }
    manage
}

/// The picture, the name over who created the bot and when its token was
/// used, its roles, and the buttons for who may change it.
fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut Bots,
    chips: &mut roles::Roles,
    detail: &ServerDetail,
    bot: &Bot,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let rect = row_frame(ui);
    let middle = rect.top() + 27.5;
    let picture = Rect::from_min_size(pos2(rect.left(), middle - 16.0), Vec2::splat(32.0));
    Avatar::new(Some(bot.user_id), &bot.name)
        .image(bot.avatar_url.as_deref(), app.images)
        .paint(ui, picture);

    // Absent for a moment after creating it: the server's event brings it.
    let member = detail.members.iter().find(|m| m.user_id == bot.user_id);
    let may_change = member.is_none_or(|m| may_change(app, detail, m));
    let mut right = rect.right();
    if may_change {
        let width = 3.0 * control::SM + 2.0 * 8.0;
        let place = Rect::from_min_size(
            pos2(right - width, middle - control::SM / 2.0),
            vec2(width, control::SM),
        );
        buttons(ui, s, bot, place);
        right = place.left() - 12.0;
    }
    let mut manage = false;
    if let Some(member) = member {
        let plus = Rect::from_min_size(pos2(right - 24.0, middle - 12.0), Vec2::splat(24.0));
        manage = matches!(
            roles::picker(
                ui,
                app,
                chips,
                detail,
                (roles::PickerAt::Bots, member),
                plus
            ),
            roles::Picked::Manage
        );
        right = plus.left() - 12.0;
        // From the right, as many as leave the name its room.
        let least = picture.right() + 12.0 + 160.0;
        for (name, color) in roles::held(chips, detail, member).iter().rev() {
            let width = roles::chip_width(ui, name, *color);
            if right - width < least {
                break;
            }
            let chip = Rect::from_min_size(pos2(right - width, middle - 12.0), vec2(width, 24.0));
            roles::chip(ui, chip, name, *color);
            right = chip.left() - 8.0;
        }
        right -= 4.0;
    }

    let left = picture.right() + 12.0;
    let room = (right - left).max(0.0);
    let created = texts::bots_created(
        bot.created_by.as_ref().map(|by| by.name.as_str()),
        &medium_date(bot.created_at),
    );
    let used = bot.last_used_at.map_or_else(
        || texts::bots_unused().to_owned(),
        |at| texts::bots_used(&medium_date_time(at)),
    );
    let about = format!("{created} · {used}");
    let label = BotLabel::of(ui, true);
    let label_w = crate::bot_label::width(label.as_ref());
    let name = line(ui, &bot.name, text::UI, c.text, (room - label_w).max(0.0));
    let hint = line(ui, &about, controls::HINT, c.muted, room);
    let y = middle - (name.height() + 2.0 + hint.height()) / 2.0;
    name.paint(ui.painter(), pos2(left, y));
    if let Some(label) = &label {
        label.paint(ui, pos2(left + name.width(), y + name.height() / 2.0));
    }
    hint.paint(ui.painter(), pos2(left, y + name.height() + 2.0));
    let read = ui.interact(
        Rect::from_min_size(pos2(left, rect.top()), vec2(room, 55.0)),
        ui.make_persistent_id(("server-bot", bot.user_id)),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, &format!("{} {about}", bot.name));
    if hint.width() >= room - 1.0 {
        read.on_hover_text(&about);
    }
    manage
}

/// "Bearbeiten", "Neues Token" and "Löschen" of a row.
fn buttons(ui: &mut Ui, s: &mut Bots, bot: &Bot, place: Rect) {
    let busy = s.token.is_some() || s.deleting.is_some();
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    controls::place(ui, UiBuilder::new().max_rect(place).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let button = |ui: &mut Ui, icon, label: &str| {
            let button = IconButton::new(icon, label)
                .size(control::SM)
                .disabled(busy);
            ui.add(button).clicked()
        };
        if button(ui, Icon::Pencil, &texts::bots_edit_label(&bot.name)) {
            s.status.clear();
            s.dialog = Some(Dialog::new(Some(bot)));
        }
        let mut ask = |ui: &Ui, key, title: &str, message, confirm| {
            s.asking = Some(bot.user_id);
            controls::ask(
                ui.ctx(),
                Confirm::danger(key, format!("{title}?"), Some(message), confirm),
            );
        };
        let label = texts::bots_token_label(&bot.name);
        if button(ui, Icon::Key, &label) {
            let confirm = texts::bots_token_confirm();
            ask(ui, NEW_TOKEN, &label, texts::bots_token_message(), confirm);
        }
        let label = texts::bots_delete_label(&bot.name);
        if button(ui, Icon::Trash, &label) {
            ask(
                ui,
                DELETE,
                &label,
                texts::bots_delete_message(),
                common::delete(),
            );
        }
    });
}

/// What a frame of the name dialog leads to.
enum Next {
    Stay,
    /// The picture changed; the dialog stays.
    Changed,
    /// The name is saved; a new bot's token comes with it.
    Done(Option<BotToken>),
    Close,
}

/// The dialog of a new bot's name, or of a bot's name and picture.
struct Dialog {
    /// The bot to change; `None` creates one.
    bot: Option<Uuid>,
    name: String,
    errors: FormErrors,
    /// The token of a new bot; a renamed one has none to show.
    saving: Load<Option<BotToken>>,
    image: Option<ImageFlow>,
    picture: Load<Bot>,
}

impl Dialog {
    fn new(bot: Option<&Bot>) -> Self {
        Self {
            bot: bot.map(|b| b.user_id),
            name: bot.map(|b| b.name.clone()).unwrap_or_default(),
            errors: FormErrors::default(),
            saving: None,
            image: None,
            picture: None,
        }
    }

    fn show(
        &mut self,
        ctx: &egui::Context,
        app: &mut AppCtx,
        server: Uuid,
        bot: Option<&Bot>,
    ) -> Next {
        match poll(&mut self.saving) {
            Some(Ok(made)) => return Next::Done(made),
            Some(Err(e)) => self.errors.from_failure(&Failure::from_api(&e), &["name"]),
            None => {}
        }
        match poll(&mut self.picture) {
            Some(Ok(_)) => return Next::Changed,
            Some(Err(e)) => self.errors.from_failure(&Failure::from_api(&e), &["name"]),
            None => {}
        }
        if let Some(bot) = bot {
            self.follow_image(ctx, app, server, bot.user_id);
        }
        let pending = self.saving.is_some();
        let (title, submit, waiting) = match bot {
            None => (
                texts::bots_create(),
                texts::bots_create(),
                texts::bots_creating(),
            ),
            Some(_) => (texts::bots_edit(), common::save(), texts::general_saving()),
        };
        let output = Modal::new(("server-bot", server), title)
            .covered(self.image.is_some())
            .show(
                ctx,
                |ui| {
                    if let Some(bot) = bot {
                        self.picture_row(ui, app, server, bot);
                        ui.add_space(space::S5);
                    }
                    let field = TextField::new("server-bot-name", &mut self.name)
                        .label(texts::bots_name_label())
                        .autofocus(true)
                        .error(self.errors.field("name"))
                        .show(ui);
                    if field.response.changed() {
                        self.errors.clear_field("name");
                    }
                    if self.errors.focus.take().is_some() {
                        field.response.request_focus();
                    }
                    ui.add_space(space::S5);
                    if let Some(message) = &self.errors.form {
                        ui.add(
                            FormError::new(message)
                                .on(Theme::of(ui.ctx()).c.elevated)
                                .reference(self.errors.reference.as_deref()),
                        );
                        ui.add_space(space::S5);
                    }
                    controls::row(ui, 12.0, 36.0, |ui| {
                        let submit = Button::new(submit)
                            .primary()
                            .pending(pending.then_some(waiting));
                        let submitted = ui.add(submit).clicked() || field.submitted;
                        let cancel = Button::new(common::cancel()).ghost();
                        (submitted, ui.add(cancel).clicked())
                    })
                },
                None,
            );
        let (submitted, cancelled) = output.inner;
        if cancelled || output.close_requested {
            return Next::Close;
        }
        if submitted && !pending {
            self.submit(app, server);
        }
        Next::Stay
    }

    fn submit(&mut self, app: &AppCtx, server: Uuid) {
        if let Some(code) = validate_name(&self.name) {
            self.errors
                .set_fields(vec![("name", field_message("name", code))]);
            return;
        }
        self.name = self.name.trim().to_owned();
        let (http, name, bot) = (app.client.http().clone(), self.name.clone(), self.bot);
        self.saving = Some(Pending::spawn(app.client, async move {
            match bot {
                None => http.create_bot(server, &name).await.map(Some),
                Some(bot) => http.rename_bot(server, bot, &name).await.map(|_| None),
            }
        }));
    }

    /// The picked file through the crop dialog to the server.
    fn follow_image(&mut self, ctx: &egui::Context, app: &AppCtx, server: Uuid, bot: Uuid) {
        let Some(flow) = self.image.take() else {
            return;
        };
        let (next, event) = flow.step(ctx);
        self.image = next;
        match event {
            Some(ImageEvent::Ready(data, kind)) => {
                let http = app.client.http().clone();
                self.picture = Some(Pending::spawn(app.client, async move {
                    http.upload_bot_picture(server, bot, kind, data).await
                }));
            }
            Some(ImageEvent::Failed(message)) => {
                self.errors = FormErrors {
                    form: Some(message),
                    ..FormErrors::default()
                };
            }
            Some(ImageEvent::Applied) | None => {}
        }
    }

    /// The picture, "Bild hochladen", and "Entfernen" once there is one.
    fn picture_row(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid, bot: &Bot) {
        controls::row(ui, 16.0, 64.0, |ui| {
            let (place, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
            Avatar::new(Some(bot.user_id), &bot.name)
                .image(bot.avatar_url.as_deref(), app.images)
                .size(AvatarSize::Lg)
                .paint(ui, place);
            let busy = self.picture.is_some() || self.image.is_some();
            let upload = Button::new(texts::bots_picture_upload())
                .small()
                .pending(busy.then_some(texts::icon_uploading()));
            if ui.add(upload).clicked() && !busy {
                self.errors = FormErrors::default();
                let label = texts::bots_picture_pick();
                self.image = Some(ImageFlow::pick(ui.ctx(), label, CropTarget::AVATAR));
            }
            if bot.avatar_url.is_some() {
                let remove = Button::new(common::remove()).small().ghost().disabled(busy);
                if ui.add(remove).clicked() {
                    self.errors = FormErrors::default();
                    let (http, bot) = (app.client.http().clone(), bot.user_id);
                    self.picture = Some(Pending::spawn(app.client, async move {
                        http.remove_bot_picture(server, bot).await
                    }));
                }
            }
        });
    }
}

/// The one time a token shows. Closing it uncopied asks first.
struct Secret {
    name: String,
    token: String,
    copied: bool,
}

impl Secret {
    fn new(name: String, made: BotToken) -> Self {
        Self {
            name,
            token: made.token,
            copied: false,
        }
    }

    /// Draws the dialog; false once it closes.
    fn show(&mut self, ctx: &egui::Context) -> bool {
        let title = texts::bots_secret_title(&self.name);
        let output = Modal::new("server-bot-secret", &title)
            .dirty(!self.copied)
            .show(
                ctx,
                |ui| {
                    let c = Theme::of(ui.ctx()).c;
                    let width = ui.available_width();
                    let lead = texts::bots_secret_lead();
                    let rect = controls::paragraph(ui, lead, text::BODY, c.text, width);
                    let read = ui.interact(rect, Id::unique("server-bot-lead"), Sense::hover());
                    crate::widgets::announce(&read, egui::Role::Label, lead);
                    ui.add_space(space::S5);
                    // Typing changes a copy: the token stays as it is, to
                    // select and copy.
                    let mut shown = self.token.clone();
                    TextField::new("server-bot-secret", &mut shown)
                        .label(texts::bots_secret_field())
                        .show(ui);
                    ui.add_space(space::S5);
                    controls::row(ui, 12.0, 36.0, |ui| {
                        let copy = texts::bots_secret_copy();
                        self.copied |= copy_button(ui, copy, &self.token, ButtonVariant::Secondary);
                        let done = Button::new(texts::bots_secret_done()).primary();
                        ui.add(done).clicked()
                    })
                },
                None,
            );
        !(output.inner || output.close_requested)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, LENA, Reply, click, click_last, click_node, id_of, launcher, wait_for,
        wait_for_label, wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use crate::setup::Launcher;

    const WETTER: &str = "00000000-0000-4000-8000-0000000000b9";
    const ABOUT: &str = "Erstellt von Lena am 01.12.2026 · Token noch nicht benutzt";

    fn bot(id: &str, name: &str) -> Value {
        json!({
            "user_id": id, "name": name, "avatar_url": null,
            "created_by": {"id": LENA, "name": "Lena"},
            "created_at": "2026-12-01T12:00:00Z", "last_used_at": null
        })
    }

    /// Requests with their bodies.
    type Sent = Arc<Mutex<Vec<(String, String)>>>;

    fn sent_to(sent: &Sent, line: &str) -> Option<Value> {
        let sent = sent.lock();
        let (_, body) = sent.iter().find(|(l, _)| l == line)?;
        Some(serde_json::from_str(body).unwrap_or(Value::Null))
    }

    /// Wohnzimmer with `bots` as members and in the list, which follows what
    /// the app writes.
    fn api(sent: &Sent, bots: Vec<Value>) -> FakeApi {
        let (sent, bots) = (sent.clone(), Arc::new(Mutex::new(bots)));
        FakeApi::start(true, move |method, path, body| {
            let all = format!("/servers/{HOME}/bots");
            if let Some(rest) = path.strip_prefix(&all) {
                if method != "GET" {
                    let line = format!("{method} {path}");
                    sent.lock().push((line, body.to_owned()));
                }
                let mut bots = bots.lock();
                let name = || -> Value {
                    serde_json::from_str::<Value>(body).expect("a body")["name"].clone()
                };
                return Some(match (method, rest) {
                    ("GET", "") => Reply::json(json!(*bots)),
                    ("POST", "") => {
                        let mut made = bot(WETTER, name().as_str().expect("a name"));
                        bots.push(made.clone());
                        made["token"] = "erstes-geheimnis".into();
                        Reply::status(201, made)
                    }
                    ("PATCH", _) => {
                        bots[0]["name"] = name();
                        Reply::json(bots[0].clone())
                    }
                    ("DELETE", _) => {
                        bots.clear();
                        Reply::status(204, Value::Null)
                    }
                    ("POST", _) => Reply::json(json!({"token": "zweites-geheimnis"})),
                    _ => return None,
                });
            }
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", format!("/servers/{HOME}").as_str()) {
                let members = reply.body["members"].as_array_mut()?;
                members[0]["bot"] = false.into();
                members.extend(bots.lock().iter().map(|b| {
                    json!({
                        "user_id": b["user_id"], "name": b["name"], "username": "bot",
                        "deactivated": false, "avatar_url": null, "bot": true,
                        "joined_at": "2026-12-01T12:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null,
                        "role": "member", "role_ids": []
                    })
                }));
            }
            Some(reply)
        })
    }

    fn settings() -> String {
        format!("/s/{HOME}/settings")
    }

    /// The token's field, while its dialog shows.
    fn token(h: &Harness<'_, Launcher>) -> Option<String> {
        h.query_by_role_and_label(Role::TextInput, "Token")
            .and_then(|n| n.accesskit_node().value())
    }

    /// Scrolls to the button first: Bots is far down the page.
    fn click_far(harness: &mut Harness<'_, Launcher>, label: &str) {
        harness.get_by_label(label).scroll_to_me();
        harness.run_steps(4);
        click(harness, label);
    }

    /// The new bot's token shows until "Fertig", and never again.
    #[test]
    fn a_new_bots_token_shows_once() {
        let _config = TempConfig::new("server-bots-create");
        let sent: Sent = Arc::default();
        let api = api(&sent, Vec::new());
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "0 von 10");
        click_far(&mut harness, "Bot erstellen");
        wait_for(&mut harness, "the name's field", |h| {
            h.query_all_by_label("Name")
                .any(|n| n.accesskit_node().is_focused())
        });
        harness.event(egui::Event::Text("Wetter".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the token", |h| {
            token(h).as_deref() == Some("erstes-geheimnis")
        });
        harness.get_by_label("Token von Wetter");
        assert_eq!(
            sent_to(&sent, &format!("POST /servers/{HOME}/bots")),
            Some(json!({"name": "Wetter"}))
        );
        click_last(&mut harness, Role::Button, "Token kopieren");
        click_last(&mut harness, Role::Button, "Fertig");
        wait_for(&mut harness, "the dialog to close", |h| token(h).is_none());
        wait_for_label(&mut harness, &format!("Wetter {ABOUT}"));
        harness.get_by_label("1 von 10");
    }

    #[test]
    fn a_bot_is_renamed() {
        let _config = TempConfig::new("server-bots-rename");
        let sent: Sent = Arc::default();
        let api = api(&sent, vec![bot(WETTER, "Wetter")]);
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, &format!("Wetter {ABOUT}"));
        click_far(&mut harness, "Wetter bearbeiten");
        wait_for_label(&mut harness, "Bot bearbeiten");
        // The field has the focus, at the end of the name.
        harness.event(egui::Event::Text("bot".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for_label(&mut harness, &format!("Wetterbot {ABOUT}"));
        assert_eq!(
            sent_to(&sent, &format!("PATCH /servers/{HOME}/bots/{WETTER}")),
            Some(json!({"name": "Wetterbot"}))
        );
    }

    /// Both end the bot's token, so both ask first.
    #[test]
    fn a_new_token_and_deleting_ask_first() {
        let _config = TempConfig::new("server-bots-end");
        let sent: Sent = Arc::default();
        let api = api(&sent, vec![bot(WETTER, "Wetter")]);
        let one = format!("/servers/{HOME}/bots/{WETTER}");
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, &format!("Wetter {ABOUT}"));

        click_far(&mut harness, "Neues Token für Wetter");
        wait_for_label(&mut harness, "Neues Token für Wetter?");
        assert!(sent.lock().is_empty());
        click_last(&mut harness, Role::Button, "Neues Token");
        wait_for(&mut harness, "the new token", |h| {
            token(h).as_deref() == Some("zweites-geheimnis")
        });
        assert!(sent_to(&sent, &format!("POST {one}/token")).is_some());
        click_last(&mut harness, Role::Button, "Token kopieren");
        click_last(&mut harness, Role::Button, "Fertig");
        wait_for(&mut harness, "the dialog to close", |h| token(h).is_none());

        click_far(&mut harness, "Wetter löschen");
        wait_for_label(&mut harness, "Wetter löschen?");
        assert!(sent_to(&sent, &format!("DELETE {one}")).is_none());
        click_last(&mut harness, Role::Button, "Löschen");
        wait_for_label(&mut harness, "0 von 10");
        assert!(sent_to(&sent, &format!("DELETE {one}")).is_some());
    }

    /// The bot stands under Mitglieder too, with a "+" of its own there.
    #[test]
    fn a_bots_roles_open_once() {
        let _config = TempConfig::new("server-bots-roles");
        let api = api(&Arc::default(), vec![bot(WETTER, "Wetter")]);
        let mut harness = launcher(&api, &settings());
        let row = format!("Wetter {ABOUT}");
        wait_for_label(&mut harness, &row);
        harness.get_by_label(&row).scroll_to_me();
        harness.run_steps(4);
        let middle = harness.get_by_label(&row).rect().center().y;
        click_node(&mut harness, "the bot's plus", |h| {
            h.query_all_by_role_and_label(Role::Button, "Rollen für Wetter")
                .find(|n| (n.rect().center().y - middle).abs() < 28.0)
                .map(id_of)
        });
        wait_for_label(&mut harness, "Rollen verwalten");
    }

    #[test]
    fn a_full_server_takes_no_more() {
        let _config = TempConfig::new("server-bots-full");
        let bots = (0..10)
            .map(|n| {
                bot(
                    &format!("00000000-0000-4000-8000-00000000100{n}"),
                    &format!("Bot {n}"),
                )
            })
            .collect();
        let api = api(&Arc::default(), bots);
        let mut harness = launcher(&api, &settings());
        wait_for_label(
            &mut harness,
            "Dieser Server hat schon 10 Bots. Lösche zuerst einen.",
        );
        let create = harness.get_by_label("Bot erstellen");
        assert!(create.accesskit_node().is_disabled());
    }

    /// Its member rows do not say who is a bot (remove in v0.33).
    #[test]
    fn a_v031_server_has_no_bots_section() {
        let _config = TempConfig::new("server-bots-v031");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &settings());
        wait_for_text(&mut harness, "von 50");
        assert!(harness.query_by_label("Bots").is_none());
        assert!(!api.saw(&format!("GET /servers/{HOME}/bots")));
    }
}
