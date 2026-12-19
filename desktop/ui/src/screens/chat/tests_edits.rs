//! Emptying a message and taking single files off it (GEL-108) against the
//! stand-in API.

use std::sync::Arc;

use egui::Key;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, launcher, lena, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const FIELD: &str = "Nachricht an #allgemein";
const MESSAGE: &str = "00000000-0000-4000-8000-000000000101";
const PLAN: &str = "00000000-0000-4000-8000-0000000002a1";
const LIST: &str = "00000000-0000-4000-8000-0000000002a2";

/// #allgemein with one message of Lena's and its `files` (id, name), and
/// what the app writes to it as "METHOD body".
struct Server {
    message: Mutex<Value>,
    written: Mutex<Vec<String>>,
    /// Edits are turned down.
    refuses: Mutex<bool>,
    /// The session answer says that an edit can remove attachments.
    removes: bool,
    /// It says that attachments can be spoilers.
    marks: bool,
}

impl Server {
    fn new(content: &str, files: &[(&str, &str)], removes: bool) -> Arc<Self> {
        let files: Vec<Value> = files
            .iter()
            .map(|(id, name)| {
                json!({"id": id, "filename": name, "content_type": "application/pdf", "size": 2048})
            })
            .collect();
        Arc::new(Self {
            message: Mutex::new(json!({
                "id": MESSAGE, "channel_id": ALLGEMEIN,
                "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                "content": content, "attachments": files,
                "created_at": "2026-11-05T16:21:00Z", "edited_at": null,
                "revision": 0, "created_order": 1,
            })),
            written: Mutex::default(),
            refuses: Mutex::new(false),
            removes,
            marks: removes,
        })
    }

    fn answer(&self, method: &str, path: &str, body: &str) -> Option<Reply> {
        if path == format!("/messages/{MESSAGE}") {
            self.written
                .lock()
                .push(format!("{method} {body}").trim().to_owned());
            if method == "DELETE" {
                return Some(Reply::status(204, Value::Null));
            }
            if *self.refuses.lock() {
                return Some(Reply::error(503, "internal"));
            }
            let body: Value = serde_json::from_str(body).ok()?;
            let mut message = self.message.lock();
            message["content"] = body["content"].clone();
            message["revision"] = json!(message["revision"].as_i64()? + 1);
            if let Some(marks) = body["attachment_spoilers"].as_object() {
                for file in message["attachments"].as_array_mut()? {
                    if let Some(spoiler) = marks.get(file["id"].as_str()?) {
                        file["spoiler"] = spoiler.clone();
                    }
                }
            }
            if let Some(gone) = body["remove_attachment_ids"].as_array() {
                let files = message["attachments"].as_array_mut()?;
                files.retain(|file| !gone.contains(&file["id"]));
            }
            return Some(Reply::json(message.clone()));
        }
        match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": "0.24.0", "attachment_removal": self.removes,
                "attachment_spoilers": self.marks,
            }))),
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(
                json!({"messages": [*self.message.lock()], "has_more": false}),
            )),
            _ => {
                let mut reply = workspace(method, path)?;
                if let Some(list) = reply.body.get_mut("permissions") {
                    *list = json!(["send_messages"]);
                }
                Some(reply)
            }
        }
    }

    /// Opens the channel and the editor on the message (↑ in the composer).
    fn edit(self: &Arc<Self>) -> (FakeApi, Harness) {
        let server = self.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            server.answer(method, path, body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, FIELD);
        wait_until_idle(&mut harness);
        click(&mut harness, FIELD);
        harness.run_steps(2);
        harness.key_press(Key::ArrowUp);
        wait_for_label(&mut harness, "Speichern");
        wait_until_idle(&mut harness);
        (api, harness)
    }

    fn written(&self) -> Vec<String> {
        self.written.lock().clone()
    }
}

