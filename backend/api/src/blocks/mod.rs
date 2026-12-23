//! `/api/users/me/blocks` — one person blocks another (issue #565).
//!
//! While A blocks B, every private path between the two is closed in both
//! directions: opening a DM, writing into theirs, a message request and a
//! friend request. B gets the error an unreachable person gives
//! (`dm_not_allowed`, `not_found`), never "blocked"; A gets `blocked`. B's
//! writes into an existing DM are not refused but stored for B alone
//! (#619, `messages.sender_only`): B's composer stays and nothing tells B.
//! B's edit of a message A has already seen is B's alone too (GEL-21,
//! [`Edit::OwnView`], `messages.sender_only_content` and its siblings):
//! it answers as any edit, A keeps the text and alt texts A saw, also after
//! an unblock, B reads B's own, and its event reaches B's sockets alone.
//! An edit after the unblock is everyone's again. B's delete of such a
//! message deletes it for both, as for any message A has seen.
//! Blocking ends their friendship, drops friend requests between them and
//! declines a pending message request from B, in one transaction. B's
//! pushes and mention counts do not reach A (`crate::push`,
//! `crate::messages::workflows`); on shared servers the clients fold B's
//! messages and typing for A. Unblocking leaves an accepted DM usable and
//! restores no friendship.
//!
//! Only A's sockets hear of the block itself (`op: "bl"`, and `mr` when
//! B's request to A was declined); B's friend list reloads (`fr`) when a
//! friendship or request went. Reactions in a closed DM are refused like
//! messages, typing there is dropped on the server, and a request stays out
//! of both incoming lists and cannot be accepted while a block stands.
//!
//! One thing lets B notice (GEL-316): to B, A is offline and has the
//! reduced card ([`crate::auth::user::ProfileCard::reduced`]: name,
//! username, picture, decoration), as someone has who shows theirs only to
//! friends (GEL-102); [`crate::card_whole!`] is the rule of both. So read `GET /api/users/{id}` and the
//! server member list, which still lists A, and the DM list (`GET
//! /api/dms`); A's banner is `404` to B; and
//! on B's sockets every presence frame and snapshot
//! (`ServerFrame::for_user`), `pf` and server event that carries A's profile
//! or member row (`ServerFrame::reduce_card`). For presence each socket
//! holds whom its account is blocked by ([`blockers_of`]), read when it
//! opens; a card is checked as its frame is sent. A block or unblock tells B's sockets with the internal user
//! frame `bb` ([`BlockChange`]), which also sends A's presence and profile
//! anew, so the change shows at once. Nothing is hidden from A.
//!
//! The two cannot call each other in their DM (GEL-322, [`dms::calls`]), and
//! a block ends a call there at once, its media with it. In a server's voice
//! channels and in a group's call both stay as they were.

use std::collections::HashSet;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::get;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgConnection, PgExecutor};
use tracing::{debug, info};
use uuid::Uuid;

use crate::auth::session::CurrentUser;
use crate::auth::user::User;
use crate::dms;
use crate::error::{ApiError, FieldErrors};
use crate::gateway::Recheck;
use crate::gateway::protocol::{BlockChange, PresenceStatus, UserFrame};
use crate::path::Id;
use crate::state::AppState;

/// How many people one account may block.
pub const MAX_BLOCKS: i64 = 1000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/users/me/blocks", get(list))
        .route(
            "/api/users/me/blocks/{id}",
            axum::routing::put(block).delete(unblock),
        )
}

#[derive(Debug, Serialize, FromRow)]
pub struct Blocked {
    pub id: Uuid,
    pub name: String,
    pub avatar_url: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Who blocks whom between the caller and someone else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    None,
    /// The caller blocks them (whatever they do).
    Mine,
    /// They block the caller.
    Theirs,
}

impl Block {
    /// Refuses a private path: `blocked` to the blocker, `neutral` (what an
    /// unreachable person gives) to the one blocked.
    pub fn refuse(self, neutral: ApiError) -> Result<(), ApiError> {
        match self {
            Self::None => Ok(()),
            Self::Mine => Err(ApiError::Blocked),
            Self::Theirs => Err(neutral),
        }
    }

    /// An edit in their DM of a message `sender_only` or not (#619): the
    /// blocker gets `blocked`; the one blocked edits as ever, and what the
    /// peer has seen changes for them alone (GEL-21).
    pub fn edit(self, sender_only: bool) -> Result<Edit, ApiError> {
        match self {
            Self::None => Ok(Edit::Message),
            Self::Mine => Err(ApiError::Blocked),
            // Only its author reads it already.
            Self::Theirs if sender_only => Ok(Edit::Message),
            Self::Theirs => Ok(Edit::OwnView),
        }
    }
}

