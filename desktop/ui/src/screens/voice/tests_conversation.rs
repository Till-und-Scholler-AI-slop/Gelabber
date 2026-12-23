//! GEL-322: calls in direct messages and groups in the running app against
//! the stand-in API.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_call::{Call, CallState, CallStatus};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_node, click_role, id_of, launcher, wait_for,
    wait_for_label, wait_for_path, wait_until, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const DM: &str = "00000000-0000-4000-8000-0000000000f1";
const GROUP: &str = "00000000-0000-4000-8000-0000000000f2";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const MIRA: &str = "00000000-0000-4000-8000-0000000000b8";
const SWITCH: &str = "Anruf wechseln?";

/// The answers to calls the app sent, as `{"accept": …}`.
type Answers = Arc<Mutex<Vec<Value>>>;

/// A server with a DM with Jonas and a group with him and Mira, both with
/// `fields`. A call answered with `answer` is taken.
fn api(fields: Value, answer: u16) -> (FakeApi, Answers) {
    let answers = Answers::default();
    let posted = answers.clone();
    let person = |id: &str, name: &str| json!({"id": id, "name": name, "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"});
    let mut dm = json!({
        "id": DM, "kind": "dm", "created_at": "2026-12-01T00:00:00Z",
        "peer": person(JONAS, "Jonas"),
    });
    let mut group = json!({
        "id": GROUP, "kind": "group", "created_at": "2026-12-01T00:00:00Z",
        "name": "Wanderfreunde",
        "members": [person(LENA, "Lena"), person(JONAS, "Jonas"), person(MIRA, "Mira")],
    });
    for conversation in [&mut dm, &mut group] {
        for (key, value) in fields.as_object().expect("fields") {
            conversation[key] = value.clone();
        }
    }
    let api = FakeApi::with_gateway(true, move |method, path, body| match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([dm, group]))),
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm.clone())),
        ("GET", p) if p == format!("/dms/{GROUP}") => Some(Reply::json(group.clone())),
        ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => {
            Some(Reply::json(json!({"messages": [], "has_more": false})))
        }
        ("POST", p) if p == format!("/dms/{DM}/call/answer") => {
            posted
                .lock()
                .push(serde_json::from_str(body).expect("body"));
            Some(match answer {
                204 => Reply::status(204, Value::Null),
                status => Reply::error(status, "not_found"),
            })
        }
        _ => workspace(method, path),
    });
    (api, answers)
}

fn callable() -> Value {
    json!({"callable": true})
}

/// The app on `path`, subscribed to both conversations, its call counting
/// joins only.
fn start(api: &FakeApi, path: &str) -> (Harness<'static, Launcher>, Call) {
    let mut h = launcher(api, path);
    wait_for(&mut h, "the conversations' topics", |_| {
        [DM, GROUP]
            .iter()
            .all(|id| api.gateway.subscribed(id, Some(id)))
    });
    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    (h, call)
}

fn sit_down(call: &Call, server: &str, channel: &str) {
    call.set_state(CallState {
        status: CallStatus::Connected,
        server: Some(server.parse().unwrap()),
        channel: Some(channel.parse().unwrap()),
        ..CallState::default()
    });
}

/// `people` are in the call of `conversation`.
fn roster(api: &FakeApi, conversation: &str, people: &[&str]) {
    let seats: Vec<Value> = people
        .iter()
        .map(|user| json!({"u": user, "c": conversation}))
        .collect();
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": conversation, "snap": seats}));
}

/// Jonas calls in the DM.
fn ring(api: &FakeApi, id: u8) {
    api.gateway.push(json!({"op": "cr", "c": DM, "n": {
        "id": format!("00000000-0000-4000-8000-0000000000e{id}"),
        "at": "2026-12-20T10:00:00Z",
        "u": {"id": JONAS, "name": "Jonas", "avatar_url": null},
    }}));
}

const CARD: &str = "Jonas ruft an";

fn gone(h: &mut Harness<'_, Launcher>, label: &str) {
    wait_for(h, "it to go", |h| h.query_by_label(label).is_none());
}

fn has(h: &Harness<'_, Launcher>, role: Role, label: &str) -> bool {
    h.query_all(By::new().role(role))
        .any(|n| n.accesskit_node().label().as_deref() == Some(label))
}

fn joined(call: &Call) -> Option<(String, bool)> {
    let (server, channel, muted) = call.last_join()?;
    assert!(server == channel && !muted, "a conversation's own call");
    Some((channel.to_string(), call.last_join_rang()))
}

