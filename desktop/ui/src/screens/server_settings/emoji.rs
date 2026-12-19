//! Emoji: the server's own emoji (GEL-349; web pages/ServerEmoji.tsx), to
//! read for every member, and for `manage_server` to add, rename and delete.

use egui::{Rect, Sense, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use gelabber_client::{Permission, ServerDetail, ServerEmoji};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::emoji_image::{self, Picture};
use super::{Load, list_top, medium_date, row_frame};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::rules::{Failure, FormErrors, failure_message};
use crate::screens::chat::own_emoji;
use crate::screens::settings::controls::{self, Confirm, Picked, Status};
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Button, FormError, IconButton, InlineStatus, Modal, TextField};

/// The longest name, in characters.
pub(super) const NAME_MAX: usize = 32;
/// How many a server may have.
const EMOJI_MAX: usize = 50;

/// The confirmation's key.
const CONFIRM: &str = "server-emoji-delete";

#[derive(Default)]
pub(super) struct Emoji {
    status: Status,
    picking: Option<Picked>,
    /// The picked file on its way to a [`Picture`], and the name it offers.
    preparing: Option<Pending<(Result<Picture, String>, String)>>,
    /// The emoji the open question is about.
    asking: Option<Uuid>,
    deleting: Load<()>,
    dialog: Option<Dialog>,
}

/// `validEmojiName`.
fn valid_name(name: &str) -> bool {
    (2..=NAME_MAX).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut Emoji,
    detail: &ServerDetail,
    list: &[ServerEmoji],
) {
    let manage = detail.server.can(Permission::ManageServer);
    let full = list.len() >= EMOJI_MAX;
    s.poll(ui, app, detail.server.id);
    controls::row(ui, 12.0, 36.0, |ui| {
        if manage {
            let add = Button::new(texts::emoji_add()).small().disabled(full);
            if ui.add(add).clicked() && s.picking.is_none() {
                s.status.clear();
                s.picking = Some(controls::pick_file(
                    ui.ctx(),
                    texts::emoji_pick_label(),
                    &controls::IMAGE_FILTER,
                ));
            }
        }
        let said = if full && manage {
            texts::emoji_full(EMOJI_MAX)
        } else {
            texts::emoji_count(list.len(), EMOJI_MAX)
        };
        let muted = Theme::of(ui.ctx()).c.muted;
        let block = Block::single(ui, &said, controls::HINT, muted);
        let (rect, read) = ui.allocate_exact_size(block.size(), Sense::hover());
        block.paint(ui.painter(), rect.min);
        crate::widgets::announce(&read, egui::Role::Label, &said);
        if let Some((m, t)) = s.status.current(ui) {
            ui.add(InlineStatus::new(Some(&m), t));
        }
    });
    ui.add_space(14.0);
    if list.is_empty() {
        controls::hint(ui, texts::emoji_empty());
        return;
    }
    list_top(ui);
    for emoji in list {
        row(ui, app, s, detail, emoji, manage);
    }
}

/// The picture, `:name:`, who added it and when, and for `manage` the
/// buttons.
fn row(
    ui: &mut Ui,
    app: &AppCtx,
    s: &mut Emoji,
    detail: &ServerDetail,
    emoji: &ServerEmoji,
    manage: bool,
) {
    let c = Theme::of(ui.ctx()).c;
    let rect = row_frame(ui);
    let middle = rect.top() + 27.5;
    let picture = Rect::from_min_size(pos2(rect.left(), middle - 16.0), Vec2::splat(32.0));
    own_emoji::paint(ui.painter(), app.images, &emoji.url, picture);
    let buttons = if manage { 2.0 * control::SM + 8.0 } else { 0.0 };
    let left = picture.right() + 12.0;
    let room = (rect.right() - buttons - 12.0 - left).max(0.0);

    let code = emoji.code();
    let date = medium_date(emoji.created_at);
    let uploader = detail
        .members
        .iter()
        .find(|m| Some(m.user_id) == emoji.uploader_id);
    let about = uploader.map_or_else(|| date.clone(), |m| format!("{} · {date}", m.name));
    let name = line(ui, &code, text::UI, c.text, room);
    let hint = line(ui, &about, controls::HINT, c.muted, room);
    let y = middle - (name.height() + 2.0 + hint.height()) / 2.0;
    name.paint(ui.painter(), pos2(left, y));
    hint.paint(ui.painter(), pos2(left, y + name.height() + 2.0));
    let read = Rect::from_min_size(pos2(left, rect.top()), vec2(room, 55.0));
    let read = ui.interact(
        read,
        ui.make_persistent_id(("server-emoji", emoji.id)),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, &format!("{code} {about}"));
    if !manage {
        return;
    }
    let place = Rect::from_min_size(
        pos2(rect.right() - buttons, middle - control::SM / 2.0),
        vec2(buttons, control::SM),
    );
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    controls::place(ui, UiBuilder::new().max_rect(place).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let label = texts::emoji_rename_label(&code);
        if ui
            .add(IconButton::new(Icon::Pencil, &label).size(control::SM))
            .clicked()
        {
            s.dialog = Some(Dialog::new(
                Naming::Rename(emoji.clone()),
                emoji.name.clone(),
            ));
        }
        let label = texts::emoji_delete_label(&code);
        if ui
            .add(IconButton::new(Icon::Trash, &label).size(control::SM))
            .clicked()
        {
            s.asking = Some(emoji.id);
            controls::ask(
                ui.ctx(),
                Confirm::danger(
                    CONFIRM,
                    texts::emoji_delete_title(&code),
                    Some(&texts::emoji_delete_message(&code)),
                    common::delete(),
                ),
            );
        }
    });
}

