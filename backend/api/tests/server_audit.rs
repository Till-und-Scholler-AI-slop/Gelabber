//! The server audit log (GEL-140): who may read it, its pages and filters,
//! the reason of a kick or ban, entries that outlive their accounts, and
//! the 90-day sweep. Each instrumented route's own entry is checked next to
//! that route's other tests.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;

pub async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// A server of `owner` that `member` joined.
pub async fn server_with(owner: &mut Client, member: &mut Client) -> String {
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server_id = res.body["id"].as_str().unwrap().to_owned();
    join(owner, member, &server_id).await;
    server_id
}

pub async fn join(owner: &mut Client, member: &mut Client, server_id: &str) {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// The first page of the server's log, optionally filtered (`actor=…&kind=…`).
pub async fn audit(client: &mut Client, server_id: &str, query: &str) -> Value {
    let res = client
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/audit?{query}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// The log's entries of one kind (`member`, `role`, …), newest first.
pub async fn entries(client: &mut Client, server_id: &str, kind: &str) -> Vec<Value> {
    audit(client, server_id, &format!("kind={kind}")).await["entries"]
        .as_array()
        .unwrap()
        .clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_ban_and_unban_are_logged_with_their_reason(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let bob = member.user_id().to_owned();

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": bob, "reason": "  Spam im #allgemein  " })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    join(&mut owner, &mut member, &server_id).await;
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/bans/{bob}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let log = entries(&mut owner, &server_id, "member").await;
    let actions: Vec<&str> = log.iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["member.unban", "member.ban", "member.kick"]);
    for entry in &log {
        assert_eq!(entry["actor"]["id"], owner.user_id());
        assert_eq!(entry["actor"]["name"], "Ada");
        assert_eq!(entry["user"]["id"], bob.as_str());
        assert_eq!(entry["user"]["name"], "Bob");
        assert!(entry["created_at"].is_string());
    }
    assert_eq!(log[2]["reason"], "Spam im #allgemein");
    assert_eq!(log[1]["reason"], Value::Null);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refused_kick_or_ban_writes_no_entry(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let bob = member.user_id().to_owned();

    let too_long = "x".repeat(501);
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": bob, "reason": too_long })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["reason"], "too_long", "{}", res.body);
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/kick"),
            Some(json!({ "user_id": owner.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/bans/{bob}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    assert_eq!(
        entries(&mut owner, &server_id, "member").await,
        Vec::<Value>::new()
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_log_is_for_the_owner_and_managers_and_moderators(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let mut stranger = user(&pool, "stranger@example.com", "Eve").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let path = format!("/api/servers/{server_id}/audit");

    let res = member.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = stranger.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // Either flag opens it, on the base role here.
    for flag in [256, 1] {
        sqlx::query(
            "UPDATE servers SET member_permissions = member_permissions | $2 WHERE id = $1::uuid",
        )
        .bind(&server_id)
        .bind(flag)
        .execute(&pool)
        .await
        .unwrap();
        let res = member.send(Method::GET, &path, None).await;
        assert_eq!(res.status, StatusCode::OK, "flag {flag}: {}", res.body);
        sqlx::query(
            "UPDATE servers SET member_permissions = member_permissions & ~$2 WHERE id = $1::uuid",
        )
        .bind(&server_id)
        .bind(flag)
        .execute(&pool)
        .await
        .unwrap();
    }
}

/// `count` entries of `action` by `actor`, written straight into the table.
async fn seed(pool: &PgPool, server_id: &str, actor: &str, action: &str, count: i32) {
    sqlx::query(
        "INSERT INTO server_audit (server_id, actor_id, action) \
         SELECT $1::uuid, $2::uuid, $3 FROM generate_series(1, $4)",
    )
    .bind(server_id)
    .bind(actor)
    .bind(action)
    .bind(count)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_log_pages_by_fifty_newest_first_and_filters(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let ada = owner.user_id().to_owned();
    let bob = member.user_id().to_owned();
    let before: Vec<i64> = audit(&mut owner, &server_id, "").await["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    seed(&pool, &server_id, &ada, "channel.create", 60).await;
    seed(&pool, &server_id, &bob, "role.create", 3).await;

    let first = audit(&mut owner, &server_id, "").await;
    let ids: Vec<i64> = first["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids.len(), 50);
    assert!(ids.windows(2).all(|w| w[0] > w[1]), "newest first");
    assert_eq!(first["next"], ids[49]);
    let second = audit(&mut owner, &server_id, &format!("before={}", ids[49])).await;
    let rest = second["entries"].as_array().unwrap();
    assert_eq!(rest.len(), 63 + before.len() - 50);
    assert!(rest.iter().all(|e| e["id"].as_i64().unwrap() < ids[49]));
    assert_eq!(second["next"], Value::Null);

    let bobs = audit(&mut owner, &server_id, &format!("actor={bob}")).await;
    let bobs = bobs["entries"].as_array().unwrap();
    assert_eq!(bobs.len(), 3);
    assert!(bobs.iter().all(|e| e["actor"]["id"] == bob.as_str()));
    let roles = entries(&mut owner, &server_id, "role").await;
    assert_eq!(roles.len(), 3);
    let channels = audit(&mut owner, &server_id, &format!("actor={ada}&kind=channel")).await;
    assert_eq!(channels["entries"].as_array().unwrap().len(), 50);
    assert_eq!(
        entries(&mut owner, &server_id, "invite").await.len(),
        before.len()
    );

    for query in ["kind=chan", "actor=bob", "before=abc", "before=0"] {
        let res = owner
            .send(
                Method::GET,
                &format!("/api/servers/{server_id}/audit?{query}"),
                None,
            )
            .await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}: {}",
            res.body
        );
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn entries_outlive_deleted_accounts(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let bob = member.user_id().to_owned();
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/ban"),
            Some(json!({ "user_id": bob, "reason": "Spam" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    // Marked for deletion, the account already shows as deleted …
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1::uuid")
        .bind(&bob)
        .execute(&pool)
        .await
        .unwrap();
    let log = entries(&mut owner, &server_id, "member").await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["user"], Value::Null);
    // … and the entry stays once it is gone.
    sqlx::query("DELETE FROM users WHERE id = $1::uuid")
        .bind(&bob)
        .execute(&pool)
        .await
        .unwrap();
    let log = entries(&mut owner, &server_id, "member").await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0]["action"], "member.ban");
    assert_eq!(log[0]["user"], Value::Null);
    assert_eq!(log[0]["actor"]["name"], "Ada");
    assert_eq!(log[0]["reason"], "Spam");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_sweep_removes_entries_older_than_ninety_days(pool: PgPool) {
    let mut owner = user(&pool, "owner@example.com", "Ada").await;
    let mut member = user(&pool, "member@example.com", "Bob").await;
    let server_id = server_with(&mut owner, &mut member).await;
    let ada = owner.user_id().to_owned();
    seed(&pool, &server_id, &ada, "role.create", 2).await;
    sqlx::query(
        "UPDATE server_audit SET created_at = now() - interval '91 days' \
         WHERE id = (SELECT min(id) FROM server_audit WHERE action = 'role.create')",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE server_audit SET created_at = now() - interval '89 days' \
         WHERE id = (SELECT max(id) FROM server_audit WHERE action = 'role.create')",
    )
    .execute(&pool)
    .await
    .unwrap();

    let deleted = gelabber_api::servers::audit::sweep(&pool).await.unwrap();
    assert_eq!(deleted, 1);
    assert_eq!(entries(&mut owner, &server_id, "role").await.len(), 1);
}
