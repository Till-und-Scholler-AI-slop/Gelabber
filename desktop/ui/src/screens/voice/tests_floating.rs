//! The floating view (GEL-147) drawn in egui_kittest: off the call's page
//! the watched Live stays in view, with the way back, the step between
//! Lives, the corner and the size, and "Ausblenden"; and the smaller points of
//! its design review (GEL-513).

use std::sync::{Arc, Mutex};

use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::{By, NodeT, Queryable};
use gelabber_call::{Call, CallState, VideoKey};
use gelabber_client::State;
use uuid::Uuid;

use super::drawn::{H, harness, offline};
use super::{JONAS, LENA, MIRA, SERVER, SOFA};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs;
use crate::screens::shell::overlays::message_toasts::{self, MessageToasts};
use crate::screens::voice::floating::{self, Corner};
use crate::screens::voice::session::{self, Room};
use crate::screens::voice::stage::{Kind, PicId};
use crate::screens::voice::video::{self, Fit};
use crate::screens::voice::{quick, tile, window};
use crate::toasts::Toasts;
use crate::widgets::IconButton;

/// The end of the view's name, "Live von Jonas in der schwebenden Ansicht".
const VIEW: &str = "in der schwebenden Ansicht";
const BACK: &str = "Zurück zu Sofa";
const PLACE: &str = "Position";
const SIZE: &str = "Größe";
const HIDE: &str = "Ausblenden";
const SHOW: &str = "Bild einblenden";
const SOUND: &str = "Live-Ton";
const MUTE: &str = "Live-Ton stummschalten";

