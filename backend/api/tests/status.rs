//! The status text with its emoji and its end (GEL-111): one unit on
//! `PATCH /api/me`, unset for every reader once it ended, and cleared and
//! announced by the presence worker.

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use gelabber_api::{AppState, Worker};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, Ws};

/// The presence worker is off: a test that needs its pass starts it.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.workers.presence_modes = None;
    state
}

async fn signed_in(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn patch_me(client: &mut Client, body: Value) -> common::Response {
    client.send(Method::PATCH, "/api/me", Some(body)).await
}

async fn get(client: &mut Client, path: &str) -> Value {
    let res = client.send(Method::GET, path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
    res.body
}

fn in_an_hour() -> DateTime<Utc> {
    // Whole seconds, as a client sends them.
    let now = Utc::now().timestamp();
    DateTime::from_timestamp(now + 3600, 0).unwrap()
}

/// Ada's server with `member` in it.
async fn server_with(owner: &mut Client, member: &mut Client) -> String {
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    server
}

/// Ada's status as `viewer` reads it in every place that shows it: her
/// card, the member list of `server`, the friend list and the DM list,
/// each as `(text, emoji)`.
async fn seen_by(viewer: &mut Client, ada: &str, server: &str) -> Vec<(&'static str, Value)> {
    let card = get(viewer, &format!("/api/users/{ada}")).await;
    let detail = get(viewer, &format!("/api/servers/{server}")).await;
    let member = detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user_id"] == ada)
        .unwrap()
        .clone();
    let friends = get(viewer, "/api/friends").await;
    let friend = friends["friends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["user"]["id"] == ada)
        .cloned()
        .unwrap_or(Value::Null);
    let dms = get(viewer, "/api/dms").await;
    let peer = dms
        .as_array()
        .unwrap()
        .iter()
        .map(|dm| &dm["peer"])
        .find(|peer| peer["id"] == ada)
        .unwrap()
        .clone();
    let status = |row: &Value| json!([row["status_text"], row["status_emoji"]]);
    vec![
        ("card", status(&card)),
        ("member list", status(&member)),
        ("friend list", status(&friend)),
        ("DM list", status(&peer)),
    ]
}

async fn end_now(pool: &PgPool, user: &str) {
    sqlx::query("UPDATE users SET status_until = now() - interval '1 second' WHERE id = $1")
        .bind(user.parse::<Uuid>().unwrap())
        .execute(pool)
        .await
        .unwrap();
}

type Stored = (Option<String>, Option<String>, Option<DateTime<Utc>>);

async fn stored(pool: &PgPool, user: &str) -> Stored {
    sqlx::query_as("SELECT status_text, status_emoji, status_until FROM users WHERE id = $1")
        .bind(user.parse::<Uuid>().unwrap())
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_status_is_replaced_as_one_unit(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    // The answer always names the end, unset or not.
    let me = get(&mut ada, "/api/me").await;
    assert_eq!(me.get("status_until"), Some(&Value::Null), "{me}");
    assert_eq!(me.get("status_emoji"), Some(&Value::Null), "{me}");

    let until = in_an_hour();
    let res = patch_me(
        &mut ada,
        json!({ "status_text": "Im Zug", "status_emoji": "❤", "status_until": until.to_rfc3339() }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["status_text"], "Im Zug");
    assert_eq!(
        res.body["status_emoji"], "❤️",
        "stored as reactions store it"
    );
    let end: DateTime<Utc> = res.body["status_until"].as_str().unwrap().parse().unwrap();
    assert_eq!(end, until);
    assert_eq!(get(&mut ada, "/api/me").await["status_emoji"], "❤️");

    // Other fields leave the status alone.
    let res = patch_me(&mut ada, json!({ "bio": "Hallo" })).await;
    assert_eq!(res.body["status_emoji"], "❤️", "{}", res.body);
    assert_eq!(res.body["status_text"], "Im Zug", "{}", res.body);

    // With only the text sent, the emoji and the end go.
    let res = patch_me(&mut ada, json!({ "status_text": "Nur Text" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (
            &res.body["status_text"],
            &res.body["status_emoji"],
            &res.body["status_until"]
        ),
        (&json!("Nur Text"), &Value::Null, &Value::Null)
    );

    // An emoji alone is a status.
    let res = patch_me(&mut ada, json!({ "status_emoji": "🌴" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["status_text"], &res.body["status_emoji"]),
        (&Value::Null, &json!("🌴"))
    );

    // An end alone clears the status, `null` included.
    patch_me(
        &mut ada,
        json!({ "status_text": "Weg", "status_until": until.to_rfc3339() }),
    )
    .await;
    let res = patch_me(&mut ada, json!({ "status_until": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ada_id = ada.user_id().to_owned();
    assert_eq!(stored(&state.db, &ada_id).await, (None, None, None));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bad_emoji_or_end_is_refused(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let now = Utc::now();
    for (body, field) in [
        (
            json!({ "status_text": "a", "status_emoji": "x" }),
            "status_emoji",
        ),
        (
            json!({ "status_text": "a", "status_emoji": "😀😀" }),
            "status_emoji",
        ),
        (
            json!({ "status_text": "a", "status_until": (now - chrono::TimeDelta::minutes(1)).to_rfc3339() }),
            "status_until",
        ),
        (
            json!({ "status_text": "a", "status_until": (now + chrono::TimeDelta::days(8)).to_rfc3339() }),
            "status_until",
        ),
        (
            json!({ "status_text": "a", "status_until": "morgen" }),
            "status_until",
        ),
    ] {
        let res = patch_me(&mut ada, body.clone()).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}: {}",
            res.body
        );
        assert_eq!(res.body["fields"][field], "invalid", "{body}: {}", res.body);
    }
    assert_eq!(get(&mut ada, "/api/me").await["status_text"], Value::Null);
}

/// The end passes: every reader sees no status at once, before any sweep.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_ended_status_is_unset_for_every_reader_at_once(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let ada_id = ada.user_id().to_owned();
    let server = server_with(&mut ada, &mut bob).await;
    bob.befriend(&ada_id).await;
    let res = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);

    let res = patch_me(
        &mut ada,
        json!({ "status_text": "Im Zug", "status_emoji": "🚆", "status_until": in_an_hour().to_rfc3339() }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for (place, status) in seen_by(&mut bob, &ada_id, &server).await {
        assert_eq!(status, json!(["Im Zug", "🚆"]), "{place}");
    }

    end_now(&pool, &ada_id).await;
    let me = get(&mut ada, "/api/me").await;
    assert_eq!(
        (&me["status_text"], &me["status_emoji"], &me["status_until"]),
        (&Value::Null, &Value::Null, &Value::Null),
        "{me}"
    );
    for (place, status) in seen_by(&mut bob, &ada_id, &server).await {
        assert_eq!(status, json!([null, null]), "{place}");
    }
    // Nothing swept it: the row still holds it.
    assert_eq!(stored(&pool, &ada_id).await.0.as_deref(), Some("Im Zug"));
}

/// Someone Ada blocks sees neither her status text nor its emoji
/// (GEL-316).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_viewer_sees_no_status(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let ada_id = ada.user_id().to_owned();
    let bob_id = bob.user_id().to_owned();
    let server = server_with(&mut ada, &mut bob).await;
    bob.befriend(&ada_id).await;
    let res = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let res = patch_me(
        &mut ada,
        json!({ "status_text": "Im Zug", "status_emoji": "🚆" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = ada
        .send(Method::PUT, &format!("/api/users/me/blocks/{bob_id}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    for (place, status) in seen_by(&mut bob, &ada_id, &server).await {
        assert_eq!(status, json!([null, null]), "{place}");
    }
}

/// A status set again while the sweep looks at it stays: the sweep skips
/// the row a change holds and checks the end again when it writes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_sweep_leaves_a_status_set_again(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let ada_id = ada.user_id().to_owned();
    patch_me(
        &mut ada,
        json!({ "status_text": "Weg", "status_until": in_an_hour().to_rfc3339() }),
    )
    .await;
    end_now(&pool, &ada_id).await;

    // A change holds the row: the sweep passes it by.
    let mut change = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(ada_id.parse::<Uuid>().unwrap())
        .execute(&mut *change)
        .await
        .unwrap();
    assert_eq!(
        gelabber_api::profile::sweep_statuses(&state).await.unwrap(),
        0
    );
    let later = in_an_hour();
    sqlx::query("UPDATE users SET status_text = 'Wieder da', status_until = $2 WHERE id = $1")
        .bind(ada_id.parse::<Uuid>().unwrap())
        .bind(later)
        .execute(&mut *change)
        .await
        .unwrap();
    change.commit().await.unwrap();

    assert_eq!(
        gelabber_api::profile::sweep_statuses(&state).await.unwrap(),
        0
    );
    assert_eq!(
        stored(&pool, &ada_id).await,
        (Some("Wieder da".into()), None, Some(later))
    );
}

/// A status set on one device reaches the account's other ones with its
/// end, also without any server or DM; a DM peer hears of no end.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_status_reaches_the_accounts_other_devices_with_its_end(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut ada_ws = ws::connect(addr, &ada).await;
    ws::registered(&mut ada_ws).await;
    for until in [json!(in_an_hour()), Value::Null] {
        let body = json!({ "status_text": "Im Zug", "status_emoji": "🚆", "status_until": until });
        let res = patch_me(&mut ada, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let frame = ws::until(&mut ada_ws, |f| f["op"] == "pf").await;
        assert_eq!(frame["p"]["status_text"], "Im Zug", "{frame}");
        assert!(frame.as_object().unwrap().contains_key("u"), "{frame}");
        assert_eq!(frame["u"], res.body["status_until"], "{frame}");
    }

    let mut dan = signed_in(&state, "dan@example.com", "Dan").await;
    ada.befriend(dan.user_id()).await;
    let ada_id = ada.user_id().to_owned();
    let res = dan
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let mut dan_ws = ws::connect(addr, &dan).await;
    ws::registered(&mut dan_ws).await;
    let body = json!({ "status_text": "Da", "status_until": in_an_hour() });
    let res = patch_me(&mut ada, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let frame = ws::until(&mut dan_ws, |f| f["op"] == "pf").await;
    assert_eq!(frame["p"]["status_text"], "Da", "{frame}");
    assert!(!frame.as_object().unwrap().contains_key("u"), "{frame}");
}

async fn watch(addr: std::net::SocketAddr, client: &Client, server: &str) -> Ws {
    let mut ws = ws::connect(addr, client).await;
    ws::send(&mut ws, json!({ "op": "s", "s": server })).await;
    ws::until(&mut ws, |f| f["op"] == "ok").await;
    ws
}

/// The worker's pass clears an ended status and tells the open clients:
/// the server event `m` to the members, `pf` to the DM peers and to the
/// account's own sockets. A status that has not ended stays.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_worker_clears_an_ended_status_and_announces_it(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.workers.presence_modes = None;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let mut dan = signed_in(&state, "dan@example.com", "Dan").await;
    let ada_id = ada.user_id().to_owned();
    let server = server_with(&mut ada, &mut bob).await;
    ada.befriend(dan.user_id()).await;
    let res = dan
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let until = in_an_hour().to_rfc3339();
    for (client, text) in [(&mut ada, "Im Zug"), (&mut dan, "Bleibt")] {
        let body = json!({ "status_text": text, "status_emoji": "🚆", "status_until": until });
        let res = patch_me(client, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let mut bob_ws = watch(addr, &bob, &server).await;
    let mut dan_ws = ws::connect(addr, &dan).await;
    ws::registered(&mut dan_ws).await;
    let mut ada_ws = ws::connect(addr, &ada).await;
    ws::registered(&mut ada_ws).await;

    end_now(&pool, &ada_id).await;
    let mut worker = state.clone();
    worker.workers.presence_modes = Some(Duration::from_millis(20));
    gelabber_api::presence::start(worker);
    tokio::time::timeout(
        Duration::from_secs(30),
        state.worker_passes.first(Worker::PresenceModes),
    )
    .await
    .expect("a pass of the presence worker");

    assert_eq!(stored(&pool, &ada_id).await, (None, None, None));
    let dan_id = dan.user_id().to_owned();
    assert_eq!(stored(&pool, &dan_id).await.0.as_deref(), Some("Bleibt"));

    let cleared = |p: &Value| {
        p["user_id"] == ada_id.as_str() && p["status_text"].is_null() && p["status_emoji"].is_null()
    };
    let frame = ws::until(&mut bob_ws, |f| {
        f["op"] == "e" && f["d"]["k"] == "m" && f["d"]["profile"]["user_id"] == ada_id.as_str()
    })
    .await;
    assert!(cleared(&frame["d"]["profile"]), "{frame}");
    for ws in [&mut dan_ws, &mut ada_ws] {
        let frame = ws::until(ws, |f| f["op"] == "pf").await;
        assert!(cleared(&frame["p"]), "{frame}");
    }
}
