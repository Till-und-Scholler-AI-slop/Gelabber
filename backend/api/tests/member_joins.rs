//! How each member joined (GEL-166): every join path records its source,
//! and only moderators read it at `GET /api/servers/{id}/members/joins`.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::account::deletion;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const PASSWORD: &str = "correct horse";

/// The directory is on; the purge worker is off, so the test runs it.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.directory = true;
    state.workers.account_purge = None;
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn id_of(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

async fn create_server(client: &mut Client, name: &str) -> Uuid {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().parse().unwrap()
}

async fn invite(client: &mut Client, server: Uuid) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

async fn join_by_invite(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn list_in_directory(client: &mut Client, server: Uuid, join_mode: &str) {
    let res = client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/listing"),
            Some(json!({
                "listed": true,
                "description": "Kommt vorbei.",
                "language": "de",
                "join_mode": join_mode,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn joins(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{server}/members/joins"),
            None,
        )
        .await
}

/// The list as a moderator reads it.
async fn joins_ok(client: &mut Client, server: Uuid) -> Value {
    let res = joins(client, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

fn entry(list: &Value, user: Uuid) -> &Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|e| e["user_id"] == user.to_string())
        .unwrap_or_else(|| panic!("no entry for {user} in {list}"))
}

#[sqlx::test]
async fn each_join_path_records_its_source(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let mut dora = registered(&state, "dora@example.test", "Dora").await;
    let server = create_server(&mut ada, "Werkstatt").await;

    let code = invite(&mut ada, server).await;
    join_by_invite(&mut bob, &code).await;
    list_in_directory(&mut ada, server, "open").await;
    let res = cara
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/join"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    list_in_directory(&mut ada, server, "request").await;
    let res = dora
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/request"),
            Some(json!({ "message": "" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!(
                "/api/servers/{server}/join-requests/{}/accept",
                id_of(&dora)
            ),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let list = joins_ok(&mut ada, server).await;
    let ada_id = id_of(&ada).to_string();
    assert_eq!(
        list,
        json!([
            {"user_id": ada_id, "via": "created", "invite_code": null, "invited_by": null},
            {"user_id": bob.user_id(), "via": "invite", "invite_code": code,
             "invited_by": {"id": ada_id, "name": "Ada"}},
            {"user_id": cara.user_id(), "via": "directory", "invite_code": null, "invited_by": null},
            {"user_id": dora.user_id(), "via": "request", "invite_code": null, "invited_by": null},
        ]),
        "{list}"
    );
}

/// The code stays when the inviter's account goes; their name does not,
/// from the moment they delete it, and the purge leaves the entry intact.
#[sqlx::test]
async fn a_deleted_inviter_leaves_the_code_without_a_name(pool: PgPool) {
    // Without a grace period (GEL-291): phase one runs at once.
    let mut state = state(pool);
    state.account_deletion_grace_days = 0;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    join_by_invite(&mut bob, &invite(&mut ada, server).await).await;
    let bobs = invite(&mut bob, server).await;
    join_by_invite(&mut cara, &bobs).await;
    let bob_id = id_of(&bob);

    let list = joins_ok(&mut ada, server).await;
    assert_eq!(
        entry(&list, id_of(&cara))["invited_by"],
        json!({"id": bob_id, "name": "Bob"}),
        "{list}"
    );

    let res = bob
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": PASSWORD, "keep_messages": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let gone = json!({
        "user_id": cara.user_id(), "via": "invite", "invite_code": bobs, "invited_by": null,
    });
    let list = joins_ok(&mut ada, server).await;
    assert_eq!(entry(&list, id_of(&cara)), &gone, "{list}");

    deletion::purge_pending(&state).await.unwrap();
    let purged: bool = sqlx::query_scalar("SELECT purged_at IS NOT NULL FROM users WHERE id = $1")
        .bind(bob_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(purged, "Bob's account was not purged");
    let list = joins_ok(&mut ada, server).await;
    assert_eq!(entry(&list, id_of(&cara)), &gone, "{list}");
}

#[sqlx::test]
async fn only_moderators_read_the_joins(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut eve = registered(&state, "eve@example.test", "Eve").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    join_by_invite(&mut bob, &invite(&mut ada, server).await).await;

    let res = joins(&mut bob, server).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = joins(&mut eve, server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // moderate_members (256) on a role of Bob's opens it.
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, 'Moderation', 'blue', 256, 0) RETURNING id",
    )
    .bind(server)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(id_of(&bob))
    .bind(role)
    .execute(&pool)
    .await
    .unwrap();
    let list = joins_ok(&mut bob, server).await;
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
}

/// A member from before the source was recorded has no entry; the clients
/// show "Unknown" for them.
#[sqlx::test]
async fn a_member_without_a_recorded_source_is_left_out(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
        .bind(server)
        .bind(id_of(&bob))
        .execute(&pool)
        .await
        .unwrap();

    let list = joins_ok(&mut ada, server).await;
    assert_eq!(
        list,
        json!([{"user_id": ada.user_id(), "via": "created", "invite_code": null, "invited_by": null}]),
        "{list}"
    );
}
