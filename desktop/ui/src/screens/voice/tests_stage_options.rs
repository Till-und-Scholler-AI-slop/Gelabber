//! GEL-180: what each person leaves out of the stage for themselves (a
//! camera, the own picture, the people without one), and the stage in full
//! screen, in egui_kittest over a call built by hand.

use egui::accesskit::{Role, Toggled};
use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, VideoKey};
use gelabber_i18n::voice as texts;

use super::drawn::{H, harness, offline};
use super::{JONAS, MIRA, SERVER, SOFA, joined, state};
use crate::platform::paths::testing::TempConfig;
use crate::screens::layout;
use crate::screens::settings::prefs;
use crate::screens::shell::overlays::person_card::{self, Who};
use crate::screens::voice::{fullscreen, page, session, stage};

const OPTIONS: &str = "Ansicht";
const OWN: &str = "Eigenes Bild ausblenden";
const ONLY: &str = "Nur Personen mit Bild";
const FULL: &str = "Vollbild";
const CAMERA_ON: &str = "Kamera an";

/// Lena's, Jonas' and, muted, Mira's call in Sofa, the first two with their
/// cameras on; the channel's page as 1280×800 has it.
fn sofa() -> (H, Call) {
    let mut now = joined();
    for person in &mut now.participants {
        person.speaking = false;
    }
    now.camera = true;
    now.participants[0].camera = Some(VideoKey(1));
    now.participants[1].camera = Some(VideoKey(2));
    let (client, call) = offline();
    call.set_state(now);
    let mut h = harness(client, call.clone(), |ui, app| {
        let room = session::build(&state(), &app.call.state(), SERVER, SOFA).expect("room");
        let rect = Rect::from_min_size(pos2(288.0, 0.0), vec2(992.0, 744.0));
        page::draw(ui, app, &room, rect, rect.right());
    });
    h.run_steps(4);
    (h, call)
}

/// The pictures on the stage: each has its button for the large view.
fn pictures(h: &H) -> usize {
    h.query_all_by_role_and_label(Role::Button, texts::tile_fullscreen())
        .count()
}

fn click(h: &mut H, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(6);
}

/// Jonas' menu, and `label` in it.
fn in_jonas_menu(h: &mut H, label: &str) {
    click(h, Role::Button, "Optionen für Jonas");
    click(h, Role::MenuItem, label);
}

fn says(h: &H, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn a_hidden_camera_leaves_its_owner_among_the_people_with_a_note() {
    let _config = TempConfig::new("stage-hidden-camera");
    let (mut h, call) = sofa();
    assert_eq!(pictures(&h), 2);
    in_jonas_menu(&mut h, "Kamera ausblenden");
    assert_eq!(pictures(&h), 1);
    let shown = h.get_by_label("Profil von Jonas").rect();
    assert!(shown.width() > 50.0, "the circle is back: {shown:?}");
    h.get_by_label("Jonas, Im Raum, Kamera ausgeblendet");
    // The call hears of it, for the media server to stop sending it.
    assert!(call.volumes()[&JONAS].camera_hidden);
    // The camera still runs, for everyone else.
    let room = session::build(&state(), &call.state(), SERVER, SOFA).expect("room");
    assert!(room.occupants.iter().any(|p| p.id == JONAS && p.camera));

    in_jonas_menu(&mut h, "Kamera einblenden");
    assert_eq!(pictures(&h), 2);
    assert!(!call.volumes()[&JONAS].camera_hidden);
}

/// A right click anywhere on someone, their face too, opens their menu.
#[test]
fn a_right_click_on_a_face_opens_the_persons_menu() {
    let _config = TempConfig::new("stage-right-click");
    let (mut h, _call) = sofa();
    let volume = "Mira: Lautstärke";
    assert!(!says(&h, volume));
    h.get_by_label("Profil von Mira").click_secondary();
    h.run_steps(6);
    assert!(says(&h, volume));
}

#[test]
fn the_own_picture_hides_and_the_stage_says_that_the_camera_sends() {
    let _config = TempConfig::new("stage-own-picture");
    let (mut h, call) = sofa();
    assert!(!says(&h, CAMERA_ON));
    click(&mut h, Role::Button, OPTIONS);
    click(&mut h, Role::MenuItemCheckBox, OWN);
    // The menu stays open to show what it did.
    let switch = h.get_by_role_and_label(Role::MenuItemCheckBox, OWN);
    assert_eq!(switch.accesskit_node().toggled(), Some(Toggled::True));
    assert_eq!(pictures(&h), 1);
    assert!(says(&h, CAMERA_ON));
    assert!(call.state().camera, "it still sends");
    assert!(prefs::get(&h.ctx).hide_own_picture);

    // As the only picture: the people's stage keeps the mark and the menu.
    let mut now = call.state();
    now.participants[1].camera = None;
    call.set_state(now);
    h.run_steps(4);
    assert_eq!(pictures(&h), 0);
    assert!(says(&h, CAMERA_ON));
    // People without pictures have the full screen too.
    h.get_by_role_and_label(Role::MenuItem, FULL);
    click(&mut h, Role::MenuItemCheckBox, OWN);
    assert_eq!(pictures(&h), 1);
}

#[test]
fn people_without_a_picture_are_left_out_and_counted() {
    let _config = TempConfig::new("stage-only-pictures");
    let (mut h, call) = sofa();
    let mira = "Optionen für Mira";
    assert!(says(&h, mira));
    click(&mut h, Role::Button, OPTIONS);
    click(&mut h, Role::MenuItemCheckBox, ONLY);
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!says(&h, mira));
    assert!(says(&h, "1 Person ohne Bild ausgeblendet"));
    // A hidden camera is no picture here; a Live is one.
    in_jonas_menu(&mut h, "Kamera ausblenden");
    assert!(says(&h, "2 Personen ohne Bild ausgeblendet"));
    let mut now = call.state();
    now.participants[2].live = Some(VideoKey(3));
    call.set_state(now);
    h.run_steps(4);
    assert!(says(&h, "1 Person ohne Bild ausgeblendet"));

    // With no picture at all the stage shows everyone.
    let mut now = call.state();
    now.camera = false;
    for person in &mut now.participants {
        person.camera = None;
        person.live = None;
    }
    call.set_state(now);
    h.run_steps(4);
    assert!(says(&h, mira) && says(&h, "Optionen für Jonas"));
    assert!(!says(&h, "1 Person ohne Bild ausgeblendet"));
}

