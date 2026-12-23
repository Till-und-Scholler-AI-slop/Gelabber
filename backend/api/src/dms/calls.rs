//! Calls in DMs and groups (GEL-322).
//!
//! A conversation is a voice channel of its own: `s` and `c` are both its
//! id, on the gateway and in the media ticket. Every member may join, speak,
//! show a camera and go live; there is nobody to moderate, no AFK channel, no
//! status and no room view. A message request cannot be called, nor a DM with
//! a block either way ([`authorize`]).
//!
//! The first to join says `ring` and starts the call: a `conversation_calls`
//! row. Everyone else in the conversation is rung once, for [`RING`]
//! (`op: "cr"`, and a push where no page is in front). A caller rings the
//! same person at most once in [`EVERY`]. In a group two people with a block
//! between them do not ring each other; the caller sees what they see of
//! someone who does not answer. The caller hears how the ring goes
//! (`op: "cs"`).
//!
//! The call goes on until the last person left, or [`GRACE`] after the last
//! one lost the connection. Then a line takes the place of the row, in one
//! transaction, so that a call leaves one line whatever process dies. The
//! line counts as unread for whoever was rung and did not answer
//! (`messages::workflows`), and is not pushed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::{FromRow, PgConnection};
use tokio::time::Instant;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::auth::session::CurrentSession;
use crate::auth::user::User;
use crate::blocks;
use crate::error::ApiError;
use crate::gateway::delivery;
use crate::gateway::protocol::{CallStatus, REDIS_PREFIX, RingNotice, RingState, UserFrame};
use crate::i18n::{self, Locale};
use crate::json::Body;
use crate::messages::Author;
use crate::messages::system::{Named, SystemMessage};
use crate::path::Id;
use crate::push;
use crate::state::{AppState, Worker};

/// How long a call rings, on the clients and at a push service.
pub const RING: Duration = Duration::from_secs(30);
/// One ring per caller and person in this long.
pub const EVERY: Duration = Duration::from_secs(120);
/// How long a call waits for the last person to come back who lost the
/// connection.
pub const GRACE: Duration = Duration::from_secs(30);
/// How often the calls are looked at. Whoever hangs up is seen at once.
pub(crate) const TICK: Duration = Duration::from_secs(2);

/// Whether `user_id` may be in the call of conversation `channel_id`: a
/// member, and in a DM no request, no block and a peer who can be called.
/// The one the peer blocks reads the neutral `call_unavailable`.
pub async fn authorize(
    db: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    #[derive(FromRow)]
    struct Row {
        dm: bool,
        request: bool,
        peer_deleted: bool,
        peer_away: bool,
    }
    let row: Row = sqlx::query_as(
        "SELECT c.kind = 'dm' AS dm, c.dm_request_by IS NOT NULL AS request, \
                COALESCE(u.deleted_at IS NOT NULL, false) AS peer_deleted, \
                COALESCE(u.deactivated_at IS NOT NULL OR u.disabled_at IS NOT NULL, false) \
                  AS peer_away \
         FROM channels c \
         JOIN channel_members me ON me.channel_id = c.id AND me.user_id = $2 \
         LEFT JOIN channel_members p \
           ON c.kind = 'dm' AND p.channel_id = c.id AND p.user_id <> $2 \
         LEFT JOIN users u ON u.id = p.user_id \
         WHERE c.id = $1 AND c.kind IN ('dm', 'group')",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ApiError::NotFound)?;
    if !row.dm {
        return Ok(());
    }
    if row.request {
        return Err(ApiError::Forbidden("A message request cannot be called."));
    }
    if row.peer_deleted {
        return Err(ApiError::PeerDeleted);
    }
    blocks::in_dm(&mut *db, channel_id, user_id)
        .await?
        .refuse(ApiError::CallUnavailable)?;
    if row.peer_away {
        return Err(ApiError::CallUnavailable);
    }
    Ok(())
}

/// [`authorize`] for someone who sits in the call.
pub(crate) async fn may_stay(
    db: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    match authorize(db, channel_id, user_id).await {
        Ok(()) => Ok(true),
        Err(
            ApiError::NotFound
            | ApiError::Forbidden(_)
            | ApiError::Blocked
            | ApiError::CallUnavailable
            | ApiError::PeerDeleted,
        ) => Ok(false),
        Err(err) => Err(err),
    }
}

