//! Categories and channels of a server. Both require `manage_channels` to
//! change; reading is part of the server detail (`GET /api/servers/{id}`).
//!
//! A channel has two role lists, each open to everyone or limited to roles
//! ([`RoleList`]): who sees it (`role_ids`, v0.10) and who writes in a text
//! channel or speaks in a voice channel (`send_role_ids`, GEL-92). A channel
//! the caller cannot see is a `404` here as everywhere else; changing either
//! list runs the access-change flow of [`access`].
//!
//! A category carries the same two lists (GEL-95). They decide who sees the
//! category itself and what a new channel in it starts with; channels
//! already in it keep their own lists until `apply-access` copies the
//! category's onto them. Nothing follows the category later by itself.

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
use crate::gateway::Recheck;
use crate::json::Body;
use crate::path::Id;
use crate::state::AppState;

use super::access;
use super::membership::{self, Membership};
use super::permissions::Permission;
use super::roles;
use super::validate;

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
}

impl ChannelKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Voice => "voice",
            Self::Dm => "dm",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "text" => Some(Self::Text),
            "voice" => Some(Self::Voice),
            "dm" => Some(Self::Dm),
            _ => None,
        }
    }
}

impl From<String> for ChannelKind {
    /// Column → enum. The CHECK constraint guarantees one of the three names.
    fn from(value: String) -> Self {
        Self::from_name(&value).unwrap_or(Self::Text)
    }
}

/// The select list that builds a [`Category`] from `categories ca`, as
/// [`channel_columns`] does for a channel.
macro_rules! category_columns {
    () => {
        "ca.id, ca.server_id, ca.name, ca.created_at, ca.limited, \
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
    pub name: String,
    pub created_at: DateTime<Utc>,
    /// Who sees the category and the channels created in it, as on a
    /// [`Channel`] (GEL-95).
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
            RoleList::Sees => Setting::of(self.limited, &self.role_ids),
            RoleList::Talks => Setting::of(self.send_limited, &self.send_role_ids),
        }
    }
}

/// The select list that builds a [`Channel`] from `channels c`. Every query
/// that returns one uses it (`INSERT … AS c` / `UPDATE … AS c` included).
macro_rules! channel_columns {
    () => {
        "c.id, c.server_id, c.category_id, c.name, c.kind, c.created_at, c.limited, \
         ARRAY(SELECT cr.role_id FROM channel_roles cr WHERE cr.channel_id = c.id \
               ORDER BY cr.role_id) AS role_ids, c.send_limited, \
         ARRAY(SELECT cr.role_id FROM channel_send_roles cr WHERE cr.channel_id = c.id \
               ORDER BY cr.role_id) AS send_role_ids"
    };
}
pub(crate) use channel_columns;

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Channel {
    pub id: Uuid,
    pub server_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub name: String,
    #[sqlx(try_from = "String")]
    pub kind: ChannelKind,
    pub created_at: DateTime<Utc>,
    /// Seen only by the owner and holders of one of `role_ids` (v0.10). A
    /// limited channel whose last role was deleted is the owner's alone.
    /// Always false for DMs.
    pub limited: bool,
    /// The roles a limited channel is for; empty when it is not limited.
    pub role_ids: Vec<Uuid>,
    /// Only the owner, administrators and holders of one of `send_role_ids`
    /// write in this text channel or speak in this voice channel (GEL-92);
    /// `send_messages` and `speak` still apply. A send-limited channel whose
    /// last role was deleted is the owner's and administrators' alone.
    /// Always false for DMs.
    pub send_limited: bool,
    /// The roles of a send-limited channel; empty when it is not.
    pub send_role_ids: Vec<Uuid>,
}

/// One of the two role lists of a channel or a category. Each is open to
/// everyone or limited to roles; a limited list whose last role was deleted
/// stays limited.
#[derive(Clone, Copy)]
enum RoleList {
    /// Who sees it: `limited`, `channel_roles` / `category_roles`.
    Sees,
    /// Who writes or speaks: `send_limited`, `channel_send_roles` /
    /// `category_send_roles`.
    Talks,
}

impl RoleList {
    const ALL: [Self; 2] = [Self::Sees, Self::Talks];

