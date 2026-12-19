//! A server's own emoji (GEL-349): still pictures with a name, for its
//! messages and reactions, where one stands as `<:name:id>`
//! (`crate::messages::tokens`). Same storage rules as server icons
//! (`super::icon`): the client sends a small, already scaled picture, the
//! API keeps it under `server-emoji/{server}/{id}` and serves the bytes
//! itself. The picture never changes, only the name does, and it is deleted
//! with its row (migration 0100).
//!
//! Members read the list with the server's detail. Adding, renaming and
//! deleting need `manage_server`. Any signed-in account may load a picture
//! whose address it has, as with icons.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, patch, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgExecutor};
use uuid::Uuid;

use crate::attachments::metadata;
use crate::auth::session::CurrentUser;
use crate::avatars::{self, PENDING_SECS};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::messages::tokens::is_emoji_name;
use crate::path::{Id, Ids};
use crate::state::AppState;
use crate::{image_size, limits};

use super::access;
use super::audit::{self, Action, Changes, Entry};
use super::membership;
use super::permissions::Permission;

pub const MAX_BYTES: usize = 256 * 1024;
/// Largest accepted size in pixels: what the clients scale to.
pub const MAX_EDGE: u32 = 128;
pub const PER_SERVER: i64 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/emoji", post(create))
        .route(
            "/api/servers/{id}/emoji/{emoji_id}",
            patch(rename).delete(remove),
        )
        .route("/api/server-emoji/{server}/{id}", get(download))
        .layer(DefaultBodyLimit::max(MAX_BYTES))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Emoji {
    pub id: Uuid,
    pub name: String,
    /// Where the picture is: `/api/server-emoji/{server}/{id}`.
    pub url: String,
    /// `None` once the uploader left the server.
    pub uploader_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct EmojiRow {
    id: Uuid,
    server_id: Uuid,
    name: String,
    uploader_id: Option<Uuid>,
    created_at: DateTime<Utc>,
}

impl From<EmojiRow> for Emoji {
    fn from(row: EmojiRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            url: format!("/api/server-emoji/{}/{}", row.server_id, row.id),
            uploader_id: row.uploader_id,
            created_at: row.created_at,
        }
    }
}

/// As the delete trigger of migration 0100 writes it.
fn object_key(server: Uuid, id: Uuid) -> String {
    format!("server-emoji/{server}/{id}")
}

/// The server's emoji by name, for its detail.
pub async fn list(db: impl PgExecutor<'_>, server_id: Uuid) -> Result<Vec<Emoji>, ApiError> {
    let rows: Vec<EmojiRow> = sqlx::query_as(
        "SELECT id, server_id, name, uploader_id, created_at FROM server_emoji \
         WHERE server_id = $1 ORDER BY lower(name)",
    )
    .bind(server_id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Emoji::from).collect())
}

/// The name of emoji `id` if it is one of `server_id`'s.
pub async fn name_of(
    db: impl PgExecutor<'_>,
    server_id: Uuid,
    id: Uuid,
) -> Result<Option<String>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT name FROM server_emoji WHERE id = $1 AND server_id = $2")
            .bind(id)
            .bind(server_id)
            .fetch_optional(db)
            .await?,
    )
}

#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}

fn invalid(field: &'static str, code: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([(field, code)]))
}

