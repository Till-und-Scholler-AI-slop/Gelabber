use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use gelabber_api::{AppState, Config, Workers, app};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tower::ServiceExt;

fn config(postgres: SocketAddr, redis: SocketAddr, ready_timeout_ms: u64) -> Config {
    Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "DATABASE_URL" => Some(format!("postgres://u:p@{postgres}/db")),
        "REDIS_URL" => Some(format!("redis://{redis}")),
        "API_READY_TIMEOUT_MS" => Some(ready_timeout_ms.to_string()),
        _ => None,
    })
    .expect("test config is valid")
}

async fn get(state: AppState, path: &str) -> (StatusCode, Value) {
    let response = app(state)
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 16).await.unwrap();
    let json = serde_json::from_slice(&bytes).expect("response body is JSON");
    (status, json)
}

/// A loopback port that refuses connections instead of hanging: the local
/// end of a connection the guard keeps open. Nothing listens on it, so
/// Linux and macOS both answer a connect with a reset, and the open
/// connection keeps the port taken, so nothing else binds it in between. A
/// socket that is only bound would also keep the port, but macOS drops
/// connects to it until the caller gives up.
async fn closed_port() -> (SocketAddr, (TcpListener, TcpStream, TcpStream)) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (remote, _) = listener.accept().await.unwrap();
    (local.local_addr().unwrap(), (listener, local, remote))
}

/// A TCP server that accepts connections and never answers, simulating a
/// dependency that is reachable but stalled.
async fn silent_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });
    (addr, handle)
}

#[tokio::test]
async fn health_answers_without_dependencies() {
    let (unreachable, _bound) = closed_port().await;
    let state = AppState::from_config(&config(unreachable, unreachable, 500)).unwrap();

    let (status, body) = get(state, "/health").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, serde_json::json!({ "status": "ok" }));
}

#[tokio::test]
async fn ready_reports_each_refused_dependency() {
    let (postgres, _postgres_bound) = closed_port().await;
    let (redis, _redis_bound) = closed_port().await;
    let state = AppState::from_config(&config(postgres, redis, 2000)).unwrap();

    let started = Instant::now();
    let (status, body) = get(state, "/ready").await;
    let elapsed = started.elapsed();

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "not_ready");
    for check in ["postgres", "redis"] {
        assert_eq!(body["checks"][check]["status"], "error", "{check}: {body}");
        assert_eq!(
            body["checks"][check]["error"], "connection_refused",
            "{check}: {body}"
        );
        assert!(body["checks"][check]["latency_ms"].is_u64(), "{body}");
    }
    assert_no_driver_detail(&body);
    assert!(
        elapsed < Duration::from_secs(1),
        "refused connections must fail fast, took {elapsed:?}"
    );
}

/// The public body must only carry the coarse class, never the raw driver
/// message (which can include OS error text, user or database names).
fn assert_no_driver_detail(body: &Value) {
    let text = body.to_string().to_lowercase();
    for needle in [
        "os error",
        "connection refused",
        "error returned",
        "error communicating",
        "timed out after",
        "user \"",
        "database \"",
    ] {
        assert!(
            !text.contains(needle),
            "public body leaks driver detail ({needle:?}): {text}"
        );
    }
}

#[tokio::test]
async fn ready_does_not_hang_on_stalled_dependencies() {
    let (postgres, pg_task) = silent_server().await;
    let (redis, redis_task) = silent_server().await;
    let state = AppState::from_config(&config(postgres, redis, 300)).unwrap();

    let started = Instant::now();
    let (status, body) = get(state, "/ready").await;
    let elapsed = started.elapsed();

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "not_ready");
    for check in ["postgres", "redis"] {
        assert_eq!(body["checks"][check]["status"], "error", "{check}: {body}");
        assert_eq!(
            body["checks"][check]["error"], "timed_out",
            "{check}: {body}"
        );
    }
    assert_no_driver_detail(&body);
    assert!(
        elapsed < Duration::from_secs(2),
        "stalled dependencies must hit the deadline, took {elapsed:?}"
    );

    pg_task.abort();
    redis_task.abort();
}