    /// The body field and the name its validation errors carry.
    fn field(self) -> &'static str {
        match self {
            Self::Sees => "role_ids",
            Self::Talks => "send_role_ids",
        }
    }

    fn of(self, holder: &Holder) -> &ListStatements {
        match self {
            Self::Sees => &holder.sees,
            Self::Talks => &holder.talks,
        }
    }
}

/// What a role list is set to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Setting {
    Open,
    /// Limited to these roles; none when the last one was deleted.
    Limited(Vec<Uuid>),
}

impl Setting {
    /// From a body: `[]` opens the list, any role limits it.
    fn from_body(ids: Vec<Uuid>) -> Self {
        if ids.is_empty() {
            Self::Open
        } else {
            Self::Limited(ids)
        }
    }

    /// From a row's flag and roles.
    fn of(limited: bool, role_ids: &[Uuid]) -> Self {
        if limited {
            Self::Limited(role_ids.to_vec())
        } else {
            Self::Open
        }
    }

    fn role_ids(&self) -> &[Uuid] {
        match self {
            Self::Open => &[],
            Self::Limited(ids) => ids,
        }
    }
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

/// What carries the two role lists, and where it keeps them.
struct Holder {
    sees: ListStatements,
    talks: ListStatements,
}

const CHANNEL: Holder = Holder {
    sees: list_statements!("channels", "limited", "channel_roles", "channel_id"),
    talks: list_statements!(
        "channels",
        "send_limited",
        "channel_send_roles",
        "channel_id"
    ),
};

const CATEGORY: Holder = Holder {
    sees: list_statements!("categories", "limited", "category_roles", "category_id"),
    talks: list_statements!(
        "categories",
        "send_limited",
        "category_send_roles",
        "category_id"
    ),
};

/// For a copy of a role: every statement that puts it in each role list of
/// channels and categories the original is in.
pub(crate) fn copy_role_statements() -> impl Iterator<Item = &'static str> {
    [&CHANNEL, &CATEGORY]
        .into_iter()
        .flat_map(|holder| RoleList::ALL.map(|list| list.of(holder).copy_role))
}

/// The role lists a create or update sets; `None` leaves one as it is.
#[derive(Default)]
struct RoleLists {
    sees: Option<Setting>,
    talks: Option<Setting>,
}

impl RoleLists {
    fn parse(
        sees: Option<Vec<String>>,
        talks: Option<Vec<String>>,
        errors: &mut FieldErrors,
    ) -> Self {
        let mut parse = |raw: Option<Vec<String>>, list: RoleList| {
            raw.and_then(|raw| validate::role_ids(&raw, list.field(), errors))
                .map(Setting::from_body)
        };
        Self {
            sees: parse(sees, RoleList::Sees),
            talks: parse(talks, RoleList::Talks),
        }
    }

    /// Each list this leaves out taken from the category, as a new channel
    /// in it gets them (GEL-95).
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

    fn any(&self) -> bool {
        self.set().next().is_some()
    }

    /// `422` unless every id is a role of the server.
    async fn check(&self, db: &mut PgConnection, server_id: Uuid) -> Result<(), ApiError> {
        for (list, setting) in self.set() {
            roles::check_roles(db, server_id, setting.role_ids(), list.field()).await?;
        }
        Ok(())
    }

    /// Replaces each list given on the channel or category `id`.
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
                .bind(setting.role_ids())
                .execute(&mut *db)
                .await?;
            sqlx::query(statements.flag)
                .bind(id)
                .bind(matches!(setting, Setting::Limited(_)))
                .execute(&mut *db)
                .await?;
        }
        Ok(())
    }
}

