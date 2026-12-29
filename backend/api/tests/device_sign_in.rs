//! GEL-266: a new device shows a code, a signed-in device of the account
//! approves it, and the new device's next poll gets the session.

use crate::common;

use axum::http::request::Builder;
use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::authenticator::{self, Authenticator};
use common::passkey::{self, SoftKey};
use common::{Client, Response, SESSION};

const ADA: &str = "ada@example.com";
const BOB: &str = "bob@example.com";
const PASSWORD: &str = "correct horse";
const CREATE: &str = "/api/auth/device-sign-in";
const POLL: &str = "/api/auth/device-sign-in/poll";
const LOOKUP: &str = "/api/auth/device-sign-in/lookup";
const PASSKEY: &str = "/api/auth/device-sign-in/passkey";
const APPROVE: &str = "/api/auth/device-sign-in/approve";
const SAFARI_IOS: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
     AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
const NEW_SIGN_IN: &str = "Neue Anmeldung bei deinem Gelabber-Konto";

fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.limits.auth_per_min = 1000;
    state
}

async fn signed_up(state: &AppState, email: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn post(client: &mut Client, path: &str, body: Value) -> Response {
    client.send(Method::POST, path, Some(body)).await
}

fn iphone(req: &mut Builder) {
    *req = std::mem::take(req).header("user-agent", SAFARI_IOS);
}

/// The phone that wants to sign in, and the code and secret it got.
struct NewDevice {
    client: Client,
    code: String,
    secret: String,
}

impl NewDevice {
    async fn new(state: &AppState) -> Self {
        let mut client = Client::from_state(state.clone());
        client.bootstrap().await;
        let res = client.send_with(Method::POST, CREATE, None, iphone).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        Self {
            code: res.body["code"].as_str().unwrap().to_owned(),
            secret: res.body["secret"].as_str().unwrap().to_owned(),
            client,
        }
    }

    /// The code as the clients show it, typed in lower case.
    fn typed(&self) -> String {
        format!("{}-{}", &self.code[..4], &self.code[4..]).to_lowercase()
    }

    async fn poll(&mut self) -> Response {
        let body = json!({ "secret": self.secret });
        self.client
            .send_with(Method::POST, POLL, Some(body), iphone)
            .await
    }
}

#[track_caller]
fn refused(res: &Response, status: StatusCode, error: &str) {
    assert_eq!(res.status, status, "{}", res.body);
    assert_eq!(res.body["error"], error, "{}", res.body);
}

#[track_caller]
fn field(res: &Response, name: &str, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ name: code }), "{}", res.body);
}

#[track_caller]
fn pending(res: &Response) {
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "result": "pending" }));
}

async fn approve(client: &mut Client, body: Value) -> Response {
    post(client, APPROVE, body).await
}

