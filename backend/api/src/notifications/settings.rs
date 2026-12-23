//! `GET /api/notification-settings`, `GET /api/category-notification-settings`
//! and `PUT /api/{servers,categories,channels}/{id}/notification-settings`.
//!
//! A setting is stored as given: `level` NULL inherits (a channel its
//! category's, a category its server's, a server its default level, GEL-203;
//! a DM `all`). A category's mute holds for its channels without a level of
//! their own (GEL-171, `category_mutes!`), a server's for all of them. A mute
//! is `muted` with an optional end the server computes from `mute_minutes`, so a client clock cannot shorten
//! or stretch it. A server's setting also holds `voice` (#616): a push when
//! someone starts a call there, off unless asked for; `live` (GEL-235):
//! whether a Live there is announced whatever the level, NULL leaving it to
//! the level and the account's switch (`privacy`); and `suppress_everyone`
//! (GEL-207): `@everyone` and `@here` count as a mention there only where
//! the message also names the member personally (`names_personally`,
//! migration 0084). A row that inherits, is not muted, asks for no voice
//! push, makes no Live choice and ignores no crowd is deleted. Every change
//! goes to the account's other sockets (`ns`), which fetch again; a change
//! of a server's default level to every member's.

use axum::{
    Router,
    extract::State,
    response::Json,
    routing::{get, put},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    auth::session::CurrentUser,
    error::{ApiError, FieldErrors},
    gateway::protocol::UserFrame,
    json::Body,
    messages::messaging_channel,
    path::Id,
    servers::{channel, membership},
    state::AppState,
};

/// SQL: the category's setting `gs` mutes a channel right now whose own
/// setting is `cs`: a level of the channel's own goes before the category
/// (GEL-171).
#[macro_export]
macro_rules! category_mutes {
    () => {
        "(cs.level IS NULL AND gs.muted IS TRUE \
         AND (gs.muted_until IS NULL OR gs.muted_until > now()))"
    };
}

/// A mute lasts at most a year when it has an end at all.
pub const MAX_MUTE_MINUTES: i64 = 366 * 24 * 60;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/notification-settings", get(list))
        .route("/api/category-notification-settings", get(list_categories))
        .route("/api/servers/{id}/notification-settings", put(put_server))
        .route(
            "/api/categories/{id}/notification-settings",
            put(put_category),
        )
        .route("/api/channels/{id}/notification-settings", put(put_channel))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Level {
    All,
    Mentions,
    None,
}

#[derive(Debug, Serialize, FromRow, PartialEq)]
pub struct Setting {
    /// `server`, `category` or `channel`.
    pub scope: String,
    pub id: Uuid,
    pub level: Option<Level>,
    pub muted: bool,
    pub muted_until: Option<DateTime<Utc>>,
    /// A server's only: push when someone starts a call there.
    pub voice: bool,
    /// A server's only: Lives there announced or not, whatever the level;
    /// null for no choice of its own.
    pub live: Option<bool>,
    /// A server's only: `@everyone` and `@here` alone are no mention there.
    pub suppress_everyone: bool,
}

#[derive(Deserialize)]
pub struct SettingBody {
    #[serde(default)]
    level: Option<Level>,
    #[serde(default)]
    muted: bool,
    /// With `muted`: minutes from now; absent mutes until turned back on.
    #[serde(default)]
    mute_minutes: Option<i64>,
    /// A server's only. Absent leaves it as it is.
    #[serde(default)]
    voice: Option<bool>,
    /// A server's only. Absent or null leaves it as it is.
    #[serde(default)]
    live: Option<bool>,
    /// A server's only. Absent leaves it as it is.
    #[serde(default)]
    suppress_everyone: Option<bool>,
}

/// The settings of servers and channels. Categories have a route of their
/// own: a v0.30 desktop app reads no other scope and would drop the whole
/// list.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<Setting>>, ApiError> {
    Ok(Json(stored(&state, user.id, &["server", "channel"]).await?))
}

async fn list_categories(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<Setting>>, ApiError> {
    Ok(Json(stored(&state, user.id, &["category"]).await?))
}

async fn stored(state: &AppState, user: Uuid, scopes: &[&str]) -> Result<Vec<Setting>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT scope_kind AS scope, scope_id AS id, level, muted, muted_until, voice, live, \
                suppress_everyone \
         FROM notification_settings WHERE user_id=$1 AND scope_kind=ANY($2) \
         ORDER BY scope_kind, scope_id",
    )
    .bind(user)
    .bind(scopes)
    .fetch_all(&state.db)
    .await?)
}

