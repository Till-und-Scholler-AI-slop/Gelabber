//! Local socket table + Redis 8 Pub/Sub fan-out.
//!
//! `PUBLISH` is the live path. A bounded Redis list per topic is the
//! reconnect buffer (Pub/Sub itself does not store messages, see
//! `event_log`). Each API process keeps one `PSUBSCRIBE gb:*` connection and
//! delivers matching events to sockets subscribed on this process (`fanout`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::{Mutex, RwLock, mpsc};
use tracing::{debug, warn};
use uuid::Uuid;

use super::leases::{Occupied, SeatExit};
use super::protocol::{
    CatchUp, Event, EventDraft, LiveLimit, LiveTopic, Moderated, REDIS_PREFIX, RemovalReason,
    Roster, ServerFrame, SigKind, Topic, TrackKind, VoiceEntry, plan_catch_up,
};
use super::whiteboard::{WhiteboardCursor, WhiteboardFrame};
use crate::auth::session::EndReason;
use crate::error::ApiError;
use crate::servers::permissions::Permissions;

mod event_log;
mod fanout;

pub use event_log::EventLog;

/// A reconnecting socket receives one presence frame per member that comes
/// back with it while it is still busy subscribing, so this bounds how many
/// members can reconnect at once (after a deploy) without overflowing. 1024
/// is headroom over the largest measured storm (200 members, no closes), not
/// a measured peak depth. Overflow still closes the socket and the client
/// resyncs. The channel grows in 32-slot blocks as frames queue, so only a
/// backed-up socket pays for the larger bound.
pub const OUTBOUND_CAPACITY: usize = 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnId(Uuid);

impl ConnId {
    pub fn redis_id(self) -> Uuid {
        self.0
    }
}

pub(super) struct Inner {
    started: AtomicBool,
    pub(super) delivery_started: AtomicBool,
    pub(super) delivery_scan: Mutex<super::delivery::ScanCursor>,
    pub(super) delivery_wake: tokio::sync::Notify,
    subscribed: AtomicBool,
    conn: Mutex<Option<redis::aio::MultiplexedConnection>>,
    pub(super) sockets: RwLock<HashMap<ConnId, Socket>>,
    pub(super) voice_ops: Mutex<()>,
    /// The conversations with a call (GEL-322), whose rosters go out like a
    /// server's ([`VoiceRoster::refresh_rosters`]).
    pub(super) calls: std::sync::RwLock<HashSet<Uuid>>,
    /// Conversations someone left the call of on this process, for
    /// `dms::calls` to see whether it is over.
    pub(super) calls_left: std::sync::Mutex<HashSet<Uuid>>,
    pub(super) call_left: tokio::sync::Notify,
    /// Ms people spent in voice channels they left on this process, by
    /// channel and week, until `servers::stats` writes them.
    pub(super) voice_time: std::sync::Mutex<VoiceTime>,
    media_sessions: Mutex<HashMap<String, (Uuid, std::time::Instant)>>,
    /// Sockets per account on this process, upgrades in flight included.
    per_account: std::sync::Mutex<HashMap<Uuid, usize>>,
    /// Sockets that ended moments ago and still count as connected
    /// ([`Gateway::wait_to_leave`]).
    leaving: std::sync::Mutex<HashMap<ConnId, Leaving>>,
    /// Set once the process shuts down ([`Gateway::drain`]).
    shutdown: tokio::sync::watch::Sender<bool>,
    /// How long a voice seat lives without a refresh, in ms
    /// ([`super::leases::VOICE_LEASE_MS`]; [`Gateway::with_voice_lease`]).
    pub(super) voice_lease_ms: AtomicU64,
}

pub(crate) type VoiceTime = HashMap<(Uuid, chrono::NaiveDate), u64>;

impl Inner {
    pub(super) fn leaving(&self) -> std::sync::MutexGuard<'_, HashMap<ConnId, Leaving>> {
        self.leaving
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn voice_time(&self) -> std::sync::MutexGuard<'_, VoiceTime> {
        self.voice_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn add_voice_time(&self, channel_id: Uuid, week: chrono::NaiveDate, ms: u64) {
        *self.voice_time().entry((channel_id, week)).or_default() += ms;
    }
}

/// One account's place among its sockets ([`Gateway::reserve_socket`]),
/// given back on drop.
pub struct SocketSlot {
    inner: Arc<Inner>,
    user_id: Uuid,
}

impl Drop for SocketSlot {
    fn drop(&mut self) {
        let mut counts = self
            .inner
            .per_account
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(count) = counts.get_mut(&self.user_id) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&self.user_id);
            }
        }
    }
}

/// A socket that ended, while its account still counts as connected.
pub(super) struct Leaving {
    user_id: Uuid,
    /// [`Socket::session`]'s fingerprint.
    session: String,
    now: Arc<tokio::sync::Notify>,
}

impl Leaving {
    /// Whether `target` names it: an account or session that is cut off does
    /// not come back in a moment, and one that is back needs no wait.
    fn named_by(&self, target: &Recheck) -> bool {
        match target {
            Recheck::User(user_id) => self.user_id == *user_id,
            Recheck::Session(session) => self.session == *session,
            Recheck::Server(_) | Recheck::Channel(_) => false,
        }
    }
}

/// Sockets that may wait at once on this process. One more leaves without a
/// wait, so a flood of short connections cannot pile up tasks.
pub(super) const MAX_LEAVING: usize = 4096;

/// A place among the [`Leaving`], given back on drop.
pub(super) struct LeaveWait {
    inner: Arc<Inner>,
    id: ConnId,
    now: Arc<tokio::sync::Notify>,
}

impl LeaveWait {
    /// Resolves after `wait`, or as soon as [`ConnTable::end_waits`] names
    /// it or the process shuts down.
    pub(super) async fn over(&self, wait: Duration) {
        let mut shutdown = self.inner.shutdown.subscribe();
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = self.now.notified() => {}
            _ = shutdown.wait_for(|on| *on) => {}
        }
    }
}

impl Drop for LeaveWait {
    fn drop(&mut self) {
        self.inner.leaving().remove(&self.id);
    }
}

#[derive(Clone)]
pub(super) struct VoiceSeat {
    pub(super) id: Uuid,
    pub(super) server_id: Uuid,
    pub(super) pubs: HashSet<TrackKind>,
    pub(super) muted: bool,
    pub(super) deafened: bool,
    /// Owners whose Live this seat watches (`sig t:"w"`).
    pub(super) watches: HashSet<Uuid>,
    /// When this seat began publishing its screen (ms since the epoch):
    /// Lives stand in this order (GEL-109).
    pub(super) live_since: Option<u64>,
    /// What limits this seat's Live (GEL-226); nothing without one.
    pub(super) limit: Option<LiveLimit>,
    /// The stamp of the take-over that seated this socket (GEL-304): a
    /// notice stamped no later leaves this seat alone. Only on this process.
    pub(super) taken: Option<u64>,
    /// A moderator's mute or deafen for everyone (GEL-145), from the join
    /// and then from [`super::protocol::UserFrame::VoiceModerated`].
    pub(super) moderated: Moderated,
    /// The channel is its server's AFK channel (GEL-198), as of the last
    /// [`Gateway::reconcile_access`]. Only on this process.
    pub(super) afk: bool,
}

pub(super) struct Socket {
    pub(super) user_id: Uuid,
    /// The session's fingerprint, and the signal that it was revoked: why,
    /// once it was.
    pub(super) session: Option<(String, tokio::sync::watch::Sender<Option<Closing>>)>,
    access: HashMap<Uuid, (chrono::DateTime<chrono::Utc>, i32)>,
    /// Servers this socket has subscribed to (channel or server topic).
    pub(super) servers: HashSet<Uuid>,
    /// The server of each subscribed topic. When the last topic of a server
    /// goes and no voice seat is left there, the server leaves `servers`
    /// and `access` too, so its presence, signaling and rosters stop.
    scopes: HashMap<Topic, Uuid>,
    /// Those of `scopes`' servers whose presence snapshot this socket got
    /// ([`ConnTable::claim_presence`]): the frames since keep it current.
    presence_sent: HashSet<Uuid>,
    /// DM ids in `servers` (a DM topic is `s == c`), groups too. They keep
    /// presence and signaling fan-out; their voice roster is refreshed only
    /// for a call ([`VoiceRoster::refresh_rosters`]).
    pub(super) dms: HashSet<Uuid>,
    /// The groups among `dms` (GEL-311), each with when the account last
    /// joined it: it reads nothing written before
    /// ([`Gateway::history_from`]). Refreshed by every access check.
    groups: HashMap<Uuid, chrono::DateTime<chrono::Utc>>,
    pub(super) voice_rosters: HashMap<Uuid, Roster>,
    /// The servers whose whiteboard is open on this socket (GEL-284).
    pub(super) whiteboards: HashSet<Uuid>,
    /// Channels this socket started typing in (`server`, `channel`).
    typing: HashSet<(Uuid, Uuid)>,
    pub(super) topics: HashSet<Topic>,
    epochs: HashMap<Topic, Uuid>,
    /// Set once the socket must end: why.
    closed: tokio::sync::watch::Sender<Option<Closing>>,
    /// Wakes the socket for an immediate session and access check after a
    /// revocation on any API process ([`Recheck`]). Carries no authority;
    /// the check reads the DB.
    recheck: Arc<tokio::sync::Notify>,
    /// Voice rooms this socket has joined (`op: "sig"`). Independent of
    /// chat topic subscriptions.
    pub(super) rooms: HashMap<Uuid, VoiceSeat>,
    /// Live Pub/Sub frames held until catch-up finishes. Dropping them
    /// here would punch a hole the replay log can miss.
    catching_up: HashMap<Topic, Vec<Event>>,
    pub(super) tx: mpsc::Sender<ServerFrame>,
}

