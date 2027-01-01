//! For kittest tests of whole screens: a stand-in Gelabber API on a local
//! port (enough of it for the app to start signed in or out), with its
//! gateway when a test asks for it ([`FakeApi::with_gateway`]), and a
//! harness around the [`Launcher`] that steps until a condition holds.
//!
//! Requests go to the stand-in API on other threads, in real time, and its
//! answers change the layout. So a click waits until the app is idle and
//! checks where it lands ([`click`], [`click_node`]). With
//! `GELABBER_TEST_API_DELAY_MS` set, every answer comes that much later: a
//! test that clicks too early then fails every time instead of once in a
//! while. Run the whole-app tests so:
//!
//! `GELABBER_TEST_API_DELAY_MS=400 cargo test --manifest-path desktop/Cargo.toml -p gelabber-ui --lib`
//!
//! Idle ([`wait_until_idle`]) knows the stand-in's requests, the client's
//! requests and its timers for later work (`Client::scheduled`: retries,
//! the unread debounce), and the images loading. With the stand-in's
//! gateway it also knows a signed-in client whose gateway is not open yet
//! (connecting, the reconnect wait) and frames a test pushed that are not
//! sent yet; the wait after the gateway is ready and the recovery round it
//! starts are the client's own work (`busy`). It does not know the
//! client's 400 ms ticker (typing, idle), a page's own delay before it
//! asks (`request_repaint_after`: the chat search, the GIF picker, the
//! directory's search), the moment between the gateway opening and the
//! client starting its recovery, or a pushed frame the client has received
//! and not handled yet. A test of those waits for what it expects to see.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::setup::Launcher;

#[cfg(unix)]
pub mod asleep;

/// One answer of the stand-in API.
pub struct Reply {
    pub status: u16,
    pub body: Value,
    /// Sent instead of `body`: a file's bytes.
    pub file: Option<Vec<u8>>,
    pub headers: Vec<(&'static str, String)>,
}

impl Reply {
    pub fn json(body: Value) -> Self {
        Self::status(200, body)
    }

    pub fn status(status: u16, body: Value) -> Self {
        Self {
            status,
            body,
            file: None,
            headers: Vec::new(),
        }
    }

    pub fn file(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            file: Some(bytes.into()),
            ..Self::json(Value::Null)
        }
    }

