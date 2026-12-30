//! Reports: `POST /api/servers/{id}/reports` for the people who can see a
//! server, `POST /api/messages/{id}/reports` and `POST /api/users/{id}/reports`
//! for whoever reads the message or sees the profile card (GEL-131), and the
//! page "Meldungen" for operators (`/api/operator/reports`).
//!
//! Every report goes through [`file`], also the directory's report button
//! (discovery). One person has at most one open report per [`Target`];
//! filing again returns that one. Message and account reports keep a
//! snapshot of what the reporter saw, which outlives edits and deletion.
//! Reporters are shown only to operators; owners never see reports.
//! Blocking or delisting a server closes its open server reports as
//! `actioned` (`operator::servers`). A new report and every close tell the
//! operators' sockets ([`super::counts_changed`]); a new one also sends the
//! report mails that are due ([`super::report_mail`]). Every closure tells
//! the reporter ([`super::report_notices`]).

use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use tracing::info;
use uuid::Uuid;

use super::access::Operator;
use super::accounts::{PAGE, offset};
use super::audit::{self, Action, Targets};
use super::report_notices::{self, ClosedBy};
use crate::auth::session::CurrentUser;
use crate::auth::user::{PublicProfile, public_profile};
use crate::auth::validate;
use crate::directory::state_of;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::messages::{self, Author, Message, MessagingChannel};
use crate::path::Id;
use crate::servers::channel;
use crate::servers::member_profile::{self, ServerProfile};
use crate::servers::membership;
use crate::state::AppState;

/// Longest details of a report (the column's check).
pub const DETAILS_MAX: usize = 1000;
/// Longest note an operator leaves when closing a report (the column's check).
pub const NOTE_MAX: usize = 500;
/// Reports one account may file per [`REPORT_WINDOW`] (limiter bucket `report`).
pub const REPORTS_PER_HOUR: u32 = 10;
const REPORT_WINDOW: Duration = Duration::from_secs(3600);

/// The reasons a report may give (the column's check).
pub const REASONS: [&str; 5] = ["spam", "harassment", "sexual", "illegal", "other"];

pub fn router() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/servers/{id}/reports", post(create))
        .route("/api/messages/{id}/reports", post(report_message))
        .route("/api/users/{id}/reports", post(report_account))
        .route("/api/operator/reports", get(list))
        .route("/api/operator/reports/{id}/resolve", post(resolve))
}

/// What a report is about (`reports.target_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Kind {
    Server,
    Message,
    Account,
}

/// The server, message or account a report is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Server(Uuid),
    Message(Uuid),
    Account(Uuid),
}

impl Target {
    pub fn kind(self) -> Kind {
        match self {
            Self::Server(_) => Kind::Server,
            Self::Message(_) => Kind::Message,
            Self::Account(_) => Kind::Account,
        }
    }

    /// `reports.target_id`.
    pub fn id(self) -> Uuid {
        match self {
            Self::Server(id) | Self::Message(id) | Self::Account(id) => id,
        }
    }

    /// `reports.server_id`: set for server reports only.
    pub fn server_id(self) -> Option<Uuid> {
        match self {
            Self::Server(id) => Some(id),
            Self::Message(_) | Self::Account(_) => None,
        }
    }
}

/// A report to file. `reason` and `details` are checked by [`file`];
/// `snapshot` keeps what the reporter saw: the directory listing, if any,
/// for a server; always for a message or an account.
#[derive(Debug, Clone)]
pub struct NewReport {
    pub target: Target,
    pub reporter_id: Uuid,
    pub reason: String,
    pub details: Option<String>,
    pub snapshot: Option<serde_json::Value>,
}

