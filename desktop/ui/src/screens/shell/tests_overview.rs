//! The server's overview in the running app, against the stand-in API.

use egui::accesskit::Role;
use egui_kittest::kittest::{By, Queryable};
use gelabber_i18n::servers;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::app::testkit::{
    ALLGEMEIN, FakeApi, HOME, Reply, SPIELE, launcher, painted_texts, wait_for, wait_for_path,
    wait_until_idle, workspace,
};
use crate::platform::paths::testing::TempConfig;
use crate::setup::Launcher;

type H = egui_kittest::Harness<'static, Launcher>;

/// The voice channel "Wohnzimmer" of the stand-in's server.
const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
const RELAY: &str = "00000000-0000-4000-8000-00000000007b";
const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

fn unread(channel: &str, count: u64) -> Value {
    json!({
        "channel_id": channel, "server_id": HOME, "read_message_id": null,
        "read_at": null, "read_order": null,
        "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
        "suppress_everyone": false, "content_hidden": false, "unread_count": count, "mention_count": 0
    })
}

fn relay() -> Value {
    json!({"id": RELAY, "name": "Relay", "avatar_url": null, "bot": true})
}

fn message(n: u64, channel: &str, author: &Value, content: &str) -> Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000002e{n}"),
        "channel_id": channel, "author": author, "content": content,
        "created_at": "2026-11-05T16:21:00Z", "edited_at": null,
        "revision": 0, "created_order": n,
    })
}

/// The overview in a window `w` × `h`, with what is unread and `detail`
/// changed by `with`.
fn opened(
    name: &str,
    (w, h): (f32, f32),
    unreads: Vec<Value>,
    with: impl Fn(&mut Value) + Send + Sync + 'static,
) -> (TempConfig, FakeApi, H, Arc<Mutex<Vec<Value>>>) {
    let config = TempConfig::new(name);
    let unreads = Arc::new(Mutex::new(unreads));
    let held = unreads.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| {
        if (method, path) == ("GET", "/messages/unread") {
            return Some(Reply::json(json!(*held.lock())));
        }
        if let Some(channel) = path.strip_prefix("/channels/").filter(|_| method == "PUT")
            && let Some(channel) = channel.strip_suffix("/read")
        {
            let mut read = unread(channel, 0);
            read["read_order"] = json!(5);
            return Some(Reply::json(read));
        }
        if (method, path) == ("GET", &format!("/servers/{HOME}/events")) {
            return Some(Reply::json(json!({"events": []})));
        }
        let mut reply = workspace(method, path)?;
        if (method, path) == ("GET", &format!("/servers/{HOME}")) {
            with(&mut reply.body);
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    harness.set_size(egui::vec2(w, h));
    wait_for(&mut harness, "the server's topic", |_| {
        api.gateway.subscribed(HOME, None)
    });
    wait_until_idle(&mut harness);
    (config, api, harness, unreads)
}

fn seated(api: &FakeApi, h: &mut H, people: &[(&str, bool)]) {
    let snap = people
        .iter()
        .map(|(id, live)| json!({"u": id, "c": LOUNGE, "s": live}));
    let snap: Vec<Value> = snap.collect();
    api.gateway
        .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
    wait_for(h, "the room with its people", |h| {
        h.query_by_role_and_label(Role::Heading, "Wohnzimmer")
            .is_some()
    });
    wait_until_idle(h);
}

fn line_of(channel: &str) -> By<'_> {
    By::new().role(Role::Link).label_contains(channel)
}

/// The room people sit in comes before everything else, whole in the
/// smallest window: its picture and its one button (sh7).
#[test]
fn the_occupied_room_leads_and_its_button_joins() {
    for (name, size) in [
        ("overview-room", (1280.0, 720.0)),
        ("overview-room-small", (480.0, 360.0)),
    ] {
        let (_config, api, mut h, _) = opened(name, size, vec![unread(ALLGEMEIN, 2)], |_| {});
        seated(&api, &mut h, &[(JONAS, true)]);
        let missed = h
            .query_by_role_and_label(Role::Heading, servers::overview_missed())
            .map(|n| n.rect().top());
        let button = h.get_by_role_and_label(Role::Button, servers::overview_join());
        let at = button.rect();
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        assert!(window.contains_rect(at), "{size:?} {at:?}");
        assert!(missed.is_none_or(|y| y > at.bottom()), "{missed:?} {at:?}");
        let greeting = By::new().role(Role::Heading).label_contains("Lena");
        assert!(h.query(greeting).is_none(), "the room is the greeting");
        button.click();
        wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
    }
}

/// With nobody in a call the free rooms stand under the greeting.
#[test]
fn a_quiet_server_offers_its_rooms() {
    let owned = |detail: &mut Value| {
        detail["role"] = json!("member");
        detail["owner_id"] = json!(JONAS);
        detail["permissions"] = json!(["join_voice"]);
    };
    let (_config, _api, mut h, _) = opened("overview-quiet", (960.0, 540.0), vec![], owned);
    let link = |h: &egui_kittest::Harness<'_, Launcher>| {
        let rows = h.query_all_by_role_and_label(Role::Link, "Wohnzimmer");
        rows.map(|n| n.rect()).find(|r| r.width() > 300.0)
    };
    wait_for(&mut h, "the free room", |h| link(h).is_some());
    let button = h.get_by_role_and_label(Role::Button, servers::overview_join());
    assert!(link(&h).is_some_and(|row| row.expand(1.0).contains_rect(button.rect())));
    button.click();
    wait_for_path(&mut h, &format!("/s/{HOME}/c/{LOUNGE}"));
}

