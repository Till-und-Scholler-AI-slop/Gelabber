use egui::accesskit::{Role, Toggled};
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::diagnostics::Picture as Figures;
use gelabber_call::{Call, CallState, LiveSound, MicStatus, VideoKey};

use super::drawn::{H, bar, harness, in_sofa, offline, picture};
use super::{JONAS, LENA, SERVER, SOFA, joined, state};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::session::Picture;
use crate::screens::voice::stage::Kind;
use crate::screens::voice::video::tests::solid;
use crate::screens::voice::{call_bar, session, tile};

const DETAILS: &str = "Technische Angaben";
const OPTIONS: &str = "Bildoptionen";

fn figures(bitrate_bps: Option<f64>) -> Figures {
    Figures {
        width: Some(1280),
        height: Some(720),
        fps: Some(29.97),
        codec: Some("VP9".into()),
        bitrate_bps,
    }
}

fn measure(call: &Call, key: VideoKey, figures: Figures) {
    let mut now = call.state();
    now.pictures.insert(key, figures);
    call.set_state(now);
}

fn drawn(pic: Picture, width: f32, place: tile::Place, now: CallState) -> (H, Call) {
    let (client, call) = offline();
    call.set_state(now);
    call.show_frame(pic.key.expect("a picture"), solid(64, 36, 200, 128, 128, 1));
    let mut h = harness(client, call.clone(), move |ui, app| {
        let rect = Rect::from_min_size(pos2(40.0, 40.0), vec2(width, width * 9.0 / 16.0));
        tile::picture(ui, app, rect, &pic, None, place, false, true, 1.0, Some(0));
    });
    h.run_steps(4);
    (h, call)
}

fn camera(user: uuid::Uuid, own: bool) -> Picture {
    picture(user, Kind::Camera, "Kamera", own)
}

fn line(h: &H) -> Option<String> {
    let label = h.query_by_label_contains("Technische Angaben: ")?;
    label.accesskit_node().value()
}

#[test]
fn the_own_cameras_menu_switches_the_details_on_this_device() {
    let _config = TempConfig::new("picture-stats-own");
    let key = VideoKey::camera(LENA);
    let place = tile::Place::Grid;
    let (mut h, call) = drawn(camera(LENA, true), 640.0, place, in_sofa(MicStatus::Live));
    measure(&call, key, figures(Some(2_430_000.0)));
    h.run_steps(2);
    assert_eq!(line(&h), None);
    assert!(!call.pictures_watched(), "nothing is read for nobody");

    h.get_by_label(OPTIONS).click();
    h.run_steps(4);
    let switch = |h: &H| {
        h.get_by_role_and_label(Role::CheckBox, DETAILS)
            .accesskit_node()
            .toggled()
    };
    assert_eq!(switch(&h), Some(Toggled::False));
    assert!(
        h.query_by_label("Bildqualität").is_none(),
        "the sender's own"
    );
    h.get_by_role_and_label(Role::CheckBox, DETAILS).click();
    h.run_steps(4);
    assert_eq!(switch(&h), Some(Toggled::True));
    assert!(prefs::get(&h.ctx).picture_stats);
    let words = "Technische Angaben: 1280×720 · 30 fps · VP9 · 2,4 Mbit/s";
    assert_eq!(line(&h).as_deref(), Some(words));
    assert!(call.pictures_watched());

    h.get_by_role_and_label(Role::CheckBox, DETAILS).click();
    h.run_steps(4);
    assert_eq!(line(&h), None);
}

#[test]
fn a_watched_lives_menu_has_the_details_too() {
    let _config = TempConfig::new("picture-stats-watched");
    let mut live = picture(JONAS, Kind::Live, "Jonas", false);
    live.watching = true;
    let place = tile::Place::Focus;
    let (mut h, call) = drawn(live, 640.0, place, in_sofa(MicStatus::Live));
    h.get_by_label("Ton und Bild").click();
    h.run_steps(4);
    h.get_by_label("Bildqualität");
    h.get_by_role_and_label(Role::CheckBox, DETAILS).click();
    h.run_steps(4);
    assert_eq!(
        line(&h).as_deref(),
        Some("Technische Angaben: Wird gemessen …")
    );
    let unrated = Figures {
        codec: None,
        ..figures(None)
    };
    measure(&call, VideoKey::live(JONAS), unrated);
    h.run_steps(2);
    let words = "Technische Angaben: 1280×720 · 30 fps";
    assert_eq!(line(&h).as_deref(), Some(words));
}

#[test]
fn small_pictures_have_no_details() {
    use tile::Place;
    let _config = TempConfig::new("picture-stats-small");
    for (width, place, shown) in [
        (640.0, Place::Grid, true),
        (300.0, Place::Grid, false),
        (300.0, Place::Focus, true),
        (640.0, Place::Strip, false),
        (640.0, Place::Float, false),
    ] {
        let now = in_sofa(MicStatus::Live);
        let (mut h, _) = drawn(camera(JONAS, false), width, place, now);
        prefs::update(&h.ctx, |p| p.picture_stats = true);
        h.run_steps(2);
        assert_eq!(line(&h).is_some(), shown, "{place:?} {width}");
        let menu = h.query_by_label(OPTIONS).is_some();
        assert_eq!(menu, !matches!(place, Place::Strip | Place::Float));
    }
}

