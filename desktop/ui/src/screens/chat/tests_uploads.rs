//! Files on their way through the app (GEL-307): renamed before sending,
//! taken back while they upload, and dropped on the window.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gelabber_client::OutgoingFile;
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};

use super::composer::Replying;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_role_now, launcher, lena, wait_for,
    wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

type App = egui_kittest::Harness<'static, crate::setup::Launcher>;

/// What the stand-in API was sent, and whether uploads are answered.
#[derive(Default)]
struct Sent {
    presigned: Mutex<Vec<Value>>,
    messages: Mutex<Vec<Value>>,
    held: Mutex<bool>,
    released: Condvar,
}

impl Sent {
    fn release(&self) {
        *self.held.lock() = false;
        self.released.notify_all();
    }
}

/// Wohnzimmer, where Lena writes and attaches files.
fn api(sent: &Arc<Sent>) -> FakeApi {
    let sent = sent.clone();
    FakeApi::start(true, move |method, path, body| {
        let body = || serde_json::from_str::<Value>(body).unwrap_or_default();
        if method == "PUT" && path.starts_with("/upload/") {
            let mut held = sent.held.lock();
            while *held {
                sent.released.wait(&mut held);
            }
            return Some(Reply::json(Value::Null));
        }
        if method == "POST" && path == format!("/channels/{ALLGEMEIN}/attachments") {
            let asked = body();
            sent.presigned.lock().push(asked.clone());
            let id = uuid::Uuid::new_v4();
            return Some(Reply::json(json!({
                "id": id, "upload_url": format!("/upload/{id}"), "headers": {}, "expires_in": 900,
                "attachment": {"id": id, "filename": asked["filename"],
                               "content_type": asked["content_type"], "size": asked["size"]},
            })));
        }
        if method == "POST" && path == format!("/channels/{ALLGEMEIN}/messages") {
            sent.messages.lock().push(body());
            return Some(Reply::error(403, "forbidden"));
        }
        if path == "/auth/session" {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": "0.24.0", "attachment_spoilers": true,
            })));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(Value::as_array_mut)
        {
            list.extend([json!("send_messages"), json!("send_files")]);
        }
        Some(reply)
    })
}

/// #allgemein with `files` attached.
fn open_with(api: &FakeApi, files: Vec<OutgoingFile>) -> App {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    composer(&harness, |c| c.files = files);
    wait_until_idle(&mut harness);
    harness
}

fn composer<R>(harness: &App, f: impl FnOnce(&mut super::ComposerState) -> R) -> R {
    let state = super::chat_state(&harness.ctx);
    let mut chat = state.lock();
    let channel = ALLGEMEIN.parse().expect("an id");
    f(chat.composers.entry(channel).or_default())
}

fn file(name: &str, content_type: &str) -> OutgoingFile {
    OutgoingFile {
        filename: name.into(),
        content_type: content_type.into(),
        data: Arc::new(vec![1; 2048]),
        description: None,
        voice: None,
        spoiler: false,
    }
}

fn name_error(harness: &App) -> Option<String> {
    let field = harness.get_by_role_and_label(Role::TextInput, "Dateiname");
    field.accesskit_node().description()
}

