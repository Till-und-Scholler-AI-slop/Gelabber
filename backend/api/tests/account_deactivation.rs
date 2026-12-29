//! GEL-287: deactivating your own account (`POST /api/me/deactivate`) and
//! restoring it by signing in with `restore: true`. The provider's side is
//! in `oidc.rs`.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::auth::tokens::{self, Purpose};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::authenticator::{self, Authenticator};
use common::ws::{self, connect};
use common::{Client, Response, SESSION};

const ADA: &str = "ada@example.com";
const BOB: &str = "bob@example.com";
const CARA: &str = "cara@example.com";
const LENA: &str = "lena@example.com";
const PASSWORD: &str = "correct horse";

/// The close frame's code when the session ended (GEL-83).
const SESSION_ENDED: u16 = 4401;

fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    authenticator::available(&mut state);
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state.limits.auth_per_min = 1000;
    state
}

async fn browser(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    client
}

async fn signed_up(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = browser(state).await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn post(client: &mut Client, path: &str, body: Value) -> Response {
    client.send(Method::POST, path, Some(body)).await
}

async fn deactivate(client: &mut Client, body: Value) -> Response {
    post(client, "/api/me/deactivate", body).await
}

/// Deactivates the client's account with its password.
async fn deactivated(client: &mut Client) {
    let res = deactivate(client, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn login(client: &mut Client, email: &str, restore: bool) -> Response {
    let body = json!({ "email": email, "password": PASSWORD, "mfa": true, "restore": restore });
    post(client, "/api/auth/login", body).await
}

#[track_caller]
fn refused_as_deactivated(res: &Response) {
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "error": "account_deactivated", "message": "This account is deactivated." })
    );
    assert!(res.set_cookie(SESSION).is_none());
}

#[track_caller]
fn peer_deactivated(res: &Response) {
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "error": "user_deactivated", "message": "This account is deactivated." })
    );
}

