use crate::support::control;
use crate::support::server::{closes_within, serve_with, ticket};
// `/media/ws` closes sockets that hold no joined room past MEDIA_JOIN_DEADLINE_MS.

use std::time::Duration;

use control::{Peer, Socket};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio_tungstenite::tungstenite::Message;

async fn connect(addr: std::net::SocketAddr) -> Socket {
    let (socket, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/media/ws"))
        .await
        .expect("ws");
    socket
}

#[tokio::test]
async fn pings_do_not_extend_the_deadline() {
    let (addr, _) = serve_with(&[("MEDIA_JOIN_DEADLINE_MS", "200")]).await;
    let mut socket = connect(addr).await;
    let mut ping = tokio::time::interval(Duration::from_millis(50));
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    if socket.send(Message::Ping(Default::default())).await.is_err() { break; }
                }
                message = socket.next() => match message {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {}
                },
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "pinging socket still open after 2s");
}

#[tokio::test]
async fn joined_socket_outlives_the_deadline() {
    let (addr, redis) = serve_with(&[("MEDIA_JOIN_DEADLINE_MS", "200")]).await;
    let (code, _lease) = ticket(&redis).await;
    let mut peer = Peer::join(addr, &code).await;
    // Four deadlines pass; whatever the room sends meanwhile is no Close.
    let ended = tokio::time::timeout(Duration::from_millis(800), async {
        loop {
            match peer.socket.next().await {
                Some(Ok(Message::Text(raw))) => {
                    peer.events.push_back(serde_json::from_str(&raw).unwrap());
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(ended.is_err(), "joined socket was closed within 800ms");
    let capabilities = peer.capabilities.clone();
    peer.ok(json!({"op":"capabilities","rtp":capabilities}))
        .await;
    peer.close().await;
}

#[tokio::test]
async fn left_socket_is_closed_at_the_deadline() {
    let (addr, redis) = serve_with(&[("MEDIA_JOIN_DEADLINE_MS", "200")]).await;
    let (code, _lease) = ticket(&redis).await;
    let mut peer = Peer::join(addr, &code).await;
    peer.ok(json!({"op":"l"})).await;
    closes_within(&mut peer.socket, Duration::from_secs(2)).await;
}

#[tokio::test]
async fn leave_starts_a_fresh_deadline_for_a_rejoin() {
    let (addr, redis) = serve_with(&[("MEDIA_JOIN_DEADLINE_MS", "1000")]).await;
    let (first, _first) = ticket(&redis).await;
    let (second, _second) = ticket(&redis).await;
    let mut peer = Peer::join(addr, &first).await;
    // The deadline from the upgrade passes while the socket is joined.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    peer.ok(json!({"op":"l"})).await;
    let rejoined = peer.rpc(json!({"op":"j","v":4,"tk":second})).await;
    assert_eq!(rejoined["op"], "result", "rejoin: {rejoined}");
    peer.close().await;
}