impl Emoji {
    /// Takes up what the file chooser, the question and the server answered.
    fn poll(&mut self, ui: &Ui, app: &AppCtx, server: Uuid) {
        let picked = self.picking.as_ref().and_then(|slot| slot.lock().take());
        if let Some(file) = picked {
            self.picking = None;
            if let Some((bytes, file)) = file {
                let name = emoji_image::name_from(&file);
                self.preparing = Some(Pending::thread(
                    ui.ctx(),
                    move || (emoji_image::prepare(&bytes), name),
                    || (Err(controls::unreadable()), String::new()),
                ));
            }
        }
        match poll(&mut self.preparing) {
            Some((Ok(picture), name)) => {
                let shown = ui.ctx().load_texture(
                    "server-emoji",
                    picture.pixels.clone(),
                    egui::TextureOptions::LINEAR,
                );
                self.dialog = Some(Dialog::new(Naming::Add(picture, shown), name));
            }
            Some((Err(message), _)) => self.status.error(ui, message),
            None => {}
        }
        if let Some(answer) = controls::answer(ui.ctx(), CONFIRM)
            && let Some(emoji) = self.asking.take()
            && answer
        {
            self.status.clear();
            let http = app.client.http().clone();
            self.deleting = Some(Pending::spawn(app.client, async move {
                http.delete_server_emoji(server, emoji).await
            }));
        }
        match poll(&mut self.deleting) {
            Some(Ok(())) => app.client.refresh_server(server),
            Some(Err(e)) => self.status.error(
                ui,
                failure_message(&Failure::from_api(&e), chrono::Utc::now()),
            ),
            None => {}
        }
    }

    /// The name dialog, while it is open.
    pub(super) fn dialog(&mut self, ctx: &egui::Context, app: &mut AppCtx, server: Uuid) {
        if let Some(dialog) = &mut self.dialog
            && !dialog.show(ctx, app, server)
        {
            self.dialog = None;
        }
    }
}

/// What a name is asked for.
enum Naming {
    Add(Picture, TextureHandle),
    Rename(ServerEmoji),
}

/// The open name dialog.
struct Dialog {
    naming: Naming,
    name: String,
    errors: FormErrors,
    saving: Load<ServerEmoji>,
}

impl Dialog {
    fn new(naming: Naming, name: String) -> Self {
        Self {
            naming,
            name,
            errors: FormErrors::default(),
            saving: None,
        }
    }

