//! Group conversations among friends (GEL-311): a channel of kind `group`
//! outside any server, whose members are its `channel_members` rows. It
//! starts with 3 to [`MAX_MEMBERS`] people, the one who creates it among
//! them; any member renames it, adds friends of theirs, and leaves it. The
//! last member to leave deletes it with its messages and files.
//!
//! Whoever joins reads what was written from their `joined_at` on, also
//! when they are added again after leaving (`MessagingChannel::Group`).
//! Someone the adder is not friends with at that moment, or with a block
//! either way to a member, cannot join: `403 group_member_refused` names
//! the first such person and never says why, and nothing is written.
//!
//! Renaming, adding and leaving each write a line (`messages::system`), and
//! every member's sockets hear of the change with the `group` frame, the
//! leaver's too. A client that does not know groups (`crate::knows`) gets
//! `404` from every route here.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection};
use tracing::info;
use uuid::Uuid;

use super::{LastMessage, LastRow};
use crate::auth::session::CurrentUser;
use crate::auth::user::{NameStyle, User};
use crate::directory::tags::ServerTag;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::{Recheck, delivery};
use crate::json::Body;
use crate::knows::Knows;
use crate::messages::system::{Named, SystemMessage};
use crate::path::Id;
use crate::servers::channel::ChannelKind;
use crate::state::AppState;

/// Members a group may have.
pub const MAX_MEMBERS: usize = 10;
/// The longest group name, in characters.
pub const NAME_MAX: usize = 50;
/// Groups created and additions made per account and hour.
const CHANGES_PER_HOUR: u32 = 20;

/// A group as one of its members sees it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Group {
    pub id: Uuid,
    /// Always [`ChannelKind::Group`]: what tells it from a DM in the list.
    pub kind: ChannelKind,
    pub created_at: DateTime<Utc>,
    /// Absent while it has none: clients name it by its members.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Everyone in it, the caller too, by when they joined.
    pub members: Vec<Member>,
    /// As for a DM, from what the caller reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message: Option<LastMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, FromRow, PartialEq, Eq)]
pub struct Member {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub joined_at: DateTime<Utc>,
    /// The account was deleted; absent otherwise.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub name_style: NameStyle,
    /// The frame around their avatar (GEL-335), which everyone sees.
    pub avatar_decoration: Option<String>,
    /// What the frame is drawn in; `null` too when the caller reads the
    /// reduced card (`card_whole!`).
    pub accent_color: Option<String>,
    /// The server tag they wear (GEL-98), for whoever reads their card
    /// whole; the messages show it.
    #[sqlx(json(nullable))]
    pub tag: Option<ServerTag>,
}

#[derive(FromRow)]
struct GroupRow {
    id: Uuid,
    created_at: DateTime<Utc>,
    name: String,
    pinned_at: Option<DateTime<Utc>>,
    #[sqlx(flatten)]
    last: LastRow,
}

#[derive(FromRow)]
struct MemberRow {
    channel_id: Uuid,
    #[sqlx(flatten)]
    member: Member,
}

