//! Reading on from a jump (GEL-314), against the stand-in API: a context
//! reads older and newer pages, the list takes over once the newest
//! message is there, and "Zurück zur vorherigen Stelle" goes back through
//! the jumps one by one.

use egui::accesskit::Role;
use egui::{Pos2, pos2, vec2};
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use uuid::Uuid;

use super::small_row::testing;
use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, LENA, Reply, click_role, focused_label, launcher, query, wait_for,
    wait_for_label, wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness<'a> = egui_kittest::Harness<'a, Launcher>;

/// #allgemein holds messages 1 to 120; the list loads 71 to 120 first.
const NEWEST: i64 = 120;

fn id(n: i64) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// The number of a message from its id, or of a cursor's message.
fn number(text: &str) -> i64 {
    let tail = &text[text.len() - 12..];
    tail.parse().expect("a message number")
}

/// Where a message link takes the reader: message `n` of #allgemein.
fn link(origin: &str, n: i64) -> String {
    format!("{origin}/s/{HOME}/c/{ALLGEMEIN}?m={}", id(n))
}

/// Message `n`: "Nachricht n", or a link to the message `links` names.
fn row(origin: &str, n: i64, links: &[(i64, i64)]) -> Value {
    let content = links
        .iter()
        .find(|(from, _)| *from == n)
        .map_or_else(|| format!("Nachricht {n}"), |(_, to)| link(origin, *to));
    json!({
        "id": id(n),
        "channel_id": ALLGEMEIN,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T{:02}:{:02}:00Z", 10 + n / 60, n % 60),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

/// The stand-in whose #allgemein answers history pages, before and after
/// a cursor, and contexts of 30 either side; message `from` of each of
/// `links` links to message `to`. `hold` answers each older page only once
/// the test sends on it.
fn api(links: &'static [(i64, i64)], hold: Option<std::sync::mpsc::Receiver<()>>) -> FakeApi {
    let origin = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let seen = origin.clone();
    let hold = parking_lot::Mutex::new(hold);
    let api = FakeApi::start(true, move |method, path, _| {
        let origin = seen.lock().clone();
        let rows = |range: std::ops::RangeInclusive<i64>| -> Vec<Value> {
            range.map(|n| row(&origin, n, links)).collect()
        };
        let messages = format!("/channels/{ALLGEMEIN}/messages");
        match method {
            "GET" if path == messages => {
                let q = query();
                let cursor = |key: &str| q.split('&').find_map(|p| p.strip_prefix(key)).map(number);
                let (from, to) = if let Some(n) = cursor("before=") {
                    if let Some(held) = hold.lock().as_ref() {
                        let _ = held.recv();
                    }
                    ((n - 50).max(1), n - 1)
                } else if let Some(n) = cursor("after=") {
                    (n + 1, (n + 50).min(NEWEST))
                } else {
                    (NEWEST - 49, NEWEST)
                };
                let more = if q.contains("after=") {
                    to < NEWEST
                } else {
                    from > 1
                };
                Some(Reply::json(
                    json!({"messages": rows(from..=to), "has_more": more}),
                ))
            }
            "GET" if path.starts_with(&format!("{messages}/")) && path.ends_with("/context") => {
                let n = number(path.trim_end_matches("/context"));
                let page = rows((n - 30).max(1)..=(n + 30).min(NEWEST));
                Some(Reply::json(json!({
                    "target_id": id(n),
                    "messages": page,
                    "before": "", "after": ""
                })))
            }
            // The search finds two the list has not loaded.
            "GET" if path == format!("/servers/{HOME}/messages/search") => {
                Some(Reply::json(json!({
                    "messages": [row("", 15, links), row("", 40, links)],
                    "has_more": false, "total": 2, "matched": ["nachricht"],
                })))
            }
            _ => workspace(method, path),
        }
    });
    *origin.lock() = api.origin.clone();
    api
}

/// Steps until the link to `href` is in view.
fn wait_for_link(harness: &mut Harness, href: &str) {
    wait_for(harness, href, |h| {
        h.query_by_role_and_label(Role::Link, href).is_some()
    });
}

fn rect(harness: &Harness, role: Role, label: &str) -> egui::Rect {
    harness.get_by_role_and_label(role, label).rect()
}

/// The row is where it was, to the half pixel.
#[track_caller]
fn same_top(now: egui::Rect, was: egui::Rect) {
    assert!((now.top() - was.top()).abs() < 0.5, "{now:?} was {was:?}");
}

/// Wheels `steps` times by `dy` with the pointer at `at`, and lets the
/// smooth scrolling settle.
fn wheel(harness: &mut Harness, at: Pos2, dy: f32, steps: usize) {
    harness.event(egui::Event::PointerMoved(at));
    for _ in 0..steps {
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(30);
}

/// Wheels by `dy` until `done`, letting the API answer between; fails
/// after 100 turns of the wheel.
fn scroll_until(
    harness: &mut Harness,
    at: Pos2,
    dy: f32,
    what: &str,
    done: impl Fn(&Harness) -> bool,
) {
    for _ in 0..100 {
        if done(harness) {
            return;
        }
        wheel(harness, at, dy, 1);
        wait_until_idle(harness);
    }
    panic!("scrolled and never saw {what}");
}

/// Somewhere over the rows: on the row of `label`.
fn over_rows(harness: &Harness, label: &str) -> Pos2 {
    let row = harness.get_by_label(label).rect();
    pos2(row.center().x, row.center().y)
}

fn context_open(harness: &Harness) -> bool {
    super::chat_state(&harness.ctx)
        .lock()
        .contexts
        .contains_key(&ALLGEMEIN.parse::<Uuid>().expect("id"))
}

fn asked(api: &FakeApi, side: &str) -> bool {
    let get = format!("GET /api/channels/{ALLGEMEIN}/messages?{side}=");
    api.asked_starting(&get)
}

/// A jump to a message the list does not hold opens its context; it reads
/// older pages above, with the row on top staying where it is, and newer
/// ones below, until the newest message is there and the list takes over.
#[test]
fn a_context_reads_on_both_ways_and_the_list_takes_over() {
    let _config = TempConfig::new("jump-read-on");
    let (release, held) = std::sync::mpsc::channel::<()>();
    let api = api(&[(120, 40)], Some(held));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    let to_40 = link(&api.origin, 40);
    wait_for_link(&mut harness, &to_40);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, &to_40);
    wait_for_label(&mut harness, "Nachricht 40");
    harness.run_steps(4);
    assert!(context_open(&harness));
    harness.get_by_role_and_label(Role::Button, "Zurück zur vorherigen Stelle");
    harness.get_by_role_and_label(Role::Button, "Zu den neuesten Nachrichten");
    assert!(!asked(&api, "before") && !asked(&api, "after"));

    // Up towards message 10, the oldest of the context: the page above.
    let at = over_rows(&harness, "Nachricht 40");
    // The page above is held: scroll until it was asked for.
    for _ in 0..100 {
        if asked(&api, "before") {
            break;
        }
        wheel(&mut harness, at, 150.0, 1);
    }
    assert!(asked(&api, "before"));
    harness.run_steps(4);
    let top = (10..=40)
        .map(|n| format!("Nachricht {n}"))
        .find(|label| harness.query_by_label(label).is_some())
        .expect("a row in view");
    let before = rect(&harness, Role::Label, &top);
    drop(release);
    wait_until_idle(&mut harness);
    harness.run_steps(4);
    same_top(rect(&harness, Role::Label, &top), before);
    // The rows above came in: message 1 is there.
    scroll_until(&mut harness, at, 400.0, "the first message", |h| {
        h.query_by_label("Nachricht 1").is_some()
    });

    // Down to the newest: the page below, then the list.
    scroll_until(&mut harness, at, -400.0, "the list", |h| !context_open(h));
    assert!(asked(&api, "after"));
    harness.run_steps(4);
    // The way back to the end of the list stays.
    harness.get_by_role_and_label(Role::Button, "Zurück zur vorherigen Stelle");
}

/// From the list to the original of a message, on to its original, and
/// back the same way, twice; each place as the reader left it.
#[test]
fn going_back_retraces_the_jumps_one_by_one() {
    let _config = TempConfig::new("jump-back");
    let api = api(&[(120, 40), (40, 15)], None);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    let (to_40, to_15) = (link(&api.origin, 40), link(&api.origin, 15));
    wait_for_link(&mut harness, &to_40);
    wait_until_idle(&mut harness);
    for _ in 0..2 {
        assert!(
            harness
                .query_by_label("Zurück zur vorherigen Stelle")
                .is_none()
        );
        click_role(&mut harness, Role::Link, &to_40);
        wait_for_link(&mut harness, &to_15);
        wait_until_idle(&mut harness);
        harness.run_steps(4);
        // Read on a little: the way back keeps that, not the middle.
        let at = rect(&harness, Role::Link, &to_15).center();
        wheel(&mut harness, at, -120.0, 1);
        let framed = rect(&harness, Role::Link, &to_15);
        assert!(framed.center().y < at.y - 50.0, "{framed:?} {at:?}");
        click_role(&mut harness, Role::Link, &to_15);
        wait_for_label(&mut harness, "Nachricht 15");
        wait_until_idle(&mut harness);

        // Back to the context of 40, as it was.
        click_role(&mut harness, Role::Button, "Zurück zur vorherigen Stelle");
        wait_for_link(&mut harness, &to_15);
        wait_until_idle(&mut harness);
        harness.run_steps(4);
        same_top(rect(&harness, Role::Link, &to_15), framed);
        assert!(harness.query_by_label("Nachricht 15").is_none());

        // Back to the end of the list.
        click_role(&mut harness, Role::Button, "Zurück zur vorherigen Stelle");
        wait_for(&mut harness, "the list", |h| !context_open(h));
        wait_for_link(&mut harness, &to_40);
        harness.run_steps(4);
        assert!(
            harness
                .query_by_label("Zurück zur vorherigen Stelle")
                .is_none()
        );
        assert!(
            harness
                .query_by_label("Zu den neuesten Nachrichten")
                .is_none()
        );
    }
}

/// A place in the list comes back with its row where it was; "Zu den
/// neuesten Nachrichten" over a context closes it and forgets the way back.
#[test]
fn the_list_comes_back_where_the_reader_left_it() {
    let _config = TempConfig::new("jump-back-list");
    let api = api(&[(110, 80), (80, 16), (16, 40)], None);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    let (to_80, to_16, to_40) = (
        link(&api.origin, 80),
        link(&api.origin, 16),
        link(&api.origin, 40),
    );
    wait_for_label(&mut harness, "Nachricht 120");
    wait_until_idle(&mut harness);
    let at = over_rows(&harness, "Nachricht 120");
    // Away from the end, message 110 still in view.
    scroll_until(
        &mut harness,
        at,
        60.0,
        "message 110 away from the end",
        |h| {
            h.query_by_role_and_label(Role::Button, "Zu den neuesten Nachrichten")
                .is_some()
                && h.query_by_role_and_label(Role::Link, &to_80).is_some()
        },
    );
    harness.run_steps(4);
    let left = rect(&harness, Role::Link, &to_80);
    // Message 80 is in the list: the list goes there.
    click_role(&mut harness, Role::Link, &to_80);
    wait_for_link(&mut harness, &to_16);
    harness.run_steps(4);
    assert!(!context_open(&harness));
    click_role(&mut harness, Role::Button, "Zurück zur vorherigen Stelle");
    wait_for_link(&mut harness, &to_80);
    harness.run_steps(4);
    same_top(rect(&harness, Role::Link, &to_80), left);
    assert!(
        harness
            .query_by_label("Zurück zur vorherigen Stelle")
            .is_none()
    );

    // Three jumps deep, then straight to the newest messages.
    click_role(&mut harness, Role::Link, &to_80);
    wait_for_link(&mut harness, &to_16);
    harness.run_steps(4);
    click_role(&mut harness, Role::Link, &to_16);
    wait_for_link(&mut harness, &to_40);
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Link, &to_40);
    wait_for_label(&mut harness, "Nachricht 40");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Zu den neuesten Nachrichten");
    wait_for(&mut harness, "the list", |h| !context_open(h));
    wait_for_label(&mut harness, "Nachricht 120");
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Zurück zur vorherigen Stelle")
            .is_none()
    );
}

/// The app with the two hits of "Nachricht" beside the chat, and where the
/// newest message stands in it.
fn looked_up(api: &FakeApi) -> (Harness<'static>, egui::Rect) {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachricht 120");
    wait_until_idle(&mut harness);
    click_role(&mut harness, Role::Button, "Suche");
    wait_for(&mut harness, "the field with the keyboard", |h| {
        focused_label(h).as_deref() == Some("Suchen")
    });
    harness.event(egui::Event::Text("Nachricht".into()));
    wait_for(&mut harness, "the hits", |h| testing::rows(h).len() == 2);
    wait_until_idle(&mut harness);
    let was = rect(&harness, Role::Label, "Nachricht 120");
    (harness, was)
}

/// The chat shows the hit under the pointer among its neighbours, one after
/// another; Esc closes the look-up and the chat stands where it did.
#[test]
fn the_chat_follows_the_hits_until_esc_goes_back() {
    let _config = TempConfig::new("lookup-follow");
    let api = api(&[], None);
    let (mut harness, was) = looked_up(&api);
    for (hit, neighbour) in [
        ("#allgemein: Nachricht 40", "Nachricht 41"),
        ("#allgemein: Nachricht 15", "Nachricht 16"),
    ] {
        testing::point(&mut harness, hit);
        wait_for_label(&mut harness, neighbour);
        assert_eq!(testing::rows(&harness).len(), 2, "the hits stay");
    }
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the look-up to close", |h| {
        h.query_by_label("Suchen").is_none()
    });
    wait_for_label(&mut harness, "Nachricht 120");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Nachricht 16").is_none());
    same_top(rect(&harness, Role::Label, "Nachricht 120"), was);
    assert!(
        harness
            .query_by_label("Zurück zur vorherigen Stelle")
            .is_none()
    );
}