/// The draft of the open editor.
fn editing(harness: &egui_kittest::Harness<'_, Launcher>) -> Option<String> {
    let chat = super::chat_state(&harness.ctx);
    let chat = chat.lock();
    let mut panes = chat.panes.values();
    panes.find_map(|p| p.editing.as_ref().map(|(_, draft)| draft.clone()))
}

fn clear(harness: &mut Harness) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.key_press(Key::Backspace);
    harness.run_steps(2);
    assert_eq!(editing(harness).as_deref(), Some(""));
}

/// Saving an emptied message asks to delete it and shows which one goes;
/// "Abbrechen" and Esc come back to the editor, "Löschen" deletes it.
#[test]
fn an_emptied_message_asks_to_be_deleted() {
    let _config = TempConfig::new("edit-emptied");
    let server = Server::new("Kommt ihr **heute**?\n||Um acht||", &[], true);
    let (_api, mut harness) = server.edit();
    clear(&mut harness);
    for close in ["Abbrechen", "Esc"] {
        harness.key_press(Key::Enter);
        wait_for_label(&mut harness, "Nachricht löschen?");
        wait_until_idle(&mut harness);
        harness.get_by_label("Kommt ihr heute?\n▒▒▒");
        harness.get_by_label("Das lässt sich nicht rückgängig machen.");
        harness.get_by_label("Halte Umschalt gedrückt, um diese Frage zu überspringen.");
        if close == "Esc" {
            harness.key_press(Key::Escape);
        } else {
            // The editor's "Abbrechen" lies under the dialog.
            crate::app::testkit::click_last(&mut harness, egui::accesskit::Role::Button, close);
        }
        wait_for(&mut harness, "the question to close", |h| {
            h.query_by_label("Nachricht löschen?").is_none()
        });
        wait_until_idle(&mut harness);
        assert_eq!(editing(&harness).as_deref(), Some(""), "{close}");
        // The editor has the keyboard again.
        harness.event(egui::Event::Text("x".into()));
        harness.run_steps(2);
        assert_eq!(editing(&harness).as_deref(), Some("x"), "{close}");
        clear(&mut harness);
    }
    assert!(server.written().is_empty());

    click(&mut harness, "Speichern");
    wait_for_label(&mut harness, "Nachricht löschen?");
    wait_until_idle(&mut harness);
    click(&mut harness, "Löschen");
    wait_for(&mut harness, "the delete", |_| !server.written().is_empty());
    wait_until_idle(&mut harness);
    assert_eq!(server.written(), ["DELETE"]);
    assert_eq!(editing(&harness), None);
}

/// A file taken off stays in the editor until the edit is saved and can be
/// put back; a refused edit opens again without it, and the next one
/// removes only that file.
#[test]
fn a_file_taken_off_goes_with_the_edit() {
    let _config = TempConfig::new("edit-remove-file");
    let files = [(PLAN, "Plan.pdf"), (LIST, "Liste.pdf")];
    let server = Server::new("Für heute", &files, true);
    let (_api, mut harness) = server.edit();
    click(&mut harness, "Plan.pdf entfernen");
    wait_for_label(&mut harness, "Plan.pdf behalten");
    click(&mut harness, "Plan.pdf behalten");
    wait_for_label(&mut harness, "Plan.pdf entfernen");
    click(&mut harness, "Plan.pdf entfernen");
    wait_for_label(&mut harness, "Plan.pdf behalten");
    assert!(server.written().is_empty());

    *server.refuses.lock() = true;
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the refused edit", |h| {
        !server.written().is_empty() && editing(h).is_some()
    });
    wait_for_label(&mut harness, "Plan.pdf behalten");
    harness.get_by_label("Liste.pdf entfernen");

    *server.refuses.lock() = false;
    wait_until_idle(&mut harness);
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the edit", |_| server.written().len() == 2);
    wait_until_idle(&mut harness);
    let sent = format!(r#"PATCH {{"content":"Für heute","remove_attachment_ids":["{PLAN}"]}}"#);
    assert_eq!(server.written(), [sent.clone(), sent]);
    assert_eq!(editing(&harness), None);
    assert!(harness.query_by_label_contains("Plan.pdf").is_none());
    assert!(harness.query_by_label_contains("Liste.pdf").is_some());
}

