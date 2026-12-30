//! Saving messages for later and their reminders (GEL-120), against a
//! stand-in API that keeps the bookmarks.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::tests_menu::open_group;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_last, launcher, wait_for, wait_for_label,
    wait_for_text, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const TITLE: &str = "Gespeichert";
const RULES: &str = "Lest die Regeln zuerst";

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

/// Mia's rules, her question after them, and a line the server wrote.
fn message(n: u8) -> Value {
    let content = match n {
        1 => RULES,
        2 => "Wer kommt mit?",
        _ => "Mia hat etwas getan",
    };
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": MIA, "name": "Mia", "avatar_url": null},
        "content": content, "attachments": [],
        "created_at": format!("2026-11-05T16:{n:02}:00Z"), "edited_at": null,
        "revision": 0, "created_order": n,
        "system": (n == 3).then(|| json!({"kind": "later", "params": {}})),
    })
}

struct Kept {
    message: u8,
    remind_at: Option<DateTime<Utc>>,
    due: bool,
    /// The account still reads the message.
    visible: bool,
}

fn kept(message: u8) -> Kept {
    Kept {
        message,
        remind_at: None,
        due: false,
        visible: true,
    }
}

fn due(message: u8) -> Kept {
    Kept {
        remind_at: Some(Utc::now() - Duration::hours(1)),
        due: true,
        ..kept(message)
    }
}

impl Kept {
    fn mark(&self) -> Value {
        json!({"message_id": id(self.message), "remind_at": self.remind_at, "due": self.due})
    }

    fn row(&self) -> Value {
        let mut row = self.mark();
        row["created_at"] = json!("2026-12-19T08:00:00Z");
        row["saved"] = match self.visible {
            true => json!({
                "message": message(self.message), "server_id": HOME, "server_name": "Zuhause",
                "channel_name": "allgemein", "channel_kind": "text", "peer": null,
            }),
            false => Value::Null,
        };
        row
    }
}

/// The bookmarks the stand-in keeps, the newest first.
struct Server {
    kept: Mutex<Vec<Kept>>,
    full: bool,
}

impl Server {
    fn new(kept: Vec<Kept>) -> Self {
        Self {
            kept: Mutex::new(kept),
            full: false,
        }
    }

    fn answer(&self, method: &str, path: &str, body: &Value) -> Option<Reply> {
        if path == format!("/channels/{ALLGEMEIN}/messages") {
            return Some(Reply::json(
                json!({"messages": [message(1), message(2), message(3)], "has_more": false}),
            ));
        }
        let Some(rest) = path.strip_prefix("/me/bookmarks") else {
            return workspace(method, path);
        };
        let mut kept = self.kept.lock();
        match rest {
            "" => {
                let rows: Vec<Value> = kept.iter().map(Kept::row).collect();
                return Some(Reply::json(json!({ "bookmarks": rows })));
            }
            "/marks" => {
                let marks: Vec<Value> = kept.iter().map(Kept::mark).collect();
                return Some(Reply::json(json!({ "marks": marks })));
            }
            _ => {}
        }
        let n: u8 = rest[rest.len() - 2..].parse().expect("a message");
        let at = kept.iter().position(|k| k.message == n);
        if method == "DELETE" {
            kept.retain(|k| k.message != n);
            return Some(Reply::status(204, Value::Null));
        }
        let Some(at) = at.or_else(|| {
            let saves = method == "PUT" && !self.full;
            saves.then(|| {
                kept.insert(0, self::kept(n));
                0
            })
        }) else {
            return Some(Reply::error(409, "bookmarks_full"));
        };
        if let Some(remind_at) = body.get("remind_at") {
            kept[at].remind_at = serde_json::from_value(remind_at.clone()).expect("a time");
            kept[at].due = false;
        }
        Some(Reply::json(kept[at].mark()))
    }

