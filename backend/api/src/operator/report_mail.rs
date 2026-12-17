//! Report mails (GEL-172): an operator hears of new reports without opening
//! Betrieb. A new report mails at once; reports filed in the [`WINDOW_MINUTES`]
//! after a mail go out together in one mail when the window ends.
//!
//! `operator_preferences.report_mail_at` is when the operator's last report
//! mail went out, and reports filed after it are the next mail's count. A
//! [`sweep`] sends every mail that is due. It runs after each new report and
//! every [`SWEEP_EVERY`]; any API process may run it, because claiming the
//! stamp is one statement that only one of them wins.
//!
//! `PATCH /api/operator/preferences` turns the mails off and on for the
//! calling operator. Turning them on starts a fresh window, so nobody gets a
//! mail about the reports of the months they were off.

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::extract::State;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use super::access::{Operator, operator_accounts};
use crate::auth;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{self, MailBudget};
use crate::mail::Mail;
use crate::state::{AppState, Worker};

/// How often the worker looks for trailing mails.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// At most one report mail per operator in this many minutes.
const WINDOW_MINUTES: i32 = 15;

pub fn router() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/api/operator/preferences",
        axum::routing::patch(preferences),
    )
}

/// Whether `user_id` gets report mails; without a row, yes.
pub async fn wanted(state: &AppState, user_id: Uuid) -> Result<bool, ApiError> {
    let wanted: Option<bool> =
        sqlx::query_scalar("SELECT report_mail FROM operator_preferences WHERE user_id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(wanted.unwrap_or(true))
}

#[derive(Debug, Deserialize)]
pub struct PreferencesBody {
    // A value, so that a missing or wrong one is a field error.
    #[serde(default)]
    report_mail: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct Preferences {
    pub report_mail: bool,
}

/// `PATCH /api/operator/preferences` with `{"report_mail": bool}`.
async fn preferences(
    State(state): State<AppState>,
    op: Operator,
    Body(body): Body<PreferencesBody>,
) -> Result<Json<Preferences>, ApiError> {
    let report_mail = body
        .report_mail
        .as_ref()
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("report_mail", "invalid")])))?;
    let report_mail: bool = sqlx::query_scalar(
        "INSERT INTO operator_preferences AS p (user_id, report_mail) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO UPDATE SET report_mail = EXCLUDED.report_mail, \
             report_mail_at = CASE WHEN EXCLUDED.report_mail AND NOT p.report_mail \
                 THEN now() ELSE p.report_mail_at END \
         RETURNING report_mail",
    )
    .bind(op.user.id)
    .bind(report_mail)
    .fetch_one(&state.db)
    .await?;
    Ok(Json(Preferences { report_mail }))
}

/// A report was filed: sends the mails now due, after the response.
pub fn report_filed(state: &AppState) {
    let Some(mailer) = state.mail.clone() else {
        return;
    };
    let state = state.clone();
    mailer.spawn(async move {
        if let Err(err) = sweep(&state).await {
            warn!(error = ?err, "report mail failed");
        }
    });
}

/// Starts the worker once per process: every [`SWEEP_EVERY`] it sends the
/// trailing mails whose window ended.
pub fn start(state: AppState) {
    let Some(every) = state.workers.report_mail else {
        return;
    };
    if state
        .report_mail_worker_started
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state).await {
                Ok(()) => state.worker_passes.finished(Worker::ReportMail),
                Err(err) => warn!(error = ?err, "report mail sweep failed"),
            }
        }
    });
}

/// Mails every operator who wants report mails, had none in the window and
/// has reports filed since the last one (without a mail yet: in the last
/// window). Without account mail it does nothing.
pub async fn sweep(state: &AppState) -> Result<(), ApiError> {
    let Some(mailer) = state.mail.as_ref() else {
        return Ok(());
    };
    let operators = operator_accounts(state).await?;
    if operators.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = operators.iter().map(|operator| operator.id).collect();
    let due: Vec<(Uuid, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT o.id, p.report_mail_at FROM unnest($1::uuid[]) AS o(id) \
         LEFT JOIN operator_preferences p ON p.user_id = o.id \
         WHERE COALESCE(p.report_mail, true) \
           AND (p.report_mail_at IS NULL \
                OR p.report_mail_at <= now() - make_interval(mins => $2)) \
           AND EXISTS (SELECT 1 FROM reports r WHERE r.created_at > \
                COALESCE(p.report_mail_at, now() - make_interval(mins => $2)))",
    )
    .bind(&ids)
    .bind(WINDOW_MINUTES)
    .fetch_all(&state.db)
    .await?;
    let link = format!("{}/operator/reports", mailer.public_url());
    for (user_id, last) in due {
        let Some(operator) = operators.iter().find(|operator| operator.id == user_id) else {
            continue;
        };
        let Some(count) = claim(state, user_id, last).await? else {
            continue;
        };
        if count > 0 && limits::mail_allowed(state, MailBudget::Notice, &operator.email) {
            let mail = Mail::ReportNotice {
                count,
                link: link.clone(),
            };
            info!(%user_id, count, kind = mail.kind(), "report mail");
            auth::send_mail_to(
                state,
                &operator.email,
                operator.locale,
                mail,
                MailBudget::Notice,
            );
        }
    }
    Ok(())
}

/// Stamps the operator's mail as sent now if the stamp is still `last`, and
/// returns how many reports were filed since `last`. `None` when another
/// process claimed it first or the operator turned the mails off meanwhile.
async fn claim(
    state: &AppState,
    user_id: Uuid,
    last: Option<DateTime<Utc>>,
) -> Result<Option<i64>, ApiError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO operator_preferences AS p (user_id, report_mail_at) VALUES ($1, now()) \
         ON CONFLICT (user_id) DO UPDATE SET report_mail_at = now() \
             WHERE p.report_mail AND p.report_mail_at IS NOT DISTINCT FROM $2 \
         RETURNING (SELECT COUNT(*) FROM reports r WHERE r.created_at > \
             COALESCE($2, now() - make_interval(mins => $3)))",
    )
    .bind(user_id)
    .bind(last)
    .bind(WINDOW_MINUTES)
    .fetch_optional(&state.db)
    .await?)
}