/// Why the hub ends a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closing {
    /// Its outbound or catch-up queue overflowed: the client reconnects.
    Overflow,
    /// Its session was revoked.
    Session(EndReason),
}

impl Socket {
    pub(super) fn send(&self, frame: ServerFrame) {
        if self.closed.borrow().is_some() {
            return;
        }
        if self.tx.try_send(frame).is_err() {
            self.overflowed();
        }
    }

    /// Whether a voice frame of `server`, or of its channel `channel`, is
    /// for this socket: it follows the server or sits in the channel.
    fn hears_voice(&self, server: Uuid, channel: Option<Uuid>) -> bool {
        self.servers.contains(&server)
            || channel
                .and_then(|id| self.rooms.get(&id))
                .is_some_and(|seat| seat.server_id == server)
    }

    /// Lets `server` go unless a topic, a voice seat or the open whiteboard
    /// still needs its membership recheck.
    pub(super) fn release(&mut self, server: Uuid) {
        if self.scopes.values().any(|sid| *sid == server)
            || self.rooms.values().any(|seat| seat.server_id == server)
            || self.whiteboards.contains(&server)
        {
            return;
        }
        self.servers.remove(&server);
        self.dms.remove(&server);
        self.groups.remove(&server);
        self.access.remove(&server);
        self.voice_rosters.remove(&server);
    }

    /// Ends the socket for an overflow, unless it is ending already.
    pub(super) fn overflowed(&self) {
        self.closed.send_if_modified(|closed| {
            let first = closed.is_none();
            if first {
                *closed = Some(Closing::Overflow);
            }
            first
        });
    }
}

/// Local sockets, the Redis subscriber, and the multiplexed command connection.
#[derive(Clone)]
pub struct ConnTable {
    redis: redis::Client,
    pub(super) inner: Arc<Inner>,
}

/// Voice occupancy and publications. Ephemeral Redis,
/// separate from the chat log.
#[derive(Clone)]
pub struct VoiceRoster {
    pub(super) connections: ConnTable,
}

/// Facade over the connection table, the event log, and the voice roster so
/// `conn.rs` keeps one handle.
#[derive(Clone)]
pub struct Gateway {
    pub connections: ConnTable,
    pub events: EventLog,
    pub voice: VoiceRoster,
    pub(super) checks: super::checks::SharedChecks,
    presence_ttl: Duration,
}

impl ConnTable {
    fn new(redis: redis::Client) -> Self {
        Self {
            redis,
            inner: Arc::new(Inner {
                started: AtomicBool::new(false),
                delivery_started: AtomicBool::new(false),
                delivery_scan: Mutex::new(super::delivery::ScanCursor::default()),
                delivery_wake: tokio::sync::Notify::new(),
                subscribed: AtomicBool::new(false),
                conn: Mutex::new(None),
                sockets: RwLock::new(HashMap::new()),
                voice_ops: Mutex::new(()),
                calls: std::sync::RwLock::default(),
                calls_left: std::sync::Mutex::default(),
                call_left: tokio::sync::Notify::new(),
                voice_time: std::sync::Mutex::default(),
                media_sessions: Mutex::new(HashMap::new()),
                per_account: std::sync::Mutex::new(HashMap::new()),
                leaving: std::sync::Mutex::new(HashMap::new()),
                shutdown: tokio::sync::watch::channel(false).0,
                voice_lease_ms: AtomicU64::new(super::leases::VOICE_LEASE_MS),
            }),
        }
    }

    pub async fn attach(&self, user_id: Uuid, tx: mpsc::Sender<ServerFrame>) -> ConnId {
        self.ensure_subscriber();
        let id = ConnId(Uuid::new_v4());
        self.inner.sockets.write().await.insert(
            id,
            Socket {
                user_id,
                session: None,
                access: HashMap::new(),
                servers: HashSet::new(),
                scopes: HashMap::new(),
                presence_sent: HashSet::new(),
                dms: HashSet::new(),
                groups: HashMap::new(),
                voice_rosters: HashMap::new(),
                whiteboards: HashSet::new(),
                typing: HashSet::new(),
                topics: HashSet::new(),
                epochs: HashMap::new(),
                closed: tokio::sync::watch::channel(None).0,
                recheck: Arc::new(tokio::sync::Notify::new()),
                rooms: HashMap::new(),
                catching_up: HashMap::new(),
                tx,
            },
        );
        id
    }

    pub async fn watch_server(&self, id: ConnId, server_id: Uuid) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.servers.insert(server_id);
        }
    }

    /// [`Self::watch_server`] for a topic the socket subscribes to, so the
    /// server can be dropped again with its last topic.
    pub async fn watch_topic(&self, id: ConnId, server_id: Uuid, topic: Topic) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.servers.insert(server_id);
            socket.scopes.insert(topic, server_id);
        }
    }

    /// Whether the socket still needs the presence snapshot of `server_id`,
    /// whose topic it watches; from now on it does not. Call it before the
    /// snapshot is read, so that a removal or `resync` meanwhile counts, and
    /// [`Self::release_presence`] when none could be read.
    pub(super) async fn claim_presence(&self, id: ConnId, server_id: Uuid) -> bool {
        let mut sockets = self.inner.sockets.write().await;
        let Some(socket) = sockets.get_mut(&id) else {
            return false;
        };
        socket.scopes.values().any(|sid| *sid == server_id)
            && socket.presence_sent.insert(server_id)
    }

    pub(super) async fn release_presence(&self, id: ConnId, server_id: Uuid) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.presence_sent.remove(&server_id);
        }
    }

    /// Before a `resync` goes out: presence frames may be lost, so the
    /// subscribes that answer it get every snapshot again.
    pub(super) async fn release_all_presence(&self, id: ConnId) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.presence_sent.clear();
        }
    }

    pub async fn mark_dm(&self, id: ConnId, dm_id: Uuid) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.dms.insert(dm_id);
        }
    }

    /// [`Self::mark_dm`] for a group, which the account joined at
    /// `joined_at`.
    pub async fn mark_group(
        &self,
        id: ConnId,
        group_id: Uuid,
        joined_at: chrono::DateTime<chrono::Utc>,
    ) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.dms.insert(group_id);
            socket.groups.insert(group_id, joined_at);
        }
    }

    pub async fn socket_meta(&self, id: ConnId) -> Option<(Uuid, HashSet<Uuid>)> {
        self.inner
            .sockets
            .read()
            .await
            .get(&id)
            .map(|socket| (socket.user_id, socket.servers.clone()))
    }

    pub async fn note_typing(&self, id: ConnId, server_id: Uuid, channel_id: Uuid, on: bool) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            if on {
                socket.typing.insert((server_id, channel_id));
            } else {
                socket.typing.remove(&(server_id, channel_id));
            }
        }
    }

    /// Register the topic and queue live Redis events until [`finish_catch_up`].
    pub async fn begin_catch_up(&self, id: ConnId, topic: Topic) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.topics.insert(topic);
            socket.catching_up.entry(topic).or_default();
        }
    }

    /// Release the topic to live delivery and flush queued frames with
    /// `n > after_n` (already-replayed seqs are dropped).
    pub async fn finish_catch_up(&self, id: ConnId, topic: Topic, after_n: u64) {
        self.finish_catch_up_epoch(id, topic, after_n, None).await;
    }
    pub async fn finish_catch_up_epoch(
        &self,
        id: ConnId,
        topic: Topic,
        after_n: u64,
        epoch: Option<Uuid>,
    ) {
        let mut sockets = self.inner.sockets.write().await;
        let Some(socket) = sockets.get_mut(&id) else {
            return;
        };
        if let Some(epoch) = epoch {
            socket.epochs.insert(topic, epoch);
        }
        let Some(mut buf) = socket.catching_up.remove(&topic) else {
            return;
        };
        if epoch.is_some_and(|epoch| buf.iter().any(|event| event.ep != Some(epoch))) {
            socket.send(ServerFrame::Resync);
            return;
        }
        buf.sort_by_key(|event| event.n);
        let mut seen = after_n;
        for event in buf {
            if event.n <= seen {
                continue;
            }
            seen = event.n;
            socket.send(ServerFrame::event(event));
        }
    }

    pub async fn queued_len(&self, id: ConnId, topic: Topic) -> usize {
        self.inner
            .sockets
            .read()
            .await
            .get(&id)
            .and_then(|socket| socket.catching_up.get(&topic))
            .map(Vec::len)
            .unwrap_or(0)
    }

    /// Drop the topic and, with the last topic of its server, the server.
    /// A voice seat on that server keeps it: signaling and the membership
    /// recheck still need it. Presence keys stay; the user is still online
    /// and [`Gateway::leave`] reads the user's Redis server set on detach.
    pub async fn unsubscribe(&self, id: ConnId, topic: Topic) {
        if let Some(socket) = self.inner.sockets.write().await.get_mut(&id) {
            socket.topics.remove(&topic);
            socket.catching_up.remove(&topic);
            if let Some(server) = socket.scopes.remove(&topic) {
                if !socket.scopes.values().any(|sid| *sid == server) {
                    socket.presence_sent.remove(&server);
                }
                socket.release(server);
            }
        }
    }

    /// Wake local sockets that `target` may concern for an immediate check.
    /// A server-wide change may change which voice rooms a member sees, so
    /// the next roster pass sends that server's roster again.
    fn recheck_local(sockets: &mut HashMap<ConnId, Socket>, target: &Recheck) {
        for socket in sockets.values_mut() {
            let wanted = match target {
                Recheck::User(user_id) => socket.user_id == *user_id,
                Recheck::Server(server_id) => {
                    socket.access.contains_key(server_id)
                        || socket.servers.contains(server_id)
                        || socket
                            .rooms
                            .values()
                            .any(|seat| seat.server_id == *server_id)
                }
                Recheck::Channel(channel_id) => {
                    socket.topics.contains(&Topic::Channel(*channel_id))
                        || socket.rooms.contains_key(channel_id)
                }
                Recheck::Session(key) => socket
                    .session
                    .as_ref()
                    .is_some_and(|(session, _)| session == key),
            };
            if wanted {
                if let Recheck::Server(server_id) = target {
                    socket.voice_rosters.remove(server_id);
                }
                socket.recheck.notify_one();
            }
        }
    }

    /// Ends the waits of the [`Leaving`] that `target` names.
    pub(super) fn end_waits(&self, target: &Recheck) {
        for socket in self.inner.leaving().values() {
            if socket.named_by(target) {
                socket.now.notify_one();
            }
        }
    }

    /// Sockets open on this API process (`GET /api/operator/usage`).
    pub async fn socket_count(&self) -> usize {
        self.inner.sockets.read().await.len()
    }
}

