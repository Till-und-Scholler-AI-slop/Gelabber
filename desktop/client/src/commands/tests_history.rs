//! What a conversation holds when events are missed and answers come late.

use super::tests::{signed_in, wait};
use crate::Client;
use crate::gateway::GatewayEvent;
use crate::http::tests::recorded;
use crate::models::{MessagePage, Topic};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use uuid::Uuid;

const ROOM: Uuid = Uuid::from_u128(5);

fn message(n: i64, text: &str) -> Value {
    json!({
        "id": Uuid::from_u128(n as u128), "channel_id": ROOM, "content": text,
        "author": {"id": Uuid::from_u128(2), "name": "Jonas", "avatar_url": null},
        "created_at": chrono::DateTime::from_timestamp(n, 0), "created_order": n,
        "revision": if text.is_empty() { 1 } else { 2 }, "attachments": [], "reactions": [],
    })
}

fn rows(range: RangeInclusive<i64>) -> Vec<Value> {
    range.map(|n| message(n, "")).collect()
}

/// A page with more messages past it.
fn page(rows: Vec<Value>) -> Value {
    json!({"messages": rows, "has_more": true})
}

fn read(rows: Vec<Value>) -> MessagePage {
    serde_json::from_value(page(rows)).unwrap()
}

/// The conversation is open. Its server answers each request for messages,
/// by its address and how many like it came before, once `answer` is told to.
struct Room {
    client: Client,
    asked: Arc<Mutex<Vec<String>>>,
    answer: Sender<()>,
}

fn room(answers: impl Fn(&str, usize) -> Value + Send + Sync + 'static) -> Room {
    let (answer, told) = channel();
    let told = Mutex::new(told);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let (url, _) = recorded(move |line| {
        if !line.contains(&format!("/channels/{ROOM}/messages")) {
            return ("200 OK", "[]".into());
        }
        let side = ["before=", "after="].into_iter().find(|s| line.contains(s));
        let side = side.unwrap_or("newest");
        let count = {
            let mut log = log.lock();
            log.push(side.to_owned());
            log.iter().filter(|s| *s == side).count()
        };
        let _ = told.lock().recv();
        ("200 OK", answers(side, count).to_string())
    });
    let client = Client::new(&url).unwrap();
    signed_in(&client, ROOM);
    Room {
        client,
        asked,
        answer,
    }
}

impl Room {
    fn miss_events(&self) {
        let topic = Topic::channel(Uuid::from_u128(6), ROOM);
        self.client.on_gateway(GatewayEvent::Gap(topic));
    }

    fn wait_for(&self, side: &str) {
        wait(side, || self.asked.lock().iter().any(|s| s == side));
    }

    /// The numbers of the rows, once nothing is asked for any more.
    fn settled(self) -> Vec<i64> {
        // Every request from now on is answered at once.
        drop(self.answer);
        let busy = &self.client.inner.busy;
        wait("rest", || {
            busy.load(std::sync::atomic::Ordering::Acquire) == 0
        });
        self.client.with_state(|s| {
            let rows = &s.channels[&ROOM].messages;
            rows.iter().map(|m| m.created_order).collect()
        })
    }
}

/// Message 12 was deleted and 11 edited while events were missed: rows
/// older than the newest page follow too.
#[test]
fn older_rows_are_read_again_after_missed_events() {
    let room = room(|side, _| match side {
        "after=" => {
            let edited = vec![message(10, ""), message(11, "neu")];
            page([edited, rows(13..=16)].concat())
        }
        _ => page(rows(16..=21)),
    });
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).replace(read(rows(10..=20))));
    room.miss_events();
    let left = (10..=21).filter(|n| *n != 12).collect::<Vec<_>>();
    assert_eq!(room.settled(), left);
    let edited = Uuid::from_u128(11);
    client.with_state(|s| {
        let held = s.channels[&ROOM].get(edited).unwrap();
        assert_eq!(held.content, "neu");
    });
}

