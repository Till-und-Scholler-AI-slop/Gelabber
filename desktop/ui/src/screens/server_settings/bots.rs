//! Bots (GEL-292; web pages/ServerBots.tsx): creating a bot, its name,
//! picture and roles, a new token, and deleting it. A token shows once, in
//! the dialog of the call that made it.

use egui::{Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{ApiError, Bot, BotToken, Member, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::account_form::{Form, PictureChange, Pictured, Secret};
use super::{Load, list_top, medium_date, medium_date_time, roles, row_frame};
use crate::app::AppCtx;
use crate::bot_label::BotLabel;
use crate::icons::Icon;
use crate::platform::update::REPOSITORY;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::settings::me;
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Avatar, Button, IconButton, InlineStatus, Link, Modal};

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
    /// Pictures still on their way when their dialog closed.
    pictures: Vec<Pending<Result<Bot, ApiError>>>,
    secret: Option<Secret>,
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
                    self.secret = Some(secret(&name, made));
                    self.reload(app, server);
                }
                Some(Err(e)) if e.code() == "permission_not_held" => {
                    self.status.error(ui, texts::bots_token_refused());
                }
                Some(Err(e)) => self.refused(ui, &e),
            }
        }
        for pending in std::mem::take(&mut self.pictures) {
            match pending.take() {
                None => self.pictures.push(pending),
                Some(Ok(_)) => {
                    self.reload(app, server);
                    app.client.refresh_server(server);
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
                        self.pictures.extend(dialog.picture);
                        self.secret = made.map(|made| secret(dialog.form.name(), made));
                        self.reload(app, server);
                        app.client.refresh_server(server);
                    }
                    Next::Close => self.pictures.extend(dialog.picture),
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
            crate::platform::open_link(ui.ctx(), &url);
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
    form: Form,
    /// The token of a new bot; a renamed one has none to show.
    saving: Load<Option<BotToken>>,
    picture: Load<Bot>,
}

impl Dialog {
    fn new(bot: Option<&Bot>) -> Self {
        Self {
            bot: bot.map(|b| b.user_id),
            form: Form::new(bot.map_or("", |b| &b.name)),
            saving: None,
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
            Some(Err(e)) => self.form.failed(&e),
            None => {}
        }
        match poll(&mut self.picture) {
            Some(Ok(_)) => return Next::Changed,
            Some(Err(e)) => self.form.failed(&e),
            None => {}
        }
        let mut change = self.form.picked(ctx);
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
            .covered(self.form.covered())
            .show(
                ctx,
                |ui| {
                    if let Some(bot) = bot {
                        let of = Pictured {
                            id: bot.user_id,
                            name: &bot.name,
                            url: bot.avatar_url.as_deref(),
                            pick: texts::bots_picture_pick(),
                        };
                        let saving = self.picture.is_some();
                        change = change
                            .take()
                            .or(self.form.picture_row(ui, app, &of, saving));
                        ui.add_space(space::S5);
                    }
                    let entered = self.form.name_field(ui, "server-bot-name");
                    ui.add_space(space::S5);
                    let waiting = pending.then_some(waiting);
                    let (submitted, cancelled) = self.form.actions(ui, submit, waiting);
                    (entered || submitted, cancelled)
                },
                None,
            );
        if let Some((bot, change)) = bot.zip(change) {
            self.save_picture(app, server, bot.user_id, change);
        }
        let (submitted, cancelled) = output.inner;
        // What is on its way happens anyway, and a new one's secret shows
        // only with this answer: the dialog waits for it.
        if pending {
            return Next::Stay;
        }
        if cancelled || output.close_requested {
            return Next::Close;
        }
        if submitted {
            self.submit(app, server);
        }
        Next::Stay
    }

    fn submit(&mut self, app: &AppCtx, server: Uuid) {
        let Some(name) = self.form.checked_name() else {
            return;
        };
        let (http, bot) = (app.client.http().clone(), self.bot);
        self.saving = Some(Pending::spawn(app.client, async move {
            match bot {
                None => http.create_bot(server, &name).await.map(Some),
                Some(bot) => http.rename_bot(server, bot, &name).await.map(|_| None),
            }
        }));
    }

    fn save_picture(&mut self, app: &AppCtx, server: Uuid, bot: Uuid, change: PictureChange) {
        let http = app.client.http().clone();
        self.picture = Some(Pending::spawn(app.client, async move {
            match change {
                PictureChange::Upload(data, kind) => {
                    http.upload_bot_picture(server, bot, kind, data).await
                }
                PictureChange::Remove => http.remove_bot_picture(server, bot).await,
            }
        }));
    }
}

fn secret(name: &str, made: BotToken) -> Secret {
    Secret {
        title: texts::bots_secret_title(name),
        lead: texts::bots_secret_lead(),
        field: texts::bots_secret_field(),
        copy: texts::bots_secret_copy(),
        value: made.token,
        copied: false,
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
        wait_for_label, workspace,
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
                    ("DELETE", one) if one.ends_with("/avatar") => {
                        bots[0]["avatar_url"] = Value::Null;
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

    #[test]
    fn the_documentation_opens_in_the_browser() {
        let _config = TempConfig::new("server-bots-docs");
        let opened = crate::platform::open_testing::Recording::start();
        let api = api(&Sent::default(), Vec::new());
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "0 von 10");
        click_far(&mut harness, super::texts::bots_docs());
        assert_eq!(
            opened.opened(),
            [format!(
                "{}/blob/main/docs/native/bot-api.md",
                super::REPOSITORY
            )]
        );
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

    /// Closed meanwhile, the token would be lost: it never shows again.
    #[test]
    fn the_dialog_waits_for_the_token_of_a_bot_on_its_way() {
        let _config = TempConfig::new("server-bots-cancel");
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
        // The stand-in answers once it can note the request.
        let held = sent.lock();
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        drop(held);
        wait_for(&mut harness, "the token", |h| {
            token(h).as_deref() == Some("erstes-geheimnis")
        });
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

    /// Closed before the server answered: the list still learns of it.
    #[test]
    fn a_picture_saved_after_its_dialog_closed_reaches_the_list() {
        let _config = TempConfig::new("server-bots-picture");
        let sent: Sent = Arc::default();
        let mut pictured = bot(WETTER, "Wetter");
        pictured["avatar_url"] = "/api/avatars/bot".into();
        let api = api(&sent, vec![pictured]);
        let mut harness = launcher(&api, &settings());
        let removable = |h: &Harness<'_, Launcher>| {
            h.query_by_role_and_label(Role::Button, "Entfernen")
                .is_some()
        };
        wait_for_label(&mut harness, &format!("Wetter {ABOUT}"));
        click_far(&mut harness, "Wetter bearbeiten");
        wait_for(&mut harness, "the picture", removable);
        // The stand-in answers once it can note the request.
        let held = sent.lock();
        click_last(&mut harness, Role::Button, "Entfernen");
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label("Bot bearbeiten").is_none()
        });
        drop(held);
        click_far(&mut harness, "Wetter bearbeiten");
        wait_for_label(&mut harness, "Bot bearbeiten");
        wait_for(&mut harness, "no picture", |h| !removable(h));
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

    /// GEL-844: another admin made the tenth bot meanwhile; the dialog
    /// says why the server refuses this one.
    #[test]
    fn a_server_filled_meanwhile_says_why_it_takes_no_bot() {
        let _config = TempConfig::new("server-bots-refused");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", _) if path == format!("/servers/{HOME}/bots") => Some(Reply::json(json!([]))),
            ("POST", _) if path == format!("/servers/{HOME}/bots") => {
                Some(Reply::error(409, "bots_full"))
            }
            _ => workspace(method, path),
        });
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
        wait_for_label(
            &mut harness,
            "Dieser Server hat schon 10 Bots. Lösche zuerst einen.",
        );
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
}
