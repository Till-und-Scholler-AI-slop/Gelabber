//! `GET` and `PUT /api/privacy` (GEL-320): whom the account takes message
//! requests and friend requests from, and who reads its full profile card
//! (GEL-102). The defaults are the rules from before, so nobody's account
//! changed with them.
//!
//! With `message_requests` off, members of a shared server cannot start a
//! message request with the account (`crate::dms`); friends still open a
//! DM, and DMs and requests that exist stay. `friend_requests` is
//! [`FriendRequestsFrom`], read by `crate::friends`. A sender refused by
//! either hears what a stranger or an unknown person hears, so a setting
//! cannot be told from someone who does not exist.
//!
//! With `card_friends_only` on, everyone who may see the profile and is not
//! a friend reads the reduced card (`crate::card_whole!`). Switching it sends
//! the profile anew to all who show it, so it holds at once.
//!
//! A `PUT` changes only the fields it names. A change goes to the
//! account's other sockets (`pv`), which fetch again.

use axum::{Router, extract::State, response::Json, routing::get};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{session::CurrentUser, user},
    error::ApiError,
    gateway::protocol::UserFrame,
    json::Body,
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/privacy", get(read).put(write))
}

/// Who may send the account a friend request, from open to closed
/// (`users.friend_requests_from`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum FriendRequestsFrom {
    Everyone,
    /// Members of a shared server, and anyone with the friend code.
    Servers,
    /// Only someone with the friend code.
    Code,
    None,
}

/// How a friend request named its recipient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// By `user_id`, from a profile card.
    Profile,
    Username,
    /// By friend code, also one typed into the username field.
    Code,
}

impl FriendRequestsFrom {
    /// The one table of the rule. `shares_server`: the two are members of
    /// one server, also one whose pause covers DMs.
    pub fn allows(self, via: Via, shares_server: bool) -> bool {
        match self {
            Self::Everyone => true,
            Self::Servers => via == Via::Code || shares_server,
            Self::Code => via == Via::Code,
            Self::None => false,
        }
    }
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Privacy {
    pub message_requests: bool,
    pub friend_requests: FriendRequestsFrom,
    pub card_friends_only: bool,
}

/// What a `PUT` changes; a field it does not name stays as it is.
#[derive(Deserialize)]
struct Change {
    #[serde(default)]
    message_requests: Option<bool>,
    #[serde(default)]
    friend_requests: Option<FriendRequestsFrom>,
    #[serde(default)]
    card_friends_only: Option<bool>,
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Privacy>, ApiError> {
    sqlx::query_as(
        "SELECT message_requests, friend_requests_from AS friend_requests, card_friends_only \
         FROM users WHERE id = $1",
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
        "UPDATE users SET message_requests = COALESCE($2, message_requests), \
                          friend_requests_from = COALESCE($3, friend_requests_from), \
                          card_friends_only = COALESCE($4, card_friends_only) \
         WHERE id = $1 \
         RETURNING message_requests, friend_requests_from AS friend_requests, \
                   card_friends_only",
    )
    .bind(user.id)
    .bind(body.message_requests)
    .bind(body.friend_requests)
    .bind(body.card_friends_only)
    .fetch_optional(&state.db)
    .await?
    // The account went between the extractor and the update.
    .ok_or(ApiError::Unauthenticated)?;
    if let Err(error) = state
        .gateway
        .publish_user(user.id, &UserFrame::Privacy)
        .await
    {
        tracing::debug!(error = error.code(), "privacy not announced");
    }
    if body.card_friends_only.is_some() {
        // As it is now: a profile change may have come since the sign-in
        // was read.
        match user::by_id(&state.db, user.id).await {
            Ok(Some(user)) => crate::profile::publish_changed(&state, &user).await,
            Ok(None) => {}
            Err(error) => tracing::warn!(error = error.code(), "card setting not announced"),
        }
    }
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use super::{FriendRequestsFrom as Setting, Via};

    /// Each setting by each way of asking, with and without a shared
    /// server: the table the settings page describes.
    #[test]
    fn who_may_send_a_friend_request() {
        let ways = [Via::Profile, Via::Username, Via::Code];
        let allowed = |from: Setting, shares: bool| -> Vec<Via> {
            ways.into_iter()
                .filter(|via| from.allows(*via, shares))
                .collect()
        };
        assert_eq!(allowed(Setting::Everyone, false), ways);
        assert_eq!(allowed(Setting::Everyone, true), ways);
        assert_eq!(allowed(Setting::Servers, false), [Via::Code]);
        assert_eq!(allowed(Setting::Servers, true), ways);
        assert_eq!(allowed(Setting::Code, false), [Via::Code]);
        assert_eq!(allowed(Setting::Code, true), [Via::Code]);
        assert_eq!(allowed(Setting::None, false), Vec::<Via>::new());
        assert_eq!(allowed(Setting::None, true), Vec::<Via>::new());
    }
}
