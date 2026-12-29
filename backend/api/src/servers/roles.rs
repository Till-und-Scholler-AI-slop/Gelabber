//! Custom server roles (v0.10, #516). "Alle Mitglieder" is the base role,
//! `servers.member_permissions`, and no row here; the owner is fixed and holds
//! everything. Every route except the caller's own (`/members/me/…`) needs
//! `manage_server` in the role's server, and a server or
//! role the caller is not part of is a `404`.
//!
//! The roles form a hierarchy (GEL-317, [`membership::Rank`]): the lower a
//! role's `position`, the higher it ranks. A caller other than the owner
//! edits, deletes, assigns, removes and moves only roles ranked below their
//! own highest role (`403 role_hierarchy`), grants only flags they hold
//! themselves (`403 permission_not_held`), never switches `administrator`
//! (GEL-319, `403 administrator_owner_only`), and cannot take `manage_server`
//! from themselves (`403 own_manage_server`, checked after the write so the
//! transaction rolls back). Each route checks `404`, `forbidden`, the body
//! (`422`), then the hierarchy, then the flags.
//!
//! A role may have a second colour, drawn as a gradient with the first, and
//! an icon, one standard emoji (GEL-82). A body that changes `color` without
//! naming `color2` drops a second colour that no longer goes with the new
//! one instead of failing.
//!
//! A copy of a role (GEL-323) takes its colours, icon, description, flags,
//! `hoist`, `mentionable`, `self_assignable` and channel access, not its
//! members, and ranks directly below it.
//!
//! A `self_assignable` role (GEL-163) is one members take and drop
//! themselves, in the server menu or in the step after joining
//! ([`Membership::role_choice`]). It opens channels and can be mentioned,
//! but gives no power: it carries no flag (`422`, and a check in the
//! database), and the SQL function `server_member_top_position` leaves it
//! out of the rank, the waiting period and pruning. Picking one is not in
//! the audit log; making a role one is.
//!
//! A member's roles are set whole, one member at a time; a role's members
//! change in bulk (GEL-88), up to [`validate::MEMBERS_MAX`] added or removed per
//! call.
//!
//! Writes run inside the exclusive server lock. Those that can change access
//! (a role's flags, deleting a role, a member's roles, a role's members) go
//! through [`access`]; the rest publish the `{"k": "a"}` event alone.

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, patch, post, put};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use tracing::info;
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::{ApiError, FieldErrors};
use crate::json::Body;
use crate::path::{Id, Ids};
use crate::state::AppState;

use super::access;
use super::audit::{self, Action, Changes, Entry};
use super::channel;
use super::membership::{self, Membership, Role as MemberRole};
use super::permissions::{Permission, Permissions};
use super::validate;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/servers/{id}/roles", post(create_role))
        .route("/api/servers/{id}/roles/order", put(reorder_roles))
        .route("/api/roles/{id}", patch(update_role).delete(delete_role))
        .route(
            "/api/servers/{id}/members/{user_id}/roles",
            put(set_member_roles),
        )
        .route(
            "/api/servers/{id}/members/me/roles/{role_id}",
            put(pick_role).delete(drop_role),
        )
        .route(
            "/api/servers/{id}/members/me/role-choice",
            delete(close_role_choice),
        )
        .route("/api/roles/{id}/members", post(change_role_members))
        .route("/api/roles/{id}/duplicate", post(duplicate_role))
}

/// The select list that builds a [`Role`] from `server_roles`.
macro_rules! role_columns {
    () => {
        "id, server_id, name, color, color2, icon, description, permissions, position, hoist, \
         mentionable, self_assignable, created_at"
    };
}