/// The caller's groups, or only `only`, in no particular order.
pub(super) async fn load(
    state: &AppState,
    user_id: Uuid,
    only: Option<Uuid>,
) -> Result<Vec<Group>, ApiError> {
    let rows = sqlx::query_as::<_, GroupRow>(concat!(
        "SELECT c.id, c.created_at, c.name, me.pinned_at, ",
        last_columns!(),
        "FROM channel_members me JOIN channels c ON c.id = me.channel_id AND c.kind = 'group'",
        message_lateral!("DESC", " AND m.created_at >= me.joined_at"),
        "WHERE me.user_id = $1 AND ($2::uuid IS NULL OR c.id = $2)"
    ))
    .bind(user_id)
    .bind(only)
    .fetch_all(&state.db)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let members = sqlx::query_as::<_, MemberRow>(concat!(
        "SELECT g.channel_id, u.id, u.name, u.avatar_url, g.joined_at, \
                u.deleted_at IS NOT NULL AS deleted, u.name_font, u.name_color, \
                u.avatar_decoration, CASE WHEN ",
        crate::card_whole!("$2"),
        " THEN u.accent_color END AS accent_color, CASE WHEN ",
        crate::card_whole!("$2"),
        " THEN ",
        crate::worn_tag!("$3"),
        " END AS tag \
         FROM channel_members g JOIN users u ON u.id = g.user_id \
         WHERE g.channel_id = ANY($1) ORDER BY g.joined_at, u.id",
    ))
    .bind(&ids)
    .bind(user_id)
    .bind(state.directory)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Group {
            id: row.id,
            kind: ChannelKind::Group,
            created_at: row.created_at,
            name: Some(row.name).filter(|name| !name.is_empty()),
            members: members
                .iter()
                .filter(|member| member.channel_id == row.id)
                .map(|member| member.member.clone())
                .collect(),
            last_message: row.last.into_message(),
            pinned_at: row.pinned_at,
        })
        .collect())
}

/// Group `channel_id` as its member `user_id` sees it; `404` otherwise.
pub(super) async fn load_one(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Group, ApiError> {
    load(state, user_id, Some(channel_id))
        .await?
        .pop()
        .ok_or(ApiError::NotFound)
}

#[derive(Debug, Deserialize)]
pub(super) struct CreateBody {
    #[serde(default)]
    user_ids: Vec<Uuid>,
    #[serde(default)]
    name: Option<String>,
}

/// `POST /api/dms/groups`: a group of the caller and 2 to 9 friends of
/// theirs.
pub(super) async fn create(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Body(body): Body<CreateBody>,
) -> Result<(StatusCode, Json<Group>), ApiError> {
    knows.require_groups()?;
    let mut errors = FieldErrors::new();
    let others = people(&body.user_ids, 2, &user, &mut errors);
    let name = group_name(body.name.as_deref(), &mut errors);
    crate::servers::validate::finish(errors)?;
    limit(&state, user.id)?;

    let mut tx = state.db.begin().await?;
    admit(&mut tx, &user, &[user.id], &others).await?;
    let channel_id: Uuid =
        sqlx::query_scalar("INSERT INTO channels (name, kind) VALUES ($1, 'group') RETURNING id")
            .bind(name.unwrap_or_default())
            .fetch_one(&mut *tx)
            .await?;
    delivery::lock_channel(&mut tx, channel_id).await?;
    let members: Vec<Uuid> = std::iter::once(user.id).chain(others).collect();
    join(&mut tx, channel_id, &members).await?;
    for &member in &members {
        delivery::enqueue_group(&mut tx, member, channel_id).await?;
    }
    tx.commit().await?;
    delivery::wake(&state);
    info!(%channel_id, user_id = %user.id, members = members.len(), "group created");
    let group = load_one(&state, channel_id, user.id).await?;
    Ok((StatusCode::CREATED, Json(group)))
}

#[derive(Debug, Deserialize)]
pub(super) struct RenameBody {
    #[serde(default)]
    name: Option<String>,
}

/// `PATCH /api/dms/{id}`: any member names the group anew, or removes its
/// name (`null` or blank). The same name again changes nothing.
pub(super) async fn rename(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Id(channel_id): Id,
    Body(body): Body<RenameBody>,
) -> Result<Json<Group>, ApiError> {
    knows.require_groups()?;
    let mut errors = FieldErrors::new();
    let name = group_name(body.name.as_deref(), &mut errors);
    crate::servers::validate::finish(errors)?;

    let mut tx = state.db.begin().await?;
    let members = lock(&mut tx, channel_id, user.id).await?;
    let renamed =
        sqlx::query("UPDATE channels SET name = $2 WHERE id = $1 AND name IS DISTINCT FROM $2")
            .bind(channel_id)
            .bind(name.clone().unwrap_or_default())
            .execute(&mut *tx)
            .await?
            .rows_affected()
            > 0;
    if renamed {
        let line = SystemMessage::GroupRenamed {
            by: named(&user),
            name,
        };
        crate::messages::write_group_line(&mut tx, channel_id, user.id, &line).await?;
        for &member in &members {
            delivery::enqueue_group(&mut tx, member, channel_id).await?;
        }
    }
    tx.commit().await?;
    if renamed {
        delivery::wake(&state);
        info!(%channel_id, user_id = %user.id, "group renamed");
    }
    Ok(Json(load_one(&state, channel_id, user.id).await?))
}

#[derive(Debug, Deserialize)]
pub(super) struct AddBody {
    #[serde(default)]
    user_ids: Vec<Uuid>,
}

/// `POST /api/dms/{id}/members`: any member adds 1 to 9 friends of theirs,
/// as long as the group then has at most [`MAX_MEMBERS`].
pub(super) async fn add(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Id(channel_id): Id,
    Body(body): Body<AddBody>,
) -> Result<Json<Group>, ApiError> {
    knows.require_groups()?;
    let mut errors = FieldErrors::new();
    let added = people(&body.user_ids, 1, &user, &mut errors);
    crate::servers::validate::finish(errors)?;

    let mut tx = state.db.begin().await?;
    let members = lock(&mut tx, channel_id, user.id).await?;
    if added.iter().any(|id| members.contains(id)) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_ids", "invalid",
        )])));
    }
    if members.len() + added.len() > MAX_MEMBERS {
        return Err(ApiError::GroupFull);
    }
    limit(&state, user.id)?;
    let users = admit(&mut tx, &user, &members, &added).await?;
    join(&mut tx, channel_id, &added).await?;
    let line = SystemMessage::GroupAdded {
        by: named(&user),
        users,
    };
    crate::messages::write_group_line(&mut tx, channel_id, user.id, &line).await?;
    for &member in members.iter().chain(&added) {
        delivery::enqueue_group(&mut tx, member, channel_id).await?;
    }
    tx.commit().await?;
    delivery::wake(&state);
    info!(%channel_id, user_id = %user.id, added = added.len(), "group members added");
    Ok(Json(load_one(&state, channel_id, user.id).await?))
}

