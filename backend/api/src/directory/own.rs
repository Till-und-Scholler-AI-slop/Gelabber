//! The caller's own requests to join a server. They are filed through the
//! directory or an invite link ([`file`]), and looked up and withdrawn at
//! `/api/users/me/join-requests` (GEL-150). Independent of the directory and
//! of the listing: a request outlives both, and the link, too.
//!
//! A decline tells the requester ([`declined`]): the server and from when
//! they may ask again, never who decided. A ban deletes the request instead
//! and says nothing.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, Transaction};
use tracing::{debug, info, warn};
use uuid::Uuid;

use super::{
    DECLINE_COOLDOWN_DAYS, PENDING_PER_SERVER, PENDING_PER_USER, RequestState, hit_join_limit,
    is_member, requests, validate,
};
use crate::auth::session::CurrentUser;
use crate::auth::user::User;
use crate::auth::validate::finish;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::protocol::{JoinDecline, UserFrame};
use crate::path::Id;
use crate::servers::invite::Invite;
use crate::servers::safety::Safety;
use crate::servers::{self, membership};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{delete, get};
    axum::Router::new()
        .route("/api/users/me/join-requests", get(list))
        .route(
            "/api/users/me/join-requests/{server_id}",
            delete(withdraw_own),
        )
}

#[derive(Debug, Default, Deserialize)]
pub struct RequestBody {
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RequestAnswer {
    pub request: RequestState,
}

/// A request to join on its way in: [`begin`] checked the message and holds
/// the server's row, the caller's route decides whether `user` may ask there
/// at all, and [`file`] does the rest.
pub(crate) struct Filing<'a> {
    pub tx: Transaction<'a, Postgres>,
    pub user: User,
    server_id: Uuid,
    message: String,
}

/// Validates the message, counts the request against the `dir_join` limit
/// and locks the server.
pub(crate) async fn begin(
    state: &AppState,
    server_id: Uuid,
    user: User,
    body: RequestBody,
) -> Result<Filing<'_>, ApiError> {
    let mut errors = FieldErrors::new();
    let message = validate::message(body.message.as_deref(), &mut errors);
    finish(errors)?;
    let message = message.expect("validated");
    hit_join_limit(state, user.id)?;

    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    // Serialises one person's requests, so concurrent ones to different
    // servers cannot pass the per-person cap together.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('dir_join:' || $1::text, 0))")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    Ok(Filing {
        tx,
        user,
        server_id,
        message,
    })
}

/// Files the request, through `invite` or from the directory. A pending one
/// answers `200` unchanged, a new one `201`. One without a message, where the
/// server requires it, is the field error `required`.
pub(crate) async fn file(
    state: &AppState,
    filing: Filing<'_>,
    invite: Option<&Invite>,
) -> Result<Response, ApiError> {
    let Filing {
        mut tx,
        user,
        server_id,
        message,
    } = filing;
    // Waits for a deletion of the account in progress, then refuses.
    if !servers::account_alive(&mut tx, user.id).await? {
        return Err(ApiError::NotFound);
    }
    if is_member(&mut tx, server_id, user.id).await? {
        return Err(ApiError::AlreadyMember);
    }
    // A moderator may still accept a request filed before the word was
    // blocked: that is their decision.
    let safety = Safety::load(&mut *tx, server_id).await?;
    safety.allow_join()?;
    safety.allow_name(&user.name)?;

    match state_in(&mut tx, server_id, user.id).await? {
        Some(OwnState::Declined { retry_at }) => {
            let left = (retry_at - Utc::now()).num_milliseconds().max(0) as u64;
            return Err(ApiError::JoinRequestDeclined {
                retry_after: left.div_ceil(1000),
            });
        }
        Some(OwnState::Pending) => {
            tx.commit().await?;
            return Ok(Json(RequestAnswer {
                request: RequestState::Pending,
            })
            .into_response());
        }
        None => {}
    }

    let (message_required, mine, theirs): (bool, i64, i64) = sqlx::query_as(
        "SELECT s.join_message_required, \
                (SELECT count(*) FROM server_join_requests \
                  WHERE user_id = $2 AND status = 'pending'), \
                (SELECT count(*) FROM server_join_requests \
                  WHERE server_id = $1 AND status = 'pending') \
         FROM servers s WHERE s.id = $1",
    )
    .bind(server_id)
    .bind(user.id)
    .fetch_one(&mut *tx)
    .await?;
    if message_required && message.is_empty() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "message", "required",
        )])));
    }
    if mine >= PENDING_PER_USER || theirs >= PENDING_PER_SERVER {
        return Err(ApiError::JoinRequestsFull);
    }

    // Replaces a declined row whose cooldown is over.
    sqlx::query(
        "INSERT INTO server_join_requests \
             (server_id, user_id, message, invite_code, invited_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (server_id, user_id) DO UPDATE SET \
             message = EXCLUDED.message, invite_code = EXCLUDED.invite_code, \
             invited_by = EXCLUDED.invited_by, status = 'pending', created_at = now(), \
             decided_at = NULL, decided_by = NULL, announced = false",
    )
    .bind(server_id)
    .bind(user.id)
    .bind(&message)
    .bind(invite.map(|invite| invite.code.as_str()))
    .bind(invite.map(|invite| invite.created_by))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    info!(%server_id, user_id = %user.id, invited = invite.is_some(), "join requested");
    requests::arrived(state, server_id).await;
    Ok((
        StatusCode::CREATED,
        Json(RequestAnswer {
            request: RequestState::Pending,
        }),
    )
        .into_response())
}

