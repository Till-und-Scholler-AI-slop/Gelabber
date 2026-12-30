//! The settings pages drawn in egui_kittest with a signed-in session and
//! an unreachable server.

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Ui, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, Sound, SoundGroup};
use gelabber_client::Client;

use crate::app::{AppCtx, Nav, Session};
use crate::images::Images;
use crate::toasts::Toasts;

pub struct Probe(Box<dyn FnMut(&mut Ui)>);

impl eframe::App for Probe {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        (self.0)(ui);
    }
}

pub type H = Harness<'static, Probe>;

pub const USER: &str = "6f1c1d2e-3a4b-4c5d-8e9f-0a1b2c3d4e5f";

/// The app's route and session, kept across frames.
pub struct World {
    pub nav: Nav,
    pub session: Session,
    pub toasts: Toasts,
}

/// `draw` each frame with an `AppCtx` whose session is signed in.
pub fn harness(
    href: &str,
    mut draw: impl FnMut(&mut Ui, &mut AppCtx) + 'static,
) -> (H, Rc<RefCell<World>>, Client, Call) {
    let client = Client::new("http://127.0.0.1:9").expect("client");
    let call = Call::new(client.clone());
    let images = Images::new(client.clone());
    let mut session = Session::new();
    session.adopt(&serde_json::json!({ "user": {
        "id": USER,
        "email": "lena@example.org",
        "name": "Lena", "username": "lena", "username_chosen": true,
        "avatar_url": null,
        "created_at": "2025-01-01T00:00:00Z",
        "bio": null,
        "pronouns": null,
        "status_text": null,
        "accent_color": null,
        "banner_color": null,
        "banner_url": null,
        "avatar_decoration": null,
        "locale": "de", "time_format": "auto",
    }}));
    let world = Rc::new(RefCell::new(World {
        nav: Nav::new(href),
        session,
        toasts: Toasts::default(),
    }));
    let shared = world.clone();
    let (c, k) = (client.clone(), call.clone());
    let h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .build_eframe(move |cc| {
            crate::fonts::install(&cc.egui_ctx);
            crate::theme::set(&cc.egui_ctx, crate::theme::Theme::dark());
            Probe(Box::new(move |ui| {
                let mut w = shared.borrow_mut();
                let World {
                    nav,
                    session,
                    toasts,
                } = &mut *w;
                let mut app = AppCtx {
                    client: &c,
                    call: &k,
                    images: &images,
                    nav,
                    session,
                    account_mail: None,
                    toasts,
                    public_pages: None,
                };
                draw(ui, &mut app);
            }))
        });
    (h, world, client, call)
}

/// Runs `test` with a config directory of its own (`TempConfig`). A hung
/// UI thread is nextest's to stop (`slow-timeout`), not a deadline of the
/// test's: on a busy machine a sound test can take long (GEL-495).
pub fn with_config(config: &str, test: impl FnOnce()) {
    let _config = crate::platform::paths::testing::TempConfig::new(config);
    test();
}

fn settings_page(area: &'static str) -> impl FnMut(&mut Ui, &mut AppCtx) {
    move |ui, app| {
        let a = app.nav.location().path.clone();
        let area_now = a.strip_prefix("/settings/").unwrap_or(area).to_owned();
        super::page(ui, app, Some(&area_now));
    }
}

/// "Alle Themes" under Darstellung once locked the page's state twice.
#[test]
fn more_themes_leads_to_the_themes_area() {
    with_config("more-themes", || {
        let (mut h, world, _client, _call) =
            harness("/settings/appearance", settings_page("appearance"));
        h.run_steps(4);
        h.get_by_label("Alle Themes").click();
        h.run_steps(4);
        assert_eq!(world.borrow().nav.location().path, "/settings/themes");
    });
}

/// The sounds of a call are a page under Benachrichtigungen (GEL-911), and
/// Ton & Video does not point there and back. GEL-247: with a tray, Benachrichtigungen say that closed the
/// window brings nothing unless Gelabber runs on there, with the way to that
/// switch; without one they do not.
#[test]
fn notifications_lead_to_the_call_sounds_and_to_the_tray() {
    with_config("notification-links", || {
        let (mut h, world, _client, _call) =
            harness("/settings/notifications", settings_page("notifications"));
        h.set_size(vec2(1280.0, 2400.0));
        let href = |world: &Rc<RefCell<World>>| world.borrow().nav.location().href();
        let tray_hint = "Kommen nur, solange Gelabber im Hintergrund läuft.";
        let tray_switch = "Beim Schließen im Hintergrund weiterlaufen";
        h.run_steps(4);
        assert!(!painted(&h, tray_hint));
        assert!(h.query_by_label(tray_switch).is_none());
        h.get_by_label("Signaltöne").click();
        h.run_steps(4);
        assert_eq!(href(&world), "/settings/sounds");
        world.borrow_mut().nav.navigate("/settings/notifications");
        h.run_steps(4);
        let info = crate::platform::DesktopInfo {
            tray: true,
            window_hides: true,
            system_notifications: true,
            ..Default::default()
        };
        crate::platform::show_desktop_info(&h.ctx, Some(info));
        // The way to the switch unfolds.
        h.run_steps(30);
        assert!(painted(&h, tray_hint));
        h.get_by_label(tray_switch).click();
        h.run_steps(4);
        assert_eq!(href(&world), "/settings/app");
    });
}

/// The areas' German addresses until GEL-257, which mails already sent
/// carry, forward to the English ones in place, with the query and the
/// fragment (`?connected=google` after linking a provider).
#[test]
fn old_area_addresses_forward_with_what_they_carry() {
    for (old, new) in [
        ("profil", "profile"),
        ("profilkarte", "profile"),
        ("konto", "security"),
        ("about", "app"),
        ("darstellung", "appearance"),
        ("benachrichtigungen", "notifications"),
    ] {
        with_config(&format!("old-area-{old}"), || {
            let (mut h, world, _client, _call) = harness(
                &format!("/settings/{old}?connected=google#x"),
                settings_page(old),
            );
            h.run_steps(4);
            let w = world.borrow();
            let location = w.nav.location();
            assert_eq!(
                location.href(),
                format!("/settings/{new}?connected=google"),
                "{old}"
            );
            let part = if old == "about" { "about" } else { "x" };
            assert_eq!(location.fragment, part, "{old}");
            assert!(!w.nav.can_go_back(), "{old} stays in the history");
        });
    }
}

/// While a field records, the window's back and forward leave the side
/// mouse buttons alone (app.rs asks `recording_key`).
#[test]
fn recording_a_key_claims_the_side_buttons() {
    use crate::shortcuts::CallAction;
    with_config("ptt-record", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/shortcuts", settings_page("shortcuts"));
        super::prefs::update(&h.ctx, |p| p.voice_input = "ptt".into());
        h.run_steps(4);
        assert!(!super::shortcuts::recording_key(&h.ctx));
        key_field(&h, "Push-to-Talk").click();
        h.run_steps(2);
        assert!(super::shortcuts::recording_key(&h.ctx));
        h.event(egui::Event::PointerButton {
            pos: egui::pos2(640.0, 400.0),
            button: egui::PointerButton::Extra1,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        // The frame that takes the button still counts as recording.
        assert!(super::shortcuts::recording_key(&h.ctx));
        h.run_steps(3);
        assert!(!super::shortcuts::recording_key(&h.ctx));
        let p = super::prefs::get(&h.ctx);
        let ptt = p.shortcuts.user_assigned(CallAction::PushToTalk).unwrap();
        assert_eq!(ptt.binding.to_string(), "Mouse4");
    });
}

/// The field with the keys of the setting `name`.
fn key_field<'h>(h: &'h H, name: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(egui::Role::Button, name)
}

