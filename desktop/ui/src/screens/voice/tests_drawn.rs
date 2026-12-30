//! The call bar, the stage's tiles and the overview drawn in egui_kittest
//! against hand-made call states (gelabber_call's `testing` setter) and an
//! unreachable server.

use egui::{Rect, Ui, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, HarnessBuilder};
use gelabber_call::{Call, CallState, CallStatus, LiveSound, MicStatus, Participant, VideoKey};
use gelabber_client::Client;

use super::{JONAS, LENA, SERVER, SOFA};
use crate::app::{AppCtx, Nav, Session};
use crate::images::Images;
use crate::screens::settings::prefs;
use crate::screens::voice::session::{Person, Picture};
use crate::screens::voice::stage::{Kind, PicId};
use crate::screens::voice::{call_bar, quick, tile, window};
use crate::toasts::Toasts;

pub(super) fn offline() -> (Client, Call) {
    let client = Client::new("http://127.0.0.1:9").expect("client");
    let call = Call::new(client.clone());
    (client, call)
}

/// Draws a closure as the app would: its fonts and theme are in before
/// the first frame (as `GelabberApp::new` installs them).
pub struct Probe(Box<dyn FnMut(&mut Ui)>);

impl eframe::App for Probe {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        (self.0)(ui);
    }
}

pub(super) type H = Harness<'static, Probe>;

/// `draw` with an `AppCtx` each frame.
pub(super) fn harness(
    client: Client,
    call: Call,
    draw: impl FnMut(&mut Ui, &mut AppCtx) + 'static,
) -> H {
    harness_at(1.0, client, call, draw)
}

/// The same at `ppp` device pixels per point (desktop scale × text size).
fn harness_at(
    ppp: f32,
    client: Client,
    call: Call,
    draw: impl FnMut(&mut Ui, &mut AppCtx) + 'static,
) -> H {
    harness_from(
        Harness::builder().with_pixels_per_point(ppp),
        client,
        call,
        draw,
    )
}

/// The same from `builder`'s settings.
pub(super) fn harness_from(
    builder: HarnessBuilder<Probe>,
    client: Client,
    call: Call,
    mut draw: impl FnMut(&mut Ui, &mut AppCtx) + 'static,
) -> H {
    let images = Images::new(client.clone());
    builder
        .with_size(vec2(1280.0, 800.0))
        .renderer(crate::app::testkit::gpu_renderer())
        .build_eframe(move |cc| {
            crate::fonts::install(&cc.egui_ctx);
            crate::theme::set(&cc.egui_ctx, crate::theme::Theme::dark());
            Probe(Box::new(move |ui| {
                let mut nav = Nav::new("/");
                let mut session = Session::new();
                let mut toasts = Toasts::default();
                let mut app = AppCtx {
                    client: &client,
                    call: &call,
                    images: &images,
                    nav: &mut nav,
                    session: &mut session,
                    account_mail: None,
                    toasts: &mut toasts,
                    public_pages: None,
                };
                draw(ui, &mut app);
            }))
        })
}

pub(super) fn bar(ui: &mut Ui, app: &mut AppCtx) {
    call_bar::show(
        ui,
        app,
        Rect::from_min_size(pos2(288.0, 744.0), vec2(992.0, 56.0)),
    );
}

pub(super) fn in_sofa(mic: MicStatus) -> CallState {
    CallState {
        status: CallStatus::Connected,
        server: Some(SERVER),
        channel: Some(SOFA),
        mic,
        participants: vec![Participant {
            user: LENA,
            me: true,
            ..Participant::default()
        }],
        ..CallState::default()
    }
}

#[test]
fn without_a_microphone_the_bar_says_why_and_retries() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Unavailable));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(6);
    assert!(
        h.query_by_label("Stummschalten").is_none(),
        "no mute for no microphone"
    );
    h.get_by_label("Kein Mikrofon").click();
    h.run_steps(6);
    h.get_by_label("Mikrofon nicht gefunden oder belegt.");
    h.get_by_label("Mikrofon wählen");
    h.get_by_label("Erneut versuchen").click();
    h.run_steps(6);
    assert_eq!(call.microphone_retries(), 1);
    // A refused microphone points to the system's settings.
    call.set_state(in_sofa(MicStatus::Denied));
    h.get_by_label("Kein Mikrofon").click();
    h.run_steps(6);
    h.get_by_label("Kein Zugriff auf das Mikrofon. Erlaube ihn in den Systemeinstellungen.");
    // With one, the toggle is back.
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(6);
    h.get_by_label("Stummschalten");
    assert!(h.query_by_label("Kein Mikrofon").is_none());
}

/// GEL-252: the mark beside "Verbinden…" pulses, and stands still under
/// reduced motion.
#[test]
fn the_connecting_mark_stands_still_under_reduced_motion() {
    let _config = crate::platform::paths::testing::TempConfig::new("connecting-still");
    let (client, call) = offline();
    call.set_state(CallState {
        status: CallStatus::Connecting,
        ..in_sofa(MicStatus::Live)
    });
    let mut h = harness(client, call, bar);
    for (motion, moves) in [(prefs::Motion::Full, true), (prefs::Motion::Reduce, false)] {
        prefs::update(&h.ctx, |p| p.motion = motion);
        h.run_steps(6);
        assert_eq!(h.ctx.has_requested_repaint(), moves, "{motion:?}");
    }
}

/// Push-to-talk on `KeyA`, the call following the device settings.
fn push_to_talk_on(ctx: &egui::Context, call: &Call) {
    prefs::update(ctx, |p| {
        p.voice_input = "ptt".into();
        p.set_ptt_key("KeyA", "");
    });
    call.set_settings(crate::screens::voice::sync::settings(&prefs::get(ctx)));
}

/// Holding the key in the window opens the microphone; reading the
/// keyboard focus inside the input lock once hung the UI thread.
#[test]
fn holding_the_push_to_talk_key_opens_the_microphone() {
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-held");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_on(&h.ctx, &call);
    h.run_steps(2);
    assert!(!call.push_to_talk_held());
    h.key_down(egui::Key::A);
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "held in the window");
    h.key_up(egui::Key::A);
    h.run_steps(2);
    assert!(!call.push_to_talk_held());
}

fn key_event(logical: egui::Key, physical: Option<egui::Key>, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key: logical,
        physical_key: physical,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// `code` and its label as the settings store them, the call following.
pub(super) fn push_to_talk_key(ctx: &egui::Context, call: &Call, code: &str, label: &str) {
    prefs::update(ctx, |p| {
        p.voice_input = "ptt".into();
        p.set_ptt_key(code, label);
    });
    call.set_settings(crate::screens::voice::sync::settings(&prefs::get(ctx)));
}

/// QWERTZ: Z recorded at the place KeyY holds the window's microphone on
/// the key labelled Z, not on the one labelled Y.
#[test]
fn the_window_holds_push_to_talk_on_the_key_that_was_recorded() {
    use egui::Key;
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-qwertz");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_key(&h.ctx, &call, "KeyY", "Z");
    h.run_steps(2);
    // The key labelled Y (logical Y at the place KeyZ).
    h.event(key_event(Key::Y, Some(Key::Z), true));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "not the key labelled Y");
    h.event(key_event(Key::Y, Some(Key::Z), false));
    h.event(key_event(Key::Z, Some(Key::Y), true));
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "the key labelled Z");
    h.event(key_event(Key::Z, Some(Key::Y), false));
    h.run_steps(2);
    assert!(!call.push_to_talk_held());

    // Ü has no egui key: its place holds, until the window loses the focus.
    push_to_talk_key(&h.ctx, &call, "BracketLeft", "Ü");
    h.run_steps(2);
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), true));
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "held at its place");
    h.event(egui::Event::WindowFocused(false));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "the focus went with the key");
}

/// GEL-256: push-to-talk on Strg+A holds only with Strg, and lets go as A
/// comes up, while Strg is still held.
#[test]
fn a_push_to_talk_combination_lets_go_with_its_main_key() {
    use crate::shortcuts::{Binding, CallAction, Shortcut};
    use egui::{Key, Modifiers};
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-combination");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    prefs::update(&h.ctx, |p| {
        p.voice_input = "ptt".into();
        p.shortcuts.assign(
            CallAction::PushToTalk,
            Shortcut::new(Binding::parse("Control+KeyA").unwrap(), "A"),
        );
    });
    call.set_settings(crate::screens::voice::sync::settings(&prefs::get(&h.ctx)));
    h.run_steps(2);
    let a = |pressed, modifiers| egui::Event::Key {
        key: Key::A,
        physical_key: Some(Key::A),
        pressed,
        repeat: false,
        modifiers,
    };
    h.event(a(true, Modifiers::NONE));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "A alone is not the key");
    h.event(a(false, Modifiers::NONE));
    h.run_steps(2);
    h.event(a(true, Modifiers::CTRL));
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "Strg+A holds");
    h.event(a(false, Modifiers::CTRL));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "A up, Strg still down: let go");
}

/// GEL-256: a key the user assigned works in the window, a cleared
/// default does nothing, and a key the global binding has is left to it,
/// so one press does not count twice.
#[test]
fn assigned_keys_work_in_the_window_unless_bound_globally() {
    use crate::platform::{GlobalShortcuts, GlobalStatus, show_global_shortcuts};
    use crate::shortcuts::{Binding, CallAction, Shortcut, default_shortcut};
    use egui::Key;
    let _config = crate::platform::paths::testing::TempConfig::new("window-call-keys");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    prefs::update(&h.ctx, |p| {
        p.shortcuts
            .assign(CallAction::Leave, Shortcut::new(Binding::key("F13"), "F13"));
        p.shortcuts.clear(CallAction::Mute);
    });
    h.run_steps(2);
    let press = |h: &mut H, key: Key, modifiers: egui::Modifiers| {
        for pressed in [true, false] {
            h.event(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            });
            h.run_steps(2);
        }
    };
    press(&mut h, Key::F13, egui::Modifiers::NONE);
    assert_eq!(call.leaves(), 1);
    // Mute's default, cleared.
    let mute = default_shortcut(CallAction::Mute).unwrap();
    let ctrl_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    assert!(mute.binding.mods == crate::shortcuts::Mods::of(ctrl_shift, false));
    press(&mut h, Key::M, ctrl_shift);
    assert!(call.mute_presses().is_empty());
    // Deafen's default works in the window.
    press(&mut h, Key::D, ctrl_shift);
    assert_eq!(call.deafen_presses(), [true]);
    show_global_shortcuts(
        &h.ctx,
        Some(GlobalShortcuts {
            actions: vec![CallAction::Leave],
            status: Some(GlobalStatus::Bound {
                triggers: vec![(CallAction::Leave, "F13".into())],
            }),
        }),
    );
    press(&mut h, Key::F13, egui::Modifiers::NONE);
    assert_eq!(
        call.leaves(),
        1,
        "the global binding's press, not the window's"
    );
    // A portal shortcut the desktop gave no key (Hyprland without a bind
    // line) stays the window's: the assigned key works at least there.
    show_global_shortcuts(
        &h.ctx,
        Some(GlobalShortcuts {
            actions: vec![CallAction::Leave],
            status: Some(GlobalStatus::Bound {
                triggers: Vec::new(),
            }),
        }),
    );
    press(&mut h, Key::F13, egui::Modifiers::NONE);
    assert_eq!(
        call.leaves(),
        if cfg!(windows) { 1 } else { 2 },
        "the window's own press where the binding does not see the key"
    );
}

/// A place key released while the microphone failed does not keep it open
/// once it works again.
#[test]
fn a_key_released_while_the_microphone_failed_is_not_held() {
    use egui::Key;
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-mic-lost");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_key(&h.ctx, &call, "BracketLeft", "Ü");
    h.run_steps(2);
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), true));
    h.run_steps(2);
    assert!(call.push_to_talk_held());
    call.set_state(in_sofa(MicStatus::Unavailable));
    h.run_steps(2);
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), false));
    h.run_steps(2);
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "released, not open");
}

