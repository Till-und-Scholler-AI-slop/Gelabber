//! A ceremony between its start and its finish (`passkey_ceremonies`,
//! migration 0095), and a desktop sign-in between the browser page and the
//! app's exchange.
//!
//! The client holds 256 random bits as hex, like a session cookie; only the
//! SHA-256 is stored. Each one lives [`TTL`] and is taken once: by its
//! finish, also when the finish then fails.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::types::Json;
use uuid::Uuid;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, PasskeyAuthentication, PasskeyRegistration,
};

use crate::error::ApiError;
use crate::token;

/// As long as the browser lets the prompt wait
/// (`webauthn_rs::DEFAULT_AUTHENTICATOR_TIMEOUT`).
pub const TTL: Duration = Duration::from_secs(5 * 60);

/// What a token stands for, with exactly what its finish needs.
pub(super) enum Ceremony {
    /// Adding a passkey to the signed-in account.
    Register {
        user_id: Uuid,
        state: PasskeyRegistration,
    },
    /// A sign-in without a name: the passkey tells whose account it is.
    SignIn(DiscoverableAuthentication),
    /// A passkey in place of the code, for the account of a two-factor
    /// ticket.
    SecondFactor {
        user_id: Uuid,
        state: PasskeyAuthentication,
    },
    /// A sign-in the browser page finished for the desktop app, which
    /// proves with its PKCE verifier that it asked for it.
    Desktop { user_id: Uuid, challenge: String },
}

/// A row as stored: kind, account, webauthn-rs state, desktop challenge.
type Row = (String, Option<Uuid>, Option<Json<Value>>, Option<String>);

impl Ceremony {
    fn into_row(self) -> Result<Row, ApiError> {
        Ok(match self {
            Self::Register { user_id, state } => (
                "register".into(),
                Some(user_id),
                Some(stored(&state)?),
                None,
            ),
            Self::SignIn(state) => ("sign_in".into(), None, Some(stored(&state)?), None),
            Self::SecondFactor { user_id, state } => (
                "second_factor".into(),
                Some(user_id),
                Some(stored(&state)?),
                None,
            ),
            Self::Desktop { user_id, challenge } => {
                ("desktop".into(), Some(user_id), None, Some(challenge))
            }
        })
    }

    fn from_row((kind, user_id, state, challenge): Row) -> Result<Self, ApiError> {
        Ok(match (kind.as_str(), user_id, state, challenge) {
            ("register", Some(user_id), Some(state), None) => Self::Register {
                user_id,
                state: loaded(state)?,
            },
            ("sign_in", None, Some(state), None) => Self::SignIn(loaded(state)?),
            ("second_factor", Some(user_id), Some(state), None) => Self::SecondFactor {
                user_id,
                state: loaded(state)?,
            },
            ("desktop", Some(user_id), None, Some(challenge)) => {
                Self::Desktop { user_id, challenge }
            }
            _ => {
                return Err(ApiError::Internal(format!(
                    "passkey ceremony of kind {kind} has the fields of another kind"
                )));
            }
        })
    }
}

fn stored(state: &impl Serialize) -> Result<Json<Value>, ApiError> {
    serde_json::to_value(state)
        .map(Json)
        .map_err(|err| ApiError::Internal(format!("passkey ceremony not serialized: {err}")))
}

fn loaded<T: DeserializeOwned>(Json(state): Json<Value>) -> Result<T, ApiError> {
    serde_json::from_value(state)
        .map_err(|err| ApiError::Internal(format!("passkey ceremony not readable: {err}")))
}

/// Stores `ceremony` and returns the token for its finish. Expired rows go
/// first.
pub(super) async fn start(db: &PgPool, ceremony: Ceremony) -> Result<String, ApiError> {
    let raw = token::generate();
    let (kind, user_id, state, challenge) = ceremony.into_row()?;
    sqlx::query(
        "WITH expired AS (DELETE FROM passkey_ceremonies WHERE expires_at <= now()) \
         INSERT INTO passkey_ceremonies \
             (token_hash, kind, user_id, state, desktop_challenge, expires_at) \
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
    )
    .bind(token::hash(&raw))
    .bind(kind)
    .bind(user_id)
    .bind(state)
    .bind(challenge)
    .bind(TTL.as_secs_f64())
    .execute(db)
    .await?;
    Ok(raw)
}

/// Takes the live ceremony of `raw` for good. `None` for an unknown,
/// expired or used token.
pub(super) async fn take(db: &PgPool, raw: &str) -> Result<Option<Ceremony>, ApiError> {
    if !token::is_valid(raw) {
        return Ok(None);
    }
    let row: Option<Row> = sqlx::query_as(
        "DELETE FROM passkey_ceremonies WHERE token_hash = $1 AND expires_at > now() \
         RETURNING kind, user_id, state, desktop_challenge",
    )
    .bind(token::hash(raw))
    .fetch_optional(db)
    .await?;
    row.map(Ceremony::from_row).transpose()
}
