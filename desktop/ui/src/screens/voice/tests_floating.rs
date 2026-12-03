//! The floating view (GEL-147) drawn in egui_kittest: off the call's page
//! the watched Live stays in view, with the way back, the corner and
//! "Schließen".

use std::sync::{Arc, Mutex};

use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use gelabber_call::{Call, CallState, VideoKey};
use gelabber_client::State;

use super::drawn::{H, harness, offline};
use super::{JONAS, LENA, MIRA, SERVER, SOFA};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::voice::floating::{self, Corner};
use crate::screens::voice::session::{self, Room};
use crate::screens::voice::stage::{Kind, PicId};
use crate::screens::voice::video::{self, Fit};
use crate::screens::voice::{tile, window};

const VIEW: &str = "Live in der schwebenden Ansicht";
const BACK: &str = "Zurück zum Anruf";
const MOVE: &str = "In die nächste Ecke verschieben";
const CLOSE: &str = "Schließen";

/// The shell's page column at 1280×800: beside the 288px sidebar, above
/// the 56px call bar.
fn page() -> Rect {
    Rect::from_min_max(pos2(288.0, 0.0), pos2(1280.0, 744.0))
}

/// What the shell hands the view each pass.
#[derive(Clone)]
struct Scene {
    room: Room,
    on_call_page: bool,
    pinned: Option<PicId>,
    /// The page's composer, where it has one.
    composer: Option<Rect>,
    /// The overview's card of Jonas's Live, where the page has one.
    card: Option<Rect>,
    /// The stage's tile of Jonas's Live, on the call's page.
    stage_tile: Option<Rect>,
    /// Whether the shell gets as far as the view (Kino returns before it).
    reached: bool,
}

/// Width, height and rate a key was asked for, as `Call::video_request`
/// reports it.
type Request = Option<(u32, u32, u32)>;

struct Stage {
    h: H,
    call: Call,
    scene: Arc<Mutex<Scene>>,
    /// Where the view sent the app.
    went: Arc<Mutex<Option<String>>>,
    /// What the call was asked for Jonas's Live once the page had drawn
    /// and the view had not yet, pass by pass.
    heard: Arc<Mutex<Vec<Request>>>,
    _config: TempConfig,
}

impl Stage {
    fn set(&mut self, change: impl FnOnce(&mut Scene)) {
        change(&mut self.scene.lock().unwrap());
        self.h.run_steps(4);
    }

    /// One pass after `change`.
    fn pass(&mut self, change: impl FnOnce(&mut Scene)) {
        change(&mut self.scene.lock().unwrap());
        self.h.step();
    }

    fn shown(&self) -> bool {
        self.h.query_by_label(VIEW).is_some()
    }

