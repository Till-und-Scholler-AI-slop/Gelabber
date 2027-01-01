//! The media socket `/media/ws` (docs/native/protocol-gateway.md §8):
//! numbered requests answered by `result`/`err`, server events in between,
//! in no particular order relative to the answers.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use crate::logic::MEDIA_REQUEST_DEADLINE;

/// A failed request: a server code (`forbidden`, `unavailable`, …) or a
/// local one (`request_timeout`, `connection_closed`, `request_overflow`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MediaError(pub String);

impl MediaError {
    pub(crate) fn new(code: &str) -> Self {
        Self(code.to_owned())
    }

    pub(crate) fn code(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the socket reports besides answers.
#[derive(Debug)]
pub(crate) enum SocketEvent {
    /// `consumer`, `consumerClosed`, `consumerState`, `producerClosed`,
    /// `codecs`, `layers`.
    Event(Value),
    /// An `err` without a request id.
    Error(String),
    Closed,
}

/// The web drops inbound frames above 1 MiB.
const MAX_FRAME: usize = 1 << 20;
/// At most this many requests wait for answers at once.
const MAX_PENDING: usize = 64;

/// How a connection in doubt is asked for a sign of life (GEL-1108).
#[derive(Clone, Copy)]
pub(crate) struct Probing {
    /// How long it may bring nothing at all; twice the newest answer's round
    /// trip where that is more, up to [`MEDIA_REQUEST_DEADLINE`].
    pub silence: Duration,
    /// How often it is looked at meanwhile.
    pub look: Duration,
}

impl Probing {
    const CALL: Self = Self {
        // A round trip that grows to 5 s at once is silent for 2.5 s.
        silence: Duration::from_millis(3000),
        look: Duration::from_millis(500),
    };
    /// Nothing came before either: the silence tells nothing, and the answer
    /// may take a round trip of 5 s. Nobody misses sound meanwhile.
    const QUIET: Self = Self {
        silence: Duration::from_millis(6000),
        ..Self::CALL
    };
}

/// Whether a seat received sound or pictures lately, noted in every quality
/// round. Rounds, not time: a clock may run on while the computer sleeps.
#[derive(Default)]
pub(crate) struct Heard {
    bytes: u64,
    /// For how many more rounds something counts as heard lately.
    lately: u32,
}

impl Heard {
    /// Ten seconds: ICE takes about six to call a dead path `disconnected`.
    const ROUNDS: u32 = 5;

    /// `bytes`: the media received so far.
    pub(crate) fn round(&mut self, bytes: u64) {
        let came = bytes > std::mem::replace(&mut self.bytes, bytes);
        self.lately = if came {
            Self::ROUNDS
        } else {
            self.lately.saturating_sub(1)
        };
    }

    pub(crate) fn probing(&self) -> Probing {
        if self.lately == 0 {
            Probing::QUIET
        } else {
            Probing::CALL
        }
    }
}

type Answer = Result<Value, MediaError>;

pub(crate) struct MediaSocket {
    out: mpsc::UnboundedSender<Message>,
    pending: Mutex<HashMap<u32, oneshot::Sender<Answer>>>,
    next: AtomicU32,
    closed: AtomicBool,
    /// Frames received so far.
    frames: AtomicU64,
    /// How long the newest answer took.
    round_trip: Mutex<Duration>,
    /// A probe runs; `true`: the path came in doubt again since its question.
    doubt: Mutex<Option<bool>>,
}

impl MediaSocket {
    /// Opens the socket; frames that are not answers go to `events`.
    pub(crate) async fn connect(
        url: &str,
        events: mpsc::UnboundedSender<SocketEvent>,
    ) -> Result<Arc<Self>, MediaError> {
        let config = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME))
            .max_frame_size(Some(MAX_FRAME));
        let connector = gelabber_client::http::ws_connector().map_err(|e| {
            tracing::warn!("media socket: no TLS configuration: {e}");
            MediaError::new("network")
        })?;
        let connect = tokio_tungstenite::connect_async_tls_with_config(
            url,
            Some(config),
            false,
            Some(connector),
        );
        let (stream, _) = tokio::time::timeout(MEDIA_REQUEST_DEADLINE, connect)
            .await
            .map_err(|_| MediaError::new("connect_timeout"))?
            .map_err(|e| {
                tracing::debug!("media socket: {}", gelabber_client::http::ws_failure(&e));
                MediaError::new("network")
            })?;
        let (mut sink, mut source) = stream.split();
        let (out, mut outgoing) = mpsc::unbounded_channel::<Message>();
        let socket = Arc::new(Self {
            out,
            pending: Mutex::new(HashMap::new()),
            next: AtomicU32::new(0),
            closed: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            round_trip: Mutex::default(),
            doubt: Mutex::default(),
        });
        tokio::spawn(async move {
            while let Some(message) = outgoing.recv().await {
                let close = matches!(message, Message::Close(_));
                if sink.send(message).await.is_err() || close {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let reader = Arc::downgrade(&socket);
        tokio::spawn(async move {
            while let Some(message) = source.next().await {
                let Some(socket) = reader.upgrade() else {
                    return;
                };
                socket.frames.fetch_add(1, Ordering::AcqRel);
                match message {
                    Ok(Message::Text(text)) => socket.on_text(&text, &events),
                    // Pings are answered by tungstenite while reading.
                    Ok(Message::Close(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            if let Some(socket) = reader.upgrade() {
                socket.fail_all();
            }
            let _ = events.send(SocketEvent::Closed);
        });
        Ok(socket)
    }

    fn on_text(&self, text: &str, events: &mpsc::UnboundedSender<SocketEvent>) {
        let Ok(frame) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let id = frame["id"].as_u64().and_then(|id| u32::try_from(id).ok());
        match (frame["op"].as_str(), id) {
            (Some("result"), Some(id)) => self.answer(id, Ok(frame["data"].clone())),
            (Some("err"), Some(id)) => self.answer(id, Err(MediaError::new(error_code(&frame)))),
            (Some("err"), None) => {
                let _ = events.send(SocketEvent::Error(error_code(&frame).to_owned()));
            }
            (Some(_), _) => {
                let _ = events.send(SocketEvent::Event(frame));
            }
            _ => {}
        }
    }

    fn answer(&self, id: u32, answer: Answer) {
        if let Some(waiting) = self.pending.lock().remove(&id) {
            let _ = waiting.send(answer);
        }
    }

    fn fail_all(&self) {
        self.closed.store(true, Ordering::Release);
        for (_, waiting) in self.pending.lock().drain() {
            let _ = waiting.send(Err(MediaError::new("connection_closed")));
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }

    fn frame(&self, op: &str, data: Value) -> (u32, Message) {
        let id = self.next.fetch_add(1, Ordering::AcqRel) + 1;
        let mut frame = match data {
            Value::Object(map) => Value::Object(map),
            _ => json!({}),
        };
        frame["op"] = op.into();
        frame["id"] = id.into();
        (id, Message::Text(frame.to_string().into()))
    }

    /// Sends a request and waits up to ten seconds for its answer.
    pub(crate) async fn request(&self, op: &str, data: Value) -> Answer {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut pending = self.pending.lock();
            // Checked under the lock `fail_all` drains, so a request racing
            // a close fails now instead of waiting out the deadline.
            if !self.is_open() {
                return Err(MediaError::new("connection_closed"));
            }
            if pending.len() >= MAX_PENDING {
                return Err(MediaError::new("request_overflow"));
            }
            // Ids rise in the order the frames go out: numbered and queued
            // under one lock.
            let (id, message) = self.frame(op, data);
            pending.insert(id, tx);
            if self.out.send(message).is_err() {
                pending.remove(&id);
                return Err(MediaError::new("connection_closed"));
            }
            id
        };
        let asked = Instant::now();
        match tokio::time::timeout(MEDIA_REQUEST_DEADLINE, rx).await {
            Ok(Ok(answer)) => {
                *self.round_trip.lock() = asked.elapsed();
                answer
            }
            Ok(Err(_)) => Err(MediaError::new("connection_closed")),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(MediaError::new("request_timeout"))
            }
        }
    }

    /// The path to the server is in doubt: a socket whose network went away
    /// still looks open. `false` once it brought nothing for too long, neither
    /// a frame nor media (`received`, in bytes); `true` when it answered, was
    /// closed, or another probe asks for this doubt too.
    pub(crate) async fn survives<F: Future<Output = u64>>(
        &self,
        probing: Probing,
        received: impl Fn() -> F,
    ) -> bool {
        {
            let mut doubt = self.doubt.lock();
            if doubt.is_some() {
                *doubt = Some(true);
                return true;
            }
            *doubt = Some(false);
        }
        let survived = self.answers(probing, received).await;
        *self.doubt.lock() = None;
        survived
    }

    async fn answers<F: Future<Output = u64>>(
        &self,
        probing: Probing,
        received: impl Fn() -> F,
    ) -> bool {
        let ask = || Box::pin(self.request("?", json!({})));
        let mut question = ask();
        let mut silent = Duration::ZERO;
        let mut looked = Instant::now();
        let mut known = (self.frames.load(Ordering::Acquire), received().await);
        loop {
            tokio::select! {
                answer = &mut question => {
                    if answer == Err(MediaError::new("connection_closed")) {
                        return true;
                    }
                    let again = self.doubt.lock().replace(false) == Some(true);
                    // Late on a line that still brings media: asked anew.
                    if !again && answer != Err(MediaError::new("request_timeout")) {
                        return true;
                    }
                    question = ask();
                }
                () = tokio::time::sleep_until(looked + probing.look) => {
                    let now = Instant::now();
                    // A computer that stood still hears only now what came.
                    let passed = (now - looked).min(2 * probing.look);
                    looked = now;
                    let brought = (self.frames.load(Ordering::Acquire), received().await);
                    silent = if brought == known { silent + passed } else { Duration::ZERO };
                    known = brought;
                    let limit = (2 * *self.round_trip.lock()).min(MEDIA_REQUEST_DEADLINE);
                    if silent >= limit.max(probing.silence) {
                        return false;
                    }
                }
            }
        }
    }

    /// A request whose answer nobody waits for (the final `l`).
    pub(crate) fn notify(&self, op: &str, data: Value) {
        let _pending = self.pending.lock();
        let (_, message) = self.frame(op, data);
        let _ = self.out.send(message);
    }

    pub(crate) fn close(&self) {
        let _ = self.out.send(Message::Close(None));
        self.fail_all();
    }
}

/// An `err` frame's code: its `detail` when this client knows it, else `e`.
/// The server sends `detail` beside `e: "unavailable"`, which clients before
/// v0.17 read.
fn error_code(frame: &Value) -> &str {
    match frame["detail"].as_str() {
        Some(detail @ ("room_full" | "too_many_devices")) => detail,
        _ => frame["e"].as_str().unwrap_or("bad_request"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// A server that answers `j` and `capabilities`, sends an event and an
    /// unsolicited error, and refuses everything else.
    async fn server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let frame: Value = serde_json::from_str(&text).unwrap();
                let id = frame["id"].clone();
                let reply = match frame["op"].as_str().unwrap() {
                    "j" => {
                        assert_eq!(frame["v"], 4);
                        // An event may overtake the answer.
                        ws.send(Message::Text(
                            json!({"op": "codecs", "video": ["video/vp8"], "revision": 1})
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                        json!({"op": "result", "id": id, "data": {"v": 4}})
                    }
                    "slow" => continue,
                    "full" => {
                        json!({"op": "err", "id": id, "e": "unavailable", "detail": "room_full"})
                    }
                    "busy" => {
                        json!({"op": "err", "id": id, "e": "unavailable", "detail": "queue_full"})
                    }
                    "boom" => json!({"op": "err", "e": "gone"}),
                    _ => json!({"op": "err", "id": id, "e": "forbidden"}),
                };
                ws.send(Message::Text(reply.to_string().into()))
                    .await
                    .unwrap();
            }
        });
        format!("ws://{addr}")
    }

    #[tokio::test]
    async fn requests_get_their_answers_and_events_go_aside() {
        let url = server().await;
        let (tx, mut events) = mpsc::unbounded_channel();
        let socket = MediaSocket::connect(&url, tx).await.unwrap();
        let joined = socket.request("j", json!({"tk": "x", "v": 4})).await;
        assert_eq!(joined.unwrap()["v"], 4);
        match events.recv().await.unwrap() {
            SocketEvent::Event(frame) => assert_eq!(frame["op"], "codecs"),
            other => panic!("{other:?}"),
        }
        let refused = socket.request("w", json!({})).await;
        assert_eq!(refused, Err(MediaError::new("forbidden")));
        let full = socket.request("full", json!({})).await;
        assert_eq!(full, Err(MediaError::new("room_full")));
        let unknown_detail = socket.request("busy", json!({})).await;
        assert_eq!(unknown_detail, Err(MediaError::new("unavailable")));
        socket.notify("boom", json!({}));
        match events.recv().await.unwrap() {
            SocketEvent::Error(code) => assert_eq!(code, "gone"),
            other => panic!("{other:?}"),
        }
        socket.close();
        assert!(!socket.is_open());
        assert_eq!(
            socket.request("j", json!({})).await,
            Err(MediaError::new("connection_closed"))
        );
    }

    const SHORT: Probing = Probing {
        silence: Duration::from_millis(200),
        look: Duration::from_millis(20),
    };

    /// A socket to a server that answers a question after `delay`, or never;
    /// with how many questions came.
    async fn asked(delay: Option<Duration>) -> (Arc<MediaSocket>, Arc<AtomicU32>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let questions = Arc::new(AtomicU32::new(0));
        let count = questions.clone();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            while let Some(Ok(Message::Text(text))) = ws.next().await {
                let frame: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(frame["op"], "?");
                count.fetch_add(1, Ordering::AcqRel);
                let Some(delay) = delay else { continue };
                tokio::time::sleep(delay).await;
                let refused = json!({"op": "err", "id": frame["id"], "e": "bad_request"});
                let _ = ws.send(Message::Text(refused.to_string().into())).await;
            }
        });
        let (tx, events) = mpsc::unbounded_channel();
        std::mem::forget(events);
        (MediaSocket::connect(&url, tx).await.unwrap(), questions)
    }

    #[tokio::test]
    async fn a_connection_that_brings_nothing_does_not_survive() {
        let (socket, _) = asked(None).await;
        let begun = Instant::now();
        assert!(!socket.survives(SHORT, async || 7).await);
        assert!(begun.elapsed() >= SHORT.silence, "not before its time");
    }

    #[tokio::test]
    async fn a_connection_that_answers_survives() {
        let (socket, questions) = asked(Some(Duration::ZERO)).await;
        assert!(socket.survives(SHORT, async || 7).await);
        assert!(socket.is_open());
        assert_eq!(questions.load(Ordering::Acquire), 1);
    }

    /// The socket lags behind a full line, or was lost alone: sound that
    /// still arrives is not cut off.
    #[tokio::test]
    async fn a_connection_that_still_brings_sound_survives_until_that_stops() {
        let (socket, _) = asked(None).await;
        let (bytes, begun) = (AtomicU64::new(0), Instant::now());
        let sound = SHORT.silence * 4;
        let received = async || {
            if begun.elapsed() < sound {
                bytes.fetch_add(80, Ordering::AcqRel);
            }
            bytes.load(Ordering::Acquire)
        };
        assert!(!socket.survives(SHORT, received).await);
        assert!(begun.elapsed() >= sound, "given up while sound came");
    }

    /// A slow line gets twice the round trip it last showed.
    #[tokio::test]
    async fn a_slow_line_gets_longer() {
        let (socket, _) = asked(Some(SHORT.silence * 2)).await;
        assert!(!socket.survives(SHORT, async || 7).await, "not known yet");
        *socket.round_trip.lock() = SHORT.silence * 2;
        assert!(socket.survives(SHORT, async || 7).await);
    }

    /// Everybody else muted sends nothing at all: a round trip that grows to
    /// 5 s at once must not cost the seat.
    #[test]
    fn a_quiet_call_waits_for_the_answer_of_a_slow_line() {
        let (mut heard, slow) = (Heard::default(), Duration::from_secs(5));
        assert!(heard.probing().silence > slow, "nobody spoke yet");
        heard.round(80);
        for _ in 1..Heard::ROUNDS {
            heard.round(80);
            assert!(heard.probing().silence < slow, "sound came just before");
        }
        heard.round(80);
        assert!(heard.probing().silence > slow, "quiet again");
        heard.round(81);
        assert!(heard.probing().silence < slow);
    }

    /// The network changed again before the answer: the answer may be from
    /// before, so it is asked once more, however often it changed.
    #[tokio::test]
    async fn a_new_doubt_meanwhile_asks_once_more() {
        let (socket, questions) = asked(Some(SHORT.silence / 2)).await;
        let first = socket.survives(SHORT, async || 7);
        let more = async {
            tokio::time::sleep(SHORT.silence / 4).await;
            for _ in 0..5 {
                assert!(socket.survives(SHORT, async || 7).await);
            }
        };
        let (survived, ()) = tokio::join!(first, more);
        assert!(survived);
        assert_eq!(questions.load(Ordering::Acquire), 2);
    }
}
