//! The server audit log (GEL-140, `server_audit`). Every management action
//! of a server writes one entry through [`record`], on the transaction that
//! makes the change, so the log never names something that rolled back.
//! The owner and members with `manage_server` or `moderate_members` read it
//! newest first, in pages of [`PAGE`]. The sweeper ([`start`]) deletes
//! entries older than [`KEEP_DAYS`] days. Operator actions have their own
//! trail (`operator::audit`).

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{FromRow, PgConnection, PgPool};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::validate::has_control;
use crate::error::{ApiError, FieldErrors};
use crate::path::Id;
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::state::{AppState, Worker};

/// Entries per page.
pub const PAGE: i64 = 50;
/// How long an entry is kept.
pub const KEEP_DAYS: i32 = 90;
/// How often the sweeper runs.
pub(crate) const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);
/// The longest reason a kick, ban or timeout takes, in characters.
pub const REASON_MAX: usize = 500;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/audit", get(list))
}

/// What happened. Stored as text, `<kind>.<verb>` ([`Action::as_str`]);
/// clients phrase each one and filter by the part before the dot
/// ([`Kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    MemberKick,
    MemberBan,
    MemberUnban,
    /// Removed for inactivity (GEL-126): one entry per member.
    MemberPrune,
    /// A timeout given or its end changed (GEL-113); the changes name
    /// `timeout_until`.
    MemberTimeout,
    /// A running timeout lifted early.
    MemberTimeoutLift,
    /// Taken out of a voice call by a moderator (GEL-145): the channel is
    /// the target.
    MemberVoiceDisconnect,
    /// Moved to another voice channel by a moderator: the destination is
    /// the target.
    MemberVoiceMove,
    /// Muted for everyone by a moderator, and the reverse.
    MemberVoiceMute,
    MemberVoiceUnmute,
    /// Deafened for everyone by a moderator, and the reverse.
    MemberVoiceDeafen,
    MemberVoiceUndeafen,
    /// A member's nickname in the server (GEL-91) cleared by a moderator;
    /// the changes name the old one.
    MemberNicknameReset,
    RoleCreate,
    RoleUpdate,
    RoleDelete,
    RoleReorder,
    /// A member got a role: the member is the user, the role the target.
    RoleAssign,
    /// A member lost a role, likewise.
    RoleUnassign,
    CategoryCreate,
    CategoryUpdate,
    CategoryDelete,
    /// A category's access copied onto its channels.
    CategorySync,
    /// Put in another place of the list (GEL-174).
    CategoryMove,
    ChannelCreate,
    ChannelUpdate,
    ChannelDelete,
    /// A post deleted with its replies (GEL-272): the user is its author,
    /// the target its title.
    PostDelete,
    /// Put in another place of the list (GEL-174); the changes name the
    /// `category` when it is another one.
    ChannelMove,
    /// An invite made; the changes name the `roles` it gives (GEL-127).
    InviteCreate,
    InviteRevoke,
    /// The name, the description, the base role's permissions and the other
    /// fields of `PATCH /api/servers/{id}`.
    ServerUpdate,
    /// An icon set or replaced.
    ServerIcon,
    ServerIconRemove,
    /// A banner set or replaced (GEL-130).
    ServerBanner,
    ServerBannerRemove,
    /// One of the server's own emoji (GEL-349): the target, by its name. A
    /// new name is among the changes.
    ServerEmojiAdd,
    ServerEmojiRename,
    ServerEmojiDelete,
    ServerTransfer,
    /// The directory listing (GEL-219).
    ServerListing,
    /// The spam limits (GEL-154), and the waiting period for new members
    /// (GEL-157).
    ServerSafety,
    /// One member's reaction taken off a message (GEL-149): the member is
    /// the user, the message the target, named by the emoji.
    MessageReactionRemove,
    /// Every reaction of one emoji taken off a message, likewise.
    MessageReactionClear,
    /// Joins paused (GEL-157); the changes name `joins_paused_until` and
    /// `dms_paused`.
    ServerJoinsPause,
    /// An active pause of joins resumed.
    ServerJoinsResume,
    /// The template link (GEL-142) made, synced or deleted. The entry has no
    /// code: it opens the names of limited channels.
    ServerTemplateCreate,
    ServerTemplateSync,
    ServerTemplateDelete,
    /// "Ask everyone again" for the rules (GEL-160).
    ServerRulesAskAgain,
    /// Everything on the whiteboard removed (GEL-284).
    ServerWhiteboardClear,
    /// A bot of the server (GEL-292), the user: created, its name or picture
    /// changed, given a new token, deleted.
    ServerBotCreate,
    ServerBotUpdate,
    ServerBotToken,
    ServerBotDelete,
    /// A webhook (GEL-337), the target, by its name: created, its name,
    /// picture or mentions changed, given a new address, deleted.
    ServerWebhookCreate,
    ServerWebhookUpdate,
    ServerWebhookToken,
    ServerWebhookDelete,
}

