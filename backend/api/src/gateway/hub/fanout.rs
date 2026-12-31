//! The Redis side of the connection table: one `PSUBSCRIBE gb:*`
//! subscriber per process, delivery of its messages to local sockets,
//! and the cached command connection.

use super::*;
use crate::gateway::protocol::{LivePreview, SigEvent, UserFrame, VoiceStatus};

/// The most commands sent to Redis before their answers are awaited, so one
/// large fan-out neither buffers without bound nor holds up what other
/// requests send on the shared connection.
const PIPELINED: usize = 64;

const SUBSCRIBER_RETRY: Duration = Duration::from_millis(200);
pub(super) const CATCH_UP_CAPACITY: usize = 128;

impl ConnTable {
    pub fn ensure_subscriber(&self) {
        if self.inner.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move {
            this.run_subscriber().await;
        });
        let roster = VoiceRoster {
            connections: self.clone(),
        };
        tokio::spawn(async move {
            roster.run_rosters().await;
        });
    }

    pub fn is_ready(&self) -> bool {
        self.inner.subscribed.load(Ordering::SeqCst)
    }

    pub async fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        self.ensure_subscriber();
        let started = tokio::time::Instant::now();
        while started.elapsed() < timeout {
            if self.is_ready() {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Err("redis pub/sub subscriber did not become ready".into())
    }

    /// Keeps the subscriber connected, reconnecting after a short pause.
    pub(super) async fn run_subscriber(&self) {
        loop {
            match self.subscribe_once().await {
                Ok(()) => warn!("redis pub/sub stream ended"),
                Err(err) => debug!(error = %err, "redis pub/sub not ready; retrying"),
            }
            self.inner.subscribed.store(false, Ordering::SeqCst);
            tokio::time::sleep(SUBSCRIBER_RETRY).await;
        }
    }

    pub(in crate::gateway) async fn resync_sockets(&self) {
        let mut sockets = self.inner.sockets.write().await;
        for socket in sockets.values_mut() {
            socket.catching_up.clear();
            socket.epochs.clear();
            socket.send(ServerFrame::Resync);
        }
    }

    pub(super) async fn subscribe_once(&self) -> Result<(), redis::RedisError> {
        let mut pubsub =
            tokio::time::timeout(Duration::from_secs(1), self.redis.get_async_pubsub())
                .await
                .map_err(|_| {
                    redis::RedisError::from(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "Redis PubSub connect",
                    ))
                })??;
        tokio::time::timeout(
            Duration::from_secs(1),
            pubsub.psubscribe(format!("{REDIS_PREFIX}*")),
        )
        .await
        .map_err(|_| {
            redis::RedisError::from(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "Redis PubSub subscribe",
            ))
        })??;
        // Revocation notices published while this process was not subscribed
        // are gone. The resync frame stands in for them: its delivery runs
        // the session and access check like every dequeued batch.
        self.resync_sockets().await;
        self.inner.subscribed.store(true, Ordering::SeqCst);
        debug!("gateway subscribed to redis pub/sub");
        let (mut sink, mut stream) = pubsub.split();
        let mut ping = tokio::time::interval(Duration::from_secs(1));
        loop {
            let msg = tokio::select! {
                message=stream.next()=> match message {Some(message)=>message,None=>break},
                _=ping.tick()=> {
                    tokio::time::timeout(Duration::from_secs(1),sink.ping::<redis::Value>()).await.map_err(|_|redis::RedisError::from(std::io::Error::new(std::io::ErrorKind::TimedOut,"Redis PubSub ping")))??;
                    continue;
                }
            };
            let channel = msg.get_channel_name().to_owned();
            match msg.get_payload::<String>() {
                Ok(raw) => self.deliver_raw(&channel, &raw).await,
                Err(err) => warn!(error = %err, "invalid redis pub/sub payload"),
            }
        }
        Ok(())
    }

    pub(super) async fn deliver_raw(&self, channel: &str, raw: &str) {
        /// `{"op":"dm"|"group","c":…}` ([`super::super::delivery`]).
        #[derive(serde::Deserialize)]
        struct Discovery {
            op: String,
            c: Uuid,
        }
        if channel == RECHECK_CHANNEL {
            match serde_json::from_str::<Recheck>(raw) {
                Ok(target) => {
                    Self::recheck_local(&mut *self.inner.sockets.write().await, &target);
                    self.end_waits(&target);
                }
                Err(_) => warn!(channel, "redis payload is not a recheck notice"),
            }
            return;
        }
        if channel == BROADCAST_CHANNEL {
            match serde_json::from_str::<super::super::protocol::BroadcastFrame>(raw) {
                Ok(frame) => {
                    let frame = ServerFrame::from(frame);
                    for socket in self.inner.sockets.read().await.values() {
                        socket.send(frame.clone());
                    }
                }
                Err(_) => warn!(channel, "redis payload is not a broadcast frame"),
            }
            return;
        }
        if let Some(raw_user) = channel.strip_prefix("gb:dm:") {
            if let (Ok(user), Ok(Discovery { op, c })) = (
                raw_user.parse::<Uuid>(),
                serde_json::from_str::<Discovery>(raw),
            ) {
                let frame = match op.as_str() {
                    "group" => ServerFrame::Group { c },
                    _ => ServerFrame::Dm { c },
                };
                for socket in self
                    .inner
                    .sockets
                    .read()
                    .await
                    .values()
                    .filter(|socket| socket.user_id == user)
                {
                    socket.send(frame.clone());
                }
            }
            return;
        }
        if let Some(raw_user) = channel.strip_prefix(USER_PREFIX) {
            match (
                raw_user.parse::<Uuid>(),
                serde_json::from_str::<UserFrame>(raw),
            ) {
                // Off the subscriber loop, these three: they wait for `voice_ops`.
                (Ok(user), Ok(UserFrame::VoiceMoved { s, c, n })) => {
                    let this = self.clone();
                    tokio::spawn(async move { this.voice_moved(user, s, c, n).await });
                }
                (Ok(user), Ok(UserFrame::VoiceModerated { s, f })) => {
                    let voice = VoiceRoster {
                        connections: self.clone(),
                    };
                    tokio::spawn(async move { voice.apply_moderation(user, s, f).await });
                }
                (Ok(user), Ok(UserFrame::VoiceRemoved { s, c, to, r })) => {
                    let voice = VoiceRoster {
                        connections: self.clone(),
                    };
                    tokio::spawn(async move { voice.remove_seats(user, s, c, to, r).await });
                }
                (Ok(user), Ok(frame)) => {
                    let Some(frame) = frame.for_sockets() else {
                        return;
                    };
                    for socket in self
                        .inner
                        .sockets
                        .read()
                        .await
                        .values()
                        .filter(|socket| socket.user_id == user)
                    {
                        socket.send(frame.clone());
                    }
                }
                _ => warn!(channel, "redis payload is not a user frame"),
            }
            return;
        }
        if let Some(channel_id) = voice_channel_id(channel) {
            match serde_json::from_str::<SigEvent>(raw) {
                Ok(event) => {
                    self.deliver_voice(event.s, channel_id, ServerFrame::sig(event))
                        .await;
                }
                Err(_) => warn!(channel, "redis payload is not a sig frame"),
            }
            return;
        }
        if channel.starts_with(VOICE_STATUS_PREFIX) {
            match serde_json::from_str::<VoiceStatus>(raw) {
                Ok(status) => {
                    let (s, c) = (status.s, status.c);
                    self.deliver_voice(s, c, status.into()).await;
                }
                Err(_) => warn!(channel, "redis payload is not a voice status"),
            }
            return;
        }
        if channel.starts_with(LIVE_PREVIEW_PREFIX) {
            match serde_json::from_str::<LivePreview>(raw) {
                Ok(preview) => {
                    let (s, c) = (preview.s, preview.c);
                    self.deliver_voice(s, c, preview.into()).await;
                }
                Err(_) => warn!(channel, "redis payload is not a live preview notice"),
            }
            return;
        }
        if self.deliver_whiteboard(channel, raw).await {
            return;
        }
        if let Some(live) = LiveTopic::from_redis_channel(channel) {
            match serde_json::from_str::<super::super::protocol::LiveFrame>(raw) {
                Ok(frame) => self.deliver_live(live, frame.into()).await,
                Err(err) => warn!(channel, error = %err, "redis payload is not a live frame"),
            }
            return;
        }
        let Some(topic) = Topic::from_redis_channel(channel) else {
            return;
        };
        let Ok(event) = serde_json::from_str::<Event>(raw) else {
            warn!(channel, "redis payload is not a compact event");
            return;
        };
        self.deliver(topic, event).await;
    }

    /// A take-over stamped `n` (GEL-304): every local socket of `user` but
    /// the taker, and any later one, leaves its seats and hears where the
    /// call went. A socket that no longer reads loses its seat all the same.
    pub(in crate::gateway) async fn voice_moved(&self, user: Uuid, s: Uuid, c: Uuid, n: u64) {
        let _guard = self.inner.voice_ops.lock().await;
        let mut moved = Vec::new();
        let mut seats = Vec::new();
        for (id, socket) in self.inner.sockets.write().await.iter_mut() {
            if socket.user_id != user
                || socket
                    .rooms
                    .values()
                    .any(|seat| seat.taken.is_some_and(|taken| taken >= n))
            {
                continue;
            }
            seats.extend(socket.rooms.drain());
            moved.push(*id);
        }
        let voice = VoiceRoster {
            connections: self.clone(),
        };
        for (channel_id, seat) in seats {
            if let Err(err) = voice
                .drop_seat(user, channel_id, seat, SeatExit::Leave)
                .await
            {
                warn!(error = err.code(), "voice seat not dropped on a take-over");
            }
        }
        let sockets = self.inner.sockets.read().await;
        for id in moved {
            if let Some(socket) = sockets.get(&id) {
                socket.send(ServerFrame::VoiceMoved { s, c });
            }
        }
    }

    /// A frame about voice channel `channel_id` to whoever follows its
    /// server or sits in it; a Live's limit only to the latter (GEL-226).
    async fn deliver_voice(&self, server_id: Uuid, channel_id: Uuid, frame: ServerFrame) {
        let room_only = matches!(frame, ServerFrame::Sig { t: SigKind::Q, .. });
        let sockets = self.inner.sockets.read().await;
        for socket in sockets.values() {
            let in_room = socket.rooms.contains_key(&channel_id);
            if in_room || (!room_only && socket.servers.contains(&server_id)) {
                socket.send(frame.clone());
            }
        }
    }

    pub(super) async fn deliver_live(&self, live: LiveTopic, frame: ServerFrame) {
        let sockets = self.inner.sockets.read().await;
        for socket in sockets.values() {
            let want = match live {
                LiveTopic::Presence(server_id) => socket.servers.contains(&server_id),
                LiveTopic::Typing(channel_id) => {
                    socket.topics.contains(&Topic::Channel(channel_id))
                }
            };
            if want {
                socket.send(frame.clone());
            }
        }
    }

    pub(super) async fn deliver(&self, topic: Topic, event: Event) {
        let mut sockets = self.inner.sockets.write().await;
        for socket in sockets.values_mut() {
            if !socket.topics.contains(&topic) {
                continue;
            }
            if socket.closed.borrow().is_some() {
                continue;
            }
            let buffered: usize = socket.catching_up.values().map(Vec::len).sum();
            if let Some(buf) = socket.catching_up.get_mut(&topic) {
                if buffered >= CATCH_UP_CAPACITY {
                    socket.catching_up.clear();
                    socket.overflowed();
                    continue;
                }
                buf.push(event.clone());
                continue;
            }
            if let Some(epoch) = event.ep
                && socket
                    .epochs
                    .insert(topic, epoch)
                    .is_some_and(|previous| previous != epoch)
            {
                socket.send(ServerFrame::gap(event.s, event.c).with_epoch(epoch));
            }
            socket.send(ServerFrame::event(event.clone()));
        }
    }

    pub(super) async fn redis_conn(
        &self,
    ) -> Result<redis::aio::MultiplexedConnection, redis::RedisError> {
        let mut slot = self.inner.conn.lock().await;
        if let Some(conn) = slot.as_ref() {
            return Ok(conn.clone());
        }
        let conn = self
            .redis
            .get_multiplexed_async_connection_with_config(
                &redis::AsyncConnectionConfig::new()
                    .set_response_timeout(Some(Duration::from_secs(1)))
                    .set_connection_timeout(Some(Duration::from_secs(1))),
            )
            .await?;
        *slot = Some(conn.clone());
        Ok(conn)
    }

    pub(super) async fn reset_conn(&self) {
        *self.inner.conn.lock().await = None;
    }

    /// One `PUBLISH` through [`Self::with_conn`].
    pub(in crate::gateway) async fn publish(
        &self,
        channel: &str,
        raw: &str,
    ) -> Result<(), redis::RedisError> {
        self.with_conn(|mut conn| async move {
            redis::cmd("PUBLISH")
                .arg(channel)
                .arg(raw)
                .query_async(&mut conn)
                .await
        })
        .await
    }

    pub(in crate::gateway) async fn with_conn<T, F, Fut>(
        &self,
        mut op: F,
    ) -> Result<T, redis::RedisError>
    where
        F: FnMut(redis::aio::MultiplexedConnection) -> Fut,
        Fut: std::future::Future<Output = Result<T, redis::RedisError>>,
    {
        let conn = self.redis_conn().await?;
        match op(conn).await {
            Ok(value) => Ok(value),
            Err(err) if err.is_connection_dropped() || err.is_io_error() => {
                self.reset_conn().await;
                let conn = self.redis_conn().await?;
                op(conn).await
            }
            Err(err) => Err(err),
        }
    }

    /// Runs `commands` in their order, [`PIPELINED`] per round trip, each with
    /// `prelude` ahead of it. Returns the ones that failed, by the id they came
    /// with: one that Redis refuses does not stop the others. When the
    /// connection fails, the commands under way are sent again one by one, so a
    /// Redis that stands still costs the one it takes too long for and not all
    /// of them. Some may then run twice, so commands must be safe to repeat.
    pub(super) async fn run_all(
        &self,
        prelude: Option<redis::Cmd>,
        commands: Vec<(Uuid, redis::Cmd)>,
    ) -> Vec<(Uuid, ApiError)> {
        let mut failed = Vec::new();
        for chunk in commands.chunks(PIPELINED) {
            let together = match self.redis_conn().await {
                Ok(conn) => run_pipeline(conn, prelude.as_ref(), chunk).await,
                Err(err) => Err(err),
            };
            if let Ok(refused) = together {
                failed.extend(refused);
                continue;
            }
            self.reset_conn().await;
            for one in chunk.chunks(1) {
                let alone = self
                    .with_conn(|conn| run_pipeline(conn, prelude.as_ref(), one))
                    .await;
                match alone {
                    Ok(refused) => failed.extend(refused),
                    Err(err) => failed.push((one[0].0, redis_err(err))),
                }
            }
        }
        failed
    }
}

/// One round trip: the commands Redis refused, or the connection's failure.
async fn run_pipeline(
    mut conn: redis::aio::MultiplexedConnection,
    prelude: Option<&redis::Cmd>,
    commands: &[(Uuid, redis::Cmd)],
) -> Result<Vec<(Uuid, ApiError)>, redis::RedisError> {
    let mut pipe = redis::pipe();
    pipe.ignore_errors();
    if let Some(prelude) = prelude {
        pipe.add_command(prelude.clone()).ignore();
    }
    for (_, command) in commands {
        pipe.add_command(command.clone());
    }
    let answers: Vec<redis::RedisResult<redis::Value>> = pipe.query_async(&mut conn).await?;
    Ok(commands
        .iter()
        .zip(answers)
        .filter_map(|((id, _), answer)| Some((*id, redis_err(answer.err()?))))
        .collect())
}

fn voice_channel_id(name: &str) -> Option<Uuid> {
    let rest = name.strip_prefix(REDIS_PREFIX)?;
    let (kind, id) = rest.split_once(':')?;
    if kind != "v" {
        return None;
    }
    Uuid::parse_str(id).ok()
}
