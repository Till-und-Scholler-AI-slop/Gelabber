//! Kick, ban, unban (issue #15). They need `moderate_members` (v0.10; before,
//! `manage_server`). Kick and ban reach only members ranked below the caller
//! (GEL-317, [`membership::Rank`]); the owner reaches everyone. A ban row
//! survives membership, so an invite cannot bring the user back, and it
//! reaches an account that is no member. Pruning (GEL-126) kicks every
//! inactive member the caller could kick one by one, sparing role holders
//! unless asked; it bans nobody. A timeout (GEL-113) keeps a member ranked
//! below the caller from writing, reacting and voice for a while
//! (`Permissions::TIMEOUT`); like a ban it outlives the membership. Each of
//! these writes server audit entries (GEL-140); kick, ban and timeout take
//! an optional reason. A ban keeps its reason and can delete the member's
//! last hour, day or week of messages in the server (GEL-118).
//!
//! `POST .../bans` and `POST .../kicks` (GEL-121) ban or remove up to
//! [`validate::MEMBERS_MAX`] accounts in one transaction. [`decide`] splits
//! the targets into allowed and refused; a refused one does not fail the
//! call but comes back in `refused`. The single `ban` and `kick` are the same
//! steps for one target and answer its [`Refusal`] with an error.

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, post, put};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, Postgres, Transaction};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::directory::requests;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{EventKind, Recheck, publish_server};
use crate::json::Body;
use crate::messages;
use crate::path::{Id, Ids};
use crate::servers::access;
use crate::servers::audit::{self, Action, Changes, Entry};
use crate::servers::membership::{self, Membership, Rank};
use crate::servers::permissions::Permission;
use crate::servers::stats::{self, Tally};
use crate::servers::validate;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/kick", post(kick_member))
        .route("/api/servers/{id}/kicks", post(kick_members))
        .route("/api/servers/{id}/ban", post(ban_member))
        .route("/api/servers/{id}/bans", get(list_bans).post(ban_members))
        .route(
            "/api/servers/{id}/prune",
            get(count_prunable).post(prune_members),
        )
        .route(
            "/api/servers/{id}/bans/{user_id}",
            axum::routing::delete(unban_member),
        )
        .route(
            "/api/servers/{id}/members/{user_id}/timeout",
            put(set_timeout).delete(lift_timeout),
        )
}

#[derive(Debug, Deserialize)]
pub struct TargetBody {
    #[serde(default)]
    pub user_id: String,
    /// Why, for the audit log (GEL-140) and the ban (GEL-118). Optional, up
    /// to 500 characters.
    pub reason: Option<String>,
    /// Ban only: how far back from the ban to delete the member's messages
    /// in the server, 0 or one of [`DELETE_WINDOWS`].
    #[serde(default)]
    pub delete_messages_seconds: i64,
}

/// A bulk ban or kick: [`TargetBody`] with a list of ids for `user_id`.
#[derive(Debug, Deserialize)]
pub struct TargetsBody {
    /// Account ids, read by [`parse_targets`].
    pub user_ids: Option<serde_json::Value>,
    pub reason: Option<String>,
    /// Ban only, as in [`TargetBody`].
    #[serde(default)]
    pub delete_messages_seconds: i64,
}

/// What a bulk ban did: the accounts banned and those refused, both sorted.
#[derive(Debug, Serialize)]
pub struct Banned {
    pub banned: Vec<Uuid>,
    pub refused: Vec<Uuid>,
}

