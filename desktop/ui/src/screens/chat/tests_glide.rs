//! What the history list lets glide, and that it stands still for whoever
//! reads further up.

use egui::{Rect, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, Reply, SPIELE, click, click_role, launcher, painted_texts,
    wait_for, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::screens::settings::prefs::{self, Motion};
use crate::setup::Launcher;

type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

const COUNT: u64 = 40;

fn id(n: u64) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn message(n: u64) -> Value {
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": format!("Nachricht {n}."),
        "created_at": format!("2026-11-05T10:{n:02}:00Z"),
        "edited_at": null, "revision": 0, "created_order": n,
    })
}

/// #allgemein with 40 messages, at its end.
fn opened(motion: Motion) -> (Harness<'static>, FakeApi) {
    let api = FakeApi::with_gateway(true, |method, path, _| {
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            let messages: Vec<Value> = (1..=COUNT).map(message).collect();
            return Some(Reply::json(
                json!({"messages": messages, "has_more": false}),
            ));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply.body.get_mut("permissions") {
            *list = json!(["send_messages", "add_reactions"]);
        }
        Some(reply)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    prefs::update(&h.ctx, |p| p.motion = motion);
    wait_for(&mut h, "the messages", |h| row(h, COUNT).is_some());
    wait_for(&mut h, "the socket", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_until_idle(&mut h);
    h.run_steps(30);
    (h, api)
}

/// Where the text of message `n` is painted.
fn row(h: &Harness, n: u64) -> Option<Rect> {
    let text = format!("Nachricht {n}.");
    let mut texts = painted_texts(h).into_iter();
    texts.find(|(t, _)| *t == text).map(|(_, rect)| rect)
}

fn top(h: &Harness, n: u64) -> f32 {
    row(h, n).unwrap_or_else(|| panic!("message {n}")).top()
}

fn arrives(api: &FakeApi, n: u64) {
    api.gateway.push(json!({
        "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": EPOCH, "i": id(n),
        "d": message(n),
    }));
}

fn deleted(api: &FakeApi, n: u64) {
    api.gateway.push(json!({
        "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": EPOCH, "i": id(n),
    }));
}

/// The tops of message `n`, frame by frame from the first one that differs
/// from now, for 20 frames.
fn way(h: &mut Harness, n: u64) -> Vec<f32> {
    let start = top(h, n);
    wait_for(h, "a movement", |h| (top(h, n) - start).abs() > 0.01);
    let mut tops = vec![start];
    for _ in 0..20 {
        tops.push(top(h, n));
        h.step();
    }
    tops
}

/// It moves on every frame, always the same way, and arrives.
#[track_caller]
fn glides(tops: &[f32]) {
    let (start, end) = (tops[0], *tops.last().unwrap());
    let whole = end - start;
    assert!(whole.abs() > 10.0, "{tops:?}");
    let steps: Vec<f32> = tops.windows(2).map(|w| (w[1] - w[0]) / whole).collect();
    assert!(steps.iter().all(|s| *s >= -0.01), "{tops:?}");
    assert!(steps[0] < 0.6, "{tops:?}");
    let middle = tops.iter().filter(|t| {
        let share = (**t - start) / whole;
        (0.05..0.95).contains(&share)
    });
    assert!(middle.count() >= 3, "{tops:?}");
}

fn scroll(h: &mut Harness, dy: f32) {
    let at = row(h, COUNT - 4).unwrap().center();
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
}

#[test]
fn a_new_message_pushes_the_others_up() {
    let _config = TempConfig::new("glide-new");
    let (mut h, api) = opened(Motion::Full);
    arrives(&api, COUNT + 1);
    glides(&way(&mut h, COUNT));
    assert!(row(&h, COUNT + 1).is_some());
}

#[test]
fn a_new_message_is_there_at_once_under_reduced_motion() {
    let _config = TempConfig::new("glide-reduced");
    let (mut h, api) = opened(Motion::Reduce);
    arrives(&api, COUNT + 1);
    let tops = way(&mut h, COUNT);
    assert!(tops[1..].iter().all(|t| *t == tops[1]), "{tops:?}");
}

#[test]
fn a_deleted_message_closes_its_gap() {
    let _config = TempConfig::new("glide-deleted");
    let (mut h, api) = opened(Motion::Full);
    let below = top(&h, COUNT);
    deleted(&api, COUNT - 2);
    glides(&way(&mut h, COUNT - 3));
    assert!(row(&h, COUNT - 2).is_none());
    assert_eq!(top(&h, COUNT), below);
}

/// Scrolled up, a new message moves nothing; the jump to it glides.
#[test]
fn further_up_nothing_moves() {
    let _config = TempConfig::new("glide-up");
    let (mut h, api) = opened(Motion::Full);
    scroll(&mut h, 300.0);
    h.run_steps(30);
    let seen = COUNT - 12;
    let stands = top(&h, seen);
    arrives(&api, COUNT + 1);
    wait_for(&mut h, "the count", |h| {
        h.query_by_label("1 neue Nachricht").is_some()
    });
    for _ in 0..20 {
        assert_eq!(top(&h, seen), stands);
        h.step();
    }
    click_role(&mut h, egui::accesskit::Role::Button, "1 neue Nachricht");
    let mut tops = Vec::new();
    for _ in 0..30 {
        tops.extend(row(&h, COUNT).map(|r| r.top()));
        h.step();
    }
    let (first, last) = (tops[0], *tops.last().unwrap());
    let middle = tops
        .iter()
        .filter(|t| **t < first - 0.5 && **t > last + 0.5);
    assert!(middle.count() >= 3, "{tops:?}");
}

/// The writing field has the focus and the list is scrolled up: only the row
/// under the pointer has its bar, or none.
#[test]
fn one_row_has_the_bar() {
    let _config = TempConfig::new("glide-bar");
    let (mut h, _api) = opened(Motion::Full);
    click(&mut h, "Nachricht an #allgemein");
    let bars = |h: &Harness| h.query_all_by_label("Weitere Aktionen").count();
    for _ in 0..12 {
        scroll(&mut h, 7.0);
        h.run_steps(20);
        assert_eq!(bars(&h), 1);
    }
    h.event(egui::Event::PointerGone);
    h.run_steps(4);
    assert_eq!(bars(&h), 0);
}

/// Whoever scrolls up while the list still glides goes on from there.
#[test]
fn scrolling_takes_over_a_glide() {
    let _config = TempConfig::new("glide-taken");
    let (mut h, api) = opened(Motion::Full);
    let start = top(&h, COUNT);
    arrives(&api, COUNT + 1);
    wait_for(&mut h, "a movement", |h| top(h, COUNT) != start);
    let mut last = top(&h, COUNT);
    scroll(&mut h, 40.0);
    h.step();
    for _ in 0..30 {
        let now = top(&h, COUNT);
        assert!(now >= last - 0.01, "{now} after {last}");
        last = now;
        h.step();
    }
}

/// A page that is there at once shows no placeholders; one that takes longer
/// shows them, and the messages fade in over them.
#[test]
fn placeholders_wait() {
    let _config = TempConfig::new("glide-placeholders");
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = parking_lot::Mutex::new(held);
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "GET" && path == format!("/channels/{SPIELE}/messages") {
            let _ = held.lock().recv();
            let messages: Vec<Value> = (1..=COUNT).map(message).collect();
            return Some(Reply::json(
                json!({"messages": messages, "has_more": false}),
            ));
        }
        workspace(method, path)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    prefs::update(&h.ctx, |p| p.motion = Motion::Full);
    wait_for(&mut h, "the channel", |h| {
        h.query_by_label("Noch keine Nachrichten. Schreib die erste.")
            .is_some()
            || painted_texts(h)
                .iter()
                .any(|(t, _)| t.starts_with("Noch keine"))
    });
    let pictures = |h: &Harness| {
        let shapes = &h.output().shapes;
        let round = |s: &egui::Shape| matches!(s, egui::Shape::Circle(c) if c.radius == 18.0);
        shapes.iter().filter(|s| round(&s.shape)).count()
    };
    let before = pictures(&h);
    let app = h.state_mut().app().expect("the app");
    app.navigate(&format!("/s/{HOME}/c/{SPIELE}"));
    for _ in 0..8 {
        h.step();
        assert_eq!(pictures(&h), before);
    }
    h.run_steps(15);
    assert!(pictures(&h) > 3);
    release.send(()).unwrap();
    wait_for(&mut h, "the messages", |h| row(h, COUNT).is_some());
    assert!(pictures(&h) > 3, "they go as the messages come");
    h.run_steps(10);
    assert_eq!(pictures(&h), before);
}

/// Message `n` as someone reacted to it.
fn reacted(api: &FakeApi, n: u64) {
    let mut changed = message(n);
    changed["revision"] = json!(1);
    changed["reactions"] =
        json!([{"emoji": "👍", "user_ids": ["00000000-0000-4000-8000-00000000007c"]}]);
    api.gateway.push(json!({
        "op": "e", "t": "e", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": EPOCH, "i": id(n),
        "d": changed,
    }));
}

/// The first reaction makes a row higher: at the end of the list the rows
/// above make room, the row below stands.
#[test]
fn a_first_reaction_pushes_the_rows_above_up() {
    let _config = TempConfig::new("glide-reaction");
    let (mut h, api) = opened(Motion::Full);
    let below = top(&h, COUNT);
    reacted(&api, COUNT - 2);
    glides(&way(&mut h, COUNT - 3));
    assert_eq!(top(&h, COUNT), below);
}

#[test]
fn a_first_reaction_moves_nothing_further_up() {
    let _config = TempConfig::new("glide-reaction-up");
    let (mut h, api) = opened(Motion::Full);
    scroll(&mut h, 300.0);
    h.run_steps(30);
    let seen = COUNT - 12;
    let stands = top(&h, seen);
    reacted(&api, COUNT - 11);
    wait_for(&mut h, "the reaction", |h| {
        painted_texts(h).iter().any(|(t, _)| t == "👍")
    });
    for _ in 0..20 {
        assert_eq!(top(&h, seen), stands);
        h.step();
    }
}