    /// The API's error envelope.
    pub fn error(status: u16, code: &str) -> Self {
        Self::status(status, json!({"error": code, "message": code}))
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

/// Answers `method path body` before the defaults do; `None` falls through.
pub type Route = dyn Fn(&str, &str, &str) -> Option<Reply> + Send + Sync;

pub const LENA: &str = "00000000-0000-4000-8000-000000000037";

pub fn lena() -> Value {
    json!({
        "id": LENA, "email": "lena@example.test", "name": "Lena", "avatar_url": null,
        "created_at": "2026-01-01T00:00:00Z", "bio": null, "pronouns": null,
        "status_text": null, "accent_color": null, "banner_color": null,
        "banner_url": null, "avatar_decoration": null, "locale": "de", "time_format": "auto",
        "username": "lena", "username_chosen": true
    })
}

/// `GET /auth/methods` of an account that signs in with its password alone.
pub fn password_only() -> Value {
    json!({
        "password": true, "providers": [],
        "two_factor": {"available": false, "since": null, "recovery_codes_left": 0},
        "passkeys": {"available": false, "registered": []}
    })
}

/// `/auth/session` and `/me` of `user`.
pub fn account(user: &Value, method: &str, path: &str) -> Option<Reply> {
    match (method, path) {
        ("GET", "/auth/session") => Some(Reply::json(
            json!({"user": user, "csrf_token": "csrf", "operator": false}),
        )),
        ("GET", "/me") => Some(Reply::json(user.clone())),
        _ => None,
    }
}

/// The servers in a reply of [`workspace`]: every one of the list, or the
/// one it describes.
pub fn servers_of(reply: &mut Reply) -> Vec<&mut Value> {
    match &mut reply.body {
        Value::Array(list) => list.iter_mut().collect(),
        one => vec![one],
    }
}

/// Members with these ids and names join the server `detail`, otherwise
/// like its first.
pub fn add_members<'a>(
    detail: &mut Value,
    people: impl IntoIterator<Item = (impl std::fmt::Display, &'a str)>,
) {
    let members = detail["members"].as_array_mut().expect("members");
    for (id, name) in people {
        let mut member = members[0].clone();
        member["user_id"] = json!(id.to_string());
        member["name"] = json!(name);
        member["username"] = json!(name.to_lowercase());
        member["role"] = json!("member");
        members.push(member);
    }
}

/// The stand-in API. Signed in as Lena (no servers, no DMs) or signed out.
pub struct FakeApi {
    pub origin: String,
    /// `METHOD /path` of every request, in order.
    pub seen: Arc<Mutex<Vec<String>>>,
    /// `METHOD target` of every request as it was sent, its query included.
    asked: Arc<Mutex<Vec<String>>>,
    /// Requests read and not yet answered.
    answering: Arc<AtomicUsize>,
    /// Its `/ws`, served when started [`FakeApi::with_gateway`]; otherwise
    /// the upgrade is refused, as before the gateway was asked for.
    pub gateway: Arc<Gateway>,
}

/// The stand-in gateway: answers each subscription with an `ok` at the
/// topic's last pushed sequence number of [`EPOCH`], keeps every frame the
/// app sends, and sends the app the frames a test pushes, on every open
/// socket; frames pushed before the first socket opens go out on it. Its
/// frames are written by hand after the API's protocol
/// (`backend/api/src/gateway/protocol.rs`); only the live tests against a
/// real API notice when that changes. An `op` the API does not take fails
/// the test when the stand-in goes.
#[derive(Default)]
pub struct Gateway {
    serving: bool,
    received: Mutex<Vec<Value>>,
    unknown: Mutex<Vec<Value>>,
    sockets: Mutex<Vec<std::sync::mpsc::Sender<Value>>>,
    /// The first socket's queue, in `sockets` from the start: a page can
    /// show before the app's socket is open, and a frame pushed then would
    /// be lost (GEL-677).
    first: Mutex<Option<std::sync::mpsc::Receiver<Value>>>,
    /// Frames pushed and not yet written to a socket.
    queued: AtomicUsize,
    /// The last `n` pushed per topic (`s`, `c`).
    sequence: Mutex<std::collections::HashMap<(String, Option<String>), u64>>,
}

/// How often the stand-in gateway sends `h`, as the API's does: the client
/// drops a socket that stays silent for its `dead` time (30 s) and
/// reconnects, which would start a recovery round in a long test.
const HEARTBEAT: Duration = Duration::from_secs(5);

/// The `ep` of every topic of the stand-in gateway.
pub const EPOCH: &str = "00000000-0000-4000-8000-0000000000e0";

/// The `op`s the API's gateway takes from a client (`ClientFrame` in
/// backend/api/src/gateway/protocol.rs).
const CLIENT_OPS: [&str; 10] = ["h", "s", "u", "sig", "f", "p", "y", "vst", "wb", "wbc"];

impl Gateway {
    /// Sends `frame` to the app on every open socket, or on the first one
    /// once it opens.
    pub fn push(&self, frame: Value) {
        // A whiteboard counts its changes for itself.
        if frame["op"] != "wb"
            && let (Some(s), Some(n)) = (frame["s"].as_str(), frame["n"].as_u64())
        {
            let topic = (s.to_owned(), frame["c"].as_str().map(str::to_owned));
            self.sequence.lock().insert(topic, n);
        }
        self.sockets.lock().retain(|socket| {
            self.queued.fetch_add(1, Ordering::SeqCst);
            let sent = socket.send(frame.clone()).is_ok();
            if !sent {
                self.queued.fetch_sub(1, Ordering::SeqCst);
            }
            sent
        });
    }

    /// The frames the app sent, oldest first.
    pub fn sent_by_app(&self) -> Vec<Value> {
        self.received.lock().clone()
    }

    /// Whether the app subscribed to server `s` (and channel `c`).
    pub fn subscribed(&self, s: &str, c: Option<&str>) -> bool {
        self.received
            .lock()
            .iter()
            .any(|f| f["op"] == "s" && f["s"] == s && f["c"].as_str() == c)
    }

    fn serve(&self, stream: TcpStream, key: &str) {
        use tungstenite::protocol::Role;
        let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
        let mut head = stream.try_clone().expect("clone");
        let switching = format!(
            "HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: Upgrade\r\n\
             sec-websocket-accept: {accept}\r\n\r\n"
        );
        if head.write_all(switching.as_bytes()).is_err() {
            return;
        }
        // Reads give up after a moment, so frames pushed meanwhile go out.
        let _ = stream.set_read_timeout(Some(Duration::from_millis(10)));
        let mut socket = tungstenite::WebSocket::from_raw_socket(stream, Role::Server, None);
        let rx = self.first.lock().take().unwrap_or_else(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            self.sockets.lock().push(tx);
            rx
        });
        let outbox = Outbox {
            gateway: self,
            rx: Some(rx),
        };
        let rx = outbox.rx.as_ref().expect("receiver");
        let mut beat = Instant::now();
        loop {
            // Written here, not pushed: it is no work idle waits for.
            if beat.elapsed() >= HEARTBEAT {
                beat = Instant::now();
                if socket.send(json!({"op": "h"}).to_string().into()).is_err() {
                    return;
                }
            }
            while let Ok(frame) = rx.try_recv() {
                let sent = socket.send(frame.to_string().into());
                self.queued.fetch_sub(1, Ordering::SeqCst);
                if sent.is_err() {
                    return;
                }
            }
            match socket.read() {
                Ok(tungstenite::Message::Text(text)) => {
                    let Ok(frame) = serde_json::from_str::<Value>(text.as_str()) else {
                        continue;
                    };
                    if !CLIENT_OPS.contains(&frame["op"].as_str().unwrap_or_default()) {
                        self.unknown.lock().push(frame.clone());
                    }
                    if frame["op"] == "s" {
                        let topic = (
                            frame["s"].as_str().unwrap_or_default().to_owned(),
                            frame["c"].as_str().map(str::to_owned),
                        );
                        let n = self.sequence.lock().get(&topic).copied().unwrap_or(0);
                        let mut ok = json!({"op": "ok", "s": frame["s"], "n": n, "ep": EPOCH});
                        if !frame["c"].is_null() {
                            ok["c"] = frame["c"].clone();
                        }
                        if socket.send(ok.to_string().into()).is_err() {
                            return;
                        }
                    }
                    // A whiteboard is open, and unchanged since.
                    if frame["op"] == "wb" && frame["on"] == true {
                        let open = json!({"op": "wb", "s": frame["s"], "n": 0, "on": true});
                        if socket.send(open.to_string().into()).is_err() {
                            return;
                        }
                    }
                    self.received.lock().push(frame);
                }
                Ok(tungstenite::Message::Close(_)) => return,
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(_) => return,
            }
        }
    }
}

/// A socket's queue of pushed frames. When the socket ends, what is still
/// queued is no longer counted, or idle would wait for it for good; under
/// the sockets' lock, so no push lands in between.
struct Outbox<'a> {
    gateway: &'a Gateway,
    rx: Option<std::sync::mpsc::Receiver<Value>>,
}

