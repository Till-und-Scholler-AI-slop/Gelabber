//! `/api/operator/accounts`: the page "Konten". Operators list accounts and
//! disable or enable them. A disabled account cannot sign in
//! (`auth::signed_in`), its cookies resolve to nobody (`session::SESSION_ROW`)
//! and disabling ends its sessions, sockets and media tickets at once. The
//! servers it owns stay as they are. Disabling takes a reason, may end on
//! its own and mails the account (`operator::measure`, GEL-176).
//!
//! Operators can also delete an account (GEL-179), the way its owner does
//! in the settings (`account::deletion`), after handing each server it owns
//! to a member or deleting it.
//!
//! With `API_ACCOUNT_RETENTION_DAYS` set, an account nobody used for that
//! long shows the day it is deleted (`account::retention`, GEL-183), and
//! the filter `due` lists those accounts.
//!
//! An account whose address was never confirmed (GEL-40) gets a new
//! confirmation mail here, or its address marked confirmed once the operator
//! checked with its owner. Marking it confirmed vouches for whoever chose
//! the password: that is why a provider sign-in refuses such an account
//! (`auth::oidc::link`, case 5).
//!
//! An owner who lost the authenticator app and the recovery codes gets in
//! again once an operator turns two-factor off (`auth::two_factor`,
//! GEL-258). The account gets a mail about it, so nobody does it unseen.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use super::access::{self, Operator};
use super::audit::{self, Action, Targets};
use super::measure::{self, Imposed, MeasureBody};
use super::messages;
use super::servers::{note, recipient};
use crate::account::deletion::{self, Handoff};
use crate::auth::{self, session, validate};
use crate::error::{ApiError, FieldErrors};
use crate::i18n::Locale;
use crate::json::Body;
use crate::limits::{self, MailBudget};
use crate::mail::Mail;
use crate::path::Id;
use crate::state::AppState;

/// Rows per page of the list.
pub const PAGE: i64 = 50;
/// Longest search text.
pub const QUERY_MAX: usize = 100;

/// One account as the operator sees it.
#[derive(Debug, Serialize)]
pub struct Account {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
    /// `active`, `pending` (registered while mail is on, address not
    /// confirmed yet), `unconfirmed` (registered while mail was off, never
    /// confirmed, and mail is on now: it cannot sign in until confirmed),
    /// `deactivated` (by its owner, GEL-287) or `disabled`, which wins.
    pub status: &'static str,
    /// Whether the address is confirmed, also while mail is off.
    pub email_verified: bool,
    pub disabled_at: Option<DateTime<Utc>>,
    pub disabled_reason: Option<String>,
    /// When the disabling ends on its own; `None`: no end date.
    pub disabled_until: Option<DateTime<Utc>>,
    /// Named in `API_OPERATOR_EMAILS` (and confirmed while mail is on).
    pub operator: bool,
    pub owned_servers: i64,
    /// Every server the account is a member of, its own included.
    pub member_servers: i64,
    pub live_sessions: i64,
    /// The day the retention rule deletes the unused account; `None` while
    /// none is set or the rule is off.
    pub deletion_due_on: Option<NaiveDate>,
    /// Official messages the operators sent it (GEL-191).
    pub messages_sent: i64,
    /// Whether signing in takes a code as well.
    pub two_factor: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    name: String,
    email: String,
    avatar_url: Option<String>,
    created_at: DateTime<Utc>,
    disabled_at: Option<DateTime<Utc>>,
    disabled_reason: Option<String>,
    disabled_until: Option<DateTime<Utc>>,
    deactivated: bool,
    pending: bool,
    verified: bool,
    owned_servers: i64,
    member_servers: i64,
    live_sessions: i64,
    retention_delete_on: Option<NaiveDate>,
    messages_sent: i64,
    two_factor: bool,
}