/// The reason and the trimmed details of a report or a flag
/// (`servers::flags`), or the field errors.
pub(crate) fn checked(
    reason: &str,
    details: Option<&str>,
) -> Result<(&'static str, String), ApiError> {
    let mut errors = FieldErrors::new();
    let reason = REASONS.iter().copied().find(|known| *known == reason);
    if reason.is_none() {
        errors.insert("reason", "invalid");
    }
    let details = details.unwrap_or_default().trim();
    if details.chars().count() > DETAILS_MAX {
        errors.insert("details", "too_long");
    } else if validate::has_control(details) {
        errors.insert("details", "invalid");
    } else if details.is_empty() && reason == Some("other") {
        errors.insert("details", "required");
    }
    validate::finish(errors)?;
    Ok((reason.expect("validated"), details.to_owned()))
}

/// Files `report` on `conn`. Returns its id and whether it is new: when the
/// reporter already has an open report on the target, that one comes back
/// unchanged. The caller has checked that the reporter may see the target;
/// an unknown server or reporter is `404`.
pub async fn file(conn: &mut PgConnection, report: NewReport) -> Result<(Uuid, bool), ApiError> {
    let (reason, details) = checked(&report.reason, report.details.as_deref())?;
    let target = report.target;
    // The open report may be closed between the insert and the read; then
    // the next insert goes through.
    for _ in 0..3 {
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO reports \
                 (target_kind, target_id, server_id, reporter_id, reason, details, snapshot) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) \
             ON CONFLICT (target_kind, target_id, reporter_id) WHERE status = 'open' \
                 DO NOTHING \
             RETURNING id",
        )
        .bind(target.kind())
        .bind(target.id())
        .bind(target.server_id())
        .bind(report.reporter_id)
        .bind(reason)
        .bind(&details)
        .bind(&report.snapshot)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23503") => {
                ApiError::NotFound
            }
            _ => err.into(),
        })?;
        if let Some(id) = inserted {
            info!(report_id = %id, kind = ?target.kind(), target_id = %target.id(), "reported");
            return Ok((id, true));
        }
        let open: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM reports \
             WHERE target_kind = $1 AND target_id = $2 AND reporter_id = $3 \
                 AND status = 'open'",
        )
        .bind(target.kind())
        .bind(target.id())
        .bind(report.reporter_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(id) = open {
            return Ok((id, false));
        }
    }
    Err(ApiError::Internal(
        "report: the open report kept changing".to_owned(),
    ))
}

/// Counts one report of `user` against the `report` bucket (`429` past it).
/// The limiter is in memory, so with several API processes it counts per
/// process.
pub fn rate_limit(state: &AppState, user: Uuid) -> Result<(), ApiError> {
    state
        .limiter
        .hit("report", &user.to_string(), REPORTS_PER_HOUR, REPORT_WINDOW)
        .map_err(|retry_after| {
            state.metrics.rate_limited("report");
            ApiError::RateLimited { retry_after }
        })
}

#[derive(Debug, Deserialize)]
pub struct CreateBody {
    #[serde(default)]
    pub(crate) reason: Option<String>,
    #[serde(default)]
    pub(crate) details: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Filed {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
}

/// `POST /api/servers/{id}/reports`: `201` with a new report, `200` with the
/// reporter's open one. Members may report, and so may whoever can see the
/// server's directory listing; anyone else gets `404`, like every other
/// server route. The report keeps a snapshot of the listing the caller can
/// see (`directory::report_snapshot`), else of what members see of the
/// server.
async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<Filed>), ApiError> {
    let member = match membership::load(&state.db, server_id, user.id).await {
        Ok(member) => Some(member.server),
        Err(ApiError::NotFound) => None,
        Err(err) => return Err(err),
    };
    let snapshot = crate::directory::report_snapshot(&state, server_id, user.id)
        .await?
        .or_else(|| {
            member.map(|server| {
                serde_json::json!({
                    "name": server.name,
                    "icon_url": server.icon_url,
                    "banner_url": server.banner_url,
                    "description": server.description,
                })
            })
        })
        .ok_or(ApiError::NotFound)?;
    rate_limit(&state, user.id)?;
    submit(
        &state,
        Target::Server(server_id),
        user.id,
        body,
        Some(snapshot),
    )
    .await
}

/// A server and its name, in a message snapshot.
#[derive(Debug, Serialize)]
struct SnapshotServer {
    id: Uuid,
    name: String,
}

