//! Themes across the app (GEL-224), against the stand-in API: a theme file
//! in a message tried on and kept, a draft looked at outside the editor, and
//! a theme sent to a channel.

use std::sync::Arc;

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable as _;
use gelabber_client::ThemeDocument;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_node, click_role, focused_label, id_of, launcher,
    wait_for, wait_for_label, wait_for_text, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::route::Route;
use crate::screens::settings::controls;
use crate::setup::Launcher;
use crate::theme::Theme;

type Harness = egui_kittest::Harness<'static, Launcher>;

const FILE: &str = "00000000-0000-4000-8000-0000000000f1";
const TRY_ON: &str = "Anprobieren: Strand";
const SHOWN: &str = "„Strand“ wird angezeigt";

/// The stand-in's account and what it was sent.
#[derive(Default)]
struct Server {
    themes: Mutex<ThemeDocument>,
    /// The files' names and the messages' texts.
    files: Mutex<Vec<String>>,
    texts: Mutex<Vec<String>>,
}

/// A light theme as "Exportieren" writes it.
fn strand() -> Value {
    json!({
        "version": 1, "id": "custom-strand", "name": "Strand", "mode": "light", "style": "soft",
        "colors": {
            "background": "#fdf6e3", "panel": "#f5ecd2", "surface": "#ebe0c2", "rail": "#e5d9b8",
            "text": "#2b2a26", "muted": "#5c5747", "accent": "#0b6e99", "border": "#cfc3a0",
        },
    })
}

/// Lena, who writes in #allgemein, where a theme file is the last message.
fn api(server: &Arc<Server>) -> FakeApi {
    let server = server.clone();
    FakeApi::start(true, move |method, path, body| {
        let sent = || serde_json::from_str::<Value>(body).unwrap_or_default();
        match (method, path) {
            ("GET" | "PUT", "/me/themes/v2") => {
                let mut themes = server.themes.lock();
                if method == "PUT" {
                    *themes = serde_json::from_str(body).expect("a document");
                    themes.revision += 1;
                }
                return Some(Reply::json(serde_json::to_value(&*themes).unwrap()));
            }
            ("GET", p) if p == format!("/attachments/{FILE}") => {
                return Some(Reply::file(strand().to_string()));
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                return Some(Reply::json(json!({"has_more": false, "messages": [{
                    "id": "00000000-0000-4000-8000-0000000000e1", "channel_id": ALLGEMEIN,
                    "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas"},
                    "content": "Strand", "created_at": "2026-11-05T16:21:00Z",
                    "edited_at": null, "revision": 0, "created_order": 1,
                    "attachments": [{"id": FILE, "filename": "Strand.gelabber-theme.json",
                                     "content_type": "application/json", "size": 400}],
                }]})));
            }
            ("POST", p) if p == format!("/channels/{ALLGEMEIN}/attachments") => {
                let (file, id) = (sent(), uuid::Uuid::new_v4());
                let name = file["filename"].as_str().unwrap_or_default().to_owned();
                server.files.lock().push(name);
                return Some(Reply::json(json!({
                    "id": id, "upload_url": format!("/upload/{id}"), "headers": {},
                    "expires_in": 900,
                    "attachment": {"id": id, "filename": file["filename"],
                                   "content_type": file["content_type"], "size": file["size"]},
                })));
            }
            ("PUT", p) if p.starts_with("/upload/") => return Some(Reply::json(Value::Null)),
            ("POST", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                let text = sent()["content"].as_str().unwrap_or_default().to_owned();
                server.texts.lock().push(text);
                return Some(Reply::error(403, "forbidden"));
            }
            _ => {}
        }
        let mut reply = workspace(method, path)?;
        if let Some(Value::Array(may)) = reply.body.get_mut("permissions") {
            may.extend([json!("send_messages"), json!("send_files")]);
        }
        Some(reply)
    })
}

fn channel(name: &str) -> String {
    format!("/s/{HOME}/c/{name}")
}

fn go(harness: &mut Harness, route: &str) {
    harness.state_mut().app().expect("the app").navigate(route);
}

fn is_dark(harness: &egui_kittest::Harness<'_, Launcher>) -> bool {
    Theme::of(&harness.ctx).is_dark()
}

/// The first of the page's buttons called `label`.
fn click_first(harness: &mut Harness, label: &str) {
    click_node(harness, label, |h| {
        h.query_all_by_role_and_label(Role::Button, label)
            .next()
            .map(id_of)
    });
}

/// The buttons beside the gallery all stand in the window.
fn has_in_view(harness: &Harness, labels: &[&str]) {
    for label in labels {
        let buttons = harness.query_all_by_role_and_label(Role::Button, label);
        let right = buttons.last().expect(label).rect().right();
        assert!(right <= 1240.0, "{label} ends at {right}");
    }
}