impl AccountRow {
    fn into_account(self, state: &AppState) -> Account {
        let status = if self.disabled_at.is_some() {
            "disabled"
        } else if self.deactivated {
            "deactivated"
        } else if self.pending {
            "pending"
        } else if !self.verified && state.mail.is_some() {
            "unconfirmed"
        } else {
            "active"
        };
        Account {
            operator: access::is_operator_address(state, &self.email, self.verified),
            email_verified: self.verified,
            id: self.id,
            name: self.name,
            email: self.email,
            avatar_url: self.avatar_url,
            created_at: self.created_at,
            status,
            disabled_at: self.disabled_at,
            disabled_reason: self.disabled_reason,
            disabled_until: self.disabled_until,
            owned_servers: self.owned_servers,
            member_servers: self.member_servers,
            live_sessions: self.live_sessions,
            deletion_due_on: self
                .retention_delete_on
                .filter(|_| state.account_retention_days.is_some()),
            messages_sent: self.messages_sent,
            two_factor: self.two_factor,
        }
    }
}

/// The account columns plus the counts, over `users u`; a macro so the
/// queries stay `&'static str` (`concat!`).
macro_rules! account_select {
    () => {
        "SELECT u.id, u.name, u.email, u.avatar_url, u.created_at, u.disabled_at, \
             u.disabled_reason, u.disabled_until, u.retention_delete_on, \
             u.deactivated_at IS NOT NULL AS deactivated, \
             (u.registration_pending AND u.email_verified_at IS NULL) AS pending, \
             u.email_verified_at IS NOT NULL AS verified, \
             (SELECT COUNT(*) FROM servers s WHERE s.owner_id = u.id) AS owned_servers, \
             (SELECT COUNT(*) FROM server_members m WHERE m.user_id = u.id) AS member_servers, \
             (SELECT COUNT(*) FROM sessions x \
                 WHERE x.user_id = u.id AND x.expires_at > now()) AS live_sessions, \
             (SELECT COUNT(*) FROM operator_messages o WHERE o.user_id = u.id) AS messages_sent, \
             EXISTS (SELECT 1 FROM user_totp t \
                 WHERE t.user_id = u.id AND t.confirmed_at IS NOT NULL) AS two_factor \
         FROM users u "
    };
}

/// The list's search (`$1`, an `ILIKE` pattern or NULL) and filter (`$2`),
/// and whether the retention rule is on (`$3`). An account under deletion
/// (`deleted_at`) is left out, and so is a bot (GEL-292), here and in every
/// action: its server's managers answer for it.
macro_rules! account_filter {
    () => {
        "WHERE u.deleted_at IS NULL AND u.kind = 'person' \
           AND ($1::text IS NULL \
             OR u.name ILIKE $1 ESCAPE '\\' OR u.email ILIKE $1 ESCAPE '\\' \
             OR u.username ILIKE $1 ESCAPE '\\' OR u.id::text ILIKE $1 ESCAPE '\\') \
           AND CASE $2 \
             WHEN 'disabled' THEN u.disabled_at IS NOT NULL \
             WHEN 'deactivated' THEN u.disabled_at IS NULL AND u.deactivated_at IS NOT NULL \
             WHEN 'pending' THEN u.disabled_at IS NULL AND u.deactivated_at IS NULL \
                 AND u.registration_pending AND u.email_verified_at IS NULL \
             WHEN 'unconfirmed' THEN u.disabled_at IS NULL AND u.deactivated_at IS NULL \
                 AND u.email_verified_at IS NULL \
             WHEN 'due' THEN $3 AND u.retention_delete_on IS NOT NULL \
             ELSE true END "
    };
}

/// Which accounts the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Disabled,
    /// Deactivated by their owners, not disabled as well.
    Deactivated,
    Pending,
    /// Every address not confirmed yet, pending registrations included.
    Unconfirmed,
    /// Due for deletion under the retention rule.
    Due,
}

