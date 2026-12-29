//! Voice moderation (GEL-145): a moderator disconnects, moves, mutes or
//! deafens a member in a call, and the server enforces it. The moderator's
//! requests go to another API process than the sockets, as they may in
//! production.

use crate::common;

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::ws::{Ws, connect, send, until, within};
use common::{Client, redis_url};

/// The owner Ada with the members Bob and Cara, and the server's voice
/// channel "Lounge" and text channel.
pub(crate) struct Team {
    pub ada: Client,
    pub bob: Client,
    pub cara: Client,
    pub sid: Uuid,
    pub lounge: Uuid,
    pub text: Uuid,
}

pub async fn register(pool: &PgPool, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

pub fn id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

pub(crate) async fn voice_channel(ada: &mut Client, sid: Uuid, body: Value) -> Uuid {
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/channels"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body["id"])
}

pub(crate) async fn team(pool: &PgPool) -> Team {
    let mut ada = register(pool, "ada").await;
    let mut bob = register(pool, "bob").await;
    let mut cara = register(pool, "cara").await;
    let res = ada
        .send(Method::POST, "/api/servers", Some(json!({"name": "Team"})))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let sid = id(&res.body["id"]);
    let text = id(&res.body["channels"][0]["id"]);
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap().to_owned();
    for client in [&mut bob, &mut cara] {
        let res = client
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let lounge = voice_channel(&mut ada, sid, json!({"name": "Lounge", "kind": "voice"})).await;
    Team {
        ada,
        bob,
        cara,
        sid,
        lounge,
        text,
    }
}

/// Sends a join and waits for the socket's own join event, which comes
/// after the frames the join answers the socket with.
pub(crate) async fn join(ws: &mut Ws, client: &Client, sid: Uuid, room: Uuid) -> Value {
    send(ws, json!({"op": "sig", "t": "j", "s": sid, "c": room})).await;
    until(ws, |f| {
        f["op"] == "sig" && f["t"] == "j" && f["u"] == client.user_id() && f["c"] == json!(room)
    })
    .await
}

pub(crate) async fn seated(addr: SocketAddr, client: &Client, sid: Uuid, room: Uuid) -> Ws {
    let mut ws = connect(addr, client).await;
    join(&mut ws, client, sid, room).await;
    ws
}

pub async fn voice(client: &mut Client, sid: Uuid, action: &str, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/voice/{action}"),
            Some(body),
        )
        .await
}

async fn destinations(client: &mut Client, sid: Uuid, user: &str) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{sid}/voice/destinations?user_id={user}"),
            None,
        )
        .await
}

/// The newest entries of the server's audit log: action, user, target.
pub async fn audit(client: &mut Client, sid: Uuid) -> Vec<(String, Value, Value)> {
    let res = client
        .send(Method::GET, &format!("/api/servers/{sid}/audit"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["action"].as_str().unwrap().to_owned(),
                entry["user"]["id"].clone(),
                entry["target"]["id"].clone(),
            )
        })
        .collect()
}

/// The claim of a media ticket `client` gets for `room` now.
pub async fn ticket(client: &mut Client, room: Uuid) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{room}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let raw: String = redis::cmd("GET")
        .arg(format!("gb:mt:{}", res.body["ticket"].as_str().unwrap()))
        .query_async(&mut redis)
        .await
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}

