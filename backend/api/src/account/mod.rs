//! The account's own lifecycle (#519): `DELETE /api/me` deletes it.
//!
//! The route ([`delete_me`]) checks that it is really the owner and
//! refuses while they own servers. With `API_ACCOUNT_DELETION_GRACE_DAYS`
//! (default 14, GEL-291) it deactivates the account until then and mails
//! the date; signing in with `restore` cancels it. Then, or at once with
//! 0 days, phase one marks the row (`users.deleted_at`), ends every session
//! and removes sign-in tokens, memberships, invites and the data export.
//! From then on nobody can sign in to or address the account. Messages,
//! DMs, files and the row's contents go in the background ([`deletion`]).
//! `GET /api/me/deletion` tells the dialog the date a deletion now gets.
//!
//! `POST /api/me/deactivate` hides the account until its owner signs in
//! again ([`deactivation`], GEL-287), with the same checks.
//!
//! `/api/me/export` requests a data export and tells its state; the archive
//! is built in the background ([`export`]) and downloaded from
//! `/api/me/export/download` by the signed-in account only.
//!
//! With `API_ACCOUNT_RETENTION_DAYS` set, an account nobody used for that
//! long is warned and then deleted the same way ([`retention`]).

pub mod deactivation;
pub mod deletion;
pub mod export;
pub mod retention;

use std::time::SystemTime;

use axum::Router;
use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_RANGE, RANGE, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Redirect, Response};
use axum::routing::{delete, get, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};
use tracing::info;

use crate::auth::session::{self, CurrentSession, CurrentUser, EndReason};
use crate::auth::{self, LogoutResponse, Redacted, user, validate};
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::limits::{self, Guesser};
use crate::password;
use crate::state::AppState;
use crate::storage::{ObjectBody, StoreError};

use self::export::{ExportOptions, ExportView, can_request_at, export_columns};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/me", delete(delete_me))
        .route("/api/me/deletion", get(deletion_terms))
        .route("/api/me/deactivate", post(deactivate_me))
        .route("/api/me/export", get(export_status).post(request_export))
        .route("/api/me/export/download", get(download_export))
}

/// What deleting or deactivating the account takes ([`confirmed`]): the
/// account's password, or for an account without one (it signs in through
/// a provider) its e-mail address. `code` is a two-factor code, asked for
/// while that is on. A deletion's `keep_messages` keeps the person's
/// messages in servers for the others, without their name (GEL-291);
/// clients before v0.22 send none and promised that everything goes, so
/// none deletes them.
#[derive(Default, Deserialize)]
pub struct DeleteAccountBody {
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub keep_messages: Option<bool>,
}

impl std::fmt::Debug for DeleteAccountBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeleteAccountBody")
            .field("password", &Redacted)
            .field("email", &self.email)
            .field("code", &Redacted)
            .field("keep_messages", &self.keep_messages)
            .finish()
    }
}

/// `GET /api/me/deletion`: how many days a deletion waits
/// (`API_ACCOUNT_DELETION_GRACE_DAYS`) and the time one confirmed now would
/// be carried out, `null` for at once.
#[derive(Debug, Serialize)]
pub struct DeletionTerms {
    pub grace_days: u32,
    pub due_at: Option<DateTime<Utc>>,
}

async fn deletion_terms(
    State(state): State<AppState>,
    CurrentUser(_): CurrentUser,
) -> Json<DeletionTerms> {
    let grace_days = state.account_deletion_grace_days;
    Json(DeletionTerms {
        grace_days,
        due_at: due_at(grace_days),
    })
}

/// When a deletion confirmed now is carried out; `None` for at once.
fn due_at(grace_days: u32) -> Option<DateTime<Utc>> {
    (grace_days > 0).then(|| Utc::now() + chrono::Duration::days(i64::from(grace_days)))
}

