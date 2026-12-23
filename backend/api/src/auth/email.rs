//! Moving an account to another address (GEL-273).
//!
//! - `POST /api/auth/email`: after the checks for a step a stolen session
//!   must not take (the password, a code while two-factor is on). With
//!   account mail the new address gets a link and the answer is `202`, the
//!   same whether or not another account has the address: that is decided
//!   after the response ([`to_new_address`]), and such an address gets a
//!   notice instead of a link. Without mail the account moves at once, the
//!   new address unconfirmed, and `409 email_taken` names a taken address,
//!   as registration without mail does.
//! - `POST /api/auth/email/confirm`: the link moves the account and the old
//!   address gets a notice. Sessions stay: every device remains signed in.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use tracing::info;
use uuid::Uuid;

use super::session::{self, CurrentSession};
use super::user::{self, User};
use super::{
    Outgoing, Redacted, confirm_owner, send_mail, send_mail_to, tokens, transport_allowed,
    two_factor, validate,
};
use crate::error::{ApiError, FieldErrors};
use crate::i18n;
use crate::json::Body;
use crate::limits::{self, MailBudget};
use crate::mail::Mail;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/auth/email", post(change))
        .route("/api/auth/email/confirm", post(confirm))
}

/// The new address, and what proves the session's owner asks: the current
/// password (none for an account without one) and a code while two-factor
/// is on.
#[derive(Deserialize)]
pub struct ChangeBody {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub current_password: String,
    #[serde(default)]
    pub code: String,
}

impl std::fmt::Debug for ChangeBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeBody")
            .field("email", &self.email)
            .field("current_password", &Redacted)
            .field("code", &Redacted)
            .finish()
    }
}

/// A change link's token, secret like a password.
#[derive(Deserialize)]
pub struct ConfirmBody {
    #[serde(default)]
    pub token: String,
}

impl std::fmt::Debug for ConfirmBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfirmBody")
            .field("token", &Redacted)
            .finish()
    }
}

/// With account mail: a link is on its way, or a notice; always `true`.
#[derive(Serialize)]
struct ConfirmationSent {
    confirmation_sent: bool,
}

/// Without account mail: the account under its new address.
#[derive(Serialize)]
struct Changed {
    user: User,
}

/// A link that was opened: the address the account has now.
#[derive(Serialize)]
struct Confirmed {
    email: String,
}

async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    current: CurrentSession,
    Body(body): Body<ChangeBody>,
) -> Result<Response, ApiError> {
    transport_allowed(&state, &headers)?;
    let mut errors = FieldErrors::new();
    let email = validate::new_email(&body.email, &mut errors);
    if email
        .as_deref()
        .is_some_and(|email| validate::canonical(email) == validate::canonical(&current.user.email))
    {
        errors.insert("email", "unchanged");
    }
    let has_password = user::password_hash_by_id(&state.db, current.user.id)
        .await?
        .is_some();
    if has_password && body.current_password.is_empty() {
        errors.insert("current_password", "required");
    }
    validate::finish(errors)?;
    let email = email.expect("validated");
    confirm_owner(&state, &current, body.current_password).await?;

    let user_id = current.user.id;
    let mut tx = state.db.begin().await?;
    two_factor::confirm_code(&state, &mut tx, user_id, &body.code).await?;
    let Some(mailer) = state.mail.as_ref() else {
        user::set_email(&mut tx, user_id, &email, false)
            .await?
            .ok_or_else(|| ApiError::Internal(format!("user {user_id} vanished mid-request")))?;
        tx.commit().await?;
        info!(%user_id, "e-mail address changed");
        let user = session::reload(&state.db, user_id).await?;
        return Ok(Json(Changed { user }).into_response());
    };
    tx.commit().await?;
    if limits::mail_allowed(&state, MailBudget::Registration, &email) {
        send_mail(
            &state,
            mailer,
            MailBudget::Registration,
            user_id,
            &email,
            Outgoing::ChangeEmail,
        );
    }
    info!(%user_id, "e-mail address change requested");
    let body = ConfirmationSent {
        confirmation_sent: true,
    };
    Ok((StatusCode::ACCEPTED, Json(body)).into_response())
}

/// What the address `user_id` asked to move to gets, and in whose language:
/// a link while no account has the address, otherwise a notice to the
/// account that has it, and no link. Runs after the response, so the answer
/// does not tell the two apart.
pub(super) async fn to_new_address(
    db: &PgPool,
    user_id: Uuid,
    new_email: &str,
) -> Result<(Mail, Uuid), ApiError> {
    let owner: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE lower(email) = $1 AND kind = 'person'")
            .bind(new_email)
            .fetch_optional(db)
            .await?;
    if let Some(owner) = owner {
        return Ok((Mail::EmailInUse, owner));
    }
    let token = tokens::issue_change_email(db, user_id, new_email).await?;
    Ok((Mail::ConfirmEmailChange { token }, user_id))
}

/// Opens a change link. Whoever holds it reads the new inbox, so a taken
/// address may be named (`409 email_taken`); the link then stays usable.
async fn confirm(
    State(state): State<AppState>,
    Body(body): Body<ConfirmBody>,
) -> Result<Response, ApiError> {
    let mut tx = state.db.begin().await?;
    let change = tokens::change_email(&mut tx, &body.token)
        .await?
        .ok_or(ApiError::TokenInvalid)?;
    // A disabled or deactivated account keeps its address and the link
    // (#517, GEL-287).
    if let Some(refusal) = user::refusal(
        &state.db,
        change.user_id,
        state.operator_contact.as_ref(),
        false,
    )
    .await?
    {
        return Err(refusal);
    }
    tx.commit().await?;
    info!(user_id = %change.user_id, "e-mail address changed");

    if limits::mail_allowed(&state, MailBudget::EmailChanged, &change.old_email) {
        let locale = i18n::of_recipient(&state.db, change.user_id).await?;
        let mail = Mail::EmailChanged {
            masked_new: validate::masked_email(&change.new_email),
            contact: state.operator_contact.clone(),
        };
        send_mail_to(
            &state,
            &change.old_email,
            locale,
            mail,
            MailBudget::EmailChanged,
        );
    }
    Ok(Json(Confirmed {
        email: change.new_email,
    })
    .into_response())
}