/// What a bulk kick did: the members removed and those refused, both sorted.
#[derive(Debug, Serialize)]
pub struct Kicked {
    pub kicked: Vec<Uuid>,
    pub refused: Vec<Uuid>,
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Ban {
    pub user_id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    /// `None` once the account that issued the ban was deleted; the ban
    /// stays (migration 0034).
    pub banned_by: Option<Uuid>,
    /// `None` once that account was deleted.
    pub banned_by_name: Option<String>,
    pub banned_at: DateTime<Utc>,
    pub reason: Option<String>,
}

/// Which members a prune removes: those inactive for `days`, one of
/// [`PRUNE_DAYS`], and with `roles` also those holding a custom role.
#[derive(Debug, Deserialize)]
pub struct PruneParams {
    #[serde(default)]
    pub days: i32,
    #[serde(default)]
    pub roles: bool,
}

#[derive(Debug, Serialize)]
pub struct PruneCount {
    pub count: usize,
}

/// The choices the dialog offers.
const PRUNE_DAYS: [i32; 3] = [7, 30, 90];

/// How far back a ban may delete messages, in seconds: an hour, a day, a
/// week. The ban dialog offers these.
const DELETE_WINDOWS: [i64; 3] = [3600, 86_400, 604_800];

/// The ban's message window: `None` for 0, deleting nothing.
fn delete_window(seconds: i64) -> Result<Option<TimeDelta>, ApiError> {
    if seconds == 0 {
        return Ok(None);
    }
    if !DELETE_WINDOWS.contains(&seconds) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "delete_messages_seconds",
            "invalid",
        )])));
    }
    Ok(Some(TimeDelta::seconds(seconds)))
}

#[derive(Debug, Deserialize)]
pub struct TimeoutBody {
    /// One of [`TIMEOUT_SECONDS`]; any other value is `seconds: invalid`.
    #[serde(default)]
    pub seconds: serde_json::Value,
    pub reason: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TimeoutView {
    pub timeout_until: DateTime<Utc>,
}

/// The lengths the dialog offers: 60 seconds, 5 and 10 minutes, an hour, a
/// day, a week.
const TIMEOUT_SECONDS: [i64; 6] = [60, 300, 600, 3600, 86400, 604800];

/// What a refused [`Refusal::Caller`] or [`Refusal::Owner`] (kick, ban) and
/// [`guard_target`] (timeout, voice GEL-145, nickname GEL-91) answer when the caller names
/// themselves or the owner.
pub(crate) struct Refusals {
    own: &'static str,
    owner: &'static str,
}

const KICK_OR_BAN: Refusals = Refusals {
    own: "You cannot kick or ban yourself.",
    owner: "The server owner cannot be kicked or banned.",
};

/// What a kick or ban of a bot (GEL-292) answers.
const BOT: &str = "Delete the bot in the server settings instead.";

const TIMEOUT: Refusals = Refusals {
    own: "You cannot give yourself a timeout.",
    owner: "The server owner cannot get a timeout.",
};

/// A nickname reset (GEL-91): a member changes their own with
/// `PATCH .../members/me`.
pub(crate) const NICKNAME: Refusals = Refusals {
    own: "Change your own nickname instead of resetting it.",
    owner: "The server owner's nickname cannot be reset.",
};

/// Voice moderation (GEL-145): disconnect, move, mute and deafen.
pub(crate) const VOICE: Refusals = Refusals {
    own: "You cannot moderate your own voice.",
    owner: "The server owner's voice cannot be moderated.",
};

pub(crate) fn parse_target(raw: &str) -> Result<Uuid, ApiError> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "required",
        )])));
    }
    value.parse().map_err(|_| ApiError::NotFound)
}

/// The ids of a bulk call: missing or empty is `required`, anything but a
/// list of UUID strings `invalid`, more than [`validate::MEMBERS_MAX`]
/// distinct ids `too_many`.
fn parse_targets(raw: Option<&serde_json::Value>) -> Result<Vec<Uuid>, ApiError> {
    let code = match validate::distinct_ids(raw) {
        None => "invalid",
        Some(ids) if ids.is_empty() => "required",
        Some(ids) if ids.len() > validate::MEMBERS_MAX => "too_many",
        Some(ids) => return Ok(ids),
    };
    Err(ApiError::Validation(FieldErrors::from([(
        "user_ids", code,
    )])))
}

