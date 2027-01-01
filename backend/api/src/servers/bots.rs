//! The bots of a server (GEL-292): accounts a programme uses through the
//! API with a token (`crate::bots`). A bot is a row in `users` with
//! `kind = 'bot'` and a plain member of its one server, so its roles, its
//! nickname and its messages work as a member's do; its roles are set through
//! [`super::roles`]. Every route needs `manage_server`.
//!
//! The token is answered once, by the call that makes it; `bot_tokens` holds
//! its hash. A deleted bot loses the token and the membership. Its account
//! row stays, so that its messages keep their author, and goes with the
//! server.
//!
//! Whoever changes a bot outranks it or finds it without a role. A new token
//! reads and does what the bot does, so [`require_may_hold_token`] keeps it
//! from giving its holder more than they have.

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

use crate::auth::session::{self, CurrentUser, EndReason};
use crate::auth::{user, username, validate as account};
use crate::avatars::{self, ImageKind, MAX_BYTES, UploadedAvatar};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::state::AppState;
use crate::token;

use super::audit::{self, Action, Changes, Entry};
use super::membership::{self, Membership, Rank};
use super::permissions::Permission;
use super::{moderation, publish_joined, publish_left, validate};

/// Most bots one server has.
pub const MAX: i64 = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/bots", get(list).post(create))
        .route(
            "/api/servers/{id}/bots/{bot_id}",
            patch(rename).delete(remove),
        )
        .route(
            "/api/servers/{id}/bots/{bot_id}/token",
            post(regenerate_token),
        )
        .route(
            "/api/servers/{id}/bots/{bot_id}/avatar",
            put(upload_avatar)
                .delete(remove_avatar)
                .layer(DefaultBodyLimit::max(MAX_BYTES)),
        )
}

/// A bot as the server settings list it.
#[derive(Debug, Serialize, FromRow)]
pub struct Bot {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// By position, as in the member list.
    pub role_ids: Vec<Uuid>,
    /// `None` once the account of whoever created it is deleted.
    #[sqlx(json(nullable))]
    pub created_by: Option<Creator>,
    pub created_at: DateTime<Utc>,
    /// When its token was last used, to a few minutes; `None` before the
    /// first time and after a new token.
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Creator {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Serialize)]
struct CreatedBot {
    #[serde(flatten)]
    bot: Bot,
    token: String,
}

#[derive(Debug, Serialize)]
struct NewToken {
    token: String,
}

#[derive(Debug, Deserialize)]
struct NameBody {
    #[serde(default)]
    name: String,
}

