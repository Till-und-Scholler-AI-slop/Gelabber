//! The `/ws` gateway as web/src/ws/client.ts runs it: the session cookie on
//! the upgrade (no `Origin`, which backend/api/src/gateway/mod.rs lets
//! through), topic subscriptions with resume cursors, heartbeats both ways,
//! a receive watchdog and the web's reconnect backoff.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use parking_lot::Mutex;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use uuid::Uuid;

use crate::http::Http;
use crate::models::{ClientFrame, EventFrame, ServerFrame, Topic};

/// What the interface shows about the socket (`client.ts` `GatewayStatus`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GatewayStatus {
    #[default]
    Idle,
    /// Only the very first connect after sign-in.
    Connecting,
    Open,
    /// Every drop, at once, until the next open.
    Reconnecting,
}

/// Timers of the web client (`DEFAULT_*_MS`), matching the server's
/// `API_WS_HEARTBEAT_MS`/`API_WS_DEAD_MS` defaults; the reconnect cap is
/// higher than the web's 2 s, so a server that keeps failing is not hit
/// every 2 s by every client.
#[derive(Clone, Copy, Debug)]
pub struct GatewayConfig {
    pub heartbeat: Duration,
    pub dead: Duration,
    pub retry: Duration,
    pub max_retry: Duration,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            heartbeat: Duration::from_millis(15_000),
            dead: Duration::from_millis(30_000),
            retry: Duration::from_millis(200),
            max_retry: Duration::from_millis(10_000),
        }
    }
}

/// After a refused upgrade (403, 404, a certificate) the next try waits
/// this long, not the reconnect backoff: retrying at once will not help.
pub const REFUSED_RETRY: Duration = Duration::from_secs(60);

/// After a close for the account's socket limit ([`TOO_MANY_CONNECTIONS`])
/// the next try waits this long, or until the app comes to the front.
pub const LIMITED_RETRY: Duration = Duration::from_secs(30);

/// What the socket reports to its owner, in arrival order.
#[derive(Clone, Debug)]
pub enum GatewayEvent {
    Status(GatewayStatus),
    /// Opened and resubscribed: recover what may have been missed.
    Ready,
    /// A sequenced chat event, delivered once (duplicates are dropped).
    Event(EventFrame),
    /// Resume was impossible for this topic: refetch it over REST.
    Gap(Topic),
    /// The server lost its event stream: rediscover everything.
    Resync,
    /// The server or TLS turned the upgrade down (not a network error):
    /// why, until the next open (`None`). Retried only slowly meanwhile.
    Refused(Option<String>),
    /// The server closed the socket because the session ended (close code
    /// [`SESSION_ENDED`]), with why: `expired`, `signed_out`, … (GEL-83).
    /// The socket reconnects; the 401 that follows signs the client out.
    SessionEnded(String),
    /// Every other frame: `sig`, `p`, `y`, `err`, `ns`, `rd`, `dm`.
    Frame(ServerFrame),
}

/// The close code that says the session ended
/// (`docs/native/protocol-gateway.md` §1.5).
pub const SESSION_ENDED: u16 = 4401;

/// The close code that says the account has too many sockets open (GEL-541):
/// the server closes every socket over the account's limit with it.
pub const TOO_MANY_CONNECTIONS: u16 = 4429;

/// What [`GatewayEvent::Refused`] says after a [`TOO_MANY_CONNECTIONS`] close.
pub const TOO_MANY_CONNECTIONS_REASON: &str = "too_many_connections";

pub type Handler = Arc<dyn Fn(GatewayEvent) + Send + Sync>;

/// A gap's REST recovery, completed with [`Gateway::complete_gap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GapRecovery {
    pub topic: Topic,
    pub version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub ep: Option<Uuid>,
    pub n: u64,
}

#[derive(Clone, Debug)]
struct PendingGap {
    topic: Topic,
    version: u64,
    ep: Option<Uuid>,
    cursor: Option<u64>,
    head_known: bool,
    reconciled: bool,
}

/// Resume cursors and pending gaps per topic, with the web's rules
/// (`client.ts` `onFrame`, `markGap`, `finishGap`). Pure, so it is tested
/// without a socket.
#[derive(Debug, Default)]
pub struct Cursors {
    cursors: HashMap<String, Cursor>,
    gaps: HashMap<String, PendingGap>,
    version: u64,
}

impl Cursors {
    pub fn cursor(&self, topic: &Topic) -> Option<Cursor> {
        self.cursors.get(&topic.key()).copied()
    }

    /// Subscribe frame, with the resume cursor when one is known.
    pub fn subscribe_frame(&self, topic: &Topic) -> ClientFrame {
        let cursor = self.cursor(topic);
        ClientFrame::Subscribe {
            s: topic.s,
            c: topic.c,
            n: cursor.map(|c| c.n),
            ep: cursor.and_then(|c| c.ep),
        }
    }

    fn current_ep(&self, key: &str) -> Option<Option<Uuid>> {
        self.gaps
            .get(key)
            .map(|g| g.ep)
            .or_else(|| self.cursors.get(key).map(|c| c.ep))
    }

    pub fn mark_gap(&mut self, topic: Topic, ep: Option<Uuid>, head_known: bool) {
        let key = topic.key();
        let previous = self.gaps.get(&key);
        let current = self.cursors.get(&key);
        let old_ep = previous.and_then(|g| g.ep).or(current.and_then(|c| c.ep));
        let cursor = if ep.is_some() && ep != old_ep {
            None
        } else {
            previous.and_then(|g| g.cursor).or(current.map(|c| c.n))
        };
        self.version += 1;
        self.gaps.insert(
            key,
            PendingGap {
                topic,
                version: self.version,
                ep: ep.or(old_ep),
                cursor,
                head_known,
                reconciled: false,
            },
        );
    }

    fn finish_gap(&mut self, key: &str) {
        let Some(gap) = self.gaps.get(key) else {
            return;
        };
        if !gap.reconciled || !gap.head_known {
            return;
        }
        let Some(n) = gap.cursor else {
            return;
        };
        let ep = gap.ep;
        self.cursors.insert(key.to_owned(), Cursor { ep, n });
        self.gaps.remove(key);
    }

    /// `ok`: the head after a subscribe.
    pub fn on_ok(&mut self, topic: Topic, n: u64, ep: Option<Uuid>) -> bool {
        let key = topic.key();
        let mut gap_marked = false;
        if let (Some(ep), Some(current)) = (ep, self.current_ep(&key))
            && current != Some(ep)
        {
            self.mark_gap(topic, Some(ep), false);
            gap_marked = true;
        }
        if let Some(gap) = self.gaps.get_mut(&key) {
            gap.ep = ep.or(gap.ep);
            gap.cursor = Some(gap.cursor.unwrap_or(0).max(n));
            gap.head_known = true;
            self.finish_gap(&key);
            return gap_marked;
        }
        let old = self.cursors.get(&key).copied();
        let take = match old {
            None => true,
            Some(old) => n > old.n || (ep.is_some() && old.ep.is_none()),
        };
        if take {
            self.cursors.insert(
                key,
                Cursor {
                    ep: ep.or(old.and_then(|o| o.ep)),
                    n,
                },
            );
        }
        gap_marked
    }

    /// `e`: returns (accept, gap marked). Only accepted events are applied.
    pub fn on_event(&mut self, topic: Topic, n: u64, ep: Option<Uuid>) -> (bool, bool) {
        let key = topic.key();
        let mut gap_marked = false;
        if let (Some(ep), Some(current)) = (ep, self.current_ep(&key))
            && current != Some(ep)
        {
            self.mark_gap(topic, Some(ep), true);
            gap_marked = true;
        }
        let cursor_ep = self.cursors.get(&key).and_then(|c| c.ep);
        let new_epoch = ep.is_some() && ep != cursor_ep;
        if let Some(gap) = self.gaps.get_mut(&key) {
            let (accept, cursor) = if new_epoch && gap.cursor.is_none() {
                (true, n)
            } else {
                next_cursor(gap.cursor, n)
            };
            gap.cursor = Some(cursor);
            gap.ep = ep.or(gap.ep);
            gap.head_known = true;
            self.finish_gap(&key);
            return (accept, gap_marked);
        }
        let old = self.cursors.get(&key).copied();
        let (accept, cursor) = next_cursor(old.map(|c| c.n), n);
        self.cursors.insert(
            key,
            Cursor {
                ep: ep.or(old.and_then(|o| o.ep)),
                n: cursor,
            },
        );
        (accept, gap_marked)
    }

