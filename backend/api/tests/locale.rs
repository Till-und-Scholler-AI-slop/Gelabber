//! Issue #515: every account has a language. Registration picks it, the
//! account changes it with `PUT /api/me/locale`, and the account's sockets
//! hear about it (`lc`). The time format (GEL-260) goes the same way (`tf`).

use crate::common;

use std::time::Duration;

use axum::http::header::ACCEPT_LANGUAGE;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, connect, until};

const PASSWORD: &str = "test-pass-123";

fn body(email: &str, locale: Option<&str>) -> Value {
    let mut body = json!({ "email": email, "password": PASSWORD, "name": "Ada", "username": common::unused_username("Ada") });
    if let Some(locale) = locale {
        body["locale"] = json!(locale);
    }
    body
}

async fn register(
    pool: &PgPool,
    email: &str,
    locale: Option<&str>,
    accept_language: Option<&str>,
) -> (Client, common::Response) {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client
        .send_with(
            Method::POST,
            "/api/auth/register",
            Some(body(email, locale)),
            |request| {
                if let Some(value) = accept_language {
                    request
                        .headers_mut()
                        .unwrap()
                        .insert(ACCEPT_LANGUAGE, value.parse().unwrap());
                }
            },
        )
        .await;
    (client, res)
}

async fn put_locale(client: &mut Client, body: Value) -> common::Response {
    client.send(Method::PUT, "/api/me/locale", Some(body)).await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn registration_takes_the_field_then_the_header_then_german(pool: PgPool) {
    let (_, res) = register(&pool, "a@example.com", Some("en"), Some("de-DE")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["user"]["locale"], "en");

    let (_, res) = register(&pool, "b@example.com", None, Some("en-US")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["user"]["locale"], "en");

    let (_, res) = register(&pool, "c@example.com", None, Some("fr-FR, de;q=0.5")).await;
    assert_eq!(res.body["user"]["locale"], "de");

    let (_, res) = register(&pool, "d@example.com", None, Some("fr-FR")).await;
    assert_eq!(res.body["user"]["locale"], "en");

    // Neither, as from a script: the API's default.
    let (mut client, res) = register(&pool, "e@example.com", None, None).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["user"]["locale"], "de");
    let session = client.bootstrap().await;
    assert_eq!(session.body["user"]["locale"], "de");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unknown_language_fails_registration(pool: PgPool) {
    for locale in ["fr", "", "EN", "en-GB"] {
        let (client, res) = register(&pool, "a@example.com", Some(locale), Some("en")).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["error"], "validation_failed");
        assert_eq!(res.body["fields"], json!({ "locale": "invalid" }));
        assert!(client.user_id.is_none());
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_changes_its_language(pool: PgPool) {
    let (mut ada, _) = register(&pool, "ada@example.com", None, None).await;
    let (mut bob, _) = register(&pool, "bob@example.com", None, None).await;

    let res = put_locale(&mut ada, json!({ "locale": "en" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "locale": "en", "time_format": "auto" }));
    let session = ada.bootstrap().await;
    assert_eq!(session.body["user"]["locale"], "en");
    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["locale"], "en");
    // Only her own account.
    let session = bob.bootstrap().await;
    assert_eq!(session.body["user"]["locale"], "de");
    // Nobody else sees it.
    let profile = bob
        .send(Method::GET, &format!("/api/users/{}", ada.user_id()), None)
        .await;
    assert!(profile.body.get("locale").is_none(), "{}", profile.body);

    let res = put_locale(&mut ada, json!({ "locale": "de" })).await;
    assert_eq!(res.body, json!({ "locale": "de", "time_format": "auto" }));
    let session = ada.bootstrap().await;
    assert_eq!(session.body["user"]["locale"], "de");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_language_change_is_validated_and_guarded(pool: PgPool) {
    let (mut ada, _) = register(&pool, "ada@example.com", None, None).await;

    for (body, code) in [
        (json!({}), "required"),
        (json!({ "locale": null }), "required"),
        (json!({ "locale": "fr" }), "invalid"),
        (json!({ "locale": "" }), "invalid"),
    ] {
        let res = put_locale(&mut ada, body.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(res.body["error"], "validation_failed");
        assert_eq!(res.body["fields"], json!({ "locale": code }), "{body}");
    }

    let csrf = ada.csrf.take();
    let res = put_locale(&mut ada, json!({ "locale": "en" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "csrf_invalid");
    ada.csrf = csrf;

    let mut stranger = Client::new(pool.clone());
    stranger.bootstrap().await;
    let res = put_locale(&mut stranger, json!({ "locale": "en" })).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    assert_eq!(res.body["error"], "unauthenticated");

    let session = ada.bootstrap().await;
    assert_eq!(session.body["user"]["locale"], "de");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_sockets_hear_the_new_language(pool: PgPool) {
    let (mut ada, _) = register(&pool, "ada@example.com", None, None).await;
    let (bob, _) = register(&pool, "bob@example.com", None, None).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut first = connect(addr, &ada).await;
    let mut other = connect(addr, &bob).await;
    for ws in [&mut first, &mut other] {
        ws::registered(ws).await;
    }

    let res = put_locale(&mut ada, json!({ "locale": "en" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let frame = until(&mut first, |f| f["op"] == "lc").await;
    assert_eq!(frame, json!({ "op": "lc", "l": "en" }));
    let heard = ws::within(&mut other, Duration::from_millis(200), |f| f["op"] == "lc").await;
    assert_eq!(heard, None, "language of another account");
}

/// GEL-260: the time format follows the language until the account picks a
/// clock, and each of the two changes without the other.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_picks_its_time_format(pool: PgPool) {
    let (mut ada, res) = register(&pool, "ada@example.com", Some("en"), None).await;
    let (mut bob, _) = register(&pool, "bob@example.com", None, None).await;
    assert_eq!(res.body["user"]["time_format"], "auto");

    for format in ["h12", "h23", "auto", "h12"] {
        let res = put_locale(&mut ada, json!({ "time_format": format })).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body, json!({ "locale": "en", "time_format": format }));
        let me = ada.send(Method::GET, "/api/me", None).await;
        assert_eq!(me.body["time_format"], format);
    }
    // The language alone leaves the clock as it is.
    let res = put_locale(&mut ada, json!({ "locale": "de" })).await;
    assert_eq!(res.body, json!({ "locale": "de", "time_format": "h12" }));
    let res = put_locale(&mut ada, json!({ "locale": "en", "time_format": "h23" })).await;
    assert_eq!(res.body, json!({ "locale": "en", "time_format": "h23" }));

    let me = bob.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["time_format"], "auto", "another account's");
    let profile = bob
        .send(Method::GET, &format!("/api/users/{}", ada.user_id()), None)
        .await;
    assert!(
        profile.body.get("time_format").is_none(),
        "{}",
        profile.body
    );

    // One bad field saves neither.
    let res = put_locale(&mut ada, json!({ "locale": "de", "time_format": "24h" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "time_format": "invalid" }));
    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["locale"], "en");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_sockets_hear_the_new_time_format(pool: PgPool) {
    let (mut ada, _) = register(&pool, "ada@example.com", None, None).await;
    let (bob, _) = register(&pool, "bob@example.com", None, None).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut first = connect(addr, &ada).await;
    let mut other = connect(addr, &bob).await;
    for ws in [&mut first, &mut other] {
        ws::registered(ws).await;
    }

    let res = put_locale(&mut ada, json!({ "time_format": "h12" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // The language did not change, so nothing says it did.
    let frame = until(&mut first, |f| f["op"] == "tf" || f["op"] == "lc").await;
    assert_eq!(frame, json!({ "op": "tf", "f": "h12" }));
    let heard = ws::within(&mut other, Duration::from_millis(200), |f| f["op"] == "tf").await;
    assert_eq!(heard, None, "time format of another account");
}
