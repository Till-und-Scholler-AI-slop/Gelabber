//! Signing in a new device by approving it from a signed-in one (GEL-266).
//! The new device shows a code; the signed-in device enters it, sees what
//! wants to sign in, and approves. Nothing about where the device is gets
//! stored or shown.
//!
//! - `POST /api/auth/device-sign-in`: the new device gets a [`DeviceCode`]
//!   for [`CODE_TTL`] and a secret to poll with. Counts in the per-IP
//!   `auth` window.
//! - `POST /api/auth/device-sign-in/poll`: `pending` until the code is
//!   approved, then the session, once (`410 token_invalid` after that).
//! - `POST /api/auth/device-sign-in/lookup`: the signed-in device reads
//!   what the code belongs to.
//! - `POST /api/auth/device-sign-in/passkey`: a passkey check in place of
//!   the authenticator code (`passkeys::check_start`).
//! - `POST /api/auth/device-sign-in/approve`: approves, with a code or that
//!   passkey while two-factor is on.
//!
//! An approval ends with the session that gave it (GEL-799): signing that
//! device out, changing the password or deactivating the account before the
//! pickup leaves nothing to pick up.
//!
//! A code that is unknown, expired or approved already is one strike of the
//! signed-in account; [`limits::WRONG_CODES`] in a row block its lookups
//! and approvals for [`limits::CODE_BLOCK`]. An approval clears them.

use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Json, Response};
use axum::routing::post;
use chrono::{DateTime, Utc};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use super::device::{Device, DeviceClient, DeviceOs};
use super::session::{CurrentSession, CurrentUser};
use super::{
    Redacted, SessionResponse, passkeys, signed_in_parts, transport_allowed, two_factor, user,
};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits;
use crate::state::AppState;
use crate::token;

/// How long a code waits for its approval.
pub const CODE_TTL: Duration = Duration::from_secs(120);
/// How long an approved device has to pick up its session.
pub const PICKUP_TTL: Duration = Duration::from_secs(60);
/// Limiter bucket of the wrong codes of an account.
const STRIKES: &str = "device_code";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/device-sign-in", post(create))
        .route("/api/auth/device-sign-in/poll", post(poll))
        .route("/api/auth/device-sign-in/lookup", post(lookup))
        .route("/api/auth/device-sign-in/passkey", post(passkey))
        .route("/api/auth/device-sign-in/approve", post(approve))
}

/// Eight characters without the ones people mix up (0, O, 1, I, L). People
/// type it with or without the dash the clients show after four, in any
/// case; it is stored as its SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCode(String);

impl DeviceCode {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
    const LEN: usize = 8;

    fn generate() -> Self {
        let mut rng = rand::rng();
        Self(
            (0..Self::LEN)
                .map(|_| char::from(Self::ALPHABET[rng.random_range(0..Self::ALPHABET.len())]))
                .collect(),
        )
    }

    /// The code `typed` means, without spaces and dashes; `None` when that
    /// is not one.
    pub fn parse(typed: &str) -> Option<Self> {
        let code: String = typed
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let valid = code.len() == Self::LEN && code.bytes().all(|b| Self::ALPHABET.contains(&b));
        valid.then_some(Self(code))
    }

    fn hash(&self) -> Vec<u8> {
        token::hash(&self.0)
    }
}

#[derive(Serialize)]
struct Created {
    code: String,
    /// For `poll`; 64 hex characters.
    secret: String,
    expires_at: DateTime<Utc>,
}

/// A new code for the device of this request.
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, Json<Created>), ApiError> {
    transport_allowed(&state, &headers)?;
    let device = Device::from_headers(&headers);
    let code = DeviceCode::generate();
    let secret = token::generate();
    let expires_at = sqlx::query_scalar(
        "WITH expired AS (DELETE FROM device_sign_ins WHERE expires_at <= now()) \
         INSERT INTO device_sign_ins \
             (id, code_hash, poll_hash, device_client, device_os, device_version, expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7)) \
         RETURNING expires_at",
    )
    .bind(Uuid::new_v4())
    .bind(code.hash())
    .bind(token::hash(&secret))
    .bind(device.client)
    .bind(device.os)
    .bind(device.version)
    .bind(CODE_TTL.as_secs_f64())
    .fetch_one(&state.db)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(Created {
            code: code.0,
            secret,
            expires_at,
        }),
    ))
}