    /// Opens the channel.
    fn open(self) -> (Arc<Self>, FakeApi, Harness) {
        let server = Arc::new(self);
        let answers = server.clone();
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            let body = serde_json::from_str(body).unwrap_or_default();
            answers.answer(method, path, &body)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, RULES);
        wait_until_idle(&mut harness);
        (server, api, harness)
    }

    fn reminder(&self) -> Option<DateTime<Utc>> {
        self.kept.lock().first()?.remind_at
    }
}

fn open_menu(harness: &mut Harness) {
    harness.get_by_label(RULES).click_secondary();
    wait_for_label(harness, "Später");
}

fn marks(harness: &egui_kittest::Harness<'_, Launcher>) -> usize {
    harness
        .query_all_by_role_and_label(Role::Image, TITLE)
        .count()
}

/// The list opens from the inbox.
fn open_list(harness: &mut Harness, button: &str) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
    wait_for_label(harness, "Erwähnungen");
    // A saved message has a mark of the same name.
    let named = button.to_owned();
    wait_for(harness, "the button of the inbox", move |h| {
        h.query_all_by_role_and_label(Role::Button, &named)
            .next()
            .is_some()
    });
    click_last(harness, Role::Button, button);
    wait_for(harness, "the list instead of the inbox", |h| {
        h.query_by_label("Erwähnungen").is_none()
    });
    wait_until_idle(harness);
}

#[test]
fn a_message_is_saved_marked_and_taken_out_again() {
    let _config = TempConfig::new("bookmarks-menu");
    let (server, _api, mut harness) = Server::new(Vec::new()).open();
    assert_eq!(marks(&harness), 0);
    open_menu(&mut harness);
    click(&mut harness, "Später");
    wait_for(&mut harness, "the mark", |h| marks(h) == 1);
    assert_eq!(server.kept.lock().len(), 1);

    open_menu(&mut harness);
    let later = harness.get_by_label("Später");
    assert_eq!(later.accesskit_node().toggled(), Some(Toggled::True));
    click(&mut harness, "Später");
    wait_for(&mut harness, "the mark to go", |h| marks(h) == 0);
    assert!(server.kept.lock().is_empty());
}

#[test]
fn a_reminder_saves_the_message_and_can_be_changed() {
    let _config = TempConfig::new("bookmarks-remind");
    let (server, _api, mut harness) = Server::new(Vec::new()).open();
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Erinnern…");
    click(&mut harness, "Erinnern…");
    for preset in ["In 30 Minuten", "In 1 Stunde", "Morgen um 09:00"] {
        wait_for_label(&mut harness, preset);
    }
    click(&mut harness, "In 3 Stunden");
    wait_for_text(&mut harness, "Erinnerung: ");
    let ahead = server.reminder().expect("a reminder") - Utc::now();
    assert!((170..=180).contains(&ahead.num_minutes()), "{ahead}");
    assert_eq!(marks(&harness), 1);

    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Erinnerung ändern…");
    click(&mut harness, "Erinnerung ändern…");
    click(&mut harness, "Morgen um 09:00");
    wait_for(&mut harness, "tomorrow at nine", |_| {
        let at = server.reminder().expect("a reminder");
        at.with_timezone(&chrono::Local).format("%H:%M").to_string() == "09:00"
    });
}

/// The 501st is refused: the menu says it in a toast, the reminder's
/// dialog itself, which stays open.
#[test]
fn a_full_list_says_to_remove_some_first() {
    const FULL: &str = "Höchstens 500 gespeichert. Entferne zuerst eine.";
    let _config = TempConfig::new("bookmarks-full");
    let full = Server {
        full: true,
        ..Server::new(Vec::new())
    };
    let (_server, _api, mut harness) = full.open();
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Erinnern…");
    click(&mut harness, "Erinnern…");
    click(&mut harness, "In 1 Stunde");
    wait_for(&mut harness, "the reason in the dialog", |h| {
        let time = h.query_by_role_and_label(Role::TextInput, "Uhrzeit");
        time.is_some_and(|f| f.accesskit_node().description().as_deref() == Some(FULL))
    });
    click_last(&mut harness, Role::Button, "Abbrechen");
    open_menu(&mut harness);
    click(&mut harness, "Später");
    wait_for_text(&mut harness, FULL);
    assert_eq!(marks(&harness), 0);
}

