//! Access changes take effect at once (v0.10 roles, #516 §3). A write that
//! can change what members may do or see (the base role's flags, a role's
//! flags, deleting a role, a member's roles, a channel's role lists) runs inside
//! the exclusive server lock as:
//!
//! 1. `before = snapshot(tx)`
//! 2. the write
//! 3. [`after_change`], which reads the access after the write
//! 4. commit
//! 5. [`announce`]
//!
//! [`after_change`] cuts voice that is no longer allowed before the commit;
//! [`announce`] makes every socket of the server recheck its topics and seats
//! and tells clients to refetch the server. Changes that alter no access
//! (names, categories, the icon, emoji) send [`publish_changed`] alone.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sqlx::PgConnection;
use tokio::time::{Instant, timeout_at};
use tracing::warn;
use uuid::Uuid;

use crate::error::ApiError;
use crate::gateway::{EventKind, Recheck, publish_server};
use crate::state::AppState;

use super::permissions::{Permission, Permissions};

/// What the members of a server who are in voice ([`in_voice`]) may do and
/// where they may talk. Text channels are left to the recheck and to each
/// write. The owner always holds everything and is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot(HashMap<Uuid, Access>);

/// One member's part of a [`Snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Access {
    /// Their effective flags in a running call, which rules to accept do not
    /// cut (GEL-160).
    flags: Permissions,
    /// The voice rooms visible to them.
    sees: HashSet<Uuid>,
    /// The voice rooms whose "who speaks" list lets them speak (GEL-92),
    /// whether they see them or hold `speak` or not.
    talks: HashSet<Uuid>,
}

impl Snapshot {
    /// The members whose access after the change fails `lost(before, after)`.
    fn losing(&self, after: &Snapshot, lost: impl Fn(&Access, &Access) -> bool) -> Vec<Uuid> {
        self.0
            .iter()
            .filter(|(user, before)| after.0.get(*user).is_some_and(|now| lost(before, now)))
            .map(|(user, _)| *user)
            .collect()
    }

    /// Members who held one of the [`Permissions::VOICE_SEAT`] flags before
    /// and lack it after.
    fn lost_voice_rights(&self, after: &Snapshot) -> Vec<Uuid> {
        self.losing(after, |before, now| {
            Permissions::VOICE_SEAT
                .iter()
                .any(|flag| before.flags.contains(flag) && !now.flags.contains(flag))
        })
    }

    /// Members who saw a voice room before and do not after, and members
    /// with `speak` who could speak in a voice room before and cannot after.
    /// Without `speak` their ticket never allowed the microphone.
    fn lost_voice_rooms(&self, after: &Snapshot) -> Vec<Uuid> {
        self.losing(after, |before, now| {
            !before.sees.is_subset(&now.sees)
                || (before.flags.contains(Permission::Speak) && !before.talks.is_subset(&now.talks))
        })
    }
}

/// How long an access change waits for Redis to say who is in voice
/// (`AppState::voice_lookup_wait`). Nobody can write in the server meanwhile,
/// so it stays below what a sender notices, and far above what a healthy
/// Redis needs.
pub const VOICE_LOOKUP_WAIT: Duration = Duration::from_millis(300);

/// The [`Snapshot`] before a write. Run it inside the exclusive server lock:
/// a ticket and a seat are given under the shared one, so nobody else gets
/// into voice until the write is committed.
pub async fn snapshot(
    state: &AppState,
    db: &mut PgConnection,
    server_id: Uuid,
) -> Result<Snapshot, ApiError> {
    let members: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m.user_id FROM server_members m JOIN servers s ON s.id = m.server_id \
         WHERE m.server_id = $1 AND m.user_id <> s.owner_id",
    )
    .bind(server_id)
    .fetch_all(&mut *db)
    .await?;
    let until = Instant::now() + state.voice_lookup_wait;
    let users = match timeout_at(until, in_voice(state, db, server_id, &members, until)).await {
        Ok(Ok(users)) => users,
        // Without Redis nobody can be ruled out.
        Ok(Err(err)) => {
            warn!(error = err.code(), %server_id, "who is in voice not read, checking every member");
            members
        }
        Err(_) => {
            warn!(%server_id, "reading who is in voice took too long, checking every member");
            members
        }
    };
    read(db, server_id, &users).await
}

