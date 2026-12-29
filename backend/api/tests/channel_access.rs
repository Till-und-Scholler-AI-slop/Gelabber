//! Channels limited to roles (v0.10, issue #516): `role_ids` on channel
//! create and PATCH, the filtered server detail, and the 404 every lookup
//! gives a member who cannot see the channel. Who writes and who speaks
//! (`send_role_ids`, GEL-92). Single members and the explicit flags
//! (`member_ids`, `limited`, `send_limited`, GEL-99).

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::{AppState, EventKind, publish_channel};
use gelabber_shared::ticket::member_authority_key;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, Ws, connect, send, until};

async fn register(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

/// The owner Ada with Bob (no roles) and Cara (who gets the role) as
/// members. Returns the server id and its first text channel.
struct Team {
    ada: Client,
    bob: Client,
    cara: Client,
    sid: Uuid,
    text: Uuid,
}

async fn team(state: &AppState) -> Team {
    let mut ada = register(state, "ada").await;
    let mut bob = register(state, "bob").await;
    let mut cara = register(state, "cara").await;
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
    Team {
        ada,
        bob,
        cara,
        sid,
        text,
    }
}

async fn role(owner: &mut Client, sid: Uuid, name: &str) -> Uuid {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({"name": name, "color": "green"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body["id"])
}

async fn set_roles(owner: &mut Client, sid: Uuid, user: &str, roles: Value) {
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/members/{user}/roles"),
            Some(json!({"role_ids": roles})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn patch_access(client: &mut Client, channel: Uuid, roles: Value) -> common::Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({"role_ids": roles})),
        )
        .await
}

async fn create_channel(client: &mut Client, sid: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/channels"),
            Some(body),
        )
        .await
}

async fn detail(client: &mut Client, sid: Uuid) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

