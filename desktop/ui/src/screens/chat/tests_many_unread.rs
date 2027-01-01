//! More unread messages than the server counts (GEL-1048): #allgemein
//! opens around the first of them, and reads on to the newest one.

use egui::{Key, Modifiers};
use egui_kittest::kittest::Queryable;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::app::testkit::{
    ALLGEMEIN, EPOCH, FakeApi, HOME, LENA, Reply, click, draws_on, gone, launcher, painted_texts,
    query, wait_for, wait_for_label, wait_until_idle, wait_until_still, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type Harness = egui_kittest::Harness<'static, Launcher>;

const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
const TO_NEWEST: &str = "Zu den neuesten Nachrichten";
/// Message n was written n minutes later.
const START: i64 = 1_760_000_000;
const NEW: &str = "Neue Nachrichten";

/// #allgemein at the stand-in: messages 1 to `newest`, Lena read up to
/// `read`, or joined at the first one and read nothing.
struct Room {
    newest: i64,
    read: Option<i64>,
    deleted: Vec<i64>,
    /// Lena's messages, by number.
    sent: Vec<(i64, Value)>,
    /// Requests that contain it fail.
    fails: &'static str,
    /// The requests for messages, oldest first: "newest", "around 250",
    /// "before 220", "after 280".
    asked: Vec<String>,
    /// The messages the channel was marked read up to.
    marked: Vec<Option<i64>>,
}

type Shared = Arc<Mutex<Room>>;

fn id(n: i64) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

fn time(n: i64) -> String {
    let at = chrono::DateTime::from_timestamp(START + n * 60, 0).expect("a time");
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn number(text: &str) -> i64 {
    let tail = &text[text.len() - 12..];
    tail.parse().expect("a message number")
}

fn row(n: i64) -> Value {
    json!({
        "id": id(n), "channel_id": ALLGEMEIN,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": format!("Nachricht {n}"), "created_at": time(n), "edited_at": null,
        "revision": 0, "created_order": n,
    })
}

impl Room {
    fn rows(&self, range: std::ops::RangeInclusive<i64>) -> Vec<Value> {
        range
            .filter(|n| (1..=self.newest).contains(n) && !self.deleted.contains(n))
            .map(|n| {
                let sent = self.sent.iter().find(|(at, _)| *at == n);
                sent.map_or_else(|| row(n), |(_, sent)| sent.clone())
            })
            .collect()
    }

    fn page(&self) -> Value {
        let q = query();
        let limit = q.split('&').find_map(|p| p.strip_prefix("limit="));
        let limit: i64 = limit.map_or(50, |n| n.parse().expect("a limit"));
        if let Some(before) = cursor(&q, "before=") {
            self.before(before, limit as usize)
        } else if let Some(after) = cursor(&q, "after=") {
            let mut rows = self.rows(after + 1..=self.newest);
            let has_more = rows.len() > limit as usize;
            rows.truncate(limit as usize);
            json!({"messages": rows, "has_more": has_more})
        } else {
            self.before(self.newest + 1, limit as usize)
        }
    }

    /// The last `limit` messages before `n`.
    fn before(&self, n: i64, limit: usize) -> Value {
        let mut rows = self.rows(1..=n - 1);
        let older = rows.len().saturating_sub(limit);
        json!({"messages": rows.split_off(older), "has_more": older > 0})
    }

    /// Message `n` with 30 on each side.
    fn around(&self, n: i64) -> Vec<Value> {
        let mut rows = self.rows(n..=self.newest);
        rows.truncate(31);
        let mut all = self.before(n, 30)["messages"].take();
        let all = all.as_array_mut().expect("messages");
        all.append(&mut rows);
        std::mem::take(all)
    }

    fn answer(&mut self, method: &str, path: &str, body: &str) -> Option<Reply> {
        let messages = format!("/channels/{ALLGEMEIN}/messages");
        if (method, path) == ("GET", "/messages/unread") {
            let unread = self.newest - self.read.unwrap_or(0);
            return Some(Reply::json(json!([{
                "channel_id": ALLGEMEIN, "server_id": HOME,
                "read_message_id": self.read.map(id), "read_at": self.read.map(time),
                "read_order": self.read.unwrap_or(0),
                "membership_at": time(0), "latest_order": self.newest,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": unread.min(100), "mention_count": 0,
            }])));
        }
        if method == "GET" && path.starts_with(&messages) {
            let at = path.strip_suffix("/context").map(number);
            let q = query();
            let what = match (at, cursor(&q, "before="), cursor(&q, "after=")) {
                (Some(n), ..) => format!("around {n}"),
                (_, Some(n), _) => format!("before {n}"),
                (.., Some(n)) => format!("after {n}"),
                _ => "newest".into(),
            };
            let fails = !self.fails.is_empty() && what.contains(self.fails);
            self.asked.push(what);
            if fails {
                return Some(Reply::error(503, "internal"));
            }
            return Some(match at {
                Some(n) if self.deleted.contains(&n) => Reply::error(404, "not_found"),
                Some(n) => Reply::json(json!({
                    "target_id": id(n), "messages": self.around(n),
                    "before": "", "after": "",
                })),
                None => Reply::json(self.page()),
            });
        }
        if (method, path) == ("POST", &*messages) {
            let body: Value = serde_json::from_str(body).ok()?;
            self.newest += 1;
            let mut sent = row(self.newest);
            sent["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
            sent["content"] = body["content"].clone();
            sent["nonce"] = body["nonce"].clone();
            self.sent.push((self.newest, sent.clone()));
            return Some(Reply::json(sent));
        }
        if (method, path) == ("PUT", &*format!("/channels/{ALLGEMEIN}/read")) {
            let body: Value = serde_json::from_str(body).ok()?;
            self.marked.push(body["message_id"].as_str().map(number));
        }
        let mut reply = workspace(method, path)?;
        let rights = reply.body.get_mut("permissions");
        if let Some(list) = rights.and_then(|p| p.as_array_mut()) {
            list.push(json!("send_messages"));
        }
        Some(reply)
    }
}

/// The message a cursor `<time>|<id>` stands at. With the nil id it stands
/// before the message of that time.
fn cursor(query: &str, side: &str) -> Option<i64> {
    let at = query.split('&').find_map(|p| p.strip_prefix(side))?;
    let at = at.replace("%3A", ":").replace("%7C", "|");
    let (at, id) = at.split_once('|').expect("a cursor");
    let at = chrono::DateTime::parse_from_rfc3339(at).expect("its time");
    let n = (at.timestamp() - START) / 60;
    let nil = number(id) == 0;
    Some(if nil && side == "after=" { n - 1 } else { n })
}

fn room(newest: i64, read: Option<i64>) -> Shared {
    Arc::new(Mutex::new(Room {
        newest,
        read,
        deleted: vec![],
        sent: vec![],
        fails: "",
        asked: vec![],
        marked: vec![],
    }))
}

fn api(room: &Shared) -> FakeApi {
    let room = room.clone();
    FakeApi::with_gateway(true, move |method, path, body| {
        room.lock().answer(method, path, body)
    })
}

/// The app in #musik goes to #allgemein: open, live, and settled.
fn open(api: &FakeApi) -> Harness {
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{MUSIK}"));
    wait_until_idle(&mut harness);
    go(&mut harness, ALLGEMEIN);
    wait_for(&mut harness, "the subscription", |_| {
        api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_until_idle(&mut harness);
    harness
}

fn go(harness: &mut Harness, channel: &str) {
    let app = harness.state_mut().app().expect("the app");
    app.navigate(&format!("/s/{HOME}/c/{channel}"));
    wait_until_idle(harness);
}

fn asked(room: &Shared) -> Vec<String> {
    std::mem::take(&mut room.lock().asked)
}

/// The messages the list holds, by number.
fn held(harness: &mut Harness) -> Vec<i64> {
    let app = harness.state_mut().app().expect("the app");
    app.client().with_state(|s| {
        let history = s.messages(ALLGEMEIN.parse().expect("id")).expect("rows");
        history.messages.iter().map(|m| m.created_order).collect()
    })
}

fn top(harness: &Harness, n: i64) -> f32 {
    let label = format!("Nachricht {n}");
    let row = harness.query_by_label(&label);
    row.unwrap_or_else(|| panic!("message {n} is in view"))
        .rect()
        .top()
}

/// The line stands over message `n`, the first unread one.
#[track_caller]
fn stands_at(harness: &Harness, n: i64) {
    let line = harness.get_by_label(NEW).rect();
    assert!(line.bottom() <= top(harness, n), "the line is above {n}");
    if let Some(before) = harness.query_by_label(&format!("Nachricht {}", n - 1)) {
        assert!(
            before.rect().bottom() <= line.top(),
            "{} is above it",
            n - 1
        );
    }
}

fn read_marks(api: &FakeApi) -> usize {
    let read = format!("PUT /channels/{ALLGEMEIN}/read");
    api.seen.lock().iter().filter(|s| **s == read).count()
}

/// Wheels by `dy` over the rows until `done`.
fn scroll_until(harness: &mut Harness, dy: f32, what: &str, done: impl Fn(&Harness) -> bool) {
    for _ in 0..200 {
        if done(harness) {
            return;
        }
        wheel(harness, dy);
        wait_until_idle(harness);
    }
    panic!("scrolled and never saw {what}");
}

fn arrives(api: &FakeApi, room: &Shared, n: u64) {
    let mut room = room.lock();
    room.newest += 1;
    let message = row(room.newest);
    api.gateway.push(json!({
        "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": n, "ep": EPOCH,
        "i": message["id"], "d": message, "r": 0
    }));
}

/// One request however far back it is, the same place on the next visit
/// without one, nothing marked read, and a window that rests.
#[test]
fn it_opens_at_the_first_unread_message() {
    let _config = TempConfig::new("many-unread-open");
    let room = room(3000, Some(1000));
    let api = api(&room);
    let mut harness = open(&api);
    stands_at(&harness, 1001);
    harness.get_by_label(TO_NEWEST);
    assert_eq!(asked(&room), ["around 1000"]);
    let was = top(&harness, 1001);

    go(&mut harness, MUSIK);
    go(&mut harness, ALLGEMEIN);
    stands_at(&harness, 1001);
    assert!((top(&harness, 1001) - was).abs() < 1.0, "the same place");
    assert_eq!(asked(&room), [""; 0]);
    assert_eq!(read_marks(&api), 0);
    // Without the field's blinking caret.
    harness.ctx.memory_mut(|m| {
        if let Some(field) = m.focused() {
            m.surrender_focus(field);
        }
    });
    wait_until_still(&mut harness);
    harness.run_steps(5);
    assert!(!draws_on(&harness), "the window rests");
}

/// The app starts there, before it knows how much is unread.
#[test]
fn the_app_starts_at_the_first_unread_message() {
    let _config = TempConfig::new("many-unread-start");
    let room = room(3000, Some(1000));
    let api = api(&room);
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, NEW);
    wait_until_idle(&mut harness);
    stands_at(&harness, 1001);
    let asked = asked(&room);
    assert!(asked.contains(&"around 1000".into()), "{asked:?}");
    assert!(!asked.iter().any(|a| a.starts_with("before")), "{asked:?}");
    assert_eq!(read_marks(&api), 0);
}

/// Below what the server counts, pages lead back to it as before.
#[test]
fn a_counted_number_opens_page_by_page() {
    let _config = TempConfig::new("many-unread-few");
    let room = room(400, Some(301));
    let api = api(&room);
    let harness = open(&api);
    stands_at(&harness, 302);
    let asked = asked(&room);
    assert_eq!(asked[..2], ["newest", "before 351"]);
    assert!(!asked.iter().any(|a| a.starts_with("around")), "{asked:?}");
}

/// Down to the newest message no row is missing, and only there the
/// channel counts as read.
#[test]
fn reading_on_reaches_the_newest_message() {
    let _config = TempConfig::new("many-unread-down");
    let room = room(400, Some(250));
    let api = api(&room);
    let mut harness = open(&api);
    stands_at(&harness, 251);
    scroll_until(&mut harness, -400.0, "message 340", |h| {
        h.query_by_label("Nachricht 340").is_some()
    });
    assert_eq!(read_marks(&api), 0, "read in the middle");
    scroll_until(&mut harness, -400.0, "the newest message", |h| {
        h.query_by_label("Nachricht 400").is_some()
    });
    wait_for(&mut harness, "the read mark", |_| read_marks(&api) > 0);
    assert_eq!(held(&mut harness), (220..=400).collect::<Vec<_>>());
    assert_eq!(
        asked(&room),
        ["around 250", "after 280", "after 330", "after 380"]
    );
    gone(&mut harness, TO_NEWEST);
}

#[test]
fn reading_back_from_there_loads_older_messages() {
    let _config = TempConfig::new("many-unread-up");
    let room = room(400, Some(250));
    let api = api(&room);
    let mut harness = open(&api);
    scroll_until(&mut harness, 400.0, "message 200", |h| {
        h.query_by_label("Nachricht 200").is_some()
    });
    let held = held(&mut harness);
    assert_eq!(held, (held[0]..=280).collect::<Vec<_>>());
    assert_eq!(read_marks(&api), 0);
}

/// A message the server has and the list does not know of yet stays unread.
#[test]
fn the_read_mark_names_the_newest_message_shown() {
    let _config = TempConfig::new("many-unread-mark");
    let room = room(400, Some(390));
    let api = api(&room);
    let mut harness = open(&api);
    scroll_until(&mut harness, -400.0, "the newest message", |h| {
        h.query_by_label("Nachricht 400").is_some()
    });
    wait_for(&mut harness, "the read mark", |_| read_marks(&api) > 0);
    assert!(room.lock().marked.iter().all(|m| *m == Some(400)));
}

/// The button to the end asks once, and the keys lead back.
#[test]
fn the_button_goes_to_the_newest_message() {
    let _config = TempConfig::new("many-unread-newest");
    let room = room(3000, Some(1000));
    let api = api(&room);
    let mut harness = open(&api);
    asked(&room);
    click(&mut harness, TO_NEWEST);
    wait_for_label(&mut harness, "Nachricht 3000");
    wait_until_idle(&mut harness);
    assert_eq!(asked(&room), ["newest"]);
    assert_eq!(held(&mut harness), (2951..=3000).collect::<Vec<_>>());

    click(&mut harness, "Nachricht an #allgemein");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::PageUp);
    wait_for_label(&mut harness, NEW);
    wait_until_idle(&mut harness);
    stands_at(&harness, 1001);
}

/// What comes in meanwhile is counted at the button and moves no row, and
/// is there after the last page.
#[test]
fn new_messages_move_nothing() {
    let _config = TempConfig::new("many-unread-live");
    let room = room(400, Some(250));
    let api = api(&room);
    let mut harness = open(&api);
    let was = top(&harness, 251);
    arrives(&api, &room, 1);
    wait_for_label(&mut harness, "1 neue Nachricht");
    arrives(&api, &room, 2);
    wait_for_label(&mut harness, "2 neue Nachrichten");
    assert!((top(&harness, 251) - was).abs() < 0.5, "nothing moved");
    assert_eq!(held(&mut harness), (220..=280).collect::<Vec<_>>());
    assert_eq!(read_marks(&api), 0);
    scroll_until(&mut harness, -400.0, "the newest message", |h| {
        h.query_by_label("Nachricht 402").is_some()
    });
    assert_eq!(held(&mut harness), (220..=402).collect::<Vec<_>>());
}

#[test]
fn an_own_message_leads_to_the_end() {
    let _config = TempConfig::new("many-unread-own");
    let room = room(3000, Some(1000));
    let api = api(&room);
    let mut harness = open(&api);
    click(&mut harness, "Nachricht an #allgemein");
    harness.event(egui::Event::Text("Bin wieder da".into()));
    harness.run_steps(3);
    harness.key_press(Key::Enter);
    wait_for_label(&mut harness, "Bin wieder da");
    wait_until_idle(&mut harness);
    harness.get_by_label("Nachricht 3000");
    let held = held(&mut harness);
    // The page came before or after the message was there.
    assert!(held[0] == 2951 || held[0] == 2952, "{held:?}");
    assert_eq!(held, (held[0]..=3001).collect::<Vec<_>>());
}

/// Most of the messages are deleted while the reader stands far down among
/// them: the last ones left are on the screen.
#[test]
fn the_screen_is_not_empty_after_many_messages_were_deleted() {
    let _config = TempConfig::new("many-unread-blank");
    let room = room(400, Some(400));
    let api = api(&room);
    let mut harness = open(&api);
    scroll_until(&mut harness, 600.0, "message 210", |h| {
        h.query_by_label("Nachricht 210").is_some()
    });
    scroll_until(&mut harness, -400.0, "message 380", |h| {
        h.query_by_label("Nachricht 380").is_some()
    });
    room.lock().deleted.extend(211..=400);
    for n in 211..=400 {
        api.gateway.push(json!({
            "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": n - 210, "ep": EPOCH, "i": id(n)
        }));
    }
    wait_for_label(&mut harness, "Nachricht 210");
    harness.get_by_label("Nachricht 205");
}

/// Without an answer around the read position the pages lead back to it.
#[test]
fn a_failed_request_falls_back_to_the_pages() {
    let _config = TempConfig::new("many-unread-fallback");
    let room = room(400, Some(250));
    room.lock().fails = "around";
    let api = api(&room);
    let harness = open(&api);
    stands_at(&harness, 251);
    let asked = asked(&room);
    let pages: Vec<_> = asked.iter().filter(|a| !a.starts_with("around")).collect();
    assert_eq!(pages[..3], ["newest", "before 351", "before 301"]);
}

#[test]
fn a_deleted_read_message_still_marks_the_place() {
    let _config = TempConfig::new("many-unread-deleted");
    let room = room(3000, Some(1000));
    room.lock().deleted.push(1000);
    let api = api(&room);
    let harness = open(&api);
    stands_at(&harness, 1001);
    let mut asked = asked(&room);
    asked[1..].sort();
    assert_eq!(asked, ["around 1000", "after 1000", "before 1000"]);
}

#[test]
fn a_member_who_read_nothing_starts_at_the_first_message() {
    let _config = TempConfig::new("many-unread-joined");
    let room = room(3000, None);
    let api = api(&room);
    let harness = open(&api);
    stands_at(&harness, 1);
}

/// A failed page says so under the last row; asked again, it goes on.
#[test]
fn a_failed_newer_page_can_be_asked_again() {
    let _config = TempConfig::new("many-unread-newer-failed");
    let room = room(400, Some(250));
    room.lock().fails = "after";
    let api = api(&room);
    let mut harness = open(&api);
    let failed = "Neuere Nachrichten nicht geladen.";
    scroll_until(&mut harness, -400.0, "the failure", |h| {
        painted_texts(h).iter().any(|(text, _)| text == failed)
    });
    assert_eq!(asked(&room), ["around 250", "after 280"], "asked once");
    assert_eq!(read_marks(&api), 0);
    room.lock().fails = "";
    click(&mut harness, "Erneut laden");
    gone(&mut harness, "Erneut laden");
    wait_until_idle(&mut harness);
    assert_eq!(asked(&room), ["after 280"]);
    assert_eq!(held(&mut harness), (220..=330).collect::<Vec<_>>());
}

/// After missed events the rows are read again where they are, without a
/// message deleted meanwhile.
#[test]
fn missed_events_keep_the_place() {
    let _config = TempConfig::new("many-unread-gap");
    let room = room(3000, Some(1000));
    let api = api(&room);
    let mut harness = open(&api);
    asked(&room);
    room.lock().deleted.push(1020);
    api.gateway
        .push(json!({"op": "gap", "s": HOME, "c": ALLGEMEIN, "ep": EPOCH}));
    wait_for(&mut harness, "the rows read again", |_| {
        room.lock().asked.len() >= 2
    });
    wait_until_idle(&mut harness);
    stands_at(&harness, 1001);
    let asked = asked(&room);
    assert!(asked.iter().all(|a| a.starts_with("after")), "{asked:?}");
    let held = held(&mut harness);
    assert!(!held.contains(&1020) && held.contains(&1021), "{held:?}");
    assert_eq!(read_marks(&api), 0);
}

/// Every message around the first unread one is deleted while the reader
/// stands there: what follows them loads.
#[test]
fn the_list_goes_on_after_all_its_messages_were_deleted() {
    let _config = TempConfig::new("many-unread-all-deleted");
    let room = room(400, Some(250));
    let api = api(&room);
    let mut harness = open(&api);
    room.lock().deleted.extend(220..=280);
    for n in 220..=280 {
        api.gateway.push(json!({
            "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": n - 219, "ep": EPOCH, "i": id(n)
        }));
    }
    wait_until_idle(&mut harness);
    scroll_until(&mut harness, -400.0, "the newest message", |h| {
        h.query_by_label("Nachricht 400").is_some()
    });
    scroll_until(&mut harness, 400.0, "what came before them", |h| {
        h.query_by_label("Nachricht 219").is_some()
    });
    let held = held(&mut harness);
    let left = |n: &i64| !(220..=280).contains(n);
    assert_eq!(held, (held[0]..=400).filter(left).collect::<Vec<_>>());
}

/// Every message the list holds at its end is deleted: the ones before them
/// load.
#[test]
fn the_list_goes_back_after_its_newest_messages_were_deleted() {
    let _config = TempConfig::new("many-unread-newest-deleted");
    let room = room(400, Some(400));
    let api = api(&room);
    let mut harness = open(&api);
    let gone = held(&mut harness);
    room.lock().deleted.extend(&gone);
    for (n, message) in gone.iter().enumerate() {
        api.gateway.push(json!({
            "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": n + 1, "ep": EPOCH,
            "i": id(*message)
        }));
    }
    let newest = format!("Nachricht {}", gone[0] - 1);
    wait_for_label(&mut harness, &newest);
}

/// A reader who wanders at random while messages come and go and events are
/// missed. After every step the screen shows the messages in order, none
/// twice, none deleted and none left out between two, the line stands over
/// the first unread one, and nothing counts as read that was not shown.
/// `GELABBER_READERS=10..60` takes these seeds instead of the fixed ones.
#[test]
fn a_reader_at_random_sees_every_message_once() {
    let _config = TempConfig::new("many-unread-random");
    let seeds = std::env::var("GELABBER_READERS").ok();
    let range = seeds.as_ref().and_then(|s| s.split_once(".."));
    match range.map(|(from, to)| (from.parse(), to.parse())) {
        Some((Ok(from), Ok(to))) => (from..to).for_each(read_at_random),
        _ => [1, 4].into_iter().for_each(read_at_random),
    }
}

fn read_at_random(seed: u64) {
    let mut state = seed;
    let mut below = move |n: u64| {
        // SplitMix64.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n) as i64
    };
    let read = 100 + below(150);
    let room = room(400, Some(read));
    let api = api(&room);
    let mut harness = open(&api);
    let client = harness.state_mut().app().expect("the app").client().clone();
    let holds = |what: &dyn Fn(&gelabber_client::ChannelMessages) -> bool| {
        client.with_state(|s| s.messages(ALLGEMEIN.parse().expect("id")).is_some_and(what))
    };
    let (mut events, mut seen) = (0, 0);
    let mut log = Vec::new();
    for _ in 0..25 {
        check_screen(
            &harness,
            &room,
            read,
            &mut seen,
            &format!("{seed}: {log:?}"),
        );
        let here = held(&mut harness);
        let step = match below(12) {
            0..=2 => ("up", below(6000)),
            3..=6 => ("down", below(6000)),
            7 => ("arrives", 0),
            8 => ("deleted", below(3)),
            9 => ("to the newest", 0),
            10 => ("away and back", 0),
            _ => ("missed", below(80)),
        };
        log.push(step);
        match step {
            ("up", dy) => wheel(&mut harness, dy as f32),
            ("down", dy) => wheel(&mut harness, -dy as f32),
            ("arrives", _) => {
                events += 1;
                arrives(&api, &room, events);
                let new = room.lock().newest;
                wait_for(&mut harness, "the message", |_| {
                    holds(&|h| h.latest().last().is_some_and(|m| m.created_order == new))
                });
            }
            ("deleted", some) => {
                let gone = here.iter().filter(|n| some == 0 || *n % (some + 1) == 0);
                for n in gone {
                    // The list gets shorter with each: the last one may be on
                    // the screen for a moment before it goes as well.
                    seen = seen.max(*n);
                    events += 1;
                    room.lock().deleted.push(*n);
                    api.gateway.push(json!({
                        "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": events,
                        "ep": EPOCH, "i": id(*n)
                    }));
                }
                let gone = room.lock().deleted.clone();
                wait_for(&mut harness, "the deletes", |_| {
                    holds(&|h| !h.messages.iter().any(|m| gone.contains(&m.created_order)))
                });
            }
            ("to the newest", _) => {
                if harness.query_by_label(TO_NEWEST).is_some() {
                    click(&mut harness, TO_NEWEST);
                }
            }
            ("away and back", _) => {
                go(&mut harness, MUSIK);
                go(&mut harness, ALLGEMEIN);
            }
            (_, more) => {
                asked(&room);
                room.lock().newest += more;
                let gone = here.iter().filter(|n| *n % 5 == 0);
                room.lock().deleted.extend(gone);
                api.gateway
                    .push(json!({"op": "gap", "s": HOME, "c": ALLGEMEIN, "ep": EPOCH}));
                wait_for(&mut harness, "the rows read again", |_| {
                    !room.lock().asked.is_empty()
                });
            }
        }
        wait_until_idle(&mut harness);
    }
}

fn wheel(harness: &mut Harness, dy: f32) {
    let at = harness.ctx.content_rect().center();
    harness.event(egui::Event::PointerMoved(at));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, dy),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
}

#[track_caller]
fn check_screen(harness: &Harness, room: &Shared, read: i64, seen: &mut i64, walk: &str) {
    let texts = painted_texts(harness);
    let mut shown: Vec<(f32, i64)> = texts
        .iter()
        .filter_map(|(text, at)| Some((at.top(), text.strip_prefix("Nachricht ")?.parse().ok()?)))
        .collect();
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    let room = room.lock();
    let there = |n: &i64| !room.deleted.contains(n);
    let rows: Vec<i64> = shown.iter().map(|(_, n)| *n).collect();
    if let (Some(first), Some(last)) = (rows.first(), rows.last()) {
        let truth: Vec<i64> = (*first..=*last).filter(there).collect();
        assert_eq!(rows, truth, "on screen in walk {walk}");
        *seen = (*seen).max(*last);
    } else {
        assert!(
            !(1..=room.newest).any(|n| there(&n)),
            "empty in walk {walk}"
        );
    }
    let marked = room.marked.iter().map(|m| m.expect("a message")).max();
    assert!(
        marked <= Some(*seen),
        "{marked:?} read, {seen} seen in walk {walk}"
    );
    let line = texts.iter().find(|(text, _)| text == NEW);
    if let (Some((_, line)), None) = (line, marked) {
        let under = shown.iter().find(|(top, _)| *top > line.top());
        let first = (read + 1..=room.newest).find(there);
        assert!(
            under.is_none_or(|(_, n)| Some(*n) == first),
            "the line in walk {walk}"
        );
    }
}