/// `DELETE /api/dms/{id}/members/me`: the caller leaves the group.
pub(super) async fn leave(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    knows: Knows,
    Id(channel_id): Id,
) -> Result<StatusCode, ApiError> {
    knows.require_groups()?;
    let mut tx = state.db.begin().await?;
    let left = leave_in(&mut tx, channel_id, user.id, Some(named(&user))).await?;
    tx.commit().await?;
    after_leaving(&state, left).await;
    info!(%channel_id, user_id = %user.id, "group left");
    Ok(StatusCode::NO_CONTENT)
}

/// What [`after_leaving`] tells everyone once the leave committed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Left {
    channel: Uuid,
    user: Uuid,
    /// They were the last member: the group is gone.
    deleted: bool,
}

/// `user_id` leaves group `channel_id` (`404` when they are not in it),
/// with their mute and other settings for it. The rest are told with a
/// line by `line`'s name, if given; the last member to leave deletes the
/// group with its messages, and their files go to `storage_cleanup`. Each
/// member's sockets and the leaver's hear of it (`group`).
pub(crate) async fn leave_in(
    tx: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
    line: Option<Named>,
) -> Result<Left, ApiError> {
    delivery::lock_channel(&mut *tx, channel_id).await?;
    let removed = sqlx::query(
        "DELETE FROM channel_members me USING channels c \
         WHERE c.id = me.channel_id AND c.kind = 'group' \
           AND me.channel_id = $1 AND me.user_id = $2",
    )
    .bind(channel_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if removed == 0 {
        return Err(ApiError::NotFound);
    }
    sqlx::query(
        "DELETE FROM notification_settings \
         WHERE user_id = $1 AND scope_kind = 'channel' AND scope_id = $2",
    )
    .bind(user_id)
    .bind(channel_id)
    .execute(&mut *tx)
    .await?;
    let rest: Vec<Uuid> =
        sqlx::query_scalar("SELECT user_id FROM channel_members WHERE channel_id = $1")
            .bind(channel_id)
            .fetch_all(&mut *tx)
            .await?;
    let deleted = rest.is_empty();
    if deleted {
        sqlx::query("DELETE FROM channels WHERE id = $1")
            .bind(channel_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM gateway_outbox WHERE channel_id = $1")
            .bind(channel_id)
            .execute(&mut *tx)
            .await?;
    } else if let Some(user) = line {
        let line = SystemMessage::GroupLeft { user };
        crate::messages::write_group_line(&mut *tx, channel_id, user_id, &line).await?;
    }
    for member in rest.into_iter().chain([user_id]) {
        delivery::enqueue_group(&mut *tx, member, channel_id).await?;
    }
    Ok(Left {
        channel: channel_id,
        user: user_id,
        deleted,
    })
}

/// After [`leave_in`] committed: the leaver's sockets stop hearing of the
/// group, and a group that is gone loses its event log.
pub(crate) async fn after_leaving(state: &AppState, left: Left) {
    if left.deleted {
        state.gateway.drop_channel_log(left.channel).await;
        state
            .gateway
            .announce_recheck(Recheck::Channel(left.channel))
            .await;
    } else {
        state
            .gateway
            .announce_recheck(Recheck::User(left.user))
            .await;
    }
    delivery::wake(state);
}

/// Takes the channel lock of group `channel_id` and returns its members;
/// `404` unless `user_id` is one of them.
async fn lock(
    tx: &mut PgConnection,
    channel_id: Uuid,
    user_id: Uuid,
) -> Result<Vec<Uuid>, ApiError> {
    delivery::lock_channel(&mut *tx, channel_id).await?;
    let members: Vec<Uuid> = sqlx::query_scalar(
        "SELECT g.user_id FROM channel_members g \
         JOIN channels c ON c.id = g.channel_id AND c.kind = 'group' \
         WHERE g.channel_id = $1 ORDER BY g.joined_at, g.user_id",
    )
    .bind(channel_id)
    .fetch_all(&mut *tx)
    .await?;
    if members.contains(&user_id) {
        Ok(members)
    } else {
        Err(ApiError::NotFound)
    }
}

/// Makes `users` members of `channel_id` from now on: after every message
/// there is, so they read none of those (`sent_now!` of `messages`).
async fn join(tx: &mut PgConnection, channel_id: Uuid, users: &[Uuid]) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO channel_members (channel_id, user_id, joined_at) \
         SELECT $1, u, GREATEST(clock_timestamp(), \
                               (SELECT max(created_at) + interval '1 microsecond' \
                                FROM messages WHERE channel_id = $1)) \
         FROM unnest($2::uuid[]) AS u",
    )
    .bind(channel_id)
    .bind(users)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Whether `added` may join a group of `members` that `adder` adds them
/// to: each must be the adder's friend now, and no block may stand either
/// way between them and a member or another of `added`. Returns them by
/// name, in their order; `403 group_member_refused` names the first who
/// may not, in the adder's language. An id without an account is `422`.
async fn admit(
    tx: &mut PgConnection,
    adder: &User,
    members: &[Uuid],
    added: &[Uuid],
) -> Result<Vec<Named>, ApiError> {
    #[derive(FromRow)]
    struct Candidate {
        id: Uuid,
        name: Option<String>,
        known: bool,
        refused: bool,
    }
    let everyone: Vec<Uuid> = members.iter().chain(added).copied().collect();
    let candidates: Vec<Candidate> = sqlx::query_as(
        "SELECT a.id, u.name, u.id IS NOT NULL AND u.deleted_at IS NULL AS known, \
                u.deactivated_at IS NOT NULL OR u.disabled_at IS NOT NULL \
                OR NOT EXISTS (SELECT 1 FROM friendships f \
                               WHERE f.user_low = LEAST($1, a.id) \
                                 AND f.user_high = GREATEST($1, a.id)) \
                OR EXISTS (SELECT 1 FROM user_blocks b \
                           WHERE (b.blocker_id = a.id AND b.blocked_id = ANY($3)) \
                              OR (b.blocked_id = a.id AND b.blocker_id = ANY($3))) AS refused \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS a(id, n) \
         LEFT JOIN users u ON u.id = a.id \
         ORDER BY a.n",
    )
    .bind(adder.id)
    .bind(added)
    .bind(&everyone)
    .fetch_all(&mut *tx)
    .await?;
    if candidates.iter().any(|candidate| !candidate.known) {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_ids", "invalid",
        )])));
    }
    if let Some(refused) = candidates.iter().find(|candidate| candidate.refused) {
        return Err(ApiError::GroupMemberRefused {
            name: refused.name.clone().unwrap_or_default(),
            locale: adder.locale,
        });
    }
    Ok(candidates
        .into_iter()
        .map(|candidate| Named {
            id: candidate.id,
            name: candidate.name.unwrap_or_default(),
        })
        .collect())
}

