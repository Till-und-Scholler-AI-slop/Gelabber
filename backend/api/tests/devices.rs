//! Signed-in devices (#519): `GET /api/auth/sessions` lists the account's
//! live sessions with their device, `DELETE /api/auth/sessions/{id}` signs
//! one out and `POST /api/auth/sessions/revoke-others` all but this one
//! (GEL-139), both with the password. The device comes from `User-Agent` at
//! sign-in; `last_used_at` moves with the sliding expiry. A sign-in from a
//! device the account did not use before is marked new and mailed to its
//! owner (GEL-254).

use crate::common;

use axum::http::request::Builder;
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use common::ws::{self, Ws};
use common::{Client, SESSION};
use gelabber_api::mail::Mailer;
use gelabber_api::{AppState, Config};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const FIREFOX_WINDOWS: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:132.0) Gecko/20100101 Firefox/132.0";
/// This server's own version: an older app would be refused (GEL-419).
const DESKTOP_LINUX: &str = concat!("Gelabber-Desktop/", env!("CARGO_PKG_VERSION"), " (linux)");
const DESKTOP_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR")
);
const SAFARI_IOS: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) \
     AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

fn agent(ua: &'static str) -> impl FnOnce(&mut Builder) {
    move |req| {
        let taken = std::mem::take(req);
        *req = taken.header("user-agent", ua);
    }
}

/// A browser that sends `ua` on every request.
struct Device {
    client: Client,
    ua: &'static str,
}

impl Device {
    async fn send(&mut self, method: Method, path: &str, body: Option<Value>) -> common::Response {
        self.client
            .send_with(method, path, body, agent(self.ua))
            .await
    }