/// Deletes the signed-in account once [`confirmed`] by its owner: after
/// the grace period, during which it is deactivated and a sign-in restores
/// it, or with no grace period at once. While the account owns a server
/// the answer is `409 owns_servers` with those servers.
///
/// Answers `202` with the cookies of a logout: the account is gone for
/// everyone at once, its data follows in the background.
async fn delete_me(
    State(state): State<AppState>,
    current: CurrentSession,
    Body(body): Body<DeleteAccountBody>,
) -> Result<Response, ApiError> {
    let user_id = current.user.id;
    let keep_messages = body.keep_messages.unwrap_or(false);
    let mut tx = confirmed(&state, &current, body).await?;
    match due_at(state.account_deletion_grace_days) {
        Some(due) => {
            let scheduled = deletion::schedule(&mut tx, user_id, due, keep_messages).await?;
            let count = scheduled.sessions.len();
            session::end(&state, tx, &scheduled.sessions, EndReason::Deleted).await?;
            deletion::mail_scheduled(&state, user_id, &scheduled, due);
            info!(%user_id, sessions = count, %due, keep_messages, "account deletion scheduled");
        }
        None => {
            let removed = deletion::mark_deleted(&mut tx, user_id, keep_messages).await?;
            tx.commit().await?;
            deletion::finish(&state, user_id, &removed).await;
        }
    }

    let (cookies, csrf_token) = auth::signed_out_cookies(&state);
    Ok((
        StatusCode::ACCEPTED,
        cookies,
        Json(LogoutResponse { csrf_token }),
    )
        .into_response())
}

/// Deactivates the signed-in account (GEL-287), once [`confirmed`] by its
/// owner, refused like a deletion while it owns a server. Every session
/// ends; the account keeps its data, and signing in with `restore: true`
/// brings it back ([`auth::after_first_factor`]).
///
/// Answers `200` with the cookies of a logout.
async fn deactivate_me(
    State(state): State<AppState>,
    current: CurrentSession,
    Body(body): Body<DeleteAccountBody>,
) -> Result<Response, ApiError> {
    let user_id = current.user.id;
    let mut tx = confirmed(&state, &current, body).await?;
    let sessions = deactivation::mark_deactivated(&mut tx, user_id).await?;
    let count = sessions.len();
    session::end(&state, tx, &sessions, EndReason::SignedOut).await?;
    info!(%user_id, sessions = count, "account deactivated");

    let (cookies, csrf_token) = auth::signed_out_cookies(&state);
    Ok((StatusCode::OK, cookies, Json(LogoutResponse { csrf_token })).into_response())
}

/// Checks that `current` is the account's owner before it is deleted or
/// deactivated. The password is checked like a password change: wrong
/// guesses count against the account's signed-in sessions like failed
/// logins. An account without a password types its address instead, from a
/// session signed in less than [`auth::REAUTH_WINDOW`] ago
/// (`403 reauth_required` otherwise). With two-factor on a code is checked
/// last, in the transaction returned for the step itself.
async fn confirmed<'a>(
    state: &'a AppState,
    current: &CurrentSession,
    body: DeleteAccountBody,
) -> Result<Transaction<'a, Postgres>, ApiError> {
    let user_id = current.user.id;
    let stored = user::password_hash_by_id(&state.db, user_id).await?;
    if stored.is_some() {
        if body.password.is_empty() {
            return Err(field("password", "required"));
        }
        let key = validate::canonical(&current.user.email);
        let guess = limits::login_attempt(state, &key, Guesser::Session)?;
        let ok = body.password.chars().count() <= validate::PASSWORD_MAX
            && password::verify(body.password, stored).await?;
        if !ok {
            return Err(field("password", "wrong"));
        }
        limits::login_succeeded(state, guess);
    } else {
        auth::recently_signed_in(current)?;
        let typed = body.email.trim();
        if typed.is_empty() {
            return Err(field("email", "required"));
        }
        if validate::canonical(typed) != validate::canonical(&current.user.email) {
            return Err(field("email", "wrong"));
        }
    }

    let mut tx = state.db.begin().await?;
    auth::two_factor::confirm_code(state, &mut tx, user_id, &body.code).await?;
    Ok(tx)
}

fn field(name: &'static str, code: &'static str) -> ApiError {
    ApiError::Validation(FieldErrors::from([(name, code)]))
}

/// `GET` and `POST /api/me/export`: the account's export, if any, whether
/// account mail is on (then a mail says when it is ready), and the largest
/// archive the server builds (`API_EXPORT_MAX_BYTES`).
#[derive(Debug, Serialize)]
pub struct ExportResponse {
    pub export: Option<ExportView>,
    pub mail: bool,
    pub max_bytes: u64,
}

