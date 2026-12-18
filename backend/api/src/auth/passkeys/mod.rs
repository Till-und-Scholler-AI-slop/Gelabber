//! Passkeys and security keys (WebAuthn, GEL-262): they sign in without a
//! password, or stand in for the authenticator code. A passkey checks the
//! person (fingerprint, face, screen lock or PIN) as well as the device, so
//! a sign-in with one counts as two-factor.
//!
//! - `POST /api/auth/passkeys/register/start` and `…/finish`: adds one to
//!   the signed-in account, after the check for steps a stolen session must
//!   not take ([`step_up`]).
//! - `DELETE /api/auth/passkeys/{id}`: removes one, unless it is the
//!   account's last way to sign in.
//! - `POST /api/auth/passkey/login/start` and `…/finish`: signs in, with a
//!   passkey alone or in place of the code of a two-factor ticket; the
//!   desktop app's browser page gets a code for the app instead.
//! - `POST /api/auth/passkey/desktop/exchange`: the app trades that code.
//!
//! The relying party is the host of `APP_PUBLIC_URL`. Without it every
//! route answers `404`. A passkey works only for the domain it was created
//! at, so a new domain leaves every registered one unusable.

mod ceremony;
mod sign_in;

pub(super) use self::sign_in::{check_finish, check_start};

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{delete, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{AuthenticationResult, Passkey, RegisterPublicKeyCredential};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use self::ceremony::Ceremony;
use super::oidc::routes::{MethodsResponse, methods_of};
use super::session::{CurrentSession, CurrentUser};
use super::user::User;
use super::{Outgoing, Redacted, confirm_owner, send_mail, two_factor, validate};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{self, MailBudget};
use crate::state::AppState;

/// Passkeys per account.
pub const MAX_PASSKEYS: usize = 20;
/// Characters of a passkey's name, after trimming.
const NAME_MAX: usize = 64;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/passkeys/register/start", post(register_start))
        .route("/api/auth/passkeys/register/finish", post(register_finish))
        .route("/api/auth/passkeys/{id}", delete(remove))
        .route("/api/auth/passkey/login/start", post(sign_in::start))
        .route("/api/auth/passkey/login/finish", post(sign_in::finish))
        .route(
            "/api/auth/passkey/desktop/exchange",
            post(sign_in::desktop_exchange),
        )
}

/// The relying party at `public_url`: its host is the id, its origin the
/// only one allowed. `None`, with a warning, for an address without a
/// domain name (an IP address), where browsers offer no passkeys.
pub fn relying_party(public_url: &Url) -> Option<Arc<Webauthn>> {
    let rp_id = public_url.host_str()?;
    let origin = Url::parse(&public_url.origin().ascii_serialization()).ok()?;
    match WebauthnBuilder::new(rp_id, &origin).and_then(|rp| rp.rp_name("Gelabber").build()) {
        Ok(webauthn) => Some(Arc::new(webauthn)),
        Err(err) => {
            warn!(error = %err, "passkeys are off: APP_PUBLIC_URL has no domain name");
            None
        }
    }
}

/// The instance's relying party; `404` without one.
fn relying(state: &AppState) -> Result<&Webauthn, ApiError> {
    state.webauthn.as_deref().ok_or(ApiError::NotFound)
}

/// `passkeys` of `GET /api/auth/methods`.
#[derive(Debug, Serialize)]
pub struct Passkeys {
    /// Whether this instance has a relying party (`APP_PUBLIC_URL`).
    available: bool,
    /// Oldest first.
    registered: Vec<Registered>,
}

#[derive(Debug, Serialize, FromRow)]
struct Registered {
    id: Uuid,
    name: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
}

pub(super) async fn status(state: &AppState, user_id: Uuid) -> Result<Passkeys, ApiError> {
    let registered = sqlx::query_as(
        "SELECT id, name, created_at, last_used_at FROM user_passkeys \
         WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Passkeys {
        available: state.webauthn.is_some(),
        registered,
    })
}

/// Whether the account can use a passkey in place of its code: it has one,
/// and the instance a relying party.
pub(super) async fn can_stand_in(state: &AppState, user_id: Uuid) -> Result<bool, ApiError> {
    if state.webauthn.is_none() {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM user_passkeys WHERE user_id = $1)")
            .bind(user_id)
            .fetch_one(&state.db)
            .await?,
    )
}

/// A way to sign in that is about to go.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Leaving<'a> {
    /// The connected account of this provider.
    Provider(&'a str),
    /// This passkey.
    Passkey(Uuid),
}