async fn is_deactivated(pool: &PgPool, email: &str) -> bool {
    sqlx::query_scalar("SELECT deactivated_at IS NOT NULL FROM users WHERE email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn create_server(client: &mut Client, name: &str) -> String {
    let res = post(client, "/api/servers", json!({ "name": name })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn join(owner: &mut Client, member: &mut Client, server_id: &str) {
    let path = format!("/api/servers/{server_id}/invites");
    let res = post(owner, &path, json!({})).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let code = res.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// The member row of `user_id` in `server_id`, as `viewer` lists it.
async fn member_row(viewer: &mut Client, server_id: &str, user_id: &str) -> Value {
    let res = viewer
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["user_id"] == user_id)
        .unwrap_or_else(|| panic!("{user_id} not listed: {}", res.body))
        .clone()
}

async fn server_ids(client: &mut Client) -> Vec<String> {
    let res = client.send(Method::GET, "/api/servers", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut ids: Vec<String> = res
        .body
        .as_array()
        .unwrap_or_else(|| panic!("no server list: {}", res.body))
        .iter()
        .map(|server| server["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

async fn friend_ids(client: &mut Client) -> Vec<String> {
    let res = client.send(Method::GET, "/api/friends", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["friends"]
        .as_array()
        .unwrap()
        .iter()
        .map(|friend| friend["user"]["id"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_owner_of_servers_is_told_which_ones(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let server_id = create_server(&mut ada, "Wohnzimmer").await;

    let res = deactivate(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "owns_servers");
    assert_eq!(
        res.body["servers"],
        json!([{ "id": server_id, "name": "Wohnzimmer", "member_count": 1 }])
    );
    assert!(!is_deactivated(&pool, ADA).await);
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_wrong_or_missing_password_changes_nothing(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;

    let res = deactivate(&mut ada, json!({ "password": "wrong horse" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "password": "wrong" }));
    let res = deactivate(&mut ada, json!({})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "password": "required" }));

    assert!(!is_deactivated(&pool, ADA).await);
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deactivating_signs_out_every_device(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let mut phone = browser(&state).await;
    assert_eq!(login(&mut phone, ADA, false).await.status, StatusCode::OK);
    let mut ws_state = common::ws_state(pool.clone());
    ws_state.limits.auth_per_min = 1000;
    let addr = common::serve_ws_state(ws_state).await;
    let mut phone_ws = connect(addr, &phone).await;
    ws::registered(&mut phone_ws).await;

    let res = deactivate(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body["csrf_token"].is_string(), "{}", res.body);
    assert!(
        res.set_cookie(SESSION)
            .is_some_and(|cookie| cookie.contains("Max-Age=0")),
        "{:?}",
        res.headers
    );

    assert_eq!(
        ws::close_frame(&mut phone_ws).await,
        Some((SESSION_ENDED, "signed_out".to_owned()))
    );
    for client in [&mut ada, &mut phone] {
        let res = client.send(Method::GET, "/api/me", None).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    }
    assert!(is_deactivated(&pool, ADA).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_in_without_restore_changes_nothing(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    deactivated(&mut ada).await;

    let mut again = browser(&state).await;
    refused_as_deactivated(&login(&mut again, ADA, false).await);
    // Without the right password nothing tells the account apart.
    let res = post(
        &mut again,
        "/api/auth/login",
        json!({ "email": ADA, "password": "wrong horse", "restore": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    assert_eq!(res.body["error"], "invalid_credentials");
    assert!(is_deactivated(&pool, ADA).await);
    assert_eq!(again.bootstrap().await.body["user"], Value::Null);

    // A reset link neither sets the password nor gets used up.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(ADA)
        .fetch_one(&pool)
        .await
        .unwrap();
    let token = tokens::issue(&pool, id, Purpose::ResetPassword)
        .await
        .unwrap();
    let reset = |restore: bool| json!({ "token": token, "password": "battery staple", "mfa": true, "restore": restore });
    let res = post(&mut again, "/api/auth/password-reset/confirm", reset(false)).await;
    refused_as_deactivated(&res);
    assert_eq!(
        login(&mut again, ADA, false).await.body["error"],
        "account_deactivated"
    );
    let res = post(&mut again, "/api/auth/password-reset/confirm", reset(true)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(!is_deactivated(&pool, ADA).await);
    assert_eq!(again.bootstrap().await.body["user"]["email"], ADA);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn restoring_brings_back_servers_and_friends(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let mut bob = signed_up(&state, BOB, "Bob").await;
    let ada_id = ada.user_id().to_owned();
    let bob_id = bob.user_id().to_owned();
    let server_id = create_server(&mut bob, "Team").await;
    join(&mut bob, &mut ada, &server_id).await;
    ada.befriend(&bob_id).await;
    let servers = server_ids(&mut ada).await;
    assert_eq!(friend_ids(&mut ada).await, std::slice::from_ref(&bob_id));
    deactivated(&mut ada).await;

    let mut again = browser(&state).await;
    let res = login(&mut again, ADA, true).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["id"], ada_id.as_str());
    assert!(!is_deactivated(&pool, ADA).await);
    assert_eq!(server_ids(&mut again).await, servers);
    assert_eq!(friend_ids(&mut again).await, [bob_id]);
    assert_eq!(friend_ids(&mut bob).await, std::slice::from_ref(&ada_id));
    let row = member_row(&mut bob, &server_id, &ada_id).await;
    assert_eq!(row["deactivated"], false, "{row}");
    // Signing in again later needs no restore.
    let mut later = browser(&state).await;
    assert_eq!(login(&mut later, ADA, false).await.status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn with_two_factor_the_code_step_restores(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;
    let res = deactivate(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "code": "required" }));
    let code = app.unused_code(&pool).await;
    let res = deactivate(&mut ada, json!({ "password": PASSWORD, "code": code })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let mut again = browser(&state).await;
    refused_as_deactivated(&login(&mut again, ADA, false).await);
    let res = login(&mut again, ADA, true).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["mfa_required"], true, "{}", res.body);
    // The ticket alone restores nothing.
    assert!(is_deactivated(&pool, ADA).await);
    let ticket = res.body["ticket"].as_str().unwrap().to_owned();
    let code = app.unused_code(&pool).await;
    let res = post(
        &mut again,
        "/api/auth/login/mfa",
        json!({ "ticket": ticket, "code": code }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.set_cookie(SESSION).is_some());
    assert!(!is_deactivated(&pool, ADA).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ticket_from_before_the_deactivation_signs_nobody_in(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;
    let mut other = browser(&state).await;
    let res = login(&mut other, ADA, false).await;
    let ticket = res.body["ticket"].as_str().unwrap().to_owned();
    let code = app.unused_code(&pool).await;
    let res = deactivate(&mut ada, json!({ "password": PASSWORD, "code": code })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let code = app.unused_code(&pool).await;
    let res = post(
        &mut other,
        "/api/auth/login/mfa",
        json!({ "ticket": ticket, "code": code }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    assert!(is_deactivated(&pool, ADA).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_operator_block_wins_over_restore(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let ada_id = ada.user_id().to_owned();
    deactivated(&mut ada).await;
    let mut lena = signed_up(&state, LENA, "Lena").await;
    let res = post(
        &mut lena,
        &format!("/api/operator/accounts/{ada_id}/disable"),
        json!({ "reason": "Spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["status"], "disabled");

    let mut again = browser(&state).await;
    for restore in [false, true] {
        let res = login(&mut again, ADA, restore).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "account_disabled");
        assert_eq!(res.body["reason"], "Spam");
    }
    assert!(is_deactivated(&pool, ADA).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_new_reaches_a_deactivated_account(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let mut bob = signed_up(&state, BOB, "Bob").await;
    let mut cara = signed_up(&state, CARA, "Cara").await;
    let ada_id = ada.user_id().to_owned();
    let server_id = create_server(&mut bob, "Team").await;
    join(&mut bob, &mut ada, &server_id).await;
    join(&mut bob, &mut cara, &server_id).await;
    // Cara and Ada already write each other; that DM stays.
    common::befriend(&pool, cara.user_id(), &ada_id).await;
    let res = post(&mut cara, "/api/dms", json!({ "user_id": ada_id })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let dm_id = res.body["id"].as_str().unwrap().to_owned();
    let username: String = sqlx::query_scalar("SELECT username FROM users WHERE email = $1")
        .bind(ADA)
        .fetch_one(&pool)
        .await
        .unwrap();
    let friends = cara.send(Method::GET, "/api/friends", None).await;
    assert_eq!(friends.body["friends"][0].get("deactivated"), None);
    deactivated(&mut ada).await;

    // A friend stays on the list, told apart from those one can invite
    // (GEL-123).
    let friends = cara.send(Method::GET, "/api/friends", None).await;
    assert_eq!(friends.body["friends"][0]["deactivated"], true);

    peer_deactivated(&post(&mut bob, "/api/dms", json!({ "user_id": ada_id })).await);
    peer_deactivated(
        &post(
            &mut bob,
            "/api/friends/requests",
            json!({ "user_id": ada_id }),
        )
        .await,
    );
    peer_deactivated(
        &post(
            &mut bob,
            "/api/friends/requests",
            json!({ "username": username }),
        )
        .await,
    );
    let transfer = format!("/api/servers/{server_id}/transfer");
    peer_deactivated(&post(&mut bob, &transfer, json!({ "user_id": ada_id })).await);
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM servers WHERE id = $1::uuid")
        .bind(&server_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(owner.to_string(), bob.user_id());
    let open: i64 = sqlx::query_scalar("SELECT count(*) FROM friend_requests")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(open, 0);

    // What existed stays: the DM opens and reads as before.
    let res = post(&mut cara, "/api/dms", json!({ "user_id": ada_id })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], dm_id.as_str());
    let res = cara
        .send(
            Method::GET,
            &format!("/api/channels/{dm_id}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Members and the card see the label; the others stay as they are.
    let row = member_row(&mut bob, &server_id, &ada_id).await;
    assert_eq!(row["deactivated"], true, "{row}");
    let row = member_row(&mut bob, &server_id, cara.user_id()).await;
    assert_eq!(row["deactivated"], false, "{row}");
    let res = bob
        .send(Method::GET, &format!("/api/users/{ada_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["deactivated"], true, "{}", res.body);
    let res = bob
        .send(Method::GET, &format!("/api/users/{}", cara.user_id()), None)
        .await;
    assert_eq!(res.body["deactivated"], false, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn operators_see_and_filter_deactivated_accounts(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA, "Ada").await;
    let mut bob = signed_up(&state, BOB, "Bob").await;
    signed_up(&state, CARA, "Cara").await;
    let mut lena = signed_up(&state, LENA, "Lena").await;
    deactivated(&mut ada).await;
    deactivated(&mut bob).await;
    // Bob is disabled as well, which wins.
    let res = post(
        &mut lena,
        &format!("/api/operator/accounts/{}/disable", bob.user_id()),
        json!({ "reason": "Spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let status_of = |res: &Response, email: &str| {
        res.body["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|account| account["email"] == email)
            .map(|account| account["status"].clone())
    };
    let res = lena.send(Method::GET, "/api/operator/accounts", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(status_of(&res, ADA), Some(json!("deactivated")));
    assert_eq!(status_of(&res, BOB), Some(json!("disabled")));
    assert_eq!(status_of(&res, CARA), Some(json!("active")));

    let res = lena
        .send(
            Method::GET,
            "/api/operator/accounts?filter=deactivated",
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["total"], 1, "{}", res.body);
    assert_eq!(status_of(&res, ADA), Some(json!("deactivated")));
    let res = lena
        .send(Method::GET, "/api/operator/accounts?filter=disabled", None)
        .await;
    assert_eq!(res.body["total"], 1, "{}", res.body);
    assert_eq!(status_of(&res, BOB), Some(json!("disabled")));
}
