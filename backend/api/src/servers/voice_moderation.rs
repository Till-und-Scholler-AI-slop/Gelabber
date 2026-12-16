//! Voice moderation (GEL-145): a moderator disconnects a member from a call,
//! moves them to another voice channel, or mutes or deafens them for
//! everyone. It needs `moderate_members` and reaches only those kick reaches
//! ([`moderation::guard_target`]). Mute and deafen are stored per server
//! (`server_voice_mutes`), outlive the call and the membership, and are
//! enforced by the media service through the ticket (`a`, `h`): each change
//! rotates the member's media generation after the commit, so the current
//! media peer ends and the next ticket says what they may now. Every action
//! writes server audit entries (GEL-140).

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{Moderated, UserFrame};
use crate::json::Body;
use crate::media;
use crate::path::Id;
use crate::servers::audit::{self, Action, Entry};
use crate::servers::channel::{Channel, ChannelKind};
use crate::servers::membership::{self, Membership};
use crate::servers::moderation;
use crate::servers::permissions::Permission;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/voice/disconnect", post(disconnect))
        .route("/api/servers/{id}/voice/move", post(move_member))
        .route("/api/servers/{id}/voice/mute", post(mute))
        .route("/api/servers/{id}/voice/destinations", get(destinations))
}

#[derive(Debug, Deserialize)]
struct TargetBody {
    #[serde(default)]
    user_id: String,
}

#[derive(Debug, Deserialize)]
struct MoveBody {
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    channel_id: String,
}

/// The flags to set; one at least.
#[derive(Debug, Deserialize)]
struct MuteBody {
    #[serde(default)]
    user_id: String,
    muted: Option<bool>,
    deafened: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct DestinationParams {
    #[serde(default)]
    user_id: String,
}

#[derive(Debug, Serialize)]
struct Destinations {
    channel_ids: Vec<Uuid>,
}

/// What a moderator imposed on `user_id`'s voice in `server_id`: nothing
/// unless a row says so.
pub async fn load(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Moderated, ApiError> {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT muted, deafened FROM server_voice_mutes WHERE server_id = $1 AND user_id = $2",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?;
    Ok(
        row.map_or_else(Moderated::default, |(muted, deafened)| Moderated {
            muted,
            deafened,
        }),
    )
}

/// The caller, who must hold `moderate_members`, and the member they act
/// on, whom they must outrank. Someone who is no member is not found.
async fn moderator_and_target(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    actor_id: Uuid,
    raw_target: &str,
) -> Result<(Membership, Membership), ApiError> {
    let actor = membership::load(&mut *db, server_id, actor_id).await?;
    actor.require(Permission::ModerateMembers)?;
    let target_id = moderation::parse_target(raw_target)?;
    let target = moderation::guard_target(db, &actor, target_id, &moderation::VOICE)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok((actor, target))
}

async fn disconnect(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let (_, target) = moderator_and_target(&mut tx, server_id, user.id, &body.user_id).await?;
    let seats = state
        .gateway
        .voice_channels_of(server_id, target.user_id)
        .await?;
    if seats.is_empty() {
        return Err(ApiError::NotFound);
    }
    for channel in channels(&mut tx, server_id, &seats).await? {
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::MemberVoiceDisconnect)
                .user(target.user_id)
                .target(channel.id, &channel.name),
        )
        .await?;
    }
    tx.commit().await?;
    remove(&state, server_id, target.user_id, &seats, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn move_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<MoveBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let (actor, target) = moderator_and_target(&mut tx, server_id, user.id, &body.user_id).await?;
    let channel_id: Uuid = body
        .channel_id
        .trim()
        .parse()
        .map_err(|_| ApiError::NotFound)?;
    let destination = channels(&mut tx, server_id, &[channel_id])
        .await?
        .pop()
        .filter(|channel| channel.kind == ChannelKind::Voice && actor.sees(channel))
        .ok_or(ApiError::NotFound)?;
    if !may_join(&target, &destination) {
        return Err(ApiError::Forbidden("They cannot join that channel."));
    }
    let seats = state
        .gateway
        .voice_channels_of(server_id, target.user_id)
        .await?;
    if seats.is_empty() {
        return Err(ApiError::NotFound);
    }
    let from: Vec<Uuid> = seats
        .into_iter()
        .filter(|channel| *channel != destination.id)
        .collect();
    if from.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::MemberVoiceMove)
            .user(target.user_id)
            .target(destination.id, &destination.name),
    )
    .await?;
    tx.commit().await?;
    remove(
        &state,
        server_id,
        target.user_id,
        &from,
        Some(destination.id),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn mute(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<MuteBody>,
) -> Result<Json<Moderated>, ApiError> {
    if body.muted.is_none() && body.deafened.is_none() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "muted", "required",
        )])));
    }
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let (_, target) = moderator_and_target(&mut tx, server_id, user.id, &body.user_id).await?;
    let before = load(&mut tx, server_id, target.user_id).await?;
    let after = Moderated {
        muted: body.muted.unwrap_or(before.muted),
        deafened: body.deafened.unwrap_or(before.deafened),
    };
    if after == before {
        return Ok(Json(after));
    }
    if after == Moderated::default() {
        sqlx::query("DELETE FROM server_voice_mutes WHERE server_id = $1 AND user_id = $2")
            .bind(server_id)
            .bind(target.user_id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO server_voice_mutes (server_id, user_id, muted, deafened, set_by) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (server_id, user_id) DO UPDATE \
             SET muted = $3, deafened = $4, set_by = $5, set_at = now()",
        )
        .bind(server_id)
        .bind(target.user_id)
        .bind(after.muted)
        .bind(after.deafened)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    }
    let changes = [
        (
            before.muted,
            after.muted,
            Action::MemberVoiceMute,
            Action::MemberVoiceUnmute,
        ),
        (
            before.deafened,
            after.deafened,
            Action::MemberVoiceDeafen,
            Action::MemberVoiceUndeafen,
        ),
    ];
    for (was, is, on, off) in changes {
        if was != is {
            let action = if is { on } else { off };
            audit::record(
                &mut tx,
                server_id,
                user.id,
                Entry::new(action).user(target.user_id),
            )
            .await?;
        }
    }
    tx.commit().await?;
    // After the commit: a ticket the member's media asks for next reads the
    // new state.
    state
        .gateway
        .revoke_members(server_id, &[target.user_id])
        .await?;
    state
        .gateway
        .publish_user(
            target.user_id,
            &UserFrame::VoiceModerated {
                s: server_id,
                f: after,
            },
        )
        .await?;
    Ok(Json(after))
}

