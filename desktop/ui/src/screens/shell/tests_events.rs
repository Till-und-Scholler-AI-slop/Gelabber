//! The events of a server (GEL-280): on its overview, and in the dialog
//! that creates, changes and cancels them.

use std::sync::Arc;

use chrono::{TimeDelta, Utc};
use egui::accesskit::{Role, Toggled};
use egui_kittest::kittest::{NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, Reply, click_role, launcher, member_workspace, pressable, wait_for,
    wait_for_label, wait_for_path, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::auth::tests::wait_for_painted;

type Harness = egui_kittest::Harness<'static, crate::Launcher>;

const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
const EVENT: &str = "00000000-0000-4000-8000-0000000000e1";

/// An event that starts `minutes` from now, created by Ada.
fn event(title: &str, minutes: i64) -> Value {
    json!({
        "id": EVENT, "server_id": HOME, "channel_id": VOICE,
        "title": title, "description": "Bringt Snacks mit.",
        "starts_at": Utc::now() + TimeDelta::minutes(minutes), "ends_at": null,
        "creator": {"id": "00000000-0000-4000-8000-0000000000ad", "name": "Ada",
                    "avatar_url": null},
        "editable": true, "going": false, "going_count": 7,
        "people": [{"id": "00000000-0000-4000-8000-0000000000ad", "name": "Ada",
                    "avatar_url": null}],
    })
}

/// The events the API holds, and what was sent to change them.
struct Held {
    events: Vec<Value>,
    sent: Vec<(String, Value)>,
    refuse: Option<Reply>,
}

fn opened(owner: bool, events: Vec<Value>) -> (Harness, FakeApi, Arc<Mutex<Held>>) {
    let held = Arc::new(Mutex::new(Held {
        events,
        sent: Vec::new(),
        refuse: None,
    }));
    let server = held.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        let mut held = server.lock();
        let list = format!("/servers/{HOME}/events");
        if (method, path) == ("GET", list.as_str()) {
            return Some(Reply::json(json!({ "events": held.events })));
        }
        if path == list || path.starts_with("/events/") {
            let sent = serde_json::from_str(body).unwrap_or_default();
            held.sent.push((format!("{method} {path}"), sent));
            if let Some(refusal) = held.refuse.take() {
                return Some(refusal);
            }
            let events = &mut held.events;
            if method == "DELETE" && !path.ends_with("/going") {
                events.clear();
                return Some(Reply::status(204, Value::Null));
            }
            if path == list {
                events.push(event("Spieleabend", 120));
            }
            if path.ends_with("/going") {
                events[0]["going"] = json!(method == "PUT");
                events[0]["going_count"] = json!(if method == "PUT" { 8 } else { 7 });
            }
            return Some(Reply::json(events.last()?.clone()));
        }
        if owner {
            workspace(method, path)
        } else {
            member_workspace(method, path)
        }
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    h.set_size(egui::vec2(1280.0, 1600.0));
    (h, api, held)
}

fn heading(h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str) -> bool {
    h.query_by_role_and_label(Role::Heading, label).is_some()
}

/// A member reads who made it, where it is and who is going, and marks
/// itself as going.
#[test]
fn a_member_sees_an_event_and_says_it_is_going() {
    let _config = TempConfig::new("events-going");
    let mut planned = event("Filmabend", 120);
    planned["editable"] = json!(false);
    let (mut h, _api, held) = opened(false, vec![planned]);
    wait_for(&mut h, "the event", |h| heading(h, "Filmabend"));
    assert!(heading(&h, "Events"));
    for part in [", Wohnzimmer, von Ada", "Bringt Snacks mit.", "7 dabei"] {
        assert!(
            h.query_all_by_label_contains(part).next().is_some(),
            "{part}"
        );
    }
    for button in ["Event erstellen", "Bearbeiten"] {
        let shown = h.query_by_role_and_label(Role::Button, button);
        assert!(shown.is_none(), "{button}");
    }
    // The way into the free room stands over the events; none in them.
    let event = h.get_by_role_and_label(Role::Heading, "Filmabend").rect();
    for join in h.query_all_by_role_and_label(Role::Button, "Beitreten") {
        assert!(join.rect().bottom() < event.top());
    }
    let toggled = |h: &Harness| {
        let button = h.get_by_role_and_label(Role::Button, "Dabei");
        button.accesskit_node().toggled()
    };
    assert_eq!(toggled(&h), Some(Toggled::False));
    click_role(&mut h, Role::Button, "Dabei");
    wait_for(&mut h, "the count with me", |h| {
        h.query_all_by_label_contains("8 dabei").next().is_some()
    });
    assert_eq!(toggled(&h), Some(Toggled::True));
    wait_until_idle(&mut h);
    let sent = held.lock().sent.remove(0).0;
    assert_eq!(sent, format!("PUT /events/{EVENT}/going"));
}

/// What began offers its call, and what is over is gone, though the
/// server's list still has it.
#[test]
fn a_running_event_offers_its_call_until_it_is_over() {
    let _config = TempConfig::new("events-running");
    let mut over = event("Gestern", -121);
    over["id"] = json!("00000000-0000-4000-8000-0000000000e2");
    let (mut h, _api, _) = opened(true, vec![over, event("Filmabend", -10)]);
    wait_for(&mut h, "the event", |h| heading(h, "Filmabend"));
    assert!(!heading(&h, "Gestern"));
    assert!(h.query_all_by_label_contains(", Läuft, ").next().is_some());
    crate::app::testkit::click_last(&mut h, Role::Button, "Beitreten");
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{VOICE}"));
}

/// Nothing planned: no section, only the button for who may create one
/// (sh39).
#[test]
fn without_events_only_the_button_is_there() {
    let _config = TempConfig::new("events-none");
    let button = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
        h.query_by_role_and_label(Role::Button, "Event erstellen")
            .is_some()
    };
    let (mut h, _api, _) = opened(true, Vec::new());
    wait_for(&mut h, "the button", button);
    assert!(!heading(&h, "Events"));
    let (mut h, api, _) = opened(false, Vec::new());
    wait_for(&mut h, "the overview", |_| {
        api.saw(&format!("GET /servers/{HOME}/events"))
    });
    wait_until_idle(&mut h);
    assert!(!heading(&h, "Events") && !button(&h));
}

