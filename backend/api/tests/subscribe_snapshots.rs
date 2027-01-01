//! The presence list and voice roster that answer a subscribe (GEL-998): once
//! per server and socket, and again whenever the client may have lost them.

use axum::http::Method;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::ws::{self, Ws, connect, send, subscribe, until, voice_join};
use crate::common::{self, World, join, new_channel, ok, person, world};

fn id(raw: &str) -> Uuid {
    raw.parse().unwrap()
}

/// The presence lists of `server` in `frames`.
fn presence_lists<'a>(frames: &'a [Value], server: &str) -> Vec<&'a Value> {
    (frames.iter())
        .filter(|f| f["op"] == "p" && f["s"] == server && f.get("snap").is_some())
        .collect()
}

/// The voice rosters of `server` in `frames`.
fn rosters<'a>(frames: &'a [Value], server: &str) -> Vec<&'a Value> {
    (frames.iter())
        .filter(|f| f["op"] == "sig" && f["t"] == "r" && f["s"] == server)
        .collect()
}

fn lists(snapshot: &Value, user: &str) -> bool {
    let people = snapshot["snap"].as_array().unwrap();
    people.iter().any(|entry| entry["u"] == user)
}

/// Subscribes the server's topic and waits for the presence list with it.
async fn presence_of(ws: &mut Ws, server: &str) -> Value {
    send(ws, json!({ "op": "s", "s": server })).await;
    until(ws, |f| f["op"] == "p" && f.get("snap").is_some()).await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_socket_gets_a_servers_snapshots_once(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut world = world(&state).await;
    let other = new_channel(&mut world.ada, &world.server, "zwei", "text").await;
    let World {
        ada,
        bob,
        server,
        channel,
    } = &world;
    let sid = id(server);

    let mut ws = connect(addr, bob).await;
    for topic in [
        json!({ "op": "s", "s": server }),
        json!({ "op": "s", "s": server, "c": channel }),
        json!({ "op": "s", "s": server, "c": other }),
    ] {
        send(&mut ws, topic).await;
    }
    until(&mut ws, |f| f["op"] == "ok" && f.get("c").is_none()).await;
    let first = ws::before_marker(&state, &mut ws, sid).await;
    send(&mut ws, json!({ "op": "s", "s": server, "c": other })).await;
    until(&mut ws, |f| f["op"] == "ok" && f["c"] == *other).await;
    let again = ws::before_marker(&state, &mut ws, sid).await;
    let frames: Vec<Value> = first.into_iter().chain(again).collect();
    assert_eq!(presence_lists(&frames, server).len(), 1, "{frames:?}");
    assert_eq!(rosters(&frames, server).len(), 1, "{frames:?}");

    // What changes after that still arrives.
    let _ada = connect(addr, ada).await;
    until(&mut ws, |f| f["op"] == "p" && f["u"] == ada.user_id()).await;

    // Everything let go and taken up again: the client may have forgotten it.
    for topic in [None, Some(channel), Some(&other)] {
        send(&mut ws, json!({ "op": "u", "s": server, "c": topic })).await;
    }
    let back = presence_of(&mut ws, server).await;
    assert!(lists(&back, ada.user_id()), "{back}");
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;

    // After a `resync` anything may be missing.
    state.gateway.resync().await;
    until(&mut ws, |f| f["op"] == "resync").await;
    let back = presence_of(&mut ws, server).await;
    assert!(lists(&back, ada.user_id()), "{back}");
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
}

/// Kicked and back in with the same socket: the lists come again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_who_comes_back_gets_the_snapshots_again(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let World {
        mut ada,
        mut bob,
        server,
        ..
    } = world(&state).await;
    let mut ws = connect(addr, &bob).await;
    presence_of(&mut ws, &server).await;

    let kick = json!({ "user_id": bob.user_id() });
    let path = format!("/api/servers/{server}/kick");
    ok(&mut ada, Method::POST, &path, Some(kick)).await;
    until(&mut ws, |f| f["op"] == "err" && f["s"] == server.as_str()).await;
    let _ada = connect(addr, &ada).await;
    join(&mut ada, &mut bob, &server).await;

    let back = presence_of(&mut ws, &server).await;
    assert!(lists(&back, ada.user_id()), "{back}");
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
}

/// A later subscribe tells nothing about a hidden voice channel, and the
/// first one of that channel, once it is open to the member, brings who sits
/// in it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_channel_opened_to_a_member_comes_with_its_people(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let World {
        mut ada,
        bob,
        server,
        channel,
    } = world(&state).await;
    let mut cara = person(&state, "Cara").await;
    join(&mut ada, &mut cara, &server).await;
    let room = new_channel(&mut ada, &server, "Hinterzimmer", "voice").await;
    let path = format!("/api/channels/{room}");
    let only_cara = json!({ "limited": true, "role_ids": [], "member_ids": [cara.user_id()] });
    ok(&mut ada, Method::PATCH, &path, Some(only_cara)).await;
    let mut seat = connect(addr, &cara).await;
    voice_join(&mut seat, id(&server), id(&room)).await;

    let mut ws = connect(addr, &bob).await;
    subscribe(&mut ws, id(&server), id(&channel)).await;
    send(&mut ws, json!({ "op": "s", "s": server })).await;
    until(&mut ws, |f| f["op"] == "ok" && f.get("c").is_none()).await;
    let frames = ws::before_marker(&state, &mut ws, id(&server)).await;
    let told = |f: &Value| f["op"] == "sig" && f.to_string().contains(cara.user_id());
    assert!(!frames.iter().any(told), "{frames:?}");

    let both = json!([cara.user_id(), bob.user_id()]);
    let opened = json!({ "limited": true, "role_ids": [], "member_ids": both });
    ok(&mut ada, Method::PATCH, &path, Some(opened)).await;
    // The roster pass of every second may tell it before the `ok`.
    send(&mut ws, json!({ "op": "s", "s": server, "c": room })).await;
    until(&mut ws, |f| {
        f["op"] == "sig" && f["t"] == "r" && lists(f, cara.user_id())
    })
    .await;
}

/// A presence list that could not be read comes with the next subscribe of
/// the server, not only after a new connection.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_presence_list_that_failed_comes_with_the_next_subscribe(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let World {
        ada,
        bob,
        server,
        channel,
    } = world(&state).await;
    let key = format!("gb:p:s:{server}");
    let mut redis = common::redis().await;
    redis::cmd("SET")
        .arg(&key)
        .arg("not a set")
        .query_async::<()>(&mut redis)
        .await
        .unwrap();

    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({ "op": "s", "s": server })).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    let frames = ws::before_marker(&state, &mut ws, id(&server)).await;
    assert!(presence_lists(&frames, &server).is_empty(), "{frames:?}");

    redis::cmd("DEL")
        .arg(&key)
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    let mut online = connect(addr, &ada).await;
    presence_of(&mut online, &server).await;
    send(&mut ws, json!({ "op": "s", "s": server, "c": channel })).await;
    let list = until(&mut ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    assert!(lists(&list, ada.user_id()), "{list}");
}
