//! `/api/channels/{id}/ring`: from a call, ring a member of the server into
//! its voice channel (GEL-202).
//!
//! Whoever sits in the voice channel may ring a member who may join it. The
//! one rung hears it on every open client (the `rg` frame) and by push when
//! no page is in front (`push::voice::ring`); on "Nicht stören" or with the
//! server or the channel's category muted only a quiet notice comes, no
//! push. A ring is never stored: what limits it and what a tap on its push
//! asks for lives in Redis.
//!
//! A caller who is blocked by the person gets the answer anyone gets, and
//! nothing arrives. So that the limit on rings to one person does not tell
//! either, a ring over it is dropped just as silently.

use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use tracing::debug;
use uuid::Uuid;

use crate::auth::session::{CurrentSession, CurrentUser};
use crate::auth::user::User;
use crate::blocks::{self, Block};
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{REDIS_PREFIX, RingNotice, UserFrame};
use crate::json::Body;
use crate::messages::Author;
use crate::path::Id;
use crate::push;
use crate::servers::channel::{self, ChannelKind};
use crate::servers::moderation;
use crate::servers::permissions::Permission;
use crate::servers::rules;
use crate::state::AppState;

/// One ring per caller and person in this long. As long the clients show
/// the notice and "Angefragt", and a push service keeps the push.
pub const EVERY: Duration = Duration::from_secs(120);
/// What the other two limits count over.
const WINDOW: Duration = Duration::from_secs(10 * 60);
/// How many people one caller rings within [`WINDOW`].
const PEOPLE_PER_CALLER: usize = 10;
/// How often one person is rung within [`WINDOW`], by everyone together.
const RINGS_PER_PERSON: usize = 5;
/// How long a ring can be answered: a push notification may be tapped long
/// after the notice in the app is gone.
const ANSWERABLE: Duration = Duration::from_secs(60 * 60);

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/api/channels/{id}/ring",
        get(candidates).post(ring).delete(answer),
    )
}

#[derive(Debug, Serialize)]
struct Candidates {
    members: Vec<Candidate>,
}

#[derive(Debug, Serialize)]
struct Candidate {
    user_id: Uuid,
    /// Seconds until the caller may ring them again, while they were rung.
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_after: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct RingBody {
    #[serde(default)]
    user_id: String,
}

/// Where a ring goes to.
#[derive(Debug, Clone, Copy)]
struct Room {
    server: Uuid,
    channel: Uuid,
}

/// The voice channel `caller` sits in. A timeout (GEL-113) or a waiting
/// period (GEL-157) answers as it does to a join, and so do rules to accept
/// (GEL-160) to someone who does not sit there.
async fn callers_room(state: &AppState, channel_id: Uuid, caller: Uuid) -> Result<Room, ApiError> {
    let (member, channel) = channel::channel_for(&state.db, channel_id, caller).await?;
    if channel.kind != ChannelKind::Voice {
        return Err(ApiError::NotFound);
    }
    let member = rules::in_call(state, member, channel_id).await?;
    member.require(Permission::JoinVoice)?;
    let server = member.server.id;
    if !state
        .gateway
        .voice_channels_of(server, caller)
        .await?
        .contains(&channel_id)
    {
        return Err(ApiError::Forbidden("Join the voice channel first."));
    }
    Ok(Room {
        server,
        channel: channel_id,
    })
}

/// The members of the server besides `caller` who may join the voice
/// channel now and whom the caller does not block; only `one` when given.
async fn ringable(
    state: &AppState,
    room: Room,
    caller: Uuid,
    one: Option<Uuid>,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT m.user_id FROM server_members m \
         JOIN servers s ON s.id = m.server_id JOIN users u ON u.id = m.user_id \
         WHERE m.server_id = $1 AND m.user_id <> $3 AND ($4 IS NULL OR m.user_id = $4) \
           AND u.deactivated_at IS NULL AND u.disabled_at IS NULL AND u.kind = 'person' \
           AND channel_visible_to($2, m.user_id) \
           AND (m.user_id = s.owner_id OR server_member_bits(m.server_id, m.user_id) & $5 <> 0) \
           AND NOT EXISTS (SELECT 1 FROM user_blocks b \
                           WHERE b.blocker_id = $3 AND b.blocked_id = m.user_id) \
         ORDER BY m.joined_at, m.user_id",
    )
    .bind(room.server)
    .bind(room.channel)
    .bind(caller)
    .bind(one)
    .bind(Permission::JoinVoice as i32)
    .fetch_all(&state.db)
    .await?)
}

