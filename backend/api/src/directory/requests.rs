//! `/api/servers/{id}/join-requests`: the queue of requests to join. The
//! owner and members holding `moderate_members` read it, accept and decline.
//! It keeps working while the directory is off and whatever the listing
//! says: requests come through invite links, too (GEL-153), and pending ones
//! can still be answered.
//!
//! After every change to a server's pending requests, everyone who answers
//! them hears the new count (`jq`), and so does each of their sockets when it
//! opens ([`open_counts`]); an accepted person hears `jn`, a declined one
//! `jd` ([`own::declined`]).
//!
//! **New requests** are announced to them (GEL-146), in the app (`jq.w`) and
//! as a push ([`crate::push::join_requests`]): the first at once by name,
//! those of the [`NOTICE_WINDOW`] after it together, counted, when the window
//! ends. `server_join_requests.announced` is what a notice already told, and
//! `server_join_notices.sent_at` when the server's last one went out.
//! [`claim`] moves both in one transaction, so any API process may send.
//!
//! **Decided requests** stay in `server_join_decisions` for [`HISTORY_DAYS`]:
//! who asked, the decision, who decided and when, never the text. A declined
//! request loses its text and its link, too, and its row, which is the
//! cooldown, goes with the history.

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{debug, info, warn};
use uuid::Uuid;

use super::{PENDING_PER_SERVER, own};
use crate::auth::session::CurrentUser;
use crate::auth::validate::finish;
use crate::error::{ApiError, FieldErrors};
use crate::friends::Person;
use crate::gateway::protocol::{JoinRequestNotice, UserFrame};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::servers;
use crate::servers::access;
use crate::servers::audit;
use crate::servers::invite;
use crate::servers::joins::{self, Inviter, JoinedVia};
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::servers::safety::Safety;
use crate::state::{AppState, Worker};

/// How long a decided request stays in the history.
pub const HISTORY_DAYS: i32 = 30;
/// Entries per page of the history.
pub const HISTORY_PAGE: i64 = 50;
/// At most one notice of new requests per server in this long.
pub const NOTICE_WINDOW: Duration = Duration::from_secs(5 * 60);
/// How often the worker looks for notices whose window ended and for
/// history past its end.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(30);

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/servers/{id}/join-requests", get(list))
        .route(
            "/api/servers/{id}/join-requests/{user_id}/accept",
            post(accept),
        )
        .route(
            "/api/servers/{id}/join-requests/{user_id}/decline",
            post(decline),
        )
        .route(
            "/api/servers/{id}/join-requests/decline-all",
            post(decline_all),
        )
        .route("/api/servers/{id}/join-requests/history", get(history))
}

/// One pending request, as the queue shows it.
#[derive(Debug, Serialize)]
pub struct JoinRequest {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub message: String,
    pub created_at: DateTime<Utc>,
    /// The link it came through (GEL-153); `None` from the directory.
    pub invite: Option<RequestInvite>,
}

/// `by` is `None` once the inviter deleted their account.
#[derive(Debug, Serialize)]
pub struct RequestInvite {
    pub code: String,
    pub by: Option<Inviter>,
}

#[derive(FromRow)]
struct PendingRow {
    user_id: Uuid,
    name: String,
    avatar_url: Option<String>,
    message: String,
    created_at: DateTime<Utc>,
    invite_code: Option<String>,
    inviter_id: Option<Uuid>,
    inviter_name: Option<String>,
}

impl From<PendingRow> for JoinRequest {
    fn from(row: PendingRow) -> Self {
        let by = row
            .inviter_id
            .zip(row.inviter_name)
            .map(|(id, name)| Inviter { id, name });
        Self {
            user_id: row.user_id,
            name: row.name,
            avatar_url: row.avatar_url,
            message: row.message,
            created_at: row.created_at,
            invite: row.invite_code.map(|code| RequestInvite { code, by }),
        }
    }
}

/// `GET /api/servers/{id}/join-requests`: the pending requests, oldest
/// first. At most [`super::PENDING_PER_SERVER`], so no paging.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<JoinRequest>>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let rows: Vec<PendingRow> = sqlx::query_as(
        "SELECT r.user_id, u.name, u.avatar_url, r.message, r.created_at, r.invite_code, \
                i.id AS inviter_id, i.name AS inviter_name \
         FROM server_join_requests r JOIN users u ON u.id = r.user_id \
         LEFT JOIN users i ON i.id = r.invited_by AND i.deleted_at IS NULL \
         WHERE r.server_id = $1 AND r.status = 'pending' \
         ORDER BY r.created_at, r.user_id",
    )
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows.into_iter().map(JoinRequest::from).collect()))
}

