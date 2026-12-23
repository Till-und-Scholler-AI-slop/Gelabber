//! Flagging a message to the server's moderators (GEL-136).
//! `POST /api/messages/{id}/flags` is for whoever reads a message in a
//! server channel; `GET /api/servers/{id}/flags` and
//! `POST /api/flags/{id}/done` are for the server's flag moderators: the
//! owner and every member holding `moderate_members` or `manage_messages`
//! ([`Permissions::FLAG_MODERATION`]).
//!
//! Flags share the reasons, the checks and the `report` rate limit with
//! reports, and keep the same snapshot as a message report
//! ([`reports::message_snapshot`]), which outlives edits and the deletion.
//! Only the server's moderators see them, never the operator, and each
//! moderator only the flags of channels they can see (the SQL function
//! `flag_visible_to`). The reporter is named to moderators only, and not to
//! a moderator who wrote the flagged message. Every new flag and every flag
//! marked done sends the open count to the moderators who see it (`fl`);
//! marking one done also tells its reporter (`rh`, [`report_notices`]).

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{debug, info};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::gateway::protocol::UserFrame;
use crate::json::Body;
use crate::messages::{self, MessagingChannel};
use crate::operator::report_notices::{self, ClosedBy};
use crate::operator::reports::{self, CreateBody, Filed, Person};
use crate::path::Id;
use crate::servers::access;
use crate::servers::membership::{self, Membership};
use crate::servers::permissions::Permissions;
use crate::state::AppState;

/// The most open flags `GET /api/servers/{id}/flags` returns, oldest first.
const LISTED: i64 = 100;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/messages/{id}/flags", post(flag))
        .route("/api/servers/{id}/flags", get(list))
        .route("/api/flags/{id}/done", post(done))
}

/// `message_flags.status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
enum Status {
    /// Listed for the moderators and counted in `fl`.
    Open,
    /// A moderator marked it done.
    Done,
}

/// Whether `member` handles the server's flags.
fn moderates_flags(member: &Membership) -> bool {
    member
        .permissions()
        .intersects(Permissions::FLAG_MODERATION)
}

/// A flag to file; `reason` and `details` are checked.
struct NewFlag {
    server_id: Uuid,
    channel_id: Uuid,
    message_id: Uuid,
    reporter_id: Uuid,
    reason: &'static str,
    details: String,
    snapshot: serde_json::Value,
}

/// `POST /api/messages/{id}/flags`: `201` with a new flag, `200` with the
/// caller's open flag on the message. A message the caller may not read,
/// and any DM message, is `404`; their own message `422 target: self`.
async fn flag(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<Filed>), ApiError> {
    let (access, message) = messages::message_for(&state.db, message_id, user.id).await?;
    // A DM has nobody to moderate it.
    let MessagingChannel::Server { member, .. } = &access else {
        return Err(ApiError::NotFound);
    };
    let server_id = member.server.id;
    reports::rate_limit(&state, user.id)?;
    if message.author.id == user.id {
        return Err(reports::reported_self());
    }
    let (reason, details) = reports::checked(
        body.reason.as_deref().unwrap_or_default(),
        body.details.as_deref(),
    )?;
    let channel_id = message.channel_id;
    let snapshot = reports::message_snapshot(&state, &access, message).await?;
    let mut conn = state.db.acquire().await?;
    let (filed, created) = file(
        &mut conn,
        NewFlag {
            server_id,
            channel_id,
            message_id,
            reporter_id: user.id,
            reason,
            details,
            snapshot,
        },
    )
    .await?;
    drop(conn);
    if !created {
        return Ok((StatusCode::OK, Json(filed)));
    }
    info!(flag_id = %filed.id, %server_id, %message_id, "message flagged");
    publish_count(&state, server_id, channel_id).await;
    Ok((StatusCode::CREATED, Json(filed)))
}

