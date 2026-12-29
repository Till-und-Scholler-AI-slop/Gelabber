//! Calls in DMs and groups (GEL-322): who may call whom, how it rings, when
//! the call ends and what line it leaves. The requests go to another API
//! process than the sockets, as they may in production. Its push is in
//! `push.rs`, its media ticket's end after a rotation in
//! `media/tests/access_revocation.rs`.

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::dms::calls::{self, Watch};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::ws::{Ws, connect, send, until};
use common::{Client, Response, redis_url};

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

fn id(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

/// Ada and Bob are friends with a DM.
async fn friends(pool: &PgPool) -> (Client, Client, String) {
    let mut ada = register(pool, "Ada").await;
    let bob = register(pool, "Bob").await;
    ada.befriend(bob.user_id()).await;
    let peer = json!({"user_id": bob.user_id()});
    let dm = id(&ok(&mut ada, Method::POST, "/api/dms".into(), peer).await);
    (ada, bob, dm)
}

/// Ada's group with Bob and Cara.
async fn group(pool: &PgPool) -> (Client, Client, Client, String) {
    let mut ada = register(pool, "Ada").await;
    let bob = register(pool, "Bob").await;
    let cara = register(pool, "Cara").await;
    for friend in [&bob, &cara] {
        ada.befriend(friend.user_id()).await;
    }
    let body = json!({"user_ids": [bob.user_id(), cara.user_id()], "name": "Wandern"});
    let path = "/api/dms/groups".to_owned();
    let group = id(&ok(&mut ada, Method::POST, path, body).await);
    (ada, bob, cara, group)
}

/// A socket of `client` that follows the conversation.
async fn follow(addr: std::net::SocketAddr, client: &Client, c: &str) -> Ws {
    let mut ws = connect(addr, client).await;
    send(&mut ws, json!({"op": "s", "s": c, "c": c})).await;
    until(&mut ws, |f| {
        f["op"] == "sig" && f["t"] == "r" && f["s"] == c
    })
    .await;
    ws
}

async fn join(ws: &mut Ws, client: &Client, c: &str, ring: bool) {
    let mut frame = json!({"op": "sig", "t": "j", "s": c, "c": c});
    if ring {
        frame["ring"] = json!(true);
    }
    send(ws, frame).await;
    seen(ws, client, c, "j").await;
}

/// Waits until `ws` hears that `client` joined (`j`) or left (`l`).
async fn seen(ws: &mut Ws, client: &Client, c: &str, t: &str) {
    until(ws, |f| {
        f["op"] == "sig" && f["t"] == t && f["c"] == c && f["u"] == client.user_id()
    })
    .await;
}

async fn leave(ws: &mut Ws, c: &str) {
    send(ws, json!({"op": "sig", "t": "l", "s": c, "c": c})).await;
}

/// The next ring, or its end, for the conversation.
async fn rung(ws: &mut Ws, c: &str) -> Value {
    until(ws, |f| f["op"] == "cr" && f["c"] == c).await
}

/// Waits until the caller reads this of whom they ring.
async fn status(ws: &mut Ws, people: Value) -> Value {
    until(ws, |f| f["op"] == "cs" && f["people"] == people).await
}

async fn answer(client: &mut Client, c: &str, accept: bool) -> StatusCode {
    let path = format!("/api/dms/{c}/call/answer");
    let body = Some(json!({"accept": accept}));
    client.send(Method::POST, &path, body).await.status
}

async fn ticket(client: &mut Client, c: &str) -> Response {
    let path = format!("/api/channels/{c}/media-ticket");
    client.send(Method::POST, &path, None).await
}

/// The refusal of a join, by its reason or else its code.
async fn refused(ws: &mut Ws, c: &str, ring: bool) -> Value {
    let frame = json!({"op": "sig", "t": "j", "s": c, "c": c, "ring": ring});
    send(ws, frame).await;
    let err = until(ws, |f| f["op"] == "err" && f["c"] == c).await;
    match err.get("r") {
        Some(reason) => {
            assert_eq!(err["e"], "forbidden", "{err}");
            reason.clone()
        }
        None => err["e"].clone(),
    }
}

/// The line the ended call left, as a socket that follows the conversation
/// hears it.
async fn line(ws: &mut Ws) -> Value {
    let event = until(ws, |f| {
        f["op"] == "e" && f["d"]["message"]["system"]["kind"] == "call"
            || f["d"]["system"]["kind"] == "call"
    })
    .await;
    match event["d"].get("message") {
        Some(message) => message.clone(),
        None => event["d"].clone(),
    }
}

async fn unread(client: &mut Client, c: &str) -> i64 {
    let res = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rows = res.body.as_array().unwrap();
    rows.iter()
        .find(|row| row["channel_id"] == c)
        .map_or(0, |row| row["unread_count"].as_i64().unwrap())
}

async fn call_lines(pool: &PgPool, c: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM messages WHERE channel_id = $1::uuid AND system->>'kind' = 'call'",
    )
    .bind(c)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// What a media ticket of `user` in the conversation has to match.
async fn media_generation(c: &str, user: &str) -> Option<String> {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let (c, user) = (c.parse().unwrap(), user.parse().unwrap());
    redis::cmd("GET")
        .arg(gelabber_shared::ticket::member_authority_key(c, user))
        .query_async(&mut redis)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_call_rings_every_device_until_one_takes_it(pool: PgPool) {
    let (ada, mut bob, dm) = friends(&pool).await;
    let bob_id = bob.user_id().to_owned();
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = follow(addr, &ada, &dm).await;
    let mut phone = follow(addr, &bob, &dm).await;
    let mut laptop = connect(addr, &bob).await;

    join(&mut ada_ws, &ada, &dm, true).await;
    for ws in [&mut phone, &mut laptop] {
        let ring = rung(ws, &dm).await;
        let from = json!({"id": ada.user_id(), "name": "Ada", "avatar_url": null});
        assert_eq!(ring["n"]["u"], from);
        assert!(ring["n"].get("q").is_none(), "{ring}");
    }
    let ringing = status(&mut ada_ws, json!({&bob_id: "ringing"})).await;
    let left = ringing["left"].as_u64().unwrap();
    assert!((1..=30_000).contains(&left), "{ringing}");

    assert_eq!(answer(&mut bob, &dm, true).await, StatusCode::NO_CONTENT);
    for ws in [&mut phone, &mut laptop] {
        assert_eq!(rung(ws, &dm).await, json!({"op": "cr", "c": dm}));
    }
    status(&mut ada_ws, json!({})).await;
    // Another device's tap, or a link to the ring, joins nothing.
    assert_eq!(answer(&mut bob, &dm, true).await, StatusCode::NOT_FOUND);

    join(&mut phone, &bob, &dm, false).await;
    seen(&mut ada_ws, &bob, &dm, "j").await;
    // It goes on without the one who started it, until the last one left.
    leave(&mut ada_ws, &dm).await;
    seen(&mut phone, &ada, &dm, "l").await;
    leave(&mut phone, &dm).await;
    let line = line(&mut phone).await;
    assert_eq!(line["author"]["id"], ada.user_id());
    let params = &line["system"]["params"];
    assert_eq!(params["by"], json!({"id": ada.user_id(), "name": "Ada"}));
    assert!(params["seconds"].is_u64(), "{params}");
    assert_eq!(params["missed"], json!([]));
    assert_eq!(unread(&mut bob, &dm).await, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_missed_call_is_unread_and_a_declined_one_is_not(pool: PgPool) {
    let (mut ada, mut bob, mut cara, group) = group(&pool).await;
    let (bob_id, cara_id) = (bob.user_id().to_owned(), cara.user_id().to_owned());
    let (addr, _state) = common::serve_ws(pool.clone()).await;
    let mut ada_ws = follow(addr, &ada, &group).await;
    let mut bob_ws = connect(addr, &bob).await;
    let mut cara_ws = connect(addr, &cara).await;
    // Joining the group left its own unread lines; the call adds to them.
    let before = (
        unread(&mut bob, &group).await,
        unread(&mut cara, &group).await,
    );

    join(&mut ada_ws, &ada, &group, true).await;
    rung(&mut bob_ws, &group).await;
    rung(&mut cara_ws, &group).await;
    assert_eq!(
        answer(&mut bob, &group, false).await,
        StatusCode::NO_CONTENT
    );
    assert!(rung(&mut bob_ws, &group).await.get("n").is_none());
    status(
        &mut ada_ws,
        json!({&bob_id: "declined", &cara_id: "ringing"}),
    )
    .await;

    leave(&mut ada_ws, &group).await;
    let line = line(&mut ada_ws).await;
    assert_eq!(line["content"], "Verpasster Anruf von Ada");
    assert_eq!(line["system"]["params"]["seconds"], Value::Null);
    assert_eq!(line["system"]["params"]["missed"], json!([cara_id]));
    // It rings nowhere once the call is over.
    assert!(rung(&mut cara_ws, &group).await.get("n").is_none());
    assert_eq!(unread(&mut ada, &group).await, 0);
    assert_eq!(unread(&mut bob, &group).await, before.0);
    assert_eq!(unread(&mut cara, &group).await, before.1 + 1);

    // Again at once: it rings neither of them, and leaves no second line.
    join(&mut ada_ws, &ada, &group, true).await;
    status(
        &mut ada_ws,
        json!({&bob_id: "limited", &cara_id: "limited"}),
    )
    .await;
    leave(&mut ada_ws, &group).await;
    until_over(&pool).await;
    assert_eq!(call_lines(&pool, &group).await, 1);
    // Someone else's call rings.
    join(&mut bob_ws, &bob, &group, true).await;
    assert_eq!(rung(&mut cara_ws, &group).await["n"]["u"]["name"], "Bob");
}

/// Waits until no call runs any more.
async fn until_over(pool: &PgPool) {
    let over = async {
        while sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM conversation_calls)")
            .fetch_one(pool)
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(common::ws::WAIT, over)
        .await
        .expect("the call goes on");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_an_accepted_conversation_takes_a_call(pool: PgPool) {
    let (mut ada, mut bob, dm) = friends(&pool).await;
    let mut eve = register(&pool, "Eve").await;
    let (addr, _state) = common::serve_ws(pool.clone()).await;
    let mut ada_ws = connect(addr, &ada).await;
    let mut bob_ws = connect(addr, &bob).await;
    let mut eve_ws = connect(addr, &eve).await;

    let issued = ticket(&mut ada, &dm).await;
    assert_eq!(issued.status, StatusCode::OK, "{}", issued.body);
    assert_eq!(ticket(&mut eve, &dm).await.status, StatusCode::NOT_FOUND);
    assert_eq!(refused(&mut eve_ws, &dm, true).await, "not_found");
    // Only who starts it says so: a late reconnect calls nobody.
    assert_eq!(refused(&mut bob_ws, &dm, false).await, "call_over");

    // A message request.
    let request = "UPDATE channels SET dm_request_by = $1::uuid WHERE id = $2::uuid";
    let set_request = |by: Option<String>| sqlx::query(request).bind(by).bind(dm.clone());
    set_request(Some(ada.user_id().to_owned()))
        .execute(&pool)
        .await
        .unwrap();
    for (client, ws) in [(&mut ada, &mut ada_ws), (&mut bob, &mut bob_ws)] {
        assert_eq!(ticket(client, &dm).await.body["error"], "forbidden");
        assert_eq!(refused(ws, &dm, true).await, "forbidden");
    }
    let shown = ok(&mut ada, Method::GET, format!("/api/dms/{dm}"), Value::Null).await;
    assert_eq!(shown["callable"], false);
    set_request(None).execute(&pool).await.unwrap();
    let shown = ok(&mut ada, Method::GET, format!("/api/dms/{dm}"), Value::Null).await;
    assert_eq!(shown["callable"], true);

    // A block closes it both ways, and only the blocker is told.
    let block = format!("/api/users/me/blocks/{}", bob.user_id());
    ok(&mut ada, Method::PUT, block, Value::Null).await;
    assert_eq!(ticket(&mut ada, &dm).await.body["error"], "blocked");
    assert_eq!(refused(&mut ada_ws, &dm, true).await, "blocked");
    assert_eq!(
        ticket(&mut bob, &dm).await.body["error"],
        "call_unavailable"
    );
    assert_eq!(refused(&mut bob_ws, &dm, true).await, "call_unavailable");
    let shown = ok(&mut bob, Method::GET, format!("/api/dms/{dm}"), Value::Null).await;
    assert_eq!(shown["callable"], true, "nothing tells Bob before he calls");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_block_ends_the_call_of_the_two_at_once(pool: PgPool) {
    let (mut ada, mut bob, dm) = friends(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = follow(addr, &ada, &dm).await;
    let mut bob_ws = follow(addr, &bob, &dm).await;
    join(&mut ada_ws, &ada, &dm, true).await;
    join(&mut bob_ws, &bob, &dm, false).await;
    let mut media = Vec::new();
    for client in [&mut ada, &mut bob] {
        assert_eq!(ticket(client, &dm).await.status, StatusCode::OK);
        media.push(media_generation(&dm, client.user_id()).await);
    }

    let block = format!("/api/users/me/blocks/{}", ada.user_id());
    ok(&mut bob, Method::PUT, block, Value::Null).await;
    // The answer to the block is late enough for the media of both to end.
    for (client, before) in [&ada, &bob].into_iter().zip(media) {
        assert!(before.is_some());
        assert_ne!(media_generation(&dm, client.user_id()).await, before);
    }
    for ws in [&mut ada_ws, &mut bob_ws] {
        let out = until(ws, |f| f["op"] == "vr").await;
        let expected = json!({"op": "vr", "s": dm, "c": dm, "r": "call_closed"});
        assert_eq!(out, expected);
    }
    line(&mut ada_ws).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_a_group_ends_the_leavers_part_of_the_call(pool: PgPool) {
    let (ada, mut bob, _cara, group) = group(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = follow(addr, &ada, &group).await;
    let mut bob_ws = follow(addr, &bob, &group).await;
    join(&mut ada_ws, &ada, &group, true).await;
    join(&mut bob_ws, &bob, &group, false).await;
    assert_eq!(ticket(&mut bob, &group).await.status, StatusCode::OK);
    let before = media_generation(&group, bob.user_id()).await;

    let path = format!("/api/dms/{group}/members/me");
    ok(&mut bob, Method::DELETE, path, Value::Null).await;
    assert_ne!(media_generation(&group, bob.user_id()).await, before);
    until(&mut bob_ws, |f| f["op"] == "vr" && f["r"] == "call_closed").await;
    seen(&mut ada_ws, &bob, &group, "l").await;
    assert_eq!(ticket(&mut bob, &group).await.status, StatusCode::NOT_FOUND);
    // The others talk on, with camera and Live for everyone.
    for k in ["a", "v", "s"] {
        send(
            &mut ada_ws,
            json!({"op": "sig", "t": "p", "s": group, "c": group, "k": k}),
        )
        .await;
        until(&mut ada_ws, |f| {
            f["op"] == "sig" && f["t"] == "p" && f["k"] == k
        })
        .await;
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn in_a_group_a_block_rings_neither_of_the_two(pool: PgPool) {
    let (ada, mut bob, cara, group) = group(&pool).await;
    let (bob_id, cara_id) = (bob.user_id().to_owned(), cara.user_id().to_owned());
    let block = format!("/api/users/me/blocks/{}", ada.user_id());
    ok(&mut bob, Method::PUT, block, Value::Null).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = follow(addr, &ada, &group).await;
    let mut bob_ws = follow(addr, &bob, &group).await;
    let mut cara_ws = connect(addr, &cara).await;

    join(&mut ada_ws, &ada, &group, true).await;
    rung(&mut cara_ws, &group).await;
    // Ada is told nothing of it.
    status(
        &mut ada_ws,
        json!({&bob_id: "ringing", &cara_id: "ringing"}),
    )
    .await;
    // Bob sees the call run and may join. He heard no ring until then.
    let frame = json!({"op": "sig", "t": "j", "s": group, "c": group});
    send(&mut bob_ws, frame).await;
    let (_, before) = common::ws::until_skipping(&mut bob_ws, |f| {
        f["op"] == "sig" && f["t"] == "j" && f["u"] == bob_id.as_str()
    })
    .await;
    assert!(before.iter().all(|f| f["op"] != "cr"), "{before:?}");
}

/// Without a connection the last person has a while to come back; then the
/// call ends as of when they were last seen.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_lost_connection_ends_the_call_only_after_a_while(pool: PgPool) {
    let (ada, bob, dm) = friends(&pool).await;
    let mut state = common::ws_state(pool.clone());
    state.workers.calls = None;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut bob_ws = follow(addr, &bob, &dm).await;
    let mut ada_ws = connect(addr, &ada).await;
    join(&mut ada_ws, &ada, &dm, true).await;
    rung(&mut bob_ws, &dm).await;
    let mut watch = Watch::default();
    calls::sweep(&state, &mut watch, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(running(&pool).await, 1, "someone sits in it");

    // From here on a lost seat need not be waited for. Shorter before, it
    // could run out under the check above on a busy machine.
    state.gateway = state.gateway.with_voice_lease(Duration::from_millis(200));
    drop(ada_ws);
    unoccupied(&state, &dm).await;
    let patient = Duration::from_secs(3600);
    calls::sweep(&state, &mut watch, patient).await.unwrap();
    assert_eq!(running(&pool).await, 1);
    // Back without a ring: still the same call.
    let mut ada_ws = connect(addr, &ada).await;
    join(&mut ada_ws, &ada, &dm, false).await;

    drop(ada_ws);
    unoccupied(&state, &dm).await;
    calls::sweep(&state, &mut watch, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(running(&pool).await, 0);
    assert_eq!(
        line(&mut bob_ws).await["system"]["params"]["seconds"],
        Value::Null
    );
    calls::sweep(&state, &mut watch, Duration::ZERO)
        .await
        .unwrap();
    assert_eq!(call_lines(&pool, &dm).await, 1);
}

async fn running(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM conversation_calls")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Waits until the server has given up the seat of a socket that is gone.
async fn unoccupied(state: &AppState, c: &str) {
    let c = c.parse().unwrap();
    let gone = async {
        loop {
            let now = state.gateway.voice_occupied(c).await.unwrap();
            if !now.seated && !now.held {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(common::ws::WAIT, gone)
        .await
        .expect("the seat stays");
}

/// One call at a time: a server's voice channel takes the seat from the
/// conversation, whose call ends with it. Whoever opens the conversation
/// while a call runs reads who is in it and since when.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_running_call_shows_until_its_last_person_goes_elsewhere(pool: PgPool) {
    let (mut ada, bob, dm) = friends(&pool).await;
    let team = json!({"name": "Team"});
    let server = id(&ok(&mut ada, Method::POST, "/api/servers".into(), team).await);
    let path = format!("/api/servers/{server}/channels");
    let lounge = json!({"name": "Lounge", "kind": "voice"});
    let lounge = id(&ok(&mut ada, Method::POST, path, lounge).await);
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    join(&mut ada_ws, &ada, &dm, true).await;

    let mut bob_ws = connect(addr, &bob).await;
    send(&mut bob_ws, json!({"op": "s", "s": dm, "c": dm})).await;
    let roster = until(&mut bob_ws, |f| {
        f["op"] == "sig" && f["t"] == "r" && f["s"] == dm
    })
    .await;
    assert_eq!(roster["snap"][0]["u"], ada.user_id());
    assert_eq!(roster["calls"][0]["c"], dm);
    assert!(roster["calls"][0]["since"].is_u64(), "{roster}");

    send(
        &mut ada_ws,
        json!({"op": "sig", "t": "j", "s": server, "c": lounge}),
    )
    .await;
    seen(&mut bob_ws, &ada, &dm, "l").await;
    line(&mut bob_ws).await;
}