    fn view(&self) -> Rect {
        self.h.get_by_label(VIEW).rect()
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    fn corner(&self) -> String {
        prefs::get(&self.h.ctx).live_float_corner
    }
}

/// The view as the shell draws it over a page that is not the call's.
fn stage(name: &str, call_state: CallState, client_state: &State) -> Stage {
    let config = TempConfig::new(name);
    let (client, call) = offline();
    call.set_state(call_state.clone());
    let room = session::build(client_state, &call_state, SERVER, SOFA).expect("room");
    let scene = Arc::new(Mutex::new(Scene {
        room,
        on_call_page: false,
        pinned: None,
        composer: None,
        card: None,
        stage_tile: None,
        reached: true,
    }));
    let went = Arc::new(Mutex::new(None));
    let heard = Arc::new(Mutex::new(Vec::new()));
    let (drawn, sent, asked) = (scene.clone(), went.clone(), heard.clone());
    let mut h = harness(client, call.clone(), move |ui, app| {
        let scene = drawn.lock().unwrap().clone();
        if let Some(composer) = scene.composer {
            crate::toasts::set_anchor(ui.ctx(), composer);
        }
        // The page draws before the view, as in the shell.
        let key = VideoKey::live(JONAS);
        if let Some(card) = scene.card {
            // The overview's card (`shell/overview.rs`).
            video::request_fit(ui, app.call, key, card, None, Fit::Cover, 15);
        }
        if let Some(rect) = scene.stage_tile {
            let pic = floating::lives(&scene.room).remove(0);
            let person = scene.room.person(pic.id.user);
            let place = tile::Place::Grid;
            tile::picture(ui, app, rect, &pic, person, place, false, false, 1.0, None);
        }
        asked.lock().unwrap().push(app.call.video_request(key));
        if scene.reached {
            floating::draw(
                ui,
                app,
                &scene.room,
                scene.on_call_page,
                scene.pinned,
                page(),
            );
        }
        // The harness starts each pass at "/".
        let path = app.nav.location().path.clone();
        if path != "/" {
            *sent.lock().unwrap() = Some(path);
        }
    });
    h.run_steps(4);
    Stage {
        h,
        call,
        scene,
        went,
        heard,
        _config: config,
    }
}

/// Lena in Sofa; Jonas is live and his Live plays here.
fn jonas_live() -> (CallState, State) {
    let mut call = super::joined();
    call.participants[1].live = Some(VideoKey::live(JONAS));
    call.participants[1].watching = true;
    let mut s = super::state();
    s.live.insert(SERVER, [(SOFA, vec![JONAS])].into());
    (call, s)
}

/// Lena is live herself.
fn own_live(call: &mut CallState, s: &mut State) {
    call.live = true;
    call.participants[0].live = Some(VideoKey::live(LENA));
    s.live
        .entry(SERVER)
        .or_default()
        .entry(SOFA)
        .or_default()
        .push(LENA);
}

/// Where the stage has Jonas's Live on the call's page.
fn stage_tile() -> Rect {
    Rect::from_min_size(pos2(304.0, 68.0), vec2(960.0, 540.0))
}

fn room(call: &CallState, s: &State) -> Room {
    session::build(s, call, SERVER, SOFA).expect("room")
}

/// Which Lives can float: those of others that play here, whoever went
/// live first in front, then the own one; the one pinned on the stage is
/// the one shown.
#[test]
fn the_watched_lives_and_the_own_one_can_float() {
    let (mut call, mut s) = jonas_live();
    // Mira went live before Jonas; Lena does not watch her.
    call.participants[2].live = Some(VideoKey::live(MIRA));
    s.live.insert(SERVER, [(SOFA, vec![MIRA, JONAS])].into());
    let users = |room: &Room| -> Vec<_> {
        floating::lives(room)
            .iter()
            .map(|p| (p.id.user, p.own))
            .collect()
    };
    assert_eq!(users(&room(&call, &s)), [(JONAS, false)]);
    call.participants[2].watching = true;
    assert_eq!(users(&room(&call, &s)), [(MIRA, false), (JONAS, false)]);
    own_live(&mut call, &mut s);
    // Lena went live last, and her own Live comes after those she watches.
    let all = room(&call, &s);
    assert_eq!(users(&all), [(MIRA, false), (JONAS, false), (LENA, true)]);
    let lives = floating::lives(&all);
    let of = |pinned| floating::live_of(&lives, pinned).map(|p| p.id.user);
    assert_eq!(of(None), Some(MIRA));
    let live = |user| PicId {
        user,
        kind: Kind::Live,
    };
    assert_eq!(of(Some(live(LENA))), Some(LENA));
    // A pinned camera is no Live: the first one stays.
    assert_eq!(
        of(Some(PicId {
            user: JONAS,
            kind: Kind::Camera
        })),
        Some(MIRA)
    );
    // Seen from outside the call nothing floats.
    let outside = session::build(&s, &CallState::default(), SERVER, SOFA).expect("room");
    assert!(floating::lives(&outside).is_empty());
    assert_eq!(floating::live_of(&[], None).map(|p| p.id.user), None);
}

/// Off the call's page the watched Live is in view with its bar, and the
/// view asks the call for that Live's picture; on the call's page, where
/// the stage shows it, there is no view.
#[test]
fn the_watched_live_floats_off_the_calls_page() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-shown", call, &s);
    let view = stage.view();
    // Bottom right of the page, 16px and 12px in, a third of the window
    // capped at 360px wide.
    assert_eq!(view.right_bottom(), pos2(1264.0, 732.0));
    assert_eq!(view.width(), 360.0);
    stage.h.get_by_label(BACK);
    stage.h.get_by_label(MOVE);
    stage.h.get_by_label(CLOSE);
    let picture = stage.h.get_by_label("Jonas — Live").rect();
    assert!(view.contains_rect(picture), "{picture:?} in {view:?}");
    // The stage's tile of that Live, asked for at the view's size.
    assert_eq!(
        stage.call.video_request(VideoKey::live(JONAS)),
        Some((352, 198, 30))
    );
    stage.h.get_by_label("Nicht mehr zuschauen");
    // The pin and the large view belong to the stage.
    assert!(stage.h.query_by_label("Anheften").is_none());
    assert!(stage.h.query_by_label("Vollbild").is_none());