/// A key held as the call ended: the next call's first press holds.
#[test]
fn the_next_call_starts_without_the_last_ones_key() {
    use egui::Key;
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-next-call");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_key(&h.ctx, &call, "BracketLeft", "Ü");
    h.run_steps(2);
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), true));
    h.run_steps(2);
    call.set_state(gelabber_call::CallState::default());
    h.run_steps(2);
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), false));
    h.run_steps(2);
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(2);
    assert!(!call.push_to_talk_held());
    h.event(key_event(Key::OpenBracket, Some(Key::OpenBracket), true));
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "the first press holds");
}

/// Shift let go of "1" comes as "!": the release still counts by its place.
#[test]
fn a_digit_released_with_shift_held_lets_go() {
    use egui::Key;
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-shift");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_key(&h.ctx, &call, "Digit1", "1");
    h.run_steps(2);
    h.event(key_event(Key::Num1, Some(Key::Num1), true));
    h.run_steps(2);
    assert!(call.push_to_talk_held());
    h.event(key_event(Key::ShiftLeft, Some(Key::ShiftLeft), true));
    h.event(key_event(Key::Exclamationmark, Some(Key::Num1), false));
    h.run_steps(2);
    assert!(!call.push_to_talk_held(), "let go by its place");
}

/// A key recorded before places (an egui name) holds as it did.
#[test]
fn an_old_push_to_talk_key_holds_as_before() {
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-old");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_key(&h.ctx, &call, "Backtick", "Backtick");
    h.run_steps(2);
    h.key_down(egui::Key::Backtick);
    h.run_steps(2);
    assert!(call.push_to_talk_held());
    h.key_up(egui::Key::Backtick);
    h.run_steps(2);
    assert!(!call.push_to_talk_held());
}

/// The window's keys and the global hook each hold the key for themselves:
/// the window losing it (focus gone) leaves the hook's microphone open.
#[test]
fn the_window_and_the_global_hook_hold_push_to_talk_apart() {
    use crate::screens::voice::call_bar::{PttSource, push_to_talk_from};
    let _config = crate::platform::paths::testing::TempConfig::new("ptt-sources");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    push_to_talk_on(&h.ctx, &call);
    h.run_steps(2);
    h.key_down(egui::Key::A);
    h.run_steps(2);
    push_to_talk_from(&h.ctx, &call, PttSource::Hook, true);
    h.key_up(egui::Key::A);
    h.run_steps(2);
    assert!(call.push_to_talk_held(), "the hook still holds it");
    assert!(call.state().push_to_talk_open);
    push_to_talk_from(&h.ctx, &call, PttSource::Hook, false);
    h.run_steps(2);
    assert!(!call.push_to_talk_held());
}

#[test]
fn a_lost_call_offers_to_rejoin_and_goes_away() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    call.simulate_media_loss();
    assert_eq!(
        call.state().lost_call,
        Some(gelabber_call::LostCall {
            server: SERVER,
            channel: SOFA,
            cause: gelabber_call::logic::LostCause::ConnectionLost,
        })
    );
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(6);
    h.get_by_label("Verbindung verloren");
    // Nothing the diagnostics could tell more about.
    assert!(h.query_by_label("Alle Details").is_none());
    h.get_by_label("Erneut versuchen").click();
    h.run_steps(6);
    assert_eq!(call.join_attempts(), 1);
    h.get_by_label("Schließen").click();
    h.run_steps(6);
    assert!(call.state().lost_call.is_none());
    assert!(h.query_by_label("Verbindung verloren").is_none());
}

/// GEL-237: a call lost to the voice server or the network path leads to
/// the diagnostics; one the servers disagreed about does not.
#[test]
fn a_call_lost_to_the_server_or_the_path_offers_the_diagnostics() {
    use crate::screens::settings::{MediaTarget, pending_media};
    use gelabber_call::logic::LostCause;
    for (cause, offered) in [
        (LostCause::ServerDown, true),
        (LostCause::NetworkBlocked, true),
        (LostCause::SeatConflict, false),
    ] {
        let (client, call) = offline();
        call.set_state(CallState {
            status: CallStatus::Failed(cause.message().into()),
            lost_call: Some(gelabber_call::LostCall {
                server: SERVER,
                channel: SOFA,
                cause,
            }),
            ..CallState::default()
        });
        let mut h = harness(client, call.clone(), bar);
        h.run_steps(6);
        h.get_by_label("Erneut versuchen");
        let details = h.query_by_label("Alle Details");
        assert_eq!(details.is_some(), offered, "{cause:?}");
        if let Some(details) = details {
            details.click();
            h.run_steps(2);
            assert_eq!(pending_media(&h.ctx), Some(MediaTarget::Diagnostics));
        }
    }
}

fn person(id: uuid::Uuid, name: &str, me: bool) -> Person {
    Person {
        id,
        name: name.into(),
        account: name.into(),
        name_style: Default::default(),
        avatar: None,
        frame: None,
        me,
        member: true,
        in_conversation: false,
        muted: false,
        deafened: false,
        moderator_muted: false,
        moderator_deafened: false,
        moderate: false,
        speaking: false,
        live: me,
        camera: !me,
        camera_hidden: false,
        seat: None,
    }
}

pub(super) fn picture(user: uuid::Uuid, kind: Kind, label: &str, own: bool) -> Picture {
    Picture {
        id: PicId { user, kind },
        key: Some(match kind {
            Kind::Live => VideoKey::live(user),
            Kind::Camera => VideoKey::camera(user),
        }),
        label: label.into(),
        mirror: false,
        speaking: false,
        watching: false,
        view_mode: None,
        own,
    }
}

fn lena() -> Person {
    person(LENA, "Lena", true)
}

fn own_live() -> Picture {
    picture(LENA, Kind::Live, "Lena (du) — Live", true)
}

fn stage_rect() -> Rect {
    Rect::from_min_size(pos2(312.0, 116.0), vec2(944.0, 556.0))
}

#[test]
fn the_own_live_says_what_becomes_of_its_sound() {
    let notes = [
        "Ton wird mitgesendet",
        "Kein Ton von „Spotify“",
        "Live-Ton nicht aufgenommen · Video läuft weiter",
        "Live-Ton beendet · Video läuft weiter",
    ];
    for (sound, words) in [
        (LiveSound::Sharing, Some(notes[0])),
        (LiveSound::Silent("Spotify".into()), Some(notes[1])),
        (
            LiveSound::Unavailable(Some("kein PipeWire".into())),
            Some(notes[2]),
        ),
        (LiveSound::Ended, Some(notes[3])),
        (LiveSound::Off, None),
    ] {
        let (client, call) = offline();
        call.set_state(CallState {
            live: true,
            live_sound: sound.clone(),
            ..in_sofa(MicStatus::Live)
        });
        let mut h = harness(client, call, |ui, app| {
            super::show_picture(
                ui,
                app,
                stage_rect(),
                &own_live(),
                Some(&lena()),
                tile::Place::Stage,
                None,
            );
        });
        h.run_steps(6);
        for note in notes {
            assert_eq!(
                h.query_by_label(note).is_some(),
                words == Some(note),
                "{sound:?}: {note}"
            );
        }
    }
    // The bar's notices for the same statuses.
    let live = |sound| CallState {
        live: true,
        live_sound: sound,
        ..CallState::default()
    };
    assert_eq!(
        call_bar::dock_notice(&live(LiveSound::Ended), "").as_deref(),
        Some("Der Live-Ton wurde beendet. Das Video läuft weiter.")
    );
    // Switched on during a Live, the sound joins it: nothing waits for
    // the next one, as the desktop text "Gilt auch während du live bist" says.
    assert_eq!(call_bar::dock_notice(&live(LiveSound::Off), ""), None);
    assert_eq!(
        call_bar::dock_notice(&live(LiveSound::Sharing), "").as_deref(),
        Some("Dein Stream sendet den Ton aller Anwendungen außer Gelabber.")
    );
    assert_eq!(
        call_bar::dock_notice(&live(LiveSound::Sharing), "Spotify"),
        None
    );
}

fn jonas_camera() -> (Person, Picture) {
    (
        person(JONAS, "Jonas", false),
        picture(JONAS, Kind::Camera, "Jonas", false),
    )
}

/// Jonas' camera on the stage, with the voice dialogs and windows drawn
/// as the shell does; `embed` stands for a backend without windows.
fn camera_stage(embed: bool) -> H {
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.participants.push(Participant {
        user: JONAS,
        camera: Some(VideoKey::camera(JONAS)),
        ..Participant::default()
    });
    call.set_state(state);
    let (jonas, camera) = jonas_camera();
    harness(client, call, move |ui, app| {
        ui.ctx().set_embed_viewports(embed);
        super::show_picture(
            ui,
            app,
            stage_rect(),
            &camera,
            Some(&jonas),
            tile::Place::Stage,
            None,
        );
        let room = crate::screens::voice::session::Room {
            occupants: vec![jonas.clone()],
            cameras: vec![camera.clone()],
            ..Default::default()
        };
        tile::participant_menu(ui, app, &room);
        crate::screens::voice::dialogs::show(ui, app);
    })
}

#[test]
fn a_video_opens_in_a_window_of_its_own() {
    let key = VideoKey::camera(JONAS);
    let mut h = camera_stage(false);
    h.run_steps(6);
    h.get_by_label("Optionen für Jonas").click();
    h.run_steps(6);
    h.get_by_label("Eigenes Fenster").click();
    h.run_steps(6);
    assert!(window::is_open(&h.ctx, key));
    let viewport = h
        .output()
        .viewport_output
        .get(&window::viewport_id(key))
        .expect("a viewport for the window");
    assert_eq!(viewport.builder.title.as_deref(), Some("Jonas – Gelabber"));
    // The tile makes way for it, with the way back.
    h.get_by_label("Läuft im eigenen Fenster.");
    h.get_by_label("Fenster schließen").click();
    h.run_steps(6);
    assert!(!window::is_open(&h.ctx, key));

    // A backend without windows: the tile says the window did not open.
    let mut h = camera_stage(true);
    h.run_steps(6);
    h.get_by_label("Optionen für Jonas").click();
    h.run_steps(6);
    h.get_by_label("Eigenes Fenster").click();
    h.run_steps(6);
    assert!(!window::is_open(&h.ctx, key));
    h.get_by_label(gelabber_i18n::voice::window_failed());
}

#[test]
fn a_server_that_did_not_load_offers_a_retry() {
    let (client, call) = offline();
    client.open_server(SERVER);
    let failed = |client: &Client| {
        client.with_state(|s| {
            matches!(
                s.op(&format!("server:{SERVER}")),
                Some(gelabber_client::OpState::Failed(_))
            )
        })
    };
    crate::app::testkit::eventually("the load to fail", || failed(&client));
    let mut h = harness(client, call, |ui, app| {
        let rect = Rect::from_min_size(pos2(288.0, 0.0), vec2(744.0, 744.0));
        crate::screens::shell::overview::show(ui, app, rect, SERVER);
    });
    h.run_steps(6);
    h.get_by_label("Der Server konnte nicht geladen werden.");
    h.get_by_label("Erneut versuchen").click();
    h.step();
    // The retry runs with the error in place, then fails again.
    h.get_by_label("Der Server konnte nicht geladen werden.");
}

#[test]
fn the_call_bar_speaks_english() {
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Unavailable));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(6);
    h.get_by_label("Leave");
    h.get_by_label("Go Live");
    assert!(h.query_by_label("Call settings").is_none());
    assert!(h.query_by_label("Verlassen").is_none());
    h.get_by_label("No microphone").click();
    h.run_steps(6);
    h.get_by_label("Microphone not found or in use.");
    h.get_by_label("Choose microphone");
    h.get_by_label("Try again");
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(6);
    h.get_by_label("Mute");
}

#[test]
fn the_microphone_test_speaks_as_the_desktop_app() {
    use crate::screens::voice::dialogs;
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), dialogs::show);
    dialogs::open_mic_test(&h.ctx, &call);
    h.run_steps(6);
    assert_eq!(h.query_all_by_label("WebRTC-Filter").count(), 1);
    assert!(h.query_by_label("Browserfilter").is_none());
}