/// The text channel on screen, whose composer takes the view's focus.
const ALLGEMEIN: Uuid = Uuid::from_u128(0x30);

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
    /// What the viewer put on the stage's wall.
    front: Option<PicId>,
    /// The page's composer, where it has one.
    composer: Option<Rect>,
    /// The top of a conversation's typing line, and its composer's field.
    typing_top: Option<f32>,
    /// The overview's card of Jonas's Live, where the page has one.
    card: Option<Rect>,
    /// The stage's tile of Jonas's Live, on the call's page.
    stage_tile: Option<Rect>,
    /// Whether the shell gets as far as the view (a full screen returns before it).
    reached: bool,
    /// A toast over the call bar.
    toast: bool,
    /// A new message's toast at the top right.
    message_toast: bool,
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
    /// The app's toasts the view raised, in order.
    noticed: Arc<Mutex<Vec<String>>>,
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
        self.h.query(By::new().label_contains(VIEW)).is_some()
    }

    fn view(&self) -> Rect {
        self.h.get(By::new().label_contains(VIEW)).rect()
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    /// Moves the view into `corner` from the keyboard, as the bar's arrows.
    fn to(&mut self, corner: Corner) {
        use egui::Key;
        let (vertical, horizontal) = match corner {
            Corner::TopLeft => (Key::ArrowUp, Key::ArrowLeft),
            Corner::TopRight => (Key::ArrowUp, Key::ArrowRight),
            Corner::BottomLeft => (Key::ArrowDown, Key::ArrowLeft),
            Corner::BottomRight => (Key::ArrowDown, Key::ArrowRight),
        };
        self.h.get_by_label(PLACE).focus();
        self.h.run_steps(2);
        for key in [vertical, horizontal] {
            self.h.key_press(key);
            self.h.run_steps(4);
        }
    }

    fn corner(&self) -> String {
        prefs::get(&self.h.ctx).live_float_corner
    }

    fn focused(&self) -> Option<egui::Id> {
        self.h.ctx.memory(|m| m.focused())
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
        front: None,
        composer: None,
        typing_top: None,
        card: None,
        stage_tile: None,
        reached: true,
        toast: false,
        message_toast: false,
    }));
    let went = Arc::new(Mutex::new(None));
    let heard = Arc::new(Mutex::new(Vec::new()));
    let noticed = Arc::new(Mutex::new(Vec::new()));
    let (drawn, sent, asked, notes) = (scene.clone(), went.clone(), heard.clone(), noticed.clone());
    let mut toasts = Toasts::default();
    let mut message_toasts = MessageToasts::default();
    let mut draft = String::new();
    let mut h = harness(client, call.clone(), move |ui, app| {
        let scene = drawn.lock().unwrap().clone();
        if let Some(composer) = scene.composer {
            crate::toasts::set_anchor(ui.ctx(), composer);
        }
        if let Some(top) = scene.typing_top {
            // A conversation: its typing line, then its composer's field.
            let field = crate::screens::chat::composer_field(ALLGEMEIN);
            floating::set_floor(ui.ctx(), top, Some(field));
            let at = Rect::from_min_size(pos2(304.0, top + 40.0), vec2(600.0, 30.0));
            ui.put(at, egui::TextEdit::singleline(&mut draft).id(field));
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
            let place = tile::Place::Stage;
            super::show_picture(ui, app, rect, &pic, person, place, None);
        }
        asked.lock().unwrap().push(app.call.video_request(key));
        if scene.reached {
            floating::draw(
                ui,
                app,
                &scene.room,
                scene.on_call_page,
                scene.front,
                page(),
            );
            notes
                .lock()
                .unwrap()
                .extend(app.toasts.texts().into_iter().map(str::to_owned));
        }
        // The call bar's stream sound, after the view as in the shell.
        let sound = Rect::from_min_size(pos2(1200.0, 756.0), vec2(32.0, 32.0));
        let response = ui.put(sound, IconButton::new(crate::icons::Icon::Speaker, SOUND));
        quick::sound_button(ui, response, sound);
        // The toasts last, over the call bar's top.
        if scene.toast && toasts.texts().is_empty() {
            toasts.notify("Link kopiert");
        }
        crate::toasts::set_floor(ui.ctx(), page().bottom());
        toasts.show(ui, false);
        // New messages' toasts, in every pass as the shell's overlays.
        if scene.message_toast {
            message_toasts.push_direct_message(ui.input(|i| i.time));
        }
        message_toasts::show(ui, app, &mut message_toasts);
        // The harness starts each pass at "/".
        let path = app.nav.location().path.clone();
        if path != "/" {
            *sent.lock().unwrap() = Some(path);
        }
    });
    // Less motion: the view is where it goes at once, so a test can measure
    // it; `the_view_comes_glides_and_leaves` turns it back on.
    prefs::update(&h.ctx, |p| p.motion = prefs::Motion::Reduce);
    h.run_steps(4);
    Stage {
        h,
        call,
        scene,
        went,
        heard,
        noticed,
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
/// live first in front, never the own one; the one the viewer stepped to,
/// else the one on the stage's wall, is the one shown.
#[test]
fn the_watched_lives_of_others_can_float() {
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
    // Lena goes live too: the call bar says so, nothing floats for it.
    own_live(&mut call, &mut s);
    let all = room(&call, &s);
    assert_eq!(users(&all), [(MIRA, false), (JONAS, false)]);
    let lives = floating::lives(&all);
    let of = |front, chosen| floating::live_of(&lives, front, chosen).map(|p| p.id.user);
    assert_eq!(of(None, None), Some(MIRA));
    let live = |user| PicId {
        user,
        kind: Kind::Live,
    };
    assert_eq!(of(Some(live(JONAS)), None), Some(JONAS));
    // The one stepped to in the view comes before it, while it plays.
    assert_eq!(of(Some(live(JONAS)), Some(MIRA)), Some(MIRA));
    assert_eq!(of(Some(live(JONAS)), Some(LENA)), Some(JONAS));
    // A camera on the wall is no Live: the first one stays.
    let camera = PicId {
        user: JONAS,
        kind: Kind::Camera,
    };
    assert_eq!(of(Some(camera), None), Some(MIRA));
    // Round the end, both ways.
    assert_eq!(floating::stepped(&lives, MIRA, 1), Some(JONAS));
    assert_eq!(floating::stepped(&lives, JONAS, 1), Some(MIRA));
    assert_eq!(floating::stepped(&lives, MIRA, -1), Some(JONAS));
    assert_eq!(floating::stepped(&[], MIRA, 1), None);
    // Seen from outside the call nothing floats.
    let outside = session::build(&s, &CallState::default(), SERVER, SOFA).expect("room");
    assert!(floating::lives(&outside).is_empty());
    assert_eq!(floating::live_of(&[], None, None).map(|p| p.id.user), None);
}

/// Off the call's page the watched Live is in view with its bar, and the
/// view asks the call for that Live's picture; on the call's page, where
/// the stage shows it, there is no view.
#[test]
fn the_watched_live_floats_off_the_calls_page() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-shown", call, &s);
    let view = stage.view();
    // Top right of the page, under the header, 16px and 12px in, a third
    // of the window capped at 360px wide.
    assert_eq!(view.right_top(), pos2(1264.0, 52.0 + 12.0));
    assert_eq!(view.width(), 360.0);
    stage.h.get_by_label(BACK);
    stage.h.get_by_label(PLACE);
    let hide = stage.h.get_by_label(HIDE).rect();
    let picture = stage.h.get_by_label("Jonas — Live").rect();
    assert!(view.contains_rect(picture), "{picture:?} in {view:?}");
    // One Live: nothing to step through.
    assert!(stage.h.query_by_label("Nächstes Live").is_none());
    // The stage's tile of that Live, asked for at the view's size.
    assert_eq!(
        stage.call.video_request(VideoKey::live(JONAS)),
        Some((352, 198, 30))
    );
    // What ends the watch is in the picture's menu, away from "Ausblenden".
    assert!(stage.h.query_by_label("Nicht mehr zuschauen").is_none());
    let more = stage.h.get_by_label("Weitere Aktionen").rect();
    assert!(!more.intersects(hide), "{more:?} under {hide:?}");
    // The full screen belongs to the stage.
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

/// A full screen returns before the shell gets to the view. A view that is no
/// longer drawn holds no request back either: the tile gives way in the
/// pass after the view's last, and asks in the next.
#[test]
fn a_view_the_shell_no_longer_draws_holds_no_request_back() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-then-full", call, &s);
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

/// The picture is the largest target: a press on it goes back to the
/// call too.
#[test]
fn a_press_on_the_picture_goes_back_to_the_call() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-press", call, &s);
    let picture = stage.h.get_by_label("Jonas — Live").rect();
    stage.h.hover_at(picture.center());
    stage.h.run_steps(2);
    stage.h.drag_at(picture.center());
    stage.h.step();
    stage.h.drop_at(picture.center());
    stage.h.run_steps(4);
    assert_eq!(
        stage.went.lock().unwrap().as_deref(),
        Some(format!("/s/{SERVER}/c/{SOFA}").as_str())
    );
}

