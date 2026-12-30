//! The gateway test client. A socket answers the server's heartbeats while
//! the test waits, as a real client does, and every wait has a deadline: a
//! frame that never comes fails the test with what came instead, it does
//! not hang it.

use std::future::Future;
use std::net::SocketAddr;
use std::panic::Location;
use std::time::Duration;

use axum::http::StatusCode;
use futures_util::{SinkExt, StreamExt};
use gelabber_api::{AppState, EventKind, publish_server};
use serde_json::{Value, json};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{
    AUTHORIZATION, COOKIE, HeaderName, ORIGIN, USER_AGENT,
};

use super::{Client, SESSION};

pub type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// How long one wait may take: for one frame, for the frame a predicate
/// wants, or for the socket to close.
pub const WAIT: Duration = Duration::from_secs(5);

/// Frames kept for the message of a wait that fails.
const SEEN: usize = 20;

/// `client`'s socket on `/ws`.
pub async fn connect(addr: SocketAddr, client: &Client) -> Ws {
    connect_to(addr, "/ws", Some(&client.jar[SESSION]), None).await
}

/// `client`'s socket on `path`, as the desktop app of `version` opens it
/// (`Gelabber-Desktop/<version> (linux)`).
pub async fn connect_app(addr: SocketAddr, path: &str, client: &Client, version: &str) -> Ws {
    let agent = format!("Gelabber-Desktop/{version} (linux)");
    let session = session_cookie(&client.jar[SESSION]);
    connect_with(addr, path, &[(COOKIE, session), (USER_AGENT, agent)]).await
}

/// A socket on `path` (`/ws?knows=events`, say) with the session cookie and
/// `Origin` header given, if any. Panics unless the upgrade succeeds.
pub async fn connect_to(
    addr: SocketAddr,
    path: &str,
    session: Option<&str>,
    origin: Option<&str>,
) -> Ws {
    let session = session.map(|raw| (COOKIE, session_cookie(raw)));
    let origin = origin.map(|origin| (ORIGIN, origin.to_owned()));
    let headers: Vec<_> = session.into_iter().chain(origin).collect();
    connect_with(addr, path, &headers).await
}

/// A bot's socket on `path`, opened with its token (GEL-292).
pub async fn connect_bot(addr: SocketAddr, path: &str, token: &str) -> Ws {
    connect_with(addr, path, &[(AUTHORIZATION, format!("Bot {token}"))]).await
}

fn session_cookie(raw: &str) -> String {
    format!("{SESSION}={raw}")
}

async fn connect_with(addr: SocketAddr, path: &str, headers: &[(HeaderName, String)]) -> Ws {
    let mut request = format!("ws://{addr}{path}")
        .into_client_request()
        .expect("ws request");
    for (name, value) in headers {
        request
            .headers_mut()
            .insert(name, value.parse().expect("header value"));
    }
    let (ws, response) = tokio::time::timeout(WAIT, tokio_tungstenite::connect_async(request))
        .await
        .expect("ws upgrade within the wait")
        .unwrap_or_else(|err| panic!("ws connect failed: {err}"));
    assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
    ws
}

pub async fn send(ws: &mut Ws, frame: Value) {
    ws.send(Message::Text(frame.to_string().into()))
        .await
        .expect("ws send");
}

/// The next text frame before `deadline`, or `None` once it has passed.
/// A server heartbeat is answered, and returned like any frame. Panics if
/// the socket closes or sends something other than JSON text.
async fn next_before(ws: &mut Ws, deadline: Instant) -> Option<Value> {
    loop {
        let message = match tokio::time::timeout_at(deadline, ws.next()).await {
            Err(_) => return None,
            Ok(None) => panic!("ws closed"),
            Ok(Some(message)) => message.expect("ws error"),
        };
        match message {
            Message::Text(text) => {
                let frame: Value = serde_json::from_str(text.as_str()).expect("json frame");
                if frame["op"] == "h" {
                    send(ws, json!({ "op": "h" })).await;
                }
                return Some(frame);
            }
            // Pings are answered by the library.
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("expected a text frame, got {other:?}"),
        }
    }
}