/// The server lock and the caller's membership, once they may moderate.
async fn moderator(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(Transaction<'_, Postgres>, Membership), ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user_id).await?;
    actor.require(Permission::ModerateMembers)?;
    Ok((tx, actor))
}

async fn kick_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetBody>,
) -> Result<StatusCode, ApiError> {
    let (mut tx, actor) = moderator(&state, server_id, user.id).await?;
    let target_id = parse_target(&body.user_id)?;
    let reason = audit::reason(body.reason.as_deref())?;
    let decision = decide(&mut tx, &actor, Removal::Kick, &[target_id]).await?;
    decision.require_none_refused()?;
    kick(&state, tx, &actor, &decision.allowed, reason.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn kick_members(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetsBody>,
) -> Result<Json<Kicked>, ApiError> {
    let (mut tx, actor) = moderator(&state, server_id, user.id).await?;
    let target_ids = parse_targets(body.user_ids.as_ref())?;
    let reason = audit::reason(body.reason.as_deref())?;
    let decision = decide(&mut tx, &actor, Removal::Kick, &target_ids).await?;
    kick(&state, tx, &actor, &decision.allowed, reason.as_deref()).await?;
    Ok(Json(Kicked {
        refused: decision.refused_ids(),
        kicked: decision.allowed,
    }))
}

async fn ban_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetBody>,
) -> Result<StatusCode, ApiError> {
    let (mut tx, actor) = moderator(&state, server_id, user.id).await?;
    let target_id = parse_target(&body.user_id)?;
    let reason = audit::reason(body.reason.as_deref())?;
    let window = delete_window(body.delete_messages_seconds)?;
    let decision = decide(&mut tx, &actor, Removal::Ban, &[target_id]).await?;
    decision.require_none_refused()?;
    ban(
        &state,
        tx,
        &actor,
        &decision.allowed,
        reason.as_deref(),
        window,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn ban_members(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<TargetsBody>,
) -> Result<Json<Banned>, ApiError> {
    let (mut tx, actor) = moderator(&state, server_id, user.id).await?;
    let target_ids = parse_targets(body.user_ids.as_ref())?;
    let reason = audit::reason(body.reason.as_deref())?;
    let window = delete_window(body.delete_messages_seconds)?;
    let decision = decide(&mut tx, &actor, Removal::Ban, &target_ids).await?;
    ban(
        &state,
        tx,
        &actor,
        &decision.allowed,
        reason.as_deref(),
        window,
    )
    .await?;
    Ok(Json(Banned {
        refused: decision.refused_ids(),
        banned: decision.allowed,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    Kick,
    Ban,
}

/// Where a target stands, as [`decide`] reads it under the server lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// No account has this id.
    NoAccount,
    /// A bot, of this server or of another one (GEL-292).
    Bot,
    /// An account that is no member of the server.
    Outsider,
    Member(Rank),
}

/// Why a kick or ban does not reach a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Caller,
    Owner,
    /// Bots are deleted, not kicked or banned.
    Bot,
    /// A member not ranked below the caller (GEL-317).
    Ranked,
    /// A kick of someone who is no member, a ban of an id with no account.
    Absent,
}

impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Caller => ApiError::Forbidden(KICK_OR_BAN.own),
            Refusal::Owner => ApiError::Forbidden(KICK_OR_BAN.owner),
            Refusal::Bot => ApiError::Forbidden(BOT),
            Refusal::Ranked => ApiError::RoleHierarchy,
            Refusal::Absent => ApiError::NotFound,
        }
    }
}

/// The targets of one call, split; both lists sorted by id.
#[derive(Debug, Default)]
struct Decision {
    allowed: Vec<Uuid>,
    refused: Vec<(Uuid, Refusal)>,
}

impl Decision {
    /// The single kick and ban answer a refused target with its error.
    fn require_none_refused(&self) -> Result<(), ApiError> {
        match self.refused.first() {
            Some(&(_, refusal)) => Err(refusal.into()),
            None => Ok(()),
        }
    }

    fn refused_ids(&self) -> Vec<Uuid> {
        self.refused.iter().map(|&(id, _)| id).collect()
    }
}

/// Whom of `target_ids` the caller may kick or ban.
async fn decide(
    db: &mut PgConnection,
    actor: &Membership,
    removal: Removal,
    target_ids: &[Uuid],
) -> Result<Decision, ApiError> {
    let rows: Vec<(Uuid, bool, bool, bool, Option<i32>)> = sqlx::query_as(
        "SELECT t.id, \
                EXISTS (SELECT 1 FROM users u WHERE u.id = t.id AND u.deleted_at IS NULL), \
                EXISTS (SELECT 1 FROM users u WHERE u.id = t.id AND u.kind = 'bot'), \
                EXISTS (SELECT 1 FROM server_members m \
                         WHERE m.server_id = $1 AND m.user_id = t.id), \
                server_member_top_position($1, t.id) \
           FROM unnest($2::uuid[]) AS t(id) \
          ORDER BY t.id",
    )
    .bind(actor.server.id)
    .bind(target_ids)
    .fetch_all(db)
    .await?;
    let mut decision = Decision::default();
    for (id, account, bot, member, top) in rows {
        let standing = match (account, member) {
            _ if bot => Standing::Bot,
            (_, true) => Standing::Member(top.map_or(Rank::Base, Rank::Role)),
            (true, false) => Standing::Outsider,
            (false, false) => Standing::NoAccount,
        };
        match refusal(actor, removal, id, standing) {
            Some(refusal) => decision.refused.push((id, refusal)),
            None => decision.allowed.push(id),
        }
    }
    Ok(decision)
}

/// Never the caller, never the owner, a member only when ranked below the
/// caller; a kick needs a member, a ban an account.
fn refusal(actor: &Membership, removal: Removal, id: Uuid, standing: Standing) -> Option<Refusal> {
    if id == actor.user_id {
        return Some(Refusal::Caller);
    }
    if id == actor.server.owner_id {
        return Some(Refusal::Owner);
    }
    match (standing, removal) {
        (Standing::Bot, _) => Some(Refusal::Bot),
        (Standing::Member(rank), _) if !actor.rank().outranks(rank) => Some(Refusal::Ranked),
        (Standing::Member(_), _) | (Standing::Outsider, Removal::Ban) => None,
        (Standing::Outsider, Removal::Kick) | (Standing::NoAccount, _) => Some(Refusal::Absent),
    }
}

/// Removes `targets`, the members [`decide`] allowed, in the locked `tx`
/// and commits it. Nobody to remove writes nothing.
async fn kick(
    state: &AppState,
    mut tx: Transaction<'_, Postgres>,
    actor: &Membership,
    targets: &[Uuid],
    reason: Option<&str>,
) -> Result<(), ApiError> {
    if targets.is_empty() {
        return Ok(());
    }
    let server_id = actor.server.id;
    let removed =
        sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = ANY($2)")
            .bind(server_id)
            .bind(targets)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    stats::count(&mut tx, server_id, Tally::Leave, removed as usize).await?;
    audit::record_each(
        &mut tx,
        server_id,
        actor.user_id,
        Action::MemberKick,
        targets,
        reason,
    )
    .await?;
    info!(server_id = %server_id, users = ?targets, "members kicked");
    let channel_ids = channel_ids(&mut tx, server_id).await?;
    after_removal_with(state, server_id, targets, &channel_ids, "kicked").await?;
    tx.commit().await?;
    state
        .gateway
        .announce_recheck(recheck(server_id, targets))
        .await;
    Ok(())
}

/// Bans `targets`, the accounts [`decide`] allowed, in the locked `tx` and
/// commits it, then deletes each one's messages of `window`. Nobody to ban
/// writes nothing.
async fn ban(
    state: &AppState,
    mut tx: Transaction<'_, Postgres>,
    actor: &Membership,
    targets: &[Uuid],
    reason: Option<&str>,
    window: Option<TimeDelta>,
) -> Result<(), ApiError> {
    if targets.is_empty() {
        return Ok(());
    }
    let server_id = actor.server.id;
    let removed =
        sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = ANY($2)")
            .bind(server_id)
            .bind(targets)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    stats::count(&mut tx, server_id, Tally::Leave, removed as usize).await?;
    // A repeated ban keeps the first one's time, author and reason.
    sqlx::query(
        "INSERT INTO server_bans (server_id, user_id, banned_by, reason) \
         SELECT $1, unnest($2::uuid[]), $3, $4 \
         ON CONFLICT (server_id, user_id) DO NOTHING",
    )
    .bind(server_id)
    .bind(targets)
    .bind(actor.user_id)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    let banned_at: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT user_id, banned_at FROM server_bans WHERE server_id = $1 AND user_id = ANY($2)",
    )
    .bind(server_id)
    .bind(targets)
    .fetch_all(&mut *tx)
    .await?;
    // Their links would let a second account of theirs back in, and once
    // banned they can no longer revoke them themselves.
    sqlx::query("DELETE FROM invites WHERE server_id = $1 AND created_by = ANY($2)")
        .bind(server_id)
        .bind(targets)
        .execute(&mut *tx)
        .await?;
    // A banned person's request to join, pending or declined, goes too.
    let waited = requests::drop_requests(&mut tx, server_id, targets).await?;
    audit::record_each(
        &mut tx,
        server_id,
        actor.user_id,
        Action::MemberBan,
        targets,
        reason,
    )
    .await?;
    info!(server_id = %server_id, users = ?targets, "members banned");
    let channel_ids = channel_ids(&mut tx, server_id).await?;
    after_removal_with(state, server_id, targets, &channel_ids, "banned").await?;
    tx.commit().await?;
    state
        .gateway
        .announce_recheck(recheck(server_id, targets))
        .await;
    if waited {
        requests::publish_queue(state, server_id).await;
    }
    // Outside the server lock: banned, they write nothing new here. Should
    // this fail, the ban holds and repeating it deletes the rest.
    if let Some(window) = window {
        for (user_id, at) in banned_at {
            messages::delete_recent_in_server(state, server_id, user_id, at - window).await?;
        }
    }
    Ok(())
}

