//! Scheduled messages (GEL-96): written now, sent by the server at a chosen
//! time. `/api/me/scheduled` lists them over all conversations of the
//! account and changes, sends or deletes one.
//!
//! The worker ([`send_due`]) sends what is due through the same steps as a
//! message sent by hand ([`super::send_message`]), so rights, timeouts,
//! blocks and limits are those of that moment, and the message has that
//! moment's `created_at`. The scheduled row goes in the transaction that
//! writes the message, so neither a crash nor a second worker sends it
//! twice. An attempt ends in one of three ways:
//!
//! - **sent:** the row is gone;
//! - **failed:** the message cannot go out ([`Failure`]). The row stays for
//!   its author with the reason, and goes with its files after
//!   [`FAILED_KEPT_DAYS`];
//! - **again later:** a rate limit or a fault of the server. The row waits,
//!   at most [`LATE_HOURS`] past its time, then it failed as `too_late`.
//!   This also covers a server that was down at the chosen time.
//!
//! Files are uploaded before and held by the row (`attachments.scheduled_id`).

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, patch, post};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use super::{
    Author, CreateBody, MessagingChannel, Sending, Written, check_draft, messaging_channel,
    send_message, validate, voice_stands_alone,
};
use crate::attachments::{self, Attachment};
use crate::auth::session::CurrentUser;
use crate::auth::user::{self, User};
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::UserFrame;
use crate::i18n::Starter;
use crate::json::Body;
use crate::knows::Knows;
use crate::limits;
use crate::path::Id;
use crate::state::{AppState, Worker};

/// Scheduled messages one account may have, failed ones included.
pub const MAX: i64 = 25;
const MAX_AHEAD: TimeDelta = TimeDelta::days(30);
const MIN_AHEAD: TimeDelta = TimeDelta::minutes(1);
/// What both bounds give way by: the clients check them against their own
/// clock and before the request travels.
const SLACK: TimeDelta = TimeDelta::seconds(30);
/// How late a message may still go out.
const LATE_HOURS: i64 = 24;
/// How long a failed message stays in the list.
const FAILED_KEPT_DAYS: i32 = 30;

pub(crate) const TICK: Duration = Duration::from_secs(1);
/// Messages one pass takes.
const PASS: i64 = 64;
/// The wait after a fault of the server.
const RETRY_SECS: u64 = 30;

macro_rules! due_columns {
    () => {
        "id, author_id, channel_id, content, reply_to, reply_mention, send_at, \
         ARRAY(SELECT a.id FROM attachments a WHERE a.scheduled_id = scheduled_messages.id \
               ORDER BY a.created_at, a.id) AS attachment_ids"
    };
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me/scheduled", get(list).post(create))
        .route("/api/me/scheduled/{id}", patch(update).delete(remove))
        .route("/api/me/scheduled/{id}/send", post(send_now))
}

/// Why a message could not be sent, as clients word it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Failure {
    /// The conversation is gone, or its author no longer sees it.
    NoAccess,
    /// The author may not write (or send files) there, also for a timeout or
    /// rules they have not accepted.
    NoPermission,
    /// The author blocks the other person of the direct message.
    Blocked,
    /// The other person deleted their account.
    PeerDeleted,
    /// An operator blocked the server.
    ServerBlocked,
    /// A message request does not take it: not accepted yet, its messages
    /// used up, or not plain text.
    MessageRequest,
    /// The author's account was deactivated, disabled or under deletion.
    AccountInactive,
    /// A file is gone or no longer allowed.
    Files,
    /// The server could not send it within [`LATE_HOURS`] of its time.
    TooLate,
    /// Refused for its text, such as more mentions than the server allows.
    Rejected,
}

/// What follows from an attempt that did not send.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Fail(Failure),
    RetryIn(u64),
}

