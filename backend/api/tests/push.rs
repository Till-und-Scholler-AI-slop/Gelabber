//! Web Push (#243): subscriptions, who gets a push and what it carries. A
//! fake push service on loopback plays the browser vendor.
use crate::common;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::{Router, routing};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use common::Client;
use common::ws::{self, Ws};
use gelabber_api::push::webpush::{Vapid, decrypt};
use gelabber_api::{AppState, Config, app};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

struct Hit {
    path: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

/// Answers 201, 410 for an endpoint under `/gone/`, 500 under `/fail/`,
/// 400 under `/bad/`, 403 under `/denied/`, 413 under `/big/`.
async fn fake_service() -> (String, mpsc::UnboundedReceiver<Hit>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let router = Router::new()
        .route(
            "/{*path}",
            routing::post(
                |State(tx): State<mpsc::UnboundedSender<Hit>>,
                 Path(path): Path<String>,
                 headers: HeaderMap,
                 body: axum::body::Bytes| async move {
                    let gone = path.starts_with("gone/");
                    let fail = path.starts_with("fail/");
                    let bad = path.starts_with("bad/");
                    let denied = path.starts_with("denied/");
                    let big = path.starts_with("big/");
                    let _ = tx.send(Hit {
                        path,
                        headers,
                        body: body.to_vec(),
                    });
                    if gone {
                        StatusCode::GONE
                    } else if bad {
                        StatusCode::BAD_REQUEST
                    } else if denied {
                        StatusCode::FORBIDDEN
                    } else if big {
                        StatusCode::PAYLOAD_TOO_LARGE
                    } else if fail {
                        StatusCode::INTERNAL_SERVER_ERROR
                    } else {
                        StatusCode::CREATED
                    }
                },
            ),
        )
        .with_state(tx);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}"), rx)
}

fn push_state(pool: PgPool, vapid_private: Option<&str>) -> AppState {
    push_state_at(pool, vapid_private, None)
}

/// As [`push_state`], for an instance that knows its public address.
fn push_state_at(pool: PgPool, vapid_private: Option<&str>, public_url: Option<&str>) -> AppState {
    push_state_for(pool, vapid_private, public_url, Some(2))
}

/// As [`push_state_at`], with sessions that live `ttl_hours` (`None`: no
/// absolute lifetime, the default); the idle window is the default one, or
/// as long where that is shorter.
fn push_state_for(
    pool: PgPool,
    vapid_private: Option<&str>,
    public_url: Option<&str>,
    ttl_hours: Option<u64>,
) -> AppState {
    let redis = common::redis_url();
    let private = vapid_private.map(str::to_owned);
    let public_url = public_url.map(str::to_owned);
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(redis.clone()),
        "API_SESSION_TTL_HOURS" => ttl_hours.map(|hours| hours.to_string()),
        "API_WS_HEARTBEAT_MS" => Some("40".to_owned()),
        "API_WS_DEAD_MS" => Some(common::WS_DEAD_MS.to_string()),
        "VAPID_PRIVATE_KEY" => private.clone(),
        "VAPID_SUBJECT" => Some("mailto:admin@test.example".to_owned()),
        "PUSH_ALLOWED_HOSTS" => Some("127.0.0.1".to_owned()),
        "APP_PUBLIC_URL" => public_url.clone(),
        _ => None,
    })
    .expect("push test config");
    let mut state = AppState::with_pool(&config, pool).expect("state");
    // The last-call tests run its sweep by hand.
    state.workers.last_call = None;
    state
}

/// A browser's subscription keys; the private half decrypts what it gets.
struct Browser {
    endpoint: String,
    private: String,
    public: String,
    auth: String,
}

impl Browser {
    fn new(service: &str, path: &str) -> Self {
        let (private, public) = Vapid::generate();
        Self {
            endpoint: format!("{service}/{path}"),
            private,
            public,
            auth: B64.encode(rand::random::<[u8; 16]>()),
        }
    }

    fn json(&self) -> Value {
        json!({"endpoint": self.endpoint, "keys": {"p256dh": self.public, "auth": self.auth}})
    }

    /// The push message as it arrives, declared notification and all.
    fn message(&self, hit: &Hit) -> Value {
        let plain = decrypt(&self.private, &self.auth, &hit.body).expect("decrypts");
        serde_json::from_slice(&plain).unwrap()
    }

    /// What the service worker reads of it (`pushed` in `web/public/sw.js`):
    /// the declared notification's `data`, with its `title` and `body`.
    fn open(&self, hit: &Hit) -> Value {
        let message = self.message(hit);
        assert_eq!(message["web_push"], 8030, "{message}");
        let declared = &message["notification"];
        let mut read = declared["data"].clone();
        assert!(read.is_object(), "{message}");
        read["title"] = declared["title"].clone();
        read["body"] = declared["body"].clone();
        read
    }
}

struct World {
    state: AppState,
    a: Client,
    b: Client,
    server: String,
    channel: String,
    dm: String,
    hits: mpsc::UnboundedReceiver<Hit>,
    service: String,
    vapid_public: String,
}

async fn user(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let r = client.register(email, "test-pass-123", name).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    client
}

async fn setup(pool: PgPool) -> World {
    setup_at(pool, None).await
}

async fn setup_at(pool: PgPool, public_url: Option<&str>) -> World {
    setup_for(pool, public_url, Some(2)).await
}

/// A world whose sessions live 30 days and end after 14 unused, as a real
/// one's do.
async fn setup_long(pool: PgPool) -> World {
    setup_for(pool, None, Some(30 * 24)).await
}

/// The default lifetime (GEL-83): the idle window alone.
async fn setup_idle_only(pool: PgPool) -> World {
    setup_for(pool, None, None).await
}

async fn setup_for(pool: PgPool, public_url: Option<&str>, ttl_hours: Option<u64>) -> World {
    let (private, vapid_public) = Vapid::generate();
    let state = push_state_for(pool, Some(&private), public_url, ttl_hours);
    let (service, hits) = fake_service().await;
    let mut a = user(&state, "a@test.example", "Ada").await;
    let mut b = user(&state, "b@test.example", "Bob").await;
    let server = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Chat"})))
        .await;
    let sid = server.body["id"].as_str().unwrap().to_owned();
    let cid = server.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = b
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id": b.user_id()})),
        )
        .await;
    assert!(dm.status.is_success(), "{}", dm.body);
    World {
        state,
        a,
        b,
        server: sid,
        channel: cid,
        dm: dm.body["id"].as_str().unwrap().to_owned(),
        hits,
        service,
        vapid_public,
    }
}