/// Scrolled to its end, the page shows its last block at the bottom, not
/// an empty screen (sh6).
#[test]
fn the_page_ends_with_its_last_block() {
    let channels = [ALLGEMEIN, SPIELE, LOUNGE].map(|channel| unread(channel, 3));
    let (_config, api, mut h, _) =
        opened("overview-end", (640.0, 480.0), channels.to_vec(), |_| {});
    seated(&api, &mut h, &[(JONAS, false)]);
    h.hover_at(egui::pos2(400.0, 300.0));
    for _ in 0..12 {
        h.event(egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(4);
    }
    wait_until_idle(&mut h);
    let lowest = painted_texts(&h)
        .into_iter()
        .filter(|(_, r)| r.left() > 64.0 && r.top() > 52.0 && r.bottom() <= 480.0)
        .map(|(_, r)| r.bottom())
        .fold(0.0, f32::max);
    assert!(lowest > 400.0, "the last text ends at {lowest}");
}

/// A line that was read folds away: half way it is lower than before and
/// not gone; under reduced motion it is gone at once.
#[test]
fn a_read_line_folds_away() {
    use crate::screens::settings::prefs::{self, Motion};
    for reduced in [false, true] {
        let name = format!("overview-fold-{reduced}");
        let two = vec![unread(ALLGEMEIN, 2), unread(SPIELE, 1)];
        let (_config, api, mut h, _) = opened(&name, (1280.0, 720.0), two, |_| {});
        seated(&api, &mut h, &[(JONAS, false)]);
        if reduced {
            prefs::update(&h.ctx, |p| p.motion = Motion::Reduce);
            h.run_steps(2);
        }
        let (first, second) = ("#allgemein, 2", "#spiele, 1");
        let (first, second) =
            if h.get(line_of(first)).rect().top() < h.get(line_of(second)).rect().top() {
                (first, second)
            } else {
                (second, first)
            };
        let top = |h: &H| h.get(line_of(second)).rect().top();
        let (goes, stays) = (h.get(line_of(first)).rect().top(), top(&h));
        let read = h.query_all_by_role_and_label(Role::Button, servers::overview_mark_read());
        let read = read.min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        read.expect("its button").click();
        let mut between = 0;
        while top(&h) > goes {
            let now = top(&h);
            between += usize::from(goes < now && now < stays);
            h.step();
        }
        assert_eq!(between == 0, reduced, "{between} frames on the way");
        assert!(h.query(line_of(first)).is_none());
    }
}

/// A shared picture shows as itself.
#[test]
fn a_shared_picture_shows() {
    let _config = TempConfig::new("overview-shared-picture");
    let picture = format!("/api/attachments/{JONAS}");
    let url = picture.clone();
    let api = FakeApi::start(true, move |method, path, _| {
        if path.starts_with("/attachments/") {
            return Some(Reply::file(crate::images::tests::png(80, 60)));
        }
        if path == format!("/servers/{HOME}/attachments") {
            let mut file = message(1, ALLGEMEIN, &relay(), "");
            file["message_id"] = file["id"].clone();
            file["id"] = json!(JONAS);
            file["filename"] = json!("hund.png");
            file["content_type"] = json!("image/png");
            file["size"] = json!(2048);
            file["url"] = json!(url);
            return Some(Reply::json(json!([file])));
        }
        workspace(method, path)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    wait_for(&mut h, "the shared picture", |h| {
        crate::images::tests::pictured(h, &picture).is_some()
    });
}

/// GEL-292: a bot's name has its label on a channel's line and under a
/// shared file; a person's has none.
#[test]
fn a_bots_name_is_labelled_wherever_it_shows() {
    let _config = TempConfig::new("overview-bot");
    let api = FakeApi::start(true, |method, path, _| {
        let messages = |list: Value| Reply::json(json!({"messages": list, "has_more": false}));
        let jonas = json!({"id": JONAS, "name": "Jonas", "avatar_url": null});
        Some(match (method, path) {
            ("GET", "/messages/unread") => {
                Reply::json(json!([unread(ALLGEMEIN, 2), unread(LOUNGE, 12)]))
            }
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => messages(json!([
                message(4, ALLGEMEIN, &jonas, "Baut es?"),
                message(5, ALLGEMEIN, &relay(), "Gebaut"),
            ])),
            ("GET", p) if p == format!("/channels/{LOUNGE}/messages") => {
                messages(json!([message(3, LOUNGE, &relay(), "Ausgeliefert")]))
            }
            ("GET", p) if p == format!("/servers/{HOME}/attachments") => Reply::json(json!([{
                "id": "00000000-0000-4000-8000-0000000003f1",
                "filename": "bericht.pdf", "content_type": "application/pdf", "size": 2048,
                "message_id": "00000000-0000-4000-8000-0000000002e1",
                "channel_id": ALLGEMEIN, "author": relay(),
                "created_at": "2026-11-05T16:21:00Z",
            }])),
            _ => return workspace(method, path),
        })
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}"));
    wait_for(&mut harness, "the lines and the file", |h| {
        let texts = painted_texts(h);
        let shows = |said: &str| texts.iter().any(|(text, _)| text.contains(said));
        ["Gebaut", "Ausgeliefert", "bericht.pdf"]
            .into_iter()
            .all(shows)
    });
    wait_until_idle(&mut harness);
    let texts = painted_texts(&harness);
    let of = |said: &str| -> Vec<egui::Rect> {
        let found = texts.iter().filter(|(text, _)| text == said);
        found.map(|(_, rect)| *rect).collect()
    };
    let (names, labels) = (of("Relay"), of("Bot"));
    assert_eq!(names.len(), 3, "{texts:?}");
    assert_eq!(labels.len(), 3, "{texts:?}");
    for name in names {
        let beside = labels.iter().any(|label| {
            (label.center().y - name.center().y).abs() < 4.0
                && (0.0..24.0).contains(&(label.left() - name.right()))
        });
        assert!(beside, "{name:?} {labels:?}");
    }
}

/// A new message has the overview ask again for what was missed and for
/// the shared files.
#[test]
fn a_new_message_asks_for_the_newest_again() {
    let _config = TempConfig::new("overview-asks-again");
    let latest = Arc::new(Mutex::new(5));
    let held = latest.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| {
        if (method, path) == ("GET", "/messages/unread") {
            let mut row = unread(ALLGEMEIN, 2);
            row["latest_order"] = json!(*held.lock());
            return Some(Reply::json(json!([row])));
        }
        workspace(method, path)
    });
    let mut h = launcher(&api, &format!("/s/{HOME}"));
    let asked = |what: String| {
        let seen = api.seen.lock();
        seen.iter().filter(|line| line.starts_with(&what)).count()
    };
    let missed = || asked(format!("GET /channels/{ALLGEMEIN}/messages"));
    let shared = || asked(format!("GET /servers/{HOME}/attachments"));
    wait_for(&mut h, "both asked", |_| missed() > 0 && shared() > 0);
    wait_until_idle(&mut h);
    let before = (missed(), shared());
    *latest.lock() = 9;
    let new = message(9, ALLGEMEIN, &relay(), "Neu");
    api.gateway.push(json!({
        "op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": crate::app::testkit::EPOCH,
        "i": new["id"], "d": new, "r": 0,
    }));
    wait_for(&mut h, "both asked again", |_| {
        missed() > before.0 && shared() > before.1
    });
}
