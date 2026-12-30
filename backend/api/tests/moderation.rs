//! Kick, ban, invite-block and moderation delete (issue #15).

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::COOKIE;

use common::{Client, SESSION, serve_ws};
use gelabber_api::AppState;
use gelabber_api::gateway::delivery;

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn two_users(pool: PgPool) -> (Client, Client) {
    let mut owner = Client::new(pool.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut member = Client::new(pool);
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    (owner, member)
}

async fn create_server(client: &mut Client, name: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn invite_and_join(owner: &mut Client, member: &mut Client, server_id: &str) -> String {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap().to_owned();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    code
}

async fn server_with_member(owner: &mut Client, member: &mut Client) -> Value {
    let server = create_server(owner, "Team").await;
    let id = server["id"].as_str().unwrap();
    invite_and_join(owner, member, id).await;
    server
}

fn text_channel_id(server: &Value) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn me_id(client: &mut Client) -> String {
    client.send(Method::GET, "/api/me", None).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn owner_can_delete_someone_elses_message(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);

    let posted = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "bitte weg" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    let id = posted.body["id"].as_str().unwrap();

    let deleted = owner
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);

    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.body["messages"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn manage_messages_lets_a_member_delete_foreign_rows(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);

    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "Ada only" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED);
    let id = posted.body["id"].as_str().unwrap();

    let denied = member
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.body["error"], "forbidden");

    let granted = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({
                "member_permissions": ["view_channels", "send_messages", "manage_messages"]
            })),
        )
        .await;
    assert_eq!(granted.status, StatusCode::OK, "{}", granted.body);

    let deleted = member
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn owner_can_kick_and_member_can_rejoin(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;

    let kicked = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);

    let gone = member
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);

    let code = invite_and_join(&mut owner, &mut member, &server_id).await;
    let again = member
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["role"], "member");
    let _ = code;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ban_blocks_invite_rejoin(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;

    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED);
    let code = invite.body["code"].as_str().unwrap().to_owned();

    let banned = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(banned.status, StatusCode::NO_CONTENT, "{}", banned.body);

    let preview = member
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(preview.status, StatusCode::FORBIDDEN);
    assert_eq!(preview.body["error"], "banned");
    assert!(preview.body.get("reason").is_none(), "{}", preview.body);

    let join = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(join.status, StatusCode::FORBIDDEN);
    assert_eq!(join.body["error"], "banned");
    assert!(join.body.get("reason").is_none(), "{}", join.body);

    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body.as_array().unwrap().len(), 1);
    assert_eq!(list.body[0]["user_id"], member_id);
    assert_eq!(list.body[0]["reason"], Value::Null);

    let unban = owner
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/bans/{member_id}"),
            None,
        )
        .await;
    assert_eq!(unban.status, StatusCode::NO_CONTENT, "{}", unban.body);

    let rejoined = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(rejoined.status, StatusCode::OK, "{}", rejoined.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ban_revokes_the_banned_members_invites(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;

    let own = member
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(own.status, StatusCode::CREATED, "{}", own.body);
    let own_code = own.body["code"].as_str().unwrap().to_owned();

    let banned = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(banned.status, StatusCode::NO_CONTENT, "{}", banned.body);

    // A second account must not get back in through the banned user's link.
    let mut second = Client::new(pool);
    second.bootstrap().await;
    let res = second
        .register("second@example.com", "test-pass-123", "Bob2")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let join = second
        .send(Method::POST, &format!("/api/invites/{own_code}/join"), None)
        .await;
    assert_eq!(join.status, StatusCode::NOT_FOUND, "{}", join.body);

    // The owner's own invites stay.
    let list = owner
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/invites"),
            None,
        )
        .await;
    assert_eq!(list.status, StatusCode::OK);
    let codes: Vec<&str> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|invite| invite["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes.len(), 1, "{}", list.body);
    assert_ne!(codes[0], own_code);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_held_server_row_cannot_stall_a_ban(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;
    // The owner's requests give up after 200 ms instead of 5 s.
    let mut quick = common::state(pool.clone());
    quick.server_lock_wait = Duration::from_millis(200);
    owner.app = gelabber_api::app(quick);

    // A reader that keeps its share lock, as a member's socket could.
    let mut reader = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM servers WHERE id = $1::uuid FOR SHARE")
        .bind(&server_id)
        .fetch_one(&mut *reader)
        .await
        .unwrap();
    let path = format!("/api/servers/{server_id}/ban");
    let body = json!({ "user_id": member_id });
    for route in ["ban", "kick"] {
        let res = tokio::time::timeout(
            Duration::from_secs(15),
            owner.send(
                Method::POST,
                &format!("/api/servers/{server_id}/{route}"),
                Some(body.clone()),
            ),
        )
        .await
        .expect("the moderation request gives up on the lock");
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
        assert_eq!(res.body["error"], "rate_limited");
        assert_eq!(res.body["retry_after"], 1);
    }
    let res = tokio::time::timeout(
        Duration::from_secs(15),
        owner.send(Method::DELETE, &format!("/api/servers/{server_id}"), None),
    )
    .await
    .expect("the delete gives up on the lock");
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    reader.rollback().await.unwrap();

    // Once the row is free the retry goes through.
    let res = owner.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_and_ban_are_admin_only_and_cannot_target_owner(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let owner_id = me_id(&mut owner).await;
    let member_id = me_id(&mut member).await;

    let denied = member
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": owner_id })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);

    let owner_kick = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": owner_id })),
        )
        .await;
    assert_eq!(owner_kick.status, StatusCode::FORBIDDEN);

    let self_kick = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": member_id })),
        )
        .await;
    // Owner kicking the member is allowed — this is the control that
    // moderation works. The member-trying-to-kick-owner case is above.
    assert_eq!(self_kick.status, StatusCode::NO_CONTENT);

    let missing = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": "" })),
        )
        .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.body["fields"]["user_id"], "required");
}