fn verdict(err: &ApiError) -> Verdict {
    Verdict::Fail(match err {
        ApiError::RateLimited { retry_after } => return Verdict::RetryIn(*retry_after),
        ApiError::Internal(_) => return Verdict::RetryIn(RETRY_SECS),
        ApiError::NotFound => Failure::NoAccess,
        ApiError::Forbidden(_)
        | ApiError::TimedOut { .. }
        | ApiError::RulesNotAccepted
        | ApiError::PostClosed
        | ApiError::WaitingPeriod { .. } => Failure::NoPermission,
        ApiError::Blocked => Failure::Blocked,
        ApiError::PeerDeleted => Failure::PeerDeleted,
        ApiError::ServerBlocked => Failure::ServerBlocked,
        ApiError::MessageRequestPending | ApiError::MessageRequestLimit | ApiError::DmsPaused => {
            Failure::MessageRequest
        }
        ApiError::AccountDisabled(_)
        | ApiError::AccountDeactivated { .. }
        | ApiError::Unauthenticated => Failure::AccountInactive,
        ApiError::Validation(fields)
            if fields.values().any(|code| code.starts_with("request_")) =>
        {
            Failure::MessageRequest
        }
        // Any other field is about the files (`check_uploads`).
        ApiError::Validation(fields) if !fields.contains_key("content") => Failure::Files,
        _ => Failure::Rejected,
    })
}

/// Where a scheduled message goes, as its author may see it now.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// `server_id` only while the author sees the channel; the names are
    /// then the current ones, else those from when it was scheduled.
    Channel {
        server_id: Option<Uuid>,
        server_name: String,
        channel_name: String,
        /// Only while the author sees the channel, as `Channel::starter_key`.
        #[serde(skip_serializing_if = "Option::is_none")]
        channel_starter_key: Option<Starter>,
        /// Of a post (GEL-272), whose title is `channel_name`; only while
        /// the author sees it.
        #[serde(skip_serializing_if = "Option::is_none")]
        forum_name: Option<String>,
        /// Whose content notice (GEL-264) stands before the title.
        #[serde(skip_serializing_if = "Option::is_none")]
        forum_id: Option<Uuid>,
    },
    /// `peer` is `None` once the direct message is gone.
    Dm { peer: Option<Author> },
    /// A group (GEL-311); `name` only while the author is a member and it
    /// has one. A group that is gone reads as a direct message that is.
    Group { name: Option<String> },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Scheduled {
    pub id: Uuid,
    /// `None` once the conversation is gone.
    pub channel_id: Option<Uuid>,
    pub target: Target,
    pub content: String,
    pub attachments: Vec<Attachment>,
    pub reply_to: Option<Uuid>,
    pub send_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    /// Set when it could not be sent; otherwise it still waits.
    pub failure: Option<Failure>,
}

#[derive(FromRow)]
struct Row {
    id: Uuid,
    channel_id: Option<Uuid>,
    server_id: Option<Uuid>,
    server_name: Option<String>,
    channel_name: Option<String>,
    channel_starter_key: Option<Starter>,
    forum_name: Option<String>,
    forum_id: Option<Uuid>,
    peer_id: Option<Uuid>,
    peer_name: Option<String>,
    peer_avatar_url: Option<String>,
    peer_deleted: Option<bool>,
    in_group: bool,
    group_name: Option<String>,
    content: String,
    reply_to: Option<Uuid>,
    send_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    failure: Option<Failure>,
}

impl Row {
    fn into_scheduled(self, attachments: Vec<Attachment>) -> Scheduled {
        let target = match (self.server_name, self.channel_name) {
            _ if self.in_group => Target::Group {
                name: self.group_name,
            },
            (Some(server_name), Some(channel_name)) => Target::Channel {
                server_id: self.server_id,
                server_name,
                channel_name,
                channel_starter_key: self.channel_starter_key,
                forum_name: self.forum_name,
                forum_id: self.forum_id,
            },
            _ => Target::Dm {
                peer: self.peer_id.map(|id| Author {
                    id,
                    name: self.peer_name.unwrap_or_default(),
                    avatar_url: self.peer_avatar_url,
                    deleted: self.peer_deleted.unwrap_or_default(),
                    bot: false,
                    webhook: false,
                }),
            },
        };
        Scheduled {
            id: self.id,
            channel_id: self.channel_id,
            target,
            content: self.content,
            attachments,
            reply_to: self.reply_to,
            send_at: self.send_at,
            created_at: self.created_at,
            failure: self.failure,
        }
    }
}

