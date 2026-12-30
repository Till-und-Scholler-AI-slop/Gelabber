//! The sound of one watched Live (GEL-215) drawn in egui_kittest: the
//! speaker on its picture, its menu and the strip of the large view set that
//! Live alone, and the device remembers them per own account.

use std::collections::HashMap;

use egui::accesskit::{Role, Toggled};
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, CallState, LiveLevel, VideoKey};
use uuid::Uuid;

use super::drawn::{H, harness, offline, picture};
use super::{JONAS, LENA, MIRA, SERVER, SOFA};
use crate::platform::paths;
use crate::screens::settings::prefs;
use crate::screens::voice::stage::{Kind, PicId};
use crate::screens::voice::{fullscreen, levels, page, session, tile};

const OFF: &str = "Ton aus";

fn level(volume: f64, muted: bool) -> LiveLevel {
    LiveLevel { volume, muted }
}

/// The watched Lives of Jonas and Mira, one above the other, this wide.
fn two_lives(place: tile::Place, width: f32) -> (H, Call) {
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), move |ui, app| {
        for (i, (user, name)) in [(JONAS, "Jonas"), (MIRA, "Mira")].into_iter().enumerate() {
            let mut live = picture(user, Kind::Live, name, false);
            live.watching = true;
            let at = pos2(312.0, 20.0 + 380.0 * i as f32);
            super::show_picture(
                ui,
                app,
                Rect::from_min_size(at, vec2(width, width * 9.0 / 16.0)),
                &live,
                None,
                place,
                None,
            );
        }
    });
    h.run_steps(4);
    (h, call)
}

/// Whether each Live's speaker shows its sound off, from the top.
fn off(h: &H) -> Vec<bool> {
    let mut speakers: Vec<_> = h.query_all_by_role_and_label(Role::Button, OFF).collect();
    speakers.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    speakers
        .iter()
        .map(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        .collect()
}

/// Presses the speaker of the Live on top.
fn press_first(h: &mut H) {
    h.query_all_by_role_and_label(Role::Button, OFF)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("a speaker")
        .click();
    h.run_steps(4);
}

#[test]
fn the_speaker_on_a_picture_turns_off_that_live_alone() {
    let (mut h, call) = two_lives(tile::Place::Stage, 640.0);
    assert_eq!(off(&h), [false, false]);
    press_first(&mut h);
    assert_eq!(off(&h), [true, false]);
    assert_eq!(
        call.live_levels(),
        HashMap::from([(JONAS, level(1.0, true))])
    );
    assert!(!prefs::get(&h.ctx).source_audio_muted);
    press_first(&mut h);
    assert_eq!(off(&h), [false, false]);
    assert_eq!(call.live_levels()[&JONAS], LiveLevel::default());
}

/// "Live-Ton" muted for all shows on each picture; the speaker there ends it.
#[test]
fn a_mute_of_all_lives_shows_on_each_picture() {
    let (mut h, call) = two_lives(tile::Place::Float, 640.0);
    prefs::update(&h.ctx, |p| p.source_audio_muted = true);
    h.run_steps(4);
    assert_eq!(off(&h), [true, true]);
    press_first(&mut h);
    assert_eq!(off(&h), [false, false]);
    assert!(!prefs::get(&h.ctx).source_audio_muted);
    assert_eq!(call.live_levels()[&JONAS], LiveLevel::default());
}

/// The speaker on a large picture unfolds that Live's slider, also for the
/// keyboard; a small one has neither: the mixer sets it.
#[test]
fn the_speaker_unfolds_the_lives_slider() {
    let (mut h, call) = two_lives(tile::Place::Stage, 640.0);
    let slider = "Lautstärke dieses Lives";
    assert!(h.query_by_label(slider).is_none());
    h.query_all_by_role_and_label(Role::Button, OFF)
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("a speaker")
        .focus();
    h.run_steps(20);
    let speaker = h
        .query_all_by_role_and_label(Role::Button, OFF)
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the speaker");
    let track = h.get_by_role_and_label(Role::Slider, slider);
    assert!(track.rect().right() <= speaker.left());
    track.focus();
    h.run_steps(4);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(4);
    assert_eq!(
        call.live_levels(),
        HashMap::from([(JONAS, level(1.01, false))])
    );

    let (h, _) = two_lives(tile::Place::Stage, 200.0);
    assert_eq!(off(&h), [false; 0]);
}

/// Over one Live the strip sets that Live; over the whole stage
/// "Live-Ton", as before.
#[test]
fn the_strip_sets_the_live_it_is_over() {
    let mut state: CallState = super::joined();
    state.participants[1].live = Some(VideoKey(7));
    state.participants[1].watching = true;
    let room = session::build(&super::state(), &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call.clone(), move |ui, app| {
        {
            let rect = ui.ctx().content_rect();
            page::draw(ui, app, &room, rect, rect.right())
        };
    });
    let jonas = PicId {
        user: JONAS,
        kind: Kind::Live,
    };
    fullscreen::open(&h.ctx, jonas);
    h.run_steps(4);
    h.get_by_role_and_label(Role::Slider, "Lautstärke dieses Lives");
    assert!(h.query_by_label("Live-Ton-Lautstärke").is_none());
}

#[test]
fn a_lives_level_is_kept_per_own_account() {
    let _config = paths::testing::TempConfig::new("live-levels");
    let saved = || assert!(paths::flush(std::time::Duration::from_secs(10)));
    let ctx = egui::Context::default();
    let (_, call) = offline();
    let sync = |account: Uuid| levels::sync::<LiveLevel>(&ctx, &call, Some(account));
    sync(LENA);
    levels::set(&ctx, &call, JONAS, level(1.4, true));
    // Another account of this device: its own levels, the first one's saved.
    sync(MIRA);
    saved();
    assert_eq!(call.live_levels(), HashMap::new());
    levels::set(&ctx, &call, JONAS, level(0.2, false));
    sync(LENA);
    saved();
    assert_eq!(
        call.live_levels(),
        HashMap::from([(JONAS, level(1.4, true))])
    );
    sync(MIRA);
    assert_eq!(
        call.live_levels(),
        HashMap::from([(JONAS, level(0.2, false))])
    );
}