/// GEL-152: the view shows a received picture the viewer watches, so the
/// screen stays on while it draws one; hidden, it keeps nothing on.
#[test]
fn the_view_keeps_the_screen_on_until_it_is_hidden() {
    use crate::platform::inhibit;
    let (call, s) = jonas_live();
    let mut stage = stage("float-awake", call, &s);
    stage.call.show_frame(
        VideoKey::live(JONAS),
        crate::screens::voice::video::tests::solid(64, 36, 128, 128, 128, 1),
    );
    stage.h.run_steps(2);
    assert!(stage.shown());
    let watching = inhibit::watching(&stage.h.ctx);
    let shown = watching.last();
    assert!(shown.is_some(), "the view's picture keeps the screen on");

    stage.click(HIDE);
    assert!(!stage.shown());
    let hidden = watching.last();
    stage.h.run_steps(4);
    assert_eq!(watching.last(), hidden, "a hidden view keeps nothing on");
}

/// "Ausblenden" takes the picture away and asks the call for nothing: the
/// Live is watched as before, its sound plays. It lasts for that Live:
/// other pages and the call's own page keep it hidden; the next Live
/// shows.
#[test]
fn hiding_keeps_the_watch_for_that_live() {
    let (call, s) = jonas_live();
    let live = room(&call, &s);
    let mut stage = stage("float-hide", call.clone(), &s);
    stage.click(HIDE);
    assert!(!stage.shown());
    assert_eq!(stage.call.watch_asks(), [], "the watch stays");
    assert_eq!(floating::hidden(&stage.h.ctx), Some(JONAS));
    // Other pages, and the call's page and back, keep it hidden.
    stage.set(|_| {});
    stage.set(|scene| scene.on_call_page = true);
    stage.set(|scene| scene.on_call_page = false);
    assert!(!stage.shown());

    // Jonas ends his Live and starts a new one.
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    stage.set(|scene| scene.room = room(&ended, &super::state()));
    assert!(!stage.shown());
    assert_eq!(floating::hidden(&stage.h.ctx), None);
    stage.set(|scene| scene.room = live);
    assert!(stage.shown());

    // "Nicht mehr zuschauen" on the picture is what ends the watch.
    stage.click("Weitere Aktionen");
    stage.click("Nicht mehr zuschauen");
    assert_eq!(stage.call.watch_asks(), [(JONAS, false)]);
}

