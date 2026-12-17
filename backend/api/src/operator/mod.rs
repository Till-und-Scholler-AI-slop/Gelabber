//! `/api/operator/*`: the instance operators' area "Betrieb" (v0.10, #517).
//! Every route goes through the [`Operator`] extractor: `401` without a
//! session, `404` for anyone who is not an operator. The one route outside
//! the area, `POST /api/servers/{id}/reports`, lives in [`reports`] beside
//! the operators' side of reports, `GET /api/notice` in [`notice`]
//! beside publishing it, the reporters' notices that a report was
//! handled in [`report_notices`], and an account's official messages from
//! the operators (`/api/me/operator-messages`) in [`messages`].

pub mod access;
pub mod accounts;
pub mod admission;
pub mod audit;
pub mod invitations;
pub mod measure;
pub mod messages;
pub mod notice;
pub mod report_mail;
pub mod report_notices;
pub mod reports;
pub mod servers;
pub mod usage;

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use serde::Serialize;
use tracing::warn;

use crate::config::{RegistrationMode, StartupWarning};
use crate::error::ApiError;
use crate::gateway::protocol::UserFrame;
use crate::state::AppState;

pub use self::access::Operator;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/operator", get(overview))
        .merge(accounts::router())
        .merge(invitations::router())
        .merge(messages::router())
        .merge(notice::router())
        .merge(report_mail::router())
        .merge(servers::router())
        .merge(reports::router())
        .merge(report_notices::router())
        .merge(usage::router())
}

/// `GET /api/operator`: what the area needs before its first page. The web
/// client refetches it for the reports and feedback badges, so it writes no
/// audit row.
#[derive(Debug, Serialize)]
pub struct Overview {
    pub registration: RegistrationMode,
    pub mail: bool,
    /// The newest mail this API process handed to the relay failed
    /// (GEL-40); `gelabber_mail_failed_total` counts them all.
    pub mail_failing: bool,
    pub open_reports: i64,
    /// Feedback entries that are open (#542); pending ones are not.
    pub open_feedback: i64,
    /// This operator gets report mails ([`report_mail`]).
    pub report_mail: bool,
    /// What the API warned about at start (GEL-172).
    pub warnings: Arc<[StartupWarning]>,
}

async fn overview(State(state): State<AppState>, op: Operator) -> Result<Json<Overview>, ApiError> {
    let open_reports: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM reports WHERE status = 'open'")
            .fetch_one(&state.db)
            .await?;
    let open_feedback: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM feedback WHERE status = 'open'")
            .fetch_one(&state.db)
            .await?;
    Ok(Json(Overview {
        registration: state.registration,
        mail: state.mail.is_some(),
        mail_failing: state.mail.as_ref().is_some_and(|mail| mail.last_failed()),
        open_reports,
        open_feedback,
        report_mail: report_mail::wanted(&state, op.user.id).await?,
        warnings: state.startup_warnings.clone(),
    }))
}

/// What waits for the operators changed: a report was filed or closed, a
/// feedback entry opened, was done or deleted. Every socket of every
/// operator gets [`UserFrame::OperatorCounts`] and fetches the overview
/// again. Call it after the commit; it publishes in a task of its own, best
/// effort.
pub fn counts_changed(state: &AppState) {
    if state.operators.is_empty() {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        match access::operator_accounts(&state).await {
            Ok(operators) => {
                for operator in operators {
                    crate::dms::publish(&state, operator.id, UserFrame::OperatorCounts).await;
                }
            }
            Err(err) => warn!(error = ?err, "operator counts not published"),
        }
    });
}
