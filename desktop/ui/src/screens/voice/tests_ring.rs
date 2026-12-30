//! GEL-202: "Leute holen" and the ring's card in the running app against
//! the stand-in API.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_call::{Call, CallState, CallStatus};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, choose, click_node, click_role, id_of, launcher,
    wait_for, wait_for_label, wait_for_path, wait_until, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;
use crate::widgets::modal;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const MIRA: &str = "00000000-0000-4000-8000-0000000000b8";
const OPEN: &str = "Leute holen";
const NOTICE: &str = "Jonas holt dich in Wohnzimmer";

/// Wohnzimmer with Jonas and Mira: whoever was rung waits 87 seconds.
fn home() -> FakeApi {
    let rung: Arc<Mutex<Vec<String>>> = Arc::default();
    let ring = format!("/channels/{LOUNGE}/ring");
    FakeApi::with_gateway(true, move |method, path, body| {
        if path == ring {
            return Some(match method {
                "GET" => {
                    let rung = rung.lock();
                    let members: Vec<Value> = [JONAS, MIRA]
                        .iter()
                        .map(|user| {
                            if rung.iter().any(|r| r.contains(user)) {
                                json!({"user_id": user, "retry_after": 87})
                            } else {
                                json!({"user_id": user})
                            }
                        })
                        .collect();
                    Reply::json(json!({"members": members}))
                }
                "POST" => {
                    rung.lock().push(body.to_string());
                    Reply::status(204, Value::Null)
                }
                _ => Reply::status(204, Value::Null),
            });
        }
        let mut reply = workspace(method, path)?;
        if path == format!("/servers/{HOME}") {
            let members = reply.body["members"].as_array_mut()?;
            for (id, name) in [(JONAS, "Jonas"), (MIRA, "Mira")] {
                let mut member = members[0].clone();
                member["user_id"] = json!(id);
                member["name"] = json!(name);
                member["username"] = json!(name.to_lowercase());
                member["role"] = json!("member");
                members.push(member);
            }
        }
        Some(reply)
    })
}

/// The app on `path`, its socket up and its call counting joins only.
fn start(api: &FakeApi, path: &str) -> (Harness<'static, Launcher>, Call) {
    let mut h = launcher(api, path);
    wait_for(&mut h, "the server's topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    (h, call)
}

fn sit_down(call: &Call) {
    call.set_state(CallState {
        status: CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(LOUNGE.parse().unwrap()),
        ..CallState::default()
    });
}

/// The picker's rows as a screen reader hears them, and which can be
/// picked.
fn rows(h: &Harness<'_, Launcher>) -> Vec<(String, bool)> {
    h.query_all(By::new().role(Role::ListBoxOption))
        .filter_map(|n| {
            let node = n.accesskit_node();
            Some((node.label()?, !node.is_disabled()))
        })
        .collect()
}

#[test]
fn someone_is_rung_from_the_call() {
    let _config = TempConfig::new("voice-ring-picker");
    let api = home();
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    assert!(h.query_by_label(OPEN).is_none(), "only from the call");
    assert!(h.query_by_label("Einladen").is_none());

    sit_down(&call);
    // After the last place on the stage, and over the member list.
    wait_for(&mut h, "both ways in", |h| {
        h.query_all_by_label(OPEN).count() == 2
    });
    click_node(&mut h, "the stage's plus", |h| {
        h.query_all_by_label(OPEN)
            .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .map(id_of)
    });
    let both = [("Jonas".to_owned(), true), ("Mira".to_owned(), true)];
    wait_for(&mut h, "whom to ring", |h| rows(h) == both);
    click_role(&mut h, Role::ListBoxOption, "Mira");
    let asked = [
        ("Jonas".to_owned(), true),
        ("Mira Angefragt".to_owned(), false),
    ];
    wait_for(&mut h, "who was asked", |h| rows(h) == asked);
    assert!(api.saw(&format!("POST /channels/{LOUNGE}/ring")));

    // Mira comes: there is nobody to ask for her any more.
    api.gateway.push(json!({
        "op": "sig", "t": "r", "s": HOME,
        "snap": [{"u": LENA, "c": LOUNGE}, {"u": MIRA, "c": LOUNGE}]
    }));
    wait_for(&mut h, "Mira in the call", |h| rows(h) == both[..1]);
    wait_for_label(&mut h, "Per Link einladen");
}

/// The ring's card also shows with the popups switched off and on "Nicht
/// stören". "Nicht jetzt" closes it and joins nothing, the answer from another
/// device closes it as well, and "Beitreten" joins the call.
#[test]
fn a_ring_is_answered_from_its_card() {
    let _config = TempConfig::new("voice-ring-card");
    let api = home();
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    crate::screens::settings::prefs::update(&h.ctx, |p| p.message_toasts = false);
    api.gateway.push(json!({"op": "pm", "m": "dnd"}));
    // Mira is there already.
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": JONAS, "c": LOUNGE}, {"u": MIRA, "c": LOUNGE},
        ]}));
    let ring = |id: u8| {
        api.gateway
            .push(json!({"op": "rg", "s": HOME, "c": LOUNGE, "n": {
            "id": format!("00000000-0000-4000-8000-0000000000e{id}"),
            "at": "2026-12-20T10:00:00Z",
            "u": {"id": JONAS, "name": "Jonas", "avatar_url": null},
            "q": true}}));
    };
    let gone = |h: &mut _| wait_for(h, "the card to go", |h| h.query_by_label(NOTICE).is_none());
    let answer = format!("DELETE /channels/{LOUNGE}/ring");

    ring(1);
    wait_for_label(&mut h, NOTICE);
    api.gateway
        .push(json!({"op": "rg", "s": HOME, "c": LOUNGE}));
    gone(&mut h);
    assert!(!api.saw(&answer), "answered already");

    ring(2);
    wait_for_label(&mut h, NOTICE);
    click_role(&mut h, Role::Button, "Nicht jetzt");
    gone(&mut h);
    wait_until(&mut h, "the answer", |_| api.saw(&answer));
    assert_eq!(call.join_attempts(), 0);

    ring(3);
    wait_for_label(&mut h, NOTICE);
    click_role(&mut h, Role::Button, "Beitreten");
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
    let (home, lounge) = (HOME.parse().unwrap(), LOUNGE.parse().unwrap());
    assert_eq!(call.last_join(), Some((home, lounge, false)));
    gone(&mut h);
}