/// egui's modifiers for `mods`, as egui-winit reports them here: Strg is
/// also the command key on Linux and Windows, ⌘ on a Mac.
fn egui_modifiers(mods: crate::shortcuts::Mods) -> egui::Modifiers {
    let mac = cfg!(target_os = "macos");
    egui::Modifiers {
        alt: mods.alt,
        ctrl: mods.ctrl,
        shift: mods.shift,
        mac_cmd: mac && mods.meta,
        command: if mac { mods.meta } else { mods.ctrl },
    }
}

fn key_press(h: &mut H, key: egui::Key, mods: crate::shortcuts::Mods) {
    h.event(egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui_modifiers(mods),
    });
    h.run_steps(3);
}

/// GEL-256: Tastenkürzel records a combination, refuses a key that types
/// with the reason, asks before it moves a key another action has, and
/// the cross in the field leaves an action without a key.
#[test]
fn shortcuts_record_move_and_clear_keys() {
    use crate::shortcuts::{CallAction, Mods, default_shortcut};
    use gelabber_i18n::settings as texts;
    with_config("shortcuts-area", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/shortcuts", settings_page("shortcuts"));
        h.set_size(vec2(1280.0, 1600.0));
        h.run_steps(4);
        let record = |h: &mut H, action: CallAction| {
            key_field(h, action.label()).click();
            h.run_steps(2);
        };
        let clear = |h: &mut H, action: CallAction| {
            h.get_by_label(&texts::shortcuts_clear(action.label()))
                .click();
            h.run_steps(2);
        };
        let shown =
            |h: &H, action: CallAction| key_field(h, action.label()).accesskit_node().value();
        let effective = |h: &H, action| super::prefs::get(&h.ctx).shortcuts.effective(action);
        // The defaults show with their keys, the others without.
        let mute = default_shortcut(CallAction::Mute).unwrap();
        assert_eq!(shown(&h, CallAction::Mute), Some(mute.text()));
        for action in [
            CallAction::PushToTalk,
            CallAction::Camera,
            CallAction::Leave,
        ] {
            assert_eq!(shown(&h, action).as_deref(), Some("Keine Taste"));
        }
        // Strg+Alt+M for the camera.
        record(&mut h, CallAction::Camera);
        assert_eq!(
            shown(&h, CallAction::Camera).as_deref(),
            Some("Taste drücken")
        );
        let ctrl_alt = Mods {
            ctrl: true,
            alt: true,
            ..Mods::NONE
        };
        key_press(&mut h, egui::Key::M, ctrl_alt);
        let camera = effective(&h, CallAction::Camera).expect("the camera's key");
        assert_eq!(camera.binding.to_string(), "Control+Alt+KeyM");
        let mac = cfg!(target_os = "macos");
        assert_eq!(camera.text(), if mac { "⌃⌥M" } else { "Strg+Alt+M" });
        // Assigned by the user it also works outside the window, where the
        // app binds keys there (not on a Mac, where it is only developed);
        // the others carry the mark.
        let marked = h.query_all_by_label("Nur im Fenster").count();
        assert_eq!(marked, if mac { 4 } else { 3 });
        // A key that types is refused, and says why.
        record(&mut h, CallAction::Leave);
        key_press(&mut h, egui::Key::K, Mods::NONE);
        assert_eq!(effective(&h, CallAction::Leave), None);
        assert!(painted(&h, "dazu, sonst löst Tippen sie aus."));
        // Mute's keys for leaving: asked first, then moved.
        record(&mut h, CallAction::Leave);
        key_press(&mut h, egui::Key::M, mute.binding.mods);
        let asked = super::controls::question_for_test(&h.ctx).expect("the question");
        assert_eq!(
            asked.title,
            format!(
                "{} gehört schon zu „Stummschalten“. Hierher verschieben?",
                mute.text()
            )
        );
        assert_eq!(
            effective(&h, CallAction::Leave),
            None,
            "not before the answer"
        );
        super::controls::answer_for_test(&h.ctx, "shortcut-move", true);
        h.run_steps(3);
        assert!(effective(&h, CallAction::Leave).is_some_and(|k| k.same_keys(&mute)));
        assert_eq!(effective(&h, CallAction::Mute), None);
        // Cleared: no key, not even the default.
        clear(&mut h, CallAction::Deafen);
        assert_eq!(effective(&h, CallAction::Deafen), None);
        clear(&mut h, CallAction::Leave);
        assert_eq!(effective(&h, CallAction::Leave), None);
        // Stored on this device, push-to-talk's still readable by an
        // older version (none here).
        let stored = super::prefs::get(&h.ctx).shortcuts.to_json();
        assert_eq!(stored["mute"], serde_json::Value::Null);
        assert_eq!(stored["camera"]["key"], "Control+Alt+KeyM");
    });
}

/// GEL-911: the field of an action stays where it is and in the window while
/// it records, at every size, and so do the others; a press elsewhere or Esc
/// stops it. Before, the words for "press a key" pushed the buttons out.
#[test]
fn a_key_field_stays_in_place_while_it_records() {
    use crate::shortcuts::CallAction;
    for size in [vec2(960.0, 540.0), vec2(640.0, 480.0), vec2(480.0, 360.0)] {
        with_config("shortcuts-narrow", || {
            let (mut h, _world, _client, _call) =
                harness("/settings/shortcuts", settings_page("shortcuts"));
            h.set_size(size);
            h.run_steps(4);
            let places = |h: &H| CallAction::ALL.map(|a| key_field(h, a.label()).rect());
            let before = places(&h);
            for rect in before {
                assert_eq!(rect.left(), before[0].left(), "one column");
                assert!(rect.left() >= 0.0 && rect.right() <= size.x, "{rect:?}");
            }
            key_field(&h, "Stummschalten").click();
            h.run_steps(4);
            assert!(super::shortcuts::recording_key(&h.ctx));
            assert_eq!(places(&h), before, "{size:?}");
            h.key_press(egui::Key::Escape);
            h.run_steps(4);
            assert!(!super::shortcuts::recording_key(&h.ctx));

            key_field(&h, "Stummschalten").click();
            h.run_steps(4);
            key_field(&h, "Push-to-Talk").click();
            h.run_steps(4);
            let value = key_field(&h, "Stummschalten").accesskit_node().value();
            assert_ne!(value.as_deref(), Some("Taste drücken"));
        });
    }
}

/// GEL-911: Ton & Video has the field for the push-to-talk key right under
/// the choice, which unfolds there, and no way to another page for it.
#[test]
fn the_push_to_talk_key_is_set_where_it_is_chosen() {
    use crate::shortcuts::{CallAction, Mods};
    with_config("audio-ptt-key", || {
        let (mut h, _world, _client, _call) = harness("/settings/media", settings_page("media"));
        h.run_steps(4);
        assert!(h.query_by_label("Taste").is_none());
        h.get_by_role_and_label(egui::Role::RadioButton, "Push-to-Talk")
            .click();
        // Until it is unfolded.
        h.run_steps(30);
        assert!(painted(&h, "Ohne Taste bleibst du stumm."));
        key_field(&h, "Taste").click();
        h.run_steps(2);
        key_press(&mut h, egui::Key::F9, Mods::NONE);
        let keys = super::prefs::get(&h.ctx).shortcuts;
        let ptt = keys.effective(CallAction::PushToTalk).expect("a key");
        assert_eq!(ptt.binding.to_string(), "F9");
        assert!(!painted(&h, "Ohne Taste bleibst du stumm."));
    });
}

