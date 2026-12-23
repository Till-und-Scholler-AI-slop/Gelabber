//! Content warnings (GEL-264). Whoever holds `manage_channels` marks a
//! channel "Spoiler" or "18+", whoever holds `manage_server` the whole server
//! "18+". The clients put a notice in front of it until the person confirms
//! it, once per channel and once per server, on every device; the owner and
//! administrators confirm it like everyone else. "I am 18 or older" is what
//! the person says of themselves, nobody checks it.
//!
//! The server keeps the confirmations and leaves what is written there out of
//! pushes and notices until then (SQL function `content_hidden_from`). It
//! holds no message back: a client of v0.31 knows no notice and reads on.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, Postgres, Transaction};
use tracing::{info, warn};
use uuid::Uuid;

use super::channel;
use super::membership;
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/acknowledge", post(acknowledge_channel))
        .route("/api/servers/{id}/acknowledge", post(acknowledge_server))
}

/// What a channel is marked with. No warning is `None` around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum ContentWarning {
    Spoiler,
    /// "18+".
    Adult,
}

impl ContentWarning {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "spoiler" => Some(Self::Spoiler),
            "adult" => Some(Self::Adult),
            _ => None,
        }
    }
}

/// The marked channels of the server whose notice `user_id` has not
/// confirmed. Holds channels the person cannot see, too: narrow it to those
/// they do before it leaves the server.
pub async fn unconfirmed_channels(
    db: impl PgExecutor<'_>,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT c.id FROM channels c \
         WHERE c.server_id = $1 AND c.content_warning IS NOT NULL \
           AND NOT channel_acknowledged_by(c.id, $2) \
         ORDER BY c.id",
    )
    .bind(server_id)
    .bind(user_id)
    .fetch_all(db)
    .await?)
}

/// Whether previews leave out what is written in the channel for the person.
pub async fn hidden_from(
    db: impl PgExecutor<'_>,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT COALESCE(content_hidden_from($1, $2), false)")
            .bind(channel_id)
            .bind(user_id)
            .fetch_one(db)
            .await?,
    )
}

#[derive(Debug, Deserialize)]
struct AcknowledgeBody {
    /// The warning the notice named.
    content_warning: Option<ContentWarning>,
}

/// Confirms the channel's notice for the caller. `422 {"content_warning":
/// "outdated"}` when the channel carries another warning by now, so that
/// "18+" is never confirmed by a click on "Spoiler".
async fn acknowledge_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<AcknowledgeBody>,
) -> Result<StatusCode, ApiError> {
    let (member, _) = channel::channel_for(&state.db, channel_id, user.id).await?;
    let server_id = member.server.id;
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    // Again inside the lock: the warning or the caller's access may have
    // changed.
    let (_, channel) = channel::channel_for_conn(&mut tx, channel_id, user.id).await?;
    if channel.content_warning != body.content_warning {
        return Err(ApiError::Validation(FieldErrors::from([(
            "content_warning",
            "outdated",
        )])));
    }
    let Some(warning) = channel.content_warning else {
        return Ok(StatusCode::NO_CONTENT);
    };
    sqlx::query(
        "INSERT INTO content_acknowledgements AS a (user_id, channel_id, content_warning) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (channel_id, user_id) DO UPDATE \
             SET content_warning = EXCLUDED.content_warning, created_at = now() \
             WHERE a.content_warning = 'spoiler' AND EXCLUDED.content_warning = 'adult'",
    )
    .bind(user.id)
    .bind(channel_id)
    .bind(warning)
    .execute(&mut *tx)
    .await?;
    finish(&state, tx, server_id, Some(channel_id), user.id).await
}

/// Confirms the notice of a server marked "18+" for the caller. Nothing is
/// kept for one without the mark.
async fn acknowledge_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    if !member.server.adult {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(
        "INSERT INTO content_acknowledgements (user_id, server_id) VALUES ($1, $2) \
         ON CONFLICT (server_id, user_id) DO NOTHING",
    )
    .bind(user.id)
    .bind(server_id)
    .execute(&mut *tx)
    .await?;
    finish(&state, tx, server_id, None, user.id).await
}

/// Commits and lets the person's other devices take their notice away.
async fn finish(
    state: &AppState,
    tx: Transaction<'_, Postgres>,
    server_id: Uuid,
    channel_id: Option<Uuid>,
    user_id: Uuid,
) -> Result<StatusCode, ApiError> {
    tx.commit().await?;
    info!(%server_id, %user_id, "content notice confirmed");
    let frame = UserFrame::ContentAcknowledged {
        s: server_id,
        c: channel_id,
    };
    if let Err(err) = state.gateway.publish_user(user_id, &frame).await {
        warn!(error = err.code(), %server_id, "confirmed content notice not announced");
    }
    Ok(StatusCode::NO_CONTENT)
}