#[test]
fn the_details_cover_neither_tag_nor_button() {
    let _config = TempConfig::new("picture-stats-place");
    for width in [944.0, 480.0, 300.0] {
        let mut now = in_sofa(MicStatus::Live);
        now.live_sound = LiveSound::Sharing;
        let live = picture(LENA, Kind::Live, "Lena", true);
        let (mut h, call) = drawn(live, width, tile::Place::Focus, now);
        prefs::update(&h.ctx, |p| p.picture_stats = true);
        measure(&call, VideoKey::live(LENA), figures(Some(2_430_000.0)));
        h.run_steps(2);
        let at = h.get_by_label_contains("Technische Angaben: ").rect();
        for other in ["Ton wird mitgesendet", OPTIONS, "Vollbild"] {
            let other_at = h.get_by_label(other).rect();
            assert!(!at.intersects(other_at), "{other} at {width}");
        }
    }
}

#[test]
fn the_live_menu_has_the_quality_of_the_settings() {
    let _config = TempConfig::new("live-menu-quality");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, bar);
    h.run_steps(4);
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Heading, "Qualität");
    for (field, choice) in [("Auflösung", "720p"), ("Bildrate", "60 FPS")] {
        h.get_by_role_and_label(Role::ComboBox, field).click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::ListBoxOption, choice).click();
        h.run_steps(4);
    }
    assert_eq!(prefs::get(&h.ctx).screen_profile, "720p60");
    assert!(
        h.query_by_label("Das gesendete Bild wird gemessen …")
            .is_none()
    );
}

#[test]
fn the_own_lives_list_says_what_is_sent() {
    let _config = TempConfig::new("live-sending");
    let key = VideoKey::live(LENA);
    let open = |watched: bool| {
        let mut now = joined();
        now.live = true;
        let own = now.participants.iter_mut().find(|p| p.user == LENA);
        own.expect("the own seat").live = Some(key);
        let mut s = state();
        s.live.insert(SERVER, [(SOFA, vec![LENA])].into());
        if watched {
            let watchers = [(JONAS, vec![LENA])].into();
            s.watches.insert(SERVER, [(SOFA, watchers)].into());
        }
        let room = session::build(&s, &now, SERVER, SOFA).expect("room");
        let (client, call) = offline();
        call.set_state(now);
        let mut h = harness(client, call.clone(), bar);
        h.ctx
            .data_mut(|d| d.insert_temp(call_bar::test_room_id(), room));
        h.run_steps(4);
        h.get_by_label("Live gehen").click();
        h.run_steps(4);
        (h, call)
    };
    let says = |h: &mut H, words: &str| {
        h.run_steps(2);
        assert!(h.query_by_label(words).is_some(), "{words}");
    };

    let (mut h, call) = open(true);
    assert!(call.pictures_watched());
    says(&mut h, "Das gesendete Bild wird gemessen …");
    measure(&call, key, figures(None));
    says(&mut h, "Das gesendete Bild wird gemessen …");
    measure(&call, key, figures(Some(2_430_000.0)));
    says(&mut h, "Sendet 1280×720 · 30 fps");
    measure(&call, key, figures(Some(0.0)));
    says(&mut h, "Sendet gerade kein Bild");
    let mut now = call.state();
    now.live_quality_waits = true;
    call.set_state(now);
    says(&mut h, "Gilt ab dem nächsten Live.");

    let (mut h, call) = open(false);
    says(&mut h, "Niemand empfängt das Live");
    measure(&call, key, figures(Some(2_430_000.0)));
    says(&mut h, "Sendet 1280×720 · 30 fps · niemand empfängt es");
}

#[test]
fn a_low_window_scrolls_the_live_menu_to_the_quality() {
    let _config = TempConfig::new("live-menu-low");
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let mut h = harness(client, call, |ui, app| {
        let at = Rect::from_min_size(pos2(0.0, 304.0), vec2(1000.0, 56.0));
        call_bar::show(ui, app, at);
    });
    h.set_size(vec2(1000.0, 360.0));
    h.run_steps(4);
    h.get_by_label("Live gehen").click();
    h.run_steps(4);
    let bottom = |h: &H| {
        let field = h.get_by_role_and_label(Role::ComboBox, "Bildrate");
        field.rect().bottom()
    };
    assert!(bottom(&h) > 360.0);
    h.hover_at(h.get_by_label("Text scharf halten").rect().center());
    h.run_steps(2);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run_steps(30);
    assert!(bottom(&h) <= 352.0, "{}", bottom(&h));
}
