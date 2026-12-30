//! GEL-170: what one hears and sees of oneself before the others do. The
//! microphone test mutes the call and plays back what it recorded; the
//! camera button and Settings → Video show the own picture first.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::fakes::{FakeMicrophone, FakeSpeakers};
use gelabber_call::{
    BackgroundProblem, CallState, CameraPreview, Device, Devices, MicStatus, MicTest, MicTestPhase,
    MicTestUse, VideoKey,
};

use super::drawn::{H, bar, harness, in_sofa, offline};
use crate::app::testkit::eventually;
use crate::platform::inhibit;
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::{media, prefs};
use crate::screens::voice::{dialogs, sync, video};
use crate::toasts::Acted;

const CAMERA: &str = "Kamera";
const PICTURE: &str = "Vorschau deiner Kamera";
const CONFIRM: &str = "Kamera einschalten";
const DONT_ASK: &str = "Nicht mehr fragen";

/// Lena in Sofa, with the call bar and the voice dialogs.
fn in_call() -> (H, gelabber_call::Call) {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), |ui, app| {
        dialogs::show(ui, app);
        bar(ui, app);
    });
    h.run_steps(4);
    (h, call)
}

fn click(h: &mut H, label: &str) {
    // The dialog's own "Schließen" comes after the cross in its corner.
    h.get_all_by_role_and_label(Role::Button, label)
        .last()
        .expect(label)
        .click();
    h.run_steps(4);
}

/// The camera opened: it delivers a picture.
fn camera_opens(h: &mut H, call: &gelabber_call::Call) {
    call.set_camera_preview(CameraPreview::Live);
    call.show_frame(
        VideoKey::CAMERA_PREVIEW,
        video::tests::solid(64, 36, 120, 90, 160, 1),
    );
    h.run_steps(4);
}

#[test]
fn the_microphone_test_plays_both_recordings_on_the_chosen_device() {
    let _config = TempConfig::new("mic-test-recordings");
    let (client, call) = offline();
    let speakers = Arc::new(FakeSpeakers::default());
    call.set_voice_devices(Arc::new(FakeMicrophone::default()), speakers.clone());
    let mut h = harness(client, call.clone(), dialogs::show);
    prefs::update(&h.ctx, |p| p.audio_output_id = "headset".into());
    call.set_settings(crate::screens::voice::sync::settings(&prefs::get(&h.ctx)));
    dialogs::open_mic_test(&h.ctx, &call);
    h.run_steps(4);
    assert!(
        h.query_by_label("Aufnahme starten").is_none(),
        "nothing to record before the test runs"
    );
    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        ..MicTest::default()
    });
    h.run_steps(4);
    click(&mut h, "Aufnahme starten");
    h.get_by_label("Aufnahme läuft, höchstens 8 Sekunden");
    for _ in 0..150 {
        call.hear_mic_test(&[0.5; 480], &[0.1; 480]);
    }
    click(&mut h, "Aufnahme beenden");
    for (n, name) in ["Eingang, unbearbeitet", "Nach dem Rauschfilter"]
        .into_iter()
        .enumerate()
    {
        click(&mut h, &format!("Abspielen: {name}"));
        eventually(name, || {
            speakers.is_playing() && speakers.streams().len() == n + 1
        });
        h.run_steps(2);
        let played = speakers.streams()[n].clone();
        assert_eq!(played.device, "headset", "{name}");
        assert_eq!(
            played.frames * 1000 / u64::from(played.rate),
            1500,
            "{name}"
        );
        click(&mut h, &format!("Pausieren: {name}"));
        eventually("the pause", || !speakers.is_playing());
    }
    click(&mut h, "Aufnahmen löschen");
    assert!(h.query_by_label_contains("Eingang, unbearbeitet").is_none());
    assert_eq!(call.mic_test().phase, MicTestPhase::Active, "it goes on");
}

/// While the test runs the bar's microphone is locked and says why; the
/// closed test gives the call its microphone back.
#[test]
fn the_call_bar_shows_the_mute_of_a_running_microphone_test() {
    let (mut h, call) = in_call();
    let muted = "Solange der Test läuft, bist du im Anruf stummgeschaltet.";
    let reason = "Stumm, solange der Mikrofontest läuft";
    let mic = |h: &H| {
        let mic = h.get_by_role_and_label(Role::Button, "Stummschalten");
        mic.accesskit_node().description()
    };
    assert_ne!(mic(&h).as_deref(), Some(reason));
    // The level check in the settings mutes nobody, and does not go on as
    // the test.
    call.start_mic_test(MicTestUse::LevelCheck);
    dialogs::open_mic_test(&h.ctx, &call);
    assert_eq!(call.mic_test().phase, MicTestPhase::Idle);
    h.run_steps(4);
    h.get_by_label(muted);
    click(&mut h, "Test starten");
    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        ..MicTest::default()
    });
    h.run_steps(4);
    assert!(call.state().test_muted);
    assert_eq!(mic(&h).as_deref(), Some(reason));
    assert!(!call.state().muted, "the own choice stays");
    click(&mut h, "Schließen");
    assert!(!call.state().test_muted);
    assert_ne!(mic(&h).as_deref(), Some(reason));
}