impl Gateway {
    pub fn new(redis: redis::Client, replay: usize, presence_ttl: Duration) -> Self {
        let connections = ConnTable::new(redis);
        Self {
            connections: connections.clone(),
            events: EventLog {
                replay: replay.max(1),
                connections: connections.clone(),
            },
            voice: VoiceRoster { connections },
            checks: Default::default(),
            presence_ttl,
        }
    }

    /// Tests: voice seats that run out after `lease` instead of
    /// [`super::leases::VOICE_LEASE_MS`], so a test of a crashed process's
    /// seat need not wait five seconds.
    pub fn with_voice_lease(self, lease: Duration) -> Self {
        let ms = u64::try_from(lease.as_millis()).unwrap_or(u64::MAX).max(1);
        self.connections
            .inner
            .voice_lease_ms
            .store(ms, Ordering::Relaxed);
        self
    }

    pub fn presence_ttl(&self) -> Duration {
        self.presence_ttl
    }

    pub async fn detach(&self, id: ConnId) -> Option<(Uuid, HashSet<Uuid>, HashSet<(Uuid, Uuid)>)> {
        let _guard = self.connections.inner.voice_ops.lock().await;
        let socket = self.connections.inner.sockets.write().await.remove(&id)?;
        for (channel_id, seat) in socket.rooms {
            if let Err(err) = self
                .voice
                .drop_seat(socket.user_id, channel_id, seat, SeatExit::Disconnect)
                .await
            {
                warn!(error = err.code(), "voice leave on detach failed");
            }
        }
        for server in socket.whiteboards {
            self.hide_cursor(server, socket.user_id).await;
        }
        Some((socket.user_id, socket.servers, socket.typing))
    }

    /// Drop users' live seats on one server after kick/ban/leave or a server
    /// delete: rotate their media generations, unsubscribe chat topics,
    /// leave voice rooms, tell their sockets why. The rotations share one
    /// pipeline and the socket table is scanned once for all users. Presence
    /// is the caller's job ([`Gateway::forget_server_presence`]), once per
    /// user rather than once per socket.
    pub async fn revoke_server(
        &self,
        user_ids: &[Uuid],
        server_id: Uuid,
        channel_ids: &[Uuid],
        reason: &'static str,
    ) -> Result<(), ApiError> {
        self.revoke_members(server_id, user_ids).await?;
        for id in self.local_conns(user_ids).await {
            self.drop_server_access(id, server_id, channel_ids, reason, false)
                .await;
        }
        Ok(())
    }

    /// Rotate the media member generations of `user_ids` on one server: the
    /// media service ends their peers, and the next ticket says what they
    /// may now.
    pub async fn revoke_members(&self, server_id: Uuid, user_ids: &[Uuid]) -> Result<(), ApiError> {
        if user_ids.is_empty() {
            return Ok(());
        }
        self.connections
            .with_conn(|mut conn| {
                let user_ids = user_ids.to_vec();
                async move { crate::media::revoke_members(&mut conn, server_id, &user_ids).await }
            })
            .await
            .map_err(redis_err)
    }

    /// This instance's sockets of any of `user_ids`, from one table scan.
    async fn local_conns(&self, user_ids: &[Uuid]) -> Vec<ConnId> {
        let users: HashSet<Uuid> = user_ids.iter().copied().collect();
        self.connections
            .inner
            .sockets
            .read()
            .await
            .iter()
            .filter(|(_, socket)| users.contains(&socket.user_id))
            .map(|(id, _)| *id)
            .collect()
    }

    async fn clear_server_access(
        &self,
        id: ConnId,
        server_id: Uuid,
        channel_ids: &[Uuid],
        reason: &'static str,
    ) {
        // A removal on this process may have cleared the server since the
        // caller read the socket's access; it already sent the error frame
        // and cleaned presence, so do not repeat either.
        let Some(user_id) = self
            .drop_server_access(id, server_id, channel_ids, reason, true)
            .await
        else {
            return;
        };
        // The membership-revision recheck relies on this per-socket cleanup.
        if let Err(err) = self.forget_server_presence(&[user_id], server_id).await {
            warn!(error = err.code(), "server presence cleanup failed");
        }
    }

    /// Everything [`Gateway::clear_server_access`] does except presence.
    /// Returns the socket's user, or `None` when the socket is gone or, with
    /// `only_if_held`, no longer holds access to the server.
    async fn drop_server_access(
        &self,
        id: ConnId,
        server_id: Uuid,
        channel_ids: &[Uuid],
        reason: &'static str,
        only_if_held: bool,
    ) -> Option<Uuid> {
        let (user_id, rooms, typing, whiteboard) = {
            let mut sockets = self.connections.inner.sockets.write().await;
            let socket = sockets.get_mut(&id)?;
            if only_if_held && !socket.access.contains_key(&server_id) {
                return None;
            }
            socket.access.remove(&server_id);
            socket.servers.remove(&server_id);
            socket.dms.remove(&server_id);
            socket.groups.remove(&server_id);
            socket.scopes.retain(|_, sid| *sid != server_id);
            socket.presence_sent.remove(&server_id);
            socket.voice_rosters.remove(&server_id);
            let whiteboard = socket.whiteboards.remove(&server_id);
            socket.topics.remove(&Topic::Server(server_id));
            socket.catching_up.remove(&Topic::Server(server_id));
            for channel_id in channel_ids {
                socket.topics.remove(&Topic::Channel(*channel_id));
                socket.catching_up.remove(&Topic::Channel(*channel_id));
            }
            let rooms: Vec<Uuid> = socket
                .rooms
                .iter()
                .filter(|(_, seat)| seat.server_id == server_id)
                .map(|(cid, _)| *cid)
                .collect();
            let typing: Vec<(Uuid, Uuid)> = socket
                .typing
                .iter()
                .filter(|(sid, _)| *sid == server_id)
                .copied()
                .collect();
            for pair in &typing {
                socket.typing.remove(pair);
            }
            socket.send(ServerFrame::error(reason, Some(server_id), None));
            (socket.user_id, rooms, typing, whiteboard)
        };
        if whiteboard {
            self.hide_cursor(server_id, user_id).await;
        }
        for cid in rooms {
            if let Err(err) = self.leave_voice(id, user_id, server_id, cid).await {
                warn!(error = err.code(), "voice cleanup failed");
            }
        }
        for (sid, cid) in typing {
            if let Err(err) = self.stop_typing(sid, cid, user_id).await {
                warn!(error = err.code(), "typing cleanup failed");
            }
        }
        Some(user_id)
    }