/// The whole profile stands beside the page, not behind the full screen it
/// was asked for in.
#[test]
fn the_whole_profile_leaves_the_full_screen() {
    let _config = TempConfig::new("stage-fullscreen-profile");
    let (mut h, _call) = sofa();
    click(&mut h, Role::Button, OPTIONS);
    click(&mut h, Role::MenuItem, FULL);
    assert!(fullscreen::is_stage(&h.ctx));
    let who = Who {
        user: JONAS,
        server: Some(SERVER),
    };
    person_card::show_whole(&h.ctx, who);
    h.run_steps(4);
    assert!(!fullscreen::is_open(&h.ctx));
    assert_eq!(
        layout::asked(&h.ctx),
        Some(layout::Right::Person {
            server: Some(SERVER),
            user: JONAS,
        })
    );
    assert!(says(&h, OPTIONS), "the page is there again");
}

#[test]
fn the_stage_fills_the_screen_until_esc() {
    let _config = TempConfig::new("stage-fullscreen");
    let (mut h, call) = sofa();
    let enter = |h: &mut H| {
        click(h, Role::Button, OPTIONS);
        click(h, Role::MenuItem, FULL);
        assert!(fullscreen::is_stage(&h.ctx));
        h.run_steps(20);
    };
    enter(&mut h);
    let rights: Vec<f32> = h
        .query_all_by_role_and_label(Role::Button, texts::tile_fullscreen())
        .map(|n| n.rect().right())
        .collect();
    assert_eq!(rights.len(), 2);
    let screen = h.ctx.content_rect();
    let mut circles = ["Lena (du)", "Jonas"]
        .map(|name| h.get_by_role_and_label(Role::Button, name).rect())
        .to_vec();
    circles.push(h.get_by_label("Profil von Mira").rect());
    assert!(circles.iter().all(|r| screen.contains_rect(*r)));
    assert!(circles[0].left() < 288.0, "over the lists: {circles:?}");
    assert!(!says(&h, OPTIONS), "the page is covered");

    // A picture's full screen comes back to the stage.
    let jonas = stage::PicId {
        user: JONAS,
        kind: stage::Kind::Camera,
    };
    fullscreen::open(&h.ctx, jonas);
    h.run_steps(4);
    assert_eq!(fullscreen::picture(&h.ctx), Some(jonas));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(fullscreen::is_stage(&h.ctx));

    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!fullscreen::is_open(&h.ctx));
    assert_eq!(
        super::drawn::focused(&h).as_deref(),
        Some(OPTIONS),
        "the focus is back on the menu"
    );

    enter(&mut h);
    // The strip comes back with the pointer.
    assert!(!says(&h, texts::tile_exit_fullscreen()));
    h.hover_at(pos2(640.0, 400.0));
    h.run_steps(2);
    click(&mut h, Role::Button, texts::tile_exit_fullscreen());
    assert!(!fullscreen::is_open(&h.ctx));
    // People without pictures fill it as well.
    enter(&mut h);
    let mut now = call.state();
    now.camera = false;
    now.participants[0].camera = None;
    now.participants[1].camera = None;
    call.set_state(now);
    h.run_steps(20);
    assert!(fullscreen::is_stage(&h.ctx));
    assert_eq!(call.state().participants[2].user, MIRA);
    h.get_by_label("Profil von Mira");
}