#[test]
fn a_window_in_the_tray_ends_the_microphone_test_and_the_preview() {
    let (mut h, call) = in_call();
    dialogs::open_mic_test(&h.ctx, &call);
    h.run_steps(4);
    click(&mut h, "Test starten");
    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        ..MicTest::default()
    });
    h.run_steps(2);
    inhibit::in_tray(&h.ctx, true);
    h.run_steps(2);
    assert_eq!(call.mic_test().phase, MicTestPhase::Idle);
    assert!(!call.state().test_muted && !dialogs::open(&h.ctx));
    inhibit::in_tray(&h.ctx, false);
    h.run_steps(2);
    click(&mut h, CAMERA);
    assert_eq!(call.camera_preview(), CameraPreview::Starting);
    inhibit::in_tray(&h.ctx, true);
    h.run_steps(2);
    assert_eq!(call.camera_preview(), CameraPreview::Off);
    assert!(!dialogs::open(&h.ctx));
}

#[test]
fn the_camera_button_shows_the_own_picture_first() {
    let _config = TempConfig::new("camera-preview-first");
    let (mut h, call) = in_call();
    click(&mut h, CAMERA);
    h.get_by_label("Die Kamera startet …");
    assert_eq!(call.camera_preview(), CameraPreview::Starting);
    let confirm = h.get_by_role_and_label(Role::Button, CONFIRM);
    assert!(confirm.accesskit_node().is_disabled(), "no picture yet");
    camera_opens(&mut h, &call);
    h.get_by_role_and_label(Role::Image, PICTURE);
    assert!(call.camera_presses().is_empty(), "nobody else sees it yet");

    click(&mut h, "Abbrechen");
    assert!(h.query_by_label(PICTURE).is_none());
    assert_eq!(call.camera_preview(), CameraPreview::Off);
    assert!(call.camera_presses().is_empty());

    click(&mut h, CAMERA);
    camera_opens(&mut h, &call);
    click(&mut h, CONFIRM);
    assert_eq!(call.camera_presses(), [true]);
    assert!(!dialogs::open(&h.ctx));
    assert!(prefs::get(&h.ctx).camera_preview, "asked again next time");

    // Off never asks.
    call.set_state(CallState {
        camera: true,
        ..in_sofa(MicStatus::Live)
    });
    h.run_steps(2);
    click(&mut h, CAMERA);
    assert_eq!(call.camera_presses(), [true, false]);
    assert!(!dialogs::open(&h.ctx));
}

/// In the smallest window the picture gives way: every control of the
/// question stays in view.
#[test]
fn the_cameras_question_fits_the_smallest_window() {
    let _config = TempConfig::new("camera-preview-small");
    let (mut h, call) = in_call();
    h.set_size(egui::vec2(480.0, 360.0));
    h.run_steps(4);
    // The camera's button is under "…" there.
    super::super::camera_preview::press(&h.ctx, &call);
    h.run_steps(20);
    camera_opens(&mut h, &call);
    let window = h.ctx.content_rect();
    let mut above = h.get_by_role_and_label(Role::Image, PICTURE).rect();
    assert!(above.height() > 80.0, "still a picture: {above:?}");
    assert!(window.contains_rect(above));
    for label in [DONT_ASK, CONFIRM] {
        let rect = h.get_all_by_label(label).last().expect(label).rect();
        assert!(window.contains_rect(rect), "{label}: {rect:?}");
        assert!(rect.top() >= above.bottom(), "{label} covers nothing");
        above = rect;
    }
}

/// "Nicht mehr fragen" counts once the camera is turned on, not where the
/// question is left.
#[test]
fn the_camera_button_stops_asking_where_wanted() {
    let _config = TempConfig::new("camera-preview-dont-ask");
    let (mut h, call) = in_call();
    for (answer, asks) in [("Abbrechen", true), (CONFIRM, false)] {
        click(&mut h, CAMERA);
        camera_opens(&mut h, &call);
        h.get_by_label(DONT_ASK).click();
        h.run_steps(4);
        click(&mut h, answer);
        assert_eq!(prefs::get(&h.ctx).camera_preview, asks, "{answer}");
    }
    click(&mut h, CAMERA);
    assert_eq!(call.camera_presses(), [true, true], "on at once");
    assert!(!dialogs::open(&h.ctx));
}

