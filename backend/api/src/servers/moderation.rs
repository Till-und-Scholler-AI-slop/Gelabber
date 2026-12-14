//! Kick, ban, unban (issue #15). They need `moderate_members` (v0.10; before,
//! `manage_server`). Kick and ban reach only members ranked below the caller
//! (GEL-317, [`membership::Rank`]); the owner reaches everyone. A ban row
//! survives membership, so an invite cannot bring the user back.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{EventKind, Recheck, publish_server};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permission;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/kick", post(kick_member))
        .route("/api/servers/{id}/ban", post(ban_member))
        .route("/api/servers/{id}/bans", get(list_bans))
        .route(
            "/api/servers/{id}/bans/{user_id}",
            axum::routing::delete(unban_member),
        )
}

#[derive(Debug, Deserialize)]
pub struct TargetBody {
    #[serde(default)]
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Ban {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// `None` once the account that issued the ban was deleted; the ban
    /// stays (migration 0034).
    pub banned_by: Option<Uuid>,
    pub banned_at: DateTime<Utc>,
}

fn parse_target(raw: &str) -> Result<Uuid, ApiError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "required",
        )])));
    }
    value.parse().map_err(|_| ApiError::NotFound)
}

async fn kick_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    let target_id = parse_target(&body.user_id)?;
    guard_target(&mut tx, &actor, target_id).await?;

    let removed = sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        > 0;
    if !removed {
        return Err(ApiError::NotFound);
    }
    info!(server_id = %server_id, user_id = %target_id, "member kicked");
    after_removal(&state, &mut tx, server_id, target_id, "kicked").await?;
    tx.commit().await?;
    state
        .gateway
        .announce_recheck(Recheck::User(target_id))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn ban_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    let target_id = parse_target(&body.user_id)?;
    guard_target(&mut tx, &actor, target_id).await?;
    ensure_user_exists(&mut tx, target_id).await?;

    sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3) \
         ON CONFLICT (server_id, user_id) DO NOTHING",
    )
    .bind(server_id)
    .bind(target_id)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    // Their links would let a second account of theirs back in, and once
    // banned they can no longer revoke them themselves.
    sqlx::query("DELETE FROM invites WHERE server_id = $1 AND created_by = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    // A banned person's request to join, pending or declined, goes too.
    sqlx::query("DELETE FROM server_join_requests WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    info!(server_id = %server_id, user_id = %target_id, "member banned");
    after_removal(&state, &mut tx, server_id, target_id, "banned").await?;
    tx.commit().await?;
    state
        .gateway
        .announce_recheck(Recheck::User(target_id))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_bans(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<Ban>>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let rows = sqlx::query_as::<_, Ban>(
        "SELECT b.user_id, u.name, u.avatar_url, b.banned_by, b.banned_at \
         FROM server_bans b JOIN users u ON u.id = b.user_id \
         WHERE b.server_id = $1 \
         ORDER BY b.banned_at, b.user_id",
    )
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn unban_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
) -> Result<StatusCode, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;

    let deleted = sqlx::query("DELETE FROM server_bans WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    info!(server_id = %server_id, user_id = %target_id, "member unbanned");
    Ok(StatusCode::NO_CONTENT)
}

/// Whom the caller may kick or ban: not themselves, not the owner, and a
/// member only when ranked below the caller. Someone who is no member passes;
/// a kick then finds nobody and a ban still bans them.
async fn guard_target(
    db: &mut sqlx::PgConnection,
    actor: &Membership,
    target_id: Uuid,
) -> Result<(), ApiError> {
    if target_id == actor.user_id {
        return Err(ApiError::Forbidden("You cannot kick or ban yourself."));
    }
    if target_id == actor.server.owner_id {
        return Err(ApiError::Forbidden(
            "The server owner cannot be kicked or banned.",
        ));
    }
    match membership::load(db, actor.server.id, target_id).await {
        Ok(target) => actor.require_outranks(&target),
        Err(ApiError::NotFound) => Ok(()),
        Err(err) => Err(err),
    }
}

async fn ensure_user_exists(db: &mut sqlx::PgConnection, user_id: Uuid) -> Result<(), ApiError> {
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
        .bind(user_id)
        .fetch_one(db)
        .await?;
    if exists {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

pub async fn is_banned(db: &PgPool, server_id: Uuid, user_id: Uuid) -> Result<bool, ApiError> {
    let banned: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_bans WHERE server_id = $1 AND user_id = $2)",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_one(db)
    .await?;
    Ok(banned)
}

pub(super) async fn after_removal(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    user_id: Uuid,
    reason: &'static str,
) -> Result<(), ApiError> {
    let channel_ids = channel_ids(db, server_id).await?;
    after_removal_with(state, server_id, &[user_id], &channel_ids, reason).await
}

/// The server's channels, whose voice and subscriptions a removal revokes.
pub(crate) async fn channel_ids(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM channels WHERE server_id = $1")
            .bind(server_id)
            .fetch_all(db)
            .await?,
    )
}

/// `after_removal` for several users with the server's channels already
/// loaded, so a server delete reads them once, rotates every member's media
/// generation in one pipeline, scans the socket table once and cleans up
/// presence once per member instead of once per socket (#294).
pub(crate) async fn after_removal_with(
    state: &AppState,
    server_id: Uuid,
    user_ids: &[Uuid],
    channel_ids: &[Uuid],
    reason: &'static str,
) -> Result<(), ApiError> {
    state
        .gateway
        .revoke_server(user_ids, server_id, channel_ids, reason)
        .await?;
    if let Err(err) = state
        .gateway
        .forget_server_presence(user_ids, server_id)
        .await
    {
        warn!(
            error = err.code(),
            %server_id,
            users = user_ids.len(),
            reason,
            "presence cleanup after removal failed"
        );
    }
    // Members see a kick, a ban and a deleted account (`x`) leave the list.
    let kind = match reason {
        "kicked" => "k",
        "banned" => "b",
        "deleted" => "x",
        _ => return Ok(()),
    };
    for user_id in user_ids {
        if let Err(err) = publish_server(
            state,
            server_id,
            EventKind::D,
            Some(*user_id),
            Some(serde_json::json!({ "k": kind })),
        )
        .await
        {
            warn!(
                error = err.code(),
                %server_id,
                reason,
                "gateway publish after removal failed"
            );
        }
    }
    Ok(())
}