macro_rules! bots_of_server {
    () => {
        "SELECT u.id AS user_id, u.name, u.avatar_url, u.created_at, t.last_used_at, \
             ARRAY(SELECT mr.role_id FROM server_member_roles mr \
                     JOIN server_roles r ON r.id = mr.role_id \
                    WHERE mr.server_id = u.bot_server_id AND mr.user_id = u.id \
                    ORDER BY r.position, r.id) AS role_ids, \
             (SELECT jsonb_build_object('id', c.id, 'name', c.name) FROM users c \
               WHERE c.id = t.created_by AND c.deleted_at IS NULL) AS created_by \
         FROM bot_tokens t JOIN users u ON u.id = t.bot_id \
         WHERE u.bot_server_id = $1"
    };
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<Bot>>, ApiError> {
    membership::load(&state.db, server_id, user.id)
        .await?
        .require(Permission::ManageServer)?;
    let bots = sqlx::query_as(concat!(bots_of_server!(), " ORDER BY u.created_at, u.id"))
        .bind(server_id)
        .fetch_all(&state.db)
        .await?;
    Ok(Json(bots))
}

async fn one(db: &mut PgConnection, server_id: Uuid, bot_id: Uuid) -> Result<Bot, ApiError> {
    sqlx::query_as(concat!(bots_of_server!(), " AND u.id = $2"))
        .bind(server_id)
        .bind(bot_id)
        .fetch_optional(db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The server held exclusively, and the caller's membership once they may
/// manage it.
async fn manager(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(Transaction<'_, Postgres>, Membership), ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let actor = membership::load(&mut *tx, server_id, user_id).await?;
    actor.require(Permission::ManageServer)?;
    Ok((tx, actor))
}

/// The bot as a member, once `actor` may change it.
async fn target(
    db: &mut PgConnection,
    actor: &Membership,
    bot_id: Uuid,
) -> Result<Membership, ApiError> {
    let server_id = actor.server.id;
    one(db, server_id, bot_id).await?;
    let bot = membership::load(db, server_id, bot_id).await?;
    if bot.rank() != Rank::Base {
        actor.require_outranks(&bot)?;
    }
    Ok(bot)
}

/// Refuses a token to who could do or read more with it than by themselves:
/// during their timeout, when the bot holds a flag they lack, or when it
/// sees a channel they do not.
async fn require_may_hold_token(
    db: &mut PgConnection,
    actor: &Membership,
    bot: &Membership,
) -> Result<(), ApiError> {
    if let Some(until) = actor.timeout_until {
        return Err(ApiError::TimedOut { until });
    }
    actor.require_held(bot.permissions())?;
    let sees_more: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM channels c \
             WHERE c.server_id = $1 AND c.parent_id IS NULL \
             AND channel_visible_to(c.id, $2) AND NOT channel_visible_to(c.id, $3))",
    )
    .bind(actor.server.id)
    .bind(bot.user_id)
    .bind(actor.user_id)
    .fetch_one(db)
    .await?;
    if sees_more {
        return Err(ApiError::PermissionNotHeld);
    }
    Ok(())
}

pub(super) fn valid_name(raw: &str, current: Option<&str>) -> Result<String, ApiError> {
    let mut errors = FieldErrors::new();
    let name = account::display_name(raw, current, &mut errors);
    validate::finish(errors)?;
    Ok(name.expect("validated"))
}

async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<NameBody>,
) -> Result<(StatusCode, Json<CreatedBot>), ApiError> {
    let (mut tx, actor) = manager(&state, server_id, user.id).await?;
    let name = valid_name(&body.name, None)?;
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bot_tokens t JOIN users u ON u.id = t.bot_id \
         WHERE u.bot_server_id = $1",
    )
    .bind(server_id)
    .fetch_one(&mut *tx)
    .await?;
    if count >= MAX {
        return Err(ApiError::BotsFull);
    }

    let bot_id = insert_account(&mut tx, server_id, &name, false).await?;
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
        .bind(server_id)
        .bind(bot_id)
        .execute(&mut *tx)
        .await?;
    let bot = membership::load(&mut *tx, server_id, bot_id).await?;
    require_may_hold_token(&mut tx, &actor, &bot).await?;
    let raw = token::generate();
    sqlx::query("INSERT INTO bot_tokens (bot_id, token_hash, created_by) VALUES ($1, $2, $3)")
        .bind(bot_id)
        .bind(token::hash(&raw))
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerBotCreate).user(bot_id),
    )
    .await?;
    let bot = one(&mut tx, server_id, bot_id).await?;
    tx.commit().await?;
    info!(%server_id, %bot_id, "bot created");
    publish_joined(&state, server_id, bot_id).await;
    Ok((StatusCode::CREATED, Json(CreatedBot { bot, token: raw })))
}

/// A new bot account of the server: a bot, or a webhook's
/// ([`super::webhooks`]).
pub(super) async fn insert_account(
    db: &mut PgConnection,
    server_id: Uuid,
    name: &str,
    webhook: bool,
) -> Result<Uuid, ApiError> {
    let id = Uuid::new_v4();
    let username = username::generate(&mut *db, name).await?;
    sqlx::query(
        "INSERT INTO users (id, kind, bot_server_id, email, name, username, webhook) \
         VALUES ($1, 'bot', $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(server_id)
    .bind(format!("bot-{id}@{}", account::BOT_EMAIL_DOMAIN))
    .bind(name)
    .bind(username)
    .bind(webhook)
    .execute(db)
    .await?;
    Ok(id)
}

async fn rename(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, bot_id): Ids,
    Body(body): Body<NameBody>,
) -> Result<Json<Bot>, ApiError> {
    let (mut tx, actor) = manager(&state, server_id, user.id).await?;
    target(&mut tx, &actor, bot_id).await?;
    let before = one(&mut tx, server_id, bot_id).await?.name;
    let name = valid_name(&body.name, Some(&before))?;
    set_name(&mut tx, bot_id, &name).await?;
    let changes = Changes::default().field("name", before, name);
    changed(&state, tx, &actor, bot_id, changes).await
}