impl Filter {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.unwrap_or("all") {
            "all" => Some(Self::All),
            "disabled" => Some(Self::Disabled),
            "deactivated" => Some(Self::Deactivated),
            "pending" => Some(Self::Pending),
            "unconfirmed" => Some(Self::Unconfirmed),
            "due" => Some(Self::Due),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Disabled => "disabled",
            Self::Deactivated => "deactivated",
            Self::Pending => "pending",
            Self::Unconfirmed => "unconfirmed",
            Self::Due => "due",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListParams {
    // Strings, so that a bad value is a field error, not axum's plain 400.
    q: Option<String>,
    filter: Option<String>,
    offset: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AccountPage {
    pub accounts: Vec<Account>,
    pub total: i64,
}

/// `q` for `ILIKE`: trimmed, `None` when empty, with `\`, `%` and `_`
/// matched literally.
pub(super) fn search_pattern(raw: Option<&str>, errors: &mut FieldErrors) -> Option<String> {
    let q = raw.unwrap_or_default().trim();
    if q.chars().count() > QUERY_MAX {
        errors.insert("q", "too_long");
        return None;
    }
    if q.chars().any(char::is_control) {
        // Postgres refuses NUL in text, which would answer 500.
        errors.insert("q", "invalid");
        return None;
    }
    if q.is_empty() {
        return None;
    }
    let mut pattern = String::with_capacity(q.len() + 2);
    pattern.push('%');
    for c in q.chars() {
        if matches!(c, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('%');
    Some(pattern)
}

/// A page start: a whole number from 0, default 0.
pub fn offset(raw: Option<&str>, errors: &mut FieldErrors) -> i64 {
    match raw.map(str::parse::<i64>) {
        None => 0,
        Some(Ok(value)) if value >= 0 => value,
        Some(_) => {
            errors.insert("offset", "invalid");
            0
        }
    }
}

/// `GET /api/operator/accounts?q=&filter=all|disabled|deactivated|pending|unconfirmed|due&offset=`:
/// newest first, [`PAGE`] at a time. `q` matches name, username, address or
/// account ID (which people copy for a support request).
async fn list(
    State(state): State<AppState>,
    op: Operator,
    Query(params): Query<ListParams>,
) -> Result<Json<AccountPage>, ApiError> {
    let mut errors = FieldErrors::new();
    let pattern = search_pattern(params.q.as_deref(), &mut errors);
    let filter = Filter::parse(params.filter.as_deref()).or_else(|| {
        errors.insert("filter", "invalid");
        None
    });
    let offset = offset(params.offset.as_deref(), &mut errors);
    validate::finish(errors)?;
    let filter = filter.expect("validated");

    let retention = state.account_retention_days.is_some();
    let total: i64 =
        sqlx::query_scalar(concat!("SELECT COUNT(*) FROM users u ", account_filter!()))
            .bind(&pattern)
            .bind(filter.as_str())
            .bind(retention)
            .fetch_one(&state.db)
            .await?;
    let rows: Vec<AccountRow> = sqlx::query_as(concat!(
        account_select!(),
        account_filter!(),
        "ORDER BY u.created_at DESC, u.id DESC LIMIT $4 OFFSET $5"
    ))
    .bind(&pattern)
    .bind(filter.as_str())
    .bind(retention)
    .bind(PAGE)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;

    let mut conn = state.db.acquire().await?;
    audit::record(
        &mut conn,
        &op,
        Action::AccountsList,
        Targets::default(),
        json!({
            "q": params.q.as_deref().map(str::trim).unwrap_or_default(),
            "filter": filter.as_str(),
            "offset": offset,
        }),
    )
    .await?;
    Ok(Json(AccountPage {
        accounts: rows
            .into_iter()
            .map(|row| row.into_account(&state))
            .collect(),
        total,
    }))
}

async fn load(
    state: &AppState,
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<Account>, ApiError> {
    let row: Option<AccountRow> = sqlx::query_as(concat!(
        account_select!(),
        "WHERE u.id = $1 AND u.deleted_at IS NULL AND u.kind = 'person'"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|row| row.into_account(state)))
}

/// The target row, locked for the change: its address, whether that is
/// confirmed, and whether it is disabled. `None` for an account under
/// deletion, which the console no longer shows.
///
/// `NO KEY UPDATE` orders disable, enable and deletion, and a server handed
/// to the account (`servers::account_usable` share-locks the row). It lets
/// rows that reference the account be written meanwhile: a socket's batch
/// may do that while it holds its session row, which disabling deletes.
async fn lock_target(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(String, bool, bool)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT email, email_verified_at IS NOT NULL, disabled_at IS NOT NULL \
         FROM users WHERE id = $1 AND deleted_at IS NULL AND kind = 'person' \
         FOR NO KEY UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// `POST /api/operator/accounts/{id}/disable` with a required reason and
/// an optional end date. Operators cannot disable themselves nor each
/// other: who is one is set by the deployment. An account that is disabled
/// already stays as it is, without an audit row or a mail; otherwise the
/// account gets [`Mail::AccountDisabled`].
async fn disable(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<MeasureBody>,
) -> Result<Json<Account>, ApiError> {
    let imposed = body.parse(Utc::now())?;

    let mut attempt = 1;
    let (revoked, to) = loop {
        match disable_once(&state, &op, id, &imposed).await? {
            Some(revoked) => break revoked,
            None if attempt < DISABLE_ATTEMPTS => {
                tracing::debug!(attempt, user_id = %id, "disabling met a socket in a deadlock, again");
                attempt += 1;
            }
            None => return Err(ApiError::Internal("disabling kept deadlocking".into())),
        }
    };

    // Closes at once what the deleted sessions still hold open; the sockets'
    // and leases' own session checks end them even if this is lost.
    session::disconnect(&state, &revoked, session::EndReason::Disabled).await;
    if let Some(to) = to {
        if imposed.message {
            let kind = crate::i18n::measure::Kind::Disabled;
            messages::after_measure(&state, &op, (id, to.1), kind, &imposed).await;
        }
        let mail = Mail::AccountDisabled {
            notice: measure::notice(&state, &imposed),
        };
        measure::send(&state, to, mail, id);
    }
    let mut conn = state.db.acquire().await?;
    let account = load(&state, &mut conn, id)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(account))
}

/// A socket holds its session row while it may lock the user row itself
/// (`presence::restore`), the reverse of the order here. The two can meet in
/// a deadlock; Postgres then aborts one side, and a fresh attempt finds the
/// socket's transaction done.
const DISABLE_ATTEMPTS: u32 = 3;

/// One attempt of [`disable`]: the hashes of the sessions it ended and,
/// when it disabled the account, where to mail it; or `None` when it met a
/// deadlock and was rolled back whole.
async fn disable_once(
    state: &AppState,
    op: &Operator,
    id: Uuid,
    imposed: &Imposed,
) -> Result<Option<Disabled>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (email, verified, disabled) = lock_target(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if id == op.user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "account", "self",
        )])));
    }
    if access::is_operator_address(state, &email, verified) {
        return Err(ApiError::Forbidden(
            "Operators are set in API_OPERATOR_EMAILS.",
        ));
    }
    let mut revoked = Vec::new();
    let mut to = None;
    if !disabled {
        sqlx::query(
            "UPDATE users SET disabled_at = now(), disabled_reason = $2, disabled_until = $3, \
                 updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(&imposed.reason)
        .bind(imposed.until)
        .execute(&mut *tx)
        .await?;
        // In the same transaction, like account deletion: the account is
        // never disabled with sessions left that sockets and voice leases
        // still renew on (#694).
        revoked = match sqlx::query_scalar(
            "DELETE FROM sessions WHERE user_id = $1 RETURNING token_hash",
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        {
            Ok(revoked) => revoked,
            Err(err) if deadlocked(&err) => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        audit::record(
            &mut tx,
            op,
            Action::AccountsDisable,
            Targets {
                user: Some(id),
                ..Targets::default()
            },
            json!({ "reason": imposed.reason, "until": imposed.until }),
        )
        .await?;
        to = recipient(&mut tx, id).await?;
    }
    tx.commit().await?;
    Ok(Some((revoked, to)))
}

/// What [`disable_once`] ended, and the account's address and language
/// when it disabled it.
type Disabled = (Vec<Vec<u8>>, Option<(String, Locale)>);

fn deadlocked(err: &sqlx::Error) -> bool {
    // 40P01 deadlock_detected.
    matches!(err, sqlx::Error::Database(db) if db.code().as_deref() == Some("40P01"))
}

/// `POST /api/operator/accounts/{id}/enable`. The account can sign in
/// again, and its reason and end date are gone; an account that is not
/// disabled stays as it is. Either way the call writes an audit row, with
/// `changed` saying which.
async fn enable(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<Account>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, _, disabled) = lock_target(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if disabled {
        sqlx::query(
            "UPDATE users SET disabled_at = NULL, disabled_reason = NULL, disabled_until = NULL, \
                 updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        &op,
        Action::AccountsEnable,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({ "changed": disabled }),
    )
    .await?;
    let account = load(&state, &mut tx, id).await?.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(Json(account))
}

/// `POST /api/operator/accounts/{id}/resend-confirmation`: mails the
/// account a new confirmation link, as a password sign-in would. Only for
/// an address that is not confirmed, of an account that is not disabled
/// (`422 {"account":"stale"}` otherwise: the page was out of date), and
/// only while mail is on (`422 {"mail":"unavailable"}`). The mail comes out
/// of the address's registration mails, so past five an hour the answer is
/// `429` and nothing is written.
async fn resend_confirmation(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<Account>, ApiError> {
    let Some(mailer) = state.mail.clone() else {
        return Err(ApiError::Validation(FieldErrors::from([(
            "mail",
            "unavailable",
        )])));
    };
    let mut tx = state.db.begin().await?;
    let (email, verified, disabled) = lock_target(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if verified || disabled {
        return Err(ApiError::Validation(FieldErrors::from([(
            "account", "stale",
        )])));
    }
    // Counted under the same form as the link a sign-in sends.
    let email = validate::canonical(&email);
    audit::record(
        &mut tx,
        &op,
        Action::AccountsResend,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({}),
    )
    .await?;
    let account = load(&state, &mut tx, id).await?.ok_or(ApiError::NotFound)?;
    limits::mail_reserved(&state, MailBudget::Registration, &email)
        .map_err(|retry_after| ApiError::RateLimited { retry_after })?;
    if let Err(err) = tx.commit().await {
        limits::mail_unsent(&state, MailBudget::Registration, &email);
        return Err(err.into());
    }
    auth::send_confirmation(&state, &mailer, id, &email);
    Ok(Json(account))
}

/// `POST /api/operator/accounts/{id}/confirm`: marks the address
/// confirmed, for an owner the operator checked with, and drops the
/// account's open confirmation links. The audit row's `changed` says
/// whether it was unconfirmed.
///
/// Only for an account registered while mail was off. A pending
/// registration answers `422 {"account":"pending"}`: anyone who registers
/// the address replaces its password (`user::insert_unverified_in`), so
/// neither the operator nor the owner can know whose password confirming
/// it would vouch for. Its owner gets a new link instead. A disabled
/// account stays unconfirmed (`422 {"account":"stale"}`), as its own link
/// would leave it.
async fn confirm(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<Account>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, verified, disabled) = lock_target(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if !verified {
        if disabled {
            return Err(ApiError::Validation(FieldErrors::from([(
                "account", "stale",
            )])));
        }
        // The row is locked, so no registration replaces it after this.
        let pending: bool =
            sqlx::query_scalar("SELECT registration_pending FROM users WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
        if pending {
            return Err(ApiError::Validation(FieldErrors::from([(
                "account", "pending",
            )])));
        }
        sqlx::query(
            "UPDATE users SET email_verified_at = now(), updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM account_tokens WHERE user_id = $1 AND purpose = 'verify_email'")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        info!(user_id = %id, "e-mail address confirmed by an operator");
    }
    audit::record(
        &mut tx,
        &op,
        Action::AccountsConfirm,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({ "changed": !verified }),
    )
    .await?;
    let account = load(&state, &mut tx, id).await?.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(Json(account))
}

/// `POST /api/operator/accounts/{id}/totp/disable`: turns two-factor off
/// for an owner who lost the app and the recovery codes, and mails the
/// account ([`Mail::TwoFactorDisabled`]). Sessions stay. Not for the
/// operator's own account (`422 {"account":"self"}`), which would go around
/// the code the settings ask for; another operator can do it. The audit
/// row's `changed` says whether it was on.
async fn turn_off_two_factor(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<Account>, ApiError> {
    let mut tx = state.db.begin().await?;
    lock_target(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if id == op.user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "account", "self",
        )])));
    }
    let changed = auth::two_factor::remove(&mut tx, id).await?;
    audit::record(
        &mut tx,
        &op,
        Action::AccountsTwoFactorOff,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({ "changed": changed }),
    )
    .await?;
    let to = recipient(&mut tx, id).await?;
    let account = load(&state, &mut tx, id).await?.ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    if changed && let Some(to) = to {
        measure::send(&state, to, Mail::TwoFactorDisabled, id);
    }
    Ok(Json(account))
}

/// What becomes of one server the account owns.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum ServerChoice {
    /// Hand it to the member `to`.
    Transfer {
        id: Uuid,
        to: Uuid,
    },
    Delete {
        id: Uuid,
    },
}

impl ServerChoice {
    fn server(self) -> Uuid {
        match self {
            Self::Transfer { id, .. } | Self::Delete { id } => id,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct DeleteBody {
    #[serde(default)]
    email: String,
    #[serde(default)]
    note: Option<String>,
    /// One choice per server the account owns.
    #[serde(default)]
    servers: Vec<ServerChoice>,
}

/// `POST /api/operator/accounts/{id}/delete`: deletes the account the way
/// `DELETE /api/me` does, with a note for the audit trail and the account's
/// address typed as a confirmation (`422 {"email": "wrong"}`). Operators
/// cannot delete themselves nor each other, as with disabling.
///
/// `servers` says, for each server the account owns, whether it goes to a
/// member (`transfer`, `to` a member who can sign in, otherwise
/// `422 {"servers": "not_member"}`) or is deleted. A list that does not
/// name each of them once answers `409 owns_servers` with the servers, so
/// the dialog can ask again. The servers, the account's first phase and the
/// audit row commit together; after that the members of each server hear of
/// it, a new owner gets [`crate::mail::Mail::ServerTransferred`], and the
/// purge mails the account's address as for a deletion of its own.
async fn delete(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<DeleteBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.db.begin().await?;
    let (email, verified): (String, bool) = sqlx::query_as(
        "SELECT email, email_verified_at IS NOT NULL FROM users \
         WHERE id = $1 AND deleted_at IS NULL AND kind = 'person'",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if id == op.user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "account", "self",
        )])));
    }
    if access::is_operator_address(&state, &email, verified) {
        return Err(ApiError::Forbidden(
            "Operators are set in API_OPERATOR_EMAILS.",
        ));
    }
    let mut errors = FieldErrors::new();
    let typed = body.email.trim();
    if typed.is_empty() {
        errors.insert("email", "required");
    } else if validate::canonical(typed) != validate::canonical(&email) {
        errors.insert("email", "wrong");
    }
    let note = note(body.note.as_deref(), &mut errors);
    validate::finish(errors)?;