/// A custom role as stored and sent.
#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Role {
    pub id: Uuid,
    pub server_id: Uuid,
    pub name: String,
    /// One of [`validate::PALETTE`], or [`validate::NO_COLOR`].
    pub color: String,
    /// The gradient's second colour (GEL-82): one of [`validate::PALETTE`]
    /// other than `color`; never on a role without colour.
    pub color2: Option<String>,
    /// One standard emoji, canonical (GEL-82).
    pub icon: Option<String>,
    /// What the role is for, one line (GEL-163).
    pub description: Option<String>,
    #[sqlx(try_from = "i32")]
    pub permissions: Permissions,
    pub position: i32,
    /// Online holders are listed under the role in the member list
    /// (GEL-321), under their highest such role.
    pub hoist: bool,
    /// Anyone may mention the role (GEL-107); otherwise only who holds
    /// `mention_everyone`.
    pub mentionable: bool,
    /// Members take and drop the role themselves (GEL-163); never with a
    /// flag.
    pub self_assignable: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRoleBody {
    #[serde(default)]
    pub name: String,
    pub color: Option<String>,
    /// Missing or `""`: no gradient.
    pub color2: Option<String>,
    /// Missing or `""`: no icon.
    pub icon: Option<String>,
    /// Missing or `""`: no description.
    pub description: Option<String>,
    pub permissions: Option<Vec<String>>,
    pub hoist: Option<bool>,
    pub mentionable: Option<bool>,
    pub self_assignable: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
pub struct UpdateRoleBody {
    pub name: Option<String>,
    pub color: Option<String>,
    /// Missing keeps the second colour, `""` removes it.
    pub color2: Option<String>,
    /// Missing keeps the icon, `""` removes it.
    pub icon: Option<String>,
    /// Missing keeps the description, `""` removes it.
    pub description: Option<String>,
    /// Full replacement of the role's flag set, as names.
    pub permissions: Option<Vec<String>>,
    pub hoist: Option<bool>,
    pub mentionable: Option<bool>,
    pub self_assignable: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct DuplicateRoleBody {
    /// The copy's name; the client picks it, as "{name} (Kopie)".
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct MemberRolesBody {
    pub role_ids: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct RoleOrderBody {
    /// Every custom role of the server once, highest first. Read as any
    /// JSON so that a wrong shape is a `422`, not a `400`.
    pub role_ids: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct MemberRoles {
    pub user_id: Uuid,
    pub role_ids: Vec<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct RoleMembersBody {
    /// User ids to give the role; missing or `null` is none. Read as any
    /// JSON so that a wrong shape is a `422`, not a `400`.
    pub add: Option<serde_json::Value>,
    /// User ids to take it from, likewise.
    pub remove: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct RoleHolders {
    pub role_id: Uuid,
    /// Every holder of the role, by user id.
    pub user_ids: Vec<Uuid>,
}

/// The server's custom roles, by position.
pub async fn list<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
) -> Result<Vec<Role>, ApiError> {
    Ok(sqlx::query_as::<_, Role>(concat!(
        "SELECT ",
        role_columns!(),
        " FROM server_roles WHERE server_id = $1 ORDER BY position, id"
    ))
    .bind(server_id)
    .fetch_all(db)
    .await?)
}

/// `taken` when another role of the server already has the name, ignoring
/// case. `except` is the role being renamed.
async fn check_name_free(
    db: &mut PgConnection,
    server_id: Uuid,
    name: &str,
    except: Option<Uuid>,
    errors: &mut FieldErrors,
) -> Result<(), ApiError> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_roles \
         WHERE server_id = $1 AND lower(name) = lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(server_id)
    .bind(name)
    .bind(except)
    .fetch_one(db)
    .await?;
    if taken {
        errors.insert("name", "taken");
    }
    Ok(())
}

/// `roles too_many` when the server already has [`validate::ROLES_MAX`].
async fn check_room(
    db: &mut PgConnection,
    server_id: Uuid,
    errors: &mut FieldErrors,
) -> Result<(), ApiError> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM server_roles WHERE server_id = $1")
        .bind(server_id)
        .fetch_one(db)
        .await?;
    if count >= validate::ROLES_MAX as i64 {
        errors.insert("roles", "too_many");
    }
    Ok(())
}

async fn create_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<CreateRoleBody>,
) -> Result<Response, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;

    let mut errors = FieldErrors::new();
    let name = validate::role_name(&body.name, &mut errors);
    let color = validate::role_color(body.color.as_deref(), &mut errors);
    let color2 = body
        .color2
        .as_deref()
        .map_or(Some(None), |raw| validate::role_color2(raw, &mut errors));
    if let (Some(color), Some(Some(color2))) = (color, color2)
        && !validate::gradient_fits(color, color2)
    {
        errors.insert("color2", "invalid");
    }
    let icon = body
        .icon
        .as_deref()
        .map_or(Some(None), |raw| validate::role_icon(raw, &mut errors));
    let description = body.description.as_deref().map_or(Some(None), |raw| {
        validate::role_description(raw, &mut errors)
    });
    let self_assignable = body.self_assignable.unwrap_or(false);
    let permissions = match &body.permissions {
        None => Some(Permissions::NONE),
        Some(names) => validate::permissions(names, "permissions", &mut errors),
    };
    if self_assignable && permissions.is_some_and(|flags| flags != Permissions::NONE) {
        errors.insert("self_assignable", "permissions");
    }
    if let Some(name) = &name {
        check_name_free(&mut tx, server_id, name, None, &mut errors).await?;
    }
    check_room(&mut tx, server_id, &mut errors).await?;
    validate::finish(errors)?;
    let (name, color, color2, icon, description, permissions) = (
        name.expect("validated"),
        color.expect("validated"),
        color2.expect("validated"),
        icon.expect("validated"),
        description.expect("validated"),
        permissions.expect("validated"),
    );
    member.require_may_change(Permissions::NONE, permissions)?;

    let role = sqlx::query_as::<_, Role>(concat!(
        "INSERT INTO server_roles \
             (server_id, name, color, color2, icon, permissions, hoist, mentionable, \
              description, self_assignable, position) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, \
                 (SELECT COALESCE(max(position) + 1, 0) FROM server_roles WHERE server_id = $1)) \
         RETURNING ",
        role_columns!()
    ))
    .bind(server_id)
    .bind(&name)
    .bind(color)
    .bind(color2)
    .bind(icon)
    .bind(permissions.bits())
    .bind(body.hoist.unwrap_or(false))
    .bind(body.mentionable.unwrap_or(false))
    .bind(description)
    .bind(self_assignable)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::RoleCreate).target(role.id, &role.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, role_id = %role.id, "role created");
    access::publish_changed(&state, server_id).await;
    Ok((StatusCode::CREATED, Json(role)).into_response())
}

/// The role's server id, read before the lock. A missing role is a `404`.
async fn role_server(state: &AppState, role_id: Uuid) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT server_id FROM server_roles WHERE id = $1")
        .bind(role_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or(ApiError::NotFound)
}

/// The role again, inside the lock: it may have gone in the meantime.
async fn locked_role(db: &mut PgConnection, role_id: Uuid) -> Result<Role, ApiError> {
    sqlx::query_as::<_, Role>(concat!(
        "SELECT ",
        role_columns!(),
        " FROM server_roles WHERE id = $1"
    ))
    .bind(role_id)
    .fetch_optional(db)
    .await?
    .ok_or(ApiError::NotFound)
}

async fn update_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(role_id): Id,
    Body(body): Body<UpdateRoleBody>,
) -> Result<Json<Role>, ApiError> {
    let server_id = role_server(&state, role_id).await?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    let current = locked_role(&mut tx, role_id).await?;
    member.require(Permission::ManageServer)?;

    let mut errors = FieldErrors::new();
    let name = body
        .name
        .and_then(|raw| validate::role_name(&raw, &mut errors));
    let color = body
        .color
        .and_then(|raw| validate::role_color(Some(&raw), &mut errors));
    let color2 = body
        .color2
        .and_then(|raw| validate::role_color2(&raw, &mut errors));
    let icon = body
        .icon
        .and_then(|raw| validate::role_icon(&raw, &mut errors));
    let description = body
        .description
        .and_then(|raw| validate::role_description(&raw, &mut errors));
    let permissions = body
        .permissions
        .and_then(|names| validate::permissions(&names, "permissions", &mut errors));
    // Neither half slips past the other: the option on a role with flags,
    // or a flag on a role that has the option.
    if body.self_assignable.unwrap_or(current.self_assignable)
        && permissions.unwrap_or(current.permissions) != Permissions::NONE
    {
        if body.self_assignable == Some(true) {
            errors.insert("self_assignable", "permissions");
        } else {
            errors.insert("permissions", "self_assignable");
        }
    }
    if let Some(name) = &name {
        check_name_free(&mut tx, server_id, name, Some(role_id), &mut errors).await?;
    }
    let new_color = color.unwrap_or(current.color.as_str());
    if let Some(Some(color2)) = color2
        && !validate::gradient_fits(new_color, color2)
    {
        errors.insert("color2", "invalid");
    }
    // The colour alone: a gradient it breaks goes instead of failing the edit.
    let color2 = color2.or_else(|| {
        current
            .color2
            .as_deref()
            .is_some_and(|color2| !validate::gradient_fits(new_color, color2))
            .then_some(None)
    });
    validate::finish(errors)?;
    member.require_outranks_role(current.position)?;
    if let Some(flags) = permissions {
        member.require_may_change(current.permissions, flags)?;
    }
    let (hoist, mentionable, self_assignable) =
        (body.hoist, body.mentionable, body.self_assignable);
    if name.is_none()
        && color.is_none()
        && color2.is_none()
        && icon.is_none()
        && description.is_none()
        && permissions.is_none()
        && hoist.is_none()
        && mentionable.is_none()
        && self_assignable.is_none()
    {
        return Ok(Json(current));
    }

    let flags_changed = permissions.is_some_and(|flags| flags != current.permissions);
    // The option decides whether the role ends its holders' waiting period.
    let access_changed =
        flags_changed || self_assignable.is_some_and(|now| now != current.self_assignable);
    let before = if access_changed {
        Some(access::snapshot(&mut tx, server_id).await?)
    } else {
        None
    };
    let role = sqlx::query_as::<_, Role>(concat!(
        "UPDATE server_roles \
         SET name = COALESCE($2, name), \
             color = COALESCE($3, color), \
             permissions = COALESCE($4, permissions), \
             hoist = COALESCE($5, hoist), \
             mentionable = COALESCE($6, mentionable), \
             color2 = CASE WHEN $7 THEN $8 ELSE color2 END, \
             icon = CASE WHEN $9 THEN $10 ELSE icon END, \
             description = CASE WHEN $11 THEN $12 ELSE description END, \
             self_assignable = COALESCE($13, self_assignable), \
             updated_at = now() \
         WHERE id = $1 \
         RETURNING ",
        role_columns!()
    ))
    .bind(role_id)
    .bind(name.as_deref())
    .bind(color)
    .bind(permissions.map(Permissions::bits))
    .bind(hoist)
    .bind(mentionable)
    .bind(color2.is_some())
    .bind(color2.flatten())
    .bind(icon.is_some())
    .bind(icon.flatten())
    .bind(description.is_some())
    .bind(description.flatten())
    .bind(self_assignable)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(before) = &before {
        membership::require_still_manages(&mut tx, server_id, user.id).await?;
        let after = access::snapshot(&mut tx, server_id).await?;
        access::after_change(&state, server_id, before, &after).await?;
    }
    let changes = Changes::default()
        .field("name", &current.name, &role.name)
        .field(
            "color",
            audit_color(&current.color),
            audit_color(&role.color),
        )
        .field("color2", current.color2.as_deref(), role.color2.as_deref())
        .field(
            "icon",
            current.icon.as_deref().unwrap_or_default(),
            role.icon.as_deref().unwrap_or_default(),
        )
        .field(
            "description",
            current.description.as_deref().unwrap_or_default(),
            role.description.as_deref().unwrap_or_default(),
        )
        .field("permissions", current.permissions, role.permissions)
        .field("hoist", current.hoist, role.hoist)
        .field("mentionable", current.mentionable, role.mentionable)
        .field(
            "self_assignable",
            current.self_assignable,
            role.self_assignable,
        );
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::RoleUpdate)
            .target(role.id, &role.name)
            .changes(changes),
    )
    .await?;
    tx.commit().await?;
    if flags_changed {
        info!(server_id = %server_id, role_id = %role_id, permissions = %role.permissions, "role permissions changed");
    }
    if access_changed {
        access::announce(&state, server_id).await;
    } else {
        access::publish_changed(&state, server_id).await;
    }
    Ok(Json(role))
}