/// The scheduled messages of `author_id`, or only `id`, by their time.
/// Without `forums` (a client that does not know them, `crate::knows`;
/// remove in v0.33) none for a post.
pub(crate) async fn load(
    db: &PgPool,
    author_id: Uuid,
    id: Option<Uuid>,
    forums: bool,
) -> Result<Vec<Scheduled>, ApiError> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT s.id, s.channel_id, seen.server_id, \
                COALESCE(seen.server_name, s.server_name) AS server_name, \
                COALESCE(seen.channel_name, s.channel_name) AS channel_name, \
                seen.starter_key AS channel_starter_key, seen.forum_name, \
                seen.forum_id, \
                peer.id AS peer_id, peer.name AS peer_name, peer.avatar_url AS peer_avatar_url, \
                peer.deleted_at IS NOT NULL AS peer_deleted, \
                g.id IS NOT NULL AS in_group, \
                CASE WHEN EXISTS (SELECT 1 FROM channel_members gm \
                                  WHERE gm.channel_id = g.id AND gm.user_id = s.author_id) \
                     THEN NULLIF(g.name, '') END AS group_name, \
                s.content, s.reply_to, s.send_at, s.created_at, s.failure \
         FROM scheduled_messages s \
         LEFT JOIN LATERAL ( \
             SELECT v.id AS server_id, v.name AS server_name, c.name AS channel_name, \
                    c.starter_key, f.name AS forum_name, f.id AS forum_id \
             FROM channels c LEFT JOIN channels f ON f.id = c.parent_id \
             JOIN servers v ON v.id = c.server_id \
             JOIN server_members me ON me.server_id = v.id AND me.user_id = s.author_id \
             WHERE c.id = s.channel_id AND channel_visible_to(c.id, s.author_id) \
         ) seen ON true \
         LEFT JOIN channels g ON g.id = s.channel_id AND g.kind = 'group' \
         LEFT JOIN channel_members m \
             ON s.channel_name IS NULL AND g.id IS NULL \
             AND m.channel_id = s.channel_id AND m.user_id <> s.author_id \
         LEFT JOIN users peer ON peer.id = m.user_id \
         WHERE s.author_id = $1 AND ($2::uuid IS NULL OR s.id = $2) \
           AND ($3 OR seen.forum_name IS NULL) \
         ORDER BY s.send_at, s.created_at, s.id",
    )
    .bind(author_id)
    .bind(id)
    .bind(forums)
    .fetch_all(db)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let mut files = attachments::for_scheduled(db, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let held = files.remove(&row.id).unwrap_or_default();
            row.into_scheduled(held)
        })
        .collect())
}

async fn load_one(db: &PgPool, author_id: Uuid, id: Uuid) -> Result<Scheduled, ApiError> {
    load(db, author_id, Some(id), true)
        .await?
        .pop()
        .ok_or(ApiError::NotFound)
}

#[derive(Debug, Serialize)]
struct ScheduledList {
    messages: Vec<Scheduled>,
    max: i64,
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
) -> Result<Json<ScheduledList>, ApiError> {
    Ok(Json(ScheduledList {
        messages: load(&state.db, user.id, None, knows.forums).await?,
        max: MAX,
    }))
}

/// As [`CreateBody`], without a GIF.
#[derive(Debug, Deserialize)]
struct ScheduleBody {
    channel_id: Uuid,
    send_at: DateTime<Utc>,
    #[serde(default)]
    content: String,
    #[serde(default)]
    attachment_ids: Vec<Uuid>,
    #[serde(default)]
    attachment_descriptions: BTreeMap<Uuid, Option<String>>,
    #[serde(default)]
    attachment_spoilers: BTreeMap<Uuid, bool>,
    #[serde(default)]
    reply_to: Option<Uuid>,
    #[serde(default)]
    reply_mention: Option<bool>,
}

fn check_time(send_at: DateTime<Utc>, now: DateTime<Utc>) -> Result<(), ApiError> {
    let code = if send_at < now + MIN_AHEAD - SLACK {
        "too_soon"
    } else if send_at > now + MAX_AHEAD + SLACK {
        "too_late"
    } else {
        return Ok(());
    };
    Err(ApiError::Validation(FieldErrors::from([("send_at", code)])))
}