fn has(list: &Value, wanted: Uuid) -> bool {
    list.as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == wanted.to_string())
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_ids_limit_a_channel_on_create_and_patch(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Moderation").await;
    let s = role(&mut ada, sid, "Stammgäste").await;
    let mut wanted = vec![r.to_string(), s.to_string()];
    wanted.sort();

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "spiele", "kind": "text", "role_ids": [s, r, r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["limited"], true);
    assert_eq!(
        res.body["role_ids"],
        json!(wanted),
        "sorted, duplicates gone"
    );
    let limited = id(&res.body["id"]);

    for body in [
        json!({"name": "offen", "kind": "text"}),
        json!({"name": "auch-offen", "kind": "voice", "role_ids": []}),
    ] {
        let res = create_channel(&mut ada, sid, body).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["limited"], false);
        assert_eq!(res.body["role_ids"], json!([]));
    }

    // A name alone leaves access as it is.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{limited}"),
            Some(json!({"name": "brettspiele"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["limited"], true);
    assert_eq!(res.body["role_ids"], json!(wanted));

    let res = patch_access(&mut ada, limited, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "brettspiele");
    assert_eq!(res.body["limited"], true);
    assert_eq!(res.body["role_ids"], json!([r]));

    let res = patch_access(&mut ada, limited, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["limited"], false);
    assert_eq!(res.body["role_ids"], json!([]));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM channel_roles WHERE channel_id = $1")
        .bind(limited)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);

    // Unknown, malformed and foreign role ids.
    let other = ada
        .send(Method::POST, "/api/servers", Some(json!({"name": "Other"})))
        .await;
    let foreign = role(&mut ada, id(&other.body["id"]), "Fremd").await;
    for bad in [
        json!([Uuid::new_v4()]),
        json!(["nope"]),
        json!([r, foreign]),
    ] {
        let res = patch_access(&mut ada, limited, bad.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"]["role_ids"], "invalid", "{}", res.body);
        let res = create_channel(
            &mut ada,
            sid,
            json!({"name": "neu", "kind": "text", "role_ids": bad}),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"]["role_ids"], "invalid", "{}", res.body);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE name = 'neu'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "a rejected create leaves no channel");

    // manage_channels, as for the other channel fields.
    let res = patch_access(&mut bob, limited, json!([r])).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = create_channel(
        &mut bob,
        sid,
        json!({"name": "neu", "kind": "text", "role_ids": [r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
}

async fn category(owner: &mut Client, sid: Uuid, name: &str) -> Uuid {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/categories"),
            Some(json!({"name": name})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body["id"])
}

async fn channel_in(
    owner: &mut Client,
    sid: Uuid,
    name: &str,
    category: Uuid,
    roles: Value,
) -> Uuid {
    let res = create_channel(
        owner,
        sid,
        json!({"name": name, "kind": "text", "category_id": category, "role_ids": roles}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body["id"])
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_detail_leaves_out_hidden_channels_and_their_categories(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let secret = category(&mut ada, sid, "Geheim").await;
    let mixed = category(&mut ada, sid, "Gemischt").await;
    let empty = category(&mut ada, sid, "Leer").await;
    let hidden = channel_in(&mut ada, sid, "geheim", secret, json!([r])).await;
    let hidden_mixed = channel_in(&mut ada, sid, "intern", mixed, json!([r])).await;
    let open_mixed = channel_in(&mut ada, sid, "offen", mixed, json!([])).await;

    let seen = detail(&mut bob, sid).await;
    assert!(!has(&seen["channels"], hidden));
    assert!(!has(&seen["channels"], hidden_mixed));
    assert!(has(&seen["channels"], open_mixed));
    assert!(has(&seen["channels"], text));
    assert!(!has(&seen["categories"], secret), "all its channels hidden");
    assert!(has(&seen["categories"], mixed), "one channel still visible");
    assert!(has(&seen["categories"], empty), "empty categories stay");

    for client in [&mut ada, &mut cara] {
        let seen = detail(client, sid).await;
        for channel in [hidden, hidden_mixed, open_mixed, text] {
            assert!(has(&seen["channels"], channel));
        }
        for category in [secret, mixed, empty] {
            assert!(has(&seen["categories"], category));
        }
    }

    // Deleting the role leaves the channel to the owner alone.
    let res = ada
        .send(Method::DELETE, &format!("/api/roles/{r}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let seen = detail(&mut cara, sid).await;
    assert!(!has(&seen["channels"], hidden));
    assert!(!has(&seen["categories"], secret));
    let seen = detail(&mut ada, sid).await;
    let kept = seen["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["id"] == hidden.to_string())
        .expect("the owner still sees it");
    assert_eq!(kept["limited"], true);
    assert_eq!(kept["role_ids"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_hidden_channel_is_not_found_everywhere(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        text,
        ..
    } = team(&state).await;
    // Bob may manage channels and messages, but that does not reveal them.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": [
                "view_channels", "send_messages", "send_files", "join_voice", "go_live",
                "manage_channels", "manage_messages",
            ]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{text}/messages"),
            Some(json!({"content": "geheim"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let message = id(&res.body["id"]);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{text}/attachments"),
            Some(json!({"filename": "a.png", "content_type": "image/png", "size": 16})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let attachment = id(&res.body["id"]);
    sqlx::query("UPDATE attachments SET message_id = $2 WHERE id = $1")
        .bind(attachment)
        .bind(message)
        .execute(&pool)
        .await
        .unwrap();
    let voice = create_channel(&mut ada, sid, json!({"name": "Raum", "kind": "voice"})).await;
    let voice = id(&voice.body["id"]);

    let r = role(&mut ada, sid, "Stammgäste").await;
    for channel in [text, voice] {
        let res = patch_access(&mut ada, channel, json!([r])).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }

    let requests: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, format!("/api/channels/{text}/messages"), None),
        (
            Method::POST,
            format!("/api/channels/{text}/messages"),
            Some(json!({"content": "hallo"})),
        ),
        (
            Method::PATCH,
            format!("/api/messages/{message}"),
            Some(json!({"content": "anders"})),
        ),
        (Method::DELETE, format!("/api/messages/{message}"), None),
        (
            Method::PUT,
            format!("/api/messages/{message}/reactions/%F0%9F%98%80"),
            None,
        ),
        (
            Method::POST,
            format!("/api/channels/{text}/attachments"),
            Some(json!({"filename": "b.png", "content_type": "image/png", "size": 16})),
        ),
        (Method::GET, format!("/api/attachments/{attachment}"), None),
        (
            Method::GET,
            format!("/api/channels/{text}/messages/search?q=geheim"),
            None,
        ),
        (
            Method::GET,
            format!("/api/channels/{text}/messages/{message}/context"),
            None,
        ),
        (
            Method::PUT,
            format!("/api/channels/{text}/read"),
            Some(json!({})),
        ),
        (
            Method::PUT,
            format!("/api/channels/{text}/notification-settings"),
            Some(json!({"level": "none"})),
        ),
        (
            Method::PATCH,
            format!("/api/channels/{text}"),
            Some(json!({"name": "offen"})),
        ),
        (
            Method::PATCH,
            format!("/api/channels/{text}"),
            Some(json!({"role_ids": []})),
        ),
        (Method::DELETE, format!("/api/channels/{voice}"), None),
        (
            Method::POST,
            format!("/api/channels/{voice}/media-ticket"),
            None,
        ),
    ];
    for (method, path, body) in &requests {
        let res = bob.send(method.clone(), path, body.clone()).await;
        assert_eq!(
            res.status,
            StatusCode::NOT_FOUND,
            "{method} {path}: {}",
            res.body
        );
        assert_eq!(res.body["error"], "not_found", "{method} {path}");
    }

    // The owner still reads it; a member given the role does at once.
    let res = ada
        .send(Method::GET, &format!("/api/channels/{text}/messages"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    set_roles(&mut ada, sid, bob.user_id(), json!([r])).await;
    let res = bob
        .send(Method::GET, &format!("/api/channels/{text}/messages"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// An upload started before the channel was limited cannot finish, and its
/// pending file cannot be fetched.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_pending_upload_stops_once_the_channel_is_limited(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        text,
        ..
    } = team(&state).await;
    let png = b"\x89PNG\r\n\x1a\n0123456789abcdef".to_vec();
    let signed = bob
        .send(
            Method::POST,
            &format!("/api/channels/{text}/attachments"),
            Some(json!({"filename": "a.png", "content_type": "image/png", "size": png.len()})),
        )
        .await;
    assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
    let attachment = id(&signed.body["id"]);

    let r = role(&mut ada, sid, "Stammgäste").await;
    let res = patch_access(&mut ada, text, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let (status, body) = bob.put_upload(&signed.body, png, |_| {}).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let res = bob
        .send(Method::GET, &format!("/api/attachments/{attachment}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// `@here` reaches only the online members who see the channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn here_reaches_only_members_who_see_the_channel(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        bob,
        cara,
        sid,
        text,
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let res = patch_access(&mut ada, text, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Bob and Cara are both online.
    let mut watch = connect(addr, &ada).await;
    send(&mut watch, json!({"op": "s", "s": sid})).await;
    until(&mut watch, |f| f["op"] == "ok").await;
    let mut online = Vec::new();
    for client in [&bob, &cara] {
        let mut ws = connect(addr, client).await;
        send(&mut ws, json!({"op": "s", "s": sid})).await;
        until(&mut ws, |f| f["op"] == "ok").await;
        let user = client.user_id().to_owned();
        until(&mut watch, |f| {
            f["op"] == "p" && f["u"] == user.as_str() && f["st"] == "o"
        })
        .await;
        online.push(ws);
    }

    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{text}/messages"),
            Some(json!({"content": "@here Essen"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["mentions"], json!([cara.user_id()]));
}

/// No `e` frame for `channel` arrives within a second.
async fn quiet(ws: &mut Ws, channel: Uuid) {
    let got = ws::within(ws, Duration::from_secs(1), |f| {
        f["op"] == "e" && f["c"] == channel.to_string()
    })
    .await;
    assert_eq!(got, None, "event in a hidden channel");
}

async fn subscribe(ws: &mut Ws, sid: Uuid, cid: Uuid) {
    send(ws, json!({"op": "s", "s": sid, "c": cid})).await;
    until(ws, |f| f["op"] == "ok" && f["c"] == cid.to_string()).await;
}

async fn not_found(ws: &mut Ws, frame: Value, cid: Uuid) {
    send(ws, frame).await;
    let err = until(ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "not_found", "{err}");
    assert_eq!(err["c"], cid.to_string(), "{err}");
}

async fn redis_get(key: String) -> Option<String> {
    let mut redis = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    redis::cmd("GET")
        .arg(key)
        .query_async(&mut redis)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_socket_loses_a_channel_once_it_is_limited(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        mut bob,
        sid,
        text,
        ..
    } = team(&state).await;
    let voice = create_channel(&mut ada, sid, json!({"name": "Raum", "kind": "voice"})).await;
    let voice = id(&voice.body["id"]);
    let r = role(&mut ada, sid, "Stammgäste").await;

    let mut ws = connect(addr, &bob).await;
    subscribe(&mut ws, sid, text).await;
    send(
        &mut ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": voice}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "j").await;
    let ticket = bob
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    let key = member_authority_key(sid, bob.user_id().parse().unwrap());
    let generation = redis_get(key.clone()).await;
    assert!(generation.is_some());

    // Limiting the voice room he sits in cuts the seat and the authority.
    let res = patch_access(&mut ada, voice, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(redis_get(key).await, generation);

    // Limiting the text channel stops its events.
    let res = patch_access(&mut ada, text, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    publish_channel(&state, sid, text, EventKind::C, Some(Uuid::new_v4()), None)
        .await
        .unwrap();
    quiet(&mut ws, text).await;

    not_found(&mut ws, json!({"op": "s", "s": sid, "c": text}), text).await;
    not_found(
        &mut ws,
        json!({"op": "y", "s": sid, "c": text, "on": true}),
        text,
    )
    .await;
    not_found(
        &mut ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": voice}),
        voice,
    )
    .await;

    // Given the role, the same socket gets the channel back.
    set_roles(&mut ada, sid, bob.user_id(), json!([r])).await;
    subscribe(&mut ws, sid, text).await;
    publish_channel(&state, sid, text, EventKind::C, Some(Uuid::new_v4()), None)
        .await
        .unwrap();
    until(&mut ws, |f| f["op"] == "e" && f["c"] == text.to_string()).await;
}

/// Media checks a ticket and a connection by authority alone, not by the
/// gateway seat: losing sight of a voice room rotates the member authority
/// even for a member who holds a ticket there without sitting in the room.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_a_voice_room_voids_an_unused_ticket(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    let voice = create_channel(
        &mut ada,
        sid,
        json!({"name": "Raum", "kind": "voice", "role_ids": [r]}),
    )
    .await;
    assert_eq!(voice.status, StatusCode::CREATED, "{}", voice.body);
    let voice = id(&voice.body["id"]);
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let ticket = cara
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    let raw = redis_get(gelabber_shared::ticket::redis_key(
        ticket.body["ticket"].as_str().unwrap(),
    ))
    .await
    .expect("ticket in Redis");
    let claim: Value = serde_json::from_str(&raw).unwrap();
    let minted = claim["auth"]["member"].as_str().unwrap().to_owned();
    let key = member_authority_key(sid, cara.user_id().parse().unwrap());
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        Some(minted.as_str())
    );

    // Not seated on the gateway, yet the old ticket stops matching.
    set_roles(&mut ada, sid, cara.user_id(), json!([])).await;
    let now = redis_get(key).await;
    assert!(now.is_some());
    assert_ne!(now.as_deref(), Some(minted.as_str()));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unread_and_read_all_skip_a_hidden_channel(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{text}/messages"),
            Some(json!({"content": "@everyone Essen"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let unread_row = |rows: &Value| {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["channel_id"] == text.to_string())
            .cloned()
    };
    let rows = bob.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(rows.status, StatusCode::OK, "{}", rows.body);
    assert_eq!(unread_row(&rows.body).unwrap()["mention_count"], 1);

    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let res = patch_access(&mut ada, text, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Bob no longer counts it, not even the @everyone; Cara still does.
    let rows = bob.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(rows.status, StatusCode::OK, "{}", rows.body);
    assert!(unread_row(&rows.body).is_none(), "{}", rows.body);
    let rows = cara.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(unread_row(&rows.body).unwrap()["mention_count"], 1);

    // Reading everything writes no position for the hidden channel.
    for (path, body) in [
        ("/api/messages/read-all".to_owned(), Some(json!({}))),
        (format!("/api/servers/{sid}/read"), None),
    ] {
        let res = bob.send(Method::PUT, &path, body).await;
        assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
        assert_eq!(res.body, json!([]), "{path}");
    }
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM channel_read_state WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(text)
    .bind(bob.user_id().parse::<Uuid>().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0);
}

fn seated(frame: &Value, user: &str) -> bool {
    frame["snap"]
        .as_array()
        .unwrap()
        .iter()
        .any(|seat| seat["u"] == user)
}

/// Mutes (or unmutes) `marker` in the open `room` after the action under
/// test and reads `watcher` up to that mute: it comes after anything the
/// action sent. A roster pass writes into the socket before it returns, and
/// signals reach it through the one Redis subscription in publish order.
/// Returns what came before the marker.
async fn before_marker(
    watcher: &mut Ws,
    marker: &mut Ws,
    marker_user: &str,
    sid: Uuid,
    room: Uuid,
    on: bool,
) -> Vec<Value> {
    send(
        marker,
        json!({"op": "sig", "t": "m", "s": sid, "c": room, "on": on}),
    )
    .await;
    let (_, before) = ws::until_skipping(watcher, |f| {
        f["op"] == "sig" && f["t"] == "m" && f["u"] == marker_user && f["on"] == on
    })
    .await;
    before
}

async fn join_voice(addr: std::net::SocketAddr, client: &Client, sid: Uuid, room: Uuid) -> Ws {
    let mut ws = connect(addr, client).await;
    send(&mut ws, json!({"op": "sig", "t": "j", "s": sid, "c": room})).await;
    until(&mut ws, |f| {
        f["op"] == "sig" && f["t"] == "j" && f["u"] == client.user_id()
    })
    .await;
    ws
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_voice_roster_leaves_out_hidden_rooms(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        bob,
        cara,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let hidden = create_channel(
        &mut ada,
        sid,
        json!({"name": "Hinterzimmer", "kind": "voice", "role_ids": [r]}),
    )
    .await;
    assert_eq!(hidden.status, StatusCode::CREATED, "{}", hidden.body);
    let hidden = id(&hidden.body["id"]);
    let lobby = create_channel(&mut ada, sid, json!({"name": "Lobby", "kind": "voice"})).await;
    let lobby = id(&lobby.body["id"]);
    let mut cara_seat = join_voice(addr, &cara, sid, hidden).await;
    let mut ada_seat = join_voice(addr, &ada, sid, lobby).await;

    // The subscribe snapshot shows the open room, not the hidden one.
    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({"op": "s", "s": sid})).await;
    let snap = until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    assert!(seated(&snap, ada.user_id()), "{snap}");
    assert!(!seated(&snap, cara.user_id()), "{snap}");

    let call_in = |frame: &Value, room: Uuid| {
        let calls = frame["calls"].as_array().unwrap();
        calls.iter().any(|call| call["c"] == json!(room))
    };
    assert!(call_in(&snap, lobby) && !call_in(&snap, hidden), "{snap}");

    // Neither a roster pass nor Cara's signaling tell Bob about her, nor
    // does the status she sets there (GEL-162).
    let cara_id = cara.user_id().to_owned();
    send(
        &mut cara_seat,
        json!({"op": "vst", "s": sid, "c": hidden, "text": "Geheim"}),
    )
    .await;
    until(&mut cara_seat, |f| f["op"] == "vst").await;
    state.gateway.refresh_rosters().await;
    let before = before_marker(&mut ws, &mut ada_seat, ada.user_id(), sid, lobby, true).await;
    assert!(
        !before.iter().any(|f| f["op"] == "vst"
            || f["op"] == "sig"
                && (f["u"] == cara_id.as_str()
                    || (f["t"] == "r" && (seated(f, &cara_id) || call_in(f, hidden))))),
        "hidden seat leaked: {before:?}"
    );

    // The marker's mute changed what Bob sees: one roster pass shows it.
    state.gateway.refresh_rosters().await;
    until(&mut ws, |f| {
        f["op"] == "sig"
            && f["t"] == "r"
            && f["snap"]
                .as_array()
                .unwrap()
                .iter()
                .any(|seat| seat["u"] == ada.user_id() && seat["m"] == true)
    })
    .await;

    // Cara mutes in the hidden room: Bob's filtered roster is unchanged, so
    // no roster frame tells him something happened there.
    send(
        &mut cara_seat,
        json!({"op": "sig", "t": "m", "s": sid, "c": hidden, "on": true}),
    )
    .await;
    until(&mut cara_seat, |f| f["op"] == "sig" && f["t"] == "m").await;
    state.gateway.refresh_rosters().await;
    let before = before_marker(&mut ws, &mut ada_seat, ada.user_id(), sid, lobby, false).await;
    assert!(
        !before.iter().any(|f| f["op"] == "sig" && f["t"] == "r"),
        "roster for a hidden change: {before:?}"
    );

    // Given the role, Bob's next roster shows Cara without a reconnect.
    set_roles(&mut ada, sid, bob.user_id(), json!([r])).await;
    let roster = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            state.gateway.refresh_rosters().await;
            let got = tokio::time::timeout(
                Duration::from_millis(300),
                until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r"),
            )
            .await;
            if let Ok(frame) = got
                && seated(&frame, &cara_id)
            {
                return frame;
            }
        }
    })
    .await
    .expect("a roster with the room");
    assert!(seated(&roster, ada.user_id()), "{roster}");
}

/// The claim of a media ticket for `room`, read back from Redis.
async fn ticket_claim(client: &mut Client, room: Uuid) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{room}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ticket = res.body["ticket"].as_str().unwrap();
    let raw = redis_get(gelabber_shared::ticket::redis_key(ticket))
        .await
        .expect("ticket in Redis");
    serde_json::from_str(&raw).unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn go_live_through_a_role_reaches_the_ticket_and_the_gateway(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        mut bob,
        sid,
        ..
    } = team(&state).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": ["view_channels", "join_voice", "send_messages"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let room = create_channel(&mut ada, sid, json!({"name": "Raum", "kind": "voice"})).await;
    let room = id(&room.body["id"]);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({"name": "Streamer", "color": "pink", "permissions": ["go_live"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let streamer = id(&res.body["id"]);

    let mut ws = join_voice(addr, &bob, sid, room).await;
    let live = json!({"op": "sig", "t": "p", "s": sid, "c": room, "k": "s"});
    assert_eq!(ticket_claim(&mut bob, room).await["g"], false);
    send(&mut ws, live.clone()).await;
    let denied = until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(denied["e"], "forbidden", "{denied}");

    // The role's go_live adds to the base role: ticket and gateway agree.
    set_roles(&mut ada, sid, bob.user_id(), json!([streamer])).await;
    assert_eq!(ticket_claim(&mut bob, room).await["g"], true);
    send(&mut ws, live).await;
    let screen = until(&mut ws, |f| {
        f["op"] == "err" || (f["op"] == "sig" && f["t"] == "p" && f["k"] == "s")
    })
    .await;
    assert_eq!(screen["op"], "sig", "{screen}");
}

/// What publishing `kind` answers: the echoed `sig p`, or the error.
async fn publish_track(ws: &mut Ws, sid: Uuid, room: Uuid, kind: &str) -> Value {
    send(
        ws,
        json!({"op": "sig", "t": "p", "s": sid, "c": room, "k": kind}),
    )
    .await;
    until(ws, |f| {
        f["op"] == "err" || (f["op"] == "sig" && f["t"] == "p" && f["k"] == kind)
    })
    .await
}

/// GEL-84: a member without `speak` and `camera` joins and listens; a role
/// adds each, and the ticket and the gateway agree.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn speak_and_camera_through_roles_reach_the_ticket_and_the_gateway(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        mut bob,
        sid,
        ..
    } = team(&state).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": ["view_channels", "join_voice", "send_messages"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let room = create_channel(&mut ada, sid, json!({"name": "Raum", "kind": "voice"})).await;
    let room = id(&room.body["id"]);
    let mut grant = async |name: &str, flag: &str| {
        let res = ada
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/roles"),
                Some(json!({"name": name, "color": "pink", "permissions": [flag]})),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        id(&res.body["id"])
    };
    let speaker = grant("Sprecher", "speak").await;
    let camera = grant("Kamera", "camera").await;

    let mut ws = join_voice(addr, &bob, sid, room).await;
    let claim = ticket_claim(&mut bob, room).await;
    assert_eq!((&claim["a"], &claim["v"]), (&json!(false), &json!(false)));
    for kind in ["a", "v"] {
        let denied = publish_track(&mut ws, sid, room, kind).await;
        assert_eq!(denied["e"], "forbidden", "{kind}: {denied}");
    }

    set_roles(&mut ada, sid, bob.user_id(), json!([speaker])).await;
    let claim = ticket_claim(&mut bob, room).await;
    assert_eq!((&claim["a"], &claim["v"]), (&json!(true), &json!(false)));
    let mic = publish_track(&mut ws, sid, room, "a").await;
    assert_eq!(mic["op"], "sig", "{mic}");
    let denied = publish_track(&mut ws, sid, room, "v").await;
    assert_eq!(denied["e"], "forbidden", "{denied}");

    set_roles(&mut ada, sid, bob.user_id(), json!([speaker, camera])).await;
    let claim = ticket_claim(&mut bob, room).await;
    assert_eq!((&claim["a"], &claim["v"]), (&json!(true), &json!(true)));
    let video = publish_track(&mut ws, sid, room, "v").await;
    assert_eq!(video["op"], "sig", "{video}");
}

/// Watching a Live goes through the same room check as every voice signal:
/// a hidden room is not found, and whom someone in it watches stays there.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn watching_in_a_hidden_room_is_not_found_and_does_not_leak(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        bob,
        cara,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let hidden = create_channel(
        &mut ada,
        sid,
        json!({"name": "Hinterzimmer", "kind": "voice", "role_ids": [r]}),
    )
    .await;
    assert_eq!(hidden.status, StatusCode::CREATED, "{}", hidden.body);
    let hidden = id(&hidden.body["id"]);
    let lobby = create_channel(&mut ada, sid, json!({"name": "Lobby", "kind": "voice"})).await;
    let lobby = id(&lobby.body["id"]);
    let mut ada_seat = join_voice(addr, &ada, sid, lobby).await;

    let mut bob_ws = connect(addr, &bob).await;
    send(&mut bob_ws, json!({"op": "s", "s": sid})).await;
    until(&mut bob_ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    let watch = |owner: &str| json!({"op": "sig", "t": "w", "s": sid, "c": hidden, "o": owner, "k": "s", "on": true});
    not_found(&mut bob_ws, watch(ada.user_id()), hidden).await;

    let mut cara_seat = join_voice(addr, &cara, sid, hidden).await;
    send(&mut cara_seat, watch(ada.user_id())).await;
    let set = until(&mut cara_seat, |f| f["op"] == "sig" && f["t"] == "w").await;
    assert_eq!(set["w"], json!([ada.user_id()]), "{set}");
    let cara_id = cara.user_id().to_owned();
    let before = before_marker(&mut bob_ws, &mut ada_seat, ada.user_id(), sid, lobby, true).await;
    assert!(
        !before
            .iter()
            .any(|f| f["op"] == "sig" && f["u"] == cara_id.as_str()),
        "hidden watch leaked: {before:?}"
    );
}

/// Every change to a category or channel reaches a member's socket as one
/// `{"k": "a"}` on the server topic (GEL-278), also when it changes no
/// access; a deleted channel names itself. A request that changes nothing
/// sends nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn category_and_channel_changes_reach_members_once(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada, bob, sid, ..
    } = team(&state).await;
    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({"op": "s", "s": sid})).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    let changed = || vec![json!({"k": "a"})];

    let cat = category(&mut ada, sid, "Spiele").await;
    assert_eq!(ws::server_deltas(&state, &mut ws, sid).await, changed());

    let rename = |name: &str| json!({"name": name});
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(rename("Brettspiele")),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(ws::server_deltas(&state, &mut ws, sid).await, changed());
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(rename("Brettspiele")),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        ws::server_deltas(&state, &mut ws, sid).await,
        Vec::<Value>::new()
    );

    let res = create_channel(&mut ada, sid, json!({"name": "schach", "kind": "text"})).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let chess = id(&res.body["id"]);
    assert_eq!(ws::server_deltas(&state, &mut ws, sid).await, changed());

    for body in [
        json!({"name": "dame"}),
        json!({"category_id": cat}),
        // Access and name together: still one event.
        json!({"name": "muehle", "role_ids": []}),
        // Who writes (GEL-92) is access too.
        json!({"send_role_ids": []}),
    ] {
        let res = ada
            .send(Method::PATCH, &format!("/api/channels/{chess}"), Some(body))
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(ws::server_deltas(&state, &mut ws, sid).await, changed());
    }
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{chess}"),
            Some(json!({"name": "muehle"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        ws::server_deltas(&state, &mut ws, sid).await,
        Vec::<Value>::new()
    );

    let res = ada
        .send(Method::DELETE, &format!("/api/categories/{cat}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(ws::server_deltas(&state, &mut ws, sid).await, changed());

    let res = ada
        .send(Method::DELETE, &format!("/api/channels/{chess}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        ws::server_deltas(&state, &mut ws, sid).await,
        vec![json!({"k": "a", "channel_deleted": chess})]
    );
}

/// A role with `administrator` (GEL-319) sees every channel: one limited to
/// another role, one created limited afterwards, and the mentions in them.
/// Taking the flag away hides them again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_administrator_sees_every_channel(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
        text,
    } = team(&state).await;
    let regulars = role(&mut ada, sid, "Stammgäste").await;
    let res = patch_access(&mut ada, text, json!([regulars])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let admins = role(&mut ada, sid, "Admins").await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/roles/{admins}"),
            Some(json!({"permissions": ["administrator"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    set_roles(&mut ada, sid, bob.user_id(), json!([admins])).await;

    assert!(has(&detail(&mut bob, sid).await["channels"], text));
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{text}/messages"),
            Some(json!({"content": "hallo"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "Raum", "kind": "voice", "role_ids": [regulars]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let voice = id(&res.body["id"]);
    assert!(has(&detail(&mut bob, sid).await["channels"], voice));
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let (b, c) = (bob.user_id().to_owned(), cara.user_id().to_owned());
    let res = ada
        .send(
            Method::POST,
            &format!("/api/channels/{text}/messages"),
            Some(json!({"content": format!("<@{b}> <@{c}>")})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["mentions"], json!([b]), "Cara does not see it");

    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/roles/{admins}"),
            Some(json!({"permissions": []})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let channels = detail(&mut bob, sid).await["channels"].clone();
    assert!(!has(&channels, text) && !has(&channels, voice));
    let res = bob
        .send(Method::GET, &format!("/api/channels/{text}/messages"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

async fn patch_talk(client: &mut Client, channel: Uuid, roles: Value) -> common::Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({"send_role_ids": roles})),
        )
        .await
}

/// The channel `cid` as the server detail shows it to `client`.
async fn channel_of(client: &mut Client, sid: Uuid, cid: Uuid) -> Value {
    detail(client, sid).await["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["id"] == cid.to_string())
        .expect("the channel in the detail")
        .clone()
}

/// GEL-92: `send_role_ids` sets who writes or speaks, with the semantics of
/// `role_ids` and apart from them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_role_ids_limit_who_talks_on_create_and_patch(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        text,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Moderation").await;
    let s = role(&mut ada, sid, "Stammgäste").await;
    let mut wanted = vec![r.to_string(), s.to_string()];
    wanted.sort();

    let fresh = channel_of(&mut bob, sid, text).await;
    assert_eq!(
        (&fresh["send_limited"], &fresh["send_role_ids"]),
        (&json!(false), &json!([]))
    );

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "ansagen", "kind": "text", "send_role_ids": [s, r, r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["send_limited"], true);
    assert_eq!(
        res.body["send_role_ids"],
        json!(wanted),
        "sorted, duplicates gone"
    );
    assert_eq!(res.body["limited"], false, "everyone still sees it");
    assert_eq!(res.body["role_ids"], json!([]));
    let news = id(&res.body["id"]);
    assert_eq!(
        channel_of(&mut bob, sid, news).await,
        res.body,
        "the detail agrees"
    );

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "Bühne", "kind": "voice", "role_ids": [r], "send_role_ids": []}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(
        (&res.body["limited"], &res.body["send_limited"]),
        (&json!(true), &json!(false))
    );

    // A name or the other list leaves who writes as it is.
    for body in [json!({"name": "news"}), json!({"role_ids": [s]})] {
        let res = ada
            .send(
                Method::PATCH,
                &format!("/api/channels/{news}"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{body}: {}", res.body);
        assert_eq!(res.body["send_limited"], true, "{body}");
        assert_eq!(res.body["send_role_ids"], json!(wanted), "{body}");
    }

    let res = patch_talk(&mut ada, news, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["send_role_ids"], json!([r]));
    assert_eq!(res.body["role_ids"], json!([s]), "sight is apart");

    let res = patch_talk(&mut ada, news, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["send_limited"], &res.body["send_role_ids"]),
        (&json!(false), &json!([]))
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM channel_send_roles WHERE channel_id = $1")
            .bind(news)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);

    // Unknown, malformed and foreign role ids, under their own field.
    let other = ada
        .send(Method::POST, "/api/servers", Some(json!({"name": "Other"})))
        .await;
    let foreign = role(&mut ada, id(&other.body["id"]), "Fremd").await;
    for bad in [
        json!([Uuid::new_v4()]),
        json!(["nope"]),
        json!([r, foreign]),
    ] {
        let res = patch_talk(&mut ada, news, bad.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(
            res.body["fields"]["send_role_ids"], "invalid",
            "{}",
            res.body
        );
        let res = create_channel(
            &mut ada,
            sid,
            json!({"name": "neu", "kind": "text", "send_role_ids": bad}),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(
            res.body["fields"]["send_role_ids"], "invalid",
            "{}",
            res.body
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE name = 'neu'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "a rejected create leaves no channel");

    let res = patch_access(&mut ada, news, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = patch_talk(&mut bob, news, json!([r])).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);

    // Deleting its last role leaves it limited, to the owner and administrators.
    let res = patch_talk(&mut ada, news, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(Method::DELETE, &format!("/api/roles/{r}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let kept = channel_of(&mut bob, sid, news).await;
    assert_eq!(
        (&kept["send_limited"], &kept["send_role_ids"]),
        (&json!(true), &json!([]))
    );
}

async fn post(client: &mut Client, channel: Uuid, content: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await
}

/// GEL-92: in a text channel limited to roles for writing, only the owner,
/// administrators and holders of one of them post and edit; everyone who
/// sees it still reads and reacts. A voice channel's list is who speaks and
/// leaves its chat alone, and `send_messages` still applies.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_writes_limits_messages_in_a_text_channel(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    let r = role(&mut ada, sid, "Redaktion").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let res = post(&mut bob, text, "vorher").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let earlier = id(&res.body["id"]);
    let res = patch_talk(&mut ada, text, json!([r])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = post(&mut bob, text, "hallo").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    assert_eq!(
        res.body["message"],
        "Only some roles can write in this channel."
    );
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/messages/{earlier}"),
            Some(json!({"content": "anders"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = bob
        .send(
            Method::PUT,
            &format!("/api/messages/{earlier}/reactions/%F0%9F%98%80"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "reacting stays: {}", res.body);
    let res = bob
        .send(Method::GET, &format!("/api/channels/{text}/messages"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    for writer in [&mut cara, &mut ada] {
        let res = post(writer, text, "hallo").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "Bühne", "kind": "voice", "send_role_ids": [r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = post(&mut bob, id(&res.body["id"]), "aus dem Publikum").await;
    assert_eq!(
        res.status,
        StatusCode::CREATED,
        "the voice chat: {}",
        res.body
    );

    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": ["view_channels", "join_voice", "add_reactions"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = post(&mut cara, text, "hallo").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(
        res.body["message"],
        "You need the send_messages permission."
    );

    let admins = role(&mut ada, sid, "Admins").await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/roles/{admins}"),
            Some(json!({"permissions": ["administrator"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    set_roles(&mut ada, sid, bob.user_id(), json!([admins])).await;
    let res = post(&mut bob, text, "als Admin").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

/// GEL-92: in a voice room limited to roles for speaking, everyone who may
/// join still joins and listens; only the owner, administrators and
/// holders of one of the roles get the microphone, from the ticket and the
/// gateway alike. The camera is not the list's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_speaks_limits_the_microphone_in_a_voice_room(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Bühne").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "Bühne", "kind": "voice", "send_role_ids": [r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let room = id(&res.body["id"]);

    let mut ws = join_voice(addr, &bob, sid, room).await;
    let claim = ticket_claim(&mut bob, room).await;
    assert_eq!((&claim["a"], &claim["v"]), (&json!(false), &json!(true)));
    let denied = publish_track(&mut ws, sid, room, "a").await;
    assert_eq!(denied["e"], "forbidden", "{denied}");
    let video = publish_track(&mut ws, sid, room, "v").await;
    assert_eq!(video["op"], "sig", "{video}");

    let mut speaker = join_voice(addr, &cara, sid, room).await;
    assert_eq!(ticket_claim(&mut cara, room).await["a"], true);
    let mic = publish_track(&mut speaker, sid, room, "a").await;
    assert_eq!(mic["op"], "sig", "{mic}");
    assert_eq!(ticket_claim(&mut ada, room).await["a"], true, "the owner");

    // Opened to everyone, Bob speaks too.
    let res = patch_talk(&mut ada, room, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(ticket_claim(&mut bob, room).await["a"], true);
    let mic = publish_track(&mut ws, sid, room, "a").await;
    assert_eq!(mic["op"], "sig", "{mic}");
}

async fn create_category(client: &mut Client, sid: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/categories"),
            Some(body),
        )
        .await
}

async fn apply_access(client: &mut Client, category: Uuid, channels: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/categories/{category}/apply-access"),
            Some(json!({"channel_ids": channels})),
        )
        .await
}

/// Both role lists of a channel or category as the API shows them.
fn lists(item: &Value) -> Value {
    json!([
        item["limited"],
        item["role_ids"],
        item["send_limited"],
        item["send_role_ids"]
    ])
}

/// GEL-95: a category carries both role lists, and a channel created in it
/// starts with each list its body leaves out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_channel_in_a_limited_category_starts_with_its_lists(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Moderation").await;
    let s = role(&mut ada, sid, "Stammgäste").await;

    let res = create_category(&mut ada, sid, json!({"name": "Offen"})).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(lists(&res.body), json!([false, [], false, []]));

    let res = create_category(
        &mut ada,
        sid,
        json!({"name": "Intern", "role_ids": [r], "send_role_ids": [s]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(lists(&res.body), json!([true, [r], true, [s]]));
    let cat = id(&res.body["id"]);

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "neu", "kind": "voice", "category_id": cat}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(
        lists(&res.body),
        json!([true, [r], true, [s]]),
        "both taken"
    );

    // An explicit list wins; `[]` opens it.
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "halb", "kind": "text", "category_id": cat, "role_ids": []}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(lists(&res.body), json!([false, [], true, [s]]));
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "eigen", "kind": "text", "category_id": cat,
               "role_ids": [s], "send_role_ids": []}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(lists(&res.body), json!([true, [s], false, []]));

    // PATCH replaces a list as on a channel; the channels keep theirs.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(json!({"role_ids": []})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "Intern");
    assert_eq!(lists(&res.body), json!([false, [], true, [s]]));
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "danach", "kind": "text", "category_id": cat}),
    )
    .await;
    assert_eq!(lists(&res.body), json!([false, [], true, [s]]));
    let seen = detail(&mut ada, sid).await;
    let first = seen["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["name"] == "neu")
        .unwrap();
    assert_eq!(lists(first), json!([true, [r], true, [s]]));

    // Unknown roles and missing manage_channels, as for channels.
    for field in ["role_ids", "send_role_ids"] {
        let res = create_category(
            &mut ada,
            sid,
            json!({"name": "Falsch", field: [Uuid::new_v4()]}),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"][field], "invalid", "{}", res.body);
        let res = ada
            .send(
                Method::PATCH,
                &format!("/api/categories/{cat}"),
                Some(json!({field: ["nope"]})),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"][field], "invalid", "{}", res.body);
    }
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(json!({"role_ids": [r]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let seen = detail(&mut ada, sid).await;
    let kept = seen["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|category| category["id"] == cat.to_string())
        .unwrap();
    assert_eq!(
        lists(kept),
        json!([false, [], true, [s]]),
        "nothing changed"
    );
}

/// GEL-95: `apply-access` copies the category's lists onto exactly the
/// listed channels, or onto none when one of them is not the caller's to
/// change.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn apply_access_changes_only_the_listed_channels(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({"name": "Kanäle", "color": "blue", "permissions": ["manage_channels"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let manager = id(&res.body["id"]);
    set_roles(&mut ada, sid, cara.user_id(), json!([manager])).await;

    let cat = category(&mut ada, sid, "Spiele").await;
    let other = category(&mut ada, sid, "Anderes").await;
    let first = channel_in(&mut ada, sid, "eins", cat, json!([])).await;
    let second = channel_in(&mut ada, sid, "zwei", cat, json!([])).await;
    let hidden = channel_in(&mut ada, sid, "geheim", cat, json!([r])).await;
    let elsewhere = channel_in(&mut ada, sid, "woanders", other, json!([])).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(json!({"role_ids": [r], "send_role_ids": [r]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let open = json!([false, [], false, []]);
    let unchanged = |seen: &Value| {
        for channel in [first, second] {
            let channel = seen["channels"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["id"] == channel.to_string())
                .unwrap()
                .clone();
            assert_eq!(lists(&channel), open, "{channel}");
        }
    };
    // Another category's channel, one Cara cannot see, one outside the
    // category, an unknown and a malformed id: 422, nothing changes.
    for bad in [
        json!([first, elsewhere]),
        json!([first, hidden]),
        json!([first, text]),
        json!([first, Uuid::new_v4()]),
        json!([first, "nope"]),
    ] {
        let res = apply_access(&mut cara, cat, bad.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"]["channel_ids"], "invalid", "{}", res.body);
        unchanged(&detail(&mut ada, sid).await);
    }
    let res = apply_access(&mut bob, cat, json!([first])).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = apply_access(&mut cara, cat, json!([])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    unchanged(&detail(&mut ada, sid).await);
    assert!(has(&detail(&mut bob, sid).await["channels"], first));

    let res = apply_access(&mut cara, cat, json!([first, first])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        lists(&channel_of(&mut ada, sid, first).await),
        json!([true, [r], true, [r]])
    );
    assert_eq!(lists(&channel_of(&mut ada, sid, second).await), open);
    let seen = detail(&mut bob, sid).await;
    assert!(!has(&seen["channels"], first), "Bob lost sight of it");
    assert!(has(&seen["channels"], second));
}

/// GEL-95: channels never follow their category by themselves. Moving one
/// in keeps its lists, and deleting the category leaves them as they are.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moving_into_or_deleting_a_limited_category_keeps_channel_access(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada, sid, text, ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    let res = create_category(
        &mut ada,
        sid,
        json!({"name": "Intern", "role_ids": [r], "send_role_ids": [r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["limited"], true);
    let cat = id(&res.body["id"]);

    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{text}"),
            Some(json!({"category_id": cat})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["category_id"], cat.to_string());
    assert_eq!(
        lists(&res.body),
        json!([false, [], false, []]),
        "still open"
    );

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "intern", "kind": "text", "category_id": cat}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let inherited = id(&res.body["id"]);

    let res = ada
        .send(Method::DELETE, &format!("/api/categories/{cat}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let kept = channel_of(&mut ada, sid, inherited).await;
    assert_eq!(kept["category_id"], Value::Null);
    assert_eq!(lists(&kept), json!([true, [r], true, [r]]));
    let open = channel_of(&mut ada, sid, text).await;
    assert_eq!(lists(&open), json!([false, [], false, []]));
    let rows: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM category_roles WHERE category_id = $1) \
              + (SELECT count(*) FROM category_send_roles WHERE category_id = $1)",
    )
    .bind(cat)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 0, "the category's own rows go with it");
}

/// GEL-95: a limited category without a channel the member sees is hidden
/// from members without its role. Deleting the role leaves it limited, to
/// the owner alone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_limited_category_hides_from_members_without_its_role(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    set_roles(&mut ada, sid, cara.user_id(), json!([r])).await;
    let limited = |name: &str| json!({"name": name, "role_ids": [r]});
    let res = create_category(&mut ada, sid, limited("Leer")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let empty = id(&res.body["id"]);
    let res = create_category(&mut ada, sid, limited("Mit offenem Kanal")).await;
    let with_open = id(&res.body["id"]);
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "offen", "kind": "text", "category_id": with_open, "role_ids": []}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let open = id(&res.body["id"]);

    let seen = detail(&mut bob, sid).await;
    assert!(!has(&seen["categories"], empty), "limited and empty");
    assert!(
        has(&seen["categories"], with_open),
        "holds a channel he sees"
    );
    assert!(has(&seen["channels"], open));
    for client in [&mut ada, &mut cara] {
        let seen = detail(client, sid).await;
        assert!(has(&seen["categories"], empty));
        assert!(has(&seen["categories"], with_open));
    }

    let res = ada
        .send(Method::DELETE, &format!("/api/roles/{r}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let seen = detail(&mut cara, sid).await;
    assert!(!has(&seen["categories"], empty));
    let seen = detail(&mut ada, sid).await;
    let kept = seen["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|category| category["id"] == empty.to_string())
        .expect("the owner still sees it");
    assert_eq!(lists(kept), json!([true, [], false, []]));
}

async fn patch(client: &mut Client, channel: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(body),
        )
        .await
}

async fn read(client: &mut Client, channel: Uuid) -> StatusCode {
    client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await
        .status
}

/// Gives `client` a role with `administrator`.
async fn make_admin(owner: &mut Client, sid: Uuid, client: &Client) {
    let admins = role(owner, sid, "Admins").await;
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{admins}"),
            Some(json!({"permissions": ["administrator"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    set_roles(owner, sid, client.user_id(), json!([admins])).await;
}

/// GEL-99: a limited channel opened to a single member is theirs to see,
/// on create and on PATCH, and nobody else's who holds none of its roles.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_single_member_sees_a_limited_channel(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let cara_id: Uuid = cara.user_id().parse().unwrap();

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "geheim", "kind": "text", "limited": true, "role_ids": [],
               "member_ids": [bob_id, bob_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["limited"], true);
    assert_eq!(res.body["member_ids"], json!([bob_id]), "duplicates gone");
    let secret = id(&res.body["id"]);

    assert_eq!(
        channel_of(&mut bob, sid, secret).await["member_ids"],
        json!([bob_id])
    );
    assert_eq!(read(&mut bob, secret).await, StatusCode::OK);
    assert!(!has(&detail(&mut cara, sid).await["channels"], secret));
    assert_eq!(read(&mut cara, secret).await, StatusCode::NOT_FOUND);

    let res = patch(
        &mut ada,
        secret,
        json!({"limited": true, "role_ids": [], "member_ids": [cara_id, bob_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut both = vec![bob_id.to_string(), cara_id.to_string()];
    both.sort();
    assert_eq!(res.body["member_ids"], json!(both), "sorted by user id");
    assert_eq!(read(&mut cara, secret).await, StatusCode::OK);

    let res = patch(
        &mut ada,
        secret,
        json!({"limited": true, "role_ids": [], "member_ids": [cara_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(read(&mut bob, secret).await, StatusCode::NOT_FOUND);
    assert!(!has(&detail(&mut bob, sid).await["channels"], secret));
}

/// GEL-99: leaving drops a single member's access for good; joining again
/// does not bring it back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_single_member_loses_the_channel_on_leave_and_a_rejoin_does_not_restore_it(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        ..
    } = team(&state).await;
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "geheim", "kind": "text", "member_ids": [bob.user_id()]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["limited"], true, "a member alone limits it");
    let secret = id(&res.body["id"]);
    assert_eq!(read(&mut bob, secret).await, StatusCode::OK);

    let res = bob
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let gone = channel_of(&mut ada, sid, secret).await;
    assert_eq!(
        (&gone["limited"], &gone["member_ids"]),
        (&json!(true), &json!([])),
        "still limited, to the owner alone"
    );

    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(!has(&detail(&mut bob, sid).await["channels"], secret));
    assert_eq!(read(&mut bob, secret).await, StatusCode::NOT_FOUND);
}

/// GEL-99: "Nur Inhaber": `limited: true` with neither roles nor members
/// leaves the channel to the owner and administrators.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn limited_with_empty_lists_is_the_owner_and_administrators_only(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    make_admin(&mut ada, sid, &cara).await;
    let owner_only = json!({"limited": true, "role_ids": [], "member_ids": []});

    let res = patch(&mut ada, text, owner_only.clone()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (
            &res.body["limited"],
            &res.body["role_ids"],
            &res.body["member_ids"]
        ),
        (&json!(true), &json!([]), &json!([]))
    );
    let mut body = owner_only;
    body["name"] = json!("intern");
    let res = create_channel(&mut ada, sid, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["limited"], true);
    let created = id(&res.body["id"]);

    for channel in [text, created] {
        assert_eq!(read(&mut ada, channel).await, StatusCode::OK, "the owner");
        assert_eq!(read(&mut cara, channel).await, StatusCode::OK, "an admin");
        assert_eq!(read(&mut bob, channel).await, StatusCode::NOT_FOUND);
    }
}

/// GEL-99: a client of the previous minor sends `role_ids` alone; that
/// keeps the channel's single members.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_ids_alone_keep_the_single_members(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        sid,
        text,
        ..
    } = team(&state).await;
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let r = role(&mut ada, sid, "Stammgäste").await;
    let res = patch(
        &mut ada,
        text,
        json!({"limited": true, "role_ids": [r], "member_ids": [bob_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let s = role(&mut ada, sid, "Moderation").await;
    let res = patch_access(&mut ada, text, json!([s])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["role_ids"], &res.body["member_ids"]),
        (&json!([s]), &json!([bob_id]))
    );

    let res = patch_access(&mut ada, text, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (
            &res.body["limited"],
            &res.body["role_ids"],
            &res.body["member_ids"]
        ),
        (&json!(true), &json!([]), &json!([bob_id])),
        "the single member keeps it limited"
    );
    assert_eq!(read(&mut bob, text).await, StatusCode::OK);
}

/// GEL-99: single members must be members of the server, and an explicit
/// `false` flag takes no ids.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_ids_and_flags_are_validated(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        bob,
        sid,
        text,
        ..
    } = team(&state).await;
    let outsider = register(&state, "dora").await;
    let r = role(&mut ada, sid, "Stammgäste").await;
    let too_many: Vec<Uuid> = (0..201).map(|_| Uuid::new_v4()).collect();

    for (bad, field) in [
        (json!({"member_ids": [outsider.user_id()]}), "member_ids"),
        (json!({"member_ids": [Uuid::new_v4()]}), "member_ids"),
        (json!({"member_ids": ["nope"]}), "member_ids"),
        (json!({"member_ids": too_many}), "member_ids"),
        (json!({"limited": false, "role_ids": [r]}), "limited"),
        (
            json!({"limited": false, "member_ids": [bob.user_id()]}),
            "limited",
        ),
        (
            json!({"send_limited": false, "send_role_ids": [r]}),
            "send_limited",
        ),
    ] {
        let res = patch(&mut ada, text, bad.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"][field], "invalid", "{bad}: {}", res.body);
        let mut body = bad.clone();
        body["name"] = json!("neu");
        let res = create_channel(&mut ada, sid, body).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"][field], "invalid", "{bad}: {}", res.body);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE name = 'neu'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0, "a rejected create leaves no channel");
    assert_eq!(channel_of(&mut ada, sid, text).await["limited"], false);

    // `false` alone opens the list and drops what it held.
    let res = patch(
        &mut ada,
        text,
        json!({"role_ids": [r], "member_ids": [bob.user_id()]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = patch(&mut ada, text, json!({"limited": false})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (
            &res.body["limited"],
            &res.body["role_ids"],
            &res.body["member_ids"]
        ),
        (&json!(false), &json!([]), &json!([]))
    );
}

/// GEL-99: "Nur Administratoren": `send_limited: true` with no roles leaves
/// writing to the owner and administrators.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_limited_with_no_roles_leaves_only_administrators_talking(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    make_admin(&mut ada, sid, &cara).await;
    let res = patch(
        &mut ada,
        text,
        json!({"send_limited": true, "send_role_ids": []}),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["send_limited"], &res.body["send_role_ids"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(res.body["limited"], false, "sight is apart");

    let res = post(&mut bob, text, "hallo").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    for talker in [&mut ada, &mut cara] {
        let res = post(talker, text, "hallo").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
}

/// GEL-99: taking a single member off a voice room's sight list cuts their
/// voice access, as losing a role does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_a_voice_room_by_member_ids_voids_the_ticket(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "Raum", "kind": "voice", "limited": true,
               "member_ids": [cara.user_id()]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let voice = id(&res.body["id"]);
    let ticket = cara
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    let key = member_authority_key(sid, cara.user_id().parse().unwrap());
    let minted = redis_get(key.clone()).await.expect("member authority");

    let res = patch(&mut ada, voice, json!({"limited": true, "member_ids": []})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let now = redis_get(key).await;
    assert!(now.is_some());
    assert_ne!(now, Some(minted));
}

/// GEL-95 with GEL-99: `limited: true` without roles makes a category the
/// owner's and administrators' alone, as on a channel; `false` next to
/// roles is refused under the flag.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_category_limited_without_roles_is_owner_and_administrators_only(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    make_admin(&mut ada, sid, &cara).await;

    let res = create_category(&mut ada, sid, json!({"name": "Leitung", "limited": true})).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(lists(&res.body), json!([true, [], false, []]));
    let owners = id(&res.body["id"]);
    assert!(!has(&detail(&mut bob, sid).await["categories"], owners));
    for client in [&mut ada, &mut cara] {
        assert!(has(&detail(client, sid).await["categories"], owners));
    }

    let res = create_category(&mut ada, sid, json!({"name": "Offen"})).await;
    let open = id(&res.body["id"]);
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{open}"),
            Some(json!({"send_limited": true, "send_role_ids": []})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        lists(&res.body),
        json!([false, [], true, []]),
        "Nur Administratoren"
    );

    let r = role(&mut ada, sid, "Stammgäste").await;
    let res = create_category(
        &mut ada,
        sid,
        json!({"name": "Falsch", "limited": false, "role_ids": [r]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["limited"], "invalid", "{}", res.body);
}

/// GEL-95 with GEL-99: in a limited category, a new channel whose sight
/// list the body touches with `member_ids` alone takes that list from the
/// body, not the category's roles; its single member sees the category
/// through it; `apply-access` sets the category's lists exactly and so
/// drops the single member.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn single_members_in_a_limited_category(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&state).await;
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let r = role(&mut ada, sid, "Moderation").await;
    let s = role(&mut ada, sid, "Stammgäste").await;
    let res = create_category(
        &mut ada,
        sid,
        json!({"name": "Intern", "role_ids": [r], "send_role_ids": [s]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let cat = id(&res.body["id"]);

    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "nur-bob", "kind": "text", "category_id": cat, "member_ids": [bob_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(
        lists(&res.body),
        json!([true, [], true, [s]]),
        "sight from the body, talk from the category"
    );
    assert_eq!(res.body["member_ids"], json!([bob_id]));
    let channel = id(&res.body["id"]);

    let seen = detail(&mut bob, sid).await;
    assert!(has(&seen["channels"], channel));
    assert!(
        has(&seen["categories"], cat),
        "a single member of a channel in it sees the category"
    );
    let seen = detail(&mut cara, sid).await;
    assert!(!has(&seen["channels"], channel));
    assert!(!has(&seen["categories"], cat));

    let res = apply_access(&mut ada, cat, json!([channel])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let applied = channel_of(&mut ada, sid, channel).await;
    assert_eq!(lists(&applied), json!([true, [r], true, [s]]));
    assert_eq!(applied["member_ids"], json!([]), "single members cleared");
    let seen = detail(&mut bob, sid).await;
    assert!(!has(&seen["channels"], channel));
    assert!(!has(&seen["categories"], cat));
}

/// Every default flag of "Alle Mitglieder" but `view_channels` (GEL-103).
fn blind_base() -> Value {
    json!([
        "create_invites",
        "send_messages",
        "send_files",
        "add_reactions",
        "embed_links",
        "read_history",
        "join_voice",
        "speak",
        "camera",
        "voice_activity",
        "go_live",
    ])
}

/// GEL-103: without `view_channels` a member sees no channel and no
/// category, not an open one and not one opened to them alone; every lookup
/// is the 404 of a hidden channel and the voice roster shows no seat. A role
/// with the flag brings back each channel's own list, and the owner and
/// administrators see everything.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_view_channels_a_member_sees_no_channel(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        text,
    } = team(&state).await;
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let games = category(&mut ada, sid, "Spiele").await;
    let empty = category(&mut ada, sid, "Leer").await;
    let other = role(&mut ada, sid, "Andere").await;
    let elsewhere = channel_in(&mut ada, sid, "andere", games, json!([other])).await;
    let res = create_channel(
        &mut ada,
        sid,
        json!({"name": "bob", "kind": "text", "limited": true, "role_ids": [],
               "member_ids": [bob_id]}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let his = id(&res.body["id"]);
    let voice = create_channel(&mut ada, sid, json!({"name": "Lobby", "kind": "voice"})).await;
    let voice = id(&voice.body["id"]);
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": blind_base()})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let sight = role(&mut ada, sid, "Sicht").await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/roles/{sight}"),
            Some(json!({"permissions": ["view_channels"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    set_roles(&mut ada, sid, cara.user_id(), json!([sight])).await;
    // Ada sits in the open voice room for the roster below.
    let _seat = join_voice(addr, &ada, sid, voice).await;

    let blind = detail(&mut bob, sid).await;
    assert_eq!(blind["channels"], json!([]), "{blind}");
    assert_eq!(blind["categories"], json!([]), "{blind}");
    for channel in [text, his] {
        assert_eq!(read(&mut bob, channel).await, StatusCode::NOT_FOUND);
        let res = bob
            .send(
                Method::POST,
                &format!("/api/channels/{channel}/messages"),
                Some(json!({"content": "hallo"})),
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({"op": "s", "s": sid})).await;
    let snap = until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    assert!(!seated(&snap, ada.user_id()), "open room's seat: {snap}");
    not_found(&mut ws, json!({"op": "s", "s": sid, "c": text}), text).await;
    not_found(
        &mut ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": voice}),
        voice,
    )
    .await;

    // Cara's role gives the flag back: each channel's list applies again.
    let seen = detail(&mut cara, sid).await;
    for channel in [text, voice] {
        assert!(has(&seen["channels"], channel), "{seen}");
    }
    assert!(!has(&seen["channels"], elsewhere), "{seen}");
    assert!(!has(&seen["channels"], his), "{seen}");
    assert!(has(&seen["categories"], empty), "{seen}");
    assert!(
        !has(&seen["categories"], games),
        "only a hidden channel in it"
    );
    assert_eq!(read(&mut cara, text).await, StatusCode::OK);

    // The owner and an administrator see everything, the base role aside.
    let all = detail(&mut ada, sid).await;
    for channel in [text, voice, elsewhere, his] {
        assert!(has(&all["channels"], channel), "{all}");
    }
    make_admin(&mut ada, sid, &bob).await;
    let all = detail(&mut bob, sid).await;
    for channel in [text, voice, elsewhere, his] {
        assert!(has(&all["channels"], channel), "{all}");
    }
    for category in [games, empty] {
        assert!(has(&all["categories"], category), "{all}");
    }
    subscribe(&mut ws, sid, text).await;
}

/// The action and target name of each entry, newest first.
fn logged(entries: &[Value]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap().to_owned(),
                e["target"]["name"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// Every channel and category route writes its entry to the server's audit
/// log (GEL-140): edits with the fields they changed, roles and members by
/// name; a refused request writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn channel_and_category_routes_write_the_audit_log(pool: PgPool) {
    let state = common::state(pool.clone());
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
        ..
    } = team(&state).await;
    let mods = role(&mut ada, sid, "Mods").await;

    let res = create_channel(&mut bob, sid, json!({"name": "heimlich", "kind": "text"})).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = create_channel(&mut ada, sid, json!({"name": " ", "kind": "text"})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);

    let cat = category(&mut ada, sid, "Info").await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/categories/{cat}"),
            Some(json!({"name": "News", "role_ids": [mods]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Without a list or category: the route's path without the lock.
    let res = create_channel(&mut ada, sid, json!({"name": "plaudern", "kind": "text"})).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let plain = id(&res.body["id"]);
    let inside = channel_in(&mut ada, sid, "neu", cat, json!([])).await;
    // Name and category alone: again without the lock.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{plain}"),
            Some(json!({"name": "chat", "category_id": cat})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{plain}"),
            Some(json!({"member_ids": [cara.user_id()], "send_role_ids": [mods]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = apply_access(&mut ada, cat, json!([plain])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for path in [
        format!("/api/channels/{inside}"),
        format!("/api/categories/{cat}"),
    ] {
        let res = ada.send(Method::DELETE, &path, None).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }

    let server = sid.to_string();
    let categories = crate::server_audit::entries(&mut ada, &server, "category").await;
    assert_eq!(
        logged(&categories),
        pairs(&[
            ("category.delete", "News"),
            ("category.sync", "News"),
            ("category.update", "News"),
            ("category.create", "Info"),
        ])
    );
    assert_eq!(
        categories[2]["changes"],
        json!({
            "name": {"old": "Info", "new": "News"},
            "limited": {"old": false, "new": true},
            "roles": {"old": [], "new": ["Mods"]},
        })
    );
    let channels = crate::server_audit::entries(&mut ada, &server, "channel").await;
    assert_eq!(
        logged(&channels),
        pairs(&[
            ("channel.delete", "neu"),
            ("channel.update", "chat"),
            ("channel.update", "chat"),
            ("channel.create", "neu"),
            ("channel.create", "plaudern"),
        ])
    );
    assert_eq!(
        channels[2]["changes"],
        json!({
            "name": {"old": "plaudern", "new": "chat"},
            "category": {"old": null, "new": "News"},
        })
    );
    assert_eq!(
        channels[1]["changes"],
        json!({
            "limited": {"old": false, "new": true},
            "members": {"old": [], "new": ["cara"]},
            "send_limited": {"old": false, "new": true},
            "send_roles": {"old": [], "new": ["Mods"]},
        })
    );
    assert_eq!(channels[4]["target"]["id"], json!(plain.to_string()));
}

/// Fills the database with random servers in every state that decides who
/// sees what. `setseed` comes first, so a round always builds the same.
const RANDOM_SERVERS: &str = r#"
INSERT INTO users (email, name, username, password_hash, created_at)
    SELECT 'u' || n || '@example.test', 'u' || n, 'user' || n, 'unused',
           now() - random() * interval '10 days'
    FROM generate_series(1, 12) n;
INSERT INTO servers (name, owner_id, member_permissions, blocked_at, rules_text, rules_required, rules_version)
    SELECT 's' || n, (SELECT id FROM users WHERE n > 0 ORDER BY random() LIMIT 1),
           (random() * 262143)::int & ~512, CASE WHEN random() < 0.2 THEN now() END, 'Regeln', random() < 0.5, 1
    FROM generate_series(1, 3) n;
INSERT INTO users (email, name, username, kind, bot_server_id)
    SELECT 'bot' || row_number() OVER () || '@example.test', 'bot', 'bot' || row_number() OVER (), 'bot', id FROM servers;
-- Whoever is left out has left, was kicked or was banned.
INSERT INTO server_members (server_id, user_id, joined_at)
    SELECT s.id, u.id, now() - random() * interval '1 day' FROM servers s CROSS JOIN users u
    WHERE u.id = s.owner_id OR u.bot_server_id = s.id OR u.kind = 'person' AND random() < 0.7;
INSERT INTO server_bans (server_id, user_id)
    SELECT s.id, u.id FROM servers s CROSS JOIN users u WHERE random() < 0.3 AND NOT EXISTS
        (SELECT 1 FROM server_members m WHERE m.server_id = s.id AND m.user_id = u.id);
INSERT INTO server_roles (server_id, name, color, position, permissions)
    SELECT s.id, 'r' || n, 'red', n,
           CASE WHEN random() < 0.15 THEN 512 WHEN random() < 0.4 THEN 0 ELSE (random() * 262143)::int & ~512 END
    FROM servers s CROSS JOIN generate_series(1, 5) n;
UPDATE server_roles SET self_assignable = true WHERE permissions = 0 AND random() < 0.7;
INSERT INTO server_member_roles (server_id, user_id, role_id)
    SELECT m.server_id, m.user_id, r.id FROM server_members m JOIN server_roles r USING (server_id) WHERE random() < 0.2;
INSERT INTO categories (server_id, name, limited, send_limited)
    SELECT s.id, 'k' || n, random() < 0.5, random() < 0.5 FROM servers s CROSS JOIN generate_series(1, 2) n;
INSERT INTO category_roles (server_id, category_id, role_id)
    SELECT server_id, k.id, r.id FROM categories k JOIN server_roles r USING (server_id) WHERE random() < 0.3;
INSERT INTO channels (server_id, category_id, name, kind, limited, send_limited)
    SELECT s.id, (SELECT id FROM categories k WHERE k.server_id = s.id AND n < 6 ORDER BY random() LIMIT 1),
           'c' || n, (ARRAY['text', 'text', 'voice', 'voice', 'voice', 'forum', 'media'])[n], random() < 0.6, random() < 0.6
    FROM servers s CROSS JOIN generate_series(1, 7) n;
-- A post follows its forum, whatever its own row says.
INSERT INTO channels (server_id, parent_id, name, kind, limited, send_limited)
    SELECT server_id, id, 'post', 'post', random() < 0.5, random() < 0.5 FROM channels WHERE kind IN ('forum', 'media');
UPDATE servers s SET afk_channel_id = (SELECT id FROM channels c WHERE c.server_id = s.id AND kind = 'voice' ORDER BY random() LIMIT 1)
    WHERE random() < 0.6;
INSERT INTO channel_roles (server_id, channel_id, role_id)
    SELECT server_id, c.id, r.id FROM channels c JOIN server_roles r USING (server_id) WHERE random() < 0.25;
INSERT INTO channel_send_roles (server_id, channel_id, role_id)
    SELECT server_id, c.id, r.id FROM channels c JOIN server_roles r USING (server_id) WHERE random() < 0.25;
INSERT INTO channel_access_members (server_id, channel_id, user_id)
    SELECT server_id, c.id, m.user_id FROM channels c JOIN server_members m USING (server_id) WHERE random() < 0.15;
INSERT INTO server_timeouts (server_id, user_id, until)
    SELECT s.id, u.id, now() + (random() - 0.4) * interval '1 day' FROM servers s CROSS JOIN users u WHERE random() < 0.25;
INSERT INTO server_safety (server_id, wait_minutes, min_account_age_days)
    SELECT id, (ARRAY[NULL, 10, 60, 1440])[1 + floor(random() * 4)::int], (ARRAY[NULL, 1, 7])[1 + floor(random() * 3)::int]
    FROM servers WHERE random() < 0.7;
INSERT INTO channels (name, kind, pair_key)
    SELECT '', CASE WHEN n < 5 THEN 'dm' ELSE 'group' END, CASE WHEN n < 5 THEN 'paar' || n END FROM generate_series(1, 7) n;
INSERT INTO channel_members (channel_id, user_id)
    SELECT c.id, u.id FROM channels c CROSS JOIN users u WHERE c.server_id IS NULL AND random() < 0.3;
"#;

/// The gateway's check reads a user's access to many channels and servers at
/// once. On random servers it answers for everyone, members or not, what the
/// SQL functions say channel by channel and server by server.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn access_read_at_once_is_what_the_functions_say(pool: PgPool) {
    use gelabber_api::servers::membership::{ChannelAccess, channel_access, revisions};
    type Revision = (Uuid, chrono::DateTime<chrono::Utc>, i32);
    let mut answers = std::collections::HashMap::<(bool, bool), usize>::new();
    let mut held_back = 0;
    for round in 0..40 {
        // One transaction, so one `now()` for both answers.
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT setseed($1)")
            .bind(f64::from(round) / 40.0)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql(RANDOM_SERVERS)
            .execute(&mut *tx)
            .await
            .unwrap();
        let all = async |tx: &mut sqlx::PgConnection, table: &str| -> Vec<Uuid> {
            let ids = format!("SELECT id FROM {table} ORDER BY id");
            sqlx::query_scalar(sqlx::AssertSqlSafe(ids))
                .fetch_all(tx)
                .await
                .unwrap()
        };
        let users = all(&mut tx, "users").await;
        let servers = all(&mut tx, "servers").await;
        let mut channels = all(&mut tx, "channels").await;
        // A channel that is gone.
        channels.push(Uuid::new_v4());
        for user in users {
            let expected: Vec<ChannelAccess> = sqlx::query_as(
                "SELECT id, channel_visible_to(id, $1) AS sees, channel_talks_to(id, $1) AS talks \
                 FROM channels ORDER BY id",
            )
            .bind(user)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            let mut got = channel_access(&mut *tx, user, &channels).await.unwrap();
            got.sort_by_key(|channel| channel.id);
            assert_eq!(got, expected, "round {round}, user {user}");
            for channel in &expected {
                *answers.entry((channel.sees, channel.talks)).or_default() += 1;
            }
            let one = channel_access(&mut *tx, user, &channels[..1])
                .await
                .unwrap();
            assert_eq!(one, expected[..1], "round {round}, user {user}, alone");

            let mut expected: Vec<Revision> = sqlx::query_as(
                "SELECT m.server_id, m.joined_at, CASE WHEN s.owner_id = m.user_id THEN $2 \
                     ELSE server_member_call_bits(m.server_id, m.user_id) END \
                 FROM server_members m JOIN servers s ON s.id = m.server_id \
                 WHERE m.user_id = $1 AND s.blocked_at IS NULL",
            )
            .bind(user)
            .bind(gelabber_api::servers::permissions::Permissions::ALL.bits())
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            expected.sort_unstable();
            let mut got: Vec<Revision> = revisions(&mut *tx, user, &servers)
                .await
                .unwrap()
                .into_iter()
                .map(|(server, (joined_at, bits))| (server, joined_at, bits))
                .collect();
            got.sort_unstable();
            assert_eq!(got, expected, "round {round}, user {user}");
            held_back += expected.iter().filter(|(.., bits)| bits & 4 == 0).count();
        }
        tx.rollback().await.unwrap();
    }
    // Every answer came up often: the servers are neither all open nor all shut.
    let total: usize = answers.values().sum();
    assert_eq!(answers.len(), 4, "{answers:?}");
    assert!(answers.values().all(|n| n * 20 > total), "{answers:?}");
    assert!(held_back > 100, "{held_back}");
}

/// Every subscribe checks all the socket's topics again. That reads the
/// user's roles once: the number of rule checks grows with the subscribes,
/// not with subscribes times channels, seats in the server or not.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn subscribes_do_not_check_each_channel_on_its_own(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let Team {
        mut ada, bob, sid, ..
    } = team(&state).await;
    let mut topics = vec![json!({"op": "s", "s": sid})];
    for n in 0..12 {
        let channel = create_channel(&mut ada, sid, json!({"name": format!("raum {n}")})).await;
        topics.push(json!({"op": "s", "s": sid, "c": channel.body["id"]}));
    }
    let lobby = create_channel(&mut ada, sid, json!({"name": "Lobby", "kind": "voice"})).await;
    let _seat = join_voice(addr, &ada, sid, id(&lobby.body["id"])).await;
    sqlx::raw_sql(
        "CREATE TABLE asked (user_id UUID); \
         ALTER FUNCTION channel_visible_to(UUID, UUID) RENAME TO visible_unlogged; \
         ALTER FUNCTION channel_talks_to(UUID, UUID) RENAME TO talks_unlogged; \
         ALTER FUNCTION server_member_call_bits(UUID, UUID) RENAME TO bits_unlogged; \
         CREATE FUNCTION channel_visible_to(c UUID, u UUID) RETURNS BOOLEAN LANGUAGE sql VOLATILE \
             AS $$ INSERT INTO asked VALUES (u); SELECT visible_unlogged(c, u) $$; \
         CREATE FUNCTION channel_talks_to(c UUID, u UUID) RETURNS BOOLEAN LANGUAGE sql VOLATILE \
             AS $$ INSERT INTO asked VALUES (u); SELECT talks_unlogged(c, u) $$; \
         CREATE FUNCTION server_member_call_bits(s UUID, u UUID) RETURNS INTEGER LANGUAGE sql VOLATILE \
             AS $$ INSERT INTO asked VALUES (u); SELECT bits_unlogged(s, u) $$;",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut ws = connect(addr, &bob).await;
    for (n, topic) in topics.iter().enumerate() {
        send(&mut ws, topic.clone()).await;
        until(&mut ws, |f| f["op"] == "ok").await;
        let roster = until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
        assert!(seated(&roster, ada.user_id()), "{roster}");
        // What connecting asks once does not count.
        if n == 0 {
            sqlx::query("DELETE FROM asked")
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    let asked: i64 = sqlx::query_scalar("SELECT count(*) FROM asked WHERE user_id = $1::uuid")
        .bind(bob.user_id())
        .fetch_one(&pool)
        .await
        .unwrap();
    let subscribes = topics.len() as i64 - 1;
    assert!(
        asked <= subscribes,
        "{asked} rule checks for {subscribes} subscribes"
    );
}