/// Files `flag`. Returns it and whether it is new: when the reporter
/// already has an open flag on the message, that one comes back unchanged.
async fn file(conn: &mut PgConnection, flag: NewFlag) -> Result<(Filed, bool), ApiError> {
    // The open flag may be marked done between the insert and the read;
    // then the next insert goes through.
    for _ in 0..3 {
        let inserted: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
            "INSERT INTO message_flags \
                 (server_id, channel_id, message_id, reporter_id, reason, details, snapshot) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (message_id, reporter_id) WHERE status = 'open' DO NOTHING \
             RETURNING id, created_at",
        )
        .bind(flag.server_id)
        .bind(flag.channel_id)
        .bind(flag.message_id)
        .bind(flag.reporter_id)
        .bind(flag.reason)
        .bind(&flag.details)
        .bind(&flag.snapshot)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|err| match &err {
            // The server or the reporter's account went meanwhile.
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23503") => {
                ApiError::NotFound
            }
            _ => err.into(),
        })?;
        if let Some((id, created_at)) = inserted {
            return Ok((Filed { id, created_at }, true));
        }
        let open: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
            "SELECT id, created_at FROM message_flags \
             WHERE message_id = $1 AND reporter_id = $2 AND status = $3",
        )
        .bind(flag.message_id)
        .bind(flag.reporter_id)
        .bind(Status::Open)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some((id, created_at)) = open {
            return Ok((Filed { id, created_at }, false));
        }
    }
    Err(ApiError::Internal(
        "flag: the open flag kept changing".to_owned(),
    ))
}

/// One open flag as the moderators see it.
#[derive(Debug, Serialize)]
pub struct Flag {
    pub id: Uuid,
    pub message_id: Uuid,
    pub channel_id: Uuid,
    /// `null` once the reporter's account is gone, and for a moderator
    /// who wrote the flagged message.
    pub reporter: Option<Person>,
    pub reason: String,
    pub details: String,
    pub created_at: DateTime<Utc>,
    /// Whether the message is still there to go to.
    pub message_exists: bool,
    /// What the reporter read: a message report's snapshot.
    pub snapshot: serde_json::Value,
}

#[derive(Debug, FromRow)]
struct FlagRow {
    id: Uuid,
    message_id: Uuid,
    channel_id: Uuid,
    reporter_id: Option<Uuid>,
    reporter_name: Option<String>,
    reason: String,
    details: String,
    created_at: DateTime<Utc>,
    message_exists: bool,
    /// The caller wrote the flagged message.
    about_caller: bool,
    snapshot: serde_json::Value,
}

impl From<FlagRow> for Flag {
    fn from(row: FlagRow) -> Self {
        let reporter = match (row.about_caller, row.reporter_id, row.reporter_name) {
            (false, Some(id), Some(name)) => Some(Person { id, name }),
            _ => None,
        };
        Self {
            id: row.id,
            message_id: row.message_id,
            channel_id: row.channel_id,
            reporter,
            reason: row.reason,
            details: row.details,
            created_at: row.created_at,
            message_exists: row.message_exists,
            snapshot: row.snapshot,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct FlagPage {
    /// Every open flag of the server, also past the listed ones.
    pub total: i64,
    pub flags: Vec<Flag>,
}

/// `GET /api/servers/{id}/flags`: the open flags the caller sees, oldest
/// first, at most [`LISTED`]. `403` for a member who is no flag moderator,
/// `404` for anyone else.
///
/// A client that does not know forums gets the flags in posts neither here
/// nor in `total`; the count of `fl` has them (`crate::knows`, remove in
/// v0.33).
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    knows: crate::knows::Knows,
) -> Result<Json<FlagPage>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    if !moderates_flags(&member) {
        return Err(ApiError::Forbidden(
            "You need the moderate_members or manage_messages permission.",
        ));
    }
    let total = open_count(&state.db, server_id, user.id, knows).await?;
    let rows: Vec<FlagRow> = sqlx::query_as(
        "SELECT f.id, f.message_id, f.channel_id, f.reporter_id, u.name AS reporter_name, \
             f.reason, f.details, f.created_at, \
             EXISTS (SELECT 1 FROM messages m WHERE m.id = f.message_id) AS message_exists, \
             COALESCE(f.snapshot->'author'->>'id' = $3::text, false) AS about_caller, \
             f.snapshot \
         FROM message_flags f LEFT JOIN users u ON u.id = f.reporter_id \
         WHERE f.server_id = $1 AND f.status = $2 \
           AND flag_visible_to(f.channel_id, f.server_id, $3) \
           AND ($5 OR NOT EXISTS (SELECT 1 FROM posts p WHERE p.channel_id = f.channel_id)) \
         ORDER BY f.created_at, f.id LIMIT $4",
    )
    .bind(server_id)
    .bind(Status::Open)
    .bind(user.id)
    .bind(LISTED)
    .bind(knows.forums)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(FlagPage {
        total,
        flags: rows.into_iter().map(Flag::from).collect(),
    }))
}