/// Hands `ws` to a background task that answers the server's heartbeats
/// until the socket closes, so its account stays online however long the
/// test goes on without waiting on it. Every other frame is dropped.
pub fn answer_heartbeats(mut ws: Ws) {
    tokio::spawn(async move {
        while let Some(Ok(message)) = ws.next().await {
            let Message::Text(text) = message else {
                continue;
            };
            let heartbeat =
                serde_json::from_str::<Value>(text.as_str()).is_ok_and(|frame| frame["op"] == "h");
            if heartbeat
                && ws
                    .send(Message::Text(json!({ "op": "h" }).to_string().into()))
                    .await
                    .is_err()
            {
                break;
            }
        }
    });
}

/// The next text frame within [`WAIT`].
#[track_caller]
pub fn recv(ws: &mut Ws) -> impl Future<Output = Value> + '_ {
    let at = Location::caller();
    async move {
        next_before(ws, Instant::now() + WAIT)
            .await
            .unwrap_or_else(|| panic!("no frame within {WAIT:?} (waited at {at})"))
    }
}

/// The first frame `want` accepts, within [`WAIT`] in all.
#[track_caller]
pub fn until<'a>(
    ws: &'a mut Ws,
    want: impl Fn(&Value) -> bool + 'a,
) -> impl Future<Output = Value> + 'a {
    let at = Location::caller();
    async move { skipping(ws, want, at).await.0 }
}

/// [`until`], with the frames other than heartbeats skipped on the way, to
/// check what came first.
#[track_caller]
pub fn until_skipping<'a>(
    ws: &'a mut Ws,
    want: impl Fn(&Value) -> bool + 'a,
) -> impl Future<Output = (Value, Vec<Value>)> + 'a {
    let at = Location::caller();
    skipping(ws, want, at)
}

async fn skipping(
    ws: &mut Ws,
    want: impl Fn(&Value) -> bool,
    at: &'static Location<'static>,
) -> (Value, Vec<Value>) {
    let deadline = Instant::now() + WAIT;
    let mut skipped = Vec::new();
    let mut heartbeats = 0;
    loop {
        match next_before(ws, deadline).await {
            Some(frame) if want(&frame) => return (frame, skipped),
            Some(frame) if frame["op"] == "h" => heartbeats += 1,
            Some(frame) => skipped.push(frame),
            None => {
                let start = skipped.len().saturating_sub(SEEN);
                panic!(
                    "no matching frame within {WAIT:?} (waited at {at}); {heartbeats} \
                     heartbeats and {} other frames came, the last ones {:?}",
                    skipped.len(),
                    &skipped[start..]
                )
            }
        }
    }
}

/// The subscribed socket `ws` gets server `s`'s events in order, so what
/// came before a marker event published now is all that a request which
/// already returned sent there. Returns the deltas of the events on the
/// server topic itself (not a channel's) before the marker.
pub async fn server_deltas(
    state: &gelabber_api::AppState,
    ws: &mut Ws,
    s: uuid::Uuid,
) -> Vec<Value> {
    let before = before_marker(state, ws, s).await;
    let s = s.to_string();
    before
        .into_iter()
        .filter(|f| f["op"] == "e" && f["s"] == s.as_str() && f.get("c").is_none())
        .map(|f| f["d"].clone())
        .collect()
}

/// The first frame `want` accepts within `wait`, or `None`. For a check
/// that something does not arrive, `wait` should follow an event that
/// proves the work is done, so the check cannot be early.
pub async fn within(ws: &mut Ws, wait: Duration, want: impl Fn(&Value) -> bool) -> Option<Value> {
    let deadline = Instant::now() + wait;
    loop {
        match next_before(ws, deadline).await {
            Some(frame) if want(&frame) => return Some(frame),
            Some(_) => {}
            None => return None,
        }
    }
}

