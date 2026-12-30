//! The message menu (GEL-913): short, with groups and "Später", whole in
//! every window; deleting with "Rückgängig".

use std::sync::Arc;
use std::time::Duration;

use egui::accesskit::Role;
use egui::{Key, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_last, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

const MIA: &str = "00000000-0000-4000-8000-00000000007d";

/// Opens `group` of the open message menu until `entry` is there.
pub(crate) fn open_group(harness: &mut Harness<'_, Launcher>, group: &str, entry: &str) {
    wait_for_label(harness, group);
    click(harness, group);
    wait_for_label(harness, entry);
}

/// How long "Rückgängig" of a deleted message is offered from now on.
pub(super) fn set_undo_time(harness: &mut Harness<'_, Launcher>, millis: u64) {
    let app = harness.state_mut().app().expect("the app");
    app.client().set_undo_time(Duration::from_millis(millis));
}

/// Mia's message, then mine; what was asked beside reading.
fn open(
    name: &str,
    size: Vec2,
) -> (
    TempConfig,
    Arc<Mutex<Vec<String>>>,
    Harness<'static, Launcher>,
) {
    let config = TempConfig::new(name);
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let log = asked.clone();
    let deleted = Mutex::new(Vec::<String>::new());
    let api = FakeApi::start(true, move |method, path, body| {
        if method != "GET" {
            log.lock().push(format!("{method} {path} {body}"));
        }
        if method == "DELETE"
            && let Some(id) = path.strip_prefix("/messages/")
        {
            deleted.lock().push(id.to_owned());
            return Some(Reply::status(204, Value::Null));
        }
        if path == format!("/channels/{ALLGEMEIN}/messages") && method == "GET" {
            let message = |n: u8, author: &str, name: &str, content: &str| {
                json!({
                    "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
                    "channel_id": ALLGEMEIN, "content": content, "attachments": [],
                    "author": {"id": author, "name": name, "avatar_url": null},
                    "created_at": format!("2026-11-05T16:{n:02}:00Z"), "edited_at": null,
                    "revision": 0, "created_order": n,
                })
            };
            let mut all = vec![
                message(1, MIA, "Mia", "Wer kommt?"),
                message(2, LENA, "Lena", "Ich komme"),
            ];
            let gone = deleted.lock();
            all.retain(|m| !gone.iter().any(|id| m["id"] == id.as_str()));
            return Some(Reply::json(json!({"messages": all, "has_more": false})));
        }
        if let Some(id) = path.strip_prefix("/me/bookmarks/")
            && id != "marks"
        {
            let body: Value = serde_json::from_str(body).unwrap_or_default();
            return Some(Reply::json(
                json!({"message_id": id, "remind_at": body["remind_at"], "due": false}),
            ));
        }
        if path == "/me/bookmarks/marks" {
            return Some(Reply::json(json!({"marks": []})));
        }
        let mut reply = workspace(method, path)?;
        let server = match path {
            "/servers" => &mut reply.body[0],
            _ => &mut reply.body,
        };
        if server.get("permissions").is_some() {
            let all = [
                "view_channels",
                "send_messages",
                "add_reactions",
                "manage_messages",
            ];
            server["permissions"] = json!(all);
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    harness.set_size(size);
    // The stand-in lives as long as the harness.
    harness
        .ctx
        .data_mut(|d| d.insert_temp(egui::Id::unique("api"), Arc::new(api)));
    wait_for_label(&mut harness, "Ich komme");
    wait_until_idle(&mut harness);
    (config, asked, harness)
}

fn menu(harness: &mut Harness<'_, Launcher>, message: &str) {
    harness.get_by_label(message).click_secondary();
    wait_for_label(harness, "Später");
    harness.run_steps(20);
}

/// Whatever the size of the window: the reactions and "Löschen" are in it,
/// every line can be reached, and so are the entries of a group.
#[test]
fn the_menu_and_its_groups_fit_every_window() {
    for (width, height) in [
        (1280.0, 720.0),
        (640.0, 480.0),
        (480.0, 360.0),
        (480.0, 300.0),
    ] {
        let size = egui::vec2(width, height);
        let (_config, _asked, mut h) = open("menu-fits", size);
        menu(&mut h, "Wer kommt?");
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let shown = |h: &Harness<'_, Launcher>, label: &str| {
            let rect = h.get_by_role_and_label(Role::MenuItem, label).rect();
            assert!(window.contains_rect(rect), "{size}: {label} at {rect}");
            rect
        };
        shown(&h, "Mit 👍 reagieren");
        let delete = shown(&h, "Löschen");
        // Down to the last line with the keyboard, which scrolls to it.
        h.get_by_role_and_label(Role::MenuItem, "Antworten").focus();
        h.run_steps(2);
        for _ in 0..12 {
            h.key_press(Key::ArrowDown);
            h.run_steps(12);
            if h.get_by_role_and_label(Role::MenuItem, "Mehr").is_focused() {
                break;
            }
        }
        let more = shown(&h, "Mehr");
        assert!(more.bottom() <= delete.top(), "{size}: {more} {delete}");
        h.key_press(Key::ArrowRight);
        h.run_steps(20);
        for label in [
            "Erinnern…",
            "Als ungelesen markieren",
            "An Betreiber melden",
        ] {
            shown(&h, label);
        }
        // Esc closes the group, then the menu.
        h.key_press(Key::Escape);
        h.run_steps(20);
        assert!(h.query_by_label("Erinnern…").is_none());
        shown(&h, "Mehr");
        h.key_press(Key::Escape);
        wait_for(&mut h, "the menu to close", |h| {
            h.query_by_label("Mehr").is_none()
        });
    }
}

/// The pointer opens a group by resting on it and closes it on another line.
#[test]
fn a_group_follows_the_pointer() {
    let (_config, _asked, mut h) = open("menu-hover", egui::vec2(1280.0, 720.0));
    menu(&mut h, "Wer kommt?");
    let line = |h: &Harness<'_, Launcher>, label: &str| {
        h.get_by_role_and_label(Role::MenuItem, label)
            .rect()
            .center()
    };
    let at = line(&h, "Kopieren");
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label("Text");
    let at = line(&h, "Antworten");
    h.hover_at(at);
    h.run_steps(4);
    assert!(h.query_by_label("Text").is_none());
}

/// "1 Std" beside "Später" sets the reminder with that click and says when.
#[test]
fn a_reminder_is_one_click_away() {
    let (_config, asked, mut h) = open("menu-later", egui::vec2(1280.0, 720.0));
    menu(&mut h, "Wer kommt?");
    click(&mut h, "In 1 Stunde");
    wait_for(&mut h, "what was set", |h| {
        h.query_by_label_contains("Erinnerung: ").is_some()
    });
    let asked = asked.lock();
    let set = asked.iter().find(|r| r.contains("remind_at"));
    assert!(
        set.is_some_and(|r| r.starts_with("PUT /me/bookmarks/")),
        "{asked:?}"
    );
}

fn deletes(asked: &Mutex<Vec<String>>) -> usize {
    asked
        .lock()
        .iter()
        .filter(|r| r.starts_with("DELETE"))
        .count()
}

/// My message goes at once and leaves for good only when "Rückgängig" does.
#[test]
fn my_message_goes_at_once_and_comes_back() {
    let (_config, asked, mut h) = open("menu-delete", egui::vec2(1280.0, 720.0));
    menu(&mut h, "Ich komme");
    assert!(h.query_by_label("Umschalt").is_none());
    click(&mut h, "Löschen");
    wait_for(&mut h, "the message to go", |h| {
        h.query_by_label("Ich komme").is_none()
    });
    click(&mut h, "Rückgängig");
    wait_for_label(&mut h, "Ich komme");
    assert!(h.query_by_label("Rückgängig").is_none());
    assert_eq!(deletes(&asked), 0);

    set_undo_time(&mut h, 50);
    menu(&mut h, "Ich komme");
    click(&mut h, "Löschen");
    wait_for(&mut h, "the request", |_| deletes(&asked) == 1);
    wait_for(&mut h, "the offer to end", |h| {
        h.query_by_label("Rückgängig").is_none()
    });
    assert!(h.query_by_label("Ich komme").is_none());
}

/// The app ends while "Rückgängig" is still there: the message goes.
#[test]
fn the_end_of_the_app_sends_what_waits() {
    let (_config, asked, mut h) = open("menu-delete-exit", egui::vec2(1280.0, 720.0));
    menu(&mut h, "Ich komme");
    click(&mut h, "Löschen");
    wait_for_label(&mut h, "Rückgängig");
    assert_eq!(deletes(&asked), 0);
    h.state_mut()
        .app()
        .expect("the app")
        .client()
        .finish_deletes();
    assert_eq!(deletes(&asked), 1);
}

/// Someone else's message asks first, which Umschalt skips.
#[test]
fn someone_elses_message_asks_first() {
    let (_config, asked, mut h) = open("menu-delete-other", egui::vec2(1280.0, 720.0));
    menu(&mut h, "Wer kommt?");
    let delete = h.get_by_role_and_label(Role::MenuItem, "Löschen");
    let key = delete.accesskit_node().description();
    assert_eq!(key.as_deref(), Some("Umschalt"));
    click(&mut h, "Löschen");
    wait_for_label(&mut h, "Nachricht von Mia löschen?");
    assert_eq!(deletes(&asked), 0);
    click_last(&mut h, Role::Button, "Löschen");
    wait_for(&mut h, "the request", |_| deletes(&asked) == 1);
}