/// Moves the device's row past its expiry, as waiting would.
async fn expire(pool: &PgPool, device: &NewDevice) {
    sqlx::query("UPDATE device_sign_ins SET expires_at = now() WHERE poll_hash = $1")
        .bind(gelabber_api::token::hash(&device.secret))
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_approved_device_signs_in(pool: PgPool) {
    let state = state(pool.clone());
    let first = signed_up(&state, ADA).await;
    // The new device is mailed about; registering with mail on would need
    // a confirmation first.
    let mut with_mail = state.clone();
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    with_mail.mail = Some(mailer.clone());
    let mut ada = Client::from_state(with_mail.clone());
    ada.jar = first.jar;
    ada.csrf = first.csrf;

    let mut phone = NewDevice::new(&with_mail).await;
    assert_eq!(phone.code.len(), 8, "{}", phone.code);
    assert_eq!(phone.secret.len(), 64);
    pending(&phone.poll().await);

    let res = post(&mut ada, LOOKUP, json!({ "device_code": phone.typed() })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let created_at = res.body["created_at"].clone();
    assert!(created_at.is_string(), "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "client": "safari", "os": "ios", "version": "18", "created_at": created_at,
            "two_factor": false, "passkey": false,
        })
    );
    // Looking does not approve.
    pending(&phone.poll().await);

    let res = approve(&mut ada, json!({ "device_code": phone.code })).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = phone.poll().await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["result"], "signed_in", "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA, "{}", res.body);
    assert!(res.body["csrf_token"].is_string(), "{}", res.body);
    assert!(res.set_cookie(SESSION).is_some());
    assert!(res.set_cookie(common::CSRF).is_some());
    assert_eq!(phone.client.bootstrap().await.body["user"]["email"], ADA);

    // The session is picked up once.
    refused(&phone.poll().await, StatusCode::GONE, "token_invalid");

    // Ada sees the phone among her devices and got the new-device mail.
    let res = ada.send(Method::GET, "/api/auth/sessions", None).await;
    let devices: Vec<(&str, &str)> = res.body["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["client"].as_str().unwrap(), s["os"].as_str().unwrap()))
        .collect();
    assert!(devices.contains(&("safari", "ios")), "{devices:?}");
    assert_eq!(devices.len(), 2, "{devices:?}");
    let mails: Vec<_> = common::settled_mails(&mailer)
        .await
        .into_iter()
        .filter(|mail| mail.subject == NEW_SIGN_IN)
        .collect();
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert_eq!(mails[0].to, ADA);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_code_works_once_and_only_while_it_lives(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let mut bob = signed_up(&state, BOB).await;

    let mut phone = NewDevice::new(&state).await;
    let code = json!({ "device_code": phone.code });
    let res = approve(&mut ada, code.clone()).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    // Approved once, it is nobody else's to approve or read.
    field(
        &approve(&mut bob, code.clone()).await,
        "device_code",
        "wrong",
    );
    field(
        &approve(&mut ada, code.clone()).await,
        "device_code",
        "wrong",
    );
    field(&post(&mut ada, LOOKUP, code).await, "device_code", "wrong");
    assert_eq!(phone.poll().await.body["user"]["email"], ADA);

    // A code that waited too long is gone for both sides.
    let mut late = NewDevice::new(&state).await;
    expire(&pool, &late).await;
    let code = json!({ "device_code": late.code });
    field(
        &post(&mut ada, LOOKUP, code.clone()).await,
        "device_code",
        "wrong",
    );
    field(&approve(&mut ada, code).await, "device_code", "wrong");
    refused(&late.poll().await, StatusCode::GONE, "token_invalid");

    // So is an approval the device did not pick up in time.
    let mut slow = NewDevice::new(&state).await;
    let res = approve(&mut ada, json!({ "device_code": slow.code })).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    expire(&pool, &slow).await;
    let res = slow.poll().await;
    refused(&res, StatusCode::GONE, "token_invalid");
    assert!(res.set_cookie(SESSION).is_none());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn wrong_codes_block_and_an_approval_clears_them(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let unknown = json!({ "device_code": "2222-2222" });

    // A code that cannot be one costs nothing.
    for typed in ["", "ABC", "ABCD-0000", "ABCD-23456"] {
        let res = post(&mut ada, LOOKUP, json!({ "device_code": typed })).await;
        field(&res, "device_code", "invalid");
    }
    for _ in 0..4 {
        field(
            &post(&mut ada, LOOKUP, unknown.clone()).await,
            "device_code",
            "wrong",
        );
    }
    let phone = NewDevice::new(&state).await;
    let res = approve(&mut ada, json!({ "device_code": phone.typed() })).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    // The row started over: five more are answered, then even the right
    // code is refused.
    for _ in 0..4 {
        field(
            &approve(&mut ada, unknown.clone()).await,
            "device_code",
            "wrong",
        );
    }
    field(
        &post(&mut ada, LOOKUP, unknown).await,
        "device_code",
        "wrong",
    );
    let phone = NewDevice::new(&state).await;
    let res = post(&mut ada, LOOKUP, json!({ "device_code": phone.code })).await;
    refused(&res, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    assert!(
        res.body["retry_after"].as_u64().unwrap() > 0,
        "{}",
        res.body
    );

    // Another account guesses on its own count.
    let mut bob = signed_up(&state, BOB).await;
    let res = post(&mut bob, LOOKUP, json!({ "device_code": phone.code })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn two_factor_asks_for_a_code_to_approve(pool: PgPool) {
    let mut state = state(pool.clone());
    authenticator::available(&mut state);
    let mut ada = signed_up(&state, ADA).await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;

    let mut phone = NewDevice::new(&state).await;
    let device_code = phone.code.clone();
    let res = post(&mut ada, LOOKUP, json!({ "device_code": device_code })).await;
    assert_eq!(res.body["two_factor"], true, "{}", res.body);
    assert_eq!(res.body["passkey"], false, "{}", res.body);

    let res = approve(&mut ada, json!({ "device_code": device_code })).await;
    field(&res, "code", "required");
    let body = json!({ "device_code": device_code, "code": app.wrong_code() });
    field(&approve(&mut ada, body).await, "code", "wrong");
    pending(&phone.poll().await);

    let code = app.unused_code(&pool).await;
    let body = json!({ "device_code": device_code, "code": code });
    let res = approve(&mut ada, body.clone()).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(phone.poll().await.body["user"]["email"], ADA);

    // The same code does not approve the next device.
    let next = NewDevice::new(&state).await;
    let body = json!({ "device_code": next.code, "code": code });
    field(&approve(&mut ada, body).await, "code", "used");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_passkey_approves_in_place_of_the_code(pool: PgPool) {
    let mut state = state(pool.clone());
    authenticator::available(&mut state);
    passkey::available(&mut state);
    let mut ada = signed_up(&state, ADA).await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;
    let code = app.unused_code(&pool).await;
    let res = post(
        &mut ada,
        "/api/auth/passkeys/register/start",
        json!({ "code": code }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (mut key, credential) = SoftKey::create(&res.body["options"]);
    let body =
        json!({ "ceremony": res.body["ceremony"], "name": "Laptop", "credential": credential });
    let res = post(&mut ada, "/api/auth/passkeys/register/finish", body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut phone = NewDevice::new(&state).await;
    let device_code = phone.code.clone();
    let res = post(&mut ada, LOOKUP, json!({ "device_code": device_code })).await;
    assert_eq!(res.body["two_factor"], true, "{}", res.body);
    assert_eq!(res.body["passkey"], true, "{}", res.body);

    // A ceremony nobody started is dead.
    let body = json!({ "device_code": device_code, "ceremony": "f".repeat(64), "credential": {} });
    refused(
        &approve(&mut ada, body).await,
        StatusCode::GONE,
        "token_invalid",
    );

    let res = post(&mut ada, PASSKEY, json!({})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ceremony = res.body["ceremony"].clone();
    let credential = key.get(&res.body["options"]);
    let body =
        json!({ "device_code": device_code, "ceremony": ceremony, "credential": credential });
    let res = approve(&mut ada, body.clone()).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(phone.poll().await.body["user"]["email"], ADA);

    // The ceremony went with it.
    let next = NewDevice::new(&state).await;
    let mut body = body;
    body["device_code"] = json!(next.code);
    refused(
        &approve(&mut ada, body).await,
        StatusCode::GONE,
        "token_invalid",
    );

    // An account without passkeys has nothing to check with.
    let mut bob = signed_up(&state, BOB).await;
    refused(
        &post(&mut bob, PASSKEY, json!({})).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unknown_secret_polls_nothing(pool: PgPool) {
    let state = state(pool);
    let mut client = Client::from_state(state);
    client.bootstrap().await;
    for secret in ["f".repeat(64), "short".to_owned()] {
        let res = post(&mut client, POLL, json!({ "secret": secret })).await;
        refused(&res, StatusCode::GONE, "token_invalid");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn new_codes_count_in_the_sign_in_window_and_polls_do_not(pool: PgPool) {
    let mut state = common::state(pool);
    state.limits.auth_per_min = 2;
    let mut phone = NewDevice::new(&state).await;
    NewDevice::new(&state).await;
    let mut client = Client::from_state(state);
    client.bootstrap().await;
    let res = client.send(Method::POST, CREATE, None).await;
    refused(&res, StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    for _ in 0..3 {
        pending(&phone.poll().await);
    }
}

/// A phone the session of `client` approved but that has not polled yet.
async fn approved_phone(state: &AppState, client: &mut Client) -> NewDevice {
    let phone = NewDevice::new(state).await;
    let res = approve(client, json!({ "device_code": phone.code })).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    phone
}

async fn logged_in(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    client
}

#[track_caller]
fn no_session(res: &Response, status: StatusCode, error: &str) {
    refused(res, status, error);
    assert!(res.set_cookie(SESSION).is_none());
}

/// Whoever holds a stolen session must not keep an approval of their own
/// device past the owner's password change (GEL-799).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_approval_ends_with_a_password_change(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, ADA).await;
    let mut stolen = logged_in(&state).await;
    let mut by_ada = approved_phone(&state, &mut ada).await;
    let mut by_thief = approved_phone(&state, &mut stolen).await;

    let change = json!({ "current_password": PASSWORD, "password": "battery staple" });
    let res = post(&mut ada, "/api/auth/password", change).await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);

    no_session(&by_ada.poll().await, StatusCode::GONE, "token_invalid");
    no_session(&by_thief.poll().await, StatusCode::GONE, "token_invalid");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_approval_ends_when_all_other_devices_are_signed_out(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, ADA).await;
    let mut stolen = logged_in(&state).await;
    let mut bob = signed_up(&state, BOB).await;
    let mut by_ada = approved_phone(&state, &mut ada).await;
    let mut by_thief = approved_phone(&state, &mut stolen).await;
    let mut by_bob = approved_phone(&state, &mut bob).await;

    let body = json!({ "current_password": PASSWORD });
    let res = post(&mut ada, "/api/auth/sessions/revoke-others", body).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    no_session(&by_ada.poll().await, StatusCode::GONE, "token_invalid");
    no_session(&by_thief.poll().await, StatusCode::GONE, "token_invalid");
    // Another account's approval stands.
    assert_eq!(by_bob.poll().await.body["user"]["email"], BOB);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_approval_ends_with_the_session_that_gave_it(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, ADA).await;
    let mut stolen = logged_in(&state).await;
    let mut by_ada = approved_phone(&state, &mut ada).await;
    let mut by_thief = approved_phone(&state, &mut stolen).await;

    let res = stolen.send(Method::POST, "/api/auth/logout", None).await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);

    no_session(&by_thief.poll().await, StatusCode::GONE, "token_invalid");
    assert_eq!(by_ada.poll().await.body["user"]["email"], ADA);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_approval_does_not_restore_a_deactivated_account(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let mut phone = approved_phone(&state, &mut ada).await;

    let res = post(
        &mut ada,
        "/api/me/deactivate",
        json!({ "password": PASSWORD }),
    )
    .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);

    no_session(&phone.poll().await, StatusCode::GONE, "token_invalid");
    let deactivated: bool =
        sqlx::query_scalar("SELECT deactivated_at IS NOT NULL FROM users WHERE email = $1")
            .bind(ADA)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(deactivated);
}

/// The pickup checks the account itself, whatever became of the approval.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_closed_account_gets_no_session_from_an_approval(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    for (column, status, error) in [
        (
            "deactivated_at",
            StatusCode::FORBIDDEN,
            "account_deactivated",
        ),
        ("disabled_at", StatusCode::FORBIDDEN, "account_disabled"),
        ("deleted_at", StatusCode::GONE, "token_invalid"),
    ] {
        let mut phone = approved_phone(&state, &mut ada).await;
        let set = |value: &str| format!("UPDATE users SET {column} = {value}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(set("now()")))
            .execute(&pool)
            .await
            .unwrap();
        no_session(&phone.poll().await, status, error);
        let closed: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {column} IS NOT NULL FROM users"
        )))
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(closed, "{column}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(set("NULL")))
            .execute(&pool)
            .await
            .unwrap();
    }
}