/// GEL-515: a microphone that delivers nothing is said under the input
/// level it explains, with the warning mark, while the line under the
/// filters keeps saying which filter runs.
#[test]
fn the_microphone_test_says_silence_under_the_input_level() {
    use crate::screens::voice::dialogs;
    use gelabber_call::{MicTest, MicTestPhase};
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), dialogs::show);
    dialogs::open_mic_test(&h.ctx, &call);
    h.run_steps(4);
    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        silent: true,
        ..MicTest::default()
    });
    h.run_steps(4);
    let silent = "Dein Mikrofon sendet keinen Ton. Prüfe das Gerät oder wähle ein anderes.";
    // Both say what they say as it comes; the one under the filters still
    // names the filter that runs.
    assert_eq!(
        h.get_by_label(silent).accesskit_node().role(),
        egui::accesskit::Role::Status
    );
    assert_eq!(
        h.get_by_label("Desktop-App: RNNoise im nativen Kern")
            .accesskit_node()
            .role(),
        egui::accesskit::Role::Status
    );
    let line = h.get_by_label(silent).rect();
    let input = h.get_by_label("Eingangspegel").rect();
    let processed = h.get_by_label("Nach dem Rauschfilter").rect();
    assert!(
        line.top() > input.bottom() && line.bottom() < processed.top(),
        "under the input level: {line:?} between {input:?} and {processed:?}"
    );
    assert_eq!(h.query_all_by_label(silent).count(), 1, "said once");
}

/// GEL-233: Strong that fell back in the microphone test says so in plain
/// words with "Erneut versuchen", which starts the test again; nothing of
/// it while the chosen filter runs.
#[test]
fn the_microphone_test_offers_another_try_when_the_filter_falls_back() {
    use crate::screens::voice::dialogs;
    use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
    use gelabber_call::{MicTest, MicTestPhase, NoiseFilterLevels};
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), dialogs::show);
    prefs::update(&h.ctx, |p| p.processing_mode = "strong".into());
    dialogs::open_mic_test(&h.ctx, &call);
    h.run_steps(4);
    let levels = |used, strong| {
        Some(NoiseFilterLevels {
            used,
            strong,
            ms_per_block: 6.0,
            max_ms: 7.0,
        })
    };
    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        noise_filter: levels(NoiseFilterUsed::Strong, StrongFilterState::Active),
        ..MicTest::default()
    });
    h.run_steps(4);
    assert!(h.query_by_label("Erneut versuchen").is_none());

    call.set_mic_test(MicTest {
        phase: MicTestPhase::Active,
        noise_filter: levels(NoiseFilterUsed::Standard, StrongFilterState::Failed),
        ..MicTest::default()
    });
    h.run_steps(4);
    assert_eq!(
        h.get_by_label(
            "Statt „Stark“ läuft „Standard“. Der Filter ist ausgefallen. Versuche es erneut."
        )
        .accesskit_node()
        .role(),
        egui::accesskit::Role::Status
    );
    h.get_by_label("Erneut versuchen").click();
    h.run_steps(4);
    // The test started again (without the core here, it says it failed).
    assert!(!matches!(call.mic_test().phase, MicTestPhase::Active));
    assert!(h.query_by_label("Erneut versuchen").is_none());
}

/// GEL-515 (F21): "Mikrofon wählen" under "Kein Mikrofon" opens the
/// microphone's settings at its arrow, as the silent microphone's notice
/// does, not the settings page.
#[test]
fn choosing_a_microphone_without_one_opens_its_settings() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Unavailable));
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    assert!(h.query_by_label("Mikrofonverstärkung").is_none());
    h.get_by_label("Kein Mikrofon").click();
    h.run_steps(4);
    h.get_by_label("Mikrofon wählen").click();
    h.run_steps(6);
    let gain = h.get_by_label("Mikrofonverstärkung").rect();
    let arrow = h.get_by_label("Eingabeeinstellungen").rect();
    assert!(gain.bottom() < arrow.top(), "{gain:?} {arrow:?}");
    assert!(
        h.query_by_label("Mikrofon nicht gefunden oder belegt.")
            .is_none()
    );
}

/// GEL-837: a screen reader hears what the sliders of a call's quick
/// settings are and what they are set to.
#[test]
fn the_quick_settings_name_their_sliders() {
    use egui::accesskit::Role;
    use gelabber_i18n::voice_settings as texts;
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, bar);
    prefs::update(&h.ctx, |p| {
        p.input_gain = 1.5;
        p.output_volume = 2.5;
        p.source_audio_volume = 1.0;
    });
    h.run_steps(4);
    let value = |h: &H, name: &str| {
        h.get_by_role_and_label(Role::Slider, name)
            .accesskit_node()
            .value()
    };
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(6);
    assert_eq!(value(&h, texts::input_gain()), Some(texts::percent("150")));
    h.key_press(egui::Key::Escape);
    h.run_steps(6);
    h.get_by_label("Ausgabeeinstellungen").click();
    h.run_steps(6);
    assert_eq!(
        value(&h, texts::output_calls()),
        Some(texts::percent("250"))
    );
    assert_eq!(
        value(&h, texts::output_live_sound()),
        Some(texts::percent("100"))
    );
}

/// GEL-515 (F23): the system default names its device first.
#[test]
fn the_system_default_names_its_device_first() {
    use gelabber_call::Device;
    let device = |id: &str, label: &str| Device {
        id: id.into(),
        label: label.into(),
    };
    let named = quick::device_options(&[device("", "default: Headset"), device("hs", "Headset")]);
    assert_eq!(named[0], (String::new(), "Headset (Systemstandard)".into()));
    let unnamed = quick::device_options(&[device("hs", "Headset")]);
    assert_eq!(unnamed[0].1, "Systemstandard");
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    assert_eq!(
        quick::device_options(&[device("", "default: Headset")])[0].1,
        "Headset (system default)"
    );
}

/// GEL-515 (F24): one microphone listed says that nothing else was found;
/// two, or none listed yet, say nothing.
#[test]
fn one_microphone_says_no_other_was_found() {
    use gelabber_call::Device;
    let device = |id: &str, label: &str| Device {
        id: id.into(),
        label: label.into(),
    };
    let note = "Kein weiteres Mikrofon gefunden.";
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.devices.inputs = vec![device("", "default: Headset"), device("hs", "Headset")];
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    let select = h.get_by_label("Mikrofon").rect();
    let said = h.get_by_label(note).rect();
    assert!(
        said.top() > select.top(),
        "under the select: {said:?} {select:?}"
    );

    state.devices.inputs.push(device("cam", "Webcam"));
    call.set_state(state.clone());
    h.run_steps(4);
    assert!(h.query_by_label(note).is_none(), "two to choose from");

    state.devices.inputs.clear();
    call.set_state(state);
    h.run_steps(4);
    assert!(h.query_by_label(note).is_none(), "not listed yet");
}

/// GEL-515 (F18, F19): the arrow whose settings are open keeps the
/// hover's fill; the carets are the bar's full muted colour.
#[test]
fn the_open_arrow_shows_its_settings_are_open() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    let theme = crate::theme::Theme::of(&h.ctx);
    let mic = h.get_by_label("Eingabeeinstellungen").rect();
    let headset = h.get_by_label("Ausgabeeinstellungen").rect();
    // Beside the caret, inside the arrow's rounding.
    let fill = |h: &mut H, arrow: Rect| {
        let image = h.render().expect("render");
        let px = image.get_pixel((arrow.left() + 4.0) as u32, arrow.center().y as u32);
        px.0[..3] == theme.c.hover.to_array()[..3]
    };
    let muted_caret = |h: &mut H, arrow: Rect| {
        let image = h.render().expect("render");
        let mut found = false;
        for x in arrow.left() as u32..arrow.right() as u32 {
            for y in arrow.top() as u32..arrow.bottom() as u32 {
                found |= image.get_pixel(x, y).0[..3] == theme.c.muted.to_array()[..3];
            }
        }
        found
    };
    assert!(!fill(&mut h, mic));
    assert!(
        muted_caret(&mut h, mic),
        "the caret in the full muted colour"
    );
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    // The pointer away: only being open lights it now.
    h.hover_at(pos2(10.0, 10.0));
    h.run_steps(4);
    assert!(fill(&mut h, mic), "the open one");
    assert!(!fill(&mut h, headset), "not the other");
    assert!(muted_caret(&mut h, headset));
}

/// The bar with the window's width, as the shell lays it out.
fn wide_bar(ui: &mut Ui, app: &mut AppCtx) {
    let screen = ui.ctx().content_rect();
    let height = call_bar::height(ui, app, screen.width() - 288.0);
    call_bar::show(
        ui,
        app,
        Rect::from_min_max(pos2(288.0, screen.bottom() - height), screen.max),
    );
}

#[test]
fn under_1024_the_bar_keeps_its_words_for_tooltips_only() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Unavailable));
    let mut h = harness(client, call.clone(), wide_bar);
    h.run_steps(4);
    let widths = |h: &H| {
        ["Verlassen", "Kein Mikrofon", "Live gehen"].map(|l| h.get_by_label(l).rect().width())
    };
    let [leave, mic, live] = widths(&h);
    assert!(
        leave > 80.0 && mic > 100.0 && live > 70.0,
        "{leave} {mic} {live}"
    );
    h.set_size(vec2(1000.0, 800.0));
    h.run_steps(4);
    // Icon (and the Live menu's caret) in an 8px padding, the names kept.
    assert_eq!(widths(&h), [36.0, 36.0, 51.0]);
    h.set_size(vec2(1024.0, 800.0));
    h.run_steps(4);
    assert_eq!(widths(&h)[0], leave);
}

#[test]
fn the_notice_is_a_row_of_the_bar() {
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.live = true;
    state.live_sound = LiveSound::Ended;
    call.set_state(state);
    let mut h = harness(client, call.clone(), wide_bar);
    h.run_steps(4);
    let text = "Der Live-Ton wurde beendet. Das Video läuft weiter.";
    let notice = h.get_by_label(text).rect();
    let leave = h.get_by_label("Verlassen").rect();
    // Under the controls, 6px apart, inside the bar that grew by its row.
    assert!(notice.top() >= leave.bottom() + 6.0, "{notice:?} {leave:?}");
    assert!(notice.bottom() <= 800.0 - 8.0);
    assert_eq!(leave.top(), 800.0 - 87.0 + 1.0 + 8.0);
    h.get_by_label("Hinweis schließen").click();
    h.run_steps(4);
    assert!(h.query_by_label(text).is_none());
    assert_eq!(
        h.get_by_label("Verlassen").rect().top(),
        800.0 - 56.0 + 1.0 + 8.0 + 1.5
    );
    // Put away, it stays away in the other language.
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    h.run_steps(4);
    h.get_by_label("Leave");
    assert!(h.query_by_label_contains("Live audio").is_none());
    assert_eq!(
        h.get_by_label("Leave").rect().top(),
        800.0 - 56.0 + 1.0 + 8.0 + 1.5
    );
}

#[test]
fn the_media_form_lists_devices_as_it_opens_and_on_focus() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (client, call) = offline();
    let shown = Arc::new(AtomicBool::new(true));
    let mut form = crate::screens::settings::media::State::default();
    let on = shown.clone();
    let mut h = harness(client, call.clone(), move |ui, app| {
        if on.load(Ordering::Relaxed) {
            crate::screens::settings::media::video(ui, app, &mut form);
        }
    });
    h.run_steps(3);
    assert_eq!(call.device_refreshes(), 1, "as it opens");
    h.run_steps(3);
    assert_eq!(call.device_refreshes(), 1, "not every frame");
    let focus = |h: &mut H, on: bool| {
        h.input_mut()
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(on);
    };
    focus(&mut h, false);
    h.run_steps(2);
    focus(&mut h, true);
    h.run_steps(2);
    assert_eq!(call.device_refreshes(), 2, "the window back in front");
    shown.store(false, Ordering::Relaxed);
    h.run_steps(2);
    shown.store(true, Ordering::Relaxed);
    h.run_steps(2);
    assert_eq!(call.device_refreshes(), 3, "opened again");
}

/// The label of the node with the focus.
pub(super) fn focused(h: &H) -> Option<String> {
    h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused()))
        .next()
        .map(|n| n.accesskit_node().label().unwrap_or_default())
}

