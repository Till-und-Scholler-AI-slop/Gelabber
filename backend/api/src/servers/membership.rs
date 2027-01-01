//! Who the caller is inside a server, and what they may do there.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::error::ApiError;

use super::ServerRow;
use super::channel::{Category, Channel};
use super::permissions::{Permission, Permissions};
use super::safety::JoinsPause;

/// The select list that builds a [`Membership`], over `servers s` joined
/// with the caller's `server_members m`: the server row, the caller, when
/// they joined, their custom role ids by position, the bit-or of those
/// roles' flags, their rank among the roles, whether an operator blocked
/// the server, the end of the caller's timeout and of their waiting period
/// while each runs, whether they still choose their roles after joining and
/// have the server's rules to accept, whether they still have to confirm
/// its "18+" notice, the folder they put the server in, and the server's
/// pause of joins while it is active (the database clock decides).
macro_rules! membership_columns {
    () => {
        concat!(
            $crate::servers::server_columns!(),
            ", m.user_id, m.joined_at, s.blocked_at IS NOT NULL AS blocked, \
         ARRAY(SELECT mr.role_id FROM server_member_roles mr \
                 JOIN server_roles r ON r.id = mr.role_id \
                WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id \
                ORDER BY r.position, r.id) AS role_ids, \
         COALESCE((SELECT bit_or(r.permissions) FROM server_member_roles mr \
                     JOIN server_roles r ON r.id = mr.role_id \
                    WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id), 0) \
             AS role_permissions, \
         server_member_top_position(m.server_id, m.user_id) AS top_position, \
         (SELECT t.until FROM server_timeouts t \
           WHERE t.server_id = m.server_id AND t.user_id = m.user_id AND t.until > now()) \
             AS timeout_until, \
         server_member_waiting_until(m.server_id, m.user_id) AS waiting_until, m.role_choice, ",
            $crate::servers::rail::rail_folder!(),
            ", \
         server_member_needs_rules(m.server_id, m.user_id) AS needs_rules, \
         s.adult AND NOT EXISTS (SELECT 1 FROM content_acknowledgements a \
                                  WHERE a.server_id = s.id AND a.user_id = m.user_id) \
             AS adult_notice, \
         (SELECT p.until FROM server_joins_pauses p WHERE p.server_id = s.id) \
             AS joins_pause_until, \
         (SELECT p.dms FROM server_joins_pauses p WHERE p.server_id = s.id) \
             AS joins_pause_dms"
        )
    };
}
pub(crate) use membership_columns;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Member,
}

/// The caller's membership in one server. Built by [`load`], or in
/// `servers/mod.rs` for a user just shown to be a member (the server list,
/// a new server, an update after `load`): holding one means they were.
#[derive(Debug, Clone, FromRow)]
pub struct Membership {
    #[sqlx(flatten)]
    pub server: ServerRow,
    pub user_id: Uuid,
    pub joined_at: DateTime<Utc>,
    /// An operator blocked the server (`servers.blocked_at`). Only
    /// [`load_even_blocked`] and the server list hand out such a membership.
    pub blocked: bool,
    /// The caller's custom roles, by position. "Alle Mitglieder" is implicit.
    pub role_ids: Vec<Uuid>,
    /// The union of those roles' flags.
    #[sqlx(try_from = "i32")]
    pub role_permissions: Permissions,
    /// The smallest `position` among those roles; `None` without one. Roles
    /// members pick for themselves do not count (GEL-163).
    pub top_position: Option<i32>,
    /// When the caller's timeout ends (GEL-113); `None` without a running
    /// one. The owner never has one: a handover ends it.
    pub timeout_until: Option<DateTime<Utc>>,
    /// When the caller's waiting period as a new member ends (GEL-157);
    /// `None` while they do not wait. Never for the owner or a holder of a
    /// custom role that members cannot pick themselves.
    pub waiting_until: Option<DateTime<Utc>>,
    /// The step after joining that offers the server's self-assignable roles
    /// is still to come (GEL-163).
    pub role_choice: bool,
    /// The server requires its rules to be accepted and the caller has not
    /// (GEL-160, [`super::rules`]). Never for the owner.
    pub needs_rules: bool,
    /// The server is marked "18+" and the caller has not confirmed its notice
    /// (GEL-264, [`super::content_warning`]). The owner is asked, too.
    pub adult_notice: bool,
    /// The folder the caller put the server in on their rail (GEL-192).
    pub rail_folder: Option<sqlx::types::Json<super::rail::RailFolder>>,
    /// The server's active pause of joins: its end ...
    pub joins_pause_until: Option<DateTime<Utc>>,
    /// ... and whether it covers DMs; `None` without an active pause. Read
    /// both through [`Self::joins_pause`].
    pub joins_pause_dms: Option<bool>,
}

/// Where a member stands in the server's role order (GEL-317). Custom roles
/// rank by `position`, the lowest highest; the owner stands above every role
/// and a member without custom roles below all of them. A role members pick
/// for themselves (GEL-163) gives no rank. "Alle Mitglieder"
/// ranks below every member. Every hierarchy check goes through
/// [`Rank::outranks`] or [`Rank::outranks_role`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rank {
    /// Holds no custom role.
    Base,
    /// The smallest `position` among the custom roles held.
    Role(i32),
    Owner,
}

impl Rank {
    fn tier(self) -> u8 {
        match self {
            Self::Base => 0,
            Self::Role(_) => 1,
            Self::Owner => 2,
        }
    }