/// GEL-161: Datenschutz lists the trusted domains; "Entfernen" takes one
/// off, and with none left the page says how to add one.
#[test]
fn privacy_removes_a_trusted_domain() {
    with_config("privacy-trusted", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/privacy", settings_page("privacy"));
        super::prefs::update(&h.ctx, |p| {
            p.trusted_domains = vec!["a.example".into(), "example.org".into()];
        });
        h.run_steps(4);
        h.get_by_label("a.example");
        h.get_by_label("example.org");
        h.get_all_by_label("Entfernen")
            .next()
            .expect("Entfernen")
            .click();
        h.run_steps(4);
        assert_eq!(super::prefs::get(&h.ctx).trusted_domains, ["example.org"]);
        assert!(h.query_by_label("a.example").is_none());
        h.get_by_label("Entfernen").click();
        h.run_steps(4);
        assert!(super::prefs::get(&h.ctx).trusted_domains.is_empty());
        h.get_by_label("Noch keine.");
    });
}

/// #570: the ways to the call's settings lead to the page, to the camera on
/// it, and to the diagnostics on a page of their own.
#[test]
fn the_call_settings_links_lead_to_the_page() {
    with_config("media-links", || {
        let mut page = settings_page("appearance");
        let (mut h, world, _client, _call) = harness("/settings/appearance", move |ui, app| {
            page(ui, app);
            crate::screens::voice::dialogs::show(ui, app);
        });
        let place = |world: &Rc<RefCell<World>>| {
            let world = world.borrow();
            let location = world.nav.location();
            (location.path.clone(), location.fragment.clone())
        };
        h.run_steps(3);
        super::open_media(&h.ctx, super::MediaTarget::Audio);
        h.run_steps(4);
        assert_eq!(place(&world), ("/settings/media".into(), String::new()));
        // The settings' own button: the native test only meters.
        assert_eq!(h.query_all_by_label("Mikrofon testen").count(), 1);
        assert!(!super::section::arrived(&h.ctx));
        super::open_media(&h.ctx, super::MediaTarget::Video);
        h.run_steps(6);
        assert_eq!(place(&world), ("/settings/media".into(), "camera".into()));
        assert!(super::section::arrived(&h.ctx));
        super::open_media(&h.ctx, super::MediaTarget::Diagnostics);
        h.run_steps(6);
        assert_eq!(
            place(&world),
            ("/settings/diagnostics".into(), String::new())
        );
    });
}

/// GEL-212: Settings › Ton & Video says when the running Live could not take the
/// chosen resolution and frame rate, and nothing once it ended.
#[test]
fn the_live_quality_says_when_it_waits_for_the_next_live() {
    use gelabber_call::CallState;
    with_config("live-quality-waits", || {
        let (mut h, _world, _client, call) =
            harness("/settings/media#live-quality", settings_page("media"));
        let words = "Gilt ab dem nächsten Live.";
        for (live, live_quality_waits, shown) in [
            (true, false, false),
            (true, true, true),
            (false, true, false),
        ] {
            call.set_state(CallState {
                live,
                live_quality_waits,
                ..CallState::default()
            });
            h.run_steps(4);
            assert_eq!(h.query_by_label(words).is_some(), shown);
        }
    });
}

/// GEL-837: a screen reader hears what each step of the noise filter and each
/// slider of Settings › Ton & Video is, and what it is set to.
#[test]
fn the_audio_settings_name_their_filters_and_sliders() {
    use egui::accesskit::{Role, Toggled};
    use gelabber_i18n::settings as texts;
    with_config("audio-names", || {
        let (mut h, _world, _client, _call) = harness("/settings/media", settings_page("media"));
        super::prefs::update(&h.ctx, |p| {
            p.processing_mode = "strong".into();
            p.gate_auto = false;
            p.gate_threshold_db = -40.0;
            p.input_gain = 1.5;
            p.output_volume = 2.5;
            p.source_audio_volume = 1.0;
        });
        h.run_steps(4);
        for (mode, label, _) in super::media::PROCESSING_MODES {
            let step = h.get_by_role_and_label(Role::RadioButton, label());
            let on = Toggled::from(mode == "strong");
            assert_eq!(step.accesskit_node().toggled(), Some(on), "{mode}");
        }
        let value = |h: &H, name: &str| {
            h.get_by_role_and_label(Role::Slider, name)
                .accesskit_node()
                .value()
        };
        // As written beside it: 250 % sits at 150 of the track's 200.
        for (name, shown) in [
            (texts::media_input_gain(), texts::percent(150)),
            (texts::media_output_calls(), texts::percent(250)),
            (texts::media_output_live_sound(), texts::percent(100)),
        ] {
            assert_eq!(value(&h, name), Some(shown), "{name}");
        }
        let threshold = value(&h, texts::media_gate_threshold()).expect("the threshold");
        assert!(threshold.contains("40"), "{threshold}");

        super::prefs::update(&h.ctx, |p| {
            p.voice_input = "ptt".into();
            p.ptt_release_delay = 300.0;
        });
        h.run_steps(30);
        assert_eq!(
            value(&h, texts::media_ptt_release_delay()).as_deref(),
            Some("300 ms")
        );
    });
}

/// GEL-233: under the filter Settings › Ton & Video says when the chosen
/// filter does not run in the call: no filter at all on a microphone that
/// does not run at 48 kHz, and how to fix it; Standard in Strong's place
/// after it failed, with the way to try again. Nothing of it while the
/// chosen filter runs.
#[test]
fn the_audio_settings_say_when_the_chosen_filter_does_not_run() {
    use gelabber_call::logic::{NoiseFilterUsed, StrongFilterState};
    use gelabber_call::{CallState, CallStatus, MicStatus, NoiseFilterLevels};
    with_config("filter-mismatch", || {
        let (mut h, _world, _client, call) = harness("/settings/media", settings_page("media"));
        let filter = |used, strong| {
            Some(NoiseFilterLevels {
                used,
                strong,
                ms_per_block: 6.0,
                max_ms: 7.0,
            })
        };
        let mut state = CallState {
            status: CallStatus::Connected,
            channel: Some(uuid::Uuid::nil()),
            mic: MicStatus::Live,
            noise_filter: filter(NoiseFilterUsed::Standard, StrongFilterState::Off),
            ..CallState::default()
        };
        call.set_state(state.clone());
        h.run_steps(4);
        let none = "„Standard“ läuft nicht: Es ist gar kein Rauschfilter an. Dieses Mikrofon läuft nicht mit 48 kHz. Wähle ein anderes.";
        assert!(h.query_by_label(none).is_none());
        assert!(h.query_by_label("Erneut versuchen").is_none());

        state.noise_filter = filter(NoiseFilterUsed::Off, StrongFilterState::Off);
        call.set_state(state.clone());
        h.run_steps(4);
        assert_eq!(
            h.get_by_label(none).accesskit_node().role(),
            egui::Role::Status
        );
        // Another microphone or rate, not another try.
        assert!(h.query_by_label("Erneut versuchen").is_none());

        super::prefs::update(&h.ctx, |p| p.processing_mode = "strong".into());
        state.noise_filter = filter(NoiseFilterUsed::Standard, StrongFilterState::Failed);
        call.set_state(state);
        h.run_steps(4);
        h.get_by_label(
            "Statt „Stark“ läuft „Standard“. Der Filter ist ausgefallen. Versuche es erneut.",
        );
        // Further down the page than the window reaches.
        h.get_by_label("Erneut versuchen").scroll_to_me();
        h.run_steps(4);
        h.get_by_label("Erneut versuchen").click();
        h.run_steps(4);
        assert_eq!(call.noise_filter_retries(), 1);
    });
}