/// After a removal: the one target's sockets, or every socket bound to the
/// server once for several.
fn recheck(server_id: Uuid, targets: &[Uuid]) -> Recheck {
    match targets {
        [target] => Recheck::User(*target),
        _ => Recheck::Server(server_id),
    }
}

/// How many members [`prune_members`] would remove now.
async fn count_prunable(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<PruneParams>,
) -> Result<Json<PruneCount>, ApiError> {
    let mut conn = state.db.acquire().await?;
    let actor = membership::load(&mut *conn, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    let targets = prune_targets(&mut conn, &actor, &params).await?;
    Ok(Json(PruneCount {
        count: targets.len(),
    }))
}

async fn prune_members(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(params): Body<PruneParams>,
) -> Result<Json<PruneCount>, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    let targets = prune_targets(&mut tx, &actor, &params).await?;
    // The server lock holds roles and membership still; activity it does
    // not, so a member active since the count stays.
    let removed: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM server_members WHERE server_id = $1 AND user_id = ANY($2) \
           AND last_active_at < now() - make_interval(days => $3) \
         RETURNING user_id",
    )
    .bind(server_id)
    .bind(&targets)
    .bind(params.days)
    .fetch_all(&mut *tx)
    .await?;
    stats::count(&mut tx, server_id, Tally::Leave, removed.len()).await?;
    audit::record_each(
        &mut tx,
        server_id,
        user.id,
        Action::MemberPrune,
        &removed,
        None,
    )
    .await?;
    info!(server_id = %server_id, count = removed.len(), days = params.days, "members pruned");
    if !removed.is_empty() {
        let channel_ids = channel_ids(&mut tx, server_id).await?;
        after_removal_with(&state, server_id, &removed, &channel_ids, "kicked").await?;
    }
    tx.commit().await?;
    if !removed.is_empty() {
        // One notice for all: every socket bound to the server is checked.
        state
            .gateway
            .announce_recheck(Recheck::Server(server_id))
            .await;
    }
    Ok(Json(PruneCount {
        count: removed.len(),
    }))
}