    /// Strictly above: nobody outranks an equal, so neither themselves nor
    /// a member whose top role they share.
    pub fn outranks(self, other: Rank) -> bool {
        self > other
    }

    /// Whether a member of this rank may edit, delete, assign, remove or
    /// move the custom role at `position`. Their own top role is not below
    /// them.
    pub fn outranks_role(self, position: i32) -> bool {
        self.outranks(Self::Role(position))
    }
}

impl Ord for Rank {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            // The lower position ranks higher.
            (Self::Role(a), Self::Role(b)) => b.cmp(a),
            _ => self.tier().cmp(&other.tier()),
        }
    }
}

impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Membership {
    pub fn role(&self) -> Role {
        if self.server.owner_id == self.user_id {
            Role::Owner
        } else {
            Role::Member
        }
    }

    /// A membership that holds no custom role: the creator right after
    /// creating the server, who joined as it was made.
    pub fn base(server: ServerRow, user_id: Uuid) -> Self {
        Self {
            joined_at: server.created_at,
            server,
            user_id,
            blocked: false,
            role_ids: Vec::new(),
            role_permissions: Permissions::NONE,
            top_position: None,
            timeout_until: None,
            waiting_until: None,
            role_choice: false,
            needs_rules: false,
            adult_notice: false,
            rail_folder: None,
            joins_pause_until: None,
            joins_pause_dms: None,
        }
    }

    pub fn rank(&self) -> Rank {
        match (self.role(), self.top_position) {
            (Role::Owner, _) => Rank::Owner,
            (Role::Member, Some(position)) => Rank::Role(position),
            (Role::Member, None) => Rank::Base,
        }
    }

    /// `403 role_hierarchy` unless the caller outranks the custom role at
    /// `position`.
    pub fn require_outranks_role(&self, position: i32) -> Result<(), ApiError> {
        if self.rank().outranks_role(position) {
            Ok(())
        } else {
            Err(ApiError::RoleHierarchy)
        }
    }

    /// `403 role_hierarchy` unless the caller outranks the member.
    pub fn require_outranks(&self, target: &Membership) -> Result<(), ApiError> {
        if self.rank().outranks(target.rank()) {
            Ok(())
        } else {
            Err(ApiError::RoleHierarchy)
        }
    }

    /// Whether a write may change a role's flags from `from` to `to`:
    /// `403 administrator_owner_only` when it switches `administrator` on or
    /// off and the caller is not the owner, else [`Self::require_held`] for
    /// the flags it switches on. Taking away a flag one lacks is fine.
    pub fn require_may_change(&self, from: Permissions, to: Permissions) -> Result<(), ApiError> {
        let toggles =
            from.contains(Permission::Administrator) != to.contains(Permission::Administrator);
        if toggles && self.role() != Role::Owner {
            return Err(ApiError::AdministratorOwnerOnly);
        }
        self.require_held(to.minus(from))
    }

    /// `403 permission_not_held` unless the caller holds every flag in
    /// `granted`. The owner and administrators hold them all.
    pub fn require_held(&self, granted: Permissions) -> Result<(), ApiError> {
        if granted.minus(self.permissions()) == Permissions::NONE {
            Ok(())
        } else {
            Err(ApiError::PermissionNotHeld)
        }
    }

    /// Effective flags: everything for the owner, the base role
    /// ("Alle Mitglieder", the server's member mask) plus the caller's roles
    /// for everybody else, and everything again with `administrator`. What
    /// the roles grant: a timeout does not change it, [`Self::can`] applies
    /// it.
    pub fn permissions(&self) -> Permissions {
        match self.role() {
            Role::Owner => Permissions::ALL,
            Role::Member => self
                .server
                .member_permissions
                .union(self.role_permissions)
                .effective(),
        }
    }

    /// Whether the caller may see the channel: the owner and administrators
    /// see every channel. Everybody else needs `view_channels` (GEL-103) and
    /// then sees an unlimited channel, one limited to a role they hold or
    /// one opened to them alone (GEL-99); without the flag they see none.
    /// The same rule as the SQL function `channel_visible_to`; keep the two
    /// identical.
    pub fn sees(&self, channel: &Channel) -> bool {
        self.can(Permission::ViewChannels)
            && (self.admitted(channel.limited, &channel.role_ids)
                || channel.member_ids.contains(&self.user_id))
    }

    /// Whether the caller may see the category by its own list (GEL-95),
    /// by the rule of [`Self::sees`], `view_channels` included; a category
    /// has no single members.
    pub fn sees_category(&self, category: &Category) -> bool {
        self.can(Permission::ViewChannels) && self.admitted(category.limited, &category.role_ids)
    }

    /// Whether the channel's rule lets the caller write in it (text) or
    /// speak in it (voice), GEL-92: the owner and administrators always,
    /// everybody else in a channel that is not send-limited or one limited
    /// to a role they hold. `send_messages` and `speak` are checked apart.
    /// Nobody speaks in the server's AFK channel (GEL-198), the owner
    /// included. The same rule as the SQL function `channel_talks_to`.
    pub fn talks_in(&self, channel: &Channel) -> bool {
        !self.is_afk_channel(channel.id)
            && self.admitted(channel.send_limited, &channel.send_role_ids)
    }

    /// Whether the server moves its idle members there (GEL-198).
    pub fn is_afk_channel(&self, channel_id: Uuid) -> bool {
        self.server.afk_channel_id == Some(channel_id)
    }

    /// The rule of every role list: the owner and administrators always,
    /// everybody else when it is open or names a role they hold.
    fn admitted(&self, limited: bool, role_ids: &[Uuid]) -> bool {
        self.can(Permission::Administrator)
            || !limited
            || role_ids.iter().any(|id| self.role_ids.contains(id))
    }

    /// The oldest moment the caller reads messages from: `None` with
    /// `read_history`, else when they joined (GEL-329).
    pub fn history_from(&self) -> Option<DateTime<Utc>> {
        (!self.can(Permission::ReadHistory)).then_some(self.joined_at)
    }

    /// Whether the caller acts with the flag now: [`Self::permissions`]
    /// without [`Permissions::TIMEOUT`] while a timeout or a waiting period
    /// runs or the caller has rules to accept. The same rule as the SQL function `server_member_bits`.
    pub fn can(&self, permission: Permission) -> bool {
        self.require(permission).is_ok()
    }

    /// The user limit a join of `channel` is held to (GEL-158): none for the
    /// owner, administrators and whoever holds `moderate_members`, and none
    /// for anybody in the AFK channel (GEL-198).
    pub fn user_limit(&self, channel: &Channel) -> Option<i16> {
        channel
            .user_limit
            .filter(|_| !self.can(Permission::ModerateMembers) && !self.is_afk_channel(channel.id))
    }

    /// `403 forbidden` unless the flag is held. A held flag of
    /// [`Permissions::TIMEOUT`] answers `403 timed_out` while a timeout
    /// runs, else `403 rules_not_accepted` while the caller has rules to
    /// accept, else `403 waiting_period` while they wait as a new member.
    pub fn require(&self, permission: Permission) -> Result<(), ApiError> {
        if !self.permissions().contains(permission) {
            return Err(ApiError::Forbidden(denied_message(permission)));
        }
        if !Permissions::TIMEOUT.contains(permission) {
            return Ok(());
        }
        match (self.timeout_until, self.needs_rules, self.waiting_until) {
            (Some(until), _, _) => Err(ApiError::TimedOut { until }),
            (None, true, _) => Err(ApiError::RulesNotAccepted),
            (None, false, Some(until)) => Err(ApiError::WaitingPeriod { until }),
            (None, false, None) => Ok(()),
        }
    }

    /// The membership in a call that already runs: rules to accept hold back
    /// the next join, not this call. The same rule as the SQL function
    /// `server_member_call_bits`.
    pub fn in_call(self) -> Self {
        Self {
            needs_rules: false,
            ..self
        }
    }

    /// The server's pause of joins while it is active (GEL-157).
    pub fn joins_pause(&self) -> Option<JoinsPause> {
        self.joins_pause_dms.map(|dms| JoinsPause {
            until: self.joins_pause_until,
            dms,
        })
    }

    pub fn require_owner(&self) -> Result<(), ApiError> {
        if self.role() == Role::Owner {
            Ok(())
        } else {
            Err(ApiError::Forbidden("Only the server owner can do this."))
        }
    }
}