    /// `gap`: the announced head may be below our cursor, so it is unknown.
    pub fn on_gap(&mut self, topic: Topic, ep: Option<Uuid>) {
        self.mark_gap(topic, ep, false);
        if let Some(gap) = self.gaps.get_mut(&topic.key()) {
            gap.cursor = None;
        }
    }

    pub fn gap_recoveries(&self) -> Vec<GapRecovery> {
        let mut out: Vec<GapRecovery> = self
            .gaps
            .values()
            .filter(|g| !g.reconciled)
            .map(|g| GapRecovery {
                topic: g.topic,
                version: g.version,
            })
            .collect();
        out.sort_by_key(|g| g.version);
        out
    }

    /// REST has the topic again; the gap's head becomes the cursor once known.
    pub fn complete_gap(&mut self, recovery: GapRecovery) {
        let key = recovery.topic.key();
        if let Some(gap) = self.gaps.get_mut(&key)
            && gap.version == recovery.version
        {
            gap.reconciled = true;
            self.finish_gap(&key);
        }
    }

    pub fn forget(&mut self, topic: &Topic) {
        let key = topic.key();
        self.cursors.remove(&key);
        self.gaps.remove(&key);
    }

    pub fn clear(&mut self) {
        self.cursors.clear();
        self.gaps.clear();
    }
}

/// The web's `nextCursor`: keep the highest seq, drop what was applied.
fn next_cursor(current: Option<u64>, incoming: u64) -> (bool, u64) {
    match current {
        Some(current) if incoming <= current => (false, current),
        _ => (true, incoming),
    }
}

/// Reconnect delay of attempt `k` (`client.ts` `scheduleReconnect`):
/// 0 for the first drop, then `min(max, retry·2^(k-1))` with 50–100 % jitter.
pub fn backoff(config: &GatewayConfig, attempt: u32, jitter: f64) -> Duration {
    if attempt == 0 {
        return Duration::ZERO;
    }
    let base = config
        .retry
        .saturating_mul(1u32 << (attempt - 1).min(16))
        .min(config.max_retry);
    base.mul_f64(0.5 + jitter.clamp(0.0, 1.0) * 0.5)
}

/// A uniform number in `[0, 1)` without a random crate.
pub(crate) fn jitter() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}

enum Command {
    SetTopics(Vec<Topic>),
    Forget(Topic),
    Send(ClientFrame),
    Focus(FocusClaim),
    Stop,
}

/// What the app says with its focus frame (#243, GEL-125): in front or not,
/// the conversation it shows there, and whether it shows system
/// notifications itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FocusClaim {
    pub on: bool,
    pub channel: Option<Uuid>,
    pub notifies: bool,
}

impl FocusClaim {
    /// The frame; the conversation only while in front.
    pub fn frame(&self) -> ClientFrame {
        ClientFrame::Focus {
            on: self.on,
            c: self.channel.filter(|_| self.on),
            n: self.notifies,
        }
    }

    /// Whether the server must hear it on a new socket: one in the
    /// background without notifications is what a new socket assumes.
    pub fn says_anything(&self) -> bool {
        self.on || self.notifies
    }
}

struct Shared {
    cursors: Mutex<Cursors>,
    status: Mutex<GatewayStatus>,
    desired: Mutex<BTreeMap<String, Topic>>,
}

/// Handle to the running socket task; cheap to clone. Dropping every handle
/// does not stop it, [`Gateway::stop`] does.
#[derive(Clone)]
pub struct Gateway {
    tx: mpsc::UnboundedSender<Command>,
    shared: Arc<Shared>,
}

impl Gateway {
    /// Starts connecting on `runtime`; `handler` receives every event.
    pub fn start(
        runtime: &tokio::runtime::Handle,
        http: Http,
        config: GatewayConfig,
        handler: Handler,
    ) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            cursors: Mutex::new(Cursors::default()),
            status: Mutex::new(GatewayStatus::Idle),
            desired: Mutex::new(BTreeMap::new()),
        });
        let task = Task {
            http,
            config,
            handler,
            shared: shared.clone(),
            rx,
            focus: FocusClaim::default(),
            refused: false,
            limited: false,
        };
        runtime.spawn(task.run());
        Self { tx, shared }
    }

    pub fn status(&self) -> GatewayStatus {
        *self.shared.status.lock()
    }

    /// Replaces the subscribed set; only the difference goes on the wire.
    pub fn set_topics(&self, topics: Vec<Topic>) {
        let _ = self.tx.send(Command::SetTopics(topics));
    }

    /// Drops a topic the server refused and forgets its cursor.
    pub fn forget_topic(&self, topic: Topic) {
        self.shared.cursors.lock().forget(&topic);
        // Not as a whole set: a newer one may still be queued (GEL-825).
        let _ = self.tx.send(Command::Forget(topic));
    }

    /// Sent only while open; the web drops frames on a closed socket too.
    pub fn send(&self, frame: ClientFrame) {
        let _ = self.tx.send(Command::Send(frame));
    }

    /// The app is in front (focused and active): no Web Push meanwhile;
    /// with what it shows and whether it notifies (GEL-125).
    pub fn set_focus(&self, claim: FocusClaim) {
        let _ = self.tx.send(Command::Focus(claim));
    }

    pub fn gap_recoveries(&self) -> Vec<GapRecovery> {
        self.shared.cursors.lock().gap_recoveries()
    }

    pub fn complete_gap(&self, recovery: GapRecovery) {
        self.shared.cursors.lock().complete_gap(recovery);
    }

    pub fn cursor(&self, topic: &Topic) -> Option<Cursor> {
        self.shared.cursors.lock().cursor(topic)
    }

    /// Closes the socket for good (sign-out).
    pub fn stop(&self) {
        let _ = self.tx.send(Command::Stop);
    }
}

struct Task {
    http: Http,
    config: GatewayConfig,
    handler: Handler,
    shared: Arc<Shared>,
    rx: mpsc::UnboundedReceiver<Command>,
    focus: FocusClaim,
    /// The last try was turned down: the next open says it is over.
    refused: bool,
    /// The last socket was closed for the account's socket limit and none
    /// has heard from the server since: the server accepts such a socket
    /// and closes it at once, so one counts as open only on its first frame.
    limited: bool,
}

enum Closed {
    Dropped,
    Stopped,
    /// Closed with [`TOO_MANY_CONNECTIONS`].
    Limited,
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

impl Task {
    fn set_status(&self, status: GatewayStatus) {
        let changed = {
            let mut current = self.shared.status.lock();
            let changed = *current != status;
            *current = status;
            changed
        };
        if changed {
            (self.handler)(GatewayEvent::Status(status));
        }
    }

    /// The socket counts as a connection: open, no longer turned down.
    fn open(&mut self) {
        self.limited = false;
        if std::mem::take(&mut self.refused) {
            (self.handler)(GatewayEvent::Refused(None));
        }
        self.set_status(GatewayStatus::Open);
    }

    fn refuse(&mut self, reason: String) {
        self.refused = true;
        (self.handler)(GatewayEvent::Refused(Some(reason)));
    }

    async fn run(mut self) {
        let mut attempt: u32 = 0;
        let mut first = true;
        loop {
            self.set_status(if first {
                GatewayStatus::Connecting
            } else {
                GatewayStatus::Reconnecting
            });
            first = false;
            // A turned-down try waits this long instead of the backoff.
            let mut slow = None;
            match self.connect().await {
                Err(Closed::Stopped) => break,
                Err(_) => {}
                Ok(Ok(socket)) => {
                    let opened = Instant::now();
                    let closed = self.serve(socket).await;
                    // Only a socket that stayed up resets the backoff: one
                    // the server drops soon after it opens is a failed
                    // connect, even after an `ok` (the next subscribe's
                    // write can fail and close it), as in client.ts.
                    if opened.elapsed() >= self.config.heartbeat {
                        attempt = 0;
                    }
                    match closed {
                        Closed::Stopped => break,
                        Closed::Dropped => {}
                        Closed::Limited => {
                            tracing::warn!("gateway socket closed: too many connections");
                            self.limited = true;
                            self.refuse(TOO_MANY_CONNECTIONS_REASON.into());
                            slow = Some(LIMITED_RETRY);
                        }
                    }
                }
                Ok(Err(Failure::Network)) => {}
                Ok(Err(failure)) => {
                    tracing::warn!(?failure, "gateway upgrade refused");
                    if let Failure::UpdateRequired = failure {
                        // The server no longer supports this app: as a 426 on REST.
                        self.http.report_update_required();
                    }
                    self.refuse(failure.reason());
                    slow = Some(REFUSED_RETRY);
                }
            }
            self.set_status(GatewayStatus::Reconnecting);
            let delay = match slow {
                Some(slow) => slow.mul_f64(0.5 + jitter() * 0.5),
                None => backoff(&self.config, attempt, jitter()),
            };
            attempt = attempt.saturating_add(1);
            if !self.wait(delay).await {
                break;
            }
        }
        self.set_status(GatewayStatus::Idle);
    }

