//! The preview image of a Live (GEL-222): who may send and see one, and that
//! it is gone with the Live. The requests go to another API process than the
//! sockets, as they may in production.

use crate::common;

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{Method, StatusCode};
use gelabber_api::image_size::fixtures;
use gelabber_api::servers::live_preview::{MAX_BYTES, MAX_EDGE};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::ws::{Ws, connect, send, until};
use common::{Client, redis_url};

/// Ada owns the server with the voice channel "Lounge"; Bob is a member.
struct Team {
    ada: Client,
    bob: Client,
    sid: Uuid,
    lounge: Uuid,
}

async fn register(pool: &PgPool, name: &str) -> Client {
    let mut client = Client::with_redis(pool.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn ok(client: &mut Client, method: Method, path: String, body: Value) -> Value {
    let res = client.send(method, &path, Some(body)).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

async fn team(pool: &PgPool) -> Team {
    let mut ada = register(pool, "ada").await;
    let mut bob = register(pool, "bob").await;
    let team = json!({"name": "Team"});
    let sid = id(&ok(&mut ada, Method::POST, "/api/servers".into(), team).await["id"]);
    let invites = format!("/api/servers/{sid}/invites");
    let invite = ok(&mut ada, Method::POST, invites, json!({})).await;
    let code = invite["code"].as_str().unwrap();
    let join = format!("/api/invites/{code}/join");
    ok(&mut bob, Method::POST, join, Value::Null).await;
    let lounge = voice_channel(&mut ada, sid, json!({"name": "Lounge", "kind": "voice"})).await;
    Team {
        ada,
        bob,
        sid,
        lounge,
    }
}

async fn voice_channel(ada: &mut Client, sid: Uuid, body: Value) -> Uuid {
    let path = format!("/api/servers/{sid}/channels");
    id(&ok(ada, Method::POST, path, body).await["id"])
}

fn id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

/// A socket that follows the server.
async fn follows(addr: std::net::SocketAddr, client: &Client, sid: Uuid) -> Ws {
    let mut ws = connect(addr, client).await;
    send(&mut ws, json!({"op": "s", "s": sid})).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    ws
}

async fn sig(ws: &mut Ws, sid: Uuid, room: Uuid, t: &str, kind: Option<&str>) {
    let mut frame = json!({"op": "sig", "t": t, "s": sid, "c": room});
    if let Some(kind) = kind {
        frame["k"] = kind.into();
    }
    send(ws, frame).await;
}

/// Sits down in `room` and goes live.
async fn go_live(ws: &mut Ws, client: &Client, sid: Uuid, room: Uuid) {
    sig(ws, sid, room, "j", None).await;
    sig(ws, sid, room, "p", Some("s")).await;
    until(ws, |f| {
        f["op"] == "sig" && f["t"] == "p" && f["k"] == "s" && f["u"] == client.user_id()
    })
    .await;
}

fn own(room: Uuid) -> String {
    format!("/api/channels/{room}/live-preview")
}

async fn upload(client: &mut Client, room: Uuid, image: Vec<u8>) -> (StatusCode, Value) {
    client
        .send_bytes(Method::PUT, &own(room), "image/jpeg", image)
        .await
}

/// A small JPEG that ends in `mark`.
fn image(mark: u8) -> Vec<u8> {
    let mut bytes = fixtures::jpeg(640, 360);
    bytes.extend_from_slice(&[mark; 64]);
    bytes
}

/// What `viewer` gets as the preview of `owner`'s Live in `room`.
async fn seen(viewer: &mut Client, room: Uuid, owner: &str) -> Option<Vec<u8>> {
    let path = format!("/api/channels/{room}/live-preview/{owner}");
    let (status, headers, body) = viewer.send_raw(Method::GET, &path, None).await;
    if status == StatusCode::OK {
        assert_eq!(headers[CONTENT_TYPE], "image/jpeg");
        assert_eq!(headers[CACHE_CONTROL], "private, no-store");
        return Some(body);
    }
    assert_eq!(status, StatusCode::NOT_FOUND);
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"], "not_found");
    None
}

async fn redis() -> redis::aio::MultiplexedConnection {
    redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap()
}

/// The milliseconds the stored image has left, or Redis' -2 without one.
async fn kept_for(room: Uuid, owner: &str) -> i64 {
    redis::cmd("PTTL")
        .arg(format!("gb:voice:preview:{room}:{owner}"))
        .query_async(&mut redis().await)
        .await
        .unwrap()
}

/// As if the last image of `owner` came more than ten seconds ago.
async fn waited(owner: &str) {
    redis::cmd("DEL")
        .arg(format!("gb:voice:preview_wait:{owner}"))
        .query_async::<()>(&mut redis().await)
        .await
        .unwrap();
}

async fn set_rights(ada: &mut Client, sid: Uuid, rights: &[&str]) {
    let body = json!({ "member_permissions": rights });
    ok(ada, Method::PATCH, format!("/api/servers/{sid}"), body).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_see_the_newest_picture_while_the_live_runs(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let ada_id = ada.user_id().to_owned();
    let mut bob_ws = follows(addr, &bob, sid).await;
    let mut ada_ws = connect(addr, &ada).await;
    go_live(&mut ada_ws, &ada, sid, lounge).await;
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);

    assert_eq!(
        upload(&mut ada, lounge, image(1)).await.0,
        StatusCode::NO_CONTENT
    );
    let notice = until(&mut bob_ws, |f| f["op"] == "lp").await;
    let first = notice["n"].as_u64().unwrap();
    assert_eq!(
        notice,
        json!({"op": "lp", "s": sid, "c": lounge, "u": ada_id, "n": first})
    );
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, Some(image(1)));
    let left = kept_for(lounge, &ada_id).await;
    assert!((1..=120_000).contains(&left), "{left}");

    // One picture in ten seconds; then the new one takes the old one's place.
    let (status, body) = upload(&mut ada, lounge, image(2)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!((1..=10).contains(&body["retry_after"].as_u64().unwrap()));
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, Some(image(1)));
    waited(&ada_id).await;
    assert_eq!(
        upload(&mut ada, lounge, image(2)).await.0,
        StatusCode::NO_CONTENT
    );
    let notice = until(&mut bob_ws, |f| f["op"] == "lp").await;
    assert!(notice["n"].as_u64().unwrap() > first);
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, Some(image(2)));

    // Switched off.
    let off = ada.send(Method::DELETE, &own(lounge), None).await;
    assert_eq!(off.status, StatusCode::NO_CONTENT);
    let notice = until(&mut bob_ws, |f| f["op"] == "lp").await;
    assert_eq!(
        notice,
        json!({"op": "lp", "s": sid, "c": lounge, "u": ada_id})
    );
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_picture_goes_with_the_live(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let bob_id = bob.user_id().to_owned();
    let mut ada_ws = follows(addr, &ada, sid).await;
    let over = |frame: &Value, t: &str| {
        frame["op"] == "sig" && frame["t"] == t && frame["u"] == bob_id.as_str()
    };

    // Ended, the call left, the connection lost, the right to go live lost.
    for end in ["u", "l", "lost", "right"] {
        let mut ws = connect(addr, &bob).await;
        go_live(&mut ws, &bob, sid, lounge).await;
        waited(&bob_id).await;
        assert_eq!(
            upload(&mut bob, lounge, image(1)).await.0,
            StatusCode::NO_CONTENT
        );
        assert!(seen(&mut ada, lounge, &bob_id).await.is_some(), "{end}");
        match end {
            "u" => sig(&mut ws, sid, lounge, "u", Some("s")).await,
            "l" => sig(&mut ws, sid, lounge, "l", None).await,
            "right" => set_rights(&mut ada, sid, &["view_channels", "join_voice"]).await,
            _ => drop(ws.close(None).await),
        }
        until(&mut ada_ws, |f| over(f, if end == "u" { "u" } else { "l" })).await;
        assert_eq!(kept_for(lounge, &bob_id).await, -2, "{end}");
        assert_eq!(seen(&mut ada, lounge, &bob_id).await, None, "{end}");
        waited(&bob_id).await;
        let (status, _) = upload(&mut bob, lounge, image(1)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{end}");
        if end == "u" {
            sig(&mut ws, sid, lounge, "l", None).await;
            until(&mut ada_ws, |f| over(f, "l")).await;
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picture_left_behind_is_not_shown_nor_taken_for_the_next_live(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let ada_id = ada.user_id().to_owned();
    // As after a crash of the API that held Ada's seat.
    redis::cmd("SET")
        .arg(format!("gb:voice:preview:{lounge}:{ada_id}"))
        .arg(image(1))
        .arg("PX")
        .arg(60_000)
        .query_async::<()>(&mut redis().await)
        .await
        .unwrap();
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);
    let mut ada_ws = connect(addr, &ada).await;
    go_live(&mut ada_ws, &ada, sid, lounge).await;
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);
    assert_eq!(
        upload(&mut ada, lounge, image(2)).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, Some(image(2)));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_those_who_may_join_see_it(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
    } = team(&pool).await;
    let mut stranger = register(&pool, "dora").await;
    let (addr, _state) = common::serve_ws(pool).await;
    let ada_id = ada.user_id().to_owned();
    let locked = json!({"name": "Leitung", "kind": "voice", "limited": true, "role_ids": []});
    let locked = voice_channel(&mut ada, sid, locked).await;
    let mut bob_ws = follows(addr, &bob, sid).await;
    let mut ada_ws = connect(addr, &ada).await;

    go_live(&mut ada_ws, &ada, sid, locked).await;
    assert_eq!(
        upload(&mut ada, locked, image(1)).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(seen(&mut ada, locked, &ada_id).await.is_some());
    assert_eq!(seen(&mut bob, locked, &ada_id).await, None);
    assert_eq!(
        upload(&mut bob, locked, image(1)).await.0,
        StatusCode::NOT_FOUND
    );

    sig(&mut ada_ws, sid, locked, "l", None).await;
    go_live(&mut ada_ws, &ada, sid, lounge).await;
    waited(&ada_id).await;
    assert_eq!(
        upload(&mut ada, lounge, image(2)).await.0,
        StatusCode::NO_CONTENT
    );
    // The first notice Bob hears is of the channel he sees.
    let notice = until(&mut bob_ws, |f| f["op"] == "lp").await;
    assert_eq!(notice["c"], json!(lounge));
    assert!(seen(&mut bob, lounge, &ada_id).await.is_some());
    assert_eq!(seen(&mut stranger, lounge, &ada_id).await, None);

    // Sees the channel, but may not join it.
    set_rights(&mut ada, sid, &["view_channels"]).await;
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_a_small_jpeg_of_the_own_running_live_is_taken(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let ada_id = ada.user_id().to_owned();
    let mut ada_ws = connect(addr, &ada).await;
    sig(&mut ada_ws, sid, lounge, "j", None).await;
    sig(&mut ada_ws, sid, lounge, "p", Some("v")).await;
    until(&mut ada_ws, |f| f["t"] == "p" && f["k"] == "v").await;
    // A camera is no Live, and someone else's Live is not one's own.
    assert_eq!(
        upload(&mut ada, lounge, image(1)).await.0,
        StatusCode::FORBIDDEN
    );
    sig(&mut ada_ws, sid, lounge, "p", Some("s")).await;
    until(&mut ada_ws, |f| f["t"] == "p" && f["k"] == "s").await;
    assert_eq!(
        upload(&mut bob, lounge, image(1)).await.0,
        StatusCode::FORBIDDEN
    );

    let edge = u16::try_from(MAX_EDGE).unwrap();
    for (refused, status) in [
        (fixtures::png(64, 64), StatusCode::BAD_REQUEST),
        (b"not a picture".to_vec(), StatusCode::BAD_REQUEST),
        (fixtures::jpeg(edge + 1, 64), StatusCode::BAD_REQUEST),
        (fixtures::jpeg(64, edge + 1), StatusCode::BAD_REQUEST),
        (
            [image(1), vec![0; MAX_BYTES]].concat(),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        assert_eq!(upload(&mut ada, lounge, refused).await.0, status);
    }
    assert_eq!(seen(&mut bob, lounge, &ada_id).await, None);
    // None of those counted as the picture of these ten seconds.
    let largest = fixtures::jpeg(edge, edge);
    assert_eq!(
        upload(&mut ada, lounge, largest).await.0,
        StatusCode::NO_CONTENT
    );
}
