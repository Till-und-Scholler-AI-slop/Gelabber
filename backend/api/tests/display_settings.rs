//! GEL-244: how an account's clients show messages, kept with the account
//! (`/api/me/display-settings`), and its sockets hear of a change (`ds`).

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, connect, registered, until};

const PATH: &str = "/api/me/display-settings";

async fn account(pool: &PgPool, email: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn get(client: &mut Client) -> Value {
    let res = client.send(Method::GET, PATH, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn put(client: &mut Client, body: Value) -> Value {
    let res = client.send(Method::PUT, PATH, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_change_keeps_the_switches_it_does_not_name(pool: PgPool) {
    let mut ada = account(&pool, "ada@example.com").await;
    let mut bob = account(&pool, "bob@example.com").await;
    let all_on = json!({ "autoplay_gifs": true, "link_previews": true, "reactions": true });
    assert_eq!(get(&mut ada).await, all_on);

    let saved = put(&mut ada, json!({ "autoplay_gifs": false })).await;
    let still = json!({ "autoplay_gifs": false, "link_previews": true, "reactions": true });
    assert_eq!(saved, still);
    let saved = put(
        &mut ada,
        json!({ "reactions": false, "link_previews": false }),
    )
    .await;
    let all_off = json!({ "autoplay_gifs": false, "link_previews": false, "reactions": false });
    assert_eq!(saved, all_off);
    let saved = put(&mut ada, json!({ "link_previews": true })).await;
    let cards = json!({ "autoplay_gifs": false, "link_previews": true, "reactions": false });
    assert_eq!(saved, cards);
    assert_eq!(get(&mut ada).await, cards);
    // Only her own account.
    assert_eq!(get(&mut bob).await, all_on);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signed_out_or_malformed_requests_change_nothing(pool: PgPool) {
    let mut ada = account(&pool, "ada@example.com").await;
    let res = ada
        .send(Method::PUT, PATH, Some(json!({ "reactions": "no" })))
        .await;
    assert!(res.status.is_client_error(), "{}", res.body);
    assert_eq!(get(&mut ada).await["reactions"], true);

    let mut nobody = Client::new(pool);
    nobody.bootstrap().await;
    for (method, body) in [
        (Method::GET, None),
        (Method::PUT, Some(json!({ "reactions": false }))),
    ] {
        let res = nobody.send(method, PATH, body).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_change_reaches_the_own_sockets_only(pool: PgPool) {
    let mut ada = account(&pool, "ada@example.com").await;
    let bob = account(&pool, "bob@example.com").await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut laptop = connect(addr, &ada).await;
    let mut phone = connect(addr, &ada).await;
    let mut other = connect(addr, &bob).await;
    for ws in [&mut laptop, &mut phone, &mut other] {
        registered(ws).await;
    }
    put(&mut ada, json!({ "link_previews": false })).await;
    for ws in [&mut laptop, &mut phone] {
        assert_eq!(until(ws, |f| f["op"] == "ds").await, json!({ "op": "ds" }));
    }
    let leak = ws::within(&mut other, Duration::from_millis(200), |f| f["op"] == "ds").await;
    assert_eq!(leak, None, "settings of another account");
}
