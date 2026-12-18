//! Signing in with a passkey: without a name (the passkey tells whose
//! account it is), or in place of the code of a two-factor ticket. Either
//! way the passkey is both factors, so the answer is a session and never
//! `mfa_required`. The desktop app's browser page gets a code for the app
//! instead, which `desktop/exchange` trades for the app's session.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Json, Response};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::info;
use uuid::Uuid;
use webauthn_rs::Webauthn;
use webauthn_rs::prelude::{
    AuthenticationResult, DiscoverableAuthentication, PasskeyAuthentication, PublicKeyCredential,
};

use super::ceremony::{self, Ceremony};
use super::{StartResponse, Stored, by_credential, of_account, relying, used};
use crate::auth::oidc::pkce;
use crate::auth::oidc::routes::{DesktopBody, desktop_fields, loopback};
use crate::auth::tokens::{self, Purpose};
use crate::auth::{
    Redacted, SessionResponse, session, signed_in, signed_in_parts, transport_allowed, user,
    validate,
};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::state::AppState;

#[derive(Default, Deserialize)]
pub struct StartBody {
    /// The two-factor ticket of `CodeRequired`; without it the sign-in
    /// takes any passkey of this instance.
    #[serde(default)]
    ticket: Option<String>,
}

impl std::fmt::Debug for StartBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartBody")
            .field("ticket", &self.ticket.as_ref().map(|_| Redacted))
            .finish()
    }
}

/// Starts a sign-in. With a ticket the authenticator is offered the
/// account's passkeys (`allowCredentials`); the ticket stays for the
/// finish or for a code.
pub(super) async fn start(
    State(state): State<AppState>,
    body: Option<Body<StartBody>>,
) -> Result<Json<StartResponse>, ApiError> {
    let webauthn = relying(&state)?;
    let body = body.map(|Body(body)| body).unwrap_or_default();
    let (options, ceremony) = match body.ticket.as_deref() {
        None => {
            let (options, auth) = webauthn
                .start_discoverable_authentication()
                .map_err(not_started)?;
            (serialized(&options)?, Ceremony::SignIn(auth))
        }
        Some(ticket) => {
            let user_id = tokens::peek(&state.db, ticket, Purpose::SignIn)
                .await?
                .ok_or(ApiError::TokenInvalid)?;
            return second_factor_start(&state, webauthn, user_id).await;
        }
    };
    let ceremony = ceremony::start(&state.db, ceremony).await?;
    Ok(Json(StartResponse { ceremony, options }))
}

/// Offers the authenticator the passkeys of `user_id` for a check in place
/// of its code; `404` when it has none.
async fn second_factor_start(
    state: &AppState,
    webauthn: &Webauthn,
    user_id: Uuid,
) -> Result<Json<StartResponse>, ApiError> {
    let passkeys = of_account(&mut *state.db.acquire().await?, user_id).await?;
    if passkeys.is_empty() {
        return Err(ApiError::NotFound);
    }
    let (options, auth) = webauthn
        .start_passkey_authentication(&passkeys)
        .map_err(not_started)?;
    let options = serialized(&options)?;
    let ceremony = Ceremony::SecondFactor {
        user_id,
        state: auth,
    };
    let ceremony = ceremony::start(&state.db, ceremony).await?;
    Ok(Json(StartResponse { ceremony, options }))
}

/// Starts a passkey check of the signed-in `user_id` in place of its code,
/// for a step that asks for the second factor again (approving a device,
/// `auth::device_sign_in`). `404` without a relying party or passkeys.
pub(in crate::auth) async fn check_start(
    state: &AppState,
    user_id: Uuid,
) -> Result<Json<StartResponse>, ApiError> {
    second_factor_start(state, relying(state)?, user_id).await
}

/// Finishes [`check_start`]: `credential` must answer `ceremony` with a
/// passkey of `user_id`. The ceremony is used up either way.
pub(in crate::auth) async fn check_finish(
    state: &AppState,
    user_id: Uuid,
    ceremony: &str,
    credential: Value,
) -> Result<(), ApiError> {
    let webauthn = relying(state)?;
    let auth = match ceremony::take(&state.db, ceremony).await? {
        Some(Ceremony::SecondFactor {
            user_id: owner,
            state,
        }) if owner == user_id => state,
        _ => return Err(ApiError::TokenInvalid),
    };
    let credential = parsed(credential)?;
    let (stored, result) = asserted(state, webauthn, &credential, &auth, user_id).await?;
    used(&mut *state.db.acquire().await?, stored, &result).await
}

