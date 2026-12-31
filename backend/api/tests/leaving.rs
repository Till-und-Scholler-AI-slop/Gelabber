//! Someone whose last socket closed goes offline for the others a moment
//! later (GEL-1080): whoever is back by then was never away, and whoever is
//! cut off goes at once. The wait is a minute here, so an "offline" that
//! arrives did not come from its end. That it does end is in `gateway` and
//! `presence_mode`, whose members leave for good.

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::ws::{self, Ws, before_marker, connect, send, subscribe, until, until_skipping};
use crate::common::{self, Client, World, world};

fn id(raw: &str) -> Uuid {
    raw.parse().unwrap()
}

fn waiting_state(pool: PgPool) -> AppState {
    let mut state = common::ws_state_with(pool, &[("API_WS_PRESENCE_TTL_MS", "60000".into())]);
    state.ws_offline_wait = Duration::from_secs(60);
    state
}

/// Ada watches a server and its channel on `state`'s process. Bob, whose
/// socket is open there too, is a member.
struct Watched {
    state: AppState,
    addr: SocketAddr,
    ada: Client,
    ada_ws: Ws,
    bob: Client,
    bob_ws: Ws,
    server: Uuid,
    channel: Uuid,
}

impl Watched {
    async fn new(pool: PgPool) -> Self {
        let state = waiting_state(pool);
        let addr = common::serve_ws_state(state.clone()).await;
        let World {
            ada,
            bob,
            server,
            channel,
        } = world(&state).await;
        let (server, channel) = (id(&server), id(&channel));
        let mut ada_ws = connect(addr, &ada).await;
        send(&mut ada_ws, json!({ "op": "s", "s": server })).await;
        until(&mut ada_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
        subscribe(&mut ada_ws, server, channel).await;
        let mut bob_ws = connect(addr, &bob).await;
        until(&mut ada_ws, shown(&bob, "o")).await;
        subscribe(&mut bob_ws, server, channel).await;
        Self {
            state,
            addr,
            ada,
            ada_ws,
            bob,
            bob_ws,
            server,
            channel,
        }
    }

    /// Bob's connection drops while he types. Ada hears at once that he
    /// stopped, which also says that the wait has begun, and nothing else.
    async fn bob_drops(&mut self) {
        let typing = json!({ "op": "y", "s": self.server, "c": self.channel, "on": true });
        send(&mut self.bob_ws, typing).await;
        until(&mut self.ada_ws, |f| f["op"] == "y" && f["on"] == true).await;
        self.bob_ws.close(None).await.ok();
        let stopped = |f: &Value| f["op"] == "y" && f["on"] == false;
        let (_, before) = until_skipping(&mut self.ada_ws, stopped).await;
        assert!(!before.iter().any(told_of(&self.bob)), "{before:?}");
    }

    async fn ada_heard(&mut self) -> Vec<Value> {
        before_marker(&self.state, &mut self.ada_ws, self.server).await
    }
}

fn told_of(who: &Client) -> impl Fn(&Value) -> bool + use<> {
    let who = who.user_id().to_owned();
    move |f| f["op"] == "p" && f["u"] == who.as_str()
}

fn shown(who: &Client, st: &'static str) -> impl Fn(&Value) -> bool + use<> {
    let told = told_of(who);
    move |f| told(f) && f["st"] == st
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_short_reconnect_tells_nobody(pool: PgPool) {
    let mut w = Watched::new(pool).await;
    w.bob_drops().await;
    let mut back = connect(w.addr, &w.bob).await;
    ws::registered(&mut back).await;
    let heard = w.ada_heard().await;
    assert!(!heard.iter().any(told_of(&w.bob)), "{heard:?}");
    // The socket he lost has no say any more.
    send(&mut back, json!({ "op": "p", "st": "i" })).await;
    until(&mut w.ada_ws, shown(&w.bob, "i")).await;
    // Another drop waits anew.
    drop(back);
    let mut back = connect(w.addr, &w.bob).await;
    ws::registered(&mut back).await;
    let heard = w.ada_heard().await;
    assert!(!heard.iter().any(shown(&w.bob, "x")), "{heard:?}");
}

/// Two API processes: the wait of the one Bob lost ends while he is back on
/// the other, and takes only the lost socket.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn back_on_another_process_stays_online(pool: PgPool) {
    let there = waiting_state(pool.clone());
    let there_addr = common::serve_ws_state(there.clone()).await;
    let mut w = Watched::new(pool).await;
    w.bob_drops().await;
    let mut back = connect(there_addr, &w.bob).await;
    ws::registered(&mut back).await;
    // Ends every wait of this process, and Ada's socket.
    w.state.gateway.drain(ws::WAIT).await;
    let mut late = connect(there_addr, &w.ada).await;
    send(&mut late, json!({ "op": "s", "s": w.server })).await;
    let snap = until(&mut late, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    let bob = json!({ "u": w.bob.user_id(), "st": "o" });
    assert!(snap["snap"].as_array().unwrap().contains(&bob), "{snap}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_goes_offline_at_once(pool: PgPool) {
    let mut w = Watched::new(pool).await;
    let out = w.bob.send(Method::POST, "/api/auth/logout", None).await;
    assert_eq!(out.status, StatusCode::OK, "{}", out.body);
    until(&mut w.ada_ws, shown(&w.bob, "x")).await;
}

/// The client may close its socket before it signs out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_ends_the_wait(pool: PgPool) {
    let mut w = Watched::new(pool).await;
    w.bob_drops().await;
    let out = w.bob.send(Method::POST, "/api/auth/logout", None).await;
    assert_eq!(out.status, StatusCode::OK, "{}", out.body);
    until(&mut w.ada_ws, shown(&w.bob, "x")).await;
}

async fn removed_while_away(pool: PgPool, how: &str) {
    let mut w = Watched::new(pool).await;
    w.bob_drops().await;
    let path = format!("/api/servers/{}/{how}", w.server);
    let body = json!({ "user_id": w.bob.user_id() });
    let res = w.ada.send(Method::POST, &path, Some(body)).await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    until(&mut w.ada_ws, shown(&w.bob, "x")).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kick_ends_the_wait(pool: PgPool) {
    removed_while_away(pool, "kick").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_ends_the_wait(pool: PgPool) {
    removed_while_away(pool, "ban").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_shutdown_ends_the_wait(pool: PgPool) {
    let there = waiting_state(pool.clone());
    let there_addr = common::serve_ws_state(there).await;
    let mut w = Watched::new(pool).await;
    let mut watcher = connect(there_addr, &w.ada).await;
    send(&mut watcher, json!({ "op": "s", "s": w.server })).await;
    until(&mut watcher, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    w.bob_drops().await;
    w.state.gateway.drain(ws::WAIT).await;
    until(&mut watcher, shown(&w.bob, "x")).await;
}

/// Turning invisible while away hides him now, and coming back shows nobody
/// anything.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn back_invisible_shows_offline(pool: PgPool) {
    let mut w = Watched::new(pool).await;
    w.bob_drops().await;
    let mode = Some(json!({ "mode": "invisible" }));
    let set = w.bob.send(Method::PUT, "/api/me/presence", mode).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    until(&mut w.ada_ws, shown(&w.bob, "x")).await;
    let mut back = connect(w.addr, &w.bob).await;
    ws::registered(&mut back).await;
    let heard = w.ada_heard().await;
    assert!(!heard.iter().any(told_of(&w.bob)), "{heard:?}");
}