    /// Connects while still taking commands, so a sign-out during a slow
    /// handshake never opens a socket afterwards. `Err(Stopped)` when stopped.
    async fn connect(&mut self) -> Result<Result<Socket, Failure>, Closed> {
        let connecting = connect(self.http.clone());
        tokio::pin!(connecting);
        loop {
            tokio::select! {
                socket = &mut connecting => return Ok(socket),
                command = self.rx.recv() => match command {
                    None | Some(Command::Stop) => return Err(Closed::Stopped),
                    Some(Command::SetTopics(topics)) => {
                        self.diff_topics(topics);
                    }
                    Some(Command::Forget(topic)) => {
                        self.forget_topic(topic);
                    }
                    Some(Command::Focus(claim)) => self.focus = claim,
                    Some(Command::Send(_)) => {}
                },
            }
        }
    }

    /// Waits out a reconnect delay while still taking topic and focus
    /// changes; false when stopped. Over the socket limit, the app coming
    /// to the front cuts it short: a window may have closed meanwhile.
    async fn wait(&mut self, delay: Duration) -> bool {
        let sleep = tokio::time::sleep(delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => return true,
                command = self.rx.recv() => match command {
                    None | Some(Command::Stop) => return false,
                    Some(Command::SetTopics(topics)) => {
                        self.diff_topics(topics);
                    }
                    Some(Command::Forget(topic)) => {
                        self.forget_topic(topic);
                    }
                    Some(Command::Focus(claim)) => {
                        let front = claim.on && !self.focus.on;
                        self.focus = claim;
                        if front && self.limited {
                            return true;
                        }
                    }
                    Some(Command::Send(_)) => {}
                },
            }
        }
    }

    /// Takes one topic out of the set as it is now; returns the frame that
    /// ends its subscription.
    fn forget_topic(&self, topic: Topic) -> Vec<ClientFrame> {
        let gone = self.shared.desired.lock().remove(&topic.key());
        gone.map(|topic| ClientFrame::Unsubscribe {
            s: topic.s,
            c: topic.c,
        })
        .into_iter()
        .collect()
    }

    /// Stores the new set and returns the frames that change the socket's.
    fn diff_topics(&self, topics: Vec<Topic>) -> Vec<ClientFrame> {
        let mut next = BTreeMap::new();
        for topic in topics {
            next.entry(topic.key()).or_insert(topic);
        }
        let mut desired = self.shared.desired.lock();
        let cursors = self.shared.cursors.lock();
        let mut frames = Vec::new();
        for (key, topic) in desired.iter() {
            if !next.contains_key(key) {
                frames.push(ClientFrame::Unsubscribe {
                    s: topic.s,
                    c: topic.c,
                });
            }
        }
        for (key, topic) in next.iter() {
            if !desired.contains_key(key) {
                frames.push(cursors.subscribe_frame(topic));
            }
        }
        *desired = next;
        frames
    }

    async fn serve(&mut self, socket: Socket) -> Closed {
        let (mut sink, mut stream) = socket.split();
        // Over the socket limit the server accepts and closes at once: such
        // a socket is not open, nor ready, until the server says something.
        let mut pending = self.limited;
        if !pending {
            self.open();
        }
        let mut opening: Vec<ClientFrame> = {
            let desired = self.shared.desired.lock();
            let cursors = self.shared.cursors.lock();
            desired
                .values()
                .map(|t| cursors.subscribe_frame(t))
                .collect()
        };
        if self.focus.says_anything() {
            opening.push(self.focus.frame());
        }
        for frame in opening {
            if send(&mut sink, &frame).await.is_err() {
                return Closed::Dropped;
            }
        }
        if !pending {
            (self.handler)(GatewayEvent::Ready);
        }

        let mut last_server = Instant::now();
        let mut heartbeat = tokio::time::interval_at(
            tokio::time::Instant::now() + self.config.heartbeat,
            self.config.heartbeat,
        );
        let watch = self.config.heartbeat.min(Duration::from_secs(1));
        let mut watchdog = tokio::time::interval(watch);
        loop {
            tokio::select! {
                message = stream.next() => {
                    let message = match message {
                        Some(Ok(WsMessage::Close(frame))) => {
                            let Some(frame) = frame else { return Closed::Dropped };
                            match u16::from(frame.code) {
                                SESSION_ENDED => {
                                    (self.handler)(GatewayEvent::SessionEnded(frame.reason.to_string()));
                                }
                                TOO_MANY_CONNECTIONS => return Closed::Limited,
                                _ => {}
                            }
                            return Closed::Dropped;
                        }
                        None | Some(Err(_)) => return Closed::Dropped,
                        Some(Ok(message)) => message,
                    };
                    last_server = Instant::now();
                    if std::mem::take(&mut pending) {
                        self.open();
                        (self.handler)(GatewayEvent::Ready);
                    }
                    let WsMessage::Text(text) = message else { continue };
                    let frame = match serde_json::from_str::<ServerFrame>(text.as_str()) {
                        Ok(frame) => frame,
                        Err(error) => {
                            self.on_undecodable(text.as_str(), &error);
                            continue;
                        }
                    };
                    let replies = self.on_frame(frame);
                    for reply in replies {
                        if send(&mut sink, &reply).await.is_err() {
                            return Closed::Dropped;
                        }
                    }
                }
                _ = heartbeat.tick() => {
                    if send(&mut sink, &ClientFrame::Heartbeat).await.is_err() {
                        return Closed::Dropped;
                    }
                }
                _ = watchdog.tick() => {
                    if last_server.elapsed() >= self.config.dead {
                        let _ = sink.close().await;
                        return Closed::Dropped;
                    }
                }
                command = self.rx.recv() => {
                    let frames = match command {
                        None | Some(Command::Stop) => {
                            if self.focus.says_anything() {
                                let _ = send(&mut sink, &FocusClaim::default().frame()).await;
                            }
                            let _ = sink.close().await;
                            return Closed::Stopped;
                        }
                        Some(Command::SetTopics(topics)) => self.diff_topics(topics),
                        Some(Command::Forget(topic)) => self.forget_topic(topic),
                        Some(Command::Send(frame)) => vec![frame],
                        Some(Command::Focus(claim)) => {
                            let said = self.focus.frame();
                            self.focus = claim;
                            if claim.frame() == said {
                                Vec::new()
                            } else {
                                vec![claim.frame()]
                            }
                        }
                    };
                    for frame in frames {
                        if send(&mut sink, &frame).await.is_err() {
                            return Closed::Dropped;
                        }
                    }
                }
            }
        }
    }

    /// A frame this client cannot read: logged; a sequenced event's topic
    /// is recovered over REST as after a `gap`. Other frames (typing,
    /// presence, voice) are only skipped: a round each would be too many.
    fn on_undecodable(&self, text: &str, error: &serde_json::Error) {
        let topic = undecodable_topic(text);
        tracing::warn!(%error, ?topic, "gateway frame this client cannot read");
        if let Some(topic) = topic {
            self.shared.cursors.lock().on_gap(topic, None);
            (self.handler)(GatewayEvent::Gap(topic));
        }
    }

