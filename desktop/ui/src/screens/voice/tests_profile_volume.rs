//! GEL-275: the profile of someone in this device's call has their volume,
//! as on the web (MemberProfileDialog.tsx); nobody else's does.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use super::go_live::{JONAS, home_with, id, in_lounge, open, person_row, secondary_click};
use crate::app::testkit::{
    FakeApi, HOME, LENA, click_now, click_role, focused_label, wait_for, wait_for_label,
    wait_until_idle,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::shell::overlays::{self, person_card::testing::whole};
use crate::screens::voice::volume;
use crate::setup::Launcher;

const PLACE: &str = "In Wohnzimmer";
const PLACE_LIVE: &str = "Live in Wohnzimmer";
const MUTE: &str = "Lokal stummschalten";

fn api() -> FakeApi {
    home_with(true, Arc::new(AtomicBool::new(true)), |_, _| None)
}

fn slider(h: &Harness<'_, Launcher>) -> Option<egui::Rect> {
    h.query_by_role_and_label(Role::Slider, "Lautstärke")
        .map(|n| n.rect())
}

fn open_profile(h: &mut Harness<'static, Launcher>, user: &str, place: &str) {
    overlays::open_member(&h.ctx.clone(), id(HOME), id(user));
    wait_for(h, "the profile", |h| {
        h.query_by_role_and_label(Role::Link, place).is_some()
    });
    wait_until_idle(h);
}

/// In Jonas's call his card has the slider and the local mute in one line
/// under the line with the channel; the main button has the focus. Its
/// values are the call's; when he leaves, it goes and the card stays.
#[test]
fn the_profile_of_someone_in_the_own_call_has_their_volume() {
    let _config = TempConfig::new("profile-volume");
    let api = api();
    let (mut h, call) = open(&api, JONAS, false);
    call.set_state(in_lounge(false));
    wait_until_idle(&mut h);
    open_profile(&mut h, JONAS, PLACE);
    let place = h.get_by_role_and_label(Role::Link, PLACE).rect();
    let track = slider(&h).expect("the volume slider");
    assert!(track.top() > place.bottom(), "under the channel's line");
    let mute = h.get_by_role_and_label(Role::Button, MUTE).rect();
    assert!(mute.right() < track.left(), "one line: {track:?}");
    assert_eq!(focused_label(&h).as_deref(), Some("Nachricht"));

    // The whole profile has it at length, with the way back to 100 %.
    whole(&mut h);
    h.get_by_role_and_label(Role::Button, "Zurücksetzen");
    click_now(&mut h, MUTE, |h| {
        h.query_by_role_and_label(Role::CheckBox, MUTE)
            .map(|n| n.accesskit_node().locate().0)
    });
    wait_for(&mut h, "Jonas muted on this client", |h| {
        volume::level(&h.ctx, id(JONAS)).muted
    });

    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": []}));
    wait_for(&mut h, "the volume gone with Jonas", |h| {
        slider(h).is_none()
    });
    h.get_by_role_and_label(Role::Button, "Nachricht");
}

/// Outside his call, and in one's own profile, there is no volume to set;
/// the row's menu then promises only the profile.
#[test]
fn only_the_own_call_offers_a_volume() {
    let _config = TempConfig::new("profile-volume-none");
    let api = api();
    let (mut h, call) = open(&api, JONAS, true);
    let at = person_row(&h).expect("the row").center();
    open_profile(&mut h, JONAS, PLACE_LIVE);
    assert!(slider(&h).is_none(), "not in Jonas's call");
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the profile closed", |h| {
        h.query_by_role_and_label(Role::Link, PLACE_LIVE).is_none()
    });

    call.set_state(in_lounge(false));
    wait_until_idle(&mut h);
    secondary_click(&mut h, at);
    click_role(&mut h, Role::MenuItem, "Profil und Lautstärke");
    wait_for(&mut h, "the volume in the profile", |h| slider(h).is_some());
    h.key_press(egui::Key::Escape);
    wait_for(&mut h, "the profile closed", |h| slider(h).is_none());

    overlays::open_member(&h.ctx.clone(), id(HOME), id(LENA));
    wait_for_label(&mut h, "Profil bearbeiten");
    wait_until_idle(&mut h);
    assert!(slider(&h).is_none(), "never for oneself");
}