async fn subscribe(client: &mut Client, browser: &Browser) {
    let r = client
        .send(
            Method::POST,
            "/api/push/subscriptions",
            Some(browser.json()),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
}

async fn post(client: &mut Client, channel: &str, text: &str) -> Value {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content": text})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body
}

async fn next(hits: &mut mpsc::UnboundedReceiver<Hit>) -> Hit {
    tokio::time::timeout(Duration::from_secs(5), hits.recv())
        .await
        .expect("a push arrives")
        .unwrap()
}

async fn subscriptions(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM push_subscriptions")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_a_key_there_is_no_push(pool: PgPool) {
    let state = push_state(pool, None);
    let mut a = user(&state, "a@test.example", "Ada").await;
    let key = a.send(Method::GET, "/api/push/key", None).await;
    assert_eq!(key.status, StatusCode::OK);
    assert_eq!(key.body, json!({"key": null}));
    let browser = Browser::new("http://127.0.0.1:9", "x");
    let r = a
        .send(
            Method::POST,
            "/api/push/subscriptions",
            Some(browser.json()),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_subscription_is_checked_and_can_be_removed(pool: PgPool) {
    let World {
        mut a,
        service,
        vapid_public,
        ..
    } = setup(pool.clone()).await;
    let key = a.send(Method::GET, "/api/push/key", None).await;
    assert_eq!(key.body["key"], vapid_public);

    let good = Browser::new(&service, "sub/1");
    for (body, field) in [
        (
            json!({"endpoint": "https://evil.example/x", "keys": good.json()["keys"]}),
            "endpoint",
        ),
        (
            json!({"endpoint": "http://10.0.0.1/x", "keys": good.json()["keys"]}),
            "endpoint",
        ),
        (
            json!({"endpoint": good.endpoint, "keys": {"p256dh": "nope", "auth": good.auth}}),
            "keys",
        ),
    ] {
        let r = a
            .send(Method::POST, "/api/push/subscriptions", Some(body.clone()))
            .await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert!(r.body.to_string().contains(field), "{}", r.body);
    }
    assert_eq!(subscriptions(&pool).await, 0);
    subscribe(&mut a, &good).await;
    // Again: still one.
    subscribe(&mut a, &good).await;
    assert_eq!(subscriptions(&pool).await, 1);
    let r = a
        .send(
            Method::DELETE,
            "/api/push/subscriptions",
            Some(json!({"endpoint": good.endpoint})),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(subscriptions(&pool).await, 0);
}

/// Subscribes `browser` with the device's choice merged into its body.
async fn subscribe_with(
    client: &mut Client,
    browser: &Browser,
    choice: Value,
) -> (StatusCode, Value) {
    let mut body = browser.json();
    for (key, value) in choice.as_object().unwrap() {
        body[key] = value.clone();
    }
    let r = client
        .send(Method::POST, "/api/push/subscriptions", Some(body))
        .await;
    (r.status, r.body)
}

/// The paths of every push that went out since the last look, sorted.
async fn pushed_to(state: &AppState, hits: &mut mpsc::UnboundedReceiver<Hit>) -> Vec<String> {
    settled(state).await;
    let mut paths = Vec::new();
    while let Ok(hit) = hits.try_recv() {
        paths.push(hit.path);
    }
    paths.sort();
    paths
}

/// What a subscription takes as stored: switched on, and its kinds.
async fn choice(pool: &PgPool, browser: &Browser) -> (Uuid, bool, Vec<String>) {
    sqlx::query_as("SELECT user_id, enabled, kinds FROM push_subscriptions WHERE endpoint=$1")
        .bind(&browser.endpoint)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A device takes only the kinds of push it chose (GEL-235), each named
/// once; a kind this server does not know is refused. Subscribing again
/// without a choice keeps it, and an account that takes the subscription
/// over starts from every kind.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_device_takes_the_kinds_it_chose(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let laptop = Browser::new(&service, "sub/laptop");
    subscribe(&mut b, &laptop).await;
    let phone = Browser::new(&service, "sub/phone");
    let (status, body) = subscribe_with(&mut b, &phone, json!({"kinds": ["dm", "calls"]})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["kinds"], "invalid", "{body}");
    let (status, body) = subscribe_with(
        &mut b,
        &phone,
        json!({"kinds": ["voice", "server", "server"]}),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let bob = Uuid::parse_str(b.user_id()).unwrap();
    assert_eq!(
        choice(&pool, &phone).await,
        (bob, true, vec!["server".to_owned(), "voice".to_owned()])
    );

    post(&mut a, &dm, "eins").await;
    assert_eq!(pushed_to(&state, &mut hits).await, ["sub/laptop"]);
    post(&mut a, &channel, "zwei").await;
    assert_eq!(
        pushed_to(&state, &mut hits).await,
        ["sub/laptop", "sub/phone"]
    );

    // An app that sends no choice, as one of the previous version does.
    subscribe(&mut b, &phone).await;
    post(&mut a, &dm, "drei").await;
    assert_eq!(pushed_to(&state, &mut hits).await, ["sub/laptop"]);

    // Ada signs in on the phone: hers takes every kind.
    subscribe(&mut a, &phone).await;
    let ada = Uuid::parse_str(a.user_id()).unwrap();
    assert_eq!(
        choice(&pool, &phone).await,
        (
            ada,
            true,
            ["server", "dm", "request", "voice"]
                .map(str::to_owned)
                .to_vec()
        )
    );
}

/// A device that turned its push off (GEL-235) takes none, not even of the
/// kinds it chose, nor the last call before its session ends; subscribing
/// again without a choice leaves it off.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_device_with_push_off_takes_nothing(pool: PgPool) {
    use gelabber_api::push::last_call::sweep;
    let World {
        state,
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let laptop = Browser::new(&service, "sub/laptop");
    subscribe(&mut b, &laptop).await;
    let phone = Browser::new(&service, "sub/phone");
    let (status, body) = subscribe_with(&mut b, &phone, json!({"enabled": false})).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    subscribe(&mut b, &phone).await;
    let bob = b.user_id().to_owned();

    post(&mut a, &dm, "eins").await;
    post(&mut a, &channel, &format!("<@{bob}> zwei")).await;
    assert_eq!(
        pushed_to(&state, &mut hits).await,
        ["sub/laptop", "sub/laptop"]
    );
    session_ends_in(&pool, &bob, "10 minutes").await;
    assert_eq!(sweep(&state).await.unwrap(), 1);
    assert_eq!(pushed_to(&state, &mut hits).await, ["sub/laptop"]);

    let (status, body) = subscribe_with(&mut b, &phone, json!({"enabled": true})).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    post(&mut a, &dm, "drei").await;
    assert_eq!(
        pushed_to(&state, &mut hits).await,
        ["sub/laptop", "sub/phone"]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_dm_pushes_an_encrypted_preview(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        vapid_public,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let message = post(
        &mut a,
        &dm,
        &format!("hallo <@{}>,\n  wie gehts?", b.user_id()),
    )
    .await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(hit.headers["content-encoding"], "aes128gcm");
    assert_eq!(hit.headers["urgency"], "high");
    assert!(hit.headers["ttl"].to_str().unwrap().parse::<u32>().unwrap() > 0);
    let auth = hit.headers["authorization"].to_str().unwrap();
    let (token, key) = auth
        .strip_prefix("vapid t=")
        .unwrap()
        .split_once(", k=")
        .unwrap();
    assert_eq!(key, vapid_public);
    let claims: Value =
        serde_json::from_slice(&B64.decode(token.split('.').nth(1).unwrap()).unwrap()).unwrap();
    assert_eq!(claims["aud"], service);
    assert_eq!(claims["sub"], "mailto:admin@test.example");

    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada");
    assert_eq!(payload["body"], "hallo @Bob, wie gehts?");
    assert_eq!(payload["path"], format!("/d/{dm}"));
    assert_eq!(payload["user"], b.user_id());
    assert_eq!(payload["channel"], dm);
    assert_eq!(payload["message"], message["id"]);

    // A poll says what it is; the line that names its result pushes nothing
    // (GEL-90): the next push is the message after it.
    let poll = json!({ "question": "Kino?", "answers": ["ja", "nein"], "duration_hours": 1 });
    let path = format!("/api/channels/{dm}/messages");
    let poll = a
        .send(Method::POST, &path, Some(json!({ "poll": poll })))
        .await;
    assert_eq!(poll.status, StatusCode::CREATED, "{}", poll.body);
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Umfrage: Kino?"
    );
    let path = format!(
        "/api/messages/{}/poll/end",
        poll.body["id"].as_str().unwrap()
    );
    assert_eq!(
        a.send(Method::POST, &path, None).await.status,
        StatusCode::OK
    );
    post(&mut a, &dm, "danach").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "danach");

    // Never to the author.
    let ada = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada).await;
    post(&mut a, &dm, "noch was").await;
    assert_eq!(next(&mut hits).await.path, "sub/bob");
}

/// GEL-309: a voice message has no text; its push names it and its length.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_message_is_named_with_its_length(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let signed = a
        .send(
            Method::POST,
            &format!("/api/channels/{dm}/attachments"),
            Some(json!({
                "filename": "Sprachnachricht.ogg",
                "content_type": "audio/ogg",
                "size": 4,
                "voice": { "duration_ms": 42_000, "waveform": "A".repeat(88) },
            })),
        )
        .await;
    assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
    let id = signed.body["id"].as_str().unwrap();
    a.store
        .put(&format!("att/{id}"), "audio/ogg", b"OggS".to_vec())
        .await
        .unwrap();
    let sent = a
        .send(
            Method::POST,
            &format!("/api/channels/{dm}/messages"),
            Some(json!({ "content": "", "attachment_ids": [id] })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Sprachnachricht (0:42)");
}

/// GEL-112: a push of files alone says "Spoiler" where one of them is, and a
/// hidden text stays hidden.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_reveals_no_spoiler(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let signed = a
        .send(
            Method::POST,
            &format!("/api/channels/{dm}/attachments"),
            Some(json!({ "filename": "ende.txt", "content_type": "text/plain", "size": 4 })),
        )
        .await;
    assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
    let id = signed.body["id"].as_str().unwrap();
    a.store
        .put(&format!("att/{id}"), "text/plain", b"Ende".to_vec())
        .await
        .unwrap();
    let sent = a
        .send(
            Method::POST,
            &format!("/api/channels/{dm}/messages"),
            Some(json!({ "attachment_ids": [id], "attachment_spoilers": { id: true } })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "Spoiler");
    post(&mut a, &dm, "Am Ende ||stirbt Snape||").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "Am Ende ▒▒▒");
}

async fn level(client: &mut Client, scope: &str, id: &str, level: Value) {
    let r = client
        .send(
            Method::PUT,
            &format!("/api/{scope}/{id}/notification-settings"),
            Some(json!({ "level": level })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

async fn channel(client: &mut Client, server: &str, name: &str) -> String {
    let r = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({ "name": name })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_declares_its_notification(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let message = post(&mut a, &dm, "hallo").await;
    let id = message["id"].as_str().unwrap();
    let payload = browser.message(&next(&mut hits).await);
    // A declarative push message: a browser that knows them shows this
    // without the worker's help.
    assert_eq!(payload["web_push"], 8030);
    assert_eq!(payload["mutable"], true);
    assert_eq!(
        payload["notification"],
        json!({
            "title": "Ada",
            "body": "hallo",
            // No public address is set: the path, for the app's own.
            "navigate": format!("/d/{dm}"),
            "tag": format!("gelabber:{bob}:{dm}"),
            "lang": "de",
            "renotify": true,
            "silent": false,
            "data": {
                "path": format!("/d/{dm}"),
                "user": bob,
                "channel": dm,
                "message": id,
                "at": message["created_at"],
                // What the worker ends the text with when this replaces
                // an older notification of the conversation.
                "more": "{count} neue Nachrichten",
                // The action that marks the conversation read (GEL-239).
                "read_action": "Als gelesen markieren",
            },
        })
    );

    // A recall replaces it without a sound.
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let recalled = browser.message(&next(&mut hits).await);
    let declared = &recalled["notification"];
    assert_eq!(declared["body"], "Nachricht gelöscht");
    assert_eq!(declared["tag"], format!("gelabber:{bob}:{dm}"));
    assert_eq!(declared["renotify"], false);
    assert_eq!(declared["silent"], true);
    assert_eq!(declared["data"]["recall"], true);
    assert_eq!(declared["data"]["message"], id);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_declared_notification_leads_to_the_public_address(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup_at(pool, Some("https://chat.test.example/")).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    post(&mut a, &channel, "plain").await;
    let payload = browser.message(&next(&mut hits).await);
    assert_eq!(
        payload["notification"]["navigate"],
        format!("https://chat.test.example/s/{server}/c/{channel}")
    );
    // The worker still gets the path: it opens it in the running app.
    assert_eq!(
        payload["notification"]["data"]["path"],
        format!("/s/{server}/c/{channel}")
    );
}

/// GEL-138: who joins is no news for anyone's device.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_line_that_someone_joined_pushes_to_nobody(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    subscribe(&mut a, &Browser::new(&service, "ada")).await;
    let lines = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({ "system_channel_id": channel })),
        )
        .await;
    assert_eq!(lines.status, StatusCode::OK, "{}", lines.body);
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let page = a
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    let last = page.body["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["system"]["kind"], "member_joined", "{last}");
    assert!(pushed_to(&state, &mut hits).await.is_empty());
    // The device does take what someone writes.
    post(&mut b, &channel, "Hallo Cara").await;
    assert_eq!(pushed_to(&state, &mut hits).await, ["ada"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn in_a_server_the_level_decides_what_pushes(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    // "All" is what a member has without a setting: a message that names
    // nobody pushes too, without waking a sleeping phone for it.
    post(&mut a, &channel, "plain").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "normal");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada · #allgemein · Chat");
    assert_eq!(payload["body"], "plain");
    // GEL-514 (F13): from the second on titled by place, the author
    // before the text.
    assert_eq!(payload["many_title"], "#allgemein · Chat");
    assert_eq!(payload["many_body"], "Ada: plain");
    assert_eq!(payload["path"], format!("/s/{server}/c/{channel}"));

    // At "mentions" it does not. The DM after it is the next to arrive.
    let second = self::channel(&mut a, &server, "zwei").await;
    level(&mut b, "servers", &server, json!("mentions")).await;
    post(&mut a, &second, "plain").await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(browser.open(&hit)["body"], "marker 1");
    // A channel's own "all" wins over its server's "mentions".
    let third = self::channel(&mut a, &server, "drei").await;
    level(&mut b, "channels", &third, json!("all")).await;
    post(&mut a, &third, "hier schon").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "hier schon");

    post(&mut a, &channel, &format!("<@{bob}> schau mal")).await;
    let hit = next(&mut hits).await;
    // A mention wakes the phone, as a direct message does.
    assert_eq!(hit.headers["urgency"], "high");
    let payload = browser.open(&hit);
    // GEL-514 (F12): titled by the person, the place first in the text.
    assert_eq!(payload["title"], "Ada hat dich erwähnt");
    assert_eq!(payload["body"], "#allgemein · Chat\n@Bob schau mal");
    assert_eq!(payload["path"], format!("/s/{server}/c/{channel}"));
    post(&mut a, &channel, "@everyone Essen").await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "#allgemein · Chat\n@everyone Essen"
    );

    // Muted channel, then a server set to nothing: no push.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/notification-settings"),
            Some(json!({"muted": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    post(&mut a, &channel, &format!("<@{bob}> stumm")).await;
    // The push is sent in the background; let it pass the mute check
    // before the mute is lifted.
    settled(&state).await;
    post(&mut a, &dm, "marker 1b").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1b");
    b.send(
        Method::PUT,
        &format!("/api/channels/{channel}/notification-settings"),
        Some(json!({"muted": false})),
    )
    .await;
    b.send(
        Method::PUT,
        &format!("/api/servers/{server}/notification-settings"),
        Some(json!({"level": "none"})),
    )
    .await;
    post(&mut a, &channel, &format!("<@{bob}> nichts")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn hidden_content_pushes_only_who_wrote(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();

    let r = b.send(Method::GET, "/api/notification-privacy", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body,
        json!({"hide_content": false, "reactions": "dms", "live_notices": true})
    );
    // Live notices off, then hidden content alone: each switch the body
    // does not name stays as it is (GEL-235).
    let r = b
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"live_notices": false})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body,
        json!({"hide_content": false, "reactions": "dms", "live_notices": false})
    );
    let r = b
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(
        r.body,
        json!({"hide_content": true, "reactions": "dms", "live_notices": false})
    );
    let r = b.send(Method::GET, "/api/notification-privacy", None).await;
    assert_eq!(
        r.body,
        json!({"hide_content": true, "reactions": "dms", "live_notices": false})
    );
    // Someone else's switches stay as they were.
    let r = a.send(Method::GET, "/api/notification-privacy", None).await;
    assert_eq!(
        r.body,
        json!({"hide_content": false, "reactions": "dms", "live_notices": true})
    );

    let message = post(&mut a, &dm, "geheim").await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht von Ada");
    assert_eq!(payload["body"], "");
    // A tap still leads to the conversation, and the page still dedupes.
    assert_eq!(payload["path"], format!("/d/{dm}"));
    assert_eq!(payload["message"], message["id"]);

    post(&mut a, &channel, &format!("<@{bob}> auch geheim")).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht von Ada");
    assert_eq!(payload["body"], "");
    assert_eq!(payload["path"], format!("/s/{server}/c/{channel}"));

    b.send(
        Method::PUT,
        "/api/notification-privacy",
        Some(json!({"hide_content": false})),
    )
    .await;
    post(&mut a, &dm, "wieder lesbar").await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada");
    assert_eq!(payload["body"], "wieder lesbar");
}

/// GEL-201: two servers may each have an #allgemein, so the title names the
/// server, and the worker gets the author's picture to show.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_push_names_its_server_and_carries_the_authors_picture(pool: PgPool) {
    let World {
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let ada = a.user_id().to_owned();
    let picture = format!("/api/avatars/{ada}/{}", Uuid::new_v4());
    let avatar = |url: Option<String>| {
        let (pool, ada) = (pool.clone(), ada.clone());
        async move {
            sqlx::query("UPDATE users SET avatar_url=$1 WHERE id=$2::uuid")
                .bind(url)
                .bind(ada)
                .execute(&pool)
                .await
                .unwrap();
        }
    };
    avatar(Some(picture.clone())).await;

    let message = post(&mut a, &channel, &format!("<@{bob}> schau mal")).await;
    let id = message["id"].as_str().unwrap();
    let declared = browser.message(&next(&mut hits).await)["notification"].clone();
    // GEL-514: a mention's title is the person, the place the text's
    // first line (F12); several are titled by place, the author before
    // the text (F13).
    assert_eq!(declared["title"], "Ada hat dich erwähnt");
    assert_eq!(declared["body"], "#allgemein · Chat\n@Bob schau mal");
    assert_eq!(declared["data"]["many_title"], "#allgemein · Chat");
    assert!(declared["data"].get("many").is_none(), "{declared}");
    assert_eq!(declared["data"]["many_body"], "Ada: @Bob schau mal");
    assert_eq!(declared["data"]["icon"], picture);
    // The picture needs the session: only the worker can load it, so the
    // notification a browser shows by itself declares none.
    assert!(declared.get("icon").is_none(), "{declared}");
    // What replaces it after a delete names the same place.
    receipts_are(&pool, id, 1).await;
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let recalled = browser.open(&next(&mut hits).await);
    assert_eq!(recalled["recall"], true);
    assert_eq!(recalled["title"], "Ada hat dich erwähnt");

    // A direct message stays under its author's name alone, also with a
    // count.
    post(&mut a, &dm, "hallo").await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada");
    assert_eq!(payload["icon"], picture);
    assert!(payload.get("many").is_none(), "{payload}");
    assert!(payload.get("many_title").is_none(), "{payload}");
    assert!(payload.get("many_body").is_none(), "{payload}");

    // With the content hidden the place stays out, the server's name
    // included; who wrote is said, so their picture stays.
    sqlx::query("UPDATE users SET notifications_hide_content=true WHERE id=$1::uuid")
        .bind(&bob)
        .execute(&pool)
        .await
        .unwrap();
    post(&mut a, &channel, &format!("<@{bob}> geheim")).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht von Ada");
    assert_eq!(payload["body"], "");
    assert_eq!(payload["icon"], picture);
    // GEL-514 (F14): the worker counts on, but says no count: the text
    // stays empty, and the title from the second message on says it.
    assert_eq!(payload["more"], "");
    assert_eq!(payload["many"], "Neue Nachrichten von Ada");
    assert!(payload.get("many_title").is_none(), "{payload}");
    assert!(payload.get("many_body").is_none(), "{payload}");

    // A picture linked from another host is not handed on: a notification
    // contacts no foreign host. No picture, no icon.
    for url in [Some("https://cdn.test.example/ada.png".to_owned()), None] {
        avatar(url).await;
        post(&mut a, &dm, "ohne Bild").await;
        let payload = browser.open(&next(&mut hits).await);
        assert!(payload.get("icon").is_none(), "{payload}");
    }
}

/// GEL-91, GEL-94: a server's push shows the author as the server's members
/// see them, by their nickname and picture there, the name also in what
/// replaces it after a delete. A DM keeps the account's, and the private name the recipient gave
/// the author (GEL-313) never goes into a push.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_push_shows_the_author_as_they_are_there(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let ada = a.user_id().to_owned();
    let r = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}/members/me"),
            Some(json!({ "nickname": "Adi" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let png = gelabber_api::image_size::fixtures::png(64, 64);
    let mut pictures = Vec::new();
    for path in [
        "/api/me/avatar".to_owned(),
        format!("/api/servers/{server}/members/me/avatar"),
    ] {
        let (status, body) = a
            .send_bytes(Method::PUT, &path, "image/png", png.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        pictures.push(body["avatar_url"].clone());
    }
    let r = b
        .send(
            Method::PUT,
            &format!("/api/users/{ada}/nickname"),
            Some(json!({ "nickname": "Schwesterherz" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    let message = post(&mut a, &channel, &format!("<@{bob}> schau mal")).await;
    let id = message["id"].as_str().unwrap();
    let declared = browser.message(&next(&mut hits).await)["notification"].clone();
    assert_eq!(declared["title"], "Adi hat dich erwähnt");
    assert_eq!(declared["data"]["many_body"], "Adi: @Bob schau mal");
    assert_eq!(declared["data"]["icon"], pictures[1]);
    receipts_are(&pool, id, 1).await;
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let recalled = browser.open(&next(&mut hits).await);
    assert_eq!(recalled["recall"], true);
    assert_eq!(recalled["title"], "Adi hat dich erwähnt");

    post(&mut a, &dm, "hallo").await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada");
    assert_eq!(payload["icon"], pictures[0]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_gone_subscription_is_removed_and_a_logout_ends_pushes(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    subscribe(&mut b, &Browser::new(&service, "gone/1")).await;
    post(&mut a, &dm, "eins").await;
    assert_eq!(next(&mut hits).await.path, "gone/1");
    let mut left = 1;
    for _ in 0..50 {
        left = subscriptions(&pool).await;
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(left, 0);

    subscribe(&mut b, &Browser::new(&service, "sub/2")).await;
    let r = b.send(Method::POST, "/api/auth/logout", None).await;
    assert!(r.status.is_success(), "{}", r.body);
    assert_eq!(subscriptions(&pool).await, 0);
}

/// Someone who only knows an endpoint cannot move it to their account; the
/// same browser signing in as someone else (same keys) can.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_endpoint_moves_only_with_its_keys(pool: PgPool) {
    let World {
        mut a,
        mut b,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let thief = Browser::new(&service, "sub/bob");
    subscribe(&mut a, &thief).await;
    let (owner, key): (Uuid, String) =
        sqlx::query_as("SELECT user_id, p256dh FROM push_subscriptions")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(owner.to_string(), b.user_id());
    assert_eq!(key, browser.public);
    subscribe(&mut a, &browser).await;
    let owner: Uuid = sqlx::query_scalar("SELECT user_id FROM push_subscriptions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(owner.to_string(), a.user_id());
}

/// A subscription that keeps failing goes once it has not taken a push for
/// a month and was not re-registered since; a recent one stays, and an
/// outage on the service's side (5xx) costs none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_long_failing_subscription_is_removed(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    for path in ["big/old", "big/new", "big/resynced", "fail/old", "sub/1"] {
        subscribe(&mut b, &Browser::new(&service, path)).await;
    }
    sqlx::query(
        "UPDATE push_subscriptions SET created_at=now()-interval '40 days' \
         WHERE endpoint LIKE '%/old'",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Took its last push long ago, but the app re-subscribed it just now.
    sqlx::query(
        "UPDATE push_subscriptions SET last_ok_at=now()-interval '40 days' \
         WHERE endpoint LIKE '%/resynced'",
    )
    .execute(&pool)
    .await
    .unwrap();
    post(&mut a, &dm, "eins").await;
    for _ in 0..5 {
        next(&mut hits).await;
    }
    let left = endpoints_left(&pool, 4).await;
    assert_eq!(left.len(), 4, "{left:?}");
    assert!(!left.iter().any(|e| e.ends_with("/big/old")), "{left:?}");
}

/// When no push of a message went out, the failures are more likely the
/// server's own (DNS, egress): even a month-old subscription stays.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_no_service_took_costs_no_subscription(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    for path in ["big/old", "fail/old", "gone/1"] {
        subscribe(&mut b, &Browser::new(&service, path)).await;
    }
    sqlx::query(
        "UPDATE push_subscriptions SET created_at=now()-interval '40 days' \
         WHERE endpoint LIKE '%/old'",
    )
    .execute(&pool)
    .await
    .unwrap();
    post(&mut a, &dm, "eins").await;
    for _ in 0..3 {
        next(&mut hits).await;
    }
    let left = endpoints_settled(&state, &pool).await;
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].ends_with("/big/old"), "{left:?}");
    assert!(left[1].ends_with("/fail/old"), "{left:?}");
}

async fn endpoints_left(pool: &PgPool, expected: usize) -> Vec<String> {
    let mut left = Vec::new();
    for _ in 0..50 {
        left = sqlx::query_scalar::<_, String>(
            "SELECT endpoint FROM push_subscriptions ORDER BY endpoint",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        if left.len() == expected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    left
}

/// The endpoints left once every push decided so far is done ([`settled`]):
/// a delivery deletes the gone and failed rows before it ends.
async fn endpoints_settled(state: &AppState, pool: &PgPool) -> Vec<String> {
    settled(state).await;
    sqlx::query_scalar::<_, String>("SELECT endpoint FROM push_subscriptions ORDER BY endpoint")
        .fetch_all(pool)
        .await
        .unwrap()
}

/// A service that refuses a subscription (400, 403 after a key change)
/// while it takes another push of the same message will not take it later
/// either: it goes on that refusal, while a recent one that only failed
/// stays.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refused_subscription_is_removed_at_once(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    for path in ["bad/1", "denied/1", "fail/1", "sub/1"] {
        subscribe(&mut b, &Browser::new(&service, path)).await;
    }
    post(&mut a, &dm, "eins").await;
    for _ in 0..4 {
        next(&mut hits).await;
    }
    let left = endpoints_left(&pool, 2).await;
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].ends_with("/fail/1"), "{left:?}");
    assert!(left[1].ends_with("/sub/1"), "{left:?}");
}

/// Refused by the service across the board, the fault is the server's (a
/// rejected VAPID token, a clock off): no subscription goes, not even one
/// silent for a month.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refusal_of_every_push_keeps_the_subscriptions(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    for path in ["denied/new", "denied/old", "gone/1"] {
        subscribe(&mut b, &Browser::new(&service, path)).await;
    }
    sqlx::query(
        "UPDATE push_subscriptions SET created_at=now()-interval '40 days' \
         WHERE endpoint LIKE '%/denied/old'",
    )
    .execute(&pool)
    .await
    .unwrap();
    post(&mut a, &dm, "eins").await;
    for _ in 0..3 {
        next(&mut hits).await;
    }
    // The gone one goes; both refused ones stay.
    let left = endpoints_settled(&state, &pool).await;
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left[0].ends_with("/denied/new"), "{left:?}");
    assert!(left[1].ends_with("/denied/old"), "{left:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_lively_channel_pushes_once_in_a_while(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    post(&mut a, &channel, "eins").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "eins");
    // The next lines of the conversation stay quiet; the DM is the next
    // push to arrive.
    post(&mut a, &channel, "zwei").await;
    post(&mut a, &channel, "drei").await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
    // A mention is not held back by the lines before it.
    post(&mut a, &channel, &format!("<@{bob}> vier")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "#allgemein · Chat\n@Bob vier"
    );
}

/// Adds members to the server until it has `total`, without accounts
/// anyone could sign in to.
async fn crowd(pool: &PgPool, server: &str, total: i64) {
    let server = Uuid::parse_str(server).unwrap();
    sqlx::query(
        "WITH people AS (
            INSERT INTO users (email, name, username, password_hash)
            SELECT 'crowd-' || gen_random_uuid() || '@test.example', 'Crowd ' || n,
                   'c' || substr(md5(random()::text), 1, 24), 'unused'
            FROM generate_series(1, $2 - (SELECT count(*) FROM server_members WHERE server_id=$1)) AS n
            RETURNING id
         )
         INSERT INTO server_members (server_id, user_id) SELECT $1, id FROM people",
    )
    .bind(server)
    .bind(total)
    .execute(pool)
    .await
    .unwrap();
}

/// Sets the server's default level (GEL-203) as its owner.
async fn default_level(owner: &mut Client, server: &str, level: &str) {
    let r = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({ "default_notify_level": level })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

/// The server's default level (GEL-203), not its size, is the level of a
/// member without a setting of their own: at "mentions" a message that
/// names nobody pushes only to who chose "all" for the server or the
/// channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_server_default_decides_who_hears_ordinary_messages(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    // More than 50 members no longer go quiet on their own.
    crowd(&pool, &server, 51).await;
    post(&mut a, &channel, "gross").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "gross");

    default_level(&mut a, &server, "mentions").await;
    let second = self::channel(&mut a, &server, "zwei").await;
    post(&mut a, &second, "leise").await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");
    // A mention still does.
    post(&mut a, &second, &format!("<@{bob}> du")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "#zwei · Chat\n@Bob du"
    );

    // Bob's own "all" for the server brings them back, but not into a
    // channel he set to "mentions".
    level(&mut b, "servers", &server, json!("all")).await;
    let third = self::channel(&mut a, &server, "drei").await;
    post(&mut a, &third, "gewollt").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "gewollt");
    let fourth = self::channel(&mut a, &server, "vier").await;
    level(&mut b, "channels", &fourth, json!("mentions")).await;
    post(&mut a, &fourth, "nicht hier").await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");
    // An "all" on one channel alone is enough for that channel.
    level(&mut b, "servers", &server, Value::Null).await;
    let fifth = self::channel(&mut a, &server, "fuenf").await;
    level(&mut b, "channels", &fifth, json!("all")).await;
    post(&mut a, &fifth, "nur hier").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "nur hier");
}

/// Until every push decided so far has gone out or been dropped: what
/// was not pushed by then is not pushed at all.
async fn settled(state: &AppState) {
    let push = state.push.as_ref().expect("push on");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while push.deliveries_under_way() > 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "pushes still under way after 5 s"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn focus_is(state: &AppState, user: &str, on: bool) {
    let user = Uuid::parse_str(user).unwrap();
    for _ in 0..100 {
        if state.gateway.has_focus(user).await.unwrap() == on {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("focus never became {on}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_page_in_front_holds_pushes_back(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();

    let mut ws = ws::connect(addr, &b).await;
    ws::send(&mut ws, json!({"op":"f","on":true})).await;
    focus_is(&state, b.user_id(), true).await;
    // In front, but showing something else: the page does not subscribe to
    // this conversation, so the push still goes.
    post(&mut a, &dm, "anderswo").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "anderswo");

    // A page in front that follows the conversation holds the push back.
    ws::send(&mut ws, json!({"op":"s","s":dm,"c":dm})).await;
    ws::until(&mut ws, |f| f["op"] == "ok").await;
    post(&mut a, &dm, "gesehen").await;
    // The push runs after the answer; it has looked at the focus once it
    // is settled.
    settled(&state).await;
    ws::send(&mut ws, json!({"op":"f","on":false})).await;
    focus_is(&state, b.user_id(), false).await;
    post(&mut a, &dm, "weg").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "weg");

    // A closed socket gives its focus up.
    ws::send(&mut ws, json!({"op":"f","on":true})).await;
    focus_is(&state, b.user_id(), true).await;
    // While it is in front, wherever: an ordinary message of a server
    // channel stays off the phone, a mention there does not.
    post(&mut a, &channel, "nebenbei").await;
    let bob = b.user_id().to_owned();
    post(&mut a, &channel, &format!("<@{bob}> doch")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "#allgemein · Chat\n@Bob doch"
    );
    drop(ws);
    focus_is(&state, b.user_id(), false).await;
}

async fn receipts(pool: &PgPool, message: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM push_receipts WHERE message_id=$1::uuid")
        .bind(message)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The receipts are written once the push services answered, after the
/// pushes themselves arrived.
async fn receipts_are(pool: &PgPool, message: &str, expected: i64) {
    for _ in 0..100 {
        if receipts(pool, message).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{expected} receipts expected for {message}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_message_recalls_its_push(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    subscribe(&mut b, &Browser::new(&service, "fail/bob")).await;
    let message = post(&mut a, &dm, "geheim").await;
    let id = message["id"].as_str().unwrap();
    let topic = Uuid::parse_str(id).unwrap().simple().to_string();
    let mut first = [next(&mut hits).await, next(&mut hits).await];
    first.sort_by(|x, y| x.path.cmp(&y.path));
    assert_eq!(first[1].path, "sub/bob");
    assert_eq!(first[1].headers["topic"], topic.as_str());
    assert_eq!(browser.open(&first[1])["body"], "geheim");
    // Only the subscription whose service took it.
    receipts_are(&pool, id, 1).await;

    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    // The same topic: a push service still holding the first replaces it.
    assert_eq!(hit.headers["topic"], topic.as_str());
    let payload = browser.open(&hit);
    assert_eq!(payload["recall"], true);
    assert_eq!(payload["body"], "Nachricht gelöscht");
    assert_eq!(payload["title"], "Ada");
    assert_eq!(payload["message"], id);
    assert_eq!(payload["channel"], dm.as_str());
    assert_eq!(payload["user"], b.user_id());
    assert_eq!(receipts(&pool, id).await, 0);

    // Past the TTL the push service holds nothing any more: no recall.
    let old = post(&mut a, &dm, "alt").await;
    let old = old["id"].as_str().unwrap();
    next(&mut hits).await;
    next(&mut hits).await;
    receipts_are(&pool, old, 1).await;
    sqlx::query("UPDATE push_receipts SET sent_at=now() - interval '2 hours'")
        .execute(&pool)
        .await
        .unwrap();
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{old}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    settled(&state).await;
    assert!(hits.try_recv().is_err(), "no recall past the TTL");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_recall_shows_who_wrote_only_where_content_is_hidden(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let message = post(&mut a, &channel, &format!("<@{}> geheim", b.user_id())).await;
    let id = message["id"].as_str().unwrap();
    next(&mut hits).await;
    receipts_are(&pool, id, 1).await;
    sqlx::query("UPDATE users SET notifications_hide_content=true WHERE id=$1::uuid")
        .bind(b.user_id())
        .execute(&pool)
        .await
        .unwrap();
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["recall"], true);
    assert_eq!(payload["title"], "Neue Nachricht von Ada");
    assert_eq!(payload["body"], "Nachricht gelöscht");
    assert_eq!(payload["path"], format!("/s/{server}/c/{channel}"));
}

/// Another device of the same account, signed in on its own.
async fn second_device(state: &AppState, email: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let r = client.login(email, "test-pass-123").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    client
}

async fn read(client: &mut Client, channel: &str, message: Option<&str>) {
    let body = match message {
        Some(id) => json!({"message_id": id}),
        None => json!({}),
    };
    let r = client
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/read"),
            Some(body),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

/// GEL-239: what is read on one device leaves the screens of the others,
/// also where the app is closed. Not the screen of the device that read:
/// its own pages and worker see to that.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_read_elsewhere_withdraws_the_notification(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let phone = Browser::new(&service, "sub/phone");
    subscribe(&mut b, &phone).await;
    let mut laptop = second_device(&state, "b@test.example").await;
    let first = post(&mut a, &dm, "eins").await;
    let first = first["id"].as_str().unwrap();
    next(&mut hits).await;
    let second = post(&mut a, &dm, "zwei").await;
    let second = second["id"].as_str().unwrap();
    next(&mut hits).await;
    receipts_are(&pool, second, 1).await;

    // Up to the first: the notification stands for the second, unread.
    read(&mut laptop, &dm, Some(first)).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/phone");
    let topic = Uuid::parse_str(first).unwrap().simple().to_string();
    assert_eq!(hit.headers["topic"], topic.as_str());
    let withdrawn = phone.open(&hit);
    assert_eq!(withdrawn["recall"], true);
    assert_eq!(withdrawn["read"], true);
    assert_eq!(withdrawn["message"], first);
    assert_eq!(withdrawn["channel"], dm.as_str());
    assert_eq!(withdrawn["user"], b.user_id());
    assert_eq!(withdrawn["title"], "Auf einem anderen Gerät gelesen");
    assert_eq!(withdrawn["path"], format!("/d/{dm}"));
    assert_eq!(receipts(&pool, first).await, 0);
    assert_eq!(receipts(&pool, second).await, 1);

    // Then all of it, under the topic of the newest push.
    read(&mut laptop, &dm, None).await;
    let hit = next(&mut hits).await;
    let topic = Uuid::parse_str(second).unwrap().simple().to_string();
    assert_eq!(hit.headers["topic"], topic.as_str());
    let withdrawn = phone.open(&hit);
    assert_eq!(withdrawn["read"], true);
    assert_eq!(withdrawn["message"], second);
    assert_eq!(receipts(&pool, second).await, 0);

    // Withdrawn once: reading again sends nothing.
    read(&mut laptop, &dm, None).await;
    // Nor does a read on the phone itself.
    let third = post(&mut a, &dm, "drei").await;
    let third = third["id"].as_str().unwrap();
    next(&mut hits).await;
    receipts_are(&pool, third, 1).await;
    read(&mut b, &dm, None).await;
    settled(&state).await;
    assert!(
        hits.try_recv().is_err(),
        "nothing withdrawn twice or at home"
    );
    assert_eq!(receipts(&pool, third).await, 1);
}

/// GEL-239: everything read at once, or a server, withdraws each of its
/// conversations.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bulk_read_withdraws_each_conversation(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let phone = Browser::new(&service, "sub/phone");
    subscribe(&mut b, &phone).await;
    let mut laptop = second_device(&state, "b@test.example").await;
    let bob = b.user_id().to_owned();
    post(&mut a, &channel, &format!("<@{bob}> hier")).await;
    next(&mut hits).await;
    post(&mut a, &dm, "und hier").await;
    next(&mut hits).await;
    settled(&state).await;

    let r = laptop
        .send(Method::PUT, &format!("/api/servers/{server}/read"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let withdrawn = phone.open(&next(&mut hits).await);
    assert_eq!(withdrawn["read"], true);
    assert_eq!(withdrawn["channel"], channel.as_str());
    assert_eq!(withdrawn["path"], format!("/s/{server}/c/{channel}"));

    let r = laptop
        .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let withdrawn = phone.open(&next(&mut hits).await);
    assert_eq!(withdrawn["read"], true);
    assert_eq!(withdrawn["channel"], dm.as_str());
    settled(&state).await;
    assert!(hits.try_recv().is_err(), "each conversation once");
}

/// Issue #515: a push is in its recipient's language, also a recall.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_speaks_the_recipient_language(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    let ada_browser = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada_browser).await;
    let r = b
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    sqlx::query("UPDATE users SET notifications_hide_content=true")
        .execute(&pool)
        .await
        .unwrap();

    let message = post(&mut a, &dm, "secret").await;
    let id = message["id"].as_str().unwrap();
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    let payload = bob_browser.open(&hit);
    assert_eq!(payload["title"], "New message from Ada");
    assert_eq!(payload["body"], "");
    // GEL-514 (F14): no count is said with the content hidden.
    assert_eq!(payload["more"], "");
    assert_eq!(payload["many"], "New messages from Ada");
    assert_eq!(payload["read_action"], "Mark as read");
    receipts_are(&pool, id, 1).await;
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let payload = bob_browser.open(&next(&mut hits).await);
    assert_eq!(payload["recall"], true);
    assert_eq!(payload["title"], "New message from Ada");
    assert_eq!(payload["body"], "Message deleted");

    // Ada still reads German.
    let message = post(&mut b, &dm, "geheim").await;
    let id = message["id"].as_str().unwrap();
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/ada");
    let payload = ada_browser.open(&hit);
    assert_eq!(payload["title"], "Neue Nachricht von Bob");
    receipts_are(&pool, id, 1).await;
    let r = b
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let payload = ada_browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht von Bob");
    assert_eq!(payload["body"], "Nachricht gelöscht");
}

/// GEL-260: a time in a message reads on the recipient's clock, in the push
/// of the message and in that of a reaction to it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_writes_a_time_on_the_recipient_clock(pool: PgPool) {
    let World {
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    let ada_browser = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada_browser).await;
    for (client, body) in [
        (&mut a, json!({ "time_format": "h12" })),
        (&mut b, json!({ "locale": "en", "time_format": "h12" })),
    ] {
        let r = client.send(Method::PUT, "/api/me/locale", Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    }
    let message = post(&mut a, &dm, "um <t:1795287600:t>").await;
    let push = bob_browser.open(&next(&mut hits).await);
    assert_eq!(push["body"], "um 21/11/2026, 7:00 pm UTC");

    let id = message["id"].as_str().unwrap();
    let path = format!("/api/messages/{id}/reactions/%F0%9F%91%8D");
    let r = b.send(Method::PUT, &path, None).await;
    assert!(r.status.is_success(), "{}", r.body);
    let push = ada_browser.open(&next(&mut hits).await);
    assert_eq!(push["body"], "um 21.11.2026, 7:00 PM UTC");
}

/// GEL-115: a push names an unrenamed starter channel, where it was written
/// and where its text links one, in the recipient's language.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_names_a_starter_channel_in_the_recipient_language(pool: PgPool) {
    let World {
        mut a,
        mut b,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let r = b
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let text = format!("<@{}> in <#{channel}>", b.user_id());
    post(&mut a, &channel, &text).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(push["body"], "#general · Chat\n@Bob in #general");

    let r = a
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({ "name": "treff" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    post(&mut a, &channel, &text).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(push["body"], "#treff · Chat\n@Bob in #treff");
}

/// GEL-338: a push names a linked channel only where every member sees it,
/// so no name of a hidden one leaks, and gives a time in UTC.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_names_a_linked_channel_only_if_everyone_sees_it(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let open = channel(&mut a, &server, "plaene").await;
    let hidden = channel(&mut a, &server, "vorstand").await;
    let place = channel(&mut a, &server, "treff").await;
    sqlx::query("UPDATE channels SET limited=true WHERE id=$1::uuid")
        .bind(&hidden)
        .execute(&pool)
        .await
        .unwrap();
    let bob = b.user_id().to_owned();
    let text = format!("<@{bob}> <#{open}> <#{hidden}> <t:1795287600:R>");
    post(&mut a, &place, &text).await;
    let body = browser.open(&next(&mut hits).await)["body"].to_string();
    assert!(
        body.contains("#plaene #unbekannter Kanal 21.11.2026, 19:00 UTC"),
        "{body}"
    );

    // A direct message has no members who all see a server's channel.
    post(&mut a, &dm, &format!("in <#{open}>")).await;
    let body = browser.open(&next(&mut hits).await)["body"].clone();
    assert_eq!(body, "in #unbekannter Kanal");

    // Without `view_channels` for everyone no channel is open to all.
    sqlx::query(
        "UPDATE servers SET member_permissions=member_permissions & ~131072 WHERE id=$1::uuid",
    )
    .bind(&server)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH r AS (INSERT INTO server_roles (id, server_id, name, color, position, permissions) \
         VALUES (gen_random_uuid(), $1::uuid, 'Gäste', 'green', 1, 131072) RETURNING id) \
         INSERT INTO server_member_roles SELECT $1::uuid, $2::uuid, id FROM r",
    )
    .bind(&server)
    .bind(&bob)
    .execute(&pool)
    .await
    .unwrap();
    post(&mut a, &place, &format!("<@{bob}> in <#{open}>")).await;
    let body = browser.open(&next(&mut hits).await)["body"].to_string();
    assert!(body.contains("in #unbekannter Kanal"), "{body}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_hidden_channel_pushes_nothing(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    // The channel is limited to a role Bob does not hold (#516).
    let role = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/roles"),
            Some(json!({"name": "Stammgäste", "color": "green"})),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let r = a
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({"role_ids": [role.body["id"]]})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let bob = b.user_id().to_owned();
    post(&mut a, &channel, "@everyone Essen").await;
    post(&mut a, &channel, &format!("<@{bob}> schau mal")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
}

/// A message request rings once, however its messages are deleted and
/// sent again, and a friend request taken back and sent again within the
/// hour rings no second time (#563).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn requests_ring_once(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();

    let request = cara
        .send(Method::POST, "/api/dms", Some(json!({"user_id": bob})))
        .await;
    let request = request.body["id"].as_str().unwrap().to_owned();
    let first = post(&mut cara, &request, "hallo").await;
    assert_eq!(browser.open(&next(&mut hits).await)["path"], "/d/requests");
    let id = first["id"].as_str().unwrap();
    let r = cara
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    post(&mut cara, &request, "hallo nochmal").await;

    let send = json!({"user_id": bob});
    let r = cara
        .send(Method::POST, "/api/friends/requests", Some(send.clone()))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    assert_eq!(browser.open(&next(&mut hits).await)["path"], "/d/friends");
    let r = cara
        .send(
            Method::DELETE,
            &format!("/api/friends/requests/{bob}"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let r = cara
        .send(Method::POST, "/api/friends/requests", Some(send))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);

    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
}

/// A request to join the listed server.
async fn asks_to_join(client: &mut Client, server: &str, message: &str) {
    let r = client
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/request"),
            Some(json!({ "message": message })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
}

/// GEL-146: a new request to join pushes to those who answer it: who asked
/// and for which server, never the text, with the queue behind it. The ones
/// of the next five minutes come as one push with their number.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_join_request_pushes_to_those_who_answer_it(pool: PgPool) {
    let World {
        mut state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    state.directory = true;
    sqlx::query(
        "WITH s AS (UPDATE servers SET description = 'Kommt vorbei.' WHERE id = $1 RETURNING id) \
         INSERT INTO server_listings (server_id, listed, language, topic, listed_at) \
         SELECT id, true, 'de', 'other', now() FROM s",
    )
    .bind(server.parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let ada = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada).await;
    // Bob is a member who answers nothing.
    subscribe(&mut b, &Browser::new(&service, "sub/bob")).await;
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let mut dora = user(&state, "d@test.example", "Dora").await;
    let mut emil = user(&state, "e@test.example", "Emil").await;

    asks_to_join(&mut cara, &server, "Mein Geheimnis").await;
    let first = ada.open(&next(&mut hits).await);
    assert_eq!(first["title"], "Cara möchte beitreten");
    assert_eq!(first["body"], "Chat");
    assert_eq!(
        first["path"],
        format!("/s/{server}/settings#server-settings-beitrittsanfragen")
    );
    assert!(!first.to_string().contains("Geheimnis"), "{first}");
    asks_to_join(&mut dora, &server, "").await;
    asks_to_join(&mut emil, &server, "").await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());

    let end_window = || async {
        sqlx::query("UPDATE server_join_notices SET sent_at = sent_at - interval '5 minutes'")
            .execute(&pool)
            .await
            .unwrap();
        gelabber_api::directory::requests::sweep(&state)
            .await
            .unwrap();
    };
    end_window().await;
    assert_eq!(
        ada.open(&next(&mut hits).await)["title"],
        "2 neue Beitrittsanfragen"
    );
    assert!(pushed_to(&state, &mut hits).await.is_empty());

    // With the content hidden: who, not where.
    let hide = a
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({ "hide_content": true })),
        )
        .await;
    assert_eq!(hide.status, StatusCode::OK, "{}", hide.body);
    let mut news = 0;
    let mut ask_anew = async |name: &str| {
        news += 1;
        let mut person = user(&state, &format!("n{news}@test.example"), name).await;
        asks_to_join(&mut person, &server, "").await;
        end_window().await;
    };
    ask_anew("Fred").await;
    let hidden = ada.open(&next(&mut hits).await);
    assert_eq!(hidden["title"], "Fred möchte beitreten");
    assert_eq!(hidden["body"], "");

    // Not where the server is muted or at "nothing", not in do not disturb,
    // and not to a device that takes no server pushes.
    level(&mut a, "servers", &server, json!("none")).await;
    ask_anew("Gina").await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());
    let muted = a
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({ "level": "all", "muted": true })),
        )
        .await;
    assert_eq!(muted.status, StatusCode::OK, "{}", muted.body);
    ask_anew("Hugo").await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());
    level(&mut a, "servers", &server, json!("mentions")).await;
    let dnd = a
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({ "mode": "dnd" })),
        )
        .await;
    assert!(dnd.status.is_success(), "{}", dnd.body);
    ask_anew("Ida").await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());
    let online = a
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({ "mode": "auto" })),
        )
        .await;
    assert!(online.status.is_success(), "{}", online.body);
    let (status, body) = subscribe_with(&mut a, &ada, json!({ "kinds": ["dm"] })).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    ask_anew("Jan").await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());
}

/// GEL-150: a declined request to join pushes to who asked, with the server
/// and the day a new request is possible; with the content hidden, neither.
/// It is a push of the kind for requests, and do not disturb holds it back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_declined_join_request_pushes_to_who_asked(pool: PgPool) {
    let World {
        mut state,
        mut a,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    state.directory = true;
    sqlx::query(
        "INSERT INTO server_listings (server_id, listed, language, topic, listed_at) \
         VALUES ($1, true, 'de', 'other', now())",
    )
    .bind(server.parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let browser = Browser::new(&service, "sub/cara");
    subscribe(&mut cara, &browser).await;
    let mut asked_and_declined = async |cara: &mut Client| {
        sqlx::query("DELETE FROM server_join_requests")
            .execute(&pool)
            .await
            .unwrap();
        asks_to_join(cara, &server, "Hallo").await;
        let path = format!(
            "/api/servers/{server}/join-requests/{}/decline",
            cara.user_id()
        );
        let r = a.send(Method::POST, &path, None).await;
        assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    };

    asked_and_declined(&mut cara).await;
    let told = browser.open(&next(&mut hits).await);
    let retry_at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT decided_at + interval '7 days' FROM server_join_requests")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        told["title"],
        "Deine Beitrittsanfrage wurde nicht angenommen"
    );
    assert_eq!(
        told["body"],
        format!(
            "Chat: Du kannst ab dem {} wieder anfragen.",
            retry_at.format("%d.%m.%Y")
        )
    );
    assert_eq!(told["path"], "/join-requests");
    assert!(!told.to_string().contains("Ada"), "{told}");

    let hide = cara
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({ "hide_content": true })),
        )
        .await;
    assert_eq!(hide.status, StatusCode::OK, "{}", hide.body);
    asked_and_declined(&mut cara).await;
    let hidden = browser.open(&next(&mut hits).await);
    assert_eq!(
        hidden["title"],
        "Deine Beitrittsanfrage wurde nicht angenommen"
    );
    assert_eq!(hidden["body"], "");

    let mut others = browser.json();
    others["kinds"] = json!(["server", "dm", "voice"]);
    let r = cara
        .send(Method::POST, "/api/push/subscriptions", Some(others))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    asked_and_declined(&mut cara).await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());

    let mut requests = browser.json();
    requests["kinds"] = json!(["request"]);
    let r = cara
        .send(Method::POST, "/api/push/subscriptions", Some(requests))
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let r = cara
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "dnd", "duration": "8h"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    asked_and_declined(&mut cara).await;
    assert!(pushed_to(&state, &mut hits).await.is_empty());
}