/// "Anrufen" joins the call and rings; once it runs the line under the
/// header has "Beitreten" instead, which rings nobody.
#[test]
fn a_conversation_is_called_from_its_header_and_a_running_call_joined() {
    let _config = TempConfig::new("call-header");
    let (api, _) = api(callable(), 204);
    let (mut h, call) = start(&api, &format!("/d/{DM}"));
    click_role(&mut h, Role::Button, "Anrufen");
    assert_eq!(joined(&call), Some((DM.to_owned(), true)));

    h.state_mut()
        .app()
        .expect("the app")
        .navigate(&format!("/d/{GROUP}"));
    wait_until(&mut h, "the group's button", |h| {
        has(h, Role::Button, "Anrufen")
    });
    roster(&api, GROUP, &[JONAS, MIRA]);
    wait_for_label(&mut h, "Anruf läuft · 2 Personen");
    assert!(!has(&h, Role::Button, "Anrufen"));
    click_role(&mut h, Role::Button, "Beitreten");
    assert_eq!(joined(&call), Some((GROUP.to_owned(), false)));
    roster(&api, GROUP, &[]);
    wait_until(&mut h, "the call's end", |h| {
        has(h, Role::Button, "Anrufen")
    });
}

/// A v0.31 server sends no `callable`; false says that nobody can be
/// called there now.
#[test]
fn a_conversation_without_callable_has_no_call_button() {
    let _config = TempConfig::new("call-not-callable");
    for fields in [json!({}), json!({"callable": false})] {
        let (api, _) = api(fields, 204);
        let (mut h, _) = start(&api, &format!("/d/{DM}"));
        wait_until(&mut h, "the header", |h| {
            has(h, Role::Button, "Angepinnte Nachrichten")
        });
        assert!(!has(&h, Role::Button, "Anrufen"));
    }
}

/// The card shows anywhere in the app. "Ablehnen" says so and joins
/// nothing, an answer on another device or the call's end closes it, and
/// "Annehmen" opens the conversation and joins without ringing back.
#[test]
fn a_call_is_answered_from_its_card() {
    let _config = TempConfig::new("call-card");
    let (api, answers) = api(callable(), 204);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));

    ring(&api, 1);
    wait_for_label(&mut h, CARD);
    click_role(&mut h, Role::Button, "Ablehnen");
    gone(&mut h, CARD);
    wait_until(&mut h, "the refusal", |_| {
        *answers.lock() == [json!({"accept": false})]
    });

    ring(&api, 2);
    wait_for_label(&mut h, CARD);
    api.gateway.push(json!({"op": "cr", "c": DM}));
    gone(&mut h, CARD);
    assert_eq!((answers.lock().len(), call.join_attempts()), (1, 0));

    ring(&api, 3);
    wait_for_label(&mut h, CARD);
    click_role(&mut h, Role::Button, "Annehmen");
    wait_for_path(&mut h, &format!("/d/{DM}"));
    wait_until(&mut h, "the join", |_| call.join_attempts() == 1);
    assert_eq!(answers.lock().last(), Some(&json!({"accept": true})));
    assert_eq!(joined(&call), Some((DM.to_owned(), false)));
    gone(&mut h, CARD);
}

/// Taken on another device a moment before, or over: the app says so and
/// joins nothing.
#[test]
fn a_call_that_is_over_is_not_joined() {
    let _config = TempConfig::new("call-over");
    let (api, _) = api(callable(), 404);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    ring(&api, 1);
    wait_for_label(&mut h, CARD);
    click_role(&mut h, Role::Button, "Annehmen");
    wait_until(&mut h, "the reason", |h| {
        let app = h.state_mut().app().expect("the app");
        app.toast_texts().contains(&"Der Anruf ist schon vorbei.")
    });
    assert_eq!(call.join_attempts(), 0);
}

