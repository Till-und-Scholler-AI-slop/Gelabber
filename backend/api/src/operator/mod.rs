//! `/api/operator/*`: the instance operators' area "Betrieb" (v0.10, #517).
//! Every route goes through the [`Operator`] extractor: `401` without a
//! session, `404` for anyone who is not an operator. The one route outside
//! the area, `POST /api/servers/{id}/reports`, lives in [`reports`] beside
//! the operators' side of reports, and `GET /api/notice` in [`notice`]
//! beside publishing it.

pub mod access;
pub mod accounts;
pub mod admission;
pub mod audit;
pub mod invitations;
pub mod notice;
pub mod reports;
pub mod servers;
pub mod usage;

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use serde::Serialize;

use crate::config::RegistrationMode;
use crate::error::ApiError;
use crate::state::AppState;

pub use self::access::Operator;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/operator", get(overview))
        .merge(accounts::router())
        .merge(invitations::router())
        .merge(notice::router())
        .merge(servers::router())
        .merge(reports::router())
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
}

async fn overview(
    State(state): State<AppState>,
    _op: Operator,
) -> Result<Json<Overview>, ApiError> {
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
    }))
}