/// An official operator message (GEL-191) pushes like a DM, to anyone and
/// with its text, where a DM from a stranger would be a message request:
/// titled by the instance, opening the operators' conversation. An account
/// that hides the content of its notifications gets no text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_operator_message_pushes_to_anyone(pool: PgPool) {
    let World {
        state,
        mut hits,
        service,
        ..
    } = setup_at(pool, Some("https://chat.example.org")).await;
    let mut operated = state.clone();
    operated.operators = Arc::new(HashSet::from(["lena@test.example".to_owned()]));
    let mut lena = user(&operated, "lena@test.example", "Lena").await;
    // Cara shares no server and no friendship with anyone.
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let browser = Browser::new(&service, "sub/cara");
    subscribe(&mut cara, &browser).await;
    let path = format!("/api/operator/accounts/{}/messages", cara.user_id());

    let r = lena
        .send(
            Method::POST,
            &path,
            Some(json!({"content": "**Wartung** heute"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/cara");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "chat.example.org (Operator)");
    assert_eq!(payload["body"], "**Wartung** heute");
    assert_eq!(payload["path"], "/d/operator");
    assert_eq!(payload["message"], r.body["id"]);
    assert_eq!(
        browser.message(&hit)["notification"]["navigate"],
        "https://chat.example.org/d/operator"
    );

    let r = cara
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = lena
        .send(Method::POST, &path, Some(json!({"content": "geheim"})))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "chat.example.org (Operator)");
    assert_eq!(payload["body"], "Neue offizielle Nachricht");
}

/// Nothing from someone the recipient blocks (#565): not their mentions,
/// not `@everyone`. Cara's mention after them is the only push.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nothing_pushes_from_someone_blocked(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let mut c = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap().to_owned();
    let joined = c
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let r = b
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", a.user_id()),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);

    post(&mut a, &channel, &format!("<@{bob}> hallo")).await;
    post(&mut a, &channel, "@everyone Essen").await;
    settled(&state).await;
    post(&mut c, &channel, &format!("<@{bob}> marker")).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "#allgemein · Chat\n@Bob marker");
    settled(&state).await;
    assert!(hits.try_recv().is_err(), "nothing from Ada");
}