/// One call at a time: from a server's call into a conversation's and back
/// the app asks before it leaves. "Abbrechen" leaves the ring open.
#[test]
fn switching_between_a_server_and_a_conversation_asks_first() {
    let _config = TempConfig::new("call-switch");
    let (api, answers) = api(callable(), 204);
    let (mut h, call) = start(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    sit_down(&call, HOME, LOUNGE);
    ring(&api, 1);
    wait_for_label(&mut h, CARD);
    click_role(&mut h, Role::Button, "Annehmen");
    wait_for_label(&mut h, SWITCH);
    wait_for_label(
        &mut h,
        "Du verlässt damit den laufenden Anruf (Wohnzimmer).",
    );
    click_role(&mut h, Role::Button, "Abbrechen");
    gone(&mut h, SWITCH);
    assert!(h.query_by_label(CARD).is_some(), "it still rings");
    assert_eq!((answers.lock().len(), call.join_attempts()), (0, 0));

    click_role(&mut h, Role::Button, "Annehmen");
    wait_for_label(&mut h, SWITCH);
    click_role(&mut h, Role::Button, "Wechseln");
    wait_until(&mut h, "the join", |_| call.join_attempts() == 1);
    assert_eq!(joined(&call), Some((DM.to_owned(), false)));

    sit_down(&call, DM, DM);
    let lounge = format!("/s/{HOME}/c/{LOUNGE}");
    h.state_mut().app().expect("the app").navigate(&lounge);
    click_role(&mut h, Role::Button, "Hierher wechseln");
    wait_for_label(&mut h, "Du verlässt damit den laufenden Anruf (Jonas).");
    assert_eq!(call.join_attempts(), 1);
    click_role(&mut h, Role::Button, "Wechseln");
    wait_until(&mut h, "the switch", |_| call.join_attempts() == 2);
    let (home, lounge) = (HOME.parse().unwrap(), LOUNGE.parse().unwrap());
    assert_eq!(call.last_join(), Some((home, lounge, false)));
}

/// The caller sees how each person answers until they join.
#[test]
fn the_caller_sees_how_the_others_answer() {
    let _config = TempConfig::new("call-answers");
    let (api, _) = api(callable(), 204);
    let (mut h, call) = start(&api, &format!("/d/{GROUP}"));
    let group = GROUP.parse().unwrap();
    let client = h.state_mut().app().expect("the app").client().clone();
    client.voice_join(group, group);
    sit_down(&call, GROUP, GROUP);
    let answers = |left: u32, jonas: &str, mira: &str| {
        api.gateway
            .push(json!({"op": "cs", "c": GROUP, "left": left,
            "people": {JONAS: jonas, MIRA: mira}}));
    };
    answers(30_000, "ringing", "limited");
    wait_for_label(&mut h, "Jonas: Klingelt …");
    wait_for_label(&mut h, "Mira: Gerade erst angerufen");
    answers(0, "ringing", "declined");
    wait_for_label(&mut h, "Jonas: Keine Antwort");
    wait_for_label(&mut h, "Mira: Abgelehnt");
    roster(&api, GROUP, &[LENA, JONAS]);
    gone(&mut h, "Jonas: Keine Antwort");
    assert!(h.query_by_label("Mira: Abgelehnt").is_some());
}

/// In its call the conversation's page is the stage of a voice channel with
/// the conversation beside it, without what only a server has; the call bar
/// names it elsewhere and leads back. With the chat closed nothing there
/// counts as read.
#[test]
fn a_conversations_call_has_the_stage_and_its_chat() {
    let _config = TempConfig::new("call-stage");
    let (api, _) = api(callable(), 204);
    let (mut h, call) = start(&api, &format!("/d/{DM}"));
    sit_down(&call, DM, DM);
    roster(&api, DM, &[LENA, JONAS]);
    wait_until(&mut h, "Jonas on the stage", |h| {
        has(h, Role::Button, "Optionen für Jonas")
    });
    let state = |state: &str| h.query_all_by_label(state).count();
    assert_eq!((state("Im Anruf"), state("Im Raum")), (2, 0));
    for server_only in [
        "Leute holen",
        "Mitgliederliste ausblenden",
        "Mitgliederliste einblenden",
    ] {
        assert!(!has(&h, Role::Button, server_only), "{server_only}");
    }
    let client = h.state_mut().app().expect("the app").client().clone();
    let dm = DM.parse().unwrap();
    let in_front = || client.with_state(|s| s.view.channel == Some(dm));
    wait_until(&mut h, "the chat", |_| in_front());
    // Left of the open chat's title, a button of the same name.
    click_node(&mut h, "the Chat button", |h| {
        h.query_all_by_role_and_label(Role::Button, "Chat")
            .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .map(id_of)
    });
    wait_until(&mut h, "the closed chat", |_| !in_front());
    wait_until_idle(&mut h);
    assert!(!in_front());

    let elsewhere = format!("/s/{HOME}/c/{ALLGEMEIN}");
    h.state_mut().app().expect("the app").navigate(&elsewhere);
    wait_for_path(&mut h, &elsewhere);
    click_role(&mut h, Role::Link, "Verbunden: Jonas");
    wait_for_path(&mut h, &format!("/d/{DM}"));
}