    /// Draws the dialog; false once it closes.
    fn show(&mut self, ctx: &egui::Context, app: &mut AppCtx, server: Uuid) -> bool {
        match poll(&mut self.saving) {
            Some(Ok(_)) => {
                app.client.refresh_server(server);
                return false;
            }
            Some(Err(e)) => self.refused(&Failure::from_api(&e)),
            None => {}
        }
        let pending = self.saving.is_some();
        let (title, submit, waiting) = match self.naming {
            Naming::Add(..) => (
                texts::emoji_add(),
                texts::emoji_submit(),
                texts::emoji_adding(),
            ),
            Naming::Rename(_) => (
                texts::emoji_rename(),
                common::save(),
                texts::general_saving(),
            ),
        };
        let images = app.images;
        let output = Modal::new(("server-emoji-name", server), title).show(
            ctx,
            |ui| {
                let (place, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                match &self.naming {
                    Naming::Add(_, shown) => own_emoji::paint_texture(ui.painter(), shown, place),
                    Naming::Rename(emoji) => {
                        own_emoji::paint(ui.painter(), images, &emoji.url, place);
                    }
                }
                ui.add_space(space::S5);
                let field = TextField::new("server-emoji-name", &mut self.name)
                    .label(texts::emoji_name_label())
                    .hint(Some(texts::emoji_name_hint()))
                    .autofocus(true)
                    .char_limit(NAME_MAX)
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
                    let theme = Theme::of(ui.ctx());
                    ui.add(
                        FormError::new(message)
                            .on(theme.c.elevated)
                            .reference(self.errors.reference.as_deref()),
                    );
                    ui.add_space(space::S5);
                }
                controls::row(ui, 12.0, 36.0, |ui| {
                    let submit = Button::new(submit)
                        .primary()
                        .pending(pending.then_some(waiting));
                    let submitted = ui.add(submit).clicked() || field.submitted;
                    let cancelled = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    (submitted, cancelled)
                })
            },
            None,
        );
        let (submitted, cancelled) = output.inner;
        if cancelled || output.close_requested {
            return false;
        }
        if submitted && !pending {
            self.submit(app, server);
        }
        true
    }

    fn submit(&mut self, app: &AppCtx, server: Uuid) {
        if !valid_name(&self.name) {
            self.errors
                .set_fields(vec![("name", texts::emoji_name_invalid().into())]);
            return;
        }
        let (http, name) = (app.client.http().clone(), self.name.clone());
        self.saving = Some(match &self.naming {
            Naming::Add(picture, _) => {
                let (bytes, kind) = (picture.bytes.clone(), picture.content_type);
                Pending::spawn(app.client, async move {
                    http.add_server_emoji(server, &name, kind, bytes).await
                })
            }
            Naming::Rename(emoji) => {
                let emoji = emoji.id;
                Pending::spawn(app.client, async move {
                    http.rename_server_emoji(server, emoji, &name).await
                })
            }
        });
    }

