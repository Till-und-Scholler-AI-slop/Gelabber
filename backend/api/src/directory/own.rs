//! `/api/users/me/join-requests` (GEL-150): the caller's own requests to
//! join a server, to look up and to withdraw. Independent of the directory
//! and of the listing: a request outlives both.
//!
//! A decline tells the requester ([`declined`]): the server and from when
//! they may ask again, never who decided. A ban deletes the request instead
//! and says nothing.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::Serialize;
use tracing::{debug, info, warn};
use uuid::Uuid;

use super::{DECLINE_COOLDOWN_DAYS, requests};
use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::gateway::protocol::{JoinDecline, UserFrame};
use crate::path::Id;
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
