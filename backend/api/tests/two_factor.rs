//! GEL-258: two-factor sign-in with an authenticator app and recovery
//! codes. The provider's side is in `oidc.rs`, the operator's in
//! `operator.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::auth::tokens::{self, Purpose};
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::authenticator::{self, Authenticator};
use common::{Client, Response, SESSION};

const ADA: &str = "ada@example.com";
const PASSWORD: &str = "correct horse";

fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    authenticator::available(&mut state);
    // The tests of the code limit must not meet the per-address one.
    state.limits.auth_per_min = 1000;
    state
}

async fn browser(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    client
}

async fn signed_up(state: &AppState) -> Client {
    let mut client = browser(state).await;
    let res = client.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada with two-factor on, and her authenticator app.
async fn with_two_factor(state: &AppState) -> (Client, Authenticator) {
    let mut ada = signed_up(state).await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;
    (ada, app)
}

async fn post(client: &mut Client, path: &str, body: Value) -> Response {
    client.send(Method::POST, path, Some(body)).await
}

async fn login(client: &mut Client) -> Response {
    let body = json!({ "email": ADA, "password": PASSWORD, "mfa": true });
    post(client, "/api/auth/login", body).await
}

/// The ticket of a first step, which must not sign anyone in.
fn ticket(res: &Response) -> String {
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    assert_eq!(res.body["mfa_required"], true, "{}", res.body);
    assert!(res.body.get("user").is_none(), "{}", res.body);
    assert!(res.set_cookie(SESSION).is_none());
    res.body["ticket"].as_str().unwrap().to_owned()
}

async fn send_code(client: &mut Client, ticket: &str, code: &str) -> Response {
    let body = json!({ "ticket": ticket, "code": code });
    post(client, "/api/auth/login/mfa", body).await
}

#[track_caller]
fn refused(res: &Response, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "code": code }), "{}", res.body);
}

async fn methods(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/auth/methods", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["two_factor"].clone()
}

#[sqlx::test]
async fn setting_up_takes_a_code_and_gives_ten_recovery_codes(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state).await;
    assert_eq!(
        methods(&mut ada).await,
        json!({ "available": true, "since": null, "recovery_codes_left": 0 })
    );

    // A borrowed session alone must not lock the owner out.
    let res = post(&mut ada, "/api/auth/totp/setup", json!({})).await;
    assert_eq!(res.body["fields"]["current_password"], "required");
    let body = json!({ "current_password": PASSWORD });
    let res = post(&mut ada, "/api/auth/totp/setup", body.clone()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let app = Authenticator::scan(res.body["uri"].as_str().unwrap());
    let secret = res.body["secret"].as_str().unwrap().to_owned();
    assert!(res.body["uri"].as_str().unwrap().contains(&secret));
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_enc FROM user_totp")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(stored.len(), 20, "the secret is stored as it is");

    // Nothing is on before the first code was right.
    assert!(methods(&mut ada).await["since"].is_null());
    let res = login(&mut browser(&state).await).await;
    assert!(res.set_cookie(SESSION).is_some(), "{}", res.body);
    let confirm = "/api/auth/totp/confirm";
    let res = post(&mut ada, confirm, json!({})).await;
    refused(&res, "required");
    let res = post(&mut ada, confirm, json!({ "code": app.wrong_code() })).await;
    refused(&res, "wrong");

    let res = post(&mut ada, confirm, json!({ "code": app.code() })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let codes: Vec<String> = serde_json::from_value(res.body["recovery_codes"].clone()).unwrap();
    assert_eq!(codes.len(), 10);
    let on = methods(&mut ada).await;
    assert!(on["since"].is_string(), "{on}");
    assert_eq!(on["recovery_codes_left"], 10);

    // A second tab that still shows the setup changes nothing.
    for (path, body) in [
        ("/api/auth/totp/setup", body),
        (confirm, json!({ "code": app.code_in(1) })),
    ] {
        let res = post(&mut ada, path, body).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "two_factor_on");
    }
}

