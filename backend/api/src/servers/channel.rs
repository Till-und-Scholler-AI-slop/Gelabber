//! Categories and channels of a server. Both require `manage_channels` to
//! change; reading is part of the server detail (`GET /api/servers/{id}`).
//!
//! A channel has two lists, each open to everyone or limited ([`RoleList`]):
//! who sees it (`limited`, `role_ids` v0.10, single `member_ids` GEL-99) and
//! who writes in a text channel or speaks in a voice channel
//! (`send_limited`, `send_role_ids`, GEL-92). [`resolve`] decides what a
//! create or update leaves of each. A channel the caller cannot see is a
//! `404` here as everywhere else; changing either list runs the
//! access-change flow of [`access`].
//!
//! A category carries the same two lists (GEL-95), without single members.
//! They decide who sees the category itself and what a new channel in it
//! starts with; channels already in it keep their own lists until
//! `apply-access` copies the category's onto them. Nothing follows the
//! category later by itself.

use std::collections::HashMap;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{patch, post};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgExecutor, PgPool};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::forums::tags::Tag;
use crate::gateway::Recheck;
use crate::gateway::protocol::EventNews;
use crate::i18n::Starter;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

use super::access;
use super::audit::{self, Action, Changes, Entry};
use super::content_warning::ContentWarning;
use super::events;
use super::membership::{self, Membership};
use super::permissions::Permission;
use super::position::channel_order;
use super::roles;
use super::validate;
use super::webhooks;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/categories", post(create_category))
        .route(
            "/api/categories/{id}",
            patch(update_category).delete(delete_category),
        )
        .route(
            "/api/categories/{id}/apply-access",
            post(apply_category_access),
        )
        .route("/api/servers/{id}/channels", post(create_channel))
        .route(
            "/api/channels/{id}",
            patch(update_channel).delete(delete_channel),
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Text,
    Voice,
    /// 1:1 DM. Not creatable via `/api/servers/{id}/channels`.
    Dm,
    /// A group conversation among friends (GEL-311), opened via
    /// `/api/dms/groups`.
    Group,
    /// Holds posts instead of messages (GEL-272, [`crate::forums`]).
    Forum,
    /// A forum shown as a gallery (GEL-276): each post starts with a file, and
    /// its title may be empty.
    Media,
    /// A post under a forum or a media channel (`Channel::parent_id`), its
    /// title the channel's name. Never in a server's channel list.
    Post,
}

impl ChannelKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Voice => "voice",
            Self::Dm => "dm",
            Self::Group => "group",
            Self::Forum => "forum",
            Self::Media => "media",
            Self::Post => "post",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "text" => Some(Self::Text),
            "voice" => Some(Self::Voice),
            "dm" => Some(Self::Dm),
            "group" => Some(Self::Group),
            "forum" => Some(Self::Forum),
            "media" => Some(Self::Media),
            "post" => Some(Self::Post),
            _ => None,
        }
    }

    /// Its messages are in posts under it: a forum or a media channel. In SQL
    /// `kind IN ('forum','media')`.
    pub fn holds_posts(self) -> bool {
        matches!(self, Self::Forum | Self::Media)
    }

    /// A conversation of its `channel_members` outside any server: a DM or
    /// a group. Where only a DM fits (a pair key, one peer, requests,
    /// closing), ask for [`Self::Dm`] itself.
    pub fn is_conversation(self) -> bool {
        matches!(self, Self::Dm | Self::Group)
    }
}

impl From<String> for ChannelKind {
    /// Column → enum. The CHECK constraint guarantees one of these names.
    fn from(value: String) -> Self {
        Self::from_name(&value).unwrap_or(Self::Text)
    }
}

/// The microphone bitrate people in a voice channel send with (GEL-158). The
/// clients know the numbers; a personal economy mode still caps lower.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioQuality {
    #[default]
    Standard,
    High,
    Music,
}

impl AudioQuality {
    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::High => "high",
            Self::Music => "music",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "standard" => Some(Self::Standard),
            "high" => Some(Self::High),
            "music" => Some(Self::Music),
            _ => None,
        }
    }
}

impl From<String> for AudioQuality {
    /// Column → enum. The CHECK constraint guarantees one of the names.
    fn from(value: String) -> Self {
        Self::from_name(&value).unwrap_or_default()
    }
}

