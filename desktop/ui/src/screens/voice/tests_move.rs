//! "Auf dieses Gerät wechseln" (GEL-304) in the running app against the stand-in API:
//! a join while the account sits in a call on another device asks first.

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::app::testkit::{
    FakeApi, HOME, LENA, click_role, launcher, wait_for, wait_for_label, wait_until,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const QUESTION: &str = "Du bist auf einem anderen Gerät im Sprachkanal Wohnzimmer.";

/// Alone, "Beitreten" joins at once. With Lena's other device in the
/// channel it asks: "Abbrechen" joins nowhere, "Zusätzlich beitreten"
/// joins beside it, "Auf dieses Gerät wechseln" joins and takes the call over.
#[test]
fn a_join_while_the_call_runs_on_another_device_asks_first() {
    let _config = TempConfig::new("voice-move-here");
    let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for_label(&mut h, "Beitreten");
    wait_until_idle(&mut h);
    let call = h.state_mut().app().expect("the app").call().clone();
    call.count_joins_only();
    let join = |h: &mut _| click_role(h, Role::Button, "Beitreten");
    let answer = |h: &mut _, label: &str| {
        wait_for_label(h, QUESTION);
        click_role(h, Role::Button, label);
        wait_for(h, "the question to go", |h| {
            h.query_by_label(QUESTION).is_none()
        });
    };

    join(&mut h);
    wait_until(&mut h, "the join", |_| call.join_attempts() == 1);
    assert!(h.query_by_label(QUESTION).is_none());
    assert!(!call.last_join_moved_here());

    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [{"u": LENA, "c": LOUNGE}]}));
    wait_until(&mut h, "Lena's other seat", |h| {
        let app = h.state_mut().app().expect("the app");
        app.client()
            .with_state(|s| s.seat_elsewhere(None).is_some())
    });

    join(&mut h);
    answer(&mut h, "Abbrechen");
    wait_until_idle(&mut h);
    assert_eq!(call.join_attempts(), 1);

    join(&mut h);
    answer(&mut h, "Zusätzlich beitreten");
    assert_eq!(call.join_attempts(), 2);
    assert!(!call.last_join_moved_here());

    join(&mut h);
    answer(&mut h, "Auf dieses Gerät wechseln");
    assert_eq!(call.join_attempts(), 3);
    assert!(call.last_join_moved_here());
    assert_eq!(
        call.last_join(),
        Some((HOME.parse().unwrap(), LOUNGE.parse().unwrap(), false))
    );
}