/// `name` as an emoji of the server may have it: no other one has it,
/// ignoring case. `except` is the emoji being renamed.
async fn free_name(
    db: &mut PgConnection,
    server_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ApiError> {
    if !is_emoji_name(name) {
        return Err(invalid("name", "invalid"));
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_emoji \
         WHERE server_id = $1 AND lower(name) = lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(server_id)
    .bind(name)
    .bind(except)
    .fetch_one(db)
    .await?;
    if taken {
        return Err(invalid("name", "taken"));
    }
    Ok(())
}

async fn room_for(db: &mut PgConnection, server_id: Uuid, name: &str) -> Result<(), ApiError> {
    free_name(&mut *db, server_id, name, None).await?;
    let held: i64 = sqlx::query_scalar("SELECT count(*) FROM server_emoji WHERE server_id = $1")
        .bind(server_id)
        .fetch_one(db)
        .await?;
    if held >= PER_SERVER {
        return Err(invalid("emoji", "limit"));
    }
    Ok(())
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(Named { name }): Query<Named>,
    body: Bytes,
) -> Result<Response, ApiError> {
    // Checked before the quota is charged; checked again under the lock.
    membership::load(&state.db, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let content_type = avatars::sniff(&body)
        .ok_or_else(|| ApiError::BadRequest("image must be PNG, JPEG or WebP".into()))?;
    if !image_size::fits(&body, MAX_EDGE, MAX_EDGE) {
        return Err(ApiError::BadRequest(format!(
            "image must be at most {MAX_EDGE}x{MAX_EDGE} pixels"
        )));
    }
    if metadata::animated(content_type, &body) {
        return Err(ApiError::BadRequest("image must not be animated".into()));
    }
    let mut db = state.db.acquire().await?;
    room_for(&mut db, server_id, &name).await?;
    limits::consume_upload_quota(&state, &mut db, user.id, body.len() as i64).await?;
    let id = Uuid::new_v4();
    let key = object_key(server_id, id);
    // Durable intent first, as for avatars: an upload that never reaches
    // its row is removed by the cleanup worker.
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now() + $2 * interval '1 second', now() + $2 * interval '1 second')",
    )
    .bind(&key)
    .bind(PENDING_SECS)
    .execute(&mut *db)
    .await?;
    drop(db);
    state
        .store
        .put(&key, content_type, body.to_vec())
        .await
        .map_err(avatars::store_internal)?;
    let staged = async {
        let mut tx = membership::lock_server(&state.db, server_id, true).await?;
        membership::load(&mut *tx, server_id, user.id)
            .await?
            .require(Permission::ManageServer)?;
        room_for(&mut tx, server_id, &name).await?;
        // `attempts = 0`: see `avatars::save_profile`.
        let kept = sqlx::query("DELETE FROM storage_cleanup WHERE object_key=$1 AND attempts=0")
            .bind(&key)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if kept == 0 {
            return Err(ApiError::Internal("server emoji upload expired".into()));
        }
        let row: EmojiRow = sqlx::query_as(
            "INSERT INTO server_emoji (id, server_id, name, uploader_id) VALUES ($1, $2, $3, $4) \
             RETURNING id, server_id, name, uploader_id, created_at",
        )
        .bind(id)
        .bind(server_id)
        .bind(&name)
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
        let entry = Entry::new(Action::ServerEmojiAdd).target(id, &name);
        audit::record(&mut tx, server_id, user.id, entry).await?;
        Ok((tx, Emoji::from(row)))
    }
    .await;
    let (tx, emoji) = match staged {
        Ok(staged) => staged,
        Err(err) => {
            avatars::discard(&state, &key).await;
            return Err(err);
        }
    };
    tx.commit().await?;
    access::publish_changed(&state, server_id).await;
    Ok((StatusCode::CREATED, Json(emoji)).into_response())
}

async fn rename(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, id): Ids,
    Body(Named { name }): Body<Named>,
) -> Result<Json<Emoji>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    membership::load(&mut *tx, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let old = name_of(&mut *tx, server_id, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    free_name(&mut tx, server_id, &name, Some(id)).await?;
    let row: EmojiRow = sqlx::query_as(
        "UPDATE server_emoji SET name = $2 WHERE id = $1 \
         RETURNING id, server_id, name, uploader_id, created_at",
    )
    .bind(id)
    .bind(&name)
    .fetch_one(&mut *tx)
    .await?;
    let entry = Entry::new(Action::ServerEmojiRename)
        .target(id, &name)
        .changes(Changes::default().field("name", old.as_str(), name.as_str()));
    audit::record(&mut tx, server_id, user.id, entry).await?;
    tx.commit().await?;
    access::publish_changed(&state, server_id).await;
    Ok(Json(row.into()))
}

/// Its reactions go with it; a message keeps `<:name:id>`, which nobody
/// finds in the list any more and clients show as `:name:`. The exclusive
/// server lock keeps a reaction from slipping in between
/// (`messages::lock_access` shares it).
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, id): Ids,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    membership::load(&mut *tx, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let name: String = sqlx::query_scalar(
        "DELETE FROM server_emoji WHERE id = $1 AND server_id = $2 RETURNING name",
    )
    .bind(id)
    .bind(server_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    sqlx::query(
        "DELETE FROM message_reactions WHERE emoji LIKE '<:%' AND right(emoji, 37) = $1 || '>'",
    )
    .bind(id.to_string())
    .execute(&mut *tx)
    .await?;
    let entry = Entry::new(Action::ServerEmojiDelete).target(id, &name);
    audit::record(&mut tx, server_id, user.id, entry).await?;
    tx.commit().await?;
    avatars::discard(&state, &object_key(server_id, id)).await;
    access::publish_changed(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn download(
    State(state): State<AppState>,
    _: CurrentUser,
    Ids(server, id): Ids,
) -> Result<Response, ApiError> {
    avatars::stored_image(&state, &object_key(server, id), MAX_EDGE, MAX_EDGE).await
}