/// A role the owner creates and gives to `member`; its id.
async fn give_role(
    owner: &mut Client,
    member: &mut Client,
    server_id: &str,
    name: &str,
    permissions: Value,
) -> String {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/roles"),
            Some(json!({ "name": name, "color": "blue", "permissions": permissions })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let role = res.body["id"].as_str().unwrap().to_owned();
    let user = me_id(member).await;
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{user}/roles"),
            Some(json!({ "role_ids": [role] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    role
}

async fn third_member(pool: PgPool, owner: &mut Client, server_id: &str) -> Client {
    let mut other = Client::new(pool);
    other.bootstrap().await;
    let res = other
        .register("other@example.com", "test-pass-123", "Cara")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    invite_and_join(owner, &mut other, server_id).await;
    other
}

async fn moderate(
    client: &mut Client,
    server_id: &str,
    action: &str,
    target: &str,
) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/{action}"),
            Some(json!({ "user_id": target })),
        )
        .await
}

/// GEL-317: moderate_members through a role reaches a member without one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moderate_members_member_can_kick(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool, &mut owner, server_id).await;
    let other_id = me_id(&mut other).await;
    give_role(
        &mut owner,
        &mut member,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;

    let kicked = member
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": other_id })),
        )
        .await;
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);
}

/// GEL-317: kick and ban reach only members ranked below the caller.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_and_ban_reach_only_members_ranked_below(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let other_id = me_id(&mut other).await;
    let member_id = me_id(&mut member).await;

    // Both hold no role: equal rank, even with the flag from the base role.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({ "member_permissions": ["view_channels", "moderate_members", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for action in ["kick", "ban"] {
        let res = moderate(&mut member, server_id, action, &other_id).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{action}: {}", res.body);
        assert_eq!(res.body["error"], "role_hierarchy", "{action}");
    }

    // Cara above Bob, then on the same role: still refused.
    let higher = give_role(&mut owner, &mut other, server_id, "Leitung", json!([])).await;
    let mods = give_role(
        &mut owner,
        &mut member,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    let set_other = |roles: Value| {
        let path = format!("/api/servers/{server_id}/members/{other_id}/roles");
        (path, json!({ "role_ids": roles }))
    };
    for roles in [json!([higher]), json!([mods])] {
        let (path, body) = set_other(roles.clone());
        let res = owner.send(Method::PUT, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        for action in ["kick", "ban"] {
            let res = moderate(&mut member, server_id, action, &other_id).await;
            assert_eq!(res.body["error"], "role_hierarchy", "{action} {roles}");
        }
    }

    // A role below Bob's: he may ban; someone outside the server too.
    let lower = give_role(&mut owner, &mut other, server_id, "Gäste", json!([])).await;
    let res = moderate(&mut member, server_id, "ban", &other_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{lower}: {}", res.body);
    let mut stranger = Client::new(pool);
    stranger.bootstrap().await;
    let res = stranger
        .register("stranger@example.com", "test-pass-123", "Dora")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let stranger_id = me_id(&mut stranger).await;
    let res = moderate(&mut member, server_id, "ban", &stranger_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    // The owner reaches everyone.
    let res = moderate(&mut owner, server_id, "kick", &member_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

/// v0.10: kick, ban and the ban list moved from manage_server to
/// moderate_members.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn manage_server_alone_cannot_moderate(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let owner_id = me_id(&mut owner).await;

    let granted = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({ "member_permissions": ["view_channels", "manage_server", "send_messages"] })),
        )
        .await;
    assert_eq!(granted.status, StatusCode::OK, "{}", granted.body);

    for (method, path, body) in [
        (
            Method::POST,
            format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": owner_id })),
        ),
        (
            Method::POST,
            format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": owner_id })),
        ),
        (Method::GET, format!("/api/servers/{server_id}/bans"), None),
        (
            Method::DELETE,
            format!("/api/servers/{server_id}/bans/{owner_id}"),
            None,
        ),
    ] {
        let res = member.send(method.clone(), &path, body).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{method} {path}");
        assert_eq!(
            res.body["message"], "You need the moderate_members permission.",
            "{method} {path}: {}",
            res.body
        );
    }
}

async fn connect_ws(addr: std::net::SocketAddr, cookie: &str) -> Ws {
    let mut request = format!("ws://{addr}/ws")
        .into_client_request()
        .expect("ws request");
    request.headers_mut().insert(
        COOKIE,
        format!("{SESSION}={cookie}")
            .parse()
            .expect("cookie header"),
    );
    let (ws, response) = tokio_tungstenite::connect_async(request)
        .await
        .unwrap_or_else(|err| panic!("ws connect failed: {err}"));
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    ws
}

async fn recv_json(ws: &mut Ws) -> Value {
    let msg = tokio::time::timeout(Duration::from_secs(2), ws.next())
        .await
        .expect("ws recv timeout")
        .expect("ws closed")
        .expect("ws error");
    match msg {
        Message::Text(text) => serde_json::from_str(text.as_str()).expect("json frame"),
        other => panic!("expected text frame, got {other:?}"),
    }
}

async fn recv_until(ws: &mut Ws, pred: impl Fn(&Value) -> bool) -> Value {
    loop {
        let frame = recv_json(ws).await;
        if pred(&frame) {
            return frame;
        }
    }
}

async fn send_json(ws: &mut Ws, value: Value) {
    ws.send(Message::Text(value.to_string().into()))
        .await
        .expect("ws send");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn delete_fans_out_on_the_channel_topic(pool: PgPool) {
    let (addr, state) = serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut member = Client::with_state(state);
    member.bootstrap().await;
    member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;

    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);
    let posted = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "weg damit" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED);
    let message_id = posted.body["id"].as_str().unwrap();

    let cookie = member.jar.get(SESSION).cloned().expect("session");
    let mut ws = connect_ws(addr, &cookie).await;
    send_json(
        &mut ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    let _ok = recv_until(&mut ws, |f| f["op"] == "ok").await;

    let deleted = owner
        .send(Method::DELETE, &format!("/api/messages/{message_id}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let event = recv_until(&mut ws, |f| f["op"] == "e" && f["t"] == "d").await;
    assert_eq!(event["i"], message_id);
    assert_eq!(event["c"], channel_id);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_revokes_the_socket_and_blocks_resubscribe(pool: PgPool) {
    let (addr, state) = serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut member = Client::with_state(state);
    member.bootstrap().await;
    member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;

    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;

    let cookie = member.jar.get(SESSION).cloned().expect("session");
    let mut ws = connect_ws(addr, &cookie).await;
    send_json(&mut ws, json!({ "op": "s", "s": server_id })).await;
    let _ok = recv_until(&mut ws, |f| f["op"] == "ok").await;

    let kicked = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);

    let err = recv_until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "kicked");
    assert_eq!(err["s"], server_id);

    send_json(&mut ws, json!({ "op": "s", "s": server_id })).await;
    let denied = recv_until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(denied["e"], "not_found");
}

/// Set back when `user` was last active in the server.
pub async fn idle_for(pool: &PgPool, server_id: &str, user_id: &str, days: i32) {
    sqlx::query(
        "UPDATE server_members SET last_active_at = now() - make_interval(days => $3) \
         WHERE server_id = $1::uuid AND user_id = $2::uuid",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

pub async fn prunable(
    client: &mut Client,
    server_id: &str,
    days: i32,
    roles: bool,
) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/prune?days={days}&roles={roles}"),
            None,
        )
        .await
}

async fn prune(client: &mut Client, server_id: &str, days: i32, roles: bool) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/prune"),
            Some(json!({ "days": days, "roles": roles })),
        )
        .await
}

/// GEL-126: the preview counts what the prune removes; role holders only on
/// request, never the owner; a pruned member may come back by invite.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn prune_removes_inactive_members_the_count_announced(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let (owner_id, member_id, other_id) = (
        me_id(&mut owner).await,
        me_id(&mut member).await,
        me_id(&mut other).await,
    );
    give_role(&mut owner, &mut other, server_id, "Gäste", json!([])).await;

    // Everyone counts as active from the start.
    let res = prunable(&mut owner, server_id, 7, true).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["count"], 0);

    for user in [&owner_id, &member_id, &other_id] {
        idle_for(&pool, server_id, user, 40).await;
    }
    assert_eq!(
        prunable(&mut owner, server_id, 90, true).await.body["count"],
        0
    );
    assert_eq!(
        prunable(&mut owner, server_id, 30, false).await.body["count"],
        1
    );
    assert_eq!(
        prunable(&mut owner, server_id, 30, true).await.body["count"],
        2
    );

    let res = prune(&mut owner, server_id, 30, false).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["count"], 1);
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    let members: Vec<&str> = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["user_id"].as_str().unwrap())
        .collect();
    assert!(!members.contains(&member_id.as_str()), "{members:?}");
    assert!(members.contains(&other_id.as_str()), "{members:?}");
    assert!(members.contains(&owner_id.as_str()), "{members:?}");

    // Not a ban.
    invite_and_join(&mut owner, &mut member, server_id).await;
    assert_eq!(
        prunable(&mut owner, server_id, 7, false).await.body["count"],
        0
    );
}