    pub async fn track_media_session(&self, key: &str) -> Option<Uuid> {
        let mut sessions = self.connections.inner.media_sessions.lock().await;
        if let Some((_, last_mint)) = sessions.get_mut(key) {
            *last_mint = std::time::Instant::now();
            return None;
        }
        let generation = Uuid::new_v4();
        sessions.insert(key.to_owned(), (generation, std::time::Instant::now()));
        Some(generation)
    }
    /// The session's media worker `generation` minted within `demand`.
    pub async fn media_session_recent(
        &self,
        key: &str,
        generation: Uuid,
        demand: Duration,
    ) -> bool {
        self.connections
            .inner
            .media_sessions
            .lock()
            .await
            .get(key)
            .is_some_and(|(owner, last)| *owner == generation && last.elapsed() < demand)
    }
    pub async fn untrack_media_session(&self, key: &str, generation: Uuid) {
        let mut sessions = self.connections.inner.media_sessions.lock().await;
        if sessions
            .get(key)
            .is_some_and(|(owner, _)| *owner == generation)
        {
            sessions.remove(key);
        }
    }

    /// Resolves once the process shuts down.
    pub fn shutdown_signal(&self) -> tokio::sync::watch::Receiver<bool> {
        self.connections.inner.shutdown.subscribe()
    }

    /// Whether [`Self::drain`] has begun.
    pub fn is_shutting_down(&self) -> bool {
        *self.connections.inner.shutdown.borrow()
    }

    /// Lets a socket that is about to detach count as connected for a while
    /// (GEL-1080). Registered before the detach, so a revocation finds it
    /// either among the sockets or here. `None` once too many wait.
    pub(super) fn wait_to_leave(
        &self,
        id: ConnId,
        user_id: Uuid,
        session: String,
    ) -> Option<LeaveWait> {
        let inner = self.connections.inner.clone();
        let now = Arc::new(tokio::sync::Notify::new());
        let mut leaving = inner.leaving();
        if leaving.len() >= MAX_LEAVING {
            return None;
        }
        let entry = Leaving {
            user_id,
            session,
            now: now.clone(),
        };
        leaving.insert(id, entry);
        drop(leaving);
        Some(LeaveWait { inner, id, now })
    }

    /// Close every socket of this process with 1012 and wait, at most
    /// `timeout`, until they ran their cleanup and those that ended just
    /// before told the others. HTTP graceful shutdown does
    /// not wait for upgraded sockets, so the caller runs this first.
    pub async fn drain(&self, timeout: Duration) {
        self.connections.inner.shutdown.send_replace(true);
        let deadline = tokio::time::Instant::now() + timeout;
        while tokio::time::Instant::now() < deadline
            && !(self.connections.inner.sockets.read().await.is_empty()
                && self.connections.inner.leaving().is_empty())
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A place for one more socket of `user_id`, or `None` once the account
    /// holds `limit` on this process. Held from the upgrade until the socket
    /// ends, so concurrent upgrades cannot pass the limit together.
    pub fn reserve_socket(&self, user_id: Uuid, limit: usize) -> Option<SocketSlot> {
        let mut counts = self
            .connections
            .inner
            .per_account
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let count = counts.entry(user_id).or_default();
        if *count >= limit {
            return None;
        }
        *count += 1;
        Some(SocketSlot {
            inner: self.connections.inner.clone(),
            user_id,
        })
    }

    pub async fn attach_session(
        &self,
        user_id: Uuid,
        hash: String,
        tx: mpsc::Sender<ServerFrame>,
    ) -> (ConnId, tokio::sync::watch::Receiver<Option<Closing>>) {
        let id = self.attach(user_id, tx).await;
        let cancel = self.connections.inner.sockets.read().await[&id]
            .closed
            .clone();
        let receiver = cancel.subscribe();
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.session = Some((hash, cancel));
        }
        (id, receiver)
    }

    /// Close this process's sockets of a session whose row is already
    /// deleted, telling them `reason`, then tell the other API processes to
    /// check theirs (they read the reason from Redis, `session::end_reason`).
    pub async fn revoke_session(&self, hash: &str, reason: EndReason) {
        {
            let mut sockets = self.connections.inner.sockets.write().await;
            for socket in sockets.values_mut() {
                if let Some((session, cancel)) = &socket.session
                    && session == hash
                {
                    socket.topics.clear();
                    socket.catching_up.clear();
                    cancel.send_replace(Some(Closing::Session(reason)));
                }
            }
        }
        self.announce_recheck(Recheck::Session(hash.to_owned()))
            .await;
    }

