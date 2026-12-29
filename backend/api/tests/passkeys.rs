//! GEL-262: passkeys and security keys sign in without a password, or in
//! place of the authenticator code. The authenticator is a software key
//! (`common::passkey`).

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::auth::oidc::pkce;
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::authenticator::{self, Authenticator};
use common::passkey::{self, SoftKey};
use common::{Client, Response, SESSION};

const ADA: &str = "ada@example.com";
const BOB: &str = "bob@example.com";
const PASSWORD: &str = "correct horse";
const REGISTER_START: &str = "/api/auth/passkeys/register/start";
const REGISTER_FINISH: &str = "/api/auth/passkeys/register/finish";
const START: &str = "/api/auth/passkey/login/start";
const FINISH: &str = "/api/auth/passkey/login/finish";
const EXCHANGE: &str = "/api/auth/passkey/desktop/exchange";

fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    passkey::available(&mut state);
    authenticator::available(&mut state);
    state.limits.auth_per_min = 1000;
    state
}

async fn browser(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    client
}

async fn signed_up(state: &AppState, email: &str) -> Client {
    let mut client = browser(state).await;
    let res = client.register(email, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn post(client: &mut Client, path: &str, body: Value) -> Response {
    client.send(Method::POST, path, Some(body)).await
}

fn password() -> Value {
    json!({ "current_password": PASSWORD })
}

#[track_caller]
fn refused(res: &Response, status: StatusCode, error: &str) {
    assert_eq!(res.status, status, "{}", res.body);
    assert_eq!(res.body["error"], error, "{}", res.body);
}

#[track_caller]
fn field(res: &Response, name: &str, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let fields = res.body["fields"].as_object().unwrap();
    assert_eq!(fields.len(), 1, "{}", res.body);
    assert_eq!(fields[name], code, "{}", res.body);
}

/// `register/start` with `step_up`, and what the authenticator created for
/// it: the ceremony, the key and its credential.
async fn create(client: &mut Client, step_up: Value) -> (String, SoftKey, Value) {
    let res = post(client, REGISTER_START, step_up).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let options = &res.body["options"];
    assert_eq!(
        options["publicKey"]["authenticatorSelection"]["residentKey"], "preferred",
        "{options}"
    );
    assert_eq!(options["publicKey"]["attestation"], "none", "{options}");
    let (key, credential) = SoftKey::create(options);
    (
        res.body["ceremony"].as_str().unwrap().to_owned(),
        key,
        credential,
    )
}

/// Adds a passkey named `name`; answers the key and the methods.
async fn add(client: &mut Client, step_up: Value, name: &str) -> (SoftKey, Value) {
    let (ceremony, key, credential) = create(client, step_up).await;
    let body = json!({ "ceremony": ceremony, "name": name, "credential": credential });
    let res = post(client, REGISTER_FINISH, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    (key, res.body)
}

/// The finish body of a sign-in with `key`: `ticket` started it with that
/// ticket, without one it is a sign-in without a name.
async fn assertion(client: &mut Client, key: &mut SoftKey, ticket: Option<&str>) -> Value {
    let start = match ticket {
        Some(ticket) => json!({ "ticket": ticket }),
        None => json!({}),
    };
    let res = post(client, START, start).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let credential = key.get(&res.body["options"]);
    json!({ "ceremony": res.body["ceremony"], "credential": credential })
}

async fn sign_in(client: &mut Client, key: &mut SoftKey) -> Response {
    let body = assertion(client, key, None).await;
    post(client, FINISH, body).await
}

#[track_caller]
fn signed_in_as(res: &Response, email: &str) {
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], email, "{}", res.body);
    assert!(res.body.get("mfa_required").is_none(), "{}", res.body);
    assert!(res.set_cookie(SESSION).is_some());
}

fn registered(methods: &Value) -> &Vec<Value> {
    methods["passkeys"]["registered"].as_array().unwrap()
}

async fn methods(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/auth/methods", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn remove(client: &mut Client, id: &str, step_up: Option<Value>) -> Response {
    let path = format!("/api/auth/passkeys/{id}");
    client.send(Method::DELETE, &path, step_up).await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_passkey_signs_in_without_a_password(pool: PgPool) {
    let state = state(pool.clone());
    let first = signed_up(&state, ADA).await;
    // The owner hears of a new passkey; registering with mail on would
    // need a confirmation first.
    let mut with_mail = state.clone();
    let mailer = Mailer::memory(&url::Url::parse(passkey::ORIGIN).unwrap());
    with_mail.mail = Some(mailer.clone());
    let mut ada = Client::from_state(with_mail);
    ada.jar = first.jar;
    ada.csrf = first.csrf;

    let (mut key, methods_body) = add(&mut ada, password(), "  MacBook  ").await;
    let passkeys = &methods_body["passkeys"];
    assert_eq!(passkeys["available"], true, "{methods_body}");
    assert_eq!(registered(&methods_body).len(), 1);
    assert_eq!(passkeys["registered"][0]["name"], "MacBook");
    assert!(passkeys["registered"][0]["created_at"].is_string());
    assert!(passkeys["registered"][0]["last_used_at"].is_null());
    let sent = common::settled_mails(&mailer).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].to, ADA);
    assert!(
        sent[0].body.contains("/settings/security"),
        "{}",
        sent[0].body
    );
    assert!(!sent[0].body.contains("MacBook"), "{}", sent[0].body);

    let mut laptop = browser(&state).await;
    let body = assertion(&mut laptop, &mut key, None).await;
    let res = post(&mut laptop, FINISH, body.clone()).await;
    signed_in_as(&res, ADA);
    assert_eq!(laptop.bootstrap().await.body["user"]["email"], ADA);
    let used = &methods(&mut ada).await["passkeys"]["registered"][0];
    assert!(used["last_used_at"].is_string(), "{used}");

    // Each ceremony works once.
    let mut replay = browser(&state).await;
    let res = post(&mut replay, FINISH, body).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    assert!(replay.bootstrap().await.body["user"].is_null());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_passkey_is_both_factors(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;

    // With two-factor on, adding one takes a code, not the password.
    let res = post(&mut ada, REGISTER_START, password()).await;
    field(&res, "code", "required");
    let code = app.unused_code(&pool).await;
    let (mut key, _) = add(&mut ada, json!({ "code": code }), "YubiKey").await;

    let mut laptop = browser(&state).await;
    let res = sign_in(&mut laptop, &mut key).await;
    signed_in_as(&res, ADA);
    assert!(res.body.get("ticket").is_none(), "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_passkey_takes_the_place_of_the_code(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let app = Authenticator::turn_on(&mut ada, PASSWORD).await;
    let code = app.unused_code(&pool).await;
    let (mut key, _) = add(&mut ada, json!({ "code": code }), "MacBook").await;
    let mut bob = signed_up(&state, BOB).await;
    Authenticator::turn_on(&mut bob, PASSWORD).await;

    let login = |email: &'static str| json!({ "email": email, "password": PASSWORD, "mfa": true });
    let mut laptop = browser(&state).await;
    let res = post(&mut laptop, "/api/auth/login", login(ADA)).await;
    assert_eq!(res.body["mfa_required"], true, "{}", res.body);
    assert_eq!(res.body["passkey"], true, "{}", res.body);
    let ticket = res.body["ticket"].as_str().unwrap().to_owned();
    let res = post(&mut laptop, "/api/auth/login", login(BOB)).await;
    assert_eq!(res.body["passkey"], false, "{}", res.body);
    let bobs_ticket = res.body["ticket"].as_str().unwrap().to_owned();

    // Bob has none to offer; a ticket nobody issued is dead.
    let res = post(&mut laptop, START, json!({ "ticket": bobs_ticket })).await;
    refused(&res, StatusCode::NOT_FOUND, "not_found");
    let res = post(&mut laptop, START, json!({ "ticket": "f".repeat(64) })).await;
    refused(&res, StatusCode::GONE, "token_invalid");

    // The authenticator is offered Ada's passkey.
    let res = post(&mut laptop, START, json!({ "ticket": ticket })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let allowed = res.body["options"]["publicKey"]["allowCredentials"]
        .as_array()
        .unwrap();
    assert_eq!(allowed.len(), 1, "{}", res.body);

    // Without the ticket, or with another account's, no session.
    let body = assertion(&mut laptop, &mut key, Some(&ticket)).await;
    let res = post(&mut laptop, FINISH, body).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    let mut body = assertion(&mut laptop, &mut key, Some(&ticket)).await;
    body["ticket"] = json!(bobs_ticket);
    let res = post(&mut laptop, FINISH, body).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    assert!(res.set_cookie(SESSION).is_none());

    let mut body = assertion(&mut laptop, &mut key, Some(&ticket)).await;
    body["ticket"] = json!(ticket);
    let res = post(&mut laptop, FINISH, body).await;
    signed_in_as(&res, ADA);

    // The ticket went with it.
    let code = app.unused_code(&pool).await;
    let body = json!({ "ticket": ticket, "code": code });
    let res = post(&mut browser(&state).await, "/api/auth/login/mfa", body).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    let res = post(&mut laptop, START, json!({ "ticket": ticket })).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    // Bob's still works.
    let res = post(&mut laptop, START, json!({ "ticket": bobs_ticket })).await;
    refused(&res, StatusCode::NOT_FOUND, "not_found");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn adding_and_removing_ask_who_it_is(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;

    let res = post(&mut ada, REGISTER_START, json!({})).await;
    field(&res, "current_password", "required");
    let wrong = json!({ "current_password": "not it" });
    let res = post(&mut ada, REGISTER_START, wrong.clone()).await;
    field(&res, "current_password", "wrong");
    let (_, body) = add(&mut ada, password(), "MacBook").await;
    let first = registered(&body)[0]["id"].as_str().unwrap().to_owned();
    add(&mut ada, password(), "YubiKey").await;

    let res = remove(&mut ada, &first, None).await;
    field(&res, "current_password", "required");
    let res = remove(&mut ada, &first, Some(wrong)).await;
    field(&res, "current_password", "wrong");
    let res = remove(&mut ada, &Uuid::new_v4().to_string(), Some(password())).await;
    refused(&res, StatusCode::NOT_FOUND, "not_found");
    let res = remove(&mut ada, "not-an-id", Some(password())).await;
    refused(&res, StatusCode::NOT_FOUND, "not_found");
    let mut bob = signed_up(&state, BOB).await;
    let res = remove(&mut bob, &first, Some(password())).await;
    refused(&res, StatusCode::NOT_FOUND, "not_found");

    let res = remove(&mut ada, &first, Some(password())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let left = registered(&res.body);
    assert_eq!(left.len(), 1, "{}", res.body);
    assert_eq!(left[0]["name"], "YubiKey");

    // Twenty at most.
    sqlx::query(
        "INSERT INTO user_passkeys (id, user_id, credential_id, name, credential) \
         SELECT gen_random_uuid(), user_id, credential_id || n::text::bytea, name, credential \
         FROM user_passkeys, generate_series(1, 19) AS n",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = post(&mut ada, REGISTER_START, password()).await;
    refused(&res, StatusCode::CONFLICT, "passkey_limit");

    let mut anonymous = browser(&state).await;
    let res = post(&mut anonymous, REGISTER_START, password()).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ceremony_is_its_accounts_and_works_once(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let mut bob = signed_up(&state, BOB).await;

    // A name to fix keeps the ceremony.
    let (ceremony, _, credential) = create(&mut ada, password()).await;
    let mut body = json!({ "ceremony": ceremony, "name": "  ", "credential": credential });
    field(
        &post(&mut ada, REGISTER_FINISH, body.clone()).await,
        "name",
        "required",
    );
    body["name"] = json!("x".repeat(65));
    field(
        &post(&mut ada, REGISTER_FINISH, body.clone()).await,
        "name",
        "too_long",
    );
    body["name"] = json!("ä".repeat(64));
    let res = post(&mut ada, REGISTER_FINISH, body.clone()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = post(&mut ada, REGISTER_FINISH, body).await;
    refused(&res, StatusCode::GONE, "token_invalid");

    // Another account cannot finish it, and it is gone afterwards.
    let (ceremony, _, credential) = create(&mut ada, password()).await;
    let body = json!({ "ceremony": ceremony, "name": "Phone", "credential": credential });
    let res = post(&mut bob, REGISTER_FINISH, body.clone()).await;
    refused(&res, StatusCode::GONE, "token_invalid");
    let res = post(&mut ada, REGISTER_FINISH, body).await;
    refused(&res, StatusCode::GONE, "token_invalid");

    // A credential made for another ceremony does not verify.
    let (_, _, other) = create(&mut ada, password()).await;
    let (ceremony, _, _) = create(&mut ada, password()).await;
    let body = json!({ "ceremony": ceremony, "name": "Phone", "credential": other });
    field(
        &post(&mut ada, REGISTER_FINISH, body).await,
        "credential",
        "invalid",
    );
    assert_eq!(registered(&methods(&mut ada).await).len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_last_way_to_sign_in_stays(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let (_, body) = add(&mut ada, password(), "MacBook").await;
    let first = registered(&body)[0]["id"].as_str().unwrap().to_owned();
    // An account a provider created has no password; a fresh sign-in
    // stands in for it.
    sqlx::query("UPDATE users SET password_hash = NULL")
        .execute(&pool)
        .await
        .unwrap();

    let res = remove(&mut ada, &first, None).await;
    refused(&res, StatusCode::CONFLICT, "last_sign_in_method");
    assert_eq!(registered(&methods(&mut ada).await).len(), 1);

    let (_, body) = add(&mut ada, json!({}), "YubiKey").await;
    let second = registered(&body)[1]["id"].as_str().unwrap().to_owned();
    let res = remove(&mut ada, &first, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // A connected provider counts, and a passkey counts for the provider.
    sqlx::query(
        "INSERT INTO user_identities (provider, subject, user_id, email) \
         SELECT 'google', 'sub-ada', id, email FROM users",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = remove(&mut ada, &second, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(registered(&res.body).is_empty());
    let res = ada
        .send(Method::DELETE, "/api/auth/oidc/google", None)
        .await;
    refused(&res, StatusCode::CONFLICT, "password_required");
    add(&mut ada, json!({}), "Phone").await;
    let res = ada
        .send(Method::DELETE, "/api/auth/oidc/google", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body["providers"].as_array().unwrap().is_empty());
    assert_eq!(registered(&res.body).len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_removed_or_cloned_passkey_is_rejected(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let (mut removed, body) = add(&mut ada, password(), "Old phone").await;
    let id = registered(&body)[0]["id"].as_str().unwrap().to_owned();
    let (mut key, _) = add(&mut ada, password(), "MacBook").await;
    let res = remove(&mut ada, &id, Some(password())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Still on the authenticator, gone here.
    let mut laptop = browser(&state).await;
    let res = sign_in(&mut laptop, &mut removed).await;
    refused(&res, StatusCode::UNAUTHORIZED, "passkey_rejected");
    assert!(res.set_cookie(SESSION).is_none());

    // The stored counter follows each sign-in, so a copy of the key that
    // counts from where it was copied is caught.
    let mut copy = key.clone();
    signed_in_as(&sign_in(&mut laptop, &mut key).await, ADA);
    signed_in_as(&sign_in(&mut laptop, &mut key).await, ADA);
    let res = sign_in(&mut browser(&state).await, &mut copy).await;
    refused(&res, StatusCode::UNAUTHORIZED, "passkey_rejected");

    // A key signs in only to the account it was added to, whatever account
    // its user handle names.
    let bob = signed_up(&state, BOB).await;
    let mut forged = key.clone();
    forged.claim(bob.user_id());
    let res = sign_in(&mut laptop, &mut forged).await;
    refused(&res, StatusCode::UNAUTHORIZED, "passkey_rejected");

    // An assertion that does not verify.
    let mut body = assertion(&mut laptop, &mut key, None).await;
    body["credential"]["response"]["signature"] = json!("AAAA");
    let res = post(&mut laptop, FINISH, body).await;
    refused(&res, StatusCode::UNAUTHORIZED, "passkey_rejected");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_desktop_app_signs_in_through_the_browser(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let (mut key, _) = add(&mut ada, password(), "MacBook").await;
    let verifier = pkce::verifier();
    let desktop = json!({
        "port": 50123,
        "state": "s".repeat(43),
        "challenge": pkce::challenge(&verifier),
    });

    // What the browser page sends; it gets the app's address, no session.
    let mut page = browser(&state).await;
    let mut code = async |key: &mut SoftKey| {
        let mut body = assertion(&mut page, key, None).await;
        body["desktop"] = desktop.clone();
        let res = post(&mut page, FINISH, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert!(res.set_cookie(SESSION).is_none());
        let redirect = res.body["redirect"].as_str().unwrap();
        let prefix = format!(
            "http://127.0.0.1:50123/callback?state={}&code=",
            "s".repeat(43)
        );
        redirect
            .strip_prefix(&prefix)
            .unwrap_or_else(|| panic!("not the app's address: {redirect}"))
            .to_owned()
    };

    // A verifier that does not match: refused, and the code is used up.
    let first = code(&mut key).await;
    let mut app = browser(&state).await;
    let body = json!({ "code": first, "verifier": pkce::verifier() });
    refused(
        &post(&mut app, EXCHANGE, body).await,
        StatusCode::GONE,
        "token_invalid",
    );
    let body = json!({ "code": first, "verifier": verifier });
    refused(
        &post(&mut app, EXCHANGE, body).await,
        StatusCode::GONE,
        "token_invalid",
    );

    let second = code(&mut key).await;
    let body = json!({ "code": second, "verifier": verifier });
    let res = post(&mut app, EXCHANGE, body.clone()).await;
    signed_in_as(&res, ADA);
    assert_eq!(res.body["result"], "signed_in", "{}", res.body);
    assert_eq!(app.bootstrap().await.body["user"]["email"], ADA);
    refused(
        &post(&mut app, EXCHANGE, body).await,
        StatusCode::GONE,
        "token_invalid",
    );
    assert!(page.bootstrap().await.body["user"].is_null());

    // The app's fields are checked like a provider's desktop flow.
    let mut body = assertion(&mut page, &mut key, None).await;
    body["desktop"] = json!({ "port": 80, "state": "s".repeat(43), "challenge": "x" });
    let res = post(&mut page, FINISH, body).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(
        res.body["fields"],
        json!({ "desktop.port": "invalid", "desktop.challenge": "invalid" })
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_a_public_url_there_are_no_passkeys(pool: PgPool) {
    let state = common::state(pool.clone());
    assert!(state.webauthn.is_none());
    let mut ada = signed_up(&state, ADA).await;

    assert_eq!(
        methods(&mut ada).await["passkeys"],
        json!({ "available": false, "registered": [] })
    );
    let res = ada.send(Method::GET, "/api/auth/providers", None).await;
    assert_eq!(res.body["passkeys"], false, "{}", res.body);

    let id = Uuid::new_v4().to_string();
    for (method, path) in [
        (Method::POST, REGISTER_START.to_owned()),
        (Method::POST, REGISTER_FINISH.to_owned()),
        (Method::DELETE, format!("/api/auth/passkeys/{id}")),
        (Method::POST, START.to_owned()),
        (Method::POST, FINISH.to_owned()),
        (Method::POST, EXCHANGE.to_owned()),
    ] {
        let res = ada.send(method, &path, Some(password())).await;
        refused(&res, StatusCode::NOT_FOUND, "not_found");
    }

    let mut on = browser(&self::state(pool)).await;
    let res = on.send(Method::GET, "/api/auth/providers", None).await;
    assert_eq!(res.body["passkeys"], true, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_account_keeps_no_passkey(pool: PgPool) {
    let mut state = state(pool.clone());
    state.account_deletion_grace_days = 0;
    let mut ada = signed_up(&state, ADA).await;
    let (mut key, _) = add(&mut ada, password(), "MacBook").await;
    let res = ada
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": PASSWORD, "keep_messages": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);

    let res = sign_in(&mut browser(&state).await, &mut key).await;
    refused(&res, StatusCode::UNAUTHORIZED, "passkey_rejected");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_passkeys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

// GEL-291: until the grace period ends, the passkey offers to restore the
// account, names the date, and restoring cancels the deletion.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_passkey_restores_an_account_waiting_for_deletion(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, ADA).await;
    let (mut key, _) = add(&mut ada, password(), "MacBook").await;
    let res = ada
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": PASSWORD, "keep_messages": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);

    let mut browser = browser(&state).await;
    let res = sign_in(&mut browser, &mut key).await;
    refused(&res, StatusCode::FORBIDDEN, "account_deactivated");
    assert!(res.body["until"].is_string(), "{}", res.body);

    let mut body = assertion(&mut browser, &mut key, None).await;
    body["restore"] = json!(true);
    signed_in_as(&post(&mut browser, FINISH, body).await, ADA);
    let due: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deletion_due_at FROM users WHERE email = $1")
            .bind(ADA)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(due, None);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deactivated_account_is_restored_only_when_asked(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, ADA).await;
    let (mut key, _) = add(&mut ada, password(), "Laptop").await;
    let res = post(
        &mut ada,
        "/api/me/deactivate",
        json!({ "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let mut browser = browser(&state).await;
    let res = sign_in(&mut browser, &mut key).await;
    refused(&res, StatusCode::FORBIDDEN, "account_deactivated");
    assert!(res.set_cookie(SESSION).is_none());

    let mut body = assertion(&mut browser, &mut key, None).await;
    body["restore"] = json!(true);
    signed_in_as(&post(&mut browser, FINISH, body).await, ADA);
    let mut later = self::browser(&state).await;
    signed_in_as(&sign_in(&mut later, &mut key).await, ADA);
}