/// Those of `members` a change can take voice from: whoever holds a seat on
/// any API process, an unused ticket or a media connection. The authority of
/// everyone else is gone afterwards, so nothing of theirs is left to cut.
async fn in_voice(
    state: &AppState,
    db: &mut PgConnection,
    server_id: Uuid,
    members: &[Uuid],
    until: Instant,
) -> Result<Vec<Uuid>, ApiError> {
    let mut users = state.gateway.seated(server_id).await?;
    users.extend(crate::media::end_idle(state, db, server_id, members, &users, until).await?);
    Ok(members
        .iter()
        .copied()
        .filter(|member| users.contains(member))
        .collect())
}

/// The access of `users` as the transaction sees it now.
async fn read(
    db: &mut PgConnection,
    server_id: Uuid,
    users: &[Uuid],
) -> Result<Snapshot, ApiError> {
    if users.is_empty() {
        return Ok(Snapshot::default());
    }
    let rows: Vec<(Uuid, i32, Vec<Uuid>, Vec<Uuid>)> = sqlx::query_as(
        "SELECT m.user_id, server_member_call_bits(m.server_id, m.user_id), \
             ARRAY(SELECT c.id FROM channels c \
                    WHERE c.server_id = $1 AND c.parent_id IS NULL AND c.kind = 'voice' \
                      AND channel_visible_to(c.id, m.user_id)), \
             ARRAY(SELECT c.id FROM channels c \
                    WHERE c.server_id = $1 AND c.parent_id IS NULL AND c.kind = 'voice' \
                      AND channel_talks_to(c.id, m.user_id)) \
         FROM server_members m \
         WHERE m.server_id = $1 AND m.user_id = ANY($2)",
    )
    .bind(server_id)
    .bind(users)
    .fetch_all(db)
    .await?;
    Ok(Snapshot(
        rows.into_iter()
            .map(|(user, bits, sees, talks)| {
                let access = Access {
                    flags: Permissions::from(bits),
                    sees: sees.into_iter().collect(),
                    talks: talks.into_iter().collect(),
                };
                (user, access)
            })
            .collect(),
    ))
}

/// Cuts the voice access the change took away, before the commit: members
/// who lost one of the [`Permissions::VOICE_SEAT`] flags, members who lost
/// sight of a voice room, and members with `speak` who may no longer speak
/// in one by its list, seated in it or not. All rotate the member's
/// media authority and leave their seats (`revoke_voice_access`). The
/// rotation also voids an unused ticket and a media connection without a
/// gateway seat, which the media service checks by authority alone. Text
/// topics are left to the recheck that [`announce`] starts. A grant cuts
/// nothing: tickets and seats already given stay.
pub async fn after_change(
    state: &AppState,
    db: &mut PgConnection,
    server_id: Uuid,
    before: &Snapshot,
) -> Result<(), ApiError> {
    let checked: Vec<Uuid> = before.0.keys().copied().collect();
    let after = read(db, server_id, &checked).await?;
    let mut users = before.lost_voice_rights(&after);
    users.extend(before.lost_voice_rooms(&after));
    if users.is_empty() {
        return Ok(());
    }
    users.sort_unstable();
    users.dedup();
    state.gateway.revoke_voice_access(&users, server_id).await
}