    // In id order, the order every server lock is taken in here.
    let mut choices = body.servers;
    choices.sort_by_key(|choice| choice.server());
    let owned = deletion::owned_servers(&mut tx, id).await?;
    let mut owned_ids: Vec<Uuid> = owned.iter().map(|server| server.id).collect();
    owned_ids.sort_unstable();
    if choices.iter().map(|choice| choice.server()).ne(owned_ids) {
        return Err(ApiError::OwnsServers(owned));
    }

    let mut handoff = Handoff::default();
    let mut detail = Vec::new();
    for choice in choices {
        let server_id = choice.server();
        // Deleted or handed on since the list was read: ask again.
        let Some(server) = deletion::lock_owned(&mut tx, server_id, id).await? else {
            return Err(ApiError::OwnsServers(
                deletion::owned_servers(&mut tx, id).await?,
            ));
        };
        let name = &server.name;
        match choice {
            ServerChoice::Delete { .. } => {
                handoff.remove(&mut tx, &server).await?;
                detail.push(json!({ "id": server_id, "name": name, "action": "delete" }));
            }
            ServerChoice::Transfer { to, .. } => {
                let usable = to != id && handoff.hand_over(&mut tx, &server, to).await?;
                if !usable {
                    return Err(ApiError::Validation(FieldErrors::from([(
                        "servers",
                        "not_member",
                    )])));
                }
                detail
                    .push(json!({ "id": server_id, "name": name, "action": "transfer", "to": to }));
            }
        }
    }
    // Under deletion meanwhile: gone, as far as the console is concerned.
    let removed = deletion::mark_deleted(&mut tx, id, false)
        .await
        .map_err(|err| match err {
            ApiError::Unauthenticated => ApiError::NotFound,
            err => err,
        })?;
    audit::record(
        &mut tx,
        &op,
        Action::AccountsDelete,
        Targets {
            user: Some(id),
            ..Targets::default()
        },
        json!({ "note": note, "servers": detail }),
    )
    .await?;
    tx.commit().await?;

