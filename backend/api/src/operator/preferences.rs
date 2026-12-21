//! What each operator set for themselves: `PATCH
//! /api/operator/preferences`, and in `GET /api/operator` with the rest of
//! the bootstrap. No row in `operator_preferences` means the defaults.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::patch;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::access::{Operator, is_operator_address};
use crate::auth::validate;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/operator/preferences", patch(update))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, FromRow)]
pub struct Preferences {
    /// A mail for new reports ([`super::report_mail`]).
    pub report_mail: bool,
    /// The operator badge on their profile card (GEL-106).
    pub profile_badge: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            report_mail: true,
            profile_badge: false,
        }
    }
}

pub async fn of(state: &AppState, user_id: Uuid) -> Result<Preferences, ApiError> {
    let set: Option<Preferences> = sqlx::query_as(
        "SELECT report_mail, profile_badge FROM operator_preferences WHERE user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(set.unwrap_or_default())
}

/// Whether the profile of `user_id` carries the operator badge: they
/// switched it on and are an operator now. Never for an account that is
/// disabled, deactivated or deleted.
pub async fn shows_badge(state: &AppState, user_id: Uuid) -> Result<bool, ApiError> {
    if state.operators.is_empty() {
        return Ok(false);
    }
    let account: Option<(String, bool)> = sqlx::query_as(
        "SELECT u.email, u.email_verified_at IS NOT NULL FROM operator_preferences p \
         JOIN users u ON u.id = p.user_id \
         WHERE p.user_id = $1 AND p.profile_badge AND u.disabled_at IS NULL \
             AND u.deactivated_at IS NULL AND u.deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    Ok(account.is_some_and(|(email, verified)| is_operator_address(state, &email, verified)))
}

/// Any subset; a field left out stays as it is.
#[derive(Debug, Deserialize)]
struct PreferencesBody {
    // Values, so that a wrong one is a field error.
    #[serde(default, deserialize_with = "crate::profile::present")]
    report_mail: Option<Option<Value>>,
    #[serde(default, deserialize_with = "crate::profile::present")]
    profile_badge: Option<Option<Value>>,
}

/// `PATCH /api/operator/preferences`. A body with none of the fields is
/// refused as one without `report_mail`, once the only field. Turning the
/// report mails on starts a fresh window (`report_mail_at`).
async fn update(
    State(state): State<AppState>,
    op: Operator,
    Body(body): Body<PreferencesBody>,
) -> Result<Json<Preferences>, ApiError> {
    let mut errors = FieldErrors::new();
    if body.report_mail.is_none() && body.profile_badge.is_none() {
        errors.insert("report_mail", "invalid");
    }
    let mut switch = |field: &'static str, sent: Option<Option<Value>>| {
        let on = sent.as_ref()?.as_ref().and_then(Value::as_bool);
        if on.is_none() {
            errors.insert(field, "invalid");
        }
        on
    };
    let report_mail = switch("report_mail", body.report_mail);
    let profile_badge = switch("profile_badge", body.profile_badge);
    validate::finish(errors)?;

    let defaults = Preferences::default();
    let saved: Preferences = sqlx::query_as(
        "INSERT INTO operator_preferences AS p (user_id, report_mail, profile_badge) \
         VALUES ($1, COALESCE($2, $4), COALESCE($3, $5)) \
         ON CONFLICT (user_id) DO UPDATE SET \
             report_mail = COALESCE($2, p.report_mail), \
             profile_badge = COALESCE($3, p.profile_badge), \
             report_mail_at = CASE WHEN $2 AND NOT p.report_mail \
                 THEN now() ELSE p.report_mail_at END \
         RETURNING report_mail, profile_badge",
    )
    .bind(op.user.id)
    .bind(report_mail)
    .bind(profile_badge)
    .bind(defaults.report_mail)
    .bind(defaults.profile_badge)
    .fetch_one(&state.db)
    .await?;
    if profile_badge.is_some() {
        // Open profiles are read again.
        crate::profile::publish_changed(&state, &op.user).await;
    }
    Ok(Json(saved))
}
