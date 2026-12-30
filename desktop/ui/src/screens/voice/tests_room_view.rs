//! GEL-205: the room view in the running app against the stand-in API:
//! picked in the header, a press or a key on a free seat, and what stays
//! when pictures come and go.

use std::sync::Arc;

use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_call::{Call, CallState, CallStatus, Participant, VideoKey};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::app::testkit::{
    FakeApi, HOME, LENA, click, click_role, launcher, wait_for, wait_for_label, wait_until,
    workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::{page, room_view, session, stage};
use crate::setup::Launcher;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
const MIRA: &str = "00000000-0000-4000-8000-0000000000b8";

fn home() -> FakeApi {
    FakeApi::with_gateway(true, |method, path, _| {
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

/// In the call of the channel's page with Jonas, who shows his camera with
/// `camera`.
fn call(camera: bool) -> CallState {
    CallState {
        status: CallStatus::Connected,
        server: Some(HOME.parse().unwrap()),
        channel: Some(LOUNGE.parse().unwrap()),
        participants: vec![Participant {
            user: JONAS.parse().unwrap(),
            camera: camera.then_some(VideoKey(7)),
            ..Participant::default()
        }],
        ..CallState::default()
    }
}

fn set_call(h: &mut Harness<'_, Launcher>, state: CallState) {
    h.state_mut()
        .app()
        .expect("the app")
        .call()
        .set_state(state);
}

/// The gateway's snapshot: who sits where.
fn seated(api: &FakeApi, people: &[(&str, Option<u8>)]) {
    let snap: Vec<Value> = people
        .iter()
        .map(|(u, seat)| {
            let mut entry = json!({"u": u, "c": LOUNGE, "v": false});
            if let Some(seat) = seat {
                entry["seat"] = json!(seat);
            }
            entry
        })
        .collect();
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap, "calls": []}));
}

fn moves(api: &FakeApi, user: &str, seat: u8) {
    api.gateway.push(json!({
        "op": "sig", "t": "seat", "s": HOME, "c": LOUNGE, "u": user, "seat": seat
    }));
}

/// Lena, Jonas and Mira in the call on the first three seats.
fn in_call(api: &FakeApi) -> Harness<'static, Launcher> {
    let mut h = launcher(api, &format!("/s/{HOME}/c/{LOUNGE}"));
    wait_for(&mut h, "the channel and its subscription", |h| {
        h.query_by_label("Beitreten").is_some() && api.gateway.subscribed(HOME, None)
    });
    set_call(&mut h, call(false));
    seated(api, &[(LENA, Some(0)), (JONAS, Some(1)), (MIRA, Some(2))]);
    h
}

/// "Raum" from the header's menu.
fn sit_down(h: &mut Harness<'_, Launcher>) {
    click(h, "Ansicht");
    click_role(h, Role::MenuItemCheckBox, "Raum");
    wait_for_label(h, "Plätze im Raum");
}

/// Whether the header's menu has "Raum"; the menu closes again.
fn offered(h: &mut Harness<'_, Launcher>) -> bool {
    click(h, "Ansicht");
    let full = |h: &Harness<'_, Launcher>| {
        h.query_by_role_and_label(Role::MenuItem, "Vollbild")
            .is_some()
    };
    wait_for(h, "the menu", full);
    let there = h.query_by_label("Raum").is_some();
    h.key_press(egui::Key::Escape);
    wait_until(h, "the menu gone", |h| !full(h));
    there
}

/// The seat frames the app sent.
fn asked(api: &FakeApi) -> Vec<Value> {
    let mut frames = api.gateway.sent_by_app();
    frames.retain(|f| f["t"] == "seat");
    frames
}

/// Who or what is on each seat, in the order a screen reader meets them.
fn on_seats(h: &Harness<'_, Launcher>) -> Vec<String> {
    let room = h.get_by_label("Plätze im Raum").rect();
    h.query_all_by_role(Role::Button)
        .filter(|n| room.contains_rect(n.rect()))
        .filter_map(|n| n.accesskit_node().label())
        .filter_map(|label| {
            let person = label.strip_prefix("Profil von ").map(str::to_owned);
            person.or_else(|| label.starts_with("Platz ").then_some(label))
        })
        .collect()
}

fn free(seats: impl IntoIterator<Item = usize>) -> Vec<String> {
    seats
        .into_iter()
        .map(|n| format!("Platz {n} nehmen"))
        .collect()
}

