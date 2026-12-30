//! Several accounts signed in on one browser (GEL-281): "Add account"
//! keeps the session in use waiting in its own cookie, a switch swaps it
//! with the one in use, signing out ends only the account in use, and
//! "Sign out of all accounts" ends every one. At most five.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{Client, SESSION};

async fn signed_in(pool: PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn add_account(client: &mut Client, email: &str, name: &str) -> String {
    let res = client
        .send(Method::POST, "/api/auth/accounts/add", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client.user_id().to_owned()
}

/// `(name, current)` of each listed account, in the list's order.
async fn accounts(client: &mut Client) -> Vec<(String, bool)> {
    let res = client.send(Method::GET, "/api/auth/accounts", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["max"], 5);
    res.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| {
            (
                account["name"].as_str().unwrap().to_owned(),
                account["current"].as_bool().unwrap(),
            )
        })
        .collect()
}

async fn who(client: &mut Client) -> Value {
    client.bootstrap().await.body["user"]["name"].clone()
}

async fn sessions(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn listed(entries: &[(&str, bool)]) -> Vec<(String, bool)> {
    entries
        .iter()
        .map(|(name, current)| ((*name).to_owned(), *current))
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn adding_an_account_keeps_the_first_signed_in(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "ada@example.com", "Ada").await;
    let ada = client.user_id().to_owned();

    let res = client
        .send(Method::POST, "/api/auth/accounts/add", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(
        !client.jar.contains_key(SESSION),
        "the browser is signed out"
    );
    assert_eq!(who(&mut client).await, Value::Null);
    assert_eq!(accounts(&mut client).await, listed(&[("Ada", false)]));

    let res = client
        .register("bob@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(sessions(&pool).await, 2, "Bob's sign-in ended no session");
    assert_eq!(
        accounts(&mut client).await,
        listed(&[("Bob", true), ("Ada", false)])
    );

    // The browser's push subscription stays with Ada's waiting session.
    sqlx::query(
        "INSERT INTO push_subscriptions (endpoint, user_id, session_hash, p256dh, auth) \
         SELECT 'https://push.example/1', user_id, token_hash, 'k', 'a' \
         FROM sessions WHERE user_id = $1::uuid",
    )
    .bind(&ada)
    .execute(&pool)
    .await
    .unwrap();
    let res = client.send(Method::GET, "/api/auth/accounts", None).await;
    let push: Vec<bool> = res.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| account["push"].as_bool().unwrap())
        .collect();
    assert_eq!(push, [false, true]);

    let res = client
        .send(
            Method::POST,
            "/api/auth/accounts/switch",
            Some(json!({ "user_id": ada })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");
    assert_eq!(who(&mut client).await, "Ada");
    assert_eq!(
        accounts(&mut client).await,
        listed(&[("Ada", true), ("Bob", false)])
    );
    // The CSRF token the switch answered works for the next write.
    let res = client
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "status_text": "back" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_ends_only_the_account_in_use(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "ada@example.com", "Ada").await;
    let ada = client.user_id().to_owned();
    add_account(&mut client, "bob@example.com", "Bob").await;

    let res = client.send(Method::POST, "/api/auth/logout", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(sessions(&pool).await, 1);
    assert_eq!(accounts(&mut client).await, listed(&[("Ada", false)]));

    let res = client
        .send(
            Method::POST,
            "/api/auth/accounts/switch",
            Some(json!({ "user_id": ada })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(who(&mut client).await, "Ada");
    assert_eq!(accounts(&mut client).await, listed(&[("Ada", true)]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_of_all_accounts_ends_every_session(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "ada@example.com", "Ada").await;
    add_account(&mut client, "bob@example.com", "Bob").await;
    add_account(&mut client, "cy@example.com", "Cy").await;
    assert_eq!(sessions(&pool).await, 3);

    let res = client
        .send(Method::POST, "/api/auth/accounts/logout", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(sessions(&pool).await, 0);
    assert_eq!(who(&mut client).await, Value::Null);
    assert_eq!(accounts(&mut client).await, listed(&[]));
    assert!(
        client.jar.keys().all(|name| name == common::CSRF),
        "{:?}",
        client.jar
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn at_most_five_accounts(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "a1@example.com", "A1").await;
    for n in 2..=5 {
        add_account(&mut client, &format!("a{n}@example.com"), &format!("A{n}")).await;
    }
    assert_eq!(accounts(&mut client).await.len(), 5);

    let res = client
        .send(Method::POST, "/api/auth/accounts/add", None)
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "accounts_full");
    assert_eq!(who(&mut client).await, "A5", "still signed in");
    assert_eq!(sessions(&pool).await, 5);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_signed_out_elsewhere_leaves_the_list(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "ada@example.com", "Ada").await;
    let ada = client.user_id().to_owned();
    add_account(&mut client, "bob@example.com", "Bob").await;

    sqlx::query("DELETE FROM sessions WHERE user_id = $1::uuid")
        .bind(&ada)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(accounts(&mut client).await, listed(&[("Bob", true)]));
    assert!(!client.jar.contains_key("gelabber_parked_1"));

    let res = client
        .send(
            Method::POST,
            "/api/auth/accounts/switch",
            Some(json!({ "user_id": ada })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(who(&mut client).await, "Bob");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_in_again_to_a_waiting_account_lists_it_once(pool: PgPool) {
    let mut client = signed_in(pool.clone(), "ada@example.com", "Ada").await;
    let res = client
        .send(Method::POST, "/api/auth/accounts/add", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = client.login("ada@example.com", "test-pass-123").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    assert_eq!(accounts(&mut client).await, listed(&[("Ada", true)]));
    assert_eq!(sessions(&pool).await, 1, "the waiting duplicate ended");
}