#[test]
fn a_camera_that_does_not_open_says_why_and_is_tried_again() {
    let _config = TempConfig::new("camera-preview-failed");
    let (mut h, call) = in_call();
    click(&mut h, CAMERA);
    let why = "Die Kamera wird von einer anderen Anwendung benutzt.";
    call.set_camera_preview(CameraPreview::Failed(why.into()));
    h.run_steps(4);
    h.get_by_role_and_label(Role::Alert, why);
    assert!(h.query_by_label(CONFIRM).is_none_or(|n| {
        // The dialog's title, no button.
        n.accesskit_node().role() != Role::Button
    }));
    click(&mut h, "Erneut versuchen");
    assert_eq!(call.camera_preview(), CameraPreview::Starting);
    assert!(call.camera_presses().is_empty());
    // The call ended meanwhile: nothing left to turn on.
    call.set_state(CallState::default());
    h.run_steps(4);
    assert_eq!(call.camera_preview(), CameraPreview::Off);
    assert!(!dialogs::open(&h.ctx));
}

/// Ton & Video holds the camera while "Kamera testen" shows it, in a call or
/// not (GEL-911: not from the start), and shows the call's own picture where
/// the camera is on air.
#[test]
fn the_settings_preview_the_camera_while_they_are_open() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("camera-preview-settings");
    let (client, call) = offline();
    let shown = Arc::new(AtomicBool::new(true));
    let on = shown.clone();
    let mut form = media::State::default();
    let mut h = harness(client, call.clone(), move |ui, app| {
        if on.load(Ordering::Relaxed) {
            media::area(ui, app, &mut form);
        }
        dialogs::show(ui, app);
    });
    h.run_steps(4);
    assert_eq!(call.camera_preview(), CameraPreview::Off, "no camera");
    let state = |camera| CallState {
        camera,
        devices: Devices {
            cameras: vec![Device {
                id: "webcam".into(),
                label: "Webcam".into(),
            }],
            ..Devices::default()
        },
        ..CallState::default()
    };
    call.set_state(state(false));
    h.run_steps(4);
    assert_eq!(call.camera_preview(), CameraPreview::Off, "not asked for");
    click(&mut h, "Kamera testen");
    assert_eq!(call.camera_preview(), CameraPreview::Starting);
    camera_opens(&mut h, &call);
    h.get_by_role_and_label(Role::Image, PICTURE);
    h.get_by_label("Nur du siehst dieses Bild.");

    shown.store(false, Ordering::Relaxed);
    h.run_steps(4);
    assert_eq!(call.camera_preview(), CameraPreview::Off, "let go");
    shown.store(true, Ordering::Relaxed);
    call.set_state(state(true));
    h.run_steps(4);
    assert_eq!(call.camera_preview(), CameraPreview::Off, "the call has it");
}

/// GEL-184: an effect that cannot run here took the camera off air. The
/// notice says why and turns the camera on again without it, and the
/// settings say so while the effect is chosen.
#[test]
fn a_background_too_slow_for_the_device_says_so_and_offers_the_camera_without_it() {
    const SLOW: &str = "Dein Gerät ist zu langsam für den Hintergrund.";
    let _config = TempConfig::new("camera-background-slow");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut form = media::State::default();
    let toasts = std::cell::RefCell::new(crate::toasts::Toasts::default());
    let mut h = harness(client, call.clone(), move |ui, app| {
        sync::sync(ui.ctx(), app.call, &mut toasts.borrow_mut(), true);
        media::area(ui, app, &mut form);
        if toasts.borrow_mut().show(ui, true) == Some(Acted::CameraWithoutBackground) {
            sync::camera_without_background(ui.ctx(), app.call);
        }
    });
    prefs::update(&h.ctx, |p| p.camera_background = "blur".into());
    h.run_steps(4);
    assert_eq!(call.settings().camera_background, "blur");
    assert!(h.query_by_label(SLOW).is_none());

    call.end_background(BackgroundProblem::Slow, true);
    h.run_steps(4);
    h.get_by_label(SLOW);
    h.get_by_label(&format!("Deine Kamera ist aus. {SLOW}"));
    h.get_by_role_and_label(Role::Button, "Ohne Effekt einschalten")
        .click();
    h.run_steps(4);
    assert_eq!(prefs::get(&h.ctx).camera_background, "off");
    assert_eq!(call.settings().camera_background, "off");
    assert_eq!(call.camera_presses(), [true]);
    assert!(h.query_by_label(SLOW).is_none());
}

/// The question before the camera goes on air: a background that does not
/// work can be turned off there.
#[test]
fn a_failed_background_is_turned_off_in_the_question() {
    let _config = TempConfig::new("camera-background-question");
    let (mut h, call) = in_call();
    click(&mut h, CAMERA);
    let why = "Die Kamera ist nicht verfügbar.";
    call.set_camera_preview(CameraPreview::Failed(why.into()));
    h.run_steps(4);
    let off = "Hintergrund ausschalten";
    assert!(h.query_by_label(off).is_none(), "another reason");

    prefs::update(&h.ctx, |p| p.camera_background = "sea".into());
    call.set_settings(sync::settings(&prefs::get(&h.ctx)));
    call.end_background(BackgroundProblem::Failed, false);
    h.run_steps(4);
    click(&mut h, off);
    assert_eq!(prefs::get(&h.ctx).camera_background, "off");
    assert!(call.camera_presses().is_empty(), "nothing on air yet");
}