pub(super) async fn set_name(
    db: &mut PgConnection,
    bot_id: Uuid,
    name: &str,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE users SET name = $2, updated_at = now() WHERE id = $1")
        .bind(bot_id)
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}

async fn upload_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, bot_id): Ids,
    body: Bytes,
) -> Result<Json<Bot>, ApiError> {
    // Checked before the quota is charged; checked again under the lock.
    let (mut tx, actor) = manager(&state, server_id, user.id).await?;
    target(&mut tx, &actor, bot_id).await?;
    tx.rollback().await?;
    let new = store_avatar(&state, user.id, bot_id, &body).await?;
    let saved = save_avatar(&state, server_id, user.id, bot_id, Some(&new)).await;
    if saved.is_err() {
        new.discard(&state).await;
    }
    saved
}

/// A picture in the store that no account points at yet.
pub(super) struct StoredAvatar {
    avatar: UploadedAvatar,
    keys: Vec<String>,
}

impl StoredAvatar {
    pub(super) async fn discard(&self, state: &AppState) {
        for key in &self.keys {
            avatars::discard(state, key).await;
        }
    }
}

/// Stores a picture for `bot_id`, on the quota of `user_id`.
pub(super) async fn store_avatar(
    state: &AppState,
    user_id: Uuid,
    bot_id: Uuid,
    body: &Bytes,
) -> Result<StoredAvatar, ApiError> {
    let content_type = ImageKind::Avatar.checked(body)?;
    avatars::consume_quota(state, user_id, body.len()).await?;
    let avatar = UploadedAvatar::new(bot_id, false);
    let objects = avatar
        .object_keys()
        .into_iter()
        .map(|key| (key, content_type, body.to_vec()))
        .collect();
    let keys = avatars::put_pending(state, objects).await?;
    Ok(StoredAvatar { avatar, keys })
}

async fn remove_avatar(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, bot_id): Ids,
) -> Result<Json<Bot>, ApiError> {
    save_avatar(&state, server_id, user.id, bot_id, None).await
}

/// Points the bot at the uploaded picture or at none, and deletes the one it
/// had.
async fn save_avatar(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
    bot_id: Uuid,
    new: Option<&StoredAvatar>,
) -> Result<Json<Bot>, ApiError> {
    let (mut tx, actor) = manager(state, server_id, user_id).await?;
    target(&mut tx, &actor, bot_id).await?;
    let replaced = set_avatar(&mut tx, bot_id, new).await?;
    let changes = Changes::default().unnamed("avatar", new.is_some() || !replaced.is_empty());
    let bot = changed(state, tx, &actor, bot_id, changes).await?;
    for key in &replaced {
        avatars::discard(state, key).await;
    }
    Ok(bot)
}

/// Points `bot_id` at `new` or at no picture. Returns the keys of the one it
/// had, as [`drop_avatar`] does.
pub(super) async fn set_avatar(
    db: &mut PgConnection,
    bot_id: Uuid,
    new: Option<&StoredAvatar>,
) -> Result<Vec<String>, ApiError> {
    if let Some(StoredAvatar { keys, .. }) = new {
        avatars::withdraw_pending(&mut *db, keys).await?;
    }
    let replaced = drop_avatar(&mut *db, bot_id).await?;
    if let Some(StoredAvatar { avatar, .. }) = new {
        sqlx::query("UPDATE users SET avatar_url = $2 WHERE id = $1")
            .bind(bot_id)
            .bind(avatar.url())
            .execute(db)
            .await?;
    }
    Ok(replaced)
}

/// Takes the bot's picture away and queues its objects for deletion.
/// Returns their keys for [`avatars::discard`] after the commit.
pub(super) async fn drop_avatar(
    db: &mut PgConnection,
    bot_id: Uuid,
) -> Result<Vec<String>, ApiError> {
    let url: Option<String> = sqlx::query_scalar("SELECT avatar_url FROM users WHERE id = $1")
        .bind(bot_id)
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("UPDATE users SET avatar_url = NULL, updated_at = now() WHERE id = $1")
        .bind(bot_id)
        .execute(&mut *db)
        .await?;
    queue_avatars(db, url).await
}

