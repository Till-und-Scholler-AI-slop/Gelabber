//! How each member joined (GEL-166). Every join path inserts through
//! [`insert_member`], so none can leave the source out. Only moderators read
//! it (`GET /api/servers/{id}/members/joins`): who invited whom stays out of
//! the server detail and the join event that every member gets.
//!
//! The server also says in a text channel of its choice that they joined
//! (GEL-138): one [`SystemMessage::MemberJoined`] by the new member, who can
//! neither edit it nor is notified by it, nor is anyone else.

use axum::Router;
use axum::extract::State;
use axum::response::Json;
use axum::routing::get;
use serde::Serialize;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::error::ApiError;
use crate::gateway::delivery;
use crate::messages::{self, system::SystemMessage};
use crate::path::Id;
use crate::servers::membership;
use crate::servers::permissions::Permission;
use crate::servers::stats::{self, Tally};
use crate::state::AppState;

/// Most lines a server gets within a minute: a raid does not fill the
/// channel.
const LINES_PER_MINUTE: i64 = 10;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/members/joins", get(list_joins))
}

/// How someone became a member, as [`insert_member`] records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JoinedVia {
    /// Through an invite link, at once or by an accepted request (GEL-153):
    /// its code and who made it, `None` once that account was deleted.
    Invite {
        code: String,
        created_by: Option<Uuid>,
    },
    /// From the directory, into an open server.
    Directory,
    /// A moderator accepted their request to join from the directory.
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

/// Adds `user_id` to the server with how they came in, whether they are
/// offered roles to pick (GEL-163), whether they have rules to accept
/// (GEL-160), and the line that they joined, unless they created it. The caller holds the server's row
/// exclusively and wakes the delivery after the commit
/// ([`super::publish_joined`]).
pub async fn insert_member(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
    joined: &JoinedVia,
) -> Result<(), ApiError> {
    let (code, inviter) = match joined {
        JoinedVia::Invite { code, created_by } => (Some(code.as_str()), *created_by),
        JoinedVia::Directory | JoinedVia::Request | JoinedVia::Created => (None, None),
    };
    sqlx::query(
        "INSERT INTO server_members \
             (server_id, user_id, joined_via, invite_code, invited_by, role_choice, \
              rules_accepted_version) \
         SELECT s.id, $2, $3, $4, $5, \
                EXISTS (SELECT 1 FROM server_roles WHERE server_id = s.id AND self_assignable), \
                CASE WHEN NOT s.rules_required THEN s.rules_version END \
         FROM servers s WHERE s.id = $1",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(joined.via())
    .bind(code)
    .bind(inviter)
    .execute(&mut *conn)
    .await?;
    if *joined == JoinedVia::Created {
        return Ok(());
    }
    stats::count(conn, server_id, Tally::Join, 1).await?;
    write_line(conn, server_id, user_id).await
}

/// Says in the server's channel for it that `user_id` joined. Not when a
/// line about them in this server is less than 24 hours old, nor when the
/// server got [`LINES_PER_MINUTE`] in the last minute.
async fn write_line(
    conn: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<(), ApiError> {
    let line: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT s.system_channel_id, u.name FROM servers s JOIN users u ON u.id = $2 \
         WHERE s.id = $1 AND s.system_channel_id IS NOT NULL \
           AND NOT EXISTS (SELECT 1 FROM messages m JOIN channels c ON c.id = m.channel_id \
                WHERE c.server_id = s.id AND m.author_id = u.id \
                  AND m.system->>'kind' = 'member_joined' \
                  AND m.created_at > now() - interval '24 hours') \
           AND (SELECT count(*) FROM messages m JOIN channels c ON c.id = m.channel_id \
                WHERE c.server_id = s.id AND m.system->>'kind' = 'member_joined' \
                  AND m.created_at > now() - interval '1 minute') < $3",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(LINES_PER_MINUTE)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((channel_id, name)) = line else {
        return Ok(());
    };
    delivery::lock_channel(&mut *conn, channel_id).await?;
    let line = SystemMessage::MemberJoined { name };
    messages::write_line(conn, server_id, channel_id, user_id, &line).await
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
