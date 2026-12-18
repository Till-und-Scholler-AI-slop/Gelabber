//! Report notices (GEL-136): a reporter hears that their report or flag was
//! handled, never how. An operator closing a report ([`super::reports`],
//! and blocking or delisting a server in [`super::servers`]) and a
//! moderator marking a flag done (`servers::flags`) each leave one notice
//! for the reporter, in the transaction that closes it. The reported
//! server's owner, the author and the reported person get none.
//!
//! After the commit [`announce`] sends each notice to the reporter's
//! sockets (`rh`) and, when an operator closed the report, mails
//! [`Mail::ReportHandled`] to a confirmed address. `GET
//! /api/report-notices` lists the notices until the reporter dismisses
//! them, so an offline reporter sees them on the next load.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use tracing::{debug, info, warn};
use uuid::Uuid;

use super::reports::Kind;
use crate::auth;
use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::gateway::protocol::UserFrame;
use crate::i18n::Locale;
use crate::limits::{self, MailBudget};
use crate::mail::Mail;
use crate::path::Id;
use crate::state::AppState;

/// The most notices `GET /api/report-notices` returns, newest first.
const LISTED: i64 = 100;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{delete, get};
    axum::Router::new()
        .route("/api/report-notices", get(list))
        .route("/api/report-notices/{id}", delete(dismiss))
}

/// "Your report about {target_name} was handled", without outcome, status
/// or note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct ReportNotice {
    pub id: Uuid,
    pub target_kind: Kind,
    /// The server's name, the message author's name or the person's name.
    pub target_name: String,
    pub created_at: DateTime<Utc>,
}

/// A notice and the reporter it is for.
#[derive(Debug, sqlx::FromRow)]
pub struct Addressed {
    pub user_id: Uuid,
    #[sqlx(flatten)]
    pub notice: ReportNotice,
}

/// Who closed what the notices are about. Only an operator's closure is
/// mailed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedBy {
    Operator,
    Moderator,
}

/// One notice for the reporter of each closed report in `ids`; reports
/// whose reporter's account is gone get none. The name is the server's
/// current one (the listing snapshot's once the server is gone), the
/// message author's or the person's from the snapshot.
pub async fn for_reports(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<Addressed>, ApiError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "INSERT INTO report_notices (user_id, target_kind, target_name) \
         SELECT r.reporter_id, r.target_kind, \
                COALESCE(CASE r.target_kind \
                             WHEN 'server' THEN COALESCE(s.name, r.snapshot->>'name') \
                             WHEN 'message' THEN r.snapshot->'author'->>'name' \
                             ELSE r.snapshot->>'name' \
                         END, '') \
         FROM reports r LEFT JOIN servers s ON s.id = r.server_id \
         WHERE r.id = ANY($1) AND r.reporter_id IS NOT NULL \
         ORDER BY r.created_at, r.id \
         RETURNING user_id, id, target_kind, target_name, created_at",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?)
}

/// The notice for `reporter` that their flag on a message of `author_name`
/// was marked done.
pub async fn for_flag(
    conn: &mut PgConnection,
    reporter: Uuid,
    author_name: &str,
) -> Result<Addressed, ApiError> {
    Ok(sqlx::query_as(
        "INSERT INTO report_notices (user_id, target_kind, target_name) \
         VALUES ($1, $2, $3) \
         RETURNING user_id, id, target_kind, target_name, created_at",
    )
    .bind(reporter)
    .bind(Kind::Message)
    .bind(author_name)
    .fetch_one(&mut *conn)
    .await?)
}

/// After the commit: each notice to its reporter's sockets (`rh`), and for
/// an operator's closure the mail. Best effort: the notice is stored, so
/// the next `GET /api/report-notices` shows it anyway.
pub async fn announce(state: &AppState, notices: Vec<Addressed>, by: ClosedBy) {
    for Addressed { user_id, notice } in notices {
        if by == ClosedBy::Operator {
            mail(state, user_id, &notice);
        }
        let frame = UserFrame::ReportHandled { n: notice };
        if let Err(error) = state.gateway.publish_user(user_id, &frame).await {
            debug!(error = error.code(), %user_id, "report notice not announced");
        }
    }
}

/// Mails the notice to `user_id` in a background task, if the account has
/// a confirmed address, is enabled and the `Notice` budget allows it.
fn mail(state: &AppState, user_id: Uuid, notice: &ReportNotice) {
    let Some(mailer) = state.mail.clone() else {
        return;
    };
    let state = state.clone();
    let mail = Mail::ReportHandled {
        kind: notice.target_kind,
        name: notice.target_name.clone(),
    };
    mailer.spawn(async move {
        if let Err(err) = send(&state, user_id, mail).await {
            warn!(%user_id, kind = "report_handled", error = ?err, "report mail failed");
        }
    });
}

async fn send(state: &AppState, user_id: Uuid, mail: Mail) -> Result<(), ApiError> {
    let account: Option<(String, Locale)> = sqlx::query_as(
        "SELECT email, locale FROM users \
         WHERE id = $1 AND email_verified_at IS NOT NULL \
           AND disabled_at IS NULL AND deactivated_at IS NULL AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((email, locale)) = account else {
        return Ok(());
    };
    if limits::mail_allowed(state, MailBudget::Notice, &email) {
        info!(%user_id, kind = mail.kind(), "report mail");
        auth::send_mail_to(state, &email, locale, mail, MailBudget::Notice);
    }
    Ok(())
}

/// `GET /api/report-notices`: the caller's notices, newest first.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<ReportNotice>>, ApiError> {
    let notices = sqlx::query_as(
        "SELECT id, target_kind, target_name, created_at FROM report_notices \
         WHERE user_id = $1 ORDER BY created_at DESC, id DESC LIMIT $2",
    )
    .bind(user.id)
    .bind(LISTED)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(notices))
}

/// `DELETE /api/report-notices/{id}`: dismisses one of the caller's
/// notices; anyone else's, or an unknown one, is `404`.
async fn dismiss(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(id): Id,
) -> Result<StatusCode, ApiError> {
    let deleted = sqlx::query("DELETE FROM report_notices WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.db)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
