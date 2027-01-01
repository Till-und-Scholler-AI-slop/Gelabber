//! Whom a client needs to show a channel of a very large server before the
//! server's whole member list has arrived (GEL-1013). It asks for
//! `GET /api/servers/{id}?people_of=<channel>`, shows the channel with these
//! members and then reads the plain detail.

use std::collections::BTreeSet;

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::membership::{self, Membership};
use super::{Listed, Member, list_members, members_seen_by};
use crate::auth::session::CurrentUser;
use crate::auth::validate::NAME_MAX;
use crate::error::ApiError;
use crate::gateway::roster_seen_by;
use crate::json::Body;
use crate::messages::{self, mentions};
use crate::path::Id;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/servers/{id}/members/named", post(named))
}

/// A server with at most this many members answers with all of them: their
/// list is small, and a second request would take longer than it.
pub const WHOLE_LIST_MAX: i64 = 500;

/// The people on the first screen of `channel_id`: the caller, the owner, who
/// the newest page of messages and the topic name, and who sits in a voice
/// channel the caller sees. `None` where the answer keeps every member: a
/// small server, or anything but a text channel of it that the caller reads.
pub async fn load(
    state: &AppState,
    member: &Membership,
    channel_id: Uuid,
) -> Result<Option<Vec<Uuid>>, ApiError> {
    let server_id = member.server.id;
    let counted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM \
             (SELECT 1 FROM server_members WHERE server_id = $1 LIMIT $2) AS listed",
    )
    .bind(server_id)
    .bind(WHOLE_LIST_MAX + 1)
    .fetch_one(&state.db)
    .await?;
    if counted <= WHOLE_LIST_MAX {
        return Ok(None);
    }
    let (page, roster) = tokio::try_join!(
        messages::newest_in_server(state, server_id, channel_id, member.user_id),
        state.gateway.voice_roster(server_id),
    )?;
    let Some((topic, page)) = page else {
        return Ok(None);
    };
    let mut db = state.db.acquire().await?;
    let roster = roster_seen_by(&mut db, member.user_id, roster).await?;
    let mut people = BTreeSet::from([member.user_id, member.server.owner_id]);
    people.extend(roster.seats.iter().map(|seat| seat.u));
    people.extend(mentions::parse(topic.as_deref().unwrap_or_default()).users);
    for message in page {
        people.insert(message.author.id);
        people.extend(mentions::parse(&message.content).users);
        people.extend(message.mentions);
        people.extend(message.reactions.into_iter().flat_map(|r| r.user_ids));
        if let Some(reply) = message.reply {
            people.extend(reply.author.map(|author| author.id));
            people.extend(mentions::parse(reply.excerpt.as_deref().unwrap_or_default()).users);
        }
    }
    Ok(Some(people.into_iter().collect()))
}

#[derive(Deserialize)]
struct NamedBody {
    /// What follows each `@` of a draft.
    texts: Vec<String>,
}

#[derive(Serialize)]
struct NamedMembers {
    /// Everyone whose name one of the texts starts with.
    members: Vec<Member>,
    /// How many the server has, for the question before an `@everyone`.
    member_count: i64,
}

/// `POST /api/servers/{id}/members/named` (GEL-1054): who the names in a draft
/// can mean, while the client still waits for the whole member list. A `POST`
/// for the body only: a draft does not belong into an address. Texts beyond
/// what a message may mention are left out.
async fn named(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(server_id): Id,
    Body(body): Body<NamedBody>,
) -> Result<Json<NamedMembers>, ApiError> {
    let member = membership::load(&state.db, server_id, user.id).await?;
    let texts: Vec<String> = body
        .texts
        .iter()
        .take(mentions::MAX_USERS)
        .map(|text| text.chars().take(NAME_MAX).collect())
        .collect();
    let (rows, member_count) = tokio::try_join!(
        list_members(&state, server_id, user.id, Listed::Named(&texts)),
        async {
            sqlx::query_scalar("SELECT count(*) FROM server_members WHERE server_id = $1")
                .bind(server_id)
                .fetch_one(&state.db)
                .await
                .map_err(ApiError::from)
        },
    )?;
    Ok(Json(NamedMembers {
        members: members_seen_by(&member, rows),
        member_count,
    }))
}