/// A hidden view comes back from the call bar's stream sound, and the
/// popover closes with it.
#[test]
fn the_stream_sound_shows_the_picture_again() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-show", call, &s);
    stage.click(SOUND);
    assert!(stage.h.query_by_label(SHOW).is_none(), "nothing is hidden");
    stage.click(SOUND);
    stage.click(HIDE);
    stage.click(SOUND);
    stage.click(SHOW);
    assert!(stage.shown());
    assert!(stage.h.query_by_label(SHOW).is_none());
    assert!(stage.h.query_by_label(MUTE).is_none(), "the popover closed");
}

/// GEL-515 (F20): the volumes are the headset arrow's; the stream sound
/// keeps the Live sound's mute, the whole row a switch.
#[test]
fn the_stream_sound_holds_the_mute_and_no_volume() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-sound", call, &s);
    stage.click(SOUND);
    assert!(stage.h.query_by_label("Anrufe").is_none());
    assert!(
        stage
            .h
            .query_by_role_and_label(egui::accesskit::Role::Slider, "Live-Ton")
            .is_none()
    );
    let mute = stage
        .h
        .query_by_role_and_label(egui::accesskit::Role::Switch, MUTE)
        .expect("the mute switch")
        .rect();
    assert_eq!(mute.height(), 36.0);
    assert!(!prefs::get(&stage.h.ctx).source_audio_muted);
    stage.click(MUTE);
    assert!(prefs::get(&stage.h.ctx).source_audio_muted);
    stage.click(MUTE);
    assert!(!prefs::get(&stage.h.ctx).source_audio_muted);
}

/// The voice settings turn the view off: no view, and nothing offers it.
#[test]
fn the_setting_turns_the_view_off() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-off", call, &s);
    stage.click(HIDE);
    prefs::update(&stage.h.ctx, |p| p.live_float = false);
    stage.set(|_| {});
    assert!(!stage.shown());
    assert_eq!(floating::hidden(&stage.h.ctx), None);
    floating::show_again(&stage.h.ctx);
    stage.set(|_| {});
    assert!(!stage.shown());
    stage.click(SOUND);
    assert!(stage.h.query_by_label(SHOW).is_none());
    prefs::update(&stage.h.ctx, |p| p.live_float = true);
    stage.set(|_| {});
    assert!(stage.shown());
}

/// The keyboard focus in the view goes to the page's composer when the
/// view goes: by "Ausblenden", and when the Live ends under it.
#[test]
fn the_focus_goes_to_the_composer_when_the_view_goes() {
    let (call, s) = jonas_live();
    let live = room(&call, &s);
    let mut stage = stage("float-focus", call.clone(), &s);
    stage.set(|scene| scene.typing_top = Some(660.0));
    let field = crate::screens::chat::composer_field(ALLGEMEIN);
    stage.h.get_by_label(HIDE).focus();
    stage.h.run_steps(2);
    assert_ne!(stage.focused(), Some(field));
    stage.h.key_press(egui::Key::Enter);
    stage.h.run_steps(4);
    assert!(!stage.shown());
    assert_eq!(stage.focused(), Some(field));

    // Back with the next Live; it ends while "Position" has the focus.
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    stage.set(|scene| scene.room = room(&ended, &super::state()));
    stage.set(|scene| scene.room = live);
    stage.h.get_by_label(PLACE).focus();
    stage.h.run_steps(2);
    assert_ne!(stage.focused(), Some(field));
    stage.set(|scene| scene.room = room(&ended, &super::state()));
    assert!(!stage.shown());
    assert_eq!(stage.focused(), Some(field));
}

/// With several watched Lives the bar says which one of how many and
/// steps through them, round the end.
#[test]
fn the_bar_steps_through_several_lives() {
    let (mut call, mut s) = jonas_live();
    call.participants[2].live = Some(VideoKey::live(MIRA));
    call.participants[2].watching = true;
    s.live.insert(SERVER, [(SOFA, vec![MIRA, JONAS])].into());
    let mut stage = stage("float-step", call.clone(), &s);
    stage.h.get_by_label("Live 1 von 2");
    stage.h.get_by_label("Mira — Live");
    stage.click("Nächstes Live");
    stage.h.get_by_label("Live 2 von 2");
    stage.h.get_by_label("Jonas — Live");
    stage.click("Nächstes Live");
    stage.h.get_by_label("Mira — Live");
    stage.click("Vorheriges Live");
    stage.h.get_by_label("Jonas — Live");
    // Jonas's Live ends: Mira's shows, and the step is gone.
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    stage.set(|scene| scene.room = room(&ended, &s));
    stage.h.get_by_label("Mira — Live");
    assert!(stage.h.query_by_label("Nächstes Live").is_none());
}

