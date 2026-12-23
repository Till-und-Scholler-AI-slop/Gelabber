//! "Server-Akzentfarbe" (GEL-232, web `ServerAccent`): the accent colour
//! members see in the server in place of that of their theme.

use egui::Ui;
use gelabber_client::{Server, ServerPatch};
use gelabber_i18n::{common, server_settings as texts};

use super::directory::label;
use super::{Load, form_actions};
use crate::app::AppCtx;
use crate::screens::settings::color_field::{self, ColorEdit};
use crate::screens::settings::controls::{self, Status};
use crate::screens::settings::themes::hex_of;
use crate::task::{Pending, poll};
use crate::theme::{Theme, space};
use crate::widgets::Button;

/// The form's state, afresh on every visit.
#[derive(Default)]
pub(super) struct Accent {
    /// The colour chosen; `None` follows what the server holds.
    draft: Option<String>,
    edit: ColorEdit,
    save: Load<Server>,
    status: Status,
}

impl Accent {
    pub(super) fn unsaved(&self) -> bool {
        self.draft.is_some()
    }
}

/// `saved`: the server's colour. Without one the field starts at that of
/// the viewer's theme.
pub(super) fn show(
    ui: &mut Ui,
    app: &AppCtx,
    s: &mut Accent,
    server: &Server,
    saved: Option<&str>,
) {
    if let Some(result) = poll(&mut s.save) {
        match result {
            Ok(server) => {
                app.client.server_saved(server);
                s.draft = None;
                s.status.success(ui, common::saved());
            }
            Err(_) => s.status.error(ui, common::not_saved()),
        }
    }
    let saving = s.save.is_some();
    let c = Theme::of(ui.ctx()).c;
    let mut color = match (&s.draft, saved) {
        (Some(draft), _) => draft.clone(),
        (None, Some(saved)) => saved.to_owned(),
        (None, None) => hex_of(c.accent),
    };
    let name = texts::accent_label();
    label(ui, name);
    if color_field::show(ui, "server-accent", name, &mut color, &mut s.edit) {
        s.draft = (Some(color.as_str()) != saved).then_some(color);
        s.status.clear();
    }
    ui.add_space(space::S1_5);
    let hint = match saved {
        Some(_) => texts::accent_hint().to_owned(),
        None => format!("{} {}", texts::accent_hint(), texts::accent_none()),
    };
    let width = ui.available_width();
    controls::paragraph(ui, &hint, controls::HINT, c.muted, width);
    ui.add_space(space::S5);
    let mut wanted = None;
    if saved.is_some() {
        let remove = Button::new(texts::accent_remove()).small().disabled(saving);
        if controls::row(ui, 8.0, 32.0, |ui| ui.add(remove).clicked()) {
            wanted = Some(String::new());
        }
        ui.add_space(space::S5);
    }
    let pressed = form_actions::show(ui, s.draft.is_some(), saving, &mut s.status);
    if pressed.reset {
        s.draft = None;
        s.edit = ColorEdit::default();
    }
    if pressed.save {
        wanted.clone_from(&s.draft);
    }
    if let Some(accent) = wanted.filter(|_| !saving) {
        s.status.clear();
        let http = app.client.http().clone();
        let id = server.id;
        let patch = ServerPatch {
            accent: Some(accent),
            ..ServerPatch::default()
        };
        s.save = Some(Pending::spawn(app.client, async move {
            Ok(http.update_server(id, &patch).await?.server)
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::{server_settings as texts, themes};
    use parking_lot::Mutex;
    use serde_json::{Value, json};

    use crate::app::testkit::{
        FakeApi, HOME, Reply, click_role, click_save, launcher, wait_for, wait_for_label,
        wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    type Harness = egui_kittest::Harness<'static, crate::Launcher>;

    /// Allgemein of Wohnzimmer with `accent`, `None` as a v0.31 server
    /// answers; what a `PATCH` sent, which the server then holds.
    fn page(accent: Option<Value>) -> (Harness, Arc<Mutex<Vec<Value>>>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let kept = sent.clone();
        let held = Mutex::new(accent);
        let api = FakeApi::start(true, move |method, path, body| {
            let home = format!("/servers/{HOME}");
            let fill = |server: &mut Value| {
                if let Some(accent) = &*held.lock() {
                    server["accent"] = accent.clone();
                }
            };
            if (method, path) == ("PATCH", home.as_str()) {
                let patch: Value = serde_json::from_str(body).ok()?;
                let accent = match patch["accent"].as_str()? {
                    "" => Value::Null,
                    color => color.into(),
                };
                *held.lock() = Some(accent);
                kept.lock().push(patch);
                let mut server = workspace("GET", "/servers")?.body[0].clone();
                fill(&mut server);
                return Some(Reply::json(server));
            }
            let mut reply = workspace(method, path)?;
            if path == "/servers" {
                fill(&mut reply.body[0]);
            } else if path == home {
                fill(&mut reply.body);
            }
            Some(reply)
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/settings"));
        h.set_size(egui::vec2(1280.0, 2400.0));
        wait_for_label(&mut h, "Servername");
        wait_until_idle(&mut h);
        (h, sent)
    }

    fn hex_label() -> String {
        themes::color_hex_label(texts::accent_label())
    }

    /// Typed, saved and removed again.
    #[test]
    fn the_owner_sets_and_removes_a_colour() {
        let _config = TempConfig::new("server-accent");
        let (mut h, sent) = page(Some(Value::Null));
        assert!(h.query_by_label(texts::accent_remove()).is_none());
        let field = hex_label();
        h.get_by_role_and_label(Role::TextInput, &field).focus();
        h.run_steps(2);
        let value = h.get_by_role_and_label(Role::TextInput, &field);
        for _ in 0..value.accesskit_node().value().unwrap_or_default().len() {
            h.key_press(egui::Key::Backspace);
            h.run_steps(1);
        }
        h.get_by_role_and_label(Role::TextInput, &field)
            .type_text("#3AA89F");
        wait_until_idle(&mut h);
        click_save(&mut h);
        wait_for_label(&mut h, texts::accent_remove());
        assert_eq!(*sent.lock(), [json!({"accent": "#3aa89f"})]);

        click_role(&mut h, Role::Button, texts::accent_remove());
        wait_for(&mut h, "the colour removed", |h| {
            h.query_by_label(texts::accent_remove()).is_none()
        });
        assert_eq!(sent.lock().last(), Some(&json!({"accent": ""})));
    }

    #[test]
    fn a_server_without_accents_has_no_field() {
        let _config = TempConfig::new("server-accent-old");
        let (h, _) = page(None);
        assert!(h.query_by_label(&hex_label()).is_none());
    }
}