impl Drop for Outbox<'_> {
    fn drop(&mut self) {
        let _sockets = self.gateway.sockets.lock();
        if let Some(rx) = self.rx.take() {
            while rx.try_recv().is_ok() {
                self.gateway.queued.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
}

impl Drop for FakeApi {
    fn drop(&mut self) {
        let unknown = self.gateway.unknown.lock();
        if !unknown.is_empty() && !std::thread::panicking() {
            panic!("the app sent the gateway frames the API does not take: {unknown:?}");
        }
    }
}

/// How long every answer of the stand-in API waits: `GELABBER_TEST_API_DELAY_MS`.
fn answer_delay() -> Option<Duration> {
    let ms: u64 = std::env::var("GELABBER_TEST_API_DELAY_MS")
        .ok()?
        .parse()
        .ok()?;
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// The stand-in API of the app this test thread launched last
/// ([`launcher`], [`FakeApi::watch`]): its requests in flight and its log.
struct Watched {
    answering: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<String>>>,
    gateway: Arc<Gateway>,
}

thread_local! {
    static WATCHED: RefCell<Option<Watched>> = const { RefCell::new(None) };
}

fn answering() -> usize {
    WATCHED.with(|w| {
        w.borrow()
            .as_ref()
            .map_or(0, |w| w.answering.load(Ordering::SeqCst))
    })
}

/// The last requests the stand-in saw, for the note on a long wait.
fn last_seen() -> String {
    WATCHED.with(|w| {
        w.borrow().as_ref().map_or_else(String::new, |w| {
            let seen = w.seen.lock();
            let from = seen.len().saturating_sub(12);
            format!("; the stand-in saw last: {:?}", &seen[from..])
        })
    })
}

/// The watched stand-in's gateway, when it serves one.
fn watched_gateway() -> Option<Arc<Gateway>> {
    WATCHED.with(|w| {
        w.borrow()
            .as_ref()
            .filter(|w| w.gateway.serving)
            .map(|w| w.gateway.clone())
    })
}

/// Work on its way that the next frames depend on: requests, the client's
/// timers and images, and with the stand-in's gateway a client signed in
/// whose gateway is not open yet and frames a test pushed that are not out.
fn pending(harness: &mut Harness<'_, Launcher>) -> bool {
    let gateway = watched_gateway();
    let (scheduled, connecting) = harness.state_mut().app().map_or((false, false), |app| {
        let client = app.client();
        let connecting = gateway.is_some()
            && client.with_state(|s| {
                s.me().is_some() && s.gateway != gelabber_client::GatewayStatus::Open
            });
        (client.scheduled() > 0, connecting)
    });
    let queued = gateway.is_some_and(|g| g.queued.load(Ordering::SeqCst) > 0);
    answering() > 0 || scheduled || connecting || queued || harness.state().busy()
}

/// Counts a request as in flight until it is answered or the connection ends.
struct Answering<'a>(&'a AtomicUsize);

impl<'a> Answering<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Answering<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FakeApi {
    pub fn start(
        signed_in: bool,
        route: impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static,
    ) -> Self {
        Self::launch(signed_in, false, route)
    }

    /// [`FakeApi::start`] that also serves the gateway (`/ws`): see [`Gateway`].
    pub fn with_gateway(
        signed_in: bool,
        route: impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static,
    ) -> Self {
        Self::launch(signed_in, true, route)
    }

    fn launch(
        signed_in: bool,
        serving: bool,
        route: impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let origin = format!("http://{}", listener.local_addr().expect("addr"));
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let state = Arc::new(Mutex::new(signed_in));
        let route: Arc<Route> = Arc::new(route);
        let answering: Arc<AtomicUsize> = Arc::default();
        let (tx, rx) = std::sync::mpsc::channel();
        let gateway = Arc::new(Gateway {
            serving,
            sockets: Mutex::new(vec![tx]),
            first: Mutex::new(Some(rx)),
            ..Gateway::default()
        });
        let (log, targets, flag, count, ws) = (
            seen.clone(),
            asked.clone(),
            state.clone(),
            answering.clone(),
            gateway.clone(),
        );
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // Closed with a reset: no side stays in TIME_WAIT and holds a
                // port (GEL-731). The client closes first, so it has read
                // its answers by then.
                let _ = socket2::SockRef::from(&stream).set_linger(Some(Duration::ZERO));
                let (log, targets, flag, route, count, ws) = (
                    log.clone(),
                    targets.clone(),
                    flag.clone(),
                    route.clone(),
                    count.clone(),
                    ws.clone(),
                );
                std::thread::spawn(move || {
                    serve(stream, (&log, &targets), &flag, &*route, &count, &ws)
                });
            }
        });
        Self {
            origin,
            seen,
            asked,
            answering,
            gateway,
        }
    }

    /// Makes [`wait_until_idle`] on this thread wait for this API's answers;
    /// [`launcher`] does it, a harness built by hand calls it.
    pub fn watch(&self) {
        WATCHED.with(|w| {
            *w.borrow_mut() = Some(Watched {
                answering: self.answering.clone(),
                seen: self.seen.clone(),
                gateway: self.gateway.clone(),
            })
        });
    }

    /// Requests read and not yet answered.
    pub fn answering(&self) -> usize {
        self.answering.load(Ordering::SeqCst)
    }

    pub fn saw(&self, request: &str) -> bool {
        self.seen.lock().iter().any(|r| r == request)
    }

    /// Whether a request was sent whose target starts with `prefix`.
    pub fn asked_starting(&self, prefix: &str) -> bool {
        self.asked.lock().iter().any(|r| r.starts_with(prefix))
    }

    /// Whether a request was sent with exactly this target, as
    /// `METHOD /api/path?query` (the gateway's: `GET /ws?…`).
    pub fn asked(&self, request: &str) -> bool {
        self.asked.lock().iter().any(|r| r == request)
    }
}

thread_local! {
    /// The query of the request a route answers.
    static QUERY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The body of the request a route answers, as sent.
    static RAW_BODY: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The `content-type` of the request a route answers.
    static CONTENT_TYPE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// The session cookie of the request a route answers.
    static SESSION: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The `gelabber_session` cookie the request being answered carried, for
/// a route of [`FakeApi::start`]: which account asks (GEL-281).
pub fn sent_session() -> Option<String> {
    SESSION.with(|s| s.borrow().clone())
}

/// The query of the request being answered, for a route of
/// [`FakeApi::start`] (it runs on that request's thread): `before=…&limit=50`.
pub fn query() -> String {
    QUERY.with(|q| q.borrow().clone())
}

/// The body of the request being answered as sent, for a route of
/// [`FakeApi::start`] that takes a file (the route's `&str` is lossy).
pub fn raw_body() -> Vec<u8> {
    RAW_BODY.with(|b| b.borrow().clone())
}

/// The `content-type` the request being answered named, for a route of
/// [`FakeApi::start`].
pub fn content_type() -> String {
    CONTENT_TYPE.with(|t| t.borrow().clone())
}

fn serve(
    stream: TcpStream,
    (log, targets): (&Mutex<Vec<String>>, &Mutex<Vec<String>>),
    signed_in: &Mutex<bool>,
    route: &Route,
    answering: &AtomicUsize,
    gateway: &Gateway,
) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut out = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let (method, target) = (
            parts.next().unwrap_or("").to_owned(),
            parts.next().unwrap_or("").to_owned(),
        );
        targets.lock().push(format!("{method} {target}"));
        // The gateway's socket stays open for the whole test: it is no
        // request in flight (`pending` counts a gateway that is not open).
        let upgrade = gateway.serving && target.split('?').next() == Some("/ws");
        let _answering = (!upgrade).then(|| Answering::new(answering));
        let mut length = 0;
        let mut websocket_key = None;
        let mut session = None;
        let mut content_type = String::new();
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse().unwrap_or(0);
                } else if name.eq_ignore_ascii_case("content-type") {
                    content_type = value.trim().to_owned();
                } else if name.eq_ignore_ascii_case("sec-websocket-key") {
                    websocket_key = Some(value.trim().to_owned());
                } else if name.eq_ignore_ascii_case("cookie") {
                    session = value
                        .split(';')
                        .find_map(|kv| kv.trim().strip_prefix("gelabber_session="))
                        .map(str::to_owned);
                }
            }
        }
        if upgrade && let Some(key) = websocket_key {
            log.lock().push(format!("{method} /ws"));
            return gateway.serve(out, &key);
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let text = String::from_utf8_lossy(&body).into_owned();
        RAW_BODY.with(|b| *b.borrow_mut() = body);
        let body = text;
        let path = target.split('?').next().unwrap_or("").to_owned();
        let path = path.strip_prefix("/api").unwrap_or(&path).to_owned();
        log.lock().push(format!("{method} {path}"));
        QUERY.with(|q| *q.borrow_mut() = target.split_once('?').map_or("", |(_, q)| q).to_owned());
        SESSION.with(|s| *s.borrow_mut() = session);
        CONTENT_TYPE.with(|t| *t.borrow_mut() = content_type);
        let reply =
            route(&method, &path, &body).unwrap_or_else(|| default(&method, &path, signed_in));
        // The route ran (a test may read what it kept); only the answer is late.
        if let Some(delay) = answer_delay() {
            std::thread::sleep(delay);
        }
        // A 204 has no body (RFC 9110, 15.3.5): a client reads none, so a
        // `null` sent anyway would open the next answer on this connection.
        let sent = match reply.file {
            _ if reply.status == 204 => Vec::new(),
            Some(file) => file,
            None => reply.body.to_string().into_bytes(),
        };
        let mut head = format!(
            "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n",
            reply.status,
            sent.len()
        );
        for (name, value) in &reply.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        if out.write_all(head.as_bytes()).is_err() || out.write_all(&sent).is_err() {
            return;
        }
    }
}