/// The copy has no holders, so no one's access changes and it publishes
/// `{"k": "a"}` alone.
async fn duplicate_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(role_id): Id,
    Body(body): Body<DuplicateRoleBody>,
) -> Result<Response, ApiError> {
    let server_id = role_server(&state, role_id).await?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    let source = locked_role(&mut tx, role_id).await?;
    member.require(Permission::ManageServer)?;

    let mut errors = FieldErrors::new();
    let name = validate::role_name(&body.name, &mut errors);
    if let Some(name) = &name {
        check_name_free(&mut tx, server_id, name, None, &mut errors).await?;
    }
    check_room(&mut tx, server_id, &mut errors).await?;
    validate::finish(errors)?;
    let name = name.expect("validated");
    member.require_outranks_role(source.position)?;
    // A copy of an administrator role is a new one: the owner's call (GEL-319).
    member.require_may_change(Permissions::NONE, source.permissions)?;

    sqlx::query(
        "UPDATE server_roles SET position = position + 1, updated_at = now() \
         WHERE server_id = $1 AND position > $2",
    )
    .bind(server_id)
    .bind(source.position)
    .execute(&mut *tx)
    .await?;
    let role = sqlx::query_as::<_, Role>(concat!(
        "INSERT INTO server_roles \
             (server_id, name, color, color2, icon, permissions, hoist, mentionable, \
              description, self_assignable, position) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
         RETURNING ",
        role_columns!()
    ))
    .bind(server_id)
    .bind(&name)
    .bind(&source.color)
    .bind(&source.color2)
    .bind(&source.icon)
    .bind(source.permissions.bits())
    .bind(source.hoist)
    .bind(source.mentionable)
    .bind(&source.description)
    .bind(source.self_assignable)
    .bind(source.position + 1)
    .fetch_one(&mut *tx)
    .await?;
    // Both role lists, who sees and who writes or speaks, of channels and of
    // categories (GEL-95).
    for copy in channel::copy_role_statements() {
        sqlx::query(copy)
            .bind(role_id)
            .bind(role.id)
            .execute(&mut *tx)
            .await?;
    }
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::RoleCreate).target(role.id, &role.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, role_id = %role.id, source = %role_id, "role duplicated");
    access::publish_changed(&state, server_id).await;
    Ok((StatusCode::CREATED, Json(role)).into_response())
}

