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
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click, click_role, launcher, wait_for, wait_for_label,
    wait_for_path, wait_until, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const MIRA: &str = "00000000-0000-4000-8000-0000000000b8";
const OPEN: &str = "Leute holen";
const NOTICE: &str = "Jonas holt dich in Wohnzimmer";

/// Wohnzimmer with Jonas and Mira. A v0.25 server's channels have an audio
/// quality, and it rings: whoever was rung waits 87 seconds.
fn home(rings: bool) -> FakeApi {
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
            if rings {
                reply.body["channels"][1]["audio_quality"] = json!("standard");
            }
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
    let api = home(true);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    assert!(h.query_by_label(OPEN).is_none(), "only from the call");
    assert!(h.query_by_label("Einladen").is_none());

    sit_down(&call);
    wait_for_label(&mut h, OPEN);
    click(&mut h, OPEN);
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

/// A v0.24 server cannot ring: no button, and the empty room asks for
/// company as before (remove in v0.26).
#[test]
fn a_server_without_rings_keeps_the_invitation() {
    let _config = TempConfig::new("voice-ring-v024");
    let api = home(false);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    sit_down(&call);
    wait_for_label(&mut h, "Einladen");
    assert!(h.query_by_label(OPEN).is_none());
}

/// The ring's card also shows with the popups switched off and on "Nicht
/// stören". "Später" closes it and joins nothing, the answer from another
/// device closes it as well, and "Beitreten" joins the call.
#[test]
fn a_ring_is_answered_from_its_card() {
    let _config = TempConfig::new("voice-ring-card");
    let api = home(true);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    crate::screens::settings::prefs::update(&h.ctx, |p| p.message_toasts = false);
    api.gateway.push(json!({"op": "pm", "m": "dnd"}));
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
    click_role(&mut h, Role::Button, "Später");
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
