//! Native WS gateway (issue #6): session auth, subscribe, compact events,
//! heartbeat, Redis Pub/Sub fan-out, reconnect catch-up.

use crate::common::{
    self, create_server, join as join_member, registered, text_channel_id, two_users,
};

use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::{SinkExt, StreamExt};
use gelabber_api::limits::FrameRate;
use gelabber_api::{AppState, EventKind, publish_channel, publish_server};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, HOST, ORIGIN};
use uuid::Uuid;

use common::ws::{self, Ws, before_marker, recv, send, subscribe, until};
use common::{Client, SESSION};

fn session_cookie(client: &Client) -> String {
    client
        .jar
        .get(SESSION)
        .cloned()
        .expect("session cookie after login")
}

async fn connect(addr: std::net::SocketAddr, cookie: &str, origin: Option<&str>) -> Ws {
    ws::connect_to(addr, "/ws", Some(cookie), origin).await
}

/// [`connect`] with a small receive buffer, so the server's writes block
/// once a few MB are unread.
async fn connect_reading_slowly(addr: std::net::SocketAddr, cookie: &str) -> Ws {
    let socket = tokio::net::TcpSocket::new_v4().expect("socket");
    socket.set_recv_buffer_size(4096).expect("receive buffer");
    let stream = socket.connect(addr).await.expect("tcp connect");
    let mut request = format!("ws://{addr}/ws")
        .into_client_request()
        .expect("ws request");
    request.headers_mut().insert(
        COOKIE,
        format!("{SESSION}={cookie}")
            .parse()
            .expect("cookie header"),
    );
    let (ws, response) =
        tokio_tungstenite::client_async(request, tokio_tungstenite::MaybeTlsStream::Plain(stream))
            .await
            .unwrap_or_else(|err| panic!("ws connect failed: {err}"));
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    ws
}

fn ids(server: &Value) -> (Uuid, Uuid) {
    let server_id = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = server["channels"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    (server_id, channel_id)
}

async fn publish(
    state: &AppState,
    server_id: Uuid,
    channel_id: Uuid,
    kind: EventKind,
    body: &str,
) -> u64 {
    let event = publish_channel(
        state,
        server_id,
        channel_id,
        kind,
        // A message of its own: an edit or delete rewrites its message's
        // earlier entries in the replay log.
        Some(Uuid::new_v4()),
        Some(json!({ "b": body })),
    )
    .await
    .expect("publish");
    event.n
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn upgrade_requires_a_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = client.send(Method::GET, "/ws", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.body["error"], "unauthenticated");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn foreign_origin_is_rejected(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;

    let mut request = format!("ws://{addr}/ws").into_client_request().unwrap();
    request
        .headers_mut()
        .insert(COOKIE, format!("{SESSION}={cookie}").parse().unwrap());
    request
        .headers_mut()
        .insert(ORIGIN, "https://evil.example".parse().unwrap());
    let err = tokio_tungstenite::connect_async(request)
        .await
        .expect_err("cross-origin upgrade");
    let text = err.to_string();
    assert!(
        text.contains("403") || text.contains("Forbidden"),
        "expected 403, got {text}"
    );

    // Same-origin Origin (Vite/Caddy keep Host as the page host) is fine.
    let _ws = connect(addr, &cookie, Some(&format!("http://{addr}"))).await;
}

/// A proxy in front may write the scheme's default port into `Host`, and
/// Caddy forwards it. The browser's `Origin` never carries that port.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn default_port_in_host_is_the_same_origin(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;
    let upgrade = |host: &str| {
        let mut request = format!("ws://{addr}/ws").into_client_request().unwrap();
        let headers = request.headers_mut();
        headers.insert(COOKIE, format!("{SESSION}={cookie}").parse().unwrap());
        headers.insert(ORIGIN, "https://gelabber.example".parse().unwrap());
        headers.insert(HOST, host.parse().unwrap());
        tokio_tungstenite::connect_async(request)
    };

    let (_ws, response) = upgrade("gelabber.example:443")
        .await
        .expect("default port in Host");
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);

    for host in ["gelabber.example:8443", "gelabber.example:80"] {
        let text = upgrade(host)
            .await
            .expect_err("another port is another origin")
            .to_string();
        assert!(
            text.contains("403") || text.contains("Forbidden"),
            "{host}: expected 403, got {text}"
        );
    }
}

/// Removes all that Redis keeps of the channel's events.
async fn delete_topic(state: &AppState, channel: Uuid) {
    let topic = gelabber_api::gateway::Topic::Channel(channel);
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    redis::cmd("DEL")
        .arg(topic.seq_key())
        .arg(topic.log_key())
        .arg(topic.epoch_key())
        .arg(topic.delivery_key())
        .query_async::<i32>(&mut redis)
        .await
        .unwrap();
}

/// A gateway of a deployment behind TLS: `API_COOKIE_SECURE=true`.
async fn serve_behind_tls(pool: PgPool) -> std::net::SocketAddr {
    let mut state = common::ws_state(pool);
    state.cookie_secure = true;
    common::serve_ws_state(state).await
}

/// Behind TLS the app has no `http://` pages. One under the same host name
/// was served by someone else and gets no socket, even with a valid session
/// cookie: Firefox sends that cookie along with such a page's handshake.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn http_page_of_the_same_host_is_rejected_behind_tls(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let cookie = session_cookie(&owner);
    let addr = serve_behind_tls(pool).await;
    let upgrade = |origin: &str, host: &str| {
        let mut request = format!("ws://{addr}/ws").into_client_request().unwrap();
        let headers = request.headers_mut();
        headers.insert(COOKIE, format!("{SESSION}={cookie}").parse().unwrap());
        headers.insert(ORIGIN, origin.parse().unwrap());
        headers.insert(HOST, host.parse().unwrap());
        tokio_tungstenite::connect_async(request)
    };

    for (origin, host) in [
        ("http://gelabber.example", "gelabber.example"),
        ("http://gelabber.example:8443", "gelabber.example:8443"),
    ] {
        let text = upgrade(origin, host)
            .await
            .expect_err("an http page of an HTTPS deployment")
            .to_string();
        assert!(
            text.contains("403") || text.contains("Forbidden"),
            "{origin}: expected 403, got {text}"
        );
    }

    for (origin, host) in [
        ("https://gelabber.example", "gelabber.example"),
        ("https://gelabber.example:8443", "gelabber.example:8443"),
        // Browsers keep `Secure` cookies for loopback pages over HTTP.
        ("http://localhost:8080", "localhost:8080"),
    ] {
        let (_ws, response) = upgrade(origin, host)
            .await
            .unwrap_or_else(|err| panic!("{origin}: {err}"));
        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    }
}

/// The status line a handshake written out by hand gets. tungstenite will not
/// send a header value that is not UTF-8.
async fn raw_handshake(addr: std::net::SocketAddr, cookie: &str, origin: Option<&[u8]>) -> String {
    let mut request = format!(
        "GET /ws HTTP/1.1\r\nHost: {addr}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
         Cookie: {SESSION}={cookie}\r\n"
    )
    .into_bytes();
    if let Some(origin) = origin {
        request.extend_from_slice(b"Origin: ");
        request.extend_from_slice(origin);
        request.extend_from_slice(b"\r\n");
    }
    request.extend_from_slice(b"\r\n");
    tokio::task::spawn_blocking(move || {
        use std::io::{Read, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("read timeout");
        stream.write_all(&request).expect("send handshake");
        let mut head = [0u8; 12];
        stream.read_exact(&mut head).expect("status line");
        String::from_utf8_lossy(&head).into_owned()
    })
    .await
    .expect("handshake task")
}

/// An `Origin` that is not plain ASCII is present, not missing: it must not
/// pass as the request of a client that sends none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn origin_that_is_not_ascii_is_rejected(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;

    assert_eq!(raw_handshake(addr, &cookie, None).await, "HTTP/1.1 101");
    for origin in [&b"https://evil.example\xff"[..], &b"\xff"[..]] {
        assert_eq!(
            raw_handshake(addr, &cookie, Some(origin)).await,
            "HTTP/1.1 403",
            "{origin:?}"
        );
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn events_only_reach_matching_subscribers(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Chat").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let other = create_server(&mut owner, "Other").await;
    let (other_server, other_channel) = ids(&other);

    let (addr, state) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;

    send(
        &mut owner_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    send(
        &mut member_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;

    let owner_ok = until(&mut owner_ws, |f| f["op"] == "ok").await;
    let member_ok = until(&mut member_ws, |f| f["op"] == "ok").await;
    assert_eq!(owner_ok["n"], 0);
    assert_eq!(member_ok["c"], channel_id.to_string());
    // Each ack names the server's version, so a socket that comes back after
    // an upgrade learns of it (GEL-283).
    assert_eq!(owner_ok["v"], gelabber_api::SERVER_VERSION);

    let n = publish(&state, server_id, channel_id, EventKind::C, "hello").await;
    let owner_event = until(&mut owner_ws, |f| f["op"] == "e").await;
    let member_event = until(&mut member_ws, |f| f["op"] == "e").await;
    assert_eq!(owner_event["t"], "c");
    assert_eq!(owner_event["n"], n);
    assert_eq!(owner_event["d"]["b"], "hello");
    assert_eq!(member_event["n"], n);
    assert!(
        owner_event.to_string().len() < 220,
        "payload should stay compact: {}",
        owner_event
    );

    // Event on another channel must not arrive.
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;
    publish(&state, other_server, other_channel, EventKind::C, "nope").await;
    let before = before_marker(&state, &mut owner_ws, server_id).await;
    assert!(
        before.iter().all(|f| f["c"] != other_channel.to_string()),
        "{before:?}"
    );

    // Unsubscribe: further events on this channel stop. Frames are handled
    // in order, so the answer to the next one says the unsubscribe is done.
    send(
        &mut member_ws,
        json!({ "op": "u", "s": server_id, "c": channel_id }),
    )
    .await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| f["op"] == "ok").await;
    publish(&state, server_id, channel_id, EventKind::E, "edit").await;
    let owner_edit = until(&mut owner_ws, |f| f["op"] == "e" && f["t"] == "e").await;
    assert_eq!(owner_edit["d"]["b"], "edit");
    let before = before_marker(&state, &mut member_ws, server_id).await;
    assert!(
        before.iter().all(|f| f["c"] != channel_id.to_string()),
        "{before:?}"
    );
}

/// A subscribe that fails names its scope, and a presence or voice snapshot
/// that fails after `ok` leaves the chat subscription standing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn subscribe_failures_name_the_scope_and_spare_a_live_subscription(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Fail").await;
    let (server_id, channel_id) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let mut ws = connect(addr, &session_cookie(&owner), None).await;

    // The replay log cannot be read: nothing was subscribed, and the error
    // says which subscribe failed.
    let log = gelabber_api::gateway::Topic::Channel(channel_id).log_key();
    redis::cmd("SET")
        .arg(&log)
        .arg("not a list")
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    send(
        &mut ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    let err = until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "internal", "{err}");
    assert_eq!(err["s"], server_id.to_string(), "{err}");
    assert_eq!(err["c"], channel_id.to_string(), "{err}");
    redis::cmd("DEL")
        .arg(&log)
        .query_async::<()>(&mut redis)
        .await
        .unwrap();

    // The server's presence set cannot be written: the subscription stays.
    redis::cmd("SET")
        .arg(format!("gb:p:s:{server_id}"))
        .arg("not a set")
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    subscribe(&mut ws, server_id, channel_id).await;
    let n = publish(&state, server_id, channel_id, EventKind::C, "still here").await;
    let event = until(&mut ws, |f| f["op"] == "e" || f["op"] == "err").await;
    assert_eq!(event["op"], "e", "{event}");
    assert_eq!(event["n"], n);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn subscribe_is_membership_scoped(pool: PgPool) {
    let (mut owner, member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Private").await;
    let (server_id, channel_id) = ids(&server);
    let (addr, _) = common::serve_ws(pool).await;

    let mut stranger = connect(addr, &session_cookie(&member), None).await;
    send(
        &mut stranger,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    let err = until(&mut stranger, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "not_found");

    // Channel that does not belong to the server: also not_found.
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(
        &mut owner_ws,
        json!({ "op": "s", "s": server_id, "c": Uuid::from_u128(99) }),
    )
    .await;
    let err = until(&mut owner_ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "not_found");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reconnect_replays_the_gap_without_duplicates(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Catchup").await;
    let (server_id, channel_id) = ids(&server);
    let cookie = session_cookie(&owner);
    let (addr, state) = common::serve_ws(pool).await;

    let mut ws = connect(addr, &cookie, None).await;
    subscribe(&mut ws, server_id, channel_id).await;

    let first = publish(&state, server_id, channel_id, EventKind::C, "one").await;
    let second = publish(&state, server_id, channel_id, EventKind::C, "two").await;
    until(&mut ws, |f| f["n"] == first).await;
    until(&mut ws, |f| f["n"] == second).await;
    ws.close(None).await.ok();

    let third = publish(&state, server_id, channel_id, EventKind::C, "three").await;
    let fourth = publish(&state, server_id, channel_id, EventKind::D, "gone").await;

    let mut ws = connect(addr, &cookie, None).await;
    send(
        &mut ws,
        json!({ "op": "s", "s": server_id, "c": channel_id, "n": second }),
    )
    .await;

    let replayed: Vec<Value> = {
        let mut out = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            let frame = recv(&mut ws).await;
            let op = frame["op"].as_str().unwrap_or_default().to_owned();
            if op == "e" {
                out.push(frame);
            }
            if op == "ok" {
                break;
            }
        }
        out
    };
    let seqs: Vec<u64> = replayed.iter().map(|f| f["n"].as_u64().unwrap()).collect();
    assert_eq!(seqs, vec![third, fourth], "{replayed:?}");
    assert_eq!(replayed[0]["t"], "c");
    assert_eq!(replayed[1]["t"], "d");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reconnect_signals_gap_when_the_buffer_cannot_fill_it(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Gap").await;
    let (server_id, channel_id) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;

    for i in 0..10 {
        publish(
            &state,
            server_id,
            channel_id,
            EventKind::C,
            &format!("m{i}"),
        )
        .await;
    }

    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    send(
        &mut ws,
        json!({ "op": "s", "s": server_id, "c": channel_id, "n": 1 }),
    )
    .await;
    let gap = until(&mut ws, |f| f["op"] == "gap" || f["op"] == "ok").await;
    assert_eq!(gap["op"], "gap", "{gap}");
    let ok = until(&mut ws, |f| f["op"] == "ok").await;
    assert_eq!(ok["n"], 10);
}

/// On shutdown every socket closes with 1012 (service restart) and runs its
/// normal cleanup, so its presence goes with it instead of timing out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn shutdown_closes_sockets_with_service_restart_and_cleans_up(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Restart").await;
    let (server_id, _) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let status = format!("gb:p:u:{}", owner.user_id());
    let online: bool = redis::cmd("EXISTS")
        .arg(&status)
        .query_async(&mut redis)
        .await
        .unwrap();
    assert!(online);

    tokio::time::timeout(
        Duration::from_secs(5),
        state.gateway.drain(Duration::from_secs(3)),
    )
    .await
    .expect("drain returns");
    let close = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(frame))) => return frame,
                Some(Ok(_)) => {}
                other => panic!("expected a close frame, got {other:?}"),
            }
        }
    })
    .await
    .expect("close frame");
    assert_eq!(u16::from(close.expect("close code").code), 1012);
    let online: bool = redis::cmd("EXISTS")
        .arg(&status)
        .query_async(&mut redis)
        .await
        .unwrap();
    assert!(!online, "presence cleared on the way out");

    // A client reconnecting at once lands elsewhere, not on this process.
    let mut request = format!("ws://{addr}/ws").into_client_request().unwrap();
    request.headers_mut().insert(
        COOKIE,
        format!("{SESSION}={}", session_cookie(&owner))
            .parse()
            .unwrap(),
    );
    let err = tokio_tungstenite::connect_async(request)
        .await
        .expect_err("upgrade during shutdown");
    assert!(err.to_string().contains("503"), "{err}");
}

