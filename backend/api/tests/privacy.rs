//! Whom an account takes message and friend requests from (GEL-320): the
//! settings route, its frame to the account's own sockets, and what a
//! profile tells the viewer about writing and asking the person. What the
//! settings refuse is in `dms.rs` and `friends.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, connect, until, until_skipping};

async fn person(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn privacy(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/privacy", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn change(client: &mut Client, body: Value) -> common::Response {
    client.send(Method::PUT, "/api/privacy", Some(body)).await
}

/// `owner` makes a server and each of `members` joins it.
async fn shared_server(owner: &mut Client, members: &mut [&mut Client]) -> String {
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Club" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    for member in members {
        let invite = owner
            .send(
                Method::POST,
                &format!("/api/servers/{server}/invites"),
                Some(json!({})),
            )
            .await;
        let code = invite.body["code"].as_str().unwrap();
        let res = member
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    server
}

/// `[can_message, can_friend]` on `viewer`'s view of `target`'s profile.
async fn buttons(viewer: &mut Client, target: &str) -> [bool; 2] {
    let res = viewer
        .send(Method::GET, &format!("/api/users/{target}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let flag = |field: &str| {
        res.body[field]
            .as_bool()
            .unwrap_or_else(|| panic!("{field}: {}", res.body))
    };
    [flag("can_message"), flag("can_friend")]
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_settings_start_open_and_a_put_changes_only_what_it_names(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    assert_eq!(
        privacy(&mut ada).await,
        json!({ "message_requests": true, "friend_requests": "everyone", "card_friends_only": false })
    );

    let res = change(&mut ada, json!({ "message_requests": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "message_requests": false, "friend_requests": "everyone", "card_friends_only": false })
    );
    let res = change(&mut ada, json!({ "friend_requests": "servers" })).await;
    assert_eq!(
        res.body,
        json!({ "message_requests": false, "friend_requests": "servers", "card_friends_only": false })
    );
    let res = change(&mut ada, json!({ "friend_requests": "friends" })).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.body);
    assert_eq!(
        privacy(&mut ada).await,
        json!({ "message_requests": false, "friend_requests": "servers", "card_friends_only": false })
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_own_sockets_hear_of_a_change(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let mut ada_ws = connect(addr, &ada).await;
    let mut bob_ws = connect(addr, &bob).await;
    ws::registered(&mut ada_ws).await;
    ws::registered(&mut bob_ws).await;
    let pv = |f: &Value| f["op"] == "pv";

    let res = change(&mut ada, json!({ "friend_requests": "code" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(until(&mut ada_ws, pv).await, json!({ "op": "pv" }));
    // Bob's next frame, a friend request by code, comes with nothing
    // before it.
    let res = bob.send(Method::GET, "/api/me/friend-code", None).await;
    let code = res.body["code"].as_str().unwrap().to_owned();
    let res = ada
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({ "code": code })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let (_, before) = until_skipping(&mut bob_ws, |f| f["op"] == "fr").await;
    assert!(!before.iter().any(pv), "{before:?}");
}

/// The buttons a profile offers follow the settings: a shared server
/// opens both until the person turns them off; friends write each other
/// but are friends already; oneself gets neither.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_profile_says_whether_the_viewer_may_write_or_ask(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let mut cara = person(&state, "cara@example.com", "Cara").await;
    shared_server(&mut ada, &mut [&mut bob, &mut cara]).await;
    let ada_id = ada.user_id().to_owned();
    cara.befriend(&ada_id).await;

    assert_eq!(buttons(&mut ada, &ada_id).await, [false, false], "oneself");
    assert_eq!(buttons(&mut bob, &ada_id).await, [true, true]);
    assert_eq!(buttons(&mut cara, &ada_id).await, [true, false], "a friend");

    let res = change(&mut ada, json!({ "message_requests": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(buttons(&mut bob, &ada_id).await, [false, true]);
    assert_eq!(buttons(&mut cara, &ada_id).await, [true, false], "a friend");
    for (setting, can_friend) in [("servers", true), ("code", false), ("none", false)] {
        let res = change(&mut ada, json!({ "friend_requests": setting })).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            buttons(&mut bob, &ada_id).await,
            [false, can_friend],
            "{setting}"
        );
    }
}

/// A DM that exists always opens, and a pending request between the two
/// can always be answered by asking back, whatever the settings say.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_existing_dm_and_a_pending_request_keep_their_buttons(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    shared_server(&mut ada, &mut [&mut bob]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    let res = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({ "user_id": bob_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let off = json!({ "message_requests": false, "friend_requests": "none" });
    let res = change(&mut ada, off).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(buttons(&mut bob, &ada_id).await, [true, true]);
    // Ada's own request to Bob stays hers to see, also once he takes none.
    let res = change(&mut bob, json!({ "friend_requests": "none" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(buttons(&mut ada, &bob_id).await, [true, true]);
}

/// A block takes both buttons away on both sides, and a deactivated
/// account offers neither.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_block_or_a_deactivation_offers_neither(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let mut cara = person(&state, "cara@example.com", "Cara").await;
    shared_server(&mut ada, &mut [&mut bob, &mut cara]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());

    let res = ada
        .send(Method::PUT, &format!("/api/users/me/blocks/{bob_id}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    assert_eq!(buttons(&mut bob, &ada_id).await, [false, false], "blocked");
    assert_eq!(buttons(&mut ada, &bob_id).await, [false, false], "blocker");

    sqlx::query("UPDATE users SET deactivated_at = now() WHERE id = $1::uuid")
        .bind(&ada_id)
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(
        buttons(&mut cara, &ada_id).await,
        [false, false],
        "deactivated"
    );
}
