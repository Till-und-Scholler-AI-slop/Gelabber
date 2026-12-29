//! Short SFU join tickets (issue 11). Session + `join_voice` + voice
//! channel, or a DM or group the caller may call in (GEL-322), then a
//! 12-char code in Redis (`gb:mt:{code}`, 30 s). The media binary consumes
//! it. Not a LiveKit/JWT token.
//!
//! The payload is [`gelabber_shared::ticket::TicketClaim`], including
//! whether this caller may Go Live. The SFU refuses an `l` announce
//! without that bit.

use std::collections::HashSet;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::post;
use gelabber_shared::ice::IceServer;
use gelabber_shared::ticket::{
    self, TicketClaim, channel_authority_key, media_demand_key, member_authority_key,
    session_authority_key, session_owner_key,
};
use serde::Serialize;
use sqlx::PgConnection;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::session::{CurrentSession, fingerprint};
use crate::error::ApiError;
use crate::path::Id;
use crate::servers::channel::{Channel, ChannelKind};
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::servers::rules;
use crate::servers::voice_moderation;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/channels/{id}/media-ticket", post(issue_ticket))
}

#[derive(Debug, Serialize)]
pub struct MediaTicket {
    pub ticket: String,
    pub expires_in: u64,
    pub media_path: &'static str,
    pub ice_servers: Vec<IceServer>,
}

async fn issue_ticket(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
) -> Result<Json<MediaTicket>, ApiError> {
    let user = &session.user;
    let channel = load_channel(&state.db, channel_id).await?;
    let Some(server_id) = channel.server_id else {
        return conversation_ticket(&state, &session, channel_id).await;
    };
    let mut session_guard = session
        .lock_live(&state.db)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    membership::lock_server_conn(&mut session_guard, server_id, false).await?;
    // Re-read after acquiring the server lock: a delete may have won the race.
    let channel = load_channel(&mut *session_guard, channel_id).await?;
    let member = membership::load(&mut *session_guard, server_id, user.id).await?;
    // A running call asks for a ticket again while it goes on.
    let member = rules::in_call(&state, member, channel.id).await?;
    if !member.sees(&channel) {
        return Err(ApiError::NotFound);
    }
    member.require(Permission::JoinVoice)?;
    if channel.kind != ChannelKind::Voice {
        return Err(ApiError::BadRequest(
            "Media tickets are for voice channels.".into(),
        ));
    }
    // The seat comes over the gateway, at the same time as this request: in
    // a full channel only who is counted already gets a ticket (GEL-158).
    if let Some(limit) = member.user_limit(&channel)
        && !state
            .gateway
            .voice_has_room(user.id, channel.id, limit)
            .await?
    {
        return Err(ApiError::ChannelFull);
    }
    // A moderator's mute and deafen for everyone (GEL-145).
    let moderated = voice_moderation::load(&mut session_guard, server_id, user.id).await?;
    let claim = TicketClaim {
        u: user.id,
        s: server_id,
        c: channel.id,
        g: member.can(Permission::GoLive),
        // The channel's "who speaks" list on top of the flag (GEL-92).
        a: member.can(Permission::Speak) && member.talks_in(&channel) && !moderated.muted,
        v: member.can(Permission::Camera),
        h: !moderated.deafened,
    };
    hand_out(&state, &session, claim).await
}

/// The ticket for the call of a DM or group (GEL-322), which is its own
/// "server": who may be in it may do everything there. The channel lock keeps
/// a block or a leave, which end tickets, before or after this one.
async fn conversation_ticket(
    state: &AppState,
    session: &CurrentSession,
    channel_id: Uuid,
) -> Result<Json<MediaTicket>, ApiError> {
    let mut session_guard = session
        .lock_live(&state.db)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    crate::gateway::delivery::lock_channel(&mut session_guard, channel_id).await?;
    let user = session.user.id;
    crate::dms::calls::authorize(&mut session_guard, channel_id, user).await?;
    let claim = TicketClaim {
        u: user,
        s: channel_id,
        c: channel_id,
        g: true,
        a: true,
        v: true,
        h: true,
    };
    hand_out(state, session, claim).await
}