/// `POST /api/servers/{id}/join-requests/{user_id}/accept`: the requester
/// becomes a member. One who asked through an invite link joins as through
/// it: the link counts as used and gives its roles, unless it was revoked. A
/// banned requester's request goes and answers `404`; one who is a member
/// already only loses the request. An account under deletion answers `404`
/// like a request that is gone.
async fn accept(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, requester): Ids,
) -> Result<StatusCode, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    // An account under deletion has no requests left; one that is being
    // deleted right now is waited for (`servers::account_alive`). Before the
    // request's row lock, in the order the deletion takes them.
    if !servers::account_alive(&mut tx, requester).await? {
        return Err(ApiError::NotFound);
    }

    let pending: Option<(Option<String>, Option<Uuid>)> = sqlx::query_as(
        "SELECT invite_code, invited_by FROM server_join_requests \
         WHERE server_id = $1 AND user_id = $2 AND status = 'pending' FOR UPDATE",
    )
    .bind(server_id)
    .bind(requester)
    .fetch_optional(&mut *tx)
    .await?;
    let via = match pending {
        None => return Err(ApiError::NotFound),
        Some((Some(code), created_by)) => JoinedVia::Invite { code, created_by },
        Some((None, _)) => JoinedVia::Request,
    };
    // The request stays pending, to be accepted once joins resume.
    Safety::load(&mut *tx, server_id).await?.allow_join()?;
    drop_requests(&mut tx, server_id, &[requester]).await?;

    let (banned, already): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM server_bans WHERE server_id = $1 AND user_id = $2), \
                EXISTS (SELECT 1 FROM server_members WHERE server_id = $1 AND user_id = $2)",
    )
    .bind(server_id)
    .bind(requester)
    .fetch_one(&mut *tx)
    .await?;
    // A ban deletes the request itself; this is the race with one.
    let joined = !banned && !already;
    if joined {
        joins::insert_member(&mut tx, server_id, requester, &via).await?;
        if let JoinedVia::Invite { code, .. } = &via {
            invite::redeem(&mut tx, code, requester).await?;
        }
        sqlx::query(
            "INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by) \
             VALUES ($1, $2, 'accepted', $3)",
        )
        .bind(server_id)
        .bind(requester)
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;

    if joined {
        info!(server_id = %server_id, user_id = %requester, by = %user.id, "join request accepted");
        servers::publish_joined(&state, server_id, requester).await;
        if let Err(error) = state
            .gateway
            .publish_user(requester, &UserFrame::Joined { s: server_id })
            .await
        {
            debug!(error = error.code(), "join not announced");
        }
    }
    publish_queue(&state, server_id).await;
    if banned {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/servers/{id}/join-requests/{user_id}/decline`: the request
/// stays as declined, which starts the requester's cooldown.
async fn decline(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, requester): Ids,
) -> Result<StatusCode, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let declined = decline_pending(&state.db, server_id, &[requester], user.id).await?;
    if declined.is_empty() {
        return Err(ApiError::NotFound);
    }
    info!(server_id = %server_id, user_id = %requester, by = %user.id, "join request declined");
    publish_queue(&state, server_id).await;
    own::declined(&state, server_id, &declined).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Declines those of `requesters` whose request is pending and keeps the
/// decisions; who they were.
async fn decline_pending(
    db: &PgPool,
    server_id: Uuid,
    requesters: &[Uuid],
    by: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "WITH declined AS ( \
             UPDATE server_join_requests \
             SET status = 'declined', message = '', invite_code = NULL, invited_by = NULL, \
                 decided_at = now(), decided_by = $3 \
             WHERE server_id = $1 AND user_id = ANY($2) AND status = 'pending' \
             RETURNING server_id, user_id, decided_by, decided_at) \
         INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by, decided_at) \
         SELECT server_id, user_id, 'declined', decided_by, decided_at FROM declined \
         RETURNING user_id",
    )
    .bind(server_id)
    .bind(requesters)
    .bind(by)
    .fetch_all(db)
    .await?)
}

#[derive(Debug, Deserialize)]
struct DeclineAllBody {
    #[serde(default)]
    user_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
struct DeclinedAll {
    declined: usize,
}

/// `POST /api/servers/{id}/join-requests/decline-all`: declines the requests
/// of `user_ids`, the ones the caller had on screen, so a request that came
/// in since stays. One that was answered or withdrawn meanwhile is skipped.
async fn decline_all(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<DeclineAllBody>,
) -> Result<Json<DeclinedAll>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let mut errors = FieldErrors::new();
    if body.user_ids.is_empty() {
        errors.insert("user_ids", "required");
    } else if body.user_ids.len() as i64 > PENDING_PER_SERVER {
        errors.insert("user_ids", "too_many");
    }
    finish(errors)?;
    let declined = decline_pending(&state.db, server_id, &body.user_ids, user.id).await?;
    if !declined.is_empty() {
        info!(server_id = %server_id, by = %user.id, declined = declined.len(), "join requests declined");
        publish_queue(&state, server_id).await;
        own::declined(&state, server_id, &declined).await;
    }
    Ok(Json(DeclinedAll {
        declined: declined.len(),
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Decision {
    Accepted,
    Declined,
}

/// One decided request. `by` is `null` once that account was deleted.
#[derive(Debug, Serialize)]
pub struct Decided {
    pub id: i64,
    pub user: audit::Person,
    pub decision: Decision,
    pub by: Option<audit::Person>,
    pub decided_at: DateTime<Utc>,
}

/// A page, newest first. `next` is the `before` of the following page,
/// `null` on the last.
#[derive(Debug, Serialize)]
pub struct HistoryPage {
    pub entries: Vec<Decided>,
    pub next: Option<i64>,
}

#[derive(FromRow)]
struct DecidedRow {
    id: i64,
    user_id: Uuid,
    user_name: String,
    user_avatar: Option<String>,
    decision: Decision,
    by_id: Option<Uuid>,
    by_name: Option<String>,
    by_avatar: Option<String>,
    decided_at: DateTime<Utc>,
}

impl From<DecidedRow> for Decided {
    fn from(row: DecidedRow) -> Self {
        Self {
            id: row.id,
            user: audit::Person {
                id: row.user_id,
                name: row.user_name,
                avatar_url: row.user_avatar,
            },
            decision: row.decision,
            by: row.by_id.zip(row.by_name).map(|(id, name)| audit::Person {
                id,
                name,
                avatar_url: row.by_avatar,
            }),
            decided_at: row.decided_at,
        }
    }
}

#[derive(Debug, Deserialize)]
struct HistoryParams {
    // A string, so that a bad value is a field error, not axum's plain 400.
    before: Option<String>,
}

/// `GET /api/servers/{id}/join-requests/history?before=`: the requests
/// decided in the last [`HISTORY_DAYS`], newest first, [`HISTORY_PAGE`] at a
/// time. A person who deleted their account is not in it.
async fn history(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<HistoryParams>,
) -> Result<Json<HistoryPage>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let mut errors = FieldErrors::new();
    let before = params.before.as_deref().and_then(|raw| {
        let parsed = raw.parse::<i64>().ok().filter(|id| *id > 0);
        if parsed.is_none() {
            errors.insert("before", "invalid");
        }
        parsed
    });
    finish(errors)?;
    // One row past the page tells whether another page follows.
    let rows: Vec<DecidedRow> = sqlx::query_as(
        "SELECT d.id, u.id AS user_id, u.name AS user_name, u.avatar_url AS user_avatar, \
                d.decision, b.id AS by_id, b.name AS by_name, b.avatar_url AS by_avatar, \
                d.decided_at \
         FROM server_join_decisions d \
         JOIN users u ON u.id = d.user_id AND u.deleted_at IS NULL \
         LEFT JOIN users b ON b.id = d.decided_by AND b.deleted_at IS NULL \
         WHERE d.server_id = $1 AND d.decided_at > now() - make_interval(days => $2) \
           AND ($3::bigint IS NULL OR d.id < $3) \
         ORDER BY d.id DESC LIMIT $4",
    )
    .bind(server_id)
    .bind(HISTORY_DAYS)
    .bind(before)
    .bind(HISTORY_PAGE + 1)
    .fetch_all(&state.db)
    .await?;
    let mut entries: Vec<Decided> = rows.into_iter().map(Decided::from).collect();
    let next = if entries.len() as i64 > HISTORY_PAGE {
        entries.truncate(HISTORY_PAGE as usize);
        entries.last().map(|entry| entry.id)
    } else {
        None
    };
    Ok(Json(HistoryPage { entries, next }))
}

/// Deletes the requests of `users` for the server, who joined or were
/// banned: true when one was pending. The caller sends [`publish_queue`]
/// after its commit then.
pub(crate) async fn drop_requests(
    tx: &mut PgConnection,
    server_id: Uuid,
    users: &[Uuid],
) -> Result<bool, ApiError> {
    let pending: Vec<bool> = sqlx::query_scalar(
        "DELETE FROM server_join_requests WHERE server_id = $1 AND user_id = ANY($2) \
         RETURNING status = 'pending'",
    )
    .bind(server_id)
    .bind(users)
    .fetch_all(tx)
    .await?;
    Ok(pending.contains(&true))
}

/// The pending count of every server whose requests `user_id` answers, 0
/// included, so that a reconnect corrects what the client still shows.
pub(crate) async fn open_counts(db: &PgPool, user_id: Uuid) -> Result<Vec<(Uuid, i64)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT m.server_id, (SELECT count(*) FROM server_join_requests r \
                              WHERE r.server_id = m.server_id AND r.status = 'pending') \
         FROM server_members m JOIN servers s ON s.id = m.server_id \
         WHERE m.user_id = $1 AND s.blocked_at IS NULL \
           AND (s.owner_id = $1 OR server_member_bits(m.server_id, $1) & $2 <> 0) \
         ORDER BY m.server_id",
    )
    .bind(user_id)
    .bind(Permission::ModerateMembers as i32)
    .fetch_all(db)
    .await?)
}

/// After the commit: the server's pending count to everyone who answers
/// its requests (`jq`), 0 included. Also after a change of who that is: a
/// client keeps its last count while its account may not answer. Best
/// effort; a client catches up on its next read.
pub(crate) async fn publish_queue(state: &AppState, server_id: Uuid) {
    tell(state, server_id, None).await;
}

/// [`publish_queue`] to `user_id` alone, who just joined, if they answer the
/// server's requests: by a role of their invite or the base role.
pub(crate) async fn tell_joined(state: &AppState, server_id: Uuid, user_id: Uuid) {
    let told = async {
        let counts = open_counts(&state.db, user_id).await?;
        let Some((s, n)) = counts.into_iter().find(|(s, _)| *s == server_id) else {
            return Ok(());
        };
        let frame = UserFrame::JoinRequests { s, n, w: None };
        state.gateway.publish_user(user_id, &frame).await
    };
    if let Err(error) = told.await {
        debug!(error = error.code(), %server_id, "join queue count not announced");
    }
}

/// After a new request, and when a notice window ended: the count, with the
/// notice that is due by now.
pub(super) async fn arrived(state: &AppState, server_id: Uuid) {
    let news = claim(&state.db, server_id).await.unwrap_or_else(|error| {
        warn!(error = error.code(), %server_id, "new join requests not claimed");
        None
    });
    tell(state, server_id, news).await;
}

async fn pending(db: &PgPool, server_id: Uuid) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM server_join_requests WHERE server_id = $1 AND status = 'pending'",
    )
    .bind(server_id)
    .fetch_one(db)
    .await?)
}

/// The notice the server's new requests are due now, or `None`: there are
/// none, or the last one is not [`NOTICE_WINDOW`] ago. Only one caller gets
/// it: the row of `server_join_notices` serialises them.
async fn claim(db: &PgPool, server_id: Uuid) -> Result<Option<JoinRequestNotice>, ApiError> {
    let mut tx = db.begin().await?;
    let due = sqlx::query(
        "INSERT INTO server_join_notices AS n (server_id, sent_at) VALUES ($1, now()) \
         ON CONFLICT (server_id) DO UPDATE SET sent_at = now() \
             WHERE n.sent_at <= now() - make_interval(secs => $2)",
    )
    .bind(server_id)
    .bind(NOTICE_WINDOW.as_secs_f64())
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if due == 0 {
        return Ok(None);
    }
    let mut new: Vec<Person> = sqlx::query_as(
        "WITH new AS ( \
             UPDATE server_join_requests SET announced = true \
             WHERE server_id = $1 AND status = 'pending' AND NOT announced \
             RETURNING user_id) \
         SELECT u.id, u.name, u.username, u.avatar_url, u.name_font, u.name_color \
         FROM new JOIN users u ON u.id = new.user_id",
    )
    .bind(server_id)
    .fetch_all(&mut *tx)
    .await?;
    if new.is_empty() {
        // Rolled back: nothing was said, so no window begins.
        return Ok(None);
    }
    tx.commit().await?;
    let n = new.len() as i64;
    Ok(Some(JoinRequestNotice {
        n,
        u: new.pop().filter(|_| n == 1),
    }))
}

/// The count to everyone who answers the server's requests, and `news` with
/// it and as a push to all of them who do not block the person it names.
async fn tell(state: &AppState, server_id: Uuid, news: Option<JoinRequestNotice>) {
    let found = async {
        let n = pending(&state.db, server_id).await?;
        let holders = access::holders(&state.db, server_id, Permission::ModerateMembers).await?;
        let blockers: HashSet<Uuid> = match news.as_ref().and_then(|news| news.u.as_ref()) {
            Some(person) => sqlx::query_scalar(
                "SELECT blocker_id FROM user_blocks WHERE blocked_id = $1 AND blocker_id = ANY($2)",
            )
            .bind(person.id)
            .bind(&holders)
            .fetch_all(&state.db)
            .await?
            .into_iter()
            .collect(),
            None => HashSet::new(),
        };
        Ok::<_, ApiError>((n, holders, blockers))
    }
    .await;
    let (n, holders, blockers) = match found {
        Ok(found) => found,
        Err(error) => {
            debug!(error = error.code(), %server_id, "join queue count not announced");
            return;
        }
    };
    let count = |w| UserFrame::JoinRequests { s: server_id, n, w };
    let (with_news, without) = (count(news.clone()), count(None));
    let frames = holders.iter().map(|holder| {
        let blocks = blockers.contains(holder);
        (*holder, if blocks { &without } else { &with_news })
    });
    for (_, error) in state.gateway.publish_users(frames).await {
        debug!(error = error.code(), %server_id, "join queue count not announced");
    }
    if let Some(news) = news {
        let hearing = holders
            .into_iter()
            .filter(|holder| !blockers.contains(holder))
            .collect();
        crate::push::join_requests::announce(state, server_id, hearing, news);
    }
}

/// Starts the worker once per process: every [`SWEEP_EVERY`] a [`sweep`].
pub fn start(state: AppState) {
    let Some(every) = state.workers.join_requests else {
        return;
    };
    if state
        .join_request_worker_started
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::JoinRequests),
                Err(error) => warn!(error = error.code(), "join request sweep failed"),
            }
        }
    });
}

/// Deletes what was decided more than [`HISTORY_DAYS`] ago, long after the
/// cooldown, and sends the notices whose window ended.
pub async fn sweep(state: &AppState) -> Result<(), ApiError> {
    let deleted = sqlx::query(
        "DELETE FROM server_join_decisions WHERE decided_at <= now() - make_interval(days => $1)",
    )
    .bind(HISTORY_DAYS)
    .execute(&state.db)
    .await?
    .rows_affected();
    sqlx::query(
        "DELETE FROM server_join_requests \
         WHERE status = 'declined' AND decided_at <= now() - make_interval(days => $1)",
    )
    .bind(HISTORY_DAYS)
    .execute(&state.db)
    .await?;
    if deleted > 0 {
        info!(deleted, "join request history sweep");
    }
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT r.server_id FROM server_join_requests r \
         LEFT JOIN server_join_notices n ON n.server_id = r.server_id \
         WHERE r.status = 'pending' AND NOT r.announced \
           AND (n.sent_at IS NULL OR n.sent_at <= now() - make_interval(secs => $1))",
    )
    .bind(NOTICE_WINDOW.as_secs_f64())
    .fetch_all(&state.db)
    .await?;
    for server_id in due {
        arrived(state, server_id).await;
    }
    Ok(())
}
