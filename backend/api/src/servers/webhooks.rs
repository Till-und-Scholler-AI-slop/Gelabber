//! The webhooks of a server's text channels (GEL-337): addresses another
//! service posts messages to (`crate::webhooks`). Each writes as a bot
//! account of its own (`users.webhook`), which has no token, no roles and no
//! membership; its id is the webhook's, and it keeps the name and the
//! picture. Every route needs `manage_server` and a channel the caller sees.
//!
//! The token of the address is answered once, by the call that makes it;
//! `webhooks` holds its hash. Whoever is given an address could do what it
//! does themselves ([`require_may_hold_address`]). A deleted webhook leaves
//! its account, so that its messages keep their author; it goes with its
//! channel or its server.

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, patch, post, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, Postgres, Transaction};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::avatars::{self, MAX_BYTES};
use crate::error::ApiError;
use crate::json::Body;
use crate::messages;
use crate::path::{Id, Ids};
use crate::state::AppState;
use crate::token;

use super::audit::{self, Action, Changes, Entry};
use super::bots::{self, Creator, StoredAvatar};
use super::channel::{self, Channel, ChannelKind};
use super::membership::{self, Membership};
use super::permissions::Permission;

/// Most webhooks one channel and all channels of a server have.
pub const PER_CHANNEL: i64 = 10;
pub const PER_SERVER: i64 = 50;

/// How many characters of a token the settings show again.
const TOKEN_END: usize = 4;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/webhooks", get(list))
        .route("/api/channels/{id}/webhooks", post(create))
        .route(
            "/api/channels/{id}/webhooks/{webhook_id}",
            patch(update).delete(remove),
        )
        .route(
            "/api/channels/{id}/webhooks/{webhook_id}/token",
            post(regenerate_token),
        )
        .route(
            "/api/channels/{id}/webhooks/{webhook_id}/avatar",
            put(upload_avatar)
                .delete(remove_avatar)
                .layer(DefaultBodyLimit::max(MAX_BYTES)),
        )
}

/// A webhook as the settings list it.
#[derive(Debug, Serialize, FromRow)]
pub struct Webhook {
    /// Also the `author.id` of its messages.
    pub id: Uuid,
    pub channel_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// Whether `@everyone`, `@here` and roles in its messages mention anyone.
    pub allow_mentions: bool,
    /// The last characters of its token.
    pub token_end: String,
    /// `None` once the account of whoever created it is deleted.
    #[sqlx(json(nullable))]
    pub created_by: Option<Creator>,
    pub created_at: DateTime<Utc>,
}

/// A webhook with the token of its address,
/// `/api/webhooks/{id}/{token}` on this server.
#[derive(Debug, Serialize)]
struct WithToken {
    #[serde(flatten)]
    webhook: Webhook,
    token: String,
}

#[derive(Debug, Deserialize)]
struct CreateBody {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
struct UpdateBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    allow_mentions: Option<bool>,
}

macro_rules! webhooks {
    ($where:literal) => {
        concat!(
            "SELECT w.id, w.channel_id, u.name, u.avatar_url, w.allow_mentions, w.token_end, \
                 w.created_at, \
                 (SELECT jsonb_build_object('id', c.id, 'name', c.name) FROM users c \
                   WHERE c.id = w.created_by AND c.deleted_at IS NULL) AS created_by \
             FROM webhooks w JOIN users u ON u.id = w.id WHERE ",
            $where,
            " ORDER BY w.created_at, w.id"
        )
    };
}

/// The webhooks of the channels the caller sees.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<Webhook>>, ApiError> {
    membership::load(&state.db, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let webhooks = sqlx::query_as(webhooks!(
        "w.channel_id IN (SELECT id FROM channels WHERE server_id = $1) \
         AND channel_visible_to(w.channel_id, $2)"
    ))
    .bind(server_id)
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(webhooks))
}