fn corner_of(view: Rect, room: Rect) -> Corner {
    floating::nearest(view.center(), room)
}

/// The arrow keys put the view in each corner, and the free corner sizes
/// it; both are kept for the next start. Under the header and above the
/// composer in all of them, also when a long draft leaves the view little
/// room.
#[test]
fn the_keyboard_moves_and_sizes_the_view_clear_of_the_composer() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-corners", call, &s);
    let composer = Rect::from_min_max(pos2(288.0, 660.0), pos2(1280.0, 744.0));
    stage.set(|scene| scene.composer = Some(composer));
    let room = floating::room_rect(page(), composer.top());
    assert_eq!(room.bottom(), 648.0);
    let full = stage.view();
    assert_eq!(corner_of(full, room), Corner::TopRight);
    for (corner, key) in [
        (Corner::BottomLeft, "bottom-left"),
        (Corner::TopLeft, "top-left"),
        (Corner::BottomRight, "bottom-right"),
        (Corner::TopRight, "top-right"),
    ] {
        stage.to(corner);
        let view = stage.view();
        assert_eq!(corner_of(view, room), corner);
        assert!(room.contains_rect(view), "{corner:?}: {view:?} in {room:?}");
        assert_eq!(view.size(), full.size());
        assert_eq!(stage.corner(), key);
        // Its handle for the size is at the corner that is free to move.
        let handle = stage.h.get_by_label(SIZE).rect();
        assert!(handle.width() >= 24.0 && handle.height() >= 24.0);
        let away = handle.center() - view.center();
        let to_corner = view.center() - room.center();
        assert!(away.x * to_corner.x < 0.0 && away.y * to_corner.y < 0.0);
    }
    assert_eq!(stage.view(), full);

    // Larger from the keyboard; kept too.
    stage.h.get_by_label(SIZE).focus();
    stage.h.run_steps(2);
    for _ in 0..2 {
        // Out of the view, where the free corner lies.
        stage.h.key_press(egui::Key::ArrowDown);
        stage.h.run_steps(4);
    }
    let large = stage.view();
    assert_eq!(large.width(), full.width() + 64.0);
    assert!(room.contains_rect(large));
    assert_eq!(prefs::get(&stage.h.ctx).live_float_size, "424");

    // A draft that fills most of the page: the view shrinks and stays
    // above it, with its bar.
    let tall = Rect::from_min_max(pos2(288.0, 220.0), pos2(1280.0, 744.0));
    stage.set(|scene| scene.composer = Some(tall));
    for corner in [Corner::BottomLeft, Corner::TopLeft, Corner::TopRight] {
        stage.to(corner);
        let view = stage.view();
        assert!(view.bottom() <= tall.top() - 12.0, "{view:?}");
        assert!(view.top() >= 52.0 + 12.0, "{view:?}");
        assert!(view.height() < full.height());
        assert!(view.contains_rect(stage.h.get_by_label(BACK).rect()));
    }
}

/// Drawn at its free corner the view follows the pointer, and keeps that
/// size.
#[test]
fn the_free_corner_drags_the_view_larger() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-size", call, &s);
    let before = stage.view();
    let grip = stage.h.get_by_label(SIZE).rect().center();
    stage.h.hover_at(grip);
    stage.h.run_steps(2);
    stage.h.drag_at(grip);
    stage.h.run_steps(2);
    let over = grip + vec2(-160.0, 90.0);
    stage.h.hover_at(over);
    stage.h.run_steps(3);
    let under_way = stage.view();
    assert!(under_way.width() > before.width() + 120.0, "{under_way:?}");
    stage.h.drop_at(over);
    stage.h.run_steps(4);
    let after = stage.view();
    assert_eq!(after.width(), under_way.width());
    assert_eq!(after.right_top(), before.right_top(), "its corner stays");
    // Opened again it has the size it was left with.
    stage.set(|scene| scene.on_call_page = true);
    stage.set(|scene| scene.on_call_page = false);
    assert_eq!(stage.view(), after);
}

