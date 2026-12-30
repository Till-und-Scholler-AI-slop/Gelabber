//! Invite links that give roles on joining (GEL-127).

use crate::common;
use crate::roles::{Ranked, field, owner_role, ranked, refused, roles_of, set_roles, user};
use crate::server_audit::entries;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

async fn create(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(body),
        )
        .await
}

/// A link of `client`'s that gives `roles`; its code.
async fn link(client: &mut Client, server: Uuid, roles: Value) -> String {
    let res = create(client, server, json!({ "role_ids": roles })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["role_ids"], roles, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

/// Joins `client` through the link and answers the roles the owner then
/// sees on them.
async fn joined(ranked: &mut Ranked, client: &mut Client, code: &str) -> Value {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    roles_of(&mut ranked.owner, ranked.sid, client.user_id()).await
}

async fn patch_role(ranked: &mut Ranked, role: &str, body: Value) {
    let res = ranked
        .owner
        .send(Method::PATCH, &format!("/api/roles/{role}"), Some(body))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn listed(client: &mut Client, server: Uuid, path: &str) -> Vec<(String, Value)> {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server}/{path}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["code"].as_str().unwrap().to_owned(),
                row["role_ids"].clone(),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn joining_through_the_link_gives_its_roles_once(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let (sid, regulars) = (r.sid, r.regulars.clone());
    let code = link(&mut r.bob, sid, json!([regulars])).await;

    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([regulars]));

    // A member already: neither Cara's click nor Dora's second one gives any.
    let mut cara = std::mem::replace(&mut r.cara, Client::new(pool.clone()));
    assert_eq!(joined(&mut r, &mut cara, &code).await, json!([]));
    let dora_id: Uuid = dora.user_id().parse().unwrap();
    let res = set_roles(&mut r.owner, sid, dora_id, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_takes_only_roles_its_creator_may_give(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let speaker = owner_role(&mut r.owner, sid, "Ansage", json!(["mention_everyone"])).await;
    let admins = owner_role(&mut r.owner, sid, "Admins", json!(["administrator"])).await;

    let own = create(&mut r.bob, sid, json!({ "role_ids": [r.admin] })).await;
    refused(&own, "role_hierarchy");
    let above = create(&mut r.bob, sid, json!({ "role_ids": [r.regulars, r.lead] })).await;
    refused(&above, "role_hierarchy");
    let flag = create(&mut r.bob, sid, json!({ "role_ids": [speaker] })).await;
    refused(&flag, "permission_not_held");
    // Cara may make links, without roles.
    let member = create(&mut r.cara, sid, json!({ "role_ids": [r.regulars] })).await;
    refused(&member, "forbidden");
    // Not even the owner hands out administrator by a link.
    let admin = create(&mut r.owner, sid, json!({ "role_ids": [admins] })).await;
    assert_eq!(field(&admin, "role_ids"), "administrator");
    for unknown in [json!([Uuid::new_v4()]), json!(["nope"])] {
        let res = create(&mut r.owner, sid, json!({ "role_ids": unknown })).await;
        assert_eq!(field(&res, "role_ids"), "invalid");
    }
    // Only Bob's and Cara's joins left links behind.
    let links = listed(&mut r.owner, sid, "invites").await;
    assert!(
        links.iter().all(|(_, roles)| roles == &json!([])),
        "{links:?}"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_role_leaves_the_link(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let guests = owner_role(&mut r.owner, sid, "Gäste", json!([])).await;
    let code = link(&mut r.bob, sid, json!([r.regulars, guests])).await;
    let res = r
        .owner
        .send(Method::DELETE, &format!("/api/roles/{}", r.regulars), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let links = listed(&mut r.owner, sid, "invites").await;
    assert!(
        links.contains(&(code.clone(), json!([guests]))),
        "{links:?}"
    );
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([guests]));
}

/// Bob's link names a role he may give and one that changed since: only the
/// first still comes with it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_that_outgrew_the_creator_is_skipped(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let guests = owner_role(&mut r.owner, sid, "Gäste", json!([])).await;
    let code = link(&mut r.bob, sid, json!([r.regulars, guests])).await;

    // A flag Bob does not hold.
    patch_role(
        &mut r,
        &guests,
        json!({ "permissions": ["mention_everyone"] }),
    )
    .await;
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([r.regulars]));

    // A rank above his.
    patch_role(&mut r, &guests, json!({ "permissions": [] })).await;
    let order = json!({ "role_ids": [guests, r.lead, r.admin, r.regulars] });
    let res = r
        .owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/roles/order"),
            Some(order),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    assert_eq!(joined(&mut r, &mut emil, &code).await, json!([r.regulars]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_that_became_administrator_is_skipped_on_the_owners_link(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let (sid, regulars) = (r.sid, r.regulars.clone());
    let code = link(&mut r.owner, sid, json!([r.admin, regulars])).await;
    patch_role(
        &mut r,
        &regulars,
        json!({ "permissions": ["administrator"] }),
    )
    .await;
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([r.admin]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_of_someone_demoted_or_gone_still_lets_people_in(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let code = link(&mut r.bob, sid, json!([r.regulars])).await;
    let bob: Uuid = r.bob.user_id().parse().unwrap();
    let res = set_roles(&mut r.owner, sid, bob, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_eq!(joined(&mut r, &mut dora, &code).await, json!([]));

    let res = r
        .bob
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    assert_eq!(joined(&mut r, &mut emil, &code).await, json!([]));
}

/// The dialog offers one of these again, with the roles it gives.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn own_links_say_which_roles_they_give(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let with = link(&mut r.bob, sid, json!([r.regulars])).await;
    let without = link(&mut r.bob, sid, json!([])).await;

    let mut all = listed(&mut r.bob, sid, "invites/mine").await;
    all.sort_by_key(|(code, _)| *code != with);
    assert_eq!(all, [(with, json!([r.regulars])), (without, json!([]))]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_audit_log_names_the_roles_and_the_invite_page_does_not(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let code = link(&mut r.bob, sid, json!([r.regulars])).await;
    let log = entries(&mut r.owner, &sid.to_string(), "invite").await;
    assert_eq!(log[0]["action"], "invite.create");
    assert_eq!(log[0]["target"]["name"], code.as_str());
    assert_eq!(
        log[0]["changes"],
        json!({ "roles": { "old": [], "new": ["Stammgäste"] } })
    );
    // The link Cara came in with, which gives none, is logged as before.
    assert_eq!(log[1]["action"], "invite.create");
    assert_eq!(log[1]["changes"], Value::Null);

    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    for path in ["", "/public"] {
        let res = dora
            .send(Method::GET, &format!("/api/invites/{code}{path}"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let shown = res.body.to_string();
        assert!(
            !shown.contains("role") && !shown.contains(&r.regulars),
            "{shown}"
        );
    }
}

/// GEL-157: whoever holds a custom role does not wait, also one from a link.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_from_the_link_ends_the_waiting_period(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let res = r
        .owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/safety"),
            Some(json!({ "wait_minutes": 60 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let with = link(&mut r.owner, sid, json!([r.regulars])).await;
    let without = link(&mut r.owner, sid, json!([])).await;
    for (email, name, code, waits) in [
        ("dora@example.com", "Dora", with, false),
        ("emil@example.com", "Emil", without, true),
    ] {
        let mut client = user(&pool, email, name).await;
        joined(&mut r, &mut client, &code).await;
        let detail = client
            .send(Method::GET, &format!("/api/servers/{sid}"), None)
            .await;
        assert_eq!(
            detail.body["waiting_until"].is_string(),
            waits,
            "{name}: {}",
            detail.body["waiting_until"]
        );
    }
}