/// The select list that builds a [`Category`] from `categories ca`, as
/// [`channel_columns`] does for a channel.
macro_rules! category_columns {
    () => {
        "ca.id, ca.server_id, ca.name, ca.starter_key, ca.created_at, ca.limited, \
         ARRAY(SELECT cr.role_id FROM category_roles cr WHERE cr.category_id = ca.id \
               ORDER BY cr.role_id) AS role_ids, ca.send_limited, \
         ARRAY(SELECT cr.role_id FROM category_send_roles cr WHERE cr.category_id = ca.id \
               ORDER BY cr.role_id) AS send_role_ids"
    };
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Category {
    pub id: Uuid,
    pub server_id: Uuid,
    /// As stored; a reader sees `starter_key`'s name instead while it is
    /// set, as on a [`Channel`].
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<Starter>,
    pub created_at: DateTime<Utc>,
    /// Who sees the category and the channels created in it, as on a
    /// [`Channel`] (GEL-95). A category has no single members.
    pub limited: bool,
    pub role_ids: Vec<Uuid>,
    /// Who writes or speaks in the channels created in it.
    pub send_limited: bool,
    pub send_role_ids: Vec<Uuid>,
}

impl Category {
    /// One of its lists: what a new channel in it starts with.
    fn setting(&self, list: RoleList) -> Setting {
        match list {
            RoleList::Sees => Setting::of(self.limited, &self.role_ids, &[]),
            RoleList::Talks => Setting::of(self.send_limited, &self.send_role_ids, &[]),
        }
    }
}

/// The select list that builds a [`Channel`] from `channels c`. Every query
/// that returns one uses it (`INSERT … AS c` / `UPDATE … AS c` included).
/// Who sees a post and who writes in it are its forum's lists.
macro_rules! channel_columns {
    () => {
        "c.id, c.server_id, c.category_id, c.name, c.starter_key, c.kind, c.created_at, \
         COALESCE((SELECT p.limited FROM channels p WHERE p.id = c.parent_id), c.limited) \
             AS limited, \
         ARRAY(SELECT cr.role_id FROM channel_roles cr \
               WHERE cr.channel_id = COALESCE(c.parent_id, c.id) \
               ORDER BY cr.role_id) AS role_ids, \
         ARRAY(SELECT am.user_id FROM channel_access_members am \
               WHERE am.channel_id = COALESCE(c.parent_id, c.id) \
               ORDER BY am.user_id) AS member_ids, \
         COALESCE((SELECT p.send_limited FROM channels p WHERE p.id = c.parent_id), \
                  c.send_limited) AS send_limited, \
         ARRAY(SELECT cr.role_id FROM channel_send_roles cr \
               WHERE cr.channel_id = COALESCE(c.parent_id, c.id) \
               ORDER BY cr.role_id) AS send_role_ids, c.user_limit, c.audio_quality, c.topic, \
         COALESCE((SELECT p.content_warning FROM channels p WHERE p.id = c.parent_id), \
                  c.content_warning) AS content_warning, \
         c.parent_id, c.require_tag, \
         COALESCE((SELECT jsonb_agg(jsonb_build_object('id', t.id, 'name', t.name, \
                                                       'emoji', t.emoji) \
                                    ORDER BY t.position, t.id) \
                     FROM forum_tags t WHERE t.forum_id = c.id), '[]'::jsonb) AS tags"
    };
}
pub(crate) use channel_columns;

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Channel {
    pub id: Uuid,
    pub server_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    /// As stored: the audit log and the exports keep it.
    pub name: String,
    /// Set until someone renames one of a new server's first channels
    /// (GEL-115): the clients then show its name in their own language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starter_key: Option<Starter>,
    #[sqlx(try_from = "String")]
    pub kind: ChannelKind,
    pub created_at: DateTime<Utc>,
    /// Seen only by the owner, administrators, holders of one of `role_ids`
    /// (v0.10) and the `member_ids` (GEL-99). A limited channel with neither
    /// is the owner's and administrators' alone. Always false for DMs.
    pub limited: bool,
    /// The roles a limited channel is for; empty when it is not limited.
    pub role_ids: Vec<Uuid>,
    /// The single members a limited channel is opened to, by user id; empty
    /// when it is not limited. Leaving the server drops one for good.
    pub member_ids: Vec<Uuid>,
    /// Only the owner, administrators and holders of one of `send_role_ids`
    /// write in this text channel or speak in this voice channel (GEL-92);
    /// `send_messages` and `speak` still apply. A send-limited channel whose
    /// last role was deleted is the owner's and administrators' alone.
    /// Always false for DMs.
    pub send_limited: bool,
    /// The roles of a send-limited channel; empty when it is not.
    pub send_role_ids: Vec<Uuid>,
    /// How many people may be in this voice channel at once (GEL-158); `None`
    /// for no limit and for every other kind.
    pub user_limit: Option<i16>,
    /// `standard` for every other kind.
    #[sqlx(try_from = "String")]
    pub audio_quality: AudioQuality,
    /// What the channel is for (GEL-186), written like a message: it
    /// mentions nobody and gets no link previews. Never empty. A forum's is
    /// the guideline people read before they post.
    pub topic: Option<String>,
    /// The notice in front of the channel (GEL-264,
    /// [`super::content_warning`]), for a post its forum's; `None` for none.
    pub content_warning: Option<ContentWarning>,
    /// The forum a post is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
    /// A new post in this forum needs one of its tags.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub require_tag: bool,
    /// A forum's tags, oldest first.
    #[serde(skip_serializing_if = "no_tags")]
    pub tags: sqlx::types::Json<Vec<Tag>>,
}

fn no_tags(tags: &sqlx::types::Json<Vec<Tag>>) -> bool {
    tags.is_empty()
}

impl Channel {
    /// One of its lists as it stands.
    fn setting(&self, list: RoleList) -> Setting {
        match list {
            RoleList::Sees => Setting::of(self.limited, &self.role_ids, &self.member_ids),
            RoleList::Talks => Setting::of(self.send_limited, &self.send_role_ids, &[]),
        }
    }
}

/// One of the two lists of a channel or a category. Each is open to
/// everyone or limited; a limited list whose last role was deleted stays
/// limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleList {
    /// Who sees it: `limited`, `channel_roles` / `category_roles`, and on a
    /// channel `channel_access_members`.
    Sees,
    /// Who writes or speaks: `send_limited`, `channel_send_roles` /
    /// `category_send_roles`.
    Talks,
}

impl RoleList {
    const ALL: [Self; 2] = [Self::Sees, Self::Talks];

    /// The body field of its roles and the name their errors carry.
    fn field(self) -> &'static str {
        match self {
            Self::Sees => "role_ids",
            Self::Talks => "send_role_ids",
        }
    }

    /// The body field of its flag.
    fn flag_field(self) -> &'static str {
        match self {
            Self::Sees => "limited",
            Self::Talks => "send_limited",
        }
    }

    fn of(self, holder: &Holder) -> &ListStatements {
        match self {
            Self::Sees => &holder.sees,
            Self::Talks => &holder.talks,
        }
    }
}

/// What a list is set to, on a channel or a category.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Setting {
    /// Everyone; the list holds no rows.
    Open,
    /// The owner, administrators and those named. With neither roles nor
    /// members: "Nur Inhaber" (sight) or "Nur Administratoren" (talk).
    /// Members only ever on a channel's sight list.
    Limited {
        roles: Vec<Uuid>,
        members: Vec<Uuid>,
    },
}

impl Setting {
    /// From a row's flag, roles and single members.
    fn of(limited: bool, roles: &[Uuid], members: &[Uuid]) -> Self {
        if limited {
            Self::Limited {
                roles: roles.to_vec(),
                members: members.to_vec(),
            }
        } else {
            Self::Open
        }
    }

    fn roles(&self) -> &[Uuid] {
        match self {
            Self::Open => &[],
            Self::Limited { roles, .. } => roles,
        }
    }

    fn members(&self) -> &[Uuid] {
        match self {
            Self::Open => &[],
            Self::Limited { members, .. } => members,
        }
    }
}

/// The fields a create or update body gives for one list; `None` is absent.
#[derive(Debug, Default)]
struct Given {
    limited: Option<bool>,
    roles: Option<Vec<Uuid>>,
    /// Only a channel's sight list has single members.
    members: Option<Vec<Uuid>>,
}