/// Do not disturb (#590) holds back every push, DMs and mentions alike,
/// until it is lifted or runs out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn do_not_disturb_holds_back_every_push_until_it_ends(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    let ada_browser = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada_browser).await;
    let bob = b.user_id().to_owned();

    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "dnd", "duration": "1h"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    post(&mut a, &dm, "leise dm").await;
    post(&mut a, &channel, &format!("<@{bob}> leise erwähnt")).await;
    post(&mut a, &channel, "@everyone leise alle").await;
    // Bob's pushes are decided in the background; Ada's marker lets them
    // pass the check before the mode ends.
    settled(&state).await;
    post(&mut b, &dm, "marker").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/ada");
    assert_eq!(ada_browser.open(&hit)["body"], "marker");

    // Runs out: pushes resume, though nobody swept yet.
    sqlx::query("UPDATE users SET presence_mode_until = now() - interval '1 second' WHERE id = $1")
        .bind(Uuid::parse_str(&bob).unwrap())
        .execute(&pool)
        .await
        .unwrap();
    post(&mut a, &dm, "wieder laut").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(bob_browser.open(&hit)["body"], "wieder laut");

    // Lifted by hand after a new one.
    b.send(
        Method::PUT,
        "/api/me/presence",
        Some(json!({"mode": "dnd", "duration": "forever"})),
    )
    .await;
    post(&mut a, &dm, "wieder leise").await;
    settled(&state).await;
    post(&mut b, &dm, "marker 2").await;
    assert_eq!(ada_browser.open(&next(&mut hits).await)["body"], "marker 2");
    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "auto"})),
        )
        .await;
    assert_eq!(r.body, json!({"mode": "auto", "until": null}));
    post(&mut a, &dm, "laut").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(bob_browser.open(&hit)["body"], "laut");
}