#[sqlx::test]
async fn the_password_alone_no_longer_signs_in(pool: PgPool) {
    let state = state(pool.clone());
    let (_ada, app) = with_two_factor(&state).await;

    let mut client = browser(&state).await;
    let ticket_one = ticket(&login(&mut client).await);
    assert!(client.bootstrap().await.body["user"].is_null());
    // The ticket is no session and no mailed token.
    let mut thief = browser(&state).await;
    let res = thief
        .send_with(Method::GET, "/api/me", None, |builder| {
            let cookie = format!("{SESSION}={ticket_one}").parse().unwrap();
            builder.headers_mut().unwrap().insert("cookie", cookie);
        })
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let body = json!({ "token": ticket_one, "password": "a brand new one", "mfa": true });
    let res = post(&mut thief, "/api/auth/password-reset/confirm", body).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);

    // Two devices may be between the steps at once.
    let mut phone = browser(&state).await;
    let ticket_two = ticket(&login(&mut phone).await);
    refused(&send_code(&mut client, &ticket_one, "").await, "required");
    refused(
        &send_code(&mut client, &ticket_one, &app.wrong_code()).await,
        "wrong",
    );
    let code = app.unused_code(&pool).await;
    let res = send_code(&mut client, &ticket_one, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA);
    assert_eq!(client.bootstrap().await.body["user"]["email"], ADA);

    // A code works once, a ticket too.
    refused(&send_code(&mut phone, &ticket_two, &code).await, "used");
    let res = send_code(&mut phone, &ticket_two, &app.code_in(1)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = send_code(&mut client, &ticket_one, &app.unused_code(&pool).await).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    assert_eq!(res.body["error"], "token_invalid");
}