/// Like `silent_server`, but counts the connections it accepted.
async fn counting_server() -> (
    SocketAddr,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = accepted.clone();
    let handle = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            held.push(socket);
        }
    });
    (addr, accepted, handle)
}

/// `/ready` is public: a burst of requests must not open a database and a
/// Redis connection each.
#[tokio::test]
async fn ready_probes_once_for_a_burst() {
    let (postgres, pg_accepted, pg_task) = counting_server().await;
    let (redis, redis_accepted, redis_task) = counting_server().await;
    let mut state = AppState::from_config(&config(postgres, redis, 300)).unwrap();
    // Only `/ready` may connect: the workers would try the pool too.
    state.workers = Workers::none();
    let app = app(state);

    let burst = (0..20).map(|_| {
        app.clone()
            .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
    });
    for response in futures_util::future::join_all(burst).await {
        assert_eq!(response.unwrap().status(), StatusCode::SERVICE_UNAVAILABLE);
    }
    let again = app
        .oneshot(Request::get("/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::SERVICE_UNAVAILABLE);

    // One probe for the burst and the request after it; a probe per
    // request would be 21 each.
    let ordering = std::sync::atomic::Ordering::SeqCst;
    let (pg, redis) = (pg_accepted.load(ordering), redis_accepted.load(ordering));
    assert_eq!((pg, redis), (1, 1), "postgres and redis connections");
    pg_task.abort();
    redis_task.abort();
}

#[tokio::test]
async fn metrics_is_prometheus_text_and_health_stays_json() {
    let (unreachable, _bound) = closed_port().await;
    let state = AppState::from_config(&config(unreachable, unreachable, 500)).unwrap();
    let app = app(state);

    let health = app
        .clone()
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    let health_bytes = to_bytes(health.into_body(), 1 << 16).await.unwrap();
    let health_json: Value = serde_json::from_slice(&health_bytes).unwrap();
    assert_eq!(health_json["status"], "ok");

    let metrics = app
        .oneshot(Request::get("/metrics").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(metrics.status(), StatusCode::OK);
    let content_type = metrics
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        content_type.starts_with("text/plain"),
        "metrics content-type: {content_type}"
    );
    let body = to_bytes(metrics.into_body(), 1 << 16).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(text.contains("# TYPE gelabber_http_requests_total counter"));
    assert!(text.contains("gelabber_http_requests_total{method=\"GET\",status=\"200\"}"));
    assert!(!text.contains("\"status\":\"ok\""));
}

/// The `x-request-id` header of a response: 16 lowercase hex characters.
fn request_id(response: &axum::response::Response) -> String {
    let id = response
        .headers()
        .get("x-request-id")
        .expect("x-request-id header")
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(id.len(), 16, "{id:?}");
    assert!(
        id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')),
        "{id:?}"
    );
    id
}

/// Every response names its request, so a reported error can be found in
/// the log (GEL-216); two requests never share an id.
#[tokio::test]
async fn every_response_carries_its_own_request_id() {
    let (unreachable, _bound) = closed_port().await;
    let mut state = AppState::from_config(&config(unreachable, unreachable, 500)).unwrap();
    state.workers = Workers::none();
    let app = app(state);

    let first = app
        .clone()
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let second = app
        .oneshot(Request::get("/nowhere").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(second.status(), StatusCode::NOT_FOUND);
    assert_ne!(request_id(&first), request_id(&second));
}

/// An id the caller sends is not taken over: a caller could otherwise put
/// one that collides with another request's into the log.
#[tokio::test]
async fn an_incoming_request_id_is_replaced() {
    let (unreachable, _bound) = closed_port().await;
    let mut state = AppState::from_config(&config(unreachable, unreachable, 500)).unwrap();
    state.workers = Workers::none();
    let app = app(state);

    for sent in ["abc", "0123456789abcdef"] {
        let response = app
            .clone()
            .oneshot(
                Request::get("/health")
                    .header("x-request-id", sent)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(request_id(&response), sent);
    }
}

/// What the API logs, as `telemetry::init` writes it, into memory.
#[derive(Clone, Default)]
pub(crate) struct LogBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'w> tracing_subscriber::fmt::MakeWriter<'w> for LogBuffer {
    type Writer = LogBuffer;

    fn make_writer(&'w self) -> Self::Writer {
        self.clone()
    }
}

impl LogBuffer {
    /// Captures what this thread logs until the guard drops. The subscriber
    /// is this thread's only, so the tests that run beside it in the
    /// process log nowhere.
    pub(crate) fn capture(&self) -> tracing::subscriber::DefaultGuard {
        self.capture_level("info")
    }

    /// [`Self::capture`] with the levels of `filter`.
    pub(crate) fn capture_level(&self, filter: &str) -> tracing::subscriber::DefaultGuard {
        // While at most one subscriber is alive, tracing-core 0.1 asks the
        // thread that first reaches a log statement whether it is enabled,
        // and remembers the answer for every thread: a test on another
        // thread, which has no subscriber, disables it for this one too. A
        // second subscriber that lives as long as the process makes it ask
        // every subscriber instead.
        static OTHER: std::sync::OnceLock<tracing::Dispatch> = std::sync::OnceLock::new();
        OTHER.get_or_init(|| tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default()));
        tracing::subscriber::set_default(gelabber_shared::telemetry::subscriber(
            tracing_subscriber::EnvFilter::new(filter),
            self.clone(),
        ))
    }

    /// The JSON lines that mention `id` anywhere.
    pub(crate) fn lines_with(&self, id: &str) -> Vec<Value> {
        let bytes = self.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .filter(|line| line.contains(id))
            .map(|line| serde_json::from_str(line).expect("log line is JSON"))
            .collect()
    }
}

/// A line is captured even when a test on another thread, which logs
/// nowhere, reached the same log statement first.
#[test]
fn a_line_is_captured_after_another_thread_reached_its_statement() {
    fn say(id: &str) {
        tracing::info!(id, "said");
    }
    let log = LogBuffer::default();
    let _logging = log.capture();
    std::thread::spawn(|| say("elsewhere")).join().unwrap();
    say("here");
    assert_eq!(log.lines_with("here").len(), 1);
}

/// The access line of a request holds the id its response names.
#[tokio::test]
async fn the_access_line_names_the_request_id() {
    let log = LogBuffer::default();
    let _logging = log.capture();
    let (unreachable, _bound) = closed_port().await;
    let mut state = AppState::from_config(&config(unreachable, unreachable, 500)).unwrap();
    state.workers = Workers::none();

    let response = app(state)
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let id = request_id(&response);

    let lines = log.lines_with(&id);
    assert!(
        lines.iter().any(|line| {
            line["span"]["name"] == "http_request"
                && line["span"]["request_id"] == id.as_str()
                && line["status"] == 200
        }),
        "no access line with {id}: {lines:?}"
    );
}

/// A server fault names its request in the body, in the header and in its
/// log lines alike, so the reference a person reads off the error finds
/// them (GEL-216). A refusal (4xx) has the header only.
#[tokio::test]
async fn a_server_fault_names_its_request_in_body_header_and_log() {
    let log = LogBuffer::default();
    let _logging = log.capture();
    // No database: looking up the session cookie fails.
    let (unreachable, _bound) = closed_port().await;
    let mut state = AppState::from_config(&config(unreachable, unreachable, 300)).unwrap();
    state.workers = Workers::none();
    let app = app(state);
    let cookie = format!("gelabber_session={}", "a".repeat(64));

    let response = app
        .clone()
        .oneshot(
            Request::get("/api/me")
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let id = request_id(&response);
    let bytes = to_bytes(response.into_body(), 1 << 16).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"], "internal");
    assert_eq!(body["request_id"], id.as_str(), "{body}");

    let lines = log.lines_with(&id);
    assert!(
        lines
            .iter()
            .any(|line| line["message"] == "request failed" && line["request_id"] == id.as_str()),
        "no error line with {id}: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line["span"]["request_id"] == id.as_str() && line["status"] == 500),
        "no access line with {id}: {lines:?}"
    );

    let refused = app
        .oneshot(Request::get("/api/me").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    request_id(&refused);
    let bytes = to_bytes(refused.into_body(), 1 << 16).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(body.get("request_id").is_none(), "{body}");
}