/// Whether a former owner, now a plain member after a transfer, lacks one
/// of the [`Permissions::VOICE_SEAT`] flags, no longer sees one of the
/// server's voice rooms or may no longer speak in one by its list.
/// [`snapshot`] leaves the owner out, so a transfer asks this instead. Run it
/// inside the exclusive server lock, after the write.
pub async fn former_owner_lost_voice(
    db: &mut PgConnection,
    server_id: Uuid,
    user_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT (server_member_call_bits($1, $2) & $3) <> $3 \
             OR EXISTS (SELECT 1 FROM channels c \
                         WHERE c.server_id = $1 AND c.parent_id IS NULL AND c.kind = 'voice' \
                           AND NOT (channel_visible_to(c.id, $2) \
                                    AND (channel_talks_to(c.id, $2) \
                                         OR EXISTS (SELECT 1 FROM servers s \
                                                     WHERE s.afk_channel_id = c.id))))",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(Permissions::VOICE_SEAT.bits())
    .fetch_one(db)
    .await?)
}

/// After the commit: every socket of the server rechecks its topics and
/// seats, and clients get the server event `{"k": "a"}` ("server detail
/// changed") to refetch the server detail and list. Whoever answers the
/// requests to join hears how many wait (`jq`).
pub async fn announce(state: &AppState, server_id: Uuid) {
    state
        .gateway
        .announce_recheck(Recheck::Server(server_id))
        .await;
    publish_changed(state, server_id).await;
    crate::directory::requests::publish_queue(state, server_id).await;
}

/// The `{"k": "a"}` event alone ("server detail changed"), for changes that
/// alter no access: a role, category or channel created, renamed or
/// recoloured, the server's name, description, pictures or emoji changed, or
/// whether and how the directory lets strangers in. Members refetch the server
/// detail and list. Best effort, after the commit.
pub async fn publish_changed(state: &AppState, server_id: Uuid) {
    publish_detail(state, server_id, serde_json::json!({ "k": "a" })).await;
}

/// [`publish_changed`] for a deleted channel: `channel_deleted` tells
/// clients that have it open that it is gone, not that they lost access.
pub async fn publish_channel_deleted(state: &AppState, server_id: Uuid, channel_id: Uuid) {
    publish_detail(
        state,
        server_id,
        serde_json::json!({ "k": "a", "channel_deleted": channel_id }),
    )
    .await;
}

async fn publish_detail(state: &AppState, server_id: Uuid, delta: serde_json::Value) {
    if let Err(err) = publish_server(state, server_id, EventKind::E, None, Some(delta)).await {
        warn!(error = err.code(), %server_id, "server detail event not published");
    }
}