#[test]
fn popovers_open_with_the_focus_where_the_web_puts_it() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    // The connection's details: "Alle Details" (`autoFocus`), not the first button.
    h.get_by_label("Verbindung: wird gemessen … – Details anzeigen")
        .click();
    h.run_steps(4);
    assert_eq!(focused(&h).as_deref(), Some("Alle Details"));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    // Without one, the first control: "Erneut versuchen".
    call.set_state(in_sofa(MicStatus::Unavailable));
    h.run_steps(2);
    h.get_by_label("Kein Mikrofon").click();
    h.run_steps(4);
    assert_eq!(focused(&h).as_deref(), Some("Erneut versuchen"));
    // Drawn again, the popover leaves the focus where it went.
    h.get_by_label("Mikrofon wählen").focus();
    h.run_steps(4);
    assert_eq!(focused(&h).as_deref(), Some("Mikrofon wählen"));
}

/// No line parts the sidebar from the page, whose surfaces differ; the line
/// over the bottom strip is one whole device pixel, at the standard text
/// size (1.125) and at 150 % too.
#[test]
fn separators_run_through_the_bottom_strip_one_device_pixel_wide() {
    let border = crate::theme::Theme::dark().c.border;
    for ppp in [1.0f32, 1.125, 1.5] {
        let (client, call) = offline();
        call.set_state(in_sofa(MicStatus::Live));
        let mut h = harness_at(ppp, client, call, crate::screens::shell::show);
        h.run_steps(6);
        let image = h.render().expect("render");
        let is_border = |x: u32, y: u32| image.get_pixel(x, y).0[..3] == border.to_array()[..3];
        let device = |v: f32| (v * ppp).round() as u32;
        let x = device(287.0);
        for y in [device(400.0), device(772.0), device(799.0)] {
            assert!(!is_border(x, y), "{ppp}: no border at {x},{y}");
        }
        // The bottom strip's top line, over the user panel and the call bar.
        let y = device(744.0);
        for x in [device(150.0), device(600.0)] {
            assert!(is_border(x, y), "{ppp}: line at {x},{y}");
            assert!(
                !is_border(x, y - 1) && !is_border(x, y + 1),
                "{ppp}: one pixel at {x},{y}"
            );
        }
    }
}

/// GEL-515 (F9): the silent microphone's notice makes the bar taller; the
/// user panel beside it grows along, so the strip's top line runs on over
/// both, and the panel's row stays beside the bar's controls.
#[test]
fn the_user_panel_grows_with_a_bar_that_holds_a_notice() {
    let border = crate::theme::Theme::dark().c.border;
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.mic_silent = true;
    call.set_state(state);
    let mut h = harness_at(1.0, client, call, crate::screens::shell::show);
    h.run_steps(6);
    h.get_by_label("Mikrofon wählen");
    let leave = h.get_by_label("Verlassen").rect();
    // The bar's line, its 8px padding, then the controls.
    let top = leave.top() - 8.0 - 1.0;
    assert!(top < 800.0 - 56.0 - 20.0, "the bar grew: {top}");
    let image = h.render().expect("render");
    let is_border = |x: u32, y: f32| image.get_pixel(x, y as u32).0[..3] == border.to_array()[..3];
    for x in [150, 600] {
        assert!(is_border(x, top), "line at {x},{top}");
    }
    // Under the line the panel, not the channel list's end.
    assert!(
        !is_border(150, 800.0 - 56.0),
        "no line left at the old place"
    );
    let gear = h.get_by_label("Einstellungen").rect();
    assert!(
        (gear.center().y - leave.center().y).abs() <= 2.0,
        "{gear:?} beside {leave:?}"
    );
}

/// "Zuschauen" from the hint or a live toast (`joinToWatch`): outside a
/// call it joins; in that call it does not join again; in another call it
/// only opens the channel, and the button says so.
#[test]
fn watching_from_outside_joins_watches_or_only_opens() {
    use crate::screens::voice::{hint, session};
    let kino = uuid::Uuid::from_u128(0x21);
    let (client, call) = offline();
    let images = Images::new(client.clone());
    let mut nav = Nav::new("/");
    let mut signed_in = Session::new();
    let mut toasts = Toasts::default();
    let mut app = AppCtx {
        client: &client,
        call: &call,
        images: &images,
        nav: &mut nav,
        session: &mut signed_in,
        account_mail: None,
        toasts: &mut toasts,
        public_pages: None,
    };
    let ctx = egui::Context::default();
    let label = |channel| hint::watch_label(call.with_state(session::joined), SERVER, channel);
    let sofa_page = format!("/s/{SERVER}/c/{SOFA}");

    assert_eq!(label(SOFA), "Zuschauen");
    hint::join_to_watch(&ctx, &mut app, SERVER, SOFA, &[JONAS]);
    assert_eq!(call.join_attempts(), 1);
    // Watching from outside never opens the microphone (GEL-114).
    assert_eq!(call.last_join(), Some((SERVER, SOFA, true)));
    assert_eq!(app.toasts.texts(), ["Stumm beigetreten"]);
    assert_eq!(app.nav.location().path, sofa_page);

    call.set_state(in_sofa(MicStatus::Live));
    app.nav.navigate("/");
    assert_eq!(label(SOFA), "Zuschauen");
    hint::join_to_watch(&ctx, &mut app, SERVER, SOFA, &[JONAS]);
    assert_eq!(call.join_attempts(), 1, "already there: watch, no join");
    assert_eq!(app.toasts.texts(), ["Stumm beigetreten"], "no new notice");
    assert_eq!(app.nav.location().path, sofa_page);

    assert_eq!(label(kino), "Zum Kanal");
    hint::join_to_watch(&ctx, &mut app, SERVER, kino, &[JONAS]);
    assert_eq!(call.join_attempts(), 1, "the room asks before it switches");
    assert_eq!(app.nav.location().path, format!("/s/{SERVER}/c/{kino}"));
    assert_eq!(call.with_state(session::joined), Some((SERVER, SOFA)));
}

/// Esc with a menu open over the full screen only closes the menu; the next
/// one leaves the full screen.
#[test]
fn an_open_menu_takes_the_esc_before_the_full_screen() {
    use crate::screens::voice::fullscreen;

    let mut h = sofa_page(744.0, 744.0, |state| {
        state.participants[1].camera = Some(VideoKey(7))
    });
    fullscreen::open_stage(&h.ctx);
    h.run_steps(4);
    h.get_by_label("Optionen für Jonas").click();
    h.run_steps(4);
    h.get_by_label("Kamera ausblenden");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(
        h.query_by_label("Kamera ausblenden").is_none(),
        "the menu closed"
    );
    assert!(fullscreen::is_stage(&h.ctx), "the full screen stays");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!fullscreen::is_open(&h.ctx), "the next Esc leaves it");
}

/// GEL-114: beside "Beitreten" the microphone and headset to join with,
/// kept on this device; in a call elsewhere they are that call's.
#[test]
fn the_room_sets_the_microphone_and_headset_to_join_with() {
    let _config = crate::platform::paths::testing::TempConfig::new("join-toggles");
    let room =
        crate::screens::voice::session::build(&super::state(), &CallState::default(), SERVER, SOFA)
            .expect("room");
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), move |ui, app| {
        room_at(ui, app, &room, vec2(992.0, 744.0));
    });
    h.run_steps(4);
    let pressed = |h: &H, label: &str| {
        h.get_by_label(label).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
    };
    let kept = |h: &H| {
        let p = prefs::get(&h.ctx);
        (p.join_muted, p.join_deafened)
    };
    assert!(!pressed(&h, "Stummschalten") && !pressed(&h, "Taubschalten"));
    h.get_by_label("Taubschalten").click();
    h.run_steps(4);
    // Deafened closes the microphone too, and keeps the choice under it.
    assert!(pressed(&h, "Stummschalten") && pressed(&h, "Taubschalten"));
    assert_eq!(kept(&h), (false, true));
    // Opening the microphone turns the headset back on, as in the call bar.
    h.get_by_label("Stummschalten").click();
    h.run_steps(4);
    assert_eq!(kept(&h), (false, false));
    h.get_by_label("Stummschalten").click();
    h.run_steps(4);
    assert_eq!(kept(&h), (true, false));
    assert!(pressed(&h, "Stummschalten") && !pressed(&h, "Taubschalten"));
    assert_eq!(call.join_attempts(), 0, "choosing joins nothing");
    // The join takes them along (`sync` hands them to the call).
    h.get_by_label("Beitreten").click();
    h.run_steps(2);
    assert_eq!(call.last_join(), Some((SERVER, SOFA, false)));
    let settings = crate::screens::voice::sync::settings(&prefs::get(&h.ctx));
    assert!(settings.join_muted && !settings.join_deafened);
    drop(h);

    // In the Sofa's call, the Kino shows the call's: deafened.
    let in_call = CallState {
        deafened: true,
        muted: true,
        ..in_sofa(MicStatus::Live)
    };
    let kino =
        crate::screens::voice::session::build(&super::state(), &in_call, SERVER, super::KINO)
            .expect("room");
    assert!(kino.elsewhere);
    let (client, call) = offline();
    call.set_state(in_call);
    let mut h = harness(client, call, move |ui, app| {
        room_at(ui, app, &kino, vec2(992.0, 744.0));
    });
    h.run_steps(4);
    h.get_by_label("Hierher wechseln");
    assert!(pressed(&h, "Stummschalten") && pressed(&h, "Taubschalten"));
}

/// With Jonas' camera in the large view, its tile on the stage under it
/// neither asks for its own size nor draws: one ask per video, not two
/// that reset the core's limits every frame.
#[test]
fn the_large_view_has_the_video_to_itself() {
    let key = VideoKey::camera(JONAS);
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let (jonas, camera) = jonas_camera();
    let id = camera.id;
    let mut h = harness(client, call.clone(), move |ui, app| {
        super::show_picture(
            ui,
            app,
            stage_rect(),
            &camera,
            Some(&jonas),
            tile::Place::Stage,
            None,
        );
    });
    h.run_steps(2);
    assert!(call.video_request(key).is_some(), "the tile asks");
    crate::screens::voice::video::forget(&h.ctx, &call, key);
    crate::screens::voice::fullscreen::open(&h.ctx, id);
    h.run_steps(2);
    assert_eq!(call.video_request(key), None);
}

/// A grey picture of `key`, as the call delivers one.
fn show_picture(call: &Call, key: VideoKey) {
    call.show_frame(
        key,
        crate::screens::voice::video::tests::solid(64, 36, 128, 128, 128, 1),
    );
}

/// GEL-152: a tile that draws a picture received from someone keeps the
/// screen on. The own camera is a preview, a tile still waiting shows no
/// picture, and a Live nobody chose to watch does not play.
#[test]
fn a_tile_drawing_a_received_picture_keeps_the_screen_on() {
    use crate::platform::inhibit;
    let jonas_live = |watching: bool| {
        let mut live = picture(JONAS, Kind::Live, "Jonas — Live", false);
        live.watching = watching;
        live
    };
    for (what, pic, arrived, kept) in [
        (
            "a received camera",
            picture(JONAS, Kind::Camera, "Jonas", false),
            true,
            true,
        ),
        ("a watched Live", jonas_live(true), true, true),
        (
            "the own camera",
            picture(LENA, Kind::Camera, "Lena (du)", true),
            true,
            false,
        ),
        ("the own Live", own_live(), true, false),
        (
            "a camera without a picture yet",
            picture(JONAS, Kind::Camera, "Jonas", false),
            false,
            false,
        ),
        ("a Live not watched", jonas_live(false), true, false),
    ] {
        let (client, call) = offline();
        call.set_state(in_sofa(MicStatus::Live));
        if arrived && let Some(key) = pic.key {
            show_picture(&call, key);
        }
        let owner = person(pic.id.user, "Jonas", pic.own);
        let mut h = harness(client, call, move |ui, app| {
            super::show_picture(
                ui,
                app,
                stage_rect(),
                &pic,
                Some(&owner),
                tile::Place::Stage,
                None,
            );
        });
        h.run_steps(2);
        assert_eq!(inhibit::watching(&h.ctx).last().is_some(), kept, "{what}");
    }
}