#[derive(Deserialize)]
pub struct PollBody {
    #[serde(default)]
    secret: String,
}

impl std::fmt::Debug for PollBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PollBody")
            .field("secret", &Redacted)
            .finish()
    }
}

#[derive(Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
enum Poll {
    Pending,
    SignedIn(Box<SessionResponse>),
}

/// The new device asks whether its code was approved. Once it was, the
/// first poll gets the session, as a sign-in from this device would.
async fn poll(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<PollBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    if !token::is_valid(&body.secret) {
        return Err(ApiError::TokenInvalid);
    }
    let hash = token::hash(&body.secret);
    // Deleting it makes the pickup single use, also for two polls at once.
    let approved: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM device_sign_ins \
         WHERE poll_hash = $1 AND expires_at > now() AND approved_by IS NOT NULL \
         RETURNING approved_by",
    )
    .bind(&hash)
    .fetch_optional(&state.db)
    .await?;
    let Some(user_id) = approved else {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM device_sign_ins \
             WHERE poll_hash = $1 AND expires_at > now())",
        )
        .bind(&hash)
        .fetch_one(&state.db)
        .await?;
        return if waiting {
            Ok(Json(Poll::Pending).into_response())
        } else {
            Err(ApiError::TokenInvalid)
        };
    };
    // Unlike a password sign-in, a pickup never asks to restore the account.
    if let Some(refusal) =
        user::refusal(&state.db, user_id, state.operator_contact.as_ref(), false).await?
    {
        info!(%user_id, "device sign-in refused, account closed");
        return Err(refusal);
    }
    let user = user::by_id(&state.db, user_id)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    let (cookies, session) = signed_in_parts(&state, &headers, user).await?;
    info!(%user_id, "device signed in by approval");
    let body = Poll::SignedIn(Box::new(session));
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}

#[derive(Deserialize)]
pub struct LookupBody {
    #[serde(default)]
    device_code: String,
}

impl std::fmt::Debug for LookupBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LookupBody")
            .field("device_code", &Redacted)
            .finish()
    }
}

/// What a code belongs to, and what approving it asks of the account.
#[derive(Serialize, sqlx::FromRow)]
struct Waiting {
    #[sqlx(rename = "device_client")]
    client: DeviceClient,
    #[sqlx(rename = "device_os")]
    os: DeviceOs,
    #[sqlx(rename = "device_version")]
    version: Option<String>,
    created_at: DateTime<Utc>,
    /// A code or a passkey must confirm the approval.
    #[sqlx(skip)]
    two_factor: bool,
    /// A passkey can stand in for the code.
    #[sqlx(skip)]
    passkey: bool,
}

async fn lookup(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<LookupBody>,
) -> Result<Json<Waiting>, ApiError> {
    let code = attempt(&state, user.id, &body.device_code)?;
    let waiting: Option<Waiting> = sqlx::query_as(
        "SELECT device_client, device_os, device_version, created_at FROM device_sign_ins \
         WHERE code_hash = $1 AND expires_at > now() AND approved_by IS NULL",
    )
    .bind(code.hash())
    .fetch_optional(&state.db)
    .await?;
    let mut waiting = waiting.ok_or_else(wrong)?;
    found(&state, user.id);
    waiting.two_factor = two_factor::is_on(&mut *state.db.acquire().await?, user.id).await?;
    waiting.passkey = passkeys::can_stand_in(&state, user.id).await?;
    Ok(Json(waiting))
}

/// Starts the passkey check for `approve`.
async fn passkey(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<impl IntoResponse, ApiError> {
    passkeys::check_start(&state, user.id).await
}

/// `code` is an authenticator or recovery code; `ceremony` and `credential`
/// are a passkey's answer to the `passkey` route. Only asked for while
/// two-factor is on.
#[derive(Deserialize)]
pub struct ApproveBody {
    #[serde(default)]
    device_code: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    ceremony: Option<String>,
    #[serde(default)]
    credential: Value,
}

impl std::fmt::Debug for ApproveBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApproveBody")
            .field("device_code", &Redacted)
            .field("code", &Redacted)
            .field("ceremony", &self.ceremony.as_ref().map(|_| Redacted))
            .field("credential", &Redacted)
            .finish()
    }
}

