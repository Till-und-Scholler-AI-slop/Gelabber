//! Private nicknames (GEL-313): a name an account gives a friend, which
//! only that account reads.
//!
//! `PUT /api/users/{id}/nickname` sets one for a current friend,
//! `DELETE` removes it, whether or not the two are still friends: a
//! nickname stays when the friendship ends until its owner removes it.
//! `GET /api/me/nicknames` lists the caller's own. A change goes to the
//! owner's sockets alone (`op: "nn"`), which read the list again; the
//! person named is never told. Nothing else on the server reads a
//! nickname: pushes, mails, reports, mentions and the audit log keep the
//! account name. The data export holds the owner's nicknames.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::dms;
use crate::error::ApiError;
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

/// Characters (Unicode scalar values) one nickname may have.
pub const MAX_CHARS: usize = 32;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/nicknames", get(list))
        .route("/api/users/{id}/nickname", put(set).delete(remove))
}

#[derive(Debug, Serialize, FromRow)]
struct Nickname {
    user_id: Uuid,
    nickname: String,
}

/// `GET /api/me/nicknames`: the caller's own, of accounts not deleted.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<Nickname>>, ApiError> {
    let nicknames = sqlx::query_as(
        "SELECT n.target_id AS user_id, n.nickname \
         FROM user_nicknames n JOIN users u ON u.id = n.target_id \
         WHERE n.owner_id = $1 AND u.deleted_at IS NULL \
         ORDER BY n.target_id",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(nicknames))
}

#[derive(Deserialize)]
struct SetBody {
    nickname: String,
}

/// `raw` trimmed, when it has 1 to [`MAX_CHARS`] characters and no
/// control character.
fn parse(raw: &str) -> Option<&str> {
    let nickname = raw.trim();
    let count = nickname.chars().count();
    ((1..=MAX_CHARS).contains(&count) && !nickname.chars().any(char::is_control))
        .then_some(nickname)
}

/// `PUT /api/users/{id}/nickname`: `204`, idempotent. `400` for oneself
/// or a nickname [`parse`] refuses, `404` for an account that is unknown
/// or deleted, `403` for someone who is not a friend.
async fn set(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(them): Id,
    Body(body): Body<SetBody>,
) -> Result<StatusCode, ApiError> {
    if them == user.id {
        return Err(ApiError::BadRequest("a nickname for oneself".to_owned()));
    }
    let nickname = parse(&body.nickname).ok_or_else(|| {
        ApiError::BadRequest("a nickname is 1 to 32 characters, no control ones".to_owned())
    })?;
    let mut tx = state.db.begin().await?;
    // Holds the account against a deletion, which ends its friendships.
    if !crate::servers::account_alive(&mut tx, them).await? {
        return Err(ApiError::NotFound);
    }
    if !crate::friends::are_friends(&mut tx, user.id, them).await? {
        return Err(ApiError::Forbidden("You can only give friends a nickname."));
    }
    let changed = sqlx::query(
        "INSERT INTO user_nicknames AS n (owner_id, target_id, nickname, updated_at) \
         VALUES ($1, $2, $3, now()) \
         ON CONFLICT (owner_id, target_id) DO UPDATE \
             SET nickname = EXCLUDED.nickname, updated_at = EXCLUDED.updated_at \
             WHERE n.nickname <> EXCLUDED.nickname",
    )
    .bind(user.id)
    .bind(them)
    .bind(nickname)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    if changed > 0 {
        dms::publish(&state, user.id, UserFrame::Nicknames).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/users/{id}/nickname`: `204`, idempotent, friends or not.
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(them): Id,
) -> Result<StatusCode, ApiError> {
    let gone = sqlx::query("DELETE FROM user_nicknames WHERE owner_id = $1 AND target_id = $2")
        .bind(user.id)
        .bind(them)
        .execute(&state.db)
        .await?
        .rows_affected();
    if gone > 0 {
        dms::publish(&state, user.id, UserFrame::Nicknames).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_nickname_is_trimmed_and_counted_in_characters() {
        assert_eq!(parse("  Hasi \n"), Some("Hasi"));
        assert_eq!(parse(&"ä".repeat(32)), Some("ä".repeat(32).as_str()));
        assert_eq!(parse(&"ä".repeat(33)), None);
        assert_eq!(parse(" \t "), None);
        assert_eq!(parse("Ha\u{7}si"), None);
    }
}
