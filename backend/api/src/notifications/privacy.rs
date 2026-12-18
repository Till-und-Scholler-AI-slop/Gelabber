//! `GET` and `PUT /api/notification-privacy`: the account's own switches for
//! its notifications. With `hide_content` (issue #268) a push says only who
//! wrote (`i18n::new_message_from`), and the pages show the same text.
//! `reactions` (GEL-231) is where the account hears of reactions to its own
//! messages. With `live_notices` off (GEL-235) a Live is announced only in
//! servers whose setting asks for it (`settings::Setting::live`). A `PUT`
//! changes only the switches it names: the web client sends only the one it
//! changes. A change goes to the account's other sockets (`ns`), which fetch
//! again.

use axum::{Router, extract::State, response::Json, routing::get};
use serde::{Deserialize, Serialize};

use crate::{
    auth::session::CurrentUser, error::ApiError, gateway::protocol::UserFrame, json::Body,
    state::AppState,
};

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/api/notification-privacy", get(read).put(write))
}

/// Where reactions to the account's own messages are announced
/// (`users.reaction_notices`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum ReactionNotices {
    Off,
    Dms,
    All,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Privacy {
    pub hide_content: bool,
    pub reactions: ReactionNotices,
    pub live_notices: bool,
}

/// What a `PUT` changes; a switch it does not name stays as it is.
#[derive(Deserialize)]
struct Change {
    #[serde(default)]
    hide_content: Option<bool>,
    #[serde(default)]
    reactions: Option<ReactionNotices>,
    #[serde(default)]
    live_notices: Option<bool>,
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Privacy>, ApiError> {
    sqlx::query_as(
        "SELECT notifications_hide_content AS hide_content, reaction_notices AS reactions,
                live_notices
         FROM users WHERE id=$1",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .map(Json)
    .ok_or(ApiError::Unauthenticated)
}

async fn write(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<Change>,
) -> Result<Json<Privacy>, ApiError> {
    let saved: Privacy = sqlx::query_as(
        "UPDATE users SET notifications_hide_content=COALESCE($2, notifications_hide_content),
                          reaction_notices=COALESCE($3, reaction_notices),
                          live_notices=COALESCE($4, live_notices)
         WHERE id=$1
         RETURNING notifications_hide_content AS hide_content, reaction_notices AS reactions,
                   live_notices",
    )
    .bind(user.id)
    .bind(body.hide_content)
    .bind(body.reactions)
    .bind(body.live_notices)
    .fetch_optional(&state.db)
    .await?
    // The account went between the extractor and the update.
    .ok_or(ApiError::Unauthenticated)?;
    if let Err(error) = state
        .gateway
        .publish_user(user.id, &UserFrame::NotificationSettings)
        .await
    {
        tracing::debug!(error = error.code(), "notification privacy not announced");
    }
    Ok(Json(saved))
}
