//! Pinning a message and the pin list (GEL-116), against a stand-in API
//! that keeps the pins.

use std::sync::Arc;

use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::small_row::testing;
use super::tests_menu::open_group;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, click_last, click_role, focused_label, launcher,
    wait_for, wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";
const TROLL: &str = "00000000-0000-4000-8000-00000000007e";
const TITLE: &str = "Nachschlagen";
const TITLE_NEW: &str = "Nachschlagen, neu angepinnt";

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
}

impl Server {
    fn new(pinned: &[u8], permission: &'static str) -> Self {
        Self {
            pinned: Mutex::new(pinned.to_vec()),
            unseen: Mutex::default(),
            permission,
        }
    }

    fn answer(&self, method: &str, path: &str) -> Option<Reply> {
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

/// The pins among what the conversation shares.
fn open_pins(harness: &mut Harness) {
    click(harness, TITLE);
    click_role(harness, Role::Tab, "Angepinnt");
}

/// Opens the menu on Mia's rules.
fn open_menu(harness: &mut Harness) {
    harness
        .get_by_label("Lest die Regeln zuerst")
        .click_secondary();
    wait_for_label(harness, "Kopieren");
}

#[test]
fn a_message_is_pinned_at_once_with_a_way_back() {
    let _config = TempConfig::new("pins-menu");
    let (server, _api, mut harness) = Server::new(&[], "pin_messages").open();
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Anpinnen");
    click(&mut harness, "Anpinnen");
    wait_for(&mut harness, "the pin", |_| *server.pinned.lock() == [1]);
    wait_for_label(&mut harness, "Nachricht angepinnt.");
    click(&mut harness, "Rückgängig");
    wait_for(&mut harness, "the way back", |_| {
        server.pinned.lock().is_empty()
    });

    wait_until_idle(&mut harness);
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Anpinnen");
    click(&mut harness, "Anpinnen");
    wait_for(&mut harness, "the second pin", |_| {
        *server.pinned.lock() == [1]
    });
    wait_until_idle(&mut harness);
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Abpinnen");
    assert!(harness.query_by_label("Anpinnen").is_none());
    click(&mut harness, "Abpinnen");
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
    open_group(&mut harness, "Mehr", "Melden");
    assert!(harness.query_by_label("Anpinnen").is_none());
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
    assert_eq!(
        testing::rows(&harness),
        [
            "Zur Nachricht von Mia: Datei",
            "Zur Nachricht von Mia: Lest die Regeln zuerst"
        ]
    );
    testing::act(&mut harness, "Mia: Datei", "Abpinnen");
    wait_for(&mut harness, "the unpin", |h| {
        *server.pinned.lock() == [1] && testing::rows(h).len() == 1
    });
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the list to close", |h| {
        testing::rows(h).is_empty()
    });
    assert_eq!(focused_label(&harness).as_deref(), Some(TITLE));

    open_pins(&mut harness);
    testing::press(&mut harness, "Zur Nachricht von Mia: Lest");
    let chat = super::chat_state(&harness.ctx);
    let highlighted = chat.lock().panes.values().find_map(|p| p.highlight);
    assert_eq!(highlighted.map(|(m, _)| m.to_string()), Some(id(1)));
    assert_eq!(testing::rows(&harness).len(), 1, "the list stays");
}

/// What a blocked person wrote stays folded in the list, as in the chat.
#[test]
fn a_blocked_persons_pin_is_folded() {
    let _config = TempConfig::new("pins-blocked");
    let (_server, _api, mut harness) = Server::new(&[3], "pin_messages").open();
    open_pins(&mut harness);
    wait_for(&mut harness, "the list beside the chat", |h| {
        h.query_all_by_label("Anzeigen").count() == 2
    });
    assert!(testing::rows(&harness).is_empty());
    click_last(&mut harness, Role::Link, "Anzeigen");
    wait_for(&mut harness, "the pin", |h| {
        testing::rows(h) == ["Zur Nachricht von Troll: Etwas Gemeines"]
    });
}

/// A spoiler picture is out of focus and unnamed, as in the chat, unless
/// the settings always show spoilers (GEL-112).
#[test]
fn a_pinned_spoiler_file_stays_covered() {
    let _config = TempConfig::new("pins-spoiler");
    let (_server, _api, mut harness) = Server::new(&[5], "add_reactions").open();
    open_pins(&mut harness);
    wait_for(&mut harness, "the pin", |h| testing::rows(h).len() == 1);
    wait_until_idle(&mut harness);
    harness.get_by_label("Spoiler anzeigen");
    assert!(harness.query_by_label_contains("Ende.png").is_none());

    prefs::update(&harness.ctx, |p| p.spoilers = prefs::Spoilers::Always);
    wait_for(&mut harness, "the picture's name", |h| {
        testing::rows(h) == ["Zur Nachricht von Mia: Bild"]
    });
    assert!(harness.query_by_label("Spoiler anzeigen").is_none());
}

/// Without the permission the list only shows.
#[test]
fn who_may_not_pin_only_reads_the_list() {
    let _config = TempConfig::new("pins-member");
    let (_server, _api, mut harness) = Server::new(&[1], "add_reactions").open();
    open_menu(&mut harness);
    open_group(&mut harness, "Mehr", "Melden");
    assert!(harness.query_by_label("Abpinnen").is_none());
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    harness.key_press(Key::Escape);
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Kopieren").is_none()
    });
    open_pins(&mut harness);
    testing::point(&mut harness, "Zur Nachricht von Mia: Lest");
    assert!(harness.query_by_label("Abpinnen").is_none());
}
