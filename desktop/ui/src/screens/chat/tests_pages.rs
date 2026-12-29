use crate::app::testkit::{click, click_role};
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label, workspace};
use crate::platform::paths::testing::TempConfig;
use crate::screens::shell::overlays::shortcut_sheet::{Row, press};

const DM: &str = "00000000-0000-4000-8000-0000000000d1";

/// Jonas's message `n` in #allgemein, a minute after the one before.
fn history_message(n: u8, content: &str) -> serde_json::Value {
    json!({
        "id": format!("00000000-0000-4000-8000-0000000001{n:02}"),
        "channel_id": crate::app::testkit::ALLGEMEIN,
        "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        "content": content,
        "created_at": format!("2026-11-05T16:{n:02}:00Z"),
        "edited_at": null,
        "revision": 0,
        "created_order": n,
    })
}

fn dms(method: &str, path: &str) -> Option<Reply> {
    let dm = json!({
        "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
        "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null}
    });
    match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([dm]))),
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::error(503, "internal")),
        ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => {
            Some(Reply::json(json!({"messages": [], "has_more": false})))
        }
        _ => workspace(method, path),
    }
}

/// A message event on #allgemein as the gateway sends it: `n` on the
/// stand-in gateway's epoch, the message as `d`.
fn created_event(n: u64, message: &serde_json::Value) -> serde_json::Value {
    use crate::app::testkit::{ALLGEMEIN, EPOCH, HOME};
    json!({"op": "e", "t": "c", "s": HOME, "c": ALLGEMEIN, "n": n, "ep": EPOCH,
           "i": message["id"], "d": message, "r": message["revision"]})
}

/// The messages of #allgemein the stand-in holds: what the test sent or
/// pushed, as the API would have them.
type Kept = std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>;

/// The stand-in API with its gateway: Wohnzimmer, Lena may write, and
/// #allgemein's history is `kept`. A sent message joins `kept`.
fn live_api(kept: &Kept) -> FakeApi {
    FakeApi::with_gateway(true, live_routes(kept))
}

/// The routes of [`live_api`].
fn live_routes(kept: &Kept) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
    use crate::app::testkit::{ALLGEMEIN, LENA};
    let kept = kept.clone();
    move |method, path, body| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let messages = kept.lock().clone();
            Some(Reply::json(
                json!({"messages": messages, "has_more": false}),
            ))
        }
        ("POST", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let body: serde_json::Value = serde_json::from_str(body).ok()?;
            let message = json!({
                "id": "00000000-0000-4000-8000-000000000201",
                "channel_id": ALLGEMEIN,
                "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                "content": body["content"],
                "created_at": "2026-11-27T12:00:00Z",
                "edited_at": null,
                "revision": 1,
                "created_order": 1,
                "nonce": body["nonce"],
            });
            kept.lock().push(message.clone());
            Some(Reply::json(message))
        }
        _ => {
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        }
    }
}

/// #allgemein open, its topic subscribed, and the round of recovery the
/// gateway's opening starts behind it: its requests are seen after
/// `GET /ws`, and idle waits for the rest of it.
fn open_live(api: &FakeApi) -> egui_kittest::Harness<'static, crate::setup::Launcher> {
    use crate::app::testkit::{ALLGEMEIN, HOME, wait_until_idle};
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(
        &mut harness,
        "the subscription and the recovery round",
        |_| {
            let seen = api.seen.lock();
            let after = seen
                .iter()
                .position(|r| r == "GET /ws")
                .map_or(&seen[..0], |at| &seen[at..]);
            api.gateway.subscribed(HOME, Some(ALLGEMEIN))
                && ["GET /servers", "GET /dms", "GET /messages/unread"]
                    .iter()
                    .all(|r| after.iter().any(|s| s == r))
        },
    );
    wait_until_idle(&mut harness);
    harness
}

/// Away from the end, the button there counts what comes in, also below a
/// message of mine that was not sent, and after the last one I saw is gone.
#[test]
fn the_button_to_the_end_counts_new_messages() {
    use crate::app::testkit::{ALLGEMEIN, EPOCH, HOME, wait_for_label};
    let _config = TempConfig::new("jump-count");
    let kept = Kept::default();
    kept.lock()
        .extend((1..=30).map(|n| history_message(n, &format!("Nachricht {n}"))));
    let routes = live_routes(&kept);
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        if (method, path) == ("POST", &format!("/channels/{ALLGEMEIN}/messages")) {
            return Some(Reply::error(403, "permission_not_held"));
        }
        routes(method, path, body)
    });
    let mut harness = open_live(&api);
    click(&mut harness, "Nachricht an #allgemein");
    harness.event(egui::Event::Text("Hallo".into()));
    harness.run_steps(3);
    harness.key_press(egui::Key::Enter);
    wait_for_label(&mut harness, "Lena, Nicht gesendet");
    let list = harness.get_by_label("Nachricht 30").rect().center();
    harness.event(egui::Event::PointerMoved(list));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 600.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    wait_for_label(&mut harness, "Zu den neuesten Nachrichten");
    let push = |n: u64, message: serde_json::Value| {
        kept.lock().push(message.clone());
        api.gateway.push(created_event(n, &message));
    };
    push(1, history_message(31, "Nachricht 31"));
    wait_for_label(&mut harness, "1 neue Nachricht");
    let last_seen = history_message(30, "")["id"].clone();
    kept.lock().retain(|m| m["id"] != last_seen);
    api.gateway.push(json!({
        "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": 2, "ep": EPOCH, "i": last_seen
    }));
    push(3, history_message(32, "Nachricht 32"));
    wait_for_label(&mut harness, "2 neue Nachrichten");
}

/// GEL-338: a channel and a time go from the composer into the message.
#[test]
fn a_channel_and_a_time_are_sent_as_tokens() {
    use crate::app::testkit::{wait_for_label, wait_until_idle};
    let _config = TempConfig::new("send-tokens");
    let kept = Kept::default();
    let api = live_api(&kept);
    let mut harness = open_live(&api);
    click(&mut harness, "Nachricht an #allgemein");
    let write = |harness: &mut egui_kittest::Harness<'_, _>, text: &str| {
        harness.event(egui::Event::Text(text.into()));
        harness.run_steps(3);
    };
    write(&mut harness, "#mus");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    write(&mut harness, "@zeit");
    harness.key_press(egui::Key::Enter);
    wait_for_label(&mut harness, "Einfügen");
    click(&mut harness, "Einfügen");
    wait_for(&mut harness, "the dialog closed", |h| {
        h.query_by_label("Einfügen").is_none()
    });
    wait_until_idle(&mut harness);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the message at the API", |_| {
        !kept.lock().is_empty()
    });
    let message = kept.lock()[0].clone();
    let content = message["content"].as_str().expect("its text");
    let at = content
        .strip_prefix("<#00000000-0000-4000-8000-0000000000c4> <t:")
        .and_then(|rest| rest.trim_end().strip_suffix(":f>"))
        .and_then(|at| at.parse::<i64>().ok())
        .unwrap_or_else(|| panic!("a channel and a time: {content}"));
    let wait = at - chrono::Utc::now().timestamp();
    assert!((0..=3600).contains(&wait), "the next full hour: {content}");
}

/// Text typed into the composer and sent with Enter goes to the API and
/// shows once, also when the gateway brings it back to its author, as
/// the real one does (GEL-376).
#[test]
fn a_message_sent_through_the_app_shows_once() {
    use crate::app::testkit::{ALLGEMEIN, wait_until_idle};
    use egui::accesskit::Role;
    let _config = TempConfig::new("send-message");
    let kept = Kept::default();
    let api = live_api(&kept);
    let mut harness = open_live(&api);
    click(&mut harness, "Nachricht an #allgemein");
    harness.event(egui::Event::Text("Hallo aus der App".into()));
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the message at the API", |_| {
        !kept.lock().is_empty()
    });
    let message = kept.lock()[0].clone();
    assert_eq!(message["content"], "Hallo aus der App");
    assert!(message["nonce"].is_string(), "{message}");
    api.gateway.push(created_event(1, &message));
    // Frames come in order: once the next one is drawn, the echo was read.
    let later = history_message(2, "Und noch eine");
    kept.lock().push(later.clone());
    api.gateway.push(created_event(2, &later));
    wait_for_label(&mut harness, "Und noch eine");
    wait_until_idle(&mut harness);
    assert!(
        harness
            .query_by_role_and_label(Role::Label, "Hallo aus der App")
            .is_some()
    );
    // Drawn rows with one id share one node, so the count is the store's.
    let id: uuid::Uuid = message["id"].as_str().expect("id").parse().expect("uuid");
    let channel: uuid::Uuid = ALLGEMEIN.parse().expect("uuid");
    let rows = harness
        .state_mut()
        .app()
        .expect("app")
        .client()
        .with_state(|s| {
            s.messages(channel)
                .map_or(0, |h| h.messages.iter().filter(|m| m.id == id).count())
        });
    assert_eq!(rows, 1, "the sent message, once");
}

/// Another person's message arrives over the gateway while the channel
/// is open and is drawn (GEL-376).
#[test]
fn a_message_from_another_person_arrives_live() {
    let _config = TempConfig::new("receive-message");
    let kept = Kept::default();
    let api = live_api(&kept);
    let mut harness = open_live(&api);
    let message = history_message(1, "Seid ihr heute Abend da?");
    kept.lock().push(message.clone());
    api.gateway.push(created_event(1, &message));
    wait_for_label(&mut harness, "Seid ihr heute Abend da?");
}

/// `DmChannelPage`: the conversation's own fetch failed, so the page
/// says so even though the list knows the DM.
#[test]
fn a_listed_dm_shows_its_load_error() {
    let _config = TempConfig::new("dm-load-error");
    let api = FakeApi::start(true, |method, path, _| dms(method, path));
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(
        &mut harness,
        "Diese Unterhaltung konnte nicht geladen werden.",
    );
    assert!(api.saw(&format!("GET /dms/{DM}")));
    // The list still has Jonas.
    harness.get_by_label("Jonas");
}

/// The conversation is gone (its peer deleted their account): the page
/// says so in a toast and opens the list, which no longer has it
/// (`DmChannelPage`, #519). Opened again, the page goes by the server's
/// new answer, not by the one that closed it.
#[test]
fn a_gone_dm_says_why_and_opens_the_list() {
    use crate::app::testkit::{wait_for_path, wait_until_idle};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let _config = TempConfig::new("dm-gone");
    let here = Arc::new(AtomicBool::new(false));
    let found = here.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/dms/{DM}") && found.load(Ordering::SeqCst) => {
            Some(Reply::json(json!({
                "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null}
            })))
        }
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::error(404, "not_found")),
        _ => dms(method, path),
    });
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_path(&mut harness, "/d");
    wait_for_label(
        &mut harness,
        "Diese Unterhaltung gibt es nicht mehr, etwa weil das andere Konto gelöscht wurde.",
    );
    wait_until_idle(&mut harness);
    // Forgotten, so an opening in the same frame cannot act on it.
    let key = format!("dm_load:{DM}");
    let kept = harness
        .state_mut()
        .app()
        .expect("app")
        .client()
        .with_state(|s| s.op(&key).is_some());
    assert!(!kept, "the answer that closed the page is forgotten");
    here.store(true, Ordering::SeqCst);
    harness
        .state_mut()
        .app()
        .expect("app")
        .navigate(&format!("/d/{DM}"));
    crate::app::testkit::wait_for_text(&mut harness, "Nachricht an");
    wait_until_idle(&mut harness);
    assert_eq!(
        harness.state_mut().app().expect("app").nav().route().path(),
        format!("/d/{DM}"),
    );
}