/// The inbox's button names the reminder that is due; "Erledigt" ends it
/// and keeps the bookmark, "Entfernen" takes it out.
#[test]
fn the_list_ends_a_due_reminder_and_removes_a_bookmark() {
    let _config = TempConfig::new("bookmarks-list");
    let (server, _api, mut harness) = Server::new(vec![due(1), kept(2)]).open();
    open_list(&mut harness, "Gespeichert, 1 Erinnerung fällig");
    wait_for_text(&mut harness, "Fällig seit: ");
    assert_eq!(
        harness.query_all_by_label("#allgemein · Zuhause").count(),
        2
    );
    assert_eq!(harness.query_all_by_label("Erledigt").count(), 1);
    click(&mut harness, "Erledigt");
    wait_for(&mut harness, "the reminder to end", |h| {
        server.reminder().is_none() && h.query_by_label_contains("Fällig seit").is_none()
    });
    assert_eq!(server.kept.lock().len(), 2);
    // The newest first: the rules go, the question stays.
    let first = harness.query_all_by_label("Entfernen").next();
    first.expect("a row").click();
    wait_for(&mut harness, "one row", |h| {
        h.query_all_by_label("Entfernen").count() == 1
    });
    assert_eq!(server.kept.lock()[0].message, 2);
}

#[test]
fn the_list_jumps_to_the_message() {
    let _config = TempConfig::new("bookmarks-jump");
    let (_server, _api, mut harness) = Server::new(vec![kept(1)]).open();
    open_list(&mut harness, TITLE);
    click(&mut harness, "Springen");
    wait_for(&mut harness, "the list to close", |h| {
        h.query_by_label("Springen").is_none()
    });
    let chat = super::chat_state(&harness.ctx);
    wait_for(&mut harness, "the message", |_| {
        let chat = chat.lock();
        let highlighted = chat.panes.values().find_map(|p| p.highlight);
        highlighted.is_some_and(|(m, _)| m.to_string() == id(1))
    });
}

/// Nothing of a message out of reach shows but that it is, and it can be
/// removed.
#[test]
fn a_message_out_of_reach_can_only_be_removed() {
    let _config = TempConfig::new("bookmarks-gone");
    let gone = Kept {
        visible: false,
        ..due(9)
    };
    let (_server, _api, mut harness) = Server::new(vec![gone]).open();
    open_list(&mut harness, "Gespeichert, 1 Erinnerung fällig");
    wait_for_label(&mut harness, "Nachricht nicht mehr verfügbar");
    for action in ["Springen", "Erledigt", "Erinnerung ändern…"] {
        assert!(harness.query_by_label(action).is_none(), "{action}");
    }
    click(&mut harness, "Entfernen");
    wait_for_label(&mut harness, "Keine gespeicherten Nachrichten.");
}

/// What another device saved shows here with the gateway's frame.
#[test]
fn a_bookmark_of_another_device_shows_here() {
    let _config = TempConfig::new("bookmarks-sync");
    let (server, api, mut harness) = Server::new(Vec::new()).open();
    *server.kept.lock() = vec![due(1)];
    api.gateway.push(json!({"op": "bm"}));
    wait_for(&mut harness, "the mark", |h| marks(h) == 1);
    wait_for(&mut harness, "the reminder at the account", |h| {
        let account = h.query_by_label("Lena, Gespeichert, 1 Erinnerung fällig");
        account.is_some()
    });
}

#[test]
fn nothing_of_it_shows_where_it_does_not_go() {
    let _config = TempConfig::new("bookmarks-none");
    let (_server, _api, mut harness) = Server::new(Vec::new()).open();
    // A line the server wrote: the row, then its text.
    let line = harness.query_all_by_label_contains("Mia hat etwas getan");
    line.last().expect("the line").click_secondary();
    wait_for_label(&mut harness, "Kopieren");
    assert!(harness.query_by_label("Später").is_none());
}