async fn one(
    db: &mut PgConnection,
    channel_id: Uuid,
    webhook_id: Uuid,
) -> Result<Webhook, ApiError> {
    sqlx::query_as(webhooks!("w.channel_id = $1 AND w.id = $2"))
        .bind(channel_id)
        .bind(webhook_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The channel with its server held exclusively, and the caller's membership
/// once they may manage it. A post holds the server shared, so a change that
/// committed applies to the next one.
async fn manager(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(Transaction<'_, Postgres>, Membership, Channel), ApiError> {
    let (member, _) = channel::channel_for(&state.db, channel_id, user_id).await?;
    let mut tx = membership::lock_server(&state.db, member.server.id, true).await?;
    let (actor, channel) = channel::channel_for_conn(&mut tx, channel_id, user_id).await?;
    actor.require(Permission::ManageServer)?;
    Ok((tx, actor, channel))
}

/// Refuses an address to who could not write the same by themselves: during
/// their timeout, in a channel closed to them for writing, or with the link
/// previews or mentions they may not make.
fn require_may_hold_address(
    actor: &Membership,
    channel: &Channel,
    allow_mentions: bool,
) -> Result<(), ApiError> {
    messages::writes(actor, channel)?;
    actor.require(Permission::EmbedLinks)?;
    if allow_mentions {
        actor.require_held(Permission::MentionEveryone.into())?;
    }
    Ok(())
}

fn token_end(raw: &str) -> &str {
    &raw[raw.len() - TOKEN_END..]
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<WithToken>), ApiError> {
    let (mut tx, actor, channel) = manager(&state, channel_id, user.id).await?;
    let server_id = actor.server.id;
    if channel.kind != ChannelKind::Text {
        return Err(ApiError::Forbidden("Only text channels have webhooks."));
    }
    require_may_hold_address(&actor, &channel, false)?;
    let name = bots::valid_name(&body.name, None)?;
    let (in_channel, in_server): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE w.channel_id = $1), count(*) \
         FROM webhooks w JOIN channels c ON c.id = w.channel_id WHERE c.server_id = $2",
    )
    .bind(channel_id)
    .bind(server_id)
    .fetch_one(&mut *tx)
    .await?;
    if in_channel >= PER_CHANNEL || in_server >= PER_SERVER {
        return Err(ApiError::WebhooksFull);
    }

    let id = bots::insert_account(&mut tx, server_id, &name, true).await?;
    let raw = token::generate();
    sqlx::query(
        "INSERT INTO webhooks (id, channel_id, token_hash, token_end, created_by) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(channel_id)
    .bind(token::hash(&raw))
    .bind(token_end(&raw))
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    let entry = Entry::new(Action::ServerWebhookCreate).target(id, &name);
    audit::record(&mut tx, server_id, user.id, entry).await?;
    let webhook = one(&mut tx, channel_id, id).await?;
    tx.commit().await?;
    info!(%server_id, %channel_id, webhook_id = %id, "webhook created");
    Ok((
        StatusCode::CREATED,
        Json(WithToken {
            webhook,
            token: raw,
        }),
    ))
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, webhook_id): Ids,
    Body(body): Body<UpdateBody>,
) -> Result<Json<Webhook>, ApiError> {
    let (mut tx, actor, _) = manager(&state, channel_id, user.id).await?;
    let before = one(&mut tx, channel_id, webhook_id).await?;
    let mut changes = Changes::default();
    if let Some(raw) = &body.name {
        let name = bots::valid_name(raw, Some(&before.name))?;
        bots::set_name(&mut tx, webhook_id, &name).await?;
        changes = changes.field("name", before.name.clone(), name);
    }
    if let Some(allow) = body.allow_mentions {
        if allow && !before.allow_mentions {
            actor.require_held(Permission::MentionEveryone.into())?;
        }
        sqlx::query("UPDATE webhooks SET allow_mentions = $2 WHERE id = $1")
            .bind(webhook_id)
            .bind(allow)
            .execute(&mut *tx)
            .await?;
        changes = changes.field("allow_mentions", before.allow_mentions, allow);
    }
    changed(tx, &actor, &before, changes).await
}

/// Logs and commits a change of the webhook, `before` as it was. Messages
/// clients already show keep the old name and picture until they are read
/// again: a webhook is on no list of members that would tell them.
async fn changed(
    mut tx: Transaction<'_, Postgres>,
    actor: &Membership,
    before: &Webhook,
    changes: Changes,
) -> Result<Json<Webhook>, ApiError> {
    let webhook = one(&mut tx, before.channel_id, before.id).await?;
    let entry = Entry::new(Action::ServerWebhookUpdate)
        .target(before.id, &webhook.name)
        .changes(changes);
    audit::record(&mut tx, actor.server.id, actor.user_id, entry).await?;
    tx.commit().await?;
    Ok(Json(webhook))
}

async fn upload_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, webhook_id): Ids,
    body: Bytes,
) -> Result<Json<Webhook>, ApiError> {
    // Checked before the quota is charged; checked again under the lock.
    let (mut tx, ..) = manager(&state, channel_id, user.id).await?;
    one(&mut tx, channel_id, webhook_id).await?;
    tx.rollback().await?;
    let new = bots::store_avatar(&state, user.id, webhook_id, &body).await?;
    let saved = save_avatar(&state, channel_id, user.id, webhook_id, Some(&new)).await;
    if saved.is_err() {
        new.discard(&state).await;
    }
    saved
}