/// A prune writes one `member.prune` entry per removed member to the audit
/// log (GEL-140); a prune that removes nobody writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn prune_logs_each_removed_member(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let (member_id, other_id) = (me_id(&mut member).await, me_id(&mut other).await);

    let res = prune(&mut owner, server_id, 30, false).await;
    assert_eq!(res.body["count"], 0, "{}", res.body);
    assert!(
        crate::server_audit::entries(&mut owner, server_id, "member")
            .await
            .is_empty()
    );

    for user in [&member_id, &other_id] {
        idle_for(&pool, server_id, user, 40).await;
    }
    let res = prune(&mut owner, server_id, 30, false).await;
    assert_eq!(res.body["count"], 2, "{}", res.body);
    let log = crate::server_audit::entries(&mut owner, server_id, "member").await;
    let mut pruned: Vec<&str> = log
        .iter()
        .inspect(|e| {
            assert_eq!(e["action"], "member.prune");
            assert_eq!(e["actor"]["id"], owner.user_id());
        })
        .map(|e| e["user"]["id"].as_str().unwrap())
        .collect();
    pruned.sort_unstable();
    let mut expected = [member_id.as_str(), other_id.as_str()];
    expected.sort_unstable();
    assert_eq!(pruned, expected);
}

/// GEL-126: a moderator prunes only whom they outrank, never themselves;
/// activity keeps a member; everyone else is refused.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn prune_respects_rank_activity_and_permission(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let (owner_id, member_id, other_id) = (
        me_id(&mut owner).await,
        me_id(&mut member).await,
        me_id(&mut other).await,
    );

    // Not a moderator yet.
    for res in [
        prunable(&mut member, server_id, 30, false).await,
        prune(&mut member, server_id, 30, false).await,
    ] {
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    }
    let res = prunable(&mut owner, server_id, 14, false).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["days"], "invalid");

    // Cara holds a role above Bob's moderator role: the earlier one.
    give_role(&mut owner, &mut other, server_id, "Leitung", json!([])).await;
    give_role(
        &mut owner,
        &mut member,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    for user in [&owner_id, &member_id, &other_id] {
        idle_for(&pool, server_id, user, 40).await;
    }
    assert_eq!(
        prunable(&mut member, server_id, 30, true).await.body["count"],
        0
    );
    assert_eq!(
        prunable(&mut owner, server_id, 30, true).await.body["count"],
        2
    );

    // A message and a reaction count as activity.
    let posted = other
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "noch da" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    assert_eq!(
        prunable(&mut owner, server_id, 30, true).await.body["count"],
        1
    );
    let message = posted.body["id"].as_str().unwrap();
    let reacted = member
        .send(
            Method::PUT,
            &format!("/api/messages/{message}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await;
    assert_eq!(reacted.status, StatusCode::OK, "{}", reacted.body);
    let res = prune(&mut owner, server_id, 30, true).await;
    assert_eq!(res.body["count"], 0, "{}", res.body);
}

/// Posts `content` to `channel` and returns the message's id.
async fn post(client: &mut Client, channel: &str, content: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn ban(client: &mut Client, server_id: &str, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(body),
        )
        .await
}

async fn message_exists(pool: &PgPool, id: &str) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM messages WHERE id = $1::uuid)")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bans_reason_reaches_the_list_and_the_banned_invite_page(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let owner_id = me_id(&mut owner).await;
    let member_id = me_id(&mut member).await;
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap().to_owned();

    let res = ban(
        &mut owner,
        &server_id,
        json!({ "user_id": member_id, "reason": "  spam  " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    // A repeated ban keeps the first one's reason.
    let res = ban(
        &mut owner,
        &server_id,
        json!({ "user_id": member_id, "reason": "again" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    assert_eq!(list.body[0]["reason"], "spam", "{}", list.body);
    assert_eq!(list.body[0]["banned_by"], owner_id.as_str());
    assert_eq!(list.body[0]["banned_by_name"], "Ada");

    let preview = member
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(preview.status, StatusCode::FORBIDDEN);
    assert_eq!(preview.body["error"], "banned");
    assert_eq!(preview.body["reason"], "spam", "{}", preview.body);
    let join = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(join.status, StatusCode::FORBIDDEN);
    assert_eq!(join.body["reason"], "spam", "{}", join.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_takes_only_the_offered_message_windows(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let member_id = me_id(&mut member).await;

    for seconds in [json!(60), json!(-3600), json!(1_209_600)] {
        let res = ban(
            &mut owner,
            &server_id,
            json!({ "user_id": member_id, "delete_messages_seconds": seconds }),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["delete_messages_seconds"], "invalid");
    }
    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    assert_eq!(list.body, json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_deletes_the_members_messages_of_the_window_in_that_server(pool: PgPool) {
    let mut state = common::state(pool.clone());
    // The cleanup row the deletion queues stays for the test to see.
    state.workers.storage_cleanup = None;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut member = Client::with_state(state);
    member.bootstrap().await;
    member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let channel = text_channel_id(&server);
    let other_server = server_with_member(&mut owner, &mut member).await;
    let other_channel = text_channel_id(&other_server);
    let member_id = me_id(&mut member).await;

    let recent = post(&mut member, &channel, "eben").await;
    let earlier = post(&mut member, &channel, "vorhin").await;
    let old = post(&mut member, &channel, "vor zwei Stunden").await;
    sqlx::query("UPDATE messages SET created_at = now() - interval '2 hours' WHERE id = $1::uuid")
        .bind(&old)
        .execute(&pool)
        .await
        .unwrap();
    let owners = post(&mut owner, &channel, "von Ada").await;
    let elsewhere = post(&mut member, &other_channel, "anderswo").await;
    owner.befriend(&member_id).await;
    let dm = owner
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(dm.status, StatusCode::CREATED, "{}", dm.body);
    let direct = post(&mut member, dm.body["id"].as_str().unwrap(), "privat").await;
    let object_key = format!("att/{}", uuid::Uuid::new_v4());
    sqlx::query(
        "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
             filename, content_type, size_bytes) \
         VALUES ($1::uuid, $2::uuid, $3::uuid, $4, 'a.pdf', 'application/pdf', 2048)",
    )
    .bind(&recent)
    .bind(&channel)
    .bind(&member_id)
    .bind(&object_key)
    .execute(&pool)
    .await
    .unwrap();

    let res = ban(
        &mut owner,
        &server_id,
        json!({ "user_id": member_id, "delete_messages_seconds": 3600 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    assert!(!message_exists(&pool, &recent).await);
    assert!(!message_exists(&pool, &earlier).await);
    for kept in [&old, &owners, &elsewhere, &direct] {
        assert!(message_exists(&pool, kept).await, "{kept} deleted");
    }
    let (attachments, queued): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM attachments WHERE object_key = $1), \
                (SELECT count(*) FROM storage_cleanup WHERE object_key = $1)",
    )
    .bind(&object_key)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((attachments, queued), (0, 1));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn messages_a_ban_deletes_disappear_live(pool: PgPool) {
    let (addr, state) = serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut member = Client::with_state(state);
    member.bootstrap().await;
    member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let channel = text_channel_id(&server);
    let member_id = me_id(&mut member).await;
    let first = post(&mut member, &channel, "eins").await;
    let second = post(&mut member, &channel, "zwei").await;

    let cookie = owner.jar.get(SESSION).cloned().expect("session");
    let mut ws = connect_ws(addr, &cookie).await;
    send_json(&mut ws, json!({ "op": "s", "s": server_id, "c": channel })).await;
    let _ok = recv_until(&mut ws, |f| f["op"] == "ok").await;

    let res = ban(
        &mut owner,
        &server_id,
        json!({ "user_id": member_id, "delete_messages_seconds": 86400 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let mut gone = Vec::new();
    tokio::time::timeout(common::ws::WAIT, async {
        while gone.len() < 2 {
            let event = recv_until(&mut ws, |f| {
                f["op"] == "e" && f["t"] == "d" && f["c"] == channel.as_str()
            })
            .await;
            gone.push(event["i"].as_str().unwrap().to_owned());
        }
    })
    .await
    .expect("a delete event for each message");
    gone.sort();
    let mut expected = vec![first, second];
    expected.sort();
    assert_eq!(gone, expected);
}

/// Bob, a member of Ada's server, with two messages in its text channel,
/// and Ada's socket on that channel.
struct Spam {
    ada: Client,
    bob: Client,
    server: String,
    channel: String,
    messages: Vec<String>,
    ws: Ws,
}

async fn spam(state: &AppState) -> Spam {
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = Client::with_state(state.clone());
    ada.bootstrap().await;
    ada.register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut bob = Client::with_state(state.clone());
    bob.bootstrap().await;
    bob.register("member@example.com", "test-pass-123", "Bob")
        .await;
    let team = server_with_member(&mut ada, &mut bob).await;
    let server = team["id"].as_str().unwrap().to_owned();
    let channel = text_channel_id(&team);
    let mut messages = vec![
        post(&mut bob, &channel, "eins").await,
        post(&mut bob, &channel, "zwei").await,
    ];
    messages.sort();
    let cookie = ada.jar.get(SESSION).cloned().expect("session");
    let mut ws = connect_ws(addr, &cookie).await;
    send_json(&mut ws, json!({ "op": "s", "s": server, "c": channel })).await;
    recv_until(&mut ws, |f| f["op"] == "ok").await;
    Spam {
        ada,
        bob,
        server,
        channel,
        messages,
        ws,
    }
}

impl Spam {
    /// Waits for the delete events of both messages.
    async fn gone(&mut self) {
        let mut gone = Vec::new();
        while gone.len() < self.messages.len() {
            let event = tokio::time::timeout(
                common::ws::WAIT,
                recv_until(&mut self.ws, |f| {
                    f["op"] == "e" && f["t"] == "d" && f["c"] == self.channel.as_str()
                }),
            )
            .await
            .expect("a delete event for each message");
            gone.push(event["i"].as_str().unwrap().to_owned());
        }
        gone.sort();
        assert_eq!(gone, self.messages);
    }
}

/// Keeps the deletion waiting until the transaction ends.
async fn hold_channel<'a>(
    pool: &'a PgPool,
    channel: &str,
) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut held = pool.begin().await.unwrap();
    delivery::lock_channel(&mut held, channel.parse().unwrap())
        .await
        .unwrap();
    held
}

/// Waits until no ban's deletion is stored any more.
async fn deletions_done(pool: &PgPool) {
    tokio::time::timeout(common::ws::WAIT, async {
        while sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ban_deletions")
            .fetch_one(pool)
            .await
            .unwrap()
            > 0
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the deletion ends");
}

/// GEL-879: the moderator's client gave up while the messages were being
/// deleted. What Bob writes after an unban in the middle stays.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bans_deletion_outlives_its_request(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let mut w = spam(&state).await;
    let bob_id = w.bob.user_id().to_owned();
    let created = w
        .ada
        .send(
            Method::POST,
            &format!("/api/servers/{}/channels", w.server),
            Some(json!({ "name": "zwei", "kind": "text" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let other = created.body["id"].as_str().unwrap().to_owned();

    let held = hold_channel(&pool, &w.channel).await;
    let body = json!({ "user_id": bob_id, "delete_messages_seconds": 86400 });
    tokio::select! {
        res = ban(&mut w.ada, &w.server, body) => panic!("answered early: {}", res.status),
        () = common::advisory_waiters(&pool, 1, || false) => {}
    }

    let unbanned = w
        .ada
        .send(
            Method::DELETE,
            &format!("/api/servers/{}/bans/{bob_id}", w.server),
            None,
        )
        .await;
    assert_eq!(unbanned.status, StatusCode::NO_CONTENT, "{}", unbanned.body);
    invite_and_join(&mut w.ada, &mut w.bob, &w.server).await;
    let later = post(&mut w.bob, &other, "wieder da").await;

    held.rollback().await.unwrap();
    w.gone().await;
    deletions_done(&pool).await;
    assert!(message_exists(&pool, &later).await, "a later message went");
}

/// GEL-879: a deletion that takes long does not keep the moderator waiting.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_answers_while_a_long_deletion_goes_on(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.ban_deletion_wait = Duration::ZERO;
    let mut w = spam(&state).await;
    let held = hold_channel(&pool, &w.channel).await;
    let body = json!({ "user_id": w.bob.user_id(), "delete_messages_seconds": 86400 });
    let res = ban(&mut w.ada, &w.server, body).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(message_exists(&pool, &w.messages[0]).await);
    held.rollback().await.unwrap();
    w.gone().await;
}

/// GEL-879: the API stopped in the middle of a deletion; the next one
/// finishes it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_restarted_server_finishes_a_bans_deletion(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.workers.ban_deletions = None;
    let mut w = spam(&state).await;
    sqlx::query("UPDATE messages SET created_at = now() - interval '5 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ban_deletions (server_id, user_id, written_from, written_to) \
         VALUES ($1::uuid, $2::uuid, now() - interval '1 hour', now() - interval '2 minutes')",
    )
    .bind(&w.server)
    .bind(w.bob.user_id())
    .execute(&pool)
    .await
    .unwrap();

    let mut restarted = common::ws_state(pool.clone());
    restarted.workers.ban_deletions = Some(Duration::from_millis(50));
    let _app = gelabber_api::app(restarted);
    w.gone().await;
    deletions_done(&pool).await;
}

fn voice_channel_id(server: &Value) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "voice")
        .expect("voice channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub async fn time_out(
    client: &mut Client,
    server_id: &str,
    target: &str,
    body: Value,
) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{target}/timeout"),
            Some(body),
        )
        .await
}

pub async fn lift(client: &mut Client, server_id: &str, target: &str) -> common::Response {
    client
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/members/{target}/timeout"),
            None,
        )
        .await
}

/// Lets the member's timeout end as if its time had run out.
async fn expire_timeout(pool: &PgPool, server_id: &str, user_id: &str) {
    sqlx::query(
        "UPDATE server_timeouts SET until = now() - interval '1 second' \
         WHERE server_id = $1::uuid AND user_id = $2::uuid",
    )
    .bind(server_id)
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn post_message(client: &mut Client, channel_id: &str, content: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": content })),
        )
        .await
}

async fn react(client: &mut Client, message_id: &str) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/messages/{message_id}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await
}

async fn media_ticket(client: &mut Client, channel_id: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/media-ticket"),
            None,
        )
        .await
}

fn assert_timed_out(res: &common::Response, until: &Value, what: &str) {
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{what}: {}", res.body);
    assert_eq!(res.body["error"], "timed_out", "{what}");
    assert_eq!(&res.body["until"], until, "{what}");
}

/// GEL-113: while the timeout runs the member neither writes, edits,
/// reacts nor gets a media ticket, but keeps the granted flags; once its
/// time has passed everything works again without anyone lifting it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_stops_writing_reacting_and_voice_until_it_ends(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let (text, voice) = (text_channel_id(&server), voice_channel_id(&server));
    let member_id = me_id(&mut member).await;
    let own = post_message(&mut member, &text, "vorher").await;
    assert_eq!(own.status, StatusCode::CREATED, "{}", own.body);
    let own_id = own.body["id"].as_str().unwrap().to_owned();
    let theirs = post_message(&mut owner, &text, "Hallo").await;
    let theirs_id = theirs.body["id"].as_str().unwrap().to_owned();

    let res = time_out(&mut owner, server_id, &member_id, json!({ "seconds": 600 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let until = res.body["timeout_until"].clone();
    assert!(until.is_string(), "{}", res.body);

    let edit = member
        .send(
            Method::PATCH,
            &format!("/api/messages/{own_id}"),
            Some(json!({ "content": "nachher" })),
        )
        .await;
    assert_timed_out(&post_message(&mut member, &text, "x").await, &until, "send");
    assert_timed_out(&edit, &until, "edit");
    assert_timed_out(&react(&mut member, &theirs_id).await, &until, "react");
    assert_timed_out(&media_ticket(&mut member, &voice).await, &until, "ticket");
    let view = member
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(view.body["timeout_until"], until);
    assert!(
        view.body["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("send_messages")),
        "the grant stays: {}",
        view.body["permissions"]
    );

    expire_timeout(&pool, server_id, &member_id).await;
    let sent = post_message(&mut member, &text, "wieder da").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let reacted = react(&mut member, &theirs_id).await;
    assert_eq!(reacted.status, StatusCode::OK, "{}", reacted.body);
    let ticket = media_ticket(&mut member, &voice).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    let view = member
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(view.body["timeout_until"], Value::Null);
}

/// GEL-113: a lift ends the timeout at once; lifting none is fine too.
/// Setting again replaces the end, also with a shorter one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn lifting_a_timeout_ends_it_early(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let text = text_channel_id(&server);
    let member_id = me_id(&mut member).await;

    let week = time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 604800 }),
    )
    .await;
    let minute = time_out(&mut owner, server_id, &member_id, json!({ "seconds": 60 })).await;
    assert_eq!(minute.status, StatusCode::OK, "{}", minute.body);
    let parse = |res: &common::Response| {
        res.body["timeout_until"]
            .as_str()
            .unwrap()
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
    };
    assert!(parse(&minute) < parse(&week), "shortened");
    assert_timed_out(
        &post_message(&mut member, &text, "x").await,
        &minute.body["timeout_until"],
        "send",
    );

    let res = lift(&mut owner, server_id, &member_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let sent = post_message(&mut member, &text, "frei").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let res = lift(&mut owner, server_id, &member_id).await;
    assert_eq!(
        res.status,
        StatusCode::NO_CONTENT,
        "idempotent: {}",
        res.body
    );
}

/// GEL-113: a member seated in voice loses the seat when timed out, and the
/// gateway refuses a new join with `timed_out` until the lift.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_cuts_the_voice_seat_and_refuses_a_join(pool: PgPool) {
    let (addr, state) = serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let sid: uuid::Uuid = server_id.parse().unwrap();
    let voice = voice_channel_id(&server);
    let member_id = me_id(&mut member).await;
    let mut ws = common::ws::connect(addr, &member).await;
    let join = json!({ "op": "sig", "t": "j", "s": server_id, "c": voice });
    common::ws::send(&mut ws, join.clone()).await;
    common::ws::until(&mut ws, |f| f["op"] == "sig" && f["t"] == "j").await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
    let ticket = media_ticket(&mut member, &voice).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    let authority = || async {
        let mut redis = redis::Client::open(common::redis_url())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        let key = gelabber_shared::ticket::member_authority_key(sid, member_id.parse().unwrap());
        redis::cmd("GET")
            .arg(key)
            .query_async::<Option<String>>(&mut redis)
            .await
            .unwrap()
    };
    let before = authority().await;

    let res = time_out(&mut owner, server_id, &member_id, json!({ "seconds": 300 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        authority().await,
        before,
        "the ticket and media connection are void"
    );

    common::ws::send(&mut ws, join.clone()).await;
    let err = common::ws::until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "timed_out", "{err}");
    assert_eq!(err["c"], voice.as_str());

    let res = lift(&mut owner, server_id, &member_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    common::ws::send(&mut ws, join).await;
    common::ws::until(&mut ws, |f| f["op"] == "sig" && f["t"] == "j").await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
}

/// GEL-113: nobody times out themselves or the owner, a moderator only
/// members ranked below them, only members, and only for the offered
/// lengths.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_reaches_only_members_ranked_below_for_offered_lengths(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let (owner_id, member_id, other_id) = (
        me_id(&mut owner).await,
        me_id(&mut member).await,
        me_id(&mut other).await,
    );
    let minute = json!({ "seconds": 60 });

    let res = time_out(&mut member, server_id, &other_id, minute.clone()).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden", "no moderate_members");
    let res = lift(&mut member, server_id, &other_id).await;
    assert_eq!(res.body["error"], "forbidden", "lift needs it too");

    let res = time_out(&mut owner, server_id, &owner_id, minute.clone()).await;
    assert_eq!(res.body["error"], "forbidden", "the owner, by themselves");
    let mods = give_role(
        &mut owner,
        &mut member,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    for target in [&owner_id, &member_id] {
        let res = time_out(&mut member, server_id, target, minute.clone()).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "forbidden", "owner or self");
        let res = lift(&mut member, server_id, target).await;
        assert_eq!(res.body["error"], "forbidden", "lift: owner or self");
    }

    let path = format!("/api/servers/{server_id}/members/{other_id}/roles");
    let res = owner
        .send(Method::PUT, &path, Some(json!({ "role_ids": [mods] })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = time_out(&mut member, server_id, &other_id, minute.clone()).await;
    assert_eq!(res.body["error"], "role_hierarchy", "same rank");
    let res = lift(&mut member, server_id, &other_id).await;
    assert_eq!(res.body["error"], "role_hierarchy", "lift: same rank");
    let res = owner
        .send(Method::PUT, &path, Some(json!({ "role_ids": [] })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    for seconds in [json!(59), json!(120), json!("60"), json!(60.5), Value::Null] {
        let res = time_out(
            &mut member,
            server_id,
            &other_id,
            json!({ "seconds": seconds }),
        )
        .await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{seconds}: {}",
            res.body
        );
        assert_eq!(res.body["fields"]["seconds"], "invalid", "{seconds}");
    }
    let res = time_out(&mut member, server_id, &other_id, json!({})).await;
    assert_eq!(res.body["fields"]["seconds"], "invalid", "missing");

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": other_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = time_out(&mut member, server_id, &other_id, minute.clone()).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "no member: {}", res.body);
    let res = lift(&mut member, server_id, &other_id).await;
    assert_eq!(
        res.status,
        StatusCode::NOT_FOUND,
        "lift, no member: {}",
        res.body
    );

    invite_and_join(&mut owner, &mut other, server_id).await;
    let res = time_out(&mut member, server_id, &other_id, minute).await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "below the moderator: {}",
        res.body
    );
}

/// GEL-113: leaving and rejoining does not end a timeout.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_outlives_leaving_and_rejoining(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let text = text_channel_id(&server);
    let member_id = me_id(&mut member).await;
    let res = time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 3600 }),
    )
    .await;
    let until = res.body["timeout_until"].clone();

    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/leave"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    invite_and_join(&mut owner, &mut member, server_id).await;

    assert_timed_out(&post_message(&mut member, &text, "x").await, &until, "send");
    let list = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body[0]["timeout_until"], until);
}

/// GEL-113: the owner holds every flag, so a member who gets the server
/// loses their timeout with the handover, also after handing it back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn getting_the_server_ends_a_timeout(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let text = text_channel_id(&server);
    let (owner_id, member_id) = (me_id(&mut owner).await, me_id(&mut member).await);
    time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 3600 }),
    )
    .await;

    let transfer = format!("/api/servers/{server_id}/transfer");
    let res = owner
        .send(
            Method::POST,
            &transfer,
            Some(json!({ "user_id": member_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let sent = post_message(&mut member, &text, "jetzt meiner").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let res = member
        .send(
            Method::POST,
            &transfer,
            Some(json!({ "user_id": owner_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["timeout_until"], Value::Null, "{}", res.body);
    let sent = post_message(&mut member, &text, "zurückgegeben").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
}

/// GEL-113: a member's timeout reaches moderators and the member alone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_moderators_and_the_member_see_a_timeout(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool, &mut owner, server_id).await;
    let member_id = me_id(&mut member).await;
    let res = time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 86400 }),
    )
    .await;
    let until = res.body["timeout_until"].clone();

    let path = format!("/api/servers/{server_id}");
    let shown = |detail: &Value| -> Vec<(String, Value)> {
        detail["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["user_id"].as_str().unwrap().to_owned(),
                    m["timeout_until"].clone(),
                )
            })
            .filter(|(_, until)| !until.is_null())
            .collect()
    };
    let to_owner = owner.send(Method::GET, &path, None).await;
    assert_eq!(shown(&to_owner.body), [(member_id.clone(), until.clone())]);
    let to_member = member.send(Method::GET, &path, None).await;
    assert_eq!(shown(&to_member.body), [(member_id.clone(), until.clone())]);
    let to_other = other.send(Method::GET, &path, None).await;
    assert_eq!(shown(&to_other.body), [], "{}", to_other.body);
    assert_eq!(to_other.body["timeout_until"], Value::Null);

    give_role(
        &mut owner,
        &mut other,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    let to_moderator = other.send(Method::GET, &path, None).await;
    assert_eq!(shown(&to_moderator.body), [(member_id, until)]);
}

/// GEL-113, GEL-140: giving, changing and lifting a timeout is logged;
/// lifting none is not.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_and_its_lift_are_logged(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let member_id = me_id(&mut member).await;

    let first = time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 600, "reason": " Spam " }),
    )
    .await;
    let second = time_out(
        &mut owner,
        server_id,
        &member_id,
        json!({ "seconds": 3600 }),
    )
    .await;
    let res = lift(&mut owner, server_id, &member_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = lift(&mut owner, server_id, &member_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let log = crate::server_audit::entries(&mut owner, server_id, "member").await;
    let summary: Vec<(&Value, &Value, &Value, &Value)> = log
        .iter()
        .inspect(|e| {
            assert_eq!(e["actor"]["id"], owner.user_id());
            assert_eq!(e["user"]["id"], member_id.as_str());
        })
        .map(|e| (&e["action"], &e["changes"], &e["reason"], &e["target"]))
        .collect();
    let (first, second) = (&first.body["timeout_until"], &second.body["timeout_until"]);
    assert_eq!(
        summary,
        [
            (
                &json!("member.timeout_lift"),
                &Value::Null,
                &Value::Null,
                &Value::Null
            ),
            (
                &json!("member.timeout"),
                &json!({ "timeout_until": { "old": first, "new": second } }),
                &Value::Null,
                &Value::Null
            ),
            (
                &json!("member.timeout"),
                &json!({ "timeout_until": { "old": null, "new": first } }),
                &json!("Spam"),
                &Value::Null
            ),
        ]
    );
}

/// GEL-113: `server_member_bits`, which the gateway, the access snapshot and
/// push read, drops the same flags as `Membership::can` while a timeout
/// runs, for an administrator too, and has them back once it ended.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_bits_drop_the_timeout_mask_while_it_runs(pool: PgPool) {
    use gelabber_api::servers::permissions::{Permission, Permissions};
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let member_id = me_id(&mut member).await;
    let bits = || async {
        sqlx::query_scalar::<_, i32>("SELECT server_member_bits($1::uuid, $2::uuid)")
            .bind(server_id)
            .bind(&member_id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let granted = Permissions::DEFAULT_MEMBER;
    assert_eq!(bits().await, granted.bits());

    time_out(&mut owner, server_id, &member_id, json!({ "seconds": 60 })).await;
    assert_eq!(bits().await, granted.minus(Permissions::TIMEOUT).bits());
    give_role(
        &mut owner,
        &mut member,
        server_id,
        "Admins",
        json!(["administrator"]),
    )
    .await;
    let admin = bits().await;
    assert_eq!(
        admin,
        !Permissions::TIMEOUT.bits(),
        "every flag but the mask"
    );
    assert!(Permissions::from(admin).contains(Permission::ManageServer));
    assert!(!Permissions::from(admin).contains(Permission::JoinVoice));

    expire_timeout(&pool, server_id, &member_id).await;
    assert_eq!(bits().await, -1);
}

/// An account named `name` that belongs to no server.
async fn account(pool: PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn is_member(pool: &PgPool, server_id: &str, user_id: &str) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_members \
                         WHERE server_id = $1::uuid AND user_id = $2::uuid)",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// `POST /api/servers/{id}/{action}` for `bans` or `kicks`.
async fn bulk(client: &mut Client, server_id: &str, action: &str, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/{action}"),
            Some(body),
        )
        .await
}

fn sorted(ids: &[&str]) -> Value {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    json!(ids)
}

/// GEL-121: a bulk ban bans every target a single ban would, members and
/// accounts outside the server alike, and names the rest as refused: the
/// caller, the owner, a member not ranked below the caller and an id with
/// no account. A banned account's join request goes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bulk_ban_bans_whom_it_may_and_names_the_rest(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let mut fourth = account(pool.clone(), "dora@example.com", "Dora").await;
    invite_and_join(&mut owner, &mut fourth, server_id).await;
    let stranger = account(pool.clone(), "erik@example.com", "Erik").await;
    sqlx::query(
        "INSERT INTO server_join_requests (server_id, user_id) VALUES ($1::uuid, $2::uuid)",
    )
    .bind(server_id)
    .bind(stranger.user_id())
    .execute(&pool)
    .await
    .unwrap();
    // Cara's role ranks above Bob's moderator role: the earlier one.
    give_role(&mut owner, &mut other, server_id, "Leitung", json!([])).await;
    give_role(
        &mut owner,
        &mut member,
        server_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    let unknown = uuid::Uuid::new_v4().to_string();
    let (owner_id, bob, cara, dora) = (
        owner.user_id().to_owned(),
        member.user_id().to_owned(),
        other.user_id().to_owned(),
        fourth.user_id().to_owned(),
    );
    let erik = stranger.user_id().to_owned();

    let res = bulk(
        &mut member,
        server_id,
        "bans",
        json!({ "user_ids": [dora, erik, dora, owner_id, cara, bob, unknown] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "banned": sorted(&[&dora, &erik]),
            "refused": sorted(&[&owner_id, &cara, &bob, &unknown]),
        })
    );

    assert!(!is_member(&pool, server_id, &dora).await);
    for kept in [&owner_id, &bob, &cara] {
        assert!(is_member(&pool, server_id, kept).await, "{kept} removed");
    }
    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    let mut listed: Vec<&str> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["user_id"].as_str().unwrap())
        .collect();
    listed.sort_unstable();
    assert_eq!(json!(listed), sorted(&[&dora, &erik]));
    let requests: i64 =
        sqlx::query_scalar("SELECT count(*) FROM server_join_requests WHERE server_id = $1::uuid")
            .bind(server_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(requests, 0);
}

/// GEL-121: the reason and the message window of a bulk ban apply to every
/// banned account, and each gets its own `member.ban` entry with the reason.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bulk_ban_gives_each_target_the_reason_and_the_message_deletion(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel = text_channel_id(&server);
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let (bob, cara) = (member.user_id().to_owned(), other.user_id().to_owned());
    let bobs = post(&mut member, &channel, "Spam").await;
    let caras = post(&mut other, &channel, "auch Spam").await;
    let owners = post(&mut owner, &channel, "von Ada").await;

    let res = bulk(
        &mut owner,
        server_id,
        "bans",
        json!({ "user_ids": [bob, cara], "reason": " Spam ", "delete_messages_seconds": 3600 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["banned"], sorted(&[&bob, &cara]));
    assert_eq!(res.body["refused"], json!([]));

    assert!(!message_exists(&pool, &bobs).await);
    assert!(!message_exists(&pool, &caras).await);
    assert!(message_exists(&pool, &owners).await);
    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    let bans = list.body.as_array().unwrap();
    assert_eq!(bans.len(), 2, "{}", list.body);
    for entry in bans {
        assert_eq!(entry["reason"], "Spam", "{entry}");
        assert_eq!(entry["banned_by"], owner.user_id());
    }
    let log = crate::server_audit::entries(&mut owner, server_id, "member").await;
    let mut logged: Vec<&str> = log
        .iter()
        .inspect(|e| {
            assert_eq!(e["action"], "member.ban", "{e}");
            assert_eq!(e["reason"], "Spam", "{e}");
            assert_eq!(e["actor"]["id"], owner.user_id());
        })
        .map(|e| e["user"]["id"].as_str().unwrap())
        .collect();
    logged.sort_unstable();
    assert_eq!(json!(logged), sorted(&[&bob, &cara]));
}

/// GEL-121: `user_ids` is a list of 1 to 50 distinct account ids;
/// duplicates count once. The reason and the window are checked as for
/// one target.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn bulk_bans_and_kicks_check_their_ids(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let fifty: Vec<String> = (0..50).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let mut fifty_one = fifty.clone();
    fifty_one.push(uuid::Uuid::new_v4().to_string());
    let mut repeated = fifty.clone();
    repeated.push(fifty[0].clone());

    for action in ["bans", "kicks"] {
        for (body, field, code) in [
            (json!({}), "user_ids", "required"),
            (json!({ "user_ids": null }), "user_ids", "required"),
            (json!({ "user_ids": [] }), "user_ids", "required"),
            (json!({ "user_ids": "x" }), "user_ids", "invalid"),
            (json!({ "user_ids": ["not-a-uuid"] }), "user_ids", "invalid"),
            (json!({ "user_ids": [5] }), "user_ids", "invalid"),
            (json!({ "user_ids": fifty_one }), "user_ids", "too_many"),
            (
                json!({ "user_ids": fifty, "reason": "x".repeat(501) }),
                "reason",
                "too_long",
            ),
        ] {
            let res = bulk(&mut owner, server_id, action, body.clone()).await;
            assert_eq!(
                res.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{action} {body}: {}",
                res.body
            );
            assert_eq!(res.body["fields"][field], code, "{action} {body}");
        }
        let res = bulk(
            &mut owner,
            server_id,
            action,
            json!({ "user_ids": repeated }),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{action}: {}", res.body);
        assert_eq!(res.body["refused"].as_array().unwrap().len(), 50);
    }
    let res = bulk(
        &mut owner,
        server_id,
        "bans",
        json!({ "user_ids": [member.user_id()], "delete_messages_seconds": 60 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["delete_messages_seconds"], "invalid");
    assert!(is_member(&pool, server_id, member.user_id()).await);
}

/// GEL-121: a bulk ban or kick needs `moderate_members` (403) and a caller
/// who is a member (404); neither changes anything.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn bulk_bans_and_kicks_need_moderate_members(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let mut outsider = account(pool.clone(), "erik@example.com", "Erik").await;
    let mut other = third_member(pool.clone(), &mut owner, server_id).await;
    let cara = me_id(&mut other).await;

    for action in ["bans", "kicks"] {
        let body = json!({ "user_ids": [cara] });
        let res = bulk(&mut member, server_id, action, body.clone()).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{action}: {}", res.body);
        assert_eq!(
            res.body["message"], "You need the moderate_members permission.",
            "{action}"
        );
        let res = bulk(&mut outsider, server_id, action, body).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{action}: {}", res.body);
    }
    assert!(is_member(&pool, server_id, &cara).await);
    let list = owner
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    assert_eq!(list.body, json!([]));
}

/// GEL-121: a bulk kick removes the members it may, refuses anyone who is
/// no member, and logs one `member.kick` entry with the reason per member.
/// A kicked member may come back by invite.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bulk_kick_removes_members_and_refuses_the_rest(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let other = third_member(pool.clone(), &mut owner, server_id).await;
    let stranger = account(pool.clone(), "erik@example.com", "Erik").await;
    let (owner_id, bob, cara) = (
        owner.user_id().to_owned(),
        member.user_id().to_owned(),
        other.user_id().to_owned(),
    );
    let (erik, unknown) = (
        stranger.user_id().to_owned(),
        uuid::Uuid::new_v4().to_string(),
    );

    let res = bulk(
        &mut owner,
        server_id,
        "kicks",
        json!({ "user_ids": [bob, cara, erik, unknown, owner_id], "reason": "Aufräumen" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "kicked": sorted(&[&bob, &cara]),
            "refused": sorted(&[&erik, &unknown, &owner_id]),
        })
    );
    assert!(!is_member(&pool, server_id, &bob).await);
    assert!(!is_member(&pool, server_id, &cara).await);
    let log = crate::server_audit::entries(&mut owner, server_id, "member").await;
    let mut logged: Vec<&str> = log
        .iter()
        .inspect(|e| {
            assert_eq!(e["action"], "member.kick", "{e}");
            assert_eq!(e["reason"], "Aufräumen", "{e}");
        })
        .map(|e| e["user"]["id"].as_str().unwrap())
        .collect();
    logged.sort_unstable();
    assert_eq!(json!(logged), sorted(&[&bob, &cara]));

    invite_and_join(&mut owner, &mut member, server_id).await;
    assert!(is_member(&pool, server_id, &bob).await);
}