/// A channel in a message snapshot; a DM has no name. A post (GEL-272) has
/// its title there, empty without one (GEL-276).
#[derive(Debug, Serialize)]
struct SnapshotChannel {
    id: Uuid,
    name: Option<String>,
    /// The name of the post's forum. Reports from before v0.33 lack it.
    #[serde(skip_serializing_if = "Option::is_none")]
    forum_name: Option<String>,
}

/// A reported or flagged message as the reporter read it.
#[derive(Debug, Serialize)]
struct MessageSnapshot {
    message_id: Uuid,
    author: Author,
    content: String,
    /// The file names, in order.
    attachments: Vec<String>,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    /// `None` in a DM.
    server: Option<SnapshotServer>,
    channel: SnapshotChannel,
}

impl MessageSnapshot {
    /// `content` is the message's text with mentions as names, `forum_name`
    /// that of the post it is in.
    fn new(
        access: &MessagingChannel,
        message: Message,
        content: String,
        forum_name: Option<String>,
    ) -> Self {
        let (server, channel_name) = match access {
            MessagingChannel::Server { member, channel } => (
                Some(SnapshotServer {
                    id: member.server.id,
                    name: member.server.name.clone(),
                }),
                Some(channel.name.clone()),
            ),
            MessagingChannel::Dm { .. } | MessagingChannel::Group { .. } => (None, None),
        };
        Self {
            message_id: message.id,
            author: message.author,
            content,
            attachments: message
                .attachments
                .into_iter()
                .map(|attachment| attachment.filename)
                .collect(),
            created_at: message.created_at,
            edited_at: message.edited_at,
            server,
            channel: SnapshotChannel {
                id: message.channel_id,
                name: channel_name,
                forum_name,
            },
        }
    }
}

/// A reported person's profile card as the reporter saw it.
#[derive(Debug, Serialize)]
struct AccountSnapshot {
    id: Uuid,
    name: String,
    avatar_url: Option<String>,
    bio: Option<String>,
    pronouns: Option<String>,
    status_text: Option<String>,
    status_emoji: Option<String>,
    /// What the person showed in the server they were reported from
    /// (GEL-94), if anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    server_profile: Option<SnapshotServerProfile>,
}

#[derive(Debug, Serialize)]
struct SnapshotServerProfile {
    server: SnapshotServer,
    #[serde(flatten)]
    profile: ServerProfile,
}

impl AccountSnapshot {
    fn new(profile: PublicProfile, server_profile: Option<SnapshotServerProfile>) -> Self {
        Self {
            id: profile.id,
            name: profile.name,
            avatar_url: profile.avatar_url,
            bio: profile.card.bio,
            pronouns: profile.card.pronouns,
            status_text: profile.card.status_text,
            status_emoji: profile.card.status_emoji,
            server_profile,
        }
    }
}

/// `422` field `target: self`: nobody reports or flags themselves.
pub(crate) fn reported_self() -> ApiError {
    ApiError::Validation(FieldErrors::from([("target", "self")]))
}

/// `POST /api/messages/{id}/reports`: like the server route, for a message
/// the caller may read (`404` otherwise) and did not write. The report keeps
/// a [`MessageSnapshot`], so an edit or a deletion cannot hide it.
async fn report_message(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(message_id): Id,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<Filed>), ApiError> {
    let (access, message) = messages::message_for(&state.db, message_id, user.id).await?;
    rate_limit(&state, user.id)?;
    if message.author.id == user.id {
        return Err(reported_self());
    }
    let snapshot = message_snapshot(&state, &access, message).await?;
    submit(
        &state,
        Target::Message(message_id),
        user.id,
        body,
        Some(snapshot),
    )
    .await
}

