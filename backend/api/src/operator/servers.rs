//! `/api/operator/servers`: the page "Server". Operators list every server
//! of the instance, take one out of the directory or let it back in, block
//! or unblock it, and hand it to one of its members (GEL-179).
//!
//! A blocked server stays in its members' list (`blocked: true`), but
//! `membership::load` answers `403 server_blocked` to everything except
//! leaving and deleting it. Blocking ends every member's seat and
//! subscriptions at once (`err server_blocked`). Delisting and blocking
//! both close the server's open reports as `actioned`, and their reporters
//! get a notice (`report_notices`). Both take a reason, may end on their
//! own and mail the owner (`operator::measure`, GEL-176).

use axum::extract::{Query, State};
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use tracing::{info, warn};
use uuid::Uuid;

use super::access::Operator;
use super::accounts::{PAGE, offset, search_pattern};
use super::audit::{self, Action, Targets};
use super::measure::{self, MeasureBody};
use super::messages;
use super::report_notices::{self, Addressed, ClosedBy};
use crate::auth::validate;
use crate::directory::{requests, state_of};
use crate::error::{ApiError, FieldErrors};
use crate::gateway::Recheck;
use crate::i18n::{self, Locale};
use crate::json::Body;
use crate::mail::Mail;
use crate::path::Id;
use crate::servers::{self, access, membership, moderation};
use crate::state::AppState;

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/operator/servers", get(list))
        .route("/api/operator/servers/{id}/delist", post(delist))
        .route("/api/operator/servers/{id}/relist", post(relist))
        .route("/api/operator/servers/{id}/block", post(block))
        .route("/api/operator/servers/{id}/unblock", post(unblock))
        .route("/api/operator/servers/{id}/transfer", post(transfer))
        .route("/api/operator/servers/{id}/members", get(members))
}

/// The owner, so the operator can write to them.
#[derive(Debug, Serialize)]
pub struct Owner {
    pub id: Uuid,
    pub name: String,
    pub email: String,
}

/// One server as the operator sees it.
#[derive(Debug, Serialize)]
pub struct ServerAdmin {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub created_at: DateTime<Utc>,
    pub owner: Owner,
    pub members: i64,
    /// Bytes of the attachments of sent messages. Icons and link-preview
    /// images are not counted: their size is not stored.
    pub storage_bytes: i64,
    /// `off`, `listed` or `delisted`; see [`state_of`].
    pub directory: &'static str,
    pub open_reports: i64,
    pub blocked_at: Option<DateTime<Utc>>,
    pub blocked_reason: Option<String>,
    /// When the block ends on its own; `None`: no end date.
    pub blocked_until: Option<DateTime<Utc>>,
    pub delisted_reason: Option<String>,
    pub delisted_until: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
struct ServerRow {
    id: Uuid,
    name: String,
    icon_url: Option<String>,
    created_at: DateTime<Utc>,
    owner_id: Uuid,
    owner_name: String,
    owner_email: String,
    members: i64,
    storage_bytes: i64,
    delisted: bool,
    listed: bool,
    open_reports: i64,
    blocked_at: Option<DateTime<Utc>>,
    blocked_reason: Option<String>,
    blocked_until: Option<DateTime<Utc>>,
    delisted_reason: Option<String>,
    delisted_until: Option<DateTime<Utc>>,
}

impl From<ServerRow> for ServerAdmin {
    fn from(row: ServerRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            icon_url: row.icon_url,
            created_at: row.created_at,
            owner: Owner {
                id: row.owner_id,
                name: row.owner_name,
                email: row.owner_email,
            },
            members: row.members,
            storage_bytes: row.storage_bytes,
            directory: state_of(row.delisted, row.listed),
            open_reports: row.open_reports,
            blocked_at: row.blocked_at,
            blocked_reason: row.blocked_reason,
            blocked_until: row.blocked_until,
            delisted_reason: row.delisted_reason,
            delisted_until: row.delisted_until,
        }
    }
}