#[test]
fn a_theme_file_is_tried_on_while_browsing_and_kept() {
    let _config = TempConfig::new("theme-file-try");
    let server = Arc::new(Server::default());
    let api = api(&server);
    let mut harness = launcher(&api, &channel(ALLGEMEIN));
    click_role(&mut harness, Role::Button, TRY_ON);
    wait_for(&mut harness, "the light theme", |h| !is_dark(h));

    // Still there in the settings; Esc ends it before it closes them.
    go(&mut harness, "/settings/security");
    wait_for_label(&mut harness, SHOWN);
    wait_until_idle(&mut harness);
    assert!(!is_dark(&harness));
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the own theme", is_dark);
    assert!(harness.query_by_label(SHOWN).is_none());
    assert!(!api.saw("PUT /me/themes/v2"), "nothing is saved");
    harness.key_press(Key::Escape);

    // Esc in the chat ends it, and does not mark the channel as read.
    click_role(&mut harness, Role::Button, TRY_ON);
    wait_for(&mut harness, "the light theme", |h| !is_dark(h));
    let read = format!("PUT /channels/{ALLGEMEIN}/read");
    wait_until_idle(&mut harness);
    let marks = || api.seen.lock().iter().filter(|r| **r == read).count();
    let before = marks();
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the own theme", is_dark);
    wait_until_idle(&mut harness);
    assert_eq!(marks(), before);

    // "Zurück" too; "Behalten" saves a copy with an id of its own.
    click_role(&mut harness, Role::Button, TRY_ON);
    click_role(&mut harness, Role::Button, "Zurück");
    wait_for(&mut harness, "the own theme", is_dark);
    click_role(&mut harness, Role::Button, TRY_ON);
    click_role(&mut harness, Role::Button, "Behalten");
    wait_for(&mut harness, "the saved theme", |_| {
        server.themes.lock().custom_themes.len() == 1
    });
    wait_for(&mut harness, "the bar to go", |h| {
        h.query_by_label(SHOWN).is_none()
    });
    assert!(!is_dark(&harness));
    let saved = server.themes.lock().clone();
    assert_eq!(saved.custom_themes[0].name, "Strand");
    assert_eq!(saved.active, saved.custom_themes[0].id);
    assert_ne!(saved.active, "custom-strand");
}

/// With the keyboard on the card's button, where Esc else goes to the
/// message and on to the composer.
#[test]
fn the_first_esc_ends_a_theme_tried_on_with_the_keyboard() {
    let _config = TempConfig::new("theme-file-keys");
    let api = api(&Arc::new(Server::default()));
    let mut harness = launcher(&api, &channel(ALLGEMEIN));
    wait_for_label(&mut harness, TRY_ON);
    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(3);
    // The paperclip, the message; then its controls, the author first.
    for _ in 0..2 {
        harness.key_press_modifiers(egui::Modifiers::SHIFT, Key::Tab);
        harness.run_steps(3);
    }
    for _ in 0..2 {
        harness.key_press(Key::ArrowRight);
        harness.run_steps(3);
    }
    let focused = focused_label(&harness).unwrap_or_default();
    assert!(focused.contains(TRY_ON), "{focused}");
    harness.key_press(Key::Enter);
    wait_for(&mut harness, "the light theme", |h| !is_dark(h));
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(is_dark(&harness));
}

/// A theme chosen in "Darstellung" shows, also the one in use.
#[test]
fn a_theme_chosen_in_darstellung_ends_the_one_tried_on() {
    let _config = TempConfig::new("theme-file-chosen");
    let server = Arc::new(Server::default());
    let api = api(&server);
    let mut harness = launcher(&api, &channel(ALLGEMEIN));
    for (mode, dark) in [("Dunkel", true), ("Hell", false), ("Hell", false)] {
        go(&mut harness, &channel(ALLGEMEIN));
        click_role(&mut harness, Role::Button, TRY_ON);
        wait_for_label(&mut harness, SHOWN);
        go(&mut harness, "/settings/appearance");
        click_role(&mut harness, Role::RadioButton, mode);
        wait_for(&mut harness, "the bar to go", |h| {
            h.query_by_label(SHOWN).is_none()
        });
        wait_for(&mut harness, mode, |h| is_dark(h) == dark);
        wait_until_idle(&mut harness);
    }
    assert_eq!(server.themes.lock().active, "light");
}

#[test]
fn a_theme_file_is_not_kept_beyond_the_limit() {
    let _config = TempConfig::new("theme-file-limit");
    let server = Arc::new(Server::default());
    server.themes.lock().custom_themes = (0..50)
        .map(|n| {
            let mut theme = strand();
            theme["id"] = json!(format!("custom-{n}"));
            serde_json::from_value(theme).expect("a theme")
        })
        .collect();
    let api = api(&server);
    let mut harness = launcher(&api, &channel(ALLGEMEIN));
    click_role(&mut harness, Role::Button, "Behalten: Strand");
    wait_for_label(&mut harness, gelabber_i18n::themes::error_too_many());
    assert!(!api.saw("PUT /me/themes/v2"));
    assert!(is_dark(&harness));
}