fn focused(h: &Harness<'_, Launcher>) -> Option<String> {
    h.query_all(By::new().predicate(|n| n.is_focused()))
        .next()
        .and_then(|n| n.accesskit_node().label())
}

#[test]
fn people_take_seats_around_the_table() {
    let _config = TempConfig::new("room-view");
    let api = home();
    let mut h = in_call(&api);
    sit_down(&mut h);
    let people = ["Lena", "Jonas", "Mira"].map(str::to_owned);
    assert_eq!(on_seats(&h), [people.to_vec(), free(4..=12)].concat());
    // Clockwise from the top.
    let at = |h: &Harness<'_, Launcher>, label: &str| {
        // The avatar; the name under it is the profile's button too.
        h.query_all_by_label(label).next().expect(label).rect()
    };
    let (top, below) = (at(&h, "Profil von Lena"), at(&h, "Platz 7 nehmen"));
    assert!(top.right() < at(&h, "Profil von Jonas").left());
    assert!(below.top() > top.bottom());
    assert!(at(&h, "Platz 10 nehmen").right() < top.left());
    // A person's menu, as on their tile.
    click(&mut h, "Optionen für Mira");
    wait_for_label(&mut h, "Profil");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    // The press asks, the server's word moves.
    click(&mut h, "Platz 8 nehmen");
    let frame = |seat| json!({"op": "sig", "t": "seat", "s": HOME, "c": LOUNGE, "seat": seat});
    wait_for(&mut h, "the seat asked for", |_| asked(&api) == [frame(7)]);
    assert_eq!(on_seats(&h)[0], "Lena");
    moves(&api, LENA, 7);
    wait_for(&mut h, "Lena's new seat", |h| on_seats(h)[7] == "Lena");
    assert_eq!(on_seats(&h)[0], "Platz 1 nehmen");

    // By keyboard: the next seat is the next stop, and the focus stays with
    // Lena once its button is gone.
    let id = room_view::free_seat_id(LOUNGE.parse().unwrap(), 3);
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert_eq!(focused(&h).as_deref(), Some("Platz 5 nehmen"));
    h.key_press(egui::Key::Enter);
    wait_for(&mut h, "the next seat asked for", |_| {
        asked(&api).last() == Some(&frame(4))
    });
    moves(&api, LENA, 4);
    wait_for(&mut h, "the focus on Lena's seat", |h| {
        focused(h).as_deref() == Some("Profil von Lena")
    });
}

/// A refusal leaves the call alone; only who was slower needs no notice.
#[test]
fn a_refused_seat_is_said_unless_someone_was_faster() {
    let _config = TempConfig::new("room-view-refused");
    let api = home();
    let mut h = in_call(&api);
    wait_for(&mut h, "Mira", |h| {
        h.query_all_by_label("Profil von Mira").next().is_some()
    });
    let refuse = |e: &str| {
        api.gateway
            .push(json!({"op": "err", "e": e, "r": "voice_seat", "s": HOME, "c": LOUNGE}));
    };
    refuse("conflict");
    refuse("rate_limited");
    wait_for_label(
        &mut h,
        "Du hast gerade zu oft den Platz gewechselt. Warte einen Moment.",
    );
    assert!(
        h.query_by_label("Der Platz wurde nicht gewechselt.")
            .is_none()
    );
    let call = h.state_mut().app().expect("the app").call().clone();
    assert_eq!(call.state().status, CallStatus::Connected);
}

#[test]
fn the_room_makes_way_for_a_camera_and_comes_back() {
    let _config = TempConfig::new("room-view-camera");
    let api = home();
    let mut h = in_call(&api);
    sit_down(&mut h);
    set_call(&mut h, call(true));
    wait_until(&mut h, "the table gone", |h| {
        h.query_by_label("Plätze im Raum").is_none()
    });
    assert!(!offered(&mut h));
    set_call(&mut h, call(false));
    wait_for_label(&mut h, "Plätze im Raum");
    // Without a seat for everyone it is not offered.
    seated(&api, &[(LENA, None), (JONAS, None), (MIRA, None)]);
    wait_until(&mut h, "the table gone", |h| {
        h.query_by_label("Plätze im Raum").is_none()
    });
    assert!(!offered(&mut h));
}