/// Members lose the role's flags; its assignments and its channel and
/// category rows go by cascade. A channel or category limited to it stays
/// limited (then maybe the owner's alone).
async fn delete_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(role_id): Id,
) -> Result<StatusCode, ApiError> {
    let server_id = role_server(&state, role_id).await?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    let role = locked_role(&mut tx, role_id).await?;
    member.require(Permission::ManageServer)?;
    member.require_outranks_role(role.position)?;

    let before = access::snapshot(&mut tx, server_id).await?;
    sqlx::query("DELETE FROM server_roles WHERE id = $1")
        .bind(role_id)
        .execute(&mut *tx)
        .await?;
    membership::require_still_manages(&mut tx, server_id, user.id).await?;
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::RoleDelete).target(role.id, &role.name),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, role_id = %role_id, "role deleted");
    access::announce(&state, server_id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether `actor`, who holds `manage_server`, may give someone `roles`:
/// `403 role_hierarchy` unless each ranks below them, then
/// `403 permission_not_held` unless they hold every flag the roles carry.
pub fn require_may_give(actor: &Membership, roles: &[&Role]) -> Result<(), ApiError> {
    for role in roles {
        actor.require_outranks_role(role.position)?;
    }
    for role in roles {
        actor.require_held(role.permissions)?;
    }
    Ok(())
}

/// Full replacement of a member's custom roles. The owner holds every right
/// already and gets none.
async fn set_member_roles(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, target_id): Ids,
    Body(body): Body<MemberRolesBody>,
) -> Result<Json<MemberRoles>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    actor.require(Permission::ManageServer)?;
    let target = membership::load(&mut *tx, server_id, target_id).await?;
    if target.role() == MemberRole::Owner {
        return Err(ApiError::Forbidden(
            "The owner always has every permission.",
        ));
    }

    let mut errors = FieldErrors::new();
    let role_ids = match &body.role_ids {
        Some(raw) => validate::role_ids(raw, "role_ids", &mut errors),
        None => {
            errors.insert("role_ids", "invalid");
            None
        }
    };
    validate::finish(errors)?;
    let role_ids = role_ids.expect("validated");
    check_roles(&mut tx, server_id, &role_ids, "role_ids").await?;

    // Every role added or taken away must rank below the caller, and an
    // added role may carry only flags the caller holds.
    let roles = list(&mut *tx, server_id).await?;
    let changed = |role: &&Role| role_ids.contains(&role.id) != target.role_ids.contains(&role.id);
    let (added, removed): (Vec<&Role>, Vec<&Role>) = roles
        .iter()
        .filter(changed)
        .partition(|role| role_ids.contains(&role.id));
    for role in removed {
        actor.require_outranks_role(role.position)?;
    }
    require_may_give(&actor, &added)?;

    let before = access::snapshot(&mut tx, server_id).await?;
    sqlx::query("DELETE FROM server_member_roles WHERE server_id = $1 AND user_id = $2")
        .bind(server_id)
        .bind(target_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) \
         SELECT $1, $2, unnest($3::uuid[])",
    )
    .bind(server_id)
    .bind(target_id)
    .bind(&role_ids)
    .execute(&mut *tx)
    .await?;
    membership::require_still_manages(&mut tx, server_id, user.id).await?;
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
    for role in roles.iter().filter(changed) {
        let action = if role_ids.contains(&role.id) {
            Action::RoleAssign
        } else {
            Action::RoleUnassign
        };
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(action)
                .user(target_id)
                .target(role.id, &role.name),
        )
        .await?;
    }
    let role_ids = membership::load(&mut *tx, server_id, target_id)
        .await?
        .role_ids;
    tx.commit().await?;
    info!(server_id = %server_id, user_id = %target_id, roles = role_ids.len(), "member roles set");
    access::announce(&state, server_id).await;
    Ok(Json(MemberRoles {
        user_id: target_id,
        role_ids,
    }))
}