/// The server columns plus owner and counts, over `servers s` joined with
/// its owner `users o`; a macro so the queries stay `&'static str`.
macro_rules! server_select {
    () => {
        "SELECT s.id, s.name, s.icon_url, s.created_at, s.owner_id, \
             o.name AS owner_name, o.email AS owner_email, \
             (SELECT COUNT(*) FROM server_members m JOIN users u ON u.id = m.user_id \
                 WHERE m.server_id = s.id AND u.kind = 'person') AS members, \
             COALESCE((SELECT SUM(a.size_bytes) FROM attachments a \
                         JOIN channels c ON c.id = a.channel_id \
                        WHERE c.server_id = s.id AND a.message_id IS NOT NULL \
                          AND (NOT a.shared OR NOT EXISTS (SELECT 1 FROM attachments o \
                                  JOIN channels oc ON oc.id = o.channel_id \
                                 WHERE o.object_key = a.object_key AND o.id < a.id \
                                   AND oc.server_id = s.id))), 0)::bigint \
                 AS storage_bytes, \
             s.delisted_at IS NOT NULL AS delisted, \
             EXISTS (SELECT 1 FROM server_listings l \
                      WHERE l.server_id = s.id AND l.listed) AS listed, \
             (SELECT COUNT(*) FROM reports r \
                 WHERE r.server_id = s.id AND r.status = 'open') AS open_reports, \
             s.blocked_at, s.blocked_reason, s.blocked_until, \
             s.delisted_reason, s.delisted_until \
         FROM servers s JOIN users o ON o.id = s.owner_id "
    };
}

/// The list's search (`$1`, an `ILIKE` pattern or NULL: server name, owner
/// name or owner address), filter (`$2`) and owner (`$3`, or NULL).
/// `listed` matches [`state_of`]: the owner has it listed and no operator
/// delisted it.
macro_rules! server_filter {
    () => {
        "WHERE ($1::text IS NULL OR s.name ILIKE $1 ESCAPE '\\' \
             OR o.name ILIKE $1 ESCAPE '\\' OR o.email ILIKE $1 ESCAPE '\\') \
           AND CASE $2 \
             WHEN 'listed' THEN s.delisted_at IS NULL AND EXISTS (SELECT 1 \
                 FROM server_listings l WHERE l.server_id = s.id AND l.listed) \
             WHEN 'reported' THEN EXISTS (SELECT 1 FROM reports r \
                 WHERE r.server_id = s.id AND r.status = 'open') \
             WHEN 'blocked' THEN s.blocked_at IS NOT NULL \
             ELSE true END \
           AND ($3::uuid IS NULL OR s.owner_id = $3) "
    };
}

/// Which servers the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Listed,
    Reported,
    Blocked,
}

