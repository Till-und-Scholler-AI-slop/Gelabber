//! Text files in the list (GEL-128), against the stand-in API: fetched once
//! in view, and the reader stays in place while a card grows and shrinks.

use egui::accesskit::Role;
use egui::{pos2, vec2};
use egui_kittest::kittest::Queryable as _;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, Reply, click_role, launcher, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const FIRST: &str = "00000000-0000-4000-8000-0000000000f1";
const LAST: &str = "00000000-0000-4000-8000-0000000000f2";

fn message(n: u8, content: &str, file: Option<(&str, &str)>) -> Value {
    let files: Vec<Value> = file
        .into_iter()
        .map(|(id, name)| {
            json!({"id": id, "filename": name, "content_type": "text/plain", "size": 900})
        })
        .collect();
    json!({
        "id": format!("00000000-0000-4000-8000-0000000003{n:02}"),
        "channel_id": ALLGEMEIN,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
        "attachments": files,
    })
}

/// #allgemein: a long text file, forty messages, one of nine lines and
/// "Zuletzt".
fn open() -> (FakeApi, Harness) {
    let api = FakeApi::with_gateway(true, |method, path, _| {
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            let mut messages = vec![message(1, "", Some((FIRST, "alt.txt")))];
            messages.extend((2..42).map(|n| message(n, &format!("Nachricht {n}"), None)));
            messages.push(message(42, "Das Protokoll", Some((LAST, "neu.txt"))));
            messages.push(message(43, "Zuletzt", None));
            return Some(Reply::json(
                json!({"messages": messages, "has_more": false}),
            ));
        }
        if method == "GET" && path.starts_with("/attachments/") {
            let count = if path.contains(LAST) { 9 } else { 90 };
            let lines: Vec<String> = (1..=count).map(|n| format!("Zeile {n}")).collect();
            return Some(Reply::file(lines.join("\n")));
        }
        workspace(method, path)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the subscription", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_for_label(&mut harness, "Ausklappen: neu.txt");
    wait_until_idle(&mut harness);
    (api, harness)
}

fn top(harness: &Harness, label: &str) -> f32 {
    harness.get_by_label(label).rect().top()
}

fn wheel(harness: &mut Harness, dy: f32) {
    harness.event(egui::Event::PointerMoved(pos2(640.0, 400.0)));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(30);
}

#[test]
fn a_text_file_is_fetched_once_it_is_in_view() {
    let _config = TempConfig::new("text-file-view");
    let (api, mut harness) = open();
    assert!(api.saw(&format!("GET /attachments/{LAST}")));
    assert!(!api.saw(&format!("GET /attachments/{FIRST}")));
    for _ in 0..20 {
        wheel(&mut harness, 400.0);
    }
    wait_for_label(&mut harness, "Ausklappen: alt.txt");
    assert!(api.saw(&format!("GET /attachments/{FIRST}")));
}

#[test]
fn the_list_follows_its_end_and_holds_what_expands() {
    let _config = TempConfig::new("text-file-place");
    let (api, mut harness) = open();
    // The file that arrived left the list at its end.
    let end = top(&harness, "Zuletzt");
    let head = &format!("neu.txt {}", super::attachments::format_size(900));
    let button = "Ausklappen: neu.txt";
    let (file, more) = (top(&harness, head), top(&harness, button));
    assert!(end > more);

    click_role(&mut harness, Role::Button, button);
    wait_for_label(&mut harness, "Einklappen: neu.txt");
    harness.run_steps(3);
    assert!((top(&harness, head) - file).abs() < 1.0);

    // Collapsed again, the list is at its end from the first frame on.
    click_role(&mut harness, Role::Button, "Einklappen: neu.txt");
    wait_for(&mut harness, "the collapsed file", |h| {
        h.query_by_label("Ausklappen: neu.txt").is_some()
    });
    assert!((top(&harness, "Zuletzt") - end).abs() < 1.0);

    // And the list follows new messages again.
    let new = message(44, "Noch was", None);
    api.gateway.push(json!({
        "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": EPOCH,
        "i": new["id"], "d": new, "r": 0,
    }));
    wait_for_label(&mut harness, "Noch was");
    harness.run_steps(3);
    assert!((top(&harness, "Noch was") - end).abs() < 1.0);
}

/// What is read below a long file stays when the file collapses.
#[test]
fn a_file_that_collapses_holds_what_follows_it() {
    let _config = TempConfig::new("text-file-collapse");
    let (_api, mut harness) = open();
    for _ in 0..20 {
        wheel(&mut harness, 400.0);
    }
    wait_for_label(&mut harness, "Ausklappen: alt.txt");
    click_role(&mut harness, Role::Button, "Ausklappen: alt.txt");
    let button = "Einklappen: alt.txt";
    wait_for_label(&mut harness, button);
    // Further down than the collapsed file and the channel's start are high.
    while top(&harness, button) > 400.0 {
        wheel(&mut harness, -200.0);
    }
    let before = top(&harness, "Nachricht 2");
    click_role(&mut harness, Role::Button, button);
    wait_for_label(&mut harness, "Ausklappen: alt.txt");
    assert!((top(&harness, "Nachricht 2") - before).abs() < 1.0);
}

/// The open file is the page's: the list under it keeps still, and Esc
/// closes only the file.
#[test]
fn an_open_text_file_covers_the_list() {
    let _config = TempConfig::new("text-file-open");
    let (_api, mut harness) = open();
    let before = top(&harness, "Zuletzt");
    click_role(&mut harness, Role::Button, "Öffnen: neu.txt");
    wait_for_label(&mut harness, "Zeilenumbruch");
    // A click into the text leaves no control with the focus.
    let text = harness.get_by_role_and_label(Role::Heading, "neu.txt");
    let inside = text.rect().left_bottom() + vec2(120.0, 120.0);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerMoved(inside));
        harness.event(egui::Event::PointerButton {
            pos: inside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.key_press(egui::Key::PageUp);
    harness.run_steps(5);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(5);
    assert!(harness.query_by_label("Zeilenumbruch").is_none());
    assert_eq!(top(&harness, "Zuletzt"), before);
}

/// The server's overview shows a missed message's file, and opens it over
/// itself.
#[test]
fn a_text_file_expands_and_opens_on_the_overview() {
    let _config = TempConfig::new("text-file-overview");
    let api = FakeApi::with_gateway(true, |method, path, _| match (method, path) {
        ("GET", "/messages/unread") => Some(Reply::json(json!([{
            "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
            "read_at": null, "read_order": null,
            "membership_at": "2026-01-01T00:00:00Z", "latest_order": 1,
            "suppress_everyone": false, "content_hidden": false, "unread_count": 1, "mention_count": 0,
        }]))),
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let messages = [message(1, "", Some((LAST, "neu.txt")))];
            Some(Reply::json(
                json!({"messages": messages, "has_more": false}),
            ))
        }
        ("GET", p) if p.starts_with("/attachments/") => Some(Reply::file(["Zeile"; 9].join("\n"))),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for_label(&mut harness, "Ausklappen: neu.txt");
    click_role(&mut harness, Role::Button, "Ausklappen: neu.txt");
    wait_for_label(&mut harness, "Einklappen: neu.txt");
    click_role(&mut harness, Role::Button, "Öffnen: neu.txt");
    wait_for_label(&mut harness, "Zeilenumbruch");
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the closed file", |h| {
        h.query_by_label("Zeilenumbruch").is_none()
    });
}

/// A right click on the card opens the message's menu with the file's entries.
#[test]
fn a_right_click_on_a_text_file_offers_its_link_and_saving() {
    let _config = TempConfig::new("text-files-menu");
    let (_api, mut harness) = open();
    let head = format!("neu.txt {}", super::attachments::format_size(900));
    harness.get_by_label(&head).click_secondary();
    wait_for_label(&mut harness, "Speichern");
    super::tests_menu::open_group(&mut harness, "Kopieren", "Nachrichtenlink");
}