    stage.set(|scene| scene.on_call_page = true);
    assert!(!stage.shown());
    assert!(stage.h.query_by_label(BACK).is_none());
    assert!(stage.h.query_by_label("Jonas — Live").is_none());
}

/// The view asks for its Live alone. The overview's card of the same
/// Live, drawn before the view each pass, would ask too, and a key has
/// one request: two asks a pass for as long as both show. That holds for
/// a card as large as the view's picture as well, whose ask differs in
/// its rate only.
#[test]
fn the_view_beside_a_card_of_its_live_keeps_one_request() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-card", call, &s);
    let key = VideoKey::live(JONAS);
    for size in [vec2(320.0, 180.0), vec2(352.0, 198.0)] {
        stage.set(|scene| scene.card = Some(Rect::from_min_size(pos2(320.0, 100.0), size)));
        stage.heard.lock().unwrap().clear();
        stage.h.run_steps(3);
        assert_eq!(
            *stage.heard.lock().unwrap(),
            [Some((352, 198, 30)); 3],
            "what the card of {size} left of the view's request"
        );
        assert_eq!(stage.call.video_request(key), Some((352, 198, 30)));
    }
    // A draft so tall that the view is its bar alone: the card has the
    // request in that pass.
    let tall = Rect::from_min_max(pos2(288.0, 119.0), pos2(1280.0, 744.0));
    stage.pass(|scene| scene.composer = Some(tall));
    assert!(stage.shown());
    assert!(stage.h.query_by_label("Jonas — Live").is_none());
    assert_eq!(stage.call.video_request(key), Some((352, 198, 15)));
}

/// Back on the call's page the stage's tile has its own size asked for in
/// its first pass. The view, drawn after the page, held the request until
/// then.
#[test]
fn the_stage_after_the_view_asks_for_its_own_size_at_once() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-then-stage", call, &s);
    let key = VideoKey::live(JONAS);
    assert_eq!(stage.call.video_request(key), Some((352, 198, 30)));
    stage.pass(|scene| {
        scene.on_call_page = true;
        scene.stage_tile = Some(stage_tile());
    });
    assert!(!stage.shown());
    assert_eq!(stage.call.video_request(key), Some((960, 540, 30)));
}

/// Kino returns before the shell gets to the view. A view that is no
/// longer drawn holds no request back either: the tile gives way in the
/// pass after the view's last, and asks in the next.
#[test]
fn a_view_the_shell_no_longer_draws_holds_no_request_back() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-then-kino", call, &s);
    stage.pass(|scene| {
        scene.reached = false;
        scene.stage_tile = Some(stage_tile());
    });
    stage.h.step();
    let key = VideoKey::live(JONAS);
    assert_eq!(stage.call.video_request(key), Some((960, 540, 30)));
    // Reached again, the view does not bring back what the tile wanted
    // when it gave way.
    let small = Rect::from_min_size(pos2(304.0, 68.0), vec2(480.0, 270.0));
    stage.pass(|scene| scene.stage_tile = Some(small));
    stage.pass(|scene| (scene.reached, scene.on_call_page) = (true, true));
    assert_eq!(stage.call.video_request(key), Some((480, 270, 30)));
}