/// GEL-210: the folded voice processing opens with its address, and the
/// reader can fold it again.
#[test]
fn the_voice_processing_address_unfolds_it() {
    with_config("section-unfolds", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/media#voice-processing", settings_page("media"));
        h.run_steps(8);
        let title = gelabber_i18n::settings::media_advanced_title();
        let expanded = |h: &H| {
            let node = h.get_by_role_and_label(egui::accesskit::Role::Button, title);
            let node = node.accesskit_node();
            (node.is_focused(), node.data().is_expanded())
        };
        assert_eq!(expanded(&h), (true, Some(true)));
        h.get_by_role_and_label(egui::accesskit::Role::Button, title)
            .click();
        h.run_steps(4);
        assert_eq!(expanded(&h).1, Some(false));
    });
}

/// GEL-210: the sign-in rows come from the server. Their address waits for
/// them, unless the reader has gone on by then.
#[test]
fn a_sign_in_rows_address_waits_for_it() {
    use egui::accesskit::Role;
    let mut methods = serde_json::to_value(sign_in_methods(true, false)).expect("json");
    methods["two_factor"]["available"] = true.into();
    methods["passkeys"]["available"] = true.into();
    let methods: gelabber_client::SignInMethods = serde_json::from_value(methods).expect("methods");
    for (href, title, acts) in [
        ("/settings/security#password", "Passwort", false),
        ("/settings/security#passkeys", "Passkeys", false),
        ("/settings/security#two-factor", "Authenticator-App", false),
        ("/settings/security#two-factor", "Authenticator-App", true),
    ] {
        with_config("section-late", || {
            let (mut h, _world, _client, _call) = harness(href, settings_page("security"));
            h.run_steps(8);
            if acts {
                h.key_press(egui::Key::ArrowDown);
                h.run_steps(1);
            }
            super::page_state(&h.ctx).lock().security.sign_in =
                super::sign_in::SignInState::with_methods(methods.clone());
            h.run_steps(4);
            let heading = h.query_by_role_and_label(Role::Group, title);
            let focused = heading.is_some_and(|row| row.accesskit_node().is_focused());
            assert_eq!(focused, !acts, "{href}");
        });
    }
}

/// Darstellung in English: the settings navigation names the area
/// "Appearance", and its controls speak English too.
#[test]
fn the_settings_follow_the_interface_language() {
    with_config("language-english", || {
        use gelabber_i18n::Locale;
        let _locale = gelabber_i18n::on_this_thread(Locale::De);
        // The navigation column beside the page, as the shell lays them out.
        let mut page = settings_page("appearance");
        let (mut h, world, _client, _call) = harness("/settings/appearance", move |ui, app| {
            let column = ui.max_rect();
            let (nav, rest) = column.split_left_right_at_x(column.left() + 240.0);
            ui.scope_builder(egui::UiBuilder::new().max_rect(nav), |ui| {
                super::sidebar(ui, app, Some("appearance"));
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(rest), |ui| page(ui, app));
        });
        {
            let mut world = world.borrow_mut();
            let mut user = world.session.user().cloned().unwrap();
            user["locale"] = "de".into();
            world.session.adopt(&serde_json::json!({ "user": user }));
        }
        h.run_steps(4);
        assert!(h.query_all_by_label("Darstellung").next().is_some());
        gelabber_i18n::set(Locale::En);
        h.run_steps(4);
        assert!(h.query_all_by_label("Appearance").next().is_some());
        assert!(h.query_by_label("Darstellung").is_none());
        // The area's controls speak English too.
        assert!(h.query_by_label("All themes").is_some());
        assert!(h.query_by_label("Alle Themes").is_none());
    });
}

// ------------------------------------------------- Sicherheit: Anmeldung

fn sign_in_methods(password: bool, connected: bool) -> gelabber_client::SignInMethods {
    serde_json::from_value(serde_json::json!({
        "password": password,
        "providers": [{
            "id": "google", "name": "Google", "configured": true,
            "connected": connected.then(|| serde_json::json!({
                "email": "lena@example.test", "since": "2026-11-10T10:00:00Z"
            }))
        }],
        "two_factor": {"available": false, "since": null, "recovery_codes_left": 0},
        "passkeys": {"available": false, "registered": []}
    }))
    .expect("methods")
}

/// Sicherheit with these sign-in methods.
fn security_with(methods: gelabber_client::SignInMethods) -> H {
    let (mut h, _world, _client, _call) = harness("/settings/security", settings_page("security"));
    h.run_steps(2);
    super::page_state(&h.ctx).lock().security.sign_in =
        super::sign_in::SignInState::with_methods(methods);
    h.run_steps(4);
    h
}

fn is_disabled(h: &H, label: &str) -> bool {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .accesskit_node()
        .is_disabled()
}

/// The button `label` in the row `title`, which describes it.
fn row_button<'h>(h: &'h H, title: &str, label: &'h str) -> egui_kittest::Node<'h> {
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .find(|n| n.accesskit_node().description().as_deref() == Some(title))
        .unwrap_or_else(|| panic!("{label} in {title}"))
}

/// The rows of hosted-security.png: Passwort with "Ändern", Google
/// connected with "Trennen"; Ändern opens today's form in a dialog.
#[test]
fn anmeldung_lists_the_password_and_a_connected_provider() {
    with_config("sign-in-connected", || {
        let mut h = security_with(sign_in_methods(true, true));
        assert!(h.query_by_label("Anmeldung").is_some());
        assert!(h.query_by_label("Passwort").is_some());
        assert!(h.query_by_label("Google").is_some());
        assert!(
            h.query_by_label("Verbunden mit lena@example.test")
                .is_some()
        );
        assert!(!is_disabled(&h, "Trennen"));
        // Today's form is gone from the page; it is in the dialog.
        assert!(h.query_by_label("Aktuelles Passwort").is_none());
        row_button(&h, "Passwort", "Ändern").click();
        h.run_steps(4);
        // The dialog's title and its submit button.
        assert_eq!(h.query_all_by_label("Passwort ändern").count(), 2);
        assert!(h.query_by_label("Aktuelles Passwort").is_some());
        assert!(h.query_by_label("Neues Passwort").is_some());
        // "Trennen" asks first.
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Abbrechen")
            .click();
        h.run_steps(4);
        assert!(h.query_by_label("Aktuelles Passwort").is_none());
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Trennen")
            .click();
        h.run_steps(4);
        assert!(h.query_by_label("Google trennen?").is_some());
    });
}

/// Not connected: "Verbinden", which with a password asks for it first.
#[test]
fn connecting_with_a_password_asks_for_it() {
    with_config("sign-in-open", || {
        let mut h = security_with(sign_in_methods(true, false));
        assert!(h.query_by_label("Nicht verbunden.").is_some());
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Verbinden")
            .click();
        h.run_steps(4);
        assert!(h.query_by_label("Google verbinden").is_some());
        assert!(h.query_by_label("Aktuelles Passwort").is_some());
        // Without it the dialog says what is missing and goes nowhere.
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Weiter zu Google")
            .click();
        h.run_steps(4);
        assert!(h.query_by_label("Google verbinden").is_some());
        assert!(h.query_by_label("Weiter zu Google…").is_none());
    });
}

/// Whether the last frame painted a text that contains `text` (tooltips
/// are painted, not in the accessibility tree).
fn painted(h: &H, text: &str) -> bool {
    fn walk(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Text(t) => t.galley.text().contains(text),
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| walk(s, text)),
            _ => false,
        }
    }
    h.output()
        .shapes
        .iter()
        .any(|clipped| walk(&clipped.shape, text))
}

