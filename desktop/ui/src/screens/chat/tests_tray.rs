//! The composer's tray in the running app: the emoji in the field itself.

use egui::{Event, Key, Rect, vec2};
use egui_kittest::kittest::Queryable;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, click, launcher, painted_texts, wait_for, wait_for_label,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

const LAST: &str = "Das ist die letzte Nachricht.";

fn opened() -> Harness<'static> {
    let api = FakeApi::start(true, |method, path, _| {
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            return Some(Reply::json(serde_json::json!({
                "messages": [{
                    "id": "00000000-0000-4000-8000-000000000001", "channel_id": ALLGEMEIN,
                    "author": {
                        "id": "00000000-0000-4000-8000-00000000007c",
                        "name": "Jonas", "avatar_url": null,
                    },
                    "content": LAST, "created_at": "2026-11-05T10:00:00Z",
                    "edited_at": null, "revision": 0, "created_order": 1,
                }],
                "has_more": false,
            })));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply.body.get_mut("permissions") {
            *list = serde_json::json!(["send_messages", "add_reactions"]);
        }
        Some(reply)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut h, "Nachricht an #allgemein");
    wait_until_idle(&mut h);
    h
}

fn open_emoji(h: &mut Harness) {
    click(h, "Emoji einfügen");
    wait_for_label(h, "Emoji suchen");
    h.run_steps(20);
}

fn draft(h: &Harness) -> String {
    let state = super::chat_state(&h.ctx);
    let mut chat = state.lock();
    let channel = ALLGEMEIN.parse().expect("an id");
    chat.composers.entry(channel).or_default().draft.clone()
}

/// The emoji in sight: the cells' names are not drawn, so by their place.
fn rows_in_sight(h: &Harness) -> usize {
    let texts = painted_texts(h);
    let mut tops: Vec<i32> = texts
        .iter()
        .filter(|(text, _)| super::emoji::only_emoji(text) == Some(1))
        .map(|(_, rect)| rect.center().y.round() as i32)
        .collect();
    tops.sort_unstable();
    tops.dedup();
    tops.len()
}

fn typed(h: &mut Harness, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

/// `:herz` in the draft filters the open emoji; Enter takes the first in its
/// place and sends nothing.
#[test]
fn a_name_typed_in_the_draft_filters_the_tray() {
    let _config = TempConfig::new("tray-typed");
    let mut h = opened();
    typed(&mut h, "hallo :herz");
    wait_for(&mut h, "the draft", |h| draft(h) == "hallo :herz");
    open_emoji(&mut h);
    h.ctx.memory_mut(|m| {
        let channel = ALLGEMEIN.parse().expect("an id");
        m.request_focus(super::composer::edit_id(channel));
    });
    h.run_steps(2);
    assert!(h.query_by_label("grinsendes Gesicht").is_none());
    h.key_press(Key::Enter);
    h.run_steps(3);
    let now = draft(&h);
    let emoji = now.strip_prefix("hallo ").expect("the word before it");
    assert_eq!(super::emoji::only_emoji(emoji), Some(1), "{now:?}");
    wait_for(&mut h, "the tray to close", |h| {
        h.query_by_label("Emoji suchen").is_none()
    });
}

/// Esc closes the tray and gives the draft the keyboard back; so does the
/// button, and a press on the messages closes it too.
#[test]
fn the_tray_closes_with_esc_and_a_press_outside() {
    let _config = TempConfig::new("tray-closes");
    let mut h = opened();
    let shut = |h: &Harness| h.query_by_label("Emoji suchen").is_none();
    open_emoji(&mut h);
    h.key_press(Key::Escape);
    wait_for(&mut h, "the tray to close", shut);
    typed(&mut h, "ja");
    assert_eq!(draft(&h), "ja");
    open_emoji(&mut h);
    crate::app::testkit::press_at(&mut h, egui::pos2(800.0, 300.0));
    wait_for(&mut h, "the tray to close", shut);
}

/// In the smallest window four rows of emoji are in sight, inside the
/// window, and the last message is still there above them.
#[test]
fn the_smallest_window_shows_four_rows_and_the_last_message() {
    let _config = TempConfig::new("tray-small");
    let mut h = opened();
    h.set_size(vec2(480.0, 360.0));
    h.run_steps(5);
    open_emoji(&mut h);
    assert!(rows_in_sight(&h) >= 4, "{}", rows_in_sight(&h));
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(480.0, 360.0));
    let field = h.get_by_label("Emoji suchen").rect();
    assert!(window.contains_rect(field), "{field:?}");
    let last = painted_texts(&h)
        .into_iter()
        .find(|(text, _)| text == LAST)
        .map(|(_, rect)| rect);
    assert!(last.is_some_and(|last| last.bottom() < field.top()));
    // A click reaches it: the cell picks.
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(super::emoji::only_emoji(&draft(&h)), Some(1));
}

/// With a draft of many lines there is less room for the tray: it gets
/// lower instead of lying over the page's header.
#[test]
fn a_long_draft_leaves_the_header_free() {
    let _config = TempConfig::new("tray-long-draft");
    let mut h = opened();
    h.set_size(vec2(480.0, 360.0));
    h.run_steps(5);
    typed(&mut h, "eins\nzwei\ndrei\nvier");
    open_emoji(&mut h);
    let field = h.get_by_label("Emoji suchen").rect();
    assert!(field.top() > super::header::HEIGHT + 8.0, "{field:?}");
}