/// The members a prune removes: inactive for `days`, never the owner or the
/// caller, only those the caller outranks (GEL-317), and role holders only
/// with `roles`. A role members pick for themselves makes no role holder.
async fn prune_targets(
    db: &mut sqlx::PgConnection,
    actor: &Membership,
    params: &PruneParams,
) -> Result<Vec<Uuid>, ApiError> {
    if !PRUNE_DAYS.contains(&params.days) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "days", "invalid",
        )])));
    }
    let inactive: Vec<(Uuid, Option<i32>)> = sqlx::query_as(
        "SELECT m.user_id, \
                server_member_top_position(m.server_id, m.user_id) \
           FROM server_members m JOIN servers s ON s.id = m.server_id \
           JOIN users u ON u.id = m.user_id AND u.kind = 'person' \
          WHERE m.server_id = $1 AND m.user_id <> s.owner_id AND m.user_id <> $2 \
            AND m.last_active_at < now() - make_interval(days => $3)",
    )
    .bind(actor.server.id)
    .bind(actor.user_id)
    .bind(params.days)
    .fetch_all(db)
    .await?;
    let rank = actor.rank();
    Ok(inactive
        .into_iter()
        .filter(|(_, top)| {
            let target = top.map_or(Rank::Base, Rank::Role);
            (params.roles || target == Rank::Base) && rank.outranks(target)
        })
        .map(|(user_id, _)| user_id)
        .collect())
}