/// The pencil opens the name with the part before the extension selected:
/// what is typed replaces it. The type stays, and an empty name is refused.
#[test]
fn a_file_is_renamed_before_it_is_sent() {
    let _config = TempConfig::new("rename-upload");
    let sent = Arc::new(Sent::default());
    let api = api(&sent);
    let mut harness = open_with(
        &api,
        vec![
            file("IMG_1.png", "image/png"),
            file("daten.csv", "text/csv"),
        ],
    );
    click(&mut harness, "Anhang bearbeiten: IMG_1.png");
    wait_for_label(&mut harness, "Beschreibung (Alt-Text)");
    harness.event(egui::Event::Text("Strand".into()));
    harness.run_steps(2);
    let field = harness.get_by_role_and_label(Role::TextInput, "Dateiname");
    assert_eq!(
        field.accesskit_node().value().as_deref(),
        Some("Strand.png")
    );
    harness.key_press(egui::Key::Enter);
    wait_for_label(&mut harness, "Anhang bearbeiten: Strand.png");

    // A file that is no picture has no alt text.
    click(&mut harness, "Anhang bearbeiten: daten.csv");
    wait_for_label(&mut harness, "Dateiname");
    assert!(harness.query_by_label("Beschreibung (Alt-Text)").is_none());
    harness.key_press(egui::Key::Backspace);
    harness.run_steps(2);
    assert_eq!(
        name_error(&harness).as_deref(),
        Some("Gib einen Dateinamen ein.")
    );
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert!(name_error(&harness).is_some(), "the dialog stays");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.event(egui::Event::Text("Umfrage.html".into()));
    harness.run_steps(2);
    assert_eq!(name_error(&harness), None);
    click(&mut harness, "Speichern");
    wait_for_label(&mut harness, "Anhang bearbeiten: Umfrage.html");

    click(&mut harness, "Nachricht an #allgemein");
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "both uploads", |_| {
        sent.presigned.lock().len() == 2
    });
    let asked: Vec<_> = sent
        .presigned
        .lock()
        .iter()
        .map(|p| (p["filename"].clone(), p["content_type"].clone()))
        .collect();
    assert_eq!(
        asked,
        [
            (json!("Strand.png"), json!("image/png")),
            (json!("Umfrage.html"), json!("text/csv"))
        ]
    );
}

/// "Als Spoiler markieren" in the dialog goes with the message; the chip and
/// the row on its way say so (GEL-112).
#[test]
fn a_file_is_sent_as_a_spoiler() {
    let _config = TempConfig::new("send-spoiler");
    let sent = Arc::new(Sent::default());
    let api = api(&sent);
    let files = ["Ende.pdf", "Plan.pdf"].map(|name| file(name, "application/pdf"));
    let mut harness = open_with(&api, files.into());
    click(&mut harness, "Anhang bearbeiten: Ende.pdf");
    wait_for_label(&mut harness, "Als Spoiler markieren");
    wait_until_idle(&mut harness);
    click(&mut harness, "Als Spoiler markieren");
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the dialog to close", |h| {
        h.query_by_label("Als Spoiler markieren").is_none()
    });
    click(&mut harness, "Nachricht an #allgemein");
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the message", |_| {
        !sent.messages.lock().is_empty()
    });
    let body = sent.messages.lock()[0].clone();
    assert_eq!(
        body["attachment_spoilers"],
        json!({body["attachment_ids"][0].as_str().expect("an id"): true})
    );
    wait_for_label(&mut harness, "Spoiler anzeigen");
    assert!(harness.query_by_label_contains("Ende.pdf").is_none());
    assert!(harness.query_by_label_contains("Plan.pdf").is_some());
}

/// "Abbrechen" while a file goes up puts text, files and reply back; with
/// other files attached meanwhile that do not fit beside them, the row
/// stays and can go again.
#[test]
fn an_upload_is_cancelled_into_the_composer() {
    let _config = TempConfig::new("cancel-upload");
    let sent = Arc::new(Sent::default());
    *sent.held.lock() = true;
    let api = api(&sent);
    let mut harness = open_with(&api, vec![file("plan.pdf", "application/pdf"); 2]);
    let reply = Replying {
        id: uuid::Uuid::from_u128(9),
        author_id: uuid::Uuid::from_u128(0x7c),
        author_name: "Jonas".into(),
        notify: false,
    };
    composer(&harness, |c| {
        c.reply = Some(reply.clone());
        c.draft = "Der Plan".into();
        c.focus = true;
    });
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the upload", |h| {
        h.query_by_label_contains("Wird hochgeladen … ").is_some()
            && h.query_by_label("Wartet").is_some()
    });
    composer(&harness, |c| c.draft = "Und noch was".into());
    click_role_now(&mut harness, Role::Button, "Abbrechen");
    wait_for(&mut harness, "the row to go", |h| {
        h.query_by_label_contains("Wird hochgeladen").is_none()
            && h.query_by_label("Nicht gesendet").is_none()
    });
    composer(&harness, |c| {
        assert_eq!(c.draft, "Und noch was\nDer Plan");
        assert_eq!(c.files.len(), 2);
        assert_eq!(c.reply, Some(reply.clone()));
    });

    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the second upload", |h| {
        h.query_by_label_contains("Wird hochgeladen … ").is_some()
    });
    composer(&harness, |c| {
        c.files = vec![file("foto.png", "image/png"); 9];
    });
    harness.run_steps(2);
    click_role_now(&mut harness, Role::Button, "Abbrechen");
    wait_for_label(&mut harness, "Lena, Nicht gesendet");
    composer(&harness, |c| {
        assert_eq!((c.files.len(), c.draft.as_str()), (9, ""));
        assert_eq!(
            c.file_error.as_deref(),
            Some("Sende oder entferne zuerst, was hier angehängt ist.")
        );
    });
    assert!(sent.messages.lock().is_empty());
    sent.release();
    click_role_now(&mut harness, Role::Button, "Erneut senden");
    wait_for(&mut harness, "the message", |_| {
        !sent.messages.lock().is_empty()
    });
    let message = sent.messages.lock()[0].clone();
    assert_eq!(message["content"], "Und noch was\nDer Plan");
    assert_eq!(message["attachment_ids"].as_array().map(Vec::len), Some(2));
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("read on the UI thread")
    }
}