/// The account's data export. A ready one past its retention is no longer
/// shown; the worker deletes it on its next pass.
async fn export_status(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<ExportResponse>, ApiError> {
    let export = sqlx::query_as::<_, ExportView>(concat!(
        "SELECT ",
        export_columns!(),
        " FROM account_exports \
         WHERE user_id = $1 AND NOT (state = 'ready' AND expires_at <= now())",
    ))
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?;
    Ok(Json(ExportResponse {
        export,
        mail: state.mail.is_some(),
        max_bytes: state.export_max_bytes,
    }))
}

/// Requests a data export of the parts the body names: `202` with it queued.
/// Without a body it holds everything, as clients before v0.22 ask for it
/// (remove in v0.23). One that is queued or being built answers
/// `409 export_pending`; a ready one younger than 24 h answers `429` until
/// then. A failed one, an older one or one past its retention is replaced,
/// and its archive deleted.
async fn request_export(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    body: Option<Body<ExportOptions>>,
) -> Result<(StatusCode, Json<ExportResponse>), ApiError> {
    let options = body.map(|Body(options)| options).unwrap_or_default();
    if options.is_empty() {
        return Err(field("options", "required"));
    }
    let mut tx = state.db.begin().await?;
    // A row that is not replaced is still locked by the conflict, so the
    // read below sees what kept it.
    let queued = sqlx::query_as::<_, ExportView>(concat!(
        "INSERT INTO account_exports (user_id, state, options) VALUES ($1, 'pending', $2) \
         ON CONFLICT (user_id) DO UPDATE SET state = 'pending', options = excluded.options, \
             requested_at = now(), attempts = 0, claim = NULL, claimed_until = NULL, \
             finished_at = NULL, expires_at = NULL, object_key = NULL, size_bytes = NULL, \
             failure = NULL \
         WHERE account_exports.state = 'failed' \
            OR (account_exports.state = 'ready' AND ",
        can_request_at!(),
        " <= now()) RETURNING ",
        export_columns!(),
    ))
    .bind(user.id)
    .bind(sqlx::types::Json(options))
    .fetch_optional(&mut *tx)
    .await?;
    let Some(queued) = queued else {
        // Seconds until a ready one may be replaced; `NULL` while one is built.
        let wait: Option<f64> = sqlx::query_scalar(concat!(
            "SELECT CASE WHEN state = 'ready' \
                    THEN EXTRACT(EPOCH FROM ",
            can_request_at!(),
            " - now())::float8 END FROM account_exports WHERE user_id = $1",
        ))
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
        tx.rollback().await?;
        return Err(match wait {
            Some(wait) => ApiError::RateLimited {
                retry_after: wait.ceil().max(1.0) as u64,
            },
            None => ApiError::ExportPending,
        });
    };
    tx.commit().await?;
    export::wake(&state);
    info!(user_id = %user.id, "data export requested");
    Ok((
        StatusCode::ACCEPTED,
        Json(ExportResponse {
            export: Some(queued),
            mail: state.mail.is_some(),
            max_bytes: state.export_max_bytes,
        }),
    ))
}

/// The ready archive, to save: a redirect to MinIO, or the bytes through
/// the API (proxy delivery, memory store), like an attachment download.
/// `404` while there is none.
async fn download_export(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    request_headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (key, size, finished_at): (String, i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT object_key, size_bytes, finished_at FROM account_exports \
         WHERE user_id = $1 AND state = 'ready' AND expires_at > now()",
    )
    .bind(user.id)
    .fetch_optional(&state.db)
    .await?
    .ok_or(ApiError::NotFound)?;
    let disposition = format!(
        "attachment; filename=\"gelabber-export-{}.zip\"",
        finished_at.format("%Y-%m-%d")
    );
    let range = request_headers
        .get(RANGE)
        .and_then(|value| value.to_str().ok());
    let body = state
        .store
        .serve(
            &key,
            "application/zip",
            Some(disposition.as_str()),
            range,
            SystemTime::now(),
        )
        .await;
    match body {
        Ok(ObjectBody::Redirect(url)) => {
            let mut response = Redirect::temporary(&url).into_response();
            let headers = response.headers_mut();
            headers.insert(VARY, HeaderValue::from_static("Cookie"));
            headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
            Ok(response)
        }
        Ok(ObjectBody::Stream(object)) => Ok(crate::attachments::streamed(
            &disposition,
            "application/zip",
            true,
            object,
        )),
        Err(StoreError::NotFound) => Err(ApiError::NotFound),
        Err(StoreError::RangeNotSatisfiable) => {
            let mut response = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{size}")) {
                response.headers_mut().insert(CONTENT_RANGE, value);
            }
            Ok(response)
        }
        Err(err) => Err(ApiError::Internal(format!("export download: {err}"))),
    }
}