/// One account holds a bounded number of sockets on a process. The socket
/// beyond it is closed at once with 4429 `too_many_connections` before any
/// frame (GEL-541), whether or not the client announces `limit`. It holds no
/// place, and a closed socket frees its place.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn sockets_per_account_are_capped(pool: PgPool) {
    let (owner, member) = two_users(pool.clone()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let cookie = session_cookie(&owner);
    let mut open = Vec::new();
    for _ in 0..gelabber_api::gateway::MAX_SOCKETS_PER_ACCOUNT {
        open.push(connect(addr, &cookie, None).await);
    }
    for path in ["/ws?caps=limit", "/ws"] {
        let mut over = ws::connect_to(addr, path, Some(&cookie), None).await;
        let first = tokio::time::timeout(ws::WAIT, over.next())
            .await
            .expect("a message within the wait");
        let Some(Ok(Message::Close(Some(close)))) = first else {
            panic!("{path}: expected a close frame first, got {first:?}");
        };
        assert_eq!(u16::from(close.code), 4429, "{path}");
        assert_eq!(close.reason.as_str(), "too_many_connections", "{path}");
        tokio::time::timeout(ws::WAIT, async { while over.next().await.is_some() {} })
            .await
            .expect("the refused socket ends");
    }
    // Another account is not affected.
    let _other = connect(addr, &session_cookie(&member), None).await;

    let mut first = open.remove(0);
    first.close(None).await.ok();
    tokio::time::timeout(ws::WAIT, async { while first.next().await.is_some() {} })
        .await
        .expect("the closed socket ends");
    // The freed place takes a socket that stays: a server frame comes
    // instead of the close.
    let freed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let mut request = format!("ws://{addr}/ws?caps=limit")
                .into_client_request()
                .unwrap();
            request
                .headers_mut()
                .insert(COOKIE, format!("{SESSION}={cookie}").parse().unwrap());
            let (mut ws, _) = tokio_tungstenite::connect_async(request)
                .await
                .expect("a `limit` client is never refused with a status");
            match ws.next().await {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Some(Ok(_)) => return ws,
            }
        }
    })
    .await;
    assert!(freed.is_ok(), "a closed socket gives its place back");
}

/// A subscribe whose replay the client does not read within the deadline
/// ends the socket, so the client reconnects and resumes, instead of leaving
/// it open without the topic.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_replay_past_its_deadline_ends_the_socket(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Slow").await;
    let (s, c) = ids(&server);
    // Silence alone must not close it within the test.
    let mut state = common::ws_state_with_dead(pool, 60_000);
    state.ws_replay_deadline = Duration::from_millis(300);
    let addr = common::serve_ws_state(state.clone()).await;
    // More than the loopback socket buffers hold with the client's receive
    // buffer kept small: the replay write blocks.
    let big = "x".repeat(1024 * 1024);
    for _ in 0..6 {
        publish(&state, s, c, EventKind::C, &big).await;
    }
    let mut ws = connect_reading_slowly(addr, &session_cookie(&owner)).await;
    send(&mut ws, json!({ "op": "s", "s": s, "c": c, "n": 0 })).await;
    // Read nothing until the server has given up on the socket. A fixed sleep
    // raced the subscribe's own checks, which run before the replay write
    // starts and take longer under load. The socket attaches after the
    // handshake, so wait for it to appear before waiting for it to go.
    let connections = &state.gateway.connections;
    let gave_up = tokio::time::timeout(Duration::from_secs(15), async {
        while connections.socket_count().await == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        while connections.socket_count().await > 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;

    let mut subscribed = false;
    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(Message::Text(text))) => {
                    let frame: Value = serde_json::from_str(text.as_str()).unwrap();
                    match frame["op"].as_str() {
                        Some("ok") => subscribed = true,
                        Some("h") => {
                            let _ = ws
                                .send(Message::Text(json!({"op":"h"}).to_string().into()))
                                .await;
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
            }
        }
    })
    .await;

    delete_topic(&state, c).await;
    assert!(
        gave_up.is_ok(),
        "the server kept a socket that stopped reading during its replay"
    );
    assert!(!subscribed, "the replay was not supposed to finish");
    assert!(
        ended.is_ok(),
        "the socket stayed open after a failed replay"
    );
}

/// A member whose socket stops reading during a subscribe's replay holds no
/// lock on the server row (GEL-42): kick waits at most 5 s for it and would
/// answer 429 while the replay is still being written.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_stalled_subscribe_does_not_hold_off_a_kick(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Stalled").await;
    let (s, c) = ids(&server);
    join_member(&mut owner, &mut member, &s.to_string()).await;
    let mut state = common::ws_state_with_dead(pool, 60_000);
    // A write that held the lock would hold it for a minute, and the kick
    // would wait as long for it.
    state.ws_replay_deadline = Duration::from_secs(60);
    state.server_lock_wait = Duration::from_secs(60);
    let addr = common::serve_ws_state(state.clone()).await;
    owner.app = gelabber_api::app(state.clone());
    let big = "x".repeat(1024 * 1024);
    for _ in 0..6 {
        publish(&state, s, c, EventKind::C, &big).await;
    }
    let mut ws = connect_reading_slowly(addr, &session_cookie(&member)).await;
    send(&mut ws, json!({ "op": "s", "s": s, "c": c, "n": 0 })).await;
    // The first event of the replay arrives: the subscribe is past its
    // checks and writing, and the next megabytes no longer fit.
    let first = tokio::time::timeout(ws::WAIT, ws.next())
        .await
        .expect("the replay starts")
        .expect("ws open")
        .expect("ws frame");
    assert!(
        first
            .to_text()
            .is_ok_and(|text| text.starts_with(r#"{"op":"e""#)),
        "{:.80}",
        first.to_text().unwrap_or_default()
    );

    let kicked = tokio::time::timeout(
        ws::WAIT,
        owner.send(
            Method::POST,
            &format!("/api/servers/{s}/kick"),
            Some(json!({ "user_id": member.user_id() })),
        ),
    )
    .await
    .expect("the kick does not wait for the stalled socket's write");

    delete_topic(&state, c).await;
    // The subscribe's checks hold the lock briefly; its write must not.
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);
    drop(ws);
}

