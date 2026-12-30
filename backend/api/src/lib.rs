// The account export is one `json!` of more fields than the default allows.
#![recursion_limit = "256"]
pub mod account;
pub mod attachments;
pub mod auth;
pub mod avatars;
pub mod blocks;
pub mod bots;
pub mod client_version;
pub mod config;
pub mod cookies;
pub mod csrf;
pub mod directory;
pub mod display_settings;
pub mod dms;
pub mod error;
pub mod feedback;
pub mod forums;
pub mod friends;
pub mod gateway;
pub mod gifs;
pub mod health;
pub mod i18n;
pub mod image_size;
pub mod json;
pub mod limits;
pub mod mail;
pub mod media;
pub mod messages;
pub mod metrics;
mod migrations;
pub mod mutual;
pub mod nicknames;
pub mod notifications;
pub mod operator;
pub mod password;
pub mod path;
pub mod presence;
pub mod previews;
pub mod privacy;
pub mod profile;
pub mod push;
pub mod request_id;
pub mod servers;
pub mod state;
pub mod storage;
pub mod themes;
pub mod token;
pub mod typing_style;
mod upstream;
pub mod webhooks;

use axum::Router;
use axum::extract::State;
use axum::http::header::STRICT_TRANSPORT_SECURITY;
use axum::http::{HeaderValue, Request};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::serve::{ListenerExt, TapIo};
use tokio::net::{TcpListener, TcpStream};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::{Level, info_span};

pub use config::Config;

/// This server's version, the workspace version in `backend/Cargo.toml`.
/// The session answer (`server_version`) and the gateway's `ok` frame
/// (`v`) name it, so each client can tell who has to update (GEL-283).
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub use gateway::{Event, EventDraft, EventKind, PresenceStatus, publish_channel, publish_server};
pub use state::{AppState, Worker, WorkerPasses, Workers};

/// Builds the HTTP router. Kept separate from `main` so integration tests
/// can drive it in-process.
pub fn app(state: AppState) -> Router {
    state.gateway.ensure_delivery(state.clone());
    attachments::cleanup::start(state.clone());
    attachments::media::start(state.clone());
    account::deletion::start(state.clone());
    account::export::start(state.clone());
    account::retention::start(state.clone());
    previews::start(state.clone());
    presence::start(state.clone());
    push::last_call::start(state.clone());
    feedback::public::start(state.clone());
    servers::audit::start(state.clone());
    servers::ban_deletion::start(state.clone());
    servers::stats::start(state.clone());
    servers::afk::start(state.clone());
    dms::calls::start(state.clone());
    servers::events::start(state.clone());
    directory::tags::start(state.clone());
    directory::requests::start(state.clone());
    operator::report_mail::start(state.clone());
    operator::measure::start(state.clone());
    messages::scheduled::start(state.clone());
    messages::polls::start(state.clone());
    messages::bookmarks::start(state.clone());
    // Everything under /api is a browser-facing JSON route and goes through
    // the CSRF check; /health, /ready and /metrics stay outside (GET only).
    let api = Router::new()
        .merge(auth::router())
        .merge(profile::router())
        .merge(presence::router())
        .merge(typing_style::router())
        .merge(display_settings::router())
        .merge(avatars::router())
        .merge(themes::router())
        .merge(servers::router())
        .merge(dms::router())
        .merge(friends::router())
        .merge(blocks::router())
        .merge(nicknames::router())
        .merge(messages::router())
        .merge(forums::router())
        .merge(media::router())
        .merge(attachments::router())
        .merge(gifs::router())
        .merge(notifications::router())
        .merge(privacy::router())
        .merge(push::router())
        .merge(previews::router())
        .merge(operator::router())
        .merge(directory::router())
        .merge(account::router())
        .merge(feedback::router())
        // CSRF runs first: a refused cross-site post must not use up the
        // visitor's address window (the outer layer runs first).
        .layer(middleware::from_fn_with_state(state.clone(), limits::gate))
        .layer(middleware::from_fn(csrf::require));

    // `/ws` is a GET upgrade, not a JSON mutation — it stays outside the
    // CSRF layer and uses the session cookie the browser already sends.
    // Both refuse a desktop app this server no longer supports, before
    // anything else looks at the request; /health, /ready and /metrics
    // answer whoever asks.
    let clients = Router::new()
        .merge(gateway::router())
        .merge(api)
        .layer(middleware::from_fn(client_version::refuse_outdated));

    Router::new()
        .merge(health::router())
        .merge(metrics::router())
        // The public feedback form is a plain HTML form, which cannot pass
        // the CSRF check; it makes its own checks (`feedback::public`).
        .merge(feedback::public::router())
        // A service posts to a webhook without cookies, so there is nothing
        // to forge; the token in the path is checked instead (`webhooks`).
        .merge(webhooks::router())
        .merge(clients)
        // Around every route, so that none is open to a bot unless
        // `bots::ROUTES` names it.
        .layer(middleware::from_fn_with_state(
            state.clone(),
            bots::authenticate,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::session::refresh_cookie,
        ))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<_>| {
                    let id = request.extensions().get::<request_id::RequestId>();
                    info_span!(
                        "http_request",
                        method = %request.method(),
                        path = %webhooks::logged_path(request.uri().path()),
                        version = ?request.version(),
                        request_id = id.map(|id| id.0.as_str()),
                    )
                })
                // One INFO access-log line per response (status + latency).
                // The default on_failure would add a second line for 5xx; a
                // 503 from `/ready` is already explained by the per-check
                // warnings, so it is disabled.
                .on_response(DefaultOnResponse::new().level(Level::INFO))
                .on_failure(()),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            metrics::track,
        ))
        .layer(middleware::from_fn_with_state(state.clone(), hsts))
        // Outermost: every answer names its request, and the span above
        // and an error's body take the id from here (GEL-216).
        .layer(middleware::from_fn(request_id::assign))
        .with_state(state)
}

/// A year, this host only: subdomains may be other people's services.
const HSTS: HeaderValue = HeaderValue::from_static("max-age=31536000");

/// Behind TLS (`API_COOKIE_SECURE`) every response tells the browser to stay
/// on HTTPS for this host, whatever proxy terminates TLS. The web client
/// asks `/api/auth/session` on every start, so the first visit sets it.
async fn hsts(
    State(state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    if state.cookie_secure {
        response
            .headers_mut()
            .entry(STRICT_TRANSPORT_SECURITY)
            .or_insert(HSTS);
    }
    response
}

/// Accepts connections that send every answer at once. By default the kernel
/// holds a small one back until the client has acknowledged the one before,
/// which takes a client that only listens 40 ms (GEL-1032).
pub fn without_delay(listener: TcpListener) -> TapIo<TcpListener, impl FnMut(&mut TcpStream)> {
    listener.tap_io(|connection| {
        if let Err(err) = connection.set_nodelay(true) {
            tracing::debug!(error = %err, "TCP_NODELAY not set");
        }
    })
}

#[cfg(test)]
mod tests {
    use axum::serve::Listener;

    use super::*;

    #[tokio::test]
    async fn accepted_connections_send_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (connection, _) = without_delay(listener).accept().await;
        assert!(connection.nodelay().unwrap());
    }
}