/// A new theme looked at in the app: it is still in the editor afterwards,
/// and "Behalten" saves it.
#[test]
fn a_draft_is_tried_on_across_the_app() {
    let _config = TempConfig::new("theme-draft-try");
    let server = Arc::new(Server::default());
    let api = api(&server);
    let mut harness = launcher(&api, "/settings/themes");
    harness.set_size(egui::vec2(1280.0, 1600.0));
    click_first(&mut harness, "Als eigenes Theme kopieren");
    click_role(&mut harness, Role::Button, "Zufällige Farben");
    has_in_view(
        &harness,
        &["Speichern und anwenden", "Senden an …", "Abbrechen"],
    );
    click_role(&mut harness, Role::Button, "Anprobieren");
    let shown = "„Gelabber Dunkel – Eigene“ wird angezeigt";
    wait_for_label(&mut harness, shown);
    let tried = Theme::of(&harness.ctx).c.accent;

    // Without a question: the draft is not lost.
    go(&mut harness, &channel(ALLGEMEIN));
    wait_for_label(&mut harness, TRY_ON);
    wait_for_label(&mut harness, shown);
    click_role(&mut harness, Role::Button, "Zurück");
    go(&mut harness, "/settings/themes");
    click_role(&mut harness, Role::Button, "Anprobieren");
    wait_for_label(&mut harness, shown);
    assert_eq!(Theme::of(&harness.ctx).c.accent, tried);
    assert!(!api.saw("PUT /me/themes/v2"), "the draft is not saved");

    click_role(&mut harness, Role::Button, "Behalten");
    wait_for(&mut harness, "the saved theme", |_| {
        server.themes.lock().custom_themes.len() == 1
    });
    wait_for(&mut harness, "the editor to close", |h| {
        h.query_by_label("Zufällige Farben").is_none()
    });
    has_in_view(&harness, &["Bearbeiten", "Exportieren", "Senden an …"]);
    assert_eq!(Theme::of(&harness.ctx).c.accent, tried);
}

/// Discarding what was typed into the profile discards only that: the draft
/// is still in the editor.
#[test]
fn a_draft_outlives_a_discarded_profile() {
    let _config = TempConfig::new("theme-draft-profile");
    let api = api(&Arc::new(Server::default()));
    let mut harness = launcher(&api, "/settings/themes");
    harness.set_size(egui::vec2(1280.0, 1600.0));
    click_first(&mut harness, "Als eigenes Theme kopieren");
    click_role(&mut harness, Role::Button, "Zufällige Farben");
    click_role(&mut harness, Role::Button, "Anprobieren");
    wait_for_label(&mut harness, "„Gelabber Dunkel – Eigene“ wird angezeigt");
    let tried = Theme::of(&harness.ctx).c.accent;

    go(&mut harness, "/settings/profile");
    wait_for_label(&mut harness, "Name");
    click_role(&mut harness, Role::Button, "Zurück");
    crate::screens::auth::tests::type_into(&mut harness, "Name", " Marie");
    wait_for_label(&mut harness, "Speichern");
    harness.key_press(Key::Escape);
    wait_for_label(&mut harness, "Ungespeicherte Änderungen verwerfen?");
    controls::answer_for_test(&harness.ctx.clone(), "card-leave", true);
    wait_until(&mut harness, "the settings to close", |h| {
        let app = h.state_mut().app().expect("the app");
        !matches!(app.nav().route(), Route::Settings(_))
    });

    go(&mut harness, "/settings/themes");
    click_role(&mut harness, Role::Button, "Anprobieren");
    wait_for(&mut harness, "the draft's colours", |h| {
        Theme::of(&h.ctx).c.accent == tried
    });
}

/// "Senden an …" puts the theme's file and name into the channel, and says
/// so when the server turns it down.
#[test]
fn a_theme_is_sent_to_a_channel() {
    let _config = TempConfig::new("theme-send");
    let server = Arc::new(Server::default());
    let api = api(&server);
    let mut harness = launcher(&api, "/settings/themes");
    harness.set_size(egui::vec2(1280.0, 1600.0));
    click_role(&mut harness, Role::Button, "Senden an …");
    wait_for_label(&mut harness, "Theme senden an …");
    wait_until_idle(&mut harness);
    harness.event(egui::Event::Text("allgemein".into()));
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    wait_for(&mut harness, "the message", |_| {
        !server.texts.lock().is_empty()
    });
    assert_eq!(*server.texts.lock(), ["Gelabber Dunkel"]);
    assert_eq!(
        *server.files.lock(),
        ["Gelabber-Dunkel.gelabber-theme.json"]
    );
    wait_for_text(
        &mut harness,
        "Das Theme an #allgemein wurde nicht gesendet. \
         Du darfst hier keine Nachrichten senden.",
    );
}
