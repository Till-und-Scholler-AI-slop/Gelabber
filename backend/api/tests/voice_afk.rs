//! The AFK channel (GEL-198): a member without input or speech for the
//! server's time is moved there and cannot speak there. Time does not pass
//! in these tests: they age what Redis knows of the member's activity, and
//! run the sweep by hand.

use crate::common;

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::servers::afk::sweep;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::voice_moderation::{
    Team, audit, join, register, sig, team, ticket, voice, voice_channel,
};
use common::ws::{Ws, connect, send, until, within};
use common::{Client, redis_url};

const FIVE_MINUTES: i64 = 300;

async fn patch(client: &mut Client, path: &str, body: Value) -> common::Response {
    client.send(Method::PATCH, path, Some(body)).await
}

/// [`team`] whose server moves idle members to the channel "Pause" after
/// five minutes.
async fn team_with_afk(pool: &PgPool) -> (Team, Uuid) {
    let mut team = team(pool).await;
    let sid = team.sid;
    let pause = voice_channel(
        &mut team.ada,
        sid,
        json!({"name": "Pause", "kind": "voice"}),
    )
    .await;
    set_afk(&mut team.ada, sid, pause).await;
    (team, pause)
}

async fn set_afk(owner: &mut Client, sid: Uuid, channel: Uuid) {
    let settings = json!({"afk_channel_id": channel, "afk_timeout_s": FIVE_MINUTES});
    let res = patch(owner, &format!("/api/servers/{sid}"), settings).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// The client's report: whether there was input or speech on its device.
async fn report(ws: &mut Ws, active: bool) {
    send(ws, json!({"op": "p", "st": "o", "a": active})).await;
}

/// Seated like [`crate::voice_moderation::seated`], after a first report
/// as the clients send it.
async fn reporting(addr: SocketAddr, client: &Client, sid: Uuid, room: Uuid) -> Ws {
    let mut ws = connect(addr, client).await;
    report(&mut ws, true).await;
    join(&mut ws, client, sid, room).await;
    ws
}

/// The account's last activity was `seconds` ago.
async fn idle_for(client: &Client, seconds: i64) {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let (now, _): (i64, i64) = redis::cmd("TIME").query_async(&mut redis).await.unwrap();
    let _: () = redis::cmd("SET")
        .arg(format!("gb:voice:active:{}", client.user_id()))
        .arg((now - seconds) * 1000)
        .query_async(&mut redis)
        .await
        .unwrap();
}

/// Everything sent on `ws` before is handled: it answered a bad frame.
async fn settled(ws: &mut Ws) {
    send(ws, json!({"op": "sig"})).await;
    until(ws, |f| f["op"] == "err" && f["e"] == "bad_request").await;
}

async fn moved(state: &AppState) -> usize {
    sweep(state).await.expect("sweep")
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_idle_member_is_moved_and_cannot_speak_there(pool: PgPool) {
    let (
        Team {
            mut ada,
            mut bob,
            sid,
            lounge,
            ..
        },
        pause,
    ) = team_with_afk(&pool).await;
    let (addr, state) = common::serve_ws(pool).await;
    let mut ada_ws = reporting(addr, &ada, sid, lounge).await;
    let mut bob_ws = reporting(addr, &bob, sid, lounge).await;

    idle_for(&bob, FIVE_MINUTES - 10).await;
    assert_eq!(moved(&state).await, 0, "not yet");
    idle_for(&bob, FIVE_MINUTES).await;
    assert_eq!(moved(&state).await, 1);

    let frame = until(&mut bob_ws, |f| f["op"] == "vr").await;
    assert_eq!(
        frame,
        json!({"op": "vr", "s": sid, "c": lounge, "to": pause, "r": "afk"})
    );
    until(&mut ada_ws, sig("l", bob.user_id())).await;
    join(&mut bob_ws, &bob, sid, pause).await;
    idle_for(&bob, 2 * FIVE_MINUTES).await;
    assert_eq!(moved(&state).await, 0, "already there");

    // Neither the microphone nor an unmute, for the owner either.
    join(&mut ada_ws, &ada, sid, pause).await;
    for (client, ws) in [(&mut bob, &mut bob_ws), (&mut ada, &mut ada_ws)] {
        assert_eq!(ticket(client, pause).await["a"], false);
        send(
            ws,
            json!({"op": "sig", "t": "p", "s": sid, "c": pause, "k": "a"}),
        )
        .await;
        let answer = until(ws, |f| f["op"] == "err").await;
        assert_eq!(
            answer,
            json!({"op": "err", "e": "forbidden", "s": sid, "c": pause})
        );
    }
    let unmute = json!({"op": "sig", "t": "m", "s": sid, "c": pause, "on": false});
    send(&mut bob_ws, unmute).await;
    let state_of_bob = until(&mut ada_ws, sig("m", bob.user_id())).await;
    assert_eq!(state_of_bob["on"], true, "{state_of_bob}");

    // It ends with the channel, and the log has the setting, not the move.
    assert_eq!(ticket(&mut bob, lounge).await["a"], true);
    let actions: Vec<String> = audit(&mut ada, sid)
        .await
        .into_iter()
        .map(|e| e.0)
        .collect();
    assert_eq!(actions[0], "server.update");
    assert!(
        !actions
            .iter()
            .any(|action| action.starts_with("member.voice")),
        "{actions:?}"
    );
}

/// Input or speech on any device of the account counts, and a moderator's
/// move starts the time anew.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn activity_on_any_device_keeps_a_member_in_the_channel(pool: PgPool) {
    let (
        Team {
            mut ada,
            bob,
            sid,
            lounge,
            ..
        },
        _,
    ) = team_with_afk(&pool).await;
    let other = voice_channel(&mut ada, sid, json!({"name": "Other", "kind": "voice"})).await;
    let (addr, state) = common::serve_ws(pool).await;
    let mut seat = reporting(addr, &bob, sid, lounge).await;
    let mut phone = connect(addr, &bob).await;

    for other_device in [false, true] {
        idle_for(&bob, FIVE_MINUTES).await;
        let ws = if other_device { &mut phone } else { &mut seat };
        report(ws, true).await;
        settled(ws).await;
        assert_eq!(moved(&state).await, 0, "other device: {other_device}");
    }

    idle_for(&bob, FIVE_MINUTES).await;
    let to_other = json!({"user_id": bob.user_id(), "channel_id": other});
    let res = voice(&mut ada, sid, "move", to_other).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    until(&mut seat, |f| f["op"] == "vr").await;
    join(&mut seat, &bob, sid, other).await;
    assert_eq!(moved(&state).await, 0, "a moderator just moved them");

    // A report of no input or speech does not count as activity.
    idle_for(&bob, FIVE_MINUTES).await;
    report(&mut seat, false).await;
    settled(&mut seat).await;
    assert_eq!(moved(&state).await, 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_is_live_or_may_not_join_stays(pool: PgPool) {
    let (
        Team {
            mut ada,
            bob,
            cara,
            sid,
            lounge,
            ..
        },
        pause,
    ) = team_with_afk(&pool).await;
    let (addr, state) = common::serve_ws(pool).await;
    let mut bob_ws = reporting(addr, &bob, sid, lounge).await;
    let mut cara_ws = reporting(addr, &cara, sid, lounge).await;
    let publish = |t: &str, k: &str| json!({"op": "sig", "t": t, "s": sid, "c": lounge, "k": k});

    for kind in ["s", "v"] {
        send(&mut bob_ws, publish("p", kind)).await;
        until(&mut cara_ws, sig("p", bob.user_id())).await;
        idle_for(&bob, FIVE_MINUTES).await;
        assert_eq!(moved(&state).await, 0, "{kind}");
        send(&mut bob_ws, publish("u", kind)).await;
        until(&mut cara_ws, sig("u", bob.user_id())).await;
    }

    // Watching a Live does not keep Cara, but the channel closed to her does.
    send(&mut bob_ws, publish("p", "s")).await;
    until(&mut cara_ws, sig("p", bob.user_id())).await;
    send(
        &mut cara_ws,
        json!({"op": "sig", "t": "w", "s": sid, "c": lounge, "o": bob.user_id(), "on": true}),
    )
    .await;
    until(&mut cara_ws, sig("w", cara.user_id())).await;
    let path = format!("/api/channels/{pause}");
    let res = patch(&mut ada, &path, json!({"limited": true, "role_ids": []})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    idle_for(&cara, FIVE_MINUTES).await;
    assert_eq!(moved(&state).await, 0, "may not join");
    // Open, with a place for one: the limit does not count there.
    let open = json!({"limited": false, "user_limit": 1});
    let res = patch(&mut ada, &path, open).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let _ada_ws = reporting(addr, &ada, sid, pause).await;
    claim_ended(&cara, sid).await;
    assert_eq!(moved(&state).await, 1);
    until(&mut cara_ws, |f| f["op"] == "vr" && f["r"] == "afk").await;
    join(&mut cara_ws, &cara, sid, pause).await;
}

/// As ten seconds after the sweep that decided on `client`.
async fn claim_ended(client: &Client, sid: Uuid) {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let _: () = redis::cmd("DEL")
        .arg(format!("gb:voice:afk:{sid}:{}", client.user_id()))
        .query_async(&mut redis)
        .await
        .unwrap();
}

/// Two API processes, each with a seat of the member, sweep at once.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn two_processes_move_a_member_once(pool: PgPool) {
    let (
        Team {
            bob, sid, lounge, ..
        },
        _,
    ) = team_with_afk(&pool).await;
    let (one, state_one) = common::serve_ws(pool.clone()).await;
    let (two, state_two) = common::serve_ws(pool).await;
    let mut first = reporting(one, &bob, sid, lounge).await;
    let mut second = reporting(two, &bob, sid, lounge).await;
    idle_for(&bob, FIVE_MINUTES).await;

    let (a, b) = tokio::join!(moved(&state_one), moved(&state_two));
    assert_eq!(a + b, 1);
    for ws in [&mut first, &mut second] {
        until(ws, |f| f["op"] == "vr").await;
        let again = within(ws, Duration::from_millis(300), |f| f["op"] == "vr").await;
        assert_eq!(again, None);
    }
}

/// Choosing a channel where people talk ends their microphones, the owner's
/// too.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_made_the_afk_channel_falls_silent(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut bob_ws = reporting(addr, &bob, sid, lounge).await;
    let mut ws = reporting(addr, &ada, sid, lounge).await;
    assert_eq!(ticket(&mut ada, lounge).await["a"], true);
    send(
        &mut ws,
        json!({"op": "sig", "t": "p", "s": sid, "c": lounge, "k": "a"}),
    )
    .await;
    until(&mut bob_ws, sig("p", ada.user_id())).await;
    set_afk(&mut ada, sid, lounge).await;
    until(&mut bob_ws, sig("l", ada.user_id())).await;
    assert_eq!(ticket(&mut ada, lounge).await["a"], false);
}

/// The AFK channel does not keep a member online, and the join the client
/// makes after the move is no activity.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_afk_channel_does_not_keep_a_member_online(pool: PgPool) {
    let (
        Team {
            ada,
            bob,
            sid,
            text,
            ..
        },
        pause,
    ) = team_with_afk(&pool).await;
    let addr = common::serve_ws_state(common::ws_state_idle(pool, 300)).await;
    let mut ada_ws = connect(addr, &ada).await;
    send(&mut ada_ws, json!({"op": "s", "s": sid, "c": text})).await;
    let mut bob_ws = connect(addr, &bob).await;
    send(&mut bob_ws, json!({"op": "s", "s": sid, "c": text})).await;
    let presence = |st: &'static str| {
        let bob = bob.user_id().to_owned();
        move |f: &Value| f["op"] == "p" && f["u"] == bob.as_str() && f["st"] == st
    };
    report(&mut bob_ws, true).await;
    send(&mut bob_ws, json!({"op": "p", "st": "i", "a": false})).await;
    until(&mut ada_ws, presence("i")).await;
    join(&mut bob_ws, &bob, sid, pause).await;
    let online = within(&mut ada_ws, Duration::from_millis(500), presence("o")).await;
    assert_eq!(online, None, "the join is no activity");

    report(&mut bob_ws, true).await;
    until(&mut ada_ws, presence("o")).await;
    // Without input the server's own timer runs, as outside a call.
    until(&mut ada_ws, presence("i")).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_afk_settings_take_a_voice_channel_and_an_offered_time(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
        text,
        ..
    } = team(&pool).await;
    let mut dora = register(&pool, "dora").await;
    let res = dora
        .send(Method::POST, "/api/servers", Some(json!({"name": "Else"})))
        .await;
    let elsewhere: Uuid = res.body["id"].as_str().unwrap().parse().unwrap();
    let foreign = voice_channel(
        &mut dora,
        elsewhere,
        json!({"name": "Foreign", "kind": "voice"}),
    )
    .await;
    let path = format!("/api/servers/{sid}");
    let server = ada.send(Method::GET, &path, None).await.body;
    assert_eq!(server["afk_channel_id"], Value::Null);
    assert_eq!(server["afk_timeout_s"], 900);

    for (field, bad) in [
        ("afk_channel_id", json!(text)),
        ("afk_channel_id", json!(foreign)),
        ("afk_channel_id", json!("nope")),
        ("afk_timeout_s", json!(600)),
    ] {
        let res = patch(&mut ada, &path, json!({ field: bad })).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"][field], "invalid", "{}", res.body);
    }
    let settings = json!({"afk_channel_id": lounge, "afk_timeout_s": 1800});
    let res = patch(&mut bob, &path, settings.clone()).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = patch(&mut ada, &path, settings).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["afk_channel_id"], json!(lounge));
    assert_eq!(res.body["afk_timeout_s"], 1800);
    let log = crate::server_audit::entries(&mut ada, &sid.to_string(), "server").await;
    assert_eq!(
        log[0]["changes"],
        json!({
            "afk_channel": {"old": null, "new": "Lounge"},
            "afk_timeout_s": {"old": 900, "new": 1800},
        })
    );

    // Another setting leaves them; an empty id clears the channel.
    let res = patch(&mut ada, &path, json!({"name": "Renamed"})).await;
    assert_eq!(res.body["afk_channel_id"], json!(lounge));
    let res = patch(&mut ada, &path, json!({"afk_channel_id": ""})).await;
    assert_eq!(res.body["afk_channel_id"], Value::Null);

    // So does deleting it.
    let res = patch(&mut ada, &path, json!({"afk_channel_id": lounge})).await;
    assert_eq!(res.body["afk_channel_id"], json!(lounge));
    let res = ada
        .send(Method::DELETE, &format!("/api/channels/{lounge}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let server = bob.send(Method::GET, &path, None).await.body;
    assert_eq!(server["afk_channel_id"], Value::Null);
    assert_eq!(server["afk_timeout_s"], 1800);
}