/// The caller holds the locks that [`mint`] relies on.
async fn hand_out(
    state: &AppState,
    session: &CurrentSession,
    claim: TicketClaim,
) -> Result<Json<MediaTicket>, ApiError> {
    let user = claim.u;
    let (ticket, expires_in) = mint(
        &state.redis,
        claim,
        session,
        state.media_ticket_ttl,
        state.media_demand,
    )
    .await?;

    maintain_session(state, session).await?;
    Ok(Json(MediaTicket {
        ticket,
        expires_in,
        media_path: "/media/ws",
        ice_servers: state.ticket_ice_servers(user),
    }))
}

async fn load_channel<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    channel_id: Uuid,
) -> Result<Channel, ApiError> {
    sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        crate::servers::channel::channel_columns!(),
        " FROM channels c WHERE c.id = $1"
    ))
    .bind(channel_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound)
}

/// The end of a ticket's authority envelope (`auth.expires_at`, Unix
/// seconds): none. The session's row decides how long media may go on,
/// through the lease [`maintain_session`] renews only while the row is
/// live. Its end slides with use (#195) and waits while a voice seat holds
/// it (GEL-83), so neither its expiry at mint nor the absolute end
/// (`created_at + API_SESSION_TTL_HOURS`) may end a call.
fn session_end() -> i64 {
    chrono::DateTime::<chrono::Utc>::MAX_UTC.timestamp()
}

/// How long one ticket keeps the session's media authority renewed: media
/// asks for a ticket again well before, while the call goes on.
pub const MEDIA_DEMAND: Duration = Duration::from_secs(35);

async fn mint(
    redis: &redis::Client,
    claim: TicketClaim,
    session: &CurrentSession,
    ttl: Duration,
    demand: Duration,
) -> Result<(String, u64), ApiError> {
    let mut conn = redis
        .get_multiplexed_async_connection()
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    let member_key = member_authority_key(claim.s, claim.u);
    let channel_key = channel_authority_key(claim.c);
    let session_key = session_authority_key(&session.key());
    let secs = ttl.as_secs().max(1).min(
        (session.expires_at - chrono::Utc::now())
            .num_seconds()
            .max(0) as u64,
    );
    let ends_at = session_end();
    if secs == 0 {
        return Err(ApiError::Unauthenticated);
    }
    let base = serde_json::to_string(&claim)
        .map_err(|err| ApiError::Internal(format!("serialize media ticket: {err}")))?;
    for _ in 0..8 {
        let code = ticket::generate();
        let key = ticket::redis_key(&code);
        let set: Option<String> = redis::Script::new(MINT_LUA)
            .key(&key)
            .key(&member_key)
            .key(&channel_key)
            .key(&session_key)
            .key(media_demand_key(&session.key()))
            .arg(&base)
            .arg(secs)
            .arg(Uuid::new_v4().to_string())
            .arg(Uuid::new_v4().to_string())
            .arg(session.key())
            .arg(ends_at)
            .arg(claim.u.to_string())
            .arg(u64::try_from(demand.as_millis()).unwrap_or(u64::MAX).max(1))
            .invoke_async(&mut conn)
            .await
            .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
        if set.as_deref() == Some("OK") {
            return Ok((code, secs));
        }
    }
    Err(ApiError::Internal(
        "could not allocate a media ticket".into(),
    ))
}

// The media SFU (`gelabber_media::ticket`) enforces this envelope at ticket
// consume, peer attach and throughout peer lifetime, and fails closed on
// missing keys/Redis errors. A missing epoch creates a fresh nonce, so a
// Redis reset cannot revive a ticket from an earlier Redis lifetime. These generations alone enforce
// kick/ban/leave, so a fresh membership can rejoin immediately.
const MINT_LUA: &str = r#"
if redis.call('EXISTS', KEYS[1]) == 1 then return nil end
redis.call('SET', KEYS[2], ARGV[3], 'NX')
redis.call('SET', KEYS[3], ARGV[4], 'NX')
local now = redis.call('TIME')
local remaining = tonumber(ARGV[6]) * 1000 - (tonumber(now[1]) * 1000 + math.floor(tonumber(now[2]) / 1000))
if remaining <= 0 then return nil end
redis.call('SET', KEYS[4], ARGV[7], 'PX', math.min(3000, remaining))
redis.call('SET', KEYS[5], '1', 'PX', ARGV[8])
local claim = cjson.decode(ARGV[1])
claim.auth = {session = ARGV[5], expires_at = tonumber(ARGV[6]),
  member = redis.call('GET', KEYS[2]), channel = redis.call('GET', KEYS[3])}