const HINT: &str = "Zieh Dateien auf den Chat, um sie anzuhängen.";
const PANE_HINT: &str = "Loslassen zum Anhängen";
const NOTHING: &str = "Nichts angehängt. Zieh Dateien auf den Chat.";

fn hover(harness: &mut App) {
    harness.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("liste.txt".into()),
        mime: String::new(),
    });
    harness.run_steps(2);
}

/// Lets go of a file that is not there: whoever takes it finds nothing to
/// attach, and nobody reads it here.
fn drop_file(harness: &mut App) {
    harness.input_mut().hovered_files.clear();
    let missing = Dropped("/nirgendwo/liste.txt".into());
    harness.input_mut().dropped_files.push(Arc::new(missing));
    harness.run_steps(3);
}

/// Over the chat the pane says it takes them and the rest of the window
/// where to go; a drop there is the chat's.
#[test]
fn the_chat_takes_files_and_the_window_beside_it_points_there() {
    let _config = TempConfig::new("drop-chat");
    let api = api(&Arc::default());
    let mut harness = open_with(&api, Vec::new());
    assert!(harness.query_by_label(HINT).is_none());
    hover(&mut harness);
    harness.get_by_label(PANE_HINT);
    let hint = harness.get_by_label(HINT).rect();
    let field = harness
        .get_by_role_and_label(Role::MultilineTextInput, "Nachricht an #allgemein")
        .rect();
    assert!(
        hint.right() < field.left() || hint.left() > field.right(),
        "beside the pane: {hint:?}, {field:?}"
    );
    drop_file(&mut harness);
    assert!(harness.query_by_label(HINT).is_none());
    assert!(harness.query_by_label(NOTHING).is_none());
}

/// Where nothing takes files, also under a dialog over the chat, the hint
/// says where they go, and a drop says that nothing was attached.
#[test]
fn files_nobody_takes_are_sent_to_the_chat() {
    let _config = TempConfig::new("drop-nowhere");
    let api = api(&Arc::default());
    let mut harness = open_with(&api, vec![file("plan.pdf", "application/pdf")]);
    click(&mut harness, "Anhang bearbeiten: plan.pdf");
    wait_for_label(&mut harness, "Dateiname");
    hover(&mut harness);
    assert!(harness.query_by_label(PANE_HINT).is_none());
    let hint = harness.get_by_label(HINT).rect();
    let window = harness.ctx.content_rect();
    assert!((hint.center() - window.center()).length() < 1.0, "{hint:?}");
    drop_file(&mut harness);
    harness.get_by_label(NOTHING);
    assert_eq!(composer(&harness, |c| c.files.len()), 1);
}

/// "Profil" takes a dropped picture itself.
#[test]
fn a_page_with_its_own_picture_shows_no_hint() {
    let _config = TempConfig::new("drop-profile");
    let api = api(&Arc::default());
    let mut harness = launcher(&api, "/settings/profile");
    wait_for_label(&mut harness, "Bannerbild hochladen");
    hover(&mut harness);
    assert!(harness.query_by_label(HINT).is_none());
    drop_file(&mut harness);
    assert!(harness.query_by_label(NOTHING).is_none());
}