/// `POST /api/me/scheduled`: what sending the message now would refuse, its
/// schedule is refused for too, except the limits on how many are sent.
async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<ScheduleBody>,
) -> Result<(StatusCode, Json<Scheduled>), ApiError> {
    check_time(body.send_at, Utc::now())?;
    let channel_id = body.channel_id;
    let access = messaging_channel(&state.db, channel_id, user.id).await?;
    access.require_send()?;
    let message = CreateBody {
        content: body.content,
        attachment_ids: body.attachment_ids,
        attachment_descriptions: body.attachment_descriptions,
        attachment_spoilers: body.attachment_spoilers,
        gif: None,
        poll: None,
        forward_of: None,
        reply_to: body.reply_to,
        reply_mention: body.reply_mention,
        nonce: None,
    };
    let checked = check_draft(&state, &user, channel_id, &access, &message, None).await?;
    let (server_name, channel_name) = match &access {
        MessagingChannel::Server { member, channel } => {
            (Some(&member.server.name), Some(&channel.name))
        }
        MessagingChannel::Dm { .. } | MessagingChannel::Group { .. } => (None, None),
    };

    let mut tx = state.db.begin().await?;
    // Two at once take turns at the limit, and an account deleted meanwhile
    // schedules nothing.
    let alive: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
    )
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?;
    if alive.is_none() {
        return Err(ApiError::Unauthenticated);
    }
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM scheduled_messages WHERE author_id = $1")
            .bind(user.id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MAX {
        return Err(ApiError::ScheduledFull);
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO scheduled_messages \
             (author_id, channel_id, server_name, channel_name, content, reply_to, \
              reply_mention, send_at, next_attempt) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8) RETURNING id",
    )
    .bind(user.id)
    .bind(channel_id)
    .bind(server_name)
    .bind(channel_name)
    .bind(&checked.content)
    .bind(message.reply_to)
    .bind(message.reply_mention.unwrap_or(true))
    .bind(body.send_at)
    .fetch_one(&mut *tx)
    .await?;
    attachments::hold(
        &mut tx,
        id,
        channel_id,
        user.id,
        &checked.attachment_ids,
        &checked.descriptions,
        &message.attachment_spoilers,
    )
    .await?;
    tx.commit().await?;
    info!(scheduled_id = %id, %channel_id, send_at = %body.send_at, "message scheduled");
    changed(&state, user.id).await;
    Ok((
        StatusCode::CREATED,
        Json(load_one(&state.db, user.id, id).await?),
    ))
}

#[derive(Debug, Deserialize)]
struct UpdateBody {
    #[serde(default)]
    content: Option<String>,
    /// A new time also lets a failed message wait again.
    #[serde(default)]
    send_at: Option<DateTime<Utc>>,
}

