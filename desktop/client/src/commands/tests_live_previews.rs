use std::sync::Arc;
use std::time::{Duration, Instant};

use super::tests::{routes, signed_in, wait};
use super::*;
use crate::gateway::GatewayEvent;
use crate::store::PREVIEW_KEPT;

const ME: Uuid = Uuid::from_u128(1);
const ADA: Uuid = Uuid::from_u128(2);
const BEN: Uuid = Uuid::from_u128(3);
const SERVER: Uuid = Uuid::from_u128(7);
const LOUNGE: Uuid = Uuid::from_u128(5);
const CLOSED: Uuid = Uuid::from_u128(6);

type Seen = Arc<parking_lot::Mutex<Vec<String>>>;

/// Signed in on a server with a visible voice channel, where Ada's Live
/// runs since `since`.
fn client(answer: fn(&str) -> (&'static str, String), since: u64) -> (Client, Seen) {
    let (url, seen) = routes(answer);
    let client = Client::new(&url).unwrap();
    signed_in(&client, LOUNGE);
    may_join(&client, &["join_voice"]);
    client.on_gateway(GatewayEvent::LivePreviews(true));
    roster(&client, serde_json::json!([live(ADA, LOUNGE, since)]));
    (client, seen)
}

fn may_join(client: &Client, permissions: &[&str]) {
    let server = serde_json::json!({
        "id": SERVER, "name": "Filmclub", "owner_id": BEN, "icon_url": null,
        "created_at": "2026-10-01T00:00:00Z", "role": "member",
        "default_notify_level": "all", "afk_timeout_s": 900, "permissions": permissions,
        "member_permissions": [], "blocked": false, "categories": [],
        "channels": [{
            "id": LOUNGE, "server_id": SERVER, "category_id": null,
            "name": "Lounge", "kind": "voice", "limited": false, "role_ids": [],
            "created_at": "2026-10-01T00:00:00Z",
        }],
        "members": [], "roles": [], "emoji": [],
    });
    client.write(|s| {
        s.servers = vec![serde_json::from_value(server.clone()).unwrap()];
        let detail: ServerDetail = serde_json::from_value(server).unwrap();
        assert_eq!(detail.channels.len(), 1);
        s.server_details.insert(SERVER, detail);
    });
}

fn live(user: Uuid, channel: Uuid, since: u64) -> serde_json::Value {
    serde_json::json!({"u": user, "c": channel, "s": true, "ls": since})
}

fn frame(client: &Client, frame: serde_json::Value) {
    client.on_gateway(GatewayEvent::Frame(serde_json::from_value(frame).unwrap()));
}

fn roster(client: &Client, snap: serde_json::Value) {
    frame(
        client,
        serde_json::json!({"op": "sig", "t": "r", "s": SERVER, "snap": snap}),
    );
}

fn screen(client: &Client, t: &str) {
    frame(
        client,
        serde_json::json!({"op": "sig", "t": t, "s": SERVER, "c": LOUNGE, "u": ADA, "k": "s"}),
    );
}

fn announced(client: &Client, n: Option<u64>) {
    frame(
        client,
        serde_json::json!({"op": "lp", "s": SERVER, "c": LOUNGE, "u": ADA, "n": n}),
    );
}

fn shown(client: &Client) -> Option<Vec<u8>> {
    client
        .live_preview(SERVER, LOUNGE, ADA)
        .map(|p| p.jpeg.to_vec())
}

fn asked(seen: &Seen) -> usize {
    let line = format!("GET /api/channels/{LOUNGE}/live-preview/{ADA} HTTP/1.1");
    let seen = seen.lock();
    assert!(seen.iter().all(|l| *l == line), "{seen:?}");
    seen.len()
}

fn picture(_: &str) -> (&'static str, String) {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ("200 OK", format!("picture {n}"))
}

/// A place that shows a Live asks for its picture once, and again for every
/// newer one; the one before stays until that is here.
#[test]
fn a_shown_live_loads_its_picture_and_each_newer_one() {
    let (client, seen) = client(picture, 100);
    announced(&client, Some(1));
    assert_eq!(asked(&seen), 0, "nothing shows it yet");
    assert_eq!(shown(&client), None);
    wait("the picture", || shown(&client).is_some());
    let first = shown(&client);
    assert_eq!(asked(&seen), 1);

    announced(&client, Some(4));
    assert_eq!(
        shown(&client),
        first,
        "the old one until the new one is here"
    );
    wait("the newer picture", || shown(&client) != first);
    assert!(shown(&client).is_some());
    announced(&client, Some(4));
    shown(&client);
    assert_eq!(asked(&seen), 2);
}

/// What ends a picture: `lp` without a number, the end of its Live, and a
/// roster without the Live or with a later one of the same person.
#[test]
fn a_picture_goes_with_its_live() {
    let ends: [fn(&Client); 5] = [
        |c| announced(c, None),
        |c| screen(c, "u"),
        |c| screen(c, "l"),
        |c| roster(c, serde_json::json!([{"u": ADA, "c": LOUNGE}])),
        |c| roster(c, serde_json::json!([live(ADA, LOUNGE, 200)])),
    ];
    for (i, end) in ends.into_iter().enumerate() {
        let (client, _) = client(picture, 100);
        wait("the picture", || shown(&client).is_some());
        end(&client);
        screen(&client, "p");
        let left = client.with_state(|s| s.live_picture(SERVER, LOUNGE, ADA).is_some());
        assert!(!left, "end {i}");
    }
}

/// Only who may join hears of a picture, and only for someone else's Live
/// on a server that takes them: nothing else asks.
#[test]
fn nothing_is_asked_for_that_may_not_be_seen() {
    let (client, seen) = client(picture, 100);
    let none = |channel, user| assert!(client.live_preview(SERVER, channel, user).is_none());
    none(LOUNGE, BEN);
    roster(
        &client,
        serde_json::json!([
            live(ME, LOUNGE, 1),
            live(BEN, CLOSED, 2),
            live(ADA, LOUNGE, 3)
        ]),
    );
    none(LOUNGE, ME);
    none(CLOSED, BEN);
    may_join(&client, &[]);
    none(LOUNGE, ADA);
    may_join(&client, &["join_voice"]);
    client.on_gateway(GatewayEvent::LivePreviews(false));
    none(LOUNGE, ADA);
    assert_eq!(asked(&seen), 0);

    client.on_gateway(GatewayEvent::LivePreviews(true));
    wait("the picture", || shown(&client).is_some());
    client.on_gateway(GatewayEvent::LivePreviews(false));
    assert_eq!(shown(&client), None);
}

/// The answers here are given by hand, to come when they should.
fn ask(client: &Client) -> u64 {
    client.write(|s| s.ask_live_preview((SERVER, LOUNGE, ADA)).unwrap())
}

fn answer(client: &Client, live: u64, now: Instant) {
    let key = (SERVER, LOUNGE, ADA);
    client.write(|s| s.live_preview_answered(key, live, Ok(vec![1]), now));
}

fn due(client: &Client) -> bool {
    client.with_state(|s| s.live_preview_due((SERVER, LOUNGE, ADA)))
}

fn held(client: &Client) -> bool {
    client.with_state(|s| s.live_picture(SERVER, LOUNGE, ADA).is_some())
}

/// The answer for a Live that ended meanwhile, or whose picture was taken
/// back, shows nothing, also not on the person's next Live.
#[test]
fn a_late_answer_is_not_shown() {
    let (client, _) = client(picture, 100);
    let first = ask(&client);
    screen(&client, "u");
    screen(&client, "p");
    let second = ask(&client);
    answer(&client, first, Instant::now());
    assert!(!held(&client));
    answer(&client, second, Instant::now());
    assert!(held(&client));

    announced(&client, Some(2));
    let third = ask(&client);
    announced(&client, None);
    answer(&client, third, Instant::now());
    assert!(!held(&client));
}

/// Without a newer one a picture goes when the server's does too.
#[test]
fn an_old_picture_goes() {
    let (client, _) = client(picture, 100);
    let at = Instant::now();
    let live = ask(&client);
    answer(&client, live, at);
    let after = |past| {
        client.write(|s| s.drop_old_live_pictures(at + past));
        held(&client)
    };
    assert!(after(PREVIEW_KEPT - Duration::from_secs(1)));
    assert!(after(Duration::ZERO));
    assert!(!after(PREVIEW_KEPT));
}

/// A new socket may have missed a newer picture: it is asked for again,
/// while the one here stays.
#[test]
fn a_reconnect_asks_again() {
    let (client, _) = client(picture, 100);
    let live = ask(&client);
    answer(&client, live, Instant::now());
    assert!(!due(&client));
    client.write(State::live_previews_missed);
    assert!(due(&client) && held(&client));
}

/// A 404 takes the picture away, and nothing asks again until a newer one is
/// announced.
#[test]
fn a_live_without_a_picture_is_asked_once() {
    let (client, _) = client(picture, 100);
    let live = ask(&client);
    answer(&client, live, Instant::now());
    announced(&client, Some(1));
    let live = ask(&client);
    let none = Err(ApiError::Api {
        status: 404,
        code: "not_found".into(),
        message: "not found".into(),
        fields: serde_json::Value::Null,
        retry_after: None,
        request_id: None,
        scope: None,
        limit: None,
        measure: None,
    });
    let key = (SERVER, LOUNGE, ADA);
    client.write(|s| s.live_preview_answered(key, live, none, Instant::now()));
    assert!(!held(&client) && !due(&client));
    announced(&client, Some(2));
    assert!(due(&client));
}
