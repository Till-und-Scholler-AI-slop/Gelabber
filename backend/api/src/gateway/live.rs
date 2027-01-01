//! Presence and typing on Redis keys + ephemeral Pub/Sub (issue 8).
//!
//! Keys carry a TTL. Fan-out is `PUBLISH` without `INCR` — these frames
//! never enter the chat replay log and never bump a topic seq.

use std::collections::HashSet;
use std::time::Duration;

use uuid::Uuid;

use super::hub::{ConnId, Gateway, LeaveWait};
use super::protocol::{
    LiveTopic, PresenceEntry, PresenceMode, PresenceStatus, REDIS_PREFIX, ServerFrame,
};
use crate::error::ApiError;
use crate::typing_style::TypingStyle;

/// A member connected to a server ([`Gateway::present_members`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Present {
    pub u: Uuid,
    /// Invisible by hand (#590): connected, but shown to nobody.
    pub invisible: bool,
}

/// Set one connection's status, or drop the connection (empty status), and
/// recompute the user aggregate. Status `w`: the socket is gone and only
/// waits to go offline (GEL-1080). Its letter turns into a capital, and so
/// does the aggregate's while every connection waits: shown as before, but
/// `@here` passes over it (GEL-1082).
/// KEYS: conn, user, conn-index, mode. ARGV: status, ttl_ms, conn-key.
/// Returns the previous and new aggregate and the manual mode (#590), read
/// in the same step, so what others are shown follows from one state.
const SET_PRESENCE_LUA: &str = r#"
if ARGV[1] == '' then
  redis.call('DEL', KEYS[1])
  redis.call('SREM', KEYS[3], ARGV[3])
elseif ARGV[1] == 'w' then
  local st = redis.call('GET', KEYS[1])
  if st then
    redis.call('SET', KEYS[1], string.upper(st), 'PX', ARGV[2])
    redis.call('PEXPIRE', KEYS[3], ARGV[2])
  end
else
  redis.call('SET', KEYS[1], ARGV[1], 'PX', ARGV[2])
  redis.call('SADD', KEYS[3], ARGV[3])
  redis.call('PEXPIRE', KEYS[3], ARGV[2])
end
local prev = redis.call('GET', KEYS[2])
if not prev then prev = 'x' end
local members = redis.call('SMEMBERS', KEYS[3])
local online = false
local any = false
local live = false
for _, k in ipairs(members) do
  local st = redis.call('GET', k)
  if st then
    any = true
    if string.lower(st) == 'o' then online = true end
    if st == string.lower(st) then live = true end
  else
    redis.call('SREM', KEYS[3], k)
  end
end
local agg
if not any then
  redis.call('DEL', KEYS[2])
  agg = 'x'
else
  agg = online and 'o' or 'i'
  if not live then agg = string.upper(agg) end
  redis.call('SET', KEYS[2], agg, 'PX', ARGV[2])
end
return {prev, agg, redis.call('GET', KEYS[4]) or ''}
"#;

/// Replace the manual mode (#590). KEYS: mode, user. ARGV: the mode letter
/// (empty: automatic, no key), its lifetime in ms (0: until changed).
/// Returns the mode it replaced and the sockets' aggregate.
const SET_MODE_LUA: &str = r#"
local old = redis.call('GET', KEYS[1]) or ''
if ARGV[1] == '' then
  redis.call('DEL', KEYS[1])
elseif tonumber(ARGV[2]) > 0 then
  redis.call('SET', KEYS[1], ARGV[1], 'PX', ARGV[2])
else
  redis.call('SET', KEYS[1], ARGV[1])
end
return {old, redis.call('GET', KEYS[2]) or 'x'}
"#;

/// Remove server-set members whose status is gone, checked in one atomic
/// step. KEYS: server set, then one status key per candidate. ARGV: the
/// candidate members, aligned with KEYS[2..].
///
/// A snapshot that read "no status" can race an announce that writes the
/// status for a member already in the set (its SADD is then a no-op). The
/// re-check here keeps that member instead of removing it for good.
/// Returns the members it removed.
const PRUNE_STALE_LUA: &str = r#"
local removed = {}
for i = 2, #KEYS do
  if redis.call('EXISTS', KEYS[i]) == 0 and redis.call('SREM', KEYS[1], ARGV[i - 1]) == 1 then
    table.insert(removed, ARGV[i - 1])
  end
end
return removed
"#;

/// A member joined a server (GEL-164): add a connected account to its
/// presence set, no socket needed. KEYS: user status, server set, the
/// user's servers, mode. ARGV: user id, server id, ttl_ms. Not connected (no
/// status): writes nothing and returns `{'', '', 0}`. Otherwise returns the
/// status, the manual mode (#590) and whether the user is new in the set.
const ANNOUNCE_MEMBER_LUA: &str = r#"
local st = redis.call('GET', KEYS[1])
if not st then
  return {'', '', 0}
end
local added = redis.call('SADD', KEYS[2], ARGV[1])
redis.call('SADD', KEYS[3], ARGV[2])
redis.call('PEXPIRE', KEYS[2], ARGV[3])
redis.call('PEXPIRE', KEYS[3], ARGV[3])
return {st, redis.call('GET', KEYS[4]) or '', added}
"#;

/// Refresh TTLs without changing status. Empty string = key was gone.
const TOUCH_PRESENCE_LUA: &str = r#"
local st = redis.call('GET', KEYS[1])
if not st then
  return ''
end
redis.call('PEXPIRE', KEYS[1], ARGV[1])
redis.call('PEXPIRE', KEYS[2], ARGV[1])
redis.call('PEXPIRE', KEYS[3], ARGV[1])
return st
"#;

fn conn_key(user_id: Uuid, conn: ConnId) -> String {
    format!("{REDIS_PREFIX}p:c:{user_id}:{}", conn.redis_id())
}

fn user_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:u:{user_id}")
}

fn conn_index_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:n:{user_id}")
}

/// The account's manual mode (#590) as one letter (`i`, `d`, `v`), with the
/// mode's end as its expiry; no key is automatic. `users.presence_mode` is
/// the record, this the copy the presence scripts read.
pub(super) fn mode_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:m:{user_id}")
}

/// Set once the manual mode's copy was checked against the record (#590).
fn mode_check_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:mc:{user_id}")
}

/// A day: an account's copy is checked again at least that often.
const MODE_CHECK_MS: i64 = 24 * 60 * 60 * 1000;
/// How long a check may stay `pending` before another socket claims it.
const MODE_CHECK_PENDING_MS: i64 = 30 * 1000;

/// Claims the check (`pending`) unless one is under way or done; returns
/// `claimed`, `pending` or `done`.
const CLAIM_MODE_CHECK_LUA: &str = r#"
if redis.call('SET', KEYS[1], 'pending', 'NX', 'PX', ARGV[1]) then
  return 'claimed'
end
return redis.call('GET', KEYS[1]) or 'claimed'
"#;

/// Where the manual mode's check against the record stands (#590).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeCheck {
    /// This socket checks.
    Claimed,
    /// Another socket is checking: this one checks too, after it.
    Pending,
    /// Checked; nothing to do.
    Done,
}

