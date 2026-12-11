//! `GET /api/me/upload-quota`: how much of today's upload quota the caller
//! has used (GEL-227), so the clients can show it before it runs out.
//!
//! `used` is what [`crate::limits::reserve_upload_quota`] weighs a new
//! upload against: today's reserved plus consumed bytes. Deleting a file
//! gives none of it back. The day is the UTC date, read from the database
//! clock that the reservation uses, so `resets_at` is the next UTC
//! midnight. `limit` is `null` where the operator turned the quota off.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;

use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/me/upload-quota", get(read))
}

#[derive(Debug, Serialize)]
struct UploadQuota {
    used: i64,
    limit: Option<u64>,
    resets_at: DateTime<Utc>,
}

async fn read(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<UploadQuota>, ApiError> {
    let (day, used): (NaiveDate, i64) = sqlx::query_as(
        "SELECT today.day, COALESCE(u.reserved + u.consumed, 0)::bigint \
         FROM (SELECT (now() AT TIME ZONE 'UTC')::date AS day) today \
         LEFT JOIN upload_daily_usage u ON u.uploader_id = $1 AND u.day = today.day",
    )
    .bind(user.id)
    .fetch_one(&state.db)
    .await?;
    let resets_at = day
        .succ_opt()
        .and_then(|next| next.and_hms_opt(0, 0, 0))
        .ok_or_else(|| ApiError::Internal(format!("no day after {day}")))?
        .and_utc();
    let limit = match state.limits.upload_bytes_per_day {
        0 => None,
        cap => Some(cap),
    };
    Ok(Json(UploadQuota {
        used,
        limit,
        resets_at,
    }))
}