/// The caller takes a role members may pick.
async fn pick_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, role_id): Ids,
) -> Result<Json<MemberRoles>, ApiError> {
    hold_role(&state, server_id, user.id, role_id, true).await
}

/// The caller drops a role members may pick, whoever gave it.
async fn drop_role(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Ids(server_id, role_id): Ids,
) -> Result<Json<MemberRoles>, ApiError> {
    hold_role(&state, server_id, user.id, role_id, false).await
}

/// Makes the caller hold the self-assignable role, or not. A new member may
/// during their waiting period, nobody during a timeout. A call that changes
/// nothing publishes nothing. Not in the audit log.
async fn hold_role(
    state: &AppState,
    server_id: Uuid,
    user_id: Uuid,
    role_id: Uuid,
    hold: bool,
) -> Result<Json<MemberRoles>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user_id).await?;
    let role = locked_role(&mut tx, role_id).await?;
    if role.server_id != server_id {
        return Err(ApiError::NotFound);
    }
    if member.role() == MemberRole::Owner {
        return Err(ApiError::Forbidden(
            "The owner always has every permission.",
        ));
    }
    if !role.self_assignable {
        return Err(ApiError::Forbidden("Members cannot pick this role."));
    }
    if let Some(until) = member.timeout_until {
        return Err(ApiError::TimedOut { until });
    }
    if member.role_ids.contains(&role_id) == hold {
        return Ok(Json(MemberRoles {
            user_id,
            role_ids: member.role_ids,
        }));
    }

    if hold {
        // Takes no access away, so no snapshot.
        sqlx::query(
            "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
        )
        .bind(server_id)
        .bind(user_id)
        .bind(role_id)
        .execute(&mut *tx)
        .await?;
    } else {
        let before = access::snapshot(&mut tx, server_id).await?;
        sqlx::query("DELETE FROM server_member_roles WHERE role_id = $1 AND user_id = $2")
            .bind(role_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        let after = access::snapshot(&mut tx, server_id).await?;
        access::after_change(state, server_id, &before, &after).await?;
    }
    let role_ids = membership::load(&mut *tx, server_id, user_id)
        .await?
        .role_ids;
    tx.commit().await?;
    info!(%server_id, %user_id, %role_id, hold, "member picked a role");
    access::announce(state, server_id).await;
    Ok(Json(MemberRoles { user_id, role_ids }))
}