fn not_started(err: webauthn_rs::prelude::WebauthnError) -> ApiError {
    ApiError::Internal(format!("passkey sign-in not started: {err}"))
}

fn serialized(options: &impl Serialize) -> Result<Value, ApiError> {
    serde_json::to_value(options)
        .map_err(|err| ApiError::Internal(format!("passkey options not serialized: {err}")))
}

#[derive(Deserialize)]
pub struct FinishBody {
    #[serde(default)]
    ceremony: String,
    /// A `PublicKeyCredential`, parsed once the ceremony is taken.
    #[serde(default)]
    credential: Value,
    /// For a ceremony started with a ticket.
    #[serde(default)]
    ticket: Option<String>,
    /// Set by the browser page the desktop app opened.
    #[serde(default)]
    desktop: Option<DesktopBody>,
    /// Restores the account if its owner deactivated it (GEL-287); without
    /// it such an account answers `403 account_deactivated`.
    #[serde(default)]
    restore: bool,
}

impl std::fmt::Debug for FinishBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FinishBody")
            .field("ceremony", &Redacted)
            .field("credential", &Redacted)
            .field("ticket", &self.ticket.as_ref().map(|_| Redacted))
            .field("desktop", &self.desktop.as_ref().map(|_| Redacted))
            .field("restore", &self.restore)
            .finish()
    }
}

#[derive(Serialize)]
struct DesktopRedirect {
    /// The app's loopback receiver, with its state and the code.
    redirect: String,
}

/// Finishes a sign-in: a session, or for the desktop app's page the
/// address that hands the app its code.
pub(super) async fn finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<FinishBody>,
) -> Result<Response, ApiError> {
    let webauthn = relying(&state)?;
    let mut errors = FieldErrors::new();
    let desktop = body
        .desktop
        .as_ref()
        .and_then(|desktop| desktop_fields(desktop, &mut errors));
    validate::finish(errors)?;
    if desktop.is_none() {
        transport_allowed(&state, &headers)?;
    }
    let ceremony = ceremony::take(&state.db, &body.ceremony)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    let user_id = match ceremony {
        Ceremony::SignIn(auth) => {
            let credential = parsed(body.credential)?;
            let user_id = discoverable(&state, webauthn, &credential, auth).await?;
            // A disabled account, and a deactivated one without `restore`,
            // is refused here, so the page can say why or offer to restore
            // it. A ticket was only issued past the same check.
            let contact = state.operator_contact.as_ref();
            if let Some(refusal) = user::refusal(&state.db, user_id, contact, body.restore).await? {
                return Err(refusal);
            }
            user_id
        }
        Ceremony::SecondFactor {
            user_id,
            state: auth,
        } => {
            let ticket = body.ticket.as_deref().ok_or(ApiError::TokenInvalid)?;
            let credential = parsed(body.credential)?;
            second_factor(&state, webauthn, &credential, auth, user_id, ticket).await?;
            user_id
        }
        Ceremony::Register { .. } | Ceremony::Desktop { .. } => {
            return Err(ApiError::TokenInvalid);
        }
    };
    info!(%user_id, desktop = desktop.is_some(), "passkey sign-in");
    let Some(desktop) = desktop else {
        let user = session::reload(&state.db, user_id).await?;
        return signed_in(&state, &headers, user, StatusCode::OK).await;
    };
    let code = ceremony::start(
        &state.db,
        Ceremony::Desktop {
            user_id,
            challenge: desktop.challenge,
        },
    )
    .await?;
    let redirect = loopback(desktop.port, &desktop.state, ("code", &code));
    Ok(Json(DesktopRedirect { redirect }).into_response())
}

fn parsed(credential: Value) -> Result<PublicKeyCredential, ApiError> {
    serde_json::from_value(credential).map_err(|_| ApiError::PasskeyRejected)
}

