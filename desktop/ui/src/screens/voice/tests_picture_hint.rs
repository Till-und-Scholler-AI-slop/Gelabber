use egui::accesskit::Role;
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::live_causes::LiveHint;
use gelabber_call::{Call, MicStatus};

use super::drawn::{H, harness, in_sofa, offline, picture};
use super::{JONAS, LENA, SERVER, SOFA, joined, state};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::session::{self, Picture};
use crate::screens::voice::stage::Kind;
use crate::screens::voice::tile::{self, Place};

const CLOSE: &str = "Hinweis schließen";
const AT: egui::Pos2 = pos2(40.0, 300.0);

fn show(call: &Call, owner: uuid::Uuid, hints: &[LiveHint]) {
    let mut now = call.state();
    now.live_causes = Default::default();
    for hint in hints {
        now.live_causes.show(owner, *hint);
    }
    call.set_state(now);
}

fn drawn(pic: Picture, width: f32, place: Place) -> (H, Call) {
    let (client, call) = offline();
    call.set_state(in_sofa(MicStatus::Live));
    let person = session::build(&state(), &joined(), SERVER, SOFA)
        .expect("room")
        .person(pic.id.user)
        .cloned();
    let mut h = harness(client, call.clone(), move |ui, app| {
        let rect = Rect::from_min_size(AT, vec2(width, width * 9.0 / 16.0));
        let person = person.as_ref();
        tile::picture(
            ui,
            app,
            rect,
            &pic,
            person,
            place,
            false,
            true,
            1.0,
            Some(0),
        );
    });
    h.run_steps(4);
    (h, call)
}

fn own(width: f32, place: Place) -> (H, Call) {
    drawn(
        picture(LENA, Kind::Live, "Live von Lena", true),
        width,
        place,
    )
}

fn watched() -> Picture {
    let mut live = picture(JONAS, Kind::Live, "Live von Jonas", false);
    live.watching = true;
    live
}

fn said(h: &H) -> Option<String> {
    let status = h.query_by_role(Role::Status)?;
    status.accesskit_node().label()
}

fn press(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

#[test]
fn a_hint_comes_with_its_cause_and_can_be_closed() {
    let (mut h, call) = own(640.0, Place::Grid);
    assert_eq!(said(&h), None);
    show(&call, LENA, &[LiveHint::Cpu, LiveHint::Upload]);
    h.run_steps(2);
    assert_eq!(said(&h).as_deref(), Some("Dein Gerät kommt nicht mit"));
    press(&mut h, CLOSE);
    assert_eq!(said(&h).as_deref(), Some("Deine Leitung bremst das Live"));
    press(&mut h, CLOSE);
    assert_eq!(said(&h), None);
}

#[test]
fn a_slow_own_live_offers_less_quality_and_smooth() {
    let _config = TempConfig::new("picture-hint-own");
    let (mut h, call) = own(640.0, Place::Grid);
    prefs::update(&h.ctx, |p| p.screen_mode = "sharp".into());
    show(&call, LENA, &[LiveHint::Upload]);
    h.run_steps(2);
    let before = prefs::get(&h.ctx).screen_profile.clone();
    press(&mut h, "Qualität senken");
    h.get_by_role_and_label(Role::ComboBox, "Auflösung");
    assert_eq!(prefs::get(&h.ctx).screen_profile, before, "only opened");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(h.query_by_label("Auflösung").is_none());

    press(&mut h, "Flüssig statt scharf");
    assert_eq!(prefs::get(&h.ctx).screen_mode, "smooth");
    assert!(h.query_by_label("Flüssig statt scharf").is_none());
    assert!(said(&h).is_some(), "until the cause is gone");
}

#[test]
fn a_failed_encoder_offers_to_stay_in_software() {
    let _config = TempConfig::new("picture-hint-encoder");
    let (mut h, call) = own(640.0, Place::Grid);
    show(&call, LENA, &[LiveHint::Encoder]);
    h.run_steps(2);
    assert!(!prefs::get(&h.ctx).video.software);
    press(&mut h, "Video nur in Software kodieren");
    assert!(prefs::get(&h.ctx).video.software);
    assert_eq!(said(&h), None);
}

#[test]
fn a_viewer_learns_whose_side_it_is_on() {
    let (mut h, call) = drawn(watched(), 640.0, Place::Focus);
    for (hint, words) in [
        (
            LiveHint::OwnerUpload,
            "Die Leitung von Jonas bremst das Live",
        ),
        (LiveHint::OwnerCpu, "Das Gerät von Jonas kommt nicht mit"),
    ] {
        show(&call, JONAS, &[hint]);
        h.run_steps(2);
        assert_eq!(said(&h).as_deref(), Some(words));
        assert!(h.query_by_label("Bildqualität: Flüssig").is_none());
    }
    show(&call, JONAS, &[LiveHint::Download]);
    h.run_steps(2);
    let words = "Deine Verbindung bremst das Bild";
    assert_eq!(said(&h).as_deref(), Some(words));
    h.get_by_label("Bildqualität: Flüssig");

    let smooth = Picture {
        view_mode: Some(false),
        ..watched()
    };
    let (mut h, call) = drawn(smooth, 640.0, Place::Focus);
    show(&call, JONAS, &[LiveHint::Download]);
    h.run_steps(2);
    assert_eq!(said(&h).as_deref(), Some(words));
    assert!(h.query_by_label("Bildqualität: Flüssig").is_none());
}

#[test]
fn a_live_not_watched_has_no_hint() {
    let mut live = watched();
    live.watching = false;
    let (mut h, call) = drawn(live, 640.0, Place::Grid);
    show(&call, JONAS, &[LiveHint::OwnerUpload]);
    h.run_steps(2);
    assert_eq!(said(&h), None);
}

#[test]
fn a_hint_stays_inside_its_picture() {
    let _config = TempConfig::new("picture-hint-place");
    for (width, place, actions) in [
        (944.0, Place::KinoFocus, true),
        (640.0, Place::Grid, true),
        (320.0, Place::Focus, true),
        (240.0, Place::Float, false),
        (160.0, Place::Strip, false),
    ] {
        let (mut h, call) = own(width, place);
        prefs::update(&h.ctx, |p| p.screen_mode = "sharp".into());
        show(&call, LENA, &[LiveHint::Upload]);
        h.run_steps(2);
        let tile = Rect::from_min_size(AT, vec2(width, width * 9.0 / 16.0));
        let close = h.get_by_label(CLOSE).rect();
        let words = h.get_by_role(Role::Status).rect();
        assert!(tile.contains_rect(close), "{width}: {close:?}");
        assert!(tile.contains_rect(words), "{width}: {words:?}");
        for label in ["Qualität senken", "Flüssig statt scharf"] {
            let button = h.query_by_label(label).map(|b| b.rect());
            assert_eq!(button.is_some(), actions, "{width} {label}");
            assert!(button.is_none_or(|b| tile.contains_rect(b)), "{width}");
        }
    }
}