/// `@here` pushes to an invisible member it reached (GEL-43), although the
/// message others read does not name them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn here_pushes_to_an_invisible_member(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    // Only what names Bob pushes, not every message of the server.
    level(&mut b, "servers", &server, json!("mentions")).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "invisible"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let mut ws = ws::connect(addr, &b).await;
    ws::send(&mut ws, json!({"op":"s","s":server})).await;
    let server_id = Uuid::parse_str(&server).unwrap();
    let bob = Uuid::parse_str(b.user_id()).unwrap();
    for _ in 0..100 {
        let present = state.gateway.present_members(server_id).await.unwrap();
        if present.iter().any(|entry| entry.u == bob) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let message = post(&mut a, &channel, "@here kurz?").await;
    assert_eq!(message["mentions"], json!([]));
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(browser.open(&hit)["body"], "#allgemein · Chat\n@here kurz?");
    drop(ws);
}

/// Do not disturb (#590) holds back friend and message requests (#563)
/// too.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn do_not_disturb_holds_back_requests(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    subscribe(&mut b, &Browser::new(&service, "sub/bob")).await;
    let ada_browser = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada_browser).await;
    let bob = b.user_id().to_owned();
    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "dnd", "duration": "8h"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let r = cara
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({"user_id": bob})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let request = cara
        .send(Method::POST, "/api/dms", Some(json!({"user_id": bob})))
        .await;
    let request = request.body["id"].as_str().unwrap().to_owned();
    post(&mut cara, &request, "hallo").await;
    // Bob's marker reaches Ada; nothing reached Bob before it.
    settled(&state).await;
    post(&mut b, &dm, "marker").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/ada");
    assert_eq!(ada_browser.open(&hit)["body"], "marker");
}

/// Moves the end of every session of `user` to `ends` from now (an
/// interval), as time passing without a use would.
async fn session_ends_in(pool: &PgPool, user: &str, ends: &str) {
    let done = sqlx::query(
        "UPDATE sessions SET expires_at = now() + $2::text::interval WHERE user_id = $1::uuid",
    )
    .bind(user)
    .bind(ends)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(done.rows_affected(), 1);
}

async fn warned(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE warned_at IS NOT NULL")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A session nobody used takes its push subscription with it (#616): two
/// days before, the device hears that once, and again only after a use.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_session_about_to_end_says_so_once(pool: PgPool) {
    use gelabber_api::push::last_call::sweep;
    let World {
        state,
        mut a,
        mut b,
        mut hits,
        service,
        ..
    } = setup_long(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    subscribe(&mut a, &Browser::new(&service, "sub/ada")).await;
    let bob = b.user_id().to_owned();

    // Fresh, and with three days left: nothing to say.
    assert_eq!(sweep(&state).await.unwrap(), 0);
    session_ends_in(&pool, &bob, "3 days").await;
    assert_eq!(sweep(&state).await.unwrap(), 0);

    session_ends_in(&pool, &bob, "47 hours").await;
    assert_eq!(sweep(&state).await.unwrap(), 1);
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(hit.headers["urgency"], "normal");
    // Kept by the push service while the session lasts.
    let ttl: i64 = hit.headers["ttl"].to_str().unwrap().parse().unwrap();
    assert!((46 * 3600..=47 * 3600).contains(&ttl), "{ttl}");
    let payload = bob_browser.open(&hit);
    assert_eq!(payload["title"], "Benachrichtigungen enden bald");
    assert_eq!(
        payload["body"],
        "Du warst länger nicht hier. Öffne Gelabber, damit Benachrichtigungen auf diesem Gerät weiter ankommen."
    );
    assert_eq!(payload["path"], "/");
    assert_eq!(bob_browser.message(&hit)["notification"]["navigate"], "/");
    // A notification of its own: no conversation's tag.
    assert_eq!(payload["channel"], Uuid::nil().to_string());
    assert_eq!(payload.get("recall"), None);

    // Once.
    assert_eq!(sweep(&state).await.unwrap(), 0);
    assert_eq!(warned(&pool).await, 1);

    // Bob opens the app: the session is renewed, and says so again the next
    // time it runs low.
    let r = b.send(Method::GET, "/api/auth/session", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(sweep(&state).await.unwrap(), 0);
    session_ends_in(&pool, &bob, "1 hour").await;
    assert_eq!(sweep(&state).await.unwrap(), 1);
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert!(hits.try_recv().is_err());
}

/// At the end of a session's life opening the app no longer helps: the
/// notice asks for a new sign-in, in the reader's language, once.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn at_the_end_of_its_life_a_session_asks_for_a_new_sign_in(pool: PgPool) {
    use gelabber_api::push::last_call::sweep;
    let World {
        state,
        mut b,
        mut hits,
        service,
        ..
    } = setup_long(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    let r = b
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // Signed in 29 days ago and used ever since.
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '29 days', \
         expires_at = now() + interval '1 day', last_used_at = now() WHERE user_id = $1::uuid",
    )
    .bind(b.user_id())
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(sweep(&state).await.unwrap(), 1);
    let hit = next(&mut hits).await;
    let payload = bob_browser.open(&hit);
    assert_eq!(payload["title"], "Notifications are about to stop");
    assert_eq!(
        payload["body"],
        "The sign-in on this device ends soon. Sign in again to keep notifications coming."
    );
    assert_eq!(bob_browser.message(&hit)["notification"]["lang"], "en");

    // Using the app renews nothing now, and brings no second notice.
    let r = b.send(Method::GET, "/api/auth/session", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(sweep(&state).await.unwrap(), 0);
    assert!(hits.try_recv().is_err());

    // A new sign-in on the same browser starts over.
    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let r = again.login("b@test.example", "test-pass-123").await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    subscribe(&mut again, &bob_browser).await;
    assert_eq!(warned(&pool).await, 0);
    assert_eq!(sweep(&state).await.unwrap(), 0);
}

/// Without an absolute lifetime (the default, GEL-83) no session reaches
/// the end of its life: however old, the notice says opening the app keeps
/// it, which it does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_an_absolute_lifetime_the_notice_says_to_open_the_app(pool: PgPool) {
    use gelabber_api::push::last_call::sweep;
    let World {
        state,
        mut b,
        mut hits,
        service,
        ..
    } = setup_idle_only(pool.clone()).await;
    let bob_browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob_browser).await;
    // Signed in a year ago, unused for 13 days.
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '365 days', \
         expires_at = now() + interval '1 day' WHERE user_id = $1::uuid",
    )
    .bind(b.user_id())
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(sweep(&state).await.unwrap(), 1);
    let payload = bob_browser.open(&next(&mut hits).await);
    assert_eq!(
        payload["body"],
        "Du warst länger nicht hier. Öffne Gelabber, damit Benachrichtigungen auf diesem Gerät weiter ankommen."
    );
}

/// Do not disturb (#590) holds the notice back until it ends; one no push
/// service took comes again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_last_call_waits_for_do_not_disturb_and_is_tried_again(pool: PgPool) {
    use gelabber_api::push::last_call::sweep;
    let World {
        state,
        mut b,
        mut hits,
        service,
        ..
    } = setup_long(pool.clone()).await;
    subscribe(&mut b, &Browser::new(&service, "fail/bob")).await;
    let bob = b.user_id().to_owned();
    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "dnd", "duration": "8h"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    session_ends_in(&pool, &bob, "10 hours").await;
    assert_eq!(sweep(&state).await.unwrap(), 0);
    assert!(hits.try_recv().is_err());

    sqlx::query(
        "UPDATE users SET presence_mode_until = now() - interval '1 second' WHERE id = $1::uuid",
    )
    .bind(&bob)
    .execute(&pool)
    .await
    .unwrap();
    // The push service is down: asked, but not counted as told.
    assert_eq!(sweep(&state).await.unwrap(), 0);
    assert_eq!(next(&mut hits).await.path, "fail/bob");
    assert_eq!(warned(&pool).await, 0);
    assert_eq!(subscriptions(&pool).await, 1);
    assert_eq!(sweep(&state).await.unwrap(), 0);
    assert_eq!(next(&mut hits).await.path, "fail/bob");
}

/// With the push service down, a round of the worker ends after one batch:
/// it does not claim the same subscriptions again and again until the service
/// is back. The next round tries them again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_last_call_round_ends_while_the_push_service_is_down(pool: PgPool) {
    use gelabber_api::push::last_call::round;
    let World {
        state,
        mut b,
        mut hits,
        service,
        ..
    } = setup_long(pool.clone()).await;
    subscribe(&mut b, &Browser::new(&service, "fail/bob")).await;
    // More than one batch (200) of subscriptions, all of them due.
    sqlx::query(
        "INSERT INTO push_subscriptions (endpoint, user_id, session_hash, p256dh, auth)
         SELECT endpoint || '-' || n, user_id, session_hash, p256dh, auth
         FROM push_subscriptions, generate_series(1, 250) AS n",
    )
    .execute(&pool)
    .await
    .unwrap();
    session_ends_in(&pool, b.user_id(), "10 hours").await;

    let asked = |hits: &mut mpsc::UnboundedReceiver<Hit>| {
        let mut asked = 0;
        while hits.try_recv().is_ok() {
            asked += 1;
        }
        asked
    };
    tokio::time::timeout(Duration::from_secs(30), round(&state))
        .await
        .expect("the round ends");
    assert_eq!(asked(&mut hits), 200);
    assert_eq!(warned(&pool).await, 0);
    assert_eq!(subscriptions(&pool).await, 251);
    tokio::time::timeout(Duration::from_secs(30), round(&state))
        .await
        .expect("the round ends");
    assert_eq!(asked(&mut hits), 200);
}

async fn voice(client: &mut Client, server: &str, name: &str) -> String {
    let r = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({"name": name, "kind": "voice"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["id"].as_str().unwrap().to_owned()
}

/// A voice channel's chat (GEL-211) pushes like a text channel: a message
/// that names nobody at "all", a mention unless the channel is muted, and a
/// tap leads to the voice channel's page with the chat open. Its title names
/// the chat as the pages and the desktop app do (GEL-511).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_chat_pushes_like_a_text_channel(pool: PgPool) {
    let db = pool.clone();
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let lounge = voice(&mut a, &server, "Lounge").await;

    let sent = post(&mut a, &lounge, "wer kommt dazu?").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "normal");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada · Chat in Lounge · Chat");
    assert_eq!(payload["body"], "wer kommt dazu?");
    assert_eq!(payload["path"], format!("/s/{server}/c/{lounge}#chat"));
    // A browser that shows the declared notification itself opens it too.
    assert_eq!(
        browser.message(&hit)["notification"]["navigate"],
        format!("/s/{server}/c/{lounge}#chat")
    );
    assert_eq!(payload["channel"], lounge);
    // What replaces it after a delete names the chat the same way.
    let id = sent["id"].as_str().unwrap();
    receipts_are(&db, id, 1).await;
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let recalled = browser.open(&next(&mut hits).await);
    assert_eq!(recalled["recall"], true);
    assert_eq!(recalled["title"], "Ada · Chat in Lounge · Chat");
    assert_eq!(recalled["path"], format!("/s/{server}/c/{lounge}#chat"));

    // The voice channel's own level: at "mentions" only who is named.
    let second = voice(&mut a, &server, "Zwei").await;
    level(&mut b, "channels", &second, json!("mentions")).await;
    post(&mut a, &second, "ohne Namen").await;
    settled(&state).await;
    post(&mut a, &second, &format!("<@{bob}> schau mal")).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(
        browser.open(&hit)["body"],
        "Chat in Zwei · Chat\n@Bob schau mal"
    );

    // Muted: not even a mention. The DM after it is the next to arrive.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{second}/notification-settings"),
            Some(json!({"muted": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    post(&mut a, &second, &format!("<@{bob}> stumm")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
}

/// Until a page of `user` in front claims `channel` (`shown`) or none does.
async fn shown_is(state: &AppState, user: &str, channel: &str, shown: bool) {
    let user = Uuid::parse_str(user).unwrap();
    let channel = Uuid::parse_str(channel).unwrap();
    for _ in 0..100 {
        let front = state.gateway.notifiers(user).await.unwrap().front;
        if front.contains(&channel) == shown {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{channel} shown in front never became {shown}");
}

/// A voice channel's page in front spares a mention in its chat only while
/// the chat is open, when the page claims the channel as the conversation
/// in front (GEL-510): with the chat closed it shows the stage, and the
/// mention goes to the phone. A text channel of the server in front is
/// followed as before, and a page in front showing no conversation or
/// another one spares no mention in the voice channel's chat.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_chat_spares_the_push_only_while_it_is_open(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let lounge = voice(&mut a, &server, "Lounge").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();

    // The page follows both channels of the server, as the clients do.
    let mut ws = ws::connect(addr, &b).await;
    for followed in [&channel, &lounge] {
        ws::send(&mut ws, json!({"op":"s","s":server,"c":followed})).await;
        ws::until(&mut ws, |f| f["op"] == "ok").await;
    }

    // The voice channel's page with the chat closed claims no conversation.
    ws::send(&mut ws, json!({"op":"f","on":true})).await;
    focus_is(&state, b.user_id(), true).await;
    post(&mut a, &lounge, &format!("<@{bob}> zu")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Chat in Lounge · Chat\n@Bob zu"
    );
    // A mention in a text channel it follows stays off the phone.
    post(&mut a, &channel, &format!("<@{bob}> nebenan")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    // The text channel in front: its mentions stay off the phone, the voice
    // channel's do not.
    ws::send(&mut ws, json!({"op":"f","on":true,"c":channel})).await;
    shown_is(&state, b.user_id(), &channel, true).await;
    post(&mut a, &channel, &format!("<@{bob}> hier")).await;
    settled(&state).await;
    post(&mut a, &lounge, &format!("<@{bob}> drüben")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Chat in Lounge · Chat\n@Bob drüben"
    );

    // The chat open: the page claims the voice channel.
    ws::send(&mut ws, json!({"op":"f","on":true,"c":lounge})).await;
    shown_is(&state, b.user_id(), &lounge, true).await;
    post(&mut a, &lounge, &format!("<@{bob}> offen")).await;
    settled(&state).await;
    post(&mut a, &dm, "danach").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "danach");

    // Not in front: the open chat spares nothing.
    ws::send(&mut ws, json!({"op":"f","on":false,"c":lounge})).await;
    shown_is(&state, b.user_id(), &lounge, false).await;
    post(&mut a, &lounge, &format!("<@{bob}> weg")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Chat in Lounge · Chat\n@Bob weg"
    );
    drop(ws);
}

/// Sends a voice frame and waits until the socket hears it back: the server
/// has handled it then.
async fn sig(ws: &mut Ws, server: &str, channel: &str, t: &str, k: Option<&str>) {
    let mut frame = json!({"op": "sig", "t": t, "s": server, "c": channel});
    if let Some(k) = k {
        frame["k"] = json!(k);
    }
    ws::send(ws, frame).await;
    ws::until(ws, |heard| {
        heard["op"] == "sig"
            && heard["t"] == t
            && heard["c"] == channel
            && k.is_none_or(|k| heard["k"] == k)
    })
    .await;
}

/// Joins the voice channel and goes live there.
async fn go_live(ws: &mut Ws, server: &str, channel: &str) {
    sig(ws, server, channel, "j", None).await;
    sig(ws, server, channel, "p", Some("s")).await;
}

/// As if the half hour between two Live pushes of `streamer` in `server`
/// had run out (GEL-235).
fn live_cooldown_over(state: &AppState, server: &str, streamer: &str) {
    state
        .limiter
        .refund("push-live", &format!("{server}:{streamer}"));
}

/// Serves the app on loopback for sockets, once the gateway is ready.
async fn serve(state: &AppState) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    addr
}

/// A Live reaches the closed apps as the pages announce it (#616): at the
/// server's level "all", once in a while, and not who is in voice there.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_live_pushes_at_the_level_all(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    subscribe(&mut a, &Browser::new(&service, "sub/ada")).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut ada = ws::connect(addr, &a).await;

    go_live(&mut ada, &server, &lounge).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(hit.headers["urgency"], "normal");
    // Not kept for long: a Live heard of late is over.
    assert_eq!(hit.headers["ttl"], "600");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada · Chat");
    assert_eq!(payload["body"], "Ada ist live in Lounge.");
    assert_eq!(payload["path"], format!("/s/{server}/c/{lounge}"));
    assert_eq!(payload["channel"], lounge);

    // Off and on again within the cooldown: not again.
    sig(&mut ada, &server, &lounge, "u", Some("s")).await;
    sig(&mut ada, &server, &lounge, "p", Some("s")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");

    // At "mentions" for the server a Live, which names nobody, stays quiet.
    level(&mut b, "servers", &server, json!("mentions")).await;
    let second = voice(&mut a, &server, "Zwei").await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &second).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");

    // With content hidden: who, not where.
    level(&mut b, "servers", &server, Value::Null).await;
    sqlx::query("UPDATE users SET notifications_hide_content=true")
        .execute(&pool)
        .await
        .unwrap();
    let third = voice(&mut a, &server, "Drei").await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &third).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada ist live");
    assert_eq!(payload["body"], "");

    // Bob sits in a voice channel of the server: his app shows it.
    let mut bob = ws::connect(addr, &b).await;
    sig(&mut bob, &server, &lounge, "j", None).await;
    let fourth = voice(&mut a, &server, "Vier").await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &fourth).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 3").await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["title"],
        "Neue Nachricht von Ada"
    );
    assert!(hits.try_recv().is_err());
}