async fn list_bans(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<Ban>>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let rows = sqlx::query_as::<_, Ban>(
        "SELECT b.user_id, u.name, u.avatar_url, b.banned_by, \
                banner.name AS banned_by_name, b.banned_at, b.reason \
         FROM server_bans b JOIN users u ON u.id = b.user_id \
         LEFT JOIN users banner ON banner.id = b.banned_by AND banner.deleted_at IS NULL \
         WHERE b.server_id = $1 \
         ORDER BY b.banned_at, b.user_id",
    )
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn unban_member(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
) -> Result<StatusCode, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;

    let mut tx = state.db.begin().await?;
    let deleted = sqlx::query("DELETE FROM server_bans WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::MemberUnban).user(target_id),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, user_id = %target_id, "member unbanned");
    Ok(StatusCode::NO_CONTENT)
}

/// Whom the caller may give a timeout or lift it from, or moderate in
/// voice (GEL-145): not themselves, not
/// the owner, and a member only when ranked below the caller. Someone who
/// is no member passes as `None`, which the timeout answers with `404`.
/// Kick and ban sort their targets with [`decide`].
pub(crate) async fn guard_target(
    db: &mut sqlx::PgConnection,
    actor: &Membership,
    target_id: Uuid,
    refusals: &Refusals,
) -> Result<Option<Membership>, ApiError> {
    if target_id == actor.user_id {
        return Err(ApiError::Forbidden(refusals.own));
    }
    if target_id == actor.server.owner_id {
        return Err(ApiError::Forbidden(refusals.owner));
    }
    match membership::load(db, actor.server.id, target_id).await {
        Ok(target) => actor.require_outranks(&target).map(|()| Some(target)),
        Err(ApiError::NotFound) => Ok(None),
        Err(err) => Err(err),
    }
}

/// Gives the member a timeout of `seconds` from now, or moves the end of
/// the one they have. Like every access change it cuts their voice seat
/// before the commit, and every client refetches the server after it.
async fn set_timeout(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
    Body(body): Body<TimeoutBody>,
) -> Result<Json<TimeoutView>, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    let seconds = body
        .seconds
        .as_i64()
        .filter(|seconds| TIMEOUT_SECONDS.contains(seconds))
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("seconds", "invalid")])))?;
    let reason = audit::reason(body.reason.as_deref())?;
    let target = guard_target(&mut tx, &actor, target_id, &TIMEOUT)
        .await?
        .ok_or(ApiError::NotFound)?;

    let before = access::snapshot(&mut tx, server_id).await?;
    let until: DateTime<Utc> = sqlx::query_scalar(
        "INSERT INTO server_timeouts (server_id, user_id, until) \
         VALUES ($1, $2, now() + make_interval(secs => $3)) \
         ON CONFLICT (server_id, user_id) DO UPDATE SET until = EXCLUDED.until \
         RETURNING until",
    )
    .bind(server_id)
    .bind(target_id)
    .bind(seconds as f64)
    .fetch_one(&mut *tx)
    .await?;
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::MemberTimeout)
            .user(target_id)
            .reason(reason.as_deref())
            .changes(Changes::default().field("timeout_until", target.timeout_until, Some(until))),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, user_id = %target_id, seconds, "member timed out");
    access::announce(&state, server_id).await;
    Ok(Json(TimeoutView {
        timeout_until: until,
    }))
}