#[sqlx::test]
async fn a_ticket_ends_after_five_minutes_and_with_the_password(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let mut client = browser(&state).await;

    let late = ticket(&login(&mut client).await);
    let left: f64 = sqlx::query_scalar(
        "SELECT EXTRACT(EPOCH FROM expires_at - now())::float8 FROM account_tokens",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((240.0..=300.0).contains(&left), "{left}");
    sqlx::query("UPDATE account_tokens SET expires_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let res = send_code(&mut client, &late, &app.unused_code(&pool).await).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);

    // Whoever knew the old password must not get in with it any more.
    let old = ticket(&login(&mut client).await);
    let body = json!({
        "current_password": PASSWORD,
        "password": "a brand new one",
        "code": app.unused_code(&pool).await,
    });
    let res = post(&mut ada, "/api/auth/password", body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = send_code(&mut client, &old, &app.unused_code(&pool).await).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
}

#[sqlx::test]
async fn five_wrong_codes_in_a_row_block_for_fifteen_minutes(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let mut client = browser(&state).await;
    let open = ticket(&login(&mut client).await);

    // A right one in between starts the count over.
    for _ in 0..4 {
        refused(
            &send_code(&mut client, &open, &app.wrong_code()).await,
            "wrong",
        );
    }
    let res = send_code(&mut client, &open, &app.unused_code(&pool).await).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let open = ticket(&login(&mut client).await);
    for _ in 0..4 {
        refused(
            &send_code(&mut client, &open, &app.wrong_code()).await,
            "wrong",
        );
    }
    // Every place that asks for a code shares the count.
    let off = json!({ "code": app.wrong_code() });
    let res = ada
        .send(Method::DELETE, "/api/auth/totp", Some(off.clone()))
        .await;
    refused(&res, "wrong");

    let code = app.unused_code(&pool).await;
    for res in [
        send_code(&mut client, &open, &code).await,
        send_code(&mut client, &open, &app.recovery_codes[0]).await,
        ada.send(
            Method::DELETE,
            "/api/auth/totp",
            Some(json!({ "code": code })),
        )
        .await,
    ] {
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
        let wait = res.body["retry_after"].as_u64().unwrap();
        assert!((840..=900).contains(&wait), "{wait}");
    }
    assert_eq!(methods(&mut ada).await["recovery_codes_left"], 10);
}

#[sqlx::test]
async fn a_recovery_code_signs_in_once(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let mut client = browser(&state).await;

    // Typed without care for case and dashes.
    let typed = app.recovery_codes[3].to_lowercase().replace('-', " ");
    let open = ticket(&login(&mut client).await);
    let res = send_code(&mut client, &open, &typed).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(methods(&mut ada).await["recovery_codes_left"], 9);

    let open = ticket(&login(&mut client).await);
    let res = send_code(&mut client, &open, &app.recovery_codes[3]).await;
    refused(&res, "wrong");

    // New ones replace all of the old.
    let path = "/api/auth/recovery-codes";
    refused(&post(&mut ada, path, json!({})).await, "required");
    let body = json!({ "code": app.unused_code(&pool).await });
    let res = post(&mut ada, path, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let new: Vec<String> = serde_json::from_value(res.body["recovery_codes"].clone()).unwrap();
    assert_eq!(new.len(), 10);
    assert_eq!(methods(&mut ada).await["recovery_codes_left"], 10);
    let res = send_code(&mut client, &open, &app.recovery_codes[0]).await;
    refused(&res, "wrong");
    let res = send_code(&mut client, &open, &new[0]).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT code_hash FROM user_recovery_codes")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(stored.iter().all(|hash| hash.len() == 32));
}

#[sqlx::test]
async fn one_code_sent_twice_at_once_signs_in_one(pool: PgPool) {
    let state = state(pool.clone());
    let (_ada, app) = with_two_factor(&state).await;
    for code in [app.unused_code(&pool).await, app.recovery_codes[0].clone()] {
        let mut one = browser(&state).await;
        let mut two = browser(&state).await;
        let (first, second) = (
            ticket(&login(&mut one).await),
            ticket(&login(&mut two).await),
        );
        let (a, b) = tokio::join!(
            send_code(&mut one, &first, &code),
            send_code(&mut two, &second, &code),
        );
        let signed_in = [&a, &b]
            .iter()
            .filter(|res| res.status == StatusCode::OK)
            .count();
        assert_eq!(signed_in, 1, "{} {}", a.body, b.body);
    }
}

#[sqlx::test]
async fn changing_the_password_asks_for_a_code_last(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let path = "/api/auth/password";
    let body = |current: &str, code: &str| json!({ "current_password": current, "password": "a brand new one", "code": code });

    // The password is asked first, so a guess at it burns no code.
    let recovery = app.recovery_codes[0].clone();
    let res = post(&mut ada, path, body("wrong", &recovery)).await;
    assert_eq!(res.body["fields"], json!({ "current_password": "wrong" }));
    refused(&post(&mut ada, path, body(PASSWORD, "")).await, "required");
    let res = post(&mut ada, path, body(PASSWORD, &app.wrong_code())).await;
    refused(&res, "wrong");
    assert_eq!(methods(&mut ada).await["recovery_codes_left"], 10);

    let res = post(&mut ada, path, body(PASSWORD, &recovery)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // The code was given with it: no second step for this browser.
    assert!(res.set_cookie(SESSION).is_some());
    assert_eq!(methods(&mut ada).await["recovery_codes_left"], 9);
}

#[sqlx::test]
async fn deleting_the_account_asks_for_a_code(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let body = |code: &str| Some(json!({ "password": PASSWORD, "code": code }));
    refused(
        &ada.send(Method::DELETE, "/api/me", body("")).await,
        "required",
    );

    // Refused for another reason: the code is still good.
    let res = post(&mut ada, "/api/servers", json!({ "name": "Keller" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let code = app.unused_code(&pool).await;
    let res = ada.send(Method::DELETE, "/api/me", body(&code)).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "owns_servers");
    let server = res.body["servers"][0]["id"].as_str().unwrap().to_owned();
    let path = format!("/api/servers/{server}");
    let res = ada
        .send(Method::DELETE, &path, Some(json!({ "name": "Keller" })))
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    let res = ada.send(Method::DELETE, "/api/me", body(&code)).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    // The grace period begins (GEL-291); the code still guards a restore.
    let scheduled: bool =
        sqlx::query_scalar("SELECT deletion_due_at IS NOT NULL FROM users WHERE id = $1::uuid")
            .bind(ada.user_id())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(scheduled);
}

#[sqlx::test]
async fn turning_it_off_takes_a_code_and_forgets_everything(pool: PgPool) {
    let state = state(pool.clone());
    let (mut ada, app) = with_two_factor(&state).await;
    let path = "/api/auth/totp";
    let res = ada.send(Method::DELETE, path, Some(json!({}))).await;
    refused(&res, "required");
    let code = json!({ "code": app.unused_code(&pool).await });
    let res = ada.send(Method::DELETE, path, Some(code)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body["two_factor"],
        json!({ "available": true, "since": null, "recovery_codes_left": 0 })
    );

    let res = login(&mut browser(&state).await).await;
    assert!(res.set_cookie(SESSION).is_some(), "{}", res.body);
    // Once more is fine: another tab was faster.
    let res = ada.send(Method::DELETE, path, Some(json!({}))).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = post(&mut ada, "/api/auth/recovery-codes", json!({})).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test]
async fn a_mailed_link_does_not_go_around_the_code(pool: PgPool) {
    let mut state = state(pool.clone());
    let (_ada, app) = with_two_factor(&state).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    state.mail = Some(Mailer::memory(
        &url::Url::parse("https://chat.example.org/").unwrap(),
    ));
    let mut client = browser(&state).await;

    let raw = tokens::issue(&pool, id, Purpose::VerifyEmail)
        .await
        .unwrap();
    let body = json!({ "token": raw, "password": PASSWORD, "mfa": true });
    ticket(&post(&mut client, "/api/auth/verify-email", body).await);

    let raw = tokens::issue(&pool, id, Purpose::ResetPassword)
        .await
        .unwrap();
    let body = json!({ "token": raw, "password": "a brand new one", "mfa": true });
    let res = post(&mut client, "/api/auth/password-reset/confirm", body).await;
    assert_eq!(res.body["providers_removed"], 0, "{}", res.body);
    let open = ticket(&res);
    let code = app.unused_code(&pool).await;
    let res = send_code(&mut client, &open, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// v0.21 does not know the answer with a ticket. It gets a refusal it
/// shows as an error, and nothing changes. remove in v0.23
#[sqlx::test]
async fn a_client_without_the_code_step_is_told_to_update(pool: PgPool) {
    let state = state(pool.clone());
    let (_ada, _app) = with_two_factor(&state).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM users")
        .fetch_one(&pool)
        .await
        .unwrap();
    let raw = tokens::issue(&pool, id, Purpose::ResetPassword)
        .await
        .unwrap();
    let mut client = browser(&state).await;
    let reset = json!({ "token": raw, "password": "a brand new one" });
    for (path, body) in [
        (
            "/api/auth/login",
            json!({ "email": ADA, "password": PASSWORD }),
        ),
        ("/api/auth/password-reset/confirm", reset),
    ] {
        let res = post(&mut client, path, body).await;
        assert_eq!(res.status, StatusCode::UPGRADE_REQUIRED, "{}", res.body);
        assert_eq!(res.body["error"], "update_required");
        assert!(res.set_cookie(SESSION).is_none());
    }
    // The old password and the link both still work.
    ticket(&login(&mut client).await);
    let body = json!({ "token": raw, "password": "a brand new one", "mfa": true });
    ticket(&post(&mut client, "/api/auth/password-reset/confirm", body).await);

    // A wrong password stays a wrong password.
    let res = client.login(ADA, "wrong").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[sqlx::test]
async fn without_the_key_nobody_sets_it_up_but_recovery_codes_work(pool: PgPool) {
    let with_key = state(pool.clone());
    let (_ada, app) = with_two_factor(&with_key).await;

    let mut without = with_key.clone();
    without.totp_key = None;
    let mut client = browser(&without).await;
    let open = ticket(&login(&mut client).await);
    let res = send_code(&mut client, &open, &app.unused_code(&pool).await).await;
    assert_eq!(res.status, StatusCode::INTERNAL_SERVER_ERROR);
    let res = send_code(&mut client, &open, &app.recovery_codes[0]).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let status = methods(&mut client).await;
    assert_eq!(status["available"], false);
    assert!(status["since"].is_string(), "{status}");

    let mut tom = browser(&without).await;
    let res = tom.register("tom@example.com", PASSWORD, "Tom").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let body = json!({ "current_password": PASSWORD });
    let res = post(&mut tom, "/api/auth/totp/setup", body).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}