/// `ids` checked as the people to add to a group: at least `min`, at most
/// [`MAX_MEMBERS`] - 1, none twice and not the caller (`422 user_ids`).
fn people(ids: &[Uuid], min: usize, caller: &User, errors: &mut FieldErrors) -> Vec<Uuid> {
    let mut distinct = ids.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    if ids.len() < min
        || ids.len() >= MAX_MEMBERS
        || distinct.len() != ids.len()
        || ids.contains(&caller.id)
    {
        errors.insert("user_ids", "invalid");
    }
    ids.to_vec()
}

/// A group name: trimmed, none when blank, at most [`NAME_MAX`] characters
/// and no control characters (`422 name`).
fn group_name(raw: Option<&str>, errors: &mut FieldErrors) -> Option<String> {
    let value = raw.map(str::trim).filter(|value| !value.is_empty())?;
    if value.chars().count() > NAME_MAX {
        errors.insert("name", "too_long");
    } else if value.chars().any(char::is_control) {
        errors.insert("name", "invalid");
    }
    Some(value.to_owned())
}

fn named(user: &User) -> Named {
    Named {
        id: user.id,
        name: user.name.clone(),
    }
}

/// Creating groups and adding people, per account: a few a day is the use,
/// a loop is not. In memory, so with several API nodes it counts per node.
fn limit(state: &AppState, user: Uuid) -> Result<(), ApiError> {
    state
        .limiter
        .hit(
            "group",
            &user.to_string(),
            CHANGES_PER_HOUR,
            std::time::Duration::from_secs(60 * 60),
        )
        .map_err(|retry_after| {
            state.metrics.rate_limited("group");
            ApiError::RateLimited { retry_after }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_name_is_trimmed_and_blank_is_none() {
        let mut errors = FieldErrors::new();
        assert_eq!(
            group_name(Some("  Wanderfreunde "), &mut errors).as_deref(),
            Some("Wanderfreunde")
        );
        assert_eq!(group_name(Some("   "), &mut errors), None);
        assert_eq!(group_name(None, &mut errors), None);
        assert!(errors.is_empty());
        group_name(Some(&"a".repeat(NAME_MAX + 1)), &mut errors);
        assert_eq!(errors.get("name"), Some(&"too_long"));
        let mut errors = FieldErrors::new();
        group_name(Some(&"ä".repeat(NAME_MAX)), &mut errors);
        assert!(errors.is_empty());
    }
}
