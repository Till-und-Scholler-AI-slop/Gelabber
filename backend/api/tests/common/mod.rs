//! Shared in-process HTTP client for the integration tests: one router, a
//! cookie jar that replays `Set-Cookie` like a browser would, and the CSRF
//! token from the last JSON body that carried one.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use gelabber_api::storage::ObjectStore;
use gelabber_api::{AppState, Config, app};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

pub mod authenticator;
pub mod mock_issuer;
pub mod passkey;
pub mod pictures;
pub mod slow_redis;
pub mod ws;

/// The migrations of every test database, for
/// `#[sqlx::test(migrator = "crate::common::MIGRATOR")]`. A bare
/// `#[sqlx::test]` writes all of them into each test again, which the
/// compiler then expands anew after every edit.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub const SESSION: &str = "gelabber_session";

/// Empties the database of a `#[sqlx::test(migrations = false)]` test, which
/// starts from an older schema: `migrated-template.sh` hands out databases that
/// hold today's already.
pub async fn without_schema(pool: &PgPool) {
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(pool)
        .await
        .expect("emptying the test database");
}

/// What `mailer` sent, once every mail task spawned so far has ended
/// ([`gelabber_api::mail::Mailer::settled`]): a mail missing then is not
/// sent at all. Fails after [`ws::WAIT`].
pub async fn settled_mails(mailer: &gelabber_api::mail::Mailer) -> Vec<gelabber_api::mail::Sent> {
    tokio::time::timeout(ws::WAIT, mailer.settled())
        .await
        .expect("mail tasks still running");
    mailer.outbox()
}

/// What a statement waits for, as `pg_stat_activity` names it.
#[derive(Clone, Copy, Debug)]
pub enum Wait {
    /// Any lock (`wait_event_type = 'Lock'`), advisory locks included.
    Lock,
    /// An advisory lock (`wait_event = 'advisory'`), such as
    /// `delivery::lock_channel` or a test's own `pg_advisory_lock`.
    Advisory,
}

/// Waits until `count` statements of this test's database wait for a
/// lock: the work that should block on a row someone holds now does.
/// Fails once `ended()` holds first: that work finished without blocking.
///
/// There is no deadline (GEL-488): a loaded host only makes the wait
/// longer. Work that neither blocks nor ends hangs the test: plain
/// `cargo test` has no per-test limit, so run such a test with
/// `cargo nextest run`, as CI does, which ends it after the limit in
/// `backend/.config/nextest.toml`.
pub async fn lock_waiters(pool: &PgPool, count: i64, ended: impl Fn() -> bool) {
    assert!(
        waiters_or(pool, Wait::Lock, count, ended).await,
        "the work ended before {count} statements waited for a lock"
    );
}

/// [`lock_waiters`] for advisory locks only.
pub async fn advisory_waiters(pool: &PgPool, count: i64, ended: impl Fn() -> bool) {
    assert!(
        waiters_or(pool, Wait::Advisory, count, ended).await,
        "the work ended before {count} statements waited for an advisory lock"
    );
}

