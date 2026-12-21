//! Recent avatars (GEL-332): the uploaded avatars a person replaced, at
//! most [`KEEP`], newest first. `PUT /api/me/avatar/{file}` makes one
//! current again, `DELETE /api/me/avatars/{file}` deletes it. Only their
//! owner may load them (`super::download`). Pictures move between current
//! and recent only inside [`super::save_profile`]'s transaction, so the
//! current avatar is never in the list and nothing in the list has a
//! `storage_cleanup` row.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{delete, get, put};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{ImageKind, NewImage, discard, queue_cleanup, save_profile};
use crate::auth::session::CurrentUser;
use crate::auth::user::{ProfilePatch, User};
use crate::error::ApiError;
use crate::path::Id;
use crate::state::AppState;

/// Earlier pictures kept besides the current one.
pub const KEEP: i64 = 6;

/// One replaced picture: `avatars/{user_id}/{file}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecentAvatar {
    pub user_id: Uuid,
    pub file: Uuid,
}

impl RecentAvatar {
    /// Every stored object of this picture.
    pub fn object_keys(self) -> Vec<String> {
        vec![ImageKind::Avatar.object_key(self.user_id, self.file)]
    }

    pub fn url(self) -> String {
        ImageKind::Avatar.url_for(self.user_id, self.file)
    }
}

/// One entry of `GET /api/me/avatars`.
#[derive(Debug, Serialize)]
struct Entry {
    file: Uuid,
    url: String,
    replaced_at: DateTime<Utc>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/avatars", get(list))
        .route("/api/me/avatars/{file}", delete(remove))
        .route("/api/me/avatar/{file}", put(make_current))
}

/// The person's recent avatars with when each was replaced, newest first.
pub async fn newest_first(
    db: impl sqlx::PgExecutor<'_>,
    user_id: Uuid,
) -> Result<Vec<(RecentAvatar, DateTime<Utc>)>, sqlx::Error> {
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT file, replaced_at FROM user_avatar_history WHERE user_id = $1 \
         ORDER BY replaced_at DESC, file",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(file, replaced_at)| (RecentAvatar { user_id, file }, replaced_at))
        .collect())
}

/// Takes `recent` out of the list as it becomes current again; `false`
/// when it is not there (removed meanwhile, or not the person's). The row
/// lock decides a race with [`remove`].
pub(super) async fn take(conn: &mut PgConnection, recent: RecentAvatar) -> Result<bool, ApiError> {
    let taken = sqlx::query("DELETE FROM user_avatar_history WHERE user_id = $1 AND file = $2")
        .bind(recent.user_id)
        .bind(recent.file)
        .execute(conn)
        .await?
        .rows_affected();
    Ok(taken == 1)
}

/// Puts the replaced `recent` first and pushes out what is beyond [`KEEP`].
/// Returns the pushed-out pictures, whose objects the caller deletes.
pub(super) async fn keep(
    conn: &mut PgConnection,
    recent: RecentAvatar,
) -> Result<Vec<RecentAvatar>, ApiError> {
    sqlx::query(
        "INSERT INTO user_avatar_history (user_id, file) VALUES ($1, $2) \
         ON CONFLICT (user_id, file) DO UPDATE SET replaced_at = now()",
    )
    .bind(recent.user_id)
    .bind(recent.file)
    .execute(&mut *conn)
    .await?;
    // Same order as `newest_first`.
    let pushed: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM user_avatar_history WHERE user_id = $1 AND file IN ( \
             SELECT file FROM user_avatar_history WHERE user_id = $1 \
             ORDER BY replaced_at DESC, file OFFSET $2) \
         RETURNING file",
    )
    .bind(recent.user_id)
    .bind(KEEP)
    .fetch_all(&mut *conn)
    .await?;
    Ok(pushed
        .into_iter()
        .map(|file| RecentAvatar {
            user_id: recent.user_id,
            file,
        })
        .collect())
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
) -> Result<Json<Vec<Entry>>, ApiError> {
    let recent = newest_first(&state.db, current.id).await?;
    Ok(Json(
        recent
            .into_iter()
            .map(|(recent, replaced_at)| Entry {
                file: recent.file,
                url: recent.url(),
                replaced_at,
            })
            .collect(),
    ))
}

/// Makes a recent avatar current again; the replaced current upload takes
/// its place in the list. No upload quota: the bytes are already stored.
async fn make_current(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    Id(file): Id,
) -> Result<Json<User>, ApiError> {
    let recent = RecentAvatar {
        user_id: current.id,
        file,
    };
    let patch = ProfilePatch {
        avatar_url: Some(Some(recent.url())),
        ..ProfilePatch::default()
    };
    match save_profile(&state, current.id, &patch, NewImage::Recent(recent)).await? {
        Some(updated) => Ok(Json(updated)),
        None => Err(ApiError::Unauthenticated),
    }
}

async fn remove(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    Id(file): Id,
) -> Result<StatusCode, ApiError> {
    let recent = RecentAvatar {
        user_id: current.id,
        file,
    };
    let mut tx = state.db.begin().await?;
    if !take(&mut tx, recent).await? {
        return Err(ApiError::NotFound);
    }
    let keys = recent.object_keys();
    for key in &keys {
        queue_cleanup(&mut tx, key).await?;
    }
    tx.commit().await?;
    for key in &keys {
        discard(&state, key).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