/// Closed to the tray, the window still runs its passes and draws the
/// stage; a Live there is heard, not watched, and the screen may go dark.
#[test]
fn a_tile_of_a_window_in_the_tray_leaves_the_screen_alone() {
    use crate::platform::inhibit;
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut live = picture(JONAS, Kind::Live, "Jonas — Live", false);
    live.watching = true;
    show_picture(&call, live.key.expect("a Live's picture"));
    let jonas = person(JONAS, "Jonas", false);
    let mut h = harness(client, call, move |ui, app| {
        super::show_picture(
            ui,
            app,
            stage_rect(),
            &live,
            Some(&jonas),
            tile::Place::Stage,
            None,
        );
    });
    let watching = inhibit::watching(&h.ctx);
    // On screen so far: the harness has drawn it once.
    let shown = watching.last();
    assert!(shown.is_some(), "on screen");
    inhibit::in_tray(&h.ctx, true);
    h.run_steps(2);
    assert_eq!(watching.last(), shown, "in the tray");
    // Opened from the tray again, the same tile counts.
    inhibit::in_tray(&h.ctx, false);
    h.run_steps(2);
    assert_ne!(watching.last(), shown, "shown again");
}

/// ... and so does the large view, which has the picture to itself.
#[test]
fn the_large_view_of_a_received_picture_keeps_the_screen_on() {
    use crate::platform::inhibit;
    use crate::screens::voice::{fullscreen, page as room_page, session};
    for (own, kept) in [(false, true), (true, false)] {
        let mut state = super::joined();
        let key = VideoKey(7);
        let user = if own {
            state.camera = true;
            state.participants[0].camera = Some(key);
            LENA
        } else {
            state.participants[1].camera = Some(key);
            JONAS
        };
        let room = session::build(&super::state(), &state, SERVER, SOFA).expect("room");
        let (client, call) = offline();
        call.set_state(state);
        show_picture(&call, key);
        let mut h = harness(client, call, move |ui, app| {
            let rect = Rect::from_min_size(pos2(288.0, 0.0), vec2(744.0, 744.0));
            room_page::draw(ui, app, &room, rect, rect.right());
        });
        fullscreen::open(
            &h.ctx,
            PicId {
                user,
                kind: Kind::Camera,
            },
        );
        h.run_steps(2);
        assert_eq!(
            inhibit::watching(&h.ctx).last().is_some(),
            kept,
            "own: {own}"
        );
    }
}

/// GEL-606: a double click on the picture leaves the large view it
/// opened, as in the web; a single click keeps it.
#[test]
fn a_double_click_leaves_the_large_view() {
    use crate::app::testkit::press_at;
    use crate::screens::voice::{fullscreen, page as room_page, session};
    let mut state = super::joined();
    let key = VideoKey(7);
    state.participants[1].camera = Some(key);
    let room = session::build(&super::state(), &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state);
    show_picture(&call, key);
    // A frame per step, as in the app: two presses in a row are a double
    // click.
    let builder = Harness::builder().with_step_dt(1.0 / 60.0);
    let mut h = harness_from(builder, client, call, move |ui, app| {
        let rect = Rect::from_min_size(pos2(288.0, 0.0), vec2(744.0, 744.0));
        room_page::draw(ui, app, &room, rect, rect.right());
    });
    let jonas = PicId {
        user: JONAS,
        kind: Kind::Camera,
    };
    fullscreen::open(&h.ctx, jonas);
    h.run_steps(2);
    // Above the strip at the bottom: the picture itself.
    let picture = h.ctx.content_rect().center();
    press_at(&mut h, picture);
    assert_eq!(fullscreen::picture(&h.ctx), Some(jonas), "one click");
    press_at(&mut h, picture);
    assert_eq!(fullscreen::picture(&h.ctx), None);
}

/// An audio call: people on the stage, no picture, and the screen is the
/// system's to blank.
#[test]
fn a_call_without_a_picture_leaves_the_screen_alone() {
    use crate::platform::inhibit;
    use crate::screens::voice::session;
    let state = super::joined();
    let room = session::build(&super::state(), &state, SERVER, SOFA).expect("room");
    let h = page(state, room);
    h.get_by_label("Profil von Jonas");
    assert_eq!(inhibit::watching(&h.ctx).last(), None);
}

/// A picture that never came: a watched Live offers "Neu laden" (watch it
/// again); a camera does not, as nothing would ask for it anew.
#[test]
fn only_a_live_offers_to_reload_a_missing_picture() {
    for live in [false, true] {
        let (client, call) = offline();
        call.set_state(in_sofa(MicStatus::Live));
        let mut pic = if live {
            picture(JONAS, Kind::Live, "Jonas — Live", false)
        } else {
            picture(JONAS, Kind::Camera, "Jonas", false)
        };
        pic.watching = true;
        let jonas = person(JONAS, "Jonas", false);
        let mut h = harness(client, call, move |ui, app| {
            super::show_picture(
                ui,
                app,
                stage_rect(),
                &pic,
                Some(&jonas),
                tile::Place::Stage,
                None,
            );
        });
        // Past `FRAME_STALLED` (8 s) at 60 frames a second.
        h.run_steps(500);
        assert_eq!(
            h.query_by_label("Neu laden").is_some(),
            live,
            "live: {live}"
        );
    }
}

/// The channel's page in the window's `size`, right of the lists.
fn room_at(
    ui: &mut Ui,
    app: &mut AppCtx,
    room: &crate::screens::voice::session::Room,
    size: egui::Vec2,
) {
    let rect = Rect::from_min_size(pos2(288.0, 0.0), size);
    crate::screens::voice::page::draw(ui, app, room, rect, rect.right());
}

/// The page of `room` under `state`, as the channel's page draws it at
/// 1280×800 with the member list open.
fn page(state: CallState, room: crate::screens::voice::session::Room) -> H {
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call, move |ui, app| {
        room_at(ui, app, &room, vec2(744.0, 744.0));
    });
    h.run_steps(4);
    h
}

/// Lena's call in Sofa with Jonas and Mira, changed by `change`, on a page
/// this large.
fn sofa_page(width: f32, height: f32, change: impl FnOnce(&mut CallState)) -> H {
    use crate::screens::voice::session;
    let mut state = super::joined();
    change(&mut state);
    let mut s = super::state();
    let live = state.participants.iter().filter(|p| p.live.is_some());
    let live = live.map(|p| p.user).collect();
    s.live.insert(SERVER, [(SOFA, live)].into());
    let room = session::build(&s, &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call, move |ui, app| {
        room_at(ui, app, &room, vec2(width, height));
    });
    h.run_steps(4);
    h
}

/// However narrow the page and long the channel's name: "Ansicht", "Chat"
/// and the members stay in the header, side by side, and nothing lies over
/// them.
#[test]
fn the_header_never_paints_over_itself() {
    use crate::screens::voice::session;
    let state = super::joined();
    let mut room = session::build(&super::state(), &state, SERVER, SOFA).expect("room");
    room.channel_name = "Ein Sprachkanal mit einem sehr langen Namen für alle".into();
    for width in [992.0, 744.0, 560.0, 480.0, 360.0] {
        let (client, call) = offline();
        call.set_state(state.clone());
        let room = room.clone();
        let mut h = harness(client, call, move |ui, app| {
            room_at(ui, app, &room, vec2(width, 700.0));
        });
        h.run_steps(4);
        let page = Rect::from_min_size(pos2(288.0, 0.0), vec2(width, 52.0));
        let rects: Vec<Rect> = h
            .query_all(egui_kittest::kittest::By::new().predicate(|_| true))
            .filter(|n| n.accesskit_node().label().is_some())
            .map(|n| n.rect())
            .filter(|r| r.is_positive() && r.bottom() < 52.0)
            .collect();
        assert!(rects.len() >= 2, "{width}: {rects:?}");
        for (i, rect) in rects.iter().enumerate() {
            assert!(page.contains_rect(*rect), "{width}: {rect:?}");
            for other in &rects[i + 1..] {
                assert!(!rect.shrink(0.5).intersects(*other), "{width}: {rects:?}");
            }
        }
        for name in ["Ansicht", "Mitgliederliste ausblenden"] {
            let rect = h.get_by_label(name).rect();
            assert!(rect.width() >= 24.0 && rect.height() >= 24.0, "{name}");
        }
    }
}

/// A call of three without pictures: everyone at a place of the same size,
/// side by side in the middle.
#[test]
fn the_people_fill_the_stage_without_pictures() {
    let h = sofa_page(744.0, 744.0, |_| {});
    let circles =
        ["Lena", "Jonas", "Mira"].map(|name| h.get_by_label(&format!("Profil von {name}")).rect());
    let [first, second, third] = circles;
    assert_eq!(first.size(), second.size());
    assert_eq!(first.size(), third.size());
    assert!(first.width() >= 96.0, "{first:?}");
    assert!(first.right() < second.left() && second.right() < third.left());
    assert_eq!(first.top(), third.top());
    // With the plus after them in the page's middle, under the header.
    let plus = h.get_by_label("Leute holen").rect();
    assert!(third.right() < plus.left());
    let middle = (second.center().x + plus.width() / 2.0 - (288.0 + 372.0)).abs();
    assert!(middle < 12.0, "{second:?} {plus:?}");
    assert!(
        (second.center().y - (52.0 + 744.0) / 2.0).abs() < 40.0,
        "{second:?}"
    );
}

/// Someone's camera takes the place of their circle: the others and the
/// place itself stay where they are, and the picture grows out of it.
#[test]
fn a_camera_comes_up_at_its_persons_place() {
    use crate::screens::voice::session;
    let state = super::joined();
    let (client, call) = offline();
    call.set_state(state.clone());
    let builder = Harness::builder().with_step_dt(1.0 / 60.0);
    let mut h = harness_from(builder, client, call.clone(), |ui, app| {
        let room = session::build(&super::state(), &app.call.state(), SERVER, SOFA).expect("room");
        room_at(ui, app, &room, vec2(744.0, 744.0));
    });
    h.run_steps(30);
    let place = |h: &H, name: &str| h.get_by_label(name).rect().center();
    let before = ["Profil von Lena", "Profil von Jonas"].map(|name| place(&h, name));
    let mut on = state;
    on.participants[1].camera = Some(VideoKey(7));
    call.set_state(on);
    show_picture(&call, VideoKey(7));
    h.step();
    let picture = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Jonas")
        .rect();
    assert!(
        picture.center().distance(before[1]) < 60.0,
        "it starts at the circle: {picture:?}, {before:?}"
    );
    h.run_steps(30);
    let picture = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Jonas")
        .rect();
    let lena = place(&h, "Profil von Lena");
    assert!(picture.width() > 200.0, "{picture:?}");
    assert!(lena.x < picture.left(), "Lena is still left of Jonas");
}

/// Presses and lets go of the primary button at `pos`.
fn click_at(h: &mut H, pos: egui::Pos2) {
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
    }
}