/// A dialog keeps the messages back; a ring takes the corner it leaves free
/// and can be answered there.
#[test]
fn a_ring_shows_beside_a_dialog_and_messages_wait_for_it() {
    let _config = TempConfig::new("voice-ring-dialog");
    let api = home();
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    let message = "Mitteilung von Jonas";
    let shown = |h: &Harness<'_, Launcher>| h.query_by_label_contains(message).is_some();
    sit_down(&call);
    click_role(&mut h, Role::DisclosureTriangle, "Wohnzimmer");
    choose(&mut h, &["Leute einladen"]);
    wait_for(&mut h, "the dialog", |h| modal::any_open(&h.ctx));
    let event = crate::screens::voice::tests_chat::message_event_in(ALLGEMEIN, 1, message, &[LENA]);
    api.gateway.push(event);
    api.gateway
        .push(json!({"op": "rg", "s": HOME, "c": LOUNGE, "n": {
        "id": "00000000-0000-4000-8000-0000000000e1",
        "at": "2026-12-20T10:00:00Z",
        "u": {"id": JONAS, "name": "Jonas", "avatar_url": null},
        "q": true}}));
    wait_for_label(&mut h, NOTICE);
    let card = h.get_by_label(NOTICE).rect();
    assert!(card.center().x < h.ctx.content_rect().center().x, "left");
    assert!(!shown(&h), "it waits");
    click_role(&mut h, Role::Button, "Nicht jetzt");
    wait_until(&mut h, "the answer", |_| {
        api.saw(&format!("DELETE /channels/{LOUNGE}/ring"))
    });
    assert!(modal::any_open(&h.ctx), "the dialog stays");
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the message", shown);
}

/// In a small window the ring lies on the dialog: a click in the dialog
/// does not put it underneath.
#[test]
fn a_ring_stays_over_a_dialog_that_is_used() {
    let _config = TempConfig::new("voice-ring-over-dialog");
    let api = home();
    let (mut h, _call) = start(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    h.set_size(egui::vec2(480.0, 360.0));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Slash);
    wait_for(&mut h, "the dialog", |h| modal::any_open(&h.ctx));
    api.gateway
        .push(json!({"op": "rg", "s": HOME, "c": LOUNGE, "n": {
        "id": "00000000-0000-4000-8000-0000000000e1",
        "at": "2026-12-20T10:00:00Z",
        "u": {"id": JONAS, "name": "Jonas", "avatar_url": null},
        "q": true}}));
    wait_for_label(&mut h, NOTICE);
    h.run_steps(20);
    let title = h
        .get_by_role_and_label(Role::Heading, "Tastenkürzel")
        .rect();
    let on_top = |h: &Harness<'_, Launcher>| {
        let answer = h.get_by_role_and_label(Role::Button, "Nicht jetzt").rect();
        h.ctx.layer_id_at(answer.center())
    };
    let ring = on_top(&h);
    h.drag_at(title.center());
    h.run_steps(2);
    h.drop_at(title.center());
    h.run_steps(4);
    assert!(modal::any_open(&h.ctx), "the dialog stays");
    assert_eq!(on_top(&h), ring, "the ring is still in front");
}

/// In full screen a message is a dot in the corner, with no card over the
/// picture; back from it the card shows.
#[test]
fn in_full_screen_a_message_is_a_dot() {
    use crate::screens::voice::{fullscreen, tests_chat};
    let _config = TempConfig::new("voice-fullscreen-dot");
    let api = home();
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    sit_down(&call);
    h.run_steps(4);
    fullscreen::open_stage(&h.ctx);
    h.run_steps(4);
    let message = "Mitteilung von Jonas";
    api.gateway
        .push(tests_chat::message_event_in(ALLGEMEIN, 1, message, &[LENA]));
    wait_for(&mut h, "the dot", |h| {
        h.ctx
            .read_response(egui::Id::unique("gelabber-message-dot"))
            .is_some()
    });
    assert!(fullscreen::is_open(&h.ctx));
    assert!(h.query_by_label_contains(message).is_none(), "no card");
    fullscreen::close(&h.ctx);
    wait_for(&mut h, "the card", |h| {
        h.query_by_label_contains(message).is_some()
    });
}