/// An older page was read, then message 11 deleted and that event missed:
/// the page is read again.
#[test]
fn an_older_page_from_before_missed_events_is_read_again() {
    let left = || vec![message(10, ""), message(12, "")];
    let room = room(move |side, count| match (side, count) {
        ("before=", 1) => page(rows(10..=12)),
        ("before=", _) => page(left()),
        ("after=", _) => page([left(), rows(20..=25)].concat()),
        _ => page(rows(20..=25)),
    });
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).replace(read(rows(20..=25))));
    client.load_older(ROOM);
    room.wait_for("before=");
    room.miss_events();
    assert_eq!(room.settled(), [10, 12, 20, 21, 22, 23, 24, 25]);
}

/// The newest page was read before messages 21 to 90 and the notice that
/// events were missed: it is read again, and hides no hole.
#[test]
fn a_newest_page_from_before_missed_events_is_read_again() {
    let room = room(|side, count| match (side, count) {
        ("newest", 1) => page(rows(12..=21)),
        ("newest", _) => page(rows(82..=91)),
        _ => page(rows(10..=20)),
    });
    let client = room.client.clone();
    client.write(|s| {
        let h = s.channel_mut(ROOM);
        h.replace(read(rows(10..=20)));
        h.stale = true;
    });
    client.reload_channel(ROOM);
    room.wait_for("newest");
    room.miss_events();
    client.write(|s| s.apply_message(serde_json::from_value(message(91, "")).unwrap()));
    assert_eq!(room.settled(), (82..=91).collect::<Vec<_>>());
}

/// The list goes to another place while the rows it held are read again:
/// the answer does not put them among the new ones.
#[test]
fn rows_read_again_do_not_join_the_ones_that_took_their_place() {
    let room = room(|_, _| page(rows(10..=40)));
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(10..=15)), 90));
    room.miss_events();
    room.wait_for("after=");
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(50..=55)), 90));
    assert_eq!(room.settled(), (50..=55).collect::<Vec<_>>());
}

/// The newest page was read before the list went to another place, and what
/// came live in between is in neither: it is read again.
#[test]
fn a_newest_page_from_before_the_list_went_away_is_read_again() {
    let room = room(|_, count| match count {
        1 => page(rows(55..=60)),
        _ => page(rows(65..=70)),
    });
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(10..=15)), 60));
    client.load_newest(ROOM);
    room.wait_for("newest");
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(20..=25)), 70));
    assert_eq!(room.settled(), (65..=70).collect::<Vec<_>>());
}

/// The reader reached the newest message while the rows were read again,
/// and then went to the first unread one: the list stays there.
#[test]
fn rows_read_again_do_not_take_the_list_to_the_newest() {
    let room = room(|side, _| match side {
        "newest" => page(rows(25..=30)),
        _ => page(rows(10..=15)),
    });
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(10..=15)), 30));
    room.miss_events();
    room.wait_for("after=");
    client.write(|s| s.channel_mut(ROOM).merge_latest(read(rows(25..=30))));
    room.answer.send(()).unwrap();
    room.wait_for("newest");
    client.write(|s| s.channel_mut(ROOM).set_apart(read(rows(10..=15)), 30));
    assert_eq!(room.settled(), (10..=15).collect::<Vec<_>>());
}

/// The first page failed while another is on its way: a message that comes
/// live before that one arrives is not lost.
#[test]
fn a_live_message_outlives_a_page_that_failed() {
    let room = room(|_, _| page(rows(10..=15)));
    let client = room.client.clone();
    client.write(|s| s.channel_mut(ROOM).loaded = false);
    client.load_newest(ROOM);
    room.wait_for("newest");
    client.write(|s| {
        let h = s.channel_mut(ROOM);
        h.loading = false;
        s.apply_message(serde_json::from_value(message(16, "")).unwrap());
    });
    assert_eq!(room.settled(), (10..=16).collect::<Vec<_>>());
}