/// What an edit changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// The message, for whoever reads it.
    Message,
    /// Its author's own view of it (GEL-21): the peer who blocks them keeps
    /// what they saw.
    OwnView,
}

pub async fn between<'e, E: PgExecutor<'e>>(
    db: E,
    me: Uuid,
    them: Uuid,
) -> Result<Block, ApiError> {
    let (mine, theirs): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2), \
                EXISTS (SELECT 1 FROM user_blocks WHERE blocker_id = $2 AND blocked_id = $1)",
    )
    .bind(me)
    .bind(them)
    .fetch_one(db)
    .await?;
    Ok(if mine {
        Block::Mine
    } else if theirs {
        Block::Theirs
    } else {
        Block::None
    })
}

/// The block between the caller and the other member of DM `channel`, for
/// a write into it.
pub async fn in_dm<'e, E: PgExecutor<'e>>(
    db: E,
    channel: Uuid,
    me: Uuid,
) -> Result<Block, ApiError> {
    let (mine, theirs): (bool, bool) = sqlx::query_as(
        "SELECT COALESCE(bool_or(b.blocker_id = $2), false), \
                COALESCE(bool_or(b.blocked_id = $2), false) \
         FROM channels c \
         JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> $2 \
         JOIN user_blocks b ON (b.blocker_id = $2 AND b.blocked_id = p.user_id) \
                            OR (b.blocker_id = p.user_id AND b.blocked_id = $2) \
         WHERE c.id = $1 AND c.kind = 'dm'",
    )
    .bind(channel)
    .bind(me)
    .fetch_one(db)
    .await?;
    Ok(if mine {
        Block::Mine
    } else if theirs {
        Block::Theirs
    } else {
        Block::None
    })
}

/// `GET /api/users/me/blocks`: newest first.
async fn list(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> Result<Json<Vec<Blocked>>, ApiError> {
    Ok(Json(blocked_by(&state.db, user.id).await?))
}

/// Whom `user` blocks, newest first (also for the data export).
pub async fn blocked_by<'e, E: PgExecutor<'e>>(
    db: E,
    user: Uuid,
) -> Result<Vec<Blocked>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.name, u.avatar_url, b.created_at \
         FROM user_blocks b JOIN users u ON u.id = b.blocked_id \
         WHERE b.blocker_id = $1 AND u.deleted_at IS NULL \
         ORDER BY b.created_at DESC, u.id",
    )
    .bind(user)
    .fetch_all(db)
    .await?)
}

/// Who blocks `user`.
pub async fn blockers_of<'e, E: PgExecutor<'e>>(
    db: E,
    user: Uuid,
) -> Result<HashSet<Uuid>, ApiError> {
    let blockers: Vec<Uuid> =
        sqlx::query_scalar("SELECT blocker_id FROM user_blocks WHERE blocked_id = $1")
            .bind(user)
            .fetch_all(db)
            .await?;
    Ok(blockers.into_iter().collect())
}

/// Tells the sockets of `them` that `user` blocked them (`on`) or no longer
/// does, with how `user` shows now, so they hide or show `user` at once.
/// Best effort like the other user frames; a status that cannot be read
/// goes as offline, and on no server.
async fn tell_blocked(state: &AppState, user: &User, them: Uuid, on: bool) {
    let (st, at) = match state.gateway.shown_where(user.id).await {
        Ok((st, at)) => (st, at.into_iter().collect()),
        Err(error) => {
            debug!(error = error.code(), "presence for a block change not read");
            (PresenceStatus::Offline, Vec::new())
        }
    };
    let change = BlockChange {
        u: user.id,
        on,
        p: crate::profile::summary(state, user).await,
        st,
        at,
    };
    dms::publish(state, them, UserFrame::BlockedBy(change)).await;
}