impl Filter {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.unwrap_or("all") {
            "all" => Some(Self::All),
            "listed" => Some(Self::Listed),
            "reported" => Some(Self::Reported),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Listed => "listed",
            Self::Reported => "reported",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListParams {
    // Strings, so that a bad value is a field error, not axum's plain 400.
    q: Option<String>,
    filter: Option<String>,
    offset: Option<String>,
    owner: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ServerPage {
    pub servers: Vec<ServerAdmin>,
    pub total: i64,
}

/// `GET /api/operator/servers?q=&filter=all|listed|reported|blocked&owner=&offset=`:
/// newest first, [`PAGE`] at a time. `owner` keeps the servers of one
/// account, all of them on one page, for deleting it.
async fn list(
    State(state): State<AppState>,
    op: Operator,
    Query(params): Query<ListParams>,
) -> Result<Json<ServerPage>, ApiError> {
    let mut errors = FieldErrors::new();
    let pattern = search_pattern(params.q.as_deref(), &mut errors);
    let filter = Filter::parse(params.filter.as_deref()).or_else(|| {
        errors.insert("filter", "invalid");
        None
    });
    let offset = offset(params.offset.as_deref(), &mut errors);
    let owner = match params.owner.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => raw.parse::<Uuid>().ok().or_else(|| {
            errors.insert("owner", "invalid");
            None
        }),
    };
    validate::finish(errors)?;
    let filter = filter.expect("validated");

    let total: i64 = sqlx::query_scalar(concat!(
        "SELECT COUNT(*) FROM servers s JOIN users o ON o.id = s.owner_id ",
        server_filter!()
    ))
    .bind(&pattern)
    .bind(filter.as_str())
    .bind(owner)
    .fetch_one(&state.db)
    .await?;
    let rows: Vec<ServerRow> = sqlx::query_as(concat!(
        server_select!(),
        server_filter!(),
        "ORDER BY s.created_at DESC, s.id DESC LIMIT $4 OFFSET $5"
    ))
    .bind(&pattern)
    .bind(filter.as_str())
    .bind(owner)
    // `LIMIT NULL`: the deletion dialog must name every server of the owner.
    .bind(owner.is_none().then_some(PAGE))
    .bind(offset)
    .fetch_all(&state.db)
    .await?;

    let mut detail = json!({
        "q": params.q.as_deref().map(str::trim).unwrap_or_default(),
        "filter": filter.as_str(),
        "offset": offset,
    });
    if let Some(owner) = owner {
        detail["owner"] = json!(owner);
    }
    let mut conn = state.db.acquire().await?;
    audit::record(
        &mut conn,
        &op,
        Action::ServersList,
        Targets::default(),
        detail,
    )
    .await?;
    Ok(Json(ServerPage {
        servers: rows.into_iter().map(ServerAdmin::from).collect(),
        total,
    }))
}

async fn load(conn: &mut PgConnection, id: Uuid) -> Result<ServerAdmin, ApiError> {
    let row: ServerRow = sqlx::query_as(concat!(server_select!(), "WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

/// The server row locked for the change: whether it is delisted and
/// whether it is blocked. `None` for an unknown id.
async fn lock(conn: &mut PgConnection, id: Uuid) -> Result<Option<(bool, bool)>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT delisted_at IS NOT NULL, blocked_at IS NOT NULL FROM servers \
         WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?)
}

/// Closes the server's open reports as `actioned` by `op`. Returns how many
/// and the notices for their reporters, which [`report_notices::announce`]
/// sends after the commit.
async fn action_reports(
    conn: &mut PgConnection,
    server_id: Uuid,
    op: &Operator,
) -> Result<(usize, Vec<Addressed>), ApiError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE reports SET status = 'actioned', resolved_by = $2, resolved_at = now() \
         WHERE server_id = $1 AND status = 'open' RETURNING id",
    )
    .bind(server_id)
    .bind(op.user.id)
    .fetch_all(&mut *conn)
    .await?;
    let notices = report_notices::for_reports(conn, &ids).await?;
    Ok((ids.len(), notices))
}

fn server_target(id: Uuid) -> Targets {
    Targets {
        server: Some(id),
        ..Targets::default()
    }
}

/// The required `note` of a transfer or an account deletion, for the audit
/// trail. Its error goes into `errors`.
pub(super) fn note(raw: Option<&str>, errors: &mut FieldErrors) -> String {
    match measure::text(raw, true) {
        Ok(note) => note.unwrap_or_default().to_owned(),
        Err(code) => {
            errors.insert("note", code);
            String::new()
        }
    }
}

/// `POST /api/operator/servers/{id}/delist` with a required reason and an
/// optional end date: out of the directory, and its owner cannot list it
/// again. Its open reports close as `actioned`, also when it was delisted
/// already. Every call writes an audit row; `changed` says whether it
/// delisted the server, and only then the owner gets
/// [`Mail::ServerDelisted`].
async fn delist(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<MeasureBody>,
) -> Result<Json<ServerAdmin>, ApiError> {
    let imposed = body.parse(Utc::now())?;
    let mut tx = state.db.begin().await?;
    let (delisted, _) = lock(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if !delisted {
        sqlx::query(
            "UPDATE servers SET delisted_at = now(), delisted_reason = $2, \
                 delisted_until = $3, updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(&imposed.reason)
        .bind(imposed.until)
        .execute(&mut *tx)
        .await?;
    }
    let (reports, notices) = action_reports(&mut tx, id, &op).await?;
    audit::record(
        &mut tx,
        &op,
        Action::ServersDelist,
        server_target(id),
        json!({
            "reason": imposed.reason,
            "until": imposed.until,
            "reports": reports,
            "changed": !delisted,
        }),
    )
    .await?;
    let server = load(&mut tx, id).await?;
    let owner = recipient(&mut tx, server.owner.id).await?;
    tx.commit().await?;
    if reports > 0 {
        super::counts_changed(&state);
    }
    report_notices::announce(&state, notices, ClosedBy::Operator).await;
    if !delisted {
        // Members no longer see that it is in the directory (GEL-168).
        access::publish_changed(&state, id).await;
    }
    if !delisted && let Some(owner) = owner {
        if imposed.message {
            let kind = i18n::measure::Kind::Delisted {
                server_name: &server.name,
            };
            let to = (server.owner.id, owner.1);
            messages::after_measure(&state, &op, to, kind, &imposed).await;
        }
        let notice = measure::notice(&state, &imposed);
        let mail = Mail::ServerDelisted {
            server_name: server.name.clone(),
            notice,
        };
        measure::send(&state, owner, mail, id);
    }
    Ok(Json(server))
}

/// `POST /api/operator/servers/{id}/relist`: clears the delisting with its
/// reason and end date. It does not list the server; a listing its owner did
/// not take back shows again.
async fn relist(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<ServerAdmin>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (delisted, _) = lock(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if delisted {
        sqlx::query(
            "UPDATE servers SET delisted_at = NULL, delisted_reason = NULL, \
                 delisted_until = NULL, updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    audit::record(
        &mut tx,
        &op,
        Action::ServersRelist,
        server_target(id),
        json!({ "changed": delisted }),
    )
    .await?;
    let server = load(&mut tx, id).await?;
    tx.commit().await?;
    if delisted {
        access::publish_changed(&state, id).await;
    }
    Ok(Json(server))
}

/// `POST /api/operator/servers/{id}/block` with a required reason and an
/// optional end date. Inside the server lock: set the block, close the open
/// reports, write the audit row. After the commit every member loses their
/// seat and subscriptions (`err server_blocked`), every socket rechecks,
/// and the owner gets [`Mail::ServerBlocked`].
async fn block(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<MeasureBody>,
) -> Result<Json<ServerAdmin>, ApiError> {
    let imposed = body.parse(Utc::now())?;
    let mut tx = membership::lock_server_bounded(&state.db, id, state.server_lock_wait).await?;
    let (_, blocked) = lock(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    let removal = if blocked {
        None
    } else {
        sqlx::query(
            "UPDATE servers SET blocked_at = now(), blocked_reason = $2, blocked_until = $3, \
                 updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .bind(&imposed.reason)
        .bind(imposed.until)
        .execute(&mut *tx)
        .await?;
        let members: Vec<Uuid> =
            sqlx::query_scalar("SELECT user_id FROM server_members WHERE server_id = $1")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        let channel_ids = moderation::channel_ids(&mut tx, id).await?;
        Some((members, channel_ids))
    };
    let (reports, notices) = action_reports(&mut tx, id, &op).await?;
    audit::record(
        &mut tx,
        &op,
        Action::ServersBlock,
        server_target(id),
        json!({
            "reason": imposed.reason,
            "until": imposed.until,
            "reports": reports,
            "changed": !blocked,
        }),
    )
    .await?;
    let server = load(&mut tx, id).await?;
    let owner = recipient(&mut tx, server.owner.id).await?;
    tx.commit().await?;
    if reports > 0 {
        super::counts_changed(&state);
    }
    report_notices::announce(&state, notices, ClosedBy::Operator).await;

    if let Some((members, channel_ids)) = removal {
        if let Some(owner) = owner {
            if imposed.message {
                let kind = i18n::measure::Kind::Blocked {
                    server_name: &server.name,
                };
                let to = (server.owner.id, owner.1);
                messages::after_measure(&state, &op, to, kind, &imposed).await;
            }
            let mail = Mail::ServerBlocked {
                server_name: server.name.clone(),
                notice: measure::notice(&state, &imposed),
            };
            measure::send(&state, owner, mail, id);
        }
        // The block holds whatever happens here: `membership::load` refuses
        // the server. This ends what members still hold open.
        if let Err(err) =
            moderation::after_removal_with(&state, id, &members, &channel_ids, "server_blocked")
                .await
        {
            warn!(server_id = %id, error = err.code(), "members of a blocked server not removed");
        }
        state.gateway.announce_recheck(Recheck::Server(id)).await;
    }
    Ok(Json(server))
}

/// `POST /api/operator/servers/{id}/unblock`: only clears the block, with
/// its reason and end date.
/// Members get the server back with their next fetch; whoever answers its
/// requests to join hears how many wait.
async fn unblock(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
) -> Result<Json<ServerAdmin>, ApiError> {
    let mut tx = state.db.begin().await?;
    let (_, blocked) = lock(&mut tx, id).await?.ok_or(ApiError::NotFound)?;
    if blocked {
        sqlx::query(
            "UPDATE servers SET blocked_at = NULL, blocked_reason = NULL, blocked_until = NULL, \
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
        Action::ServersUnblock,
        server_target(id),
        json!({ "changed": blocked }),
    )
    .await?;
    let server = load(&mut tx, id).await?;
    tx.commit().await?;
    if blocked {
        requests::publish_queue(&state, id).await;
    }
    Ok(Json(server))
}

/// One member who could take a server over, for the operator's picker.
#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct Candidate {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Candidates {
    pub members: Vec<Candidate>,
}

#[derive(Debug, Deserialize)]
pub struct MembersParams {
    q: Option<String>,
}

/// `GET /api/operator/servers/{id}/members?q=`: the members who could own
/// the server, by name, [`PAGE`] at most: not its owner, and able to sign
/// in (neither under deletion nor disabled) and not deactivated by their
/// owner (`servers::hand_over` refuses them). `q` matches name or address.
async fn members(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Query(params): Query<MembersParams>,
) -> Result<Json<Candidates>, ApiError> {
    let mut errors = FieldErrors::new();
    let pattern = search_pattern(params.q.as_deref(), &mut errors);
    validate::finish(errors)?;
    let mut conn = state.db.acquire().await?;
    let owner: Uuid = sqlx::query_scalar("SELECT owner_id FROM servers WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ApiError::NotFound)?;
    let members: Vec<Candidate> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.avatar_url \
         FROM server_members m JOIN users u ON u.id = m.user_id \
         WHERE m.server_id = $1 AND m.user_id <> $2 \
           AND u.deleted_at IS NULL AND u.disabled_at IS NULL AND u.deactivated_at IS NULL \
           AND u.kind = 'person' \
           AND ($3::text IS NULL \
             OR u.name ILIKE $3 ESCAPE '\\' OR u.email ILIKE $3 ESCAPE '\\') \
         ORDER BY u.name, u.id LIMIT $4",
    )
    .bind(id)
    .bind(owner)
    .bind(&pattern)
    .bind(PAGE)
    .fetch_all(&mut *conn)
    .await?;
    audit::record(
        &mut conn,
        &op,
        Action::ServersMembers,
        server_target(id),
        json!({ "q": params.q.as_deref().map(str::trim).unwrap_or_default() }),
    )
    .await?;
    Ok(Json(Candidates { members }))
}

#[derive(Debug, Deserialize)]
pub struct TransferBody {
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// `POST /api/operator/servers/{id}/transfer` with the new owner and a
/// required note. The new owner must be a member who can sign in
/// (`422 {"user_id": "not_member"}` otherwise); the former owner stays a
/// member, as with the owner's own transfer. Unlike that route this one
/// also hands over a blocked server: the block limits what the owner may
/// do, not the operators. After the commit the new owner and the former
/// one get [`Mail::ServerTransferred`].
async fn transfer(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<TransferBody>,
) -> Result<Json<ServerAdmin>, ApiError> {
    let mut errors = FieldErrors::new();
    let raw = body.user_id.as_deref().map(str::trim).unwrap_or_default();
    let target = match raw.parse::<Uuid>() {
        _ if raw.is_empty() => Err("required"),
        Ok(target) => Ok(target),
        Err(_) => Err("invalid"),
    }
    .map_err(|code| errors.insert("user_id", code))
    .ok();
    let note = note(body.note.as_deref(), &mut errors);
    validate::finish(errors)?;
    let target = target.expect("validated");

    let mut tx = state.db.begin().await?;
    let (name, from): (String, Uuid) =
        sqlx::query_as("SELECT name, owner_id FROM servers WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;
    if target == from {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "invalid",
        )])));
    }
    if servers::hand_over(&mut tx, id, target).await?.is_none() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id",
            "not_member",
        )])));
    }
    // The former owner now holds only the base role and their own roles.
    if access::former_owner_lost_voice(&mut tx, id, from).await? {
        state.gateway.revoke_voice_access(&[from], id).await?;
    }
    audit::record(
        &mut tx,
        &op,
        Action::ServersTransfer,
        Targets {
            user: Some(target),
            server: Some(id),
            ..Targets::default()
        },
        json!({ "note": note, "from": from, "to": target }),
    )
    .await?;
    let new_owner = recipient(&mut tx, target).await?;
    let former_owner = recipient(&mut tx, from).await?;
    let server = load(&mut tx, id).await?;
    tx.commit().await?;

    servers::announce_owner(&state, id, from, target).await;
    if let Some(to) = new_owner {
        mail_transferred(&state, to, id, &name, true);
    }
    if let Some(to) = former_owner {
        mail_transferred(&state, to, id, &name, false);
    }
    Ok(Json(server))
}

