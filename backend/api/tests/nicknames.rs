//! Private nicknames (GEL-313): only their owner reads them, only a friend
//! gets one, what a nickname may be, that it outlives the friendship until
//! removed, and that only the owner's sockets hear of a change.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::ws::{self, connect, until, until_skipping};
use common::{Client, Response};

async fn person(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada and Bob, who are friends.
async fn friends(state: &AppState) -> (Client, Client) {
    let ada = person(state, "ada@example.com", "Ada").await;
    let bob = person(state, "bob@example.com", "Bob").await;
    ada.befriend(bob.user_id()).await;
    (ada, bob)
}

async fn name(client: &mut Client, user: &str, nickname: &str) -> Response {
    client
        .send(
            Method::PUT,
            &format!("/api/users/{user}/nickname"),
            Some(json!({ "nickname": nickname })),
        )
        .await
}

async fn unname(client: &mut Client, user: &str) -> Response {
    client
        .send(Method::DELETE, &format!("/api/users/{user}/nickname"), None)
        .await
}

async fn nicknames(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/me/nicknames", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn unfriend(client: &mut Client, user: &str) {
    let res = client
        .send(Method::DELETE, &format!("/api/friends/{user}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_reads_their_nicknames(pool: PgPool) {
    let state = common::state(pool);
    let (mut ada, mut bob) = friends(&state).await;
    let bob_id = bob.user_id().to_owned();

    let res = name(&mut ada, &bob_id, "  Bobbele ").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        nicknames(&mut ada).await,
        json!([{ "user_id": bob_id, "nickname": "Bobbele" }])
    );
    assert_eq!(nicknames(&mut bob).await, json!([]), "Bob is not told");

    // Setting it again replaces it.
    let res = name(&mut ada, &bob_id, "Bob der Baumeister").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        nicknames(&mut ada).await,
        json!([{ "user_id": bob_id, "nickname": "Bob der Baumeister" }])
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_a_friend_gets_a_nickname(pool: PgPool) {
    let state = common::state(pool);
    let (mut ada, _bob) = friends(&state).await;
    let cleo = person(&state, "cleo@example.com", "Cleo").await;
    let ada_id = ada.user_id().to_owned();

    let res = name(&mut ada, cleo.user_id(), "Cleo").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = name(&mut ada, &ada_id, "Ich").await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.body);
    let res = name(&mut ada, &uuid::Uuid::new_v4().to_string(), "Niemand").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(nicknames(&mut ada).await, json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nickname_has_one_to_32_characters(pool: PgPool) {
    let state = common::state(pool);
    let (mut ada, bob) = friends(&state).await;
    let bob_id = bob.user_id();

    for refused in ["x".repeat(33), "   ".to_owned(), "Bo\u{0}b".to_owned()] {
        let res = name(&mut ada, bob_id, &refused).await;
        assert_eq!(
            res.status,
            StatusCode::BAD_REQUEST,
            "{refused:?}: {}",
            res.body
        );
    }
    assert_eq!(nicknames(&mut ada).await, json!([]));

    // 32 characters, of which none is ASCII.
    let longest = "ö".repeat(32);
    let res = name(&mut ada, bob_id, &longest).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(nicknames(&mut ada).await[0]["nickname"], longest);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nickname_outlives_the_friendship_until_removed(pool: PgPool) {
    let state = common::state(pool);
    let (mut ada, bob) = friends(&state).await;
    let bob_id = bob.user_id().to_owned();
    let res = name(&mut ada, &bob_id, "Bobbele").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    unfriend(&mut ada, &bob_id).await;
    assert_eq!(
        nicknames(&mut ada).await,
        json!([{ "user_id": bob_id, "nickname": "Bobbele" }])
    );
    let res = name(&mut ada, &bob_id, "Ex").await;
    assert_eq!(
        res.status,
        StatusCode::FORBIDDEN,
        "no new one: {}",
        res.body
    );

    for _ in 0..2 {
        let res = unname(&mut ada, &bob_id).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    assert_eq!(nicknames(&mut ada).await, json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owners_sockets_hear_of_a_change(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let (mut ada, bob) = friends(&state).await;
    let bob_id = bob.user_id().to_owned();
    let mut ada_ws = connect(addr, &ada).await;
    let mut bob_ws = connect(addr, &bob).await;
    ws::registered(&mut ada_ws).await;
    ws::registered(&mut bob_ws).await;
    let nn = |f: &Value| f["op"] == "nn";
    let fr = |f: &Value| f["op"] == "fr";

    name(&mut ada, &bob_id, "Bobbele").await;
    assert_eq!(until(&mut ada_ws, nn).await, json!({ "op": "nn" }));
    // The same name again changes nothing and sends nothing. Ending the
    // friendship tells both, after anything sent before it.
    name(&mut ada, &bob_id, "Bobbele").await;
    unfriend(&mut ada, &bob_id).await;
    let (_, before) = until_skipping(&mut ada_ws, fr).await;
    assert!(!before.iter().any(nn), "{before:?}");
    let (_, before) = until_skipping(&mut bob_ws, fr).await;
    assert!(!before.iter().any(nn), "Bob is not told: {before:?}");

    unname(&mut ada, &bob_id).await;
    assert_eq!(until(&mut ada_ws, nn).await, json!({ "op": "nn" }));
}
