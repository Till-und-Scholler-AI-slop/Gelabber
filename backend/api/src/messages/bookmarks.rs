//! `/api/me/bookmarks`: the messages the caller saved for later (GEL-120),
//! the newest first, each with an optional reminder.
//!
//! Only the account itself reads them. A bookmark holds no copy of its
//! message: the list reads each one as the caller may read it now, and one
//! that was deleted or that they lost access to is listed without message
//! and place until they remove it.
//!
//! Clients keep the light list of `/marks` (which messages are saved, and
//! whose reminder is due) and read it again on every `bm` frame and after a
//! reconnect. The worker ([`remind_due`]) sends what is due: the row is
//! claimed before anything goes out, so a reminder goes out at most once,
//! also with several API processes. Who was offline then finds it as due
//! in the list.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, put};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use tracing::warn;
use uuid::Uuid;

use super::replies::Reader;
use super::{Author, Message, MessageRow, MessagingChannel, message_for, readable_by, replies};
use crate::attachments;
use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{ReminderNotice, UserFrame};
use crate::i18n::{Locale, Starter, TimeFormat};
use crate::json::Body;
use crate::knows::Knows;
use crate::path::Id;
use crate::previews;
use crate::push;
use crate::servers::channel::ChannelKind;
use crate::servers::membership;
use crate::state::{AppState, Worker};

/// Bookmarks one account may have.
pub const MAX: i64 = 500;
const MAX_AHEAD: TimeDelta = TimeDelta::days(366);
/// What both ends of the allowed time give way by: the clients check them
/// against their own clock and before the request travels.
const SLACK: TimeDelta = TimeDelta::minutes(1);

pub(crate) const TICK: Duration = Duration::from_secs(2);
/// Reminders one pass takes.
const PASS: i64 = 64;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/bookmarks", get(list))
        .route("/api/me/bookmarks/marks", get(marks))
        .route(
            "/api/me/bookmarks/{message_id}",
            put(save).patch(remind).delete(remove),
        )
}

/// A bookmark without its message.
#[derive(Debug, Clone, Serialize, FromRow)]
struct Mark {
    message_id: Uuid,
    remind_at: Option<DateTime<Utc>>,
    /// The reminder went out and is not done yet.
    due: bool,
}

macro_rules! mark_columns {
    () => {
        "message_id, remind_at, reminded_at IS NOT NULL AS due"
    };
}

/// SQL condition on bookmark `bookmarks`: a client that does not know
/// forums (`$2` false) hears of no bookmark of a post's message (GEL-272;
/// remove in v0.33).
macro_rules! listed_for {
    () => {
        "($2 OR NOT EXISTS (SELECT 1 FROM messages lm JOIN channels lc ON lc.id = lm.channel_id \
                            WHERE lm.id = bookmarks.message_id AND lc.kind = 'post'))"
    };
}

#[derive(Serialize)]
struct Marks {
    marks: Vec<Mark>,
}

async fn marks(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
) -> Result<Json<Marks>, ApiError> {
    let marks = sqlx::query_as(concat!(
        "SELECT ",
        mark_columns!(),
        " FROM bookmarks WHERE user_id = $1 AND ",
        listed_for!(),
        " ORDER BY created_at DESC, message_id"
    ))
    .bind(user.id)
    .bind(knows.forums)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(Marks { marks }))
}

#[derive(Serialize)]
struct Bookmarks {
    bookmarks: Vec<Bookmark>,
}

#[derive(Serialize)]
struct Bookmark {
    #[serde(flatten)]
    mark: Mark,
    created_at: DateTime<Utc>,
    /// None when the caller cannot read the message (any more).
    saved: Option<Saved>,
}

#[derive(FromRow)]
struct BookmarkRow {
    #[sqlx(flatten)]
    mark: Mark,
    created_at: DateTime<Utc>,
}

/// A saved message as the caller reads it now, and where it is.
#[derive(Serialize)]
struct Saved {
    message: Message,
    #[serde(flatten)]
    place: Place,
    /// The other person of a direct message.
    peer: Option<Author>,
}

/// `server_*` and `channel_name` are none for a direct message.
#[derive(Serialize, FromRow)]
struct Place {
    server_id: Option<Uuid>,
    server_name: Option<String>,
    channel_name: Option<String>,
    /// Set while the channel has its starter name (`Channel::starter_key`).
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_starter_key: Option<Starter>,
    #[sqlx(try_from = "String")]
    channel_kind: ChannelKind,
    /// Of a post (GEL-272), whose title is `channel_name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    forum_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    forum_id: Option<Uuid>,
    /// When the caller joined the group (GEL-311): they read from then on.
    /// None elsewhere.
    #[serde(skip)]
    joined_group_at: Option<DateTime<Utc>>,
}

