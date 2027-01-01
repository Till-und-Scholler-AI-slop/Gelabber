//! Gelabber's own ticket/signaling/authority gateway with the pinned official
//! Rust mediasoup engine. Room = voice channel; UDP stays outside Caddy.

pub mod config;
pub mod error;
pub mod health;
pub mod limits;
pub mod metrics;
mod native_command;
mod native_resource;
pub mod protocol;
pub mod redis_connection;
pub mod sfu;
pub mod state;
pub mod ticket;
pub mod ws;

use axum::Router;
use axum::http::Request;
use axum::serve::{ListenerExt, TapIo};
use tokio::net::{TcpListener, TcpStream};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::{Level, info_span};

pub use config::Config;
pub use state::AppState;

pub fn app(state: AppState) -> Router {
    Router::new()
        .merge(health::router())
        .merge(metrics::router())
        .merge(ws::router())
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|request: &Request<_>| {
                    info_span!(
                        "http_request",
                        method = %request.method(),
                        path = %request.uri().path(),
                    )
                })
                .on_response(DefaultOnResponse::new().level(Level::INFO))
                .on_failure(()),
        )
        .with_state(state)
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