async fn update(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
    Body(body): Body<UpdateBody>,
) -> Result<Json<Scheduled>, ApiError> {
    if let Some(send_at) = body.send_at {
        check_time(send_at, Utc::now())?;
    }
    let content = match &body.content {
        Some(raw) => {
            let mut errors = FieldErrors::new();
            let content = validate::content_optional(raw, &mut errors);
            validate::finish(errors)?;
            content
        }
        None => None,
    };
    if let Some(content) = &content {
        let files = load_one(&state.db, user.id, id).await?.attachments;
        if content.is_empty() && files.is_empty() {
            return Err(ApiError::Validation(FieldErrors::from([(
                "content", "required",
            )])));
        }
        if !content.is_empty() && files.iter().any(|file| file.voice.is_some()) {
            return Err(voice_stands_alone());
        }
    }
    let updated = sqlx::query(
        "UPDATE scheduled_messages SET \
             content = COALESCE($3, content), \
             send_at = COALESCE($4, send_at), \
             next_attempt = COALESCE($4, next_attempt), \
             state = CASE WHEN $4 IS NULL THEN state ELSE 'scheduled' END, \
             failure = CASE WHEN $4 IS NULL THEN failure END, \
             failed_at = CASE WHEN $4 IS NULL THEN failed_at END \
         WHERE id = $1 AND author_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .bind(&content)
    .bind(body.send_at)
    .execute(&state.db)
    .await?
    .rows_affected();
    if updated == 0 {
        return Err(ApiError::NotFound);
    }
    changed(&state, user.id).await;
    Ok(Json(load_one(&state.db, user.id, id).await?))
}

/// `404` when it was sent or deleted meanwhile, so nobody takes a message
/// that went out for a deleted one.
async fn remove(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<StatusCode, ApiError> {
    let deleted = sqlx::query("DELETE FROM scheduled_messages WHERE id = $1 AND author_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    changed(&state, user.id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/me/scheduled/{id}/send`: sends it at once. When that is
/// refused, the caller gets the reason and the row stays as it was.
async fn send_now(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<(StatusCode, Json<Written>), ApiError> {
    let due = sqlx::query_as::<_, Due>(concat!(
        "SELECT ",
        due_columns!(),
        " FROM scheduled_messages WHERE id = $1 AND author_id = $2"
    ))
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    let written = due.send(&state, user).await?;
    Ok((StatusCode::CREATED, Json(written)))
}

/// Every client of the account loads the list again.
async fn changed(state: &AppState, author_id: Uuid) {
    crate::dms::publish(state, author_id, UserFrame::Scheduled).await;
}

/// A scheduled message on its way out, as it was read.
#[derive(Debug, FromRow)]
pub(crate) struct Due {
    pub(super) id: Uuid,
    author_id: Uuid,
    channel_id: Option<Uuid>,
    content: String,
    reply_to: Option<Uuid>,
    reply_mention: bool,
    send_at: DateTime<Utc>,
    attachment_ids: Vec<Uuid>,
}

impl Due {
    /// Locks the row in the transaction that sends it. `404` when it was
    /// sent, deleted or changed since it was read.
    pub(super) async fn claim(&self, tx: &mut PgConnection) -> Result<(), ApiError> {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM scheduled_messages \
             WHERE id = $1 AND content = $2 AND send_at = $3 FOR UPDATE",
        )
        .bind(self.id)
        .bind(&self.content)
        .bind(self.send_at)
        .fetch_optional(&mut *tx)
        .await?
        .map(|_| ())
        .ok_or(ApiError::NotFound)
    }

    /// After [`Self::claim`], once its files belong to the message.
    pub(super) async fn remove(&self, tx: &mut PgConnection) -> Result<(), ApiError> {
        sqlx::query("DELETE FROM scheduled_messages WHERE id = $1")
            .bind(self.id)
            .execute(&mut *tx)
            .await?;
        Ok(())
    }

    async fn send(&self, state: &AppState, author: User) -> Result<Written, ApiError> {
        limits::message(state, author.id)?;
        let channel_id = self.channel_id.ok_or(ApiError::NotFound)?;
        let access = messaging_channel(&state.db, channel_id, author.id).await?;
        access.require_send()?;
        let own_host = state
            .public_url
            .as_ref()
            .and_then(|url| url.host_str())
            .map(str::to_owned);
        let body = CreateBody {
            content: self.content.clone(),
            attachment_ids: self.attachment_ids.clone(),
            attachment_descriptions: BTreeMap::new(),
            attachment_spoilers: BTreeMap::new(),
            gif: None,
            poll: None,
            forward_of: None,
            reply_to: self.reply_to,
            reply_mention: Some(self.reply_mention),
            nonce: None,
        };
        let written = send_message(
            state.clone(),
            author,
            channel_id,
            access,
            own_host,
            body,
            Sending::Scheduled(self),
        )
        .await?;
        info!(scheduled_id = %self.id, message_id = %written.message.id, "scheduled message sent");
        changed(state, self.author_id).await;
        Ok(written)
    }

    /// The worker's attempt: as [`Self::send`] for an account that could
    /// sign in now, unless it is too late for it.
    async fn attempt(&self, state: &AppState) -> Result<(), Verdict> {
        if Utc::now() > self.send_at + TimeDelta::hours(LATE_HOURS) {
            return Err(Verdict::Fail(Failure::TooLate));
        }
        let sent = async {
            if let Some(refusal) = user::refusal(&state.db, self.author_id, None, false).await? {
                return Err(refusal);
            }
            let author = user::by_id(&state.db, self.author_id)
                .await?
                .ok_or(ApiError::Unauthenticated)?;
            self.send(state, author).await
        };
        match sent.await {
            Ok(_) => Ok(()),
            Err(err) => {
                if let ApiError::Internal(cause) = &err {
                    warn!(scheduled_id = %self.id, %cause, "scheduled message not sent, will retry");
                }
                Err(verdict(&err))
            }
        }
    }

    /// Records the end of an attempt that did not send, unless the row was
    /// sent, deleted or changed meanwhile.
    async fn settle(&self, state: &AppState, verdict: Verdict) -> Result<(), ApiError> {
        let (failure, retry_secs) = match verdict {
            Verdict::Fail(failure) => (Some(failure), 0.0),
            Verdict::RetryIn(secs) => (None, secs as f64),
        };
        let failed = sqlx::query(
            "UPDATE scheduled_messages SET \
                 state = CASE WHEN $4::text IS NULL THEN state ELSE 'failed' END, \
                 failure = $4, \
                 failed_at = CASE WHEN $4::text IS NOT NULL THEN now() END, \
                 next_attempt = now() + make_interval(secs => $5) \
             WHERE id = $1 AND content = $2 AND send_at = $3 AND state = 'scheduled'",
        )
        .bind(self.id)
        .bind(&self.content)
        .bind(self.send_at)
        .bind(failure)
        .bind(retry_secs)
        .execute(&state.db)
        .await?
        .rows_affected()
            > 0;
        if let (true, Some(failure)) = (failed, failure) {
            info!(scheduled_id = %self.id, ?failure, "scheduled message failed");
            changed(state, self.author_id).await;
        }
        Ok(())
    }
}

pub fn start(state: AppState) {
    let Some(every) = state.workers.scheduled_messages else {
        return;
    };
    if state.scheduled_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match send_due(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::ScheduledMessages),
                Err(err) => warn!(error = ?err, "scheduled messages pass failed"),
            }
        }
    });
}

