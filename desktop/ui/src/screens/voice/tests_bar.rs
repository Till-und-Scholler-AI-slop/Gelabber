//! The call bar and what it opens in every window (GEL-916): nothing lies
//! over anything else, what has no room is behind "…", and what comes from
//! the bar flies to the stage and back.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, CallState, CallStatus, LiveSound, MicStatus, VideoKey};
use serde_json::json;

use super::drawn::{H, harness, harness_from, offline};
use super::go_live::{JONAS, LOUNGE, home_with, id, in_lounge, open};
use super::{LENA, SERVER, SOFA};
use crate::app::AppCtx;
use crate::app::testkit::{HOME, LENA as LENA_ID, click_role, wait_for, wait_for_label};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::stage::{Kind, PicId};
use crate::screens::voice::video::tests::solid;
use crate::screens::voice::{call_bar, page, session, tile, volume};

/// The bar over the window's whole width.
fn whole_bar(ui: &mut egui::Ui, app: &mut AppCtx) {
    let window = ui.ctx().content_rect();
    let top = window.bottom() - call_bar::HEIGHT;
    call_bar::show(ui, app, Rect::from_min_max(pos2(0.0, top), window.max));
}

/// What there is to press in the bar.
fn controls(h: &H, bar: Rect) -> Vec<(String, Rect)> {
    h.query_all_by_role(Role::Button)
        .filter(|n| bar.intersects(n.rect()))
        .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect()))
        .collect()
}

/// The microphone says "Push-to-Talk" where the bar has words, and in a
/// narrow bar what its button has room for.
#[test]
fn the_push_to_talk_word_stays_in_its_button() {
    let _config = TempConfig::new("bar-push-to-talk-word");
    let (client, call) = offline();
    call.set_state(super::drawn::in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), whole_bar);
    super::drawn::push_to_talk_key(&h.ctx, &call, "KeyA", "A");
    for (width, word) in [(480.0, "PTT"), (1280.0, "Push-to-Talk")] {
        h.set_size(vec2(width, 360.0));
        h.run_steps(3);
        let button = h.get_by_label("Stummschalten").rect();
        let shapes = &h.output().shapes;
        let words = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == word => Some(t.visual_bounding_rect()),
            _ => None,
        });
        let words = words.unwrap_or_else(|| panic!("no {word:?} at {width}"));
        assert!(
            button.contains_rect(words),
            "{width}: {words:?} in {button:?}"
        );
    }
}

/// In every width a window can have, and in every state of the call, each
/// control is in the bar, has a name, and shares its place with no other.
#[test]
fn no_control_lies_over_another_at_any_width() {
    let calm = super::joined();
    let states = [
        calm.clone(),
        CallState {
            live: true,
            live_sound: LiveSound::Sharing,
            camera: true,
            muted: true,
            deafened: true,
            ..calm.clone()
        },
        CallState {
            mic: MicStatus::Denied,
            status: CallStatus::Reconnecting,
            ..calm.clone()
        },
        CallState {
            mic_silent: true,
            ..calm
        },
    ];
    for state in states {
        let (client, call) = offline();
        call.set_state(state);
        let mut h = harness(client, call, whole_bar);
        for width in (320..=1400).rev().step_by(20) {
            let width = width as f32;
            h.set_size(vec2(width, 360.0));
            h.run_steps(3);
            let bar = Rect::from_min_max(pos2(0.0, 360.0 - call_bar::HEIGHT), pos2(width, 360.0));
            let all = controls(&h, bar);
            assert!(all.len() >= 6, "{width}: {all:?}");
            for (i, (name, rect)) in all.iter().enumerate() {
                assert!(!name.is_empty(), "{width}: {rect:?} has no name");
                assert!(bar.contains_rect(*rect), "{width}: {name} {rect:?}");
                assert!(rect.width() >= 20.0 && rect.height() >= 28.0, "{name}");
                for (other, at) in &all[i + 1..] {
                    let shared = rect.intersect(*at);
                    assert!(
                        shared.width() <= 0.0 || shared.height() <= 0.0,
                        "{width}: {name} {rect:?} and {other} {at:?}"
                    );
                }
            }
        }
    }
}

/// In a small window the camera, the Live and the whiteboard are behind "…",
/// where they still do what their buttons do.
#[test]
fn a_small_window_keeps_everything_behind_more() {
    let (client, call) = offline();
    call.set_state(super::joined());
    let mut h = harness(client, call.clone(), whole_bar);
    h.set_size(vec2(320.0, 360.0));
    h.run_steps(4);
    assert!(h.query_by_label("Live gehen").is_none());
    let menu = |h: &mut H| {
        h.get_by_label("Mehr").click();
        h.run_steps(20);
    };
    menu(&mut h);
    let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(320.0, 360.0));
    for entry in [
        "Kamera einschalten",
        "Live gehen",
        "Ton mitsenden",
        "Qualität",
    ] {
        let at = h.get_by_label(entry).rect();
        assert!(window.contains_rect(at), "{entry}: {at:?}");
    }
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    assert_eq!(call.live_starts(), 1);
    assert!(h.query_by_label("Qualität").is_none(), "closed");
    let mut state = call.state();
    state.live = true;
    call.set_state(state);
    menu(&mut h);
    h.get_by_label("Live beenden").click();
    h.run_steps(4);
    assert_eq!(call.live_stops(), 1);
}