fn rejected(user_id: Uuid) -> impl FnOnce(webauthn_rs::prelude::WebauthnError) -> ApiError {
    move |err| {
        info!(%user_id, error = %err, "passkey rejected");
        ApiError::PasskeyRejected
    }
}

/// A sign-in without a name: the account is the one the passkey names
/// (its user handle) and is registered to.
async fn discoverable(
    state: &AppState,
    webauthn: &Webauthn,
    credential: &PublicKeyCredential,
    auth: DiscoverableAuthentication,
) -> Result<Uuid, ApiError> {
    let (user_id, credential_id) = webauthn
        .identify_discoverable_authentication(credential)
        .map_err(|_| ApiError::PasskeyRejected)?;
    let stored = registered(state, credential_id, user_id).await?;
    let result = webauthn
        .finish_discoverable_authentication_v2(credential, auth, &stored.passkey)
        .map_err(rejected(user_id))?;
    used(&mut *state.db.acquire().await?, stored, &result).await?;
    Ok(user_id)
}

/// A passkey in place of the code: it must be one of the ticket's account,
/// and the ticket is used up with it.
async fn second_factor(
    state: &AppState,
    webauthn: &Webauthn,
    credential: &PublicKeyCredential,
    auth: PasskeyAuthentication,
    user_id: Uuid,
    ticket: &str,
) -> Result<(), ApiError> {
    let (stored, result) = asserted(state, webauthn, credential, &auth, user_id).await?;
    let mut tx = state.db.begin().await?;
    if tokens::take_sign_in(&mut tx, ticket).await? != Some(user_id) {
        return Err(ApiError::TokenInvalid);
    }
    used(&mut tx, stored, &result).await?;
    tx.commit().await?;
    Ok(())
}

/// Checks that `credential` answers `auth` with a passkey of `user_id`.
async fn asserted(
    state: &AppState,
    webauthn: &Webauthn,
    credential: &PublicKeyCredential,
    auth: &PasskeyAuthentication,
    user_id: Uuid,
) -> Result<(Stored, AuthenticationResult), ApiError> {
    let stored = registered(state, credential.get_credential_id(), user_id).await?;
    let result = webauthn
        .finish_passkey_authentication(credential, auth)
        .map_err(rejected(user_id))?;
    Ok((stored, result))
}

/// The passkey of `credential_id` if `user_id` registered it. One removed
/// here but still on the authenticator is `passkey_rejected`.
async fn registered(
    state: &AppState,
    credential_id: &[u8],
    user_id: Uuid,
) -> Result<Stored, ApiError> {
    by_credential(&state.db, credential_id)
        .await?
        .filter(|stored| stored.user_id == user_id)
        .ok_or_else(|| {
            info!(%user_id, "passkey unknown");
            ApiError::PasskeyRejected
        })
}

#[derive(Deserialize)]
pub struct ExchangeBody {
    #[serde(default)]
    code: String,
    #[serde(default)]
    verifier: String,
}

impl std::fmt::Debug for ExchangeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExchangeBody")
            .field("code", &Redacted)
            .field("verifier", &Redacted)
            .finish()
    }
}

/// The OIDC exchange's `signed_in` answer, which the app already reads.
#[derive(Serialize)]
struct Exchanged {
    result: &'static str,
    #[serde(flatten)]
    session: SessionResponse,
}

/// The desktop app trades the code its loopback receiver got, proving with
/// its verifier that it opened the page. The code is used up either way.
pub(super) async fn desktop_exchange(
    State(state): State<AppState>,
    headers: HeaderMap,
    Body(body): Body<ExchangeBody>,
) -> Result<Response, ApiError> {
    relying(&state)?;
    transport_allowed(&state, &headers)?;
    let Some(Ceremony::Desktop { user_id, challenge }) =
        ceremony::take(&state.db, &body.code).await?
    else {
        return Err(ApiError::TokenInvalid);
    };
    if !pkce::matches(&body.verifier, &challenge) {
        return Err(ApiError::TokenInvalid);
    }
    let user = session::reload(&state.db, user_id).await?;
    let (cookies, session) = signed_in_parts(&state, &headers, user).await?;
    info!(%user_id, "passkey desktop exchange");
    let body = Exchanged {
        result: "signed_in",
        session,
    };
    Ok((AppendHeaders(cookies), Json(body)).into_response())
}