/// The page of Lena, Jonas and Mira on `seats`, `width` wide; the seats are
/// the test's to change.
fn drawn(width: f32, seats: Arc<Mutex<[u8; 3]>>) -> (super::drawn::H, Call) {
    use super::{JONAS, LENA, MIRA, SERVER, SOFA};
    let (client, call) = super::drawn::offline();
    call.set_state(super::joined());
    // A frame per step, as in the app, to see the way someone takes.
    let builder = Harness::builder().with_step_dt(1.0 / 60.0);
    let mut h = super::drawn::harness_from(builder, client, call.clone(), move |ui, app| {
        let mut s = super::state();
        for (user, seat) in [LENA, JONAS, MIRA].into_iter().zip(*seats.lock()) {
            s.apply_sig(
                &serde_json::from_value(json!({
                    "t": "j", "s": SERVER, "c": SOFA, "u": user, "seat": seat
                }))
                .expect("a join"),
            );
        }
        let room = session::build(&s, &super::joined(), SERVER, SOFA).expect("room");
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 700.0));
        page::draw(ui, app, &room, rect, rect.right());
    });
    stage::choose_room(&h.ctx, (SERVER, SOFA), true);
    h.run_steps(3);
    (h, call)
}

/// Where the table has no room the people stand on the stage as without it,
/// and the menu does not offer it.
#[test]
fn a_narrow_stage_has_no_table() {
    let (mut h, _call) = drawn(520.0, Arc::new(Mutex::new([3, 1, 0])));
    assert!(h.query_by_label("Plätze im Raum").is_none());
    let rects = ["Profil von Lena", "Profil von Jonas", "Profil von Mira"]
        .map(|label| h.get_by_label(label).rect());
    assert!(
        rects.iter().all(|r| r.left() >= 0.0 && r.right() <= 520.0),
        "{rects:?}"
    );
    h.get_by_label("Ansicht").click();
    h.run_steps(4);
    h.get_by_label("Vollbild");
    assert!(h.query_by_label("Raum").is_none());
}

#[test]
fn people_move_as_motion_is_wanted() {
    for reduced in [false, true] {
        let seats = Arc::new(Mutex::new([0, 1, 2]));
        let (mut h, _call) = drawn(744.0, seats.clone());
        prefs::update(&h.ctx, |p| {
            p.motion = if reduced {
                prefs::Motion::Reduce
            } else {
                prefs::Motion::Full
            };
        });
        let x = |h: &super::drawn::H| h.get_by_label("Profil von Jonas").rect().center().x;
        let from = x(&h);
        seats.lock()[1] = 2;
        seats.lock()[2] = 1;
        h.run_steps(3);
        let under_way = x(&h);
        h.run_steps(60);
        let there = x(&h);
        assert!(
            from < under_way && there > from,
            "{from} {under_way} {there}"
        );
        assert_eq!(under_way == there, reduced, "{from} {under_way} {there}");
    }
}

/// GEL-194: a voice comes from its person's seat.
#[test]
fn voices_play_from_the_seats() {
    use super::{JONAS, MIRA};
    let seats = Arc::new(Mutex::new([0, 1, 2]));
    let (mut h, call) = drawn(744.0, seats.clone());
    let places = || [JONAS, MIRA].map(|user| call.voice_places().get(&user).copied());
    assert_eq!(places(), [Some(0.17), Some(0.34)]);
    // The seat at the left end of the table.
    seats.lock()[1] = 9;
    h.run_steps(2);
    assert_eq!(places(), [Some(-0.52), Some(0.34)]);
}

/// Before joining the own place waits on the stage: a press on it joins as
/// "Beitreten" does. The keyboard and screen readers keep that one button.
#[test]
fn the_own_place_joins_as_the_button_does() {
    let _config = TempConfig::new("own-place");
    let api = home();
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{LOUNGE}"));
    let own = egui::Id::unique(("stage-place", LENA.parse::<uuid::Uuid>().unwrap()));
    wait_for(&mut h, "the own place", |h| {
        h.ctx.read_response(own).is_some()
    });
    assert_eq!(h.query_all_by_label("Beitreten").count(), 1);
    let call = h.state_mut().app().expect("the app").call().clone();
    assert_eq!(call.join_attempts(), 0);
    let place = h.ctx.read_response(own).expect("the own place").rect;
    crate::app::testkit::press_at(&mut h, place.center());
    assert_eq!(call.join_attempts(), 1);
    assert!(h.ctx.memory(|m| m.focused()).is_none());
}