/// How someone stands to the call of their conversation
/// (`conversation_call_people.state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum Stance {
    Ringing,
    /// See [`RingState::Limited`].
    Limited,
    /// Took the call on a device that has not joined yet.
    Answered,
    Declined,
    Joined,
}

/// The call that runs in a conversation.
#[derive(Debug, Clone, FromRow)]
struct Call {
    id: Uuid,
    started_by: Uuid,
    started_at: DateTime<Utc>,
}

async fn running(db: &mut PgConnection, channel_id: Uuid) -> Result<Option<Call>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, started_by, started_at FROM conversation_calls WHERE channel_id = $1",
    )
    .bind(channel_id)
    .fetch_optional(db)
    .await?)
}

async fn people(db: &mut PgConnection, channel_id: Uuid) -> Result<Vec<(Uuid, Stance)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT user_id, state FROM conversation_call_people WHERE channel_id = $1")
            .bind(channel_id)
            .fetch_all(db)
            .await?,
    )
}

/// What a join will do ([`admit`]).
#[derive(Debug)]
pub(crate) enum Admission {
    /// It starts a call, after the one that nobody sat in any more.
    Starts(Option<Over>),
    Joins,
}

/// Whether `user_id` may join the call now, or with `ring` start one. Takes
/// the channel lock, which the caller holds until the seat is taken and
/// [`seated`] committed: no block, leave or end of the call comes between.
pub(crate) async fn admit(
    state: &AppState,
    db: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
    ring: bool,
) -> Result<Admission, ApiError> {
    delivery::lock_channel(db, channel_id).await?;
    authorize(db, channel_id, user_id).await?;
    let runs = running(db, channel_id).await?.is_some();
    match (runs, ring) {
        (true, false) => Ok(Admission::Joins),
        (false, false) => Err(ApiError::CallOver),
        (false, true) => Ok(Admission::Starts(None)),
        (true, true) if state.gateway.voice_occupied(channel_id).await?.seated => {
            Ok(Admission::Joins)
        }
        (true, true) => Ok(Admission::Starts(finish(db, channel_id, true).await?)),
    }
}

/// `user` took a seat after [`admit`]. What follows from it goes out once
/// the caller's transaction committed.
pub(crate) async fn seated(
    state: &AppState,
    db: &mut PgConnection,
    channel_id: Uuid,
    user: &User,
    admission: Admission,
) -> Result<(), ApiError> {
    let starts = match admission {
        Admission::Starts(before) => {
            sqlx::query("INSERT INTO conversation_calls (channel_id, started_by) VALUES ($1, $2)")
                .bind(channel_id)
                .bind(user.id)
                .execute(&mut *db)
                .await?;
            Some(before)
        }
        Admission::Joins => None,
    };
    let was_rung =
        set_stance(db, channel_id, user.id, Stance::Joined).await? == Some(Stance::Ringing);
    let (state, user) = (state.clone(), user.clone());
    tokio::spawn(async move {
        let result = match starts {
            Some(before) => ring(&state, &user, channel_id, before).await,
            None => joined(&state, user.id, channel_id, was_rung).await,
        };
        if let Err(err) = result {
            warn!(error = err.code(), %channel_id, "call not announced");
        }
    });
    Ok(())
}