    fn refused(&mut self, failure: &Failure) {
        match (failure.fields.get("name"), failure.fields.get("emoji")) {
            (Some(code), _) => {
                let message = if code == "taken" {
                    texts::emoji_name_taken()
                } else {
                    texts::emoji_name_invalid()
                };
                self.errors.set_fields(vec![("name", message.into())]);
            }
            (None, Some(_)) => {
                self.errors = FormErrors {
                    form: Some(texts::emoji_full(EMOJI_MAX)),
                    ..FormErrors::default()
                };
            }
            (None, None) => self.errors.from_failure(failure, &["name"]),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click, click_role, launcher, member_workspace, query, wait_for,
        wait_for_label, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const PARTY: &str = "00000000-0000-4000-8000-0000000000e1";

    fn party(name: &str) -> Value {
        json!({
            "id": PARTY, "name": name, "url": format!("/api/server-emoji/{HOME}/{PARTY}"),
            "uploader_id": crate::app::testkit::lena()["id"],
            "created_at": "2026-12-01T12:00:00Z"
        })
    }

    type Route = fn(&str, &str) -> Option<Reply>;

    /// Wohnzimmer as `base` answers it, with `emoji` in its detail.
    fn with_emoji(base: Route, emoji: &Value, method: &str, path: &str) -> Option<Reply> {
        let mut reply = base(method, path)?;
        if (method, path) == ("GET", format!("/servers/{HOME}").as_str()) {
            reply.body["emoji"] = emoji.clone();
        }
        Some(reply)
    }

    fn settings() -> String {
        format!("/s/{HOME}/settings")
    }

    /// Every member reads the list; only `manage_server` changes it. A
    /// server that does not tell of any has no such section.
    #[test]
    fn every_member_sees_the_emoji() {
        let _config = TempConfig::new("server-emoji-member");
        let api = FakeApi::start(true, |method, path, _| {
            let mut gone = party("weg");
            gone["id"] = PARTY.replace("e1", "e2").into();
            gone["uploader_id"] = Value::Null;
            with_emoji(
                member_workspace,
                &json!([party("party"), gone]),
                method,
                path,
            )
        });
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, ":party: Lena · 01.12.2026");
        harness.get_by_label(":weg: 01.12.2026");
        harness.get_by_label("2 von 50");
        assert!(harness.query_by_label("Emoji hinzufügen").is_none());
        assert!(harness.query_by_label(":party: löschen").is_none());
        drop(harness);

        let old = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let mut harness = launcher(&old, &settings());
        wait_until_idle(&mut harness);
        harness.get_by_role_and_label(Role::Link, "Mitglieder");
        assert!(harness.query_by_label("Emoji").is_none());
    }

    /// A picked file offers its name; the server's answer to a taken one
    /// shows at the field, and the next try adds the emoji.
    #[test]
    fn a_picture_is_added_under_a_name() {
        let _config = TempConfig::new("server-emoji-add");
        let added = Arc::new(Mutex::new(false));
        let have = added.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("POST", format!("/servers/{HOME}/emoji").as_str()) {
                if query().contains("name=Party_Hut") {
                    return Some(Reply::status(
                        422,
                        json!({
                            "error": "validation_failed", "message": "",
                            "fields": {"name": "taken"}
                        }),
                    ));
                }
                *have.lock() = true;
                return Some(Reply::status(201, party("hut")));
            }
            let list = if *have.lock() {
                json!([party("hut")])
            } else {
                json!([])
            };
            with_emoji(workspace, &list, method, path)
        });
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "0 von 50");
        let mut file = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(8, 8)
            .write_to(&mut file, image::ImageFormat::Png)
            .expect("a picture");
        let picked = Some((file.into_inner(), "Party Hut.png".into()));
        super::super::state(&harness.ctx).lock().emoji.picking =
            Some(Arc::new(Mutex::new(Some(picked))));
        let taken = "Ein Emoji dieses Servers heißt schon so.";
        /// The dialog's field, which keeps the focus; a role has a name too.
        fn name<'a>(
            h: &'a egui_kittest::Harness<'_, crate::setup::Launcher>,
        ) -> Option<egui_kittest::Node<'a>> {
            h.query_all_by_label("Name")
                .find(|n| n.accesskit_node().is_focused())
        }
        wait_for(&mut harness, "the name from the file", |h| {
            name(h).is_some_and(|n| n.accesskit_node().value().as_deref() == Some("Party_Hut"))
        });
        click(&mut harness, "Hinzufügen");
        wait_for(&mut harness, "the taken name at its field", |h| {
            name(h).is_some_and(|n| n.accesskit_node().description().as_deref() == Some(taken))
        });
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.run_steps(2);
        name(&harness).expect("the field").type_text("hut");
        harness.run_steps(2);
        click(&mut harness, "Hinzufügen");
        wait_for_label(&mut harness, ":hut: Lena · 01.12.2026");
        assert!(api.asked(&format!("POST /api/servers/{HOME}/emoji?name=hut")));
        assert!(name(&harness).is_none());
    }

    /// Deleting asks first; a rename starts from the name there is.
    #[test]
    fn an_emoji_is_renamed_and_deleted() {
        let _config = TempConfig::new("server-emoji-change");
        let api = FakeApi::start(true, |method, path, _| {
            if path == format!("/servers/{HOME}/emoji/{PARTY}") {
                return Some(Reply::json(party("fest")));
            }
            with_emoji(workspace, &json!([party("party")]), method, path)
        });
        let one = format!("/servers/{HOME}/emoji/{PARTY}");
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "1 von 50");
        click(&mut harness, ":party: umbenennen");
        wait_for_label(&mut harness, "Emoji umbenennen");
        // The field has the focus, at the end of the name.
        harness.event(egui::Event::Text("s".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the rename", |h| {
            api.saw(&format!("PATCH {one}")) && h.query_by_label("Emoji umbenennen").is_none()
        });

        click(&mut harness, ":party: löschen");
        wait_for_label(&mut harness, ":party: löschen?");
        assert!(!api.saw(&format!("DELETE {one}")));
        click_role(&mut harness, Role::Button, "Löschen");
        wait_for(&mut harness, "the delete", |_| {
            api.saw(&format!("DELETE {one}"))
        });
    }

    #[test]
    fn a_full_server_takes_no_more() {
        let _config = TempConfig::new("server-emoji-full");
        let api = FakeApi::start(true, |method, path, _| {
            let list: Vec<Value> = (0..50)
                .map(|n| {
                    let mut emoji = party(&format!("e{n}"));
                    emoji["id"] = format!("00000000-0000-4000-8000-000000001{n:03}").into();
                    emoji
                })
                .collect();
            with_emoji(workspace, &json!(list), method, path)
        });
        let mut harness = launcher(&api, &settings());
        wait_for_label(&mut harness, "Dieser Server hat schon 50 Emojis.");
        let add = harness.get_by_label("Emoji hinzufügen");
        assert!(add.accesskit_node().is_disabled());
    }
}