/// Google only: "Festlegen" names the provider, and "Trennen" is off
/// until a password is set; its tooltip says so (GEL-80).
#[test]
fn without_a_password_trennen_waits_for_festlegen() {
    with_config("sign-in-google-only", || {
        let mut h = security_with(sign_in_methods(false, true));
        assert!(h.query_by_label("Noch keins gesetzt.").is_some());
        assert!(is_disabled(&h, "Trennen"));
        assert!(!painted(&h, "Erst ein Passwort festlegen"));
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Trennen")
            .hover();
        // The tooltip waits 200ms of hovering, on the harness's clock.
        h.run_steps(30);
        assert!(painted(&h, "Erst ein Passwort festlegen"));
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Festlegen")
            .click();
        h.run_steps(4);
        // The dialog's title and its submit button.
        assert_eq!(h.query_all_by_label("Passwort festlegen").count(), 2);
        assert!(h.query_by_label("Aktuelles Passwort").is_none());
        assert!(h.query_by_label("Neues Passwort").is_some());
    });
}

/// Against the stand-in API: the methods load, "Trennen" confirmed
/// disconnects, and the row says so.
#[test]
fn disconnecting_a_provider_after_the_question() {
    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for_label, workspace};
    let _config = crate::platform::paths::testing::TempConfig::new("sign-in-disconnect");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(
            serde_json::to_value(sign_in_methods(true, true)).expect("json"),
        )),
        ("DELETE", "/auth/oidc/google") => Some(Reply::json(
            serde_json::to_value(sign_in_methods(true, false)).expect("json"),
        )),
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for_label(&mut h, "Trennen");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Trennen")
        .click();
    wait_for_label(&mut h, "Google trennen?");
    super::controls::answer_for_test(&h.ctx, "disconnect-provider-google", true);
    wait_for_label(&mut h, "Getrennt.");
    assert!(api.saw("DELETE /auth/oidc/google"));
    wait_for_label(&mut h, "Nicht verbunden.");
    wait_for_label(&mut h, "Verbinden");
}

// ------------------------------------------- Sicherheit: Passkeys (GEL-262)

const MAC: &str = "6a0c4c1e-1111-4a4a-8a8a-000000000001";

/// `sign_in_methods` with the server's passkeys: MacBook used, YubiKey not.
fn with_passkeys(
    password: bool,
    connected: bool,
    available: bool,
    count: usize,
) -> gelabber_client::SignInMethods {
    let mut methods = serde_json::to_value(sign_in_methods(password, connected)).expect("json");
    let registered = [
        serde_json::json!({"id": MAC, "name": "MacBook",
            "created_at": "2026-12-01T12:00:00Z", "last_used_at": "2026-12-17T12:00:00Z"}),
        serde_json::json!({"id": "6a0c4c1e-1111-4a4a-8a8a-000000000002", "name": "YubiKey",
            "created_at": "2026-12-02T12:00:00Z", "last_used_at": null}),
    ];
    methods["passkeys"] = serde_json::json!({
        "available": available,
        "registered": registered[..count],
    });
    serde_json::from_value(methods).expect("methods")
}

fn count_enabled(h: &H, label: &str) -> usize {
    h.query_all_by_label(label)
        .filter(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
        .filter(|n| !n.accesskit_node().is_disabled())
        .count()
}

/// The passkeys with when they were added and last used, each with
/// "Entfernen", and "Im Browser hinzufügen"; nothing of it while the
/// server takes no passkeys.
#[test]
fn anmeldung_lists_the_passkeys() {
    with_config("sign-in-passkeys", || {
        let h = security_with(with_passkeys(true, false, true, 2));
        assert!(h.query_by_label("Passkeys").is_some());
        assert!(
            h.query_by_label("Anmelden ohne Passwort, etwa mit Fingerabdruck.")
                .is_some()
        );
        assert!(!is_disabled(&h, "Im Browser hinzufügen"));
        assert!(h.query_by_label("MacBook").is_some());
        assert!(
            h.query_by_label("Zuletzt verwendet am 17. Dezember 2026")
                .is_some()
        );
        assert!(h.query_by_label("YubiKey").is_some());
        assert!(
            h.query_by_label("Hinzugefügt am 2. Dezember 2026")
                .is_some()
        );
        assert_eq!(count_enabled(&h, "Entfernen"), 2);

        let h = security_with(with_passkeys(true, false, false, 0));
        assert!(h.query_by_label("Passwort").is_some());
        assert!(h.query_by_label("Passkeys").is_none());
        assert!(h.query_by_label("Im Browser hinzufügen").is_none());
    });
}

/// GEL-839: the button that removes a passkey is the danger button, as on
/// the web; the one that changes the password stays the primary one.
#[test]
fn only_the_removal_of_a_passkey_is_a_danger_button() {
    use egui::accesskit::Role;
    /// The colour the dialog's button `label` is written in.
    fn written(h: &H, label: &str) -> Option<egui::Color32> {
        fn walk(shape: &egui::Shape, label: &str, button: egui::Rect) -> Option<egui::Color32> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| walk(s, label, button)),
                egui::Shape::Text(t)
                    if t.galley.text() == label
                        && button.contains(t.visual_bounding_rect().center()) =>
                {
                    let section = t.galley.job.sections.first()?;
                    Some(t.override_text_color.unwrap_or(section.format.color))
                }
                _ => None,
            }
        }
        let button = h.query_all_by_role_and_label(Role::Button, label).last()?;
        let button = button.rect();
        let shapes = &h.output().shapes;
        // The dialog is drawn over the page.
        shapes
            .iter()
            .rev()
            .find_map(|s| walk(&s.shape, label, button))
    }
    with_config("sign-in-passkey-remove", || {
        let c = crate::theme::Theme::dark().c;
        assert_ne!(c.on_danger, c.accent_ink);
        let mut h = security_with(with_passkeys(true, false, true, 1));
        h.get_by_role_and_label(Role::Button, "Entfernen").click();
        h.run_steps(4);
        assert_eq!(written(&h, "Entfernen"), Some(c.on_danger));

        let mut h = security_with(with_passkeys(true, false, true, 1));
        row_button(&h, "Passwort", "Ändern").click();
        h.run_steps(4);
        assert_eq!(written(&h, "Passwort ändern"), Some(c.accent_ink));
    });
}

/// The one passkey of an account without a password or provider cannot
/// go, and says why; a passkey lets a provider go without a password.
#[test]
fn the_last_way_to_sign_in_stays() {
    with_config("sign-in-passkey-last", || {
        let mut h = security_with(with_passkeys(false, false, true, 1));
        assert!(is_disabled(&h, "Entfernen"));
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Entfernen")
            .hover();
        h.run_steps(30);
        assert!(painted(&h, "Lege zuerst ein Passwort fest."));
        let h = security_with(with_passkeys(false, false, true, 2));
        assert_eq!(count_enabled(&h, "Entfernen"), 2);

        let h = security_with(with_passkeys(false, true, true, 1));
        assert!(!is_disabled(&h, "Trennen"));
        assert!(!is_disabled(&h, "Entfernen"));
        let h = security_with(with_passkeys(false, true, true, 0));
        assert!(is_disabled(&h, "Trennen"));
    });
}

