//! Two-factor sign-in (GEL-258): an authenticator app (TOTP) and one-time
//! recovery codes.
//!
//! - `POST /api/auth/totp/setup`: a new secret, after the check for steps a
//!   stolen session must not take (`auth::confirm_owner`).
//! - `POST /api/auth/totp/confirm`: a first code turns two-factor on and
//!   answers the recovery codes, the only time they can be read.
//! - `DELETE /api/auth/totp`: turns it off.
//! - `POST /api/auth/recovery-codes`: ten new ones replace the old.
//!
//! [`confirm_code`] is the one check of a code, for the second step of a
//! sign-in (`auth::login_code`) and for what asks for a code again. It
//! takes an app's code or a recovery code, each of them once.
//!
//! Without `API_TOTP_KEY` nobody can set it up. An account that has it on
//! from before keeps it on: its app codes cannot be checked and answer `500`
//! with the reason in the log, its recovery codes still work.

pub mod key;
pub mod totp;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::post;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use self::key::TotpKey;
use self::totp::Typed;
use super::oidc::routes::{MethodsResponse, methods_of};
use super::session::{CurrentSession, CurrentUser};
use super::{Redacted, confirm_owner};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits;
use crate::state::AppState;
use crate::token;

const RECOVERY_CODES: usize = 10;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/totp/setup", post(setup))
        .route("/api/auth/totp/confirm", post(confirm))
        .route("/api/auth/totp", axum::routing::delete(turn_off))
        .route("/api/auth/recovery-codes", post(new_recovery_codes))
}

/// `two_factor` of `GET /api/auth/methods`.
#[derive(Debug, Serialize)]
pub struct TwoFactor {
    /// Whether this instance can set it up (`API_TOTP_KEY`).
    available: bool,
    /// When it was turned on; `None` while it is off.
    since: Option<DateTime<Utc>>,
    /// Unused recovery codes, 0 while it is off.
    recovery_codes_left: i64,
}

pub(super) async fn status(state: &AppState, user_id: Uuid) -> Result<TwoFactor, ApiError> {
    let on: Option<(DateTime<Utc>, i64)> = sqlx::query_as(
        "SELECT t.confirmed_at, \
             (SELECT COUNT(*) FROM user_recovery_codes c \
              WHERE c.user_id = t.user_id AND c.used_at IS NULL) \
         FROM user_totp t WHERE t.user_id = $1 AND t.confirmed_at IS NOT NULL",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    let (since, recovery_codes_left) = on.map_or((None, 0), |(since, left)| (Some(since), left));
    Ok(TwoFactor {
        available: state.totp_key.is_some(),
        since,
        recovery_codes_left,
    })
}

/// Whether signing in to the account takes a code.
pub(crate) async fn is_on(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_totp WHERE user_id = $1 AND confirmed_at IS NOT NULL)",
    )
    .bind(user_id)
    .fetch_one(conn)
    .await?)
}

/// Checks `code` and uses it up on the caller's transaction, so a step that
/// fails afterwards leaves the code usable. `Ok` while two-factor is off.
///
/// Refuses with `422 {"code": "required" | "wrong" | "used"}`; `used` is an
/// app's code that already worked once, so the next one will do. Five
/// refusals in a row block the account's codes for 15 minutes (`429`), also
/// when they arrive at once: each counts before it is compared.
pub(crate) async fn confirm_code(
    state: &AppState,
    conn: &mut PgConnection,
    user_id: Uuid,
    code: &str,
) -> Result<(), ApiError> {
    let on: Option<(Vec<u8>, Option<i64>)> = sqlx::query_as(
        "SELECT secret_enc, last_step FROM user_totp \
         WHERE user_id = $1 AND confirmed_at IS NOT NULL FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((secret_enc, last_step)) = on else {
        return Ok(());
    };
    if code.trim().is_empty() {
        return Err(refused("required"));
    }
    let typed = Typed::parse(code);
    let secret = match &typed {
        Some(Typed::Totp(_)) => opened(state, user_id, &secret_enc)?,
        _ => Vec::new(),
    };
    limits::code_attempt(state, user_id)?;
    match typed {
        Some(Typed::Totp(digits)) => {
            let step = totp::matching_step(&secret, &digits, Utc::now().timestamp())
                .ok_or_else(|| refused("wrong"))?;
            if last_step.is_some_and(|last| step <= last) {
                return Err(refused("used"));
            }
            sqlx::query("UPDATE user_totp SET last_step = $2 WHERE user_id = $1")
                .bind(user_id)
                .bind(step)
                .execute(&mut *conn)
                .await?;
        }
        Some(Typed::Recovery(code)) => {
            let used = sqlx::query(
                "UPDATE user_recovery_codes SET used_at = now() \
                 WHERE user_id = $1 AND code_hash = $2 AND used_at IS NULL",
            )
            .bind(user_id)
            .bind(token::hash(&code))
            .execute(&mut *conn)
            .await?;
            if used.rows_affected() == 0 {
                return Err(refused("wrong"));
            }
            info!(%user_id, "recovery code used");
        }
        None => return Err(refused("wrong")),
    }
    limits::code_accepted(state, user_id);
    Ok(())
}

/// Turns two-factor off and forgets the secret and the recovery codes.
/// `false` when it was not on.
pub(crate) async fn remove(conn: &mut PgConnection, user_id: Uuid) -> Result<bool, ApiError> {
    let was_on: Option<bool> = sqlx::query_scalar(
        "DELETE FROM user_totp WHERE user_id = $1 RETURNING confirmed_at IS NOT NULL",
    )
    .bind(user_id)
    .fetch_optional(conn)
    .await?;
    Ok(was_on == Some(true))
}