/// Whether the account can still sign in once `leaving` is gone: with its
/// password, another connected provider or another passkey. Locks the
/// account's row for the caller's transaction, so two removals, or a
/// removal and a first password, take turns.
pub(crate) async fn keeps_a_way_in(
    conn: &mut PgConnection,
    user_id: Uuid,
    leaving: Leaving<'_>,
) -> Result<bool, ApiError> {
    let (provider, passkey) = match leaving {
        Leaving::Provider(provider) => (Some(provider), None),
        Leaving::Passkey(id) => (None, Some(id)),
    };
    sqlx::query_scalar(
        "SELECT u.password_hash IS NOT NULL \
             OR EXISTS (SELECT 1 FROM user_identities i \
                        WHERE i.user_id = u.id AND i.provider IS DISTINCT FROM $2) \
             OR EXISTS (SELECT 1 FROM user_passkeys p \
                        WHERE p.user_id = u.id AND p.id IS DISTINCT FROM $3) \
         FROM users u WHERE u.id = $1 FOR UPDATE OF u",
    )
    .bind(user_id)
    .bind(provider)
    .bind(passkey)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::Unauthenticated)
}

/// Forgets the account's passkeys and open ceremonies, for an account that
/// is deleted.
pub(crate) async fn remove_all(conn: &mut PgConnection, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM user_passkeys WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM passkey_ceremonies WHERE user_id = $1")
        .bind(user_id)
        .execute(conn)
        .await?;
    Ok(())
}

/// A registered passkey as a sign-in uses it.
struct Stored {
    id: Uuid,
    user_id: Uuid,
    passkey: Passkey,
}

/// The passkey with this credential id, of any account.
async fn by_credential(db: &PgPool, credential_id: &[u8]) -> Result<Option<Stored>, ApiError> {
    let row: Option<(Uuid, Uuid, sqlx::types::Json<Passkey>)> = sqlx::query_as(
        "SELECT id, user_id, credential FROM user_passkeys WHERE credential_id = $1",
    )
    .bind(credential_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, user_id, passkey)| Stored {
        id,
        user_id,
        passkey: passkey.0,
    }))
}

async fn of_account(conn: &mut PgConnection, user_id: Uuid) -> Result<Vec<Passkey>, ApiError> {
    let rows: Vec<sqlx::types::Json<Passkey>> = sqlx::query_scalar(
        "SELECT credential FROM user_passkeys WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(user_id)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

/// Stores what an assertion changed (its counter, its backup state) and
/// when it was used.
async fn used(
    conn: &mut PgConnection,
    mut stored: Stored,
    result: &AuthenticationResult,
) -> Result<(), ApiError> {
    stored.passkey.update_credential(result);
    sqlx::query("UPDATE user_passkeys SET credential = $2, last_used_at = now() WHERE id = $1")
        .bind(stored.id)
        .bind(sqlx::types::Json(&stored.passkey))
        .execute(conn)
        .await?;
    Ok(())
}

/// The check before adding or removing a passkey: a code of the
/// authenticator app while two-factor is on, the current password
/// otherwise (`auth::confirm_owner`).
#[derive(Default, Deserialize)]
pub struct StepUp {
    #[serde(default)]
    current_password: String,
    #[serde(default)]
    code: String,
}

impl std::fmt::Debug for StepUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StepUp")
            .field("current_password", &Redacted)
            .field("code", &Redacted)
            .finish()
    }
}

/// Checks [`StepUp`]; a code is used up on `conn`'s transaction.
async fn step_up(
    state: &AppState,
    current: &CurrentSession,
    conn: &mut PgConnection,
    body: StepUp,
) -> Result<(), ApiError> {
    let user_id = current.user.id;
    if two_factor::is_on(conn, user_id).await? {
        two_factor::confirm_code(state, conn, user_id, &body.code).await
    } else {
        confirm_owner(state, current, body.current_password).await
    }
}

#[derive(Serialize)]
pub(super) struct StartResponse {
    ceremony: String,
    /// `{ "publicKey": … }` for `navigator.credentials.create` or `.get`,
    /// binary fields as base64url without padding.
    options: Value,
}

/// Starts adding a passkey. Creating it asks the authenticator for a
/// discoverable credential where it can store one, so it signs in without
/// a name.
async fn register_start(
    State(state): State<AppState>,
    current: CurrentSession,
    body: Option<Body<StepUp>>,
) -> Result<Json<StartResponse>, ApiError> {
    let webauthn = relying(&state)?;
    let user = &current.user;
    let mut tx = state.db.begin().await?;
    let existing = of_account(&mut tx, user.id).await?;
    if existing.len() >= MAX_PASSKEYS {
        return Err(ApiError::PasskeyLimit);
    }
    let body = body.map(|Body(body)| body).unwrap_or_default();
    step_up(&state, &current, &mut tx, body).await?;
    let exclude = existing.iter().map(|passkey| passkey.cred_id().clone());
    let (options, registration) = webauthn
        .start_passkey_registration(user.id, &user.email, &user.name, Some(exclude.collect()))
        .map_err(|err| ApiError::Internal(format!("passkey registration not started: {err}")))?;
    let mut options = serde_json::to_value(options)
        .map_err(|err| ApiError::Internal(format!("passkey options not serialized: {err}")))?;
    options["publicKey"]["authenticatorSelection"]["residentKey"] = json!("preferred");
    tx.commit().await?;
    let ceremony = ceremony::start(
        &state.db,
        Ceremony::Register {
            user_id: user.id,
            state: registration,
        },
    )
    .await?;
    Ok(Json(StartResponse { ceremony, options }))
}