/// While the view lies over the messages, their column ends beside it.
#[test]
fn the_messages_make_room_beside_the_view() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-messages", call, &s);
    let list = Rect::from_min_max(pos2(288.0, 52.0), pos2(1280.0, 648.0));
    let view = stage.view();
    let covered = floating::covers_right(&stage.h.ctx, list);
    assert!(list.right() - covered <= view.left(), "{covered} {view:?}");
    stage.to(Corner::TopLeft);
    assert_eq!(floating::covers_right(&stage.h.ctx, list), 0.0);
    stage.to(Corner::TopRight);
    stage.click(HIDE);
    assert_eq!(floating::covers_right(&stage.h.ctx, list), 0.0);
}

/// In a conversation the room ends above the typing line, which the
/// toasts' room lies under; on a page without one, above the toasts over
/// the call bar.
#[test]
fn the_view_ends_above_the_typing_line_and_the_toasts() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-floor", call, &s);
    stage.to(Corner::BottomRight);
    stage.set(|scene| scene.typing_top = Some(600.0));
    assert_eq!(stage.view().bottom(), 600.0 - 12.0);

    stage.set(|scene| {
        scene.typing_top = None;
        scene.toast = true;
    });
    let toast = stage.h.get_by_label("Link kopiert").rect();
    let view = stage.view();
    assert!(
        view.bottom() <= toast.top() - 12.0,
        "{view:?} over {toast:?}"
    );
    assert!(!view.intersects(toast));
}

/// A new message's toast at the top right: a view in a top corner starts
/// under it (F6).
#[test]
fn the_view_starts_under_a_new_messages_toast() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-message-toast", call, &s);
    let alone = stage.view();
    stage.set(|scene| scene.message_toast = true);
    let toast = stage
        .h
        .query_all(
            By::new().predicate(|n| n.label().is_some_and(|l| l.contains("Hast du kurz Zeit?"))),
        )
        .map(|n| n.rect())
        .next()
        .expect("the toast");
    let view = stage.view();
    assert!(!view.intersects(toast), "{view:?} under {toast:?}");
    // 12px under it, on a whole pixel.
    let gap = view.top() - toast.bottom();
    assert!((12.0..13.0).contains(&gap), "{gap}");
    assert_eq!(view.right(), alone.right());
}

/// "Zur neuesten Nachricht" centres in the width beside a view in a
/// bottom corner, and in the whole list's beside one at the top.
#[test]
fn the_jump_to_the_newest_message_keeps_beside_the_view() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-jump", call, &s);
    let list = Rect::from_min_max(pos2(288.0, 52.0), pos2(1280.0, 648.0));
    assert_eq!(floating::beside(&stage.h.ctx, list), list);
    stage.to(Corner::BottomLeft);
    let view = stage.view();
    let free = floating::beside(&stage.h.ctx, list);
    assert_eq!(free.left(), view.right());
    assert_eq!(free.right(), list.right());
    stage.to(Corner::BottomRight);
    let view = stage.view();
    let free = floating::beside(&stage.h.ctx, list);
    assert_eq!((free.left(), free.right()), (list.left(), view.left()));
    // Hidden, the list is the pill's again.
    stage.click(HIDE);
    assert_eq!(floating::beside(&stage.h.ctx, list), list);
}

/// Dragged by its bar the view follows the pointer and lands in the
/// corner nearest to where it was dropped.
#[test]
fn the_bar_drags_the_view_into_another_corner() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-drag", call, &s);
    let start = stage.view();
    // The bar's free space, where its grip is.
    let grip = stage.h.get_by_label(PLACE).rect().center();
    stage.h.hover_at(grip);
    stage.h.run_steps(2);
    stage.h.drag_at(grip);
    stage.h.run_steps(2);
    let over = pos2(500.0, 500.0);
    stage.h.hover_at(over);
    stage.h.run_steps(2);
    // Under way the view is where the pointer took it.
    let moved = stage.view().min - (start.min + (over - grip));
    // egui rounds a widget's rect to 1/32 of a point.
    assert!(moved.length() < 0.05, "{moved:?} off the pointer");
    assert_eq!(stage.corner(), "top-right");
    stage.h.drop_at(over);
    stage.h.run_steps(4);
    let room = floating::room_rect(page(), page().bottom());
    assert_eq!(stage.view().left_bottom(), room.left_bottom());
    assert_eq!(stage.corner(), "bottom-left");
    // A screen reader hears where the drop took it.
    let said = stage
        .h
        .query(By::new().role(egui::accesskit::Role::Status))
        .and_then(|n| n.accesskit_node().label());
    assert_eq!(said.as_deref(), Some("Verschoben: Unten links"));
}

