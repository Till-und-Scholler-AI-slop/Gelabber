//! A member's nickname in a server (GEL-91): every member sets their own,
//! under the account name's rules and the server's blocked name words,
//! not during a timeout; the member list
//! shows it; it ends with the membership; a moderator ranked above the
//! member resets it, and the audit log keeps the old one. The live event is
//! checked in `member_list_events`, the push in `push`, the export in
//! `account_export`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{Client, Response};
use crate::server_audit::{entries, join, server_with, user};

async fn set(client: &mut Client, server_id: &str, nickname: Value) -> Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}/members/me"),
            Some(json!({ "nickname": nickname })),
        )
        .await
}

async fn reset(client: &mut Client, server_id: &str, user_id: &str) -> Response {
    client
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/members/{user_id}/nickname"),
            None,
        )
        .await
}

/// `user_id`'s nickname in the member list `client` reads.
async fn listed(client: &mut Client, server_id: &str, user_id: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let member = res.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user_id"] == user_id)
        .cloned()
        .unwrap_or_else(|| panic!("{user_id} not listed: {}", res.body));
    member["nickname"].clone()
}

/// A new role `name` with `permissions`, below the roles before it, given
/// to `member`; its id.
async fn give_role(
    owner: &mut Client,
    server_id: &str,
    member: &str,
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
    set_roles(owner, server_id, member, json!([role])).await;
    role
}