/// What a touched list becomes, from the fields given and the list as it
/// stands (open on create). Absent ids keep the current ones, so a client
/// that sends only `role_ids` never drops single members. An absent flag
/// limits unless both end up empty (`role_ids: []` opens, as before
/// GEL-99). An explicit `false` next to given ids is `Err` with the flag's
/// field.
fn resolve(list: RoleList, given: Given, current: &Setting) -> Result<Setting, &'static str> {
    let named = |ids: &Option<Vec<Uuid>>| ids.as_ref().is_some_and(|ids| !ids.is_empty());
    if given.limited == Some(false) {
        return if named(&given.roles) || named(&given.members) {
            Err(list.flag_field())
        } else {
            Ok(Setting::Open)
        };
    }
    let roles = given.roles.unwrap_or_else(|| current.roles().to_vec());
    let members = given.members.unwrap_or_else(|| current.members().to_vec());
    let limited = given
        .limited
        .unwrap_or(!(roles.is_empty() && members.is_empty()));
    Ok(Setting::of(limited, &roles, &members))
}

/// The statements behind one role list of one kind of holder.
struct ListStatements {
    /// Clears the rows (`$1` the holder).
    clear: &'static str,
    /// Inserts the new ones (`$1` server, `$2` holder, `$3` roles).
    insert: &'static str,
    /// Sets the flag (`$1` holder, `$2` limited).
    flag: &'static str,
    /// Puts role `$2` wherever role `$1` stands, for a copy of a role.
    copy_role: &'static str,
}

macro_rules! list_statements {
    ($holders:literal, $flag:literal, $rows:literal, $holder_id:literal) => {
        ListStatements {
            clear: concat!("DELETE FROM ", $rows, " WHERE ", $holder_id, " = $1"),
            insert: concat!(
                "INSERT INTO ",
                $rows,
                " (server_id, ",
                $holder_id,
                ", role_id) \
                 SELECT $1, $2, unnest($3::uuid[])"
            ),
            flag: concat!("UPDATE ", $holders, " SET ", $flag, " = $2 WHERE id = $1"),
            copy_role: concat!(
                "INSERT INTO ",
                $rows,
                " (server_id, ",
                $holder_id,
                ", role_id) \
                 SELECT server_id, ",
                $holder_id,
                ", $2 FROM ",
                $rows,
                " WHERE role_id = $1"
            ),
        }
    };
}

/// What carries the two lists, and where it keeps them.
struct Holder {
    sees: ListStatements,
    talks: ListStatements,
    /// The sight list's single members (GEL-99): clear (`$1` the holder)
    /// and insert (`$1` server, `$2` holder, `$3` users). Channels only.
    members: Option<[&'static str; 2]>,
}

const CHANNEL: Holder = Holder {
    sees: list_statements!("channels", "limited", "channel_roles", "channel_id"),
    talks: list_statements!(
        "channels",
        "send_limited",
        "channel_send_roles",
        "channel_id"
    ),
    members: Some([
        "DELETE FROM channel_access_members WHERE channel_id = $1",
        "INSERT INTO channel_access_members (server_id, channel_id, user_id) \
         SELECT $1, $2, unnest($3::uuid[])",
    ]),
};

const CATEGORY: Holder = Holder {
    sees: list_statements!("categories", "limited", "category_roles", "category_id"),
    talks: list_statements!(
        "categories",
        "send_limited",
        "category_send_roles",
        "category_id"
    ),
    members: None,
};

/// For a copy of a role: every statement that puts it in each role list of
/// channels and categories the original is in.
pub(crate) fn copy_role_statements() -> impl Iterator<Item = &'static str> {
    [&CHANNEL, &CATEGORY]
        .into_iter()
        .flat_map(|holder| RoleList::ALL.map(|list| list.of(holder).copy_role))
}

/// The list fields of a create or update body, channel or category;
/// [`resolve`] says what they do. A channel also takes `member_ids`.
#[derive(Debug, Default, Deserialize)]
pub struct ListsBody {
    /// Who sees it: the flag (GEL-99) and roles (v0.10).
    pub limited: Option<bool>,
    pub role_ids: Option<Vec<String>>,
    /// Who writes (text) or speaks (voice): the flag (GEL-99) and roles
    /// (GEL-92).
    pub send_limited: Option<bool>,
    pub send_role_ids: Option<Vec<String>>,
}

/// The lists a body touches: a list is touched when any of its fields is
/// given.
struct Touched {
    sees: Option<Given>,
    talks: Option<Given>,
}

impl Touched {
    /// `member_ids` is `None` for a category, which has no single members.
    fn parse(body: ListsBody, member_ids: Option<Vec<String>>, errors: &mut FieldErrors) -> Self {
        let sees = (body.limited.is_some() || body.role_ids.is_some() || member_ids.is_some())
            .then(|| Given {
                limited: body.limited,
                roles: body
                    .role_ids
                    .and_then(|raw| validate::role_ids(&raw, RoleList::Sees.field(), errors)),
                members: member_ids.and_then(|raw| validate::member_ids(&raw, errors)),
            });
        let talks = (body.send_limited.is_some() || body.send_role_ids.is_some()).then(|| Given {
            limited: body.send_limited,
            roles: body
                .send_role_ids
                .and_then(|raw| validate::role_ids(&raw, RoleList::Talks.field(), errors)),
            members: None,
        });
        Self { sees, talks }
    }

    fn any(&self) -> bool {
        self.sees.is_some() || self.talks.is_some()
    }

    /// [`resolve`] for each touched list against what `current` says it is
    /// now; `422` with every flag field in error.
    fn resolve(self, current: impl Fn(RoleList) -> Setting) -> Result<RoleLists, ApiError> {
        let mut errors = FieldErrors::new();
        let mut resolved =
            |list: RoleList, given: Option<Given>| match resolve(list, given?, &current(list)) {
                Ok(setting) => Some(setting),
                Err(field) => {
                    errors.insert(field, "invalid");
                    None
                }
            };
        let lists = RoleLists {
            sees: resolved(RoleList::Sees, self.sees),
            talks: resolved(RoleList::Talks, self.talks),
        };
        validate::finish(errors)?;
        Ok(lists)
    }
}

/// The lists a create or update sets; `None` leaves one as it is.
#[derive(Default)]
struct RoleLists {
    sees: Option<Setting>,
    talks: Option<Setting>,
}

impl RoleLists {
    /// Each list this leaves out taken from the category, as a new channel
    /// in it gets them (GEL-95). A category has no single members.
    fn or_category(self, category: &Category) -> Self {
        Self {
            sees: self.sees.or_else(|| Some(category.setting(RoleList::Sees))),
            talks: self
                .talks
                .or_else(|| Some(category.setting(RoleList::Talks))),
        }
    }

    fn set(&self) -> impl Iterator<Item = (RoleList, &Setting)> {
        [(RoleList::Sees, &self.sees), (RoleList::Talks, &self.talks)]
            .into_iter()
            .filter_map(|(list, setting)| Some((list, setting.as_ref()?)))
    }