/// With two-factor sign-in on, removing asks for the code, not the
/// password.
#[test]
fn removing_a_passkey_with_two_factor_asks_for_the_code() {
    with_config("sign-in-passkey-code", || {
        let mut methods = with_passkeys(true, false, true, 2);
        methods.two_factor = gelabber_client::TwoFactor {
            available: true,
            since: Some("2026-12-10T12:00:00Z".parse().expect("time")),
            recovery_codes_left: 10,
        };
        let mut h = security_with(methods);
        h.query_all_by_label("Entfernen")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .expect("button")
            .click();
        h.run_steps(4);
        assert!(h.query_by_label("Passkey „MacBook“ entfernen?").is_some());
        assert!(h.query_by_label("Code aus der Authenticator-App").is_some());
        assert!(h.query_by_label("Aktuelles Passwort").is_none());
    });
}

/// Against the stand-in API: "Entfernen" asks for the password and sends
/// it; the server's `last_sign_in_method` is said in words, and once it
/// goes the row says so and the passkey is gone.
#[test]
fn removing_a_passkey_after_the_question() {
    use crate::app::testkit::{FakeApi, Reply, click_last, launcher, wait_for_label, workspace};
    use crate::screens::auth::tests::type_into;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _config = crate::platform::paths::testing::TempConfig::new("sign-in-passkey-remove");
    let tries = std::sync::Arc::new(AtomicUsize::new(0));
    let bodies: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> =
        std::sync::Arc::default();
    let (count, kept) = (tries.clone(), bodies.clone());
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(
            serde_json::to_value(with_passkeys(true, false, true, 2)).expect("json"),
        )),
        ("DELETE", at) if at == format!("/auth/passkeys/{MAC}") => {
            kept.lock().push(serde_json::from_str(body).expect("body"));
            Some(if count.fetch_add(1, Ordering::SeqCst) == 0 {
                Reply::error(409, "last_sign_in_method")
            } else {
                let mut left = with_passkeys(true, false, true, 2);
                left.passkeys.registered.remove(0);
                Reply::json(serde_json::to_value(left).expect("json"))
            })
        }
        _ => workspace(method, path),
    });
    let mut h = launcher(&api, "/settings/security");
    wait_for_label(&mut h, "MacBook");
    // MacBook's, the first.
    crate::app::testkit::click_node(&mut h, "Entfernen", |h| {
        h.query_all_by_label("Entfernen")
            .find(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .map(crate::app::testkit::id_of)
    });
    wait_for_label(&mut h, "Passkey „MacBook“ entfernen?");
    type_into(&mut h, "Aktuelles Passwort", "geheim");
    click_last(&mut h, egui::accesskit::Role::Button, "Entfernen");
    wait_for_label(&mut h, "Lege zuerst ein Passwort fest.");
    click_last(&mut h, egui::accesskit::Role::Button, "Entfernen");
    wait_for_label(&mut h, "Entfernt.");
    assert!(h.query_by_label("MacBook").is_none());
    assert!(h.query_by_label("YubiKey").is_some());
    let bodies = bodies.lock();
    assert_eq!(bodies.len(), 2);
    assert_eq!(bodies[0], serde_json::json!({"current_password": "geheim"}));
}

/// "Im Browser hinzufügen" opens the instance's Sicherheit with its
/// "Passkey hinzufügen"; back in the window the list is read again.
#[test]
fn adding_a_passkey_in_the_browser_reads_the_list_on_return() {
    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label, workspace};
    let _config = crate::platform::paths::testing::TempConfig::new("sign-in-passkey-add");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/auth/methods") => Some(Reply::json(
            serde_json::to_value(with_passkeys(true, false, true, 1)).expect("json"),
        )),
        _ => workspace(method, path),
    });
    let reads = || {
        api.seen
            .lock()
            .iter()
            .filter(|r| *r == "GET /auth/methods")
            .count()
    };
    let mut h = launcher(&api, "/settings/security");
    let opened: std::sync::Arc<parking_lot::Mutex<Vec<String>>> = std::sync::Arc::default();
    let seen = opened.clone();
    crate::screens::auth::oidc::set_opener(
        &h.ctx,
        std::sync::Arc::new(move |url: &str| {
            seen.lock().push(url.to_owned());
            Ok(())
        }),
    );
    wait_for_label(&mut h, "Im Browser hinzufügen");
    // Leaving and coming back without the browser reads nothing.
    h.input_mut().focused = false;
    h.run_steps(2);
    h.input_mut().focused = true;
    h.run_steps(4);
    assert_eq!(reads(), 1);
    crate::app::testkit::click_role(
        &mut h,
        egui::accesskit::Role::Button,
        "Im Browser hinzufügen",
    );
    assert_eq!(
        opened.lock().as_slice(),
        [format!("{}/settings/security?add_passkey=1", api.origin)]
    );
    h.input_mut().focused = false;
    h.run_steps(2);
    assert_eq!(reads(), 1);
    h.input_mut().focused = true;
    wait_for(&mut h, "the list read again", |_| reads() == 2);
}

/// GEL-175: each group of call sounds has its switch, which the main one
/// disables. GEL-911: one button per group plays its sounds in turn, even
/// then, but not at volume 0.
#[test]
fn the_call_sounds_have_a_switch_and_a_button_per_group() {
    use egui::accesskit::Role;
    with_config("call-sound-groups", || {
        let (mut h, _world, _client, call) = harness("/settings/sounds", settings_page("sounds"));
        h.set_size(vec2(1280.0, 900.0));
        h.run_steps(4);
        let groups = [
            "Kommen und Gehen",
            "Eigene Schalter",
            "Andere schalten stumm",
            "Live",
            "Zuschauer",
            "Push-to-Talk",
        ];
        let switch_disabled = |h: &H, label: &str| {
            h.get_by_role_and_label(Role::Switch, label)
                .accesskit_node()
                .is_disabled()
        };
        assert!(!groups.iter().any(|group| switch_disabled(&h, group)));
        h.get_by_role_and_label(Role::Switch, "Zuschauer").click();
        h.run_steps(4);
        let heard = super::prefs::get(&h.ctx).call_sound_groups;
        for group in SoundGroup::ALL {
            assert_eq!(heard.hears(group), group != SoundGroup::Viewers);
        }

        super::prefs::update(&h.ctx, |p| {
            p.call_sounds = false;
            p.call_sound_volume = 0.4;
        });
        h.run_steps(4);
        assert!(groups.iter().all(|group| switch_disabled(&h, group)));
        let volume = h.get_by_role_and_label(Role::Slider, "Lautstärke");
        assert_eq!(volume.accesskit_node().value().as_deref(), Some("40 %"));
        let play = "„Zuschauer“ abspielen";
        h.get_by_label(play).click();
        h.run_steps(2);
        let all: Vec<Sound> = SoundGroup::Viewers.sounds().collect();
        assert!(all.len() > 1);
        assert_eq!(call.previews(), all[..1], "one after another");
        // The kit's clock moves with its steps.
        for _ in 0..600 {
            h.step();
        }
        assert_eq!(call.previews(), all, "each once");

        super::prefs::update(&h.ctx, |p| p.call_sound_volume = 0.0);
        h.run_steps(4);
        assert!(is_disabled(&h, play));
    });
}