/// The user's own message request: each message the server took counts
/// down the note at once, before the DM's fetch confirms it, and the
/// last allowed one turns it into "Warte" (#563, GEL-97).
#[test]
fn a_sent_request_message_counts_down_at_once() {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    let _config = TempConfig::new("dm-request-count");
    let sent = Arc::new(AtomicI64::new(0));
    // The DM's fetches after a send wait until the end of the test.
    let hold = Arc::new((Mutex::new(true), Condvar::new()));
    let (count, held) = (sent.clone(), hold.clone());
    let dm = move |remaining: i64| {
        json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
            "request": {"incoming": false, "remaining": remaining}
        })
    };
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([dm(2)]))),
        ("GET", p) if p == format!("/dms/{DM}") => {
            if count.load(Ordering::SeqCst) > 0 {
                let (lock, ready) = &*held;
                let mut waiting = lock.lock().expect("hold");
                while *waiting {
                    waiting = ready.wait(waiting).expect("hold");
                }
            }
            Some(Reply::json(dm(2 - count.load(Ordering::SeqCst))))
        }
        ("POST", p) if p == format!("/channels/{DM}/messages") => {
            let body: serde_json::Value = serde_json::from_str(body).ok()?;
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            Some(Reply::json(json!({
                "id": format!("00000000-0000-4000-8000-0000000002{n:02}"),
                "channel_id": DM,
                "author": {"id": crate::app::testkit::LENA, "name": "Lena", "avatar_url": null},
                "content": body["content"],
                "created_at": format!("2026-11-27T12:0{n}:00Z"),
                "edited_at": null,
                "revision": 1,
                "created_order": n,
                "nonce": body["nonce"],
            })))
        }
        _ => dms(method, path),
    });
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(
        &mut harness,
        "Nachrichtenanfrage: Bis Jonas annimmt, gehen noch 2 Nachrichten, nur Text ohne Links.",
    );
    crate::app::testkit::click_node(&mut harness, "the composer", |h| {
        h.query_by_label_contains("Nachricht an")
            .map(crate::app::testkit::id_of)
    });
    harness.event(egui::Event::Text("Hallo Jonas".into()));
    harness.key_press(egui::Key::Enter);
    wait_for_label(
        &mut harness,
        "Nachrichtenanfrage: Bis Jonas annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
    );
    harness.event(egui::Event::Text("Noch eine".into()));
    harness.key_press(egui::Key::Enter);
    let full = "Nachrichtenanfrage: Warte, bis Jonas annimmt. Mehr Nachrichten gehen erst danach.";
    wait_for_label(&mut harness, full);
    assert_eq!(sent.load(Ordering::SeqCst), 2);
    // The fetches only confirm it.
    *hold.0.lock().expect("hold") = false;
    hold.1.notify_all();
    crate::app::testkit::wait_until_idle(&mut harness);
    harness.get_by_label(full);
}

/// GEL-318: one's own request takes text alone, so the composer has no GIF
/// button where an accepted DM has one; after the request's last message
/// the composer says to wait and takes nothing.
#[test]
fn a_request_composer_offers_text_alone_and_waits_after_the_last_message() {
    use crate::app::testkit::{launcher_with, wait_until_idle};
    for (n, request) in [
        None,
        Some(json!({"incoming": false, "remaining": 1})),
        Some(json!({"incoming": false, "remaining": 0})),
    ]
    .into_iter()
    .enumerate()
    {
        let _config = TempConfig::new(&format!("dm-request-text-only-{n}"));
        let mut dm = json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
        });
        if let Some(request) = &request {
            dm["request"] = request.clone();
        }
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/gifs") => Some(Reply::json(json!({"enabled": true, "provider": "klipy"}))),
            ("GET", "/dms") => Some(Reply::json(json!([dm.clone()]))),
            ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm.clone())),
            _ => dms(method, path),
        });
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let state = client.clone();
        let mut harness = launcher_with(&api, client, &format!("/d/{DM}"));
        wait_for(&mut harness, "the GIF status", |_| {
            state.with_state(|s| s.gifs.is_some())
        });
        wait_until_idle(&mut harness);
        let field = harness.query_by_label_contains("Nachricht an").is_some();
        let gif = harness.query_by_label("GIF senden").is_some();
        match n {
            0 => assert!(field && gif, "an accepted DM: field {field}, GIF {gif}"),
            1 => {
                harness.get_by_label(
                    "Nachrichtenanfrage: Bis Jonas annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
                );
                assert!(field && !gif, "a request: field {field}, GIF {gif}");
            }
            _ => {
                let waits = "Nachrichtenanfrage: Warte, bis Jonas annimmt. Mehr Nachrichten gehen erst danach.";
                assert_eq!(harness.query_all_by_label(waits).count(), 1, "said once");
                assert!(!field && !gif, "full: field {field}, GIF {gif}");
            }
        }
    }
}

/// A send into the user's message request whose answer was lost goes
/// again with its nonce; the server answers with the message it saved and
/// counted once, and the DM's note says what it counted (#563, GEL-97).
#[test]
fn a_lost_request_send_asks_the_server_what_counted() {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::sync::{Arc, Mutex};
    let _config = TempConfig::new("dm-request-lost");
    let saved = Arc::new(AtomicI64::new(0));
    let posts = Arc::new(AtomicI64::new(0));
    let nonces = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let (count, tries, seen) = (saved.clone(), posts.clone(), nonces.clone());
    let dm = move |remaining: i64| {
        json!({
            "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
            "request": {"incoming": false, "remaining": remaining}
        })
    };
    let api = FakeApi::start(true, move |method, path, body| match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([dm(2)]))),
        ("GET", p) if p == format!("/dms/{DM}") => {
            Some(Reply::json(dm(2 - count.load(Ordering::SeqCst))))
        }
        ("POST", p) if p == format!("/channels/{DM}/messages") => {
            let body: serde_json::Value = serde_json::from_str(body).ok()?;
            tries.fetch_add(1, Ordering::SeqCst);
            let mut nonces = seen.lock().expect("nonces");
            if !nonces.contains(&body["nonce"]) {
                // Saved and counted, but the answer is a gateway's error.
                nonces.push(body["nonce"].clone());
                count.fetch_add(1, Ordering::SeqCst);
                return Some(Reply::error(502, "internal"));
            }
            // The repeat: the message saved before, not counted again.
            Some(Reply::json(json!({
                "id": "00000000-0000-4000-8000-000000000201",
                "channel_id": DM,
                "author": {"id": crate::app::testkit::LENA, "name": "Lena", "avatar_url": null},
                "content": body["content"],
                "created_at": "2026-11-27T12:01:00Z",
                "edited_at": null,
                "revision": 1,
                "created_order": 1,
                "nonce": body["nonce"],
            })))
        }
        _ => dms(method, path),
    });
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for_label(
        &mut harness,
        "Nachrichtenanfrage: Bis Jonas annimmt, gehen noch 2 Nachrichten, nur Text ohne Links.",
    );
    crate::app::testkit::click_node(&mut harness, "the composer", |h| {
        h.query_by_label_contains("Nachricht an")
            .map(crate::app::testkit::id_of)
    });
    harness.event(egui::Event::Text("Hallo Jonas".into()));
    harness.key_press(egui::Key::Enter);
    wait_for_label(
        &mut harness,
        "Nachrichtenanfrage: Bis Jonas annimmt, geht noch 1 Nachricht, nur Text ohne Links.",
    );
    crate::app::testkit::wait_until_idle(&mut harness);
    assert_eq!(saved.load(Ordering::SeqCst), 1);
    assert_eq!(posts.load(Ordering::SeqCst), 2);
    assert!(harness.query_by_label("Nicht gesendet").is_none());
}

/// The list did not load: the page fetches its DM anyway and shows the
/// conversation (`useDm` does not wait for the list).
#[test]
fn a_dm_opens_when_the_list_failed() {
    let _config = TempConfig::new("dm-list-failed");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/dms") => Some(Reply::error(503, "internal")),
        ("GET", p) if p == format!("/dms/{DM}") => {
            let reply = dms("GET", "/dms")?;
            Some(Reply::json(reply.body[0].clone()))
        }
        _ => dms(method, path),
    });
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    wait_for(&mut harness, "the conversation", |h| {
        h.query_by_label_contains("Nachricht an").is_some()
    });
    assert!(api.saw(&format!("GET /dms/{DM}")));
    assert!(
        harness
            .query_by_label("Diese Unterhaltung konnte nicht geladen werden.")
            .is_none()
    );
}

/// Message text selects like the browser's: a drag from one message
/// into the next and Ctrl+C copy both; names and times stay out, and a
/// right click on the text still opens the row's menu.
#[test]
fn message_text_selects_across_rows() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("text-select");
    let message = |n: u8, author: (&str, &str), content: &str| {
        json!({
            "id": format!("00000000-0000-4000-8000-0000000000e{n}"),
            "channel_id": ALLGEMEIN,
            "author": {"id": author.0, "name": author.1, "avatar_url": null},
            "content": content,
            "created_at": format!("2026-11-05T16:2{n}:00Z"),
            "edited_at": null,
            "revision": 0,
            "created_order": n,
        })
    };
    let jonas = ("00000000-0000-4000-8000-00000000007c", "Jonas");
    let mira = ("00000000-0000-4000-8000-00000000007d", "Mira");
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [
                message(1, jonas, "Film oder Spiel heute?"),
                message(2, mira, "Erst Film, dann **Spiel**.")
            ],
            "has_more": false
        }))),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Film oder Spiel heute?");
    harness.run_steps(4);
    let first = harness.get_by_label("Film oder Spiel heute?").rect();
    let second = harness.get_by_label("Erst Film, dann Spiel.").rect();
    assert!(first.bottom() < second.top());

    harness.hover_at(first.left_center() + egui::vec2(1.0, 0.0));
    harness.drag_at(first.left_center() + egui::vec2(1.0, 0.0));
    harness.hover_at(first.center());
    harness.hover_at(second.center());
    harness.hover_at(second.right_center());
    harness.event(egui::Event::PointerButton {
        pos: second.right_center(),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    let settled: Vec<String> = harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::TextSelectionSettled(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        settled,
        vec!["Film oder Spiel heute?\n\nErst Film, dann Spiel.".to_owned()]
    );
    harness.event(egui::Event::Copy);
    harness.step();
    let copied: Vec<String> = harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        copied,
        vec!["Film oder Spiel heute?\n\nErst Film, dann Spiel.".to_owned()]
    );

    harness
        .get_by_label("Erst Film, dann Spiel.")
        .click_secondary();
    wait_for_label(&mut harness, "Text kopieren");
}