    /// `422` unless every role is a role of the server and every member one
    /// of its members.
    async fn check(&self, db: &mut PgConnection, server_id: Uuid) -> Result<(), ApiError> {
        for (list, setting) in self.set() {
            roles::check_roles(db, server_id, setting.roles(), list.field()).await?;
            let members = setting.members();
            if members.is_empty() {
                continue;
            }
            let found: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM server_members WHERE server_id = $1 AND user_id = ANY($2)",
            )
            .bind(server_id)
            .bind(members)
            .fetch_one(&mut *db)
            .await?;
            if found != members.len() as i64 {
                return Err(ApiError::Validation(FieldErrors::from([(
                    "member_ids",
                    "invalid",
                )])));
            }
        }
        Ok(())
    }

    /// Replaces each list given on the channel or category `id`: an open one
    /// holds no rows.
    async fn write(
        &self,
        db: &mut PgConnection,
        holder: &Holder,
        server_id: Uuid,
        id: Uuid,
    ) -> Result<(), ApiError> {
        for (list, setting) in self.set() {
            let statements = list.of(holder);
            sqlx::query(statements.clear)
                .bind(id)
                .execute(&mut *db)
                .await?;
            sqlx::query(statements.insert)
                .bind(server_id)
                .bind(id)
                .bind(setting.roles())
                .execute(&mut *db)
                .await?;
            sqlx::query(statements.flag)
                .bind(id)
                .bind(matches!(setting, Setting::Limited { .. }))
                .execute(&mut *db)
                .await?;
            let (RoleList::Sees, Some([clear, insert])) = (list, holder.members) else {
                debug_assert!(setting.members().is_empty(), "members on {list:?}");
                continue;
            };
            sqlx::query(clear).bind(id).execute(&mut *db).await?;
            sqlx::query(insert)
                .bind(server_id)
                .bind(id)
                .bind(setting.members())
                .execute(&mut *db)
                .await?;
        }
        Ok(())
    }
}

pub async fn list_categories(
    db: impl PgExecutor<'_>,
    server_id: Uuid,
) -> Result<Vec<Category>, ApiError> {
    Ok(sqlx::query_as::<_, Category>(concat!(
        "SELECT ",
        category_columns!(),
        " FROM categories ca WHERE ca.server_id = $1 ORDER BY ca.position, ca.created_at, ca.id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

async fn get_category<'e>(
    db: impl PgExecutor<'e>,
    category_id: Uuid,
) -> Result<Option<Category>, ApiError> {
    Ok(sqlx::query_as::<_, Category>(concat!(
        "SELECT ",
        category_columns!(),
        " FROM categories ca WHERE ca.id = $1"
    ))
    .bind(category_id)
    .fetch_optional(db)
    .await?)
}

/// The server's channels, without the posts of its forums.
pub async fn list_channels(
    db: impl PgExecutor<'_>,
    server_id: Uuid,
) -> Result<Vec<Channel>, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.server_id = $1 AND c.parent_id IS NULL ORDER BY ",
        channel_order!()
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

/// Last in the list.
pub async fn insert_category<'e>(
    db: impl PgExecutor<'e>,
    server_id: Uuid,
    name: &str,
) -> Result<Category, ApiError> {
    Ok(sqlx::query_as::<_, Category>(concat!(
        "INSERT INTO categories AS ca (server_id, name, position) \
         VALUES ($1, $2, (SELECT COALESCE(max(position) + 1, 0) FROM categories \
                           WHERE server_id = $1)) \
         RETURNING ",
        category_columns!()
    ))
    .bind(server_id)
    .bind(name)
    .fetch_one(db)
    .await?)
}

/// Last in its category, or among those of its kind without one.
pub async fn insert_channel<'e>(
    db: impl PgExecutor<'e>,
    server_id: Uuid,
    category_id: Option<Uuid>,
    name: &str,
    kind: ChannelKind,
    topic: Option<&str>,
    content_warning: Option<ContentWarning>,
) -> Result<Channel, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        // `clock_timestamp()`, not `now()`: two created at once can get the
        // same position, and then the later one goes last.
        "INSERT INTO channels AS c \
             (server_id, category_id, name, kind, topic, content_warning, created_at, position) \
         VALUES ($1, $2, $3, $4, $5, $6, clock_timestamp(), \
                 (SELECT COALESCE(max(position) + 1, 0) FROM channels \
                   WHERE server_id = $1 AND parent_id IS NULL)) \
         RETURNING ",
        channel_columns!()
    ))
    .bind(server_id)
    .bind(category_id)
    .bind(name)
    .bind(kind.name())
    .bind(topic)
    .bind(content_warning)
    .fetch_one(db)
    .await?)
}

pub async fn get<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    channel_id: Uuid,
) -> Result<Option<Channel>, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.id = $1"
    ))
    .bind(channel_id)
    .fetch_optional(db)
    .await?)
}

/// Those of `channel_ids` that exist, by id.
pub async fn by_ids<'e>(
    db: impl PgExecutor<'e>,
    channel_ids: &[Uuid],
) -> Result<HashMap<Uuid, Channel>, ApiError> {
    let channels = sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.id = ANY($1)"
    ))
    .bind(channel_ids)
    .fetch_all(db)
    .await?;
    Ok(channels.into_iter().map(|c| (c.id, c)).collect())
}

/// A category id from the client is only usable if it belongs to the same
/// server; anything else is reported as an invalid field, not as a 404 that
/// would confirm the foreign id exists.
async fn category_in<'e>(
    db: impl PgExecutor<'e>,
    server_id: Uuid,
    category_id: Uuid,
) -> Result<Category, ApiError> {
    get_category(db, category_id)
        .await?
        .filter(|category| category.server_id == server_id)
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("category_id", "invalid")])))
}