/// The caller is done with the step after joining, with or without a role:
/// it does not come again in this membership.
async fn close_role_choice(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<StatusCode, ApiError> {
    membership::load(&state.db, server_id, user.id).await?;
    sqlx::query(
        "UPDATE server_members SET role_choice = false \
         WHERE server_id = $1 AND user_id = $2 AND role_choice",
    )
    .bind(server_id)
    .bind(user.id)
    .execute(&state.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Gives one role to several members and takes it from others in one write.
/// Adding a holder or removing a non-holder changes nothing, and a call that
/// changes nothing skips the rank and flag checks and publishes nothing.
async fn change_role_members(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(role_id): Id,
    Body(body): Body<RoleMembersBody>,
) -> Result<Json<RoleHolders>, ApiError> {
    let server_id = role_server(&state, role_id).await?;
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let actor = membership::load(&mut *tx, server_id, user.id).await?;
    let role = locked_role(&mut tx, role_id).await?;
    actor.require(Permission::ManageServer)?;

    let mut errors = FieldErrors::new();
    let add = validate::distinct_ids(body.add.as_ref());
    let remove = validate::distinct_ids(body.remove.as_ref());
    if add.is_none() {
        errors.insert("add", "invalid");
    }
    if remove.is_none() {
        errors.insert("remove", "invalid");
    }
    validate::finish(errors)?;
    let (add, remove) = (add.expect("validated"), remove.expect("validated"));
    let mut errors = FieldErrors::new();
    let mut named = [add.as_slice(), remove.as_slice()].concat();
    named.sort_unstable();
    named.dedup();
    if named.len() > validate::MEMBERS_MAX {
        errors.insert("members", "too_many");
    }
    if add.iter().any(|id| remove.binary_search(id).is_ok()) {
        errors.insert("remove", "invalid");
    }
    // The owner holds every right already and gets no role.
    let members: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM server_members \
         WHERE server_id = $1 AND user_id = ANY($2) AND user_id <> $3",
    )
    .bind(server_id)
    .bind(&add)
    .bind(actor.server.owner_id)
    .fetch_one(&mut *tx)
    .await?;
    if members != add.len() as i64 {
        errors.insert("add", "invalid");
    }
    validate::finish(errors)?;

    let holders = role_holders(&mut tx, role_id).await?;
    let added: Vec<Uuid> = add
        .into_iter()
        .filter(|id| holders.binary_search(id).is_err())
        .collect();
    let removed: Vec<Uuid> = remove
        .into_iter()
        .filter(|id| holders.binary_search(id).is_ok())
        .collect();
    if added.is_empty() && removed.is_empty() {
        return Ok(Json(RoleHolders {
            role_id,
            user_ids: holders,
        }));
    }
    actor.require_outranks_role(role.position)?;
    if !added.is_empty() {
        require_may_give(&actor, &[&role])?;
    }

    let before = access::snapshot(&mut tx, server_id).await?;
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) \
         SELECT $1, unnest($2::uuid[]), $3",
    )
    .bind(server_id)
    .bind(&added)
    .bind(role_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM server_member_roles WHERE role_id = $1 AND user_id = ANY($2)")
        .bind(role_id)
        .bind(&removed)
        .execute(&mut *tx)
        .await?;
    membership::require_still_manages(&mut tx, server_id, user.id).await?;
    let after = access::snapshot(&mut tx, server_id).await?;
    access::after_change(&state, server_id, &before, &after).await?;
    let changed = added
        .iter()
        .map(|id| (Action::RoleAssign, id))
        .chain(removed.iter().map(|id| (Action::RoleUnassign, id)));
    for (action, member_id) in changed {
        audit::record(
            &mut tx,
            server_id,
            user.id,
            Entry::new(action)
                .user(*member_id)
                .target(role.id, &role.name),
        )
        .await?;
    }
    let holders = role_holders(&mut tx, role_id).await?;
    tx.commit().await?;
    info!(server_id = %server_id, role_id = %role_id, added = added.len(), removed = removed.len(), "role members changed");
    access::announce(&state, server_id).await;
    Ok(Json(RoleHolders {
        role_id,
        user_ids: holders,
    }))
}

/// Every holder of the role, by user id.
async fn role_holders(db: &mut PgConnection, role_id: Uuid) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT user_id FROM server_member_roles WHERE role_id = $1 ORDER BY user_id",
    )
    .bind(role_id)
    .fetch_all(db)
    .await?)
}