/// A person's request to join one server, as it stands in their way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OwnState {
    Pending,
    /// Only while the cooldown lasts.
    Declined {
        retry_at: DateTime<Utc>,
    },
}

/// `user_id`'s request to join the server; `None` when they may ask.
pub(crate) async fn state_in(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Option<OwnState>, ApiError> {
    // `Some(None)`: pending.
    let retry_at: Option<Option<DateTime<Utc>>> = sqlx::query_scalar(
        "SELECT CASE WHEN status = 'declined' \
                     THEN decided_at + make_interval(days => $3) END \
         FROM server_join_requests \
         WHERE server_id = $1 AND user_id = $2 \
           AND (status = 'pending' OR decided_at > now() - make_interval(days => $3))",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(DECLINE_COOLDOWN_DAYS)
    .fetch_optional(conn)
    .await?;
    Ok(retry_at.map(|retry_at| match retry_at {
        Some(retry_at) => OwnState::Declined { retry_at },
        None => OwnState::Pending,
    }))
}

/// One of the caller's requests.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct OwnRequest {
    pub server_id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    /// `pending`, or `declined` while its cooldown lasts.
    pub state: String,
    pub created_at: DateTime<Utc>,
    /// While `declined`: when the caller may ask again.
    pub retry_at: Option<DateTime<Utc>>,
}

/// `GET /api/users/me/join-requests`: the pending ones and those declined in
/// the last [`DECLINE_COOLDOWN_DAYS`], newest first. Not those to a blocked
/// server. At most [`super::PENDING_PER_USER`] wait, so no paging.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<OwnRequest>>, ApiError> {
    let rows = sqlx::query_as(
        "SELECT r.server_id, s.name, s.icon_url, r.status AS state, r.created_at, \
                CASE WHEN r.status = 'declined' \
                     THEN r.decided_at + make_interval(days => $2) END AS retry_at \
         FROM server_join_requests r JOIN servers s ON s.id = r.server_id \
         WHERE r.user_id = $1 AND s.blocked_at IS NULL \
           AND (r.status = 'pending' OR r.decided_at > now() - make_interval(days => $2)) \
         ORDER BY r.created_at DESC, r.server_id",
    )
    .bind(user.id)
    .bind(DECLINE_COOLDOWN_DAYS)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

/// `DELETE /api/users/me/join-requests/{server_id}`.
async fn withdraw_own(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    withdraw(&state, server_id, user.id).await
}

/// Withdraws `user_id`'s pending request, which starts no cooldown; `404`
/// without one, a declined one included.
pub(super) async fn withdraw(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<StatusCode, ApiError> {
    let deleted = sqlx::query(
        "DELETE FROM server_join_requests \
         WHERE server_id = $1 AND user_id = $2 AND status = 'pending'",
    )
    .bind(server_id)
    .bind(user_id)
    .execute(&state.db)
    .await?
    .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    info!(%server_id, %user_id, "join request withdrawn");
    requests::publish_queue(state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Who to tell of a decline: the account, the server's name and icon, and
/// when the account may ask again.
type Told = (Uuid, String, Option<String>, DateTime<Utc>);

/// After the decline: tells each of `requesters` in the app (`jd`) and as a
/// push. Nobody who was banned, or whose request is no longer declined, since
/// then. Best effort: their list shows it anyway.
pub(super) async fn declined(state: &AppState, server_id: Uuid, requesters: &[Uuid]) {
    let told: Result<Vec<Told>, _> = sqlx::query_as(
        "SELECT r.user_id, s.name, s.icon_url, r.decided_at + make_interval(days => $3) \
         FROM server_join_requests r JOIN servers s ON s.id = r.server_id \
         WHERE r.server_id = $1 AND r.user_id = ANY($2) AND r.status = 'declined' \
           AND NOT EXISTS (SELECT 1 FROM server_bans b \
                            WHERE b.server_id = r.server_id AND b.user_id = r.user_id)",
    )
    .bind(server_id)
    .bind(requesters)
    .bind(DECLINE_COOLDOWN_DAYS)
    .fetch_all(&state.db)
    .await;
    let told = match told {
        Ok(told) => told,
        Err(error) => {
            warn!(%error, %server_id, "declined join requests not announced");
            return;
        }
    };
    let mut notices = Vec::with_capacity(told.len());
    for (user_id, name, icon, retry_at) in told {
        let notice = JoinDecline {
            s: server_id,
            n: name,
            i: icon,
            u: retry_at,
        };
        let frame = UserFrame::JoinDeclined(notice.clone());
        if let Err(error) = state.gateway.publish_user(user_id, &frame).await {
            debug!(error = error.code(), %server_id, "decline not announced");
        }
        notices.push((user_id, notice));
    }
    crate::push::join_requests::declined(state, notices);
}