/// Waits until `count` statements of this test's database wait for `kind`
/// (true), or until `ended()` holds first (false). No deadline, as for
/// [`lock_waiters`].
pub async fn waiters_or(pool: &PgPool, kind: Wait, count: i64, ended: impl Fn() -> bool) -> bool {
    let query = match kind {
        Wait::Lock => {
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'"
        }
        Wait::Advisory => {
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event = 'advisory'"
        }
    };
    loop {
        let waiting: i64 = sqlx::query_scalar(query)
            .fetch_one(pool)
            .await
            .expect("pg_stat_activity");
        if waiting >= count {
            return true;
        }
        if ended() {
            return false;
        }
        // A poll interval, not a deadline.
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

pub const CSRF: &str = "gelabber_csrf";

pub fn state(pool: PgPool) -> AppState {
    state_with(pool, &[])
}

/// [`state`] with some settings in place of the test defaults.
pub fn state_with(pool: PgPool, settings: &[(&str, &str)]) -> AppState {
    let config = Config::from_source(|key| {
        if let Some((_, value)) = settings.iter().find(|(name, _)| *name == key) {
            return Some((*value).to_owned());
        }
        match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            // Previews fetch in the background; tests/previews.rs turns them on.
            "API_LINK_PREVIEWS" => Some("false".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
            "REDIS_URL" => Some(redis_url()),
            "API_SESSION_TTL_HOURS" => Some("2".to_owned()),
            _ => None,
        }
    })
    .expect("test config");
    AppState::with_pool(&config, pool).expect("state")
}

pub fn redis_url() -> String {
    std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

/// Real Redis + short heartbeat so gateway tests finish quickly. Most tests
/// leave some sockets unread while they assert events on another socket, so
/// those do not answer heartbeats: the dead timeout must outlive the whole
/// test, on a slow machine too. Tests of the timeout set their own.
pub const WS_DEAD_MS: u64 = 60_000;

pub fn ws_state(pool: PgPool) -> AppState {
    ws_state_with_dead(pool, WS_DEAD_MS)
}

pub fn ws_state_with_dead(pool: PgPool, dead_ms: u64) -> AppState {
    ws_state_with(pool, &[("API_WS_DEAD_MS", dead_ms.to_string())])
}

/// [`ws_state`] with some settings in place of the test defaults.
pub fn ws_state_with(pool: PgPool, settings: &[(&str, String)]) -> AppState {
    let redis = redis_url();
    let config = Config::from_source(|key| {
        if let Some((_, value)) = settings.iter().find(|(name, _)| *name == key) {
            return Some(value.clone());
        }
        match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            // Previews fetch in the background; tests/previews.rs turns them on.
            "API_LINK_PREVIEWS" => Some("false".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
            "REDIS_URL" => Some(redis.clone()),
            "API_SESSION_TTL_HOURS" => Some("2".to_owned()),
            "API_WS_HEARTBEAT_MS" => Some("40".to_owned()),
            "API_WS_DEAD_MS" => Some(WS_DEAD_MS.to_string()),
            "API_WS_REPLAY" => Some("8".to_owned()),
            "API_WS_IDLE_MS" => Some("30000".to_owned()),
            "API_WS_PRESENCE_TTL_MS" => Some("2000".to_owned()),
            _ => None,
        }
    })
    .expect("ws test config");
    AppState::with_pool(&config, pool).expect("state")
}

pub async fn serve_ws(pool: PgPool) -> (std::net::SocketAddr, AppState) {
    serve_ws_with_dead(pool, WS_DEAD_MS).await
}

pub async fn serve_ws_with_dead(pool: PgPool, dead_ms: u64) -> (std::net::SocketAddr, AppState) {
    let state = ws_state_with_dead(pool, dead_ms);
    (serve_ws_state(state.clone()).await, state)
}

/// Serve a state the test has adjusted.
pub async fn serve_ws_state(state: AppState) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let addr = listener.local_addr().expect("local addr");
    let router = app(state.clone());
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    state
        .gateway
        .wait_ready(std::time::Duration::from_secs(2))
        .await
        .expect("redis pub/sub");
    addr
}

/// Like [`ws_state`] but with a short per-client idle so presence tests finish quickly.
pub fn ws_state_idle(pool: PgPool, idle_ms: u64) -> AppState {
    let redis = redis_url();
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        // Previews fetch in the background; tests/previews.rs turns them on.
        "API_LINK_PREVIEWS" => Some("false".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(redis.clone()),
        "API_SESSION_TTL_HOURS" => Some("2".to_owned()),
        "API_WS_HEARTBEAT_MS" => Some("40".to_owned()),
        "API_WS_DEAD_MS" => Some("2000".to_owned()),
        "API_WS_REPLAY" => Some("8".to_owned()),
        "API_WS_IDLE_MS" => Some(idle_ms.to_string()),
        "API_WS_PRESENCE_TTL_MS" => Some("2000".to_owned()),
        _ => None,
    })
    .expect("idle ws test config");
    AppState::with_pool(&config, pool).expect("state")
}

pub async fn serve_ws_idle(pool: PgPool, idle_ms: u64) -> (std::net::SocketAddr, AppState) {
    let state = ws_state_idle(pool, idle_ms);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let addr = listener.local_addr().expect("local addr");
    let router = app(state.clone());
    tokio::spawn(async move {
        axum::serve(listener, router).await.expect("serve");
    });
    state
        .gateway
        .wait_ready(std::time::Duration::from_secs(2))
        .await
        .expect("redis pub/sub");
    (addr, state)
}

pub struct Response {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
}

impl Response {
    pub fn set_cookie(&self, name: &str) -> Option<String> {
        self.headers
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.starts_with(&format!("{name}=")))
            .map(str::to_owned)
    }
}