/// The [`MessageSnapshot`] of `message`, read through `access`, as a report
/// or a flag (`servers::flags`) stores it. Mentions become names: the
/// operator may share no server with the people named.
pub(crate) async fn message_snapshot(
    state: &AppState,
    access: &MessagingChannel,
    message: Message,
) -> Result<serde_json::Value, ApiError> {
    let server = access.server_id();
    let content = match &message.poll {
        // The question and what there was to choose from, plain text.
        Some(poll) => std::iter::once(message.content.clone())
            .chain(
                poll.answers
                    .iter()
                    .map(|answer| format!("- {}", answer.text)),
            )
            .collect::<Vec<_>>()
            .join("\n"),
        None => crate::push::with_names(state, &message, server)
            .await?
            .stored(),
    };
    let forum_name = match access.post() {
        Some(post) => channel::get(&state.db, post.forum)
            .await?
            .map(|forum| forum.name),
        None => None,
    };
    Ok(
        serde_json::to_value(MessageSnapshot::new(access, message, content, forum_name))
            .expect("a snapshot is plain JSON"),
    )
}

/// A report's body with the server the reported person's card was open in.
#[derive(Debug, Deserialize)]
struct AccountBody {
    #[serde(flatten)]
    report: CreateBody,
    #[serde(default)]
    server_id: Option<Uuid>,
}

/// `POST /api/users/{id}/reports`: like the server route, for someone else
/// whose profile card the caller may see (`404` otherwise,
/// [`public_profile`]). The report keeps an [`AccountSnapshot`].
async fn report_account(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(account_id): Id,
    Body(body): Body<AccountBody>,
) -> Result<(StatusCode, Json<Filed>), ApiError> {
    let seen = public_profile(&state, user.id, account_id)
        .await?
        // An operator decides about accounts of people; a bot's messages and
        // its server can be reported.
        .filter(|seen| !seen.profile.bot)
        .ok_or(ApiError::NotFound)?;
    rate_limit(&state, user.id)?;
    if account_id == user.id {
        return Err(reported_self());
    }
    let shown = match body.server_id {
        Some(server) => shown_in(&state, user.id, account_id, server, seen.whole).await?,
        None => None,
    };
    let snapshot = serde_json::to_value(AccountSnapshot::new(seen.profile, shown))
        .expect("a snapshot is plain JSON");
    submit(
        &state,
        Target::Account(account_id),
        user.id,
        body.report,
        Some(snapshot),
    )
    .await
}

/// What `reporter` saw of `account` in `server` beyond the account's own
/// values; `None` when the person set nothing there.
async fn shown_in(
    state: &AppState,
    reporter: Uuid,
    account: Uuid,
    server: Uuid,
    whole: bool,
) -> Result<Option<SnapshotServerProfile>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let profile = member_profile::seen(&mut conn, reporter, account, server, whole)
        .await?
        .filter(|profile| *profile != ServerProfile::default());
    let Some(profile) = profile else {
        return Ok(None);
    };
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM servers WHERE id = $1")
        .bind(server)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(name.map(|name| SnapshotServerProfile {
        server: SnapshotServer { id: server, name },
        profile,
    }))
}

/// Files the report and answers it: `201` when new, `200` with the
/// reporter's open report on `target`.
async fn submit(
    state: &AppState,
    target: Target,
    reporter_id: Uuid,
    body: CreateBody,
    snapshot: Option<serde_json::Value>,
) -> Result<(StatusCode, Json<Filed>), ApiError> {
    let mut conn = state.db.acquire().await?;
    let (id, created) = file(
        &mut conn,
        NewReport {
            target,
            reporter_id,
            reason: body.reason.unwrap_or_default(),
            details: body.details,
            snapshot,
        },
    )
    .await?;
    let created_at: DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM reports WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
    let status = if created {
        super::counts_changed(state);
        super::report_mail::report_filed(state);
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(Filed { id, created_at })))
}

/// Someone named on a report or an invitation.
#[derive(Debug, Serialize)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
}

/// The reported server as it is now.
#[derive(Debug, Serialize)]
pub struct ReportedServer {
    pub id: Uuid,
    pub name: String,
    pub icon_url: Option<String>,
    pub blocked: bool,
    /// See [`state_of`].
    pub directory: &'static str,
    /// The calling operator is a member.
    pub member: bool,
}