redis.call('SET', KEYS[1], cjson.encode(claim), 'EX', ARGV[2])
return 'OK'
"#;

async fn rotate(redis: &redis::Client, key: String) -> Result<(), ApiError> {
    let mut conn = redis
        .get_multiplexed_async_connection()
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    // Generations intentionally have no TTL: old tickets must never become valid
    // again after leave/rejoin or unban. A reset is fail closed until new mint.
    redis::cmd("SET")
        .arg(key)
        .arg(Uuid::new_v4().to_string())
        .query_async::<()>(&mut conn)
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))
}

/// Rotate the member generations of `user_ids` on one server in a single
/// pipeline (#294), so a server delete or a permission cut costs one round
/// trip instead of one connection per member. Safe to repeat on retry.
/// Callers rotate before they commit: when Redis fails, the REST change is
/// rejected and rolled back. Logout alone commits and retries the clean-up
/// ([`cleanup_session`]).
pub async fn revoke_members(
    conn: &mut redis::aio::MultiplexedConnection,
    server_id: Uuid,
    user_ids: &[Uuid],
) -> Result<(), redis::RedisError> {
    if user_ids.is_empty() {
        return Ok(());
    }
    let mut pipe = redis::pipe();
    for user_id in user_ids {
        pipe.cmd("SET")
            .arg(member_authority_key(server_id, *user_id))
            .arg(Uuid::new_v4().to_string())
            .ignore();
    }
    pipe.query_async::<()>(conn).await
}

/// Those of `members` who may hold an unused ticket or a media connection of
/// `server_id`. Both need the member's authority, a live lease of the session
/// they came from and, for the lease to be renewed, its demand. The authority
/// of the others (`seated` ones aside) is deleted, which voids whatever was
/// ever given out under it: the next ticket starts a new one. It has no TTL,
/// so without this everyone who was ever in voice would count. Run it inside
/// the exclusive server lock, so that no ticket is minted meanwhile, and give
/// up at `until`: Redis deletes nothing after it ([`DELETE_IDLE_LUA`]).
pub async fn end_idle(
    state: &AppState,
    db: &mut PgConnection,
    server_id: Uuid,
    members: &[Uuid],
    seated: &HashSet<Uuid>,
    until: Instant,
) -> Result<HashSet<Uuid>, ApiError> {
    let key = |user: &Uuid| member_authority_key(server_id, *user);
    let (held, redis_now) = present(state, members.iter().map(key).collect()).await?;
    let left = until.saturating_duration_since(Instant::now());
    let holders: Vec<Uuid> = std::iter::zip(members, held)
        .filter_map(|(user, held)| held.then_some(*user))
        .collect();
    if holders.is_empty() {
        return Ok(HashSet::new());
    }
    let sessions: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
        "SELECT user_id, token_hash FROM sessions WHERE user_id = ANY($1) \
         UNION ALL SELECT bot_id, token_hash FROM bot_tokens WHERE bot_id = ANY($1)",
    )
    .bind(&holders)
    .fetch_all(db)
    .await?;
    let keys = sessions.iter().flat_map(|(_, hash)| {
        let session = fingerprint(hash);
        [session_authority_key(&session), media_demand_key(&session)]
    });
    let (found, _) = present(state, keys.collect()).await?;
    let live: HashSet<Uuid> = std::iter::zip(&sessions, found.chunks(2))
        .filter_map(|((user, _), found)| found.contains(&true).then_some(*user))
        .collect();
    let idle: Vec<String> = holders
        .iter()
        .filter(|user| !live.contains(user) && !seated.contains(user))
        .map(key)
        .collect();
    delete_idle(state, idle, redis_now + left.as_millis() as u64).await?;
    Ok(live)
}

