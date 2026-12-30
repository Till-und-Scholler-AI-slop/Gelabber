//! The side columns and the call bar on their way (GEL-909): they slide,
//! the page goes along at the width it ends with, and under reduced motion
//! everything is at its place in the first frame.

use egui_kittest::kittest::Queryable;
use gelabber_i18n::{chat, members, shell};

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, focused_label, launcher, press_at, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::layout::{MEMBERS_WIDTH, RAIL_WIDTH, SIDEBAR_WIDTH};
use crate::screens::settings::prefs::{self, Motion};
use crate::setup::Launcher;

type H = egui_kittest::Harness<'static, Launcher>;

/// The channel's page in a window `w` × `h`.
fn app(name: &str, w: f32, h: f32) -> (TempConfig, FakeApi, H) {
    let config = TempConfig::new(name);
    let api = FakeApi::start(true, |m, p, _| workspace(m, p));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    harness.set_size(egui::vec2(w, h));
    wait_until_idle(&mut harness);
    (config, api, harness)
}

fn rect(h: &H, label: &str) -> egui::Rect {
    h.get_by_label(label).rect()
}

fn owner() -> String {
    members::row_owner_profile_label("Lena")
}

fn press(h: &mut H, label: &str, frames: usize) {
    h.get_by_label(label).click();
    h.run_steps(frames);
}

/// How wide the page is laid out: its header runs from one list's button to
/// the other's.
fn page_width(h: &H) -> f32 {
    let header = |label: &str| h.query_by_label(label).map(|n| n.rect().right());
    let right = header(chat::header_members_hide()).or(header(chat::header_members_show()));
    right.expect("the header") - rect(h, shell::channel_list_toggle()).left()
}

#[test]
fn the_channel_list_slides_and_turns_round_half_way() {
    let (_config, _api, mut h) = app("columns-list", 1280.0, 720.0);
    let list = shell::channel_list_toggle();
    let edge = |h: &H| rect(h, list).left() - 12.0;
    assert_eq!(edge(&h), RAIL_WIDTH + SIDEBAR_WIDTH);
    let narrow = page_width(&h);
    let row = rect(&h, "musik").right();

    press(&mut h, list, 4);
    let closing = edge(&h);
    assert!(RAIL_WIDTH < closing && closing < RAIL_WIDTH + SIDEBAR_WIDTH);
    let end = page_width(&h);
    assert!(end > narrow, "the page wraps once, for its end width");
    // The rows go along under the rail.
    assert!(rect(&h, "musik").right() < row, "{row}");

    // Pressed again on the way, it comes back from where it is.
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
        egui::Key::S,
    );
    let mut turned = closing;
    let back = loop {
        h.step();
        let now = edge(&h);
        if now > turned {
            break now;
        }
        turned = now;
    };
    assert!(turned > RAIL_WIDTH, "turned before it was gone");
    assert!(back - turned < 100.0, "no jump: {turned} {back}");
    wait_until_idle(&mut h);
    assert_eq!(edge(&h), RAIL_WIDTH + SIDEBAR_WIDTH);
    assert!((page_width(&h) - narrow).abs() < 0.1);

    press(&mut h, list, 1);
    wait_until_idle(&mut h);
    assert_eq!(edge(&h), RAIL_WIDTH);
    assert!((page_width(&h) - end).abs() < 0.1);
    assert!(h.query_by_label("musik").is_none());
}

#[test]
fn the_member_list_slides() {
    let (_config, _api, mut h) = app("columns-members", 1280.0, 720.0);
    let left = |h: &H| rect(h, &owner()).left();
    let open = left(&h);
    press(&mut h, chat::header_members_hide(), 4);
    let closing = left(&h);
    assert!(open < closing && closing < open + MEMBERS_WIDTH);
    wait_until_idle(&mut h);
    assert!(h.query_by_label(&owner()).is_none());
    press(&mut h, chat::header_members_show(), 3);
    let opening = left(&h);
    assert!(open < opening && opening < open + MEMBERS_WIDTH);
    wait_until_idle(&mut h);
    assert_eq!(left(&h), open);
}

