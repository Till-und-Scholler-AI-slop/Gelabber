//! Official operator messages (GEL-191). An operator writes to one account
//! (`POST /api/operator/accounts/{id}/messages`), and a measure may post its
//! notice the same way ([`after_measure`]). The account reads them in a
//! conversation of their own, "{instance} (Operator)", that has no composer
//! (`GET /api/me/operator-messages`).
//!
//! They live in `operator_messages`, never in `messages`: no account can
//! write a row, so no account can pass for the operators, and nothing of
//! DMs applies to them, neither search, nor blocks, nor message requests.
//! The recipient never learns which operator wrote.
//!
//! After each change the recipient's sockets get `om`: with the new
//! message, which clients announce like a DM and which is pushed
//! ([`crate::push::operator_message`]), or without one when the read state
//! changed.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{FromRow, PgConnection};
use tracing::warn;
use uuid::Uuid;

use super::access::Operator;
use super::audit::{self, Action, Actor, Targets};
use super::measure::{self, Imposed};
use crate::auth::session::CurrentUser;
use crate::auth::validate;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::i18n::{self, Locale};
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

/// Longest message, in characters (the column's check).
pub const CONTENT_MAX: usize = 2000;
/// Messages either list returns at most: the newest.
const LIST_MAX: i64 = 100;
/// Where the conversation opens in the web app; a push's tap leads there.
pub const PATH: &str = "/d/operator";
/// The conversation's id in a push (`channel`), so that the notifications
/// of all its messages share one tag (`gelabber:{user}:{id}`).
pub const CONVERSATION: Uuid = Uuid::nil();

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/operator/accounts/{id}/messages", get(sent).post(send))
        .route("/api/me/operator-messages", get(inbox))
        .route("/api/me/operator-messages/read", put(read))
}

/// The instance's name in the conversation's title: the host of
/// `APP_PUBLIC_URL`, as the mails name it, or else "Gelabber".
pub fn instance(state: &AppState) -> String {
    state
        .public_url
        .as_ref()
        .and_then(|url| url.host_str())
        .unwrap_or("Gelabber")
        .to_owned()
}

/// A message as the operators see it: with who sent it.
#[derive(Debug, Serialize, FromRow)]
pub struct Sent {
    pub id: Uuid,
    pub content: String,
    pub created_at: DateTime<Utc>,
    /// The operator's address, or `system`.
    pub sent_by: String,
}

/// A message as its recipient sees it: without who sent it.
#[derive(Debug, Serialize, FromRow)]
pub struct Received {
    pub id: Uuid,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub read: bool,
}

/// A message that just arrived, as `om` carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, FromRow)]
pub struct Arrived {
    pub id: Uuid,
    pub content: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct SendBody {
    // A value, so that a wrong type is a field error, not a plain 400.
    #[serde(default)]
    content: Option<serde_json::Value>,
}

/// The text of a message: trimmed, required, at most [`CONTENT_MAX`]
/// characters, with line breaks but no other control characters.
fn content(body: &SendBody) -> Result<String, ApiError> {
    let mut errors = FieldErrors::new();
    let content = match &body.content {
        None | Some(serde_json::Value::Null) => {
            errors.insert("content", "required");
            None
        }
        Some(serde_json::Value::String(raw)) => {
            validate::required_text("content", raw, CONTENT_MAX, true, &mut errors)
        }
        Some(_) => {
            errors.insert("content", "invalid");
            None
        }
    };
    validate::finish(errors)?;
    Ok(content.expect("validated"))
}

/// `POST /api/operator/accounts/{id}/messages`: writes to any account that
/// is not under deletion; a disabled one reads it once it is enabled.
async fn send(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<SendBody>,
) -> Result<(StatusCode, Json<Sent>), ApiError> {
    let content = content(&body)?;
    let mut tx = state.db.begin().await?;
    // Holds off the purge of an account under deletion until the commit.
    let exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL AND kind = 'person' \
         FOR KEY SHARE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    exists.ok_or(ApiError::NotFound)?;
    let arrived = store(&mut tx, Actor::Operator(&op), id, &content).await?;
    audit::record(
        &mut tx,
        &op,
        Action::AccountsMessage,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({ "message_id": arrived.id }),
    )
    .await?;
    tx.commit().await?;
    announce(&state, id, &arrived).await;
    let sent = Sent {
        id: arrived.id,
        content: arrived.content,
        created_at: arrived.created_at,
        sent_by: op.user.email,
    };
    Ok((StatusCode::CREATED, Json(sent)))
}

#[derive(Debug, Serialize)]
pub struct SentList {
    pub messages: Vec<Sent>,
}

/// `GET /api/operator/accounts/{id}/messages`: the newest [`LIST_MAX`]
/// sent to the account, newest first.
async fn sent(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<SentList>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL AND kind = 'person'",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    exists.ok_or(ApiError::NotFound)?;
    let messages = sqlx::query_as(
        "SELECT id, content, created_at, sent_by_email AS sent_by FROM operator_messages \
         WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
    )
    .bind(id)
    .bind(LIST_MAX)
    .fetch_all(&mut *conn)
    .await?;
    audit::record(
        &mut conn,
        &op,
        Action::AccountsMessages,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({}),
    )
    .await?;
    Ok(Json(SentList { messages }))
}

#[derive(Debug, Serialize)]
pub struct Inbox {
    /// See [`instance`].
    pub instance: String,
    /// `API_OPERATOR_CONTACT` as configured: `mailto:…` or `https://…`.
    pub contact: Option<String>,
    pub unread: i64,
    /// The newest [`LIST_MAX`], oldest first.
    pub messages: Vec<Received>,
}

/// `GET /api/me/operator-messages`: the caller's conversation with the
/// operators.
async fn inbox(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Inbox>, ApiError> {
    let unread: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM operator_messages WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user.id)
    .fetch_one(&state.db)
    .await?;
    let messages = sqlx::query_as(
        "SELECT id, content, created_at, read FROM ( \
             SELECT id, content, created_at, read_at IS NOT NULL AS read \
             FROM operator_messages WHERE user_id = $1 \
             ORDER BY created_at DESC, id DESC LIMIT $2 \
         ) newest ORDER BY created_at, id",
    )
    .bind(user.id)
    .bind(LIST_MAX)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Inbox {
        instance: instance(&state),
        contact: state.operator_contact.as_ref().map(|c| c.uri()),
        unread,
        messages,
    }))
}