#[derive(FromRow)]
struct SavedRow {
    #[sqlx(flatten)]
    message: MessageRow,
    #[sqlx(flatten)]
    place: Place,
    peer_id: Option<Uuid>,
    peer_name: Option<String>,
    peer_avatar_url: Option<String>,
    peer_deleted: Option<bool>,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
) -> Result<Json<Bookmarks>, ApiError> {
    let rows: Vec<BookmarkRow> = sqlx::query_as(concat!(
        "SELECT ",
        mark_columns!(),
        ", created_at FROM bookmarks WHERE user_id = $1 AND ",
        listed_for!(),
        " ORDER BY created_at DESC, message_id"
    ))
    .bind(user.id)
    .bind(knows.forums)
    .fetch_all(&state.db)
    .await?;
    let mut saved = readable(&state, user.id).await?;
    super::forwards::tell(saved.values_mut().map(|saved| &mut saved.message), knows);
    let bookmarks = rows
        .into_iter()
        .map(|row| Bookmark {
            saved: saved.remove(&row.mark.message_id),
            mark: row.mark,
            created_at: row.created_at,
        })
        .collect();
    Ok(Json(Bookmarks { bookmarks }))
}

/// The saved messages `user` may read now, by the rules of [`message_for`],
/// in one query for all of them.
async fn readable(state: &AppState, user: Uuid) -> Result<HashMap<Uuid, Saved>, ApiError> {
    let mut rows: Vec<SavedRow> = sqlx::query_as(concat!(
        "SELECT ",
        message_columns!("1"),
        ", c.server_id, s.name AS server_name, c.name AS channel_name, \
           c.starter_key AS channel_starter_key, c.kind AS channel_kind, \
           (SELECT f.name FROM channels f WHERE f.id = c.parent_id) AS forum_name, \
           c.parent_id AS forum_id, \
           peer.id AS peer_id, peer.name AS peer_name, peer.avatar_url AS peer_avatar_url, \
           peer.deleted_at IS NOT NULL AS peer_deleted, \
           (SELECT g.joined_at FROM channel_members g \
            WHERE c.kind = 'group' AND g.channel_id = c.id AND g.user_id = $1) AS joined_group_at \
         FROM bookmarks b JOIN messages m ON m.id = b.message_id \
         JOIN users u ON u.id = m.author_id \
         JOIN channels c ON c.id = m.channel_id \
         LEFT JOIN servers s ON s.id = c.server_id \
         LEFT JOIN channel_members other \
             ON c.kind = 'dm' AND other.channel_id = c.id AND other.user_id <> $1 \
         LEFT JOIN users peer ON peer.id = other.user_id \
         WHERE b.user_id = $1 AND ",
        readable_by!("1"),
        " AND CASE WHEN c.kind = 'dm' \
                   THEN EXISTS (SELECT 1 FROM channel_members me \
                                WHERE me.channel_id = c.id AND me.user_id = $1) \
                   WHEN c.kind = 'group' \
                   THEN EXISTS (SELECT 1 FROM channel_members me \
                                WHERE me.channel_id = c.id AND me.user_id = $1 \
                                  AND m.created_at >= me.joined_at) \
                   ELSE channel_visible_to(c.id, $1) END"
    ))
    .bind(user)
    .fetch_all(&state.db)
    .await?;

    let mut servers: Vec<Uuid> = rows.iter().filter_map(|row| row.place.server_id).collect();
    servers.sort_unstable();
    servers.dedup();
    // Holds only the servers the caller is a member of that are not blocked.
    let from: HashMap<Uuid, Option<DateTime<Utc>>> =
        membership::revisions(&state.db, user, &servers)
            .await?
            .into_iter()
            .map(|(server, revision)| (server, membership::revision_history_from(revision)))
            .collect();
    let reads_from = |place: &Place| match place.server_id {
        Some(server) => from.get(&server).copied(),
        None => Some(place.joined_group_at),
    };
    rows.retain(|row| {
        reads_from(&row.place)
            .is_some_and(|from| from.is_none_or(|from| row.message.created_at >= from))
    });

    let (mut messages, places): (Vec<Message>, Vec<(Place, Option<Author>)>) = rows
        .into_iter()
        .map(|row| {
            let peer = row.peer_id.map(|id| Author {
                id,
                name: row.peer_name.unwrap_or_default(),
                avatar_url: row.peer_avatar_url,
                deleted: row.peer_deleted.unwrap_or_default(),
                bot: false,
                webhook: false,
            });
            (Message::from(row.message), (row.place, peer))
        })
        .unzip();
    attachments::for_messages(&state.db, &mut messages).await?;
    previews::for_messages(&state.db, &mut messages).await?;
    replies::for_messages(&state.db, &mut messages, None).await?;
    Ok(messages
        .into_iter()
        .zip(places)
        .map(|(mut message, (place, peer))| {
            if let Some(reply) = &mut message.reply {
                reply.read_by(Reader {
                    id: user,
                    from: reads_from(&place).flatten(),
                });
            }
            (
                message.id,
                Saved {
                    message,
                    place,
                    peer,
                },
            )
        })
        .collect())
}