/// The dialog says what is missing, sends the event as entered, shows the
/// server's refusal at its field and closes once it is created.
#[test]
fn an_event_is_created_in_the_dialog() {
    let _config = TempConfig::new("events-create");
    let (mut h, _api, held) = opened(true, Vec::new());
    click_role(&mut h, Role::Button, "Event erstellen");
    wait_for(&mut h, "the dialog", |h| {
        h.query_by_role_and_label(Role::TextInput, "Titel")
            .is_some()
    });
    let submit = |h: &mut Harness| {
        // The page's button of the same name lies under the dialog.
        crate::app::testkit::click_last(h, Role::Button, "Event erstellen");
    };
    // Without a title there is nothing to press; Enter says why.
    assert!(!pressable(&h, "Event erstellen"));
    h.key_press(egui::Key::Enter);
    wait_for_painted(&mut h, "Titel: Angabe fehlt.");
    assert!(held.lock().sent.is_empty());
    h.get_by_role_and_label(Role::TextInput, "Titel").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Titel")
        .type_text("Spieleabend");
    h.run_steps(2);
    assert!(pressable(&h, "Event erstellen"));
    held.lock().refuse = Some(Reply::status(
        422,
        json!({"error": "validation_failed", "fields": {"starts_at": "too_soon"}}),
    ));
    submit(&mut h);
    wait_for_label(&mut h, "Der Beginn muss in der Zukunft liegen.");
    submit(&mut h);
    wait_for(&mut h, "the event", |h| {
        heading(h, "Spieleabend")
            && h.query_by_role_and_label(Role::TextInput, "Titel")
                .is_none()
    });
    let held = held.lock();
    let (request, body) = &held.sent[1];
    assert_eq!(*request, format!("POST /servers/{HOME}/events"));
    assert_eq!(body["title"], "Spieleabend");
    assert_eq!(body["channel_id"], VOICE);
    assert!(body["ends_at"].is_null());
    let start: chrono::DateTime<Utc> = body["starts_at"].as_str().unwrap().parse().unwrap();
    assert!(start > Utc::now());
}

/// Cancelling asks first.
#[test]
fn an_event_is_cancelled_from_its_dialog() {
    let _config = TempConfig::new("events-cancel");
    let (mut h, _api, held) = opened(true, vec![event("Filmabend", 120)]);
    click_role(&mut h, Role::Button, "Bearbeiten");
    wait_for(&mut h, "the dialog", |h| heading(h, "Event bearbeiten"));
    click_role(&mut h, Role::Button, "Event absagen");
    wait_for_label(&mut h, "Event absagen?");
    assert!(held.lock().sent.is_empty());
    crate::app::testkit::click_last(&mut h, Role::Button, "Event absagen");
    wait_for(&mut h, "it to go", |h| {
        !heading(h, "Filmabend") && !heading(h, "Event bearbeiten")
    });
    let sent = &held.lock().sent;
    assert_eq!(sent[0].0, format!("DELETE /events/{EVENT}"));
}