/// The checkbox under a file makes it a spoiler with the edit; a refused
/// edit opens again with the mark. The saved file is covered (GEL-112).
#[test]
fn a_file_becomes_a_spoiler_with_the_edit() {
    let _config = TempConfig::new("edit-mark-spoiler");
    let files = [(PLAN, "Plan.pdf"), (LIST, "Liste.pdf")];
    let server = Server::new("Für heute", &files, true);
    let (_api, mut harness) = server.edit();
    let mark = |name: &str| format!("Als Spoiler markieren: {name}");
    // Marked and unmarked again: nothing to send.
    click(&mut harness, &mark("Liste.pdf"));
    wait_until_idle(&mut harness);
    click(&mut harness, &mark("Liste.pdf"));
    wait_until_idle(&mut harness);
    click(&mut harness, &mark("Plan.pdf"));
    wait_until_idle(&mut harness);

    *server.refuses.lock() = true;
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the refused edit", |h| {
        !server.written().is_empty() && editing(h).is_some()
    });
    *server.refuses.lock() = false;
    wait_until_idle(&mut harness);
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the edit", |_| server.written().len() == 2);
    wait_for_label(&mut harness, "Spoiler anzeigen");
    let sent =
        format!(r#"PATCH {{"attachment_spoilers":{{"{PLAN}":true}},"content":"Für heute"}}"#);
    assert_eq!(server.written(), [sent.clone(), sent]);
    assert!(harness.query_by_label_contains("Plan.pdf").is_none());
    assert!(harness.query_by_label_contains("Liste.pdf").is_some());
    click(&mut harness, "Spoiler anzeigen");
    wait_for(&mut harness, "the file", |h| {
        h.query_by_label_contains("Plan.pdf").is_some()
    });
}

/// Text may go while a file stays; without either the save asks to delete
/// the message, files counted.
#[test]
fn a_message_keeps_text_or_a_file() {
    let _config = TempConfig::new("edit-last-file");
    let files = [(PLAN, "Plan.pdf"), (LIST, "Liste.pdf")];
    let server = Server::new("", &files, true);
    let (_api, mut harness) = server.edit();
    click(&mut harness, "Plan.pdf entfernen");
    click(&mut harness, "Liste.pdf entfernen");
    wait_for_label(&mut harness, "Liste.pdf behalten");
    click(&mut harness, "Speichern");
    wait_for_label(&mut harness, "Nachricht löschen?");
    harness.get_by_label("2 Anhänge");
    wait_until_idle(&mut harness);
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the question to close", |h| {
        h.query_by_label("Nachricht löschen?").is_none()
    });
    assert!(server.written().is_empty());
    click(&mut harness, "Liste.pdf behalten");
    wait_for_label(&mut harness, "Liste.pdf entfernen");
    click(&mut harness, "Speichern");
    wait_for(&mut harness, "the edit", |_| !server.written().is_empty());
    assert_eq!(
        server.written(),
        [format!(
            r#"PATCH {{"content":"","remove_attachment_ids":["{PLAN}"]}}"#
        )]
    );
}

/// A server before v0.24 ignores `remove_attachment_ids`: nothing is
/// offered there. remove in v0.25.
#[test]
fn an_older_server_offers_no_removal() {
    let _config = TempConfig::new("edit-old-server");
    let server = Server::new("Für heute", &[(PLAN, "Plan.pdf")], false);
    let (_api, harness) = server.edit();
    assert!(harness.query_by_label("Plan.pdf entfernen").is_none());
    assert!(
        harness
            .query_by_label_contains("Als Spoiler markieren")
            .is_none()
    );
}