fn denied_message(permission: Permission) -> &'static str {
    match permission {
        Permission::Administrator => "You need the administrator permission.",
        Permission::ViewChannels => "You need the view_channels permission.",
        Permission::ManageServer => "You need the manage_server permission.",
        Permission::ManageChannels => "You need the manage_channels permission.",
        Permission::ManageMessages => "You need the manage_messages permission.",
        Permission::SendMessages => "You need the send_messages permission.",
        Permission::SendFiles => "You need the send_files permission.",
        Permission::JoinVoice => "You need the join_voice permission.",
        Permission::GoLive => "You need the go_live permission.",
        Permission::MentionEveryone => "You need the mention_everyone permission.",
        Permission::ModerateMembers => "You need the moderate_members permission.",
        Permission::CreateInvites => "You need the create_invites permission.",
        Permission::AddReactions => "You need the add_reactions permission.",
        Permission::EmbedLinks => "You need the embed_links permission.",
        Permission::ReadHistory => "You need the read_history permission.",
        Permission::Speak => "You need the speak permission.",
        Permission::Camera => "You need the camera permission.",
        Permission::VoiceActivity => "You need the voice_activity permission.",
        Permission::PinMessages => "You need the pin_messages permission.",
    }
}

/// Loads the server *through* the caller's membership. A server the caller
/// is not part of — or that does not exist — is a `404 not_found`; a server
/// an operator blocked is a `403 server_blocked`.
pub async fn load<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Membership, ApiError> {
    let member = load_even_blocked(db, server_id, user_id).await?;
    if member.blocked {
        return Err(ApiError::ServerBlocked);
    }
    Ok(member)
}

/// [`load`] that also hands out a blocked server's membership. Only for
/// what a blocked server still allows: its owner deletes it, a member
/// leaves it.
pub async fn load_even_blocked<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Membership, ApiError> {
    sqlx::query_as::<_, Membership>(concat!(
        "SELECT ",
        membership_columns!(),
        " FROM servers s \
         JOIN server_members m ON m.server_id = s.id AND m.user_id = $2 \
         WHERE s.id = $1"
    ))
    .bind(server_id)
    .bind(user_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound)
}

/// `403 own_manage_server` when a write in this transaction took
/// `manage_server` from the caller, who held it to make the write. Run it
/// right after the write and before [`super::access::after_change`]; the
/// error drops the transaction and with it the write.
pub async fn require_still_manages(
    db: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    if load(db, server_id, user_id)
        .await?
        .can(Permission::ManageServer)
    {
        Ok(())
    } else {
        Err(ApiError::OwnManageServer)
    }
}

