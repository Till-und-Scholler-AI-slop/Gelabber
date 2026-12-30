use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::diagnostics::Picture as Figures;
use gelabber_call::{Call, CallState, LiveSound, MicStatus, VideoKey};

use super::drawn::{H, harness, in_sofa, offline, picture};
use super::{JONAS, LENA, joined};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::session::Picture;
use crate::screens::voice::stage::Kind;
use crate::screens::voice::video::tests::solid;
use crate::screens::voice::{live_menu, tile};

const OPTIONS: &str = "Weitere Aktionen";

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
        super::show_picture(ui, app, rect, &pic, None, place, Some(0));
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
fn the_setting_shows_the_details_on_this_device() {
    let _config = TempConfig::new("picture-stats-own");
    let key = VideoKey::camera(LENA);
    let place = tile::Place::Wall;
    let (mut h, call) = drawn(camera(LENA, true), 640.0, place, in_sofa(MicStatus::Live));
    measure(&call, key, figures(Some(2_430_000.0)));
    h.run_steps(2);
    assert_eq!(line(&h), None);
    assert!(!call.pictures_watched(), "nothing is read for nobody");

    prefs::update(&h.ctx, |p| p.picture_stats = true);
    h.run_steps(4);
    let words = "Technische Angaben: 1280×720 · 30 fps · VP9 · 2,4 Mbit/s";
    assert_eq!(line(&h).as_deref(), Some(words));
    assert!(call.pictures_watched());

    prefs::update(&h.ctx, |p| p.picture_stats = false);
    h.run_steps(4);
    assert_eq!(line(&h), None);
}

#[test]
fn a_watched_live_has_the_details_too() {
    let _config = TempConfig::new("picture-stats-watched");
    let mut live = picture(JONAS, Kind::Live, "Jonas", false);
    live.watching = true;
    let place = tile::Place::Wall;
    let (mut h, call) = drawn(live, 640.0, place, in_sofa(MicStatus::Live));
    prefs::update(&h.ctx, |p| p.picture_stats = true);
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
        (640.0, Place::Wall, true),
        (300.0, Place::Wall, true),
        (640.0, Place::Stage, false),
        (160.0, Place::Stage, false),
        (640.0, Place::Float, false),
    ] {
        let now = in_sofa(MicStatus::Live);
        let (mut h, _) = drawn(camera(JONAS, false), width, place, now);
        prefs::update(&h.ctx, |p| p.picture_stats = true);
        h.run_steps(2);
        assert_eq!(line(&h).is_some(), shown, "{place:?} {width}");
        // They are switched on at every size.
        h.get_by_label(OPTIONS);
    }
}

#[test]
fn the_details_cover_neither_tag_nor_button() {
    let _config = TempConfig::new("picture-stats-place");
    for width in [944.0, 480.0, 300.0] {
        let mut now = in_sofa(MicStatus::Live);
        now.live_sound = LiveSound::Sharing;
        let live = picture(LENA, Kind::Live, "Lena", true);
        let (mut h, call) = drawn(live, width, tile::Place::Wall, now);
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

/// The Live menu's second level, on its own.
fn live_quality(own: Option<(VideoKey, usize)>) -> (H, Call) {
    let (client, call) = offline();
    let mut now = joined();
    now.live = own.is_some();
    call.set_state(now);
    let mut h = harness(client, call.clone(), move |ui, app| {
        let id = egui::Id::unique("test-live-quality");
        let level = ui.data(|d| d.get_temp(id)).unwrap_or(live_menu::MAIN);
        let at = Rect::from_min_size(pos2(40.0, 40.0), vec2(280.0, 600.0));
        let mut menu = ui.new_child(egui::UiBuilder::new().max_rect(at));
        if let Some(live_menu::Next::Level(next)) =
            live_menu::show(&mut menu, app.call, level, true, own)
        {
            ui.data_mut(|d| d.insert_temp(id, next));
        }
    });
    h.run_steps(4);
    h.get_by_label("Qualität").click();
    h.run_steps(4);
    (h, call)
}

#[test]
fn the_live_menu_has_the_quality_of_the_settings() {
    let _config = TempConfig::new("live-menu-quality");
    let (mut h, _call) = live_quality(None);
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
    // The way back stands on top.
    h.get_by_label("Qualität").click();
    h.run_steps(4);
    h.get_by_label("Ton mitsenden");
}

#[test]
fn the_own_lives_quality_says_what_is_sent() {
    let _config = TempConfig::new("live-sending");
    let key = VideoKey::live(LENA);
    let says = |h: &mut H, words: &str| {
        h.run_steps(2);
        assert!(h.query_by_label(words).is_some(), "{words}");
    };

    let (mut h, call) = live_quality(Some((key, 1)));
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

    let (mut h, call) = live_quality(Some((key, 0)));
    says(&mut h, "Niemand empfängt das Live");
    measure(&call, key, figures(Some(2_430_000.0)));
    says(&mut h, "Sendet 1280×720 · 30 fps · niemand empfängt es");
}
