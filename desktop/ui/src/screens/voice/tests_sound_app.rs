//! GEL-230: whose sound the own Live sends, as the call bar says it.

use egui_kittest::kittest::Queryable;
use gelabber_call::{Device, LiveApp, LiveSound};

use super::drawn::{H, bar, harness, offline};
use crate::platform::paths::testing::TempConfig;

fn live_with(app: LiveApp) -> H {
    let (client, call) = offline();
    call.set_state(gelabber_call::CallState {
        live: true,
        live_sound: LiveSound::Sharing,
        live_app: app,
        ..super::joined()
    });
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    h
}

/// The bar's notice follows what is sent, not what is saved.
#[test]
fn a_window_of_one_application_is_no_live_of_every_application() {
    let _config = TempConfig::new("live-sound-app-notice");
    let notice = "Dein Live sendet den Ton aller anderen Programme.";
    let h = live_with(LiveApp::Saved);
    h.get_by_label(notice);
    let window = LiveApp::Window(Device {
        id: "game.exe".into(),
        label: "Spiel".into(),
    });
    assert!(live_with(window).query_by_label(notice).is_none());
}