/// The own Live does not float: the call bar says it runs. A Live of
/// someone else that plays here does.
#[test]
fn the_own_live_does_not_float() {
    let (mut call, mut s) = (super::joined(), super::state());
    own_live(&mut call, &mut s);
    let mut stage = stage("float-own", call.clone(), &s);
    assert!(!stage.shown());
    assert_eq!(stage.call.video_request(VideoKey::live(LENA)), None);

    let (mut both, mut s) = jonas_live();
    own_live(&mut both, &mut s);
    stage.set(|scene| scene.room = room(&both, &s));
    stage.h.get_by_label("Jonas — Live");
    // On the stage's wall, the own Live still does not float.
    stage.set(|scene| {
        scene.front = Some(PicId {
            user: LENA,
            kind: Kind::Live,
        });
    });
    stage.h.get_by_label("Jonas — Live");
    assert!(stage.h.query_by_label("Lena (du) — Live").is_none());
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
    call.participants[2].live = Some(VideoKey::live(MIRA));
    call.participants[2].watching = true;
    s.live.insert(SERVER, [(SOFA, vec![JONAS, MIRA])].into());
    stage.set(|scene| scene.room = room(&call, &s));
    stage.h.get_by_label("Mira — Live");
    // The window closed: the watched Live is back in the view.
    window::toggle(&stage.h.ctx, VideoKey::live(JONAS), "Jonas — Live");
    stage.set(|_| {});
    stage.h.get_by_label("Jonas — Live");
}

/// GEL-513: the view is named by whose Live it shows, and its way back by
/// the call; the Live tag and the name are the bar's, not the picture's,
/// and the picture offers its sound and one menu: no full screen.
#[test]
fn the_bar_says_whose_live_and_which_call() {
    let (call, s) = jonas_live();
    let stage = stage("float-names", call, &s);
    let view = stage
        .h
        .get_by_label("Live von Jonas in der schwebenden Ansicht")
        .rect();
    let back = stage.h.get_by_label("Zurück zu Sofa");
    assert_eq!(back.accesskit_node().role(), egui::accesskit::Role::Button);
    assert!(view.contains_rect(back.rect()));
    for gone in ["Zurück zum Anruf", "Vollbild"] {
        assert!(stage.h.query_by_label(gone).is_none(), "{gone}");
    }
    stage.h.get_by_label("Ton aus");
    stage.h.get_by_label("Weitere Aktionen");
}

/// A screen reader hears where the arrow keys took the view (a drop: `the_bar_drags_the_view_into_another_corner`).
#[test]
fn the_view_says_where_it_went() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-said", call, &s);
    let status = |stage: &Stage| {
        stage
            .h
            .query(By::new().role(egui::accesskit::Role::Status))
            .and_then(|n| n.accesskit_node().label())
    };
    assert_eq!(status(&stage), None, "nothing to say when it comes");
    stage.to(Corner::BottomLeft);
    assert_eq!(status(&stage).as_deref(), Some("Verschoben: Unten links"));
}

/// A Live that ends in the view says so in a toast; one the viewer hid or
/// stopped watching says nothing, as it did not end in view.
#[test]
fn a_live_that_ends_in_the_view_says_so() {
    let (call, s) = jonas_live();
    let live = room(&call, &s);
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    let over = room(&ended, &super::state());
    let mut stage = stage("float-ended", call.clone(), &s);
    stage.set(|scene| scene.room = over.clone());
    assert!(!stage.shown());
    assert_eq!(
        *stage.noticed.lock().unwrap(),
        ["Live von Jonas ist beendet"]
    );

    // Hidden first: its end is no news.
    stage.noticed.lock().unwrap().clear();
    stage.set(|scene| scene.room = live.clone());
    stage.click(HIDE);
    stage.set(|scene| scene.room = over.clone());
    // Stopped watching: Jonas is still live.
    stage.set(|scene| scene.room = live.clone());
    let mut stopped = call.clone();
    stopped.participants[1].watching = false;
    stage.set(|scene| scene.room = room(&stopped, &s));
    assert!(!stage.shown());
    // Its end, a while later (`END_GRACE`).
    stage.set(|_| {});
    stage.set(|scene| scene.room = over);
    assert!(stage.noticed.lock().unwrap().is_empty());
}