/// In a server whose default is "mentions" (GEL-203) a Live reaches only
/// who chose "all" for the server.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_live_in_a_quiet_server_reaches_who_chose_all(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut ada = ws::connect(addr, &a).await;
    default_level(&mut a, &server, "mentions").await;

    let lounge = voice(&mut a, &server, "Lounge").await;
    go_live(&mut ada, &server, &lounge).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    level(&mut b, "servers", &server, json!("all")).await;
    let second = voice(&mut a, &server, "Zwei").await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &second).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Zwei."
    );
}

/// A Live follows its voice channel's level and mute, as the chat there
/// does (GEL-512): the channel's level wins over the server's, and a mute of
/// the channel keeps it quiet.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_live_follows_its_voice_channels_level_and_mute(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut ada = ws::connect(addr, &a).await;

    // "Nothing" on the voice channel: its Live stays quiet although the
    // server is at "all".
    let quiet = voice(&mut a, &server, "Leise").await;
    level(&mut b, "channels", &quiet, json!("none")).await;
    go_live(&mut ada, &server, &quiet).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");

    // "Mentions" on the voice channel, which a Live never is.
    let mentions = voice(&mut a, &server, "Nur Erwähnungen").await;
    level(&mut b, "channels", &mentions, json!("mentions")).await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &mentions).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");

    // A muted voice channel at "all".
    let muted = voice(&mut a, &server, "Stumm").await;
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{muted}/notification-settings"),
            Some(json!({"level": "all", "muted": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &muted).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 3").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 3");

    // "All" on the voice channel wins over the server's "mentions".
    level(&mut b, "servers", &server, json!("mentions")).await;
    let loud = voice(&mut a, &server, "Laut").await;
    level(&mut b, "channels", &loud, json!("all")).await;
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &loud).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Ada ist live in Laut.");
    assert_eq!(payload["channel"], loud);

    // A voice channel's mute that ran out holds no longer.
    let back = voice(&mut a, &server, "Wieder laut").await;
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{back}/notification-settings"),
            Some(json!({"level": "all", "muted": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    sqlx::query(
        "UPDATE notification_settings SET muted_until = now() - interval '1 minute' \
         WHERE scope_kind = 'channel' AND scope_id = $1::uuid",
    )
    .bind(back.as_str())
    .execute(&pool)
    .await
    .unwrap();
    live_cooldown_over(&state, &server, a.user_id());
    go_live(&mut ada, &server, &back).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Ada ist live in Wieder laut.");
    assert!(hits.try_recv().is_err());
}

/// GEL-171: a category's level and mute decide for a push about its
/// channels, of a message, a Live, a call that begins and a reaction, unless
/// the channel has a level of its own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_category_setting_decides_what_pushes_from_its_channels(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let created = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/categories"),
            Some(json!({"name": "Orga"})),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let category = created.body["id"].as_str().unwrap().to_owned();
    let mut inside = Vec::new();
    for (name, kind) in [
        ("eins", "text"),
        ("zwei", "text"),
        ("drei", "text"),
        ("Laut", "text"),
        ("Runde", "voice"),
        ("Zweite Runde", "voice"),
    ] {
        let r = a
            .send(
                Method::POST,
                &format!("/api/servers/{server}/channels"),
                Some(json!({"name": name, "kind": kind, "category_id": category})),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
        inside.push(r.body["id"].as_str().unwrap().to_owned());
    }
    let [first, second, third, loud, room, other_room] = &inside[..] else {
        unreachable!()
    };
    let quiet = |level: Value, muted: bool| json!({"level": level, "muted": muted});
    let category_path = format!("/api/categories/{category}/notification-settings");

    // "Nothing" goes before the server's "all", for a mention too.
    level(&mut b, "categories", &category, json!("none")).await;
    post(&mut a, first, &format!("<@{bob}> nichts")).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");

    // "All" goes before a server whose default is "mentions".
    let r = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"default_notify_level": "mentions"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    level(&mut b, "categories", &category, json!("all")).await;
    post(&mut a, second, "alles").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "alles");

    // Muted: no message, Live, call or reaction from it.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({"level": "all", "voice": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = b
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"reactions": "all"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let own = post(&mut b, third, "von mir").await;
    let r = b
        .send(Method::PUT, &category_path, Some(quiet(json!(null), true)))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    post(&mut a, third, &format!("<@{bob}> stumm")).await;
    let r = a
        .send(
            Method::PUT,
            &format!(
                "/api/messages/{}/reactions/%F0%9F%91%8D",
                own["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert!(r.status.is_success(), "{}", r.body);
    let mut ada = ws::connect(serve(&state).await, &a).await;
    go_live(&mut ada, &server, room).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");

    // A channel's own level goes before the category's mute.
    level(&mut b, "channels", loud, json!("all")).await;
    post(&mut a, loud, "hier schon").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "hier schon");

    // The mute over, a call pushes again.
    let r = b
        .send(Method::PUT, &category_path, Some(quiet(json!(null), false)))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    sig(&mut ada, &server, other_room, "j", None).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist im Sprachkanal Zweite Runde."
    );
}

/// Sets the member's own Live choice for the server (GEL-235).
async fn live_choice(client: &mut Client, server: &str, live: bool) {
    let r = client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({ "live": live })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

/// A member's Live choice for a server (GEL-235) decides whatever the
/// level: on, a Live reaches them in a server whose default is "mentions"
/// and at "nothing"; off, it stays quiet at "all". A mute still holds.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_live_choice_for_the_server_wins_over_the_level(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let ada_id = a.user_id().to_owned();
    let mut ada = ws::connect(serve(&state).await, &a).await;
    default_level(&mut a, &server, "mentions").await;

    live_choice(&mut b, &server, true).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    go_live(&mut ada, &server, &lounge).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Lounge."
    );

    level(&mut b, "servers", &server, json!("none")).await;
    let second = voice(&mut a, &server, "Zwei").await;
    live_cooldown_over(&state, &server, &ada_id);
    go_live(&mut ada, &server, &second).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Zwei."
    );

    // Off at "all", for the server and for the voice channel.
    live_choice(&mut b, &server, false).await;
    level(&mut b, "servers", &server, json!("all")).await;
    let third = voice(&mut a, &server, "Drei").await;
    level(&mut b, "channels", &third, json!("all")).await;
    live_cooldown_over(&state, &server, &ada_id);
    go_live(&mut ada, &server, &third).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");

    // On, but the server muted.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({"muted": true, "live": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let fourth = voice(&mut a, &server, "Vier").await;
    live_cooldown_over(&state, &server, &ada_id);
    go_live(&mut ada, &server, &fourth).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");
    assert!(hits.try_recv().is_err());
}

/// With the account's Live notices off (GEL-235) a Live reaches a member at
/// "all" only in a server where they turned Lives on.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_switch_silences_lives_where_the_server_has_no_choice(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let ada_id = a.user_id().to_owned();
    let mut ada = ws::connect(serve(&state).await, &a).await;
    let r = b
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"live_notices": false})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    let lounge = voice(&mut a, &server, "Lounge").await;
    go_live(&mut ada, &server, &lounge).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    live_choice(&mut b, &server, true).await;
    let second = voice(&mut a, &server, "Zwei").await;
    live_cooldown_over(&state, &server, &ada_id);
    go_live(&mut ada, &server, &second).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Zwei."
    );
    assert!(hits.try_recv().is_err());
}

/// A streamer's Live pushes once per server in half an hour (GEL-235): a
/// second Live there, in another voice channel too, pushes nothing, while
/// one in another server does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_streamer_pushes_one_live_per_server_in_half_an_hour(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let mut ada = ws::connect(serve(&state).await, &a).await;

    let lounge = voice(&mut a, &server, "Lounge").await;
    go_live(&mut ada, &server, &lounge).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Lounge."
    );
    let second = voice(&mut a, &server, "Zwei").await;
    go_live(&mut ada, &server, &second).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    let other = a
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({"name": "Andere"})),
        )
        .await;
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);
    let other = other.body["id"].as_str().unwrap().to_owned();
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{other}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = b
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let elsewhere = voice(&mut a, &other, "Dort").await;
    go_live(&mut ada, &other, &elsewhere).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Dort."
    );
    assert!(hits.try_recv().is_err());
}

/// Someone sits down in an empty voice channel (#616): a push for those who
/// asked for it on the server's setting, and it wakes the phone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_call_that_begins_pushes_who_asked(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    subscribe(&mut a, &Browser::new(&service, "sub/ada")).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut ada = ws::connect(addr, &a).await;
    let asks = |voice: bool, level: Value| json!({"level": level, "muted": false, "voice": voice});
    let server_path = format!("/api/servers/{server}/notification-settings");

    // Nobody asked: quiet, whatever the level.
    sig(&mut ada, &server, &lounge, "j", None).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 1").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 1");

    // Bob asks, and wants nothing else from this server.
    let r = b
        .send(Method::PUT, &server_path, Some(asks(true, json!("none"))))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let second = voice(&mut a, &server, "Zwei").await;
    sig(&mut ada, &server, &second, "j", None).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(hit.headers["ttl"], "600");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada · Chat");
    assert_eq!(payload["body"], "Ada ist im Sprachkanal Zwei.");
    assert_eq!(payload["path"], format!("/s/{server}/c/{second}"));
    assert_eq!(payload["channel"], second);

    // Out and back in within the cooldown: no second ring.
    // (Frames are handled in order: the join's echo says the leave is done.)
    ws::send(
        &mut ada,
        json!({"op": "sig", "t": "l", "s": server, "c": second}),
    )
    .await;
    sig(&mut ada, &server, &second, "j", None).await;
    // Someone who joins a call under way starts none: Cara sits down in a
    // channel of her own, which rings, and Ada joining her rings nobody.
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let third = voice(&mut a, &server, "Drei").await;
    let mut cara_ws = ws::connect(addr, &cara).await;
    sig(&mut cara_ws, &server, &third, "j", None).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Cara ist im Sprachkanal Drei.");
    sig(&mut ada, &server, &third, "j", None).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 2").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker 2");

    // With content hidden: who, not where.
    sqlx::query("UPDATE users SET notifications_hide_content=true")
        .execute(&pool)
        .await
        .unwrap();
    let fourth = voice(&mut a, &server, "Vier").await;
    sig(&mut ada, &server, &fourth, "j", None).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada ist in einem Sprachkanal");
    assert_eq!(payload["body"], "");

    // Bob no longer asks.
    let r = b
        .send(Method::PUT, &server_path, Some(asks(false, Value::Null)))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let fifth = voice(&mut a, &server, "Fuenf").await;
    sig(&mut ada, &server, &fifth, "j", None).await;
    settled(&state).await;
    post(&mut a, &dm, "marker 3").await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["title"],
        "Neue Nachricht von Ada"
    );
    assert!(hits.try_recv().is_err());
}

async fn ring(client: &mut Client, channel: &str, person: &str) {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/ring"),
            Some(json!({"user_id": person})),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
}

