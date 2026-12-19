//! The GIFs an account keeps at hand (GEL-351). A favourite stores what a
//! sent GIF stores, in the picker's rendition and never the picture, so
//! opening the list asks Klipy nothing.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::state::AppState;

use super::klipy::{self, Size};
use super::{Gif, enabled, rate_limit};

pub const MAX: i64 = 100;

#[derive(Serialize)]
pub(super) struct Favourites {
    /// Newest first.
    gifs: Vec<Gif>,
    /// [`MAX`], for the client to say that the list is full.
    max: i64,
}

pub(super) async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Favourites>, ApiError> {
    enabled(&state)?;
    let gifs: Vec<sqlx::types::Json<Gif>> = sqlx::query_scalar(
        "SELECT gif FROM gif_favourites WHERE user_id = $1 ORDER BY created_at DESC, slug",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Favourites {
        gifs: gifs.into_iter().map(|gif| gif.0).collect(),
        max: MAX,
    }))
}

/// Keeps the GIF and answers it as stored: under its base slug, which may
/// not be the one a search result named ([`klipy::base_slug`]). Klipy names
/// its addresses, not the caller, so a new one counts against the `gif`
/// bucket like a send; one that is kept already costs nothing.
pub(super) async fn add(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(slug): Path<String>,
) -> Result<Json<Gif>, ApiError> {
    let gifs = enabled(&state)?;
    if !klipy::valid_slug(&slug) {
        return Err(ApiError::NotFound);
    }
    if let Some(gif) = kept(&state.db, user.id, &slug).await? {
        return Ok(Json(gif));
    }
    // Again under the lock below; here it saves asking Klipy for nothing.
    if count(&state.db, user.id).await? >= MAX {
        return Err(ApiError::GifFavouritesFull);
    }
    rate_limit(&state, user.id)?;
    let gif = gifs
        .resolve(&slug, Size::Preview)
        .await?
        .ok_or(ApiError::NotFound)?;

    let mut tx = state.db.begin().await?;
    // Two stars at once take turns at the limit, and an account deleted
    // while Klipy answered keeps nothing.
    let alive: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
    )
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?;
    if alive.is_none() {
        return Err(ApiError::Unauthenticated);
    }
    let added = sqlx::query(
        "INSERT INTO gif_favourites (user_id, slug, gif) VALUES ($1, $2, $3) \
         ON CONFLICT (user_id, slug) DO NOTHING",
    )
    .bind(user.id)
    .bind(&gif.slug)
    .bind(sqlx::types::Json(&gif))
    .execute(&mut *tx)
    .await?;
    if added.rows_affected() > 0 && count(&mut *tx, user.id).await? > MAX {
        return Err(ApiError::GifFavouritesFull);
    }
    tx.commit().await?;
    Ok(Json(gif))
}

pub(super) async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(slug): Path<String>,
) -> Result<StatusCode, ApiError> {
    enabled(&state)?;
    sqlx::query("DELETE FROM gif_favourites WHERE user_id = $1 AND slug = $2")
        .bind(user.id)
        .bind(&slug)
        .execute(&state.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn kept(db: &PgPool, user_id: Uuid, slug: &str) -> Result<Option<Gif>, ApiError> {
    let gif: Option<sqlx::types::Json<Gif>> =
        sqlx::query_scalar("SELECT gif FROM gif_favourites WHERE user_id = $1 AND slug = $2")
            .bind(user_id)
            .bind(slug)
            .fetch_optional(db)
            .await?;
    Ok(gif.map(|gif| gif.0))
}

async fn count(db: impl sqlx::PgExecutor<'_>, user_id: Uuid) -> Result<i64, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM gif_favourites WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(db)
            .await?,
    )
}