/// A message that arrives while the window is in the background is
/// marked read once the window has the focus again.
#[test]
fn the_newest_message_is_marked_read_when_the_window_gets_the_focus() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("read-on-focus");
    // The history arrives once the window is in the background.
    let go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let gate = go.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            while !gate.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Some(Reply::json(json!({
                "messages": [{
                    "id": "00000000-0000-4000-8000-0000000000e1",
                    "channel_id": ALLGEMEIN,
                    "author": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas", "avatar_url": null},
                    "content": "Kommt ihr heute?",
                    "created_at": "2026-11-05T16:21:00Z",
                    "edited_at": null,
                    "revision": 0,
                    "created_order": 1,
                }],
                "has_more": false
            })))
        }
        ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/read") => Some(Reply::json(json!({
            "channel_id": ALLGEMEIN, "last_read_message_id": null, "mention_count": 0
        }))),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    harness.input_mut().focused = false;
    harness.step();
    go.store(true, std::sync::atomic::Ordering::Release);
    wait_for_label(&mut harness, "Kommt ihr heute?");
    // Opening marks nothing in the client core; the pane marks nothing
    // while the window is in the background.
    let read = format!("PUT /channels/{ALLGEMEIN}/read");
    let marks = || api.seen.lock().iter().filter(|r| **r == read).count();
    crate::app::testkit::wait_until_idle(&mut harness);
    let before = marks();
    assert_eq!(before, 0);
    harness.input_mut().focused = true;
    wait_for(&mut harness, "the read mark", |_| marks() > before);
}

/// An edit the server turns down opens the editor again with what was
/// typed; one that may not be sent says why and does not go out.
#[test]
fn a_refused_edit_keeps_what_was_typed() {
    use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
    let _config = TempConfig::new("edit-refused");
    let id = "00000000-0000-4000-8000-0000000000e1";
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [{
                "id": id,
                "channel_id": ALLGEMEIN,
                "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                "content": "Kommt ihr heute?",
                "created_at": "2026-11-05T16:21:00Z",
                "edited_at": null,
                "revision": 0,
                "created_order": 1,
            }],
            "has_more": false
        }))),
        ("PATCH", p) if p == format!("/messages/{id}") => Some(Reply::error(503, "internal")),
        _ => {
            // Lena may write.
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        }
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kommt ihr heute?");
    harness.run_steps(4);
    // ↑ in the empty composer edits my last message.
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowUp);
    wait_for_label(&mut harness, "Speichern");
    harness.run_steps(2);
    let editing = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        let chat = super::chat_state(&h.ctx);
        let chat = chat.lock();
        chat.panes
            .values()
            .find_map(|p| p.editing.as_ref().map(|(_, d)| d.clone()))
    };
    assert_eq!(editing(&harness).as_deref(), Some("Kommt ihr heute?"));
    // Too long to send: the editor says so and Enter does nothing.
    harness.event(egui::Event::Text("x".repeat(2000)));
    harness.run_steps(2);
    wait_for_label(&mut harness, "Nachricht: zu lang.");
    harness.key_press(egui::Key::Enter);
    harness.run_steps(4);
    assert!(!api.saw(&format!("PATCH /messages/{id}")));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.event(egui::Event::Text("Kommt ihr heute? Ja!".into()));
    harness.run_steps(2);
    assert!(harness.query_by_label("Nachricht: zu lang.").is_none());
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the refused edit", |h| {
        api.saw(&format!("PATCH /messages/{id}")) && editing(h).is_some()
    });
    assert_eq!(editing(&harness).as_deref(), Some("Kommt ihr heute? Ja!"));
}

/// The editor's emoji button opens the picker; its Esc closes only the
/// picker, not the edit, and does not mark the conversation read.
#[test]
fn the_editors_emoji_button_opens_the_picker() {
    use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
    let _config = TempConfig::new("edit-emoji");
    let api = FakeApi::start(true, move |method, path, _| {
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            let mut mine = history_message(1, "Kommt ihr heute?");
            mine["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
            return Some(Reply::json(json!({"messages": [mine], "has_more": false})));
        }
        if method == "PUT" && path == format!("/channels/{ALLGEMEIN}/read") {
            return Some(Reply::json(json!({
                "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-11-01T00:00:00Z", "latest_order": null,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 0, "mention_count": 0,
            })));
        }
        // Lena may write.
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Kommt ihr heute?");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowUp);
    wait_for_label(&mut harness, "Speichern");
    crate::app::testkit::wait_until_idle(&mut harness);
    let named = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        h.query_all_by_label("Emoji einfügen").count()
    };
    // The composer's and, above it, the editor's.
    assert_eq!(named(&harness), 2);
    harness
        .query_all_by_label("Emoji einfügen")
        .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("the editor's button")
        .click();
    // With the dialog's title.
    wait_for(&mut harness, "the picker", |h| named(h) == 3);
    harness.run_steps(3);
    let read = format!("PUT /channels/{ALLGEMEIN}/read");
    let reads = || api.seen.lock().iter().filter(|s| **s == read).count();
    let before = reads();
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the picker to close", |h| named(h) == 2);
    crate::app::testkit::wait_until_idle(&mut harness);
    harness.get_by_label("Speichern");
    assert_eq!(reads(), before);
}

/// GEL-225: "Als ungelesen markieren" moves the read position to just
/// before the message, shows "Neu" there and keeps the list from marking
/// the conversation read while it stays at the end, also when a new
/// message arrives; Esc marks it read. Opened again after another
/// conversation, it marks itself read.
#[test]
fn mark_unread_holds_the_lists_own_mark_read() {
    use crate::app::testkit::{ALLGEMEIN, HOME, wait_until_idle};
    let _config = TempConfig::new("mark-unread");
    // The read position, as the server holds it.
    let read = std::sync::Arc::new(parking_lot::Mutex::new(3));
    let held = read.clone();
    let api = FakeApi::with_gateway(true, move |method, path, body| {
        let row = |read: i64| {
            Reply::json(json!({
                "channel_id": ALLGEMEIN, "server_id": HOME,
                "read_message_id": format!("00000000-0000-4000-8000-0000000001{read:02}"),
                "read_at": "2026-11-05T17:00:00Z", "read_order": read,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 3,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 3 - read, "mention_count": 0,
            }))
        };
        match (method, path) {
            ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                Some(Reply::json(json!({
                    "messages": [
                        history_message(1, "Wer kommt heute?"),
                        history_message(2, "Ich bringe Chips mit."),
                        history_message(3, "Bis später!"),
                    ],
                    "has_more": false
                })))
            }
            ("GET", "/messages/unread") => Some(Reply::json(json!([row(*held.lock()).body]))),
            ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/unread") => {
                assert!(
                    body.contains("00000000-0000-4000-8000-000000000102"),
                    "{body}"
                );
                *held.lock() = 1;
                Some(row(1))
            }
            ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/read") => {
                *held.lock() = 3;
                Some(row(3))
            }
            _ => workspace(method, path),
        }
    });
    let mut harness = open_live(&api);
    wait_for_label(&mut harness, "Ich bringe Chips mit.");
    harness.run_steps(4);
    let mark = format!("PUT /channels/{ALLGEMEIN}/read");
    let marks = || api.seen.lock().iter().filter(|r| **r == mark).count();
    wait_until_idle(&mut harness);
    let before = marks();

    harness
        .get_by_label("Ich bringe Chips mit.")
        .click_secondary();
    wait_for_label(&mut harness, "Als ungelesen markieren");
    click(&mut harness, "Als ungelesen markieren");
    wait_for(&mut harness, "the request", |_| {
        api.saw(&format!("PUT /channels/{ALLGEMEIN}/unread"))
    });
    wait_for_label(&mut harness, "Neue Nachrichten");
    let top = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
        h.get_by_label(label).rect().top()
    };
    assert!(top(&harness, "Neue Nachrichten") > top(&harness, "Wer kommt heute?"));
    assert!(top(&harness, "Neue Nachrichten") < top(&harness, "Ich bringe Chips mit."));
    // Still at the end, far past two seconds, and a new message: nothing
    // marks it read.
    api.gateway
        .push(created_event(1, &history_message(4, "Noch jemand dabei?")));
    wait_for_label(&mut harness, "Noch jemand dabei?");
    harness.run_steps(40);
    wait_until_idle(&mut harness);
    assert_eq!(marks(), before);
    assert_eq!(*read.lock(), 1);

    // Esc marks it read; the hold is over.
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "Esc's mark", |_| *read.lock() == 3);

    // Unread again, then away to #musik and back: it marks itself read.
    harness
        .get_by_label("Ich bringe Chips mit.")
        .click_secondary();
    wait_for_label(&mut harness, "Als ungelesen markieren");
    click(&mut harness, "Als ungelesen markieren");
    wait_for(&mut harness, "the second request", |_| *read.lock() == 1);
    wait_until_idle(&mut harness);
    let before = marks();
    let musik = "00000000-0000-4000-8000-0000000000c4";
    let nav = |h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, path: &str| {
        h.state_mut().app().expect("the app").navigate(path);
    };
    nav(&mut harness, &format!("/s/{HOME}/c/{musik}"));
    harness.run_steps(4);
    nav(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the list's own mark", |_| marks() > before);
}

#[test]
fn menu_entries_follow_what_was_clicked() {
    use super::{MenuEntry::*, MenuRights, menu_entries, overlays::Saved, row};
    let on = |link: Option<&str>, selection: Option<&str>| row::MenuTarget {
        link: link.map(str::to_owned),
        selection: selection.map(str::to_owned),
        file: None,
    };
    let text = MenuRights {
        text: true,
        ..MenuRights::default()
    };
    // Someone else's message, as a member who may write.
    let theirs = MenuRights {
        reply: true,
        report: true,
        ..text
    };
    assert_eq!(
        menu_entries(
            &on(Some("https://example.org"), Some("Plan")),
            MenuRights {
                reply: true,
                edit: true,
                delete: true,
                ..text
            }
        ),
        [
            CopySelection,
            CopyLink,
            OpenLink,
            Reply,
            Edit,
            CopyText,
            CopyMessageLink,
            Delete
        ]
    );
    // Someone else's message: in a server channel "An Moderation melden"
    // (GEL-136), then "Nachricht melden", before the moderator's "Löschen".
    assert_eq!(
        menu_entries(
            &on(None, None),
            MenuRights {
                flag: true,
                delete: true,
                ..theirs
            }
        ),
        [Reply, CopyText, CopyMessageLink, Flag, Report, Delete]
    );
    assert_eq!(
        menu_entries(&on(None, None), theirs),
        [Reply, CopyText, CopyMessageLink, Report]
    );
    // A former member's, to a moderator: "Konto sperren" after the reports
    // and before "Löschen" (GEL-121).
    assert_eq!(
        menu_entries(
            &on(None, None),
            MenuRights {
                flag: true,
                ban: true,
                delete: true,
                ..theirs
            }
        ),
        [
            Reply,
            CopyText,
            CopyMessageLink,
            Flag,
            Report,
            BanAccount,
            Delete
        ]
    );
    assert_eq!(
        menu_entries(&on(None, Some("Plan")), text),
        [CopySelection, CopyText, CopyMessageLink]
    );
    // "Als ungelesen markieren" after the message's link (GEL-225).
    assert_eq!(
        menu_entries(
            &on(None, None),
            MenuRights {
                mark_unread: true,
                ..theirs
            }
        ),
        [Reply, CopyText, CopyMessageLink, MarkUnread, Report]
    );
    // Saving for later and a reminder (GEL-120), by what it has already.
    let saving = |saved| {
        let rights = MenuRights {
            saved: Some(saved),
            mark_unread: true,
            ..text
        };
        menu_entries(&on(None, None), rights)
    };
    assert_eq!(
        saving(Saved::No),
        [CopyText, CopyMessageLink, Save, Remind, MarkUnread]
    );
    assert_eq!(
        saving(Saved::Bookmark),
        [CopyText, CopyMessageLink, Unsave, Remind, MarkUnread]
    );
    assert_eq!(
        saving(Saved::Reminder),
        [
            CopyText,
            CopyMessageLink,
            Unsave,
            ChangeReminder,
            MarkUnread
        ]
    );
    // "Reaktionen ansehen" once someone reacted (GEL-100).
    assert_eq!(
        menu_entries(
            &on(None, None),
            MenuRights {
                edit: true,
                reactions: true,
                ..text
            }
        ),
        [Edit, ViewReactions, CopyText, CopyMessageLink]
    );
}

