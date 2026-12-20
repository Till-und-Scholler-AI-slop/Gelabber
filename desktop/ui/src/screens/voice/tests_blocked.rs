//! The question before joining a channel someone blocked is in (GEL-155),
//! in the running app against the stand-in API.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::app::testkit::{
    FakeApi, HOME, LENA, Reply, click_role, launcher, wait_for, wait_for_label, wait_until,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const MAX: &str = "00000000-0000-4000-8000-0000000000a9";
const QUESTION: &str = "Eine Person, die du blockiert hast, ist in diesem Kanal.";
const ELSEWHERE: &str = "Du bist auf einem anderen Gerät im Sprachkanal Wohnzimmer.";

/// Lena blocks Max, who sits in the channel: "Abbrechen" joins nowhere and
/// the next join asks again; "Trotzdem beitreten" joins, and from then on
/// the channel asks no more. With her call on another device too, that
/// question comes second.
#[test]
fn a_join_to_someone_blocked_asks_first() {
    let _config = TempConfig::new("voice-blocked-inside");
    let api = FakeApi::with_gateway(true, |method, path, _| match (method, path) {
        ("GET", "/users/me/blocks") => Some(Reply::json(json!([{
            "id": MAX, "name": "Max", "avatar_url": null,
            "created_at": "2026-01-01T00:00:00Z"
        }]))),
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    wait_until_idle(&mut h);
    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    let join = |h: &mut _| click_role(h, Role::Button, "Beitreten");
    let answer = |h: &mut _, question: &str, label: &str| {
        wait_for_label(h, question);
        click_role(h, Role::Button, label);
        wait_for(h, "the question to go", |h| {
            h.query_by_label(question).is_none()
        });
    };
    let seats = |snap: serde_json::Value| {
        api.gateway
            .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
    };

    seats(json!([{"u": MAX, "c": LOUNGE}]));
    wait_until(&mut h, "Max in the channel", |h| {
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.blocked_inside(HOME.parse().unwrap(), LOUNGE.parse().unwrap()))
    });
    join(&mut h);
    wait_for_label(&mut h, "Ihr werdet euch gegenseitig hören.");
    answer(&mut h, QUESTION, "Abbrechen");
    wait_until_idle(&mut h);
    assert_eq!(call.join_attempts(), 0);

    seats(json!([{"u": MAX, "c": LOUNGE}, {"u": LENA, "c": LOUNGE}]));
    wait_until(&mut h, "Lena's other seat", |h| {
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.seat_elsewhere(None).is_some())
    });
    join(&mut h);
    answer(&mut h, QUESTION, "Trotzdem beitreten");
    assert_eq!(call.join_attempts(), 0);
    answer(&mut h, ELSEWHERE, "Zusätzlich beitreten");
    assert_eq!(call.join_attempts(), 1);

    seats(json!([{"u": MAX, "c": LOUNGE}]));
    wait_until(&mut h, "Lena's other seat to go", |h| {
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.seat_elsewhere(None).is_none())
    });
    join(&mut h);
    wait_until(&mut h, "the join", |_| call.join_attempts() == 2);
    assert!(h.query_by_label(QUESTION).is_none());
}