/// Sets the order of the server's custom roles: `position` becomes the index
/// in the list, highest first. A caller other than the owner keeps every
/// role down to their own top role where it is and orders only those below
/// it. Changes no flags, so it publishes `{"k": "a"}` alone, and only when
/// the order changed.
async fn reorder_roles(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<RoleOrderBody>,
) -> Result<Json<Vec<Role>>, ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, true).await?;
    let member = membership::load(&mut *tx, server_id, user.id).await?;
    member.require(Permission::ManageServer)?;

    let current = list(&mut *tx, server_id).await?;
    let order = body
        .role_ids
        .as_ref()
        .and_then(|raw| role_order(raw, &current))
        .ok_or_else(|| ApiError::Validation(FieldErrors::from([("role_ids", "invalid")])))?;
    let current_ids: Vec<Uuid> = current.iter().map(|role| role.id).collect();
    if member.role() != MemberRole::Owner {
        // The roles the caller does not outrank: down to the one that gives
        // them their rank, or all of them without one.
        let fixed = current
            .iter()
            .position(|role| member.rank().outranks_role(role.position))
            .unwrap_or(current.len());
        if order[..fixed] != current_ids[..fixed] {
            return Err(ApiError::RoleHierarchy);
        }
    }
    if order == current_ids {
        return Ok(Json(current));
    }

    sqlx::query(
        "UPDATE server_roles r SET position = o.position - 1, updated_at = now() \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS o(id, position) \
         WHERE r.server_id = $1 AND r.id = o.id",
    )
    .bind(server_id)
    .bind(&order)
    .execute(&mut *tx)
    .await?;
    let roles = list(&mut *tx, server_id).await?;
    let names = |roles: &[Role]| -> Vec<String> { roles.iter().map(|r| r.name.clone()).collect() };
    audit::record(
        &mut tx,
        server_id,
        user.id,
        Entry::new(Action::RoleReorder).changes(Changes::default().field(
            "order",
            names(&current),
            names(&roles),
        )),
    )
    .await?;
    tx.commit().await?;
    info!(server_id = %server_id, roles = roles.len(), "roles reordered");
    access::publish_changed(&state, server_id).await;
    Ok(Json(roles))
}

