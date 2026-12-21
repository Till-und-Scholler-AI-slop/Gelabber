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

use super::{NewImage, UploadedAvatar, discard, queue_cleanup, save_profile};
use crate::auth::session::CurrentUser;
use crate::auth::user::{ProfilePatch, User};
use crate::error::ApiError;
use crate::path::Id;
use crate::state::AppState;

/// Earlier pictures kept besides the current one.
pub const KEEP: i64 = 6;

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
) -> Result<Vec<(UploadedAvatar, DateTime<Utc>)>, sqlx::Error> {
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT file, replaced_at FROM user_avatar_history WHERE user_id = $1 \
         ORDER BY replaced_at DESC, file",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(file, replaced_at)| (UploadedAvatar { user_id, file }, replaced_at))
        .collect())
}

/// `user_id`'s recent avatar `file`, if it is in the list.
async fn find(
    db: impl sqlx::PgExecutor<'_>,
    user_id: Uuid,
    file: Uuid,
) -> Result<Option<UploadedAvatar>, sqlx::Error> {
    let listed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_avatar_history WHERE user_id = $1 AND file = $2)",
    )
    .bind(user_id)
    .bind(file)
    .fetch_one(db)
    .await?;
    Ok(listed.then_some(UploadedAvatar { user_id, file }))
}

/// Takes `user_id`'s `file` out of the list as it becomes current again or
/// is removed; `None` when it is not there (removed meanwhile, or not the
/// person's). The row lock decides a race between the two.
pub(super) async fn take(
    conn: &mut PgConnection,
    user_id: Uuid,
    file: Uuid,
) -> Result<Option<UploadedAvatar>, ApiError> {
    let taken = sqlx::query("DELETE FROM user_avatar_history WHERE user_id = $1 AND file = $2")
        .bind(user_id)
        .bind(file)
        .execute(conn)
        .await?
        .rows_affected();
    Ok((taken == 1).then_some(UploadedAvatar { user_id, file }))
}

/// Puts the replaced `recent` first and pushes out what is beyond [`KEEP`].
/// Returns the pushed-out pictures, whose objects the caller deletes.
pub(super) async fn keep(
    conn: &mut PgConnection,
    recent: UploadedAvatar,
) -> Result<Vec<UploadedAvatar>, ApiError> {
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
        .map(|file| UploadedAvatar {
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

/// Makes a recent avatar current again, animated if it was; the replaced
/// current upload takes its place in the list. No upload quota: the bytes
/// are already stored.
async fn make_current(
    State(state): State<AppState>,
    CurrentUser(current): CurrentUser,
    Id(file): Id,
) -> Result<Json<User>, ApiError> {
    // Read before the profile's row lock; `save_profile` takes it out of
    // the list under that lock, or finds it gone.
    let recent = find(&state.db, current.id, file)
        .await?
        .ok_or(ApiError::NotFound)?;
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
    let mut tx = state.db.begin().await?;
    let recent = take(&mut tx, current.id, file)
        .await?
        .ok_or(ApiError::NotFound)?;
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