/// One report as the operator sees it.
#[derive(Debug, Serialize)]
pub struct Report {
    pub id: Uuid,
    pub kind: Kind,
    /// The server, message or account id.
    pub target_id: Uuid,
    /// The reported server as it is now; `null` for other kinds.
    pub server: Option<ReportedServer>,
    /// `null` once the reporter's account is gone.
    pub reporter: Option<Person>,
    pub reason: String,
    pub details: String,
    /// `open`, `dismissed` or `actioned`.
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub resolved_by: Option<Person>,
    pub resolution_note: Option<String>,
    /// What the reporter saw: for a server its `name`, `icon_url`,
    /// `banner_url` and `description`, and what its listing adds
    /// (`language`, `join_mode`, `tag`, `tag_emoji`) when they could see
    /// one; `null` in reports from before v0.30 without a listing; for a
    /// message a [`MessageSnapshot`], for an account an [`AccountSnapshot`].
    pub snapshot: Option<serde_json::Value>,
}

#[derive(Debug, sqlx::FromRow)]
struct ReportRow {
    id: Uuid,
    target_kind: Kind,
    target_id: Uuid,
    server_id: Option<Uuid>,
    server_name: Option<String>,
    server_icon_url: Option<String>,
    server_blocked: bool,
    server_delisted: bool,
    server_listed: bool,
    server_member: bool,
    reporter_id: Option<Uuid>,
    reporter_name: Option<String>,
    reason: String,
    details: String,
    status: String,
    created_at: DateTime<Utc>,
    resolved_at: Option<DateTime<Utc>>,
    resolved_by: Option<Uuid>,
    resolved_by_name: Option<String>,
    resolution_note: Option<String>,
    snapshot: Option<serde_json::Value>,
}

pub(super) fn person(id: Option<Uuid>, name: Option<String>) -> Option<Person> {
    Some(Person {
        id: id?,
        name: name?,
    })
}

impl From<ReportRow> for Report {
    fn from(row: ReportRow) -> Self {
        let server = row
            .server_id
            .zip(row.server_name)
            .map(|(id, name)| ReportedServer {
                id,
                name,
                icon_url: row.server_icon_url,
                blocked: row.server_blocked,
                directory: state_of(row.server_delisted, row.server_listed),
                member: row.server_member,
            });
        Self {
            id: row.id,
            kind: row.target_kind,
            target_id: row.target_id,
            server,
            reporter: person(row.reporter_id, row.reporter_name),
            reason: row.reason,
            details: row.details,
            status: row.status,
            created_at: row.created_at,
            resolved_at: row.resolved_at,
            resolved_by: person(row.resolved_by, row.resolved_by_name),
            resolution_note: row.resolution_note,
            snapshot: row.snapshot,
        }
    }
}

/// The report columns plus server (server reports only) and people, over
/// `reports r`; `$1` is the calling operator. A macro so the queries stay
/// `&'static str`.
macro_rules! report_select {
    () => {
        "SELECT r.id, r.target_kind, r.target_id, r.server_id, s.name AS server_name, s.icon_url AS server_icon_url, \
             s.blocked_at IS NOT NULL AS server_blocked, \
             s.delisted_at IS NOT NULL AS server_delisted, \
             EXISTS (SELECT 1 FROM server_listings l \
                      WHERE l.server_id = s.id AND l.listed) AS server_listed, \
             EXISTS (SELECT 1 FROM server_members m \
                      WHERE m.server_id = s.id AND m.user_id = $1) AS server_member, \
             r.reporter_id, rep.name AS reporter_name, r.reason, r.details, r.status, \
             r.created_at, r.resolved_at, r.resolved_by, res.name AS resolved_by_name, \
             r.resolution_note, r.snapshot \
         FROM reports r \
         LEFT JOIN servers s ON s.id = r.server_id \
         LEFT JOIN users rep ON rep.id = r.reporter_id \
         LEFT JOIN users res ON res.id = r.resolved_by "
    };
}

/// Which reports the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Open,
    Closed,
}

