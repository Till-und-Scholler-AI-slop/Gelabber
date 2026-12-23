//! `GET` and `PUT /api/me/display-settings` (GEL-244): how the account's
//! clients show messages, on every device. The server only keeps the
//! switches: it sends previews and reactions as before. A `PUT` changes only
//! the switches it names. The account's other sockets hear of a change
//! (`ds`) and fetch again.

use axum::{Router, extract::State, response::Json, routing::get};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    auth::session::CurrentUser, error::ApiError, gateway::protocol::UserFrame, json::Body,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/me/display-settings", get(read).put(write))
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DisplaySettings {
    /// GIFs and uploaded animated pictures play on their own.
    pub autoplay_gifs: bool,
    /// The cards under messages with links.
    pub link_previews: bool,
    /// The reactions under messages.
    pub reactions: bool,
}

/// As an account that never changed anything has them.
impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            autoplay_gifs: true,
            link_previews: true,
            reactions: true,
        }
    }
}

/// What a `PUT` changes; a switch it does not name stays as it is.
#[derive(Deserialize)]
struct Change {
    #[serde(default)]
    autoplay_gifs: Option<bool>,
    #[serde(default)]
    link_previews: Option<bool>,
    #[serde(default)]
    reactions: Option<bool>,
}

/// The account's switches.
pub async fn load<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    user: Uuid,
) -> sqlx::Result<DisplaySettings> {
    Ok(sqlx::query_as(
        "SELECT autoplay_gifs, link_previews, reactions \
         FROM user_display_settings WHERE user_id = $1",
    )
    .bind(user)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<DisplaySettings>, ApiError> {
    Ok(Json(load(&state.db, user.id).await?))
}

async fn write(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<Change>,
) -> Result<Json<DisplaySettings>, ApiError> {
    let saved: DisplaySettings = sqlx::query_as(
        "INSERT INTO user_display_settings AS d \
             (user_id, autoplay_gifs, link_previews, reactions) \
         VALUES ($1, COALESCE($2, true), COALESCE($3, true), COALESCE($4, true)) \
         ON CONFLICT (user_id) DO UPDATE \
         SET autoplay_gifs = COALESCE($2, d.autoplay_gifs), \
             link_previews = COALESCE($3, d.link_previews), \
             reactions = COALESCE($4, d.reactions), \
             updated_at = now() \
         RETURNING autoplay_gifs, link_previews, reactions",
    )
    .bind(user.id)
    .bind(body.autoplay_gifs)
    .bind(body.link_previews)
    .bind(body.reactions)
    .fetch_one(&state.db)
    .await?;
    if let Err(error) = state
        .gateway
        .publish_user(user.id, &UserFrame::DisplaySettings)
        .await
    {
        tracing::debug!(error = error.code(), "display settings not announced");
    }
    Ok(Json(saved))
}