impl Action {
    pub const ALL: [Action; 59] = [
        Self::MemberKick,
        Self::MemberBan,
        Self::MemberUnban,
        Self::MemberPrune,
        Self::MemberTimeout,
        Self::MemberTimeoutLift,
        Self::MemberVoiceDisconnect,
        Self::MemberVoiceMove,
        Self::MemberVoiceMute,
        Self::MemberVoiceUnmute,
        Self::MemberVoiceDeafen,
        Self::MemberVoiceUndeafen,
        Self::MemberNicknameReset,
        Self::RoleCreate,
        Self::RoleUpdate,
        Self::RoleDelete,
        Self::RoleReorder,
        Self::RoleAssign,
        Self::RoleUnassign,
        Self::CategoryCreate,
        Self::CategoryUpdate,
        Self::CategoryDelete,
        Self::CategorySync,
        Self::CategoryMove,
        Self::ChannelCreate,
        Self::ChannelUpdate,
        Self::ChannelDelete,
        Self::PostDelete,
        Self::ChannelMove,
        Self::InviteCreate,
        Self::InviteRevoke,
        Self::ServerUpdate,
        Self::ServerIcon,
        Self::ServerIconRemove,
        Self::ServerBanner,
        Self::ServerBannerRemove,
        Self::ServerEmojiAdd,
        Self::ServerEmojiRename,
        Self::ServerEmojiDelete,
        Self::ServerTransfer,
        Self::ServerListing,
        Self::ServerSafety,
        Self::MessageReactionRemove,
        Self::MessageReactionClear,
        Self::ServerJoinsPause,
        Self::ServerJoinsResume,
        Self::ServerTemplateCreate,
        Self::ServerTemplateSync,
        Self::ServerTemplateDelete,
        Self::ServerRulesAskAgain,
        Self::ServerWhiteboardClear,
        Self::ServerBotCreate,
        Self::ServerBotUpdate,
        Self::ServerBotToken,
        Self::ServerBotDelete,
        Self::ServerWebhookCreate,
        Self::ServerWebhookUpdate,
        Self::ServerWebhookToken,
        Self::ServerWebhookDelete,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::MemberKick => "member.kick",
            Self::MemberBan => "member.ban",
            Self::MemberUnban => "member.unban",
            Self::MemberPrune => "member.prune",
            Self::MemberTimeout => "member.timeout",
            Self::MemberTimeoutLift => "member.timeout_lift",
            Self::MemberVoiceDisconnect => "member.voice_disconnect",
            Self::MemberVoiceMove => "member.voice_move",
            Self::MemberVoiceMute => "member.voice_mute",
            Self::MemberVoiceUnmute => "member.voice_unmute",
            Self::MemberVoiceDeafen => "member.voice_deafen",
            Self::MemberVoiceUndeafen => "member.voice_undeafen",
            Self::MemberNicknameReset => "member.nickname_reset",
            Self::RoleCreate => "role.create",
            Self::RoleUpdate => "role.update",
            Self::RoleDelete => "role.delete",
            Self::RoleReorder => "role.reorder",
            Self::RoleAssign => "role.assign",
            Self::RoleUnassign => "role.unassign",
            Self::CategoryCreate => "category.create",
            Self::CategoryUpdate => "category.update",
            Self::CategoryDelete => "category.delete",
            Self::CategorySync => "category.sync",
            Self::CategoryMove => "category.move",
            Self::ChannelCreate => "channel.create",
            Self::ChannelUpdate => "channel.update",
            Self::ChannelDelete => "channel.delete",
            Self::PostDelete => "channel.post_delete",
            Self::ChannelMove => "channel.move",
            Self::InviteCreate => "invite.create",
            Self::InviteRevoke => "invite.revoke",
            Self::ServerUpdate => "server.update",
            Self::ServerIcon => "server.icon",
            Self::ServerIconRemove => "server.icon_remove",
            Self::ServerBanner => "server.banner",
            Self::ServerBannerRemove => "server.banner_remove",
            Self::ServerEmojiAdd => "server.emoji_add",
            Self::ServerEmojiRename => "server.emoji_rename",
            Self::ServerEmojiDelete => "server.emoji_delete",
            Self::ServerTransfer => "server.transfer",
            Self::ServerListing => "server.listing",
            Self::ServerSafety => "server.safety",
            Self::MessageReactionRemove => "message.reaction_remove",
            Self::MessageReactionClear => "message.reaction_clear",
            Self::ServerJoinsPause => "server.joins_pause",
            Self::ServerJoinsResume => "server.joins_resume",
            Self::ServerTemplateCreate => "server.template_create",
            Self::ServerTemplateSync => "server.template_sync",
            Self::ServerTemplateDelete => "server.template_delete",
            Self::ServerRulesAskAgain => "server.rules_ask_again",
            Self::ServerWhiteboardClear => "server.whiteboard_clear",
            Self::ServerBotCreate => "server.bot_create",
            Self::ServerBotUpdate => "server.bot_update",
            Self::ServerBotToken => "server.bot_token",
            Self::ServerBotDelete => "server.bot_delete",
            Self::ServerWebhookCreate => "server.webhook_create",
            Self::ServerWebhookUpdate => "server.webhook_update",
            Self::ServerWebhookToken => "server.webhook_token",
            Self::ServerWebhookDelete => "server.webhook_delete",
        }
    }
}