/// Browser stand-in: one router, a cookie jar, and the CSRF token from the
/// last JSON body that carried one.
pub struct Client {
    pub app: Router,
    pub store: ObjectStore,
    pub jar: BTreeMap<String, String>,
    pub csrf: Option<String>,
    pub user_id: Option<String>,
    pub db: PgPool,
}

impl Client {
    pub fn new(pool: PgPool) -> Self {
        Self::with_state(state(pool))
    }

    pub fn with_state(state: AppState) -> Self {
        Self::from_state(state)
    }

    pub fn from_state(state: AppState) -> Self {
        Self {
            app: app(state.clone()),
            store: state.store.clone(),
            jar: BTreeMap::new(),
            csrf: None,
            user_id: None,
            db: state.db.clone(),
        }
    }

    /// Make this user and `other` friends directly (#563), so a DM between
    /// them opens as an ordinary one.
    pub async fn befriend(&self, other: &str) {
        befriend(&self.db, self.user_id(), other).await;
    }

    /// Same as [`Self::new`] but with the short gateway timings of [`ws_state`].
    pub fn with_redis(pool: PgPool) -> Self {
        Self::with_state(ws_state(pool))
    }

    /// A server created with it starts without the lines about who joined
    /// (GEL-138), as those from before v0.30: its channels hold only what a
    /// test writes, and no event of a line comes in between. A test about
    /// the lines creates its server with [`Self::send_raw`], which leaves
    /// them on, or switches them on.
    pub async fn send(&mut self, method: Method, path: &str, body: Option<Value>) -> Response {
        let creates = method == Method::POST && path == "/api/servers";
        let mut response = self.send_with(method, path, body, |_| {}).await;
        if creates && response.status == StatusCode::CREATED {
            let id: uuid::Uuid = response.body["id"].as_str().unwrap().parse().unwrap();
            sqlx::query("UPDATE servers SET system_channel_id = NULL WHERE id = $1")
                .bind(id)
                .execute(&self.db)
                .await
                .unwrap();
            response.body["system_channel_id"] = Value::Null;
        }
        response
    }

    /// Like [`send`] but keeps the raw body (redirects, file bytes).
    pub async fn send_raw(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        self.send_raw_with(method, path, body, |_| {}).await
    }

