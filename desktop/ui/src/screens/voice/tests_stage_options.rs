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
use crate::screens::settings::prefs;
use crate::screens::voice::{page, session, stage};

const OPTIONS: &str = "Bühne anpassen";
const OWN: &str = "Eigenes Bild ausblenden";
const ONLY: &str = "Nur Personen mit Bild";
const FULL: &str = "Bühne im Vollbild";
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
        page::draw(ui, app, &room, rect);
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
    click(h, Role::Button, label);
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
    let note = h.get_by_label("Im Raum · Kamera ausgeblendet").rect();
    assert!(note.width() > 50.0 && note.top() > 400.0, "under the stage");
    // The call hears of it, for the media server to stop sending it.
    assert!(call.volumes()[&JONAS].camera_hidden);
    // The camera still runs, for everyone else.
    let room = session::build(&state(), &call.state(), SERVER, SOFA).expect("room");
    assert_eq!(
        page::facts(&room).as_deref(),
        Some("3 im Kanal · 2 Kameras")
    );

    in_jonas_menu(&mut h, "Kamera einblenden");
    assert_eq!(pictures(&h), 2);
    assert!(!call.volumes()[&JONAS].camera_hidden);
    // "Zurücksetzen" shows it again as well.
    in_jonas_menu(&mut h, "Kamera ausblenden");
    in_jonas_menu(&mut h, "Zurücksetzen");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(pictures(&h), 2);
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
    assert!(
        h.query_by_role_and_label(Role::MenuItem, FULL).is_none(),
        "no picture to fill the screen"
    );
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

#[test]
fn the_stage_fills_the_screen_until_esc_or_the_last_picture() {
    let _config = TempConfig::new("stage-fullscreen");
    let (mut h, call) = sofa();
    let sofa = (SERVER, SOFA);
    // From Fokus, where one picture is large: full screen shows the grid.
    stage::choose_view(&h.ctx, sofa, stage::View::Fokus);
    h.run_steps(4);
    let enter = |h: &mut H| {
        click(h, Role::Button, OPTIONS);
        click(h, Role::MenuItem, FULL);
        assert!(page::stage_fullscreen(&h.ctx));
    };
    enter(&mut h);
    let widths: Vec<f32> = h
        .query_all_by_role_and_label(Role::Button, texts::tile_fullscreen())
        .map(|n| n.rect().right())
        .collect();
    assert_eq!(widths.len(), 2);
    assert!(
        widths.iter().any(|right| *right < 660.0) && widths.iter().any(|right| *right > 1200.0),
        "side by side over the whole window: {widths:?}"
    );
    assert!(!says(&h, OPTIONS), "the page is covered");
    // K is not Kino's here.
    h.key_press(egui::Key::K);
    h.run_steps(4);
    assert!(!stage::kino(&h.ctx));

    // A picture's large view comes back to the stage.
    let jonas = stage::PicId {
        user: JONAS,
        kind: stage::Kind::Camera,
    };
    page::open_fullscreen(&h.ctx, jonas);
    h.run_steps(4);
    assert_eq!(page::large_view(&h.ctx), Some(jonas));
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(page::stage_fullscreen(&h.ctx));

    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert!(!page::fullscreen_open(&h.ctx));
    assert_eq!(
        stage::choices(&h.ctx, sofa, Some(sofa)).view,
        Some(stage::View::Fokus)
    );
    assert_eq!(
        super::drawn::focused(&h).as_deref(),
        Some(OPTIONS),
        "the focus is back on the menu"
    );

    enter(&mut h);
    click(&mut h, Role::Button, texts::tile_exit_fullscreen());
    assert!(!page::fullscreen_open(&h.ctx));
    enter(&mut h);
    let mut now = call.state();
    now.camera = false;
    now.participants[0].camera = None;
    now.participants[1].camera = None;
    call.set_state(now);
    h.run_steps(4);
    assert!(!page::fullscreen_open(&h.ctx), "nothing is left to fill it");
    assert!(says(&h, "Optionen für Mira"));
    assert_eq!(call.state().participants[2].user, MIRA);
}

/// GEL-194: the call hears where the stage shows its people; the row under
/// the pictures is no place.
#[test]
fn voices_play_from_where_the_stage_shows_their_people() {
    let _config = TempConfig::new("stage-places");
    let (mut h, call) = sofa();
    let places = |h: &mut H| {
        h.run_steps(4);
        let places = call.voice_places();
        [JONAS, MIRA].map(|user| places.get(&user).copied())
    };
    assert_eq!(places(&mut h), [Some(0.3), None]);

    let mut now = call.state();
    now.participants[1].camera = None;
    now.participants[2].camera = Some(VideoKey(3));
    call.set_state(now);
    assert_eq!(places(&mut h), [None, Some(0.3)]);

    // In Fokus the picture in front is in the middle.
    stage::choose_view(&h.ctx, (SERVER, SOFA), stage::View::Fokus);
    let mira = stage::PicId {
        user: MIRA,
        kind: stage::Kind::Camera,
    };
    stage::pin(&h.ctx, (SERVER, SOFA), Some(mira));
    let [jonas, mira] = places(&mut h);
    assert!(jonas.is_some() && mira.is_none(), "{jonas:?}, {mira:?}");

    // Without pictures everyone has a tile: two over one.
    let mut now = call.state();
    now.camera = false;
    now.participants[0].camera = None;
    now.participants[2].camera = None;
    call.set_state(now);
    assert_eq!(places(&mut h), [Some(0.3), None]);
}
