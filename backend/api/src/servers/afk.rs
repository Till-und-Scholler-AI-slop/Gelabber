//! The AFK channel (GEL-198): a server moves members who are idle in one of
//! its voice channels into a voice channel of its choice, where nobody
//! speaks ([`Membership::talks_in`]).
//!
//! Idle is a member without input or speech on any of their devices for the
//! server's time. The clients say so (`op: "p"`, `a`); one that does not
//! (v0.24) is never moved, so a false report can only keep someone where
//! they are. Who is live or shows their camera stays, and so does who may
//! not join the AFK channel. Watching a Live does not count. Nobody is moved
//! back, and the moves are not in the audit log.

use std::sync::atomic::Ordering;
use std::time::Duration;

use sqlx::PgConnection;
use uuid::Uuid;

use super::channel::ChannelKind;
use super::membership::{self, Membership};
use super::voice_moderation;
use crate::error::ApiError;
use crate::gateway::protocol::RemovalReason;
use crate::state::{AppState, Worker};

pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(15);

/// Whether `channel_id` can be the AFK channel: a voice channel of the
/// server that `member` sees.
pub(super) async fn takes_idle(
    db: &mut PgConnection,
    member: &Membership,
    channel_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(
        voice_moderation::channels(db, member.server.id, &[channel_id])
            .await?
            .iter()
            .any(|channel| channel.kind == ChannelKind::Voice && member.sees(channel)),
    )
}

/// Moves whoever is idle in a voice seat of this process. Several processes
/// and repeated passes move nobody twice ([`crate::gateway::Gateway`]'s
/// claim). Returns how many were moved.
pub async fn sweep(state: &AppState) -> Result<usize, ApiError> {
    let seats = state.gateway.movable_seats().await;
    if seats.is_empty() {
        return Ok(0);
    }
    let servers: Vec<Uuid> = seats.keys().copied().collect();
    let servers: Vec<(Uuid, i32)> = sqlx::query_as(
        "SELECT id, afk_timeout_s FROM servers \
         WHERE id = ANY($1) AND afk_channel_id IS NOT NULL AND blocked_at IS NULL",
    )
    .bind(&servers)
    .fetch_all(&state.db)
    .await?;
    let mut moved = 0;
    for (server_id, timeout_s) in servers {
        let timeout = Duration::from_secs(timeout_s.unsigned_abs().into());
        for &user_id in &seats[&server_id] {
            let idle = state.gateway.claim_afk_move(server_id, user_id, timeout);
            if idle.await? && move_idle(state, server_id, user_id).await? {
                moved += 1;
            }
        }
    }
    Ok(moved)
}

/// Moves one idle member with the settings and permissions as they are now;
/// `false` when they stay.
async fn move_idle(state: &AppState, server_id: Uuid, user_id: Uuid) -> Result<bool, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = match membership::load(&mut *tx, server_id, user_id).await {
        Ok(member) => member,
        Err(ApiError::NotFound | ApiError::ServerBlocked) => return Ok(false),
        Err(err) => return Err(err),
    };
    let Some(afk) = member.server.afk_channel_id else {
        return Ok(false);
    };
    let destination = voice_moderation::channels(&mut tx, server_id, &[afk]).await?;
    if !destination
        .iter()
        .any(|channel| voice_moderation::may_join(&member, channel))
        || state.gateway.shows_picture(server_id, user_id).await?
    {
        return Ok(false);
    }
    let from: Vec<Uuid> = state
        .gateway
        .voice_channels_of(server_id, user_id)
        .await?
        .into_iter()
        .filter(|channel| *channel != afk)
        .collect();
    if from.is_empty() {
        return Ok(false);
    }
    tx.commit().await?;
    let reason = Some(RemovalReason::Afk);
    voice_moderation::remove(state, server_id, user_id, &from, Some(afk), reason).await?;
    Ok(true)
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.afk else {
        return;
    };
    if state.afk_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state).await {
                Ok(_) => state.worker_passes.finished(Worker::Afk),
                Err(error) => tracing::warn!(error = error.code(), "AFK sweep failed"),
            }
        }
    });
}