    /// [`send_raw`] with a hook on the request (a `Range` header, say).
    pub async fn send_raw_with(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Value>,
        tweak: impl FnOnce(&mut axum::http::request::Builder),
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut builder = Request::builder().method(method.clone()).uri(path);
        if !self.jar.is_empty() {
            let cookie = self
                .jar
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            builder = builder.header(COOKIE, cookie);
        }
        if method != Method::GET
            && let Some(token) = &self.csrf
        {
            builder = builder.header("x-csrf-token", token);
        }
        tweak(&mut builder);
        let request = match body {
            Some(json) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        // As large as an attachment may be (`API_ATTACHMENT_MAX_MB`).
        let bytes = to_bytes(response.into_body(), 1 << 30)
            .await
            .unwrap()
            .to_vec();
        (status, headers, bytes)
    }

    /// A non-JSON body (avatar upload); answers are JSON as usual.
    pub async fn send_bytes(
        &mut self,
        method: Method,
        path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(path);
        let cookie = self
            .jar
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        builder = builder
            .header(COOKIE, cookie)
            .header(CONTENT_TYPE, content_type);
        if let Some(token) = &self.csrf {
            builder = builder.header("x-csrf-token", token);
        }
        let request = builder.body(Body::from(bytes)).unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// The browser's PUT to a proxied upload link (#348), as `putPresigned`
    /// sends it: cookies, every header the presign answer lists except
    /// `Content-Length`, which comes from the body, and nothing else (no
    /// CSRF header of its own). `tweak` changes the request before it goes.
    pub async fn put_upload(
        &self,
        signed: &Value,
        bytes: Vec<u8>,
        tweak: impl FnOnce(&mut HeaderMap),
    ) -> (StatusCode, Value) {
        let mut headers = HeaderMap::new();
        for (name, value) in signed["headers"].as_object().expect("headers") {
            if !name.eq_ignore_ascii_case("content-length") {
                headers.insert(
                    axum::http::HeaderName::try_from(name.as_str()).unwrap(),
                    value.as_str().unwrap().parse().unwrap(),
                );
            }
        }
        headers.insert(axum::http::header::CONTENT_LENGTH, bytes.len().into());
        let cookie = self
            .jar
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        headers.insert(COOKIE, cookie.parse().unwrap());
        tweak(&mut headers);
        let mut request = Request::builder()
            .method(Method::PUT)
            .uri(signed["upload_url"].as_str().expect("upload_url"))
            .body(Body::from(bytes))
            .unwrap();
        *request.headers_mut() = headers;
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    pub async fn send_with(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Value>,
        tweak: impl FnOnce(&mut axum::http::request::Builder),
    ) -> Response {
        let mut builder = Request::builder().method(method.clone()).uri(path);
        if !self.jar.is_empty() {
            let cookie = self
                .jar
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            builder = builder.header(COOKIE, cookie);
        }
        if method != Method::GET
            && let Some(token) = &self.csrf
        {
            builder = builder.header("x-csrf-token", token);
        }
        tweak(&mut builder);
        let request = match body {
            Some(json) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(json.to_string()))
                .unwrap(),
            None => builder.body(Body::empty()).unwrap(),
        };

        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let body: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| panic!("non-JSON body: {}", String::from_utf8_lossy(&bytes)))
        };

        for raw in headers.get_all(SET_COOKIE).iter() {
            let raw = raw.to_str().unwrap();
            let (pair, attrs) = raw.split_once(';').unwrap_or((raw, ""));
            let (name, value) = pair.split_once('=').unwrap();
            if attrs.contains("Max-Age=0") || value.is_empty() {
                self.jar.remove(name);
            } else {
                self.jar.insert(name.to_owned(), value.to_owned());
            }
        }
        if let Some(token) = body.get("csrf_token").and_then(Value::as_str) {
            self.csrf = Some(token.to_owned());
        }
        if let Some(id) = body
            .get("user")
            .and_then(|user| user.get("id"))
            .and_then(Value::as_str)
        {
            self.user_id = Some(id.to_owned());
        }

        Response {
            status,
            headers,
            body,
        }
    }

    /// `GET /api/auth/session`: what the web client does on first paint.
    pub async fn bootstrap(&mut self) -> Response {
        self.send(Method::GET, "/api/auth/session", None).await
    }

    pub async fn register(&mut self, email: &str, password: &str, name: &str) -> Response {
        self.send(
            Method::POST,
            "/api/auth/register",
            Some(json!({
                "email": email, "password": password, "name": name,
                "username": unused_username(name),
            })),
        )
        .await
    }

    pub fn user_id(&self) -> &str {
        self.user_id
            .as_deref()
            .expect("user id after register/login")
    }

    pub async fn login(&mut self, email: &str, password: &str) -> Response {
        self.send(
            Method::POST,
            "/api/auth/login",
            Some(json!({ "email": email, "password": password })),
        )
        .await
    }
}

/// A username no other account of this test process has, for tests that do
/// not care which: the letters of `name` and a number.
pub fn unused_username(name: &str) -> String {
    static NEXT: AtomicU32 = AtomicU32::new(1000);
    let base: String = name
        .to_lowercase()
        .chars()
        .filter(char::is_ascii_lowercase)
        .take(20)
        .collect();
    format!("{base}{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The clock of the database, for a time it set: the one of this process may
/// be seconds apart.
pub async fn db_now(pool: &PgPool) -> chrono::DateTime<chrono::Utc> {
    sqlx::query_scalar("SELECT now()")
        .fetch_one(pool)
        .await
        .expect("the time")
}

/// Makes two accounts friends directly (#563), for tests about DMs that
/// do not care how the two met.
pub async fn befriend(pool: &PgPool, a: &str, b: &str) {
    sqlx::query(
        "INSERT INTO friendships (user_low, user_high) \
         VALUES (LEAST($1::uuid, $2::uuid), GREATEST($1::uuid, $2::uuid)) ON CONFLICT DO NOTHING",
    )
    .bind(a)
    .bind(b)
    .execute(pool)
    .await
    .expect("befriend");
}