/// Ends the member's timeout now; `204` also when none was running. Only a
/// running one is logged and announced. Lifting grants and cuts nothing,
/// so no snapshot is taken.
async fn lift_timeout(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
) -> Result<StatusCode, ApiError> {
    let mut tx =
        membership::lock_server_bounded(&state.db, server_id, state.server_lock_wait).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ModerateMembers)?;
    guard_target(&mut tx, &actor, target_id, &TIMEOUT)
        .await?
        .ok_or(ApiError::NotFound)?;

    let ran: bool = sqlx::query_scalar(
        "DELETE FROM server_timeouts WHERE server_id = $1 AND user_id = $2 \
         RETURNING until > now()",
    )
    .bind(server_id)
    .bind(target_id)
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or(false);
    if ran {
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::MemberTimeoutLift).user(target_id),
        )
        .await?;
    }
    tx.commit().await?;
    if ran {
        info!(server_id = %server_id, user_id = %target_id, "member timeout lifted");
        access::announce(&state, server_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// [`ApiError::Banned`], with the ban's reason, when `user_id` is banned
/// from the server.
pub async fn require_not_banned<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let ban: Option<Option<String>> =
        sqlx::query_scalar("SELECT reason FROM server_bans WHERE server_id = $1 AND user_id = $2")
            .bind(server_id)
            .bind(user_id)
            .fetch_optional(db)
            .await?;
    match ban {
        Some(reason) => Err(ApiError::Banned { reason }),
        None => Ok(()),
    }
}

pub(super) async fn after_removal(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    user_id: Uuid,
    reason: &'static str,
) -> Result<(), ApiError> {
    let channel_ids = channel_ids(db, server_id).await?;
    after_removal_with(state, server_id, &[user_id], &channel_ids, reason).await
}

/// The server's channels, whose voice and subscriptions a removal revokes.
pub(crate) async fn channel_ids(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM channels WHERE server_id = $1")
            .bind(server_id)
            .fetch_all(db)
            .await?,
    )
}

/// `after_removal` for several users with the server's channels already
/// loaded, so a server delete reads them once, rotates every member's media
/// generation in one pipeline, scans the socket table once and cleans up
/// presence once per member instead of once per socket (#294).
pub(crate) async fn after_removal_with(
    state: &AppState,
    server_id: Uuid,
    user_ids: &[Uuid],
    channel_ids: &[Uuid],
    reason: &'static str,
) -> Result<(), ApiError> {
    state
        .gateway
        .revoke_server(user_ids, server_id, channel_ids, reason)
        .await?;
    if let Err(err) = state
        .gateway
        .forget_server_presence(user_ids, server_id)
        .await
    {
        warn!(
            error = err.code(),
            %server_id,
            users = user_ids.len(),
            reason,
            "presence cleanup after removal failed"
        );
    }
    // Members see a kick, a ban and a deleted account (`x`) leave the list.
    let kind = match reason {
        "kicked" => "k",
        "banned" => "b",
        "deleted" => "x",
        _ => return Ok(()),
    };
    for user_id in user_ids {
        if let Err(err) = publish_server(
            state,
            server_id,
            EventKind::D,
            Some(*user_id),
            Some(serde_json::json!({ "k": kind })),
        )
        .await
        {
            warn!(
                error = err.code(),
                %server_id,
                reason,
                "gateway publish after removal failed"
            );
        }
    }
    Ok(())
}