    async fn sessions(&mut self) -> Vec<Value> {
        let res = self.send(Method::GET, "/api/auth/sessions", None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        res.body["sessions"].as_array().expect("sessions").clone()
    }
}

/// Registers ada from `ua`.
async fn register(state: &AppState, ua: &'static str) -> Device {
    let mut device = Device {
        client: Client::with_state(state.clone()),
        ua,
    };
    device.send(Method::GET, "/api/auth/session", None).await;
    let res = device
        .send(
            Method::POST,
            "/api/auth/register",
            Some(json!({ "email": "ada@example.com", "password": "test-pass-123", "name": "Ada", "username": "ada" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    device
}

/// Signs `email` in from `ua`.
async fn login(state: &AppState, email: &str, ua: &'static str) -> Device {
    let mut device = Device {
        client: Client::with_state(state.clone()),
        ua,
    };
    device.send(Method::GET, "/api/auth/session", None).await;
    let res = device
        .send(
            Method::POST,
            "/api/auth/login",
            Some(json!({ "email": email, "password": "test-pass-123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    device
}

fn session_hash(device: &Device) -> Vec<u8> {
    gelabber_api::token::hash(&device.client.jar[SESSION])
}

async fn set_last_used(pool: &PgPool, device: &Device, ago_secs: i64) {
    sqlx::query("UPDATE sessions SET last_used_at = now() - make_interval(secs => $2) WHERE token_hash = $1")
        .bind(session_hash(device))
        .bind(ago_secs as f64)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_list_names_each_device_this_one_first(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let safari = login(&state, "ada@example.com", SAFARI_IOS).await;
    // Safari was used most recently, the desktop app a day ago, Firefox
    // (the caller) a week ago: the caller still comes first.
    set_last_used(&pool, &firefox, 7 * 86_400).await;
    set_last_used(&pool, &desktop, 86_400).await;
    set_last_used(&pool, &safari, 60).await;
    // Another account's session is not listed.
    let mut other = Client::new(pool.clone());
    other.bootstrap().await;
    other
        .register("bob@example.com", "test-pass-123", "Bob")
        .await;

    let sessions = firefox.sessions().await;
    let devices: Vec<(&str, &str, Option<&str>, bool)> = sessions
        .iter()
        .map(|s| {
            (
                s["client"].as_str().unwrap(),
                s["os"].as_str().unwrap(),
                s["version"].as_str(),
                s["current"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        devices,
        [
            ("firefox", "windows", Some("132"), true),
            ("safari", "ios", Some("18"), false),
            ("desktop", "linux", Some(DESKTOP_VERSION), false),
        ]
    );
    for session in &sessions {
        let mut keys: Vec<&str> = session
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "client",
                "created_at",
                "current",
                "id",
                "last_used_at",
                "new",
                "os",
                "version"
            ],
            "{session}"
        );
        Uuid::parse_str(session["id"].as_str().unwrap()).unwrap();
    }

    // Each device sees itself as the current one.
    let sessions = desktop.sessions().await;
    assert_eq!(sessions[0]["client"], "desktop");
    assert_eq!(sessions[0]["current"], true);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_expired_session_is_not_listed(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    sqlx::query(
        "UPDATE sessions SET expires_at = now() - interval '1 second' WHERE token_hash = $1",
    )
    .bind(session_hash(&desktop))
    .execute(&pool)
    .await
    .unwrap();

    let sessions = firefox.sessions().await;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["current"], true);

    // Nor can it be signed out: it is gone already.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM sessions WHERE token_hash = $1")
        .bind(session_hash(&desktop))
        .fetch_one(&pool)
        .await
        .unwrap();
    let res = firefox
        .send(Method::DELETE, &format!("/api/auth/sessions/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_list_needs_a_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = client.send(Method::GET, "/api/auth/sessions", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.body["error"], "unauthenticated");
}

async fn connect(addr: std::net::SocketAddr, device: &Device) -> Ws {
    ws::connect(addr, &device.client).await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_another_device_ends_it_and_closes_its_socket(pool: PgPool) {
    let (addr, _socket_state) = common::serve_ws(pool.clone()).await;
    let state = common::ws_state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let mut socket = connect(addr, &desktop).await;

    let sessions = firefox.sessions().await;
    let id = sessions[1]["id"].as_str().unwrap().to_owned();
    assert_eq!(sessions[1]["client"], "desktop");
    let res = firefox
        .send(
            Method::DELETE,
            &format!("/api/auth/sessions/{id}"),
            Some(json!({ "current_password": "test-pass-123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(res.set_cookie(SESSION).is_none());

    ws::closed(&mut socket).await;
    let res = desktop.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    // This device stays signed in.
    assert_eq!(firefox.sessions().await.len(), 1);
    let res = firefox.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
}

async fn session_id(pool: &PgPool, device: &Device) -> Uuid {
    sqlx::query_scalar("SELECT id FROM sessions WHERE token_hash = $1")
        .bind(session_hash(device))
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn live(pool: &PgPool, device: &Device) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE token_hash = $1)")
        .bind(session_hash(device))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A stolen session cannot sign the owner out: another device needs the
/// current password, missing (as from an app of v0.14) or wrong.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_another_device_needs_the_password(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let path = format!("/api/auth/sessions/{}", session_id(&pool, &desktop).await);

    for (body, code) in [
        (None, "required"),
        (Some(json!({})), "required"),
        (Some(json!({ "current_password": "" })), "required"),
        (Some(json!({ "current_password": "password124" })), "wrong"),
    ] {
        let res = firefox.send(Method::DELETE, &path, body.clone()).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body:?}: {}",
            res.body
        );
        assert_eq!(res.body["fields"]["current_password"], code, "{body:?}");
        assert!(live(&pool, &desktop).await, "{body:?}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_all_other_devices_keeps_this_one(pool: PgPool) {
    let (addr, _socket_state) = common::serve_ws(pool.clone()).await;
    let state = common::ws_state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let mut safari = login(&state, "ada@example.com", SAFARI_IOS).await;
    let mut socket = connect(addr, &desktop).await;
    // Another account's session is untouched.
    let mut bob = Client::new(pool.clone());
    bob.bootstrap().await;
    bob.register("bob@example.com", "test-pass-123", "Bob")
        .await;

    let res = firefox
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(json!({ "current_password": "test-pass-123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(res.set_cookie(SESSION).is_none());

    ws::closed(&mut socket).await;
    for other in [&mut desktop, &mut safari] {
        let res = other.send(Method::GET, "/api/me", None).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    }
    let sessions = firefox.sessions().await;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["current"], true);
    let res = bob.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);

    // Alone already: nothing to sign out, and still 204.
    let res = firefox
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(json!({ "current_password": "test-pass-123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(firefox.sessions().await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_all_other_devices_needs_the_password(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;

    for (body, code) in [
        (json!({}), "required"),
        (json!({ "current_password": "password124" }), "wrong"),
    ] {
        let res = firefox
            .send(
                Method::POST,
                "/api/auth/sessions/revoke-others",
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}: {}",
            res.body
        );
        assert_eq!(res.body["fields"]["current_password"], code, "{body}");
    }
    assert!(live(&pool, &desktop).await);
    assert!(live(&pool, &firefox).await);
}

/// Wrong guesses share the count of the account's signed-in guesses with a
/// password change: a stolen session cannot try passwords here without end.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn wrong_passwords_count_like_a_password_change(pool: PgPool) {
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "API_LINK_PREVIEWS" => Some("false".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(common::redis_url()),
        "API_RATE_LOGIN_FAILURES_PER_ACCOUNT" => Some("2".to_owned()),
        _ => None,
    })
    .expect("limit test config");
    let state = AppState::with_pool(&config, pool.clone()).expect("state");
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let path = format!("/api/auth/sessions/{}", session_id(&pool, &desktop).await);
    let wrong = json!({ "current_password": "password124" });

    let res = firefox
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(wrong.clone()),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let res = firefox
        .send(
            Method::POST,
            "/api/auth/password",
            Some(json!({ "current_password": "password124", "password": "battery staple" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    // Used up: even the right password waits now, here and for one device.
    let right = json!({ "current_password": "test-pass-123" });
    let res = firefox
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(right.clone()),
        )
        .await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    let res = firefox.send(Method::DELETE, &path, Some(right)).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert!(live(&pool, &desktop).await);
}

/// An account without a password (it signs in through a provider) sends
/// none, but only from a session signed in less than ten minutes ago.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_without_a_password_needs_a_recent_sign_in(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let safari = login(&state, "ada@example.com", SAFARI_IOS).await;
    sqlx::query("UPDATE users SET password_hash = NULL WHERE email = 'ada@example.com'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '11 minutes' WHERE token_hash = $1",
    )
    .bind(session_hash(&firefox))
    .execute(&pool)
    .await
    .unwrap();

    let res = firefox
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "reauth_required");
    let path = format!("/api/auth/sessions/{}", session_id(&pool, &safari).await);
    let res = firefox.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "reauth_required");
    assert!(live(&pool, &safari).await);

    // The desktop app signed in just now.
    let res = desktop.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = desktop
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(!live(&pool, &firefox).await);
    assert!(live(&pool, &desktop).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_this_device_is_a_logout(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let id = firefox.sessions().await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let old_csrf = firefox.client.csrf.clone();

    let res = firefox
        .send(Method::DELETE, &format!("/api/auth/sessions/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let cleared = res.set_cookie(SESSION).expect("session cookie cleared");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    assert!(res.set_cookie(common::CSRF).is_some());
    let token = res.body["csrf_token"].as_str().expect("csrf_token");
    assert_ne!(Some(token.to_owned()), old_csrf);

    let res = firefox.send(Method::GET, "/api/auth/session", None).await;
    assert_eq!(res.body["user"], Value::Null);
    // The other device is untouched.
    assert_eq!(desktop.sessions().await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn another_accounts_session_is_not_found(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = register(&state, FIREFOX_WINDOWS).await;
    let mut bob = Client::new(pool.clone());
    bob.bootstrap().await;
    bob.register("bob@example.com", "test-pass-123", "Bob")
        .await;
    let bobs: Uuid = sqlx::query_scalar(
        "SELECT s.id FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE u.email = 'bob@example.com'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    for path in [
        format!("/api/auth/sessions/{bobs}"),
        format!("/api/auth/sessions/{}", Uuid::new_v4()),
        "/api/auth/sessions/not-a-uuid".to_owned(),
    ] {
        let res = ada.send(Method::DELETE, &path, None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{path}: {}", res.body);
        assert_eq!(res.body["error"], "not_found");
    }
    let res = bob.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_a_device_needs_the_csrf_token(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut firefox = register(&state, FIREFOX_WINDOWS).await;
    let desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM sessions WHERE token_hash = $1")
        .bind(session_hash(&desktop))
        .fetch_one(&pool)
        .await
        .unwrap();

    firefox.client.csrf = None;
    let res = firefox
        .send(Method::DELETE, &format!("/api/auth/sessions/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "csrf_invalid");
    let live: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE id = $1)")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(live);
}

/// 4 hours absolute, 1 hour idle: renewals are written in 5-minute steps.
fn lifetime_state(pool: PgPool) -> AppState {
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "API_LINK_PREVIEWS" => Some("false".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(common::redis_url()),
        "API_SESSION_TTL_HOURS" => Some("4".to_owned()),
        "API_SESSION_IDLE_HOURS" => Some("1".to_owned()),
        _ => None,
    })
    .expect("lifetime test config");
    AppState::with_pool(&config, pool).expect("state")
}

async fn version(pool: &PgPool) -> Option<String> {
    sqlx::query_scalar("SELECT device_version FROM sessions")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn row(pool: &PgPool) -> (DateTime<Utc>, String, String) {
    sqlx::query_as("SELECT last_used_at, device_client, device_os FROM sessions")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Moves the session back: used `used_ago` seconds ago, expiring in
/// `expires_in` seconds.
async fn age(pool: &PgPool, used_ago: i64, expires_in: i64) {
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '10 minutes', \
             last_used_at = now() - make_interval(secs => $1), \
             expires_at = now() + make_interval(secs => $2)",
    )
    .bind(used_ago as f64)
    .bind(expires_in as f64)
    .execute(pool)
    .await
    .unwrap();
}

fn assert_near(actual: DateTime<Utc>, expected: DateTime<Utc>) {
    let off = (actual - expected).num_seconds().abs();
    assert!(off <= 5, "expected about {expected}, got {actual}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn last_use_moves_only_with_renewal(pool: PgPool) {
    let mut firefox = register(&lifetime_state(pool.clone()), FIREFOX_WINDOWS).await;

    // Within one renewal step of the full idle window: nothing is written.
    age(&pool, 120, 3600 - 60).await;
    let (before, _, _) = row(&pool).await;
    let res = firefox.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(row(&pool).await.0, before);

    // Due for renewal: the same write moves the last use to now.
    age(&pool, 1200, 300).await;
    let res = firefox.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
    let (after, client, os) = row(&pool).await;
    assert_near(after, Utc::now());
    assert_eq!((client.as_str(), os.as_str()), ("firefox", "windows"));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unknown_device_is_filled_on_the_next_renewal(pool: PgPool) {
    let mut firefox = register(&lifetime_state(pool.clone()), FIREFOX_WINDOWS).await;
    // A session from before devices were recorded.
    sqlx::query("UPDATE sessions SET device_client = 'unknown', device_os = 'other'")
        .execute(&pool)
        .await
        .unwrap();

    // Not due: the device stays unknown.
    age(&pool, 120, 3600 - 60).await;
    firefox.send(Method::GET, "/api/me", None).await;
    let (_, client, os) = row(&pool).await;
    assert_eq!((client.as_str(), os.as_str()), ("unknown", "other"));

    // Due: the renewal stores this request's device.
    age(&pool, 1200, 300).await;
    firefox.send(Method::GET, "/api/me", None).await;
    let (_, client, os) = row(&pool).await;
    assert_eq!((client.as_str(), os.as_str()), ("firefox", "windows"));

    // A known device is never overwritten by a later request's.
    firefox.ua = SAFARI_IOS;
    age(&pool, 1200, 300).await;
    firefox.send(Method::GET, "/api/me", None).await;
    let (_, client, os) = row(&pool).await;
    assert_eq!((client.as_str(), os.as_str()), ("firefox", "windows"));
}

/// The version follows the browser's updates with the renewal, also of a
/// session from before versions were recorded; another browser's request
/// leaves it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_version_follows_the_same_browser_at_renewal(pool: PgPool) {
    const FIREFOX_133: &str =
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";
    let mut firefox = register(&lifetime_state(pool.clone()), FIREFOX_WINDOWS).await;
    assert_eq!(version(&pool).await.as_deref(), Some("132"));
    sqlx::query("UPDATE sessions SET device_version = NULL")
        .execute(&pool)
        .await
        .unwrap();

    for (ua, stored) in [
        (FIREFOX_WINDOWS, "132"),
        (FIREFOX_133, "133"),
        (SAFARI_IOS, "133"),
        // Without a version it says nothing new.
        ("Mozilla/5.0 (Windows NT 10.0) Firefox/beta", "133"),
    ] {
        firefox.ua = ua;
        age(&pool, 1200, 300).await;
        let res = firefox.send(Method::GET, "/api/me", None).await;
        assert_eq!(res.status, StatusCode::OK);
        assert_eq!(version(&pool).await.as_deref(), Some(stored), "{ua}");
    }
}

const NEW_SIGN_IN: &str = "Neue Anmeldung bei deinem Gelabber-Konto";

/// A state with account mail, and Ada registered and confirmed from `ua`:
/// the confirmation is her first sign-in.
async fn confirmed(pool: &PgPool, ua: &'static str) -> (AppState, Mailer, Device) {
    let mut state = common::state(pool.clone());
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    let mut device = Device {
        client: Client::with_state(state.clone()),
        ua,
    };
    device.send(Method::GET, "/api/auth/session", None).await;
    let res = device
        .send(
            Method::POST,
            "/api/auth/register",
            Some(json!({ "email": "ada@example.com", "password": "test-pass-123", "name": "Ada", "username": "ada" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = common::settled_mails(&mailer).await;
    let (_, rest) = sent[0].body.split_once("#token=").expect("link in mail");
    let token: String = rest.chars().take(64).collect();
    let res = device
        .send(
            Method::POST,
            "/api/auth/verify-email",
            Some(json!({ "token": token, "password": "test-pass-123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    (state, mailer, device)
}

/// The bodies of the new-device mails Ada got so far.
async fn new_sign_in_mails(mailer: &Mailer) -> Vec<String> {
    common::settled_mails(mailer)
        .await
        .into_iter()
        .filter(|mail| mail.subject == NEW_SIGN_IN)
        .map(|mail| {
            assert_eq!(mail.to, "ada@example.com");
            mail.body
        })
        .collect()
}

/// The clients the list marks as new.
async fn marked_new(device: &mut Device) -> Vec<String> {
    device
        .sessions()
        .await
        .iter()
        .filter(|session| session["new"].as_bool().expect("new"))
        .map(|session| session["client"].as_str().unwrap().to_owned())
        .collect()
}

/// Moves everything the account's devices recorded `days` into the past.
async fn age_devices(pool: &PgPool, days: i32) {
    sqlx::query(
        "UPDATE account_devices_seen SET last_seen_at = last_seen_at - make_interval(days => $1), \
             new_at = new_at - make_interval(days => $1)",
    )
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_sign_in_from_a_new_device_is_mailed_and_marked_for_a_day(pool: PgPool) {
    let (state, mailer, mut firefox) = confirmed(&pool, FIREFOX_WINDOWS).await;
    // Neither the first sign-in nor another one from the same device.
    login(&state, "ada@example.com", FIREFOX_WINDOWS).await;
    assert_eq!(new_sign_in_mails(&mailer).await, [""; 0]);
    assert_eq!(marked_new(&mut firefox).await, [""; 0]);

    let mut desktop = login(&state, "ada@example.com", DESKTOP_LINUX).await;
    let mails = new_sign_in_mails(&mailer).await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    for part in [
        "chat.example.org",
        "Gelabber für Linux",
        "https://chat.example.org/settings/security",
    ] {
        assert!(mails[0].contains(part), "{part} in {}", mails[0]);
    }
    assert_eq!(marked_new(&mut firefox).await, ["desktop"]);

    // Signing out and in again does not take the mark away.
    desktop.send(Method::POST, "/api/auth/logout", None).await;
    login(&state, "ada@example.com", DESKTOP_LINUX).await;
    assert_eq!(marked_new(&mut firefox).await, ["desktop"]);
    age_devices(&pool, 1).await;
    assert_eq!(marked_new(&mut firefox).await, [""; 0]);
    // It was the known device all along: no second mail.
    assert_eq!(new_sign_in_mails(&mailer).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn one_new_device_an_hour_is_mailed_and_each_is_marked(pool: PgPool) {
    let (state, mailer, mut firefox) = confirmed(&pool, FIREFOX_WINDOWS).await;
    login(&state, "ada@example.com", DESKTOP_LINUX).await;
    login(&state, "ada@example.com", SAFARI_IOS).await;
    let mails = new_sign_in_mails(&mailer).await;
    assert_eq!(mails.len(), 1, "{mails:?}");
    assert!(mails[0].contains("Gelabber für Linux"), "{}", mails[0]);
    let mut marked = marked_new(&mut firefox).await;
    marked.sort_unstable();
    assert_eq!(marked, ["desktop", "safari"]);
}

/// 90 days count from the last use, not from the last sign-in.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_device_unused_for_90_days_is_new_again(pool: PgPool) {
    let (state, mailer, mut firefox) = confirmed(&pool, FIREFOX_WINDOWS).await;
    age_devices(&pool, 89).await;
    login(&state, "ada@example.com", FIREFOX_WINDOWS).await;
    assert_eq!(new_sign_in_mails(&mailer).await, [""; 0]);

    // Signed in long ago and used today: a renewal of the session.
    age_devices(&pool, 91).await;
    sqlx::query("UPDATE sessions SET expires_at = now() + interval '1 hour' WHERE token_hash = $1")
        .bind(session_hash(&firefox))
        .execute(&pool)
        .await
        .unwrap();
    firefox.sessions().await;
    login(&state, "ada@example.com", FIREFOX_WINDOWS).await;
    assert_eq!(new_sign_in_mails(&mailer).await, [""; 0]);

    age_devices(&pool, 91).await;
    login(&state, "ada@example.com", FIREFOX_WINDOWS).await;
    assert_eq!(new_sign_in_mails(&mailer).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_sign_in_never_fails_over_its_notice(pool: PgPool) {
    let (mut state, _, _) = confirmed(&pool, FIREFOX_WINDOWS).await;
    state.mail = Some(Mailer::refusing(
        &url::Url::parse("https://chat.example.org/").unwrap(),
    ));
    login(&state, "ada@example.com", DESKTOP_LINUX).await;
    sqlx::query("DROP TABLE account_devices_seen")
        .execute(&pool)
        .await
        .unwrap();
    login(&state, "ada@example.com", SAFARI_IOS).await;
}
