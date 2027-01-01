//! "Stopped typing" waits for the message it comes with (GEL-1079): both
//! leave under one access check, in their order. A stop on its own is
//! covered by `gateway::typing_broadcasts_fast_and_clears_on_stop`.

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::{AppState, EventKind, publish_channel};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::ws::{self, Ws, before_marker, connect, subscribe, until, until_skipping};
use crate::common::{self, Client, World, create_server, world};

fn id(raw: &str) -> Uuid {
    raw.parse().unwrap()
}

/// Ada and Bob on a server, and Bob's socket in its channel. No check of its
/// own disturbs the count, and a stop waits longer than any test.
struct Chat {
    state: AppState,
    addr: std::net::SocketAddr,
    ada: Client,
    ws: Ws,
    server: Uuid,
    channel: Uuid,
}

impl Chat {
    async fn new(pool: PgPool) -> (Self, Client) {
        let quiet = [
            ("API_WS_HEARTBEAT_MS", "40000".to_owned()),
            ("API_WS_DEAD_MS", "60000".to_owned()),
            ("API_WS_PRESENCE_TTL_MS", "90000".to_owned()),
        ];
        let mut state = common::ws_state_with(pool, &quiet);
        state.ws_stop_wait = Duration::from_secs(60);
        let addr = common::serve_ws_state(state.clone()).await;
        let World {
            ada,
            bob,
            server,
            channel,
        } = world(&state).await;
        let (server, channel) = (id(&server), id(&channel));
        let mut ws = connect(addr, &bob).await;
        subscribe(&mut ws, server, channel).await;
        // What the subscribe brings after its `ok` ends with the roster.
        until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
        let chat = Self {
            state,
            addr,
            ada,
            ws,
            server,
            channel,
        };
        (chat, bob)
    }

    /// Ada stops typing; nothing follows yet, so Bob hears nothing.
    async fn ada_stops(&mut self) {
        let ada = id(self.ada.user_id());
        self.state
            .gateway
            .stop_typing(self.server, self.channel, ada)
            .await
            .unwrap();
        let early = ws::within(&mut self.ws, Duration::from_millis(120), typing).await;
        assert_eq!(early, None, "the stop went out alone");
    }

    async fn ada_writes(&self) {
        let message = Some(Uuid::new_v4());
        let body = Some(json!({ "b": "Hallo" }));
        publish_channel(
            &self.state,
            self.server,
            self.channel,
            EventKind::C,
            message,
            body,
        )
        .await
        .unwrap();
    }
}

fn typing(frame: &Value) -> bool {
    frame["op"] == "y"
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_stop_and_its_message_share_a_check(pool: PgPool) {
    let (mut chat, _bob) = Chat::new(pool).await;
    let log = crate::http::LogBuffer::default();
    let logging = log.capture_level("sqlx::query=debug");
    chat.ada_stops().await;
    chat.ada_writes().await;
    let (_, before) = until_skipping(&mut chat.ws, |f| f["op"] == "e").await;
    drop(logging);

    assert_eq!(before.len(), 1, "{before:?}");
    assert!(typing(&before[0]) && before[0]["on"] == false, "{before:?}");
    let checks = log
        .lines_with("sqlx::query")
        .iter()
        .filter(|line| {
            let sql = line["summary"].as_str().unwrap_or_default();
            sql.starts_with("SELECT id FROM servers")
        })
        .count();
    assert_eq!(checks, 1, "checks for the stop and the message");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_stop_stays_ahead_of_typing_again(pool: PgPool) {
    let (mut chat, _bob) = Chat::new(pool).await;
    chat.ada_stops().await;
    let mut ada = connect(chat.addr, &chat.ada).await;
    let on = json!({ "op": "y", "s": chat.server, "c": chat.channel, "on": true });
    ws::send(&mut ada, on).await;
    let on = |f: &Value| typing(f) && f["on"] == true;
    let (_, before) = until_skipping(&mut chat.ws, on).await;
    let stops = before.iter().filter(|f| typing(f)).count();
    assert_eq!(stops, 1, "{before:?}");
}

/// Someone removed while a stop waits gets neither it nor the message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kick_takes_the_waiting_stop(pool: PgPool) {
    let (mut chat, mut bob) = Chat::new(pool).await;
    let own = create_server(&mut bob, "Eigener").await;
    let (own, own_channel) = (
        id(own["id"].as_str().unwrap()),
        id(&common::text_channel_id(&own)),
    );
    subscribe(&mut chat.ws, own, own_channel).await;
    ws::send(&mut chat.ws, json!({ "op": "s", "s": own })).await;
    until(&mut chat.ws, |f| {
        f["op"] == "ok" && f["s"] == own.to_string() && f.get("c").is_none()
    })
    .await;

    chat.ada_stops().await;
    let kick = format!("/api/servers/{}/kick", chat.server);
    let body = json!({ "user_id": bob.user_id() });
    let kicked = chat.ada.send(Method::POST, &kick, Some(body)).await;
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);
    chat.ada_writes().await;
    let frames = before_marker(&chat.state, &mut chat.ws, own).await;
    let server = chat.server.to_string();
    assert!(
        !frames
            .iter()
            .any(|f| typing(f) || (f["op"] == "e" && f["s"] == server)),
        "{frames:?}"
    );
}