/// `GET`: whom the caller may ring into the channel, without those in it.
/// Not who blocks the caller or does not want to be disturbed.
async fn candidates(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<Json<Candidates>, ApiError> {
    let room = callers_room(&state, channel_id, user.id).await?;
    let inside: Vec<Uuid> = state
        .gateway
        .voice_snapshot(room.server)
        .await?
        .into_iter()
        .filter(|entry| entry.c == channel_id)
        .map(|entry| entry.u)
        .collect();
    let waits = store::waits(&state, user.id).await?;
    let members = ringable(&state, room, user.id, None)
        .await?
        .into_iter()
        .filter(|member| !inside.contains(member))
        .map(|user_id| Candidate {
            user_id,
            retry_after: waits.get(&user_id).copied(),
        })
        .collect();
    Ok(Json(Candidates { members }))
}

/// `POST {user_id}`: rings them, `204`. Also when they sit in the channel
/// by now, and nothing rings then.
async fn ring(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<RingBody>,
) -> Result<StatusCode, ApiError> {
    let target = moderation::parse_target(&body.user_id)?;
    if target == user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "self",
        )])));
    }
    let room = callers_room(&state, channel_id, user.id).await?;
    let block = blocks::between(&state.db, user.id, target).await?;
    if block == Block::Mine {
        return Err(ApiError::Blocked);
    }
    if ringable(&state, room, user.id, Some(target))
        .await?
        .is_empty()
    {
        return Err(ApiError::Forbidden("They cannot join that channel."));
    }
    let seats = state.gateway.voice_channels_of(room.server, target).await?;
    if seats.contains(&channel_id) {
        return Ok(StatusCode::NO_CONTENT);
    }
    store::admit(&state, user.id, target).await?;
    // In the background whatever comes of it, so that how long the answer
    // takes does not tell a block either.
    if block == Block::None {
        tokio::spawn(async move {
            // Whoever sits in a voice channel of the server has the app
            // open.
            if let Err(err) = deliver(&state, user, target, room, seats.is_empty()).await {
                debug!(error = err.code(), "ring not delivered");
            }
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn deliver(
    state: &AppState,
    caller: User,
    target: Uuid,
    room: Room,
    may_push: bool,
) -> Result<(), ApiError> {
    let ring = Uuid::new_v4();
    if !store::place(state, target, room.channel, ring).await? {
        return Ok(());
    }
    let quiet: bool = sqlx::query_scalar(concat!(
        "SELECT ",
        crate::dnd_active!(),
        " OR EXISTS (SELECT 1 FROM notification_settings n \
                     WHERE n.user_id = u.id AND n.scope_kind = 'server' AND n.scope_id = $2 \
                       AND n.muted AND (n.muted_until IS NULL OR n.muted_until > now())) \
             OR ",
        crate::category_mutes!(),
        " FROM users u \
         LEFT JOIN channels ch ON ch.id = $3 \
         LEFT JOIN notification_settings cs ON cs.user_id = u.id \
           AND cs.scope_kind = 'channel' AND cs.scope_id = ch.id \
         LEFT JOIN notification_settings gs ON gs.user_id = u.id \
           AND gs.scope_kind = 'category' AND gs.scope_id = ch.category_id \
         WHERE u.id = $1"
    ))
    .bind(target)
    .bind(room.server)
    .bind(room.channel)
    .fetch_one(&state.db)
    .await?;
    let from = Author {
        id: caller.id,
        name: caller.name,
        avatar_url: caller.avatar_url,
        deleted: false,
        bot: false,
        webhook: false,
    };
    let at = chrono::Utc::now();
    if may_push && !quiet {
        push::voice::ring(state, &from, target, room.server, room.channel, (ring, at));
    }
    state
        .gateway
        .publish_user(
            target,
            &UserFrame::Ring {
                s: room.server,
                c: room.channel,
                n: Some(RingNotice {
                    id: ring,
                    at,
                    u: from,
                    q: quiet,
                }),
            },
        )
        .await
}

/// `DELETE`: the caller answered a ring into the channel, either way. The
/// notice closes on their other devices and the pushed one there too.
/// `404` when nobody rang them within [`ANSWERABLE`] or another device
/// answered: a tap on the push then only opens the channel's page, so its
/// address, sent by anyone as a link, joins no call.
async fn answer(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    let user = session.user.id;
    let ring = store::take(&state, user, channel_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let server: Option<Uuid> = sqlx::query_scalar("SELECT server_id FROM channels WHERE id = $1")
        .bind(channel_id)
        .fetch_optional(&state.db)
        .await?
        .flatten();
    let server = server.ok_or(ApiError::NotFound)?;
    push::voice::ring_over(&state, user, &session.hash, server, channel_id, ring);
    state
        .gateway
        .publish_user(
            user,
            &UserFrame::Ring {
                s: server,
                c: channel_id,
                n: None,
            },
        )
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// What rings keep in Redis, by its clock.
mod store {
    use std::collections::HashMap;

    use redis::Script;

    use super::{
        ANSWERABLE, ApiError, AppState, EVERY, PEOPLE_PER_CALLER, REDIS_PREFIX, RINGS_PER_PERSON,
        Uuid, WINDOW,
    };

    /// KEYS[1]: whom a caller rang within the window, each with when last.
    /// Counts a ring to ARGV[1] and answers 0, or the milliseconds to wait.
    /// ARGV[2] between two rings of a person, ARGV[3] the window, ARGV[4]
    /// the people in it.
    const ADMIT: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
local window = tonumber(ARGV[3])
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ms - window)
local last = redis.call('ZSCORE', KEYS[1], ARGV[1])
if last then
  local wait = tonumber(last) + tonumber(ARGV[2]) - ms
  if wait > 0 then return wait end
elseif redis.call('ZCARD', KEYS[1]) >= tonumber(ARGV[4]) then
  local oldest = redis.call('ZRANGE', KEYS[1], 0, 0, 'WITHSCORES')
  return math.max(1, tonumber(oldest[2]) + window - ms)
end
redis.call('ZADD', KEYS[1], ms, ARGV[1])
redis.call('PEXPIRE', KEYS[1], window)
return 0
"#;

    /// Whom the caller rang (KEYS[1]) within ARGV[1] ms, each followed by
    /// the milliseconds until the next ring.
    const WAITS: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
local rows = redis.call('ZRANGEBYSCORE', KEYS[1], '(' .. (ms - tonumber(ARGV[1])), '+inf', 'WITHSCORES')
local waits = {}
for i = 1, #rows, 2 do
  table.insert(waits, {rows[i], tonumber(rows[i+1]) + tonumber(ARGV[1]) - ms})
end
return waits
"#;

    /// KEYS[1]: the rings a person got within the window of ARGV[2] ms, at
    /// most ARGV[3]. Takes a place for ring ARGV[1] if one is free.
    const PLACE: &str = r#"
local now = redis.call('TIME')
local ms = tonumber(now[1])*1000 + math.floor(tonumber(now[2])/1000)
redis.call('ZREMRANGEBYSCORE', KEYS[1], '-inf', ms - tonumber(ARGV[2]))
if redis.call('ZCARD', KEYS[1]) >= tonumber(ARGV[3]) then return 0 end
redis.call('ZADD', KEYS[1], ms, ARGV[1])
redis.call('PEXPIRE', KEYS[1], ARGV[2])
return 1
"#;

    fn by_caller(caller: Uuid) -> String {
        format!("{REDIS_PREFIX}ring:by:{caller}")
    }

    fn to_person(person: Uuid) -> String {
        format!("{REDIS_PREFIX}ring:to:{person}")
    }

    /// The last ring into the channel that `person` did not answer.
    fn open_ring(person: Uuid, channel: Uuid) -> String {
        format!("{REDIS_PREFIX}ring:open:{person}:{channel}")
    }

    fn failed(err: redis::RedisError) -> ApiError {
        ApiError::Internal(format!("ring: {err}"))
    }

    /// Whole seconds, rounded up.
    fn seconds(ms: u64) -> u64 {
        ms.div_ceil(1000)
    }

    /// Counts a ring of `caller` to `target`, or refuses it.
    pub async fn admit(state: &AppState, caller: Uuid, target: Uuid) -> Result<(), ApiError> {
        let wait: u64 = state
            .gateway
            .with_redis(|mut conn| async move {
                Script::new(ADMIT)
                    .key(by_caller(caller))
                    .arg(target.to_string())
                    .arg(EVERY.as_millis() as u64)
                    .arg(WINDOW.as_millis() as u64)
                    .arg(PEOPLE_PER_CALLER)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(failed)?;
        match wait {
            0 => Ok(()),
            wait => Err(ApiError::RateLimited {
                retry_after: seconds(wait),
            }),
        }
    }

    /// Whom `caller` rang within [`EVERY`], with the seconds left.
    pub async fn waits(state: &AppState, caller: Uuid) -> Result<HashMap<Uuid, u64>, ApiError> {
        let rows: Vec<(String, u64)> = state
            .gateway
            .with_redis(|mut conn| async move {
                Script::new(WAITS)
                    .key(by_caller(caller))
                    .arg(EVERY.as_millis() as u64)
                    .invoke_async(&mut conn)
                    .await
            })
            .await
            .map_err(failed)?;
        Ok(rows
            .into_iter()
            .filter_map(|(person, wait)| Some((person.parse().ok()?, seconds(wait))))
            .collect())
    }

    /// Takes one of the rings `person` gets within the window; false when
    /// all are taken. The ring then waits for its answer.
    pub async fn place(
        state: &AppState,
        person: Uuid,
        channel: Uuid,
        ring: Uuid,
    ) -> Result<bool, ApiError> {
        state
            .gateway
            .with_redis(|mut conn| async move {
                let placed: bool = Script::new(PLACE)
                    .key(to_person(person))
                    .arg(ring.to_string())
                    .arg(WINDOW.as_millis() as u64)
                    .arg(RINGS_PER_PERSON)
                    .invoke_async(&mut conn)
                    .await?;
                if placed {
                    redis::cmd("SET")
                        .arg(open_ring(person, channel))
                        .arg(ring.to_string())
                        .arg("EX")
                        .arg(ANSWERABLE.as_secs())
                        .query_async::<()>(&mut conn)
                        .await?;
                }
                Ok(placed)
            })
            .await
            .map_err(failed)
    }

    /// The open ring of `person` into the channel, which is answered now.
    pub async fn take(
        state: &AppState,
        person: Uuid,
        channel: Uuid,
    ) -> Result<Option<Uuid>, ApiError> {
        let ring: Option<String> = state
            .gateway
            .with_redis(|mut conn| async move {
                redis::cmd("GETDEL")
                    .arg(open_ring(person, channel))
                    .query_async(&mut conn)
                    .await
            })
            .await
            .map_err(failed)?;
        Ok(ring.and_then(|ring| ring.parse().ok()))
    }
}