/// The filter "kind of action": the part of [`Action::as_str`] before the
/// dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Member,
    Role,
    Category,
    Channel,
    Invite,
    Server,
    Message,
}

impl Kind {
    const ALL: [Kind; 7] = [
        Self::Member,
        Self::Role,
        Self::Category,
        Self::Channel,
        Self::Invite,
        Self::Server,
        Self::Message,
    ];

    fn as_str(self) -> &'static str {
        match self {
            Self::Member => "member",
            Self::Role => "role",
            Self::Category => "category",
            Self::Channel => "channel",
            Self::Invite => "invite",
            Self::Server => "server",
            Self::Message => "message",
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }
}

/// The fields an edit changed, `{"<field>": {"old": …, "new": …}}`. A field
/// whose value stayed is left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes(Map<String, Value>);

impl Changes {
    pub fn field<T: Serialize + PartialEq>(mut self, field: &str, old: T, new: T) -> Self {
        if old != new {
            self.0.insert(
                field.to_owned(),
                serde_json::json!({ "old": old, "new": new }),
            );
        }
        self
    }

    /// A field whose content the log leaves out: it only says that it
    /// `changed`.
    pub fn unnamed(self, field: &str, changed: bool) -> Self {
        if !changed {
            return self;
        }
        let mut changes = self.0;
        changes.insert(
            field.to_owned(),
            serde_json::json!({ "old": null, "new": null }),
        );
        Self(changes)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// One entry before it is written. The acting account and the server come
/// with [`record`].
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<'a> {
    pub action: Action,
    /// The account acted on: kicked, banned, given a role, made owner.
    pub user: Option<Uuid>,
    /// The channel, category, role or invite acted on, with its name at the
    /// time, so the entry outlives it.
    pub target: Option<(Option<Uuid>, &'a str)>,
    /// `Some` for an edit; an edit that changed nothing writes no entry.
    pub changes: Option<Changes>,
    pub reason: Option<&'a str>,
}

impl<'a> Entry<'a> {
    pub fn new(action: Action) -> Self {
        Self {
            action,
            user: None,
            target: None,
            changes: None,
            reason: None,
        }
    }

    pub fn user(mut self, user_id: Uuid) -> Self {
        self.user = Some(user_id);
        self
    }

    pub fn target(mut self, id: Uuid, name: &'a str) -> Self {
        self.target = Some((Some(id), name));
        self
    }

    /// A target without an id of its own, such as an invite's code.
    pub fn named(mut self, name: &'a str) -> Self {
        self.target = Some((None, name));
        self
    }

    pub fn changes(mut self, changes: Changes) -> Self {
        self.changes = Some(changes);
        self
    }

    pub fn reason(mut self, reason: Option<&'a str>) -> Self {
        self.reason = reason;
        self
    }
}

/// Writes `entry` on `conn`, the transaction of the change it describes.
pub async fn record(
    conn: &mut PgConnection,
    server_id: Uuid,
    actor_id: Uuid,
    entry: Entry<'_>,
) -> Result<(), ApiError> {
    if entry.changes.as_ref().is_some_and(Changes::is_empty) {
        return Ok(());
    }
    let (target_id, target_name) = entry.target.unzip();
    sqlx::query(
        "INSERT INTO server_audit (server_id, actor_id, action, target_user, target_id, \
             target_name, changes, reason) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(server_id)
    .bind(actor_id)
    .bind(entry.action.as_str())
    .bind(entry.user)
    .bind(target_id.flatten())
    .bind(target_name)
    .bind(entry.changes.map(|changes| Value::Object(changes.0)))
    .bind(entry.reason)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// One `action` entry per account in `users`, each with `reason`, in one
/// statement: a prune, a bulk ban or kick removes many members at once.
pub async fn record_each(
    conn: &mut PgConnection,
    server_id: Uuid,
    actor_id: Uuid,
    action: Action,
    users: &[Uuid],
    reason: Option<&str>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO server_audit (server_id, actor_id, action, target_user, reason) \
         SELECT $1, $2, $3, user_id, $5 FROM unnest($4::uuid[]) AS t(user_id)",
    )
    .bind(server_id)
    .bind(actor_id)
    .bind(action.as_str())
    .bind(users)
    .bind(reason)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The optional reason of a kick, ban or timeout, as typed: trimmed, `None`
/// when blank, at most [`REASON_MAX`] characters and no control characters
/// but line breaks and tabs.
pub fn reason(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(text) = raw.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    let code = if text.chars().count() > REASON_MAX {
        "too_long"
    } else if has_control(text) {
        "invalid"
    } else {
        return Ok(Some(text.to_owned()));
    };
    Err(ApiError::Validation(FieldErrors::from([("reason", code)])))
}

#[derive(Debug, Deserialize)]
struct ListParams {
    actor: Option<String>,
    kind: Option<String>,
    before: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Target {
    pub id: Option<Uuid>,
    pub name: String,
}

/// One entry as clients get it. `actor` is `null` once that account was
/// deleted; so is `user` when the action names an account.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AuditEntry {
    pub id: i64,
    pub action: String,
    pub actor: Option<Person>,
    pub user: Option<Person>,
    pub target: Option<Target>,
    pub changes: Option<Value>,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// A page, newest first. `next` is the `before` of the following page,
/// `null` on the last.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AuditPage {
    pub entries: Vec<AuditEntry>,
    pub next: Option<i64>,
}

#[derive(FromRow)]
struct Row {
    id: i64,
    action: String,
    actor_id: Option<Uuid>,
    actor_name: Option<String>,
    actor_avatar: Option<String>,
    user_id: Option<Uuid>,
    user_name: Option<String>,
    user_avatar: Option<String>,
    target_id: Option<Uuid>,
    target_name: Option<String>,
    changes: Option<Value>,
    reason: Option<String>,
    created_at: DateTime<Utc>,
}

fn person(id: Option<Uuid>, name: Option<String>, avatar_url: Option<String>) -> Option<Person> {
    Some(Person {
        id: id?,
        name: name?,
        avatar_url,
    })
}

impl From<Row> for AuditEntry {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            action: row.action,
            actor: person(row.actor_id, row.actor_name, row.actor_avatar),
            user: person(row.user_id, row.user_name, row.user_avatar),
            target: row.target_name.map(|name| Target {
                id: row.target_id,
                name,
            }),
            changes: row.changes,
            reason: row.reason,
            created_at: row.created_at,
        }
    }
}

async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Query(params): Query<ListParams>,
) -> Result<Json<AuditPage>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    if !member.can(Permission::ManageServer) && !member.can(Permission::ModerateMembers) {
        return Err(ApiError::Forbidden(
            "You need the manage_server or moderate_members permission.",
        ));
    }