/// A call without a Live that plays here has no view: a Live nobody
/// chose to watch stays on the stage.
#[test]
fn a_live_that_is_not_watched_does_not_float() {
    let (mut call, s) = jonas_live();
    call.participants[1].watching = false;
    let stage = stage("float-unwatched", call, &s);
    assert!(!stage.shown());
    assert_eq!(stage.call.video_request(VideoKey::live(JONAS)), None);
}

#[test]
fn back_to_the_call_opens_the_calls_page() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-back", call, &s);
    assert_eq!(*stage.went.lock().unwrap(), None);
    stage.click(BACK);
    assert_eq!(
        stage.went.lock().unwrap().as_deref(),
        Some(format!("/s/{SERVER}/c/{SOFA}").as_str())
    );
}

/// "Schließen" takes the picture away and asks the call for nothing: the
/// Live is watched as before. The view is back after the call's page was
/// shown, and with the next Live.
#[test]
fn closing_hides_the_picture_and_keeps_the_watch() {
    let (call, s) = jonas_live();
    let live = room(&call, &s);
    let mut stage = stage("float-close", call.clone(), &s);
    stage.click(CLOSE);
    assert!(!stage.shown());
    assert_eq!(stage.call.watch_asks(), [], "the watch stays");
    // Other pages keep it closed.
    stage.set(|_| {});
    assert!(!stage.shown());
    // The call's page, then another one.
    stage.set(|scene| scene.on_call_page = true);
    stage.set(|scene| scene.on_call_page = false);
    assert!(stage.shown());

    // Closed again; Jonas ends his Live and starts a new one.
    stage.click(CLOSE);
    assert!(!stage.shown());
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    stage.set(|scene| scene.room = room(&ended, &super::state()));
    assert!(!stage.shown());
    stage.set(|scene| scene.room = live);
    assert!(stage.shown());

    // "Nicht mehr zuschauen" on the picture is what ends the watch.
    stage.click("Nicht mehr zuschauen");
    assert_eq!(stage.call.watch_asks(), [(JONAS, false)]);
}

fn corner_of(view: Rect, room: Rect) -> Corner {
    floating::nearest(view.center(), room)
}

/// The button takes the view round the corners, and each is kept for the
/// next start. Under the header and above the composer in all of them,
/// also when a long draft leaves the view little room.
#[test]
fn the_view_moves_round_the_corners_clear_of_the_composer() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-corners", call, &s);
    let composer = Rect::from_min_max(pos2(288.0, 660.0), pos2(1280.0, 744.0));
    stage.set(|scene| scene.composer = Some(composer));
    let room = floating::room_rect(page(), Some(composer));
    assert_eq!(room.bottom(), 648.0);
    let full = stage.view();
    assert_eq!(corner_of(full, room), Corner::BottomRight);
    assert_eq!(full.right_bottom(), pos2(1264.0, 648.0));
    for (corner, key) in [
        (Corner::BottomLeft, "bottom-left"),
        (Corner::TopLeft, "top-left"),
        (Corner::TopRight, "top-right"),
        (Corner::BottomRight, "bottom-right"),
    ] {
        stage.click(MOVE);
        let view = stage.view();
        assert_eq!(corner_of(view, room), corner);
        assert!(room.contains_rect(view), "{corner:?}: {view:?} in {room:?}");
        assert_eq!(view.size(), full.size());
        assert_eq!(stage.corner(), key);
    }
    assert_eq!(stage.view(), full);

    // A draft that fills most of the page: the view shrinks and stays
    // above it, with its bar.
    let tall = Rect::from_min_max(pos2(288.0, 220.0), pos2(1280.0, 744.0));
    stage.set(|scene| scene.composer = Some(tall));
    for _ in 0..4 {
        let view = stage.view();
        assert!(view.bottom() <= tall.top() - 12.0, "{view:?}");
        assert!(view.top() >= 52.0 + 12.0, "{view:?}");
        assert!(view.height() < full.height());
        assert!(view.contains_rect(stage.h.get_by_label(BACK).rect()));
        stage.click(MOVE);
    }
}