pub fn sig<'a>(t: &'a str, user: &'a str) -> impl Fn(&Value) -> bool + 'a {
    move |f| f["op"] == "sig" && f["t"] == t && f["u"] == user
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_moderator_disconnects_a_member_from_the_call(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    let mut bob_ws = seated(addr, &bob, sid, lounge).await;
    let target = json!({"user_id": bob.user_id()});

    let res = voice(&mut ada, sid, "disconnect", target.clone()).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let removed = until(&mut bob_ws, |f| f["op"] == "vr").await;
    assert_eq!(removed, json!({"op": "vr", "s": sid, "c": lounge}));
    until(&mut ada_ws, sig("l", bob.user_id())).await;

    // The seat is gone: nobody left to disconnect.
    let res = voice(&mut ada, sid, "disconnect", target).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let entries = audit(&mut ada, sid).await;
    assert_eq!(
        entries[0],
        (
            "member.voice_disconnect".to_owned(),
            json!(bob.user_id()),
            json!(lounge)
        )
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_moderator_mute_and_deafen_hold_in_the_call_and_across_a_rejoin(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
        text,
        ..
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    let mut bob_ws = seated(addr, &bob, sid, lounge).await;
    let bob_id = bob.user_id().to_owned();
    let microphone = json!({"op": "sig", "t": "p", "s": sid, "c": lounge, "k": "a"});
    send(&mut bob_ws, microphone.clone()).await;
    until(&mut ada_ws, sig("p", &bob_id)).await;

    let res = voice(
        &mut ada,
        sid,
        "mute",
        json!({"user_id": bob_id, "muted": true}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({"muted": true, "deafened": false}));
    // The microphone goes, and the room hears the mute.
    let unpublished = until(&mut ada_ws, sig("u", &bob_id)).await;
    assert_eq!(unpublished["k"], "a");
    let muted = until(&mut ada_ws, sig("sm", &bob_id)).await;
    assert_eq!(
        muted,
        json!({"op": "sig", "t": "sm", "s": sid, "c": lounge, "u": bob_id, "on": true})
    );
    until(&mut bob_ws, sig("sm", &bob_id)).await;
    // The roster a socket gets when it subscribes says so too.
    let mut watcher = connect(addr, &ada).await;
    send(&mut watcher, json!({"op": "s", "s": sid, "c": text})).await;
    let roster = until(&mut watcher, |f| f["op"] == "sig" && f["t"] == "r").await;
    let row = roster["snap"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["u"] == bob_id)
        .cloned();
    assert_eq!(
        row.map(|row| row["sm"].clone()),
        Some(json!(true)),
        "{roster}"
    );
    // Bob's microphone is refused, and the room sees nothing of it.
    send(&mut bob_ws, microphone.clone()).await;
    let answer = until(&mut bob_ws, |f| f["op"] == "err").await;
    assert_eq!(
        answer,
        json!({"op": "err", "e": "forbidden", "s": sid, "c": lounge})
    );
    assert_eq!(
        within(&mut ada_ws, Duration::from_millis(500), sig("p", &bob_id)).await,
        None
    );
    // His ticket may not speak, so the media service refuses it too.
    assert_eq!(ticket(&mut bob, lounge).await["a"], false);

    // A rejoin keeps it: Bob's own join answer and the room's join event.
    send(
        &mut bob_ws,
        json!({"op": "sig", "t": "l", "s": sid, "c": lounge}),
    )
    .await;
    until(&mut ada_ws, sig("l", &bob_id)).await;
    send(
        &mut bob_ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": lounge}),
    )
    .await;
    let own = until(&mut bob_ws, sig("sm", &bob_id)).await;
    assert_eq!(own["on"], true);
    let rejoined = until(&mut ada_ws, sig("j", &bob_id)).await;
    assert_eq!(rejoined["sm"], true, "{rejoined}");
    // Someone joining after him hears of it in the replay.
    send(
        &mut ada_ws,
        json!({"op": "sig", "t": "l", "s": sid, "c": lounge}),
    )
    .await;
    send(
        &mut ada_ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": lounge}),
    )
    .await;
    let replayed = until(&mut ada_ws, |f| sig("j", &bob_id)(f) && f["replay"] == true).await;
    assert_eq!(replayed["sm"], true, "{replayed}");

    // Deafened too: the room hears it and the ticket may not hear.
    let res = voice(
        &mut ada,
        sid,
        "mute",
        json!({"user_id": bob_id, "deafened": true}),
    )
    .await;
    assert_eq!(res.body, json!({"muted": true, "deafened": true}));
    let deafened = until(&mut ada_ws, sig("sd", &bob_id)).await;
    assert_eq!(deafened["on"], true);
    assert_eq!(ticket(&mut bob, lounge).await["h"], false);

    // Unmuted: the microphone is Bob's again.
    let res = voice(
        &mut ada,
        sid,
        "mute",
        json!({"user_id": bob_id, "muted": false, "deafened": false}),
    )
    .await;
    assert_eq!(res.body, json!({"muted": false, "deafened": false}));
    let lifted = until(&mut ada_ws, sig("sm", &bob_id)).await;
    assert_eq!(lifted["on"], false);
    send(&mut bob_ws, microphone).await;
    until(&mut ada_ws, sig("p", &bob_id)).await;
    let claim = ticket(&mut bob, lounge).await;
    assert_eq!((&claim["a"], &claim["h"]), (&json!(true), &json!(true)));

    let actions: Vec<String> = audit(&mut ada, sid)
        .await
        .into_iter()
        .filter(|(action, _, _)| action.starts_with("member.voice"))
        .map(|(action, user, _)| {
            assert_eq!(user, json!(bob_id));
            action
        })
        .collect();
    assert_eq!(
        actions,
        [
            "member.voice_undeafen",
            "member.voice_unmute",
            "member.voice_deafen",
            "member.voice_mute",
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn voice_moderation_needs_moderate_members_and_a_lower_rank(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let (ada_id, cara_id) = (ada.user_id().to_owned(), cara.user_id().to_owned());
    let bob_id = bob.user_id().to_owned();
    let every = |user: &str| {
        [
            ("disconnect", json!({"user_id": user})),
            ("move", json!({"user_id": user, "channel_id": lounge})),
            ("mute", json!({"user_id": user, "muted": true})),
        ]
    };
    async fn refused(client: &mut Client, sid: Uuid, user: &str, every: [(&str, Value); 3]) {
        for (action, body) in every {
            let res = voice(client, sid, action, body).await;
            assert_eq!(res.status, StatusCode::FORBIDDEN, "{action}: {}", res.body);
        }
        let res = destinations(client, sid, user).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    }

    // Without moderate_members.
    refused(&mut bob, sid, &cara_id, every(&cara_id)).await;
    // With it, but Cara ranks the same; the owner and oneself never.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(
                json!({"member_permissions": ["view_channels", "join_voice", "moderate_members"]}),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = voice(
        &mut bob,
        sid,
        "mute",
        json!({"user_id": cara_id, "muted": true}),
    )
    .await;
    assert_eq!(res.body["error"], "role_hierarchy", "{}", res.body);
    refused(&mut bob, sid, &cara_id, every(&cara_id)).await;
    refused(&mut bob, sid, &ada_id, every(&ada_id)).await;
    refused(&mut bob, sid, &bob_id, every(&bob_id)).await;

    // Someone who is no member is not found, nor a request without a flag.
    let stranger = register(&pool, "dora").await;
    let res = voice(
        &mut ada,
        sid,
        "mute",
        json!({"user_id": stranger.user_id(), "muted": true}),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = voice(&mut ada, sid, "mute", json!({"user_id": cara_id})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    // Nothing was written.
    assert!(
        audit(&mut ada, sid)
            .await
            .iter()
            .all(|(action, _, _)| !action.contains("voice"))
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_moderator_moves_a_member_to_a_channel_they_may_join(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        sid,
        lounge,
        text,
        ..
    } = team(&pool).await;
    let bob_id = bob.user_id().to_owned();
    let stage = voice_channel(&mut ada, sid, json!({"name": "Bühne", "kind": "voice"})).await;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({"name": "Leitung", "color": "green"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let hidden = voice_channel(
        &mut ada,
        sid,
        json!({"name": "Hinterzimmer", "kind": "voice", "role_ids": [res.body["id"]]}),
    )
    .await;

    // Bob may join the Lounge and the stage, not the back room he cannot see.
    let res = destinations(&mut ada, sid, &bob_id).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let listed = res.body["channel_ids"].as_array().unwrap();
    assert!(listed.contains(&json!(lounge)), "{}", res.body);
    assert!(listed.contains(&json!(stage)), "{}", res.body);
    assert!(!listed.contains(&json!(hidden)), "{}", res.body);

    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    let mut bob_ws = seated(addr, &bob, sid, lounge).await;
    let to = |channel: Uuid| json!({"user_id": bob_id, "channel_id": channel});

    let res = voice(&mut ada, sid, "move", to(hidden)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(
        res.body["message"], "They cannot join that channel.",
        "{}",
        res.body
    );
    let res = voice(&mut ada, sid, "move", to(text)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    // Where he is already: nothing happens.
    let res = voice(&mut ada, sid, "move", to(lounge)).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let res = voice(&mut ada, sid, "move", to(stage)).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let removed = until(&mut bob_ws, |f| f["op"] == "vr").await;
    assert_eq!(
        removed,
        json!({"op": "vr", "s": sid, "c": lounge, "to": stage})
    );
    until(&mut ada_ws, sig("l", &bob_id)).await;
    assert_eq!(ticket(&mut bob, stage).await["c"], json!(stage));

    let moves: Vec<_> = audit(&mut ada, sid)
        .await
        .into_iter()
        .filter(|(action, _, _)| action.starts_with("member.voice"))
        .collect();
    assert_eq!(
        moves,
        [("member.voice_move".to_owned(), json!(bob_id), json!(stage))]
    );
}

/// Sends a join to `room` and returns the answer: the own join event or the
/// refusal.
async fn try_join(ws: &mut Ws, client: &Client, sid: Uuid, room: Uuid) -> Value {
    send(ws, json!({"op": "sig", "t": "j", "s": sid, "c": room})).await;
    until(ws, |f| {
        f["op"] == "err"
            || (f["op"] == "sig"
                && f["t"] == "j"
                && f["u"] == client.user_id()
                && f["c"] == json!(room))
    })
    .await
}

/// GEL-158: the user limit holds for members, not for whoever moderates nor
/// for whom they move in.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_full_channel_takes_moderators_and_whom_they_move(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let stage = voice_channel(&mut ada, sid, json!({"name": "Bühne", "kind": "voice"})).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{stage}"),
            Some(json!({"user_limit": 1})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (addr, _state) = common::serve_ws(pool).await;
    let _bob_ws = seated(addr, &bob, sid, stage).await;
    let mut cara_ws = seated(addr, &cara, sid, lounge).await;

    let refused = try_join(&mut cara_ws, &cara, sid, stage).await;
    assert_eq!(
        refused,
        json!({"op": "err", "e": "forbidden", "r": "channel_full", "s": sid, "c": stage})
    );
    // Nor straight to the media service; Bob, who is in, gets his ticket.
    let path = format!("/api/channels/{stage}/media-ticket");
    let res = cara.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    assert_eq!(res.body["reason"], "channel_full");
    ticket(&mut bob, stage).await;

    // The owner may join, and move Cara in.
    ticket(&mut ada, stage).await;
    let _ada_ws = seated(addr, &ada, sid, stage).await;
    let res = voice(
        &mut ada,
        sid,
        "move",
        json!({"user_id": cara.user_id(), "channel_id": stage}),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    until(&mut cara_ws, |f| f["op"] == "vr").await;
    ticket(&mut cara, stage).await;
    let joined = try_join(&mut cara_ws, &cara, sid, stage).await;
    assert_eq!(joined["t"], "j", "{joined}");

    // With `moderate_members` a member passes it by themselves.
    send(
        &mut cara_ws,
        json!({"op": "sig", "t": "l", "s": sid, "c": stage}),
    )
    .await;
    let refused = try_join(&mut cara_ws, &cara, sid, stage).await;
    assert_eq!(refused["r"], "channel_full", "{refused}");
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(
                json!({"member_permissions": ["view_channels", "join_voice", "moderate_members"]}),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let joined = try_join(&mut cara_ws, &cara, sid, stage).await;
    assert_eq!(joined["t"], "j", "{joined}");
}