/// Deletes KEYS unless Redis' clock has reached ARGV[1] (ms). A command can
/// reach a slow Redis after its sender gave up and let go of the server's
/// lock. Someone may have a new ticket by then, under the old authority that
/// mint found and kept, and the delete would void it.
const DELETE_IDLE_LUA: &str = r#"
local now = redis.call('TIME')
if tonumber(now[1]) * 1000 + tonumber(now[2]) / 1000 >= tonumber(ARGV[1]) then return 0 end
for _, key in ipairs(KEYS) do redis.call('DEL', key) end
return 1
"#;

async fn delete_idle(state: &AppState, keys: Vec<String>, until_ms: u64) -> Result<(), ApiError> {
    if keys.is_empty() {
        return Ok(());
    }
    let deleted: bool = state
        .gateway
        .with_redis(|mut conn| {
            let keys = keys.clone();
            async move {
                redis::Script::new(DELETE_IDLE_LUA)
                    .key(keys)
                    .arg(until_ms)
                    .invoke_async(&mut conn)
                    .await
            }
        })
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    if !deleted {
        return Err(ApiError::Internal("idle media authority not ended".into()));
    }
    Ok(())
}

/// Which of `keys` Redis has, in their order, and its clock (Unix ms) just
/// before it looked.
async fn present(state: &AppState, keys: Vec<String>) -> Result<(Vec<bool>, u64), ApiError> {
    if keys.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let ((secs, micros), values): ((u64, u64), Vec<Option<String>>) = state
        .gateway
        .with_redis(|mut conn| {
            let keys = keys.clone();
            async move {
                redis::pipe()
                    .cmd("TIME")
                    .cmd("MGET")
                    .arg(keys)
                    .query_async(&mut conn)
                    .await
            }
        })
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    let found = values.iter().map(Option::is_some).collect();
    Ok((found, secs * 1000 + micros / 1000))
}

pub async fn revoke_channel(redis: &redis::Client, channel_id: Uuid) -> Result<(), ApiError> {
    rotate(redis, channel_authority_key(channel_id)).await
}
pub async fn revoke_session(redis: &redis::Client, hash: &str) -> Result<(), ApiError> {
    let mut conn = redis
        .get_multiplexed_async_connection()
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    redis::cmd("DEL")
        .arg(session_authority_key(hash))
        .query_async::<()>(&mut conn)
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))
}

/// A DB-backed session lease bounds missed logout notifications to 3 seconds.
/// Refresh holds the same session row lock as ticket mint, so logout cannot race
/// a successful check followed by a lease resurrection. Redis/DB errors are
/// retried until the lease has run out; the SFU fails closed when it disappears.
const REFRESH_SESSION_LUA: &str = r#"
if redis.call('GET', KEYS[3]) ~= ARGV[3] then return 'lost' end
if redis.call('EXISTS', KEYS[2]) == 0 then return 'idle' end
local now = redis.call('TIME')
local remaining = tonumber(ARGV[2]) * 1000 - (tonumber(now[1]) * 1000 + math.floor(tonumber(now[2]) / 1000))
if remaining <= 0 then return 'expired' end
redis.call('SET', KEYS[1], ARGV[1], 'PX', math.min(3000, remaining))
redis.call('PEXPIRE', KEYS[3], 5000)
return 'OK'
"#;

/// The lease's TTL (`PX 3000` in the Lua above).
const SESSION_LEASE: Duration = Duration::from_secs(3);
/// The pause before retrying a failed refresh: inside the lease's slack.
const LEASE_RETRY: Duration = Duration::from_millis(250);

const CLEANUP_OWNER_LUA: &str = r#"
if redis.call('GET', KEYS[2]) ~= ARGV[1] then return 0 end
redis.call('DEL', KEYS[1], KEYS[2])
return 1
"#;