    let mut errors = FieldErrors::new();
    let actor = params.actor.as_deref().and_then(|raw| {
        let parsed = raw.parse::<Uuid>().ok();
        if parsed.is_none() {
            errors.insert("actor", "invalid");
        }
        parsed
    });
    let kind = params.kind.as_deref().and_then(|raw| {
        let parsed = Kind::parse(raw);
        if parsed.is_none() {
            errors.insert("kind", "invalid");
        }
        parsed
    });
    let before = params.before.as_deref().and_then(|raw| {
        let parsed = raw.parse::<i64>().ok().filter(|id| *id > 0);
        if parsed.is_none() {
            errors.insert("before", "invalid");
        }
        parsed
    });
    crate::auth::validate::finish(errors)?;

    let rows = sqlx::query_as::<_, Row>(
        "SELECT a.id, a.action, \
                ua.id AS actor_id, ua.name AS actor_name, ua.avatar_url AS actor_avatar, \
                ut.id AS user_id, ut.name AS user_name, ut.avatar_url AS user_avatar, \
                a.target_id, a.target_name, a.changes, a.reason, a.created_at \
         FROM server_audit a \
         LEFT JOIN users ua ON ua.id = a.actor_id AND ua.deleted_at IS NULL \
         LEFT JOIN users ut ON ut.id = a.target_user AND ut.deleted_at IS NULL \
         WHERE a.server_id = $1 \
           AND ($2::uuid IS NULL OR a.actor_id = $2) \
           AND ($3::text IS NULL OR a.action LIKE $3 || '.%') \
           AND ($4::bigint IS NULL OR a.id < $4) \
         ORDER BY a.id DESC \
         LIMIT $5",
    )
    .bind(server_id)
    .bind(actor)
    .bind(kind.map(Kind::as_str))
    .bind(before)
    .bind(PAGE + 1)
    .fetch_all(&state.db)
    .await?;