/// A ring into a voice channel (GEL-202) pushes to the one rung, whatever
/// they chose for the server, and wakes the phone while the notice lasts.
/// Answered on another device it goes from this one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ring_pushes_until_it_is_answered(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let phone = Browser::new(&service, "sub/phone");
    subscribe(&mut b, &phone).await;
    let mut laptop = second_device(&state, "b@test.example").await;
    level(&mut b, "servers", &server, json!("none")).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    let addr = serve(&state).await;
    let mut ada = ws::connect(addr, &a).await;
    sig(&mut ada, &server, &lounge, "j", None).await;

    ring(&mut a, &lounge, b.user_id()).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(hit.headers["ttl"], "120");
    let payload = phone.open(&hit);
    assert_eq!(payload["title"], "Ada · Chat");
    assert_eq!(payload["body"], "Ada holt dich in Lounge");
    assert_eq!(payload["path"], format!("/s/{server}/c/{lounge}#ring"));
    assert_eq!(payload["channel"], lounge);
    let ring_id = payload["message"].as_str().unwrap();
    receipts_are(&pool, ring_id, 1).await;

    let r = laptop
        .send(
            Method::DELETE,
            &format!("/api/channels/{lounge}/ring"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let withdrawn = phone.open(&next(&mut hits).await);
    assert_eq!(withdrawn["read"], true, "{withdrawn}");
    assert_eq!(withdrawn["message"], ring_id);
    assert_eq!(withdrawn["channel"], lounge);
    settled(&state).await;
    assert!(hits.try_recv().is_err());
}

/// A call in a DM (GEL-322) pushes as long as it rings, and the push goes
/// when it is answered elsewhere. None on Do not disturb or with the
/// conversation muted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_call_pushes_until_it_is_answered(pool: PgPool) {
    let World {
        state,
        a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let phone = Browser::new(&service, "sub/phone");
    subscribe(&mut b, &phone).await;
    let mut laptop = second_device(&state, "b@test.example").await;
    let addr = serve(&state).await;
    let mut ada = ws::connect(addr, &a).await;
    let call = json!({"op": "sig", "t": "j", "s": dm, "c": dm, "ring": true});

    ws::send(&mut ada, call).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(hit.headers["ttl"], "30");
    let payload = phone.open(&hit);
    assert_eq!(payload["title"], "Ada ruft an");
    assert_eq!(payload["path"], format!("/d/{dm}#ring"));
    let ring_id = payload["message"].as_str().unwrap();
    receipts_are(&pool, ring_id, 1).await;

    let r = laptop
        .send(
            Method::POST,
            &format!("/api/dms/{dm}/call/answer"),
            Some(json!({"accept": false})),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let withdrawn = phone.open(&next(&mut hits).await);
    assert_eq!(withdrawn["read"], true, "{withdrawn}");
    assert_eq!(withdrawn["message"], ring_id);
}

/// A call in a group names it, or with content hidden only who calls. Who
/// does not want to be disturbed or muted the group gets no push.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_group_call_pushes_only_where_it_may_disturb(pool: PgPool) {
    let World {
        state,
        mut a,
        b,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let quiet = user(&state, "c@test.example", "Cara").await;
    let muted = user(&state, "d@test.example", "Dan").await;
    let hidden = user(&state, "e@test.example", "Eve").await;
    let mut people = [b, quiet, muted, hidden];
    for person in &people[1..] {
        a.befriend(person.user_id()).await;
    }
    let ids: Vec<String> = people.iter().map(|p| p.user_id().to_owned()).collect();
    let group = a
        .send(
            Method::POST,
            "/api/dms/groups",
            Some(json!({"user_ids": ids, "name": "Wandern"})),
        )
        .await;
    let group = group.body["id"].as_str().unwrap().to_owned();
    let browsers: Vec<Browser> = ["bob", "quiet", "muted", "hidden"]
        .map(|name| Browser::new(&service, &format!("sub/{name}")))
        .into();
    for (person, browser) in people.iter_mut().zip(&browsers) {
        subscribe(person, browser).await;
    }
    for (sql, who) in [
        (
            "UPDATE users SET presence_mode = 'dnd' WHERE id = $1::uuid",
            &ids[1],
        ),
        (
            "UPDATE users SET notifications_hide_content = true WHERE id = $1::uuid",
            &ids[3],
        ),
    ] {
        sqlx::query(sql).bind(who).execute(&pool).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO notification_settings (user_id, scope_kind, scope_id, muted) \
         VALUES ($1::uuid, 'channel', $2::uuid, true)",
    )
    .bind(&ids[2])
    .bind(&group)
    .execute(&pool)
    .await
    .unwrap();
    let addr = serve(&state).await;
    let mut ada = ws::connect(addr, &a).await;
    let mut dan = ws::connect(addr, &people[2]).await;

    let call = json!({"op": "sig", "t": "j", "s": group, "c": group, "ring": true});
    ws::send(&mut ada, call).await;
    let mut texts = HashSet::new();
    for _ in 0..2 {
        let hit = next(&mut hits).await;
        let browser = browsers
            .iter()
            .find(|browser| browser.endpoint.ends_with(&hit.path))
            .unwrap();
        let payload = browser.open(&hit);
        texts.insert((
            hit.path.clone(),
            payload["title"].clone(),
            payload["body"].clone(),
        ));
    }
    let title = json!("Ada ruft an");
    let shown: HashSet<(Value, Value)> = texts.into_iter().map(|(_, t, b)| (t, b)).collect();
    let expected = [json!("Wandern"), json!("")].map(|body| (title.clone(), body));
    assert_eq!(shown, HashSet::from(expected));
    // Open pages of who muted it get a quiet notice.
    let notice = ws::until(&mut dan, |f| f["op"] == "cr").await;
    assert_eq!(notice["n"]["q"], true, "{notice}");
    ws::until(&mut ada, |f| f["op"] == "cs").await;
    settled(&state).await;
    assert!(hits.try_recv().is_err());
}

/// No push of a ring on Do not disturb, with the server muted, on a device
/// that takes no voice pushes, or with the app in front. With content
/// hidden it says who, not where.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ring_pushes_only_where_it_may_disturb(pool: PgPool) {
    let World {
        state,
        mut a,
        b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    let addr = serve(&state).await;
    let mut ada = ws::connect(addr, &a).await;
    sig(&mut ada, &server, &lounge, "j", None).await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap().to_owned();
    drop(b);
    let mut people = Vec::new();
    for name in ["Dnd", "Mute", "Kinds", "Front", "Hidden"] {
        let mut client = user(&state, &format!("{name}@test.example"), name).await;
        let joined = client
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await;
        assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
        let browser = Browser::new(&service, &format!("sub/{name}"));
        subscribe(&mut client, &browser).await;
        people.push((client, browser));
    }
    let [dnd, mute, kinds, front, hidden] = &mut people[..] else {
        unreachable!()
    };
    let r = dnd
        .0
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({"mode": "dnd", "duration": "1h"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let r = mute
        .0
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({"level": null, "muted": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    subscribe_with(&mut kinds.0, &kinds.1, json!({"kinds": ["dm", "server"]})).await;
    let mut page = ws::connect(addr, &front.0).await;
    ws::send(&mut page, json!({"op": "f", "on": true})).await;
    focus_is(&state, front.0.user_id(), true).await;
    sqlx::query("UPDATE users SET notifications_hide_content=true WHERE name='Hidden'")
        .execute(&pool)
        .await
        .unwrap();

    // Each hears the notice; by then its push is under way or will not be.
    for (client, _) in [&*dnd, &*mute, &*kinds, &*front] {
        let mut open = ws::connect(addr, client).await;
        ring(&mut a, &lounge, client.user_id()).await;
        ws::until(&mut open, |f| f["op"] == "rg").await;
    }
    ring(&mut a, &lounge, hidden.0.user_id()).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/Hidden");
    let payload = hidden.1.open(&hit);
    assert_eq!(payload["title"], "Ada holt dich in einen Sprachkanal");
    assert_eq!(payload["body"], "");
    settled(&state).await;
    assert!(hits.try_recv().is_err());
}

/// A second seat of someone already in the call (another device, or a
/// rejoin after a reconnect while the old seat lasts) begins no call: the
/// channel was not empty.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_second_seat_in_the_call_rings_nobody(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let r = b
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({"level": null, "muted": false, "voice": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let lounge = voice(&mut a, &server, "Lounge").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();

    let mut phone = ws::connect(addr, &a).await;
    sig(&mut phone, &server, &lounge, "j", None).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Ada ist im Sprachkanal Lounge.");

    // As if the cooldown had run out: Ada's second device sits down beside
    // the first, and nobody hears of a call beginning.
    state.limiter.refund("push-call", &lounge);
    let mut laptop = ws::connect(addr, &a).await;
    sig(&mut laptop, &server, &lounge, "j", None).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
    assert!(hits.try_recv().is_err());
}

/// Gives every member of the server but its owner a setting of `level` and
/// `voice` for it.
async fn crowd_settings(pool: &PgPool, server: &str, level: &str, voice: bool) {
    sqlx::query(
        "INSERT INTO notification_settings (user_id, scope_kind, scope_id, level, voice)
         SELECT m.user_id, 'server', m.server_id, $2, $3 FROM server_members m
         JOIN servers s ON s.id=m.server_id AND s.owner_id<>m.user_id
         WHERE m.server_id=$1::uuid
         ON CONFLICT (user_id, scope_kind, scope_id)
         DO UPDATE SET level=EXCLUDED.level, voice=EXCLUDED.voice",
    )
    .bind(server)
    .bind(level)
    .bind(voice)
    .execute(pool)
    .await
    .unwrap();
}

/// Takes the settings of crowd members for the server away until `left`
/// members have one.
async fn crowd_settings_left(pool: &PgPool, server: &str, left: i64) {
    sqlx::query(
        "DELETE FROM notification_settings WHERE scope_id=$1::uuid AND user_id IN (
           SELECT n.user_id FROM notification_settings n JOIN users u ON u.id=n.user_id
           WHERE n.scope_id=$1::uuid AND u.email LIKE 'crowd-%'
           ORDER BY n.user_id
           LIMIT GREATEST((SELECT count(*) FROM notification_settings
                           WHERE scope_id=$1::uuid) - $2, 0))",
    )
    .bind(server)
    .bind(left)
    .execute(pool)
    .await
    .unwrap();
    let have: i64 =
        sqlx::query_scalar("SELECT count(*) FROM notification_settings WHERE scope_id=$1::uuid")
            .bind(server)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(have, left);
}

/// More than 500 members who chose "all" are a crowd, as for `@everyone`: an
/// ordinary message pages none of them; a mention still reaches whom it
/// names. 500 who chose are paged even where the server's default "all"
/// makes all 600 a crowd (GEL-203).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_ordinary_message_pages_no_crowd(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    crowd(&pool, &server, 600).await;
    crowd_settings(&pool, &server, "all", false).await;
    let first = self::channel(&mut a, &server, "eins").await;
    post(&mut a, &first, "an alle").await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
    post(&mut a, &first, &format!("<@{bob}> du")).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "#eins · Chat\n@Bob du"
    );

    // 500 are still pushed to.
    crowd_settings_left(&pool, &server, 500).await;
    let second = self::channel(&mut a, &server, "zwei").await;
    post(&mut a, &second, "an fast alle").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "an fast alle");
    assert!(hits.try_recv().is_err());
}

/// The same for a voice push: more than 500 who asked to hear of a call
/// beginning are a crowd, and nobody is rung.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_call_rings_no_crowd(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    crowd(&pool, &server, 600).await;
    crowd_settings(&pool, &server, "mentions", true).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut ada = ws::connect(addr, &a).await;

    let lounge = voice(&mut a, &server, "Lounge").await;
    sig(&mut ada, &server, &lounge, "j", None).await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    // 500 are still rung.
    crowd_settings_left(&pool, &server, 500).await;
    let second = voice(&mut a, &server, "Zwei").await;
    sig(&mut ada, &server, &second, "j", None).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "Ada ist im Sprachkanal Zwei.");
    assert!(hits.try_recv().is_err());
}

/// A Live choice for the server (GEL-235) is a choice of one's own: in a
/// crowd at the default "all" the 500 who turned Lives on are paged.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_live_choice_counts_as_chosen_in_a_crowd(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    crowd(&pool, &server, 600).await;
    sqlx::query(
        "INSERT INTO notification_settings (user_id, scope_kind, scope_id, live)
         SELECT m.user_id, 'server', m.server_id, true FROM server_members m
         JOIN servers s ON s.id=m.server_id AND s.owner_id<>m.user_id
         WHERE m.server_id=$1::uuid",
    )
    .bind(&server)
    .execute(&pool)
    .await
    .unwrap();
    crowd_settings_left(&pool, &server, 500).await;
    let mut ada = ws::connect(serve(&state).await, &a).await;
    let lounge = voice(&mut a, &server, "Lounge").await;
    go_live(&mut ada, &server, &lounge).await;
    assert_eq!(
        browser.open(&next(&mut hits).await)["body"],
        "Ada ist live in Lounge."
    );
}

/// GEL-107: a role mention pushes to its holders as a mention, the role
/// read by its name and one not of the server as "unbekannte Rolle".
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_mention_pushes_to_its_holders_by_name(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let role = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/roles"),
            Some(json!({"name": "Moderation", "color": "green"})),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let role = role.body["id"].as_str().unwrap().to_owned();
    let res = a
        .send(
            Method::POST,
            &format!("/api/roles/{role}/members"),
            Some(json!({"add": [b.user_id()]})),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);

    let gone = Uuid::new_v4();
    post(&mut a, &channel, &format!("<@&{role}> schau <@&{gone}>")).await;
    let declared = browser.message(&next(&mut hits).await)["notification"].clone();
    assert_eq!(declared["title"], "Ada hat dich erwähnt");
    assert_eq!(
        declared["body"],
        "#allgemein · Chat\n@Moderation schau @unbekannte Rolle"
    );
}

async fn edit(client: &mut Client, message: &Value, text: &str) -> Value {
    let id = message["id"].as_str().unwrap();
    let r = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({"content": text})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

/// GEL-217: an edit that mentions someone for the first time pushes to
/// them as a new mention does, and as new as the edit; taking the mention
/// out and putting it back pushes nothing more.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_that_adds_a_mention_pushes_it_once(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    // Only what names Bob pushes.
    level(&mut b, "servers", &server, json!("mentions")).await;
    let message = post(&mut a, &channel, "Essen ist fertig").await;
    settled(&state).await;

    let edited = edit(&mut a, &message, &format!("<@{bob}> Essen ist fertig")).await;
    assert_eq!(edited["mentioned_now"], json!([bob]), "{edited}");
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada hat dich erwähnt");
    assert_eq!(payload["body"], "#allgemein · Chat\n@Bob Essen ist fertig");
    assert_eq!(payload["message"], message["id"]);
    assert_eq!(payload["at"], edited["edited_at"]);

    let removed = edit(&mut a, &message, "Essen ist fertig!").await;
    assert_eq!(removed.get("mentioned_now"), None, "{removed}");
    let again = edit(&mut a, &message, &format!("<@{bob}> Essen!")).await;
    assert_eq!(again.get("mentioned_now"), None, "{again}");
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");
}