/// `POST /api/flags/{id}/done`: a flag moderator of the flag's server marks
/// it done, `204`. A flag done already stays as it is and tells nobody
/// again. An unknown flag, or one the caller may not handle or see, is
/// `404`.
async fn done(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(flag_id): Id,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    let (server_id, channel_id, status, reporter_id, author_name, visible): (
        Uuid,
        Uuid,
        Status,
        Option<Uuid>,
        Option<String>,
        bool,
    ) = sqlx::query_as(
        "SELECT server_id, channel_id, status, reporter_id, snapshot->'author'->>'name', \
             flag_visible_to(channel_id, server_id, $2) \
             FROM message_flags WHERE id = $1 FOR UPDATE",
    )
    .bind(flag_id)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    if !visible || !moderates_flags(&member) {
        return Err(ApiError::NotFound);
    }
    if status == Status::Done {
        return Ok(StatusCode::NO_CONTENT);
    }
    sqlx::query(
        "UPDATE message_flags SET status = $2, handled_by = $3, handled_at = now() \
         WHERE id = $1",
    )
    .bind(flag_id)
    .bind(Status::Done)
    .bind(user.id)
    .execute(&mut *tx)
    .await?;
    let notice = match reporter_id {
        Some(reporter) => Some(
            report_notices::for_flag(
                &mut tx,
                reporter,
                author_name.as_deref().unwrap_or_default(),
            )
            .await?,
        ),
        None => None,
    };
    tx.commit().await?;
    info!(%flag_id, %server_id, by = %user.id, "flag done");
    report_notices::announce(&state, notice.into_iter().collect(), ClosedBy::Moderator).await;
    publish_count(&state, server_id, channel_id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The open flags of the server that `user` sees.
async fn open_count(
    db: &PgPool,
    server_id: Uuid,
    user: Uuid,
    knows: crate::knows::Knows,
) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM message_flags \
         WHERE server_id = $1 AND status = $2 AND flag_visible_to(channel_id, server_id, $3) \
           AND ($4 OR NOT EXISTS (SELECT 1 FROM posts p \
                                   WHERE p.channel_id = message_flags.channel_id))",
    )
    .bind(server_id)
    .bind(Status::Open)
    .bind(user)
    .bind(knows.forums)
    .fetch_one(db)
    .await?)
}

/// After the commit: to every flag moderator who sees the flags of
/// `channel_id`, the open count they see (`fl`). Best effort; a client
/// catches up on its next read.
async fn publish_count(state: &AppState, server_id: Uuid, channel_id: Uuid) {
    let found = async {
        let holders = access::holders(&state.db, server_id, Permissions::FLAG_MODERATION).await?;
        let counts: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT h.id, (SELECT count(*) FROM message_flags f \
                            WHERE f.server_id = $1 AND f.status = $2 \
                              AND flag_visible_to(f.channel_id, f.server_id, h.id)) \
             FROM unnest($3::uuid[]) AS h(id) \
             WHERE flag_visible_to($4, $1, h.id)",
        )
        .bind(server_id)
        .bind(Status::Open)
        .bind(&holders)
        .bind(channel_id)
        .fetch_all(&state.db)
        .await?;
        Ok::<_, ApiError>(counts)
    }
    .await;
    let counts = match found {
        Ok(counts) => counts,
        Err(error) => {
            debug!(error = error.code(), %server_id, "flag count not announced");
            return;
        }
    };
    for (holder, n) in counts {
        let frame = UserFrame::Flags { s: server_id, n };
        if let Err(error) = state.gateway.publish_user(holder, &frame).await {
            debug!(error = error.code(), %server_id, "flag count not announced");
        }
    }
}