/// GEL-169: a small arrow beside the microphone and beside the headset
/// opens that one's settings (design review F11-F13, F17).
#[test]
fn the_arrows_beside_microphone_and_headset_open_their_settings() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    // Each arrow pairs with its button: 2px apart, as high, 24 wide.
    for (button, arrow) in [
        ("Stummschalten", "Eingabeeinstellungen"),
        ("Taubschalten", "Ausgabeeinstellungen"),
    ] {
        let button = h.get_by_label(button).rect();
        let arrow = h.get_by_label(arrow).rect();
        assert_eq!(arrow.left(), button.right() + 2.0, "{arrow:?} {button:?}");
        assert_eq!((arrow.width(), arrow.height()), (24.0, button.height()));
    }
    // Microphone, its arrow, headset, its arrow, then the camera.
    let lefts = [
        "Stummschalten",
        "Eingabeeinstellungen",
        "Taubschalten",
        "Ausgabeeinstellungen",
        "Kamera",
    ]
    .map(|label| h.get_by_label(label).rect().left());
    assert!(lefts.is_sorted(), "{lefts:?}");
    let level = "Pegel, den die anderen hören";
    assert!(h.query_by_label(level).is_none());

    // The microphone's: device, level, gain, how it opens, noise filter
    // and its test.
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    // The level under its caption, the meter named by it.
    assert_eq!(h.query_all_by_label(level).count(), 2);
    for field in [
        "Mikrofon",
        "Mikrofonverstärkung",
        "Sprachübertragung",
        "Sprachaktivierung",
        "Rauschfilter",
        "Mikrofon testen",
        "Alle Audioeinstellungen →",
    ] {
        h.get_by_label(field);
    }
    // No camera either: "Kamera" is only the bar's button.
    assert_eq!(h.query_all_by_label("Kamera").count(), 1);
    for other in ["Lautsprecher", "Anrufe", "Live-Ton"] {
        assert!(h.query_by_label(other).is_none(), "{other}");
    }
    // The same arrow closes them.
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    assert!(h.query_by_label(level).is_none());

    // The headset's: speaker and the call's volumes.
    h.get_by_label("Ausgabeeinstellungen").click();
    h.run_steps(4);
    for field in [
        "Lautsprecher",
        "Anrufe",
        "Live-Ton",
        "Live-Ton stummschalten",
        "Alle Audioeinstellungen →",
    ] {
        h.get_by_label(field);
    }
    for other in ["Mikrofon", "Rauschfilter", level] {
        assert!(h.query_by_label(other).is_none(), "{other}");
    }
    // Deafened, the volumes say why they are off, as in the bar's other
    // popovers (F20).
    let mut deaf = in_sofa(MicStatus::Live);
    deaf.deafened = true;
    deaf.muted = true;
    call.set_state(deaf);
    h.run_steps(4);
    h.get_by_label("Taubgeschaltet.");
    h.get_by_label("Ausgabeeinstellungen").click();
    h.run_steps(4);
    assert!(h.query_by_label("Anrufe").is_none());

    // Without a microphone the way to another one stays.
    call.set_state(in_sofa(MicStatus::Unavailable));
    h.run_steps(4);
    let problem = h.get_by_label("Kein Mikrofon").rect();
    assert_eq!(
        h.get_by_label("Eingabeeinstellungen").rect().left(),
        problem.right() + 2.0
    );
}

/// The microphone's settings lead to its test (F13): the popover makes way
/// for the test's dialog.
#[test]
fn the_microphones_settings_lead_to_its_test() {
    use crate::screens::voice::dialogs;
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    assert!(!dialogs::open(&h.ctx));
    h.get_by_label("Mikrofon testen").click();
    h.run_steps(4);
    assert!(dialogs::open(&h.ctx));
    assert!(h.query_by_label("Rauschfilter").is_none());
}

/// GEL-169: the noise filter is chosen in the call settings.
#[test]
fn the_call_settings_choose_the_noise_filter() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    assert_eq!(prefs::get(&h.ctx).processing_mode, "enhanced");
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    // The select under its label: 6px apart, 37 high.
    let label = h.get_by_label("Rauschfilter").rect();
    click_at(&mut h, pos2(label.center().x, label.bottom() + 6.0 + 18.0));
    h.run_steps(4);
    // One name for the setting (GEL-515): the options say only which.
    for mode in ["Stark", "WebRTC-Filter"] {
        h.get_by_label(mode);
    }
    assert!(
        h.query(egui_kittest::kittest::By::new().label_contains("Verbesserte Sprache"))
            .is_none()
    );
    h.get_by_label("Aus (Original / Musik)").click();
    h.run_steps(4);
    assert_eq!(prefs::get(&h.ctx).processing_mode, "original");
    // The settings stay open for the next change.
    h.get_by_label("Rauschfilter");
}

/// GEL-169: under the noise filter a line says what runs: the chosen
/// filter's cost while it runs, and which runs instead when Strong fell
/// back, why and what to do (GEL-233), with the select still on the
/// chosen one.
#[test]
fn the_call_settings_say_under_the_noise_filter_what_runs() {
    use gelabber_call::NoiseFilterLevels;
    use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
    let filter = |used, strong| {
        Some(NoiseFilterLevels {
            used,
            strong,
            ms_per_block: 6.0,
            max_ms: 7.0,
        })
    };
    let cost =
        "Filtert auch Tippen und Klicken. Braucht mehr Rechenleistung, 10 ms mehr Verzögerung.";
    let slow = "Statt „Stark“ läuft „Standard“. Dieses Gerät ist dafür zu langsam. Schließe andere Programme und versuche es erneut.";
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.noise_filter = filter(NoiseFilterUsed::Strong, StrongFilterState::Active);
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), bar);
    prefs::update(&h.ctx, |p| p.processing_mode = "strong".into());
    h.run_steps(4);
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    let select = h.get_by_label("Rauschfilter").rect();
    let line = h.get_by_label(cost).rect();
    assert_eq!(line.top() - select.bottom(), 6.0 + 37.0 + 6.0);
    assert_eq!(line.left(), select.left());
    assert!(h.query_by_label(slow).is_none());

    state.noise_filter = filter(NoiseFilterUsed::Standard, StrongFilterState::Slow);
    call.set_state(state.clone());
    h.run_steps(4);
    h.get_by_label(slow);
    assert!(h.query_by_label(cost).is_none());
    assert_eq!(prefs::get(&h.ctx).processing_mode, "strong");
    // Still above the arrow that opened them.
    let field = h.get_by_label("Rauschfilter").rect();
    let arrow = h.get_by_label("Eingabeeinstellungen").rect();
    assert!(field.bottom() < arrow.top(), "{field:?} {arrow:?}");

    // Without a microphone there is no capture to filter.
    state.mic = MicStatus::Unavailable;
    call.set_state(state);
    h.run_steps(4);
    assert!(h.query_by_label(slow).is_none());
    assert!(h.query_by_label(cost).is_none());
}

/// GEL-169: before a call the settings keep to what fits under their gear
/// in a small window; the noise filter comes with the call, as the level.
#[test]
fn before_a_call_the_settings_have_no_noise_filter() {
    let (client, call) = offline();
    let gear = Rect::from_min_size(pos2(600.0, 300.0), vec2(36.0, 36.0));
    let mut h = harness(client, call, move |ui, app| {
        let response = ui.allocate_rect(gear, egui::Sense::click());
        quick::button(ui, app, response, gear, quick::Panel::Call);
    });
    quick::open_at(&h.ctx, gear);
    h.run_steps(4);
    for field in ["Mikrofon", "Lautsprecher", "Kamera", "Anrufe"] {
        h.get_by_label(field);
    }
    assert!(h.query_by_label("Rauschfilter").is_none());
}

fn noise_filter(
    used: gelabber_call::logic::NoiseFilterUsed,
    strong: gelabber_call::logic::StrongFilterState,
) -> Option<gelabber_call::NoiseFilterLevels> {
    Some(gelabber_call::NoiseFilterLevels {
        used,
        strong,
        ms_per_block: 6.0,
        max_ms: 7.0,
    })
}

/// GEL-233: where another noise filter runs than the chosen one, the
/// bar's microphone carries the mark and its settings say what runs, why,
/// and offer to try again where that can help. While the chosen filter
/// runs there is neither.
#[test]
fn a_filter_not_running_as_chosen_is_marked_with_the_way_back() {
    use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
    let mark = "Rauschfilter läuft nicht wie gewählt";
    let retry = "Erneut versuchen";
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.noise_filter = noise_filter(NoiseFilterUsed::Strong, StrongFilterState::Active);
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), bar);
    prefs::update(&h.ctx, |p| p.processing_mode = "strong".into());
    h.run_steps(4);
    assert!(h.query_by_label(mark).is_none());
    assert!(!silent_mark(&mut h, "Stummschalten"));

    // DeepFilterNet3 failed: Standard runs, and choosing it again may help.
    state.noise_filter = noise_filter(NoiseFilterUsed::Standard, StrongFilterState::Failed);
    call.set_state(state.clone());
    h.run_steps(4);
    h.get_by_label(mark);
    assert!(silent_mark(&mut h, "Stummschalten"));
    h.get_by_label("Eingabeeinstellungen").click();
    h.run_steps(4);
    let line = "Statt „Stark“ läuft „Standard“. Der Filter ist ausgefallen. Versuche es erneut.";
    assert_eq!(
        h.get_by_label(line).accesskit_node().role(),
        egui::Role::Status
    );
    let said = h.get_by_label(line).rect();
    let button = h.get_by_label(retry).rect();
    assert!(button.top() >= said.bottom(), "{said:?} {button:?}");
    h.get_by_label(retry).click();
    h.run_steps(4);
    assert_eq!(call.noise_filter_retries(), 1);
    assert_eq!(prefs::get(&h.ctx).processing_mode, "strong");

    // An app without DeepFilterNet3: trying again cannot help.
    state.noise_filter = noise_filter(NoiseFilterUsed::Standard, StrongFilterState::Unavailable);
    call.set_state(state.clone());
    h.run_steps(4);
    h.get_by_label(
        "Statt „Stark“ läuft „Standard“. Diese Version der App enthält ihn nicht. Installiere die aktuelle Version.",
    );
    assert!(h.query_by_label(retry).is_none());

    // While it loads it is on its way: the bar has no mark.
    state.noise_filter = noise_filter(NoiseFilterUsed::Standard, StrongFilterState::Loading);
    call.set_state(state.clone());
    h.run_steps(4);
    assert!(h.query_by_label(mark).is_none());
    assert!(h.query_by_label(retry).is_none());

    // In English.
    state.noise_filter = noise_filter(NoiseFilterUsed::Standard, StrongFilterState::Slow);
    call.set_state(state);
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    h.run_steps(4);
    h.get_by_label("Noise filter isn’t running as chosen");
    h.get_by_label("Input settings").click();
    h.run_steps(4);
    h.get_by_label(
        "“Standard” is running instead of “Strong”. This device is too slow for it. Close other programs and try again.",
    );
    h.get_by_label("Try again");
}

/// Whether the call bar's microphone carries the warning dot over its
/// icon's corner (`.voice-control-dot`).
fn silent_mark(h: &mut H, mute: &str) -> bool {
    let mic = h.get_by_label(mute).rect();
    let warning = crate::theme::Theme::of(&h.ctx).c.warning;
    let image = h.render().expect("render");
    let px = image.get_pixel((mic.left() + 24.0) as u32, (mic.top() + 10.0) as u32);
    px.0[..3] == warning.to_array()[..3]
}

/// GEL-169: a microphone that sends no sound is said in a row of the bar,
/// with the way to another one; put away, it stays away.
#[test]
fn a_silent_microphone_is_said_in_the_bar_with_the_way_to_another() {
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.mic_silent = true;
    // Said before anything about a Live's sound.
    state.live = true;
    state.live_sound = LiveSound::Ended;
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), wide_bar);
    h.run_steps(4);
    let text = "Niemand hört dich: Dein Mikrofon sendet keinen Ton. Prüfe den Stummschalter am Headset oder wähle ein anderes.";
    let notice = h.get_by_label(text).rect();
    assert!(
        h.query_by_label_contains("Live-Ton wurde beendet")
            .is_none()
    );
    let leave = h.get_by_label("Verlassen").rect();
    let choose = h.get_by_label("Mikrofon wählen").rect();
    let close = h.get_by_label("Hinweis schließen").rect();
    // A row under the controls: the words, the action 12px after them
    // (design review F8), the close at the end.
    assert!(notice.top() >= leave.bottom() + 6.0, "{notice:?} {leave:?}");
    assert_eq!(choose.height(), 32.0);
    assert_eq!(
        choose.left(),
        notice.right() + 12.0,
        "{notice:?} {choose:?}"
    );
    assert!(choose.right() <= close.left() - 8.0, "{choose:?} {close:?}");
    assert!(choose.bottom() <= 800.0 - 8.0, "{choose:?}");
    // The microphone carries the mark (F3).
    assert!(silent_mark(&mut h, "Stummschalten"));

    // "Mikrofon wählen" opens the call settings at the microphone's arrow.
    let level = "Pegel, den die anderen hören";
    assert!(h.query_by_label(level).is_none());
    h.get_by_label("Mikrofon wählen").click();
    h.run_steps(4);
    let arrow = h.get_by_label("Eingabeeinstellungen").rect();
    let field = h.get_by_label("Rauschfilter").rect();
    assert!(
        field.bottom() < arrow.top() && field.right() <= arrow.right(),
        "{field:?} {arrow:?}"
    );
    // The settings say which device sends nothing (F2).
    h.get_by_label("Kein Signal von diesem Gerät.");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("Rauschfilter").is_none());

    // Put away, it is gone for the call, and the next notice has its turn.
    h.get_by_label("Hinweis schließen").click();
    h.run_steps(4);
    assert!(call.state().mic_silent_dismissed);
    assert!(h.query_by_label(text).is_none());
    // The mark stays until a signal comes.
    assert!(silent_mark(&mut h, "Stummschalten"));
    h.get_by_label("Der Live-Ton wurde beendet. Das Video läuft weiter.");

    // In English.
    call.set_state(state.clone());
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    h.run_steps(4);
    h.get_by_label(
        "Nobody can hear you: your microphone isn’t picking up any sound. Check your headset’s mute switch or choose another one.",
    );
    h.get_by_label("Choose microphone");
    h.get_by_label("Input settings");
    h.get_by_label("Output settings");
    // With a signal the mark goes.
    state.mic_silent = false;
    call.set_state(state);
    h.run_steps(4);
    assert!(!silent_mark(&mut h, "Mute"));
}