#[derive(Debug, Deserialize)]
pub struct CreateCategoryBody {
    #[serde(default)]
    pub name: String,
    /// As on a channel, without single members; an absent list is open
    /// (GEL-95).
    #[serde(flatten)]
    pub lists: ListsBody,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateCategoryBody {
    pub name: Option<String>,
    /// As on a channel.
    pub starter_key: Option<String>,
    /// As on a channel, without single members; an absent list is
    /// unchanged.
    #[serde(flatten)]
    pub lists: ListsBody,
}

#[derive(Debug, Default, Deserialize)]
pub struct ApplyAccessBody {
    pub channel_ids: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChannelBody {
    #[serde(default)]
    pub name: String,
    pub kind: Option<String>,
    pub category_id: Option<String>,
    /// A list with none of its fields given is the category's (GEL-95), open
    /// without a category.
    #[serde(flatten)]
    pub lists: ListsBody,
    /// Single members of the sight list (GEL-99).
    pub member_ids: Option<Vec<String>>,
    /// Blank for none, as without the field (GEL-186).
    pub topic: Option<String>,
    /// A [`ContentWarning`] name; `""` for none, as without the field.
    pub content_warning: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateChannelBody {
    /// A name other than the stored one is a rename and clears
    /// `starter_key`; the stored one alone is none.
    pub name: Option<String>,
    /// `""` clears it: the user, who saw the starter's name in their
    /// language, chose the stored one.
    pub starter_key: Option<String>,
    /// `""` moves the channel out of its category. It goes last in another
    /// one.
    pub category_id: Option<String>,
    /// A list with none of its fields given is unchanged.
    #[serde(flatten)]
    pub lists: ListsBody,
    /// Single members of the sight list (GEL-99).
    pub member_ids: Option<Vec<String>>,
    /// Voice channels only (GEL-158): 1 to 99 people, `0` lifts the limit.
    pub user_limit: Option<i64>,
    /// Voice channels only: an [`AudioQuality`] name.
    pub audio_quality: Option<String>,
    /// `""` clears it (GEL-186).
    pub topic: Option<String>,
    /// A [`ContentWarning`] name, `""` for none.
    pub content_warning: Option<String>,
    /// Forums only (GEL-272).
    pub require_tag: Option<bool>,
}

async fn create_category(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateCategoryBody>,
) -> Result<Response, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;

    let mut errors = FieldErrors::new();
    let name = validate::name(&body.name, &mut errors);
    let touched = Touched::parse(body.lists, None, &mut errors);
    validate::finish(errors)?;
    let lists = touched.resolve(|_| Setting::Open)?;

    // A category's lists change no one's access yet. The lock keeps its
    // roles from going away before they are written, and a channel created
    // in it from reading it half-written.
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    lists.check(&mut tx, server_id).await?;
    let created = insert_category(&mut *tx, server_id, &name.expect("validated")).await?;
    lists
        .write(&mut tx, &CATEGORY, server_id, created.id)
        .await?;
    let category = get_category(&mut *tx, created.id)
        .await?
        .ok_or(ApiError::NotFound)?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::CategoryCreate).target(category.id, &category.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, category_id = %category.id, limited = category.limited, send_limited = category.send_limited, "category created");
    access::publish_changed(&state, server_id).await;
    Ok((StatusCode::CREATED, Json(category)).into_response())
}

async fn update_category(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(category_id): Id,
    Body(body): Body<UpdateCategoryBody>,
) -> Result<Json<Category>, ApiError> {
    let (member, current) = category_for(&state.db, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;

    let mut errors = FieldErrors::new();
    let name = body.name.and_then(|raw| validate::name(&raw, &mut errors));
    let own_name = validate::own_name(body.starter_key.as_deref(), &mut errors);
    let touched = Touched::parse(body.lists, None, &mut errors);
    validate::finish(errors)?;
    if name.is_none() && !own_name && !touched.any() {
        return Ok(Json(current));
    }

    // See `create_category` for the lock.
    let server_id = current.server_id;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, current) = category_for_conn(&mut tx, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let lists = touched.resolve(|list| current.setting(list))?;
    lists.check(&mut tx, server_id).await?;
    lists
        .write(&mut tx, &CATEGORY, server_id, category_id)
        .await?;
    let updated = sqlx::query_as::<_, Category>(concat!(
        "UPDATE categories AS ca SET name = COALESCE($2, ca.name), \
             starter_key = CASE WHEN $3 OR $2 <> ca.name THEN NULL ELSE ca.starter_key END, \
             updated_at = now() \
         WHERE ca.id = $1 \
         RETURNING ",
        category_columns!()
    ))
    .bind(category_id)
    .bind(name.as_deref())
    .bind(own_name)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let changes = Changes::default()
        .field("name", &current.name, &updated.name)
        .field("limited", current.limited, updated.limited)
        .field("send_limited", current.send_limited, updated.send_limited);
    let changes = names_changed(
        &mut tx,
        changes,
        "roles",
        ROLE_NAMES,
        &current.role_ids,
        &updated.role_ids,
    )
    .await?;
    let changes = names_changed(
        &mut tx,
        changes,
        "send_roles",
        ROLE_NAMES,
        &current.send_role_ids,
        &updated.send_role_ids,
    )
    .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::CategoryUpdate)
            .target(category_id, &updated.name)
            .changes(changes),
    )
    .await?;
    tx.commit().await?;
    if updated != current {
        info!(server_id = %server_id, category_id = %category_id, limited = updated.limited, send_limited = updated.send_limited, "category changed");
        access::publish_changed(&state, server_id).await;
    }
    Ok(Json(updated))
}