/// Serialize joins, removals, deletes and permission changes on the server row.
/// Readers hold a shared lock until socket registration / ticket mint completes.
pub async fn lock_server(
    db: &PgPool,
    server_id: Uuid,
    exclusive: bool,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, ApiError> {
    let mut tx = db.begin().await?;
    lock_server_conn(&mut tx, server_id, exclusive).await?;
    Ok(tx)
}

/// How long kick, ban and server delete wait for the server row
/// ([`lock_server_bounded`], `AppState::server_lock_wait`).
pub const SERVER_LOCK_WAIT: Duration = Duration::from_secs(5);

/// [`lock_server`] exclusively for kick, ban and server delete, waiting at
/// most `wait` ([`SERVER_LOCK_WAIT`]). Readers hold the row shared only
/// briefly (the gateway ends its check before writing to a socket, GEL-42),
/// so a longer wait means something keeps it held; the caller gets a
/// retryable answer. The rest of the transaction waits as usual.
pub async fn lock_server_bounded(
    db: &PgPool,
    server_id: Uuid,
    wait: Duration,
) -> Result<sqlx::Transaction<'_, sqlx::Postgres>, ApiError> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(format!("{}ms", wait.as_millis().max(1)))
        .execute(&mut *tx)
        .await?;
    let locked = sqlx::query_scalar::<_, Uuid>("SELECT id FROM servers WHERE id = $1 FOR UPDATE")
        .bind(server_id)
        .fetch_optional(&mut *tx)
        .await;
    match locked {
        Ok(Some(_)) => {}
        Ok(None) => return Err(ApiError::NotFound),
        // 55P03 lock_not_available: the timeout ran out.
        Err(sqlx::Error::Database(err)) if err.code().as_deref() == Some("55P03") => {
            return Err(ApiError::RateLimited { retry_after: 1 });
        }
        Err(err) => return Err(err.into()),
    }
    sqlx::query("SET LOCAL lock_timeout TO DEFAULT")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

pub async fn lock_server_conn(
    db: &mut sqlx::PgConnection,
    server_id: Uuid,
    exclusive: bool,
) -> Result<(), ApiError> {
    let query = if exclusive {
        "SELECT id FROM servers WHERE id = $1 FOR UPDATE"
    } else {
        "SELECT id FROM servers WHERE id = $1 FOR SHARE"
    };
    sqlx::query_scalar::<_, Uuid>(query)
        .bind(server_id)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(())
}

/// A rejoin is a new authorization, even if it happened between two heartbeats.
/// A blocked server has none, like one the user left. The flags are those of
/// a running call ([`Membership::in_call`]).
pub async fn revision<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<Option<(chrono::DateTime<chrono::Utc>, i32)>, ApiError> {
    Ok(sqlx::query_as("SELECT m.joined_at, CASE WHEN s.owner_id = m.user_id THEN $3 ELSE server_member_call_bits(m.server_id, m.user_id) END FROM server_members m JOIN servers s ON s.id = m.server_id WHERE m.server_id = $1 AND m.user_id = $2 AND s.blocked_at IS NULL")
        .bind(server_id).bind(user_id).bind(crate::servers::permissions::Permissions::ALL.bits()).fetch_optional(db).await?)
}

/// [`Membership::history_from`] by a [`revision`] (GEL-607).
pub fn revision_history_from((joined_at, bits): (DateTime<Utc>, i32)) -> Option<DateTime<Utc>> {
    let held = Permissions::from(bits).effective();
    (!held.contains(Permission::ReadHistory)).then_some(joined_at)
}

/// When someone joined a server and what they may do there ([`revision`]).
pub type Revision = (DateTime<Utc>, i32);

/// The rule of the SQL function `server_member_call_bits` for many
/// memberships at once, those of `$users` on the servers `$2`: a call of the
/// function per server costs more than the whole query. Only a server with
/// safety settings can make a member wait.
macro_rules! revisions_sql {
    ($users:literal) => {
        concat!(
            "SELECT m.user_id, m.server_id, m.joined_at, \
           CASE WHEN s.owner_id = m.user_id THEN $3 \
             ELSE CASE WHEN held.bits & 512 <> 0 THEN -1 ELSE held.bits END \
                & CASE WHEN EXISTS (SELECT 1 FROM server_timeouts t \
                                     WHERE t.server_id = m.server_id \
                                       AND t.user_id = m.user_id AND t.until > now()) \
                         OR (EXISTS (SELECT 1 FROM server_safety sf \
                                      WHERE sf.server_id = m.server_id) \
                             AND server_member_waiting_until(m.server_id, m.user_id) IS NOT NULL) \
                       THEN ~51260 ELSE -1 END \
           END \
      FROM server_members m JOIN servers s ON s.id = m.server_id \
      CROSS JOIN LATERAL (SELECT s.member_permissions | COALESCE( \
             (SELECT bit_or(r.permissions) FROM server_member_roles mr \
                JOIN server_roles r ON r.id = mr.role_id \
               WHERE mr.server_id = m.server_id AND mr.user_id = m.user_id), 0) AS bits) held \
     WHERE m.user_id ",
            $users,
            " AND m.server_id = ANY($2) AND s.blocked_at IS NULL"
        )
    };
}

/// [`revision`] for several servers in one query. A server the user is no
/// longer a member of (or that is gone or blocked) has no entry.
pub async fn revisions<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    user_id: Uuid,
    server_ids: &[Uuid],
) -> Result<HashMap<Uuid, Revision>, ApiError> {
    let rows: Vec<(Uuid, Uuid, DateTime<Utc>, i32)> = sqlx::query_as(revisions_sql!("= $1"))
        .bind(user_id)
        .bind(server_ids)
        .bind(Permissions::ALL.bits())
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(_, server_id, joined_at, bits)| (server_id, (joined_at, bits)))
        .collect())
}