    let mut entries: Vec<AuditEntry> = rows.into_iter().map(AuditEntry::from).collect();
    let next = if entries.len() as i64 > PAGE {
        entries.truncate(PAGE as usize);
        entries.last().map(|entry| entry.id)
    } else {
        None
    };
    Ok(Json(AuditPage { entries, next }))
}

/// Starts the sweeper once per process: every [`SWEEP_EVERY`] it deletes
/// entries older than [`KEEP_DAYS`] days. The first sweep comes one
/// interval after the start.
pub fn start(state: AppState) {
    let Some(every) = state.workers.audit_sweep else {
        return;
    };
    if state.audit_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match sweep(&state.db).await {
                Ok(_) => state.worker_passes.finished(Worker::AuditSweep),
                Err(err) => warn!(error = ?err, "audit sweep failed"),
            }
        }
    });
}

/// One sweep. Returns how many entries were deleted.
pub async fn sweep(db: &PgPool) -> Result<u64, ApiError> {
    let deleted = sqlx::query(
        "DELETE FROM server_audit WHERE created_at < now() - make_interval(days => $1)",
    )
    .bind(KEEP_DAYS)
    .execute(db)
    .await?
    .rows_affected();
    if deleted > 0 {
        info!(deleted, "audit sweep");
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_stored_as_kind_dot_verb() {
        let names: std::collections::HashSet<_> = Action::ALL.iter().map(|a| a.as_str()).collect();
        assert_eq!(names.len(), Action::ALL.len());
        for name in names {
            let (kind, verb) = name.split_once('.').expect(name);
            assert!(Kind::parse(kind).is_some(), "{name} has no filter kind");
            assert!(!verb.is_empty() && !verb.contains('.'), "{name}");
        }
    }

    #[test]
    fn changes_keep_only_fields_that_changed() {
        let changes = Changes::default()
            .field("name", "allgemein", "chat")
            .field("limited", false, false);
        assert_eq!(
            Value::Object(changes.0),
            serde_json::json!({ "name": { "old": "allgemein", "new": "chat" } })
        );
        assert!(Changes::default().field("hoist", true, true).is_empty());
    }

    #[test]
    fn a_reason_is_trimmed_bounded_and_optional() {
        assert_eq!(reason(None).unwrap(), None);
        assert_eq!(reason(Some("   ")).unwrap(), None);
        assert_eq!(reason(Some(" spam ")).unwrap().as_deref(), Some("spam"));
        assert!(reason(Some(&"ä".repeat(REASON_MAX))).is_ok());
        assert!(matches!(
            reason(Some(&"ä".repeat(REASON_MAX + 1))),
            Err(ApiError::Validation(_))
        ));
        assert!(matches!(
            reason(Some("bad\u{0}")),
            Err(ApiError::Validation(_))
        ));
    }
}