async fn delete_category(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(category_id): Id,
) -> Result<StatusCode, ApiError> {
    let (member, _) = category_for(&state.db, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let server_id = member.server.id;

    // Locked so a channel created in it meanwhile does not lose it between
    // reading its lists and the insert.
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, category) = category_for_conn(&mut tx, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    // Channels stay (category_id → NULL via the foreign key) with their own
    // role lists; only the category's go.
    sqlx::query("DELETE FROM categories WHERE id = $1")
        .bind(category_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::CategoryDelete).target(category_id, &category.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, category_id = %category_id, "category deleted");
    access::publish_changed(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Gives the listed channels of the category both of its role lists, in
/// one access change (GEL-95). Every id must be a channel in this category
/// that the caller sees; otherwise `422 channel_ids` and nothing changes.
async fn apply_category_access(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(category_id): Id,
    Body(body): Body<ApplyAccessBody>,
) -> Result<StatusCode, ApiError> {
    let (member, category) = category_for(&state.db, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let mut errors = FieldErrors::new();
    let channel_ids = validate::channel_ids(body.channel_ids.as_deref(), &mut errors);
    validate::finish(errors)?;
    let channel_ids = channel_ids.expect("validated");
    if channel_ids.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }

    let server_id = category.server_id;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, category) = category_for_conn(&mut tx, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    // Rows locked: a move out of the category waits for this change.
    let channels = sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.id = ANY($1) FOR UPDATE OF c"
    ))
    .bind(&channel_ids)
    .fetch_all(&mut *tx)
    .await?;
    let valid = channels.len() == channel_ids.len()
        && channels
            .iter()
            .all(|channel| channel.category_id == Some(category_id) && member.sees(channel));
    if !valid {
        return Err(ApiError::Validation(FieldErrors::from([(
            "channel_ids",
            "invalid",
        )])));
    }

    // Exactly the category's lists, so single members of the channels go.
    let lists = RoleLists::default().or_category(&category);
    let before = access::snapshot(&state, &mut tx, server_id).await?;
    for channel in &channels {
        lists
            .write(&mut tx, &CHANNEL, server_id, channel.id)
            .await?;
    }
    access::after_change(&state, &mut tx, server_id, &before).await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::CategorySync).target(category_id, &category.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, category_id = %category_id, channels = channels.len(), limited = category.limited, send_limited = category.send_limited, "category access applied");
    access::announce(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateChannelBody>,
) -> Result<Response, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;

    let mut errors = FieldErrors::new();
    let kind = validate::kind(body.kind.as_deref(), &mut errors);
    let name = kind.and_then(|kind| validate::channel_name(&body.name, kind, &mut errors));
    let category_id = validate::category_id(body.category_id.as_deref(), &mut errors).flatten();
    let topic = validate::topic(body.topic.as_deref(), &mut errors).flatten();
    let topic = topic.as_deref();
    let warning = validate::content_warning(body.content_warning.as_deref(), &mut errors).flatten();
    let touched = Touched::parse(body.lists, body.member_ids, &mut errors);
    validate::finish(errors)?;
    let (kind, name) = (kind.expect("validated"), name.expect("validated"));
    let any = touched.any();
    let lists = touched.resolve(|_| Setting::Open)?;

    if !any && category_id.is_none() {
        let mut tx = state.db.begin().await?;
        let channel = insert_channel(
            &mut *tx,
            server_id,
            category_id,
            &name,
            kind,
            topic,
            warning,
        )
        .await?;
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(Action::ChannelCreate).target(channel.id, &channel.name),
        )
        .await?;
        tx.commit().await?;
        info!(server_id = %server_id, channel_id = %channel.id, kind = kind.name(), "channel created");
        access::publish_changed(&state, server_id).await;
        return Ok((StatusCode::CREATED, Json(channel)).into_response());
    }

    // With a role list or a category: the access-change flow, so the
    // channel is never open to everyone for a moment. A list the body
    // leaves out comes from the category, read inside the lock (GEL-95); a
    // list with any field given is the body's alone.
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let lists = match category_id {
        Some(category_id) => {
            lists.or_category(&category_in(&mut *tx, server_id, category_id).await?)
        }
        None => lists,
    };
    lists.check(&mut tx, server_id).await?;
    let before = access::snapshot(&state, &mut tx, server_id).await?;
    let created = insert_channel(
        &mut *tx,
        server_id,
        category_id,
        &name,
        kind,
        topic,
        warning,
    )
    .await?;
    lists
        .write(&mut tx, &CHANNEL, server_id, created.id)
        .await?;
    let channel = get(&mut *tx, created.id).await?.ok_or(ApiError::NotFound)?;
    access::after_change(&state, &mut tx, server_id, &before).await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ChannelCreate).target(channel.id, &channel.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, channel_id = %channel.id, kind = kind.name(), limited = channel.limited, members = channel.member_ids.len(), send_limited = channel.send_limited, "channel created");
    access::announce(&state, server_id).await;
    Ok((StatusCode::CREATED, Json(channel)).into_response())
}

async fn update_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
    Body(body): Body<UpdateChannelBody>,
) -> Result<Json<Channel>, ApiError> {
    let (member, current) = channel_for(&state.db, channel_id, user.id).await?;
    member.require(Permission::ManageChannels)?;

    let mut errors = FieldErrors::new();
    let name = body
        .name
        .and_then(|raw| validate::channel_name(&raw, current.kind, &mut errors));
    let own_name = validate::own_name(body.starter_key.as_deref(), &mut errors);
    let category = validate::category_id(body.category_id.as_deref(), &mut errors);
    let user_limit = validate::user_limit(body.user_limit, current.kind, &mut errors);
    let audio_quality =
        validate::audio_quality(body.audio_quality.as_deref(), current.kind, &mut errors);
    let topic = validate::topic(body.topic.as_deref(), &mut errors);
    let warning = validate::content_warning(body.content_warning.as_deref(), &mut errors);
    if body.require_tag.is_some() && !current.kind.holds_posts() {
        errors.insert("require_tag", "invalid");
    }
    let touched = Touched::parse(body.lists, body.member_ids, &mut errors);
    validate::finish(errors)?;
    let any = touched.any();
    if name.is_none()
        && !own_name
        && category.is_none()
        && user_limit.is_none()
        && audio_quality.is_none()
        && topic.is_none()
        && warning.is_none()
        && body.require_tag.is_none()
        && !any
    {
        return Ok(Json(current));
    }
    let server_id = current.server_id.ok_or(ApiError::NotFound)?;
    if let Some(Some(category_id)) = category {
        category_in(&state.db, server_id, category_id).await?;
    }

    // A change of a role list runs the access-change flow inside the
    // exclusive server lock. The other fields alone share it: a move
    // (`super::position`) holds it while it writes many channels, and this
    // change must not hold one of them while it waits for the server.
    let mut tx = membership::lock_server(&state.db, server_id, any).await?;
    // The channel as this change finds it, for the audit entry. The lock is
    // the one the update below takes, held from here so a concurrent rename
    // cannot slip in between.
    let old = sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.id = $1 FOR NO KEY UPDATE OF c"
    ))
    .bind(channel_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    let before = if any {
        // Again inside the lock: the caller's access and the lists may have
        // changed.
        let (member, locked) = channel_for_conn(&mut tx, channel_id, user.id).await?;
        member.require(Permission::ManageChannels)?;
        let lists = touched.resolve(|list| locked.setting(list))?;
        lists.check(&mut tx, server_id).await?;
        let before = access::snapshot(&state, &mut tx, server_id).await?;
        lists
            .write(&mut tx, &CHANNEL, server_id, channel_id)
            .await?;
        Some(before)
    } else {
        None
    };

    let updated = sqlx::query_as::<_, Channel>(concat!(
        "UPDATE channels AS c \
         SET name = COALESCE($2, c.name), \
             starter_key = CASE WHEN $8 OR $2 <> c.name THEN NULL ELSE c.starter_key END, \
             category_id = CASE WHEN $3 THEN $4 ELSE c.category_id END, \
             position = CASE WHEN $3 AND $4 IS DISTINCT FROM c.category_id \
                 THEN (SELECT max(position) + 1 FROM channels WHERE server_id = c.server_id) \
                 ELSE c.position END, \
             user_limit = CASE WHEN $5 THEN $6 ELSE c.user_limit END, \
             audio_quality = COALESCE($7, c.audio_quality), \
             topic = CASE WHEN $9 THEN $10 ELSE c.topic END, \
             content_warning = CASE WHEN $11 THEN $12 ELSE c.content_warning END, \
             require_tag = COALESCE($13, c.require_tag), \
             updated_at = now() \
         WHERE c.id = $1 \
         RETURNING ",
        channel_columns!()
    ))
    .bind(channel_id)
    .bind(name.as_deref())
    .bind(category.is_some())
    .bind(category.flatten())
    .bind(user_limit.is_some())
    .bind(user_limit.flatten())
    .bind(audio_quality.map(AudioQuality::name))
    .bind(own_name)
    .bind(topic.is_some())
    .bind(topic.flatten())
    .bind(warning.is_some())
    .bind(warning.flatten())
    .bind(body.require_tag)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if let Some(before) = &before {
        access::after_change(&state, &mut tx, server_id, before).await?;
    }
    let mut changes = Changes::default()
        .field("name", &old.name, &updated.name)
        .field("limited", old.limited, updated.limited)
        .field("send_limited", old.send_limited, updated.send_limited)
        .field("user_limit", old.user_limit, updated.user_limit)
        .field("audio_quality", old.audio_quality, updated.audio_quality)
        .field("require_tag", old.require_tag, updated.require_tag)
        .unnamed("channel_topic", old.topic != updated.topic)
        .field(
            "content_warning",
            old.content_warning,
            updated.content_warning,
        );
    if old.category_id != updated.category_id {
        changes = changes.field(
            "category",
            category_name(&mut tx, old.category_id).await?,
            category_name(&mut tx, updated.category_id).await?,
        );
    }
    let changes = names_changed(
        &mut tx,
        changes,
        "roles",
        ROLE_NAMES,
        &old.role_ids,
        &updated.role_ids,
    )
    .await?;
    let changes = names_changed(
        &mut tx,
        changes,
        "send_roles",
        ROLE_NAMES,
        &old.send_role_ids,
        &updated.send_role_ids,
    )
    .await?;
    let changes = names_changed(
        &mut tx,
        changes,
        "members",
        USER_NAMES,
        &old.member_ids,
        &updated.member_ids,
    )
    .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ChannelUpdate)
            .target(channel_id, &updated.name)
            .changes(changes),
    )
    .await?;
    tx.commit().await?;
    if before.is_some() {
        info!(server_id = %server_id, channel_id = %channel_id, limited = updated.limited, roles = updated.role_ids.len(), members = updated.member_ids.len(), send_limited = updated.send_limited, send_roles = updated.send_role_ids.len(), "channel access changed");
        access::announce(&state, server_id).await;
    } else if updated != old {
        access::publish_changed(&state, server_id).await;
    }
    Ok(Json(updated))
}