/// `PUT /api/me/operator-messages/read`: marks every message of the caller
/// read; their other devices hear of it.
async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<StatusCode, ApiError> {
    sqlx::query(
        "UPDATE operator_messages SET read_at = now() WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user.id)
    .execute(&state.db)
    .await?;
    crate::dms::publish(&state, user.id, UserFrame::OperatorMessage { m: None }).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Stores a message from `actor` to `to`. The text is checked already.
async fn store(
    conn: &mut PgConnection,
    actor: Actor<'_>,
    to: Uuid,
    content: &str,
) -> Result<Arrived, ApiError> {
    let (sent_by, sent_by_email) = match actor {
        Actor::Operator(op) => (Some(op.user.id), op.user.email.as_str()),
        Actor::System => (None, audit::SYSTEM),
    };
    Ok(sqlx::query_as(
        "INSERT INTO operator_messages (user_id, content, sent_by, sent_by_email) \
         VALUES ($1, $2, $3, $4) RETURNING id, content, created_at",
    )
    .bind(to)
    .bind(content)
    .bind(sent_by)
    .bind(sent_by_email)
    .fetch_one(&mut *conn)
    .await?)
}

/// After the commit: `om` with the message to the recipient's sockets, and
/// a push.
async fn announce(state: &AppState, to: Uuid, arrived: &Arrived) {
    let frame = UserFrame::OperatorMessage {
        m: Some(arrived.clone()),
    };
    crate::dms::publish(state, to, frame).await;
    crate::push::operator_message(state, to, arrived);
}

/// After a measure was imposed with `"message": true` (GEL-176): posts what
/// its mail says, in `locale`, to `to` (the account disabled, or the
/// server's owner). Best effort: the measure holds whatever happens here.
pub async fn after_measure(
    state: &AppState,
    op: &Operator,
    (to, locale): (Uuid, Locale),
    kind: i18n::measure::Kind<'_>,
    imposed: &Imposed,
) {
    let base = state
        .public_url
        .as_ref()
        .map(|url| url.as_str().trim_end_matches('/'))
        .unwrap_or_default();
    let notice = measure::notice(state, imposed);
    let text = i18n::measure::message(locale, kind, &notice, base, &instance(state));
    // A long contact address must not cost the message.
    let content: String = text.chars().take(CONTENT_MAX).collect();
    let stored = async {
        let mut conn = state.db.acquire().await?;
        store(&mut conn, Actor::Operator(op), to, &content).await
    };
    match stored.await {
        Ok(arrived) => announce(state, to, &arrived).await,
        Err(err) => warn!(user_id = %to, error = err.code(), "measure message not stored"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(value: serde_json::Value) -> SendBody {
        serde_json::from_value(value).unwrap()
    }

    fn field(value: serde_json::Value) -> Option<&'static str> {
        match content(&body(value)) {
            Err(ApiError::Validation(fields)) => fields.get("content").copied(),
            other => panic!("expected a validation error, got {other:?}"),
        }
    }

    #[test]
    fn a_message_is_trimmed_text_with_line_breaks() {
        assert_eq!(
            content(&body(json!({ "content": "  **Hallo**\r\nWelt  " }))).unwrap(),
            "**Hallo**\nWelt"
        );
        assert!(content(&body(json!({ "content": "ä".repeat(CONTENT_MAX) }))).is_ok());
        assert_eq!(field(json!({})), Some("required"));
        assert_eq!(field(json!({ "content": null })), Some("required"));
        assert_eq!(field(json!({ "content": " \n " })), Some("required"));
        assert_eq!(field(json!({ "content": 5 })), Some("invalid"));
        assert_eq!(field(json!({ "content": "a\u{0}b" })), Some("invalid"));
        assert_eq!(
            field(json!({ "content": "x".repeat(CONTENT_MAX + 1) })),
            Some("too_long")
        );
    }
}