/// The voice channels the caller sees and the target may join, as listed.
async fn destinations(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<DestinationParams>,
) -> Result<Json<Destinations>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let (actor, target) =
        moderator_and_target(&mut conn, server_id, user.id, &params.user_id).await?;
    let voice: Vec<Channel> = sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        crate::servers::channel::channel_columns!(),
        " FROM channels c WHERE c.server_id = $1 AND c.kind = 'voice' \
          ORDER BY c.created_at, c.id"
    ))
    .bind(server_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(Destinations {
        channel_ids: voice
            .into_iter()
            .filter(|channel| actor.sees(channel) && may_join(&target, channel))
            .map(|channel| channel.id)
            .collect(),
    }))
}

fn may_join(member: &Membership, channel: &Channel) -> bool {
    member.can(Permission::JoinVoice) && member.sees(channel)
}

/// The channels of `server_id` among `ids`.
async fn channels(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Channel>, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        crate::servers::channel::channel_columns!(),
        " FROM channels c WHERE c.server_id = $1 AND c.id = ANY($2) ORDER BY c.id"
    ))
    .bind(server_id)
    .bind(ids)
    .fetch_all(db)
    .await?)
}

/// Takes `user_id` out of `seats`, with `to` into that channel: marks the
/// seats' channels so no ticket for them comes before a rejoin, rotates
/// their media generation, so the ticket for `to` is the first that
/// counts, then tells the API process that holds each seat.
async fn remove(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
    seats: &[Uuid],
    to: Option<Uuid>,
) -> Result<(), ApiError> {
    // Before the rotation: a ticket minted after it sees the mark. Serves
    // apps before v0.20, which ignore `vr`; remove in v0.21.
    let marks: Vec<String> = seats
        .iter()
        .map(|channel| media::removed_key(user_id, *channel))
        .collect();
    state
        .gateway
        .with_redis(|mut conn| {
            let mut pipe = redis::pipe();
            for mark in &marks {
                pipe.cmd("SET")
                    .arg(mark)
                    .arg(1)
                    .arg("EX")
                    .arg(media::REMOVED_FOR.as_secs())
                    .ignore();
            }
            async move { pipe.query_async::<()>(&mut conn).await }
        })
        .await
        .map_err(|err| ApiError::Internal(format!("redis: {err}")))?;
    state.gateway.revoke_members(server_id, &[user_id]).await?;
    for channel in seats {
        state
            .gateway
            .publish_user(
                user_id,
                &UserFrame::VoiceRemoved {
                    s: server_id,
                    c: *channel,
                    to,
                },
            )
            .await?;
    }
    Ok(())
}