fn server_set_key(server_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:s:{server_id}")
}

fn user_servers_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}p:u:{user_id}:s")
}

/// Sockets of a user whose page is in front (focused and visible), as a
/// sorted set: member the socket, score when its claim runs out (Unix ms).
/// Web Push (#243) skips a user with one of them.
fn focus_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}fx:{user_id}")
}

/// What each socket of a user says about announcing messages (GEL-125), as
/// a hash: field the socket, value `until|front|channel|native` with
/// `until` when the claim runs out (Unix ms) and `-` for no channel.
fn notifier_key(user_id: Uuid) -> String {
    format!("{REDIS_PREFIX}nf:{user_id}")
}

/// One socket's part in announcing the account's messages (GEL-125).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Notifier {
    /// The page is in front (focused and visible).
    pub front: bool,
    /// The conversation it shows, if any.
    pub channel: Option<Uuid>,
    /// It shows system notifications itself (the desktop app with them on).
    pub native: bool,
}

impl Notifier {
    /// Whether it tells the account anything.
    pub fn says_anything(&self) -> bool {
        (self.front && self.channel.is_some()) || self.native
    }

    fn encode(&self, until: i64) -> String {
        let channel = self
            .channel
            .map_or_else(|| "-".to_owned(), |c| c.to_string());
        format!(
            "{until}|{}|{channel}|{}",
            u8::from(self.front),
            u8::from(self.native)
        )
    }

    /// The claim and when it runs out; `None` for a value it cannot read.
    fn decode(raw: &str) -> Option<(i64, Notifier)> {
        let mut parts = raw.split('|');
        let until = parts.next()?.parse().ok()?;
        let front = parts.next()? == "1";
        let channel = match parts.next()? {
            "-" => None,
            id => Some(id.parse().ok()?),
        };
        let native = parts.next()? == "1";
        Some((
            until,
            Notifier {
                front,
                channel,
                native,
            },
        ))
    }
}

/// What the account's `nf` frame says: the conversations shown in front
/// (sorted, once each) and whether a native client is connected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notifiers {
    pub front: Vec<Uuid>,
    pub native: bool,
}

impl Notifiers {
    /// The account's view from its sockets' claims that still hold at `now`.
    pub fn of<'a>(claims: impl IntoIterator<Item = &'a str>, now: i64) -> Self {
        let mut view = Notifiers::default();
        for (until, claim) in claims.into_iter().filter_map(Notifier::decode) {
            if until <= now {
                continue;
            }
            if claim.front
                && let Some(channel) = claim.channel
            {
                view.front.push(channel);
            }
            view.native |= claim.native;
        }
        view.front.sort_unstable();
        view.front.dedup();
        view
    }

    pub fn is_empty(&self) -> bool {
        self.front.is_empty() && !self.native
    }
}

/// The user aggregate around one write: what others were shown before and
/// are shown now (the manual mode applied), and whether any socket is left.
struct Aggregate {
    prev: PresenceStatus,
    now: PresenceStatus,
    connected: bool,
    /// The manual mode read in the same step.
    mode: PresenceMode,
}

impl Aggregate {
    fn from_script((prev, agg, mode): (String, String, String)) -> Self {
        let mode = PresenceMode::from_redis(&mode);
        let agg = parse_st(&agg);
        Self {
            prev: parse_st(&prev).shown(mode),
            now: agg.shown(mode),
            connected: agg != PresenceStatus::Offline,
            mode,
        }
    }
}

fn ttl_ms(d: std::time::Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX).max(1)
}

impl Gateway {
    /// This socket's page came to the front (`on`) or left it. A claim runs
    /// out on its own after `ttl` unless renewed: a socket that dies without
    /// a word does not keep push away for long.
    pub async fn set_focus(
        &self,
        user_id: Uuid,
        id: ConnId,
        on: bool,
        ttl: std::time::Duration,
    ) -> Result<(), ApiError> {
        let key = focus_key(user_id);
        let member = id.redis_id().to_string();
        let now = chrono::Utc::now().timestamp_millis();
        let until = now + ttl_ms(ttl);
        let px = ttl_ms(ttl);
        self.with_redis(|mut conn| {
            let key = key.clone();
            let member = member.clone();
            async move {
                let mut pipe = redis::pipe();
                if on {
                    // Renewals keep the key alive, so claims of sockets that
                    // died go here rather than with the key.
                    pipe.cmd("ZREMRANGEBYSCORE")
                        .arg(&key)
                        .arg("-inf")
                        .arg(now)
                        .ignore();
                    pipe.cmd("ZADD").arg(&key).arg(until).arg(&member).ignore();
                    pipe.cmd("PEXPIRE").arg(&key).arg(px).ignore();
                } else {
                    pipe.cmd("ZREM").arg(&key).arg(&member).ignore();
                }
                pipe.query_async::<()>(&mut conn).await
            }
        })
        .await
        .map_err(super::hub::redis_err)
    }

    /// This socket's part in announcing messages (GEL-125). A claim runs
    /// out after `ttl` unless renewed, like a focus claim; one that says
    /// nothing is removed.
    pub async fn set_notifier(
        &self,
        user_id: Uuid,
        id: ConnId,
        notifier: Notifier,
        ttl: std::time::Duration,
    ) -> Result<(), ApiError> {
        let key = notifier_key(user_id);
        let member = id.redis_id().to_string();
        let until = chrono::Utc::now().timestamp_millis() + ttl_ms(ttl);
        let px = ttl_ms(ttl);
        self.with_redis(|mut conn| {
            let key = key.clone();
            let member = member.clone();
            async move {
                let mut pipe = redis::pipe();
                if notifier.says_anything() {
                    pipe.cmd("HSET")
                        .arg(&key)
                        .arg(&member)
                        .arg(notifier.encode(until))
                        .ignore();
                    pipe.cmd("PEXPIRE").arg(&key).arg(px).ignore();
                } else {
                    pipe.cmd("HDEL").arg(&key).arg(&member).ignore();
                }
                pipe.query_async::<()>(&mut conn).await
            }
        })
        .await
        .map_err(super::hub::redis_err)
    }

