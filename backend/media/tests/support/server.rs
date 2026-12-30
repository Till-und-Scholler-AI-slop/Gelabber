//! Media on a free port with settings of the test's own.
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::StreamExt;
use gelabber_media::{Config, app};
use tokio_tungstenite::tungstenite::Message;

use super::authority;
use super::control::Socket;

fn redis_url() -> String {
    std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

/// Serves media with `overrides` in place of the test settings, and with the
/// peer address as the production binary does.
pub async fn serve_with(
    overrides: &'static [(&'static str, &'static str)],
) -> (SocketAddr, redis::Client) {
    let redis_url = redis_url();
    let redis = redis::Client::open(redis_url.as_str()).unwrap_or_else(|err| {
        panic!("REDIS_URL must be a redis URL ({redis_url}): {err}");
    });
    redis
        .get_multiplexed_async_connection()
        .await
        .unwrap_or_else(|err| {
            panic!("REDIS_URL must be reachable ({redis_url}): {err}");
        });
    let config = Config::from_source(|key| match key {
        "REDIS_URL" => Some(redis_url.clone()),
        "MEDIA_ICE_BIND" => Some("127.0.0.1:0".to_owned()),
        _ => overrides
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| (*value).to_owned()),
    })
    .expect("config");
    let state = gelabber_media::AppState::from_config(&config)
        .await
        .expect("state");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind media test listener");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        axum::serve(
            listener,
            app(state).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .expect("serve");
    });
    (addr, redis)
}

/// A ticket for a room of its own, with every right.
pub async fn ticket(redis: &redis::Client) -> (String, authority::TestAuthority) {
    let code = gelabber_shared::ticket::generate();
    let lease = authority::mint(
        redis,
        &code,
        gelabber_shared::ticket::TicketClaim {
            u: uuid::Uuid::new_v4(),
            s: uuid::Uuid::new_v4(),
            c: uuid::Uuid::new_v4(),
            g: false,
            a: true,
            v: true,
            h: true,
        },
    )
    .await;
    (code, lease)
}

/// Reads until the server ends the socket: a Close frame, an error or EOF.
pub async fn closes_within(socket: &mut Socket, limit: Duration) {
    let ended = tokio::time::timeout(limit, async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "socket still open after {limit:?}");
}