/// [`revision`] of several users on one server, by user.
pub async fn members_revisions<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, Revision>, ApiError> {
    let rows: Vec<(Uuid, Uuid, DateTime<Utc>, i32)> = sqlx::query_as(revisions_sql!("= ANY($1)"))
        .bind(user_ids)
        .bind([server_id])
        .bind(Permissions::ALL.bits())
        .fetch_all(db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(user_id, _, joined_at, bits)| (user_id, (joined_at, bits)))
        .collect())
}

/// What a user may do in one channel, by [`channel_access`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct ChannelAccess {
    pub id: Uuid,
    /// `None` for a conversation.
    pub server_id: Option<Uuid>,
    /// The rule of the SQL function `channel_visible_to`.
    pub sees: bool,
    /// The rule of the SQL function `channel_talks_to`.
    pub talks: bool,
}

/// The rules of `channel_visible_to` and `channel_talks_to` for the rows of
/// `$asked`, each a channel's `id` and `parent_id` and a `user_id`: the roles
/// are read once per user and server, not once per row.
/// `tests/channel_access.rs` compares it with the functions; keep them
/// identical.
macro_rules! channel_access_sql {
    ($asked:literal) => {
        concat!(
            "WITH c AS MATERIALIZED ( \
             SELECT asked.user_id, asked.id AS asked, r.id, r.server_id, r.limited, r.send_limited \
               FROM (",
            $asked,
            ") asked JOIN channels r ON r.id = COALESCE(asked.parent_id, asked.id)), \
         held AS MATERIALIZED ( \
             SELECT x.user_id, s.id, s.afk_channel_id, mine.roles, \
                    s.owner_id = x.user_id OR COALESCE(mine.bits, 0) & 512 <> 0 AS everything, \
                    (s.member_permissions | COALESCE(mine.bits, 0)) & 131072 <> 0 AS views \
               FROM (SELECT DISTINCT user_id, server_id FROM c) x \
               JOIN servers s ON s.id = x.server_id \
               CROSS JOIN LATERAL ( \
                 SELECT array_agg(r.id) AS roles, bit_or(r.permissions) AS bits \
                   FROM server_member_roles mr JOIN server_roles r ON r.id = mr.role_id \
                  WHERE mr.server_id = s.id AND mr.user_id = x.user_id) mine) \
         SELECT c.user_id, c.asked AS id, c.server_id, \
                COALESCE(CASE WHEN c.server_id IS NULL \
                  THEN EXISTS (SELECT 1 FROM channel_members cm \
                                WHERE cm.channel_id = c.id AND cm.user_id = c.user_id) \
                  ELSE h.everything OR (h.views AND (NOT c.limited \
                    OR EXISTS (SELECT 1 FROM channel_roles cr \
                                WHERE cr.channel_id = c.id AND cr.role_id = ANY(h.roles)) \
                    OR EXISTS (SELECT 1 FROM channel_access_members am \
                                WHERE am.channel_id = c.id AND am.user_id = c.user_id))) \
                END, false) AS sees, \
                COALESCE(h.afk_channel_id IS DISTINCT FROM c.id \
                  AND (c.server_id IS NULL OR NOT c.send_limited OR h.everything \
                    OR EXISTS (SELECT 1 FROM channel_send_roles sr \
                                WHERE sr.channel_id = c.id AND sr.role_id = ANY(h.roles))), \
                  false) AS talks \
           FROM c LEFT JOIN held h ON h.id = c.server_id AND h.user_id = c.user_id"
        )
    };
}

/// What `user_id` may do in each of `channel_ids`. A channel that is gone has
/// no entry.
pub async fn channel_access<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    user_id: Uuid,
    channel_ids: &[Uuid],
) -> Result<Vec<ChannelAccess>, ApiError> {
    Ok(sqlx::query_as(channel_access_sql!(
        "SELECT id, parent_id, $2::uuid AS user_id FROM channels WHERE id = ANY($1)"
    ))
    .bind(channel_ids)
    .bind(user_id)
    .fetch_all(db)
    .await?)
}

/// [`channel_access`] for pairs of a channel and a user, the n-th of each
/// list.
pub async fn channel_access_of_pairs<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    channel_ids: &[Uuid],
    user_ids: &[Uuid],
) -> Result<Vec<(Uuid, ChannelAccess)>, ApiError> {
    #[derive(FromRow)]
    struct Row {
        user_id: Uuid,
        #[sqlx(flatten)]
        channel: ChannelAccess,
    }
    let rows: Vec<Row> = sqlx::query_as(channel_access_sql!(
        "SELECT id, parent_id, pair.user_id \
           FROM unnest($1::uuid[], $2::uuid[]) pair (id, user_id) JOIN channels USING (id)"
    ))
    .bind(channel_ids)
    .bind(user_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.user_id, row.channel))
        .collect())
}