    /// Applies cursor rules and hands the frame on; returns frames to send.
    fn on_frame(&self, frame: ServerFrame) -> Vec<ClientFrame> {
        match frame {
            ServerFrame::Heartbeat => return vec![ClientFrame::Heartbeat],
            ServerFrame::Ok { s, c, n, ep, v } => {
                // A socket back after an upgrade learns of it here.
                if let Some(version) = v {
                    self.http.note_server_version(&version);
                }
                let topic = Topic { s, c };
                let gap = self.shared.cursors.lock().on_ok(topic, n, ep);
                if gap {
                    (self.handler)(GatewayEvent::Gap(topic));
                }
            }
            ServerFrame::Event(event) => {
                let topic = event.topic();
                let (accept, gap) = self
                    .shared
                    .cursors
                    .lock()
                    .on_event(topic, event.n, event.ep);
                if gap {
                    (self.handler)(GatewayEvent::Gap(topic));
                }
                if accept {
                    (self.handler)(GatewayEvent::Event(event));
                }
            }
            ServerFrame::Gap { s, ep, c } => {
                let topic = Topic { s, c };
                self.shared.cursors.lock().on_gap(topic, ep);
                (self.handler)(GatewayEvent::Gap(topic));
            }
            ServerFrame::Resync => {
                let frames: Vec<ClientFrame> = {
                    let desired = self.shared.desired.lock();
                    let mut cursors = self.shared.cursors.lock();
                    desired
                        .values()
                        .map(|topic| {
                            let ep = cursors.cursor(topic).and_then(|c| c.ep);
                            cursors.mark_gap(*topic, ep, false);
                            cursors.subscribe_frame(topic)
                        })
                        .collect()
                };
                (self.handler)(GatewayEvent::Resync);
                return frames;
            }
            ServerFrame::Unknown => {}
            other => (self.handler)(GatewayEvent::Frame(other)),
        }
        Vec::new()
    }
}

/// Why an upgrade did not open a socket.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// Offline, a timeout, a 5xx: the reconnect backoff.
    Network,
    /// 401: the session is over.
    Unauthenticated,
    /// 426: the server no longer supports this app's version.
    UpdateRequired,
    /// Another 4xx, or the certificate was not accepted.
    Refused(String),
}

impl Failure {
    fn of(error: &tokio_tungstenite::tungstenite::Error) -> Self {
        use tokio_tungstenite::tungstenite::Error;
        match error {
            Error::Http(response) => {
                let status = response.status();
                if status == 401 {
                    Self::Unauthenticated
                } else if status == 426 {
                    Self::UpdateRequired
                } else if status.is_client_error() && status != 408 && status != 429 {
                    Self::Refused(format!("HTTP {}", status.as_u16())) // i18n-ok
                } else {
                    Self::Network
                }
            }
            Error::Tls(error) => Self::Refused(format!("TLS: {error}")), // i18n-ok
            Error::Io(io) => match io.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()) {
                Some(error) => Self::Refused(format!("TLS: {error}")), // i18n-ok
                None => Self::Network,
            },
            _ => Self::Network,
        }
    }

    fn reason(&self) -> String {
        match self {
            Self::Network => "network".into(),
            Self::Unauthenticated => "HTTP 401".into(),
            Self::UpdateRequired => "HTTP 426".into(),
            Self::Refused(reason) => reason.clone(),
        }
    }
}

async fn connect(http: Http) -> Result<Socket, Failure> {
    let mut request = http
        // This app knows server events (GEL-280) and forums (GEL-272): without
        // that a v0.32 server sends none (remove in v0.34).
        .ws_url("/ws?knows=events,forums")
        .into_client_request()
        .map_err(|e| Failure::Refused(e.to_string()))?;
    let cookies = http.cookie_header();
    if let Some(cookie) = &cookies
        && let Ok(value) = cookie.parse()
    {
        request.headers_mut().insert("Cookie", value);
    }
    // As on REST: the server reads the app's version from it (GEL-419).
    request.headers_mut().insert(
        "User-Agent",
        tokio_tungstenite::tungstenite::http::HeaderValue::from_static(crate::http::USER_AGENT),
    );
    let connector =
        crate::http::ws_connector().map_err(|e| Failure::Refused(format!("TLS: {e}")))?; // i18n-ok
    let connect =
        tokio_tungstenite::connect_async_tls_with_config(request, None, false, Some(connector));
    match tokio::time::timeout(Duration::from_secs(10), connect).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(error)) => {
            tracing::debug!("gateway connect: {}", crate::http::ws_failure(&error));
            let failure = Failure::of(&error);
            if failure == Failure::Unauthenticated {
                // The session ended (sign-out elsewhere): as a 401 on REST,
                // for the session this upgrade was sent with.
                http.report_unauthenticated(crate::http::session_in(cookies.as_deref()));
            }
            Err(failure)
        }
        Err(_) => Err(Failure::Network),
    }
}

/// The topic of a sequenced event (`op: "e"`) read without its other
/// fields; `None` for every other frame.
fn undecodable_topic(text: &str) -> Option<Topic> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("op")?.as_str()? != "e" {
        return None;
    }
    let id = |key: &str| value.get(key)?.as_str()?.parse::<Uuid>().ok();
    Some(Topic {
        s: id("s")?,
        c: id("c"),
    })
}