/// GEL-515 (F4): once the microphone sends again, the bar says so for a
/// few seconds in the notice's place, at its height, as a status and with
/// nothing to put away.
#[test]
fn a_microphone_that_sends_again_is_said_briefly() {
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), wide_bar);
    h.run_steps(4);
    let plain = h.get_by_label("Verlassen").rect();
    state.mic_silent = true;
    call.set_state(state.clone());
    h.run_steps(4);
    let with_notice = h.get_by_label("Verlassen").rect();
    assert!(with_notice.top() < plain.top() - 10.0, "{with_notice:?}");

    state.mic_silent = false;
    state.mic_back = true;
    call.set_state(state.clone());
    h.run_steps(4);
    let back = h
        .query_by_role_and_label(egui::accesskit::Role::Status, "Mikrofon sendet wieder")
        .expect("said as a status")
        .rect();
    assert!(back.top() >= with_notice.bottom() + 6.0, "{back:?}");
    assert_eq!(h.get_by_label("Verlassen").rect(), with_notice, "no jump");
    assert!(h.query_by_label("Hinweis schließen").is_none());
    assert!(h.query_by_label("Mikrofon wählen").is_none());
    assert!(!silent_mark(&mut h, "Stummschalten"));

    // In English.
    {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        h.run_steps(4);
        h.get_by_label("Microphone is sending again");
    }

    // Gone, the bar is as before.
    state.mic_back = false;
    call.set_state(state);
    h.run_steps(4);
    assert!(h.query_by_label("Mikrofon sendet wieder").is_none());
    assert_eq!(h.get_by_label("Verlassen").rect(), plain);
}

/// The call bar has no settings gear; the connection's bars and word are
/// one button. Its "Verbindung" leaves the call's volumes to the headset's
/// arrow (GEL-515, F20).
#[test]
fn the_bar_has_no_gear_and_its_status_opens_the_connection() {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    assert!(h.query_by_label("Anrufeinstellungen").is_none());
    let label = "Verbindung: wird gemessen … – Details anzeigen";
    // The bars (36) and "Verbunden" after them.
    let status = h.get_by_label(label).rect();
    assert!(status.width() > 36.0 + 8.0 + 50.0, "{status:?}");
    h.get_by_label(label).click();
    h.run_steps(4);
    h.get_by_label("Alle Details");
    h.get_by_label("Einstellungen");
    for volume in ["Lautstärke", "Anrufe", "Live-Ton", "Live-Ton stummschalten"] {
        assert!(h.query_by_label(volume).is_none(), "{volume}");
    }
}

/// #570: the user panel's gear is the way to the settings, in a call too;
/// the call's quick settings are the voice room's.
#[test]
fn in_a_call_the_user_panels_gear_stays_the_settings() {
    let (client, call) = offline();
    let mut h = harness(client, call.clone(), crate::screens::shell::show);
    h.run_steps(6);
    h.get_by_label("Einstellungen");
    assert!(h.query_by_label("Anrufeinstellungen").is_none());
    call.set_state(in_sofa(MicStatus::Live));
    h.run_steps(6);
    h.get_by_label("Einstellungen");
    assert!(h.query_by_label("Anrufeinstellungen").is_none());
}

/// The connection's "Einstellungen" and "Alle Details" lead to Settings →
/// Audio and its diagnostics (#570); the popover closes, the call goes on.
#[test]
fn the_connection_links_lead_to_the_settings_page() {
    use crate::screens::settings::{MediaTarget, pending_media};
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call.clone(), bar);
    h.run_steps(4);
    for (button, target) in [
        ("Alle Details", MediaTarget::Diagnostics),
        ("Einstellungen", MediaTarget::Audio),
    ] {
        h.get_by_label("Verbindung: wird gemessen … – Details anzeigen")
            .click();
        h.run_steps(4);
        h.get_by_label(button).click();
        h.run_steps(2);
        assert_eq!(pending_media(&h.ctx), Some(target), "{button}");
        assert!(h.query_by_label("Alle Details").is_none(), "closed");
        h.ctx.data_mut(|d| {
            d.remove_temp::<Option<MediaTarget>>(egui::Id::unique("gelabber-media-link"))
        });
    }
    let state = call.state();
    assert_eq!(state.status, CallStatus::Connected, "the call goes on");
    assert_eq!(state.channel, Some(SOFA));
}

/// Mira's Live with Jonas watching, Lena in the call.
fn mira_live() -> (CallState, crate::screens::voice::session::Room) {
    let mut state = super::joined();
    state.participants[2].live = Some(VideoKey(8));
    state.participants[2].watching = false;
    let mut s = super::state();
    s.live.insert(SERVER, [(SOFA, vec![super::MIRA])].into());
    s.watches
        .insert(SERVER, [(SOFA, [(JONAS, vec![super::MIRA])].into())].into());
    let room = crate::screens::voice::session::build(&s, &state, SERVER, SOFA).expect("room");
    (state, room)
}

/// A Live's caption counts who watches; the count lists them, and the
/// others in the channel apart.
#[test]
fn a_lives_count_lists_who_watches() {
    let (state, room) = mira_live();
    let mut h = page(state, room);
    h.get_by_label("1 schaut zu – Liste anzeigen").click();
    h.run_steps(4);
    h.get_by_label("1 schaut zu");
    h.get_by_label("Live von Mira in Sofa");
    h.get_by_label("Jonas");
    h.get_by_label("Im Kanal, schaut nicht zu");
    h.get_by_label("Lena (du)");
    // Only the own Live's list ends it.
    assert!(h.query_by_label("Live beenden").is_none());
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("1 schaut zu").is_none());
}

/// While live the call bar's button counts who watches; its list has the
/// watchers, the others, "Live beenden" and "Ton mitsenden".
#[test]
fn the_own_live_button_lists_who_watches() {
    use crate::screens::voice::session;
    let mut state = super::joined();
    state.live = true;
    let mut s = super::state();
    s.live.insert(SERVER, [(SOFA, vec![LENA])].into());
    s.watches
        .insert(SERVER, [(SOFA, [(JONAS, vec![LENA])].into())].into());
    let room = session::build(&s, &state, SERVER, SOFA).expect("room");
    assert_eq!(room.watchers[&LENA], (vec![JONAS], vec![super::MIRA]));
    let (client, call) = offline();
    call.set_state(state);
    let mut h = harness(client, call, bar);
    h.ctx
        .data_mut(|d| d.insert_temp(call_bar::test_room_id(), room));
    h.run_steps(4);
    // Still "Live gehen", pressed; wider for the count.
    let live = h.get_by_label("Live gehen").rect();
    assert!(live.width() > 100.0, "{live:?}");
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    h.get_by_label("1 schaut zu");
    h.get_by_label("Dein Live in Sofa");
    h.get_by_label("Jonas");
    h.get_by_label("Im Kanal, schaut nicht zu");
    h.get_by_label("Mira");
    h.get_by_label("Ton mitsenden");
    // The bar's own button of that name lies below the list.
    h.query_all_by_label("Live beenden")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("the list's entry")
        .click();
    h.run_steps(4);
    assert!(h.query_by_label("Dein Live in Sofa").is_none());
}

/// GEL-212: a running Live's list offers another source and closes with the
/// press; while the first picker is still open there is none to replace.
#[test]
fn the_own_live_button_switches_the_source() {
    use crate::screens::voice::session;
    let mut state = super::joined();
    state.live = true;
    let mut s = super::state();
    s.live.insert(SERVER, [(SOFA, vec![LENA])].into());
    let room = session::build(&s, &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state.clone());
    let mut h = harness(client, call.clone(), bar);
    h.ctx
        .data_mut(|d| d.insert_temp(call_bar::test_room_id(), room));
    h.run_steps(4);
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    h.get_by_label("Dein Live in Sofa");
    assert!(h.query_by_label("Quelle wechseln").is_none());

    let own = state.participants.iter_mut().find(|p| p.user == LENA);
    own.expect("the own tile").live = Some(VideoKey::live(LENA));
    call.set_state(state);
    h.run_steps(2);
    h.get_by_label("Quelle wechseln").click();
    h.run_steps(4);
    assert_eq!(call.source_switches(), 1);
    assert!(call.state().live, "the Live goes on");
    assert!(h.query_by_label("Dein Live in Sofa").is_none(), "closed");
}

/// GEL-32: a watched Live's gear opens a menu with "Bildqualität", the three
/// choices, the current one checked; a choice comes back once and closes it.
#[test]
fn a_watched_live_offers_its_picture_quality() {
    let (client, call) = offline();
    let mut state = in_sofa(MicStatus::Live);
    state.participants.push(Participant {
        user: JONAS,
        live: Some(VideoKey::live(JONAS)),
        watching: true,
        view_mode: Some(true),
        ..Participant::default()
    });
    call.set_state(state);
    let jonas = person(JONAS, "Jonas", false);
    let mut live = picture(JONAS, Kind::Live, "Jonas — Live", false);
    live.watching = true;
    live.view_mode = Some(true);
    let chosen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = chosen.clone();
    let mut h = harness(client, call, move |ui, app| {
        let out = super::show_picture(
            ui,
            app,
            stage_rect(),
            &live,
            Some(&jonas),
            tile::Place::Stage,
            None,
        );
        if let Some(tile::Act::Quality(mode)) = out.act {
            seen.lock().unwrap().push(mode);
        }
    });
    h.run_steps(6);
    h.get_by_label("Weitere Aktionen").click();
    h.run_steps(6);
    let radios: Vec<(String, bool)> = h
        .query_all_by_role(egui::accesskit::Role::MenuItemRadio)
        .map(|n| {
            let node = n.accesskit_node();
            (
                node.label().unwrap_or_default(),
                node.toggled() == Some(egui::accesskit::Toggled::True),
            )
        })
        .collect();
    assert_eq!(
        radios,
        [
            ("Wie gesendet".to_owned(), false),
            ("Text scharf".to_owned(), true),
            ("Flüssig".to_owned(), false),
        ]
    );
    h.get_by_label("Flüssig").click();
    h.run_steps(6);
    assert_eq!(*chosen.lock().unwrap(), [Some(false)]);
    assert_eq!(
        h.query_all_by_role(egui::accesskit::Role::MenuItemRadio)
            .count(),
        0
    );
}

/// Someone else's Live that is not watched has no menu, the own one no
/// picture quality.
#[test]
fn only_a_watched_live_of_someone_else_has_picture_quality() {
    for (own, watching) in [(false, false), (true, false)] {
        let (client, call) = offline();
        call.set_state(in_sofa(MicStatus::Live));
        let jonas = person(JONAS, "Jonas", own);
        let mut live = picture(JONAS, Kind::Live, "Jonas — Live", own);
        live.watching = watching;
        let mut h = harness(client, call, move |ui, app| {
            super::show_picture(
                ui,
                app,
                stage_rect(),
                &live,
                Some(&jonas),
                tile::Place::Stage,
                None,
            );
        });
        h.run_steps(6);
        assert_eq!(h.query_by_label("Weitere Aktionen").is_some(), own);
        if own {
            h.get_by_label("Weitere Aktionen").click();
            h.run_steps(6);
            h.get_by_label("Technische Angaben");
        }
        assert!(h.query_by_label("Bildqualität").is_none());
    }
}