/// A press stays: Esc closes the look-up alone, and the way back is offered
/// in the chat.
#[test]
fn a_pressed_hit_stays_after_the_look_up_closes() {
    let _config = TempConfig::new("lookup-stay");
    let api = api(&[], None);
    let (mut harness, _) = looked_up(&api);
    testing::press(&mut harness, "#allgemein: Nachricht 40");
    wait_for_label(&mut harness, "Nachricht 41");
    wait_until_idle(&mut harness);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the look-up to close", |h| {
        h.query_by_label("Suchen").is_none()
    });
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label("Nachricht 41").is_some());
    harness.get_by_role_and_label(Role::Button, "Zurück zur vorherigen Stelle");
}

/// In a context a reaction of one's own says so, as in the list.
#[test]
fn a_context_knows_the_readers_own_reaction() {
    let _config = TempConfig::new("jump-own-reaction");
    let api = FakeApi::start(true, |method, path, _| {
        let messages = format!("/channels/{ALLGEMEIN}/messages");
        if method == "GET" && path == format!("{messages}/{}/context", id(40)) {
            let mut there = row("", 40, &[]);
            there["reactions"] = json!([{"emoji": "👍", "user_ids": [LENA]}]);
            return Some(Reply::json(json!({
                "target_id": id(40), "messages": [there], "before": "", "after": ""
            })));
        }
        if method == "GET" && path == messages {
            return Some(Reply::json(
                json!({"messages": [row("", NEWEST, &[])], "has_more": true}),
            ));
        }
        workspace(method, path)
    });
    let at = format!("/s/{HOME}/c/{ALLGEMEIN}?m={}", id(40));
    let mut harness = launcher(&api, &at);
    wait_for_label(&mut harness, "Nachricht 40");
    assert!(context_open(&harness));
    let mine = harness.query_by_label_contains("1 Reaktion, du hast reagiert");
    assert!(mine.is_some());
}
