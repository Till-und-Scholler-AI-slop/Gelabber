//! Pinning a message and the pin list (GEL-116), against a stand-in API
//! that keeps the pins.

use std::sync::Arc;

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_last, focused_label, launcher, lena, wait_for,
    wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";
const TITLE: &str = "Angepinnte Nachrichten";
const TITLE_NEW: &str = "Angepinnte Nachrichten, neu angepinnt";

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000001{n:02}")
}

/// Mia's rules, her plan (a file alone), a message of someone blocked and a
/// line the server wrote, and a picture that is a spoiler.
fn message(n: u8) -> Value {
    let (author, name, content, files) = match n {
        1 => (MIA, "Mia", "Lest **die Regeln** zuerst", json!([])),
        2 => (
            MIA,
            "Mia",
            "",
            json!([{"id": id(50), "filename": "Plan.pdf", "content_type": "application/pdf",
                    "size": 2048}]),
        ),
        3 => (TROLL, "Troll", "Etwas Gemeines", json!([])),
        4 => (MIA, "Mia", "Mia hat etwas getan", json!([])),
        _ => (
            MIA,
            "Mia",
            "",
            json!([{"id": id(51), "filename": "Ende.png", "content_type": "image/png",
                    "size": 2048, "spoiler": true}]),
        ),
    };
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": author, "name": name, "avatar_url": null},
        "content": content, "attachments": files,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"), "edited_at": null,
        "revision": 0, "created_order": n,
        "system": (n == 4).then(|| json!({"kind": "later", "params": {}})),
    })
}

/// The pins the stand-in keeps, the newest first.
struct Server {
    pinned: Mutex<Vec<u8>>,
    unseen: Mutex<bool>,
    permission: &'static str,
    /// The session answer says that messages can be pinned.
    has_pins: bool,
}

impl Server {
    fn new(pinned: &[u8], permission: &'static str) -> Self {
        Self {
            pinned: Mutex::new(pinned.to_vec()),
            unseen: Mutex::default(),
            permission,
            has_pins: true,
        }
    }

    fn answer(&self, method: &str, path: &str) -> Option<Reply> {
        if path == "/auth/session" {
            return Some(Reply::json(json!({
                "user": lena(), "csrf_token": "csrf", "operator": false,
                "server_version": "0.24.0", "pins": self.has_pins,
            })));
        }
        if path == "/users/me/blocks" {
            return Some(Reply::json(json!([{
                "id": TROLL, "name": "Troll", "avatar_url": null,
                "created_at": "2026-11-01T00:00:00Z",
            }])));
        }
        if path == format!("/channels/{ALLGEMEIN}/messages") {
            return Some(Reply::json(
                json!({"messages": [message(1), message(2), message(3), message(4)], "has_more": false}),
            ));
        }
        let Some(rest) = path.strip_prefix(&format!("/channels/{ALLGEMEIN}/pins")) else {
            let mut reply = workspace(method, path)?;
            let server = match path {
                "/servers" => &mut reply.body[0],
                _ => &mut reply.body,
            };
            if server.get("permissions").is_some() {
                server["role"] = json!("member");
                server["permissions"] = json!(["view_channels", "send_messages", self.permission]);
            }
            return Some(reply);
        };
        let mut pinned = self.pinned.lock();
        match rest {
            "" => {
                let pin =
                    |n: &u8| json!({"message": message(*n), "pinned_at": "2026-12-19T08:00:00Z"});
                let pins: Vec<Value> = pinned.iter().map(pin).collect();
                return Some(Reply::json(
                    json!({"pins": pins, "unseen": *self.unseen.lock()}),
                ));
            }
            "/seen" => *self.unseen.lock() = false,
            one => {
                let n: u8 = one[one.len() - 2..].parse().expect("a message");
                pinned.retain(|m| *m != n);
                if method == "PUT" {
                    pinned.insert(0, n);
                }
            }
        }
        Some(Reply::status(204, Value::Null))
    }

