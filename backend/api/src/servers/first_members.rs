//! Whom a client needs to show a channel of a very large server before the
//! server's whole member list has arrived (GEL-1013). It asks for
//! `GET /api/servers/{id}?people_of=<channel>`, shows the channel with these
//! members and then reads the plain detail.

use std::collections::BTreeSet;

use uuid::Uuid;

use super::membership::Membership;
use crate::error::ApiError;
use crate::gateway::roster_seen_by;
use crate::messages::{self, mentions};
use crate::state::AppState;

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