async fn delete_channel(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    let (_, channel) = channel_for(&state.db, channel_id, user.id).await?;
    let server_id = channel.server_id.ok_or(ApiError::NotFound)?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, channel) = channel_for_conn(&mut tx, channel_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    let cancelled = events::News::of_channel(&mut tx, channel_id, user.id).await?;
    state.gateway.revoke_channel(server_id, channel_id).await?;

    // A forum's posts go with it.
    let posts: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM channels WHERE parent_id = $1")
        .bind(channel_id)
        .fetch_all(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
    let pictures = webhooks::after_channel_removal(&mut tx, server_id).await?;
    // After the row: writers that held it have committed their outbox rows.
    // Delivered later, a row would bring back the realtime keys dropped below.
    sqlx::query("DELETE FROM gateway_outbox WHERE channel_id = $1 OR channel_id = ANY($2)")
        .bind(channel_id)
        .bind(&posts)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::ChannelDelete).target(channel_id, &channel.name),
    )
    .await?;
    tx.commit().await?;
    let gone: Vec<Uuid> = posts.iter().copied().chain([channel_id]).collect();
    state.gateway.drop_channel_logs(&gone).await;
    // Whoever had one of the posts open is subscribed to that post alone.
    state
        .gateway
        .announce_recheck(if posts.is_empty() {
            Recheck::Channel(channel_id)
        } else {
            Recheck::Server(server_id)
        })
        .await;
    info!(server_id = %member.server.id, channel_id = %channel_id, "channel deleted");
    for key in &pictures {
        crate::avatars::discard(&state, key).await;
    }
    access::publish_channel_deleted(&state, server_id, channel_id).await;
    for event in cancelled {
        event.tell(&state, EventNews::Cancelled).await;
    }
    if member.is_afk_channel(channel_id) || member.server.system_channel_id == Some(channel_id) {
        // The delete cleared the setting (`ON DELETE SET NULL`).
        access::publish_changed(&state, server_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Role names for the audit log, by id (`$1`).
const ROLE_NAMES: &str =
    "SELECT name FROM server_roles WHERE id = ANY($1) ORDER BY lower(name), id";
/// Member names likewise.
const USER_NAMES: &str = "SELECT name FROM users WHERE id = ANY($1) ORDER BY lower(name), id";

/// `changes` with `field` when the ids `old` and `new` (both sorted) differ,
/// as the names `sql` reads for them, so the entry outlives what it names.
async fn names_changed(
    db: &mut PgConnection,
    changes: Changes,
    field: &str,
    sql: &'static str,
    old: &[Uuid],
    new: &[Uuid],
) -> Result<Changes, ApiError> {
    if old == new {
        return Ok(changes);
    }
    let old: Vec<String> = sqlx::query_scalar(sql)
        .bind(old)
        .fetch_all(&mut *db)
        .await?;
    let new: Vec<String> = sqlx::query_scalar(sql)
        .bind(new)
        .fetch_all(&mut *db)
        .await?;
    Ok(changes.field(field, old, new))
}

/// A channel's name for the audit log.
pub(super) async fn channel_name(
    db: &mut PgConnection,
    channel_id: Option<Uuid>,
) -> Result<Option<String>, ApiError> {
    let Some(channel_id) = channel_id else {
        return Ok(None);
    };
    Ok(
        sqlx::query_scalar("SELECT name FROM channels WHERE id = $1")
            .bind(channel_id)
            .fetch_optional(db)
            .await?,
    )
}

/// A category's name for the audit log; `None` for no category.
async fn category_name(
    db: &mut PgConnection,
    category_id: Option<Uuid>,
) -> Result<Option<String>, ApiError> {
    let Some(category_id) = category_id else {
        return Ok(None);
    };
    Ok(
        sqlx::query_scalar("SELECT name FROM categories WHERE id = $1")
            .bind(category_id)
            .fetch_optional(db)
            .await?,
    )
}

/// Resolves a category to the caller's membership in its server. A category
/// in a server the caller is not part of is a plain 404.
async fn category_for(
    db: &PgPool,
    category_id: Uuid,
    user_id: Uuid,
) -> Result<(Membership, Category), ApiError> {
    let mut conn = db.acquire().await?;
    category_for_conn(&mut conn, category_id, user_id).await
}

async fn category_for_conn(
    db: &mut PgConnection,
    category_id: Uuid,
    user_id: Uuid,
) -> Result<(Membership, Category), ApiError> {
    let category = get_category(&mut *db, category_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let member = membership::load(db, category.server_id, user_id).await?;
    Ok((member, category))
}

/// As [`category_for`], and a 404 too for a category the caller does not see
/// (`super::visible_to`): one that holds none of the channels they see but
/// others, or is empty and closed to them.
pub(crate) async fn visible_category(
    db: &PgPool,
    category_id: Uuid,
    user_id: Uuid,
) -> Result<(Membership, Category), ApiError> {
    let (member, category) = category_for(db, category_id, user_id).await?;
    let seen: Vec<bool> =
        sqlx::query_scalar("SELECT channel_visible_to(id, $2) FROM channels WHERE category_id=$1")
            .bind(category_id)
            .bind(user_id)
            .fetch_all(db)
            .await?;
    let visible = if seen.is_empty() {
        member.sees_category(&category)
    } else {
        seen.contains(&true)
    };
    if visible {
        Ok((member, category))
    } else {
        Err(ApiError::NotFound)
    }
}

/// Resolves one of a server's channels to the caller's membership. A channel
/// in a server the caller is not part of, or one they cannot see, is a plain
/// 404 — same as a missing id. So is a post: it has no settings of its own
/// ([`crate::forums::posts`]).
pub async fn channel_for(
    db: &PgPool,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(Membership, Channel), ApiError> {
    let mut conn = db.acquire().await?;
    channel_for_conn(&mut conn, channel_id, user_id).await
}

pub async fn channel_for_conn(
    db: &mut sqlx::PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(Membership, Channel), ApiError> {
    let channel = get(&mut *db, channel_id)
        .await?
        .filter(|channel| channel.kind != ChannelKind::Post)
        .ok_or(ApiError::NotFound)?;
    let server_id = channel.server_id.ok_or(ApiError::NotFound)?;
    let member = membership::load(db, server_id, user_id).await?;
    if !member.sees(&channel) {
        return Err(ApiError::NotFound);
    }
    Ok((member, channel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn limited(roles: &[Uuid], members: &[Uuid]) -> Result<Setting, &'static str> {
        Ok(Setting::of(true, roles, members))
    }

    #[test]
    fn absent_ids_keep_the_current_ones() {
        let (role, other, member) = (uid(10), uid(11), uid(2));
        let current = Setting::of(true, &[role], &[member]);
        let given = Given {
            roles: Some(vec![other]),
            ..Given::default()
        };
        assert_eq!(
            resolve(RoleList::Sees, given, &current),
            limited(&[other], &[member]),
            "role_ids alone keeps the single members"
        );
        let given = Given {
            members: Some(vec![]),
            ..Given::default()
        };
        assert_eq!(
            resolve(RoleList::Sees, given, &current),
            limited(&[role], &[]),
            "member_ids alone keeps the roles"
        );
    }

    #[test]
    fn without_a_flag_the_list_opens_only_when_nothing_is_left() {
        let member = uid(2);
        let only_roles = || Given {
            roles: Some(vec![]),
            ..Given::default()
        };
        assert_eq!(
            resolve(
                RoleList::Sees,
                only_roles(),
                &Setting::of(true, &[uid(10)], &[])
            ),
            Ok(Setting::Open),
            "role_ids: [] opens, as before"
        );
        assert_eq!(
            resolve(
                RoleList::Sees,
                only_roles(),
                &Setting::of(true, &[uid(10)], &[member])
            ),
            limited(&[], &[member]),
            "a single member left keeps it limited"
        );
        assert_eq!(
            resolve(
                RoleList::Talks,
                only_roles(),
                &Setting::of(true, &[uid(10)], &[])
            ),
            Ok(Setting::Open)
        );
    }

    #[test]
    fn an_explicit_true_with_nothing_named_is_owner_and_administrators_only() {
        for list in [RoleList::Sees, RoleList::Talks] {
            let given = Given {
                limited: Some(true),
                roles: Some(vec![]),
                members: (list == RoleList::Sees).then(Vec::new),
            };
            assert_eq!(
                resolve(list, given, &Setting::of(true, &[uid(10)], &[])),
                limited(&[], &[])
            );
            let flag_alone = Given {
                limited: Some(true),
                ..Given::default()
            };
            assert_eq!(
                resolve(list, flag_alone, &Setting::Open),
                limited(&[], &[]),
                "on create"
            );
        }
    }

    #[test]
    fn an_explicit_false_opens_and_drops_the_current_ids() {
        let current = Setting::of(true, &[uid(10)], &[uid(2)]);
        let given = Given {
            limited: Some(false),
            ..Given::default()
        };
        assert_eq!(resolve(RoleList::Sees, given, &current), Ok(Setting::Open));
        let given = Given {
            limited: Some(false),
            roles: Some(vec![]),
            members: Some(vec![]),
        };
        assert_eq!(resolve(RoleList::Sees, given, &current), Ok(Setting::Open));
    }

    #[test]
    fn an_explicit_false_with_named_ids_is_invalid_under_the_flag() {
        let with_roles = || Given {
            limited: Some(false),
            roles: Some(vec![uid(10)]),
            ..Given::default()
        };
        assert_eq!(
            resolve(RoleList::Sees, with_roles(), &Setting::Open),
            Err("limited")
        );
        assert_eq!(
            resolve(RoleList::Talks, with_roles(), &Setting::Open),
            Err("send_limited")
        );
        let with_members = Given {
            limited: Some(false),
            roles: Some(vec![]),
            members: Some(vec![uid(2)]),
        };
        assert_eq!(
            resolve(RoleList::Sees, with_members, &Setting::Open),
            Err("limited")
        );
    }
}