fn check_time(remind_at: DateTime<Utc>, now: DateTime<Utc>) -> Result<(), ApiError> {
    let code = if remind_at < now - SLACK {
        "too_soon"
    } else if remind_at > now + MAX_AHEAD + SLACK {
        "too_late"
    } else {
        return Ok(());
    };
    Err(ApiError::Validation(FieldErrors::from([(
        "remind_at",
        code,
    )])))
}

#[derive(Deserialize)]
struct SaveBody {
    /// Without one, a message saved already keeps its reminder.
    #[serde(default)]
    remind_at: Option<DateTime<Utc>>,
}

/// `PUT`: saves a message the caller can read, or sets the reminder of one
/// they saved already, which keeps its place in the list.
async fn save(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
    Body(body): Body<SaveBody>,
) -> Result<Json<Mark>, ApiError> {
    if let Some(at) = body.remind_at {
        check_time(at, Utc::now())?;
    }
    message_for(&state.db, message_id, user.id).await?;

    let mut tx = state.db.begin().await?;
    // Two at once take turns at the limit, and an account deleted meanwhile
    // saves nothing.
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
    )
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::Unauthenticated)?;
    let others: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM bookmarks WHERE user_id = $1 AND message_id <> $2",
    )
    .bind(user.id)
    .bind(message_id)
    .fetch_one(&mut *tx)
    .await?;
    if others >= MAX {
        return Err(ApiError::BookmarksFull);
    }
    let mark = sqlx::query_as(concat!(
        "INSERT INTO bookmarks AS b (user_id, message_id, remind_at, created_at) \
         VALUES ($1, $2, $3, clock_timestamp()) \
         ON CONFLICT (user_id, message_id) DO UPDATE SET \
             remind_at = COALESCE($3, b.remind_at), \
             reminded_at = CASE WHEN $3 IS NULL THEN b.reminded_at END \
         RETURNING ",
        mark_columns!()
    ))
    .bind(user.id)
    .bind(message_id)
    .bind(body.remind_at)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    changed(&state, user.id, None).await;
    Ok(Json(mark))
}

#[derive(Deserialize)]
struct RemindBody {
    /// `null`: done, the bookmark stays.
    remind_at: Option<DateTime<Utc>>,
}

/// `PATCH`: changes or ends the reminder, also of a message the caller can
/// no longer read.
async fn remind(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
    Body(body): Body<RemindBody>,
) -> Result<Json<Mark>, ApiError> {
    if let Some(at) = body.remind_at {
        check_time(at, Utc::now())?;
    }
    let mark = sqlx::query_as(concat!(
        "UPDATE bookmarks SET remind_at = $3, reminded_at = NULL \
         WHERE user_id = $1 AND message_id = $2 RETURNING ",
        mark_columns!()
    ))
    .bind(user.id)
    .bind(message_id)
    .bind(body.remind_at)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    changed(&state, user.id, None).await;
    Ok(Json(mark))
}