/// The mixer and the microphone's menu fit the smallest window, and what is
/// longer scrolls.
#[test]
fn the_menus_stay_inside_the_smallest_window() {
    let (client, call) = offline();
    call.set_state(super::joined());
    let mut h = harness(client, call, whole_bar);
    h.set_size(vec2(480.0, 360.0));
    h.run_steps(4);
    let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 360.0));
    for (angle, inside) in [
        ("Ausgabeeinstellungen", ["Lautsprecher", "Alle: Lautstärke"]),
        ("Eingabeeinstellungen", ["Mikrofon", "Audioeinstellungen"]),
    ] {
        h.get_by_label(angle).click();
        h.run_steps(20);
        for label in inside {
            let at = h.get_by_label(label).rect();
            assert!(window.contains_rect(at), "{label}: {at:?}");
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(20);
    }
}

/// Everyone else in the call has a row in the mixer, whose speaker silences
/// them for this device alone; who comes gets one while it is open.
#[test]
fn the_mixer_has_a_row_for_everyone_else() {
    let _config = TempConfig::new("mixer-rows");
    let may = Arc::new(AtomicBool::new(true));
    let api = home_with(true, may, |_, _| None);
    let (mut h, call) = open(&api, LENA_ID, false);
    call.set_state(in_lounge(false));
    click_role(&mut h, Role::Button, "Ausgabeeinstellungen");
    wait_for_label(&mut h, "Alle: Lautstärke");
    let row = "Jonas: Lautstärke";
    assert!(h.query_by_label(row).is_none());
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [
            {"u": LENA_ID, "c": LOUNGE}, {"u": JONAS, "c": LOUNGE},
        ]}));
    wait_for_label(&mut h, row);
    click_role(&mut h, Role::Button, "Jonas: für dich stumm");
    wait_for(&mut h, "his slider to make way", |h| {
        h.query_by_label(row).is_none()
    });
    assert!(volume::level(&h.ctx, id(JONAS)).muted);
    assert!(call.volumes()[&id(JONAS)].muted, "the call hears of it");
}

/// The voice room over the call bar, a picture every 60th of a second.
fn room_and_bar(motion: prefs::Motion) -> (H, Call) {
    let (client, call) = offline();
    call.set_state(super::joined());
    let builder = Harness::builder().with_step_dt(1.0 / 60.0);
    let mut h = harness_from(builder, client, call.clone(), |ui, app| {
        let window = ui.ctx().content_rect();
        let foot = window.bottom() - call_bar::HEIGHT;
        whole_bar(ui, app);
        let room = session::build(&super::state(), &app.call.state(), SERVER, SOFA);
        let rect = Rect::from_min_max(window.min, pos2(window.right(), foot));
        page::draw(ui, app, &room.expect("room"), rect, rect.right());
    });
    prefs::update(&h.ctx, |p| p.motion = motion);
    h.run_steps(30);
    (h, call)
}

/// Lena goes live: her picture comes out of the button, is between it and
/// its place half-way, and there a quarter of a second later. With less
/// motion it is there at once.
#[test]
fn the_own_live_flies_from_its_button_to_the_stage() {
    let own = PicId {
        user: LENA,
        kind: Kind::Live,
    };
    let at = |h: &H| h.ctx.read_response(tile::picture_id(own)).map(|r| r.rect);
    let go_live = |motion| {
        let (mut h, call) = room_and_bar(motion);
        let button = h.get_by_label("Live gehen").rect();
        let mut state = super::joined();
        state.live = true;
        state.participants[0].live = Some(VideoKey::live(LENA));
        call.show_frame(VideoKey::live(LENA), solid(64, 36, 200, 128, 128, 1));
        call.set_state(state);
        let mut way = Vec::new();
        for _ in 0..30 {
            h.step();
            way.extend(at(&h));
        }
        (button, way)
    };
    let (button, way) = go_live(prefs::Motion::Full);
    let there = *way.last().expect("the picture");
    let far = |rect: Rect| rect.center().distance(there.center());
    let whole = button.center().distance(there.center());
    assert!(far(way[0]) > whole * 0.6, "from the button: {:?}", way[0]);
    assert!(
        way.iter().any(|r| (0.05..0.6).contains(&(far(*r) / whole))),
        "a picture on its way"
    );
    // 240 ms are 15 pictures.
    assert!(way[17..].iter().all(|r| far(*r) < 0.5), "{way:?}");

    let (_, way) = go_live(prefs::Motion::Reduce);
    assert!(way.iter().all(|r| *r == way[0]), "{way:?}");
}

/// While the connection is gone the stage says so over the room, which keeps
/// its people; back again, the words are gone.
#[test]
fn a_lost_connection_is_said_over_the_stage() {
    let _config = TempConfig::new("stage-interrupted");
    let (mut h, call) = room_and_bar(prefs::Motion::Reduce);
    let words = "Verbinde …";
    let said = |h: &H| {
        let stage = h.ctx.content_rect().bottom() - call_bar::HEIGHT;
        h.query_all_by_role_and_label(Role::Status, words)
            .any(|n| n.rect().bottom() < stage)
    };
    assert!(!said(&h));
    let back = call.state();
    call.set_state(CallState {
        status: CallStatus::Reconnecting,
        ..back.clone()
    });
    h.run_steps(4);
    assert!(said(&h));
    call.set_state(back);
    h.run_steps(4);
    assert!(!said(&h));
}
