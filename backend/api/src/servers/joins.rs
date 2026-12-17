//! How each member joined (GEL-166). Every join path inserts through
//! [`insert_member`], so none can leave the source out. Only moderators read
//! it (`GET /api/servers/{id}/members/joins`): who invited whom stays out of
//! the server detail and the join event that every member gets.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use serde::Serialize;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::path::Id;
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/members/joins", get(list_joins))
}

/// How someone became a member, as [`insert_member`] records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinedVia {
    /// Through an invite link: its code and who made it.
    Invite { code: String, created_by: Uuid },
    /// From the directory, into an open server.
    Directory,
    /// A moderator accepted their request to join.
    Request,
    /// They created the server.
    Created,
}

/// `server_members.joined_via`, without the invite's details.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub enum Via {
    Invite,
    Directory,
    Request,
    Created,
}

impl JoinedVia {
    fn via(&self) -> Via {
        match self {
            Self::Invite { .. } => Via::Invite,
            Self::Directory => Via::Directory,
            Self::Request => Via::Request,
            Self::Created => Via::Created,
        }
    }
}

/// Adds `user_id` to the server with how they came in.
pub async fn insert_member(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
    joined: &JoinedVia,
) -> Result<(), sqlx::Error> {
    let (code, inviter) = match joined {
        JoinedVia::Invite { code, created_by } => (Some(code.as_str()), Some(*created_by)),
        JoinedVia::Directory | JoinedVia::Request | JoinedVia::Created => (None, None),
    };
    sqlx::query(
        "INSERT INTO server_members (server_id, user_id, joined_via, invite_code, invited_by) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(joined.via())
    .bind(code)
    .bind(inviter)
    .execute(conn)
    .await?;
    Ok(())
}

/// One member's entry in the moderators' list.
#[derive(Debug, Serialize)]
pub struct Join {
    pub user_id: Uuid,
    pub via: Via,
    pub invite_code: Option<String>,
    /// `None` unless invited, and once the inviter deleted their account.
    pub invited_by: Option<Inviter>,
}

#[derive(Debug, Serialize)]
pub struct Inviter {
    pub id: Uuid,
    pub name: String,
}

#[derive(FromRow)]
struct JoinRow {
    user_id: Uuid,
    via: Via,
    invite_code: Option<String>,
    inviter_id: Option<Uuid>,
    inviter_name: Option<String>,
}

/// The current members whose source is known, in join order. Members from
/// before v0.20 have none and are left out; the clients show them as
/// unknown. An account under deletion no longer names its invites.
async fn list_joins(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
) -> Result<Json<Vec<Join>>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    member.require(Permission::ModerateMembers)?;
    let rows = sqlx::query_as::<_, JoinRow>(
        "SELECT m.user_id, m.joined_via AS via, m.invite_code, \
                u.id AS inviter_id, u.name AS inviter_name \
         FROM server_members m \
         LEFT JOIN users u ON u.id = m.invited_by AND u.deleted_at IS NULL \
         WHERE m.server_id = $1 AND m.joined_via IS NOT NULL \
         ORDER BY m.joined_at, m.user_id",
    )
    .bind(server_id)
    .fetch_all(&state.db)
    .await?;
    let joins = rows
        .into_iter()
        .map(|row| Join {
            user_id: row.user_id,
            via: row.via,
            invite_code: row.invite_code,
            invited_by: row
                .inviter_id
                .zip(row.inviter_name)
                .map(|(id, name)| Inviter { id, name }),
        })
        .collect();
    Ok(Json(joins))
}