async fn set_roles(owner: &mut Client, server_id: &str, member: &str, roles: Value) {
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{member}/roles"),
            Some(json!({ "role_ids": roles })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_sets_and_clears_their_nickname(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, Value::Null);

    let res = set(&mut bob, &server_id, json!("  Bobby  ")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["nickname"], "Bobby", "{}", res.body);
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, "Bobby");
    // Again: the same answer.
    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.body["nickname"], "Bobby", "{}", res.body);

    for clear in [Value::Null, json!(""), json!("   ")] {
        let res = set(&mut bob, &server_id, json!("Bobby")).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let res = set(&mut bob, &server_id, clear.clone()).await;
        assert_eq!(res.status, StatusCode::OK, "{clear}: {}", res.body);
        assert_eq!(res.body["nickname"], Value::Null, "{clear}");
        assert_eq!(listed(&mut ada, &server_id, &bob_id).await, Value::Null);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nickname_follows_the_account_name_rules(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let server_id = server_with(&mut ada, &mut bob).await;

    // Counted in characters, not bytes.
    let longest = "ä".repeat(64);
    let res = set(&mut bob, &server_id, json!(longest)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["nickname"], longest.as_str());
    for (raw, code) in [
        ("ä".repeat(65), "too_long"),
        ("Bob\u{7}".to_owned(), "invalid"),
        ("Bob (Operator)".to_owned(), "reserved"),
        ("Bob ( operator )".to_owned(), "reserved"),
    ] {
        let res = set(&mut bob, &server_id, json!(raw)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{raw}");
        assert_eq!(res.body["error"], "validation_failed", "{raw}");
        assert_eq!(res.body["fields"], json!({ "nickname": code }), "{raw}");
    }
    // A refused one changes nothing.
    assert_eq!(
        listed(&mut ada, &server_id, bob.user_id()).await,
        longest.as_str()
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_in_a_timeout_keeps_their_nickname(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{bob_id}/timeout"),
            Some(json!({ "seconds": 3600 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "timed_out", "{}", res.body);
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, Value::Null);
}

/// GEL-154: the server's blocked name words hold for the nickname as for
/// the account name at the join, and the moderators' list flags a member
/// whose nickname holds one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nickname_cannot_carry_a_blocked_name_word(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let safety = |words: Value| json!({ "mention_limit": null, "blocked_name_words": words });
    let path = format!("/api/servers/{server_id}/safety");
    let res = ada
        .send(Method::PUT, &path, Some(safety(json!(["spam"]))))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["flagged_members"], json!([]), "{}", res.body);

    for raw in ["SPAMbot", "the spammer"] {
        let res = set(&mut bob, &server_id, json!(raw)).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{raw}: {}", res.body);
        assert_eq!(res.body["error"], "name_blocked", "{raw}");
    }
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, "Bobby");
    // Clearing is always allowed.
    let res = set(&mut bob, &server_id, Value::Null).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Set before the word was blocked: the moderators see it flagged.
    let res = set(&mut bob, &server_id, json!("Bob the Bobcat")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(Method::PUT, &path, Some(safety(json!(["bobcat"]))))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["flagged_members"], json!([bob_id]), "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nickname_ends_with_the_membership(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let mut cara = user(&pool, "cara@example.com", "Cara").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();

    // Not a member: no server to name oneself in.
    let res = set(&mut cara, &server_id, json!("Cara")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/leave"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    join(&mut ada, &mut bob, &server_id).await;
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, Value::Null);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_moderator_resets_a_nickname_and_the_log_keeps_it(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    let res = set(&mut bob, &server_id, json!("Bobby")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = reset(&mut ada, &server_id, &bob_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(listed(&mut ada, &server_id, &bob_id).await, Value::Null);
    // Without a nickname: the same answer and no second entry.
    let res = reset(&mut ada, &server_id, &bob_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let log = entries(&mut ada, &server_id, "member").await;
    assert_eq!(log.len(), 1, "{log:?}");
    assert_eq!(log[0]["action"], "member.nickname_reset");
    assert_eq!(log[0]["actor"]["id"], ada.user_id());
    assert_eq!(log[0]["user"]["id"], bob_id.as_str());
    assert_eq!(
        log[0]["changes"],
        json!({ "nickname": { "old": "Bobby", "new": null } })
    );
}

/// The timeout's rules: `moderate_members`, a member ranked below, never
/// the owner, never oneself, only a member.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reset_needs_moderate_members_and_a_higher_rank(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let mut cara = user(&pool, "cara@example.com", "Cara").await;
    let dora = user(&pool, "dora@example.com", "Dora").await;
    let server_id = server_with(&mut ada, &mut bob).await;
    join(&mut ada, &mut cara, &server_id).await;
    let (ada_id, bob_id, cara_id) = (
        ada.user_id().to_owned(),
        bob.user_id().to_owned(),
        cara.user_id().to_owned(),
    );
    let res = set(&mut cara, &server_id, json!("Caro")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = reset(&mut bob, &server_id, &cara_id).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden", "{}", res.body);

    // Cara's role is above Bob's moderator role.
    let above = give_role(&mut ada, &server_id, &cara_id, "Leitung", json!([])).await;
    let mods = give_role(
        &mut ada,
        &server_id,
        &bob_id,
        "Moderation",
        json!(["moderate_members"]),
    )
    .await;
    let res = reset(&mut bob, &server_id, &cara_id).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{above}: {}", res.body);
    assert_eq!(res.body["error"], "role_hierarchy", "{}", res.body);
    // On the same role: still not below him.
    set_roles(&mut ada, &server_id, &cara_id, json!([mods])).await;
    let res = reset(&mut bob, &server_id, &cara_id).await;
    assert_eq!(res.body["error"], "role_hierarchy", "{}", res.body);

    for (target, status) in [
        (ada_id.as_str(), StatusCode::FORBIDDEN),
        (bob_id.as_str(), StatusCode::FORBIDDEN),
        (dora.user_id(), StatusCode::NOT_FOUND),
    ] {
        let res = reset(&mut bob, &server_id, target).await;
        assert_eq!(res.status, status, "{target}: {}", res.body);
    }
    assert_eq!(listed(&mut ada, &server_id, &cara_id).await, "Caro");
    assert!(entries(&mut ada, &server_id, "member").await.is_empty());

    // Below him: reset.
    set_roles(&mut ada, &server_id, &cara_id, json!([])).await;
    let res = reset(&mut bob, &server_id, &cara_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(listed(&mut ada, &server_id, &cara_id).await, Value::Null);
}