/// F: the picture under the pointer, else the one on the wall, else the
/// whole stage; F again leaves. K does nothing any more.
#[test]
fn f_shows_what_is_looked_at_in_full_screen() {
    let _config = TempConfig::new("stage-f-key");
    let (mut h, _call) = sofa();
    let press = |h: &mut H, key| {
        h.key_press(key);
        h.run_steps(4);
    };
    press(&mut h, egui::Key::K);
    assert!(!fullscreen::is_open(&h.ctx));
    press(&mut h, egui::Key::F);
    assert!(fullscreen::is_stage(&h.ctx), "nothing is large yet");
    press(&mut h, egui::Key::F);
    assert!(!fullscreen::is_open(&h.ctx));
    let jonas = stage::PicId {
        user: JONAS,
        kind: stage::Kind::Camera,
    };
    h.run_steps(20);
    let at = h.get_by_role_and_label(Role::Button, "Jonas").rect();
    h.hover_at(at.center());
    h.run_steps(2);
    press(&mut h, egui::Key::F);
    assert_eq!(fullscreen::picture(&h.ctx), Some(jonas));
    press(&mut h, egui::Key::F);
    assert!(!fullscreen::is_open(&h.ctx));
    // The one on the wall, wherever the pointer is.
    h.hover_at(pos2(4.0, 4.0));
    stage::enlarge(&h.ctx, (SERVER, SOFA), Some(stage::Front::Picture(jonas)));
    h.run_steps(4);
    press(&mut h, egui::Key::F);
    assert_eq!(fullscreen::picture(&h.ctx), Some(jonas));
}

/// A press makes a camera large and a second one, after a while, puts it
/// back; two in a row show it in full screen.
#[test]
fn a_press_enlarges_and_two_fill_the_screen() {
    use crate::app::testkit::press_at;
    let _config = TempConfig::new("stage-press");
    let (mut h, _call) = sofa();
    let jonas = stage::PicId {
        user: JONAS,
        kind: stage::Kind::Camera,
    };
    let sofa = (SERVER, SOFA);
    let front = |h: &H| stage::choices(&h.ctx, sofa, Some(sofa)).front;
    let at = |h: &H| h.get_by_role_and_label(Role::Button, "Jonas").rect();
    h.run_steps(20);
    let small = at(&h);
    press_at(&mut h, small.center());
    assert_eq!(front(&h), Some(stage::Front::Picture(jonas)));
    h.run_steps(20);
    let large = at(&h);
    assert!(large.width() > small.width() * 1.3, "{small:?} {large:?}");
    press_at(&mut h, large.center());
    h.run_steps(20);
    assert_eq!(front(&h), None);
    assert_eq!(at(&h), small);
    assert!(!fullscreen::is_open(&h.ctx));
}

/// GEL-194: the call hears where the stage shows its people, whether with a
/// circle or a picture; whose camera is on the wall plays from there.
#[test]
fn voices_play_from_where_the_stage_shows_their_people() {
    let _config = TempConfig::new("stage-places");
    let (mut h, call) = sofa();
    let places = |h: &mut H| {
        h.run_steps(4);
        let places = call.voice_places();
        [JONAS, MIRA].map(|user| places.get(&user).copied().unwrap_or(0.0))
    };
    // Two over one: Jonas on the right, Mira in the middle under them (the
    // call keeps no place for the middle).
    let [jonas, mira] = places(&mut h);
    assert!(jonas > 0.1 && mira.abs() < 0.1, "{jonas} {mira}");
    let on = stage::PicId {
        user: JONAS,
        kind: stage::Kind::Camera,
    };
    stage::enlarge(&h.ctx, (SERVER, SOFA), Some(stage::Front::Picture(on)));
    let [jonas, mira] = places(&mut h);
    assert!(jonas.abs() < 0.05, "from the wall: {jonas}");
    assert!(mira > 0.0, "beside Lena in the row: {mira}");
}