async fn maintain_session(state: &AppState, session: &CurrentSession) -> Result<(), ApiError> {
    let key = session.key();
    let Some(generation) = state.gateway.track_media_session(&key).await else {
        return Ok(());
    };
    // The gateway's cached connection, not a new one per call. Every call
    // below is safe to retry: SET PX and the refresh are idempotent, and
    // the cleanup is a compare-and-delete.
    let registered = tokio::time::timeout(Duration::from_secs(1), async {
        state
            .gateway
            .with_redis(|mut conn| {
                let (owner, generation) = (session_owner_key(&key), generation.to_string());
                async move {
                    redis::cmd("SET")
                        .arg(owner)
                        .arg(generation)
                        .arg("PX")
                        .arg(5000)
                        .query_async::<()>(&mut conn)
                        .await
                }
            })
            .await
            .map_err(|err| ApiError::Internal(format!("redis: {err}")))
    })
    .await;
    if !matches!(registered, Ok(Ok(()))) {
        state.gateway.untrack_media_session(&key, generation).await;
        return Err(ApiError::Internal("media session lease unavailable".into()));
    }
    let ends_at = session_end();
    let state = state.clone();
    let session = session.clone();
    tokio::spawn(async move {
        // Mint set the lease just before this worker started.
        let mut renewed_at = Instant::now();
        let mut pause = Duration::from_secs(1);
        loop {
            tokio::time::sleep(pause).await;
            let attempt = Instant::now();
            let refreshed = tokio::time::timeout(Duration::from_secs(1), async {
                let Some(_guard) = session.lock_live(&state.db).await? else {
                    return Ok::<String, ApiError>("expired".into());
                };
                state
                    .gateway
                    .with_redis(|mut conn| {
                        let (lease, demand, owner) = (
                            session_authority_key(&key),
                            media_demand_key(&key),
                            session_owner_key(&key),
                        );
                        let user = session.user.id.to_string();
                        let generation = generation.to_string();
                        async move {
                            redis::Script::new(REFRESH_SESSION_LUA)
                                .key(lease)
                                .key(demand)
                                .key(owner)
                                .arg(user)
                                .arg(ends_at)
                                .arg(generation)
                                .invoke_async::<String>(&mut conn)
                                .await
                        }
                    })
                    .await
                    .map_err(|err| ApiError::Internal(format!("redis: {err}")))
            })
            .await;
            match refreshed {
                Ok(Ok(status)) if status == "OK" => {
                    renewed_at = attempt;
                    pause = Duration::from_secs(1);
                }
                Ok(Ok(status))
                    if status == "idle"
                        && state
                            .gateway
                            .media_session_recent(&key, generation, state.media_demand)
                            .await =>
                {
                    pause = Duration::from_secs(1);
                }
                // `expired`, `lost`, or idle without a recent mint: definite.
                Ok(Ok(_)) => break,
                // A failed or slow refresh is retried while the lease lives.
                _ if renewed_at.elapsed() < SESSION_LEASE => pause = LEASE_RETRY,
                _ => break,
            }
        }
        state.gateway.untrack_media_session(&key, generation).await;
        // A delayed worker/retry may only delete authority it still owns.
        for _ in 0..4 {
            let result = tokio::time::timeout(
                Duration::from_millis(500),
                state.gateway.with_redis(|mut conn| {
                    let (lease, owner) = (session_authority_key(&key), session_owner_key(&key));
                    let generation = generation.to_string();
                    async move {
                        redis::Script::new(CLEANUP_OWNER_LUA)
                            .key(lease)
                            .key(owner)
                            .arg(generation)
                            .invoke_async::<i32>(&mut conn)
                            .await
                    }
                }),
            )
            .await;
            if matches!(result, Ok(Ok(_))) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    });
    Ok(())
}

pub async fn cleanup_session(redis: redis::Client, hash: String) {
    if matches!(
        tokio::time::timeout(Duration::from_millis(500), revoke_session(&redis, &hash)).await,
        Ok(Ok(()))
    ) {
        return;
    }
    tracing::warn!("media session cleanup deferred; session lease will expire");
    tokio::spawn(async move {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if matches!(
                tokio::time::timeout(Duration::from_millis(500), revoke_session(&redis, &hash))
                    .await,
                Ok(Ok(()))
            ) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_session(
        pool: &sqlx::PgPool,
        ttl_hours: &str,
    ) -> (AppState, CurrentSession, redis::aio::MultiplexedConnection) {
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".into()),
            "REDIS_URL" => Some(std::env::var("REDIS_URL").unwrap()),
            "API_SESSION_TTL_HOURS" => Some(ttl_hours.to_owned()),
            "API_SESSION_IDLE_HOURS" => Some("1".to_owned()),
            _ => None,
        })
        .unwrap();
        let state = AppState::with_pool(&config, pool.clone()).unwrap();
        let user = crate::auth::user::insert(
            pool,
            "media@example.test",
            "media",
            "unused",
            Default::default(),
        )
        .await
        .unwrap();
        let raw = crate::auth::session::create(
            pool,
            user.id,
            Duration::from_secs(3600),
            crate::auth::device::Device::UNKNOWN,
        )
        .await
        .unwrap();
        let hash = crate::token::hash(&raw);
        let (created_at, expires_at) =
            sqlx::query_as::<_, (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>)>(
                "SELECT created_at, expires_at FROM sessions WHERE token_hash = $1",
            )
            .bind(&hash)
            .fetch_one(pool)
            .await
            .unwrap();
        let conn = state
            .redis
            .get_multiplexed_async_connection()
            .await
            .unwrap();
        let session = CurrentSession {
            user,
            hash,
            created_at,
            expires_at,
            id: uuid::Uuid::nil(),
            use_unrecorded: false,
            bot: None,
        };
        (state, session, conn)
    }

    /// Holds the session row, so the worker's `FOR SHARE` waits, until the
    /// transaction ends.
    async fn hold_session_row<'a>(
        pool: &'a sqlx::PgPool,
        session: &CurrentSession,
    ) -> sqlx::Transaction<'a, sqlx::Postgres> {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM sessions WHERE token_hash = $1 FOR UPDATE")
            .bind(&session.hash)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx
    }

    /// Waits until the worker renews the lease: its PTTL rises between two
    /// reads (a renewal sets it to 3 s again). Fails after 10 s.
    async fn renewed(conn: &mut redis::aio::MultiplexedConnection, key: &str) {
        let lease = session_authority_key(key);
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut last = i64::MAX;
            loop {
                let ttl: i64 = redis::cmd("PTTL")
                    .arg(&lease)
                    .query_async(&mut *conn)
                    .await
                    .unwrap();
                if ttl > last {
                    return;
                }
                last = ttl;
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the worker renews the lease");
    }

    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn one_slow_refresh_keeps_the_lease_and_a_lasting_fault_ends_it(pool: sqlx::PgPool) {
        let (state, session, mut conn) = test_session(&pool, "2").await;
        let key = session.key();
        let user = session.user.id.to_string();
        // What a mint leaves behind: the 3 s lease and media's demand.
        redis::cmd("SET")
            .arg(session_authority_key(&key))
            .arg(&user)
            .arg("PX")
            .arg(3000)
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        redis::cmd("SET")
            .arg(media_demand_key(&key))
            .arg("1")
            .arg("EX")
            .arg(35)
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        maintain_session(&state, &session).await.unwrap();
        // The first refresh (at 1 s) times out at 2 s; the retry gets the row.
        // The hold is the fault under test: it has to outlast that timeout.
        let held = hold_session_row(&pool, &session).await;
        tokio::time::sleep(Duration::from_millis(2300)).await;
        held.commit().await.unwrap();
        renewed(&mut conn, &key).await;
        let lease: Option<String> = redis::cmd("GET")
            .arg(session_authority_key(&key))
            .query_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(
            lease.as_deref(),
            Some(user.as_str()),
            "lease survives one miss"
        );

        // The worker untracks the session when it gives up, so a new mint
        // would start another one. The row stays held until then.
        let held = hold_session_row(&pool, &session).await;
        tokio::time::timeout(Duration::from_secs(20), async {
            while state.gateway.track_media_session(&key).await.is_none() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .expect("the worker gives up once failures used the lease up");
        held.commit().await.unwrap();
    }

    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn idle_authority_is_deleted_only_before_the_deadline(pool: sqlx::PgPool) {
        let (state, _, mut conn) = test_session(&pool, "2").await;
        let key = member_authority_key(Uuid::new_v4(), Uuid::new_v4());
        redis::cmd("SET")
            .arg(&key)
            .arg("old")
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        let (found, now) = present(&state, vec![key.clone()]).await.unwrap();
        assert_eq!(found, [true]);
        assert!(delete_idle(&state, vec![key.clone()], now).await.is_err());
        let (found, _) = present(&state, vec![key.clone()]).await.unwrap();
        assert_eq!(found, [true], "a late delete leaves it");
        delete_idle(&state, vec![key.clone()], now + 60_000)
            .await
            .unwrap();
        let (found, _) = present(&state, vec![key]).await.unwrap();
        assert_eq!(found, [false]);
    }

    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn ticket_and_lease_end_with_the_session_not_its_expiry_at_mint(pool: sqlx::PgPool) {
        let (state, mut session, mut conn) = test_session(&pool, "2").await;
        let key = session.key();
        let claim = TicketClaim {
            u: session.user.id,
            s: Uuid::new_v4(),
            c: Uuid::new_v4(),
            g: false,
            a: true,
            v: true,
            h: true,
        };
        let (code, _) = mint(
            &state.redis,
            claim,
            &session,
            state.media_ticket_ttl,
            state.media_demand,
        )
        .await
        .unwrap();
        let raw: String = redis::cmd("GET")
            .arg(ticket::redis_key(&code))
            .query_async(&mut conn)
            .await
            .unwrap();
        let ticket: serde_json::Value = serde_json::from_str(&raw).unwrap();
        // Not the absolute end either (GEL-83): a call never ends at it.
        let end = chrono::DateTime::<chrono::Utc>::MAX_UTC.timestamp();
        assert_eq!(ticket["auth"]["expires_at"], end, "{ticket}");

        // The worker's copy is from mint; the row has slid on since.
        session.expires_at = chrono::Utc::now() + chrono::Duration::milliseconds(500);
        redis::cmd("SET")
            .arg(media_demand_key(&key))
            .arg("1")
            .arg("EX")
            .arg(35)
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        maintain_session(&state, &session).await.unwrap();
        // Renewals go on past the copy's expiry: the worker goes by the row,
        // not by what it was handed at mint.
        let copy_expired = Instant::now() + Duration::from_millis(500);
        loop {
            renewed(&mut conn, &key).await;
            if Instant::now() > copy_expired {
                break;
            }
        }
        let lease: Option<String> = redis::cmd("GET")
            .arg(session_authority_key(&key))
            .query_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(lease, Some(session.user.id.to_string()));
    }

    #[tokio::test]
    async fn old_owner_cleanup_cannot_delete_restarted_session_authority() {
        let redis = redis::Client::open(
            std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into()),
        )
        .unwrap();
        let mut conn = redis
            .get_multiplexed_async_connection()
            .await
            .expect("test Redis is required");
        let hash = Uuid::new_v4().to_string();
        let new_owner = Uuid::new_v4().to_string();
        redis::cmd("SET")
            .arg(session_authority_key(&hash))
            .arg("user")
            .arg("EX")
            .arg(10)
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        redis::cmd("SET")
            .arg(session_owner_key(&hash))
            .arg(&new_owner)
            .arg("EX")
            .arg(10)
            .query_async::<()>(&mut conn)
            .await
            .unwrap();
        let removed: i32 = redis::Script::new(CLEANUP_OWNER_LUA)
            .key(session_authority_key(&hash))
            .key(session_owner_key(&hash))
            .arg(Uuid::new_v4().to_string())
            .invoke_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(removed, 0);
        let user: String = redis::cmd("GET")
            .arg(session_authority_key(&hash))
            .query_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(user, "user");
        let removed: i32 = redis::Script::new(CLEANUP_OWNER_LUA)
            .key(session_authority_key(&hash))
            .key(session_owner_key(&hash))
            .arg(new_owner)
            .invoke_async(&mut conn)
            .await
            .unwrap();
        assert_eq!(removed, 1);
    }
}