#[test]
fn with_reduced_motion_the_columns_are_there_at_once() {
    let (_config, _api, mut h) = app("columns-reduced", 1280.0, 720.0);
    prefs::update(&h.ctx, |p| p.motion = Motion::Reduce);
    h.run_steps(2);
    // The click arrives in one frame, the next one draws its end.
    press(&mut h, shell::channel_list_toggle(), 2);
    assert_eq!(
        rect(&h, shell::channel_list_toggle()).left(),
        RAIL_WIDTH + 12.0
    );
    assert!(h.query_by_label("musik").is_none());
    press(&mut h, chat::header_members_hide(), 2);
    assert!(h.query_by_label(&owner()).is_none());
}

/// A narrow window lays the channel list over the page, where a click beside
/// it closes it, and gives the member list the page's place, with a way
/// back. Esc closes both (sh28).
#[test]
fn a_narrow_window_closes_its_lists_by_click_and_by_escape() {
    let (_config, _api, mut h) = app("columns-drawers", 640.0, 480.0);
    let list = shell::channel_list_toggle();
    let cases = [
        (chat::header_members_show(), owner(), None),
        (list, "musik".to_owned(), Some(egui::pos2(600.0, 240.0))),
    ];
    for (button, inside, beside) in cases {
        press(&mut h, button, 1);
        wait_until_idle(&mut h);
        assert!(h.query_by_label(&inside).is_some(), "{button} opens");
        match beside {
            Some(beside) => press_at(&mut h, beside),
            None => h.get_by_label("Zurück").click(),
        }
        wait_until_idle(&mut h);
        assert!(h.query_by_label(&inside).is_none(), "a click");

        press(&mut h, button, 1);
        wait_until_idle(&mut h);
        h.key_press(egui::Key::Escape);
        wait_until_idle(&mut h);
        assert!(h.query_by_label(&inside).is_none(), "Esc");
    }
    assert_eq!(focused_label(&h).as_deref(), Some(list));
}

/// The bar comes up from below and goes back there, the message field with
/// it, also when the call it showed is gone (mv17).
#[test]
fn the_call_bar_lifts_the_message_field() {
    let (_config, _api, mut h) = app("columns-bar", 1280.0, 720.0);
    // The last line on the page: that of the message field.
    let page = |h: &H| {
        let texts = crate::app::testkit::painted_texts(h).into_iter();
        texts.filter(|(_, at)| (300.0..1000.0).contains(&at.left()))
    };
    let last = page(&h).max_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom()));
    let (words, at) = last.expect("a message field");
    let down = at.bottom();
    let field = |h: &H| {
        let line = page(h).find(|(text, _)| *text == words);
        line.expect("the message field").1.bottom()
    };
    let call = h.state_mut().app().expect("the app").call().clone();
    let set = |lost: bool| {
        call.set_state(gelabber_call::CallState {
            lost_call: lost.then(|| gelabber_call::LostCall {
                server: HOME.parse().expect("uuid"),
                channel: ALLGEMEIN.parse().expect("uuid"),
                cause: gelabber_call::logic::LostCause::ServerDown,
            }),
            ..Default::default()
        });
    };
    let bar = crate::theme::layout::DOCK_HEIGHT;
    set(true);
    h.run_steps(4);
    let rising = field(&h);
    assert!(down - bar < rising && rising < down, "{rising} {down}");
    wait_until_idle(&mut h);
    assert_eq!(field(&h), down - bar);
    set(false);
    h.run_steps(4);
    let sinking = field(&h);
    assert!(down - bar < sinking && sinking < down, "{sinking} {down}");
    wait_until_idle(&mut h);
    assert_eq!(field(&h), down);
}