/// Keeps what was copied for [`copied`] instead of the system clipboard.
fn record_copies(ctx: &egui::Context) {
    super::clipboard::set_copier(ctx, |ctx, text| {
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("copied"), text.to_owned()));
        true
    });
}

fn copied(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp(egui::Id::unique("copied")))
}

#[test]
fn a_right_click_on_a_link_offers_its_address() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("link-menu");
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => Some(Reply::json(json!({
            "messages": [history_message(1, "Plan: https://example.org/plan")],
            "has_more": false
        }))),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "https://example.org/plan");
    harness.run_steps(4);
    record_copies(&harness.ctx);
    harness
        .get_by_role_and_label(egui::accesskit::Role::Link, "https://example.org/plan")
        .click_secondary();
    wait_for_label(&mut harness, "Linkadresse kopieren");
    assert!(harness.query_by_label("Kopieren").is_none());
    let top = |label: &str| harness.get_by_label(label).rect().top();
    assert!(top("Linkadresse kopieren") < top("Link öffnen"));
    assert!(top("Link öffnen") < top("Text kopieren"));
    click(&mut harness, "Linkadresse kopieren");
    wait_for_label(&mut harness, "Text kopiert.");
    assert_eq!(
        copied(&harness.ctx).as_deref(),
        Some("https://example.org/plan")
    );
    wait_for(&mut harness, "the menu to close", |h| {
        h.query_by_label("Linkadresse kopieren").is_none()
    });
}

/// The right click's press ends the selection; the menu still copies it.
#[test]
fn a_right_click_on_selected_text_offers_copy() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("selection-menu");
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let mut second = history_message(2, "Erst Film, dann **Spiel**.");
            second["author"] = json!({
                "id": "00000000-0000-4000-8000-00000000007d", "name": "Mira", "avatar_url": null
            });
            Some(Reply::json(json!({
                "messages": [history_message(1, "Film oder Spiel heute?"), second],
                "has_more": false
            })))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Film oder Spiel heute?");
    harness.run_steps(4);
    record_copies(&harness.ctx);
    let first = harness.get_by_label("Film oder Spiel heute?").rect();
    let second = harness.get_by_label("Erst Film, dann Spiel.").rect();
    harness.hover_at(first.left_center() + egui::vec2(1.0, 0.0));
    harness.drag_at(first.left_center() + egui::vec2(1.0, 0.0));
    harness.hover_at(first.center());
    harness.hover_at(second.center());
    harness.hover_at(second.right_center());
    harness.event(egui::Event::PointerButton {
        pos: second.right_center(),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();

    harness
        .get_by_label("Erst Film, dann Spiel.")
        .click_secondary();
    wait_for_label(&mut harness, "Kopieren");
    let top = |label: &str| harness.get_by_label(label).rect().top();
    assert!(top("Kopieren") < top("Text kopieren"));
    click(&mut harness, "Kopieren");
    wait_for_label(&mut harness, "Text kopiert.");
    assert_eq!(
        copied(&harness.ctx).as_deref(),
        Some("Film oder Spiel heute?\n\nErst Film, dann Spiel.")
    );

    // A plain click selects nothing.
    click(&mut harness, "Film oder Spiel heute?");
    harness.run_steps(2);
    harness
        .get_by_label("Film oder Spiel heute?")
        .click_secondary();
    wait_for_label(&mut harness, "Text kopieren");
    assert!(harness.query_by_label("Kopieren").is_none());
}

/// Two members share a name: the edit mentions the one picked from the
/// `@…` list, also when the server refused it once.
#[test]
fn an_edit_mentions_the_member_that_was_picked() {
    use crate::app::testkit::{ALLGEMEIN, HOME, LENA};
    let _config = TempConfig::new("edit-mention");
    let id = "00000000-0000-4000-8000-0000000000e1";
    let toms = ["71", "72"].map(|n| format!("00000000-0000-4000-8000-0000000000{n}"));
    let members = toms.clone();
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let bodies = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "PATCH" && path == format!("/messages/{id}") {
            bodies.lock().push(body.to_owned());
            return Some(Reply::error(503, "internal"));
        }
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            let mut mine = history_message(1, "Hallo");
            mine["id"] = json!(id);
            mine["author"] = json!({"id": LENA, "name": "Lena", "avatar_url": null});
            return Some(Reply::json(json!({"messages": [mine], "has_more": false})));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        if let Some(list) = reply.body.get_mut("members").and_then(|m| m.as_array_mut()) {
            for tom in &members {
                let mut member = list[0].clone();
                member["user_id"] = json!(tom);
                member["name"] = json!("Tom");
                member["role"] = json!("member");
                list.push(member);
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Hallo");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(2);
    harness.key_press(egui::Key::ArrowUp);
    wait_for_label(&mut harness, "Speichern");
    harness.run_steps(3);
    harness.event(egui::Event::Text(" @to".into()));
    harness.run_steps(3);
    harness.key_press(egui::Key::ArrowDown);
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    let editing = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        let chat = super::chat_state(&h.ctx);
        let chat = chat.lock();
        chat.panes.values().any(|p| p.editing.is_some())
    };
    for tries in 1..=2 {
        assert_eq!(sent.lock().len(), tries - 1);
        click(&mut harness, "Speichern");
        // Refused, the editor opens again.
        wait_for(&mut harness, "the refused edit", |h| {
            sent.lock().len() == tries && editing(h)
        });
        harness.run_steps(3);
    }
    for body in sent.lock().iter() {
        assert!(body.contains(&format!("Hallo <@{}>", toms[1])), "{body}");
    }
}

/// A first page shorter than the list: older history loads at once.
#[test]
fn older_history_fills_a_short_list() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("older-short");
    let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let asked = pages.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let n = asked.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            let (content, more) = if n == 0 {
                ("Neueste", true)
            } else {
                ("Ältere", false)
            };
            Some(Reply::json(json!({
                "messages": [history_message(10 - n as u8, content)],
                "has_more": more
            })))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Neueste");
    // Nothing to scroll: the older page comes by itself.
    wait_for_label(&mut harness, "Ältere");
}

/// The read position is two pages back: 120 messages, read up to the
/// 30th. `page` answers the second request for messages and later ones
/// (0 = the newest page, which always comes).
fn long_history(
    page: impl Fn(usize, fn(std::ops::RangeInclusive<i64>) -> Reply) -> Reply + Send + Sync + 'static,
) -> FakeApi {
    FakeApi::start(true, long_history_routes(page))
}

/// The routes of [`long_history`].
fn long_history_routes(
    page: impl Fn(usize, fn(std::ops::RangeInclusive<i64>) -> Reply) -> Reply + Send + Sync + 'static,
) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    fn id(n: i64) -> String {
        format!("00000000-0000-4000-8000-{n:012}")
    }
    fn time(n: i64) -> String {
        format!("2026-11-05T{:02}:{:02}:00Z", 14 + n / 60, n % 60)
    }
    fn rows(range: std::ops::RangeInclusive<i64>) -> Reply {
        let has_more = *range.start() > 1;
        let page: Vec<_> = range
            .map(|n| {
                let mut message = history_message(0, &format!("Nachricht {n}"));
                message["id"] = json!(id(n));
                message["created_at"] = json!(time(n));
                message["created_order"] = json!(n);
                message
            })
            .collect();
        Reply::json(json!({"messages": page, "has_more": has_more}))
    }
    let pages = std::sync::atomic::AtomicUsize::new(0);
    move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            match pages.fetch_add(1, std::sync::atomic::Ordering::AcqRel) {
                0 => Some(rows(71..=120)),
                n => Some(page(n, rows)),
            }
        }
        ("GET", "/messages/unread") => Some(Reply::json(json!([{
            "channel_id": ALLGEMEIN, "server_id": HOME,
            "read_message_id": id(30), "read_at": time(30), "read_order": 30,
            "membership_at": "2026-01-01T00:00:00Z", "latest_order": 120,
            "suppress_everyone": false, "content_hidden": false,
            "unread_count": 90, "mention_count": 0,
        }]))),
        _ => workspace(method, path),
    }
}

/// How often the API was asked for messages.
fn message_pages(api: &FakeApi) -> usize {
    let get = format!("GET /channels/{}/messages", crate::app::testkit::ALLGEMEIN);
    api.seen.lock().iter().filter(|s| **s == get).count()
}

#[test]
fn the_new_divider_waits_for_the_read_position() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("unread-seek");
    let api = long_history(|n, rows| if n == 1 { rows(21..=70) } else { rows(1..=20) });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Neue Nachrichten");
    harness.run_steps(4);
    let rect = |label: &str| harness.get_by_label(label).rect();
    let divider = rect("Neue Nachrichten");
    assert!(divider.top() >= rect("Nachricht 30").bottom());
    assert!(divider.bottom() <= rect("Nachricht 31").top());
    harness.get_by_label("Springen");
    assert!(harness.query_by_label("Nachricht 120").is_none());
    let read = format!("PUT /channels/{ALLGEMEIN}/read");
    assert!(!api.seen.lock().contains(&read));
    assert!(message_pages(&api) >= 2);
}