/// The sender hears when a request is accepted (GEL-242): a message
/// request opens its DM, a friend request the friend list.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_accepted_request_pushes_its_sender(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let mut cara = user(&state, "c@test.example", "Cara").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let browser = Browser::new(&service, "sub/cara");
    subscribe(&mut cara, &browser).await;
    let bob = b.user_id().to_owned();
    let cara_id = cara.user_id().to_owned();

    let request = cara
        .send(Method::POST, "/api/dms", Some(json!({"user_id": bob})))
        .await;
    let request = request.body["id"].as_str().unwrap().to_owned();
    post(&mut cara, &request, "hallo").await;
    let r = b
        .send(Method::POST, &format!("/api/dms/{request}/accept"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(
        payload["title"],
        "Bob hat deine Nachrichtenanfrage angenommen"
    );
    assert_eq!(payload["path"], format!("/d/{request}"));

    let r = cara
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({"user_id": bob})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let r = b
        .send(
            Method::POST,
            &format!("/api/friends/requests/{cara_id}/accept"),
            None,
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(
        payload["title"],
        "Bob hat deine Freundschaftsanfrage angenommen"
    );
    assert_eq!(payload["path"], "/d/friends");
}

/// GEL-231: a reaction to Ada's message in a DM pushes to her, under a tag
/// of that message's own, and without the text where she hides it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reaction_pushes_to_the_author(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        dm,
        mut hits,
        service,
        ..
    } = setup_at(pool, Some("https://chat.example.org")).await;
    let browser = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &browser).await;
    let ada = a.user_id().to_owned();
    let react = |m: &Value| {
        format!(
            "/api/messages/{}/reactions/%F0%9F%91%8D",
            m["id"].as_str().unwrap()
        )
    };

    let message = post(&mut a, &dm, "hallo  zusammen").await;
    let r = b.send(Method::PUT, &react(&message), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/ada");
    let id = Uuid::parse_str(message["id"].as_str().unwrap()).unwrap();
    assert_eq!(hit.headers["topic"], id.simple().to_string().as_str());
    let declared = browser.message(&hit);
    assert_eq!(
        declared["notification"]["tag"],
        format!("gelabber:{ada}:{id}")
    );
    assert_eq!(
        declared["notification"]["navigate"],
        format!("https://chat.example.org/d/{dm}")
    );
    let payload = browser.open(&hit);
    assert_eq!(
        payload["title"],
        "Bob hat mit 👍 auf deine Nachricht reagiert"
    );
    assert_eq!(payload["body"], "hallo zusammen");
    assert_eq!(payload["path"], format!("/d/{dm}"));
    assert_eq!(payload["user"], ada.as_str());
    assert_eq!(payload["channel"], message["id"]);
    assert_ne!(payload["message"], message["id"]);
    // A notice counts no messages (`more`), and Bob has no picture.
    assert!(payload.get("more").is_none(), "{payload}");

    let r = a
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let message = post(&mut a, &dm, "geheim").await;
    let r = b.send(Method::PUT, &react(&message), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(
        payload["title"],
        "Bob hat mit 👍 auf deine Nachricht reagiert"
    );
    assert_eq!(payload["body"], "");
    assert_eq!(payload["user"], ada.as_str());

    // A device that takes no direct messages takes no reaction in one
    // (GEL-235).
    let (status, body) = subscribe_with(&mut a, &browser, json!({"kinds": ["server"]})).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let message = post(&mut a, &dm, "leise").await;
    let r = b.send(Method::PUT, &react(&message), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert!(pushed_to(&state, &mut hits).await.is_empty());
}

/// GEL-120: a due reminder pushes to whoever set it, opens at the message,
/// and says only that it is due where the account hides the content.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_due_reminder_pushes_to_its_owner(pool: PgPool) {
    let World {
        mut state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup_at(pool.clone(), Some("https://chat.example.org")).await;
    state.workers.reminders = None;
    let browser = Browser::new(&service, "sub/ada");
    // It takes no server messages: the reminder is Ada's own, and comes.
    let (status, body) = subscribe_with(&mut a, &browser, json!({"kinds": ["dm"]})).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let ada = a.user_id().to_owned();
    let message = post(&mut b, &channel, "der  Plan").await;
    let id = message["id"].as_str().unwrap().to_owned();
    let remind = async |a: &mut Client| {
        let r = a
            .send(
                Method::PUT,
                &format!("/api/me/bookmarks/{id}"),
                Some(json!({"remind_at": chrono::Utc::now() + chrono::TimeDelta::hours(1)})),
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        sqlx::query("UPDATE bookmarks SET remind_at = now() - interval '1 second'")
            .execute(&pool)
            .await
            .unwrap();
        gelabber_api::messages::bookmarks::remind_due(&state)
            .await
            .unwrap();
    };

    remind(&mut a).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/ada");
    let path = format!("/s/{server}/c/{channel}?m={id}");
    assert_eq!(
        browser.message(&hit)["notification"]["navigate"],
        format!("https://chat.example.org{path}")
    );
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Erinnerung: Nachricht von Bob");
    assert_eq!(payload["body"], "der Plan");
    assert_eq!(payload["path"], path);
    assert_eq!(payload["user"], ada.as_str());
    assert_eq!(payload["message"], id);
    // Apart from the notifications of the channel.
    assert_ne!(payload["channel"], channel);

    let r = a
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    remind(&mut a).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(
        payload["title"],
        "Erinnerung an eine gespeicherte Nachricht"
    );
    assert_eq!(payload["body"], "");
}

/// GEL-207: who ignores `@everyone` and `@here` in a server gets no
/// mention push for them; `<@id>` still pushes as a mention. At "all" the
/// crowd's message pushes as any message there does, titled as one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ignoring_crowds_pushes_only_personal_mentions(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        dm,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let r = b
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/notification-settings"),
            Some(json!({"level": "mentions", "suppress_everyone": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);

    post(&mut a, &channel, "@everyone Essen").await;
    settled(&state).await;
    post(&mut a, &dm, "marker").await;
    assert_eq!(browser.open(&next(&mut hits).await)["body"], "marker");

    post(&mut a, &channel, &format!("<@{bob}> schau")).await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "high");
    assert_eq!(browser.open(&hit)["title"], "Ada hat dich erwähnt");

    // At "all" (the default, the switch kept) as an ordinary message.
    level(&mut b, "servers", &server, Value::Null).await;
    let quiet = self::channel(&mut a, &server, "zwei").await;
    post(&mut a, &quiet, "@everyone Kuchen").await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.headers["urgency"], "normal");
    let payload = browser.open(&hit);
    assert_eq!(payload["title"], "Ada · #zwei · Chat");
    assert_eq!(payload["body"], "@everyone Kuchen");
}

/// GEL-311: a message in a group pushes every other member who has not
/// muted it; the group's own lines (renamed, added) push nobody.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_group_message_pushes_every_other_member_but_one_who_muted_it(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let mut c = user(&state, "c@test.example", "Cara").await;
    let mut d = user(&state, "d@test.example", "Dan").await;
    a.befriend(c.user_id()).await;
    a.befriend(d.user_id()).await;
    for (client, path) in [
        (&mut a, "sub/ada"),
        (&mut b, "sub/bob"),
        (&mut c, "sub/cara"),
        (&mut d, "sub/dan"),
    ] {
        subscribe(client, &Browser::new(&service, path)).await;
    }
    let users = json!({ "user_ids": [b.user_id(), c.user_id()] });
    let created = a.send(Method::POST, "/api/dms/groups", Some(users)).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let group = created.body["id"].as_str().unwrap().to_owned();
    let renamed = a
        .send(
            Method::PATCH,
            &format!("/api/dms/{group}"),
            Some(json!({ "name": "Kino" })),
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.body);
    let added = a
        .send(
            Method::POST,
            &format!("/api/dms/{group}/members"),
            Some(json!({ "user_ids": [d.user_id()] })),
        )
        .await;
    assert_eq!(added.status, StatusCode::OK, "{}", added.body);
    assert!(pushed_to(&state, &mut hits).await.is_empty());

    let muted = c
        .send(
            Method::PUT,
            &format!("/api/channels/{group}/notification-settings"),
            Some(json!({ "muted": true })),
        )
        .await;
    assert_eq!(muted.status, StatusCode::OK, "{}", muted.body);
    post(&mut b, &group, "Heute um acht?").await;
    assert_eq!(pushed_to(&state, &mut hits).await, ["sub/ada", "sub/dan"]);
}

/// GEL-280: an event's start pushes to those going, opens the voice channel
/// and says only that an event starts where the account hides the content.
/// A muted server, Do not disturb, a device without server pushes and a page
/// in front hold it back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_start_of_an_event_pushes_to_those_going(pool: PgPool) {
    let World {
        mut state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    state.workers.events = None;
    let lounge = voice(&mut a, &server, "Lounge").await;
    let phone = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &phone).await;
    subscribe(&mut a, &Browser::new(&service, "sub/ada")).await;
    let r = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/events"),
            Some(json!({
                "title": "Spieleabend",
                "channel_id": lounge,
                "starts_at": chrono::Utc::now() + chrono::TimeDelta::hours(1),
            })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let event = format!("/api/events/{}", r.body["id"].as_str().unwrap());
    let r = b.send(Method::PUT, &format!("{event}/going"), None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let begin = async || {
        sqlx::query("UPDATE server_events SET starts_at = now(), notified_at = NULL")
            .execute(&pool)
            .await
            .unwrap();
        gelabber_api::servers::events::start_due(&state)
            .await
            .unwrap();
        settled(&state).await;
    };

    begin().await;
    let hit = next(&mut hits).await;
    assert_eq!(hit.path, "sub/bob");
    assert_eq!(hit.headers["urgency"], "high");
    let payload = phone.open(&hit);
    assert_eq!(payload["title"], "Spieleabend beginnt");
    assert_eq!(payload["body"], "Lounge · Chat");
    assert_eq!(payload["path"], format!("/s/{server}/c/{lounge}"));

    sqlx::query("UPDATE users SET notifications_hide_content=true WHERE name='Bob'")
        .execute(&pool)
        .await
        .unwrap();
    begin().await;
    let payload = phone.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ein Event beginnt");
    assert_eq!(payload["body"], "");

    let settings = format!("/api/servers/{server}/notification-settings");
    for (muted, dnd) in [(true, "auto"), (false, "dnd")] {
        let body = json!({ "level": null, "muted": muted });
        let r = b.send(Method::PUT, &settings, Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        let body = json!({ "mode": dnd });
        let r = b.send(Method::PUT, "/api/me/presence", Some(body)).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        begin().await;
        assert!(hits.try_recv().is_err(), "muted {muted}, {dnd}");
    }
    let r = b
        .send(
            Method::PUT,
            "/api/me/presence",
            Some(json!({ "mode": "auto" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    subscribe_with(&mut b, &phone, json!({ "kinds": ["dm", "voice"] })).await;
    begin().await;
    assert!(hits.try_recv().is_err(), "a device without server pushes");
    subscribe(&mut b, &phone).await;
    let addr = serve(&state).await;
    let mut page = ws::connect(addr, &b).await;
    ws::send(&mut page, json!({"op": "f", "on": true})).await;
    focus_is(&state, b.user_id(), true).await;
    begin().await;
    assert!(hits.try_recv().is_err(), "a page in front");
}

/// GEL-264: until a person confirms the notice of a marked channel, or of a
/// server marked "18+", its pushes say only where something was written.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_marked_channel_pushes_no_text_until_confirmed(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let bob = b.user_id().to_owned();
    let write = async |client: &mut Client, method: Method, path: String, body: Value| {
        let r = client.send(method, &path, Some(body)).await;
        assert!(r.status.is_success(), "{path}: {}", r.body);
    };
    let channel_path = format!("/api/channels/{channel}");
    let server_path = format!("/api/servers/{server}");
    let secret = format!("<@{bob}> geheim");

    let spoiler = json!({ "content_warning": "spoiler" });
    write(&mut a, Method::PATCH, channel_path.clone(), spoiler.clone()).await;
    post(&mut a, &channel, &secret).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht in #allgemein · Chat");
    assert_eq!(payload["body"], "");
    assert_eq!(payload["many"], "Neue Nachrichten in #allgemein · Chat");
    assert_eq!(payload["path"], format!("/s/{server}/c/{channel}"));
    let whole = payload.to_string();
    assert!(
        !whole.contains("geheim") && !whole.contains("Ada"),
        "{whole}"
    );

    // Reactions to Bob's own message there quote nothing of it either.
    let own = post(&mut b, &channel, "mein Geheimnis").await;
    let all = json!({ "reactions": "all" });
    write(&mut b, Method::PUT, "/api/notification-privacy".into(), all).await;
    let react = format!(
        "/api/messages/{}/reactions/%F0%9F%91%8D",
        own["id"].as_str().unwrap()
    );
    let r = a.send(Method::PUT, &react, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["body"], "", "{payload}");

    write(
        &mut b,
        Method::POST,
        format!("{channel_path}/acknowledge"),
        spoiler,
    )
    .await;
    post(&mut a, &channel, &secret).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Ada hat dich erwähnt");
    assert_eq!(payload["body"], "#allgemein · Chat\n@Bob geheim");

    let adult = json!({ "adult": true });
    write(&mut a, Method::PATCH, server_path.clone(), adult).await;
    post(&mut a, &channel, &secret).await;
    let payload = browser.open(&next(&mut hits).await);
    assert_eq!(payload["title"], "Neue Nachricht in #allgemein · Chat");
    assert_eq!(payload["body"], "");
}

/// GEL-264, GEL-272: a post's title is behind the notice of its forum. Until
/// the person confirms it, a push and its recall name the forum alone, and a
/// link to the post elsewhere does for everyone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_hides_a_posts_title_behind_its_forums_notice(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let bob = b.user_id().to_owned();
    let mut create = async |path: String, body: Value| {
        let made = a.send(Method::POST, &path, Some(body)).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        made.body["id"].as_str().expect("an id").to_owned()
    };
    let forum = json!({"name": "serien", "kind": "forum", "content_warning": "spoiler"});
    let forum = create(format!("/api/servers/{server}/channels"), forum).await;
    let opened = json!({"title": "Wer stirbt am Ende", "content": "Alle"});
    let opened = create(format!("/api/channels/{forum}/posts"), opened).await;
    settled(&state).await;
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;

    let replies = format!("/api/channels/{opened}/messages");
    let mention = json!({"content": format!("<@{bob}> geheim")});
    let reply = create(replies.clone(), mention.clone()).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(push["title"], "Neue Nachricht in serien · Chat");
    assert!(!push.to_string().contains("stirbt"), "{push}");
    let link = json!({"content": format!("<@{bob}> siehe <#{opened}>")});
    create(format!("/api/channels/{channel}/messages"), link).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(push["body"], "#allgemein · Chat\n@Bob siehe #serien");

    receipts_are(&pool, &reply, 1).await;
    let gone = a
        .send(Method::DELETE, &format!("/api/messages/{reply}"), None)
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    let recalled = browser.open(&next(&mut hits).await);
    assert_eq!(recalled["recall"], true);
    assert_eq!(recalled["title"], "Neue Nachricht in serien · Chat");

    let warning = json!({"content_warning": "spoiler"});
    let path = format!("/api/channels/{forum}/acknowledge");
    let confirmed = b.send(Method::POST, &path, Some(warning)).await;
    assert!(confirmed.status.is_success(), "{}", confirmed.body);
    let sent = a.send(Method::POST, &replies, Some(mention)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(
        push["body"],
        "serien › Wer stirbt am Ende · Chat\n@Bob geheim"
    );
}

/// GEL-292: a push has no room for the label of a bot, so its name says that
/// a programme wrote or reacted, also under a nickname and in the recall.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_push_says_that_a_bot_did_it(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        channel,
        mut hits,
        service,
        ..
    } = setup(pool.clone()).await;
    let bots = format!("/api/servers/{server}/bots");
    let bot = a
        .send(Method::POST, &bots, Some(json!({"name": "Ada"})))
        .await;
    assert_eq!(bot.status, StatusCode::CREATED, "{}", bot.body);
    let id = bot.body["user_id"].as_str().unwrap().to_owned();
    let token = format!("Bot {}", bot.body["token"].as_str().unwrap());
    sqlx::query("UPDATE server_members SET nickname='Wetter' WHERE user_id=$1::uuid")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();
    let browser = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &browser).await;
    let all = json!({"reactions": "all"});
    let r = b
        .send(Method::PUT, "/api/notification-privacy", Some(all))
        .await;
    assert!(r.status.is_success(), "{}", r.body);
    let own = post(&mut b, &channel, "Regnet es?").await;

    let mut programme = Client::from_state(state.clone());
    let mut act = async |method: Method, path: String, body: Option<Value>| {
        let res = programme
            .send_with(method, &path, body, |request| {
                let headers = request.headers_mut().unwrap();
                headers.insert("authorization", token.parse().unwrap());
            })
            .await;
        assert!(res.status.is_success(), "{path}: {}", res.body);
        res.body
    };
    let react = format!(
        "/api/messages/{}/reactions/%F0%9F%91%8D",
        own["id"].as_str().unwrap()
    );
    act(Method::PUT, react, None).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(
        push["title"],
        "Bot Wetter hat mit 👍 auf deine Nachricht reagiert"
    );

    let messages = format!("/api/channels/{channel}/messages");
    let mention = json!({"content": format!("<@{}> Regen", b.user_id())});
    let sent = act(Method::POST, messages, Some(mention)).await;
    let push = browser.open(&next(&mut hits).await);
    assert_eq!(push["title"], "Bot Wetter hat dich erwähnt");
    let sent = sent["id"].as_str().unwrap();
    receipts_are(&pool, sent, 1).await;
    act(Method::DELETE, format!("/api/messages/{sent}"), None).await;
    let recalled = browser.open(&next(&mut hits).await);
    assert_eq!(recalled["recall"], true);
    assert_eq!(recalled["title"], "Bot Wetter hat dich erwähnt");
}

/// GEL-272: a reply in a forum post reaches those who follow the post, as an
/// answer to their own message does, and nobody else.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reply_in_a_post_pushes_to_its_followers(pool: PgPool) {
    let World {
        state,
        mut a,
        mut b,
        server,
        mut hits,
        service,
        ..
    } = setup(pool).await;
    let forum = json!({"name": "hilfe", "kind": "forum"});
    let path = format!("/api/servers/{server}/channels");
    let forum = a.send(Method::POST, &path, Some(forum)).await;
    let forum = forum.body["id"].as_str().expect("a forum").to_owned();
    // Only what names Ada or Bob pushes.
    level(&mut a, "servers", &server, json!("mentions")).await;
    level(&mut b, "servers", &server, json!("mentions")).await;
    let ada = Browser::new(&service, "sub/ada");
    subscribe(&mut a, &ada).await;
    let bob = Browser::new(&service, "sub/bob");
    subscribe(&mut b, &bob).await;

    let body = json!({"title": "Drucker klemmt", "content": "Papierstau"});
    let path = format!("/api/channels/{forum}/posts");
    let opened = a.send(Method::POST, &path, Some(body)).await;
    let opened = opened.body["id"].as_str().expect("a post").to_owned();
    let replies = format!("/api/channels/{opened}/messages");
    settled(&state).await;
    assert!(hits.try_recv().is_err(), "Bob does not follow it");

    let body = json!({"content": "Klappe auf"});
    let sent = b.send(Method::POST, &replies, Some(body)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let push = ada.open(&next(&mut hits).await);
    assert_eq!(push["title"], "Bob · hilfe › Drucker klemmt · Chat");
    assert_eq!(push["body"], "Klappe auf");

    // Bob follows it by replying.
    let body = json!({"content": "Danke"});
    let sent = a.send(Method::POST, &replies, Some(body)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let push = bob.open(&next(&mut hits).await);
    assert_eq!(push["title"], "Ada · hilfe › Drucker klemmt · Chat");
}