    /// Ask every API process to check the sockets `target` may concern now
    /// instead of at their next periodic check. Call it after the change is
    /// committed: the check reads the DB, and a check that runs first sees
    /// nothing to revoke. Best effort; a lost notice leaves the periodic
    /// check, and a Pub/Sub reconnect resyncs (and so checks) every socket.
    pub async fn announce_recheck(&self, target: Recheck) {
        let raw = match serde_json::to_string(&target) {
            Ok(raw) => raw,
            Err(err) => {
                warn!(error = %err, "recheck notice not serialized");
                return;
            }
        };
        // Bounded like the logout cleanup: the change is committed already,
        // and a slow Redis must not hold the response.
        let published = tokio::time::timeout(
            Duration::from_millis(500),
            self.connections.publish(RECHECK_CHANNEL, &raw),
        )
        .await;
        match published {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                warn!(error = %err, "recheck notice not published; periodic checks remain")
            }
            Err(_) => warn!("recheck notice timed out; periodic checks remain"),
        }
    }

    /// Resolves when this socket should check now. `None` once detached.
    pub async fn recheck_signal(&self, id: ConnId) -> Option<Arc<tokio::sync::Notify>> {
        self.connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .map(|socket| socket.recheck.clone())
    }

    /// Whether this socket holds a voice seat, whose lease the security tick
    /// renews every second right after its check.
    pub async fn holds_seat(&self, id: ConnId) -> bool {
        self.connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .is_some_and(|socket| !socket.rooms.is_empty())
    }

    /// The membership of `server_id` as of the socket's last access check;
    /// `None` for a conversation or a server it holds no access to.
    pub(super) async fn held_revision(
        &self,
        id: ConnId,
        server_id: Uuid,
    ) -> Option<crate::servers::membership::Revision> {
        let sockets = self.connections.inner.sockets.read().await;
        sockets.get(&id)?.access.get(&server_id).copied()
    }

    /// Where this socket's user reads `server_id`'s history from, as of the
    /// last access check: [`crate::servers::membership::revision_history_from`],
    /// or for a group when they joined it. `None` for a DM or a server it
    /// holds no access to.
    pub async fn history_from(
        &self,
        id: ConnId,
        server_id: Uuid,
    ) -> Option<chrono::DateTime<chrono::Utc>> {
        let sockets = self.connections.inner.sockets.read().await;
        let socket = sockets.get(&id)?;
        if let Some(joined_at) = socket.groups.get(&server_id) {
            return Some(*joined_at);
        }
        let revision = *socket.access.get(&server_id)?;
        crate::servers::membership::revision_history_from(revision)
    }

    pub async fn wants_frame(&self, id: ConnId, frame: &ServerFrame) -> bool {
        let sockets = self.connections.inner.sockets.read().await;
        let Some(socket) = sockets.get(&id) else {
            return false;
        };
        match frame {
            ServerFrame::Resync | ServerFrame::Dm { .. } | ServerFrame::Group { .. } => true,
            ServerFrame::Event { s, c, .. } | ServerFrame::Gap { s, c, .. } => {
                socket.topics.contains(&Topic::of(*s, *c))
            }
            // A Live's limit concerns only the people in the call (GEL-226).
            ServerFrame::Sig {
                t: SigKind::Q,
                c: Some(c),
                ..
            } => socket.rooms.contains_key(c),
            ServerFrame::Sig { s, c, .. } => socket.hears_voice(*s, *c),
            ServerFrame::VoiceStatus { s, c, .. } | ServerFrame::LivePreview { s, c, .. } => {
                socket.hears_voice(*s, Some(*c))
            }
            ServerFrame::Presence { s, .. } => socket.servers.contains(s),
            ServerFrame::Whiteboard(WhiteboardFrame { s, .. })
            | ServerFrame::WhiteboardCursor(WhiteboardCursor { s, .. }) => {
                socket.whiteboards.contains(s)
            }
            ServerFrame::Typing { c, .. } | ServerFrame::Pin { c, .. } => {
                socket.topics.contains(&Topic::Channel(*c))
            }
            ServerFrame::Post { s, x: true, .. } => socket.servers.contains(s),
            ServerFrame::Post { c, p, .. } => [c, p]
                .into_iter()
                .any(|id| socket.topics.contains(&Topic::Channel(*id))),
            _ => true,
        }
    }

    pub async fn bind_server(
        &self,
        id: ConnId,
        db: &mut sqlx::PgConnection,
        server_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), ApiError> {
        let revision = crate::servers::membership::revision(&mut *db, server_id, user_id)
            .await?
            .ok_or(ApiError::NotFound)?;
        if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
            socket.access.insert(server_id, revision);
        }
        Ok(())
    }

    /// Revalidate existing subscriptions/seats, including on another API process.
    /// A new joined_at prevents leave + immediate rejoin from reviving old seats.
    pub async fn reconcile_access(
        &self,
        id: ConnId,
        db: &mut sqlx::PgConnection,
    ) -> Result<(), ApiError> {
        let Some((user_id, access, groups, topics, rooms)) = self
            .connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .map(|socket| {
                (
                    socket.user_id,
                    socket.access.clone(),
                    socket.groups.keys().copied().collect::<Vec<Uuid>>(),
                    socket.topics.clone(),
                    socket
                        .rooms
                        .iter()
                        .map(|(cid, seat)| {
                            let speaking = seat.pubs.contains(&TrackKind::A);
                            (*cid, seat.server_id, speaking, seat.afk)
                        })
                        .collect::<Vec<_>>(),
                )
            })
        else {
            return Ok(());
        };
        // One query for the memberships and one for the channels, not one per
        // server, topic and room: this runs on every tick, frame and batch.
        let revisions = if access.is_empty() {
            HashMap::new()
        } else {
            let sids: Vec<Uuid> = access.keys().copied().collect();
            crate::servers::membership::revisions(&mut *db, user_id, &sids).await?
        };
        let wanted: Vec<Uuid> = topics
            .iter()
            .filter_map(|topic| match topic {
                Topic::Channel(cid) => Some(*cid),
                Topic::Server(_) => None,
            })
            .chain(rooms.iter().map(|(cid, ..)| *cid))
            .collect();
        // DMs are channel rows too. A channel limited to roles the user does
        // not hold counts as gone. `talks` is the channel's "who writes / who
        // speaks" list (GEL-92).
        let mut existing = HashSet::new();
        let mut silent = HashSet::new();
        if !wanted.is_empty() {
            let rows =
                crate::servers::membership::channel_access(&mut *db, user_id, &wanted).await?;
            for channel in rows.into_iter().filter(|channel| channel.sees) {
                existing.insert(channel.id);
                if !channel.talks {
                    silent.insert(channel.id);
                }
            }
        }
        for (sid, revision) in access {
            let current = revisions.get(&sid).copied();
            if current.is_none_or(|now| now.0 != revision.0) {
                // Include deleted channels: their rows can no longer be queried.
                let mut cids: Vec<Uuid> =
                    sqlx::query_scalar("SELECT id FROM channels WHERE server_id = $1")
                        .bind(sid)
                        .fetch_all(&mut *db)
                        .await?;
                for topic in &topics {
                    if let Topic::Channel(cid) = topic
                        && !existing.contains(cid)
                    {
                        cids.push(*cid);
                    }
                }
                // A block reaches sockets of another API process only here.
                let blocked: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM servers WHERE id = $1 AND blocked_at IS NOT NULL)",
                )
                .bind(sid)
                .fetch_one(&mut *db)
                .await?;
                let reason = if blocked {
                    "server_blocked"
                } else {
                    "not_found"
                };
                self.clear_server_access(id, sid, &cids, reason).await;
            } else {
                let current = current.expect("checked");
                if revision.1 & !current.1 & Permissions::VOICE_SEAT.bits() != 0 {
                    self.clear_voice_access(id, sid).await?;
                }
                // Refresh only: a removal that cleared the server after the
                // snapshot above must not get its access back from this check.
                if let Some(held) = self
                    .connections
                    .inner
                    .sockets
                    .write()
                    .await
                    .get_mut(&id)
                    .and_then(|socket| socket.access.get_mut(&sid))
                {
                    *held = current;
                }
            }
        }
        for topic in topics {
            if let Topic::Channel(cid) = topic
                && !existing.contains(&cid)
            {
                self.unsubscribe(id, topic).await;
            }
        }
        // Someone who left a group and was added again reads from the new
        // start: the topic stayed, so the start moves.
        if !groups.is_empty() {
            let joined: Vec<(Uuid, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
                "SELECT channel_id, joined_at FROM channel_members \
                 WHERE user_id = $1 AND channel_id = ANY($2)",
            )
            .bind(user_id)
            .bind(&groups)
            .fetch_all(&mut *db)
            .await?;
            if let Some(socket) = self.connections.inner.sockets.write().await.get_mut(&id) {
                for (group, joined_at) in joined {
                    if let Some(held) = socket.groups.get_mut(&group) {
                        *held = joined_at;
                    }
                }
            }
        }
        for (cid, sid, speaking, was_afk) in rooms {
            if sid == cid {
                if !crate::dms::calls::may_stay(&mut *db, cid, user_id).await?
                    && self.leave_voice(id, user_id, sid, cid).await?
                    && let Some(socket) = self.connections.inner.sockets.read().await.get(&id)
                {
                    socket.send(ServerFrame::VoiceRemoved {
                        s: sid,
                        c: cid,
                        to: None,
                        r: Some(RemovalReason::CallClosed),
                    });
                }
                continue;
            }
            let member = crate::servers::membership::load(&mut *db, sid, user_id).await;
            let (allowed, afk) = match member {
                Ok(member) => {
                    let afk = member.is_afk_channel(cid);
                    let joins = crate::servers::permissions::Permission::JoinVoice;
                    (member.in_call().can(joins), afk)
                }
                Err(ApiError::NotFound | ApiError::ServerBlocked) => (false, false),
                Err(err) => return Err(err),
            };
            if afk != was_afk
                && let Some(seat) = self
                    .connections
                    .inner
                    .sockets
                    .write()
                    .await
                    .get_mut(&id)
                    .and_then(|socket| socket.rooms.get_mut(&cid))
            {
                seat.afk = afk;
            }
            // A microphone the room's "who speaks" list no longer allows
            // (GEL-92). The writer rotated the media authority, which voids
            // the media connection on any process; leaving the seat ends the
            // microphone it still shows. A listener's seat stays.
            let silenced = speaking && silent.contains(&cid);
            if !allowed || !existing.contains(&cid) || silenced {
                self.leave_voice(id, user_id, sid, cid).await?;
            }
        }
        Ok(())
    }

    /// Everyone with a voice seat in `server_id`: the seats of every API
    /// process, and those this one's sockets hold.
    pub async fn seated(&self, server_id: Uuid) -> Result<HashSet<Uuid>, ApiError> {
        let seats = self.voice_snapshot(server_id).await?;
        let mut users: HashSet<Uuid> = seats.into_iter().map(|seat| seat.u).collect();
        users.extend(
            self.connections
                .inner
                .sockets
                .read()
                .await
                .values()
                .filter(|socket| {
                    socket
                        .rooms
                        .values()
                        .any(|seat| seat.server_id == server_id)
                })
                .map(|socket| socket.user_id),
        );
        Ok(users)
    }

    /// Cut voice for `user_ids` after a permission reduction: one rotation
    /// pipeline and one socket table scan for all of them.
    pub async fn revoke_voice_access(
        &self,
        user_ids: &[Uuid],
        server_id: Uuid,
    ) -> Result<(), ApiError> {
        self.revoke_members(server_id, user_ids).await?;
        for id in self.local_conns(user_ids).await {
            self.clear_voice_access(id, server_id).await?;
        }
        Ok(())
    }

    async fn clear_voice_access(&self, id: ConnId, server_id: Uuid) -> Result<(), ApiError> {
        let Some((uid, rooms)) =
            self.connections
                .inner
                .sockets
                .read()
                .await
                .get(&id)
                .map(|socket| {
                    (
                        socket.user_id,
                        socket
                            .rooms
                            .iter()
                            .filter(|(_, seat)| seat.server_id == server_id)
                            .map(|(cid, _)| *cid)
                            .collect::<Vec<_>>(),
                    )
                })
        else {
            return Ok(());
        };
        for cid in rooms {
            self.leave_voice(id, uid, server_id, cid).await?;
        }
        Ok(())
    }

    pub async fn revoke_channel(&self, server_id: Uuid, channel_id: Uuid) -> Result<(), ApiError> {
        crate::media::revoke_channel(&self.connections.redis, channel_id).await?;
        let topic = Topic::Channel(channel_id);
        // Only sockets holding the topic, a seat or a typing entry there.
        let conns: Vec<(ConnId, Uuid, bool, bool)> = self
            .connections
            .inner
            .sockets
            .read()
            .await
            .iter()
            .filter_map(|(id, socket)| {
                let seated = socket.rooms.contains_key(&channel_id);
                let typing = socket.typing.contains(&(server_id, channel_id));
                (seated || typing || socket.topics.contains(&topic)).then_some((
                    *id,
                    socket.user_id,
                    seated,
                    typing,
                ))
            })
            .collect();
        for (id, uid, seated, typing) in conns {
            self.unsubscribe(id, topic).await;
            if seated && let Err(err) = self.leave_voice(id, uid, server_id, channel_id).await {
                warn!(error = err.code(), "deleted channel voice cleanup failed");
            }
            if typing {
                self.note_typing(id, server_id, channel_id, false).await;
                if let Err(err) = self.stop_typing(server_id, channel_id, uid).await {
                    warn!(error = err.code(), "deleted channel typing cleanup failed");
                }
            }
        }
        Ok(())
    }

    /// Drop a deleted channel's seq, replay log, epoch and delivery keys,
    /// which would otherwise keep its last bodies. Call it after the delete,
    /// which also removed the channel's queued outbox rows, has committed.
    /// Best effort.
    pub async fn drop_channel_logs(&self, channel_ids: &[Uuid]) {
        for some in channel_ids.chunks(500) {
            let keys: Vec<String> = some
                .iter()
                .map(|id| Topic::Channel(*id))
                .flat_map(|topic| {
                    [
                        topic.seq_key(),
                        topic.log_key(),
                        topic.epoch_key(),
                        topic.delivery_key(),
                    ]
                })
                .collect();
            let dropped = self
                .connections
                .with_conn(|mut conn| {
                    let keys = keys.clone();
                    async move {
                        redis::cmd("DEL")
                            .arg(keys)
                            .query_async::<()>(&mut conn)
                            .await
                    }
                })
                .await;
            if let Err(err) = dropped {
                warn!(error = %err, channels = some.len(), "deleted channels' realtime keys not dropped");
            }
        }
    }

    /// Tests: what a Pub/Sub reconnect does to this process's sockets.
    pub async fn resync(&self) {
        self.connections.resync_sockets().await
    }

    pub fn is_ready(&self) -> bool {
        self.connections.is_ready()
    }

    pub async fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        self.connections.wait_ready(timeout).await
    }

    pub async fn attach(&self, user_id: Uuid, tx: mpsc::Sender<ServerFrame>) -> ConnId {
        self.connections.attach(user_id, tx).await
    }

    pub async fn watch_server(&self, id: ConnId, server_id: Uuid) {
        self.connections.watch_server(id, server_id).await
    }

    pub async fn watch_topic(&self, id: ConnId, server_id: Uuid, topic: Topic) {
        self.connections.watch_topic(id, server_id, topic).await
    }

    pub async fn mark_dm(&self, id: ConnId, dm_id: Uuid) {
        self.connections.mark_dm(id, dm_id).await
    }

    pub async fn mark_group(
        &self,
        id: ConnId,
        group_id: Uuid,
        joined_at: chrono::DateTime<chrono::Utc>,
    ) {
        self.connections.mark_group(id, group_id, joined_at).await
    }

    pub async fn socket_meta(&self, id: ConnId) -> Option<(Uuid, HashSet<Uuid>)> {
        self.connections.socket_meta(id).await
    }

    /// The DMs this socket subscribed to.
    pub async fn socket_dms(&self, id: ConnId) -> HashSet<Uuid> {
        self.connections
            .inner
            .sockets
            .read()
            .await
            .get(&id)
            .map(|socket| socket.dms.clone())
            .unwrap_or_default()
    }

    pub async fn note_typing(&self, id: ConnId, server_id: Uuid, channel_id: Uuid, on: bool) {
        self.connections
            .note_typing(id, server_id, channel_id, on)
            .await
    }

    /// Register the topic and queue live Redis events until [`finish_catch_up`].
    pub async fn begin_catch_up(&self, id: ConnId, topic: Topic) {
        self.connections.begin_catch_up(id, topic).await
    }

    /// Release the topic to live delivery and flush queued frames with
    /// `n > after_n` (already-replayed seqs are dropped).
    pub async fn finish_catch_up(&self, id: ConnId, topic: Topic, after_n: u64) {
        self.connections.finish_catch_up(id, topic, after_n).await
    }

    pub async fn queued_len(&self, id: ConnId, topic: Topic) -> usize {
        self.connections.queued_len(id, topic).await
    }

    pub async fn unsubscribe(&self, id: ConnId, topic: Topic) {
        self.connections.unsubscribe(id, topic).await
    }

    /// The cached command connection. It reconnects and retries `op` once on
    /// an I/O error, so `op` must be safe to repeat.
    pub async fn with_redis<T, F, Fut>(&self, op: F) -> Result<T, redis::RedisError>
    where
        F: FnMut(redis::aio::MultiplexedConnection) -> Fut,
        Fut: std::future::Future<Output = Result<T, redis::RedisError>>,
    {
        self.connections.with_conn(op).await
    }

    /// Assign seq, append the replay buffer, PUBLISH — one Lua turn so a
    /// concurrent writer cannot `PUBLISH` 2 before 1.
    pub async fn publish(&self, draft: EventDraft) -> Result<Event, ApiError> {
        self.events.publish(draft).await
    }

    pub async fn publish_all(&self, drafts: Vec<EventDraft>) -> Vec<(Uuid, ApiError)> {
        self.events.publish_all(drafts).await
    }

    pub async fn current_seq(&self, topic: Topic) -> Result<u64, ApiError> {
        self.events.current_seq(topic).await
    }

    pub async fn load_log(&self, topic: Topic) -> Result<Vec<Event>, ApiError> {
        self.events.load_log(topic).await
    }

    pub async fn in_voice(&self, id: ConnId, server_id: Uuid, channel_id: Uuid) -> bool {
        self.voice.in_voice(id, server_id, channel_id).await
    }

    /// The account was active just now: its AFK time starts anew.
    pub async fn note_voice_activity(&self, user_id: Uuid) -> Result<(), ApiError> {
        self.voice.note_activity(user_id).await
    }

    /// Whom of this process's voice seats the AFK sweep may move, by server.
    pub(crate) async fn movable_seats(&self) -> HashMap<Uuid, HashSet<Uuid>> {
        self.voice.movable_seats().await
    }

    /// Whether `user_id` is live or shows their camera in `server_id`, on
    /// any API process.
    pub(crate) async fn shows_picture(
        &self,
        server_id: Uuid,
        user_id: Uuid,
    ) -> Result<bool, ApiError> {
        self.voice.shows_picture(server_id, user_id).await
    }

    /// Whether to move `user_id`, idle for `timeout`, to the AFK channel of
    /// `server_id` now: for one caller on all API processes.
    pub(crate) async fn claim_afk_move(
        &self,
        server_id: Uuid,
        user_id: Uuid,
        timeout: Duration,
    ) -> Result<bool, ApiError> {
        self.voice.claim_afk_move(server_id, user_id, timeout).await
    }

    /// In a voice channel on this socket that is not its server's AFK
    /// channel (GEL-198), and not deafened (#566).
    pub async fn listening(&self, id: ConnId) -> bool {
        self.voice.listening(id).await
    }

    /// Seat this socket in `channel_id`, leaving any other voice room first.
    /// Returns other members (and their pubs) so the handler can snapshot
    /// them onto this socket without waiting for Pub/Sub, and whether the
    /// room was empty before.
    pub async fn join_voice(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
    ) -> Result<super::leases::VoiceJoin, ApiError> {
        self.voice
            .join_voice(
                id,
                user_id,
                server_id,
                channel_id,
                false,
                Moderated::default(),
                None,
            )
            .await
    }

    /// [`Self::join_voice`] for a member a moderator may have muted or
    /// deafened (GEL-145), and with `take_over` moving the call here
    /// (GEL-304): every other socket of the account, on any API process,
    /// loses its seat. `limit` people at most (GEL-158): one more gets
    /// [`ApiError::ChannelFull`] and stays where they sit.
    #[allow(clippy::too_many_arguments)]
    pub async fn seat_voice(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        take_over: bool,
        moderated: Moderated,
        limit: Option<i16>,
    ) -> Result<super::leases::VoiceJoin, ApiError> {
        self.voice
            .join_voice(
                id, user_id, server_id, channel_id, take_over, moderated, limit,
            )
            .await
    }

    /// Whether `user_id` is in `channel_id` or fits in under its user
    /// `limit` (GEL-158), so a media ticket is no way around it.
    pub async fn voice_has_room(
        &self,
        user_id: Uuid,
        channel_id: Uuid,
        limit: i16,
    ) -> Result<bool, ApiError> {
        self.voice.has_room(user_id, channel_id, limit).await
    }

    /// Whether someone sits in voice channel or conversation `channel_id`,
    /// on any process, and whether a place is held for someone who dropped
    /// out.
    pub async fn voice_occupied(&self, channel_id: Uuid) -> Result<Occupied, ApiError> {
        self.voice.occupied(channel_id).await
    }

    /// Which conversations have a call now, of those `dms::calls` read.
    pub fn set_calls(&self, calls: HashSet<Uuid>) {
        *self
            .connections
            .inner
            .calls
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = calls;
    }

    /// Waits until someone left a conversation's call on this process, and
    /// returns which ones since the last time.
    pub async fn calls_left(&self) -> HashSet<Uuid> {
        self.connections.inner.call_left.notified().await;
        std::mem::take(
            &mut *self
                .connections
                .inner
                .calls_left
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// The voice time collected since the last call.
    pub(crate) fn take_voice_time(&self) -> VoiceTime {
        let mut spent = self.connections.inner.voice_time();
        std::mem::take(&mut *spent)
    }

    /// People spent `ms` in voice channel `channel_id`, in `week`.
    pub(crate) fn add_voice_time(&self, channel_id: Uuid, week: chrono::NaiveDate, ms: u64) {
        self.connections.inner.add_voice_time(channel_id, week, ms);
    }

    /// Keeps a place in `channel_id` for `user_id` as long as a seat lease
    /// lasts (GEL-158): a moderator moves them there, full or not.
    pub async fn hold_voice_place(&self, user_id: Uuid, channel_id: Uuid) -> Result<(), ApiError> {
        self.voice.hold_place(user_id, channel_id).await
    }

    /// The channels of `server_id` where `user_id` holds a voice seat, on
    /// any API process.
    pub async fn voice_channels_of(
        &self,
        server_id: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<Uuid>, ApiError> {
        self.voice.voice_channels_of(server_id, user_id).await
    }

    pub async fn leave_voice(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
    ) -> Result<bool, ApiError> {
        self.voice
            .leave_voice(id, user_id, server_id, channel_id)
            .await
    }

    pub async fn set_voice_mute(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.voice
            .set_voice_mute(id, user_id, server_id, channel_id, on)
            .await
    }

    pub async fn set_voice_deafen(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.voice
            .set_voice_deafen(id, user_id, server_id, channel_id, on)
            .await
    }

    pub async fn voice_snapshot(&self, server_id: Uuid) -> Result<Vec<VoiceEntry>, ApiError> {
        self.voice.voice_snapshot(server_id).await
    }

    /// [`Self::voice_snapshot`] with the channels' calls (GEL-162).
    pub async fn voice_roster(&self, server_id: Uuid) -> Result<Roster, ApiError> {
        self.voice.roster(server_id).await
    }

    /// See [`VoiceRoster::set_voice_status`].
    pub async fn set_voice_status(
        &self,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        text: Option<String>,
        clears: bool,
    ) -> Result<super::leases::StatusChange, ApiError> {
        self.voice
            .set_voice_status(user_id, server_id, channel_id, text, clears)
            .await
    }

    /// See [`VoiceRoster::take_place`].
    pub async fn take_room_seat(
        &self,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        seat: u8,
    ) -> Result<super::leases::SeatChange, ApiError> {
        self.voice
            .take_place(user_id, server_id, channel_id, seat)
            .await
    }

    pub async fn set_voice_pub(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        kind: TrackKind,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.voice
            .set_voice_pub(id, user_id, server_id, channel_id, kind, on)
            .await
    }

    pub async fn set_voice_watch(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        owner: Uuid,
        on: bool,
    ) -> Result<bool, ApiError> {
        self.voice
            .set_voice_watch(id, user_id, server_id, channel_id, owner, on)
            .await
    }

    /// See [`VoiceRoster::set_live_limit`].
    pub(super) async fn set_live_limit(
        &self,
        id: ConnId,
        user_id: Uuid,
        server_id: Uuid,
        channel_id: Uuid,
        limit: Option<LiveLimit>,
    ) -> Result<bool, ApiError> {
        self.voice
            .set_live_limit(id, user_id, server_id, channel_id, limit)
            .await
    }

    /// Every server with a voice index in Redis, from any API process.
    pub async fn voice_servers(&self) -> Result<Vec<Uuid>, ApiError> {
        self.voice.voice_servers().await
    }
}

pub(super) fn redis_err(err: redis::RedisError) -> ApiError {
    ApiError::Internal(format!("redis: {err}"))
}

/// Frames for every socket of one account, whatever it subscribed to: its
/// read positions and notification settings (`gb:u:{user}`).
pub(super) const USER_PREFIX: &str = "gb:u:";

/// Revocation notices between API processes, see [`Recheck`].
const RECHECK_CHANNEL: &str = "gb:rv";

/// Frames for every socket on every API process, see [`Gateway::broadcast`].
const BROADCAST_CHANNEL: &str = "gb:all";

/// Which sockets a committed revocation may concern: an account (kick, ban,
/// leave), every socket bound to a server (server delete, lost voice
/// permissions), a channel (delete) or one session (logout, password
/// change). Receivers only check those sockets against the DB.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Recheck {
    #[serde(rename = "u")]
    User(Uuid),
    #[serde(rename = "s")]
    Server(Uuid),
    #[serde(rename = "c")]
    Channel(Uuid),
    #[serde(rename = "k")]
    Session(String),
}

impl Gateway {
    /// Best effort: a socket that misses one catches up with the next REST
    /// snapshot (focus, poll, reconnect).
    pub async fn publish_user(
        &self,
        user: Uuid,
        frame: &super::protocol::UserFrame,
    ) -> Result<(), ApiError> {
        let raw = serde_json::to_string(frame)
            .map_err(|err| ApiError::Internal(format!("serialize user frame: {err}")))?;
        self.connections.ensure_subscriber();
        self.connections
            .publish(&format!("{USER_PREFIX}{user}"), &raw)
            .await
            .map_err(redis_err)
    }

    /// [`Self::publish_user`] for many accounts of one change, in their order
    /// and many per round trip. Returns the accounts whose frame failed.
    pub async fn publish_users(
        &self,
        frames: impl IntoIterator<Item = (Uuid, &super::protocol::UserFrame)>,
    ) -> Vec<(Uuid, ApiError)> {
        self.connections.ensure_subscriber();
        let mut failed = Vec::new();
        let mut commands = Vec::new();
        for (user, frame) in frames {
            match serde_json::to_string(frame) {
                Ok(raw) => {
                    let mut command = redis::cmd("PUBLISH");
                    command.arg(format!("{USER_PREFIX}{user}")).arg(raw);
                    commands.push((user, command));
                }
                Err(err) => failed.push((
                    user,
                    ApiError::Internal(format!("serialize user frame: {err}")),
                )),
            }
        }
        failed.extend(self.connections.run_all(None, commands).await);
        failed
    }

    /// Sends `frame` to every socket on every API process. Call it after
    /// the change is committed. Best effort: a lost frame is logged, and a
    /// client also refetches after it reconnects.
    pub async fn broadcast(&self, frame: super::protocol::BroadcastFrame) {
        let raw = match serde_json::to_string(&frame) {
            Ok(raw) => raw,
            Err(err) => {
                warn!(error = %err, "broadcast frame not serialized");
                return;
            }
        };
        // Bounded like `announce_recheck`: a slow Redis must not hold the
        // response to a change that is committed already.
        let published = tokio::time::timeout(
            Duration::from_millis(500),
            self.connections.publish(BROADCAST_CHANNEL, &raw),
        )
        .await;
        match published {
            Ok(Ok(())) => {}
            Ok(Err(err)) => warn!(error = %err, ?frame, "broadcast frame not published"),
            Err(_) => warn!(?frame, "broadcast frame timed out"),
        }
    }
}

pub fn voice_redis_channel(channel_id: Uuid) -> String {
    format!("{REDIS_PREFIX}v:{channel_id}")
}

/// The `vst` frames of a voice channel (GEL-162). Not on
/// [`voice_redis_channel`], where every message is a [`super::protocol::SigEvent`].
pub(super) const VOICE_STATUS_PREFIX: &str = "gb:vst:";

pub(super) fn voice_status_channel(channel_id: Uuid) -> String {
    format!("{VOICE_STATUS_PREFIX}{channel_id}")
}

/// The `lp` frames of a voice channel (GEL-222).
pub(super) const LIVE_PREVIEW_PREFIX: &str = "gb:lp:";

pub(super) fn live_preview_channel(channel_id: Uuid) -> String {
    format!("{LIVE_PREVIEW_PREFIX}{channel_id}")
}

#[cfg(test)]
mod resilience_tests {
    use super::fanout::CATCH_UP_CAPACITY;
    use super::*;
    fn gateway() -> Gateway {
        Gateway::new(
            redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap(),
            512,
            Duration::from_secs(10),
        )
    }
    fn event(s: Uuid, c: Uuid, n: u64) -> Event {
        Event {
            t: super::super::protocol::EventKind::C,
            s,
            c: Some(c),
            n,
            ep: Some(Uuid::nil()),
            r: None,
            i: None,
            d: None,
        }
    }
    #[tokio::test]
    async fn slow_consumer_and_catch_up_queues_are_bounded_without_blocking_another_socket() {
        let g = gateway();
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let topic = Topic::Channel(c);
        let (tx, rx) = mpsc::channel(2);
        let (slow, closed) = g.attach_session(Uuid::new_v4(), "slow".into(), tx).await;
        let (tx, mut fast_rx) = mpsc::channel(128);
        let (fast, fast_closed) = g.attach_session(Uuid::new_v4(), "fast".into(), tx).await;
        for id in [slow, fast] {
            g.begin_catch_up(id, topic).await;
            g.finish_catch_up(id, topic, 0).await;
        }
        for n in 1..=20 {
            g.connections.deliver(topic, event(s, c, n)).await;
        }
        assert_eq!(*closed.borrow(), Some(Closing::Overflow));
        assert!(fast_closed.borrow().is_none());
        assert!(rx.len() <= 2);
        assert_eq!(fast_rx.len(), 20);
        for n in 1..=20 {
            assert!(matches!(fast_rx.recv().await,Some(ServerFrame::Event { n:got,.. }) if got==n));
        }
        let (tx, _rx) = mpsc::channel(128);
        let (catching, closed) = g
            .attach_session(Uuid::new_v4(), "catching".into(), tx)
            .await;
        g.begin_catch_up(catching, topic).await;
        for n in 1..=256 {
            g.connections.deliver(topic, event(s, c, n)).await;
        }
        assert_eq!(*closed.borrow(), Some(Closing::Overflow));
        assert!(g.queued_len(catching, topic).await <= CATCH_UP_CAPACITY);
        g.detach(slow).await;
        g.detach(fast).await;
        g.detach(catching).await;
    }
    /// Whether the socket still watches a server and holds its membership.
    async fn watched(g: &Gateway, id: ConnId) -> (bool, bool) {
        let sockets = g.connections.inner.sockets.read().await;
        let socket = &sockets[&id];
        (!socket.servers.is_empty(), !socket.access.is_empty())
    }

    #[tokio::test]
    async fn last_unsubscribe_of_a_server_drops_it_unless_a_seat_is_there() {
        let g = gateway();
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (u, s, text, other) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (tx, _rx) = mpsc::channel(128);
        let (id, _) = g.attach_session(u, "prune".into(), tx).await;
        let g = &g;
        let bind = |id| async move {
            if let Some(socket) = g.connections.inner.sockets.write().await.get_mut(&id) {
                socket.access.insert(s, (chrono::Utc::now(), 0));
                socket.voice_rosters.insert(s, Roster::default());
            }
        };
        bind(id).await;
        for topic in [Topic::Server(s), Topic::Channel(text)] {
            g.watch_topic(id, s, topic).await;
            g.begin_catch_up(id, topic).await;
            g.finish_catch_up(id, topic, 0).await;
        }
        g.unsubscribe(id, Topic::Channel(text)).await;
        assert_eq!(
            watched(g, id).await,
            (true, true),
            "the server topic is left"
        );
        g.unsubscribe(id, Topic::Server(s)).await;
        assert_eq!(watched(g, id).await, (false, false));
        assert!(
            g.connections.inner.sockets.read().await[&id]
                .voice_rosters
                .is_empty()
        );
        // No presence or signaling for it any more.
        assert!(
            !g.wants_frame(
                id,
                &ServerFrame::presence(s, u, super::super::protocol::PresenceStatus::Online)
            )
            .await
        );

        // A seat on the server keeps it through the last unsubscribe.
        bind(id).await;
        g.watch_topic(id, s, Topic::Channel(text)).await;
        g.join_voice(id, u, s, other).await.unwrap();
        g.unsubscribe(id, Topic::Channel(text)).await;
        assert_eq!(watched(g, id).await, (true, true));
        g.detach(id).await;
    }

    #[tokio::test]
    async fn recheck_notice_wakes_only_the_sockets_it_names_on_every_process() {
        let (a, b) = (gateway(), gateway());
        a.wait_ready(Duration::from_secs(2)).await.unwrap();
        b.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (u, other, s, c) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let (tx, _rx) = mpsc::channel(128);
        let (mine, _) = b.attach_session(u, "mine".into(), tx).await;
        let (tx, _rx2) = mpsc::channel(128);
        let (theirs, _) = b.attach_session(other, "theirs".into(), tx).await;
        b.watch_topic(theirs, s, Topic::Channel(c)).await;
        b.begin_catch_up(theirs, Topic::Channel(c)).await;
        let mine_signal = b.recheck_signal(mine).await.unwrap();
        let theirs_signal = b.recheck_signal(theirs).await.unwrap();
        let woke = |signal: Arc<tokio::sync::Notify>| async move {
            tokio::time::timeout(Duration::from_secs(5), signal.notified())
                .await
                .is_ok()
        };
        // `recheck_local` wakes under the sockets' write lock, and a wake
        // is kept (`notify_one`) until someone waits: once a read of the
        // sockets got through, a socket the notice named has its wake.
        let not_woken = |signal: &Arc<tokio::sync::Notify>| {
            use futures_util::FutureExt;
            signal.notified().now_or_never().is_none()
        };

        // Published on process `a`, delivered to the sockets of `b`.
        a.announce_recheck(Recheck::User(u)).await;
        assert!(woke(mine_signal.clone()).await);
        b.connections.socket_count().await;
        assert!(not_woken(&theirs_signal));
        a.announce_recheck(Recheck::Channel(c)).await;
        assert!(woke(theirs_signal.clone()).await);
        b.connections.socket_count().await;
        assert!(not_woken(&mine_signal));
        a.announce_recheck(Recheck::Server(s)).await;
        assert!(woke(theirs_signal.clone()).await);
        a.announce_recheck(Recheck::Session("mine".into())).await;
        assert!(woke(mine_signal.clone()).await);
        b.connections.socket_count().await;
        assert!(not_woken(&theirs_signal));
        b.detach(mine).await;
        b.detach(theirs).await;
    }

    /// A channel delete touches only the sockets that hold something of
    /// that channel, and drops the channel's sequenced log with it.
    #[tokio::test]
    async fn revoke_channel_stops_only_its_own_typers_and_drops_its_log() {
        let g = gateway();
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (s, c, typer, bystander) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let topic = Topic::Channel(c);
        let (tx, _rx) = mpsc::channel(128);
        let (typing, _) = g.attach_session(typer, "typer".into(), tx).await;
        g.watch_topic(typing, s, topic).await;
        g.begin_catch_up(typing, topic).await;
        g.finish_catch_up(typing, topic, 0).await;
        g.note_typing(typing, s, c, true).await;
        let (tx, _rx2) = mpsc::channel(128);
        let (other, _) = g.attach_session(bystander, "bystander".into(), tx).await;
        g.publish(EventDraft {
            kind: super::super::protocol::EventKind::C,
            server_id: s,
            channel_id: Some(c),
            entity_id: Some(Uuid::new_v4()),
            delta: None,
        })
        .await
        .unwrap();

        let client = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
        let mut pubsub = client.get_async_pubsub().await.unwrap();
        pubsub
            .subscribe(super::super::protocol::LiveTopic::Typing(c).redis_channel())
            .await
            .unwrap();
        g.revoke_channel(s, c).await.unwrap();
        g.drop_channel_logs(&[c]).await;
        // Redis hands a subscriber the messages in the order it ran their
        // PUBLISH: everything the revoke published comes before this.
        let mut conn = client.get_multiplexed_async_connection().await.unwrap();
        let _: i64 = redis::cmd("PUBLISH")
            .arg(super::super::protocol::LiveTopic::Typing(c).redis_channel())
            .arg("marker")
            .query_async(&mut conn)
            .await
            .unwrap();
        let mut stops = Vec::new();
        {
            let mut messages = pubsub.on_message();
            loop {
                let message = tokio::time::timeout(Duration::from_secs(5), messages.next())
                    .await
                    .expect("the marker arrives")
                    .expect("subscribed");
                let payload = message.get_payload::<String>().unwrap();
                if payload == "marker" {
                    break;
                }
                stops.push(payload);
            }
        }
        assert_eq!(stops.len(), 1, "{stops:?}");
        assert!(stops[0].contains(&typer.to_string()), "{stops:?}");

        let mut conn = client.get_multiplexed_async_connection().await.unwrap();
        let left: i64 = redis::cmd("EXISTS")
            .arg(topic.seq_key())
            .arg(topic.log_key())
            .arg(topic.epoch_key())
            .arg(topic.delivery_key())
            .query_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(left, 0);
        g.detach(typing).await;
        g.detach(other).await;
    }

    #[tokio::test]
    async fn seq_epoch_and_log_snapshot_are_atomic_under_concurrent_publish() {
        let g = gateway();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let writer = g.clone();
        let task = tokio::spawn(async move {
            for _ in 0..128 {
                writer
                    .publish(EventDraft {
                        kind: super::super::protocol::EventKind::C,
                        server_id: s,
                        channel_id: Some(c),
                        entity_id: None,
                        delta: None,
                    })
                    .await
                    .unwrap();
            }
        });
        for _ in 0..128 {
            let (n, ep, plan) = g
                .events
                .catch_up_epoch(Topic::Channel(c), Some(0), None)
                .await
                .unwrap();
            match plan {
                CatchUp::None => assert_eq!(n, 0),
                CatchUp::Replay(events) => {
                    assert_eq!(events.len(), n as usize);
                    assert!(events.iter().all(|event| event.ep == Some(ep)));
                }
                CatchUp::Gap => panic!("atomic snapshot must not invent a gap"),
            }
        }
        task.await.unwrap();
    }
}