/// A role's colour as the audit log shows it: `null` for none.
fn audit_color(color: &str) -> Option<&str> {
    (color != "none").then_some(color)
}

/// The ids in `raw` when they are exactly the ids of `roles`, each once, in
/// any order.
fn role_order(raw: &serde_json::Value, roles: &[Role]) -> Option<Vec<Uuid>> {
    let ids = raw
        .as_array()?
        .iter()
        .map(|value| value.as_str()?.trim().parse::<Uuid>().ok())
        .collect::<Option<Vec<Uuid>>>()?;
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    let mut expected: Vec<Uuid> = roles.iter().map(|role| role.id).collect();
    expected.sort_unstable();
    (sorted == expected).then_some(ids)
}

/// `422 {field} invalid` unless every id is a role of the server. A foreign
/// role is reported the same as an unknown one.
pub async fn check_roles(
    db: &mut PgConnection,
    server_id: Uuid,
    role_ids: &[Uuid],
    field: &'static str,
) -> Result<(), ApiError> {
    if role_ids.is_empty() {
        return Ok(());
    }
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM server_roles WHERE server_id = $1 AND id = ANY($2)",
    )
    .bind(server_id)
    .bind(role_ids)
    .fetch_one(db)
    .await?;
    if found == role_ids.len() as i64 {
        Ok(())
    } else {
        Err(ApiError::Validation(FieldErrors::from([(
            field, "invalid",
        )])))
    }
}