async fn send<S>(sink: &mut S, frame: &ClientFrame) -> Result<(), ()>
where
    S: futures_util::Sink<WsMessage> + Unpin,
{
    let text = serde_json::to_string(frame).map_err(|_| ())?;
    sink.send(WsMessage::text(text)).await.map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ProfileUpdate, RemovalReason, SigKind};

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// The focus claim (GEL-125): the conversation goes only with a claim
    /// in front, and a new socket hears a claim in the background only
    /// when the app notifies.
    #[test]
    fn a_focus_claim_names_what_it_shows_only_in_front() {
        let c = Uuid::from_u128(5);
        let claim = |on, notifies| FocusClaim {
            on,
            channel: Some(c),
            notifies,
        };
        assert_eq!(
            serde_json::to_value(claim(true, false).frame()).unwrap(),
            serde_json::json!({"op":"f","on":true,"c":c})
        );
        assert_eq!(
            serde_json::to_value(claim(false, true).frame()).unwrap(),
            serde_json::json!({"op":"f","on":false,"n":true})
        );
        assert!(!claim(false, false).says_anything());
        assert!(claim(false, true).says_anything());
        let f: ServerFrame =
            serde_json::from_str(&format!(r#"{{"op":"nf","front":["{c}"],"native":true}}"#))
                .unwrap();
        assert_eq!(
            f,
            ServerFrame::Notifiers {
                front: vec![c],
                native: true
            }
        );
    }

    #[test]
    fn backoff_doubles_up_to_the_cap() {
        let c = GatewayConfig::default();
        assert_eq!(backoff(&c, 0, 0.7), Duration::ZERO);
        assert_eq!(backoff(&c, 1, 0.0), Duration::from_millis(100));
        assert_eq!(backoff(&c, 1, 1.0), Duration::from_millis(200));
        assert_eq!(backoff(&c, 3, 1.0), Duration::from_millis(800));
        assert_eq!(backoff(&c, 5, 1.0), Duration::from_millis(3200));
        assert_eq!(backoff(&c, 7, 1.0), Duration::from_millis(10_000));
        assert_eq!(backoff(&c, 40, 0.0), Duration::from_millis(5_000));
        let j = jitter();
        assert!((0.0..1.0).contains(&j));
    }

    #[test]
    fn events_dedupe_and_resume_cursor() {
        let mut c = Cursors::default();
        let t = Topic::channel(id(1), id(2));
        let ep = Some(id(9));
        assert!(!c.on_ok(t, 4, ep));
        assert_eq!(c.cursor(&t), Some(Cursor { ep, n: 4 }));
        assert_eq!(c.on_event(t, 5, ep), (true, false));
        assert_eq!(c.on_event(t, 5, ep), (false, false));
        assert_eq!(c.on_event(t, 3, ep), (false, false));
        assert_eq!(
            serde_json::to_value(c.subscribe_frame(&t)).unwrap(),
            serde_json::json!({"op":"s","s":id(1),"c":id(2),"n":5,"ep":id(9)})
        );
        let fresh = Topic::server(id(3));
        assert_eq!(
            serde_json::to_value(c.subscribe_frame(&fresh)).unwrap(),
            serde_json::json!({"op":"s","s":id(3)})
        );
    }

    #[test]
    fn gap_finishes_after_recovery_and_head() {
        let mut c = Cursors::default();
        let t = Topic::channel(id(1), id(2));
        c.on_ok(t, 10, Some(id(7)));
        // New epoch on resume: gap, then ok with the new head.
        c.on_gap(t, Some(id(8)));
        assert!(!c.on_ok(t, 3, Some(id(8))));
        // The old cursor stays until REST recovered.
        assert_eq!(c.cursor(&t).unwrap().n, 10);
        let recoveries = c.gap_recoveries();
        assert_eq!(recoveries.len(), 1);
        c.complete_gap(recoveries[0]);
        assert_eq!(
            c.cursor(&t),
            Some(Cursor {
                ep: Some(id(8)),
                n: 3
            })
        );
        assert!(c.gap_recoveries().is_empty());
    }

    #[test]
    fn live_epoch_change_accepts_and_marks_gap() {
        let mut c = Cursors::default();
        let t = Topic::dm(id(5));
        c.on_ok(t, 20, Some(id(1)));
        let (accept, gap) = c.on_event(t, 1, Some(id(2)));
        assert!(accept && gap);
        let rec = c.gap_recoveries();
        c.complete_gap(rec[0]);
        assert_eq!(
            c.cursor(&t),
            Some(Cursor {
                ep: Some(id(2)),
                n: 1
            })
        );
    }

    #[test]
    fn frames_decode_like_the_server_sends_them() {
        let f: ServerFrame = serde_json::from_str(
            r#"{"op":"e","t":"c","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","n":7,"ep":"00000000-0000-0000-0000-000000000003","i":"00000000-0000-0000-0000-000000000004","d":{"x":1},"r":12}"#,
        )
        .unwrap();
        let ServerFrame::Event(e) = f else { panic!() };
        assert_eq!((e.n, e.r), (7, Some(12)));
        let f: ServerFrame = serde_json::from_str(r#"{"op":"zz","x":1}"#).unwrap();
        assert_eq!(f, ServerFrame::Unknown);
        let f: ServerFrame = serde_json::from_str(r#"{"op":"ns"}"#).unwrap();
        assert_eq!(f, ServerFrame::NotificationSettings);
        let f: ServerFrame = serde_json::from_str(
            r#"{"op":"sig","t":"r","s":"00000000-0000-0000-0000-000000000001","snap":[{"u":"00000000-0000-0000-0000-000000000002","c":"00000000-0000-0000-0000-000000000003","m":true}]}"#,
        )
        .unwrap();
        let ServerFrame::Sig(sig) = f else { panic!() };
        assert!(sig.snap.unwrap()[0].m);
        let f: ServerFrame = serde_json::from_str(
            r#"{"op":"err","e":"kicked","s":"00000000-0000-0000-0000-000000000001"}"#,
        )
        .unwrap();
        assert!(matches!(f, ServerFrame::Err { ref e, c: None, .. } if e == "kicked"));
    }

    /// The directory's account frames, as backend/api/src/gateway/protocol.rs
    /// writes them; both reach the handler.
    #[test]
    fn directory_frames_decode_like_the_server_sends_them() {
        let jn = r#"{"op":"jn","s":"00000000-0000-0000-0000-000000000001"}"#;
        let f: ServerFrame = serde_json::from_str(jn).unwrap();
        assert_eq!(f, ServerFrame::Joined { s: id(1) });
        assert_eq!(serde_json::to_string(&f).unwrap(), jn);
        let ra = r#"{"op":"ra","s":"00000000-0000-0000-0000-000000000001"}"#;
        let f: ServerFrame = serde_json::from_str(ra).unwrap();
        assert_eq!(f, ServerFrame::RulesAccepted { s: id(1) });
        assert_eq!(serde_json::to_string(&f).unwrap(), ra);
        // A confirmed content notice (GEL-264), of a channel or the server.
        for channel in [None, Some(id(2))] {
            let c = channel.map_or(String::new(), |c| format!(r#","c":"{c}""#));
            let ca = format!(r#"{{"op":"ca","s":"00000000-0000-0000-0000-000000000001"{c}}}"#);
            let f: ServerFrame = serde_json::from_str(&ca).unwrap();
            let said = ServerFrame::ContentAcknowledged {
                s: id(1),
                c: channel,
            };
            assert_eq!(f, said);
            assert_eq!(serde_json::to_string(&f).unwrap(), ca);
        }
        for picture in ["", r#""i":"/uploads/a.png","#] {
            let jd = format!(
                r#"{{"op":"jd","s":"00000000-0000-0000-0000-000000000001","n":"Keller",{picture}"u":"2026-12-29T10:00:00Z"}}"#
            );
            let f: ServerFrame = serde_json::from_str(&jd).unwrap();
            let ServerFrame::JoinDeclined { s, n, i, .. } = &f else {
                panic!("not a decline: {f:?}");
            };
            assert_eq!((*s, n.as_str()), (id(1), "Keller"));
            assert_eq!(i.is_some(), !picture.is_empty());
            assert_eq!(serde_json::to_string(&f).unwrap(), jd);
        }
        let jq = r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000001","n":3}"#;
        let f: ServerFrame = serde_json::from_str(jq).unwrap();
        assert_eq!(
            f,
            ServerFrame::JoinRequests {
                s: id(1),
                n: 3,
                w: None
            }
        );
        assert_eq!(serde_json::to_string(&f).unwrap(), jq);
        // A count is required: without it the frame is not readable.
        assert!(
            serde_json::from_str::<ServerFrame>(
                r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000001"}"#
            )
            .is_err()
        );
    }

    /// The report frames of GEL-136, as the contract spells them: `fl`
    /// carries a server's open flags, `rh` a handled report's notice. A
    /// kind this client does not know still reads, named as a server is.
    #[test]
    fn report_frames_decode_like_the_server_sends_them() {
        let fl = r#"{"op":"fl","s":"00000000-0000-0000-0000-000000000001","n":2}"#;
        let f: ServerFrame = serde_json::from_str(fl).unwrap();
        assert_eq!(f, ServerFrame::Flags { s: id(1), n: 2 });
        let rh = r#"{"op":"rh","n":{"id":"00000000-0000-0000-0000-000000000002","target_kind":"message","target_name":"Jonas","created_at":"2026-12-16T10:00:00Z"}}"#;
        let f: ServerFrame = serde_json::from_str(rh).unwrap();
        let ServerFrame::ReportHandled { n } = f else {
            panic!("{f:?}");
        };
        assert_eq!(n.id, id(2));
        assert_eq!(n.target_kind, crate::ReportTargetKind::Message);
        assert_eq!(n.target_name, "Jonas");
        let later = r#"{"op":"rh","n":{"id":"00000000-0000-0000-0000-000000000002","target_kind":"channel","target_name":"x","created_at":"2026-12-16T10:00:00Z"}}"#;
        let f: ServerFrame = serde_json::from_str(later).unwrap();
        assert!(
            matches!(f, ServerFrame::ReportHandled { ref n } if n.target_kind == crate::ReportTargetKind::Other)
        );
    }

    /// The friend, message request and block frames (#563, #565) carry
    /// nothing but their op.
    #[test]
    fn friend_and_block_frames_decode_like_the_server_sends_them() {
        for (op, frame) in [
            ("fr", ServerFrame::Friends { n: None }),
            ("mr", ServerFrame::MessageRequests { n: None }),
            ("bl", ServerFrame::Blocks),
            ("nn", ServerFrame::Nicknames),
            ("pv", ServerFrame::Privacy),
            ("so", ServerFrame::Rail),
            ("sc", ServerFrame::Scheduled),
        ] {
            let text = format!(r#"{{"op":"{op}"}}"#);
            let f: ServerFrame = serde_json::from_str(&text).unwrap();
            assert_eq!(f, frame);
            assert_eq!(serde_json::to_string(&f).unwrap(), text);
        }
    }

    /// `th` (GEL-220) names the revision the account's themes are at.
    #[test]
    fn the_themes_frame_decodes_like_the_server_sends_it() {
        let text = r#"{"op":"th","n":7}"#;
        let frame: ServerFrame = serde_json::from_str(text).unwrap();
        assert_eq!(frame, ServerFrame::Themes { n: 7 });
        assert_eq!(serde_json::to_string(&frame).unwrap(), text);
    }

    /// `group` (GEL-311) names the group that changed.
    #[test]
    fn the_group_frame_decodes_like_the_server_sends_it() {
        let text = format!(r#"{{"op":"group","c":"{}"}}"#, id(4));
        let frame: ServerFrame = serde_json::from_str(&text).unwrap();
        assert_eq!(frame, ServerFrame::Group { c: id(4) });
    }

    /// `lp` (GEL-222) numbers a Live's newest preview picture, or takes it
    /// back.
    #[test]
    fn the_preview_picture_frames_decode_like_the_server_sends_them() {
        let (s, c, u) = (id(1), id(2), id(3));
        let lp = |n: &str| {
            let text = format!(r#"{{"op":"lp","s":"{s}","c":"{c}","u":"{u}"{n}}}"#);
            serde_json::from_str::<ServerFrame>(&text).unwrap()
        };
        assert_eq!(
            lp(r#","n":7"#),
            ServerFrame::LivePreview {
                s,
                c,
                u,
                n: Some(7)
            }
        );
        assert_eq!(lp(""), ServerFrame::LivePreview { s, c, u, n: None });
    }

    /// `pin` (GEL-116) names the message and whether it is pinned now.
    #[test]
    fn a_pin_frame_decodes_like_the_server_sends_it() {
        let text = r#"{"op":"pin","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","m":"00000000-0000-0000-0000-000000000003","on":true}"#;
        let f: ServerFrame = serde_json::from_str(text).unwrap();
        let (s, c, m) = (id(1), id(2), id(3));
        assert_eq!(f, ServerFrame::Pin { s, c, m, on: true });
    }

    /// `oc` (GEL-172) carries nothing but its op.
    #[test]
    fn the_operator_counts_frame_decodes_like_the_server_sends_it() {
        let text = r#"{"op":"oc"}"#;
        let f: ServerFrame = serde_json::from_str(text).unwrap();
        assert_eq!(f, ServerFrame::OperatorCounts);
        assert_eq!(serde_json::to_string(&f).unwrap(), text);
    }

    /// `pf` (GEL-278) as the server sends it reads as a profile; one whose
    /// profile does not read is not a frame, and an op this client does
    /// not know stays unknown whatever it carries.
    #[test]
    fn a_profile_frame_decodes_like_the_server_sends_it() {
        let pf = r##"{"op":"pf","p":{"user_id":"00000000-0000-0000-0000-000000000001","name":"Ada","username":"ada","avatar_url":null,"status_text":"da","accent_color":"#aabbcc","avatar_decoration":null}}"##;
        let f: ServerFrame = serde_json::from_str(pf).unwrap();
        assert_eq!(
            f,
            ServerFrame::Profile {
                p: ProfileUpdate {
                    user_id: id(1),
                    name: "Ada".into(),
                    username: "ada".into(),
                    avatar_url: None,
                    status_text: Some("da".into()),
                    status_emoji: None,
                    accent_color: Some("#aabbcc".into()),
                    avatar_decoration: None,
                    style: Default::default(),
                },
                u: None,
            }
        );
        // The account's own says when the status ends.
        for (end, read) in [
            ("null", None),
            (
                r#""2026-12-21T23:00:00Z""#,
                Some("2026-12-21T23:00:00Z".parse().unwrap()),
            ),
        ] {
            let own = format!(r#"{},"u":{end}}}"#, pf.strip_suffix('}').unwrap());
            let f: ServerFrame = serde_json::from_str(&own).unwrap();
            assert!(matches!(f, ServerFrame::Profile { u: Some(u), .. } if u == read));
        }
        let bad = r#"{"op":"pf","p":{"user_id":"ada","name":"Ada"}}"#;
        assert!(serde_json::from_str::<ServerFrame>(bad).is_err());
        assert_eq!(undecodable_topic(bad), None);
        let unknown =
            r#"{"op":"pz","p":{"user_id":"00000000-0000-0000-0000-000000000001"},"s":"x","n":[1]}"#;
        let f: ServerFrame = serde_json::from_str(unknown).unwrap();
        assert_eq!(f, ServerFrame::Unknown);
    }

    /// `vm` (GEL-304) as the server sends it names where the call went;
    /// without both it is not a frame.
    #[test]
    fn a_voice_moved_frame_decodes_like_the_server_sends_it() {
        let vm = r#"{"op":"vm","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002"}"#;
        let f: ServerFrame = serde_json::from_str(vm).unwrap();
        assert_eq!(f, ServerFrame::VoiceMoved { s: id(1), c: id(2) });
        assert_eq!(serde_json::to_string(&f).unwrap(), vm);
        assert!(
            serde_json::from_str::<ServerFrame>(
                r#"{"op":"vm","s":"00000000-0000-0000-0000-000000000001"}"#
            )
            .is_err()
        );
    }

    /// `vr` (GEL-145): a moderator's disconnect names the seat, a move
    /// also where it goes.
    #[test]
    fn a_voice_removed_frame_decodes_like_the_server_sends_it() {
        let out = r#"{"op":"vr","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002"}"#;
        let f: ServerFrame = serde_json::from_str(out).unwrap();
        assert_eq!(
            f,
            ServerFrame::VoiceRemoved {
                s: id(1),
                c: id(2),
                to: None,
                r: None,
            }
        );
        assert_eq!(serde_json::to_string(&f).unwrap(), out);
        let moved = r#"{"op":"vr","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","to":"00000000-0000-0000-0000-000000000003"}"#;
        let f: ServerFrame = serde_json::from_str(moved).unwrap();
        assert_eq!(
            f,
            ServerFrame::VoiceRemoved {
                s: id(1),
                c: id(2),
                to: Some(id(3)),
                r: None,
            }
        );
        assert_eq!(serde_json::to_string(&f).unwrap(), moved);
        for (reason, r) in [("afk", RemovalReason::Afk), ("new", RemovalReason::Other)] {
            let why = moved.replace('}', &format!(r#","r":"{reason}"}}"#));
            let f: ServerFrame = serde_json::from_str(&why).unwrap();
            let ServerFrame::VoiceRemoved { r: read, .. } = f else {
                panic!("a removal");
            };
            assert_eq!(read, Some(r));
        }
    }

    /// GEL-145: a moderator's mute and deafen as their own kinds, and on
    /// a join and a snapshot's seat; absent is off.
    #[test]
    fn moderator_flags_decode_like_the_server_sends_them() {
        let sm = r#"{"op":"sig","t":"sm","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","u":"00000000-0000-0000-0000-000000000003","on":true}"#;
        let ServerFrame::Sig(sig) = serde_json::from_str(sm).unwrap() else {
            panic!("a sig frame");
        };
        assert_eq!(
            (sig.t, sig.u, sig.on),
            (SigKind::Sm, Some(id(3)), Some(true))
        );
        let sd = sm
            .replace(r#""t":"sm""#, r#""t":"sd""#)
            .replace("true", "false");
        let ServerFrame::Sig(sig) = serde_json::from_str(&sd).unwrap() else {
            panic!("a sig frame");
        };
        assert_eq!((sig.t, sig.on), (SigKind::Sd, Some(false)));
        let join = r#"{"op":"sig","t":"j","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","u":"00000000-0000-0000-0000-000000000003","sm":true,"sd":true}"#;
        let ServerFrame::Sig(sig) = serde_json::from_str(join).unwrap() else {
            panic!("a sig frame");
        };
        assert!(sig.sm && sig.sd);
        let plain = r#"{"op":"sig","t":"j","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","u":"00000000-0000-0000-0000-000000000003"}"#;
        let ServerFrame::Sig(sig) = serde_json::from_str(plain).unwrap() else {
            panic!("a sig frame");
        };
        assert!(!sig.sm && !sig.sd);
        let snap = r#"{"op":"sig","t":"r","s":"00000000-0000-0000-0000-000000000001","snap":[{"u":"00000000-0000-0000-0000-000000000003","c":"00000000-0000-0000-0000-000000000002","sm":true},{"u":"00000000-0000-0000-0000-000000000004","c":"00000000-0000-0000-0000-000000000002","sd":true}]}"#;
        let ServerFrame::Sig(sig) = serde_json::from_str(snap).unwrap() else {
            panic!("a sig frame");
        };
        let seats = sig.snap.unwrap();
        assert_eq!(
            seats.iter().map(|e| (e.sm, e.sd)).collect::<Vec<_>>(),
            [(true, false), (false, true)]
        );
    }

    #[test]
    fn only_an_unreadable_event_names_its_topic_for_a_gap() {
        let bad = r#"{"op":"e","t":"c","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","n":"sieben"}"#;
        assert!(serde_json::from_str::<ServerFrame>(bad).is_err());
        let topic = undecodable_topic(bad).unwrap();
        assert_eq!(topic, Topic::channel(id(1), id(2)));
        assert_eq!(undecodable_topic(r#"{"op":"e","n":1}"#), None);
        // Typing, presence, voice: no events, so no gap.
        let typing = r#"{"op":"y","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","on":"ja"}"#;
        assert!(serde_json::from_str::<ServerFrame>(typing).is_err());
        assert_eq!(undecodable_topic(typing), None);
        assert_eq!(undecodable_topic("nicht json"), None);
        // As a gap: recovered over REST before the cursor moves on.
        let mut c = Cursors::default();
        c.on_ok(topic, 6, None);
        c.on_gap(topic, None);
        assert_eq!(c.gap_recoveries().len(), 1);
    }

    /// GEL-422: an upgrade sent with session `a` that answers 401 after
    /// the jar moved on to `b` says nothing about `b`; a 401 to an upgrade
    /// sent with `b` ends `b`'s session.
    #[test]
    fn a_late_401_on_the_upgrade_spares_the_next_session() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (arrived, upgrades) = mpsc::channel::<String>();
        let (release, gate) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_lowercase();
                let cookie = head
                    .lines()
                    .find_map(|l| l.strip_prefix("cookie: "))
                    .unwrap_or("")
                    .to_owned();
                let _ = arrived.send(cookie);
                let _ = gate.recv();
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let reported = Arc::new(AtomicUsize::new(0));
        let count = reported.clone();
        http.set_unauthenticated_hook(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        // Sent with `a`; the jar holds `b` by the time it answers.
        http.restore_session_cookie("a");
        let late = runtime.spawn(connect(http.clone()));
        assert_eq!(upgrades.recv().unwrap(), "gelabber_session=a");
        http.restore_session_cookie("b");
        release.send(()).unwrap();
        let failure = runtime.block_on(late).unwrap().err();
        assert_eq!(failure, Some(Failure::Unauthenticated));
        assert_eq!(reported.load(Ordering::SeqCst), 0, "reported for b");
        // Sent with `b`: its own 401.
        let own = runtime.spawn(connect(http.clone()));
        assert_eq!(upgrades.recv().unwrap(), "gelabber_session=b");
        release.send(()).unwrap();
        let failure = runtime.block_on(own).unwrap().err();
        assert_eq!(failure, Some(Failure::Unauthenticated));
        assert_eq!(reported.load(Ordering::SeqCst), 1);
    }

    /// A 401 on the upgrade (signed out elsewhere) ends the session as a
    /// 401 on REST does, and is not retried every second meanwhile.
    #[test]
    fn a_refused_upgrade_signs_out_and_waits() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let upgrades = Arc::new(AtomicUsize::new(0));
        let count = upgrades.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                count.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let signed_out = Arc::new(AtomicBool::new(false));
        let flag = signed_out.clone();
        http.set_unauthenticated_hook(Arc::new(move || flag.store(true, Ordering::SeqCst)));
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let gateway = Gateway::start(
            runtime.handle(),
            http,
            GatewayConfig::default(),
            Arc::new(move |e| seen.lock().push(e)),
        );
        std::thread::sleep(Duration::from_millis(2_000));
        assert!(signed_out.load(Ordering::SeqCst));
        assert_eq!(upgrades.load(Ordering::SeqCst), 1);
        assert!(
            events
                .lock()
                .iter()
                .any(|e| matches!(e, GatewayEvent::Refused(Some(reason)) if reason == "HTTP 401"))
        );
        gateway.stop();
    }

    /// A server that no longer supports this version answers the upgrade
    /// with 426, as REST: the hook runs (one notice, GEL-419). The upgrade
    /// names the app as REST does, so the server can tell.
    #[test]
    fn an_upgrade_refused_for_the_version_asks_for_an_update() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (heads, upgrade) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let _ = heads.send(String::from_utf8_lossy(&buf[..n]).into_owned());
                let body = r#"{"error":"update_required","message":"…"}"#;
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 426 Upgrade Required\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let (refused, update) = std::sync::mpsc::channel();
        http.set_update_required_hook(Arc::new(move || {
            let _ = refused.send(());
        }));
        let signed_out = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = signed_out.clone();
        http.set_unauthenticated_hook(Arc::new(move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        }));
        let gateway = Gateway::start(
            runtime.handle(),
            http,
            GatewayConfig::default(),
            Arc::new(|_| {}),
        );
        let head = upgrade.recv_timeout(Duration::from_secs(5)).unwrap();
        let wanted = format!("user-agent: {}", crate::http::USER_AGENT);
        assert!(
            head.to_ascii_lowercase()
                .contains(&wanted.to_ascii_lowercase()),
            "{head}"
        );
        update.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!signed_out.load(std::sync::atomic::Ordering::SeqCst));
        gateway.stop();
    }

    /// A server that accepts the socket and drops it at once is retried
    /// with a growing delay, not at once every time.
    #[test]
    fn an_accept_then_drop_server_is_backed_off() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let opens = Arc::new(AtomicUsize::new(0));
        let count = opens.clone();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await {
                    count.fetch_add(1, Ordering::SeqCst);
                    let _ = socket.close(None).await;
                }
            }
        });
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let gateway = Gateway::start(
            runtime.handle(),
            http,
            GatewayConfig::default(),
            Arc::new(|_| {}),
        );
        std::thread::sleep(Duration::from_millis(1_500));
        gateway.stop();
        let opens = opens.load(Ordering::SeqCst);
        assert!((2..10).contains(&opens), "{opens} opens in 1.5 s");
    }

    /// GEL-825: the server refuses a channel while a newer set of topics is
    /// still queued: only the refused one goes.
    #[test]
    fn a_refused_topic_leaves_a_newer_set_alone() {
        let (server, gone, new) = (id(1), id(2), id(3));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (heard, frames) = std::sync::mpsc::channel::<serde_json::Value>();
        runtime.spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let refusal = serde_json::json!({"op":"err","e":"not_found","s":server,"c":gone});
            let mut refusal = Some(refusal.to_string());
            while let Some(Ok(WsMessage::Text(text))) = socket.next().await {
                let _ = heard.send(serde_json::from_str(&text).unwrap());
                if let Some(refusal) = refusal.take() {
                    socket.send(WsMessage::text(refusal)).await.unwrap();
                }
            }
        });
        let gateway = Arc::new(std::sync::OnceLock::<Gateway>::new());
        let app = gateway.clone();
        let refused = Topic::channel(server, gone);
        let opened = Topic::channel(server, new);
        let handler: Handler = Arc::new(move |event| {
            if !matches!(event, GatewayEvent::Frame(ServerFrame::Err { .. })) {
                return;
            }
            let gateway = app.get().unwrap();
            // The UI opens another channel while this handler runs.
            gateway.set_topics(vec![refused, opened]);
            gateway.forget_topic(refused);
            gateway.set_focus(FocusClaim {
                on: true,
                ..FocusClaim::default()
            });
        });
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let started = Gateway::start(runtime.handle(), http, GatewayConfig::default(), handler);
        gateway.set(started.clone()).ok().unwrap();
        started.set_topics(vec![refused]);
        // Up to the focus frame, the last thing the handler asked for.
        let mut said = Vec::new();
        loop {
            let frame = frames.recv_timeout(Duration::from_secs(5)).unwrap();
            if frame["op"] == "f" {
                break;
            }
            said.push((frame["op"].clone(), frame["c"].clone()));
        }
        let frame = |op: &str, channel: Uuid| (op.into(), channel.to_string().into());
        assert_eq!(said, [frame("s", gone), frame("s", new), frame("u", gone)]);
        started.stop();
    }

    /// A socket that comes back after an upgrade learns the server's
    /// version from the subscribe ack (GEL-283).
    #[test]
    fn the_subscribe_ack_names_the_server_version() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await {
                    let ok = r#"{"op":"ok","s":"00000000-0000-0000-0000-000000000001","n":0,"v":"0.15.2"}"#;
                    let _ = socket.send(WsMessage::text(ok)).await;
                    // Held open until the test ends.
                    while socket.next().await.is_some() {}
                }
            }
        });
        let http = Http::new(&format!("http://{addr}")).unwrap();
        assert_eq!(http.server_version(), None);
        let gateway = Gateway::start(
            runtime.handle(),
            http.clone(),
            GatewayConfig::default(),
            Arc::new(|_| {}),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while http.server_version().is_none() {
            assert!(Instant::now() < deadline, "no version from the ack");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(http.server_version().as_deref(), Some("0.15.2"));
        gateway.stop();
    }

    /// The close frame `4401` tells why the session ended (GEL-83); any
    /// other close tells nothing.
    #[test]
    fn a_session_end_close_says_why() {
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;
        use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        runtime.spawn(async move {
            let mut closes = [
                (CloseCode::Restart, "restart"),
                (CloseCode::from(SESSION_ENDED), "signed_out"),
            ]
            .into_iter();
            while let Ok((stream, _)) = listener.accept().await {
                let Some((code, reason)) = closes.next() else {
                    return;
                };
                if let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await {
                    let frame = CloseFrame {
                        code,
                        reason: reason.into(),
                    };
                    let _ = socket.close(Some(frame)).await;
                }
            }
        });
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let gateway = Gateway::start(
            runtime.handle(),
            Http::new(&format!("http://{addr}")).unwrap(),
            GatewayConfig::default(),
            Arc::new(move |event| {
                if let GatewayEvent::SessionEnded(reason) = event {
                    seen.lock().push(reason);
                }
            }),
        );
        let start = Instant::now();
        while events.lock().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(5), "no session end");
            std::thread::sleep(Duration::from_millis(10));
        }
        gateway.stop();
        assert_eq!(*events.lock(), vec!["signed_out".to_owned()]);
    }

    /// Over the account's socket limit the server accepts and closes with
    /// 4429 (GEL-541): the app says so, waits the long delay rather than the
    /// backoff, tries again at once when it comes to the front, and counts
    /// a socket accepted meanwhile as open only on its first frame.
    #[test]
    fn a_socket_limit_close_waits_until_in_front() {
        use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
        use tokio_tungstenite::tungstenite::protocol::CloseFrame;
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let (arrived, upgrades) = std::sync::mpsc::channel::<String>();
        runtime.spawn(async move {
            let mut n = 0;
            while let Ok((stream, _)) = listener.accept().await {
                n += 1;
                let arrived = arrived.clone();
                // tungstenite's callback type, error response included.
                #[allow(clippy::result_large_err)]
                let upgrade = |request: &Request, response: Response| {
                    let _ = arrived.send(request.uri().to_string());
                    Ok(response)
                };
                let Ok(mut socket) = tokio_tungstenite::accept_hdr_async(stream, upgrade).await
                else {
                    continue;
                };
                // The first two over the limit, the third one in.
                if n <= 2 {
                    let frame = CloseFrame {
                        code: TOO_MANY_CONNECTIONS.into(),
                        reason: TOO_MANY_CONNECTIONS_REASON.into(),
                    };
                    let _ = socket.close(Some(frame)).await;
                } else {
                    let _ = socket.send(WsMessage::text(r#"{"op":"h"}"#)).await;
                }
                while socket.next().await.is_some() {}
            }
        });
        let (seen, events) = std::sync::mpsc::channel::<GatewayEvent>();
        let gateway = Gateway::start(
            runtime.handle(),
            Http::new(&format!("http://{addr}")).unwrap(),
            GatewayConfig::default(),
            Arc::new(move |event| {
                let _ = seen.send(event);
            }),
        );
        let limited = |e: &GatewayEvent| matches!(e, GatewayEvent::Refused(Some(r)) if r == TOO_MANY_CONNECTIONS_REASON);
        let until = |done: &dyn Fn(&GatewayEvent) -> bool| {
            let mut got = Vec::new();
            loop {
                let event = events.recv_timeout(Duration::from_secs(5)).unwrap();
                let last = done(&event);
                got.push(event);
                if last {
                    return got;
                }
            }
        };
        let wait = Duration::from_secs(5);
        let front = |on| FocusClaim {
            on,
            ..FocusClaim::default()
        };

        let uri = upgrades.recv_timeout(wait).unwrap();
        assert!(uri.ends_with("/ws?knows=events,forums"), "{uri}");
        until(&limited);
        // The backoff's first retry is immediate; the long delay is not.
        assert!(upgrades.recv_timeout(Duration::from_millis(500)).is_err());

        // In front: at once. Still over the limit: never open meanwhile.
        gateway.set_focus(front(true));
        upgrades.recv_timeout(wait).unwrap();
        let second = until(&limited);
        assert!(
            !second.iter().any(|e| matches!(
                e,
                GatewayEvent::Ready
                    | GatewayEvent::Refused(None)
                    | GatewayEvent::Status(GatewayStatus::Open)
            )),
            "{second:?}"
        );

        // In front again, and in: open and ready once the server spoke.
        gateway.set_focus(front(false));
        gateway.set_focus(front(true));
        upgrades.recv_timeout(wait).unwrap();
        let third = until(&|e| matches!(e, GatewayEvent::Ready));
        let at = |wanted: &dyn Fn(&GatewayEvent) -> bool| third.iter().position(wanted);
        let cleared = at(&|e| matches!(e, GatewayEvent::Refused(None))).unwrap();
        let open = at(&|e| matches!(e, GatewayEvent::Status(GatewayStatus::Open))).unwrap();
        assert!(cleared < open, "{third:?}");
        gateway.stop();
    }

    /// An `ok` does not make a socket healthy: the server confirms one
    /// subscribe and closes on the next one's failed write.
    #[test]
    fn a_server_that_confirms_then_drops_is_backed_off() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let opens = Arc::new(AtomicUsize::new(0));
        let count = opens.clone();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await {
                    count.fetch_add(1, Ordering::SeqCst);
                    let ok = r#"{"op":"ok","s":"00000000-0000-0000-0000-000000000001","n":0}"#;
                    let _ = socket.send(WsMessage::text(ok)).await;
                    let _ = socket.close(None).await;
                }
            }
        });
        let http = Http::new(&format!("http://{addr}")).unwrap();
        let gateway = Gateway::start(
            runtime.handle(),
            http,
            GatewayConfig::default(),
            Arc::new(|_| {}),
        );
        std::thread::sleep(Duration::from_millis(1_500));
        gateway.stop();
        let opens = opens.load(Ordering::SeqCst);
        assert!((2..10).contains(&opens), "{opens} opens in 1.5 s");
    }

    #[test]
    fn client_frames_encode_exactly() {
        let s = id(1);
        let c = id(2);
        let cases = [
            (ClientFrame::Heartbeat, serde_json::json!({"op":"h"})),
            (
                ClientFrame::Unsubscribe { s, c: None },
                serde_json::json!({"op":"u","s":s}),
            ),
            (
                ClientFrame::Typing { s, c, on: true },
                serde_json::json!({"op":"y","s":s,"c":c,"on":true}),
            ),
            (
                ClientFrame::Presence {
                    st: Some(crate::models::PresenceStatus::Idle),
                    a: Some(false),
                },
                serde_json::json!({"op":"p","st":"i","a":false}),
            ),
            (
                ClientFrame::Focus {
                    on: true,
                    c: None,
                    n: false,
                },
                serde_json::json!({"op":"f","on":true}),
            ),
            (
                ClientFrame::Focus {
                    on: true,
                    c: Some(c),
                    n: true,
                },
                serde_json::json!({"op":"f","on":true,"c":c,"n":true}),
            ),
            (
                ClientFrame::Sig {
                    t: crate::models::SigKind::P,
                    s,
                    c,
                    k: Some(crate::models::TrackKind::Sa),
                    on: None,
                    o: None,
                    x: false,
                    ring: false,
                    seat: None,
                    r: None,
                },
                serde_json::json!({"op":"sig","t":"p","s":s,"c":c,"k":"sa"}),
            ),
            // "Hierher holen" (GEL-304); a plain join says nothing of it.
            (
                ClientFrame::Sig {
                    t: crate::models::SigKind::J,
                    s,
                    c,
                    k: None,
                    on: None,
                    o: None,
                    x: true,
                    ring: false,
                    seat: None,
                    r: None,
                },
                serde_json::json!({"op":"sig","t":"j","s":s,"c":c,"x":true}),
            ),
            // "Anrufen" (GEL-322): a conversation is its own channel.
            (
                ClientFrame::Sig {
                    t: crate::models::SigKind::J,
                    s,
                    c: s,
                    k: None,
                    on: None,
                    o: None,
                    x: false,
                    ring: true,
                    seat: None,
                    r: None,
                },
                serde_json::json!({"op":"sig","t":"j","s":s,"c":s,"ring":true}),
            ),
            (
                ClientFrame::Sig {
                    t: crate::models::SigKind::J,
                    s,
                    c,
                    k: None,
                    on: None,
                    o: None,
                    x: false,
                    ring: false,
                    seat: None,
                    r: None,
                },
                serde_json::json!({"op":"sig","t":"j","s":s,"c":c}),
            ),
        ];
        for (frame, json) in cases {
            assert_eq!(serde_json::to_value(&frame).unwrap(), json);
        }
    }
}