/// GEL-213: Strg+Ende goes to the newest message, Umschalt+Bild↑ back to
/// the first unread one, from the empty composer that has the focus; with
/// text in it the keys are the field's.
#[test]
fn the_keys_jump_to_the_newest_and_the_first_unread_message() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    use egui::{Key, Modifiers};
    let _config = TempConfig::new("unread-keys");
    let routes = long_history_routes(|n, rows| if n == 1 { rows(21..=70) } else { rows(1..=20) });
    // Lena may write: the composer is there.
    let api = FakeApi::start(true, move |method, path, body| {
        let mut reply = routes(method, path, body)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Neue Nachrichten");
    click(&mut harness, "Nachricht an #allgemein");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::End);
    harness.run_steps(4);
    harness.get_by_label("Nachricht 120");
    assert!(harness.query_by_label("Neue Nachrichten").is_none());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::PageUp);
    harness.run_steps(4);
    harness.get_by_label("Neue Nachrichten");
    assert!(harness.query_by_label("Nachricht 120").is_none());
    harness.event(egui::Event::Text("Hallo".into()));
    harness.key_press_modifiers(Modifiers::SHIFT, Key::PageDown);
    harness.run_steps(4);
    assert!(harness.query_by_label("Nachricht 120").is_none());
}

/// GEL-213: the pills leave room under the last row. At the end with a way
/// back, the newest message stays clear of "Zurück zur vorherigen Stelle".
#[test]
fn the_pills_leave_the_last_row_clear() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("pill-room");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            let page: Vec<_> = (1..=30)
                .map(|n| history_message(n, &format!("Nachricht {n}")))
                .collect();
            Some(Reply::json(json!({"messages": page, "has_more": false})))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachricht 30");
    super::chat_state(&harness.ctx)
        .lock()
        .panes
        .get_mut(&ALLGEMEIN.parse().expect("id"))
        .expect("the pane")
        .back
        .push(super::place::Place::Latest);
    harness.run_steps(4);
    let pill = harness
        .get_by_label(gelabber_i18n::chat::pane_to_previous())
        .rect();
    let last = harness.get_by_label("Nachricht 30").rect();
    assert!(last.bottom() <= pill.top(), "{last:?} under {pill:?}");
}

#[test]
fn the_search_for_the_read_position_ends_with_a_failed_page() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("unread-seek-failed");
    let api = long_history(|_, _| Reply::error(503, "internal"));
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the older page", |_| message_pages(&api) >= 2);
    crate::app::testkit::wait_until_idle(&mut harness);
    harness.run_steps(4);
    assert!(harness.query_by_label("Neue Nachrichten").is_none());
    harness.get_by_label("Nachricht 120");
}

/// Whoever sends a message while older pages load stays at the end.
#[test]
fn going_to_the_latest_messages_ends_the_search_for_the_read_position() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("unread-seek-latest");
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = parking_lot::Mutex::new(held);
    let api = long_history(move |n, rows| {
        if n == 1 {
            // Until the test lets go.
            let _ = held.lock().recv();
            rows(21..=70)
        } else {
            rows(1..=20)
        }
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the older page", |_| message_pages(&api) >= 2);
    super::chat_state(&harness.ctx)
        .lock()
        .panes
        .get_mut(&ALLGEMEIN.parse().expect("id"))
        .expect("the pane")
        .to_latest = true;
    harness.run_steps(2);
    drop(release);
    crate::app::testkit::wait_until_idle(&mut harness);
    harness.get_by_label("Nachricht 120");
    assert!(harness.query_by_label("Neue Nachrichten").is_none());
}

/// A failed older page says so above the first row, not over its day.
#[test]
fn a_failed_older_page_leaves_room_for_the_first_row() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let _config = TempConfig::new("older-failed");
    let pages = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let asked = pages.clone();
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            if asked.fetch_add(1, std::sync::atomic::Ordering::AcqRel) > 0 {
                return Some(Reply::error(503, "internal"));
            }
            let page: Vec<_> = (1..=30)
                .map(|n| history_message(n, &format!("Nachricht {n}")))
                .collect();
            Some(Reply::json(json!({"messages": page, "has_more": true})))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachricht 30");
    harness.run_steps(4);
    harness.key_press(egui::Key::Home);
    wait_for_label(&mut harness, "Erneut laden");
    harness.run_steps(4);
    let retry = harness.get_by_label("Erneut laden").rect();
    let first = harness.get_by_label("Nachricht 1").rect();
    // The day divider (38) and the name line lie between them.
    assert!(
        retry.bottom() <= first.top() - 38.0 - 19.0,
        "{retry:?} {first:?}"
    );
}

/// A search hit's text is selectable and still opens the hit on a
/// click, as the hit's button does around it.
#[test]
fn a_click_on_a_search_hit_text_opens_it() {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    use egui::accesskit::Role;
    let _config = TempConfig::new("search-hit-text");
    let hit = "00000000-0000-4000-8000-0000000000e1";
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", p) if p == format!("/servers/{HOME}/messages/search") => Some(Reply::json(json!({
            "messages": [{
                "id": hit,
                "channel_id": ALLGEMEIN,
                "author": {
                    "id": "00000000-0000-4000-8000-00000000007c",
                    "name": "Jonas",
                    "avatar_url": null
                },
                "content": "Film oder Spiel heute?",
                "created_at": "2026-11-05T16:21:00Z",
                "edited_at": null,
                "revision": 0,
                "created_order": 1,
            }],
            "has_more": false, "total": 1, "matched": ["film"]
        }))),
        ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
            Some(Reply::json(json!({"messages": [], "has_more": false})))
        }
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for(&mut harness, "the search field", |h| {
        h.query_by_role_and_label(Role::TextInput, "Suchen")
            .is_some()
    });
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .focus();
    harness.step();
    harness
        .get_by_role_and_label(Role::TextInput, "Suchen")
        .type_text("Film");
    wait_for_label(
        &mut harness,
        "Zur Nachricht von Jonas in #allgemein: Film oder Spiel heute?",
    );
    harness.run_steps(2);
    click_role(&mut harness, Role::Label, "Film oder Spiel heute?");
    let context = format!("GET /channels/{ALLGEMEIN}/messages/{hit}/context");
    wait_for(&mut harness, "the hit in its context", |_| {
        api.saw(&context)
    });
}

/// The workspace where Lena may write, so the composer is there, and
/// speak in a call.
fn writable(api_name: &str) -> (TempConfig, FakeApi) {
    let config = TempConfig::new(api_name);
    let api = FakeApi::start(true, |method, path, _| {
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
            list.push(json!("send_files"));
            list.push(json!("speak"));
        }
        if let Some(list) = reply.body.as_array_mut() {
            for server in list {
                if let Some(list) = server["permissions"].as_array_mut() {
                    list.push(json!("send_messages"));
                    list.push(json!("speak"));
                }
            }
        }
        Some(reply)
    });
    (config, api)
}

/// GEL-143: a conversation opened from the sidebar takes what is typed
/// next, without a click into its composer.
#[test]
fn an_opened_conversation_takes_the_keyboard() {
    let (_config, api) = writable("open-focus");
    let spiele = "00000000-0000-4000-8000-0000000000c3";
    let home = crate::app::testkit::HOME;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{spiele}"));
    wait_for_label(&mut harness, "Nachricht an #spiele");
    click(&mut harness, "allgemein");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    assert!(
        harness.get_by_label("Nachricht an #allgemein").is_focused(),
        "the composer has the keyboard"
    );
    harness.event(egui::Event::Text("Hallo".into()));
    harness.run_steps(2);
    assert_eq!(
        crate::screens::chat::chat_state(&harness.ctx)
            .lock()
            .composers
            .values()
            .map(|c| c.draft.as_str())
            .filter(|draft| !draft.is_empty())
            .collect::<Vec<_>>(),
        ["Hallo"]
    );
}

/// GEL-483: after Esc took the keyboard out of the composer, the next
/// letter typed lands in it again, in the app with its shell around it;
/// the shell's Alt+↓ still moves to the next channel. (Alt+↓ carries no
/// text, so it says nothing about the composer: no key that types is
/// taken by the shell on a chat page.)
#[test]
fn a_letter_typed_after_escape_lands_in_the_composer() {
    let (_config, api) = writable("type-to-composer");
    let home = crate::app::testkit::HOME;
    let allgemein = crate::app::testkit::ALLGEMEIN;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!harness.get_by_label("Nachricht an #allgemein").is_focused());
    harness.input_mut().events.extend([
        egui::Event::Key {
            key: egui::Key::H,
            physical_key: Some(egui::Key::H),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        },
        egui::Event::Text("H".into()),
    ]);
    harness.run_steps(2);
    assert!(harness.get_by_label("Nachricht an #allgemein").is_focused());
    let drafts = |harness: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        crate::screens::chat::chat_state(&harness.ctx)
            .lock()
            .composers
            .values()
            .map(|c| c.draft.clone())
            .filter(|draft| !draft.is_empty())
            .collect::<Vec<_>>()
    };
    assert_eq!(drafts(&harness), ["H"]);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    crate::app::testkit::wait_until(&mut harness, "the next channel", |h| {
        h.state_mut().app().expect("app").nav().route().path() != format!("/s/{home}/c/{allgemein}")
    });
}

/// GEL-483: in a call with push-to-talk on V and the microphone on, the
/// window follows V: it opens the microphone and types nothing, and a
/// letter typed while V is held does not take the keyboard (which would
/// close the microphone). Muted, the window does not follow V, and "v"
/// lands in the composer like any letter.
#[test]
fn in_a_call_the_push_to_talk_key_talks_instead_of_typing() {
    let (_config, api) = writable("type-to-composer-ptt");
    let home = crate::app::testkit::HOME;
    let allgemein = crate::app::testkit::ALLGEMEIN;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    crate::screens::settings::prefs::update(&harness.ctx, |p| {
        p.voice_input = "ptt".into();
        p.set_ptt_key("KeyV", "V");
    });
    let call = harness.state_mut().app().expect("app").call().clone();
    let in_call = |muted: bool| gelabber_call::CallState {
        status: gelabber_call::CallStatus::Connected,
        server: Some(home.parse().unwrap()),
        channel: Some(uuid::Uuid::from_u128(0xb1)),
        muted,
        ..gelabber_call::CallState::default()
    };
    call.set_state(in_call(false));
    call.set_settings(crate::screens::voice::sync::settings(
        &crate::screens::settings::prefs::get(&harness.ctx),
    ));
    wait_for_label(&mut harness, "Verlassen");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    let field = "Nachricht an #allgemein";
    assert!(!harness.get_by_label(field).is_focused());
    let key = |key: egui::Key, pressed: bool| egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let drafts = |harness: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        crate::screens::chat::chat_state(&harness.ctx)
            .lock()
            .composers
            .values()
            .map(|c| c.draft.clone())
            .filter(|draft| !draft.is_empty())
            .collect::<Vec<_>>()
    };
    harness
        .input_mut()
        .events
        .extend([key(egui::Key::V, true), egui::Event::Text("v".into())]);
    harness.run_steps(2);
    assert!(call.push_to_talk_held(), "V talks");
    assert!(!harness.get_by_label(field).is_focused(), "V types nothing");
    harness
        .input_mut()
        .events
        .extend([key(egui::Key::H, true), egui::Event::Text("h".into())]);
    harness.run_steps(2);
    assert!(
        !harness.get_by_label(field).is_focused(),
        "a letter while V is held"
    );
    assert!(call.push_to_talk_held(), "the microphone stays open");
    harness
        .input_mut()
        .events
        .extend([key(egui::Key::H, false), key(egui::Key::V, false)]);
    harness.run_steps(2);
    assert!(!call.push_to_talk_held());
    assert!(drafts(&harness).is_empty());

    call.set_state(in_call(true));
    harness.run_steps(2);
    harness
        .input_mut()
        .events
        .extend([key(egui::Key::V, true), egui::Event::Text("v".into())]);
    harness.run_steps(2);
    assert!(harness.get_by_label(field).is_focused(), "muted, V types");
    assert_eq!(drafts(&harness), ["v"]);
}