fn default(method: &str, path: &str, signed_in: &Mutex<bool>) -> Reply {
    let user = if *signed_in.lock() {
        lena()
    } else {
        Value::Null
    };
    match (method, path) {
        ("GET", "/auth/session") => {
            Reply::json(json!({"user": user, "csrf_token": "csrf", "operator": false}))
        }
        ("GET", "/auth/mail") => Reply::json(json!({"enabled": true})),
        ("POST", "/auth/logout") => {
            *signed_in.lock() = false;
            Reply::json(json!({"csrf_token": "csrf"}))
        }
        ("GET", "/me") if !user.is_null() => Reply::json(user),
        ("GET", "/servers" | "/dms" | "/messages/unread" | "/notification-settings") => {
            Reply::json(json!([]))
        }
        ("GET", "/notification-privacy") => {
            Reply::json(json!({"hide_content": false, "reactions": "dms", "live_notices": true}))
        }
        ("GET", "/me/themes/v2") => Reply::json(json!({
            "version": 2, "revision": 0, "active": "dark",
            "system": {"light": "light", "dark": "dark"}, "useServerAccents": true,
            "customThemes": [],
        })),
        _ => Reply::error(404, "not_found"),
    }
}

/// `/auth/session` and `/me` of Lena with English as her account's
/// language, for tests of the English interface.
pub fn english_account(method: &str, path: &str) -> Option<Reply> {
    let mut user = lena();
    user["locale"] = "en".into();
    account(&user, method, path)
}

/// A layout (GEL-142) with a voice channel only Moderation sees.
pub fn film_night() -> Value {
    json!({
        "member_permissions": [],
        "roles": [
            {"name": "Moderation", "color": "blue", "color2": null, "icon": null,
             "description": null, "permissions": ["manage_messages", "from_a_newer_server"],
             "hoist": false, "mentionable": false, "self_assignable": false},
            {"name": "Filmfans", "color": "none", "color2": null, "icon": null,
             "description": null, "permissions": [],
             "hoist": false, "mentionable": false, "self_assignable": true},
        ],
        "categories": [{"name": "Leinwand", "seen_by": null, "talk_by": null}],
        "channels": [
            {"name": "allgemein", "starter_key": "general", "kind": "text", "category": 0,
             "user_limit": null, "audio_quality": null, "seen_by": null, "talk_by": null},
            {"name": "regie", "kind": "voice", "category": 0,
             "user_limit": null, "audio_quality": null, "seen_by": [0], "talk_by": null},
        ],
    })
}

pub const HOME: &str = "00000000-0000-4000-8000-0000000000a0";
pub const ALLGEMEIN: &str = "00000000-0000-4000-8000-0000000000c1";
pub const SPIELE: &str = "00000000-0000-4000-8000-0000000000c3";
pub const MODERATION: &str = "00000000-0000-4000-8000-0000000000d1";
pub const STAMMGAESTE: &str = "00000000-0000-4000-8000-0000000000d2";

/// The custom roles of the parity seed: Moderation (blue) and Stammgäste
/// (green), by position.
pub fn roles() -> Value {
    json!([
        {"id": MODERATION, "server_id": HOME, "name": "Moderation", "color": "blue",
         "permissions": ["moderate_members", "manage_messages", "mention_everyone"],
         "position": 0, "created_at": "2026-01-01T00:00:00Z"},
        {"id": STAMMGAESTE, "server_id": HOME, "name": "Stammgäste", "color": "green",
         "permissions": [], "position": 1, "created_at": "2026-01-01T00:00:00Z"}
    ])
}

/// Wohnzimmer as the parity fixture has it: Lena owns it; Textkanäle
/// (allgemein), Sprachkanäle (Wohnzimmer), Plaudern (spiele, musik).
/// spiele is limited to Moderation and Stammgäste.
pub fn workspace(method: &str, path: &str) -> Option<Reply> {
    let server = json!({
        "id": HOME, "name": "Wohnzimmer", "owner_id": LENA, "icon_url": null,
        "created_at": "2026-01-01T00:00:00Z", "role": "owner",
        "permissions": ["manage_server", "create_invites", "manage_channels", "join_voice"],
        "default_notify_level": "all", "afk_timeout_s": 900,
        "description": "", "join_approval": false, "join_message_required": false,
        "role_choice": false, "needs_rules": false,
        "adult": false, "adult_notice": false, "channel_notices": [],
        "blocked": false, "member_permissions": ["view_channels", "create_invites"]
    });
    let category = |n: u8, name: &str| {
        json!({"id": format!("00000000-0000-4000-8000-0000000000b{n}"), "server_id": HOME,
               "name": name, "created_at": "2026-01-01T00:00:00Z"})
    };
    let channel = |n: u8, category: u8, name: &str, kind: &str| {
        let id = format!("00000000-0000-4000-8000-0000000000c{n}");
        let role_ids = if id == SPIELE {
            json!([MODERATION, STAMMGAESTE])
        } else {
            json!([])
        };
        json!({"id": id, "server_id": HOME,
               "category_id": format!("00000000-0000-4000-8000-0000000000b{category}"),
               "name": name, "kind": kind, "created_at": "2026-01-01T00:00:00Z",
               "limited": id == SPIELE, "role_ids": role_ids})
    };
    match (method, path) {
        ("GET", "/servers") => Some(Reply::json(json!([server]))),
        ("GET", p) if p == format!("/servers/{HOME}") => {
            let mut detail = server.clone();
            detail["categories"] = json!([
                category(1, "Textkanäle"),
                category(2, "Sprachkanäle"),
                category(3, "Plaudern")
            ]);
            detail["channels"] = json!([
                channel(1, 1, "allgemein", "text"),
                channel(2, 2, "Wohnzimmer", "voice"),
                channel(3, 3, "spiele", "text"),
                channel(4, 3, "musik", "text")
            ]);
            detail["members"] = json!([{
                "user_id": LENA, "name": "Lena", "username": "lena", "deactivated": false, "bot": false,
                "avatar_url": null,
                "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "owner",
                "role_ids": []
            }]);
            detail["roles"] = roles();
            detail["emoji"] = json!([]);
            Some(Reply::json(detail))
        }
        ("GET", p) if p.starts_with("/channels/") && p.ends_with("/messages") => {
            Some(Reply::json(json!({"messages": [], "has_more": false})))
        }
        _ => None,
    }
}

