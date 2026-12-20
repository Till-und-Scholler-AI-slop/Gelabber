//! GEL-218: zoom and pan inside a watched Live, in egui_kittest over a call
//! built by hand: the stage's picture in front and the large view. The
//! numbers are tested in `zoom.rs`, the own window in `window.rs`.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use gelabber_call::{Call, VideoKey};

use super::drawn::{H, harness, offline};
use super::{JONAS, LENA, MIRA, SERVER, SOFA, joined, state};
use crate::app::testkit::press_at;
use crate::platform::paths::testing::TempConfig;
use crate::screens::voice::stage::{self, Kind, PicId, View};
use crate::screens::voice::{page, session, video, zoom};

const LIVE: VideoKey = VideoKey(8);
const CAMERA: VideoKey = VideoKey(7);
const RESET: &str = "Ganze Ansicht";
const MIRAS: PicId = PicId {
    user: MIRA,
    kind: Kind::Live,
};

/// The room's page: Mira's Live, watched and in front, and Jonas' camera.
fn watching() -> (H, Call) {
    watching_on(744.0)
}

/// The same on a page this high.
fn watching_on(height: f32) -> (H, Call) {
    let mut now = joined();
    now.participants[1].camera = Some(CAMERA);
    now.participants[2].live = Some(LIVE);
    now.participants[2].watching = true;
    let (client, call) = offline();
    call.set_state(now);
    for key in [LIVE, CAMERA] {
        call.show_frame(key, video::tests::solid(64, 36, 128, 128, 128, 1));
    }
    let mut h = harness(client, call.clone(), move |ui, app| {
        let mut s = state();
        s.live.insert(SERVER, [(SOFA, vec![MIRA])].into());
        let room = session::build(&s, &app.call.state(), SERVER, SOFA).expect("room");
        let rect = Rect::from_min_size(pos2(288.0, 0.0), vec2(992.0, height));
        page::draw(ui, app, &room, rect);
    });
    h.run_steps(4);
    (h, call)
}

/// The middle of the Live in front.
fn live(h: &H) -> Pos2 {
    h.get_by_label("Mira — Live").rect().center()
}

/// One step of a mouse wheel at `at`.
fn wheel(h: &mut H, at: Pos2, up: f32, modifiers: Modifiers) {
    h.hover_at(at);
    h.run_steps(1);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, up),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers,
    });
    h.run_steps(2);
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(1);
}

fn drag(h: &mut H, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(1);
    button(h, from, true);
    for part in [0.5, 1.0] {
        h.hover_at(from.lerp(to, part));
        h.run_steps(1);
    }
    button(h, to, false);
    h.run_steps(1);
}

