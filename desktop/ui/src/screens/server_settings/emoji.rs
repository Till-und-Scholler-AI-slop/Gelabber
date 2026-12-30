//! Emoji: the server's own emoji (GEL-349; web pages/ServerEmoji.tsx), to
//! add, rename and delete.

use egui::{Id, Rect, Sense, TextureHandle, Ui, Vec2, pos2, vec2};
use gelabber_client::{ServerDetail, ServerEmoji};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::Load;
use super::dates::medium_date;
use super::emoji_image::{self, Picture};
use super::rows;
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::rules::{Failure, FormErrors, failure_message};
use crate::screens::chat::own_emoji;
use crate::screens::settings::controls::{self, Confirm, Picked, Status};
use crate::screens::shell::common::line;
use crate::task::{Pending, poll};
use crate::theme::{Theme, corner, space};
use crate::widgets::{
    Button, FormError, InlineStatus, Modal, TextField, eased, filled, focus_ring_inset,
    keyboard_focus,
};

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

/// How wide a tile is at least, and how high.
const TILE: Vec2 = vec2(96.0, 88.0);

#[derive(Clone, Copy)]
enum Pick {
    Rename,
    Delete,
}

/// The emoji as tiles, and after them the one that adds another.
pub(super) fn section(ui: &mut Ui, app: &mut AppCtx, s: &mut Emoji, detail: &ServerDetail) {
    let list = &detail.emoji;
    s.poll(ui, app, detail.server.id);
    if let Some((m, t)) = s.status.current(ui) {
        ui.add(InlineStatus::new(Some(&m), t));
        ui.add_space(space::S4);
    }
    let gap = space::S2;
    let width = ui.available_width();
    let columns = (((width + gap) / (TILE.x + gap)).floor() as usize).max(1);
    let size = vec2(
        (width - gap * (columns - 1) as f32) / columns as f32,
        TILE.y,
    );
    let full = list.len() >= EMOJI_MAX;
    let tiles = list.len() + usize::from(!full);
    let rows = tiles.div_ceil(columns);
    let height = rows as f32 * (TILE.y + gap) - gap;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let place = |i: usize| {
        let at = vec2((i % columns) as f32, (i / columns) as f32) * (size + Vec2::splat(gap));
        Rect::from_min_size(area.min + at, size)
    };
    for (i, emoji) in list.iter().enumerate() {
        tile(ui, app, s, detail, emoji, place(i));
    }
    if !full {
        add_tile(ui, s, place(list.len()));
    }
    // The limit is worth a word once it is near.
    if list.len() * 5 >= EMOJI_MAX * 4 {
        let said = if full {
            texts::emoji_full(EMOJI_MAX)
        } else {
            texts::emoji_count(list.len(), EMOJI_MAX)
        };
        ui.add_space(space::S3);
        let muted = Theme::of(ui.ctx()).c.muted;
        let role = egui::Role::Label;
        controls::read_paragraph(ui, "emoji-count", role, &said, controls::HINT, muted, width);
    }
}

/// The picture over `:name:`; who added it and when is its tooltip, a click
/// opens its menu.
fn tile(
    ui: &mut Ui,
    app: &AppCtx,
    s: &mut Emoji,
    detail: &ServerDetail,
    emoji: &ServerEmoji,
    rect: Rect,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let code = emoji.code();
    let id = Id::unique(("server-emoji", emoji.id));
    let menu = id.with("menu");
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &code));
    let active = response.hovered() || rows::menu_open(ui, menu);
    let fill = eased(ui.ctx(), id.with("hover"), active, c.panel, c.hover);
    let painter = ui.painter();
    painter.rect_filled(rect, corner(theme.radius.sm), fill);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring_inset(painter, rect, theme.radius.sm, &theme);
    }
    let picture = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + space::S3 + 20.0),
        Vec2::splat(40.0),
    );
    own_emoji::paint(painter, app.images, &emoji.url, picture);
    let name = line(
        ui,
        &code,
        controls::HINT,
        c.text,
        rect.width() - 2.0 * space::S2,
    );
    name.paint(
        painter,
        pos2(
            rect.center().x - name.width() / 2.0,
            picture.bottom() + space::S2,
        ),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let date = medium_date(emoji.created_at);
    let uploader = detail
        .members
        .iter()
        .find(|m| Some(m.user_id) == emoji.uploader_id);
    let about = match uploader {
        Some(m) => format!("{code}\n{}, {date}", m.name),
        None => format!("{code}\n{date}"),
    };
    let response = response.on_hover_text(about);
    let items = [
        (texts::emoji_rename(), Pick::Rename),
        (common::delete(), Pick::Delete),
    ];
    match rows::menu_of(ui, menu, &response, rect, &items, |pick| {
        matches!(pick, Pick::Delete)
    }) {
        Some(Pick::Rename) => {
            s.dialog = Some(Dialog::new(
                Naming::Rename(emoji.clone()),
                emoji.name.clone(),
            ));
        }
        Some(Pick::Delete) => {
            s.asking = Some(emoji.id);
            controls::ask(
                ui.ctx(),
                Confirm::danger(
                    CONFIRM,
                    texts::emoji_delete_title(&code),
                    Some(texts::emoji_delete_message()),
                    common::delete(),
                ),
            );
        }
        None => {}
    }
}

