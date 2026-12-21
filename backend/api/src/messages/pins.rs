//! `/api/channels/{id}/pins`: the messages pinned in a channel or DM
//! (GEL-116), the newest pin first.
//!
//! On a server `pin_messages` or `manage_messages` pins and unpins; in a DM
//! both people do, as long as they may write to each other. Whoever reads
//! the channel reads the list, without the messages they may not read. A
//! change goes out as the live frame `pin` on the channel: it is not
//! replayed, clients read the list again after a gap.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection};
use tracing::warn;
use uuid::Uuid;

use super::{
    Message, MessageRow, MessagingChannel, forwards, lock_access, messaging_channel, readable_by,
    replies, written_from,
};
use crate::attachments;
use crate::auth::session::CurrentUser;
use crate::blocks;
use crate::dms::request;
use crate::error::ApiError;
use crate::knows::Knows;
use crate::path::{Id, Ids};
use crate::previews;
use crate::state::AppState;

/// How many messages one channel or DM pins.
pub const MAX: i64 = 50;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/channels/{id}/pins", get(list))
        .route("/api/channels/{id}/pins/seen", put(seen))
        .route(
            "/api/channels/{id}/pins/{message_id}",
            put(pin).delete(unpin),
        )
}

#[derive(Serialize)]
struct Pins {
    pins: Vec<Pin>,
    /// Someone else pinned one of them since the caller last opened the list.
    unseen: bool,
}

#[derive(Serialize)]
struct Pin {
    message: Message,
    pinned_at: DateTime<Utc>,
}

#[derive(FromRow)]
struct PinRow {
    #[sqlx(flatten)]
    message: MessageRow,
    pinned_at: DateTime<Utc>,
    unseen: bool,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    knows: Knows,
) -> Result<Json<Pins>, ApiError> {
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    let rows: Vec<PinRow> = sqlx::query_as(concat!(
        "SELECT ",
        message_columns!("2"),
        ", p.pinned_at, p.pinned_by IS DISTINCT FROM $2 AND p.pinned_at > COALESCE( \
             (SELECT seen_at FROM pin_views WHERE user_id = $2 AND channel_id = $1), \
             '-infinity') AS unseen \
         FROM message_pins p JOIN messages m ON m.id = p.message_id \
         JOIN users u ON u.id = m.author_id \
         WHERE p.channel_id = $1 AND ",
        readable_by!("2"),
        " AND ",
        written_from!("3"),
        " ORDER BY p.pinned_at DESC, p.message_id"
    ))
    .bind(channel_id)
    .bind(user.id)
    .bind(access.history_from())
    .fetch_all(&state.db)
    .await?;
    let unseen = rows.iter().any(|row| row.unseen);
    let (mut messages, pinned): (Vec<Message>, Vec<DateTime<Utc>>) = rows
        .into_iter()
        .map(|row| (Message::from(row.message), row.pinned_at))
        .unzip();
    attachments::for_messages(&state.db, &mut messages).await?;
    replies::for_messages(&state.db, &mut messages, Some(access.reader(user.id))).await?;
    previews::for_messages(&state.db, &mut messages).await?;
    forwards::tell(&mut messages, knows);
    let pins = messages
        .into_iter()
        .zip(pinned)
        .map(|(message, pinned_at)| Pin { message, pinned_at })
        .collect();
    Ok(Json(Pins { pins, unseen }))
}

/// The caller opened the list.
async fn seen(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    messaging_channel(&state.db, channel_id, user.id).await?;
    sqlx::query(
        "INSERT INTO pin_views (user_id, channel_id, seen_at) VALUES ($1, $2, clock_timestamp()) \
         ON CONFLICT (user_id, channel_id) DO UPDATE SET seen_at = EXCLUDED.seen_at",
    )
    .bind(user.id)
    .bind(channel_id)
    .execute(&state.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn pin(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, message_id): Ids,
) -> Result<StatusCode, ApiError> {
    change(&state, channel_id, message_id, user.id, true).await
}

async fn unpin(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(channel_id, message_id): Ids,
) -> Result<StatusCode, ApiError> {
    change(&state, channel_id, message_id, user.id, false).await
}

/// Pins or unpins; a message already so stays so, and nothing goes out.
async fn change(
    state: &AppState,
    channel_id: Uuid,
    message_id: Uuid,
    user: Uuid,
    on: bool,
) -> Result<StatusCode, ApiError> {
    messaging_channel(&state.db, channel_id, user)
        .await?
        .require_pin()?;

    let mut tx = state.db.begin().await?;
    let access = lock_access(&mut tx, channel_id, user).await?;
    access.require_pin()?;
    if let MessagingChannel::Dm { .. } = access {
        require_open(&mut tx, channel_id, user).await?;
    }
    let sender_only: bool = sqlx::query_scalar(concat!(
        "SELECT m.sender_only FROM messages m WHERE m.id = $1 AND m.channel_id = $2 AND ",
        readable_by!("3"),
        " AND ",
        written_from!("4"),
        " FOR KEY SHARE"
    ))
    .bind(message_id)
    .bind(channel_id)
    .bind(user)
    .bind(access.history_from())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let changed = if on {
        add(&mut tx, channel_id, message_id, user).await?
    } else {
        sqlx::query("DELETE FROM message_pins WHERE message_id = $1")
            .bind(message_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0
    };
    tx.commit().await?;
    // Nobody else reads a sender-only message (#619), so nobody hears of it.
    if changed && !sender_only {
        let server = access.event_server_id();
        if let Err(err) = state
            .gateway
            .publish_pin(server, channel_id, message_id, on)
            .await
        {
            warn!(error = err.code(), %channel_id, "pin change not announced");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

/// A DM takes a pin while the caller may write into it. The one blocked is
/// refused too: the peer would see the pin.
async fn require_open(tx: &mut PgConnection, channel_id: Uuid, user: Uuid) -> Result<(), ApiError> {
    blocks::in_dm(&mut *tx, channel_id, user)
        .await?
        .refuse(ApiError::DmNotAllowed)?;
    let draft = request::Draft {
        content: "",
        files: false,
        gif: false,
        poll: false,
    };
    request::precheck_in(tx, channel_id, user, &draft).await
}

/// Pins under the channel lock, which holds the count until commit.
async fn add(
    tx: &mut PgConnection,
    channel_id: Uuid,
    message_id: Uuid,
    user: Uuid,
) -> Result<bool, ApiError> {
    // Only what the caller sees counts: a pin they cannot find must not
    // use up the limit (#619).
    let (pinned, count): (bool, i64) = sqlx::query_as(concat!(
        "SELECT COALESCE(bool_or(p.message_id = $2), false), count(*) \
         FROM message_pins p JOIN messages m ON m.id = p.message_id \
         WHERE p.channel_id = $1 AND ",
        readable_by!("3")
    ))
    .bind(channel_id)
    .bind(message_id)
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if pinned {
        return Ok(false);
    }
    if count >= MAX {
        return Err(ApiError::PinsFull);
    }
    sqlx::query(
        "INSERT INTO message_pins (message_id, channel_id, pinned_by, pinned_at) \
         VALUES ($1, $2, $3, clock_timestamp())",
    )
    .bind(message_id)
    .bind(channel_id)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    Ok(true)
}