    /// The account's `nf` view right now (GEL-125).
    pub async fn notifiers(&self, user_id: Uuid) -> Result<Notifiers, ApiError> {
        let key = notifier_key(user_id);
        let claims: Vec<String> = self
            .with_redis(|mut conn| {
                let key = key.clone();
                async move { redis::cmd("HVALS").arg(&key).query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(Notifiers::of(
            claims.iter().map(String::as_str),
            chrono::Utc::now().timestamp_millis(),
        ))
    }

    /// Tells every socket of the account who announces its messages now.
    pub async fn publish_notifiers(&self, user_id: Uuid) -> Result<(), ApiError> {
        let Notifiers { front, native } = self.notifiers(user_id).await?;
        self.publish_user(
            user_id,
            &super::protocol::UserFrame::Notifiers { front, native },
        )
        .await
    }

    /// Whether any page of the user is in front right now.
    pub async fn has_focus(&self, user_id: Uuid) -> Result<bool, ApiError> {
        Ok(self.in_front(&[user_id]).await?.contains(&user_id))
    }

    /// Which of `users` have a page in front right now, in one round trip.
    pub async fn in_front(
        &self,
        users: &[Uuid],
    ) -> Result<std::collections::HashSet<Uuid>, ApiError> {
        if users.is_empty() {
            return Ok(Default::default());
        }
        let now = chrono::Utc::now().timestamp_millis();
        let counts: Vec<i64> = self
            .with_redis(|mut conn| {
                let mut pipe = redis::pipe();
                for user in users {
                    pipe.cmd("ZCOUNT")
                        .arg(focus_key(*user))
                        .arg(format!("({now}"))
                        .arg("+inf");
                }
                async move { pipe.query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(users
            .iter()
            .zip(counts)
            .filter(|(_, count)| *count > 0)
            .map(|(user, _)| *user)
            .collect())
    }

    /// Which of `users` have a socket on this process that is in front and
    /// subscribed to `channel_id`, in one round trip. A page in front that
    /// shows another server does not follow this channel and still gets the
    /// push; a socket on another process counts as not in front.
    pub async fn in_front_in(
        &self,
        users: &[Uuid],
        channel_id: Uuid,
    ) -> Result<HashSet<Uuid>, ApiError> {
        let wanted: HashSet<Uuid> = users.iter().copied().collect();
        let topic = super::protocol::Topic::Channel(channel_id);
        let candidates: Vec<(Uuid, String)> = self
            .connections
            .inner
            .sockets
            .read()
            .await
            .iter()
            .filter(|(_, socket)| {
                wanted.contains(&socket.user_id) && socket.topics.contains(&topic)
            })
            .map(|(id, socket)| (socket.user_id, id.redis_id().to_string()))
            .collect();
        if candidates.is_empty() {
            return Ok(HashSet::new());
        }
        let now = chrono::Utc::now().timestamp_millis();
        let scores: Vec<Option<f64>> = self
            .with_redis(|mut conn| {
                let mut pipe = redis::pipe();
                for (user, member) in &candidates {
                    pipe.cmd("ZSCORE").arg(focus_key(*user)).arg(member);
                }
                async move { pipe.query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(candidates
            .into_iter()
            .zip(scores)
            .filter(|(_, until)| until.is_some_and(|until| until > now as f64))
            .map(|((user, _), _)| user)
            .collect())
    }

    /// Which of `users` have a page in front that claims `channel_id` as
    /// the conversation it shows (the focus claim's `c`, GEL-125), in one
    /// round trip. Unlike [`Self::in_front_in`] a subscription is not
    /// enough: a voice channel's page follows its channel with the chat
    /// closed and claims it only while the chat is open (GEL-510).
    pub async fn showing(
        &self,
        users: &[Uuid],
        channel_id: Uuid,
    ) -> Result<HashSet<Uuid>, ApiError> {
        if users.is_empty() {
            return Ok(HashSet::new());
        }
        let claims: Vec<Vec<String>> = self
            .with_redis(|mut conn| {
                let mut pipe = redis::pipe();
                for user in users {
                    pipe.cmd("HVALS").arg(notifier_key(*user));
                }
                async move { pipe.query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        let now = chrono::Utc::now().timestamp_millis();
        Ok(users
            .iter()
            .zip(claims)
            .filter(|(_, claims)| {
                Notifiers::of(claims.iter().map(String::as_str), now)
                    .front
                    .contains(&channel_id)
            })
            .map(|(user, _)| *user)
            .collect())
    }

    /// Mark this connection online/idle and fan-out if the user aggregate changed.
    pub async fn set_conn_status(
        &self,
        id: ConnId,
        status: PresenceStatus,
    ) -> Result<PresenceStatus, ApiError> {
        let Some((user_id, local)) = self.socket_meta(id).await else {
            return Ok(status);
        };
        if matches!(status, PresenceStatus::Offline) {
            return self.drop_conn_presence(id, user_id, &local).await;
        }
        let agg = self.write_presence(user_id, id, status.as_str()).await?;
        if agg.prev != agg.now {
            let servers = self.presence_targets(user_id, &local).await?;
            self.broadcast_presence(user_id, agg.now, &servers).await?;
        }
        Ok(agg.now)
    }

    /// The account's manual mode changed (#590): store the copy the presence
    /// scripts read, then tell every server it is on what it shows now. The
    /// mode runs out on its own at `until`; the sweep in `crate::presence`
    /// announces that.
    pub async fn set_presence_mode(
        &self,
        user_id: Uuid,
        mode: PresenceMode,
        until: Option<chrono::DateTime<chrono::Utc>>,
    ) -> Result<(), ApiError> {
        let lifetime = match until {
            None => 0,
            Some(until) => (until - chrono::Utc::now()).num_milliseconds(),
        };
        // Already over: automatic, as the record reads from now on.
        let mode = if until.is_some() && lifetime <= 0 {
            PresenceMode::Auto
        } else {
            mode
        };
        let (old, agg): (String, String) = self
            .with_redis(|mut conn| async move {
                redis::Script::new(SET_MODE_LUA)
                    .key(mode_key(user_id))
                    .key(user_key(user_id))
                    .arg(mode.redis().unwrap_or(""))
                    .arg(lifetime.max(0))
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(super::hub::redis_err)?;
        let agg = parse_st(&agg);
        let before = agg.shown(PresenceMode::from_redis(&old));
        let after = agg.shown(mode);
        if before != after {
            let servers = self.presence_targets(user_id, &HashSet::new()).await?;
            self.broadcast_presence(user_id, after, &servers).await?;
        }
        Ok(())
    }

    /// A mode ran out (#590): its Redis copy is gone by now, so the members
    /// are told what `old` hid, from what the sockets report.
    pub async fn presence_mode_ended(
        &self,
        user_id: Uuid,
        old: PresenceMode,
    ) -> Result<(), ApiError> {
        let (_, agg): (String, String) = self
            .with_redis(|mut conn| async move {
                redis::Script::new(SET_MODE_LUA)
                    .key(mode_key(user_id))
                    .key(user_key(user_id))
                    .arg("")
                    .arg(0)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(super::hub::redis_err)?;
        let agg = parse_st(&agg);
        let (before, after) = (agg.shown(old), agg.shown(PresenceMode::Auto));
        if before != after {
            let servers = self.presence_targets(user_id, &HashSet::new()).await?;
            self.broadcast_presence(user_id, after, &servers).await?;
        }
        Ok(())
    }

    /// Whether the manual mode's copy still has to be checked against the
    /// record: claimed once per Redis lifetime and account (a day at most),
    /// as the marker goes with the copy when Redis restarts.
    pub async fn claim_mode_check(&self, user_id: Uuid) -> Result<ModeCheck, ApiError> {
        let state: String = self
            .with_redis(|mut conn| async move {
                redis::Script::new(CLAIM_MODE_CHECK_LUA)
                    .key(mode_check_key(user_id))
                    .arg(MODE_CHECK_PENDING_MS)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(match state.as_str() {
            "claimed" => ModeCheck::Claimed,
            "pending" => ModeCheck::Pending,
            _ => ModeCheck::Done,
        })
    }

    /// The copy matches the record: later sockets skip the check.
    pub async fn finish_mode_check(&self, user_id: Uuid) -> Result<(), ApiError> {
        self.with_redis(|mut conn| async move {
            redis::cmd("SET")
                .arg(mode_check_key(user_id))
                .arg("done")
                .arg("PX")
                .arg(MODE_CHECK_MS)
                .query_async::<()>(&mut conn)
                .await
        })
        .await
        .map_err(super::hub::redis_err)?;
        Ok(())
    }

    pub async fn drop_mode_check(&self, user_id: Uuid) -> Result<(), ApiError> {
        self.with_redis(|mut conn| async move {
            redis::cmd("DEL")
                .arg(mode_check_key(user_id))
                .query_async::<i64>(&mut conn)
                .await
        })
        .await
        .map_err(super::hub::redis_err)?;
        Ok(())
    }

    /// The manual mode the presence scripts see now; automatic without Redis.
    pub async fn presence_mode(&self, user_id: Uuid) -> Result<PresenceMode, ApiError> {
        let raw: Option<String> = self
            .with_redis(|mut conn| async move {
                redis::cmd("GET")
                    .arg(mode_key(user_id))
                    .query_async(&mut conn)
                    .await
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(raw.map_or(PresenceMode::Auto, |raw| PresenceMode::from_redis(&raw)))
    }

    /// Heartbeat: keep Redis keys alive without flipping idle → online.
    pub async fn touch_presence(&self, id: ConnId) -> Result<(), ApiError> {
        let Some((user_id, servers)) = self.socket_meta(id).await else {
            return Ok(());
        };
        let ck = conn_key(user_id, id);
        let uk = user_key(user_id);
        let nk = conn_index_key(user_id);
        let px = ttl_ms(self.presence_ttl());
        let st: String = self
            .with_redis(|mut conn| {
                let ck = ck.clone();
                let uk = uk.clone();
                let nk = nk.clone();
                async move {
                    redis::Script::new(TOUCH_PRESENCE_LUA)
                        .key(ck)
                        .key(uk)
                        .key(nk)
                        .arg(px)
                        .invoke_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(super::hub::redis_err)?;
        if st.is_empty() {
            return Ok(());
        }
        let targets = self.presence_targets(user_id, &servers).await?;
        self.expire_server_sets(user_id, &targets).await?;
        Ok(())
    }

    /// Mark this connection online and add the user to each server's
    /// presence set, in one round trip whatever their number (GEL-164: a
    /// socket is announced on every server of its account when it starts).
    /// Publishes at most one frame per server: an aggregate change already
    /// reaches every server, otherwise a first announce on a server
    /// publishes the current status there.
    ///
    /// Order matters. The status is written before the SADD: a concurrent
    /// `presence_snapshot` treats a set member without status as stale and
    /// removes it, which would hide this user from every later snapshot.
    /// (A member already in the set with an expired status is covered by
    /// the snapshot itself, which re-checks the status atomically before
    /// removing anyone.)
    /// The publishes follow the SADD, so a concurrent snapshot either lists
    /// the user or its socket receives the frame.
    pub async fn announce_servers(&self, id: ConnId, server_ids: &[Uuid]) -> Result<(), ApiError> {
        let Some((user_id, local)) = self.socket_meta(id).await else {
            return Ok(());
        };
        // Also for no server: the account's status exists from connect on.
        let agg = self
            .write_presence(user_id, id, PresenceStatus::Online.as_str())
            .await?;
        let added: Vec<i64> = if server_ids.is_empty() {
            Vec::new()
        } else {
            let px = ttl_ms(self.presence_ttl());
            let uid = user_id.to_string();
            let usk = user_servers_key(user_id);
            let sids: Vec<String> = server_ids.iter().map(Uuid::to_string).collect();
            self.with_redis(|mut conn| {
                let mut pipe = redis::pipe();
                for server_id in server_ids {
                    let sk = server_set_key(*server_id);
                    // The one reply kept: whether this user is new there.
                    pipe.cmd("SADD").arg(&sk).arg(&uid);
                    pipe.cmd("PEXPIRE").arg(&sk).arg(px).ignore();
                }
                pipe.cmd("SADD").arg(&usk).arg(&sids).ignore();
                pipe.cmd("PEXPIRE").arg(&usk).arg(px).ignore();
                async move { pipe.query_async::<Vec<i64>>(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?
        };
        if agg.prev != agg.now {
            let mut servers = self.presence_targets(user_id, &local).await?;
            servers.extend(server_ids.iter().copied());
            self.broadcast_presence(user_id, agg.now, &servers).await?;
        } else if agg.now != PresenceStatus::Offline {
            // Invisible: the servers' members have nothing to hear.
            let first: Vec<Uuid> = server_ids
                .iter()
                .zip(added)
                .filter(|(_, added)| *added == 1)
                .map(|(server_id, _)| *server_id)
                .collect();
            self.publish_presence_on(user_id, agg.now, &first).await?;
        }
        Ok(())
    }

    /// A member joined `server_id` (GEL-164): an account connected anywhere
    /// is shown there at once, without opening it. The caller holds the
    /// server row, so this cannot follow a removal of the member.
    pub async fn announce_member(&self, user_id: Uuid, server_id: Uuid) -> Result<(), ApiError> {
        let px = ttl_ms(self.presence_ttl());
        let (status, mode, added): (String, String, i64) = self
            .with_redis(|mut conn| async move {
                redis::Script::new(ANNOUNCE_MEMBER_LUA)
                    .key(user_key(user_id))
                    .key(server_set_key(server_id))
                    .key(user_servers_key(user_id))
                    .key(mode_key(user_id))
                    .arg(user_id.to_string())
                    .arg(server_id.to_string())
                    .arg(px)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(super::hub::redis_err)?;
        let shown = parse_st(&status).shown(PresenceMode::from_redis(&mode));
        // Invisible or not connected: the server's members have nothing to hear.
        if added == 1 && shown != PresenceStatus::Offline {
            self.publish_presence(server_id, user_id, shown).await?;
        }
        Ok(())
    }

    /// The status each of `users` is shown with, in one round trip: the
    /// sockets' aggregate with the manual mode (#590) on top; someone
    /// without a live socket, or invisible, is left out. For the friend
    /// list (#563), which is not a server topic and so has no live frames.
    pub async fn statuses_of(
        &self,
        users: &[Uuid],
    ) -> Result<std::collections::HashMap<Uuid, PresenceStatus>, ApiError> {
        if users.is_empty() {
            return Ok(Default::default());
        }
        let mut statuses: Vec<Option<String>> = self
            .with_redis(|mut conn| {
                let mut cmd = redis::cmd("MGET");
                for user_id in users {
                    cmd.arg(user_key(*user_id));
                }
                for user_id in users {
                    cmd.arg(mode_key(*user_id));
                }
                async move { cmd.query_async::<Vec<Option<String>>>(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        let modes = statuses.split_off(users.len().min(statuses.len()));
        Ok(users
            .iter()
            .zip(statuses)
            .enumerate()
            .filter_map(|(index, (user, raw))| {
                let mode = modes
                    .get(index)
                    .and_then(Option::as_deref)
                    .map_or(PresenceMode::Auto, PresenceMode::from_redis);
                let shown = raw.as_deref().map(parse_st)?.shown(mode);
                (shown != PresenceStatus::Offline).then_some((*user, shown))
            })
            .collect())
    }

    /// How `user_id` is shown ([`Self::statuses_of`], offline when not at
    /// all) and the servers and DMs it is announced on, where that shows.
    /// For someone it blocks or unblocks (GEL-316), who reads it anew.
    pub async fn shown_where(
        &self,
        user_id: Uuid,
    ) -> Result<(PresenceStatus, HashSet<Uuid>), ApiError> {
        let status = self
            .statuses_of(&[user_id])
            .await?
            .remove(&user_id)
            .unwrap_or(PresenceStatus::Offline);
        Ok((status, self.load_user_servers(user_id).await?))
    }

    /// Who is shown on a server and how, the manual modes (#590) applied:
    /// an invisible member is left out.
    pub async fn presence_snapshot(&self, server_id: Uuid) -> Result<Vec<PresenceEntry>, ApiError> {
        Ok(self
            .snapshot(server_id, true)
            .await?
            .into_iter()
            .map(|(entry, _)| entry)
            .collect())
    }

    /// Who is really connected on a server, whatever they show (`@here`:
    /// an invisible member is there all the same, and says so). Not whoever
    /// only waits to go offline (GEL-1082).
    pub async fn present_members(&self, server_id: Uuid) -> Result<Vec<Present>, ApiError> {
        Ok(self
            .snapshot(server_id, false)
            .await?
            .into_iter()
            .filter(|(entry, _)| entry.st != PresenceStatus::Offline)
            .map(|(entry, mode)| Present {
                u: entry.u,
                invisible: mode == PresenceMode::Invisible,
            })
            .collect())
    }

    async fn snapshot(
        &self,
        server_id: Uuid,
        shown: bool,
    ) -> Result<Vec<(PresenceEntry, PresenceMode)>, ApiError> {
        let users: Vec<String> = self
            .with_redis(|mut conn| {
                let key = server_set_key(server_id);
                async move { redis::cmd("SMEMBERS").arg(key).query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;

        let mut ids = Vec::new();
        let mut malformed = Vec::new();
        for raw in users {
            match raw.parse::<Uuid>() {
                Ok(user_id) => ids.push(user_id),
                Err(_) => malformed.push(raw),
            }
        }
        // Every member's status and manual mode in one round trip. MGET
        // without a key is an error, so an empty set skips it.
        let mut values: Vec<Option<String>> = if ids.is_empty() {
            Vec::new()
        } else {
            self.with_redis(|mut conn| {
                let mut cmd = redis::cmd("MGET");
                for user_id in &ids {
                    cmd.arg(user_key(*user_id));
                }
                for user_id in &ids {
                    cmd.arg(mode_key(*user_id));
                }
                async move { cmd.query_async::<Vec<Option<String>>>(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?
        };
        let modes = values.split_off(ids.len().min(values.len()));
        let mut snap = Vec::new();
        let mut stale = Vec::new();
        for (index, (user_id, raw)) in ids.into_iter().zip(values).enumerate() {
            let mode = modes
                .get(index)
                .and_then(Option::as_deref)
                .map_or(PresenceMode::Auto, PresenceMode::from_redis);
            match raw.as_deref().map(parse_st) {
                // Everyone it had is gone and only waits to go offline.
                Some(_) if !shown && raw.as_deref().is_some_and(only_waits) => {}
                Some(st) if !shown => snap.push((PresenceEntry { u: user_id, st }, mode)),
                Some(st) => match st.shown(mode) {
                    // Invisible, and still connected: not stale.
                    PresenceStatus::Offline => {}
                    st => snap.push((PresenceEntry { u: user_id, st }, mode)),
                },
                None => stale.push((user_id, mode)),
            }
        }
        if !malformed.is_empty() {
            let _ = self
                .with_redis(|mut conn| {
                    let key = server_set_key(server_id);
                    let malformed = malformed.clone();
                    async move {
                        let mut cmd = redis::cmd("SREM");
                        cmd.arg(key);
                        for member in malformed {
                            cmd.arg(member);
                        }
                        cmd.query_async::<i64>(&mut conn).await
                    }
                })
                .await
                .inspect_err(|err| {
                    tracing::debug!(error = err.code(), "malformed presence members not removed");
                });
        }
        // The status may have been written since it was read above (an
        // announce for a member already in the set), so the removal re-checks
        // it atomically instead of trusting this read.
        if !stale.is_empty() {
            let pruned = self
                .with_redis(|mut conn| {
                    let stale: Vec<Uuid> = stale.iter().map(|(user_id, _)| *user_id).collect();
                    async move {
                        let prune = redis::Script::new(PRUNE_STALE_LUA);
                        let mut call = prune.prepare_invoke();
                        call.key(server_set_key(server_id));
                        for user_id in &stale {
                            call.key(user_key(*user_id));
                        }
                        for user_id in &stale {
                            call.arg(user_id.to_string());
                        }
                        call.invoke_async::<Vec<String>>(&mut conn).await
                    }
                })
                .await
                .unwrap_or_else(|err| {
                    tracing::debug!(error = err.code(), "stale presence members not removed");
                    Vec::new()
                });
            // A status that ran out never said offline: whoever saw the
            // member online hears it now, from the first snapshot to notice.
            // An invisible one (#590) was never seen, so it stays quiet.
            for user_id in pruned {
                if let Ok(user_id) = user_id.parse::<Uuid>()
                    && !stale
                        .iter()
                        .any(|(id, mode)| *id == user_id && *mode == PresenceMode::Invisible)
                    && let Err(err) = self
                        .publish_presence(server_id, user_id, PresenceStatus::Offline)
                        .await
                {
                    tracing::debug!(error = err.code(), "offline after prune not published");
                }
            }
        }
        snap.sort_by_key(|(entry, _)| entry.u);
        Ok(snap)
    }

    /// Lets the socket `id` go: its voice seats, cursors and typing end now.
    /// Its presence goes too, or once `wait` is over: someone back by then
    /// was never away for the others (GEL-1080). It goes connection by
    /// connection, so another device or a new socket, on any API process,
    /// keeps the account connected.
    /// Offline / idle fan-out uses `gb:p:u:{user}:s`, not only this socket.
    pub(super) async fn leave(&self, id: ConnId, wait: Option<(LeaveWait, Duration)>) {
        let Some((user_id, servers, typing)) = self.detach(id).await else {
            return;
        };
        for (server_id, channel_id) in &typing {
            if let Err(err) = self.stop_typing(*server_id, *channel_id, user_id).await {
                tracing::debug!(error = err.code(), "typing stop on detach failed");
            }
        }
        let Some((place, wait)) = wait else {
            return self.forget_conn(id, user_id, &servers).await;
        };
        if let Err(err) = self.wait_offline(id, user_id, &servers).await {
            tracing::debug!(error = err.code(), "presence not kept for the wait");
        }
        let gateway = self.clone();
        tokio::spawn(async move {
            place.over(wait).await;
            gateway.forget_conn(id, user_id, &servers).await;
            drop(place);
        });
    }

    /// The socket `id` is gone and waits to go offline. It keeps its keys
    /// through the wait like a heartbeat: the last one may be long ago, and
    /// without them nobody would know whom to tell.
    async fn wait_offline(
        &self,
        id: ConnId,
        user_id: Uuid,
        servers: &HashSet<Uuid>,
    ) -> Result<(), ApiError> {
        let agg = self.write_presence(user_id, id, "w").await?;
        let targets = self.presence_targets(user_id, servers).await?;
        // A connection that died without a word ran out meanwhile.
        if agg.connected && agg.prev != agg.now {
            self.broadcast_presence(user_id, agg.now, &targets).await?;
        }
        self.expire_server_sets(user_id, &targets).await
    }

    async fn forget_conn(&self, id: ConnId, user_id: Uuid, servers: &HashSet<Uuid>) {
        if let Err(err) = self.drop_conn_presence(id, user_id, servers).await {
            tracing::debug!(error = err.code(), "presence cleanup failed");
        }
    }

    pub async fn set_typing(
        &self,
        conn: ConnId,
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
        typing: Option<TypingStyle>,
    ) -> Result<(), ApiError> {
        self.note_typing(conn, server_id, channel_id, typing.is_some())
            .await;
        self.publish_live(
            LiveTopic::Typing(channel_id),
            &ServerFrame::typing(server_id, channel_id, user_id, typing),
        )
        .await
    }

    /// Tell whoever has the channel open that its pins changed (GEL-116).
    pub async fn publish_pin(
        &self,
        server_id: Uuid,
        channel_id: Uuid,
        message_id: Uuid,
        on: bool,
    ) -> Result<(), ApiError> {
        self.publish_live(
            LiveTopic::Typing(channel_id),
            &ServerFrame::Pin {
                s: server_id,
                c: channel_id,
                m: message_id,
                on,
            },
        )
        .await
    }

    /// Tell whoever has the forum or the post open that the post is new,
    /// changed or, `gone`, deleted (GEL-272). A deletion takes the post's
    /// topic from its sockets at any moment after it, so that goes to every
    /// socket on the server that may see the forum.
    pub async fn publish_post(
        &self,
        server_id: Uuid,
        forum_id: Uuid,
        post_id: Uuid,
        gone: bool,
    ) -> Result<(), ApiError> {
        let frame = ServerFrame::Post {
            s: server_id,
            c: forum_id,
            p: post_id,
            x: gone,
        };
        if gone {
            return self
                .publish_live(LiveTopic::Presence(server_id), &frame)
                .await;
        }
        for channel in [forum_id, post_id] {
            self.publish_live(LiveTopic::Typing(channel), &frame)
                .await?;
        }
        Ok(())
    }

    /// Kick/ban/leave or server delete: drop these users from one server's
    /// presence set and tell remaining members they went offline there.
    /// Other servers stay. One pipeline for all users; a retry repeats only
    /// idempotent removals and offline frames.
    pub async fn forget_server_presence(
        &self,
        user_ids: &[Uuid],
        server_id: Uuid,
    ) -> Result<(), ApiError> {
        if user_ids.is_empty() {
            return Ok(());
        }
        let channel = LiveTopic::Presence(server_id).redis_channel();
        let frames = user_ids
            .iter()
            .map(|user_id| {
                ServerFrame::presence(server_id, *user_id, PresenceStatus::Offline)
                    .to_json()
                    .map_err(|err| ApiError::Internal(format!("serialize live frame: {err}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            pipe.cmd("SREM")
                .arg(server_set_key(server_id))
                .arg(user_ids.iter().map(Uuid::to_string).collect::<Vec<_>>())
                .ignore();
            for user_id in user_ids {
                pipe.cmd("SREM")
                    .arg(user_servers_key(*user_id))
                    .arg(server_id.to_string())
                    .ignore();
            }
            for raw in &frames {
                pipe.cmd("PUBLISH").arg(&channel).arg(raw).ignore();
            }
            async move { pipe.query_async::<()>(&mut conn).await }
        })
        .await
        .map_err(super::hub::redis_err)
    }

    pub async fn stop_typing(
        &self,
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), ApiError> {
        self.publish_live(
            LiveTopic::Typing(channel_id),
            &ServerFrame::typing(server_id, channel_id, user_id, None),
        )
        .await
    }

    pub async fn drop_conn_presence(
        &self,
        id: ConnId,
        user_id: Uuid,
        local: &HashSet<Uuid>,
    ) -> Result<PresenceStatus, ApiError> {
        let agg = self.write_presence(user_id, id, "").await?;
        let servers = self.presence_targets(user_id, local).await?;
        if !agg.connected {
            self.forget_user_servers(user_id, &servers).await?;
            // Invisible (#590): nobody saw this account online, so nobody
            // hears it leave either.
            if agg.mode != PresenceMode::Invisible {
                self.broadcast_presence(user_id, PresenceStatus::Offline, &servers)
                    .await?;
            }
        } else if agg.prev != agg.now {
            self.broadcast_presence(user_id, agg.now, &servers).await?;
        }
        Ok(agg.now)
    }

    /// Every server this user has announced on, plus this socket's set
    /// (in case Redis has not been written yet).
    async fn presence_targets(
        &self,
        user_id: Uuid,
        extra: &HashSet<Uuid>,
    ) -> Result<HashSet<Uuid>, ApiError> {
        let mut servers = self.load_user_servers(user_id).await?;
        servers.extend(extra.iter().copied());
        Ok(servers)
    }

    async fn load_user_servers(&self, user_id: Uuid) -> Result<HashSet<Uuid>, ApiError> {
        let raw: Vec<String> = self
            .with_redis(|mut conn| {
                let key = user_servers_key(user_id);
                async move { redis::cmd("SMEMBERS").arg(key).query_async(&mut conn).await }
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(raw
            .into_iter()
            .filter_map(|id| id.parse::<Uuid>().ok())
            .collect())
    }

    /// Runs [`SET_PRESENCE_LUA`] with `status`.
    async fn write_presence(
        &self,
        user_id: Uuid,
        id: ConnId,
        status: &'static str,
    ) -> Result<Aggregate, ApiError> {
        let ck = conn_key(user_id, id);
        let uk = user_key(user_id);
        let nk = conn_index_key(user_id);
        let px = ttl_ms(self.presence_ttl());
        let result: (String, String, String) = self
            .with_redis(|mut conn| {
                let ck = ck.clone();
                let uk = uk.clone();
                let nk = nk.clone();
                let member = ck.clone();
                async move {
                    redis::Script::new(SET_PRESENCE_LUA)
                        .key(ck)
                        .key(uk)
                        .key(nk)
                        .key(mode_key(user_id))
                        .arg(status)
                        .arg(px)
                        .arg(member)
                        .invoke_async(&mut conn)
                        .await
                }
            })
            .await
            .map_err(super::hub::redis_err)?;
        Ok(Aggregate::from_script(result))
    }

    async fn broadcast_presence(
        &self,
        user_id: Uuid,
        status: PresenceStatus,
        servers: &HashSet<Uuid>,
    ) -> Result<(), ApiError> {
        let servers: Vec<Uuid> = servers.iter().copied().collect();
        self.publish_presence_on(user_id, status, &servers).await
    }

    /// One `p` frame per server, all in one round trip.
    async fn publish_presence_on(
        &self,
        user_id: Uuid,
        status: PresenceStatus,
        servers: &[Uuid],
    ) -> Result<(), ApiError> {
        if servers.is_empty() {
            return Ok(());
        }
        let frames = servers
            .iter()
            .map(|server_id| {
                ServerFrame::presence(*server_id, user_id, status)
                    .to_json()
                    .map(|raw| (LiveTopic::Presence(*server_id).redis_channel(), raw))
                    .map_err(|err| ApiError::Internal(format!("serialize live frame: {err}")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            for (channel, raw) in &frames {
                pipe.cmd("PUBLISH").arg(channel).arg(raw).ignore();
            }
            async move { pipe.query_async::<()>(&mut conn).await }
        })
        .await
        .map_err(super::hub::redis_err)
    }

    async fn publish_presence(
        &self,
        server_id: Uuid,
        user_id: Uuid,
        status: PresenceStatus,
    ) -> Result<(), ApiError> {
        self.publish_live(
            LiveTopic::Presence(server_id),
            &ServerFrame::presence(server_id, user_id, status),
        )
        .await
    }

    async fn publish_live(&self, topic: LiveTopic, frame: &ServerFrame) -> Result<(), ApiError> {
        let raw = frame
            .to_json()
            .map_err(|err| ApiError::Internal(format!("serialize live frame: {err}")))?;
        self.connections
            .publish(&topic.redis_channel(), &raw)
            .await
            .map_err(super::hub::redis_err)
    }

    async fn expire_server_sets(
        &self,
        user_id: Uuid,
        servers: &HashSet<Uuid>,
    ) -> Result<(), ApiError> {
        let px = ttl_ms(self.presence_ttl());
        self.with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            pipe.cmd("PEXPIRE")
                .arg(user_servers_key(user_id))
                .arg(px)
                .ignore();
            for server_id in servers {
                pipe.cmd("PEXPIRE")
                    .arg(server_set_key(*server_id))
                    .arg(px)
                    .ignore();
            }
            async move { pipe.query_async::<()>(&mut conn).await }
        })
        .await
        .map_err(super::hub::redis_err)
    }

    async fn forget_user_servers(
        &self,
        user_id: Uuid,
        servers: &HashSet<Uuid>,
    ) -> Result<(), ApiError> {
        let uid = user_id.to_string();
        self.with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            for server_id in servers {
                pipe.cmd("SREM")
                    .arg(server_set_key(*server_id))
                    .arg(&uid)
                    .ignore();
            }
            pipe.cmd("DEL").arg(user_servers_key(user_id)).ignore();
            async move { pipe.query_async::<()>(&mut conn).await }
        })
        .await
        .map_err(super::hub::redis_err)
    }
}

/// What a stored status shows, whether or not it [`only_waits`].
fn parse_st(raw: &str) -> PresenceStatus {
    PresenceStatus::parse(&raw.to_ascii_lowercase()).unwrap_or(PresenceStatus::Offline)
}

/// Whether nobody is behind a stored status any more ([`SET_PRESENCE_LUA`]).
fn only_waits(raw: &str) -> bool {
    raw.starts_with(|c: char| c.is_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    /// The account's view takes the claims that still hold: the channels
    /// shown in front once each, and any native client.
    #[test]
    fn notifiers_take_the_claims_that_hold() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let claim = |front, channel, native| Notifier {
            front,
            channel,
            native,
        };
        let claims = [
            claim(true, Some(b), false).encode(200),
            claim(true, Some(a), false).encode(200),
            claim(true, Some(a), false).encode(200),
            // In the background: its channel is not shown.
            claim(false, Some(b), false).encode(200),
            // Ran out.
            claim(false, None, true).encode(50),
            "garbage".to_owned(),
        ];
        let view = Notifiers::of(claims.iter().map(String::as_str), 100);
        assert_eq!(
            view,
            Notifiers {
                front: vec![a, b],
                native: false,
            }
        );
        let native = [claim(false, None, true).encode(200)];
        let view = Notifiers::of(native.iter().map(String::as_str), 100);
        assert!(view.native && view.front.is_empty());
        assert!(Notifiers::of([], 100).is_empty());
        assert!(!claim(true, None, false).says_anything());
        assert!(claim(false, None, true).says_anything());
    }

    /// A member whose status ran out is pruned by the next snapshot, and the
    /// server's watchers hear that it went offline.
    #[tokio::test]
    async fn a_pruned_member_goes_offline_for_the_watchers() {
        let g = Gateway::new(
            redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap(),
            8,
            Duration::from_secs(10),
        );
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (server, gone) = (Uuid::new_v4(), Uuid::new_v4());
        let (tx, mut rx) = mpsc::channel(128);
        let (watcher, _) = g.attach_session(Uuid::new_v4(), "watcher".into(), tx).await;
        g.watch_server(watcher, server).await;
        let mut conn = redis::Client::open(std::env::var("REDIS_URL").unwrap())
            .unwrap()
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        redis::cmd("SADD")
            .arg(server_set_key(server))
            .arg(gone.to_string())
            .query_async::<i64>(&mut conn)
            .await
            .unwrap();

        assert!(g.presence_snapshot(server).await.unwrap().is_empty());
        // The roster pass sends voice snapshots meanwhile.
        let frame = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match rx.recv().await {
                    Some(ServerFrame::Sig { .. }) => continue,
                    other => return other,
                }
            }
        })
        .await
        .expect("offline frame")
        .unwrap();
        assert_eq!(
            frame,
            ServerFrame::presence(server, gone, PresenceStatus::Offline)
        );
        g.detach(watcher).await;
    }

    /// A socket that was silent for long leaves with its keys almost run out:
    /// the servers it never opened still hear that it went, after the wait.
    #[tokio::test]
    async fn the_wait_outlives_keys_about_to_run_out() {
        let redis = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
        let g = Gateway::new(redis.clone(), 8, Duration::from_secs(10));
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (server, user) = (Uuid::new_v4(), Uuid::new_v4());
        let (tx, mut rx) = mpsc::channel(128);
        let (watcher, _) = g.attach_session(Uuid::new_v4(), "watcher".into(), tx).await;
        g.watch_server(watcher, server).await;
        let (tx, _rx) = mpsc::channel(128);
        let (conn, _) = g.attach_session(user, "leaving".into(), tx).await;
        g.announce_servers(conn, &[server]).await.unwrap();
        let mut raw = redis.get_multiplexed_async_connection().await.unwrap();
        let mut pipe = redis::pipe();
        for key in [conn_key(user, conn), user_key(user), user_servers_key(user)] {
            pipe.cmd("PEXPIRE").arg(key).arg(200).ignore();
        }
        pipe.query_async::<()>(&mut raw).await.unwrap();

        let place = g.wait_to_leave(conn, user, "leaving".into()).unwrap();
        g.leave(conn, Some((place, Duration::from_millis(400))))
            .await;
        let offline = ServerFrame::presence(server, user, PresenceStatus::Offline);
        tokio::time::timeout(Duration::from_secs(5), async {
            while rx.recv().await.expect("watcher's frames") != offline {}
        })
        .await
        .expect("offline frame");
        g.detach(watcher).await;
    }

    /// A process that dies during a wait never says "offline": the keys run
    /// out as for any socket it had, and the next look tells the others.
    #[tokio::test]
    async fn a_wait_cut_short_by_a_crash_still_ends() {
        let redis = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
        let ttl = Duration::from_millis(300);
        let crashed = Gateway::new(redis.clone(), 8, ttl);
        let other = Gateway::new(redis, 8, Duration::from_secs(10));
        other.wait_ready(Duration::from_secs(2)).await.unwrap();
        let (server, user) = (Uuid::new_v4(), Uuid::new_v4());
        let (tx, mut rx) = mpsc::channel(128);
        let (watcher, _) = other
            .attach_session(Uuid::new_v4(), "watcher".into(), tx)
            .await;
        other.watch_server(watcher, server).await;
        other.announce_servers(watcher, &[server]).await.unwrap();
        let (tx, _rx) = mpsc::channel(128);
        let (conn, _) = crashed.attach_session(user, "leaving".into(), tx).await;
        crashed.announce_servers(conn, &[server]).await.unwrap();
        let place = crashed.wait_to_leave(conn, user, "leaving".into()).unwrap();
        // Longer than the test: this end never comes.
        crashed
            .leave(conn, Some((place, Duration::from_secs(600))))
            .await;
        other.announce_servers(watcher, &[server]).await.unwrap();
        let offline = ServerFrame::presence(server, user, PresenceStatus::Offline);
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let shown = other.presence_snapshot(server).await.unwrap();
                if !shown.iter().any(|entry| entry.u == user) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            while rx.recv().await.expect("watcher's frames") != offline {}
        })
        .await
        .expect("offline after the keys ran out");
        other.detach(watcher).await;
    }

    /// A proxy restarts: everyone's socket closes at once. Who is back within
    /// the wait was never away; who is not goes once, and comes once.
    #[tokio::test]
    async fn everyone_reconnecting_at_once_tells_nobody() {
        const PEOPLE: usize = 200;
        let redis = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
        let g = Gateway::new(redis, 8, Duration::from_secs(60));
        g.wait_ready(Duration::from_secs(2)).await.unwrap();
        let server = Uuid::new_v4();
        let (tx, mut rx) = mpsc::channel(4 * PEOPLE);
        let watching = Uuid::new_v4();
        let (watcher, _) = g.attach_session(watching, "watcher".into(), tx).await;
        g.watch_server(watcher, server).await;
        let people: Vec<Uuid> = (0..PEOPLE).map(|_| Uuid::new_v4()).collect();
        let connect = |user: Uuid| {
            let g = g.clone();
            async move {
                let (tx, _) = mpsc::channel(1);
                let (conn, _) = g.attach_session(user, user.to_string(), tx).await;
                g.announce_servers(conn, &[server]).await.unwrap();
                conn
            }
        };
        let drop_all = |conns: Vec<ConnId>, wait: Duration| {
            let (g, people) = (g.clone(), people.clone());
            async move {
                let leaves = conns.into_iter().zip(people).map(|(conn, user)| {
                    let place = g.wait_to_leave(conn, user, user.to_string()).unwrap();
                    let g = g.clone();
                    async move { g.leave(conn, Some((place, wait))).await }
                });
                futures_util::future::join_all(leaves).await;
            }
        };
        // The presence frames until a last one about the watcher.
        let mut told = async || {
            g.broadcast_presence(watching, PresenceStatus::Idle, &HashSet::from([server]))
                .await
                .unwrap();
            let last = ServerFrame::presence(server, watching, PresenceStatus::Idle);
            let mut frames = Vec::new();
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(5), rx.recv());
                match frame.await.expect("a frame").expect("open") {
                    frame if frame == last => return frames,
                    frame @ ServerFrame::Presence { .. } => frames.push(frame),
                    // Such as the voice rosters every few seconds.
                    _ => {}
                }
            }
        };
        let conns = futures_util::future::join_all(people.iter().map(|u| connect(*u))).await;
        assert_eq!(told().await.len(), PEOPLE);

        drop_all(conns, Duration::from_secs(600)).await;
        assert!(g.present_members(server).await.unwrap().is_empty());
        assert_eq!(g.presence_snapshot(server).await.unwrap().len(), PEOPLE);
        let conns = futures_util::future::join_all(people.iter().map(|u| connect(*u))).await;
        assert_eq!(told().await, Vec::new());
        assert_eq!(g.present_members(server).await.unwrap().len(), PEOPLE);

        // Too late: the waits are over first. Those of the first round still
        // run and must not take anyone with them.
        drop_all(conns, Duration::ZERO).await;
        for user in &people {
            g.connections
                .end_waits(&super::super::hub::Recheck::User(*user));
        }
        tokio::time::timeout(Duration::from_secs(10), async {
            while !g.connections.inner.leaving().is_empty() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("every wait over");
        let gone = told().await;
        let offline = |user: &Uuid| ServerFrame::presence(server, *user, PresenceStatus::Offline);
        for frame in &gone {
            assert!(
                people.iter().any(|user| *frame == offline(user)),
                "{frame:?}"
            );
        }
        assert_eq!(gone.len(), PEOPLE, "once each");
    }

    /// Beyond the limit a socket gets no place, and one that is over gives
    /// its place back.
    #[tokio::test]
    async fn only_so_many_sockets_wait() {
        let redis = redis::Client::open(std::env::var("REDIS_URL").unwrap()).unwrap();
        let g = Gateway::new(redis, 8, Duration::from_secs(10));
        let (tx, _rx) = mpsc::channel(1);
        let user = Uuid::new_v4();
        let mut places = Vec::new();
        for _ in 0..crate::gateway::hub::MAX_LEAVING {
            let conn = g.attach(user, tx.clone()).await;
            places.push(g.wait_to_leave(conn, user, "a".into()).expect("a place"));
        }
        let conn = g.attach(user, tx).await;
        assert!(g.wait_to_leave(conn, user, "a".into()).is_none());
        places.pop();
        assert!(g.wait_to_leave(conn, user, "a".into()).is_some());
    }
}