/// "Beitreten", the microphone, the headset and the settings stand at the
/// page's foot, where the call bar is afterwards, inside every window.
#[test]
fn the_way_in_stands_where_the_call_bar_will_be() {
    use crate::screens::voice::session;
    for (width, height) in [(992.0, 720.0), (600.0, 540.0), (480.0, 360.0)] {
        let room =
            session::build(&super::state(), &CallState::default(), SERVER, SOFA).expect("room");
        let (client, call) = offline();
        let mut h = harness(client, call.clone(), move |ui, app| {
            room_at(ui, app, &room, vec2(width, height));
        });
        h.run_steps(4);
        let bar = Rect::from_min_max(
            pos2(288.0, height - crate::theme::layout::DOCK_HEIGHT),
            pos2(288.0 + width, height),
        );
        for name in [
            "Beitreten",
            "Stummschalten",
            "Taubschalten",
            "Anrufeinstellungen",
        ] {
            let at = h.get_by_label(name).rect();
            assert!(bar.contains_rect(at), "{width}: {name} {at:?}");
            assert!(at.width() >= 24.0 && at.height() >= 24.0);
        }
        for name in ["Profil von Jonas", "Profil von Mira"] {
            let at = h.get_by_label(name).rect();
            assert!(
                at.bottom() < bar.top() && at.top() > 52.0,
                "{width}: {name}"
            );
        }
        assert!(h.query_by_label("Mikrofon testen").is_none());
        h.get_by_label("Beitreten").click();
        h.run_steps(2);
        assert_eq!(call.join_attempts(), 1);
    }
}

/// "Dein Platz" is where the own place is in the call: whoever joins moves
/// nobody.
#[test]
fn joining_leaves_everybody_at_their_place() {
    use crate::screens::voice::session;
    let state = super::state();
    // Lena sits down between the others or beside them, as the call has it.
    let inside = session::build(&state, &in_sofa(MicStatus::Live), SERVER, SOFA).expect("room");
    let outside = session::build(&state, &CallState::default(), SERVER, SOFA).expect("room");
    assert_eq!(inside.occupants.len(), outside.occupants.len() + 1);
    let shown = std::rc::Rc::new(std::cell::RefCell::new(outside));
    let (client, call) = offline();
    let room = shown.clone();
    let mut h = harness(client, call, move |ui, app| {
        room_at(ui, app, &room.borrow(), vec2(992.0, 720.0));
    });
    let places = |h: &H| {
        let people = inside.occupants.iter();
        let place = |id| egui::Id::unique(("stage-place", id));
        people
            .map(|p| {
                h.ctx
                    .read_response(place(p.id))
                    .expect("a place")
                    .rect
                    .left()
            })
            .collect::<Vec<_>>()
    };
    h.run_steps(30);
    let before = places(&h);
    *shown.borrow_mut() = inside.clone();
    h.run_steps(30);
    assert_eq!(places(&h), before);
}

/// Who may not join has no place there, and reads why.
#[test]
fn without_the_permission_the_room_has_no_way_in() {
    use crate::screens::voice::session;
    let kino = super::KINO;
    let room = |allowed| {
        let room = session::build(&super::state(), &CallState::default(), SERVER, kino);
        let mut room = room.expect("room");
        assert!(room.allowed);
        room.allowed = allowed;
        let (client, call) = offline();
        let mut h = harness(client, call, move |ui, app| {
            room_at(ui, app, &room, vec2(992.0, 744.0));
        });
        h.run_steps(4);
        h
    };
    let own = egui::Id::unique(("stage-place", LENA));
    let h = room(true);
    assert!(h.ctx.read_response(own).is_some());
    h.get_by_label("Beitreten");
    drop(h);
    let h = room(false);
    assert!(h.ctx.read_response(own).is_none());
    assert!(h.query_by_label("Beitreten").is_none());
    h.get_by_label(gelabber_i18n::voice::room_no_permission());
}

/// "Ansicht" is one menu at every width, for the keyboard too.
#[test]
fn the_view_menu_walks_with_the_keyboard() {
    use crate::screens::voice::{fullscreen, stage};
    use egui::accesskit::Role;

    let _config = crate::platform::paths::testing::TempConfig::new("view-menu");
    for width in [744.0, 468.0] {
        let mut h = sofa_page(width, 600.0, |state| {
            state.participants[1].camera = Some(VideoKey(7));
        });
        let sofa = (SERVER, SOFA);
        let even = |h: &H| stage::choices(&h.ctx, sofa, Some(sofa)).even;
        h.get_by_label("Ansicht").click();
        h.run_steps(4);
        let button = h.get_by_label("Ansicht").accesskit_node();
        assert_eq!(
            button.data().has_popup(),
            Some(egui::accesskit::HasPopup::Menu)
        );
        assert_eq!(button.data().is_expanded(), Some(true));
        assert_eq!(focused(&h).as_deref(), Some("Vollbild"));
        for (key, to) in [
            (egui::Key::ArrowDown, "Alle gleich groß"),
            (egui::Key::End, "Nur Personen mit Bild"),
            (egui::Key::ArrowDown, "Vollbild"),
            (egui::Key::ArrowUp, "Nur Personen mit Bild"),
            (egui::Key::Home, "Vollbild"),
            (egui::Key::ArrowDown, "Alle gleich groß"),
        ] {
            h.key_press(key);
            h.run_steps(2);
            assert_eq!(focused(&h).as_deref(), Some(to), "{key:?}");
        }
        assert!(!even(&h));
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
        // Chosen, the menu closes and its button has the focus again.
        assert!(even(&h));
        assert!(h.query_by_role(Role::MenuItemCheckBox).is_none());
        assert_eq!(focused(&h).as_deref(), Some("Ansicht"));
        // Esc closes it too, and gives the focus back.
        h.get_by_label("Ansicht").click();
        h.run_steps(4);
        assert_eq!(
            h.get_by_role_and_label(Role::MenuItemCheckBox, "Alle gleich groß")
                .accesskit_node()
                .toggled(),
            Some(egui::accesskit::Toggled::True)
        );
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert!(h.query_by_role(Role::MenuItemCheckBox).is_none());
        assert_eq!(focused(&h).as_deref(), Some("Ansicht"));
        // Out of the full screen the focus is on the menu's button.
        h.get_by_label("Ansicht").click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::MenuItem, "Vollbild").click();
        h.run_steps(4);
        assert!(fullscreen::is_stage(&h.ctx));
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert!(!fullscreen::is_open(&h.ctx));
        assert_eq!(focused(&h).as_deref(), Some("Ansicht"));
    }
}

/// GEL-335: at every place on the stage someone's avatar has their frame,
/// and while they speak only the speaking ring.
#[test]
fn the_speaking_ring_takes_the_frames_place() {
    use crate::screens::voice::{place, stage};
    for (what, size, seat) in [
        ("large", vec2(240.0, 200.0), false),
        ("row", vec2(84.0, 84.0), false),
        ("seat", vec2(120.0, 120.0), true),
    ] {
        let shapes = |framed: bool, speaking: bool| {
            let mut jonas = person(JONAS, "Jonas", false);
            jonas.speaking = speaking;
            if framed {
                jonas.frame = crate::widgets::AvatarFrame::of(Some("stars"), Some("#ff5500"));
            }
            let (client, call) = offline();
            let mut h = harness(client, call, move |ui, app| {
                let rect = Rect::from_min_size(pos2(40.0, 40.0), size);
                let at = place::At {
                    place: rect,
                    circle: stage::circle(rect),
                    shown: 1.0,
                    picture: 0.0,
                    seat,
                };
                let light = place::Light {
                    room: 1.0,
                    voices: 0.0,
                };
                place::person(ui, app, SERVER, &jonas, at, light);
            });
            h.run_steps(2);
            h.output().shapes.len()
        };
        assert!(shapes(true, false) > shapes(false, false), "{what}");
        assert_eq!(shapes(true, true), shapes(false, true), "{what}");
    }
}

/// Frames of 1/60 s, in which something is under way.
fn in_motion(client: Client, call: Call, draw: impl FnMut(&mut Ui, &mut AppCtx) + 'static) -> H {
    let builder = Harness::builder().with_step_dt(1.0 / 60.0);
    harness_from(builder, client, call, draw)
}

/// A picture that goes to the wall, into the row or over the window is the
/// same one all the way: nobody lets go of its stream, and the sender is
/// asked for each new size once, not for those in between.
#[test]
fn a_picture_that_moves_keeps_its_stream() {
    use crate::screens::voice::{fullscreen, session};
    let live = |user| VideoKey::live(user);
    let mut state = super::joined();
    for (at, user) in [(1, super::JONAS), (2, super::MIRA)] {
        state.participants[at].live = Some(live(user));
        state.participants[at].watching = true;
    }
    let mut s = super::state();
    let lives = vec![super::JONAS, super::MIRA];
    s.live.insert(SERVER, [(SOFA, lives)].into());
    let room = session::build(&s, &state, SERVER, SOFA).expect("room");
    let (client, call) = offline();
    call.set_state(state);
    for user in [super::JONAS, super::MIRA] {
        call.show_frame(
            live(user),
            crate::screens::voice::video::tests::solid(1920, 1080, 128, 128, 128, 1),
        );
    }
    let mut h = in_motion(client, call.clone(), move |ui, app| {
        room_at(ui, app, &room, vec2(992.0, 720.0));
    });
    h.run_steps(60);
    let mira = |h: &H| h.get_by_label("Mira — Live").rect();
    let small = mira(&h);
    // What the sender was asked for in each frame.
    let key = live(super::MIRA);
    let mut asked = vec![call.video_request(key)];
    h.get_by_label("Mira — Live").click();
    let mut widths = Vec::new();
    for _ in 0..60 {
        h.step();
        widths.push(mira(&h).width());
        asked.push(call.video_request(key));
    }
    let (from, to) = (small.width(), mira(&h).width());
    assert!(to > 2.0 * from, "{from} {to}");
    let between = |width: &&f32| **width > from + 1.0 && **width < to - 1.0;
    assert!(widths.iter().filter(between).count() > 3, "{widths:?}");
    asked.dedup();
    assert_eq!(asked.len(), 2, "{asked:?}");

    let id = crate::screens::voice::stage::PicId {
        user: super::MIRA,
        kind: crate::screens::voice::stage::Kind::Live,
    };
    fullscreen::open(&h.ctx, id);
    for _ in 0..60 {
        h.step();
        asked.push(call.video_request(key));
    }
    asked.dedup();
    assert!(asked.len() <= 3, "{asked:?}");
    assert!(asked.iter().all(Option::is_some), "{asked:?}");
}

/// vo51: the chat comes in from the side, beside a stage that makes room;
/// with reduced motion it is there at once.
#[test]
fn the_chat_slides_in_beside_the_stage() {
    use crate::screens::voice::chat;
    let _config = crate::platform::paths::testing::TempConfig::new("chat-slide");
    for reduced in [false, true] {
        let (client, call) = offline();
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let plans = seen.clone();
        let mut h = in_motion(client, call, move |ui, app| {
            let plan = chat::plan(ui.ctx(), app, (SERVER, SOFA), 992.0, None);
            plans.set(Some(plan));
        });
        prefs::update(&h.ctx, |p| {
            p.motion = if reduced {
                prefs::Motion::Reduce
            } else {
                prefs::Motion::Full
            };
        });
        h.run_steps(4);
        let share = || seen.get().expect("a plan").share;
        chat::set_shown(&h.ctx, seen.get().expect("a plan"), false);
        h.run_steps(30);
        assert_eq!(share(), 0.0);
        chat::set_shown(&h.ctx, seen.get().expect("a plan"), true);
        h.run_steps(4);
        let under_way = share();
        assert!(under_way > 0.0, "it moves from the first frames on");
        assert_eq!(under_way == 1.0, reduced, "{under_way}");
        h.run_steps(30);
        assert_eq!(share(), 1.0);
    }
}