/// [`workspace`] for a member: Lena is not the owner, may do nothing
/// special, and leaving answers.
pub fn member_workspace(method: &str, path: &str) -> Option<Reply> {
    if method == "POST" && path == format!("/servers/{HOME}/leave") {
        return Some(Reply::json(Value::Null));
    }
    let mut reply = workspace(method, path)?;
    let server = match (method, path) {
        ("GET", "/servers") => &mut reply.body[0],
        ("GET", p) if p == format!("/servers/{HOME}") => &mut reply.body,
        _ => return Some(reply),
    };
    server["role"] = json!("member");
    server["permissions"] = json!(["view_channels", "create_invites"]);
    Some(reply)
}

/// The texts the last frame painted, with their places: what is no node of
/// the accessibility tree.
pub fn painted_texts(harness: &Harness<'_, Launcher>) -> Vec<(String, egui::Rect)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let shapes = &harness.output().shapes;
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// The presence dots the app draws at the bottom right of the avatars that
/// `avatars` finds (in points), read on a screen of 4 device pixels per
/// point, where each shape is many pixels wide. The dots' ring is the
/// page's background.
pub fn drawn_dots(
    harness: &mut Harness<'_, Launcher>,
    avatars: impl Fn(&Harness<'_, Launcher>) -> Vec<egui::Rect>,
) -> Vec<Option<crate::widgets::Presence>> {
    const PPP: f32 = 4.0;
    // The screen's own density: the app keeps setting its zoom (text
    // size) over `set_pixels_per_point`.
    if let Some(viewport) = harness
        .input_mut()
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
    {
        viewport.native_pixels_per_point = Some(PPP);
    }
    harness.run_steps(4);
    assert_eq!(harness.ctx.pixels_per_point(), PPP, "the screen's density");
    let rects = avatars(harness);
    let image = harness.render().expect("render");
    let theme = crate::theme::Theme::of(&harness.ctx);
    rects
        .into_iter()
        .map(|avatar| {
            let diameter = (avatar.width() * 0.23).max(10.0);
            let center = avatar.max - egui::Vec2::splat(diameter / 2.0);
            crate::widgets::avatar::drawn_presence(
                &image, &theme, PPP, center, diameter, theme.c.bg,
            )
        })
        .collect()
}

/// The label of the node that has focus, if any.
pub fn focused_label(harness: &Harness<'_, Launcher>) -> Option<String> {
    harness
        .query_all(By::new().predicate(|n| n.is_focused()))
        .next()
        .map(|n| n.accesskit_node().label().unwrap_or_default())
}

/// The app on `api` at `route`, headless (accessibility tree only).
pub fn launcher(api: &FakeApi, route: &str) -> Harness<'static, Launcher> {
    let client = gelabber_client::Client::new(&api.origin).expect("client");
    launcher_with(api, client, route)
}

/// The app with `client` (on `api`) at `route`.
pub fn launcher_with(
    api: &FakeApi,
    client: gelabber_client::Client,
    route: &str,
) -> Harness<'static, Launcher> {
    launcher_on(api, client, route, gpu_renderer())
}

/// [`launcher_with`] that also draws the pictures of calls and videos: the
/// app finds its graphics device when it starts, where [`gpu_renderer`]
/// makes one only for the first image.
pub fn launcher_with_video(api: &FakeApi, route: &str) -> Harness<'static, Launcher> {
    let client = gelabber_client::Client::new(&api.origin).expect("client");
    let renderer = egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu());
    launcher_on(api, client, route, renderer)
}

fn launcher_on(
    api: &FakeApi,
    client: gelabber_client::Client,
    route: &str,
    renderer: impl egui_kittest::TestRenderer + 'static,
) -> Harness<'static, Launcher> {
    api.watch();
    let route = route.to_owned();
    Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        // Building runs the app until it stops asking for frames, at most
        // this many. A spinner never stops, and these steps do not wait:
        // 10,000 of them took 7 to 10 s, so a request held at the stand-in
        // ran into the client's 10 s timeout before the test saw the app
        // (GEL-425). The waits below step it from here on.
        .with_max_steps(4)
        .with_step_dt(1.0 / 60.0)
        .renderer(renderer)
        .build_eframe(move |cc| Launcher::with_app(cc, client.clone(), Some(route.clone())))
}

/// The renderer for a harness that draws pixels (`render`, snapshots),
/// made when it first draws: kittest's default, with its device from
/// [`gpu`]. Every harness that draws takes it (`.renderer(gpu_renderer())`).
pub fn gpu_renderer() -> egui_kittest::LazyRenderer {
    egui_kittest::LazyRenderer::new(|| {
        egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu())
    })
}

/// A new wgpu device for a test, made while no other test makes one.
///
/// Making a wgpu instance has the Vulkan loader ask each installed driver
/// for its interface. NVIDIA's (`libGLX_nvidia.so.0`, 620.73.04) is not
/// ready for two threads at once: while one thread's call sets the driver
/// up, the other's jumps to address 0, and the test binary dies with
/// SIGSEGV (GEL-426; tests side by side under plain `cargo test`, where
/// nextest gives each test a process of its own). Software rendering does
/// not avoid it: the loader asks every driver before wgpu picks lavapipe.
/// Only the making waits; the devices then draw side by side. Dropping a
/// device is not under the lock: the reload that crashed needs two threads
/// setting the driver up at once, which the lock rules out, and 325 loaded
/// runs of the drawing tests plus the test below (20 drops per run outside
/// the lock) never crashed.
pub fn gpu() -> eframe::egui_wgpu::RenderState {
    static MAKING: Mutex<()> = Mutex::new(());
    let _one = MAKING.lock();
    egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        eframe::egui_wgpu::RendererOptions::PREDICTABLE,
    )
}

/// Frames in a row the tree must stay the same for the app to count as idle.
const STILL_FRAMES: usize = 3;

/// A wait that takes longer than this says on stderr what it waits for.
/// It goes on waiting: on a busy machine a wait can take this long, and a
/// wait that never ends is nextest's to stop
/// (`slow-timeout` in desktop/.config/nextest.toml), with this note in
/// the test's output (GEL-495).
const NOTE_AFTER: Duration = Duration::from_secs(15);