async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
) -> Result<StatusCode, ApiError> {
    let deleted = sqlx::query("DELETE FROM bookmarks WHERE user_id = $1 AND message_id = $2")
        .bind(user.id)
        .bind(message_id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if deleted > 0 {
        changed(&state, user.id, None).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Every client of the account reads its bookmarks again and, with
/// `reminder`, says that it is due.
async fn changed(state: &AppState, user: Uuid, reminder: Option<ReminderNotice>) {
    crate::dms::publish(state, user, UserFrame::Bookmarks { n: reminder }).await;
}

/// [`changed`] for a reminder of a post's message: a client that does not
/// know forums does not list it, so it hears nothing (remove in v0.33,
/// `crate::knows`).
async fn reminded_in_post(state: &AppState, user: Uuid, reminder: ReminderNotice) {
    let frame = UserFrame::Bookmarks { n: Some(reminder) };
    if let Err(error) = state.gateway.publish_post_user(user, &frame).await {
        tracing::debug!(error = error.code(), "user frame not published");
    }
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.reminders else {
        return;
    };
    if state.reminder_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match remind_due(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::Reminders),
                Err(err) => warn!(error = ?err, "reminders pass failed"),
            }
        }
    });
}

#[derive(FromRow)]
struct Due {
    user_id: Uuid,
    message_id: Uuid,
    remind_at: DateTime<Utc>,
    locale: Locale,
    time_format: TimeFormat,
}

/// One pass: sends up to [`PASS`] due reminders, the earliest first. A
/// fault of the server leaves the rest for the next pass.
pub async fn remind_due(state: &AppState) -> Result<(), ApiError> {
    let due: Vec<Due> = sqlx::query_as(
        "SELECT b.user_id, b.message_id, b.remind_at, u.locale, u.time_format \
         FROM bookmarks b JOIN users u ON u.id = b.user_id \
         WHERE b.remind_at <= now() AND b.reminded_at IS NULL \
         ORDER BY b.remind_at LIMIT $1",
    )
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    for due in due {
        due.send(state).await?;
    }
    Ok(())
}

impl Due {
    /// Claims the reminder, then sends it. One whose message cannot be read
    /// any more only turns due in the list, which says so.
    async fn send(&self, state: &AppState) -> Result<(), ApiError> {
        let notice = self.notice(state).await?;
        let claimed = sqlx::query(
            "UPDATE bookmarks SET reminded_at = now() \
             WHERE user_id = $1 AND message_id = $2 AND remind_at = $3 AND reminded_at IS NULL",
        )
        .bind(self.user_id)
        .bind(self.message_id)
        .bind(self.remind_at)
        .execute(&state.db)
        .await?
        .rows_affected()
            > 0;
        // Done, changed or removed meanwhile, or sent by another process.
        if !claimed {
            return Ok(());
        }
        match &notice {
            Some((notice, true)) => reminded_in_post(state, self.user_id, notice.clone()).await,
            Some((notice, false)) => changed(state, self.user_id, Some(notice.clone())).await,
            None => changed(state, self.user_id, None).await,
        }
        if let Some((notice, _)) = notice {
            push::reminder::announce(state, self.user_id, notice);
        }
        Ok(())
    }

    /// The notice, and whether its message is in a post.
    async fn notice(&self, state: &AppState) -> Result<Option<(ReminderNotice, bool)>, ApiError> {
        let (access, message) = match message_for(&state.db, self.message_id, self.user_id).await {
            Ok(read) => read,
            Err(err @ ApiError::Internal(_)) => return Err(err),
            Err(_) => return Ok(None),
        };
        let (server, voice_chat) = match &access {
            MessagingChannel::Server { member, channel } => {
                (Some(member.server.id), channel.kind == ChannelKind::Voice)
            }
            MessagingChannel::Dm { .. } | MessagingChannel::Group { .. } => (None, false),
        };
        let in_post = access.post().is_some();
        let notice = ReminderNotice {
            id: Uuid::new_v4(),
            message: message.id,
            channel: message.channel_id,
            server,
            voice_chat,
            excerpt: push::excerpt(
                state,
                &message,
                server,
                self.user_id,
                self.locale,
                self.time_format,
            )
            .await?,
            from: message.author,
            at: Utc::now(),
        };
        Ok(Some((notice, in_post)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_is_ahead_and_at_most_a_year() {
        let now = Utc::now();
        let code = |ahead: TimeDelta| match check_time(now + ahead, now) {
            Ok(()) => None,
            Err(ApiError::Validation(fields)) => fields.get("remind_at").copied(),
            Err(other) => panic!("{other:?}"),
        };
        assert_eq!(code(TimeDelta::minutes(-5)), Some("too_soon"));
        assert_eq!(code(TimeDelta::zero()), None);
        assert_eq!(code(TimeDelta::days(366)), None);
        assert_eq!(code(TimeDelta::days(367)), Some("too_late"));
    }
}