/// Takes `option` from the list `name`.
fn choose(h: &mut H, name: &str, option: &str) {
    use egui::accesskit::Role;
    h.get_by_role_and_label(Role::ComboBox, name).click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::ListBoxOption, option).click();
    h.run_steps(4);
}

/// GEL-215: lowering the Lives is off until someone asks for it, with its
/// strength in the same choice (GEL-911); the own voice comes with it, and
/// the call follows.
#[test]
fn lowering_the_lives_is_chosen_with_its_strength() {
    use egui::accesskit::Role;
    use gelabber_call::logic::DuckingStrength;
    const NAME: &str = "Live-Ton absenken, wenn jemand spricht";
    const OWN: &str = "Auch wenn du selbst sprichst";
    with_config("live-ducking", || {
        let (mut h, _world, _client, _call) = harness("/settings/media", settings_page("media"));
        h.set_size(vec2(1280.0, 3200.0));
        h.run_steps(4);
        let follows = |h: &H| {
            let settings = crate::screens::voice::sync::settings(&super::prefs::get(&h.ctx));
            (settings.live_ducking, settings.live_ducking_own)
        };
        assert_eq!(follows(&h), (None, false));
        assert!(h.query_by_role_and_label(Role::Switch, OWN).is_none());
        choose(&mut h, NAME, "Mittel");
        h.run_steps(30);
        assert_eq!(follows(&h), (Some(DuckingStrength::Medium), false));
        h.get_by_role_and_label(Role::Switch, OWN).click();
        h.run_steps(4);
        choose(&mut h, NAME, "Stark");
        assert_eq!(follows(&h), (Some(DuckingStrength::Strong), true));
        choose(&mut h, NAME, "Aus");
        assert_eq!(follows(&h).0, None);
    });
}

/// GEL-263: turning other programs down is offered where the system has
/// their volumes, is off until someone asks for it, and says when it cannot
/// work.
#[test]
fn turning_other_programs_down_is_offered_where_it_works() {
    use egui::accesskit::Role;
    use gelabber_call::logic::DuckingStrength;
    const NAME: &str = "Andere Programme leiser, wenn jemand spricht";
    const MISSING: &str = "Unter Linux nur mit PipeWire.";
    with_config("program-ducking", || {
        let (mut h, _world, _client, call) = harness("/settings/media", settings_page("media"));
        h.set_size(vec2(1280.0, 3200.0));
        h.run_steps(4);
        let follows = |h: &H| {
            let prefs = super::prefs::get(&h.ctx);
            crate::screens::voice::sync::settings(&prefs).program_ducking
        };
        let is = |h: &mut H, works| {
            let mut state = call.state();
            state.devices.program_volumes = works;
            call.set_state(state);
            h.run_steps(4);
        };
        is(&mut h, None);
        assert!(h.query_by_role_and_label(Role::ComboBox, NAME).is_none());
        is(&mut h, Some(false));
        let list = h.get_by_role_and_label(Role::ComboBox, NAME);
        assert!(list.accesskit_node().is_disabled());
        assert!(h.query_by_label(MISSING).is_some());

        is(&mut h, Some(true));
        assert!(h.query_by_label(MISSING).is_none());
        assert_eq!(follows(&h), None);
        choose(&mut h, NAME, "Mittel");
        assert_eq!(follows(&h), Some(DuckingStrength::Medium));
        choose(&mut h, NAME, "Stark");
        assert_eq!(follows(&h), Some(DuckingStrength::Strong));
    });
}

/// GEL-263: the system's sound as the echo's reference and the raw
/// microphone are offered on Windows only, off until someone asks for them,
/// and say when they do not work.
#[test]
fn the_systems_sound_processing_is_chosen_on_windows() {
    use egui::accesskit::Role;
    const ECHO: &str = "Echo von Spielen und Musik entfernen";
    const RAW: &str = "System-Tonverarbeitung umgehen";
    const NO_ECHO: &str = "Ton anderer Programme gerade nicht lesbar.";
    const NO_RAW: &str = "Für dieses Mikrofon nicht verfügbar.";
    with_config("system-sound", || {
        let (mut h, _world, _client, call) = harness("/settings/media", settings_page("media"));
        h.set_size(vec2(1280.0, 3200.0));
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, "Weitere Filter")
            .click();
        h.run_steps(20);
        let is = |h: &mut H, change: &dyn Fn(&mut gelabber_call::CallState)| {
            let mut state = call.state();
            change(&mut state);
            call.set_state(state);
            h.run_steps(4);
        };
        let chosen = |h: &H| {
            let prefs = super::prefs::get(&h.ctx);
            let settings = crate::screens::voice::sync::settings(&prefs);
            (settings.system_echo, settings.raw_microphone)
        };
        let press = |h: &mut H, name: &str| {
            h.get_by_role_and_label(Role::Switch, name).click();
            h.run_steps(4);
        };
        let disabled = |h: &H, name: &str| {
            let switch = h.get_by_role_and_label(Role::Switch, name);
            switch.accesskit_node().is_disabled()
        };
        is(&mut h, &|s| s.devices.raw_inputs = None);
        assert!(h.query_by_role_and_label(Role::Switch, ECHO).is_none());
        assert!(h.query_by_role_and_label(Role::Switch, RAW).is_none());

        // Windows, whose own microphone has no raw mode.
        is(&mut h, &|s| {
            s.devices.raw_inputs = Some(vec!["headset".into()]);
        });
        assert_eq!(chosen(&h), (false, false));
        press(&mut h, ECHO);
        assert_eq!(chosen(&h), (true, false));
        assert!(h.query_by_label(NO_ECHO).is_none());
        is(&mut h, &|s| s.system_echo_failed = true);
        assert!(h.query_by_label(NO_ECHO).is_some());
        assert!(disabled(&h, RAW) && h.query_by_label(NO_RAW).is_some());

        super::prefs::update(&h.ctx, |p| {
            p.audio_input_id = "headset".into();
            p.echo_cancellation = false;
        });
        h.run_steps(4);
        assert!(disabled(&h, ECHO) && h.query_by_label(NO_ECHO).is_none());
        assert!(h.query_by_label(NO_RAW).is_none());
        press(&mut h, RAW);
        assert_eq!(chosen(&h), (true, true));
        // The system refused it when the microphone opened.
        is(&mut h, &|s| s.raw_microphone_failed = true);
        assert!(h.query_by_label(NO_RAW).is_some() && !disabled(&h, RAW));
    });
}

/// GEL-222: new Lives wait for a click until someone asks for them; the
/// call follows the switch.
#[test]
fn watching_new_lives_is_switched_on_under_the_lives() {
    with_config("auto-watch", || {
        let (mut h, _world, _client, _call) = harness("/settings/media", settings_page("media"));
        h.set_size(vec2(1280.0, 3200.0));
        h.run_steps(4);
        let follows = |h: &H| {
            let prefs = super::prefs::get(&h.ctx);
            crate::screens::voice::sync::settings(&prefs).auto_watch_lives
        };
        assert!(!follows(&h));
        h.get_by_role_and_label(
            egui::accesskit::Role::Switch,
            "Neue Lives automatisch ansehen",
        )
        .click();
        h.run_steps(4);
        assert!(follows(&h));
    });
}

