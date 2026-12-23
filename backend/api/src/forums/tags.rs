//! A forum's tags: `POST /api/channels/{id}/tags`, `PATCH` and `DELETE
//! /api/forum-tags/{id}`, for who manages the channel. Everyone reads them
//! on the forum's channel (`Channel::tags`).

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{patch, post};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::knows::Knows;
use crate::path::Id;
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::channel::{self, Channel, ChannelKind};
use crate::servers::permissions::Permission;
use crate::servers::{access, membership, validate};
use crate::state::AppState;

/// Tags of one forum.
pub const MAX: usize = 20;
/// Characters of a tag's name.
pub const NAME_MAX: usize = 32;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/tags", post(create))
        .route("/api/forum-tags/{id}", patch(update).delete(remove))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tag {
    pub id: Uuid,
    pub name: String,
    /// One standard emoji.
    pub emoji: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateBody {
    name: String,
    #[serde(default)]
    emoji: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateBody {
    #[serde(default)]
    name: Option<String>,
    /// Blank takes the emoji off.
    #[serde(default)]
    emoji: Option<String>,
}

pub fn name(raw: &str, errors: &mut FieldErrors) -> Option<String> {
    validate::one_line("name", raw, NAME_MAX, errors)
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(forum_id): Id,
    knows: Knows,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<Tag>), ApiError> {
    knows.require_forums()?;
    let mut errors = FieldErrors::new();
    let name = name(&body.name, &mut errors);
    let emoji = body
        .emoji
        .and_then(|raw| validate::one_emoji("emoji", &raw, &mut errors))
        .flatten();
    validate::finish(errors)?;
    let name = name.expect("validated");

    let mut tx = state.db.begin().await?;
    let forum = lock_forum(&mut tx, forum_id, user.id).await?;
    if forum.tags.len() >= MAX {
        return Err(ApiError::ForumTagsFull);
    }
    free(&forum, None, &name)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO forum_tags (forum_id, name, emoji, position) \
         VALUES ($1, $2, $3, (SELECT COALESCE(max(position) + 1, 0) FROM forum_tags \
                               WHERE forum_id = $1)) RETURNING id",
    )
    .bind(forum_id)
    .bind(&name)
    .bind(emoji)
    .fetch_one(&mut *tx)
    .await?;
    finish(&state, tx, user.id, &forum).await?;
    let emoji = emoji.map(str::to_owned);
    Ok((StatusCode::CREATED, Json(Tag { id, name, emoji })))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(tag_id): Id,
    knows: Knows,
    Body(body): Body<UpdateBody>,
) -> Result<Json<Tag>, ApiError> {
    knows.require_forums()?;
    let forum_id = forum_of(&state, tag_id).await?;
    let mut errors = FieldErrors::new();
    let name = body.name.and_then(|raw| name(&raw, &mut errors));
    let emoji = body
        .emoji
        .and_then(|raw| validate::one_emoji("emoji", &raw, &mut errors));

    let mut tx = state.db.begin().await?;
    let forum = lock_forum(&mut tx, forum_id, user.id).await?;
    validate::finish(errors)?;
    if let Some(name) = &name {
        free(&forum, Some(tag_id), name)?;
    }
    let (name, emoji): (String, Option<String>) = sqlx::query_as(
        "UPDATE forum_tags SET name = COALESCE($2, name), \
             emoji = CASE WHEN $3 THEN $4 ELSE emoji END \
         WHERE id = $1 RETURNING name, emoji",
    )
    .bind(tag_id)
    .bind(name)
    .bind(emoji.is_some())
    .bind(emoji.flatten())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    finish(&state, tx, user.id, &forum).await?;
    Ok(Json(Tag {
        id: tag_id,
        name,
        emoji,
    }))
}

/// Posts that had the tag keep the others.
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(tag_id): Id,
    knows: Knows,
) -> Result<StatusCode, ApiError> {
    knows.require_forums()?;
    let forum_id = forum_of(&state, tag_id).await?;
    let mut tx = state.db.begin().await?;
    let forum = lock_forum(&mut tx, forum_id, user.id).await?;
    let gone = sqlx::query("DELETE FROM forum_tags WHERE id = $1")
        .bind(tag_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if gone == 0 {
        return Err(ApiError::NotFound);
    }
    finish(&state, tx, user.id, &forum).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forum_of(state: &AppState, tag_id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT forum_id FROM forum_tags WHERE id = $1")
        .bind(tag_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The forum for a change of its tags by `user`, who has to manage channels.
/// Its row stays locked, so that two changes at once take turns at the limit
/// and the names.
async fn lock_forum(
    tx: &mut PgConnection,
    forum_id: Uuid,
    user: Uuid,
) -> Result<Channel, ApiError> {
    let (member, forum) = channel::channel_for_conn(tx, forum_id, user).await?;
    if forum.kind != ChannelKind::Forum {
        return Err(ApiError::NotFound);
    }
    member.require(Permission::ManageChannels)?;
    // The server's row before the channel's, as every change of a channel.
    membership::lock_server_conn(tx, member.server.id, false).await?;
    sqlx::query("SELECT 1 FROM channels WHERE id = $1 FOR NO KEY UPDATE")
        .bind(forum_id)
        .execute(&mut *tx)
        .await?;
    channel::get(&mut *tx, forum_id)
        .await?
        .ok_or(ApiError::NotFound)
}

/// `422 taken` for a name another tag than `own` has, whatever its case.
fn free(forum: &Channel, own: Option<Uuid>, name: &str) -> Result<(), ApiError> {
    let name = name.to_lowercase();
    let taken = forum
        .tags
        .iter()
        .any(|tag| Some(tag.id) != own && tag.name.to_lowercase() == name);
    if taken {
        return Err(ApiError::Validation(FieldErrors::from([("name", "taken")])));
    }
    Ok(())
}

/// Logs what became of the tags of `before`, commits and has the members
/// read the server's channels again.
async fn finish(
    state: &AppState,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    user: Uuid,
    before: &Channel,
) -> Result<(), ApiError> {
    let after = channel::get(&mut *tx, before.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let server_id = before.server_id.ok_or(ApiError::NotFound)?;
    audit::record(
        &mut tx,
        server_id,
        user,
        Entry::new(Action::ChannelUpdate)
            .target(before.id, &before.name)
            .changes(Changes::default().field("tags", labels(before), labels(&after))),
    )
    .await?;
    tx.commit().await?;
    if after != *before {
        access::publish_changed(state, server_id).await;
    }
    Ok(())
}

fn labels(forum: &Channel) -> Vec<String> {
    forum
        .tags
        .iter()
        .map(|tag| match &tag.emoji {
            Some(emoji) => format!("{emoji} {}", tag.name),
            None => tag.name.clone(),
        })
        .collect()
}