/// Everyone in the server who holds one of the flags in `any`: the owner,
/// plus every member whose base role or custom roles grant one. By join
/// order. Nobody in a blocked server, and no bot (GEL-292): it is told
/// nothing beside its server's events.
///
/// `server_member_bits` decides, but costs about 0.1 ms per member, so it is
/// asked only about `candidates`: whoever the base role or a custom role
/// grants a flag or `administrator`. What else it looks at (timeouts, waiting
/// periods, rules to accept) only takes flags away. A new way to grant one
/// belongs in `candidates` too. The check names `c.user_id`: with `m.user_id`
/// Postgres may run it on every member before it joins the candidates.
pub async fn holders<'e, E: sqlx::Executor<'e, Database = sqlx::Postgres>>(
    db: E,
    server_id: Uuid,
    any: impl Into<Permissions>,
) -> Result<Vec<Uuid>, ApiError> {
    let any = any.into();
    Ok(sqlx::query_scalar(
        "WITH candidates AS ( \
             SELECT s.owner_id AS user_id FROM servers s WHERE s.id = $1 \
             UNION \
             SELECT m.user_id FROM servers s JOIN server_members m ON m.server_id = s.id \
              WHERE s.id = $1 AND s.member_permissions & $3 <> 0 \
             UNION \
             SELECT mr.user_id FROM server_roles r \
               JOIN server_member_roles mr ON mr.role_id = r.id AND mr.server_id = r.server_id \
              WHERE r.server_id = $1 AND r.permissions & $3 <> 0) \
         SELECT m.user_id FROM candidates c \
         JOIN servers s ON s.id = $1 AND s.blocked_at IS NULL \
         JOIN server_members m ON m.server_id = s.id AND m.user_id = c.user_id \
         JOIN users u ON u.id = c.user_id AND u.kind = 'person' \
         WHERE c.user_id = s.owner_id OR server_member_bits(s.id, c.user_id) & $2 <> 0 \
         ORDER BY m.joined_at, m.user_id",
    )
    .bind(server_id)
    .bind(any.bits())
    .bind(any.with(Permission::Administrator).bits())
    .fetch_all(db)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn snap(entries: &[(u128, Permissions, &[u128])]) -> Snapshot {
        talking(
            &entries
                .iter()
                .map(|(user, bits, seen)| (*user, *bits, *seen, &[][..]))
                .collect::<Vec<_>>(),
        )
    }

    /// [`snap`] with the rooms each member may speak in.
    fn talking(entries: &[(u128, Permissions, &[u128], &[u128])]) -> Snapshot {
        let ids = |rooms: &[u128]| rooms.iter().map(|c| uid(*c)).collect();
        Snapshot(
            entries
                .iter()
                .map(|(user, flags, sees, talks)| {
                    let access = Access {
                        flags: *flags,
                        sees: ids(sees),
                        talks: ids(talks),
                    };
                    (uid(*user), access)
                })
                .collect(),
        )
    }

    #[test]
    fn voice_rights_lost_are_join_voice_speak_camera_or_go_live() {
        let full = Permissions::DEFAULT_MEMBER;
        let no_live = Permissions::NONE
            .with(Permission::SendMessages)
            .with(Permission::JoinVoice);
        let without = |flag| full.minus(Permissions::NONE.with(flag));
        let before = snap(&[
            (1, full, &[]),
            (2, full, &[]),
            (3, no_live, &[]),
            (4, full, &[]),
            (5, full, &[]),
            (6, full, &[]),
        ]);
        let after = snap(&[
            (1, no_live, &[]),
            (2, full.with(Permission::ManageServer), &[]),
            (3, Permissions::NONE.with(Permission::JoinVoice), &[]),
            (4, without(Permission::Speak), &[]),
            (5, without(Permission::Camera), &[]),
            (6, without(Permission::VoiceActivity), &[]),
        ]);
        let mut lost = before.lost_voice_rights(&after);
        lost.sort_unstable();
        assert_eq!(
            lost,
            vec![uid(1), uid(4), uid(5)],
            "voice activity is the clients' alone"
        );
        assert!(
            after.lost_voice_rights(&before).is_empty(),
            "gains cut nothing"
        );
    }

    #[test]
    fn lost_voice_rooms_are_seen_before_and_hidden_after() {
        let bits = Permissions::DEFAULT_MEMBER;
        let before = snap(&[(1, bits, &[10, 11]), (2, bits, &[10]), (9, bits, &[10])]);
        let after = snap(&[(1, bits, &[11]), (2, bits, &[10, 11])]);
        assert_eq!(before.lost_voice_rooms(&after), vec![uid(1)]);
        assert_eq!(after.lost_voice_rooms(&before), vec![uid(2)], "reversed");
    }

    #[test]
    fn lost_speaking_rooms_count_only_with_speak() {
        let bits = Permissions::DEFAULT_MEMBER;
        let listener = bits.minus(Permissions::NONE.with(Permission::Speak));
        let before = talking(&[
            (1, bits, &[10], &[10, 11]),
            (2, bits, &[10], &[10]),
            (3, listener, &[10], &[10]),
        ]);
        let after = talking(&[
            (1, bits, &[10], &[11]),
            (2, bits, &[10], &[10, 11]),
            (3, listener, &[10], &[]),
        ]);
        assert_eq!(before.lost_voice_rooms(&after), vec![uid(1)]);
        assert_eq!(after.lost_voice_rooms(&before), vec![uid(2)], "reversed");
    }
}