/// `PUT /api/users/me/blocks/{id}`: idempotent, `204`.
async fn block(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(them): Id,
) -> Result<StatusCode, ApiError> {
    if them == user.id {
        return Err(ApiError::Validation(FieldErrors::from([(
            "user_id", "self",
        )])));
    }
    let mut tx = state.db.begin().await?;
    crate::friends::lock_pair(&mut tx, user.id, them).await?;
    if !crate::servers::account_alive(&mut tx, them).await? {
        return Err(ApiError::NotFound);
    }
    // Serialise this account's blocks so two at once cannot pass the cap;
    // `NO KEY UPDATE` does not conflict with `account_alive`'s `KEY SHARE`.
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2)",
    )
    .bind(user.id)
    .bind(them)
    .fetch_one(&mut *tx)
    .await?;
    if known {
        return Ok(StatusCode::NO_CONTENT);
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM user_blocks WHERE blocker_id = $1")
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_BLOCKS {
        return Err(ApiError::BlocksFull);
    }
    sqlx::query("INSERT INTO user_blocks (blocker_id, blocked_id) VALUES ($1, $2)")
        .bind(user.id)
        .bind(them)
        .execute(&mut *tx)
        .await?;
    let cut = cut_ties(&mut tx, user.id, them).await?;
    let calls = end_calls(&state, &mut tx, user.id, them).await?;
    tx.commit().await?;
    info!(user_id = %user.id, blocked = %them, "user blocked");
    if calls {
        for who in [user.id, them] {
            state.gateway.announce_recheck(Recheck::User(who)).await;
        }
    }
    dms::publish(&state, user.id, UserFrame::Blocks).await;
    tell_blocked(&state, &user, them, true).await;
    if cut.friends {
        for who in [user.id, them] {
            dms::publish(&state, who, UserFrame::Friends { n: None }).await;
        }
        crate::profile::publish_friendship(&state, user.id, them).await;
    }
    if cut.request {
        // Only the blocker's incoming list changed.
        dms::publish(&state, user.id, UserFrame::MessageRequests { n: None }).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// What blocking took away between the two.
struct Cut {
    /// A friendship or a friend request.
    friends: bool,
    /// A pending message request from the blocked person to the blocker.
    request: bool,
}

/// `a` blocks `b`: ends their friendship, deletes friend requests both ways
/// and declines a pending message request from `b` (its messages stay for
/// the record, as a silent decline keeps them). A request `a` sent stays
/// open: the block closes it, and it is live again after an unblock.
async fn cut_ties(db: &mut PgConnection, a: Uuid, b: Uuid) -> Result<Cut, ApiError> {
    let friendship = sqlx::query(
        "DELETE FROM friendships WHERE user_low = LEAST($1, $2) AND user_high = GREATEST($1, $2)",
    )
    .bind(a)
    .bind(b)
    .execute(&mut *db)
    .await?
    .rows_affected();
    let requests = sqlx::query(
        "DELETE FROM friend_requests WHERE (sender_id = $1 AND recipient_id = $2) \
                                        OR (sender_id = $2 AND recipient_id = $1)",
    )
    .bind(a)
    .bind(b)
    .execute(&mut *db)
    .await?
    .rows_affected();
    let request = sqlx::query(
        "UPDATE channels SET dm_declined_at = now() \
         WHERE kind = 'dm' AND pair_key = $1 AND dm_request_by = $2 \
           AND dm_declined_at IS NULL",
    )
    .bind(dms::pair_key(a, b))
    .bind(b)
    .execute(&mut *db)
    .await?
    .rows_affected();
    Ok(Cut {
        friends: friendship + requests > 0,
        request: request > 0,
    })
}

/// Ends what media either of the two has in a call of their DM (GEL-322);
/// false without a DM. Its channel lock holds back a join until the block
/// committed. Their sockets drop the seats at the next check.
async fn end_calls(
    state: &AppState,
    db: &mut PgConnection,
    a: Uuid,
    b: Uuid,
) -> Result<bool, ApiError> {
    let dm: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM channels WHERE kind = 'dm' AND pair_key = $1")
            .bind(dms::pair_key(a, b))
            .fetch_optional(&mut *db)
            .await?;
    let Some(dm) = dm else {
        return Ok(false);
    };
    crate::gateway::delivery::lock_channel(&mut *db, dm).await?;
    state.gateway.revoke_members(dm, &[a, b]).await?;
    Ok(true)
}

/// `DELETE /api/users/me/blocks/{id}`: idempotent, `204`.
async fn unblock(
    State(state): State<AppState>,
    CurrentUser(user): CurrentUser,
    Id(them): Id,
) -> Result<StatusCode, ApiError> {
    let gone = sqlx::query("DELETE FROM user_blocks WHERE blocker_id = $1 AND blocked_id = $2")
        .bind(user.id)
        .bind(them)
        .execute(&state.db)
        .await?
        .rows_affected();
    if gone > 0 {
        info!(user_id = %user.id, unblocked = %them, "user unblocked");
        dms::publish(&state, user.id, UserFrame::Blocks).await;
        tell_blocked(&state, &user, them, false).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