/// Returns the stance `user_id` had before.
async fn set_stance(
    db: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
    stance: Stance,
) -> Result<Option<Stance>, ApiError> {
    let before = sqlx::query_scalar(
        "SELECT state FROM conversation_call_people WHERE channel_id = $1 AND user_id = $2",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_optional(&mut *db)
    .await?;
    sqlx::query(
        "INSERT INTO conversation_call_people (channel_id, user_id, state) VALUES ($1, $2, $3) \
         ON CONFLICT (channel_id, user_id) DO UPDATE SET state = excluded.state",
    )
    .bind(channel_id)
    .bind(user_id)
    .bind(stance)
    .execute(&mut *db)
    .await?;
    Ok(before)
}

/// Rings everyone else of the conversation into the call `caller` started.
/// The channel lock waits for the commit of the join; without it there is no
/// call and nobody rings.
async fn ring(
    state: &AppState,
    caller: &User,
    channel_id: Uuid,
    before: Option<Over>,
) -> Result<(), ApiError> {
    #[derive(FromRow)]
    struct Callee {
        id: Uuid,
        quiet: bool,
        blocked: bool,
    }
    let mut tx = state.db.begin().await?;
    delivery::lock_channel(&mut tx, channel_id).await?;
    let Some(call) = running(&mut tx, channel_id).await? else {
        return Ok(());
    };
    if let Some(before) = before {
        before.tell(state).await;
    }
    let callees: Vec<Callee> = sqlx::query_as(concat!(
        "SELECT u.id, (",
        crate::dnd_active!(),
        " OR COALESCE(cs.level = 'none', false) \
          OR (cs.muted AND (cs.muted_until IS NULL OR cs.muted_until > now())) IS TRUE) AS quiet, \
                EXISTS (SELECT 1 FROM user_blocks b \
                        WHERE (b.blocker_id = u.id AND b.blocked_id = $2) \
                           OR (b.blocker_id = $2 AND b.blocked_id = u.id)) AS blocked \
         FROM channel_members m JOIN users u ON u.id = m.user_id \
         LEFT JOIN notification_settings cs ON cs.user_id = u.id \
           AND cs.scope_kind = 'channel' AND cs.scope_id = m.channel_id \
         WHERE m.channel_id = $1 AND u.id <> $2 \
           AND u.deleted_at IS NULL AND u.deactivated_at IS NULL AND u.disabled_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM conversation_call_people p \
                           WHERE p.channel_id = $1 AND p.user_id = u.id)",
    ))
    .bind(channel_id)
    .bind(caller.id)
    .fetch_all(&mut *tx)
    .await?;
    let ids: Vec<Uuid> = callees.iter().map(|callee| callee.id).collect();
    let rings = claim(state, caller.id, &ids).await?;
    for id in ids {
        let stance = if rings.contains(&id) {
            Stance::Ringing
        } else {
            Stance::Limited
        };
        set_stance(&mut tx, channel_id, id, stance).await?;
    }
    super::reopen(&mut tx, channel_id, None).await?;
    tx.commit().await?;
    delivery::wake(state);
    let from = Author {
        id: caller.id,
        name: caller.name.clone(),
        avatar_url: caller.avatar_url.clone(),
        deleted: false,
        bot: false,
        webhook: false,
    };
    let at = Utc::now();
    for callee in callees
        .into_iter()
        .filter(|c| rings.contains(&c.id) && !c.blocked)
    {
        if !callee.quiet {
            push::voice::call(state, &from, callee.id, channel_id, (call.id, at));
        }
        let n = RingNotice {
            id: call.id,
            at,
            u: from.clone(),
            q: callee.quiet,
        };
        let frame = UserFrame::CallRing {
            c: channel_id,
            n: Some(n),
        };
        super::publish(state, callee.id, frame).await;
    }
    tell_caller(state, channel_id).await
}

/// Which of `people` the caller may ring now; they count as rung from here.
async fn claim(state: &AppState, caller: Uuid, people: &[Uuid]) -> Result<HashSet<Uuid>, ApiError> {
    if people.is_empty() {
        return Ok(HashSet::new());
    }
    let set: Vec<Option<String>> = state
        .gateway
        .with_redis(|mut conn| async move {
            let mut pipe = redis::pipe();
            for person in people {
                pipe.cmd("SET")
                    .arg(format!("{REDIS_PREFIX}call:rang:{caller}:{person}"))
                    .arg(1)
                    .arg("NX")
                    .arg("EX")
                    .arg(EVERY.as_secs());
            }
            pipe.query_async(&mut conn).await
        })
        .await
        .map_err(|err| ApiError::Internal(format!("call ring: {err}")))?;
    let free = people.iter().zip(set).filter(|(_, set)| set.is_some());
    Ok(free.map(|(person, _)| *person).collect())
}

/// `user` joined a call that runs: their other devices stop ringing, and the
/// caller hears it. The caller, back after a reconnect, reads how it goes.
async fn joined(
    state: &AppState,
    user: Uuid,
    channel_id: Uuid,
    was_rung: bool,
) -> Result<(), ApiError> {
    let call = {
        let mut tx = state.db.begin().await?;
        delivery::lock_channel(&mut tx, channel_id).await?;
        running(&mut tx, channel_id).await?
    };
    let Some(call) = call else {
        return Ok(());
    };
    if was_rung {
        stop_ringing(state, user, &[], channel_id, call.id).await;
    }
    tell_caller(state, channel_id).await
}

/// Every device of `user` stops ringing; the push too, but for `session`'s.
async fn stop_ringing(state: &AppState, user: Uuid, session: &[u8], channel_id: Uuid, call: Uuid) {
    push::voice::call_over(state, user, session, channel_id, call);
    let frame = UserFrame::CallRing {
        c: channel_id,
        n: None,
    };
    super::publish(state, user, frame).await;
}

/// Tells whoever started the call how its ring goes ([`CallStatus`]).
async fn tell_caller(state: &AppState, channel_id: Uuid) -> Result<(), ApiError> {
    let mut db = state.db.acquire().await?;
    let Some(call) = running(&mut db, channel_id).await? else {
        return Ok(());
    };
    let people: BTreeMap<Uuid, RingState> = people(&mut db, channel_id)
        .await?
        .into_iter()
        .filter_map(|(user, stance)| {
            let state = match stance {
                Stance::Ringing => RingState::Ringing,
                Stance::Limited => RingState::Limited,
                Stance::Declined => RingState::Declined,
                Stance::Answered | Stance::Joined => return None,
            };
            Some((user, state))
        })
        .collect();
    let rung_for = (Utc::now() - call.started_at).to_std().unwrap_or_default();
    let left = RING.saturating_sub(rung_for);
    let status = CallStatus {
        c: channel_id,
        left: u64::try_from(left.as_millis()).unwrap_or_default(),
        people,
    };
    super::publish(state, call.started_by, UserFrame::CallStatus(status)).await;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub(super) struct AnswerBody {
    /// Takes the call: the client joins next. Else declines it.
    accept: bool,
}

/// `POST /api/dms/{id}/call/answer`: the caller answers the ring, for all
/// their devices, `204`. `404` when nobody rings them there or another
/// device answered: a tap on the push then only opens the conversation, so
/// its address, sent by anyone as a link, joins no call.
pub(super) async fn answer(
    State(state): State<AppState>,
    session: CurrentSession,
    Id(channel_id): Id,
    Body(body): Body<AnswerBody>,
) -> Result<StatusCode, ApiError> {
    let user = session.user.id;
    let mut tx = state.db.begin().await?;
    delivery::lock_channel(&mut tx, channel_id).await?;
    authorize(&mut tx, channel_id, user).await?;
    let call: Option<Uuid> = sqlx::query_scalar(
        "UPDATE conversation_call_people p SET state = $3 FROM conversation_calls c \
         WHERE c.channel_id = p.channel_id AND p.channel_id = $1 AND p.user_id = $2 \
           AND p.state = 'ringing' \
         RETURNING c.id",
    )
    .bind(channel_id)
    .bind(user)
    .bind(if body.accept {
        Stance::Answered
    } else {
        Stance::Declined
    })
    .fetch_optional(&mut *tx)
    .await?;
    let call = call.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    stop_ringing(&state, user, &session.hash, channel_id, call).await;
    tell_caller(&state, channel_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A call that ended: whose devices may still ring for it.
#[derive(Debug)]
pub(crate) struct Over {
    channel_id: Uuid,
    call: Uuid,
    ringing: Vec<Uuid>,
}

impl Over {
    async fn tell(self, state: &AppState) {
        for user in self.ringing {
            stop_ringing(state, user, &[], self.channel_id, self.call).await;
        }
    }
}

/// Ends the call of a conversation, whose channel lock the caller holds, and
/// writes its line. `lost`: the last person did not hang up, and the call
/// ended when they were last seen. A call that rang nobody and that nobody
/// joined leaves no line.
async fn finish(
    db: &mut PgConnection,
    channel_id: Uuid,
    lost: bool,
) -> Result<Option<Over>, ApiError> {
    #[derive(FromRow)]
    struct Ended {
        id: Uuid,
        started_by: Uuid,
        name: String,
        locale: Locale,
        seconds: i64,
    }
    let people = people(db, channel_id).await?;
    let ended: Option<Ended> = sqlx::query_as(
        "DELETE FROM conversation_calls c USING users u \
         WHERE c.channel_id = $1 AND u.id = c.started_by \
         RETURNING c.id, c.started_by, u.name, u.locale, \
                   GREATEST(0, floor(extract(epoch FROM \
                     CASE WHEN $2 THEN c.seen_at ELSE clock_timestamp() END - c.started_at)))::bigint \
                     AS seconds",
    )
    .bind(channel_id)
    .bind(lost)
    .fetch_optional(&mut *db)
    .await?;
    let Some(ended) = ended else {
        return Ok(None);
    };
    let (mut taken, mut rang, mut missed) = (false, false, Vec::new());
    for (user, stance) in people {
        match stance {
            Stance::Joined => taken |= user != ended.started_by,
            Stance::Ringing => missed.push(user),
            Stance::Answered | Stance::Declined => rang = true,
            Stance::Limited => {}
        }
    }
    missed.sort_unstable();
    if taken || rang || !missed.is_empty() {
        let seconds = taken.then_some(ended.seconds);
        let line = SystemMessage::Call {
            text: i18n::call_line(ended.locale, &ended.name, seconds),
            by: Named {
                id: ended.started_by,
                name: ended.name,
            },
            seconds,
            missed: missed.clone(),
        };
        crate::messages::write_line(db, channel_id, channel_id, ended.started_by, &line).await?;
        super::reopen(db, channel_id, None).await?;
    }
    Ok(Some(Over {
        channel_id,
        call: ended.id,
        ringing: missed,
    }))
}

/// Ends the call if nobody sits in it any more. A place held for someone who
/// dropped out keeps it, unless the call is `lost`.
async fn close(state: &AppState, channel_id: Uuid, lost: bool) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    delivery::lock_channel(&mut tx, channel_id).await?;
    let now = state.gateway.voice_occupied(channel_id).await?;
    if now.seated || (now.held && !lost) {
        return Ok(());
    }
    let over = finish(&mut tx, channel_id, lost).await?;
    tx.commit().await?;
    if let Some(over) = over {
        delivery::wake(state);
        debug!(%channel_id, lost, "call over");
        over.tell(state).await;
    }
    Ok(())
}

/// Since when this process has seen nobody in a call. Kept here and not in
/// the row, so that after a restart of the server everyone has [`GRACE`] to
/// come back.
#[derive(Debug, Default)]
pub struct Watch(HashMap<Uuid, Instant>);

/// Looks at every call: those with someone in it are noted as seen, and one
/// that stayed empty for `grace` ends.
pub async fn sweep(state: &AppState, watch: &mut Watch, grace: Duration) -> Result<(), ApiError> {
    let calls: Vec<Uuid> = sqlx::query_scalar("SELECT channel_id FROM conversation_calls")
        .fetch_all(&state.db)
        .await?;
    let running: HashSet<Uuid> = calls.iter().copied().collect();
    watch.0.retain(|call, _| running.contains(call));
    state.gateway.set_calls(running);
    let mut seen = Vec::new();
    for call in calls {
        if state.gateway.voice_occupied(call).await?.seated {
            watch.0.remove(&call);
            seen.push(call);
        } else if watch.0.entry(call).or_insert_with(Instant::now).elapsed() >= grace {
            close(state, call, true).await?;
        }
    }
    if !seen.is_empty() {
        sqlx::query(
            "UPDATE conversation_calls SET seen_at = now() \
             WHERE channel_id = ANY($1) AND seen_at < now() - interval '5 seconds'",
        )
        .bind(&seen)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.calls else {
        return;
    };
    if state.call_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut watch = Watch::default();
        loop {
            tokio::select! {
                left = state.gateway.calls_left() => {
                    for call in left {
                        if let Err(error) = close(&state, call, false).await {
                            warn!(error = error.code(), "call not ended; the sweep does it");
                        }
                    }
                }
                _ = tick.tick() => {
                    if state.db.is_closed() {
                        break;
                    }
                    match sweep(&state, &mut watch, GRACE).await {
                        Ok(()) => state.worker_passes.finished(Worker::Calls),
                        Err(error) => warn!(error = error.code(), "call sweep failed"),
                    }
                }
            }
        }
    });
}