/// One pass: sends up to [`PASS`] due messages, the earliest first and one
/// after another, so those for the same minute keep their order, and
/// deletes failed ones past [`FAILED_KEPT_DAYS`].
pub async fn send_due(state: &AppState) -> Result<(), ApiError> {
    let due = sqlx::query_as::<_, Due>(concat!(
        "SELECT ",
        due_columns!(),
        " FROM scheduled_messages WHERE state = 'scheduled' AND next_attempt <= now() \
          ORDER BY next_attempt, created_at, id LIMIT $1"
    ))
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    for due in due {
        if let Err(verdict) = due.attempt(state).await {
            due.settle(state, verdict).await?;
        }
    }
    sqlx::query(
        "DELETE FROM scheduled_messages \
         WHERE state = 'failed' AND failed_at < now() - make_interval(days => $1)",
    )
    .bind(FAILED_KEPT_DAYS)
    .execute(&state.db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_a_minute_to_thirty_days_ahead() {
        let now = Utc::now();
        let code = |ahead: TimeDelta| match check_time(now + ahead, now) {
            Ok(()) => None,
            Err(ApiError::Validation(fields)) => fields.get("send_at").copied(),
            Err(other) => panic!("{other:?}"),
        };
        assert_eq!(code(TimeDelta::zero()), Some("too_soon"));
        assert_eq!(code(TimeDelta::minutes(-5)), Some("too_soon"));
        assert_eq!(code(TimeDelta::minutes(1)), None);
        assert_eq!(code(TimeDelta::days(30)), None);
        assert_eq!(code(TimeDelta::days(31)), Some("too_late"));
    }

    #[test]
    fn faults_and_limits_are_tried_again_and_refusals_are_not() {
        let field = |name, code| ApiError::Validation(FieldErrors::from([(name, code)]));
        for (err, expected) in [
            (
                ApiError::RateLimited { retry_after: 12 },
                Verdict::RetryIn(12),
            ),
            (
                ApiError::Internal("store".into()),
                Verdict::RetryIn(RETRY_SECS),
            ),
            (ApiError::NotFound, Verdict::Fail(Failure::NoAccess)),
            (
                ApiError::TimedOut { until: Utc::now() },
                Verdict::Fail(Failure::NoPermission),
            ),
            (
                ApiError::RulesNotAccepted,
                Verdict::Fail(Failure::NoPermission),
            ),
            (
                field("attachment_ids.0", "mismatch"),
                Verdict::Fail(Failure::Files),
            ),
            (
                field("attachment_ids", "request_text_only"),
                Verdict::Fail(Failure::MessageRequest),
            ),
            (
                ApiError::TooManyMentions { limit: 5 },
                Verdict::Fail(Failure::Rejected),
            ),
        ] {
            assert_eq!(verdict(&err), expected, "{err:?}");
        }
    }
}
