//! Single-use tokens for mailed links (`account_tokens`, migration 0021).
//!
//! Same shape as session cookies: 256 random bits as hex in the link, only
//! the SHA-256 at rest. Using one deletes it. A confirmation or reset link
//! ends the account's earlier ones of its purpose once the relay took its
//! mail ([`handed_over`]), so a refused mail leaves the link already in the
//! inbox working (GEL-689). A change link ends them when it is issued.
//!
//! [`Purpose::SignIn`] is no mailed link but the ticket between the two
//! steps of a two-factor sign-in (GEL-258): the password or the provider was
//! right, the code is missing. It opens nothing but `POST
//! /api/auth/login/mfa`.
//!
//! A change link ([`issue_change_email`], GEL-273) is the one token that
//! carries data: the address the account moves to once it is opened.

use std::time::Duration;

use chrono::Utc;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::{user, validate};
use crate::error::ApiError;
use crate::token;

/// A confirmation link may wait in an inbox overnight.
pub const VERIFY_EMAIL_TTL: Duration = Duration::from_secs(24 * 3600);
/// A reset link opens the account to whoever holds it: one hour.
pub const RESET_PASSWORD_TTL: Duration = Duration::from_secs(3600);
/// Time to open the authenticator app and type the code.
pub const SIGN_IN_TTL: Duration = Duration::from_secs(5 * 60);
/// A link to a new address may wait in its inbox overnight, like a
/// confirmation link.
pub const CHANGE_EMAIL_TTL: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    VerifyEmail,
    ResetPassword,
    SignIn,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VerifyEmail => "verify_email",
            Self::ResetPassword => "reset_password",
            Self::SignIn => "sign_in",
        }
    }

    fn ttl(self) -> Duration {
        match self {
            Self::VerifyEmail => VERIFY_EMAIL_TTL,
            Self::ResetPassword => RESET_PASSWORD_TTL,
            Self::SignIn => SIGN_IN_TTL,
        }
    }
}

/// What a stored token is for: a [`Purpose`], or a move to another address,
/// which only that token carries.
#[derive(Debug, Clone, Copy)]
enum Kind<'a> {
    Plain(Purpose),
    ChangeEmail { new_email: &'a str },
}

impl Kind<'_> {
    fn as_str(self) -> &'static str {
        match self {
            Self::Plain(purpose) => purpose.as_str(),
            Self::ChangeEmail { .. } => "change_email",
        }
    }

    fn ttl(self) -> Duration {
        match self {
            Self::Plain(purpose) => purpose.ttl(),
            Self::ChangeEmail { .. } => CHANGE_EMAIL_TTL,
        }
    }

    /// Whether a new token ends the account's earlier ones as it is stored.
    /// An earlier change link may name a mistyped address. A mailed link
    /// waits for its mail ([`handed_over`]); two devices may be between the
    /// two steps of a sign-in at once.
    fn replaces_earlier(self) -> bool {
        match self {
            Self::Plain(_) => false,
            Self::ChangeEmail { .. } => true,
        }
    }
}

/// Stores a fresh token for `user_id` and returns the raw value, and deletes
/// every expired row. A mailed one is settled with [`handed_over`] or
/// [`discard`] once its mail was tried.
pub async fn issue(db: &PgPool, user_id: Uuid, purpose: Purpose) -> Result<String, ApiError> {
    store(db, user_id, Kind::Plain(purpose)).await
}

/// [`issue`] for a link that moves the account to `new_email` once opened
/// ([`change_email`]). Only the newest such link works.
pub async fn issue_change_email(
    db: &PgPool,
    user_id: Uuid,
    new_email: &str,
) -> Result<String, ApiError> {
    store(db, user_id, Kind::ChangeEmail { new_email }).await
}

async fn store(db: &PgPool, user_id: Uuid, kind: Kind<'_>) -> Result<String, ApiError> {
    let raw = token::generate();
    let expires_at = Utc::now()
        + chrono::Duration::from_std(kind.ttl())
            .map_err(|err| ApiError::Internal(format!("token ttl out of range: {err}")))?;
    let new_email = match kind {
        Kind::ChangeEmail { new_email } => Some(new_email),
        Kind::Plain(_) => None,
    };
    let mut tx = db.begin().await?;
    sqlx::query(
        "DELETE FROM account_tokens \
         WHERE expires_at <= now() OR ($3 AND user_id = $1 AND purpose = $2)",
    )
    .bind(user_id)
    .bind(kind.as_str())
    .bind(kind.replaces_earlier())
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO account_tokens (token_hash, user_id, purpose, expires_at, new_email) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(token::hash(&raw))
    .bind(user_id)
    .bind(kind.as_str())
    .bind(expires_at)
    .bind(new_email)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(raw)
}

/// The relay took the mail with `raw`: the account's links of its purpose
/// issued before it end. A link deleted meanwhile ends none.
pub async fn handed_over(db: &PgPool, raw: &str) -> Result<(), ApiError> {
    sqlx::query(
        "DELETE FROM account_tokens old USING account_tokens new \
         WHERE new.token_hash = $1 AND old.user_id = new.user_id \
           AND old.purpose = new.purpose AND old.created_at < new.created_at",
    )
    .bind(token::hash(raw))
    .execute(db)
    .await?;
    Ok(())
}