/// GEL-194: "Räumlicher Klang" is off until someone asks for it; the call
/// follows it.
#[test]
fn spatial_audio_is_switched_on_under_the_output() {
    with_config("spatial-audio", || {
        let (mut h, _world, _client, _call) = harness("/settings/media", settings_page("media"));
        h.set_size(vec2(1280.0, 3200.0));
        h.run_steps(4);
        let follows = |h: &H| {
            let prefs = super::prefs::get(&h.ctx);
            crate::screens::voice::sync::settings(&prefs).spatial_audio
        };
        assert!(!follows(&h));
        h.get_by_role_and_label(egui::accesskit::Role::Switch, "Räumlicher Klang")
            .click();
        h.run_steps(4);
        assert!(follows(&h));
    });
}

/// GEL-109: the custom video limit says which values it takes once the
/// field is left, and keeps the stored limit until it holds one of them.
#[test]
fn the_custom_video_limit_says_which_values_it_takes() {
    with_config("video-upload-limit", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/media#video-limit", settings_page("media"));
        super::prefs::update(&h.ctx, |p| p.video_upload_limit = 10_000_000.0);
        h.run_steps(30);
        const NAME: &str = "Eigenes gemeinsames Video-Limit (Mbit/s)";
        const ERROR: &str = "0,5 bis 100 Mbit/s. Bis dahin gilt 10 Mbit/s.";
        let enter = |h: &mut H, text: &str| {
            h.get_by_label(NAME).focus();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.key_press(egui::Key::Backspace);
            if !text.is_empty() {
                h.get_by_label(NAME).type_text(text);
            }
            h.run_steps(2);
        };
        let stored = |h: &H| super::prefs::get(&h.ctx).video_upload_limit;

        // Typing "0" on the way to "0.5" is no error yet.
        enter(&mut h, "0");
        assert!(h.query_by_label(ERROR).is_none());
        for text in ["", "0", "0.4", "101"] {
            enter(&mut h, text);
            h.key_press(egui::Key::Enter);
            h.run_steps(3);
            assert_eq!(
                h.get_by_label(ERROR).accesskit_node().role(),
                egui::accesskit::Role::Alert,
                "{text:?}"
            );
            assert_eq!(stored(&h), 10_000_000.0, "{text:?}");
        }
        enter(&mut h, "2.5");
        h.run_steps(3);
        assert!(h.query_by_label(ERROR).is_none());
        assert!(h.query_by_label_contains("Bis dahin gilt").is_none());
        assert_eq!(stored(&h), 2_500_000.0);

        // Left once, the field says nothing while it is typed in again:
        // "0" on the way to "0.5" is no error yet.
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(h.ctx.memory(|m| m.focused()).is_none());
        enter(&mut h, "0");
        h.run_steps(3);
        assert!(h.query_by_label_contains("Bis dahin gilt").is_none());
        assert_eq!(stored(&h), 2_500_000.0);
    });
}

#[test]
fn the_video_settings_choose_how_video_is_encoded() {
    use egui::accesskit::Role;
    use gelabber_call::logic::{HardwareVideo, PreferredCodec};
    with_config("video-trouble", || {
        let (mut h, _world, _client, call) = harness("/settings/media", settings_page("media"));
        h.run_steps(3);
        const SOFTWARE: &str = "Video ohne Grafikkarte kodieren";
        assert!(h.query_by_role_and_label(Role::Switch, SOFTWARE).is_none());
        h.get_by_role_and_label(Role::Button, "Fehlerbehebung")
            .click_accesskit();
        h.run_steps(4);
        h.get_by_role_and_label(Role::Switch, SOFTWARE)
            .click_accesskit();
        h.run_steps(3);
        assert!(super::prefs::get(&h.ctx).video.software);

        let encoders = |h264_software| HardwareVideo {
            h264: true,
            h264_software,
            ..HardwareVideo::default()
        };
        let state = |h264_software, room: &str| {
            let mut state = gelabber_call::CallState {
                channel: Some(uuid::Uuid::from_u128(1)),
                ..Default::default()
            };
            state.devices.encoders = Some(encoders(h264_software));
            call.set_state(state);
            call.set_video_caps(gelabber_call::diagnostics::VideoCaps {
                room_codecs: Some(vec![room.to_owned()]),
                ..Default::default()
            });
        };
        let note = "H.264 geht in diesem Anruf nicht.";
        super::prefs::update(&h.ctx, |p| p.video.preferred = PreferredCodec::H264);
        state(false, "video/vp9");
        h.run_steps(3);
        assert!(painted(&h, "Automatisch"));
        assert!(!painted(&h, "H.264"), "neither offered nor noted");
        state(true, "video/vp9");
        h.run_steps(3);
        assert!(painted(&h, note));
        state(true, "video/h264");
        h.run_steps(3);
        assert!(painted(&h, "H.264"));
        assert!(!painted(&h, note));
    });
}

#[test]
fn resetting_audio_and_video_asks_first() {
    use egui::accesskit::Role;
    with_config("media-reset", || {
        let (mut h, world, _client, _call) = harness("/settings/media", settings_page("media"));
        super::prefs::update(&h.ctx, |p| {
            p.input_gain = 1.5;
            p.video.software = true;
            p.audio_input_id = "mic".into();
        });
        h.run_steps(3);
        h.get_by_role_and_label(Role::Button, "Fehlerbehebung")
            .click_accesskit();
        h.run_steps(4);
        let ask = |h: &mut H| {
            h.get_by_role_and_label(Role::Button, "Zurücksetzen")
                .click_accesskit();
            h.run_steps(3);
            let question = super::controls::question_for_test(&h.ctx).expect("a question");
            assert_eq!(question.title, "Audio und Video zurücksetzen?");
            assert_eq!(super::prefs::get(&h.ctx).input_gain, 1.5);
        };
        ask(&mut h);
        super::controls::answer_for_test(&h.ctx, "media-reset", false);
        h.run_steps(3);
        assert_eq!(super::prefs::get(&h.ctx).input_gain, 1.5);
        ask(&mut h);
        super::controls::answer_for_test(&h.ctx, "media-reset", true);
        h.run_steps(3);
        let p = super::prefs::get(&h.ctx);
        assert_eq!((p.input_gain, p.video.software), (1.0, false));
        assert_eq!(p.audio_input_id, "mic");
        assert_eq!(
            world.borrow().toasts.texts(),
            ["Audio- und Videoeinstellungen zurückgesetzt."]
        );
    });
}

/// GEL-109: only new values must fall in the range. A limit stored before
/// it keeps applying, and the field showing it, left untouched, is no error.
#[test]
fn a_stored_video_limit_outside_the_range_keeps_applying() {
    with_config("video-upload-limit-stored", || {
        let (mut h, _world, _client, _call) =
            harness("/settings/media#video-limit", settings_page("media"));
        const NAME: &str = "Eigenes gemeinsames Video-Limit (Mbit/s)";
        for limit in [200_000_000.0, 200_000.0] {
            super::prefs::update(&h.ctx, |p| p.video_upload_limit = limit);
            h.run_steps(30);
            h.get_by_label(NAME).focus();
            h.run_steps(2);
            assert!(h.ctx.memory(|m| m.focused()).is_some(), "{limit}");
            h.key_press(egui::Key::Enter);
            h.run_steps(3);
            assert!(h.ctx.memory(|m| m.focused()).is_none(), "{limit}");
            assert!(
                h.query_by_label_contains("Bis dahin gilt").is_none(),
                "{limit}"
            );
            assert_eq!(super::prefs::get(&h.ctx).video_upload_limit, limit);
        }
    });
}