    /// Opens the channel.
    fn open(self) -> (Arc<Self>, FakeApi, Harness) {
        let server = Arc::new(self);
        let answers = server.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| answers.answer(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Lest die Regeln zuerst");
        wait_until_idle(&mut harness);
        (server, api, harness)
    }
}

/// Opens the menu on Mia's rules.
fn open_menu(harness: &mut Harness) {
    harness
        .get_by_label("Lest die Regeln zuerst")
        .click_secondary();
    wait_for_label(harness, "Text kopieren");
}

#[test]
fn a_message_is_pinned_after_a_question_and_unpinned_from_its_menu() {
    let _config = TempConfig::new("pins-menu");
    let (server, _api, mut harness) = Server::new(&[], "pin_messages").open();
    open_menu(&mut harness);
    click(&mut harness, "Nachricht anpinnen");
    wait_for_label(&mut harness, "Nachricht anpinnen?");
    // Under the question and in its excerpt.
    let shown = harness.query_all_by_label("Lest die Regeln zuerst").count();
    assert_eq!(shown, 2);
    assert!(server.pinned.lock().is_empty());
    click_last(&mut harness, Role::Button, "Anpinnen");
    wait_for(&mut harness, "the pin", |_| *server.pinned.lock() == [1]);
    wait_until_idle(&mut harness);

    open_menu(&mut harness);
    assert!(harness.query_by_label("Nachricht anpinnen").is_none());
    click(&mut harness, "Nachricht abpinnen");
    wait_for(&mut harness, "the unpin", |_| {
        server.pinned.lock().is_empty()
    });
}

#[test]
fn a_line_the_server_wrote_is_not_offered_for_pinning() {
    let _config = TempConfig::new("pins-system");
    let (_server, _api, mut harness) = Server::new(&[], "pin_messages").open();
    // The row, then its text.
    let line = harness.query_all_by_label_contains("Mia hat etwas getan");
    line.last().expect("the line").click_secondary();
    wait_for_label(&mut harness, "Link kopieren");
    assert!(harness.query_by_label("Nachricht anpinnen").is_none());
}

/// The live frame brings the dot, which goes once the list is opened; the
/// list names files, unpins and jumps; Esc closes it.
#[test]
fn a_new_pin_shows_a_dot_until_the_list_is_opened() {
    let _config = TempConfig::new("pins-list");
    let (server, api, mut harness) = Server::new(&[], "manage_messages").open();
    harness.get_by_label(TITLE);
    *server.pinned.lock() = vec![2, 1];
    *server.unseen.lock() = true;
    api.gateway
        .push(json!({"op": "pin", "s": HOME, "c": ALLGEMEIN, "m": id(2), "on": true}));
    wait_for_label(&mut harness, TITLE_NEW);
    click(&mut harness, TITLE_NEW);
    wait_for(&mut harness, "the dot to go", |h| {
        !*server.unseen.lock() && h.query_by_label(TITLE_NEW).is_none()
    });
    wait_until_idle(&mut harness);
    harness.get_by_label("Plan.pdf");
    assert_eq!(harness.query_all_by_label("Springen").count(), 2);

    let first = harness.query_all_by_label("Abpinnen").next();
    first.expect("a pin").click();
    wait_for(&mut harness, "the unpin", |h| {
        *server.pinned.lock() == [1] && h.query_by_label("Plan.pdf").is_none()
    });
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the list to close", |h| {
        h.query_by_label("Springen").is_none()
    });
    assert_eq!(focused_label(&harness).as_deref(), Some(TITLE));

    let button = harness.get_by_role_and_label(Role::Button, TITLE);
    button.click();
    wait_for_label(&mut harness, "Springen");
    click(&mut harness, "Springen");
    wait_for(&mut harness, "the history", |h| {
        h.query_by_label("Springen").is_none()
    });
    let chat = super::chat_state(&harness.ctx);
    let highlighted = chat.lock().panes.values().find_map(|p| p.highlight);
    assert_eq!(highlighted.map(|(m, _)| m.to_string()), Some(id(1)));
}

/// What a blocked person wrote stays folded in the list, as in the chat.
#[test]
fn a_blocked_persons_pin_is_folded() {
    let _config = TempConfig::new("pins-blocked");
    let (_server, _api, mut harness) = Server::new(&[3], "pin_messages").open();
    click(&mut harness, TITLE);
    wait_for_label(&mut harness, "Zurück zum Chat");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Etwas Gemeines").is_none());
    click(&mut harness, "Anzeigen");
    wait_for_label(&mut harness, "Etwas Gemeines");
}

/// A spoiler file says only that it is one, unless the settings always show
/// spoilers (GEL-112).
#[test]
fn a_pinned_spoiler_file_stays_covered() {
    let _config = TempConfig::new("pins-spoiler");
    let (_server, api, mut harness) = Server::new(&[5], "add_reactions").open();
    click(&mut harness, TITLE);
    wait_for_label(&mut harness, "Springen");
    wait_until_idle(&mut harness);
    harness.get_by_label("Spoiler");
    assert!(harness.query_by_label("Ende.png").is_none());
    let picture = format!("GET /attachments/{}", id(51));
    assert!(!api.saw(&picture));

    prefs::update(&harness.ctx, |p| p.spoilers = prefs::Spoilers::Always);
    wait_for_label(&mut harness, "Ende.png");
    assert!(harness.query_by_label("Spoiler").is_none());
    wait_for(&mut harness, "the picture", |_| api.saw(&picture));
}

/// Without the permission the list only shows; a server before v0.24 has
/// none (remove that part in v0.25).
#[test]
fn who_may_not_pin_only_reads_the_list() {
    let _config = TempConfig::new("pins-member");
    let (_server, _api, mut harness) = Server::new(&[1], "add_reactions").open();
    open_menu(&mut harness);
    assert!(harness.query_by_label("Nachricht abpinnen").is_none());
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Text kopieren").is_none()
    });
    click(&mut harness, TITLE);
    wait_for_label(&mut harness, "Springen");
    assert!(harness.query_by_label("Abpinnen").is_none());

    let old = Server {
        has_pins: false,
        ..Server::new(&[], "pin_messages")
    };
    let (_server, api, mut harness) = old.open();
    assert!(harness.query_by_label(TITLE).is_none());
    open_menu(&mut harness);
    assert!(harness.query_by_label("Nachricht anpinnen").is_none());
    assert!(!api.saw(&format!("GET /channels/{ALLGEMEIN}/pins")));
}