/// Notes once on stderr what a wait is still waiting for, after
/// [`NOTE_AFTER`].
struct Overdue {
    start: Instant,
    /// When the next note is due: after [`NOTE_AFTER`], then every
    /// [`NOTE_EVERY`], so the last note before nextest ends the test says
    /// what the wait was still missing then.
    next: Duration,
}

/// nextest's `slow-timeout` period (desktop/.config/nextest.toml).
const NOTE_EVERY: Duration = Duration::from_secs(30);

impl Overdue {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            next: NOTE_AFTER,
        }
    }

    fn check(&mut self, what: impl FnOnce() -> String) {
        let waited = self.start.elapsed();
        if waited >= self.next {
            self.next = waited + NOTE_EVERY;
            eprintln!("still waiting after {waited:?} for {}", what());
        }
    }
}

/// Steps (in real time: requests go to another thread) until `check`
/// passes, however long that takes; a wait that never ends says what it
/// waits for with its last word ([`Overdue`]).
fn step_until<'h>(
    harness: &mut Harness<'h, Launcher>,
    mut check: impl FnMut(&mut Harness<'h, Launcher>) -> Result<(), String>,
) {
    let mut overdue = Overdue::new();
    loop {
        let why = match check(harness) {
            Ok(()) => return,
            Err(why) => why,
        };
        overdue.check(|| format!("{why}{}", last_seen()));
        harness.step();
        // Real time only for work on other threads; frames alone need none.
        if pending(harness) {
            std::thread::sleep(Duration::from_millis(10));
        } else {
            std::thread::yield_now();
        }
    }
}

/// Polls `done` until it holds, for work on other threads that no harness
/// steps (a worker, a download, the client's state); waits as [`wait_for`].
pub fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let mut overdue = Overdue::new();
    while !done() {
        overdue.check(|| what.to_owned());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Steps until `done`.
pub fn wait_for(
    harness: &mut Harness<'_, Launcher>,
    what: &str,
    done: impl Fn(&Harness<'_, Launcher>) -> bool,
) {
    wait_until(harness, what, |h| done(h));
}

/// Whether the last frame asked for the next one soon, as whatever moves
/// does: a pulse after 33 ms, a spinner at once. A read due again in a minute
/// or a mute's end is no movement, though egui's `has_requested_repaint`
/// counts it too.
pub fn draws_on<S>(harness: &Harness<'_, S>) -> bool {
    let window = &harness.output().viewport_output[&egui::ViewportId::ROOT];
    window.repaint_delay < Duration::from_secs(1)
}

/// Steps until the app no longer draws frame after frame.
pub fn wait_until_still(harness: &mut Harness<'_, Launcher>) {
    wait_for(harness, "the app to stop repainting", |h| !draws_on(h));
}

/// Steps until nothing is labelled `label`.
pub fn gone(harness: &mut Harness<'_, Launcher>, label: &str) {
    wait_for(harness, "it to go", |h| h.query_by_label(label).is_none());
}

/// Steps until `done`, which may reach into the app ([`Launcher::app`]).
pub fn wait_until<'h>(
    harness: &mut Harness<'h, Launcher>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'h, Launcher>) -> bool,
) {
    step_until(harness, |h| {
        if done(h) {
            Ok(())
        } else {
            Err(what.to_owned())
        }
    });
}

/// Steps until the app shows `path`.
pub fn wait_for_path(harness: &mut Harness<'_, Launcher>, path: &str) {
    wait_until(harness, path, |h| {
        h.state_mut()
            .app()
            .is_some_and(|app| app.nav().route().path() == path)
    });
}

/// Every node with what it says and where it lies, as one number.
fn fingerprint(harness: &Harness<'_, Launcher>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for node in harness.query_all(By::new()) {
        let node = node.accesskit_node();
        node.locate().0.hash(&mut hasher);
        format!("{:?}", node.data()).hash(&mut hasher);
    }
    hasher.finish()
}

/// Steps until the app has nothing on its way: no request at the stand-in
/// API, none in the client, no image loading, and the accessibility tree
/// the same for a few frames. A click aimed before then can land where a
/// node lay before an answer moved it.
pub fn wait_until_idle(harness: &mut Harness<'_, Launcher>) {
    let mut last = None;
    let mut still = 0;
    step_until(harness, |h| {
        let print = fingerprint(h);
        let answering = answering();
        let busy = pending(h);
        // Frames count as still only once nothing is on its way: an answer
        // that just came in changes the tree on a later frame.
        still = if answering == 0 && !busy && last.replace(print) == Some(print) {
            still + 1
        } else {
            last = Some(print);
            0
        };
        if answering > 0 {
            Err(format!(
                "the app to settle: {answering} requests at the stand-in API"
            ))
        } else if busy {
            Err("the app to settle: the client is busy or has a timer set".into())
        } else if still < STILL_FRAMES {
            Err("the app to settle: the tree keeps changing".into())
        } else {
            Ok(())
        }
    });
}

/// The node with accesskit id `id`.
fn node_by_id<'a>(
    harness: &'a Harness<'_, Launcher>,
    id: egui::accesskit::NodeId,
) -> Option<egui_kittest::Node<'a>> {
    harness
        .query_all(By::new())
        .find(|n| n.accesskit_node().locate().0 == id)
}

/// The node and the nodes it lies in, innermost first.
fn with_ancestors(node: &egui_kittest::Node<'_>) -> Vec<egui::accesskit::NodeId> {
    let mut ids = vec![node.accesskit_node().locate().0];
    let mut up = node.accesskit_node().parent();
    while let Some(parent) = up {
        ids.push(parent.locate().0);
        up = parent.parent();
    }
    ids
}