impl Status {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw.unwrap_or("open") {
            "open" => Some(Self::Open),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListParams {
    // Strings, so that a bad value is a field error, not axum's plain 400.
    status: Option<String>,
    offset: Option<String>,
    server: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReportPage {
    pub reports: Vec<Report>,
    pub total: i64,
}

/// `GET /api/operator/reports?status=open|closed&server=&offset=`: open
/// reports oldest first, closed ones most recently closed first, [`PAGE`]
/// at a time. With `server`, only the server reports of that server.
async fn list(
    State(state): State<AppState>,
    op: Operator,
    Query(params): Query<ListParams>,
) -> Result<Json<ReportPage>, ApiError> {
    let mut errors = FieldErrors::new();
    let status = Status::parse(params.status.as_deref()).or_else(|| {
        errors.insert("status", "invalid");
        None
    });
    let offset = offset(params.offset.as_deref(), &mut errors);
    let server = match params.server.as_deref() {
        None => None,
        Some(raw) => {
            let server = Uuid::parse_str(raw).ok();
            if server.is_none() {
                errors.insert("server", "invalid");
            }
            server
        }
    };
    validate::finish(errors)?;
    let status = status.expect("validated");

    let (total, rows): (i64, Vec<ReportRow>) = match status {
        Status::Open => (
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM reports \
                 WHERE status = 'open' AND ($1::uuid IS NULL OR server_id = $1)",
            )
            .bind(server)
            .fetch_one(&state.db)
            .await?,
            sqlx::query_as(concat!(
                report_select!(),
                "WHERE r.status = 'open' AND ($2::uuid IS NULL OR r.server_id = $2) \
                 ORDER BY r.created_at, r.id LIMIT $3 OFFSET $4"
            ))
            .bind(op.user.id)
            .bind(server)
            .bind(PAGE)
            .bind(offset)
            .fetch_all(&state.db)
            .await?,
        ),
        Status::Closed => (
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM reports \
                 WHERE status <> 'open' AND ($1::uuid IS NULL OR server_id = $1)",
            )
            .bind(server)
            .fetch_one(&state.db)
            .await?,
            sqlx::query_as(concat!(
                report_select!(),
                "WHERE r.status <> 'open' AND ($2::uuid IS NULL OR r.server_id = $2) \
                 ORDER BY r.resolved_at DESC, r.id DESC LIMIT $3 OFFSET $4"
            ))
            .bind(op.user.id)
            .bind(server)
            .bind(PAGE)
            .bind(offset)
            .fetch_all(&state.db)
            .await?,
        ),
    };