/// Dragged by its bar the view follows the pointer and lands in the
/// corner nearest to where it was dropped.
#[test]
fn the_bar_drags_the_view_into_another_corner() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-drag", call, &s);
    let start = stage.view();
    // The bar between "Zurück zum Anruf" and the corner button.
    let back = stage.h.get_by_label(BACK).rect();
    let moving = stage.h.get_by_label(MOVE).rect();
    let grip = pos2((back.right() + moving.left()) / 2.0, back.center().y);
    stage.h.hover_at(grip);
    stage.h.run_steps(2);
    stage.h.drag_at(grip);
    stage.h.run_steps(2);
    let over = pos2(500.0, 200.0);
    stage.h.hover_at(over);
    stage.h.run_steps(2);
    // Under way the view is where the pointer took it.
    let moved = stage.view().min - (start.min + (over - grip));
    // egui rounds a widget's rect to 1/32 of a point.
    assert!(moved.length() < 0.05, "{moved:?} off the pointer");
    assert_eq!(stage.corner(), "bottom-right");
    stage.h.drop_at(over);
    stage.h.run_steps(4);
    let room = floating::room_rect(page(), None);
    assert_eq!(stage.view().left_top(), room.left_top());
    assert_eq!(stage.corner(), "top-left");
}

/// The own Live floats as a preview: nothing to stop watching, no
/// picture quality, no window of its own. A Live of someone else that
/// plays here comes first, unless the own one is pinned.
#[test]
fn the_own_live_floats_as_a_preview() {
    let (mut call, mut s) = (super::joined(), super::state());
    own_live(&mut call, &mut s);
    let mut stage = stage("float-own", call.clone(), &s);
    stage.h.get_by_label(BACK);
    stage.h.get_by_label("Lena (du) — Live");
    assert_eq!(
        stage.call.video_request(VideoKey::live(LENA)),
        Some((352, 198, 30))
    );
    for absent in ["Nicht mehr zuschauen", "Bildqualität", "Weitere Aktionen"] {
        assert!(stage.h.query_by_label(absent).is_none(), "{absent}");
    }

    let (mut both, mut s) = jonas_live();
    own_live(&mut both, &mut s);
    stage.set(|scene| scene.room = room(&both, &s));
    stage.h.get_by_label("Jonas — Live");
    assert!(stage.h.query_by_label("Lena (du) — Live").is_none());
    stage.set(|scene| {
        scene.pinned = Some(PicId {
            user: LENA,
            kind: Kind::Live,
        });
    });
    stage.h.get_by_label("Lena (du) — Live");
}

/// A Live in a window of its own is in view there: it does not float as
/// well, and the next Live takes the view.
#[test]
fn a_live_in_its_own_window_does_not_float() {
    let (mut call, mut s) = jonas_live();
    let mut stage = stage("float-window", call.clone(), &s);
    assert!(stage.shown());
    window::toggle(&stage.h.ctx, VideoKey::live(JONAS), "Jonas — Live");
    stage.set(|_| {});
    assert!(!stage.shown());
    own_live(&mut call, &mut s);
    stage.set(|scene| scene.room = room(&call, &s));
    stage.h.get_by_label("Lena (du) — Live");
    // The window closed: the watched Live is back in the view.
    window::toggle(&stage.h.ctx, VideoKey::live(JONAS), "Jonas — Live");
    stage.set(|_| {});
    stage.h.get_by_label("Jonas — Live");
}
