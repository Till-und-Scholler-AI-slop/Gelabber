//! Short SFU join tickets (issue 11). Session + join_voice + voice channel.

use crate::common::{self, create_server, registered};

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::json;
use sqlx::PgPool;

use common::Client;

async fn owner_with_voice(state: &AppState) -> (Client, String, String, String) {
    let mut owner = registered(state, "owner@example.com", "Ada").await;
    let server = create_server(&mut owner, "Team").await;
    let server_id = server["id"].as_str().unwrap().to_owned();
    let voice = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/channels"),
            Some(json!({ "name": "Lounge", "kind": "voice" })),
        )
        .await;
    assert_eq!(voice.status, StatusCode::CREATED, "{}", voice.body);
    let text_id = server["channels"][0]["id"].as_str().unwrap().to_owned();
    (
        owner,
        server_id,
        voice.body["id"].as_str().unwrap().to_owned(),
        text_id,
    )
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ticket_requires_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = client
        .send(
            Method::POST,
            "/api/channels/00000000-0000-0000-0000-000000000001/media-ticket",
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ticket_rejects_text_channel(pool: PgPool) {
    let (mut owner, _, _, text_id) = owner_with_voice(&common::state(pool)).await;
    let res = owner
        .send(
            Method::POST,
            &format!("/api/channels/{text_id}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.body);
    assert_eq!(res.body["error"], "bad_request");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ticket_hides_foreign_channel(pool: PgPool) {
    let (_, _, voice_id, _) = owner_with_voice(&common::state(pool.clone())).await;
    let mut stranger = Client::new(pool);
    stranger.bootstrap().await;
    stranger
        .register("other@example.com", "test-pass-123", "Eve")
        .await;
    let res = stranger
        .send(
            Method::POST,
            &format!("/api/channels/{voice_id}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ticket_is_short_and_stored_in_redis(pool: PgPool) {
    // Without Redis this fails, like every test that needs it.
    let mut conn = common::redis().await;

    let (mut owner, _, voice_id, _) = owner_with_voice(&common::ws_state(pool)).await;
    let res = owner
        .send(
            Method::POST,
            &format!("/api/channels/{voice_id}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ticket = res.body["ticket"].as_str().expect("ticket");
    assert_eq!(ticket.len(), 12);
    assert!(
        ticket
            .bytes()
            .all(|b| b"abcdefghjkmnpqrstuvwxyz23456789".contains(&b))
    );
    assert_eq!(res.body["media_path"], "/media/ws");
    assert_eq!(res.body["expires_in"], 30);

    let raw: Option<String> = redis::cmd("GET")
        .arg(format!("gb:mt:{ticket}"))
        .query_async(&mut conn)
        .await
        .unwrap();
    assert!(raw.is_some(), "ticket should be in Redis");
}