fn refused(code: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([("code", code)]))
}

fn opened(state: &AppState, user_id: Uuid, secret_enc: &[u8]) -> Result<Vec<u8>, ApiError> {
    state
        .totp_key
        .as_ref()
        .and_then(|key| key.open(user_id, secret_enc))
        .ok_or_else(|| {
            ApiError::Internal(format!(
                "the authenticator secret of user {user_id} cannot be read: \
                 API_TOTP_KEY is missing or not the key it was stored with"
            ))
        })
}

#[derive(Deserialize)]
pub struct SetupBody {
    /// As `auth::confirm_owner` asks for it.
    #[serde(default)]
    current_password: String,
}

impl std::fmt::Debug for SetupBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupBody")
            .field("current_password", &Redacted)
            .finish()
    }
}

#[derive(Deserialize)]
pub struct CodeBody {
    #[serde(default)]
    code: String,
}

impl std::fmt::Debug for CodeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeBody").field("code", &Redacted).finish()
    }
}

#[derive(Serialize)]
struct SetupResponse {
    /// Base32, for an app that cannot scan.
    secret: String,
    /// The `otpauth://` link, for the QR code the client draws.
    uri: String,
}

#[derive(Serialize)]
struct RecoveryCodesResponse {
    recovery_codes: Vec<String>,
}

/// Starts a setup, or starts it over. Nothing changes for the account until
/// a code of the new secret confirms it.
async fn setup(
    State(state): State<AppState>,
    current: CurrentSession,
    Body(body): Body<SetupBody>,
) -> Result<Json<SetupResponse>, ApiError> {
    let key: &TotpKey = state.totp_key.as_ref().ok_or(ApiError::NotFound)?;
    confirm_owner(&state, &current, body.current_password).await?;
    let user = current.user;
    let secret = totp::new_secret();
    let stored = sqlx::query(
        "INSERT INTO user_totp (user_id, secret_enc) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO UPDATE \
         SET secret_enc = EXCLUDED.secret_enc, created_at = now() \
         WHERE user_totp.confirmed_at IS NULL",
    )
    .bind(user.id)
    .bind(key.seal(user.id, &secret))
    .execute(&state.db)
    .await?;
    if stored.rows_affected() == 0 {
        return Err(ApiError::TwoFactorOn);
    }
    let instance = state.public_url.as_ref().and_then(|url| url.host_str());
    let secret = totp::base32(&secret);
    let uri = totp::uri(&secret, instance, &user.email);
    Ok(Json(SetupResponse { secret, uri }))
}

/// Turns two-factor on with the first code of the new secret.
async fn confirm(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<CodeBody>,
) -> Result<Json<RecoveryCodesResponse>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (secret_enc, on): (Vec<u8>, bool) = sqlx::query_as(
        "SELECT secret_enc, confirmed_at IS NOT NULL FROM user_totp WHERE user_id = $1 FOR UPDATE",
    )
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if on {
        return Err(ApiError::TwoFactorOn);
    }
    if body.code.trim().is_empty() {
        return Err(refused("required"));
    }
    let secret = opened(&state, user.id, &secret_enc)?;
    limits::code_attempt(&state, user.id)?;
    let step = match Typed::parse(&body.code) {
        Some(Typed::Totp(digits)) => totp::matching_step(&secret, &digits, Utc::now().timestamp()),
        _ => None,
    }
    .ok_or_else(|| refused("wrong"))?;
    sqlx::query("UPDATE user_totp SET confirmed_at = now(), last_step = $2 WHERE user_id = $1")
        .bind(user.id)
        .bind(step)
        .execute(&mut *tx)
        .await?;
    let recovery_codes = replace_recovery_codes(&mut tx, user.id).await?;
    tx.commit().await?;
    limits::code_accepted(&state, user.id);
    info!(user_id = %user.id, "two-factor turned on");
    Ok(Json(RecoveryCodesResponse { recovery_codes }))
}

async fn turn_off(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<CodeBody>,
) -> Result<Json<MethodsResponse>, ApiError> {
    let mut tx = state.db.begin().await?;
    confirm_code(&state, &mut tx, user.id, &body.code).await?;
    if remove(&mut tx, user.id).await? {
        info!(user_id = %user.id, "two-factor turned off");
    }
    tx.commit().await?;
    Ok(Json(methods_of(&state, user.id).await?))
}

async fn new_recovery_codes(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<CodeBody>,
) -> Result<(StatusCode, Json<RecoveryCodesResponse>), ApiError> {
    let mut tx = state.db.begin().await?;
    if !is_on(&mut tx, user.id).await? {
        return Err(ApiError::NotFound);
    }
    confirm_code(&state, &mut tx, user.id, &body.code).await?;
    let recovery_codes = replace_recovery_codes(&mut tx, user.id).await?;
    tx.commit().await?;
    info!(user_id = %user.id, "new recovery codes");
    Ok((
        StatusCode::CREATED,
        Json(RecoveryCodesResponse { recovery_codes }),
    ))
}

async fn replace_recovery_codes(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<String>, ApiError> {
    let codes: Vec<String> = (0..RECOVERY_CODES).map(|_| totp::recovery_code()).collect();
    let hashes: Vec<Vec<u8>> = codes
        .iter()
        .map(|code| token::hash(&code.replace('-', "")))
        .collect();
    sqlx::query("DELETE FROM user_recovery_codes WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO user_recovery_codes (user_id, code_hash) SELECT $1, unnest($2::bytea[])",
    )
    .bind(user_id)
    .bind(hashes)
    .execute(&mut *conn)
    .await?;
    Ok(codes)
}