    let mut conn = state.db.acquire().await?;
    audit::record(
        &mut conn,
        &op,
        Action::ReportsList,
        Targets {
            server,
            ..Targets::default()
        },
        json!({ "status": status.as_str(), "offset": offset }),
    )
    .await?;
    Ok(Json(ReportPage {
        reports: rows.into_iter().map(Report::from).collect(),
        total,
    }))
}

#[derive(Debug, Deserialize)]
pub struct ResolveBody {
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// The closing status and the trimmed note (empty is `None`), or the field
/// errors.
fn resolution(body: &ResolveBody) -> Result<(&'static str, Option<String>), ApiError> {
    let mut errors = FieldErrors::new();
    let status = match body.status.as_deref() {
        Some("dismissed") => Some("dismissed"),
        Some("actioned") => Some("actioned"),
        _ => {
            errors.insert("status", "invalid");
            None
        }
    };
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty());
    if let Some(note) = note {
        if note.chars().count() > NOTE_MAX {
            errors.insert("note", "too_long");
        } else if validate::has_control(note) {
            errors.insert("note", "invalid");
        }
    }
    validate::finish(errors)?;
    Ok((status.expect("validated"), note.map(str::to_owned)))
}

/// `POST /api/operator/reports/{id}/resolve` with `{"status":
/// "dismissed"|"actioned","note"?}`: closes an open report of any kind. It
/// changes nothing on the server, message or account; blocking, delisting
/// and disabling have their own routes. The audit row names the server of
/// a server report and the account of an account report. The reporter gets
/// a notice ([`report_notices`]).
async fn resolve(
    State(state): State<AppState>,
    op: Operator,
    Id(id): Id,
    Body(body): Body<ResolveBody>,
) -> Result<Json<Report>, ApiError> {
    let (status, note) = resolution(&body)?;
    let mut tx = state.db.begin().await?;
    let (current, target_kind, target_id, server_id): (String, Kind, Uuid, Option<Uuid>) =
        sqlx::query_as(
            "SELECT status, target_kind, target_id, server_id FROM reports \
             WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;
    if current != "open" {
        return Err(ApiError::Validation(FieldErrors::from([(
            "report", "closed",
        )])));
    }
    sqlx::query(
        "UPDATE reports SET status = $2, resolved_by = $3, resolved_at = now(), \
             resolution_note = $4 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .bind(op.user.id)
    .bind(&note)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &op,
        Action::ReportsResolve,
        Targets {
            report: Some(id),
            server: server_id,
            user: (target_kind == Kind::Account).then_some(target_id),
            ..Targets::default()
        },
        json!({ "status": status, "note": note }),
    )
    .await?;
    let notices = report_notices::for_reports(&mut tx, &[id]).await?;
    let row: ReportRow = sqlx::query_as(concat!(report_select!(), "WHERE r.id = $2"))
        .bind(op.user.id)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    super::counts_changed(&state);
    report_notices::announce(&state, notices, ClosedBy::Operator).await;
    Ok(Json(row.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(result: Result<impl std::fmt::Debug, ApiError>) -> FieldErrors {
        match result {
            Err(ApiError::Validation(fields)) => fields,
            other => panic!("expected field errors, got {other:?}"),
        }
    }

    #[test]
    fn reports_take_the_known_reasons_and_bounded_details() {
        for reason in REASONS.into_iter().filter(|reason| *reason != "other") {
            assert_eq!(checked(reason, None).unwrap(), (reason, String::new()));
        }
        assert_eq!(
            checked("other", Some("  Werbung\nüberall  ")).unwrap(),
            ("other", "Werbung\nüberall".to_owned())
        );
        assert_eq!(fields(checked("abuse", None))["reason"], "invalid");
        assert_eq!(fields(checked("", None))["reason"], "invalid");
        assert_eq!(fields(checked("other", None))["details"], "required");
        assert_eq!(fields(checked("other", Some("   ")))["details"], "required");
        assert!(checked("spam", Some(&"ä".repeat(DETAILS_MAX))).is_ok());
        assert_eq!(
            fields(checked("spam", Some(&"x".repeat(DETAILS_MAX + 1))))["details"],
            "too_long"
        );
        assert_eq!(fields(checked("spam", Some("a\0b")))["details"], "invalid");
    }

    #[test]
    fn resolutions_take_a_closing_status_and_a_bounded_note() {
        let body = |status: Option<&str>, note: Option<&str>| ResolveBody {
            status: status.map(str::to_owned),
            note: note.map(str::to_owned),
        };
        assert_eq!(
            resolution(&body(Some("dismissed"), Some("  passt  "))).unwrap(),
            ("dismissed", Some("passt".to_owned()))
        );
        assert_eq!(
            resolution(&body(Some("actioned"), Some(" "))).unwrap(),
            ("actioned", None)
        );
        for status in [None, Some("open"), Some("closed")] {
            assert_eq!(fields(resolution(&body(status, None)))["status"], "invalid");
        }
        assert_eq!(
            fields(resolution(&body(
                Some("dismissed"),
                Some(&"x".repeat(NOTE_MAX + 1))
            )))["note"],
            "too_long"
        );
        assert_eq!(
            fields(resolution(&body(Some("dismissed"), Some("a\u{7}"))))["note"],
            "invalid"
        );
    }

    #[test]
    fn statuses_are_closed() {
        assert_eq!(Status::parse(None), Some(Status::Open));
        assert_eq!(Status::parse(Some("closed")), Some(Status::Closed));
        assert_eq!(Status::parse(Some("dismissed")), None);
    }
}