    handoff.finish(&state, id).await;
    deletion::finish(&state, id, &removed).await;
    info!(user_id = %id, operator_id = %op.user.id, "account deleted by an operator");
    Ok(StatusCode::NO_CONTENT)
}

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/operator/accounts", get(list))
        .route("/api/operator/accounts/{id}/delete", post(delete))
        .route("/api/operator/accounts/{id}/disable", post(disable))
        .route("/api/operator/accounts/{id}/enable", post(enable))
        .route(
            "/api/operator/accounts/{id}/resend-confirmation",
            post(resend_confirmation),
        )
        .route("/api/operator/accounts/{id}/confirm", post(confirm))
        .route(
            "/api/operator/accounts/{id}/totp/disable",
            post(turn_off_two_factor),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text_is_matched_literally() {
        let mut errors = FieldErrors::new();
        assert_eq!(
            search_pattern(Some("  50%_a\\b "), &mut errors).as_deref(),
            Some("%50\\%\\_a\\\\b%")
        );
        assert_eq!(search_pattern(Some("   "), &mut errors), None);
        assert_eq!(search_pattern(None, &mut errors), None);
        assert!(errors.is_empty());
        assert_eq!(search_pattern(Some(&"x".repeat(101)), &mut errors), None);
        assert_eq!(errors.get("q"), Some(&"too_long"));
        let mut errors = FieldErrors::new();
        assert!(search_pattern(Some(&"x".repeat(100)), &mut errors).is_some());
        assert_eq!(search_pattern(Some("a\0b"), &mut errors), None);
        assert_eq!(errors.get("q"), Some(&"invalid"));
    }

    #[test]
    fn offsets_are_whole_numbers_from_zero() {
        let mut errors = FieldErrors::new();
        assert_eq!(offset(None, &mut errors), 0);
        assert_eq!(offset(Some("50"), &mut errors), 50);
        assert!(errors.is_empty());
        offset(Some("-1"), &mut errors);
        assert_eq!(errors.get("offset"), Some(&"invalid"));
        let mut errors = FieldErrors::new();
        offset(Some("x"), &mut errors);
        assert_eq!(errors.get("offset"), Some(&"invalid"));
    }

    #[test]
    fn filters_are_closed() {
        assert_eq!(Filter::parse(None), Some(Filter::All));
        assert_eq!(Filter::parse(Some("pending")), Some(Filter::Pending));
        assert_eq!(Filter::parse(Some("disabled")), Some(Filter::Disabled));
        assert_eq!(
            Filter::parse(Some("deactivated")),
            Some(Filter::Deactivated)
        );
        assert_eq!(Filter::parse(Some("due")), Some(Filter::Due));
        assert_eq!(Filter::parse(Some("blocked")), None);
    }
}