/// Clicks the node `pick` names, once the app is idle ([`wait_until_idle`]),
/// as [`click_now`] does.
pub fn click_node(
    harness: &mut Harness<'_, Launcher>,
    what: &str,
    pick: impl Fn(&Harness<'_, Launcher>) -> Option<egui::accesskit::NodeId>,
) {
    wait_until_idle(harness);
    click_now(harness, what, pick);
}

/// Clicks the node `pick` names without waiting for the app, once it lies
/// still: for a test whose point is a click while a request is on its way,
/// or before the app's own retry. The pointer goes
/// there first, and egui's own hit test must name that node, one it lies
/// in or one in it (for a disabled node: one around it) before the button
/// goes down; a click that would land elsewhere fails at once, with the
/// node's rectangle.
pub fn click_now(
    harness: &mut Harness<'_, Launcher>,
    what: &str,
    pick: impl Fn(&Harness<'_, Launcher>) -> Option<egui::accesskit::NodeId>,
) {
    // Where it lay a frame before: an answer that just came in may still
    // move it.
    let mut last = None;
    step_until(harness, |h| {
        let Some(place) = pick(h).and_then(|id| node_by_id(h, id)).map(|n| n.rect()) else {
            let labels: Vec<String> = h
                .query_all(By::new())
                .filter_map(|n| n.accesskit_node().label())
                .collect();
            return Err(format!("{what} to click; the labels: {labels:?}"));
        };
        if last.replace(place) == Some(place) {
            Ok(())
        } else {
            Err(format!("{what} to lie still"))
        }
    });
    let id = pick(harness).expect("the picked node");
    let rect = node_by_id(harness, id).expect("the picked node").rect();
    let window = harness.ctx.content_rect();
    assert!(
        window.contains(rect.center()),
        "{what} at {rect:?} lies outside the window {window:?}"
    );
    harness.hover_at(rect.center());
    // egui gives a press to what its hit test found for the pointer, from
    // the frame before. Read that hit in a frame whose tree is the one of
    // the frame before it, so it comes from the widgets the press meets.
    // (After the press it cannot be read: a click that closes a menu runs a
    // second pass without the press.)
    let mut last = None;
    step_until(harness, |h| {
        let print = fingerprint(h);
        if last.replace(print) == Some(print) {
            Ok(())
        } else {
            Err(format!("{what} to lie still under the pointer"))
        }
    });
    let node = node_by_id(harness, id)
        .unwrap_or_else(|| panic!("{what} at {rect:?} went away under the pointer"));
    assert_eq!(node.rect(), rect, "{what} moved under the pointer");
    let around = with_ancestors(&node);
    let disabled = node.accesskit_node().is_disabled();
    // Whether the node takes a click itself.
    let clickable = harness.ctx.viewport(|v| {
        v.prev_pass.widgets.layers().any(|(_, widgets)| {
            widgets
                .iter()
                .any(|w| w.id.accesskit_id() == id && w.sense.senses_click())
        })
    });
    let hit = harness
        .ctx
        .viewport(|v| v.hits.click.map(|w| w.id.accesskit_id()));
    let hit_node = hit.and_then(|hit| node_by_id(harness, hit));
    // The node or one in it; one it lies in only when the node takes no
    // click itself (a label in a row); for a disabled node, which takes
    // none, what lies around it (a dialog's backdrop), not a neighbour.
    let lands = hit == Some(id)
        || hit_node.is_some_and(|n| with_ancestors(&n)[1..].contains(&id))
        || (!clickable && hit.is_some_and(|hit| around.contains(&hit)))
        || (disabled && hit_node.is_some_and(|n| n.rect().contains_rect(rect)));
    if !lands {
        let other = hit_node.map(|n| format!("{:?} at {:?}", n.accesskit_node().label(), n.rect()));
        panic!(
            "a click on {what} at {rect:?} would land on {}",
            other.unwrap_or_else(|| format!("{hit:?}"))
        );
    }
    node.click();
    harness.step();
}

/// Presses and lets go of the primary button at `pos`, as a mouse does:
/// for what reads the pointer itself, a double click (two of these in a
/// row; the harness' clock moves a frame per step) or a target without a
/// node. The pointer goes there a frame before, since egui gives a press to
/// what its hit test found then.
pub fn press_at<S>(harness: &mut Harness<'_, S>, pos: egui::Pos2) {
    mouse_at(harness, pos, egui::PointerButton::Primary);
}

/// [`press_at`] with the right button, and the frames its menu needs.
pub fn right_click_at<S>(harness: &mut Harness<'_, S>, pos: egui::Pos2) {
    mouse_at(harness, pos, egui::PointerButton::Secondary);
    harness.run_steps(2);
}

fn mouse_at<S>(harness: &mut Harness<'_, S>, pos: egui::Pos2, button: egui::PointerButton) {
    harness.hover_at(pos);
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
}

/// A file dropped on the window, which no test may read on the UI thread.
#[derive(Debug)]
pub struct Dropped(pub std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("read on the UI thread")
    }
}

/// The accesskit id of `node`, for a [`click_node`] pick.
pub fn id_of(node: egui_kittest::Node<'_>) -> egui::accesskit::NodeId {
    node.accesskit_node().locate().0
}

/// Clicks the one node labelled `label` ([`click_node`]).
pub fn click(harness: &mut Harness<'_, Launcher>, label: &str) {
    click_node(harness, label, |h| {
        let mut all = h.query_all_by_label(label);
        let one = all.next()?;
        assert!(all.next().is_none(), "more than one node labelled {label}");
        Some(one.accesskit_node().locate().0)
    });
}

/// Clicks a link of a settings page's section bar. The bar scrolls sideways
/// where its links do not fit; the keyboard focus brings the link into view.
pub fn click_section(harness: &mut Harness<'_, Launcher>, label: &str) {
    harness
        .get_by_role_and_label(egui::accesskit::Role::Link, label)
        .focus();
    harness.run_steps(2);
    click_role(harness, egui::accesskit::Role::Link, label);
}

/// Clicks the one node with `role` and `label` ([`click_node`]).
pub fn click_role(harness: &mut Harness<'_, Launcher>, role: egui::accesskit::Role, label: &str) {
    click_node(harness, label, |h| {
        h.query_by_role_and_label(role, label)
            .map(|n| n.accesskit_node().locate().0)
    });
}

/// Steps until a node labelled `label` is in the tree and lies where it
/// lay a frame before: a node that only just showed may still move (the
/// auth pages centre their column by the height of the pass before,
/// GEL-78). A click needs more than that and waits for itself ([`click`]).
pub fn wait_for_label(harness: &mut Harness<'_, Launcher>, label: &str) {
    let last = std::cell::Cell::new(None);
    wait_for(harness, label, |h| {
        let place = h
            .query_by_label(label)
            .map(|node| node.accesskit_node().bounding_box());
        place.is_some() && last.replace(place) == place
    });
}

/// Steps until a node whose label contains `text` is in the tree.
pub fn wait_for_text(harness: &mut Harness<'_, Launcher>, text: &str) {
    wait_for(harness, text, |h| h.query_by_label_contains(text).is_some());
}

/// [`click_role`] without waiting for the app ([`click_now`]).
pub fn click_role_now(
    harness: &mut Harness<'_, Launcher>,
    role: egui::accesskit::Role,
    label: &str,
) {
    click_now(harness, label, |h| {
        h.query_by_role_and_label(role, label).map(id_of)
    });
}

/// Clicks the last node with `role` and `label`: a dialog's button over
/// the page's of the same name ([`click_node`]).
pub fn click_last(harness: &mut Harness<'_, Launcher>, role: egui::accesskit::Role, label: &str) {
    click_node(harness, label, |h| {
        h.query_all_by_label(label)
            .rfind(|n| n.accesskit_node().role() == role)
            .map(id_of)
    });
}

/// Whether the last button `label`, a dialog's over the page's, can be
/// pressed (GEL-918: not before its required fields are filled).
pub fn pressable(harness: &Harness<'_, Launcher>, label: &str) -> bool {
    let button = harness
        .query_all_by_label(label)
        .rfind(|n| n.accesskit_node().role() == egui::accesskit::Role::Button);
    let button = button.unwrap_or_else(|| panic!("no button {label:?}"));
    !button.accesskit_node().is_disabled()
}

/// Clicks the one "Speichern" of a server's settings that has something to
/// save: each form there has its own.
pub fn click_save(harness: &mut Harness<'_, Launcher>) {
    click_node(harness, "the save", |h| {
        h.query_all_by_role_and_label(egui::accesskit::Role::Button, "Speichern")
            .find(|n| !n.accesskit_node().is_disabled())
            .map(id_of)
    });
}

/// The user panel's avatar button, which opens the account popover: the
/// lowest button named after `name` (an unread feedback reply adds to its
/// name).
pub fn account_button<'a>(
    harness: &'a Harness<'_, Launcher>,
    name: &str,
) -> Option<egui_kittest::Node<'a>> {
    harness
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l == name || l.starts_with(&format!("{name}, ")))
        })
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
}