/// The call can say that a Live stopped playing here a moment before it
/// says that it ended: within `END_GRACE` its end is still the view's to
/// say. Back on the call's page the stage shows the end, the view says
/// nothing.
#[test]
fn a_live_that_ends_just_after_it_stopped_playing_says_so() {
    let (call, s) = jonas_live();
    let mut stopped = call.clone();
    stopped.participants[1].watching = false;
    let mut ended = call.clone();
    ended.participants[1].live = None;
    ended.participants[1].watching = false;
    let mut stage = stage("float-ended-grace", call.clone(), &s);
    assert!(stage.shown());
    stage.pass(|scene| scene.room = room(&stopped, &s));
    assert!(stage.noticed.lock().unwrap().is_empty());
    stage.pass(|scene| scene.room = room(&ended, &super::state()));
    stage.h.run_steps(2);
    assert_eq!(
        *stage.noticed.lock().unwrap(),
        ["Live von Jonas ist beendet"]
    );

    stage.noticed.lock().unwrap().clear();
    stage.set(|scene| scene.room = room(&call, &s));
    assert!(stage.shown());
    stage.set(|scene| scene.on_call_page = true);
    assert!(!stage.shown());
    stage.set(|scene| scene.room = room(&ended, &super::state()));
    stage.set(|scene| scene.on_call_page = false);
    assert!(stage.noticed.lock().unwrap().is_empty());
}

/// One pass `dt` seconds after the last (the harness steps 0.25 s).
fn tick(stage: &mut Stage, dt: f64) {
    let now = stage.h.ctx.input(|i| i.time);
    stage.h.input_mut().time = Some(now + dt);
    stage.h.step();
}

/// It comes in rising, glides to a new corner and leaves on "Ausblenden",
/// over about 180 ms; under less motion it is there and gone at once.
#[test]
fn the_view_comes_glides_and_leaves() {
    let (call, s) = jonas_live();
    let mut stage = stage("float-motion", call, &s);
    prefs::update(&stage.h.ctx, |p| p.motion = prefs::Motion::Full);
    let target = stage.view();
    stage.set(|scene| scene.on_call_page = true);
    stage.scene.lock().unwrap().on_call_page = false;
    tick(&mut stage, 0.01);
    tick(&mut stage, 0.05);
    let coming = stage.view();
    assert!(
        coming.top() > target.top(),
        "{coming:?} rises to {target:?}"
    );
    tick(&mut stage, 0.2);
    tick(&mut stage, 0.01);
    assert_eq!(stage.view(), target);

    stage.h.get_by_label(PLACE).focus();
    tick(&mut stage, 0.01);
    stage.h.key_press(egui::Key::ArrowDown);
    tick(&mut stage, 0.01);
    tick(&mut stage, 0.06);
    tick(&mut stage, 0.01);
    let gliding = stage.view();
    tick(&mut stage, 0.2);
    tick(&mut stage, 0.01);
    let there = stage.view();
    assert!(there.top() > target.top() + 100.0, "{there:?}");
    assert!(
        gliding.top() > target.top() && gliding.top() < there.top(),
        "{gliding:?} on the way from {target:?} to {there:?}"
    );

    stage.h.get_by_label(HIDE).click();
    tick(&mut stage, 0.01);
    tick(&mut stage, 0.05);
    assert!(stage.shown(), "it plays its way out first");
    tick(&mut stage, 0.2);
    tick(&mut stage, 0.01);
    assert!(!stage.shown());
    assert_eq!(floating::hidden(&stage.h.ctx), Some(JONAS));

    // Less motion: at once.
    prefs::update(&stage.h.ctx, |p| p.motion = prefs::Motion::Reduce);
    floating::show_again(&stage.h.ctx);
    tick(&mut stage, 0.01);
    tick(&mut stage, 0.01);
    assert_eq!(stage.view(), there);
    stage.h.get_by_label(HIDE).click();
    tick(&mut stage, 0.01);
    tick(&mut stage, 0.01);
    assert!(!stage.shown());
}