#[derive(Deserialize)]
pub struct RegisterFinishBody {
    #[serde(default)]
    ceremony: String,
    #[serde(default)]
    name: String,
    /// A `RegisterPublicKeyCredential`, parsed once the ceremony is taken.
    #[serde(default)]
    credential: Value,
}

impl std::fmt::Debug for RegisterFinishBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisterFinishBody")
            .field("ceremony", &Redacted)
            .field("name", &self.name)
            .field("credential", &Redacted)
            .finish()
    }
}

/// Adds the passkey the authenticator created and answers `201` with the
/// methods. A wrong name leaves the ceremony usable; anything after that
/// uses it up.
async fn register_finish(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Body(body): Body<RegisterFinishBody>,
) -> Result<(StatusCode, Json<MethodsResponse>), ApiError> {
    let webauthn = relying(&state)?;
    let name = body.name.trim();
    let mut errors = FieldErrors::new();
    match name.chars().count() {
        0 => errors.insert("name", "required"),
        length if length > NAME_MAX => errors.insert("name", "too_long"),
        _ => None,
    };
    validate::finish(errors)?;
    let registration = match ceremony::take(&state.db, &body.ceremony).await? {
        Some(Ceremony::Register { user_id, state }) if user_id == user.id => state,
        _ => return Err(ApiError::TokenInvalid),
    };
    let credential_invalid =
        || ApiError::Validation(FieldErrors::from([("credential", "invalid")]));
    let passkey = serde_json::from_value::<RegisterPublicKeyCredential>(body.credential)
        .ok()
        .and_then(|credential| {
            webauthn
                .finish_passkey_registration(&credential, &registration)
                .inspect_err(|err| info!(user_id = %user.id, error = %err, "passkey not added"))
                .ok()
        })
        .ok_or_else(credential_invalid)?;

    let mut tx = state.db.begin().await?;
    // Two finishes take turns at the limit.
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    if of_account(&mut tx, user.id).await?.len() >= MAX_PASSKEYS {
        return Err(ApiError::PasskeyLimit);
    }
    let id = Uuid::new_v4();
    let added = sqlx::query(
        "INSERT INTO user_passkeys (id, user_id, credential_id, name, credential) \
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (credential_id) DO NOTHING",
    )
    .bind(id)
    .bind(user.id)
    .bind(passkey.cred_id().as_slice())
    .bind(name)
    .bind(sqlx::types::Json(&passkey))
    .execute(&mut *tx)
    .await?;
    if added.rows_affected() == 0 {
        return Err(credential_invalid());
    }
    tx.commit().await?;
    info!(user_id = %user.id, passkey = %id, "passkey added");
    notify_added(&state, &user);
    Ok((
        StatusCode::CREATED,
        Json(methods_of(&state, user.id).await?),
    ))
}

/// Removes a passkey of the account. Sessions it signed in stay.
async fn remove(
    State(state): State<AppState>,
    Path(id): Path<String>,
    current: CurrentSession,
    body: Option<Body<StepUp>>,
) -> Result<Json<MethodsResponse>, ApiError> {
    relying(&state)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::NotFound)?;
    let user_id = current.user.id;
    let body = body.map(|Body(body)| body).unwrap_or_default();
    let mut tx = state.db.begin().await?;
    step_up(&state, &current, &mut tx, body).await?;
    let keeps = keeps_a_way_in(&mut tx, user_id, Leaving::Passkey(id)).await?;
    let removed = sqlx::query("DELETE FROM user_passkeys WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    if !keeps {
        return Err(ApiError::LastSignInMethod);
    }
    tx.commit().await?;
    info!(%user_id, passkey = %id, "passkey removed");
    Ok(Json(methods_of(&state, user_id).await?))
}

/// Tells the account's owner that a passkey can now sign in to it, when
/// account mail is on and the address has mail left this hour.
fn notify_added(state: &AppState, account: &User) {
    let Some(mailer) = state.mail.as_ref() else {
        return;
    };
    let email = validate::canonical(&account.email);
    if limits::mail_allowed(state, MailBudget::Registration, &email) {
        send_mail(
            state,
            mailer,
            MailBudget::Registration,
            account.id,
            &email,
            Outgoing::PasskeyAdded,
        );
    }
}