/// Opens the account's menu from `name`'s avatar, once it is drawn.
pub fn open_account(harness: &mut Harness<'_, Launcher>, name: &str) {
    wait_for(harness, "the user panel", |h| {
        account_button(h, name).is_some()
    });
    click_node(harness, "the avatar", |h| {
        account_button(h, name).map(|n| n.accesskit_node().locate().0)
    });
    wait_for_label(harness, "Anwesenheit");
}

/// Chooses from the open menu: every label but the last opens its submenu
/// or unfolds.
pub fn choose(harness: &mut Harness<'_, Launcher>, path: &[&str]) {
    use egui::accesskit::Role::{MenuItem, MenuItemCheckBox, MenuItemRadio};
    for label in path {
        click_node(harness, label, |h| {
            [MenuItem, MenuItemCheckBox, MenuItemRadio]
                .into_iter()
                .find_map(|role| {
                    h.query_by_role_and_label(role, label)
                        .map(|n| n.accesskit_node().locate().0)
                })
        });
        harness.run_steps(3);
    }
}

/// Two answers without content on one connection stay apart: the first
/// sends no body that the second would start with ("invalid HTTP version
/// parsed" when "Alle aktiven Einladungslinks widerrufen" revoked two links
/// in a row, GEL-121).
#[test]
fn a_204_leaves_the_connection_clean_for_the_next_answer() {
    let api = FakeApi::start(true, |method, _, _| {
        (method == "DELETE").then(|| Reply::status(204, Value::Null))
    });
    let mut stream = TcpStream::connect(api.origin.trim_start_matches("http://")).expect("connect");
    let request = "DELETE /api/invites/abc123 HTTP/1.1\r\nhost: x\r\ncontent-length: 0\r\n\r\n";
    stream
        .write_all(request.repeat(2).as_bytes())
        .expect("send");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let mut read = Vec::new();
    let mut chunk = [0; 512];
    while read.windows(4).filter(|w| w == b"\r\n\r\n").count() < 2 {
        let n = stream.read(&mut chunk).expect("answer");
        assert!(n > 0, "closed after {:?}", String::from_utf8_lossy(&read));
        read.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&read);
    let answers: Vec<&str> = text.split("\r\n\r\n").collect();
    assert!(answers[1].starts_with("HTTP/1.1 204"), "{text:?}");
    assert!(text.contains("content-length: 0\r\n"), "{text:?}");
}

/// Kept in TIME_WAIT, the ports of two test runs side by side use up a Mac's
/// 16,384 (GEL-731).
#[test]
fn a_closed_connection_leaves_its_port_free() {
    use std::net::Shutdown;
    let api = FakeApi::start(true, |_, _, _| None);
    let free = || {
        let mut stream =
            TcpStream::connect(api.origin.trim_start_matches("http://")).expect("connect");
        let port = stream.local_addr().expect("addr");
        stream.shutdown(Shutdown::Write).expect("close");
        // Waits for the stand-in to close too; a reset fails this read.
        let _ = stream.read(&mut [0]);
        drop(stream);
        // Not `TcpListener::bind`: it takes a port in TIME_WAIT as well.
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None);
        socket.expect("socket").bind(&port.into()).is_ok()
    };
    // A test beside this one may take a freed port at once, but not each of
    // them; TIME_WAIT would hold them all.
    assert!(
        (0..20).any(|_| free()),
        "no closed connection's port is free"
    );
}

/// Frames pushed to a socket that ended before it sent them are no longer
/// waited for: idle would otherwise never come again.
#[test]
fn frames_left_on_an_ended_socket_are_not_waited_for() {
    let gateway = Gateway::default();
    let (tx, rx) = std::sync::mpsc::channel();
    gateway.sockets.lock().push(tx);
    gateway.push(json!({"op": "h"}));
    gateway.push(json!({"op": "h"}));
    assert_eq!(gateway.queued.load(Ordering::SeqCst), 2);
    drop(Outbox {
        gateway: &gateway,
        rx: Some(rx),
    });
    assert_eq!(gateway.queued.load(Ordering::SeqCst), 0);
    // A push after the socket ended is not counted either.
    gateway.push(json!({"op": "h"}));
    assert_eq!(gateway.queued.load(Ordering::SeqCst), 0);
}

/// A frame pushed before the app's socket is open arrives once it is
/// (GEL-677).
#[test]
fn a_frame_pushed_before_the_socket_opens_arrives() {
    let api = FakeApi::with_gateway(true, |_, _, _| None);
    let frame = json!({"op": "sig", "t": "r", "s": HOME, "snap": []});
    api.gateway.push(frame.clone());
    let host = api.origin.trim_start_matches("http://");
    let stream = TcpStream::connect(host).expect("connect");
    let (mut socket, _) =
        tungstenite::client(format!("ws://{host}/ws"), stream).expect("the upgrade");
    let first = socket.read().expect("a frame");
    assert_eq!(
        serde_json::from_str::<Value>(first.to_text().expect("text")).expect("json"),
        frame
    );
}

/// Two tests that each make and drop devices, side by side in one process
/// as under plain `cargo test`. When the last instance goes, the Vulkan
/// loader lets go of the drivers and loads them again for the next. With
/// NVIDIA's driver installed, the two threads made it crash the binary
/// every time (GEL-426: 30 runs of 30) until [`gpu`] made one at a time.
/// It can only fail where that driver is installed: CI's runners have
/// lavapipe alone, so a green CI says nothing about this race.
#[test]
fn devices_made_and_dropped_on_two_threads_do_not_crash() {
    let threads: Vec<_> = (0..2)
        .map(|_| {
            std::thread::spawn(|| {
                for _ in 0..10 {
                    drop(gpu());
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("devices");
    }
}