fn key(h: &mut H, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

fn says(h: &H, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn the_wheel_with_strg_zooms_the_live_in_front_and_the_label_shows_it_whole() {
    let _config = TempConfig::new("zoom-wheel");
    let (mut h, call) = watching();
    let at = live(&h);
    let asked = call.video_request(LIVE).expect("the tile asks");
    wheel(&mut h, at, 1.0, Modifiers::NONE);
    assert!(!says(&h, RESET), "the wheel alone does not zoom");
    for percent in ["125 %", "150 %"] {
        wheel(&mut h, at, 1.0, Modifiers::CTRL);
        assert!(says(&h, percent), "{percent}");
    }
    // The core shrinks the picture to the size asked for: twice the tile's
    // has the details the zoom shows.
    h.run_steps(60);
    let zoomed = call.video_request(LIVE).expect("the tile asks");
    assert_eq!((zoomed.0, zoomed.1), (asked.0 * 2, asked.1 * 2));
    h.get_by_label(RESET).click();
    h.run_steps(60);
    assert!(!says(&h, RESET) && !says(&h, "150 %"));
    assert_eq!(call.video_request(LIVE), Some(asked));
}

#[test]
fn a_drag_moves_the_zoomed_picture_up_to_its_edge() {
    let _config = TempConfig::new("zoom-drag");
    let (mut h, _call) = watching();
    let at = live(&h);
    let held = |h: &H| zoom::held(&h.ctx, MIRAS);
    drag(&mut h, at, at - vec2(60.0, 0.0));
    assert_eq!(held(&h), zoom::Zoom::WHOLE, "nothing to move at 100 %");
    for _ in 0..4 {
        wheel(&mut h, at, 1.0, Modifiers::CTRL);
    }
    let middle = held(&h);
    drag(&mut h, at, at - vec2(60.0, 0.0));
    let moved = held(&h);
    assert_ne!(moved, middle);
    drag(&mut h, at, at + vec2(60.0, 0.0));
    assert_eq!(held(&h).percent(), 200);
    // Far past the edge, then further: it stays at the edge.
    drag(&mut h, at, at - vec2(400.0, 0.0));
    drag(&mut h, at, at - vec2(400.0, 0.0));
    let edge = held(&h);
    assert_ne!(edge, moved);
    drag(&mut h, at, at - vec2(400.0, 0.0));
    assert_eq!(held(&h), edge);
}

#[test]
fn the_focused_live_takes_the_zooms_keys_and_leaves_the_others() {
    let _config = TempConfig::new("zoom-keys");
    let (mut h, _call) = watching();
    key(&mut h, Key::Plus);
    assert!(!says(&h, RESET), "the picture does not have the focus");
    let at = live(&h);
    press_at(&mut h, at);
    h.run_steps(2);
    for _ in 0..4 {
        key(&mut h, Key::Plus);
    }
    assert!(says(&h, "200 %"));
    key(&mut h, Key::Minus);
    assert!(says(&h, "175 %"));
    let before = zoom::held(&h.ctx, MIRAS);
    key(&mut h, Key::ArrowRight);
    assert_ne!(zoom::held(&h.ctx, MIRAS), before);
    key(&mut h, Key::ArrowLeft);
    assert!(h.get_by_label("Mira — Live").accesskit_node().is_focused());
    // With Strg they are the window's: its text size.
    h.key_press_modifiers(Modifiers::CTRL, Key::Plus);
    h.run_steps(2);
    assert!(says(&h, "175 %"));
    key(&mut h, Key::Num0);
    assert!(!says(&h, RESET));
    // K is still Kino's, where the zoom goes on.
    key(&mut h, Key::Plus);
    key(&mut h, Key::K);
    assert!(stage::kino(&h.ctx));
    h.run_steps(4);
    assert!(says(&h, "125 %"));
}

#[test]
fn the_zoom_stays_in_the_large_view_and_goes_with_the_picture_in_front() {
    let _config = TempConfig::new("zoom-reset");
    let (mut h, call) = watching();
    let at = live(&h);
    wheel(&mut h, at, 1.0, Modifiers::CTRL);
    page::open_fullscreen(&h.ctx, MIRAS);
    h.run_steps(3);
    let middle = h.ctx.content_rect().center();
    // The large view has the keyboard without a press.
    key(&mut h, Key::Plus);
    wheel(&mut h, middle, 1.0, Modifiers::CTRL);
    assert!(says(&h, "175 %"));
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert_eq!(page::large_view(&h.ctx), None);
    assert!(says(&h, "175 %"), "back on the stage");

    // Jonas' camera comes to the front, then the Live again.
    let jonas = PicId {
        user: JONAS,
        kind: Kind::Camera,
    };
    stage::pin(&h.ctx, (SERVER, SOFA), Some(jonas));
    h.run_steps(4);
    assert!(!says(&h, RESET));
    stage::pin(&h.ctx, (SERVER, SOFA), Some(MIRAS));
    h.run_steps(4);
    assert!(!says(&h, RESET), "it starts whole");

    // The Live ends, and the next one starts whole.
    let at = live(&h);
    wheel(&mut h, at, 1.0, Modifiers::CTRL);
    assert!(says(&h, RESET));
    let on = call.state();
    let mut off = on.clone();
    off.participants[2].live = None;
    call.set_state(off);
    h.run_steps(4);
    call.set_state(on);
    h.run_steps(4);
    assert!(!says(&h, RESET));
}

#[test]
fn only_someone_elses_live_in_front_can_be_zoomed() {
    let _config = TempConfig::new("zoom-others");
    let (mut h, call) = watching();
    let strg_wheel = |h: &mut H, at| {
        wheel(h, at, 1.0, Modifiers::CTRL);
        says(h, RESET)
    };
    // A small tile of the Raster.
    let at = live(&h);
    stage::choose_view(&h.ctx, (SERVER, SOFA), View::Raster);
    h.run_steps(4);
    assert!(!strg_wheel(&mut h, at));
    // A camera in front, then the own Live.
    let mut now = call.state();
    now.live = true;
    now.participants[0].live = Some(VideoKey(9));
    call.set_state(now);
    call.show_frame(VideoKey(9), video::tests::solid(64, 36, 128, 128, 128, 1));
    for (user, kind) in [(JONAS, Kind::Camera), (LENA, Kind::Live)] {
        stage::pin(&h.ctx, (SERVER, SOFA), Some(PicId { user, kind }));
        h.run_steps(4);
        assert!(!strg_wheel(&mut h, at), "{kind:?} on the stage");
        page::open_fullscreen(&h.ctx, PicId { user, kind });
        h.run_steps(3);
        let middle = h.ctx.content_rect().center();
        assert!(!strg_wheel(&mut h, middle), "{kind:?} in the large view");
        key(&mut h, Key::Escape);
        assert_eq!(page::large_view(&h.ctx), None);
    }
}

/// Kino's small pictures lie on the Live where the page is as wide as it.
#[test]
fn the_wheel_over_kinos_small_picture_leaves_the_live_behind_it() {
    let _config = TempConfig::new("zoom-kino");
    let (mut h, _call) = watching_on(558.0);
    stage::set_kino(&h.ctx, true);
    h.run_steps(4);
    // Jonas' camera, under its pin.
    let small = h.get_by_label("Anheften").rect().center_bottom() + vec2(0.0, 12.0);
    let front = h.get_by_label("Mira — Live").rect();
    assert!(front.contains(small));
    wheel(&mut h, small, 1.0, Modifiers::CTRL);
    assert!(!says(&h, RESET));
    wheel(&mut h, front.center(), 1.0, Modifiers::CTRL);
    assert!(says(&h, RESET));
}