/// Waits within [`WAIT`] until the server closes the socket (a close frame,
/// an error or the end of the stream) and returns the text frames that came
/// before. Heartbeats are answered, so a socket that only went quiet does
/// not count as closed.
#[track_caller]
pub fn closed(ws: &mut Ws) -> impl Future<Output = Vec<Value>> + '_ {
    let at = Location::caller();
    closed_at(ws, at)
}

async fn closed_at(ws: &mut Ws, at: &'static Location<'static>) -> Vec<Value> {
    let deadline = Instant::now() + WAIT;
    let mut before = Vec::new();
    loop {
        let message = match tokio::time::timeout_at(deadline, ws.next()).await {
            Err(_) => panic!(
                "the socket did not close within {WAIT:?} (waited at {at}); it sent {before:?}"
            ),
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => return before,
            Ok(Some(Ok(message))) => message,
        };
        if let Message::Text(text) = message {
            let frame: Value = serde_json::from_str(text.as_str()).expect("json frame");
            if frame["op"] == "h" {
                // The socket may be closing already; then the next read ends.
                let _ = ws
                    .send(Message::Text(json!({ "op": "h" }).to_string().into()))
                    .await;
            } else {
                before.push(frame);
            }
        }
    }
}

/// Like [`closed`], but returns the close frame's code and reason; `None`
/// when the socket ended without one.
#[track_caller]
pub fn close_frame(ws: &mut Ws) -> impl Future<Output = Option<(u16, String)>> + '_ {
    let at = Location::caller();
    async move {
        let deadline = Instant::now() + WAIT;
        loop {
            let message = match tokio::time::timeout_at(deadline, ws.next()).await {
                Err(_) => panic!("the socket did not close within {WAIT:?} (waited at {at})"),
                Ok(None) | Ok(Some(Err(_))) => return None,
                Ok(Some(Ok(Message::Close(frame)))) => {
                    return frame.map(|frame| (u16::from(frame.code), frame.reason.to_string()));
                }
                Ok(Some(Ok(message))) => message,
            };
            if let Message::Text(text) = message
                && text.contains(r#""op":"h""#)
            {
                let _ = ws
                    .send(Message::Text(json!({ "op": "h" }).to_string().into()))
                    .await;
            }
        }
    }
}

/// Follows the events of the channel `c` of server `s`.
pub async fn subscribe(ws: &mut Ws, s: uuid::Uuid, c: uuid::Uuid) {
    send(ws, json!({ "op": "s", "s": s, "c": c })).await;
    until(ws, |f| f["op"] == "ok" && f["c"] == c.to_string()).await;
}

/// Publishes a marker on the topic of `server`, which `ws` follows, and
/// returns the frames that reached `ws` before it. Events go out in the order
/// they were published, so one published earlier for this socket is among them.
pub async fn before_marker(state: &AppState, ws: &mut Ws, server: uuid::Uuid) -> Vec<Value> {
    let marker = json!({ "marker": true });
    publish_server(state, server, EventKind::C, None, Some(marker))
        .await
        .unwrap();
    until_skipping(ws, |f| f["op"] == "e" && f["d"]["marker"] == true)
        .await
        .1
}

/// Joins the voice channel `c` of server `s` and waits for a join there.
pub async fn voice_join(ws: &mut Ws, s: uuid::Uuid, c: uuid::Uuid) {
    send(ws, json!({ "op": "sig", "t": "j", "s": s, "c": c })).await;
    until(ws, |f| f["op"] == "sig" && f["t"] == "j").await;
}

/// Answers a heartbeat and waits for the server's next one. A socket that
/// has done this is registered with the gateway: frames published after it
/// reach the socket.
#[track_caller]
pub fn registered(ws: &mut Ws) -> impl Future<Output = ()> + '_ {
    let at = Location::caller();
    async move {
        send(ws, json!({ "op": "h" })).await;
        skipping(ws, |f| f["op"] == "h", at).await;
    }
}