/// GEL-210: Strg+Alt+O opens the composer's picker, also while it is
/// focused.
#[test]
fn the_emoji_key_opens_the_picker() {
    let (_config, api) = writable("picker-key");
    let home = crate::app::testkit::HOME;
    let channel = crate::app::testkit::ALLGEMEIN;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{channel}"));
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    press(&mut harness, Row::Emoji, 0);
    // The button and the picker's title.
    wait_for(&mut harness, "the picker", |h| {
        h.query_all_by_label("Emoji einfügen").count() > 1
    });
}

/// A picker left open closes with its page: back (Alt+←) and forward
/// again find the composer without it, the draft kept.
#[test]
fn a_picker_closes_when_the_route_changes() {
    let (_config, api) = writable("picker-route");
    let spiele = "00000000-0000-4000-8000-0000000000c3";
    let home = crate::app::testkit::HOME;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{spiele}"));
    wait_for_label(&mut harness, "Nachricht an #spiele");
    click(&mut harness, "allgemein");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    click(&mut harness, "Emoji einfügen");
    wait_for(&mut harness, "the picker", |h| {
        h.query_all_by_label("Emoji einfügen").count() > 1
    });
    press(&mut harness, Row::History, 0);
    wait_for_label(&mut harness, "Nachricht an #spiele");
    harness.run_steps(4);
    assert_eq!(harness.query_all_by_label("Emoji einfügen").count(), 1);
    press(&mut harness, Row::History, 1);
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(4);
    assert_eq!(
        harness.query_all_by_label("Emoji einfügen").count(),
        1,
        "closed with its page"
    );
}

