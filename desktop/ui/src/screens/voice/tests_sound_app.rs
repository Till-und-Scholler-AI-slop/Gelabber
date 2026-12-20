//! GEL-230: "Ton von" in the Live menus.

use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, CallState, Device, LiveApp, LiveSound, MicStatus, VideoKey};

use super::drawn::{H, bar, harness, in_sofa, offline};
use super::{LENA, SERVER, SOFA};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::{call_bar, session};

const ALL: &str = "Ton von: Alle Anwendungen außer Gelabber";
const UNNAMED: &str =
    "Das System nennt keine Anwendung zu dieser Quelle. Es gilt deine gespeicherte Auswahl.";

fn device(id: &str, label: &str) -> Device {
    Device {
        id: id.into(),
        label: label.into(),
    }
}

/// The bar with its Live menu open: before a Live, or the own Live's list.
fn menu_of(mut state: CallState) -> (H, Call) {
    state.devices.apps = vec![device("spotify.exe", "Spotify")];
    let mut s = super::state();
    if state.live {
        s.live.insert(SERVER, [(SOFA, vec![LENA])].into());
        let own = state.participants.iter_mut().find(|p| p.user == LENA);
        own.expect("the own tile").live = Some(VideoKey::live(LENA));
    }
    let room = session::build(&s, &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call.clone(), bar);
    h.ctx
        .data_mut(|d| d.insert_temp(call_bar::test_room_id(), room));
    h.run_steps(4);
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    (h, call)
}

fn live_with(app: LiveApp) -> CallState {
    CallState {
        live: true,
        live_sound: LiveSound::Sharing,
        live_app: app,
        ..super::joined()
    }
}

/// What the entry named `label` says under its name.
fn note(h: &H, label: &str) -> Option<String> {
    h.get_by_label(label).accesskit_node().description()
}

#[test]
fn the_live_names_the_windows_application_and_takes_another() {
    let _config = TempConfig::new("live-sound-app");
    let window = LiveApp::Window(device("game.exe", "Spiel"));
    let (mut h, call) = menu_of(live_with(window));
    let shown = note(&h, "Ton von: Spiel");
    assert_eq!(
        shown.as_deref(),
        Some("Die Anwendung des geteilten Fensters.")
    );
    assert_eq!(prefs::get(&h.ctx).source_audio_app, "", "nothing is saved");

    h.get_by_label("Ton von: Spiel").click();
    h.run_steps(4);
    h.get_by_label("Spiel (gerade still)");
    h.get_by_label("Spotify").click();
    h.run_steps(4);
    // By hand: in effect now, saved, and the menu stays open with it.
    assert_eq!(call.state().live_app, LiveApp::Chosen("spotify.exe".into()));
    assert_eq!(prefs::get(&h.ctx).source_audio_app, "spotify.exe");
    assert_eq!(note(&h, "Ton von: Spotify"), None);
    assert!(h.query_by_label("Spiel (gerade still)").is_none());
}

/// "Alle Anwendungen" is saved already, and still a choice over the window's
/// application.
#[test]
fn the_saved_choice_can_be_taken_over_the_windows() {
    let _config = TempConfig::new("live-sound-app-saved");
    let window = LiveApp::Window(device("game.exe", "Spiel"));
    let (mut h, call) = menu_of(live_with(window));
    h.get_by_label("Ton von: Spiel").click();
    h.run_steps(4);
    h.get_by_label("Alle Anwendungen außer Gelabber").click();
    h.run_steps(4);
    assert_eq!(call.state().live_app, LiveApp::Chosen(String::new()));
    h.get_by_label(ALL);
}

#[test]
fn a_source_without_an_application_keeps_the_saved_choice_and_says_so() {
    let _config = TempConfig::new("live-sound-app-unnamed");
    let (h, _call) = menu_of(live_with(LiveApp::Saved));
    assert_eq!(note(&h, ALL).as_deref(), Some(UNNAMED));
}

/// Ahead of a Live the menu offers the same, without words about a source.
#[test]
fn the_application_can_be_chosen_before_going_live() {
    let _config = TempConfig::new("live-sound-app-before");
    let (mut h, call) = menu_of(in_sofa(MicStatus::Live));
    assert_ne!(note(&h, ALL).as_deref(), Some(UNNAMED));
    h.get_by_label(ALL).click();
    h.run_steps(4);
    h.get_by_label("Spotify").click();
    h.run_steps(4);
    assert_eq!(call.state().live_app, LiveApp::Chosen("spotify.exe".into()));
    h.get_by_label("Ton von: Spotify");
    assert_eq!(call.live_starts(), 0);
}

/// The bar's notice follows what is sent, not what is saved.
#[test]
fn a_window_of_one_application_is_no_live_of_every_application() {
    let _config = TempConfig::new("live-sound-app-notice");
    let notice = "Dein Stream sendet den Ton aller Anwendungen außer Gelabber.";
    let (h, _call) = menu_of(live_with(LiveApp::Saved));
    h.get_by_label(notice);
    let window = LiveApp::Window(device("game.exe", "Spiel"));
    let (h, _call) = menu_of(live_with(window));
    assert!(h.query_by_label(notice).is_none());
}