/// The relay refused the mail with `raw`: nobody holds the link.
pub async fn discard(db: &PgPool, raw: &str) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM account_tokens WHERE token_hash = $1")
        .bind(token::hash(raw))
        .execute(db)
        .await?;
    Ok(())
}

/// The account a live token belongs to, without using it up. Lets a reset
/// refuse a dead link before it pays for hashing the new password.
pub async fn peek(db: &PgPool, raw: &str, purpose: Purpose) -> Result<Option<Uuid>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM account_tokens \
         WHERE token_hash = $1 AND purpose = $2 AND expires_at > now()",
    )
    .bind(token::hash(raw))
    .bind(purpose.as_str())
    .fetch_optional(db)
    .await?)
}

/// Uses up the live ticket of a two-factor sign-in on the caller's
/// transaction, so a wrong code (a rollback) leaves it usable.
pub async fn take_sign_in(conn: &mut PgConnection, raw: &str) -> Result<Option<Uuid>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(
        "DELETE FROM account_tokens \
         WHERE token_hash = $1 AND purpose = 'sign_in' AND expires_at > now() \
         RETURNING user_id",
    )
    .bind(token::hash(raw))
    .fetch_optional(conn)
    .await?)
}

/// Confirms the address behind a live confirmation token and uses it up.
/// Returns the account, or `None` for an unknown, expired or used link.
pub async fn verify_email(db: &PgPool, raw: &str) -> Result<Option<Uuid>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    Ok(sqlx::query_scalar(
        "WITH used AS ( \
             DELETE FROM account_tokens \
             WHERE token_hash = $1 AND purpose = 'verify_email' AND expires_at > now() \
             RETURNING user_id) \
         UPDATE users u \
         SET email_verified_at = COALESCE(u.email_verified_at, now()), \
             registration_pending = false, updated_at = now() \
         FROM used WHERE u.id = used.user_id \
         RETURNING u.id",
    )
    .bind(token::hash(raw))
    .fetch_optional(db)
    .await?)
}

/// What a password reset did to the account.
#[derive(Debug)]
pub struct Reset {
    pub user_id: Uuid,
    /// The hashes of the sessions it ended.
    pub revoked: Vec<Vec<u8>>,
    /// How many provider sign-ins it disconnected.
    pub providers_removed: u64,
}

/// Uses up a live reset token, sets the new hash, confirms the address (the
/// link reached its inbox), ends every session and disconnects provider
/// accounts the inbox does not vouch for, all in `tx`; the caller ends the
/// sessions with `session::end`. `None` when the link is no longer valid.
pub async fn reset_password(
    tx: &mut PgConnection,
    raw: &str,
    password_hash: &str,
) -> Result<Option<Reset>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    let user_id: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM account_tokens \
         WHERE token_hash = $1 AND purpose = 'reset_password' AND expires_at > now() \
         RETURNING user_id",
    )
    .bind(token::hash(raw))
    .fetch_optional(&mut *tx)
    .await?;
    let Some(user_id) = user_id else {
        return Ok(None);
    };
    let (email, was_confirmed): (String, bool) = sqlx::query_as(
        "UPDATE users u SET password_hash = $2, \
             email_verified_at = COALESCE(u.email_verified_at, now()), \
             registration_pending = false, updated_at = now() \
         FROM users old WHERE u.id = $1 AND old.id = u.id \
         RETURNING u.email, old.email_verified_at IS NOT NULL",
    )
    .bind(user_id)
    .bind(password_hash)
    .fetch_one(&mut *tx)
    .await?;
    // Other links of the account die with the old password.
    sqlx::query("DELETE FROM account_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    // The inbox owner gets the account back alone: a provider account
    // connected under another address, or any connected before the address
    // was confirmed, may be whoever knew or chose the old password.
    let providers_removed = sqlx::query(
        "DELETE FROM user_identities \
         WHERE user_id = $1 AND (NOT $2 OR email <> $3)",
    )
    .bind(user_id)
    .bind(was_confirmed)
    .bind(validate::canonical(&email))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let revoked =
        sqlx::query_scalar("DELETE FROM sessions WHERE user_id = $1 RETURNING token_hash")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
    Ok(Some(Reset {
        user_id,
        revoked,
        providers_removed,
    }))
}

/// What opening a change link did (GEL-273).
#[derive(Debug)]
pub struct EmailChange {
    pub user_id: Uuid,
    /// The address the account had, which gets the notice.
    pub old_email: String,
    pub new_email: String,
}

/// Uses up a live change link and moves the account to the link's address
/// in `tx`, confirmed: the link reached that inbox ([`user::set_email`]).
/// `None` for an unknown, expired or used link and for an account under
/// deletion; `ApiError::EmailTaken` when another account has the address
/// by now.
pub async fn change_email(
    tx: &mut PgConnection,
    raw: &str,
) -> Result<Option<EmailChange>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    let used: Option<(Uuid, String)> = sqlx::query_as(
        "DELETE FROM account_tokens \
         WHERE token_hash = $1 AND purpose = 'change_email' AND expires_at > now() \
         RETURNING user_id, new_email",
    )
    .bind(token::hash(raw))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user_id, new_email)) = used else {
        return Ok(None);
    };
    let old_email = user::set_email(tx, user_id, &new_email, true).await?;
    Ok(old_email.map(|old_email| EmailChange {
        user_id,
        old_email,
        new_email,
    }))
}