/// In English the conversation and its emoji picker speak English
/// (the picker's names: `emoji::tests`).
#[test]
fn the_conversation_speaks_english() {
    let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
    let _config = TempConfig::new("chat-english");
    let api = FakeApi::start(true, |method, path, _| {
        if let Some(account) = crate::app::testkit::english_account(method, path) {
            return Some(account);
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        Some(reply)
    });
    let home = crate::app::testkit::HOME;
    let allgemein = crate::app::testkit::ALLGEMEIN;
    let mut harness = launcher(&api, &format!("/s/{home}/c/{allgemein}"));
    wait_for_label(&mut harness, "Message #allgemein");
    harness.get_by_label("Search");
    assert!(harness.query_by_label("Nachricht an #allgemein").is_none());
    harness.run_steps(4);
    click(&mut harness, "Insert emoji");
    // The picker's title is the button's label.
    wait_for(&mut harness, "the picker", |h| {
        h.query_all_by_label("Insert emoji").count() > 1
    });
}

/// GEL-278: the open channel deleted elsewhere says so in a toast and
/// leaves for the server's first text channel; the page shows no
/// status code on the way.
#[test]
fn a_deleted_open_channel_leaves_for_the_first_channel_with_a_toast() {
    use crate::app::testkit::{
        ALLGEMEIN, EPOCH, HOME, wait_for_path, wait_for_text, wait_until_idle,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    // #musik, the last channel of Plaudern.
    const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
    let _config = TempConfig::new("chat-channel-deleted");
    let deleted = Arc::new(AtomicBool::new(false));
    let gone = deleted.clone();
    let api = FakeApi::with_gateway(true, move |method, path, _| {
        if gone.load(Ordering::SeqCst) && path == format!("/channels/{MUSIK}/messages") {
            return Some(Reply::error(404, "not_found"));
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        if gone.load(Ordering::SeqCst)
            && let Some(list) = reply
                .body
                .get_mut("channels")
                .and_then(|c| c.as_array_mut())
        {
            list.retain(|c| c["id"] != MUSIK);
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{MUSIK}"));
    wait_for(&mut harness, "#musik and its topic", |h| {
        h.query_by_label("Nachricht an #musik").is_some()
            && api.gateway.subscribed(HOME, Some(MUSIK))
    });
    wait_until_idle(&mut harness);
    deleted.store(true, Ordering::SeqCst);
    api.gateway
        .push(json!({"op": "e", "t": "e", "s": HOME, "n": 1, "ep": EPOCH,
                            "d": {"k": "a", "channel_deleted": MUSIK}}));
    wait_for_path(&mut harness, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_text(&mut harness, "Dieser Kanal wurde gelöscht.");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    wait_until_idle(&mut harness);
    assert!(harness.query_by_label_contains("404").is_none());
    assert!(harness.query_by_label_contains("not_found").is_none());
}

/// GEL-107: a role the message mentioned with effect is a chip whose card
/// names the role and counts its holders; picked from the `@…` list, a
/// role goes out as its token.
#[test]
fn a_role_is_mentioned_and_its_chip_opens_its_card() {
    use crate::app::testkit::{ALLGEMEIN, HOME, MODERATION};
    let _config = TempConfig::new("role-mention");
    let sent = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let bodies = sent.clone();
    let api = FakeApi::start(true, move |method, path, body| {
        if method == "POST" && path == format!("/channels/{ALLGEMEIN}/messages") {
            bodies.lock().push(body.to_owned());
            return Some(Reply::error(503, "internal"));
        }
        if method == "GET" && path == format!("/channels/{ALLGEMEIN}/messages") {
            let mut message = history_message(1, &format!("Achtung <@&{MODERATION}>"));
            message["mention_roles"] = json!([MODERATION]);
            return Some(Reply::json(
                json!({"messages": [message], "has_more": false}),
            ));
        }
        let mut reply = workspace(method, path)?;
        let servers = match reply.body.as_array_mut() {
            Some(list) => list.iter_mut().collect::<Vec<_>>(),
            None => vec![&mut reply.body],
        };
        for server in servers {
            if let Some(list) = server["permissions"].as_array_mut() {
                list.push(json!("send_messages"));
            }
            if let Some(lena) = server.get_mut("members").and_then(|m| m.get_mut(0)) {
                lena["role_ids"] = json!([MODERATION]);
            }
            if let Some(moderation) = server.get_mut("roles").and_then(|r| r.get_mut(0)) {
                moderation["mentionable"] = json!(true);
            }
        }
        Some(reply)
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    wait_for_label(&mut harness, "@Moderation");
    harness.run_steps(4);
    click_role(&mut harness, egui::accesskit::Role::Button, "@Moderation");
    wait_for_label(&mut harness, "1 Mitglied");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);

    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(2);
    harness.event(egui::Event::Text("@mod".into()));
    harness.run_steps(3);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    harness.key_press(egui::Key::Enter);
    wait_for(&mut harness, "the message sent", |_| {
        !sent.lock().is_empty()
    });
    let body = sent.lock()[0].clone();
    assert!(body.contains(&format!("<@&{MODERATION}>")), "{body}");
}

/// GEL-329: whether Lena may join Jonas's 👍 follows `add_reactions`, also
/// without `send_messages`.
#[test]
fn reacting_follows_add_reactions() {
    use crate::app::testkit::{ALLGEMEIN, HOME, lena};
    use egui_kittest::kittest::NodeT;
    for (flags, may) in [
        (&["add_reactions"][..], true),
        (&["send_messages"][..], false),
        (&[][..], false),
    ] {
        let _config = TempConfig::new("react-permission");
        let api = FakeApi::start(true, move |method, path, _| {
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    let mut message = history_message(1, "Hallo");
                    message["reactions"] = json!([{"emoji": "👍", "user_ids": ["00000000-0000-4000-8000-00000000007c"]}]);
                    return Some(Reply::json(
                        json!({"messages": [message], "has_more": false}),
                    ));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply.body.get_mut("permissions") {
                *list = json!(flags);
            }
            if path == "/servers"
                && let Some(servers) = reply.body.as_array_mut()
            {
                for server in servers {
                    server["permissions"] = json!(flags);
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "👍: 1 Reaktion");
        harness.run_steps(2);
        let chip = harness.get_by_label("👍: 1 Reaktion");
        assert_eq!(!chip.accesskit_node().is_disabled(), may, "{flags:?}");
    }
}

/// GEL-149: a member with `manage_messages` right-clicks a reaction chip for
/// its menu: all of the emoji's reactions come off, or one person's. Without
/// the right, the right click opens the message's menu, which has no such
/// entries.
#[test]
fn moderators_take_reactions_off_from_the_chip() {
    use crate::app::testkit::{ALLGEMEIN, HOME, LENA, lena};
    use egui::accesskit::Role;
    const MIA: &str = "00000000-0000-4000-8000-000000000038";
    const MESSAGE: &str = "00000000-0000-4000-8000-000000000101";
    for (flags, moderates) in [(&["manage_messages"][..], true), (&[][..], false)] {
        let _config = TempConfig::new("reaction-moderation");
        let reactions = std::sync::Arc::new(parking_lot::Mutex::new(json!([
            {"emoji": "👍", "user_ids": [MIA]},
            {"emoji": "🎉", "user_ids": [MIA, LENA]}
        ])));
        let api = FakeApi::start(true, move |method, path, _| {
            // Each change raises the revision, as the server's do.
            let message = |reactions: &serde_json::Value| {
                let mut message = history_message(1, "Hallo");
                message["revision"] = json!(2 - reactions.as_array().unwrap().len());
                message["reactions"] = reactions.clone();
                message
            };
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    let message = message(&reactions.lock());
                    return Some(Reply::json(
                        json!({"messages": [message], "has_more": false}),
                    ));
                }
                ("DELETE", p) if p.starts_with(&format!("/messages/{MESSAGE}/reactions/")) => {
                    let mut kept = reactions.lock();
                    // "/all" takes 🎉 off, Mia's 👍 goes by "/users/".
                    let gone = if p.ends_with("/all") { "🎉" } else { "👍" };
                    kept.as_array_mut().unwrap().retain(|r| r["emoji"] != gone);
                    return Some(Reply::json(message(&kept)));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply.body.get_mut("permissions") {
                *list = json!(flags);
            }
            if path == "/servers"
                && let Some(servers) = reply.body.as_array_mut()
            {
                for server in servers {
                    server["permissions"] = json!(flags);
                }
            }
            if let Some(members) = reply.body.get_mut("members").and_then(|m| m.as_array_mut()) {
                let mut mia = members[0].clone();
                mia["user_id"] = json!(MIA);
                mia["name"] = json!("Mia");
                mia["role"] = json!("member");
                members.push(mia);
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "👍: 1 Reaktion");
        harness.run_steps(2);
        if !moderates {
            harness.get_by_label("👍: 1 Reaktion").click_secondary();
            wait_for_label(&mut harness, "Text kopieren");
            assert!(
                harness
                    .query_by_label("Alle 👍-Reaktionen entfernen")
                    .is_none()
                    && harness.query_by_label("Entfernen").is_none(),
                "{flags:?}"
            );
            continue;
        }
        harness
            .get_by_label("🎉: 2 Reaktionen, du hast reagiert")
            .click_secondary();
        wait_for_label(&mut harness, "Alle 🎉-Reaktionen entfernen");
        harness.get_by_label("Reaktionen ansehen");
        // The people who reacted, I as "Du"; not the message's menu.
        harness.get_by_label("Mia");
        harness.get_by_label("Du");
        assert_eq!(harness.query_all_by_label("Entfernen").count(), 2);
        assert!(harness.query_by_label("Text kopieren").is_none());
        click(&mut harness, "Alle 🎉-Reaktionen entfernen");
        wait_for(&mut harness, "🎉 to come off", |h| {
            h.query_by_label_contains("🎉: ").is_none()
        });
        assert!(api.asked(&format!(
            "DELETE /api/messages/{MESSAGE}/reactions/%F0%9F%8E%89/all"
        )));

        harness.get_by_label("👍: 1 Reaktion").click_secondary();
        wait_for_label(&mut harness, "Alle 👍-Reaktionen entfernen");
        click_role(&mut harness, Role::Button, "Entfernen");
        wait_for(&mut harness, "Mia's 👍 to come off", |h| {
            h.query_by_label("👍: 1 Reaktion").is_none()
        });
        assert!(api.asked(&format!(
            "DELETE /api/messages/{MESSAGE}/reactions/%F0%9F%91%8D/users/{MIA}"
        )));
    }
}

/// GEL-92: #allgemein lets only Stammgäste and Moderation write. Lena,
/// a member with `send_messages` but neither role, reads why instead of
/// the composer, and still reacts by `add_reactions`; with one of the
/// roles she writes; without `send_messages` the note stays the old one.
#[test]
fn only_the_roles_of_the_list_write() {
    use crate::app::testkit::{ALLGEMEIN, HOME, MODERATION, STAMMGAESTE, lena};
    use egui_kittest::kittest::NodeT;
    const ONLY: &str = "Nur Moderation und Stammgäste können hier schreiben.";
    const READ_ONLY: &str = "Du kannst in diesem Kanal nicht schreiben.";
    for (flags, held, note) in [
        (&["send_messages", "add_reactions"][..], &[][..], Some(ONLY)),
        (
            &["send_messages", "add_reactions"][..],
            &[STAMMGAESTE][..],
            None,
        ),
        (&["add_reactions"][..], &[][..], Some(READ_ONLY)),
    ] {
        let case = format!("{flags:?} holding {held:?}");
        let _config = TempConfig::new("send-roles");
        let api = FakeApi::start(true, move |method, path, _| {
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    let mut message = history_message(1, "Hallo");
                    message["reactions"] = json!([{"emoji": "👍", "user_ids": ["00000000-0000-4000-8000-00000000007c"]}]);
                    return Some(Reply::json(
                        json!({"messages": [message], "has_more": false}),
                    ));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            let servers = match reply.body.as_array_mut() {
                Some(list) => list.iter_mut().collect(),
                None => vec![&mut reply.body],
            };
            for server in servers {
                server["role"] = json!("member");
                server["permissions"] = json!(flags);
                if let Some(members) = server.get_mut("members") {
                    members[0]["role"] = json!("member");
                    members[0]["role_ids"] = json!(held);
                }
                if let Some(channels) = server.get_mut("channels").and_then(|c| c.as_array_mut()) {
                    for channel in channels.iter_mut().filter(|c| c["id"] == ALLGEMEIN) {
                        channel["send_limited"] = json!(true);
                        channel["send_role_ids"] = json!([STAMMGAESTE, MODERATION]);
                    }
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "👍: 1 Reaktion");
        harness.run_steps(2);
        match note {
            Some(note) => {
                assert!(harness.query_by_label(note).is_some(), "{case}");
                assert!(
                    harness.query_by_label_contains("Nachricht an").is_none(),
                    "{case}"
                );
            }
            None => {
                assert!(harness.query_by_label(ONLY).is_none(), "{case}");
                assert!(
                    harness.query_by_label_contains("Nachricht an").is_some(),
                    "{case}"
                );
            }
        }
        // Reacting follows `add_reactions` alone.
        let chip = harness.get_by_label("👍: 1 Reaktion");
        assert!(!chip.accesskit_node().is_disabled(), "{case}");
    }
}

/// GEL-113: during her timeout Lena, who may write and react, reads until
/// when instead of the composer and cannot join Jonas's 👍; once it ended
/// she writes and reacts again.
#[test]
fn a_timeout_holds_back_writing_and_reacting() {
    use crate::app::testkit::{ALLGEMEIN, HOME, lena};
    use egui_kittest::kittest::NodeT;
    let now = chrono::Utc::now();
    for (end, timed_out) in [
        (now + chrono::Duration::hours(1), true),
        (now - chrono::Duration::minutes(1), false),
    ] {
        let _config = TempConfig::new("timeout-composer");
        let api = FakeApi::start(true, move |method, path, _| {
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    let mut message = history_message(1, "Hallo");
                    message["reactions"] = json!([{"emoji": "👍", "user_ids": ["00000000-0000-4000-8000-00000000007c"]}]);
                    return Some(Reply::json(
                        json!({"messages": [message], "has_more": false}),
                    ));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            let servers = match reply.body.as_array_mut() {
                Some(list) => list.iter_mut().collect(),
                None => vec![&mut reply.body],
            };
            for server in servers {
                server["role"] = json!("member");
                server["permissions"] = json!(["send_messages", "add_reactions"]);
                server["timeout_until"] = json!(end);
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "👍: 1 Reaktion");
        harness.run_steps(2);
        let note = format!(
            "Du hast eine Auszeit bis {}.",
            crate::screens::chat::time::format_when(end, chrono::Utc::now())
        );
        assert_eq!(harness.query_by_label(&note).is_some(), timed_out, "{note}");
        assert_eq!(
            harness.query_by_label_contains("Nachricht an").is_none(),
            timed_out,
            "{note}"
        );
        let chip = harness.get_by_label("👍: 1 Reaktion");
        assert_eq!(chip.accesskit_node().is_disabled(), timed_out, "{note}");
    }
}

/// GEL-157: during her waiting period as a new member Lena, who may write
/// and react, reads when she can write instead of the composer and cannot
/// join Jonas's 👍; rules she has not accepted (GEL-160) are said instead,
/// and a timeout that runs as well before both; once the wait ended she
/// writes and reacts again.
#[test]
fn a_waiting_period_holds_back_writing_and_reacting() {
    use crate::app::testkit::{ALLGEMEIN, HOME, lena};
    use egui_kittest::kittest::NodeT;
    let now = chrono::Utc::now();
    let hour = chrono::Duration::hours(1);
    for (waiting, timeout, rules) in [
        (now + hour, None, false),
        (now + hour, None, true),
        (now + hour, Some(now + hour * 2), true),
        (now - chrono::Duration::minutes(1), None, false),
    ] {
        let _config = TempConfig::new("waiting-composer");
        let api = FakeApi::start(true, move |method, path, _| {
            match (method, path) {
                ("GET", "/auth/session") => {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                ("GET", p) if p == format!("/channels/{ALLGEMEIN}/messages") => {
                    let mut message = history_message(1, "Hallo");
                    message["reactions"] = json!([{"emoji": "👍", "user_ids": ["00000000-0000-4000-8000-00000000007c"]}]);
                    return Some(Reply::json(
                        json!({"messages": [message], "has_more": false}),
                    ));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            let servers = match reply.body.as_array_mut() {
                Some(list) => list.iter_mut().collect(),
                None => vec![&mut reply.body],
            };
            for server in servers {
                server["role"] = json!("member");
                server["permissions"] = json!(["send_messages", "add_reactions"]);
                server["waiting_until"] = json!(waiting);
                server["timeout_until"] = json!(timeout);
                server["needs_rules"] = json!(rules);
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "👍: 1 Reaktion");
        harness.run_steps(2);
        let note = match timeout {
            Some(end) => Some(format!(
                "Du hast eine Auszeit bis {}.",
                crate::screens::chat::time::format_when(end, chrono::Utc::now())
            )),
            None if rules => Some("Akzeptiere die Regeln, um mitzumachen.".to_owned()),
            None if waiting > now => Some("Du kannst in 1 Stunde schreiben.".to_owned()),
            None => None,
        };
        let held = note.is_some();
        if let Some(note) = &note {
            assert!(harness.query_all_by_label(note).next().is_some(), "{note}");
        }
        assert_eq!(
            harness.query_by_label_contains("Du kannst").is_some(),
            timeout.is_none() && !rules && held,
            "{note:?}"
        );
        assert_eq!(
            harness.query_by_label_contains("Nachricht an").is_none(),
            held,
            "{note:?}"
        );
        let chip = harness.get_by_label("👍: 1 Reaktion");
        assert_eq!(chip.accesskit_node().is_disabled(), held, "{note:?}");
    }
}

/// GEL-103: the start of #spiele, limited to Moderation and Stammgäste,
/// says whom it is for. Lena, its owner and Wohnzimmer's only member, gets
/// "Kanal bearbeiten", which opens the channel dialog, and in the empty
/// channel "Leute einladen", which opens the invite dialog. #allgemein,
/// open and with a message, names nobody and offers no invite.
#[test]
fn the_start_of_a_limited_channel_says_whom_it_is_for() {
    use crate::app::testkit::{
        ALLGEMEIN, HOME, SPIELE, click_node, click_role, focused_label, wait_for,
    };
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT;
    const FOR: &str = "Dieser Kanal ist für Moderation, Stammgäste.";
    let _config = TempConfig::new("channel-start");
    let api = FakeApi::start(true, |method, path, _| {
        if (method, path) == ("GET", &format!("/channels/{ALLGEMEIN}/messages")) {
            return Some(Reply::json(
                json!({"messages": [history_message(1, "Hallo")], "has_more": false}),
            ));
        }
        workspace(method, path)
    });
    let invites = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        h.query_all_by_label("Leute einladen").count()
    };

    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "Hallo");
    harness.run_steps(2);
    assert!(
        harness
            .query_by_label_contains("Dieser Kanal ist")
            .is_none()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, "Kanal bearbeiten")
            .is_some()
    );
    assert_eq!(invites(&harness), 1, "the sidebar's button alone");
    // Tab reaches the start's button, which is not one of the list's rows.
    let reached = (0..200).any(|_| {
        harness.key_press(egui::Key::Tab);
        harness.run_steps(1);
        focused_label(&harness).as_deref() == Some("Kanal bearbeiten")
    });
    assert!(reached, "Tab never reached „Kanal bearbeiten“");

    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
    wait_for_label(&mut harness, FOR);
    assert_eq!(invites(&harness), 2, "the sidebar's and the start's");
    click_role(&mut harness, Role::Button, "Kanal bearbeiten");
    wait_for(&mut harness, "the channel dialog", |h| {
        h.query_by_role_and_label(Role::Heading, "Kanal bearbeiten")
            .is_some()
    });
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the dialog closed", |h| {
        h.query_by_role_and_label(Role::Heading, "Kanal bearbeiten")
            .is_none()
    });
    // The start's button lies right of the sidebar's.
    click_node(&mut harness, "the start's invite", |h| {
        h.query_all_by_label("Leute einladen")
            .max_by(|a, b| {
                let x =
                    |n: &egui_kittest::Node<'_>| n.accesskit_node().bounding_box().map(|r| r.x0);
                x(a).partial_cmp(&x(b)).unwrap()
            })
            .map(|n| n.accesskit_node().locate().0)
    });
    wait_for(&mut harness, "the invite dialog", |h| {
        h.query_by_role_and_label(Role::Heading, "Zu Wohnzimmer einladen")
            .is_some()
    });
}

/// GEL-291: a DM whose other person deleted their account stays readable:
/// their messages, and replies to them, read "Gelöschtes Konto", the list
/// and the header name them so, the header opens no profile, and a note
/// takes the composer's place.
#[test]
fn a_dm_with_a_deleted_account_stays_readable() {
    use crate::app::testkit::LENA;
    use egui::accesskit::Role;
    let _config = TempConfig::new("dm-peer-deleted");
    const GONE: &str = "00000000-0000-4000-8000-00000000007c";
    let gone = json!({"id": GONE, "name": "", "avatar_url": null, "deleted": true});
    let dm = json!({
        "id": DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z", "peer": gone
    });
    let messages = json!([
        {
            "id": "00000000-0000-4000-8000-000000000101", "channel_id": DM,
            "author": gone, "content": "Bis bald",
            "created_at": "2026-11-05T16:01:00Z", "edited_at": null,
            "revision": 0, "created_order": 1
        },
        {
            "id": "00000000-0000-4000-8000-000000000102", "channel_id": DM,
            "author": {"id": LENA, "name": "Lena", "avatar_url": null},
            "content": "Mach's gut",
            "created_at": "2026-11-05T16:02:00Z", "edited_at": null,
            "revision": 0, "created_order": 2,
            "reply": {
                "id": "00000000-0000-4000-8000-000000000101", "deleted": false,
                "author": {"id": GONE, "name": "", "deleted": true}, "excerpt": "Bis bald"
            }
        }
    ]);
    let api = FakeApi::start(true, move |method, path, _| match (method, path) {
        ("GET", "/dms") => Some(Reply::json(json!([dm]))),
        ("GET", p) if p == format!("/dms/{DM}") => Some(Reply::json(dm.clone())),
        ("GET", p) if p == format!("/channels/{DM}/messages") => Some(Reply::json(
            json!({"messages": messages, "has_more": false}),
        )),
        _ => workspace(method, path),
    });
    let mut harness = launcher(&api, &format!("/d/{DM}"));
    let note =
        "Dieses Konto wurde gelöscht. Du kannst die Unterhaltung lesen, aber nicht mehr schreiben.";
    wait_for_label(&mut harness, note);
    wait_for(&mut harness, "the messages", |h| {
        crate::screens::auth::tests::painted(h, "Mach's gut")
    });
    // The list's row and the header: its name opens the details, its avatar
    // no profile.
    harness.get_by_role_and_label(Role::Link, "Gelöschtes Konto");
    harness.get_by_role_and_label(Role::Button, "Gelöschtes Konto");
    assert!(harness.query_by_label_contains("Profil von").is_none());
    // No composer to write in.
    assert!(harness.query_by_label_contains("Nachricht an").is_none());
    // Each place that names the person says "Gelöschtes Konto".
    let painted_count = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>| {
        fn walk(shape: &egui::Shape, n: &mut usize) {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == "Gelöschtes Konto" => *n += 1,
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, n)),
                _ => {}
            }
        }
        let mut n = 0;
        h.output()
            .shapes
            .iter()
            .for_each(|c| walk(&c.shape, &mut n));
        n
    };
    // Header, list row, the conversation's start, the message's author
    // and the reply's head.
    assert_eq!(painted_count(&harness), 5);
}

const ORIGINAL: &str = "00000000-0000-4000-8000-000000000101";

/// #allgemein opened with a stored draft that answers [`ORIGINAL`], whose
/// author was called Jona then.
fn open_stored_reply(api: &FakeApi) -> egui_kittest::Harness<'static, crate::setup::Launcher> {
    use crate::app::testkit::{ALLGEMEIN, HOME};
    let mut harness = launcher(api, &format!("/s/{HOME}/c/{}", crate::app::testkit::SPIELE));
    wait_for_label(&mut harness, "musik");
    let stored = super::Unsent {
        text: "Bin dabei".into(),
        reply: Some(super::Replying {
            id: ORIGINAL.parse().expect("an id"),
            author_id: uuid::Uuid::from_u128(0x7c),
            author_name: "Jona".into(),
            notify: false,
        }),
    };
    super::restore_drafts(
        &harness.ctx.clone(),
        std::iter::once((ALLGEMEIN.parse().expect("an id"), stored)).collect(),
    );
    click(&mut harness, "allgemein");
    wait_for_label(&mut harness, "Nachricht an #allgemein");
    harness
}

/// The API of [`live_api`] where asking for [`ORIGINAL`] gets `context`.
fn reply_api(context: impl Fn() -> Reply + Send + Sync + 'static) -> FakeApi {
    use crate::app::testkit::ALLGEMEIN;
    FakeApi::with_gateway(true, move |method, path, _| {
        if path == format!("/channels/{ALLGEMEIN}/messages/{ORIGINAL}/context") {
            return Some(context());
        }
        let mut reply = workspace(method, path)?;
        if let Some(list) = reply
            .body
            .get_mut("permissions")
            .and_then(|p| p.as_array_mut())
        {
            list.push(json!("send_messages"));
        }
        Some(reply)
    })
}

fn stored_drafts(ctx: &egui::Context) -> Vec<(String, Option<super::Replying>)> {
    super::drafts(ctx)
        .into_values()
        .map(|unsent| (unsent.text, unsent.reply))
        .collect()
}

/// The reply bar is there: its switch is, with any name.
fn reply_bar(harness: &egui_kittest::Harness<'_, crate::setup::Launcher>) -> bool {
    harness.query_by_label_contains("benachrichtigen").is_some()
}

/// GEL-342: a draft stored as a reply shows its reply bar again, with the
/// author's name as it is now and the switch as it was. Esc drops only the
/// reply, and what is stored follows.
#[test]
fn a_stored_reply_is_a_reply_again_until_escape() {
    let _config = TempConfig::new("stored-reply");
    let api = reply_api(|| {
        Reply::json(json!({
            "messages": [history_message(1, "Kommt ihr heute?")],
            "target_id": ORIGINAL, "before": "", "after": ""
        }))
    });
    let mut harness = open_stored_reply(&api);
    wait_for_label(&mut harness, "@ Jonas benachrichtigen");
    let drafts = stored_drafts(&harness.ctx);
    let reply = drafts[0].1.as_ref().expect("the reply");
    assert_eq!(reply.author_name, "Jonas");
    assert!(!reply.notify);

    click(&mut harness, "Nachricht an #allgemein");
    harness.run_steps(2);
    harness.key_press(egui::Key::Escape);
    wait_for(&mut harness, "the reply bar to go", |h| !reply_bar(h));
    assert_eq!(
        stored_drafts(&harness.ctx),
        [("Bin dabei".to_owned(), None)]
    );
}

/// The answered message was deleted meanwhile: the draft stays, as a normal
/// message.
#[test]
fn a_stored_reply_to_a_deleted_message_is_a_normal_draft() {
    let _config = TempConfig::new("stored-reply-deleted");
    let api = reply_api(|| Reply::error(404, "not_found"));
    let mut harness = open_stored_reply(&api);
    wait_for(&mut harness, "the reply bar to go", |h| {
        api.saw(&format!(
            "GET /channels/{}/messages/{ORIGINAL}/context",
            crate::app::testkit::ALLGEMEIN
        )) && !reply_bar(h)
    });
    assert_eq!(
        stored_drafts(&harness.ctx),
        [("Bin dabei".to_owned(), None)]
    );
}

/// Without an answer from the server the bar stays with the stored name.
/// The message deleted later, while the app runs, ends the reply.
#[test]
fn a_stored_reply_stays_while_the_server_cannot_say() {
    use crate::app::testkit::{ALLGEMEIN, EPOCH, HOME, wait_until_idle};
    let _config = TempConfig::new("stored-reply-offline");
    let api = reply_api(|| Reply::error(503, "internal"));
    let mut harness = open_stored_reply(&api);
    wait_for(&mut harness, "the question and the subscription", |_| {
        api.saw(&format!(
            "GET /channels/{ALLGEMEIN}/messages/{ORIGINAL}/context"
        )) && api.gateway.subscribed(HOME, Some(ALLGEMEIN))
    });
    wait_until_idle(&mut harness);
    harness.get_by_label("@ Jona benachrichtigen");

    api.gateway.push(json!({
        "op": "e", "t": "d", "s": HOME, "c": ALLGEMEIN, "n": 1, "ep": EPOCH, "i": ORIGINAL
    }));
    wait_for(&mut harness, "the reply bar to go", |h| !reply_bar(h));
    assert_eq!(
        stored_drafts(&harness.ctx),
        [("Bin dabei".to_owned(), None)]
    );
}

/// GEL-85: "/gif cats" opens the picker with the search and the keyboard in
/// it; closed again, the keyboard is back in the composer.
#[test]
fn the_gif_command_opens_the_picker_with_its_search() {
    use crate::app::testkit::{ALLGEMEIN, HOME, wait_until_idle};
    let _config = TempConfig::new("gif-command");
    let api = FakeApi::start(true, |method, path, _| match (method, path) {
        ("GET", "/gifs") => Some(Reply::json(json!({"enabled": true, "provider": "klipy"}))),
        ("GET", p) if p.starts_with("/gifs/") => {
            Some(Reply::json(json!({"gifs": [], "next_page": null})))
        }
        _ => {
            let mut reply = workspace(method, path)?;
            let rights = reply.body.get_mut("permissions");
            if let Some(list) = rights.and_then(|p| p.as_array_mut()) {
                list.push(json!("send_messages"));
            }
            Some(reply)
        }
    });
    let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
    wait_for_label(&mut harness, "GIF senden");
    wait_until_idle(&mut harness);
    let typed = |harness: &mut egui_kittest::Harness<'_, _>, text: &str| {
        harness.event(egui::Event::Text(text.into()));
        harness.run_steps(3);
    };
    let field = |h: &egui_kittest::Harness<'_, _>, value: &str| {
        h.query_all_by_value(value).next().is_some()
    };
    typed(&mut harness, "/gif cats");
    harness.key_press(egui::Key::Enter);
    wait_until_idle(&mut harness);
    assert!(api.asked_starting("GET /api/gifs/search?q=cats"));
    typed(&mut harness, "!");
    assert!(field(&harness, "cats!"));
    harness.key_press(egui::Key::Escape);
    wait_until_idle(&mut harness);
    typed(&mut harness, "/m");
    assert!(field(&harness, "/m"));
}