/// "Emoji hinzufügen", where the next one will stand.
fn add_tile(ui: &mut Ui, s: &mut Emoji, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let label = texts::emoji_add();
    let id = Id::unique("server-emoji-add");
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let hovered = response.hovered();
    let fill = eased(ui.ctx(), id.with("hover"), hovered, c.bg, c.hover);
    let painter = ui.painter();
    painter.rect(
        crate::widgets::snap(ui.ctx(), rect),
        corner(theme.radius.sm),
        fill,
        egui::Stroke::new(1.0, c.border),
        egui::StrokeKind::Inside,
    );
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring_inset(painter, rect, theme.radius.sm, &theme);
    }
    let color = if hovered { c.text } else { c.muted };
    let room = rect.width() - 2.0 * space::S2;
    let block = line(ui, texts::emoji_submit(), controls::HINT, color, room);
    let height = 20.0 + space::S2 + block.height();
    let top = rect.center().y - height / 2.0;
    let plus = Rect::from_center_size(pos2(rect.center().x, top + 10.0), Vec2::splat(20.0));
    crate::icons::paint_centered(painter, Icon::Plus, plus, 20.0, color);
    block.paint(
        painter,
        pos2(
            rect.center().x - block.width() / 2.0,
            plus.bottom() + space::S2,
        ),
    );
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() && s.picking.is_none() {
        s.status.clear();
        s.picking = Some(controls::pick_file(
            ui.ctx(),
            texts::emoji_pick_label(),
            &controls::IMAGE_FILTER,
        ));
    }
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
                ui.add_space(space::S4);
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
                ui.add_space(space::S4);
                if let Some(message) = &self.errors.form {
                    let theme = Theme::of(ui.ctx());
                    ui.add(
                        FormError::new(message)
                            .on(theme.c.elevated)
                            .reference(self.errors.reference.as_deref()),
                    );
                    ui.add_space(space::S4);
                }
                let submit = Button::new(submit)
                    .primary()
                    .needs(filled(&[&self.name]))
                    .pending(pending.then_some(waiting));
                let pressed = crate::widgets::modal::buttons(ui, submit, None);
                (
                    pressed.main.clicked() || field.submitted,
                    pressed.cancel.clicked(),
                )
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
        wait_for_label, workspace,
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
        super::super::testing::at("emojis")
    }

    /// Who added an emoji is in its tooltip; a member without the right to
    /// change them has no page for them.
    #[test]
    fn the_emoji_are_for_who_may_change_them() {
        let _config = TempConfig::new("server-emoji-member");
        for (base, shows) in [(workspace as Route, true), (member_workspace, false)] {
            let api = FakeApi::start(true, move |method, path, _| {
                with_emoji(base, &json!([party("party")]), method, path)
            });
            let mut harness = launcher(&api, &settings());
            wait_for(&mut harness, "the server", |h| {
                h.query_all_by_label("Mitglieder").next().is_some()
            });
            crate::app::testkit::wait_until_idle(&mut harness);
            assert_eq!(harness.query_by_label(":party:").is_some(), shows);
            assert_eq!(harness.query_by_label("Emoji hinzufügen").is_some(), shows);
        }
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
        wait_for_label(&mut harness, "Emoji hinzufügen");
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
        wait_for_label(&mut harness, ":hut:");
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
        wait_for_label(&mut harness, ":party:");
        let renaming = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_label("Name")
                .any(|n| n.accesskit_node().is_focused())
        };
        click(&mut harness, ":party:");
        click_role(&mut harness, Role::Button, "Emoji umbenennen");
        // The field has the focus, at the end of the name.
        wait_for(&mut harness, "the name's field", renaming);
        harness.event(egui::Event::Text("s".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the rename", |h| {
            api.saw(&format!("PATCH {one}")) && !renaming(h)
        });

        click(&mut harness, ":party:");
        click_role(&mut harness, Role::Button, "Löschen");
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
        wait_for_label(&mut harness, "Höchstens 50 Emojis.");
        assert!(harness.query_by_label("Emoji hinzufügen").is_none());
    }
}