/// The address and language of an account not under deletion.
pub(crate) async fn recipient(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Option<(String, Locale)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT email, locale FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// Sends [`Mail::ServerTransferred`] after the response, while account
/// mail is on.
pub(crate) fn mail_transferred(
    state: &AppState,
    (email, locale): (String, Locale),
    server_id: Uuid,
    server_name: &str,
    to_you: bool,
) {
    let Some(mailer) = state.mail.clone() else {
        return;
    };
    let mail = Mail::ServerTransferred {
        server_id,
        server_name: server_name.to_owned(),
        to_you,
    };
    mailer.clone().spawn(async move {
        match mailer.send(&email, &mail, locale).await {
            Ok(()) => info!(%server_id, kind = mail.kind(), "server mail sent"),
            Err(err) => warn!(%server_id, kind = mail.kind(), error = %err, "server mail failed"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_are_closed() {
        assert_eq!(Filter::parse(None), Some(Filter::All));
        assert_eq!(Filter::parse(Some("listed")), Some(Filter::Listed));
        assert_eq!(Filter::parse(Some("reported")), Some(Filter::Reported));
        assert_eq!(Filter::parse(Some("blocked")), Some(Filter::Blocked));
        assert_eq!(Filter::parse(Some("disabled")), None);
    }
}