pub(super) async fn queue_avatars(
    db: &mut PgConnection,
    urls: impl IntoIterator<Item = String>,
) -> Result<Vec<String>, ApiError> {
    let keys: Vec<String> = urls
        .into_iter()
        .filter_map(|url| UploadedAvatar::parse(&url))
        .flat_map(UploadedAvatar::object_keys)
        .collect();
    for key in &keys {
        avatars::queue_cleanup(db, key).await?;
    }
    Ok(keys)
}

/// Logs and commits a change of the bot's profile, and tells the server.
async fn changed(
    state: &AppState,
    mut tx: Transaction<'_, Postgres>,
    actor: &Membership,
    bot_id: Uuid,
    changes: Changes,
) -> Result<Json<Bot>, ApiError> {
    let server_id = actor.server.id;
    audit::record(
        &mut tx,
        server_id,
        actor.user_id,
        Entry::new(Action::ServerBotUpdate)
            .user(bot_id)
            .changes(changes),
    )
    .await?;
    let bot = one(&mut tx, server_id, bot_id).await?;
    tx.commit().await?;
    if let Some(account) = user::by_id(&state.db, bot_id).await? {
        crate::profile::publish_changed(state, &account).await;
    }
    Ok(Json(bot))
}

/// Gives the bot a new token. The old one and its connections end at once.
async fn regenerate_token(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, bot_id): Ids,
) -> Result<Json<NewToken>, ApiError> {
    let (mut tx, actor) = manager(&state, server_id, user.id).await?;
    let bot = target(&mut tx, &actor, bot_id).await?;
    require_may_hold_token(&mut tx, &actor, &bot).await?;
    let raw = token::generate();
    let old: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM bot_tokens WHERE bot_id = $1 FOR UPDATE")
            .bind(bot_id)
            .fetch_one(&mut *tx)
            .await?;
    sqlx::query("UPDATE bot_tokens SET token_hash = $2, last_used_at = NULL WHERE bot_id = $1")
        .bind(bot_id)
        .bind(token::hash(&raw))
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerBotToken).user(bot_id),
    )
    .await?;
    session::end(&state, tx, &[old], EndReason::SignedOut).await?;
    info!(%server_id, %bot_id, "bot token regenerated");
    Ok(Json(NewToken { token: raw }))
}

async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, bot_id): Ids,
) -> Result<StatusCode, ApiError> {
    let (mut tx, actor) = manager(&state, server_id, user.id).await?;
    target(&mut tx, &actor, bot_id).await?;
    let token: Vec<u8> =
        sqlx::query_scalar("DELETE FROM bot_tokens WHERE bot_id = $1 RETURNING token_hash")
            .bind(bot_id)
            .fetch_one(&mut *tx)
            .await?;
    let avatar = drop_avatar(&mut tx, bot_id).await?;
    sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(bot_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ServerBotDelete).user(bot_id),
    )
    .await?;
    moderation::after_removal(&state, &mut tx, server_id, &[bot_id], "not_found").await?;
    publish_left(&state, server_id, bot_id).await;
    session::end(&state, tx, &[token], EndReason::Deleted).await?;
    for key in &avatar {
        avatars::discard(&state, key).await;
    }
    info!(%server_id, %bot_id, "bot deleted");
    Ok(StatusCode::NO_CONTENT)
}

/// What the bots and webhooks of a server leave behind when it is deleted,
/// their rows with it: the hashes of their tokens, whose sockets then end,
/// and the keys of their pictures, queued for deletion.
pub(super) async fn before_server_removal(
    db: &mut PgConnection,
    server_id: Uuid,
) -> Result<(Vec<Vec<u8>>, Vec<String>), ApiError> {
    let bots: Vec<(Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        "SELECT t.token_hash, u.avatar_url FROM users u \
         LEFT JOIN bot_tokens t ON t.bot_id = u.id WHERE u.bot_server_id = $1",
    )
    .bind(server_id)
    .fetch_all(&mut *db)
    .await?;
    let (tokens, avatars): (Vec<_>, Vec<_>) = bots.into_iter().unzip();
    let keys = queue_avatars(db, avatars.into_iter().flatten()).await?;
    Ok((tokens.into_iter().flatten().collect(), keys))
}