/// Mark the member active now, for pruning (GEL-126): a message sent, a
/// reaction given, a voice room joined. Writes at most once an hour per
/// member; a row it does not change it does not lock either.
pub async fn touch(db: &mut PgConnection, server_id: Uuid, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE server_members SET last_active_at = now() \
         WHERE server_id = $1 AND user_id = $2 \
           AND last_active_at < now() - interval '1 hour'",
    )
    .bind(server_id)
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn membership(owner: Uuid, user: Uuid, member_permissions: Permissions) -> Membership {
        Membership::base(
            ServerRow {
                id: uid(100),
                name: "Test".into(),
                owner_id: owner,
                member_permissions,
                icon_url: None,
                banner_url: None,
                description: String::new(),
                created_at: Utc::now(),
                default_notify_level: crate::servers::DefaultLevel::All,
                afk_channel_id: None,
                afk_timeout_s: 900,
                system_channel_id: None,
                join_approval: false,
                join_request_prompt: None,
                join_message_required: false,
                stats_since: Utc::now(),
                adult: false,
                accent: None,
            },
            user,
        )
    }

    fn channel(limited: bool, role_ids: Vec<Uuid>) -> Channel {
        Channel {
            id: uid(200),
            server_id: Some(uid(100)),
            category_id: None,
            name: "spiele".into(),
            starter_key: None,
            kind: super::super::channel::ChannelKind::Text,
            created_at: Utc::now(),
            limited,
            role_ids,
            member_ids: Vec::new(),
            send_limited: false,
            send_role_ids: Vec::new(),
            user_limit: None,
            audio_quality: Default::default(),
            topic: None,
            content_warning: None,
            parent_id: None,
            require_tag: false,
            tags: Default::default(),
        }
    }

    fn send_limited(role_ids: Vec<Uuid>) -> Channel {
        Channel {
            send_limited: true,
            send_role_ids: role_ids,
            ..channel(false, vec![])
        }
    }

    #[test]
    fn owner_has_everything() {
        let owner = uid(1);
        let m = membership(owner, owner, Permissions::NONE);
        assert_eq!(m.role(), Role::Owner);
        assert_eq!(m.permissions(), Permissions::ALL);
        assert!(m.require(Permission::ManageServer).is_ok());
        assert!(m.require_owner().is_ok());
    }

    #[test]
    fn member_is_bound_by_the_server_mask() {
        let m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        assert_eq!(m.role(), Role::Member);
        assert!(m.require(Permission::SendMessages).is_ok());
        assert!(matches!(
            m.require(Permission::ManageChannels),
            Err(ApiError::Forbidden(_))
        ));
        assert!(matches!(m.require_owner(), Err(ApiError::Forbidden(_))));

        let promoted = membership(
            uid(1),
            uid(2),
            Permissions::DEFAULT_MEMBER.with(Permission::ManageChannels),
        );
        assert!(promoted.require(Permission::ManageChannels).is_ok());
        assert!(promoted.require(Permission::ManageServer).is_err());
    }

    #[test]
    fn member_holds_the_union_of_base_and_roles() {
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.role_ids = vec![uid(10)];
        m.role_permissions = Permissions::NONE
            .with(Permission::ModerateMembers)
            .with(Permission::ManageMessages);
        let flags = m.permissions();
        assert!(
            flags.contains(Permission::SendMessages),
            "from the base role"
        );
        assert!(flags.contains(Permission::ModerateMembers), "from the role");
        assert!(flags.contains(Permission::ManageMessages), "from the role");
        assert!(!flags.contains(Permission::ManageServer));
        assert_eq!(flags.bits(), Permissions::DEFAULT_MEMBER.bits() | 64 | 256);
        assert!(m.require(Permission::ModerateMembers).is_ok());

        // Roles add nothing for the owner, who already holds everything.
        let mut owner = membership(uid(1), uid(1), Permissions::NONE);
        owner.role_permissions = Permissions::NONE.with(Permission::SendFiles);
        assert_eq!(owner.permissions(), Permissions::ALL);
    }

    #[test]
    fn a_flag_both_the_base_role_and_a_role_grant_stays_held() {
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.role_ids = vec![uid(10)];
        m.role_permissions = Permissions::NONE.with(Permission::SendMessages);
        assert!(
            m.require(Permission::SendMessages).is_ok(),
            "send_messages lost: {}",
            m.permissions()
        );
    }

    #[test]
    fn a_timeout_suspends_writing_and_voice_but_not_the_grant() {
        let until = Utc::now();
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.role_permissions = Permissions::NONE.with(Permission::ModerateMembers);
        m.timeout_until = Some(until);
        for flag in Permissions::TIMEOUT.iter() {
            assert!(!m.can(flag), "{flag:?}");
            assert!(
                matches!(m.require(flag), Err(ApiError::TimedOut { until: u }) if u == until),
                "{flag:?}"
            );
        }
        for kept in [
            Permission::ViewChannels,
            Permission::ReadHistory,
            Permission::EmbedLinks,
            Permission::VoiceActivity,
            Permission::ModerateMembers,
        ] {
            assert!(m.require(kept).is_ok(), "{kept:?}");
        }
        assert_eq!(
            m.permissions(),
            Permissions::DEFAULT_MEMBER.with(Permission::ModerateMembers),
            "the roles' grant stays"
        );
        assert!(
            matches!(
                m.require(Permission::ManageServer),
                Err(ApiError::Forbidden(_))
            ),
            "a flag not granted is no timeout"
        );

        let mut admin = membership(uid(1), uid(3), Permissions::NONE);
        admin.role_permissions = Permissions::NONE.with(Permission::Administrator);
        admin.timeout_until = Some(until);
        assert!(!admin.can(Permission::SendMessages));
        assert!(admin.can(Permission::ManageServer));
    }

    #[test]
    fn a_waiting_period_suspends_like_a_timeout_and_a_timeout_answers_first() {
        let timeout = Utc::now() + chrono::TimeDelta::hours(1);
        let waiting = Utc::now() + chrono::TimeDelta::minutes(5);
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.waiting_until = Some(waiting);
        for flag in Permissions::TIMEOUT.iter() {
            assert!(!m.can(flag), "{flag:?}");
            assert!(
                matches!(m.require(flag), Err(ApiError::WaitingPeriod { until }) if until == waiting),
                "{flag:?}"
            );
        }
        assert!(m.require(Permission::ViewChannels).is_ok());
        assert!(
            matches!(
                m.require(Permission::ManageServer),
                Err(ApiError::Forbidden(_))
            ),
            "a flag not granted is no waiting period"
        );

        m.timeout_until = Some(timeout);
        assert!(matches!(
            m.require(Permission::SendMessages),
            Err(ApiError::TimedOut { until }) if until == timeout
        ));

        m.timeout_until = None;
        m.waiting_until = None;
        assert!(m.require(Permission::SendMessages).is_ok());
    }

    #[test]
    fn rules_to_accept_suspend_after_a_timeout_and_before_a_waiting_period() {
        let until = Utc::now();
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.role_permissions = Permissions::NONE.with(Permission::Administrator);
        m.needs_rules = true;
        m.waiting_until = Some(until);
        for flag in Permissions::TIMEOUT.iter() {
            assert!(!m.can(flag), "{flag:?}");
            assert!(
                matches!(m.require(flag), Err(ApiError::RulesNotAccepted)),
                "{flag:?}"
            );
        }
        for kept in [Permission::ViewChannels, Permission::ManageServer] {
            assert!(m.require(kept).is_ok(), "{kept:?}");
        }
        m.timeout_until = Some(until);
        assert!(matches!(
            m.require(Permission::SendMessages),
            Err(ApiError::TimedOut { .. })
        ));
        assert!(!m.clone().in_call().can(Permission::Speak), "a timeout");
        m.timeout_until = None;
        m.waiting_until = None;
        assert!(m.in_call().can(Permission::Speak));
    }

    #[test]
    fn the_owner_ranks_above_every_role_and_a_member_without_roles_below() {
        let ranks = [
            Rank::Owner,
            Rank::Role(0),
            Rank::Role(1),
            Rank::Role(7),
            Rank::Base,
        ];
        for (i, higher) in ranks.iter().enumerate() {
            assert!(!higher.outranks(*higher), "{higher:?} outranks itself");
            for lower in &ranks[i + 1..] {
                assert!(higher.outranks(*lower), "{higher:?} over {lower:?}");
                assert!(!lower.outranks(*higher), "{lower:?} over {higher:?}");
            }
        }
    }

    #[test]
    fn only_a_role_below_the_top_one_is_outranked() {
        assert!(Rank::Owner.outranks_role(0));
        assert!(Rank::Role(2).outranks_role(3));
        assert!(!Rank::Role(2).outranks_role(2), "the own top role");
        assert!(!Rank::Role(2).outranks_role(1));
        assert!(!Rank::Base.outranks_role(49));
    }

    #[test]
    fn rank_comes_from_ownership_and_the_top_role() {
        let (owner, user) = (uid(1), uid(2));
        let mut m = membership(owner, user, Permissions::DEFAULT_MEMBER);
        assert_eq!(m.rank(), Rank::Base);
        m.top_position = Some(4);
        assert_eq!(m.rank(), Rank::Role(4));
        let mut o = membership(owner, owner, Permissions::NONE);
        o.top_position = Some(9);
        assert_eq!(o.rank(), Rank::Owner);

        let mut peer = membership(owner, uid(3), Permissions::DEFAULT_MEMBER);
        peer.top_position = Some(4);
        assert!(matches!(
            m.require_outranks(&peer),
            Err(ApiError::RoleHierarchy)
        ));
        peer.top_position = Some(5);
        assert!(m.require_outranks(&peer).is_ok());
        assert!(m.require_outranks_role(5).is_ok());
        assert!(matches!(
            m.require_outranks_role(4),
            Err(ApiError::RoleHierarchy)
        ));
    }

    #[test]
    fn only_held_flags_may_be_granted() {
        let mut m = membership(uid(1), uid(2), Permissions::DEFAULT_MEMBER);
        m.role_permissions = Permissions::NONE.with(Permission::ManageServer);
        let held = Permissions::NONE
            .with(Permission::SendMessages)
            .with(Permission::ManageServer);
        assert!(m.require_held(held).is_ok());
        assert!(m.require_held(Permissions::NONE).is_ok());
        assert!(matches!(
            m.require_held(held.with(Permission::ModerateMembers)),
            Err(ApiError::PermissionNotHeld)
        ));
        let o = membership(uid(1), uid(1), Permissions::NONE);
        assert!(o.require_held(Permissions::ALL).is_ok());
    }

    #[test]
    fn sees_unlimited_channels_and_those_of_a_held_role() {
        let (owner, user) = (uid(1), uid(2));
        let (role, other) = (uid(10), uid(11));
        let mut m = membership(owner, user, Permissions::DEFAULT_MEMBER);
        assert!(m.sees(&channel(false, vec![])));
        assert!(!m.sees(&channel(true, vec![role])));
        assert!(!m.sees(&channel(true, vec![])), "no roles left: owner only");

        m.role_ids = vec![other, role];
        assert!(m.sees(&channel(true, vec![role])));
        assert!(!m.sees(&channel(true, vec![uid(12)])));

        let o = membership(owner, owner, Permissions::NONE);
        assert!(o.sees(&channel(true, vec![role])));
        assert!(o.sees(&channel(true, vec![])));
    }

    fn category(limited: bool, role_ids: Vec<Uuid>) -> Category {
        Category {
            id: uid(300),
            server_id: uid(100),
            name: "Spiele".into(),
            starter_key: None,
            created_at: Utc::now(),
            limited,
            role_ids,
            send_limited: false,
            send_role_ids: Vec::new(),
        }
    }

    #[test]
    fn sees_unlimited_categories_and_those_of_a_held_role() {
        let (owner, user) = (uid(1), uid(2));
        let (role, other) = (uid(10), uid(11));
        let mut m = membership(owner, user, Permissions::DEFAULT_MEMBER);
        assert!(m.sees_category(&category(false, vec![])));
        assert!(!m.sees_category(&category(true, vec![role])));
        assert!(
            !m.sees_category(&category(true, vec![])),
            "no roles left: owner only"
        );

        m.role_ids = vec![other, role];
        assert!(m.sees_category(&category(true, vec![role])));
        assert!(!m.sees_category(&category(true, vec![uid(12)])));

        let o = membership(owner, owner, Permissions::NONE);
        assert!(o.sees_category(&category(true, vec![role])));
        assert!(o.sees_category(&category(true, vec![])));

        let mut admin = membership(owner, uid(3), Permissions::NONE);
        admin.role_permissions = Permissions::NONE.with(Permission::Administrator);
        assert!(admin.sees_category(&category(true, vec![role])));
    }

    #[test]
    fn sees_a_limited_channel_opened_to_them_alone() {
        let (owner, user, other) = (uid(1), uid(2), uid(3));
        let m = membership(owner, user, Permissions::DEFAULT_MEMBER);
        let opened = |members: Vec<Uuid>| Channel {
            member_ids: members,
            ..channel(true, vec![uid(10)])
        };
        assert!(m.sees(&opened(vec![other, user])));
        assert!(!m.sees(&opened(vec![other])));
        assert!(!m.sees(&opened(vec![])));
    }

    #[test]
    fn without_view_channels_sees_no_channel_and_no_category() {
        let (owner, user) = (uid(1), uid(2));
        let (role, other) = (uid(10), uid(11));
        let base =
            Permissions::DEFAULT_MEMBER.minus(Permissions::NONE.with(Permission::ViewChannels));
        let mut m = membership(owner, user, base);
        m.role_ids = vec![role];
        let opened = Channel {
            member_ids: vec![user],
            ..channel(true, vec![])
        };
        assert!(!m.sees(&channel(false, vec![])), "not even an open one");
        assert!(!m.sees(&channel(true, vec![role])));
        assert!(!m.sees(&opened), "nor one opened to them alone");
        assert!(!m.sees_category(&category(false, vec![])));
        assert!(!m.sees_category(&category(true, vec![role])));

        // A role with the flag brings each channel's own list back.
        m.role_permissions = Permissions::NONE.with(Permission::ViewChannels);
        assert!(m.sees(&channel(false, vec![])));
        assert!(m.sees(&channel(true, vec![role])));
        assert!(!m.sees(&channel(true, vec![other])));
        assert!(m.sees(&opened));
        assert!(m.sees_category(&category(false, vec![])));
        assert!(!m.sees_category(&category(true, vec![other])));

        let o = membership(owner, owner, base);
        assert!(o.sees(&channel(true, vec![])));
        assert!(o.sees_category(&category(true, vec![])));
        let mut admin = membership(owner, uid(3), base);
        admin.role_permissions = Permissions::NONE.with(Permission::Administrator);
        assert!(admin.sees(&channel(true, vec![])));
        assert!(admin.sees_category(&category(true, vec![])));
    }

    #[test]
    fn talks_in_open_channels_and_those_of_a_held_role() {
        let (owner, user) = (uid(1), uid(2));
        let (role, other) = (uid(10), uid(11));
        let mut m = membership(owner, user, Permissions::DEFAULT_MEMBER);
        assert!(m.talks_in(&channel(false, vec![])));
        assert!(m.talks_in(&channel(true, vec![role])), "sight is apart");
        assert!(!m.talks_in(&send_limited(vec![role])));
        assert!(!m.talks_in(&send_limited(vec![])), "no roles left");

        m.role_ids = vec![other, role];
        assert!(m.talks_in(&send_limited(vec![role])));
        assert!(!m.talks_in(&send_limited(vec![uid(12)])));

        let o = membership(owner, owner, Permissions::NONE);
        assert!(o.talks_in(&send_limited(vec![role])));
        assert!(o.talks_in(&send_limited(vec![])));

        let mut admin = membership(owner, uid(3), Permissions::NONE);
        admin.role_ids = vec![other];
        admin.role_permissions = Permissions::NONE.with(Permission::Administrator);
        assert!(admin.talks_in(&send_limited(vec![role])));
        assert!(admin.talks_in(&send_limited(vec![])));
    }

    /// GEL-198: nobody speaks in the AFK channel, and it is never full.
    #[test]
    fn the_afk_channel_is_silent_for_everybody_and_has_no_limit() {
        let (owner, user) = (uid(1), uid(2));
        let mut room = channel(false, vec![]);
        room.user_limit = Some(1);
        for member in [owner, user] {
            let mut m = membership(owner, member, Permissions::DEFAULT_MEMBER);
            assert!(m.talks_in(&room));
            assert_eq!(m.user_limit(&room), (member == user).then_some(1));
            m.server.afk_channel_id = Some(room.id);
            assert!(!m.talks_in(&room));
            assert_eq!(m.user_limit(&room), None);
        }
    }
}