async fn remove_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, webhook_id): Ids,
) -> Result<Json<Webhook>, ApiError> {
    save_avatar(&state, channel_id, user.id, webhook_id, None).await
}

async fn save_avatar(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
    webhook_id: Uuid,
    new: Option<&StoredAvatar>,
) -> Result<Json<Webhook>, ApiError> {
    let (mut tx, actor, _) = manager(state, channel_id, user_id).await?;
    let before = one(&mut tx, channel_id, webhook_id).await?;
    let replaced = bots::set_avatar(&mut tx, webhook_id, new).await?;
    let changes = Changes::default().unnamed("avatar", new.is_some() || !replaced.is_empty());
    let webhook = changed(tx, &actor, &before, changes).await?;
    for key in &replaced {
        avatars::discard(state, key).await;
    }
    Ok(webhook)
}

/// Gives the webhook a new address. The old one stops at once.
async fn regenerate_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, webhook_id): Ids,
) -> Result<Json<WithToken>, ApiError> {
    let (mut tx, actor, channel) = manager(&state, channel_id, user.id).await?;
    let before = one(&mut tx, channel_id, webhook_id).await?;
    require_may_hold_address(&actor, &channel, before.allow_mentions)?;
    let raw = token::generate();
    sqlx::query("UPDATE webhooks SET token_hash = $2, token_end = $3 WHERE id = $1")
        .bind(webhook_id)
        .bind(token::hash(&raw))
        .bind(token_end(&raw))
        .execute(&mut *tx)
        .await?;
    let server_id = actor.server.id;
    let entry = Entry::new(Action::ServerWebhookToken).target(webhook_id, &before.name);
    audit::record(&mut tx, server_id, user.id, entry).await?;
    let webhook = one(&mut tx, channel_id, webhook_id).await?;
    tx.commit().await?;
    info!(%server_id, %channel_id, %webhook_id, "webhook address regenerated");
    Ok(Json(WithToken {
        webhook,
        token: raw,
    }))
}

async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, webhook_id): Ids,
) -> Result<StatusCode, ApiError> {
    let (mut tx, actor, _) = manager(&state, channel_id, user.id).await?;
    let webhook = one(&mut tx, channel_id, webhook_id).await?;
    sqlx::query("DELETE FROM webhooks WHERE id = $1")
        .bind(webhook_id)
        .execute(&mut *tx)
        .await?;
    let avatar = bots::drop_avatar(&mut tx, webhook_id).await?;
    let server_id = actor.server.id;
    let entry = Entry::new(Action::ServerWebhookDelete).target(webhook_id, &webhook.name);
    audit::record(&mut tx, server_id, user.id, entry).await?;
    tx.commit().await?;
    for key in &avatar {
        avatars::discard(&state, key).await;
    }
    info!(%server_id, %channel_id, %webhook_id, "webhook deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the accounts of webhooks that went with a channel and have no
/// message left. Returns the keys of their pictures, queued for deletion, for
/// [`avatars::discard`] after the commit.
pub(super) async fn after_channel_removal(
    db: &mut PgConnection,
    server_id: Uuid,
) -> Result<Vec<String>, ApiError> {
    let pictures: Vec<Option<String>> = sqlx::query_scalar(
        "DELETE FROM users u WHERE u.bot_server_id = $1 AND u.webhook \
             AND NOT EXISTS (SELECT 1 FROM webhooks w WHERE w.id = u.id) \
             AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.author_id = u.id) \
         RETURNING u.avatar_url",
    )
    .bind(server_id)
    .fetch_all(&mut *db)
    .await?;
    bots::queue_avatars(db, pictures.into_iter().flatten()).await
}