/// A client frame over 16 KiB is refused by the WebSocket layer before it is
/// buffered, and the socket closes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_oversized_client_frame_closes_the_socket(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    let big = json!({ "op": "p", "x": "a".repeat(20 * 1024) }).to_string();
    ws.send(Message::Text(big.into())).await.expect("ws send");
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(Message::Text(text))) => {
                    assert!(!text.contains("bad_request"), "socket stayed open: {text}");
                }
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "socket stayed open");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn heartbeat_keeps_the_socket_and_silence_closes_it(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    // A heartbeat every second, and a socket silent for 1.5 s is dead.
    let state = common::ws_state_with(
        pool,
        &[
            ("API_WS_HEARTBEAT_MS", "1000".into()),
            ("API_WS_DEAD_MS", "1500".into()),
        ],
    );
    let addr = common::serve_ws_state(state).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;

    // `until` answers the heartbeat, as a client does.
    let beat = until(&mut ws, |f| f["op"] == "h").await;
    assert_eq!(beat, json!({ "op": "h" }));

    // Inbound `h` is liveness only — must not echo, or the browser client
    // (which replies to every server `h`) would ping-pong. The server's
    // next heartbeat is a second away.
    let echoed = ws::within(&mut ws, Duration::from_millis(500), |_| true).await;
    assert_eq!(echoed, None, "server must not reply to a client heartbeat");

    // Still alive after another server-initiated heartbeat cycle.
    until(&mut ws, |f| f["op"] == "h").await;

    // Stop talking: the server closes the silent socket.
    let closed = tokio::time::timeout(ws::WAIT, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(_))) | None => return,
                Some(Ok(_)) => continue,
                Some(Err(_)) => return,
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "silent socket should be closed");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_topic_is_separate_from_channel_events(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Srv").await;
    let (server_id, channel_id) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;

    send(&mut ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    publish_server(
        &state,
        server_id,
        EventKind::C,
        Some(channel_id),
        Some(json!({ "name": "voice" })),
    )
    .await
    .unwrap();
    let event = until(&mut ws, |f| f["op"] == "e").await;
    assert_eq!(event["s"], server_id.to_string());
    assert!(event.get("c").is_none(), "{event}");

    publish(&state, server_id, channel_id, EventKind::C, "chat").await;
    let before = before_marker(&state, &mut ws, server_id).await;
    assert!(
        before.iter().all(|f| f["c"] != channel_id.to_string()),
        "{before:?}"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn live_events_during_catch_up_are_queued(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Queue").await;
    let (server_id, channel_id) = ids(&server);
    let state = common::ws_state(pool);
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .expect("redis pub/sub");

    let topic = gelabber_api::gateway::Topic::Channel(channel_id);
    // Absorb the first Redis PUBLISH on a live socket so a late fan-out
    // cannot land in the catch-up queue (CI flake: queued_len 2 vs 1).
    let (drain_tx, mut drain_rx) = tokio::sync::mpsc::channel(128);
    let drain = state.gateway.attach(Uuid::from_u128(2), drain_tx).await;
    state.gateway.begin_catch_up(drain, topic).await;
    state.gateway.finish_catch_up(drain, topic, 0).await;

    let first = publish(&state, server_id, channel_id, EventKind::C, "old").await;
    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let frame = drain_rx.recv().await.expect("drain closed");
            let json = serde_json::to_value(&frame).expect("drain json");
            if json["op"] == "e" && json["n"] == first {
                break;
            }
        }
    })
    .await
    .expect("first PUBLISH must reach Redis subscribers before catch-up");
    state.gateway.detach(drain).await;

    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let conn = state.gateway.attach(Uuid::from_u128(1), tx).await;
    state.gateway.begin_catch_up(conn, topic).await;

    let live = publish(&state, server_id, channel_id, EventKind::C, "live").await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    while tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if state.gateway.queued_len(conn, topic).await == 1 {
            break;
        }
    }
    assert_eq!(
        state.gateway.queued_len(conn, topic).await,
        1,
        "live Pub/Sub frame must be queued, not dropped"
    );

    state.gateway.finish_catch_up(conn, topic, first).await;
    let frame = tokio::time::timeout(Duration::from_secs(1), rx.recv())
        .await
        .expect("flush timeout")
        .expect("channel closed");
    let json = serde_json::to_value(&frame).expect("frame json");
    assert_eq!(json["op"], "e");
    assert_eq!(json["n"], live);
    assert_eq!(json["d"]["b"], "live");
    assert!(rx.try_recv().is_err(), "watermark must drop seq {first}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_publish_keeps_seq_and_arrival_ordered(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Race").await;
    let (server_id, channel_id) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    subscribe(&mut ws, server_id, channel_id).await;

    let mut tasks = Vec::new();
    for i in 0..16 {
        let state = state.clone();
        tasks.push(tokio::spawn(async move {
            publish(
                &state,
                server_id,
                channel_id,
                EventKind::C,
                &format!("m{i}"),
            )
            .await
        }));
    }
    let mut assigned = Vec::new();
    for task in tasks {
        assigned.push(task.await.expect("join"));
    }
    assigned.sort();
    assert_eq!(assigned, (1..=16).collect::<Vec<_>>());

    let mut arrived = Vec::new();
    while arrived.len() < 16 {
        let frame = until(&mut ws, |f| f["op"] == "e").await;
        arrived.push(frame["n"].as_u64().unwrap());
    }
    assert_eq!(
        arrived, assigned,
        "PUBLISH order must match INCR so the client never skips a late seq"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn presence_online_idle_offline_without_bumping_chat_seq(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Pres").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let (addr, state) = common::serve_ws_idle(pool, 80).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;

    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    let owner_ok = until(&mut owner_ws, |f| f["op"] == "ok").await;
    // The member's join is the topic's one event so far (#621).
    assert_eq!(owner_ok["n"], 1);
    let snap = until(&mut owner_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    assert_eq!(snap["s"], server_id.to_string());
    assert!(snap.get("n").is_none(), "{snap}");

    // A socket is online on the account's servers from its start
    // (GEL-164), so the member connects only once the owner listens.
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| f["op"] == "ok").await;
    let member_online = until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;
    assert!(member_online.get("n").is_none(), "{member_online}");

    send(&mut member_ws, json!({ "op": "p", "st": "i" })).await;
    let idle = until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "i"
    })
    .await;
    assert_eq!(idle["s"], server_id.to_string());

    send(&mut member_ws, json!({ "op": "p" })).await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;

    // Server-side per-client idle: no activity frames, heartbeat still flows.
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "i"
    })
    .await;

    member_ws.close(None).await.ok();
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "x"
    })
    .await;

    let n = publish(&state, server_id, channel_id, EventKind::C, "chat").await;
    assert_eq!(n, 1, "presence must not increment the chat seq");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn coming_online_publishes_one_presence_frame(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Once").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let (addr, _state) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;

    // The member comes online when the socket starts (GEL-164); the two
    // subscribes after it add no frame.
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    send(
        &mut member_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    until(&mut member_ws, |f| {
        f["op"] == "p" && f.get("snap").is_some()
    })
    .await;
    until(&mut member_ws, |f| {
        f["op"] == "ok" && f["c"] == channel_id.to_string()
    })
    .await;
    send(&mut member_ws, json!({ "op": "p", "st": "i" })).await;

    let mut online = 0;
    loop {
        let frame = recv(&mut owner_ws).await;
        if frame["op"] != "p" || frame["u"] != member.user_id() {
            continue;
        }
        if frame["st"] == "i" {
            break;
        }
        assert_eq!(frame["st"], "o", "{frame}");
        online += 1;
    }
    assert_eq!(online, 1, "one frame per presence change");
}

/// The snapshot reads every member's status in one round trip (#294) and
/// lists exactly the members that have one. A member whose status is gone
/// and a member that is no user id leave the set; one whose status cannot
/// be read is left out of the snapshot.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn presence_snapshot_lists_only_members_with_a_status(pool: PgPool) {
    let (mut owner, mut bob) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Snap").await;
    let (server_id, _) = ids(&server);
    join_member(&mut owner, &mut bob, &server_id.to_string()).await;
    let mut more = Vec::new();
    for (email, name) in [("cem@example.com", "Cem"), ("dora@example.com", "Dora")] {
        let mut client = registered(&common::state(pool.clone()), email, name).await;
        join_member(&mut owner, &mut client, &server_id.to_string()).await;
        more.push(client);
    }
    let dora = more.pop().unwrap();
    let cem = more.pop().unwrap();

    let (addr, state) = common::serve_ws(pool).await;
    let mut online = Vec::new();
    for client in [&owner, &bob, &cem] {
        let mut ws = connect(addr, &session_cookie(client), None).await;
        send(&mut ws, json!({ "op": "s", "s": server_id })).await;
        until(&mut ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
        online.push(ws);
    }

    // Cem's status runs out while he stays in the set; the set also holds
    // junk and a member whose status is no status.
    let prefix = gelabber_api::gateway::protocol::REDIS_PREFIX;
    let set = format!("{prefix}p:s:{server_id}");
    let ghost = Uuid::new_v4().to_string();
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    redis::cmd("DEL")
        .arg(format!("{prefix}p:u:{}", cem.user_id()))
        .query_async::<i64>(&mut redis)
        .await
        .unwrap();
    redis::cmd("SET")
        .arg(format!("{prefix}p:u:{ghost}"))
        .arg("?")
        .arg("PX")
        .arg(10_000)
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    redis::cmd("SADD")
        .arg(&set)
        .arg("bogus")
        .arg(&ghost)
        .query_async::<i64>(&mut redis)
        .await
        .unwrap();

    let mut dora_ws = connect(addr, &session_cookie(&dora), None).await;
    send(&mut dora_ws, json!({ "op": "s", "s": server_id })).await;
    let snap = until(&mut dora_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    let entries = snap["snap"].as_array().unwrap();
    let mut listed: Vec<&str> = entries.iter().map(|e| e["u"].as_str().unwrap()).collect();
    listed.sort_unstable();
    let mut expected = vec![owner.user_id(), bob.user_id(), dora.user_id()];
    expected.sort_unstable();
    assert_eq!(listed, expected, "{snap}");
    assert!(entries.iter().all(|e| e["st"] == "o"), "{snap}");

    for (member, kept) in [
        (owner.user_id(), true),
        (cem.user_id(), false),
        ("bogus", false),
    ] {
        let is: bool = redis::cmd("SISMEMBER")
            .arg(&set)
            .arg(member)
            .query_async(&mut redis)
            .await
            .unwrap();
        assert_eq!(is, kept, "{member}");
    }

    // Nothing to read: an empty set, and one holding junk only.
    let gateway = &state.gateway;
    assert!(
        gateway
            .presence_snapshot(Uuid::new_v4())
            .await
            .unwrap()
            .is_empty()
    );
    let junk = Uuid::new_v4();
    let junk_set = format!("{prefix}p:s:{junk}");
    redis::cmd("SADD")
        .arg(&junk_set)
        .arg("bogus")
        .query_async::<i64>(&mut redis)
        .await
        .unwrap();
    assert!(gateway.presence_snapshot(junk).await.unwrap().is_empty());
    let left: i64 = redis::cmd("EXISTS")
        .arg(&junk_set)
        .query_async(&mut redis)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn two_clients_keep_user_online_until_the_last_goes_idle(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Tabs").await;
    let (server_id, _) = ids(&server);
    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;

    let mut a = connect(addr, &cookie, None).await;
    let mut b = connect(addr, &cookie, None).await;
    send(&mut a, json!({ "op": "s", "s": server_id })).await;
    send(&mut b, json!({ "op": "s", "s": server_id })).await;
    until(&mut a, |f| f["op"] == "ok").await;
    until(&mut b, |f| f["op"] == "ok").await;

    send(&mut a, json!({ "op": "p", "st": "i" })).await;
    // The other tab is still online — aggregate must stay online. No frame
    // answers the idle one without counting as activity, so a short window.
    let flipped = ws::within(&mut b, Duration::from_millis(150), |f| {
        f["op"] == "p" && f["st"] == "i"
    })
    .await;
    assert_eq!(flipped, None, "one idle client must not mark the user idle");

    send(&mut b, json!({ "op": "p", "st": "i" })).await;
    until(&mut a, |f| f["op"] == "p" && f["st"] == "i").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn typing_broadcasts_fast_and_clears_on_stop(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Type").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let (addr, state) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(
        &mut owner_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    send(
        &mut member_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;
    until(&mut member_ws, |f| f["op"] == "ok").await;

    // `ok` precedes presence and voice initialization in subscribe(). The final
    // voice snapshots mark completed subscriptions; measure typing delivery only
    // after both sockets have finished that setup, without sleeps or retries.
    for ws in [&mut owner_ws, &mut member_ws] {
        tokio::time::timeout(
            Duration::from_secs(2),
            until(ws, |f| {
                f["op"] == "sig" && f["t"] == "r" && f.get("snap").is_some()
            }),
        )
        .await
        .expect("subscription voice snapshot");
    }

    let start = std::time::Instant::now();
    send(
        &mut member_ws,
        json!({ "op": "y", "s": server_id, "c": channel_id, "on": true }),
    )
    .await;
    let seen = until(&mut owner_ws, |f| {
        f["op"] == "y" && f["on"] == true && f["u"] == member.user_id()
    })
    .await;
    // The bound is the requirement itself (typing shows within 100 ms);
    // nextest runs this test alone (backend/.config/nextest.toml).
    assert!(
        start.elapsed() < Duration::from_millis(100),
        "typing must be visible in under 100ms, took {:?}",
        start.elapsed()
    );
    assert_eq!(seen["c"], channel_id.to_string());
    assert!(seen.get("n").is_none(), "{seen}");

    send(
        &mut member_ws,
        json!({ "op": "y", "s": server_id, "c": channel_id, "on": false }),
    )
    .await;
    until(&mut owner_ws, |f| {
        f["op"] == "y" && f["on"] == false && f["u"] == member.user_id()
    })
    .await;

    let n = publish(&state, server_id, channel_id, EventKind::C, "hi").await;
    assert_eq!(n, 1, "typing must not increment the chat seq");
}

/// GEL-81: the server adds the account's own style to its typing, and leaves
/// the default out, as it leaves it out of a stop.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn typing_carries_the_style_the_account_chose(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Style").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    for ws in [&mut owner_ws, &mut member_ws] {
        subscribe(ws, server_id, channel_id).await;
    }

    let path = "/api/me/typing-style";
    let chosen = member.send(Method::GET, path, None).await;
    assert_eq!(chosen.body, json!({ "style": "dots" }));
    for (style, st) in [("dots", None), ("pulse", Some(1)), ("still", Some(2))] {
        let body = json!({ "style": style });
        let saved = member.send(Method::PUT, path, Some(body.clone())).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
        assert_eq!(saved.body, body);
        assert_eq!(member.send(Method::GET, path, None).await.body, body);
        for on in [true, false] {
            // A style the client names is not what the others get.
            let frame = json!({ "op": "y", "s": server_id, "c": channel_id, "on": on, "st": 9 });
            send(&mut member_ws, frame).await;
            let seen = until(&mut owner_ws, |f| f["op"] == "y").await;
            assert_eq!(seen["on"], on, "{seen}");
            assert_eq!(
                seen.get("st"),
                st.filter(|_| on).map(|st| json!(st)).as_ref()
            );
        }
    }

    for (body, error) in [
        (json!({}), "required"),
        (json!({ "style": "rainbow" }), "invalid"),
    ] {
        let refused = member.send(Method::PUT, path, Some(body)).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused.body["fields"]["style"], error, "{}", refused.body);
    }
    let kept = member.send(Method::GET, path, None).await;
    assert_eq!(kept.body, json!({ "style": "still" }));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn last_close_and_idle_reach_every_server_the_user_is_on(pool: PgPool) {
    let (mut owner, mut watcher) = two_users(pool.clone()).await;
    let first = create_server(&mut owner, "One").await;
    let second = create_server(&mut owner, "Two").await;
    let (s1, _) = ids(&first);
    let (s2, _) = ids(&second);
    join_member(&mut owner, &mut watcher, &s1.to_string()).await;
    join_member(&mut owner, &mut watcher, &s2.to_string()).await;

    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;
    let mut tab_a = connect(addr, &cookie, None).await;
    let mut tab_b = connect(addr, &cookie, None).await;
    let mut watch_s1 = connect(addr, &session_cookie(&watcher), None).await;
    let mut watch_s2 = connect(addr, &session_cookie(&watcher), None).await;

    send(&mut tab_a, json!({ "op": "s", "s": s1 })).await;
    send(&mut tab_b, json!({ "op": "s", "s": s2 })).await;
    until(&mut tab_a, |f| f["op"] == "ok").await;
    until(&mut tab_b, |f| f["op"] == "ok").await;
    // `ok` is sent before the gateway stores presence. Wait for each
    // owner's snapshot before asking observers for theirs.
    until(&mut tab_a, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    until(&mut tab_b, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    send(&mut watch_s1, json!({ "op": "s", "s": s1 })).await;
    send(&mut watch_s2, json!({ "op": "s", "s": s2 })).await;
    until(&mut watch_s1, |f| f["op"] == "ok").await;
    until(&mut watch_s2, |f| f["op"] == "ok").await;
    let snap1 = until(&mut watch_s1, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    let snap2 = until(&mut watch_s2, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    assert!(
        snap1["snap"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["u"] == owner.user_id() && e["st"] == "o"),
        "{snap1}"
    );
    assert!(
        snap2["snap"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|e| e["u"] == owner.user_id() && e["st"] == "o"),
        "{snap2}"
    );

    send(&mut tab_a, json!({ "op": "p", "st": "i" })).await;
    // A short window, as in two_clients_keep_user_online_until_the_last_goes_idle.
    let flipped = ws::within(&mut watch_s2, Duration::from_millis(120), |f| {
        f["op"] == "p" && f["st"] == "i"
    })
    .await;
    assert_eq!(flipped, None, "one idle tab must not flip the user");

    send(&mut tab_b, json!({ "op": "p", "st": "i" })).await;
    let idle_s1 = until(&mut watch_s1, |f| {
        f["op"] == "p" && f["u"] == owner.user_id() && f["st"] == "i"
    })
    .await;
    let idle_s2 = until(&mut watch_s2, |f| {
        f["op"] == "p" && f["u"] == owner.user_id() && f["st"] == "i"
    })
    .await;
    assert_eq!(idle_s1["s"], s1.to_string());
    assert_eq!(idle_s2["s"], s2.to_string());

    tab_a.close(None).await.ok();
    tab_b.close(None).await.ok();
    let off_s1 = until(&mut watch_s1, |f| {
        f["op"] == "p" && f["u"] == owner.user_id() && f["st"] == "x"
    })
    .await;
    let off_s2 = until(&mut watch_s2, |f| {
        f["op"] == "p" && f["u"] == owner.user_id() && f["st"] == "x"
    })
    .await;
    assert_eq!(off_s1["s"], s1.to_string());
    assert_eq!(off_s2["s"], s2.to_string());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn disconnect_stops_typing_immediately(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Stop").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    // The server never ends typing on its own: a stop comes from the detach.
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(
        &mut owner_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    send(
        &mut member_ws,
        json!({ "op": "s", "s": server_id, "c": channel_id }),
    )
    .await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;
    until(&mut member_ws, |f| f["op"] == "ok").await;

    send(
        &mut member_ws,
        json!({ "op": "y", "s": server_id, "c": channel_id, "on": true }),
    )
    .await;
    until(&mut owner_ws, |f| {
        f["op"] == "y" && f["on"] == true && f["u"] == member.user_id()
    })
    .await;

    member_ws.close(None).await.ok();
    let stop = until(&mut owner_ws, |f| {
        f["op"] == "y" && f["on"] == false && f["u"] == member.user_id()
    })
    .await;
    assert_eq!(stop["c"], channel_id.to_string());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_uses_the_same_subscribe_and_message_paths(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut ada = Client::with_state(state.clone());
    ada.bootstrap().await;
    let res = ada
        .register("ada-ws@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let bob = registered(&state, "bob-ws@example.com", "Bob").await;

    ada.befriend(bob.user_id()).await;
    let opened = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.body);
    let channel_id = opened.body["id"].as_str().unwrap();

    let mut ada_ws = connect(addr, &session_cookie(&ada), None).await;
    let mut bob_ws = connect(addr, &session_cookie(&bob), None).await;
    send(
        &mut ada_ws,
        json!({ "op": "s", "s": channel_id, "c": channel_id }),
    )
    .await;
    send(
        &mut bob_ws,
        json!({ "op": "s", "s": channel_id, "c": channel_id }),
    )
    .await;
    until(&mut ada_ws, |f| f["op"] == "ok" && f["c"] == channel_id).await;
    until(&mut bob_ws, |f| f["op"] == "ok" && f["c"] == channel_id).await;

    let posted = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "dm ping" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);

    let event = until(&mut bob_ws, |f| {
        f["op"] == "e" && f["t"] == "c" && f["c"] == channel_id
    })
    .await;
    assert_eq!(event["s"], channel_id);
    assert_eq!(event["i"], posted.body["id"]);
    assert_eq!(event["d"]["content"], "dm ping");

    send(
        &mut ada_ws,
        json!({ "op": "y", "s": channel_id, "c": channel_id, "on": true }),
    )
    .await;
    let typing = until(&mut bob_ws, |f| {
        f["op"] == "y" && f["on"] == true && f["u"] == ada.user_id()
    })
    .await;
    assert_eq!(typing["s"], channel_id);
    assert_eq!(typing["c"], channel_id);

    let cara = registered(&state, "cara-ws@example.com", "Cara").await;
    let mut cara_ws = connect(addr, &session_cookie(&cara), None).await;
    send(
        &mut cara_ws,
        json!({ "op": "s", "s": channel_id, "c": channel_id }),
    )
    .await;
    let err = until(&mut cara_ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "not_found");
}

/// A DM peer's presence is published on the DM id and passes the dequeue
/// check as a DM, not as a server that does not exist.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_presence_arrives_live(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut ada = Client::with_state(state.clone());
    ada.bootstrap().await;
    let res = ada
        .register("ada-dmp@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let bob = registered(&state, "bob-dmp@example.com", "Bob").await;
    ada.befriend(bob.user_id()).await;
    let opened = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(opened.status, StatusCode::CREATED, "{}", opened.body);
    let dm = opened.body["id"].as_str().unwrap().to_owned();

    let mut ada_ws = connect(addr, &session_cookie(&ada), None).await;
    send(&mut ada_ws, json!({ "op": "s", "s": dm, "c": dm })).await;
    until(&mut ada_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;

    let mut bob_ws = connect(addr, &session_cookie(&bob), None).await;
    send(&mut bob_ws, json!({ "op": "s", "s": dm, "c": dm })).await;
    until(&mut bob_ws, |f| f["op"] == "ok").await;
    let online = until(&mut ada_ws, |f| f["op"] == "p" && f["u"] == bob.user_id()).await;
    assert_eq!(online["s"], dm, "{online}");
    assert_eq!(online["st"], "o", "{online}");

    send(&mut bob_ws, json!({ "op": "p", "st": "i" })).await;
    let idle = until(&mut ada_ws, |f| f["op"] == "p" && f["u"] == bob.user_id()).await;
    assert_eq!(idle["st"], "i", "{idle}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn redis_topic_reset_changes_epoch_and_old_cursor_gets_gap(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Epoch").await;
    let (s, c) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut ws, json!({"op":"s","s":s,"c":c})).await;
    let old = until(&mut ws, |f| f["op"] == "ok").await;
    let epoch = old["ep"].clone();
    for _ in 0..3 {
        publish(&state, s, c, EventKind::C, "before").await;
        until(&mut ws, |f| f["op"] == "e").await;
    }
    delete_topic(&state, c).await;
    send(&mut ws, json!({"op":"s","s":s,"c":c,"n":3,"ep":epoch})).await;
    let gap = until(&mut ws, |f| f["op"] == "gap").await;
    assert_ne!(gap["ep"], epoch);
    let reset = until(&mut ws, |f| f["op"] == "ok").await;
    assert_eq!(reset["n"], 0);
    assert_eq!(reset["ep"], gap["ep"]);
    publish(&state, s, c, EventKind::C, "after").await;
    let event = until(&mut ws, |f| f["op"] == "e").await;
    assert_eq!(event["n"], 1);
    assert_eq!(event["ep"], reset["ep"]);
    // Epoch mismatch matters even when the numeric cursor happens to match.
    send(&mut ws, json!({"op":"s","s":s,"c":c,"n":1,"ep":epoch})).await;
    until(&mut ws, |f| f["op"] == "gap").await;
    until(&mut ws, |f| f["op"] == "ok").await;
}

/// The real `PUBLISH_LUA`: a delta that carries the placeholder text itself
/// keeps it, and only the envelope gets the seq and the epoch.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn publish_substitutes_only_the_envelope_placeholders(pool: PgPool) {
    use gelabber_api::EventDraft;
    use gelabber_api::gateway::Topic;
    let state = common::ws_state(pool);
    let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
    let delta = json!({"n":0,"ep":null,"x":[{"n":0}]});
    let published = state
        .gateway
        .publish(EventDraft {
            kind: EventKind::E,
            server_id: s,
            channel_id: Some(c),
            entity_id: Some(Uuid::new_v4()),
            delta: Some(delta.clone()),
        })
        .await
        .expect("publish");
    let log = state.gateway.load_log(Topic::of(s, Some(c))).await.unwrap();
    assert_eq!(log, [published]);
    assert!(log[0].n >= 1);
    assert!(log[0].ep.is_some());
    assert_eq!(log[0].d, Some(std::sync::Arc::new(delta)));
}

/// Subscribe with cursor 0 and collect the replayed `(n, t, body)` up to `ok`.
async fn replay_from_zero(ws: &mut Ws, s: Uuid, c: Uuid) -> Vec<(u64, String, Option<String>)> {
    send(ws, json!({ "op": "s", "s": s, "c": c, "n": 0 })).await;
    let mut out = Vec::new();
    loop {
        let frame = until(ws, |f| f["op"] == "e" || f["op"] == "ok").await;
        if frame["op"] == "ok" {
            return out;
        }
        out.push((
            frame["n"].as_u64().unwrap(),
            frame["t"].as_str().unwrap().to_owned(),
            frame["d"]["b"].as_str().map(str::to_owned),
        ));
    }
}

/// A client that resumes from before a message was created gets a create
/// with the current body after an edit, and only deletes once it is gone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn resume_from_before_a_create_gets_the_current_create(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Resume").await;
    let (s, c) = ids(&server);
    let (addr, state) = common::serve_ws(pool).await;
    let message = Uuid::new_v4();
    let publish = |kind, body: Option<&str>| {
        let state = state.clone();
        let delta = body.map(|body| json!({ "b": body }));
        async move {
            publish_channel(&state, s, c, kind, Some(message), delta)
                .await
                .expect("publish")
        }
    };
    publish(EventKind::C, Some("neu")).await;
    publish(EventKind::E, Some("korrigiert")).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    assert_eq!(
        replay_from_zero(&mut ws, s, c).await,
        [
            (1, "c".to_owned(), Some("korrigiert".to_owned())),
            (2, "e".to_owned(), Some("korrigiert".to_owned())),
        ]
    );
    publish(EventKind::D, None).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    let rows = replay_from_zero(&mut ws, s, c).await;
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2, 3]);
    assert!(rows.iter().all(|r| r.1 == "d" && r.2.is_none()), "{rows:?}");
}

/// A deleted channel ends with no realtime keys, and no queued outbox row of
/// it is left to bring them back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_channel_keeps_no_realtime_keys(pool: PgPool) {
    use gelabber_api::EventDraft;
    use gelabber_api::gateway::{Topic, delivery};
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Gone").await;
    let (s, c) = ids(&server);
    let (_, state) = common::serve_ws(pool.clone()).await;
    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{c}/messages"),
            Some(json!({ "content": "letzte Worte" })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    // Delivered by now, by this pass or an app's worker.
    delivery::deliver_pending(&state).await.unwrap();
    let topic = Topic::Channel(c);
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let keys = |redis: &mut redis::aio::MultiplexedConnection| {
        let mut redis = redis.clone();
        async move {
            redis::cmd("EXISTS")
                .arg(topic.seq_key())
                .arg(topic.log_key())
                .arg(topic.epoch_key())
                .arg(topic.delivery_key())
                .query_async::<i64>(&mut redis)
                .await
                .unwrap()
        }
    };
    assert!(keys(&mut redis).await > 0, "the message reached the log");

    // A row of the channel still queued at the delete (the outbox has no
    // foreign key), held back so no worker delivers it first.
    let mut tx = pool.begin().await.unwrap();
    delivery::lock_channel(&mut tx, c).await.unwrap();
    let id = delivery::revision(&mut tx).await.unwrap();
    delivery::enqueue(
        &mut tx,
        id,
        EventDraft {
            kind: EventKind::E,
            server_id: s,
            channel_id: Some(c),
            entity_id: Some(Uuid::new_v4()),
            delta: Some(json!({ "b": "noch da" })),
        },
    )
    .await
    .unwrap();
    sqlx::query("UPDATE gateway_outbox SET next_attempt = now() + interval '1 hour' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let deleted = owner
        .send(Method::DELETE, &format!("/api/channels/{c}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
    assert_eq!(keys(&mut redis).await, 0);
    let queued: i64 =
        sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id = $1")
            .bind(c)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(queued, 0, "the delete drops the channel's queued rows");
}

/// An edit or a delete leaves no earlier body of that message in the replay
/// log: its entries become copies of the newest event under their own `n`,
/// so a resume still replays a contiguous run.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn edit_and_delete_rewrite_the_messages_earlier_log_entries(pool: PgPool) {
    use gelabber_api::EventDraft;
    use gelabber_api::gateway::Topic;
    use gelabber_api::gateway::protocol::CatchUp;
    let state = common::ws_state(pool);
    let (s, c, message, other) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let publish = |kind, entity, body: Option<&str>| {
        let state = state.clone();
        let delta = body.map(|body| json!({ "b": body }));
        async move {
            state
                .gateway
                .publish(EventDraft {
                    kind,
                    server_id: s,
                    channel_id: Some(c),
                    entity_id: Some(entity),
                    delta,
                })
                .await
                .expect("publish")
        }
    };
    let topic = Topic::of(s, Some(c));
    let bodies = |log: &[gelabber_api::Event]| -> Vec<(u64, String, Option<String>)> {
        let mut rows: Vec<_> = log
            .iter()
            .map(|event| {
                (
                    event.n,
                    event.t.as_str().to_owned(),
                    event
                        .d
                        .as_ref()
                        .map(|d| d["b"].as_str().unwrap().to_owned()),
                )
            })
            .collect();
        rows.sort();
        rows
    };
    // The other message's body spells the searched patterns; only envelopes
    // are searched, so it stays as it is.
    let bleibt = format!(r#""i":"{message}","n":0,"d": %1 ,"t":"e""#);
    publish(EventKind::C, message, Some("geheim")).await;
    publish(EventKind::C, other, Some(&bleibt)).await;
    publish(EventKind::E, message, Some("anders")).await;
    let log = state.gateway.load_log(topic).await.unwrap();
    assert_eq!(
        bodies(&log),
        [
            // The create stays a create, with the current body.
            (1, "c".into(), Some("anders".into())),
            (2, "c".into(), Some(bleibt.clone())),
            (3, "e".into(), Some("anders".into())),
        ]
    );
    publish(EventKind::D, message, None).await;
    let log = state.gateway.load_log(topic).await.unwrap();
    assert_eq!(
        bodies(&log),
        [
            (1, "d".into(), None),
            (2, "c".into(), Some(bleibt.clone())),
            (3, "d".into(), None),
            (4, "d".into(), None),
        ]
    );
    let epoch = log[0].ep;
    assert!(log.iter().all(|event| event.ep == epoch));
    let (current, _, plan) = state
        .events
        .catch_up_epoch(topic, Some(0), None)
        .await
        .unwrap();
    assert_eq!(current, 4);
    match plan {
        CatchUp::Replay(events) => {
            assert_eq!(events.iter().map(|e| e.n).collect::<Vec<_>>(), [1, 2, 3, 4])
        }
        other => panic!("expected a replay, got {other:?}"),
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn committed_message_retries_after_redis_failure_and_ack_retry_is_deduplicated(pool: PgPool) {
    use gelabber_api::gateway::{Topic, delivery};
    // Only the test's own passes deliver: no app's worker takes the row.
    let mut state = common::ws_state(pool.clone());
    state.workers.delivery = None;
    let mut owner = registered(&state, "owner@example.com", "Ada").await;
    let server = create_server(&mut owner, "Outbox").await;
    let (s, c) = ids(&server);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    subscribe(&mut ws, s, c).await;
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let topic = Topic::Channel(c);
    redis::cmd("SET")
        .arg(topic.seq_key())
        .arg("invalid counter")
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    let created = owner
        .send(
            Method::POST,
            &format!("/api/channels/{c}/messages"),
            Some(json!({"content":"durable"})),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let revision = created.body["revision"].as_i64().unwrap();
    assert!(revision > 0);
    let recovery = common::ws_state(pool.clone());
    assert!(
        delivery::deliver_pending(&recovery).await.is_err(),
        "the publish fails"
    );
    let queued: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gateway_outbox WHERE id=$1")
        .bind(revision)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(queued, 1, "publish failure retains committed outbox");
    redis::cmd("DEL")
        .arg(topic.seq_key())
        .query_async::<i32>(&mut redis)
        .await
        .unwrap();
    sqlx::query("UPDATE gateway_outbox SET next_attempt=now() WHERE id=$1")
        .bind(revision)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(delivery::deliver_pending(&recovery).await.unwrap(), 1);
    let event = until(&mut ws, |f| f["op"] == "e").await;
    assert_eq!(event["r"], revision);
    assert_eq!(event["d"], created.body);
    let head = state.gateway.current_seq(topic).await.unwrap();
    // Simulate process death after Redis publication but before DB acknowledgement.
    sqlx::query("INSERT INTO gateway_outbox(id,channel_id,server_id,kind,entity_id,delta) VALUES($1,$2,$3,'c',$4,$5) ON CONFLICT(id) DO UPDATE SET next_attempt=now()")
        .bind(revision).bind(c).bind(s).bind(created.body["id"].as_str().unwrap().parse::<Uuid>().unwrap()).bind(created.body.clone()).execute(&pool).await.unwrap();
    assert_eq!(delivery::deliver_pending(&recovery).await.unwrap(), 1);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gateway_outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "the replayed row is acknowledged");
    assert_eq!(state.gateway.current_seq(topic).await.unwrap(), head);
    assert_eq!(state.gateway.load_log(topic).await.unwrap().len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_discovery_reaches_already_connected_recipient_and_no_other_user(pool: PgPool) {
    let (mut owner, mut recipient) = two_users(pool.clone()).await;
    let mut foreign = Client::new(pool.clone());
    foreign.bootstrap().await;
    assert_eq!(
        foreign
            .register("foreign@example.com", "test-pass-123", "Foreign")
            .await
            .status,
        StatusCode::CREATED
    );
    let (addr, _) = common::serve_ws(pool).await;
    let mut bob = connect(addr, &session_cookie(&recipient), None).await;
    let mut cara = connect(addr, &session_cookie(&foreign), None).await;
    owner.befriend(recipient.user_id()).await;
    let created = owner
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id":recipient.user_id()})),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let c = created.body["id"].clone();
    let first = owner
        .send(
            Method::POST,
            &format!("/api/channels/{}/messages", c.as_str().unwrap()),
            Some(json!({"content":"first"})),
        )
        .await;
    assert_eq!(first.status, StatusCode::CREATED);
    let discovery = until(&mut bob, |f| f["op"] == "dm").await;
    assert_eq!(discovery["c"], c);
    send(&mut bob, json!({"op":"s","s":c,"c":c,"n":0})).await;
    let event = until(&mut bob, |f| f["op"] == "e").await;
    assert_eq!(event["d"]["id"], first.body["id"]);
    let leak = ws::within(&mut cara, Duration::from_millis(150), |f| f["op"] == "dm").await;
    assert_eq!(leak, None, "foreign discovery leak");
    let list = recipient.send(Method::GET, "/api/dms", None).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn parallel_message_edits_deliver_in_database_revision_order(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Revision").await;
    let (s, c) = ids(&server);
    let (addr, _) = common::serve_ws(pool).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    subscribe(&mut ws, s, c).await;
    let created = owner
        .send(
            Method::POST,
            &format!("/api/channels/{c}/messages"),
            Some(json!({"content":"initial"})),
        )
        .await;
    until(&mut ws, |f| f["op"] == "e").await;
    let path = format!("/api/messages/{}", created.body["id"].as_str().unwrap());
    let mut tab = Client {
        app: owner.app.clone(),
        store: owner.store.clone(),
        jar: owner.jar.clone(),
        csrf: owner.csrf.clone(),
        user_id: owner.user_id.clone(),
        db: owner.db.clone(),
    };
    let (a, b) = tokio::join!(
        owner.send(Method::PATCH, &path, Some(json!({"content":"A"}))),
        tab.send(Method::PATCH, &path, Some(json!({"content":"B"})))
    );
    assert_eq!((a.status, b.status), (StatusCode::OK, StatusCode::OK));
    let one = until(&mut ws, |f| f["op"] == "e").await;
    let two = until(&mut ws, |f| f["op"] == "e").await;
    assert!(one["r"].as_i64().unwrap() < two["r"].as_i64().unwrap());
    let latest = owner
        .send(Method::GET, &format!("/api/channels/{c}/messages"), None)
        .await;
    assert_eq!(two["d"], latest.body["messages"][0]);
}

/// Isolated TCP fault proxy; interrupts only this test Gateway's Pub/Sub
/// connections. Command connections and every other Redis client remain live.
async fn pubsub_proxy() -> (redis::Client, tokio::sync::watch::Sender<bool>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let redis = redis::Client::open(common::redis_url()).unwrap();
    let actual = match &redis.get_connection_info().addr() {
        redis::ConnectionAddr::Tcp(host, port) => format!("{host}:{port}"),
        _ => panic!("local test Redis is TCP"),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (control, _) = tokio::sync::watch::channel(false);
    let control_copy = control.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let actual = actual.clone();
            let mut control = control_copy.subscribe();
            tokio::spawn(async move {
                let server = tokio::net::TcpStream::connect(actual).await.unwrap();
                let (mut cr, mut cw) = client.into_split();
                let (mut sr, mut sw) = server.into_split();
                let to_server = async {
                    let mut data = [0u8; 4096];
                    let mut recent = Vec::new();
                    let mut subscribed = false;
                    loop {
                        let n = tokio::select! {n=cr.read(&mut data)=>n?,_=control.changed()=>{if subscribed && *control.borrow(){return Ok::<(),std::io::Error>(());}continue;}};
                        if n == 0 {
                            return Ok(());
                        }
                        recent.extend_from_slice(&data[..n]);
                        if recent
                            .windows(10)
                            .any(|chunk| chunk.eq_ignore_ascii_case(b"PSUBSCRIBE"))
                        {
                            subscribed = true;
                        }
                        if subscribed {
                            while *control.borrow() {
                                if control.changed().await.is_err() {
                                    return Ok(());
                                }
                            }
                        }
                        sw.write_all(&data[..n]).await?;
                        if recent.len() > 32 {
                            recent.drain(..recent.len() - 32);
                        }
                    }
                };
                tokio::select! {_=to_server=>{},_=tokio::io::copy(&mut sr,&mut cw)=>{}}
            });
        }
    });
    (
        redis::Client::open(format!("redis://{addr}")).unwrap(),
        control,
    )
}

/// Serves `state` with its Pub/Sub connection behind a [`pubsub_proxy`].
async fn serve_with_pubsub_proxy(
    mut state: AppState,
) -> (
    std::net::SocketAddr,
    AppState,
    tokio::sync::watch::Sender<bool>,
) {
    let (proxy, paused) = pubsub_proxy().await;
    let gateway = gelabber_api::gateway::Gateway::new(proxy, 8, Duration::from_secs(2));
    state.connections = gateway.connections.clone();
    state.events = gateway.events.clone();
    state.gateway = gateway;
    let addr = common::serve_ws_state(state.clone()).await;
    (addr, state, paused)
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pubsub_outage_preserves_open_socket_and_requests_rest_resync(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Subscriber outage").await;
    let (s, c) = ids(&server);
    let (addr, state, paused) = serve_with_pubsub_proxy(common::ws_state(pool)).await;
    let gateway = state.gateway.clone();
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut ws, json!({"op":"s","s":s,"c":c})).await;
    let previous = until(&mut ws, |f| f["op"] == "ok").await;
    paused.send_replace(true);
    tokio::time::timeout(Duration::from_secs(1), async {
        while gateway.is_ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let missed = owner
        .send(
            Method::POST,
            &format!("/api/channels/{c}/messages"),
            Some(json!({"content":"during outage"})),
        )
        .await;
    assert_eq!(missed.status, StatusCode::CREATED);
    paused.send_replace(false);
    until(&mut ws, |f| f["op"] == "resync").await;
    let rest = owner
        .send(Method::GET, &format!("/api/channels/{c}/messages"), None)
        .await;
    assert_eq!(rest.body["messages"][0]["id"], missed.body["id"]);
    // Same socket is still authorized; catching up converges without reconnect.
    send(
        &mut ws,
        json!({"op":"s","s":s,"c":c,"n":previous["n"],"ep":previous["ep"]}),
    )
    .await;
    let recovered = until(&mut ws, |f| f["op"] == "e").await;
    assert_eq!(recovered["d"]["id"], missed.body["id"]);
    until(&mut ws, |f| f["op"] == "ok").await;
}

/// A settings change reaches every socket of the account, also ones that
/// subscribed to nothing, and nobody else's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn notification_settings_go_to_the_own_sockets_only(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Settings").await;
    let s = server["id"].as_str().unwrap().to_owned();
    join_member(&mut owner, &mut member, &s).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut first = connect(addr, &session_cookie(&owner), None).await;
    let mut second = connect(addr, &session_cookie(&owner), None).await;
    let mut other = connect(addr, &session_cookie(&member), None).await;
    // Every socket is registered once it answers a heartbeat.
    for ws in [&mut first, &mut second, &mut other] {
        send(ws, json!({"op":"h"})).await;
        until(ws, |f| f["op"] == "h").await;
    }
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{s}/notification-settings"),
            Some(json!({"level":"mentions"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    until(&mut first, |f| f["op"] == "ns").await;
    until(&mut second, |f| f["op"] == "ns").await;
    let leak = ws::within(&mut other, Duration::from_millis(200), |f| f["op"] == "ns").await;
    assert_eq!(leak, None, "settings of another account");
}

/// GEL-189, GEL-192: the account's other devices hear that its rail has a
/// new layout; the members of those servers do not.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_rail_layout_goes_to_the_own_sockets_only(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let first = create_server(&mut owner, "First").await["id"].clone();
    let second = create_server(&mut owner, "Second").await["id"].clone();
    join_member(&mut owner, &mut member, first.as_str().unwrap()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut phone = connect(addr, &session_cookie(&owner), None).await;
    let mut tablet = connect(addr, &session_cookie(&owner), None).await;
    let mut other = connect(addr, &session_cookie(&member), None).await;
    for ws in [&mut phone, &mut tablet, &mut other] {
        send(ws, json!({"op":"h"})).await;
        until(ws, |f| f["op"] == "h").await;
    }
    let res = owner
        .send(
            Method::PUT,
            "/api/users/me/rail",
            Some(json!({ "items": [{ "server": second }, { "server": first }] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for ws in [&mut phone, &mut tablet] {
        assert_eq!(until(ws, |f| f["op"] == "so").await, json!({"op":"so"}));
    }
    let leak = ws::within(&mut other, Duration::from_millis(200), |f| f["op"] == "so").await;
    assert_eq!(leak, None, "the layout of another account");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_read_position_reaches_the_readers_other_sockets_only(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Gelesen").await;
    let s = server["id"].as_str().unwrap().to_owned();
    let c = text_channel_id(&server);
    join_member(&mut owner, &mut member, &s).await;
    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{c}/messages"),
            Some(json!({"content":"hallo"})),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    let (addr, _) = common::serve_ws(pool).await;
    let mut phone = connect(addr, &session_cookie(&member), None).await;
    let mut other = connect(addr, &session_cookie(&owner), None).await;
    for ws in [&mut phone, &mut other] {
        send(ws, json!({"op":"h"})).await;
        until(ws, |f| f["op"] == "h").await;
    }
    let path = format!("/api/channels/{c}/read");
    let mark = json!({"message_id": posted.body["id"]});
    let res = member.send(Method::PUT, &path, Some(mark.clone())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let frame = until(&mut phone, |f| f["op"] == "rd").await;
    assert_eq!(frame["d"][0]["channel_id"], c.as_str());
    assert_eq!(frame["d"][0]["read_message_id"], posted.body["id"]);
    assert_eq!(frame["d"][0]["unread_count"], 0);
    // The same mark again moves nothing and says nothing.
    let res = member.send(Method::PUT, &path, Some(mark.clone())).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for socket in [&mut phone, &mut other] {
        let moved = ws::within(socket, Duration::from_millis(200), |f| f["op"] == "rd").await;
        assert_eq!(moved, None, "an unmoved or foreign read position");
    }
}

/// Marking unread (GEL-225) tells the other sockets that the position went
/// back, so they take it although it is behind theirs.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_position_marked_unread_reaches_other_sockets_as_rewound(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Ungelesen").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;
    let posted = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({"content":"hallo"})),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    let read = member
        .send(
            Method::PUT,
            &format!("/api/channels/{channel_id}/read"),
            Some(json!({})),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let (addr, _) = common::serve_ws(pool).await;
    let mut phone = connect(addr, &session_cookie(&member), None).await;
    send(&mut phone, json!({"op":"h"})).await;
    until(&mut phone, |f| f["op"] == "h").await;
    let res = member
        .send(
            Method::PUT,
            &format!("/api/channels/{channel_id}/unread"),
            Some(json!({"message_id": posted.body["id"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let frame = until(&mut phone, |f| f["op"] == "rd").await;
    assert_eq!(frame["d"][0]["channel_id"], channel_id.to_string());
    assert_eq!(frame["d"][0]["rewound"], true);
    assert_eq!(frame["d"][0]["unread_count"], 1);
    // A forward read says nothing of rewinding.
    member
        .send(
            Method::PUT,
            &format!("/api/channels/{channel_id}/read"),
            Some(json!({})),
        )
        .await;
    let frame = until(&mut phone, |f| f["op"] == "rd").await;
    assert_eq!(frame["d"][0].get("rewound"), None, "{frame}");
}

/// An edit that keeps `@here` reaches whom it reached before, not whoever
/// is online at the edit: editing must not ping new people.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_keeping_here_keeps_whom_it_reached(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Here").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| f["op"] == "ok").await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;

    let sent = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "@here kurz?" })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["mentions"], json!([member.user_id()]));

    // The member goes offline; the kept `@here` still names them, and the
    // edit takes no new presence snapshot.
    member_ws.close(None).await.ok();
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "x"
    })
    .await;
    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent.body["id"].as_str().unwrap()),
            Some(json!({ "content": "@here kurz? (Tippfehler)" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([member.user_id()]));
}

/// An edit that keeps `@here` but drops `<@member>` still mentions the
/// member when `@here` reached them too (#276); one whom `@here` reached
/// only through the token goes with it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_dropping_a_token_keeps_whom_here_reached(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Here").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| f["op"] == "ok").await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;

    let named = format!("@here <@{}> kurz?", member.user_id());
    let sent = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": named })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["mentions"], json!([member.user_id()]));
    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent.body["id"].as_str().unwrap()),
            Some(json!({ "content": "@here kurz?" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([member.user_id()]));

    // Offline at the send: `@here` reached nobody, only the token did.
    member_ws.close(None).await.ok();
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "x"
    })
    .await;
    let sent = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": named })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["mentions"], json!([member.user_id()]));
    // Back online: the edit does not take a new snapshot either.
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| f["op"] == "ok").await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;
    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent.body["id"].as_str().unwrap()),
            Some(json!({ "content": "@here kurz?" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([]));
}

/// `@here` with nobody else online is kept as having reached nobody: an edit
/// that keeps it does not reach a member who has come online since.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_keeping_here_that_reached_nobody_still_reaches_nobody(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Here").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "ok").await;

    let sent = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "@here kurz?" })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["mentions"], json!([]));

    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;
    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent.body["id"].as_str().unwrap()),
            Some(json!({ "content": "@here kurz? (Tippfehler)" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([]));
}

/// The count `gelabber_rate_limited_total` holds for `bucket`.
fn rate_limited(state: &AppState, bucket: &str) -> u64 {
    let needle = format!("gelabber_rate_limited_total{{bucket=\"{bucket}\"}} ");
    state
        .metrics
        .render()
        .lines()
        .find_map(|line| line.strip_prefix(needle.as_str()))
        .map_or(0, |count| count.parse().expect("counter value"))
}

/// GEL-55: typing frames over a socket's typing budget are dropped before
/// any database or Redis work, so a flood reaches the other members only as
/// far as the budget goes, and the flooding socket keeps working.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_typing_flood_reaches_others_only_within_the_budget(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Flood").await;
    let (server_id, channel_id) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let mut state = common::ws_state(pool);
    state.limits.ws_typing = FrameRate {
        per_min: 60,
        burst: 3,
    };
    let addr = common::serve_ws_state(state.clone()).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    for ws in [&mut owner_ws, &mut member_ws] {
        send(ws, json!({ "op": "s", "s": server_id, "c": channel_id })).await;
        until(ws, |f| {
            f["op"] == "sig" && f["t"] == "r" && f.get("snap").is_some()
        })
        .await;
    }

    for _ in 0..40 {
        send(
            &mut member_ws,
            json!({ "op": "y", "s": server_id, "c": channel_id, "on": true }),
        )
        .await;
    }
    // The flooding socket still answers: a subscribe after the flood.
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut member_ws, |f| {
        f["op"] == "ok" && f["s"] == server_id.to_string() && f.get("c").is_none()
    })
    .await;

    let mut seen = 0;
    let window = tokio::time::Instant::now() + Duration::from_millis(500);
    while let Ok(frame) = tokio::time::timeout_at(window, recv(&mut owner_ws)).await {
        if frame["op"] == "y" && frame["u"] == member.user_id() {
            seen += 1;
        }
    }
    // The burst, and at most one more frame refilled meanwhile.
    assert!(
        (1..=4).contains(&seen),
        "{seen} typing frames reached the owner"
    );
    assert!(rate_limited(&state, "ws_typing") >= 36);
}

/// GEL-55: each `p` that flips the user between idle and online is sent to
/// every member of every server the user is in. Over the presence budget the
/// frames wait, so a flood of them reaches the others only as far as the
/// budget goes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_presence_flood_reaches_others_only_within_the_budget(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Flood").await;
    let (server_id, _) = ids(&server);
    join_member(&mut owner, &mut member, &server_id.to_string()).await;

    let mut state = common::ws_state(pool);
    // Three at once, then one a minute: none refills during the test, and
    // the rest of the flood waits, unread.
    state.limits.ws_presence = FrameRate {
        per_min: 1,
        burst: 3,
    };
    let addr = common::serve_ws_state(state.clone()).await;
    let mut owner_ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut owner_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    // Online from the socket's start (GEL-164): it connects once the owner
    // listens.
    let mut member_ws = connect(addr, &session_cookie(&member), None).await;
    send(&mut member_ws, json!({ "op": "s", "s": server_id })).await;
    until(&mut owner_ws, |f| {
        f["op"] == "p" && f["u"] == member.user_id() && f["st"] == "o"
    })
    .await;

    for round in 0..40 {
        let frame = if round % 2 == 0 {
            json!({ "op": "p", "st": "i" })
        } else {
            json!({ "op": "p" })
        };
        send(&mut member_ws, frame).await;
    }
    // The fourth change waits for the budget, and the wait is counted.
    let deadline = tokio::time::Instant::now() + ws::WAIT;
    while rate_limited(&state, "ws_presence") == 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the flood never waited"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    // The burst reaches the owner, and nothing refills to add to it. A late
    // frame missed by the window would only make the count smaller.
    let change =
        |f: &Value| f["op"] == "p" && f["u"] == member.user_id() && f.get("snap").is_none();
    until(&mut owner_ws, change).await;
    let mut seen = 1;
    while ws::within(&mut owner_ws, Duration::from_millis(500), change)
        .await
        .is_some()
    {
        seen += 1;
    }
    assert!(seen <= 3, "{seen} presence changes reached the owner");
}

/// GEL-55: frames over a socket's frame budget wait for it, unread, and
/// none of them is lost.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn frames_over_the_budget_wait_and_none_is_lost(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let mut state = common::ws_state(pool);
    // Two at once, then one every five seconds: far apart enough that a
    // slow machine does not blur the burst and the wait.
    state.limits.ws_frames = FrameRate {
        per_min: 12,
        burst: 2,
    };
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;

    let start = std::time::Instant::now();
    for _ in 0..3 {
        send(&mut ws, json!({ "op": "nope" })).await;
    }
    // Read without answering the server's heartbeats: each answer would
    // spend the budget too.
    let mut answered = Vec::new();
    while answered.len() < 3 {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("answer within the budget")
            .expect("ws open")
            .expect("ws frame");
        if let Message::Text(text) = msg
            && text.as_str().contains("bad_request")
        {
            answered.push(start.elapsed());
        }
    }
    assert!(answered[1] < Duration::from_millis(2500), "{answered:?}");
    assert!(answered[2] >= Duration::from_secs(5), "{answered:?}");
    assert!(rate_limited(&state, "ws_frames") >= 1);
}

/// A socket whose frame budget is `burst` frames and as good as no refill,
/// and the server it may follow with `channels` more channels.
async fn on_a_budget(
    pool: &PgPool,
    burst: u32,
    channels: usize,
) -> (Ws, AppState, Uuid, Vec<Uuid>) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Budget").await;
    let (s, _) = ids(&server);
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO channels (server_id, name, kind)
         SELECT $1, 'c' || g, 'text' FROM generate_series(1, $2::int) g RETURNING id",
    )
    .bind(s)
    .bind(i32::try_from(channels).unwrap())
    .fetch_all(pool)
    .await
    .unwrap();
    let mut state = common::ws_state(pool.clone());
    state.limits.ws_frames = FrameRate { per_min: 1, burst };
    let addr = common::serve_ws_state(state.clone()).await;
    let ws = connect(addr, &session_cookie(&owner), None).await;
    (ws, state, s, ids)
}

/// GEL-1110: leaving a server with many channels does not hold up what comes
/// next, and so many unsubscribes at once still do.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unsubscribes_cost_a_sixteenth_of_the_frame_budget(pool: PgPool) {
    let (mut ws, state, s, _) = on_a_budget(&pool, 4, 0).await;
    for _ in 0..40 {
        send(&mut ws, json!({ "op": "u", "s": s, "c": Uuid::new_v4() })).await;
    }
    send(&mut ws, json!({ "op": "nope" })).await;
    ordered(&mut ws, |f| f["e"] == "bad_request").await;
    assert_eq!(rate_limited(&state, "ws_frames"), 0);

    // Half a token is left: eight more, and no more.
    for _ in 0..40 {
        send(&mut ws, json!({ "op": "u", "s": s, "c": Uuid::new_v4() })).await;
    }
    tokio::time::timeout(HANG, async {
        while rate_limited(&state, "ws_frames") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the flood waits");
}

/// Sends the subscribes while the first one waits for the server's row, so
/// that the others have arrived once it is checked.
async fn subscribe_together(pool: &PgPool, ws: &mut Ws, s: Uuid, frames: &[Value]) {
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(s)
        .execute(&mut *lock)
        .await
        .unwrap();
    send(ws, json!({ "op": "s", "s": s })).await;
    common::lock_waiters(pool, 1, || false).await;
    for frame in frames {
        send(ws, frame.clone()).await;
    }
    lock.rollback().await.unwrap();
    for _ in 0..=frames.len() {
        ordered(ws, |f| f["op"] == "ok").await;
    }
}

/// GEL-1110: subscribes that share one check cost a token together and a
/// sixteenth each.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn subscribes_that_share_a_check_share_its_cost(pool: PgPool) {
    // The first is checked alone. The 32 behind it take two checks, or three
    // where the last ones arrive late.
    let (mut ws, state, s, channels) = on_a_budget(&pool, 12, 32).await;
    let frames: Vec<Value> = (channels.iter())
        .map(|c| json!({ "op": "s", "s": s, "c": c }))
        .collect();
    subscribe_together(&pool, &mut ws, s, &frames).await;
    assert_eq!(rate_limited(&state, "ws_frames"), 0);
}

/// One that replays events costs a token as if it came alone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn subscribes_that_replay_events_cost_a_whole_token(pool: PgPool) {
    let (mut ws, state, s, channels) = on_a_budget(&pool, 12, 12).await;
    for c in &channels {
        publish(&state, s, *c, EventKind::C, "missed").await;
    }
    let frames: Vec<Value> = (channels.iter())
        .map(|c| json!({ "op": "s", "s": s, "c": c, "n": 0 }))
        .collect();
    subscribe_together(&pool, &mut ws, s, &frames).await;
    // Thirteen are spent.
    send(&mut ws, json!({ "op": "u", "s": s })).await;
    tokio::time::timeout(HANG, async {
        while rate_limited(&state, "ws_frames") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the next frame waits");
}

/// Entering, leaving and entering a topic again end with what came last,
/// though a subscribe waits for its check and an unsubscribe for none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_last_of_mixed_subscribes_and_unsubscribes_counts(pool: PgPool) {
    let (mut ws, state, s, channels) = on_a_budget(&pool, 300, 2).await;
    let (stays, goes) = (channels[0], channels[1]);
    for _ in 0..10 {
        send(&mut ws, json!({ "op": "s", "s": s, "c": goes })).await;
        send(&mut ws, json!({ "op": "u", "s": s, "c": stays })).await;
        send(&mut ws, json!({ "op": "u", "s": s, "c": goes })).await;
        send(&mut ws, json!({ "op": "s", "s": s, "c": stays })).await;
    }
    send(&mut ws, json!({ "op": "nope" })).await;
    ordered(&mut ws, |f| f["e"] == "bad_request").await;
    publish(&state, s, goes, EventKind::C, "unheard").await;
    publish(&state, s, stays, EventKind::C, "heard").await;
    let event = ordered(&mut ws, |f| f["op"] == "e").await;
    assert_eq!(event["c"], json!(stays), "{event}");
}

/// The log as the replay needs it: for every position a client can name, what
/// comes back is what the whole log says.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_replay_holds_exactly_what_was_missed(pool: PgPool) {
    use gelabber_api::gateway::Topic;
    use gelabber_api::gateway::protocol::{CatchUp, plan_catch_up};
    let state = common::ws_state(pool);
    let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
    for _ in 0..12 {
        publish(&state, s, c, EventKind::C, "m").await;
    }
    let log = state.gateway.load_log(Topic::Channel(c)).await.unwrap();
    let epoch = log[0].ep;
    for n in [None]
        .into_iter()
        .chain((0..=13).map(Some))
        .chain([Some(u64::MAX)])
    {
        for ep in [None, epoch, Some(Uuid::new_v4())] {
            let (current, _, plan) = (state.events)
                .catch_up_epoch(Topic::Channel(c), n, ep)
                .await
                .unwrap();
            let want = if ep.is_some() && ep != epoch {
                CatchUp::Gap
            } else {
                plan_catch_up(n, 12, &log, |event| event.n)
            };
            assert_eq!((current, &plan), (12, &want), "from {n:?} of {ep:?}");
        }
    }
}

/// Ends a test that hangs. The tests of GEL-848 below check the order of
/// frames, which is the same however slow the machine is.
const HANG: Duration = Duration::from_secs(60);

async fn ordered(ws: &mut Ws, want: impl Fn(&Value) -> bool) -> Value {
    ws::within(ws, HANG, want).await.expect("the frame comes")
}

fn voice_roster(f: &Value) -> bool {
    f["op"] == "sig" && f["t"] == "r" && f.get("snap").is_some()
}

/// A member's socket that follows the channel and has ten more subscribes
/// waiting, the first of them held up by the server row lock in the returned
/// transaction, while `events` channel events are queued for the socket. The
/// server sends its heartbeat every `heartbeat_ms`.
async fn events_behind_subscribes(
    pool: &PgPool,
    events: usize,
    heartbeat_ms: u64,
) -> (Ws, Client, sqlx::Transaction<'static, sqlx::Postgres>) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Turns").await;
    let (s, c) = ids(&server);
    join_member(&mut owner, &mut member, &s.to_string()).await;
    let settings = [
        ("API_WS_HEARTBEAT_MS", heartbeat_ms.to_string()),
        ("API_WS_DEAD_MS", "60000".to_owned()),
    ];
    let state = common::ws_state_with(pool.clone(), &settings);
    let addr = common::serve_ws_state(state.clone()).await;
    let topic = gelabber_api::gateway::Topic::Channel(c);
    loop {
        // Follows the channel too, to tell when the events have gone out.
        let (tx, mut witness) = tokio::sync::mpsc::channel(1024);
        let conn = state.gateway.attach(Uuid::from_u128(1), tx).await;
        state.gateway.begin_catch_up(conn, topic).await;
        state.gateway.finish_catch_up(conn, topic, 0).await;
        let mut ws = connect(addr, &session_cookie(&member), None).await;
        send(&mut ws, json!({ "op": "s", "s": s, "c": c })).await;
        ordered(&mut ws, voice_roster).await;

        let mut lock = pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
            .bind(s)
            .execute(&mut *lock)
            .await
            .unwrap();
        for _ in 0..10 {
            send(&mut ws, json!({ "op": "s", "s": s })).await;
        }
        let mut last = 0;
        for _ in 0..events {
            last = publish(&state, s, c, EventKind::C, "live").await;
        }
        let queued = tokio::time::timeout(HANG, async {
            loop {
                let frame = witness.recv().await.expect("witness open");
                let frame = serde_json::to_value(&frame).expect("json");
                if frame["op"] == "resync" {
                    break false;
                }
                if frame["op"] == "e" && frame["n"] == last {
                    break true;
                }
            }
        })
        .await
        .expect("the events go out");
        // Waits for the fan-out to let go of the sockets: all have the event.
        state.gateway.detach(conn).await;
        if queued {
            return (ws, member, lock);
        }
        // Redis Pub/Sub reconnected meanwhile, as it may on a busy machine:
        // events are lost or wait behind the `resync`. Start over.
        lock.rollback().await.unwrap();
    }
}

async fn take_turns(pool: PgPool, heartbeat_ms: u64) {
    // More than two batches, so events still wait at the second answer.
    let (mut ws, _member, lock) = events_behind_subscribes(&pool, 200, heartbeat_ms).await;
    lock.rollback().await.unwrap();

    let (mut answers, mut events, mut heartbeats) = (0, 0, 0);
    let (mut events_at_last_answer, mut answers_at_last_event) = (0, 0);
    while answers < 10 || events < 200 {
        let frame = ordered(&mut ws, |_| true).await;
        if frame["op"] == "ok" {
            answers += 1;
            events_at_last_answer = events;
            heartbeats = 0;
        } else if frame["op"] == "e" {
            events += 1;
            answers_at_last_event = answers;
            heartbeats = 0;
        } else if frame["op"] == "h" {
            heartbeats += 1;
        }
        assert!(
            heartbeats < 100,
            "only heartbeats came after {answers} answers and {events} events"
        );
    }
    assert!(
        events_at_last_answer > 0,
        "no event came before the last subscribe's answer"
    );
    assert!(
        answers_at_last_event > 1,
        "the events held the subscribes back"
    );
}

/// GEL-848: queued events and waiting client frames take turns, so neither
/// a client's many subscribes nor a flood of events holds the other back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn events_and_waiting_subscribes_take_turns(pool: PgPool) {
    take_turns(pool, 1_000).await;
}

/// They still do while a heartbeat of the server is always due, as it is
/// when checks are slower than its interval.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_due_heartbeat_holds_back_neither_events_nor_subscribes(pool: PgPool) {
    take_turns(pool, 1).await;
}

/// A `resync` waits for the subscribes sent before it: a client subscribes
/// anew on it, for a topic without an answer yet from no position, and would
/// miss the events queued behind that second answer.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_resync_comes_after_the_answers_of_waiting_subscribes(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Resync").await;
    let (s, c) = ids(&server);
    // A heartbeat of the server is always due and must not hold it back.
    let settings = [
        ("API_WS_HEARTBEAT_MS", "1".to_owned()),
        ("API_WS_DEAD_MS", "60000".to_owned()),
    ];
    let state = common::ws_state_with(pool.clone(), &settings);
    let (addr, state, paused) = serve_with_pubsub_proxy(state).await;
    let mut ws = connect(addr, &session_cookie(&owner), None).await;
    send(&mut ws, json!({ "op": "s", "s": s, "c": c })).await;
    ordered(&mut ws, voice_roster).await;

    // The first of the subscribes waits for this lock, the others behind it.
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(s)
        .execute(&mut *lock)
        .await
        .unwrap();
    for _ in 0..10 {
        send(&mut ws, json!({ "op": "s", "s": s })).await;
    }
    // Reads the first one now, so the `resync` finds the others waiting.
    common::lock_waiters(&pool, 1, || false).await;
    paused.send_replace(true);
    tokio::time::timeout(HANG, async {
        while state.gateway.is_ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the subscriber notices the outage");
    paused.send_replace(false);
    // Ready again once every socket has its `resync` queued.
    state.gateway.wait_ready(HANG).await.unwrap();
    lock.rollback().await.unwrap();

    // One before the first answer is of a reconnect before the subscribes.
    let mut answers = 0;
    while answers < 10 {
        let frame = ordered(&mut ws, |f| f["op"] == "ok" || f["op"] == "resync").await;
        if frame["op"] == "ok" {
            answers += 1;
        } else {
            assert_eq!(answers, 0, "the resync overtook answers");
        }
    }
    // Then a second one, to an idle socket. The client answers no heartbeat
    // here: an answer would pass the turn on as well.
    for second in [false, true] {
        if second {
            state.gateway.resync().await;
        }
        let mut heartbeats = 0;
        loop {
            let next = tokio::time::timeout(HANG, ws.next()).await;
            let frame = next.expect("a frame").expect("open").unwrap();
            if frame.to_text().unwrap().contains(r#""op":"resync""#) {
                break;
            }
            heartbeats += 1;
            assert!(heartbeats < 100, "heartbeats hold the resync back");
        }
    }
}

/// An event that gets its turn between subscribes is checked like any other:
/// a member removed while it waited does not receive it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_removal_between_waiting_subscribes_stops_the_events(pool: PgPool) {
    let (mut ws, member, mut lock) = events_behind_subscribes(&pool, 5, 1_000).await;
    let removed = sqlx::query("DELETE FROM server_members WHERE user_id = $1::uuid")
        .bind(member.user_id())
        .execute(&mut *lock)
        .await
        .unwrap();
    assert_eq!(removed.rows_affected(), 1);
    lock.commit().await.unwrap();

    let mut refused = 0;
    while refused < 10 {
        let frame = ordered(&mut ws, |_| true).await;
        assert_ne!(frame["op"], "e", "{frame}");
        assert_ne!(frame["op"], "ok", "{frame}");
        if frame["op"] == "err" {
            assert_eq!(frame["e"], "not_found");
            refused += 1;
        }
    }
}

/// Who announces the account's messages (GEL-125): every socket of the
/// account hears which conversations its clients show in front and whether
/// a client that shows system notifications itself is connected; a socket
/// that connects later hears it at once.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_hears_who_announces_its_messages(pool: PgPool) {
    let (owner, _) = two_users(pool.clone()).await;
    let cookie = session_cookie(&owner);
    let (addr, _) = common::serve_ws(pool).await;
    let mut tab = connect(addr, &cookie, None).await;
    ws::registered(&mut tab).await;
    let mut app = connect(addr, &cookie, None).await;
    ws::registered(&mut app).await;
    let nf = |f: &Value| f["op"] == "nf";

    // The desktop app, in the background with its notifications on.
    send(&mut app, json!({ "op": "f", "on": false, "n": true })).await;
    for ws in [&mut tab, &mut app] {
        let frame = until(ws, nf).await;
        assert_eq!(frame, json!({ "op": "nf", "front": [], "native": true }));
    }
    // The tab comes to the front with a conversation.
    let channel = Uuid::new_v4();
    send(&mut tab, json!({ "op": "f", "on": true, "c": channel })).await;
    let frame = until(&mut app, nf).await;
    assert_eq!(
        frame,
        json!({ "op": "nf", "front": [channel], "native": true })
    );
    // A socket that connects now hears it at once.
    let mut phone = connect(addr, &cookie, None).await;
    let frame = until(&mut phone, nf).await;
    assert_eq!(
        frame,
        json!({ "op": "nf", "front": [channel], "native": true })
    );
    // The app goes away: no native client is left.
    app.close(None).await.unwrap();
    let frame = until(&mut tab, |f| nf(f) && f["native"] == false).await;
    assert_eq!(
        frame,
        json!({ "op": "nf", "front": [channel], "native": false })
    );
    // The tab leaves the front; a focus frame of an older client (only
    // `on`) says nothing more.
    send(&mut tab, json!({ "op": "f", "on": false })).await;
    let frame = until(&mut phone, |f| nf(f) && f["front"] == json!([])).await;
    assert_eq!(frame, json!({ "op": "nf", "front": [], "native": false }));
    // Nothing is left to say to a socket that connects now: its first
    // frames, up to the answer to its heartbeat, hold no `nf`.
    let mut late = connect(addr, &cookie, None).await;
    send(&mut late, json!({ "op": "h" })).await;
    let (_, before) = ws::until_skipping(&mut late, |f| f["op"] == "h").await;
    assert!(!before.iter().any(nf), "{before:?}");
}

// ---- GEL-83: the close frame says why the session ended ----

/// The close code when the session ended; the reason says why.
const SESSION_ENDED: u16 = 4401;
const ADA: &str = "ada@example.com";
const ADA_PASSWORD: &str = "test-pass-123";

/// Ada signed in on two devices of the same server: the first one's socket
/// is open, the second one acts.
async fn ada_on_two_devices(state: &AppState) -> (Ws, Client) {
    let addr = common::serve_ws_state(state.clone()).await;
    let mut first = Client::from_state(state.clone());
    first.bootstrap().await;
    let res = first.register(ADA, ADA_PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let ws = ws::connect(addr, &first).await;
    (ws, second_device(state).await)
}

async fn second_device(state: &AppState) -> Client {
    let mut second = Client::from_state(state.clone());
    second.bootstrap().await;
    let res = second.login(ADA, ADA_PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    second
}

async fn assert_ended(ws: &mut Ws, reason: &str) {
    assert_eq!(
        ws::close_frame(ws).await,
        Some((SESSION_ENDED, reason.to_owned()))
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_a_device_says_signed_out(pool: PgPool) {
    let state = common::ws_state(pool);
    let (mut ws, mut second) = ada_on_two_devices(&state).await;
    ws::registered(&mut ws).await;
    let list = second.send(Method::GET, "/api/auth/sessions", None).await;
    let other = list.body["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|session| session["current"] == false)
        .expect("the first device")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Another device needs the password (GEL-139).
    let res = second
        .send(
            Method::DELETE,
            &format!("/api/auth/sessions/{other}"),
            Some(json!({ "current_password": ADA_PASSWORD })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_ended(&mut ws, "signed_out").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_out_all_other_devices_says_signed_out(pool: PgPool) {
    let state = common::ws_state(pool);
    let (mut ws, mut second) = ada_on_two_devices(&state).await;
    ws::registered(&mut ws).await;
    let res = second
        .send(
            Method::POST,
            "/api/auth/sessions/revoke-others",
            Some(json!({ "current_password": ADA_PASSWORD })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_ended(&mut ws, "signed_out").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_password_change_says_password_changed(pool: PgPool) {
    let state = common::ws_state(pool);
    let (mut ws, mut second) = ada_on_two_devices(&state).await;
    ws::registered(&mut ws).await;
    let res = second
        .send(
            Method::POST,
            "/api/auth/password",
            Some(json!({ "current_password": ADA_PASSWORD, "password": "another one 123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_ended(&mut ws, "password_changed").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_the_account_says_deleted(pool: PgPool) {
    let state = common::ws_state(pool);
    let (mut ws, mut second) = ada_on_two_devices(&state).await;
    ws::registered(&mut ws).await;
    let res = second
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": ADA_PASSWORD, "keep_messages": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_ended(&mut ws, "deleted").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_operator_disabling_the_account_says_disabled(pool: PgPool) {
    let mut state = common::ws_state(pool);
    let operator = "op@example.com";
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([operator.to_owned()]));
    let (mut ws, second) = ada_on_two_devices(&state).await;
    ws::registered(&mut ws).await;
    let mut op = Client::from_state(state.clone());
    op.bootstrap().await;
    let res = op.register(operator, ADA_PASSWORD, "Op").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = op
        .send(
            Method::POST,
            &format!("/api/operator/accounts/{}/disable", second.user_id()),
            Some(json!({ "reason": "Spam" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_ended(&mut ws, "disabled").await;
}

/// A socket on another API process learns of the revocation only from the
/// database; the reason reaches it through Redis.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn another_process_says_why_too(pool: PgPool) {
    let here = common::ws_state(pool.clone());
    let there = common::ws_state(pool);
    let (_, mut second) = ada_on_two_devices(&here).await;
    let there_addr = common::serve_ws_state(there.clone()).await;
    let mut first = Client::from_state(there.clone());
    first.bootstrap().await;
    let res = first.login(ADA, ADA_PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut ws = ws::connect(there_addr, &first).await;
    ws::registered(&mut ws).await;

    let res = second
        .send(
            Method::POST,
            "/api/auth/password",
            Some(json!({ "current_password": ADA_PASSWORD, "password": "another one 123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_ended(&mut ws, "password_changed").await;
}

/// The reason is in Redis before the session is gone (GEL-496): a socket
/// that finds its row gone while the revoking process's Redis writes still
/// lag says why, not `expired`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_slow_reason_still_comes_before_the_session_is_gone(pool: PgPool) {
    let redis = common::slow_redis::SlowRedis::start().await;
    let here = common::ws_state_with(pool.clone(), &[("REDIS_URL", redis.url.clone())]);
    let there = common::ws_state(pool);
    let mut second = Client::from_state(here.clone());
    second.bootstrap().await;
    let res = second.register(ADA, ADA_PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let there_addr = common::serve_ws_state(there.clone()).await;
    let mut first = Client::from_state(there.clone());
    first.bootstrap().await;
    let res = first.login(ADA, ADA_PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut ws = ws::connect(there_addr, &first).await;
    ws::registered(&mut ws).await;

    // Several of the socket's 40 ms session checks fit into the lag.
    redis.delay(Duration::from_millis(150));
    let res = second
        .send(
            Method::POST,
            "/api/auth/password",
            Some(json!({ "current_password": ADA_PASSWORD, "password": "another one 123" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_ended(&mut ws, "password_changed").await;
}
