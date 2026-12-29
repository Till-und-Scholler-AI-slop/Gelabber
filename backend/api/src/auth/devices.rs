//! `/api/auth/sessions`: the signed-in devices of the caller's account,
//! signing out one of them (B2) and signing out all the others (GEL-139).
//! Clients address a session by its public `id`; the token hash never leaves
//! the server.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::info;
use uuid::Uuid;

use super::device::{DeviceClient, DeviceOs};
use super::session::{self, CurrentSession};
use super::{Redacted, confirm_owner, device_sign_in};
use crate::error::ApiError;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

/// More than anyone signs in from; a longer list is cut, oldest use last.
const LIST_LIMIT: i64 = 50;

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DeviceSession {
    pub id: Uuid,
    #[sqlx(rename = "device_client")]
    pub client: DeviceClient,
    #[sqlx(rename = "device_os")]
    pub os: DeviceOs,
    /// "133" of a browser, "0.22" of the native app; `null` when unknown.
    #[sqlx(rename = "device_version")]
    pub version: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    /// Whether this is the session of the request.
    pub current: bool,
    /// Whether the account did not use this device before and it signed in
    /// less than a day ago (`auth::seen_devices`).
    #[sqlx(rename = "new_device")]
    pub new: bool,
}

#[derive(Debug, Serialize)]
pub struct SessionList {
    pub sessions: Vec<DeviceSession>,
}

/// `GET /api/auth/sessions`: the live sessions of the account, this one
/// first, then by last use.
pub(super) async fn list(
    State(state): State<AppState>,
    current: CurrentSession,
) -> Result<Json<SessionList>, ApiError> {
    let sessions = sqlx::query_as::<_, DeviceSession>(
        "SELECT s.id, s.device_client, s.device_os, s.device_version, s.created_at, \
                s.last_used_at, s.token_hash = $2 AS current, \
                COALESCE(seen.new_at > now() - interval '24 hours', false) AS new_device \
         FROM sessions s LEFT JOIN account_devices_seen seen ON seen.user_id = s.user_id \
             AND seen.client = s.device_client AND seen.os = s.device_os \
         WHERE s.user_id = $1 AND s.expires_at > now() \
         ORDER BY s.token_hash = $2 DESC, s.last_used_at DESC, s.id LIMIT $3",
    )
    .bind(current.user.id)
    .bind(&current.hash)
    .bind(LIST_LIMIT)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(SessionList { sessions }))
}

/// Signing out other devices: the account's current password. An account
/// without one (it signs in through a provider) sends none and needs a
/// recent sign-in instead.
#[derive(Default, Deserialize)]
pub struct SignOutBody {
    #[serde(default)]
    pub current_password: String,
}

impl std::fmt::Debug for SignOutBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignOutBody")
            .field("current_password", &Redacted)
            .finish()
    }
}

/// `DELETE /api/auth/sessions/{id}`: signs out one device of the account.
/// This one is a logout (`200` with the cleared cookie) and needs nothing
/// more. Another one needs the current password like a password change
/// (`422` with `current_password` `required` or `wrong`, or
/// `403 reauth_required` for an account without one), so a stolen session
/// cannot sign the owner out; it answers `204` and that device loses its
/// sockets and media tickets. An unknown or expired id, or one of another
/// account, is `404`.
///
/// The body is optional, as for a logout: an app of v0.14 sends none, and
/// signing out another device then asks it for the password it cannot send.
pub(super) async fn revoke(
    State(state): State<AppState>,
    current: CurrentSession,
    Id(id): Id,
    body: Bytes,
) -> Result<Response, ApiError> {
    let hash: Vec<u8> = sqlx::query_scalar(
        "SELECT token_hash FROM sessions \
         WHERE id = $1 AND user_id = $2 AND expires_at > now()",
    )
    .bind(id)
    .bind(current.user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    let this_one = hash == current.hash;
    if !this_one {
        let body = sign_out_body(&body)?;
        confirm_owner(&state, &current, body.current_password).await?;
    }
    let mut tx = state.db.begin().await?;
    let deleted = sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(&hash)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted == 0 {
        // Expired or signed out elsewhere in the meantime.
        return Err(ApiError::NotFound);
    }
    session::end(
        &state,
        tx,
        std::slice::from_ref(&hash),
        session::EndReason::SignedOut,
    )
    .await?;
    info!(user_id = %current.user.id, session_id = %id, "device signed out");
    if this_one {
        return Ok(super::signed_out(&state));
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/auth/sessions/revoke-others`: signs out every device of the
/// account but this one, after the same check as signing out one of them.
/// Answers `204`, also when there was no other device; this session stays.
/// A device approved but not signed in yet counts as another one.
pub(super) async fn revoke_others(
    State(state): State<AppState>,
    current: CurrentSession,
    Body(body): Body<SignOutBody>,
) -> Result<StatusCode, ApiError> {
    confirm_owner(&state, &current, body.current_password).await?;
    let mut tx = state.db.begin().await?;
    let revoked: Vec<Vec<u8>> = sqlx::query_scalar(
        "DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2 RETURNING token_hash",
    )
    .bind(current.user.id)
    .bind(&current.hash)
    .fetch_all(&mut *tx)
    .await?;
    device_sign_in::withdraw_all(&mut tx, current.user.id).await?;
    session::end(&state, tx, &revoked, session::EndReason::SignedOut).await?;
    info!(user_id = %current.user.id, sessions = revoked.len(), "other devices signed out");
    Ok(StatusCode::NO_CONTENT)
}

/// The optional body of `DELETE /api/auth/sessions/{id}`: none at all is
/// an empty password.
fn sign_out_body(bytes: &[u8]) -> Result<SignOutBody, ApiError> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(SignOutBody::default());
    }
    // serde's message can quote the password; it is never sent.
    serde_json::from_slice(bytes)
        .map_err(|_| ApiError::BadRequest("JSON body does not match the expected shape".to_owned()))
}