pub async fn list_categories(db: &PgPool, server_id: Uuid) -> Result<Vec<Category>, ApiError> {
    Ok(sqlx::query_as::<_, Category>(concat!(
        "SELECT ",
        category_columns!(),
        " FROM categories ca WHERE ca.server_id = $1 ORDER BY ca.created_at, ca.id"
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

pub async fn list_channels(db: &PgPool, server_id: Uuid) -> Result<Vec<Channel>, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        "SELECT ",
        channel_columns!(),
        " FROM channels c WHERE c.server_id = $1 ORDER BY c.created_at, c.id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

pub async fn insert_category<'e>(
    db: impl PgExecutor<'e>,
    server_id: Uuid,
    name: &str,
) -> Result<Category, ApiError> {
    // `clock_timestamp()`, not `now()`: rows created in one transaction keep
    // their order, which `ORDER BY created_at` relies on.
    Ok(sqlx::query_as::<_, Category>(concat!(
        "INSERT INTO categories AS ca (server_id, name, created_at) \
         VALUES ($1, $2, clock_timestamp()) \
         RETURNING ",
        category_columns!()
    ))
    .bind(server_id)
    .bind(name)
    .fetch_one(db)
    .await?)
}

pub async fn insert_channel<'e>(
    db: impl PgExecutor<'e>,
    server_id: Uuid,
    category_id: Option<Uuid>,
    name: &str,
    kind: ChannelKind,
) -> Result<Channel, ApiError> {
    Ok(sqlx::query_as::<_, Channel>(concat!(
        // See `insert_category` for `clock_timestamp()`.
        "INSERT INTO channels AS c (server_id, category_id, name, kind, created_at) \
         VALUES ($1, $2, $3, $4, clock_timestamp()) \
         RETURNING ",
        channel_columns!()
    ))
    .bind(server_id)
    .bind(category_id)
    .bind(name)
    .bind(kind.name())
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

/// The caller is one of the (exactly two) DM participants.
pub async fn require_participant(
    db: &PgPool,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let is_member: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM channel_members WHERE channel_id = $1 AND user_id = $2)",
    )
    .bind(channel_id)
    .bind(user_id)
    .fetch_one(db)
    .await?;
    if is_member {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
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
    /// As on a channel; absent or `[]` = open (GEL-95).
    pub role_ids: Option<Vec<String>>,
    pub send_role_ids: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateCategoryBody {
    pub name: Option<String>,
    /// As on a channel: absent = unchanged, `[]` opens, roles limit.
    pub role_ids: Option<Vec<String>>,
    pub send_role_ids: Option<Vec<String>>,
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
    /// Absent: the category's list (GEL-95), open without a category. `[]`
    /// opens it; a non-empty list limits the channel to those roles.
    pub role_ids: Option<Vec<String>>,
    /// Who writes (text) or speaks (voice), as `role_ids` (GEL-92).
    pub send_role_ids: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateChannelBody {
    pub name: Option<String>,
    /// `""` moves the channel out of its category.
    pub category_id: Option<String>,
    /// Absent: access is unchanged. `[]` opens the channel to everyone; a
    /// non-empty list limits it to those roles (full replacement).
    pub role_ids: Option<Vec<String>>,
    /// Who writes (text) or speaks (voice), as `role_ids` (GEL-92).
    pub send_role_ids: Option<Vec<String>>,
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
    let lists = RoleLists::parse(body.role_ids, body.send_role_ids, &mut errors);
    validate::finish(errors)?;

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
    let lists = RoleLists::parse(body.role_ids, body.send_role_ids, &mut errors);
    validate::finish(errors)?;
    if name.is_none() && !lists.any() {
        return Ok(Json(current));
    }

    // See `create_category` for the lock.
    let server_id = current.server_id;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let (member, current) = category_for_conn(&mut tx, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    lists.check(&mut tx, server_id).await?;
    lists
        .write(&mut tx, &CATEGORY, server_id, category_id)
        .await?;
    let updated = sqlx::query_as::<_, Category>(concat!(
        "UPDATE categories AS ca SET name = COALESCE($2, ca.name), updated_at = now() \
         WHERE ca.id = $1 \
         RETURNING ",
        category_columns!()
    ))
    .bind(category_id)
    .bind(name.as_deref())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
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
    let (member, _) = category_for_conn(&mut tx, category_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    // Channels stay (category_id → NULL via the foreign key) with their own
    // role lists; only the category's go.
    sqlx::query("DELETE FROM categories WHERE id = $1")
        .bind(category_id)
        .execute(&mut *tx)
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

    let lists = RoleLists::default().or_category(&category);
    let before = access::snapshot(&mut tx, server_id).await?;
    for channel in &channels {
        lists
            .write(&mut tx, &CHANNEL, server_id, channel.id)
            .await?;
    }
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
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
    let lists = RoleLists::parse(body.role_ids, body.send_role_ids, &mut errors);
    validate::finish(errors)?;
    let (kind, name) = (kind.expect("validated"), name.expect("validated"));

    if !lists.any() && category_id.is_none() {
        let channel = insert_channel(&state.db, server_id, category_id, &name, kind).await?;
        info!(server_id = %server_id, channel_id = %channel.id, kind = kind.name(), "channel created");
        access::publish_changed(&state, server_id).await;
        return Ok((StatusCode::CREATED, Json(channel)).into_response());
    }

    // With a role list or a category: the access-change flow, so the
    // channel is never open to everyone for a moment. A list the body
    // leaves out comes from the category, read inside the lock (GEL-95).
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
    let before = access::snapshot(&mut tx, server_id).await?;
    let created = insert_channel(&mut *tx, server_id, category_id, &name, kind).await?;
    lists
        .write(&mut tx, &CHANNEL, server_id, created.id)
        .await?;
    let channel = get(&mut *tx, created.id).await?.ok_or(ApiError::NotFound)?;
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
    tx.commit().await?;
    info!(server_id = %server_id, channel_id = %channel.id, kind = kind.name(), limited = channel.limited, send_limited = channel.send_limited, "channel created");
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
    let category = validate::category_id(body.category_id.as_deref(), &mut errors);
    let lists = RoleLists::parse(body.role_ids, body.send_role_ids, &mut errors);
    validate::finish(errors)?;
    if name.is_none() && category.is_none() && !lists.any() {
        return Ok(Json(current));
    }
    let server_id = current.server_id.ok_or(ApiError::NotFound)?;
    if let Some(Some(category_id)) = category {
        category_in(&state.db, server_id, category_id).await?;
    }

    // A change of a role list runs the access-change flow inside the
    // exclusive server lock; name and category alone need no lock.
    let mut tx = if lists.any() {
        membership::lock_server(&state.db, server_id, true).await?
    } else {
        state.db.begin().await?
    };
    let before = if lists.any() {
        // Again inside the lock: the caller's access may have changed.
        let (member, _) = channel_for_conn(&mut tx, channel_id, user.id).await?;
        member.require(Permission::ManageChannels)?;
        lists.check(&mut tx, server_id).await?;
        let before = access::snapshot(&mut tx, server_id).await?;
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
             category_id = CASE WHEN $3 THEN $4 ELSE c.category_id END, \
             updated_at = now() \
         WHERE c.id = $1 \
         RETURNING ",
        channel_columns!()
    ))
    .bind(channel_id)
    .bind(name.as_deref())
    .bind(category.is_some())
    .bind(category.flatten())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NotFound)?;
    if let Some(before) = &before {
        let after = access::snapshot(&mut tx, server_id).await?;
        access::after_change(&state, server_id, before, &after).await?;
    }
    tx.commit().await?;
    if before.is_some() {
        info!(server_id = %server_id, channel_id = %channel_id, limited = updated.limited, roles = updated.role_ids.len(), send_limited = updated.send_limited, send_roles = updated.send_role_ids.len(), "channel access changed");
        access::announce(&state, server_id).await;
    } else if updated.name != current.name || updated.category_id != current.category_id {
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
    let (member, _) = channel_for_conn(&mut tx, channel_id, user.id).await?;
    member.require(Permission::ManageChannels)?;
    state.gateway.revoke_channel(server_id, channel_id).await?;

    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
    // After the row: writers that held it have committed their outbox rows.
    // Delivered later, a row would bring back the realtime keys dropped below.
    sqlx::query("DELETE FROM gateway_outbox WHERE channel_id = $1")
        .bind(channel_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    state.gateway.drop_channel_log(channel_id).await;
    state
        .gateway
        .announce_recheck(Recheck::Channel(channel_id))
        .await;
    info!(server_id = %member.server.id, channel_id = %channel_id, "channel deleted");
    access::publish_channel_deleted(&state, server_id, channel_id).await;
    Ok(StatusCode::NO_CONTENT)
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

/// Resolves a channel to the caller's membership. A channel in a server the
/// caller is not part of, or one they cannot see, is a plain 404 — same as a
/// missing id.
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
    let channel = get(&mut *db, channel_id).await?.ok_or(ApiError::NotFound)?;
    let server_id = channel.server_id.ok_or(ApiError::NotFound)?;
    let member = membership::load(db, server_id, user_id).await?;
    if !member.sees(&channel) {
        return Err(ApiError::NotFound);
    }
    Ok((member, channel))
}