async fn put_server(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<SettingBody>,
) -> Result<Json<Setting>, ApiError> {
    membership::load(&state.db, server_id, user.id).await?;
    store(&state, user.id, "server", server_id, body).await
}

async fn put_category(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(category_id): Id,
    Body(body): Body<SettingBody>,
) -> Result<Json<Setting>, ApiError> {
    channel::visible_category(&state.db, category_id, user.id).await?;
    store(&state, user.id, "category", category_id, body).await
}

async fn put_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<SettingBody>,
) -> Result<Json<Setting>, ApiError> {
    // Channels of the user's servers (a voice channel's setting is its
    // chat's, GEL-211) and their DMs. A post has its forum's.
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    if access.post().is_some() {
        return Err(ApiError::NotFound);
    }
    store(&state, user.id, "channel", channel_id, body).await
}

async fn store(
    state: &AppState,
    user: Uuid,
    scope: &'static str,
    id: Uuid,
    body: SettingBody,
) -> Result<Json<Setting>, ApiError> {
    if let Some(minutes) = body.mute_minutes
        && (!body.muted || !(1..=MAX_MUTE_MINUTES).contains(&minutes))
    {
        return Err(ApiError::Validation(FieldErrors::from([(
            "mute_minutes",
            "invalid",
        )])));
    }
    if body.voice == Some(true) && scope != "server" {
        return Err(ApiError::Validation(FieldErrors::from([(
            "voice", "invalid",
        )])));
    }
    if body.live.is_some() && scope != "server" {
        return Err(ApiError::Validation(FieldErrors::from([(
            "live", "invalid",
        )])));
    }
    if body.suppress_everyone == Some(true) && scope != "server" {
        return Err(ApiError::Validation(FieldErrors::from([(
            "suppress_everyone",
            "invalid",
        )])));
    }
    let mut tx = state.db.begin().await?;
    let setting: Setting = sqlx::query_as(
        "INSERT INTO notification_settings
             (user_id,scope_kind,scope_id,level,muted,muted_until,voice,live,suppress_everyone)
         VALUES ($1,$2,$3,$4,$5, CASE WHEN $5 AND $6::bigint IS NOT NULL
             THEN now() + make_interval(mins => $6::int) END, COALESCE($7, false), $8,
             COALESCE($9, false))
         ON CONFLICT (user_id,scope_kind,scope_id) DO UPDATE
         SET level=EXCLUDED.level, muted=EXCLUDED.muted, muted_until=EXCLUDED.muted_until,
             voice=COALESCE($7, notification_settings.voice),
             live=COALESCE($8, notification_settings.live),
             suppress_everyone=COALESCE($9, notification_settings.suppress_everyone),
             updated_at=now()
         RETURNING scope_kind AS scope, scope_id AS id, level, muted, muted_until, voice, live,
             suppress_everyone",
    )
    .bind(user)
    .bind(scope)
    .bind(id)
    .bind(body.level)
    .bind(body.muted)
    .bind(body.mute_minutes)
    .bind(body.voice)
    .bind(body.live)
    .bind(body.suppress_everyone)
    .fetch_one(&mut *tx)
    .await?;
    // Nothing of its own left: the row goes, and the setting inherits.
    if setting.level.is_none()
        && !setting.muted
        && !setting.voice
        && setting.live.is_none()
        && !setting.suppress_everyone
    {
        sqlx::query(
            "DELETE FROM notification_settings WHERE user_id=$1 AND scope_kind=$2 AND scope_id=$3",
        )
        .bind(user)
        .bind(scope)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    if let Err(error) = state
        .gateway
        .publish_user(user, &UserFrame::NotificationSettings)
        .await
    {
        tracing::debug!(error = error.code(), "notification settings not announced");
    }
    Ok(Json(setting))
}

/// After a server's default level changed (GEL-203): every member's sockets
/// fetch their settings and unread rows again, whose levels follow it. In
/// the background, best effort, one frame per member.
pub fn announce_server_default(state: &AppState, server: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        let members: Vec<Uuid> =
            match sqlx::query_scalar("SELECT user_id FROM server_members WHERE server_id=$1")
                .bind(server)
                .fetch_all(&state.db)
                .await
            {
                Ok(members) => members,
                Err(error) => {
                    tracing::warn!(%error, %server, "server default level not announced");
                    return;
                }
            };
        for user in members {
            if let Err(error) = state
                .gateway
                .publish_user(user, &UserFrame::NotificationSettings)
                .await
            {
                tracing::debug!(error = error.code(), "server default level not announced");
                return;
            }
        }
    });
}