/// Approves the code for the signed-in account. Its device then has
/// [`PICKUP_TTL`] to poll for the session.
async fn approve(
    State(state): State<AppState>,
    current: CurrentSession,
    Body(body): Body<ApproveBody>,
) -> Result<StatusCode, ApiError> {
    let user = &current.user;
    let code = attempt(&state, user.id, &body.device_code)?;
    let mut tx = state.db.begin().await?;
    let id: Uuid = sqlx::query_scalar(
        "SELECT id FROM device_sign_ins \
         WHERE code_hash = $1 AND expires_at > now() AND approved_by IS NULL FOR UPDATE",
    )
    .bind(code.hash())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(wrong)?;
    found(&state, user.id);
    let ceremony = body.ceremony.as_deref().filter(|c| !c.is_empty());
    if two_factor::is_on(&mut tx, user.id).await? {
        match ceremony {
            Some(ceremony) => {
                passkeys::check_finish(&state, user.id, ceremony, body.credential).await?;
            }
            None => two_factor::confirm_code(&state, &mut tx, user.id, &body.code).await?,
        }
    }
    sqlx::query(
        "UPDATE device_sign_ins \
         SET approved_by = $2, approved_session = $3, approved_at = now(), \
             expires_at = now() + make_interval(secs => $4) \
         WHERE id = $1",
    )
    .bind(id)
    .bind(user.id)
    .bind(&current.hash)
    .bind(PICKUP_TTL.as_secs_f64())
    .execute(&mut *tx)
    .await
    .map_err(|err| match err {
        // The session ended since the request came in.
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => ApiError::Unauthenticated,
        err => err.into(),
    })?;
    tx.commit().await?;
    state.limiter.clear(STRIKES, &user.id.to_string());
    info!(user_id = %user.id, "device sign-in approved");
    Ok(StatusCode::NO_CONTENT)
}

/// Ends every approval of the account that no device has picked up, also
/// those of a session that stays.
pub(super) async fn withdraw_all(tx: &mut PgConnection, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM device_sign_ins WHERE approved_by = $1")
        .bind(user_id)
        .execute(tx)
        .await?;
    Ok(())
}

/// Parses `typed` (`422 invalid`, no strike) and counts it as a strike of
/// `user_id` before it is compared, so guesses that arrive at once count
/// too; [`found`] takes the strike back.
fn attempt(state: &AppState, user_id: Uuid, typed: &str) -> Result<DeviceCode, ApiError> {
    let code = DeviceCode::parse(typed).ok_or_else(|| field("invalid"))?;
    state
        .limiter
        .strike(
            STRIKES,
            &user_id.to_string(),
            limits::WRONG_CODES,
            limits::CODE_BLOCK,
        )
        .map_err(|retry_after| {
            state.metrics.rate_limited(STRIKES);
            ApiError::RateLimited { retry_after }
        })?;
    Ok(code)
}

/// The code [`attempt`] counted belongs to a waiting device.
fn found(state: &AppState, user_id: Uuid) {
    state.limiter.refund(STRIKES, &user_id.to_string());
}

fn wrong() -> ApiError {
    field("wrong")
}

fn field(code: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([("device_code", code)]))
}

#[cfg(test)]
mod tests {
    use super::DeviceCode;

    #[test]
    fn a_code_is_read_in_any_case_with_or_without_the_dash() {
        let code = DeviceCode::parse("ABCD2345").unwrap();
        for typed in ["abcd-2345", " AbCd 2345 ", "ABCD-2345"] {
            assert_eq!(DeviceCode::parse(typed), Some(code.clone()), "{typed}");
        }
    }

    #[test]
    fn a_code_has_eight_characters_nobody_mixes_up() {
        for typed in [
            "ABCD234",
            "ABCD23456",
            "ABCD0345",
            "ABCDO345",
            "ABCD1345",
            "ABCDL345",
            "ABCD_345",
            "",
        ] {
            assert_eq!(DeviceCode::parse(typed), None, "{typed}");
        }
    }

    #[test]
    fn generated_codes_parse() {
        for _ in 0..100 {
            let code = DeviceCode::generate();
            assert_eq!(DeviceCode::parse(&code.0), Some(code));
        }
    }
}
