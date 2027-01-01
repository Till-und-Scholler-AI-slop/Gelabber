//! Account deletion (#519): the grace period ([`schedule`], GEL-291),
//! phase one ([`mark_deleted`]) and the purge worker that removes the rest.
//!
//! A person who deletes their own account is first deactivated as by
//! `account::deactivation`, with `users.deletion_due_at` set
//! `API_ACCOUNT_DELETION_GRACE_DAYS` ahead; signing in with `restore`
//! cancels it (`auth::user::restore`). With 0 days, and for operators'
//! deletions and the retention rule, phase one runs at once.
//!
//! The worker runs every 2 s and when a deletion wakes it. It first runs
//! phase one for the accounts whose date has come. Then it takes the
//! accounts marked `deleted_at` and not purged yet, oldest first, and
//! removes for each, in this order and in short transactions:
//!
//! 1. its messages, 500 per batch (their attachments go to
//!    `storage_cleanup` through the `attachment_cleanup` trigger, reactions
//!    on them and their previews cascade). With `deletion_keep_messages`
//!    only those nobody else reads (`sender_only`) and the lines that they
//!    joined a server (GEL-138), which hold their name: the rest stays for
//!    the others, under the tombstone of step 4. A forum post it opened
//!    (GEL-272) goes once no message is left in it; with replies of others
//!    it stays with its title;
//! 2. its DM channels whose other side is gone or under deletion too, and
//!    message requests, with both sides' messages; the peer is told the way
//!    a new DM is announced (`op: "dm"`), so its list reloads without it. A
//!    DM with someone who stays is kept for them, with their messages;
//!    then it leaves its groups (GEL-311), one per transaction and without
//!    a line: the members are told (`op: "group"`), and the last member to
//!    go deletes the group with its messages; then what it drew on the
//!    whiteboards goes (GEL-284), one board per transaction, each told to
//!    its viewers;
//! 3. uploads not bound to a message;
//! 4. last, the avatar, recent avatar and banner objects (queued in
//!    `storage_cleanup`), the images of the person's feedback (unset, so the
//!    `feedback_image_cleanup` trigger queues them), the upload ledger, and
//!    every row that refers to the account ([`references`]): what the database
//!    would remove with the row is deleted (sessions, reactions, read state,
//!    settings, themes, identities, two-factor secrets, devices, bans of the
//!    person …) and what it would unlink is set `NULL` (`banned_by` of the bans
//!    they issued, their feedback's `user_id`, `author_id` and `done_by` …).
//!    The row itself stays as a tombstone, so the messages and DMs that
//!    stay keep an author: every column but the id and dates goes back to
//!    its default, the address and username become the id, which neither
//!    can be otherwise, and `purged_at` is set. Clients show it as a
//!    deleted user. The peers of the DMs that stay are told as in step 2.
//!    With account mail on, the address it had then gets
//!    [`Mail::AccountDeleted`] in the language it had.
//!
//! Every batch takes `pg_try_advisory_xact_lock` on the account, so two API
//! processes never work on one account at the same time. The worker holds
//! no connection across object store requests: it only queues objects for
//! `attachments::cleanup`.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Postgres, Transaction};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::{passkeys, session, two_factor};
use crate::avatars::{self, ImageKind};
use crate::directory;
use crate::error::{ApiError, OwnedServer};
use crate::gateway::protocol::UserFrame;
use crate::gateway::{Recheck, WhiteboardChange, delivery};
use crate::i18n::Locale;
use crate::mail::Mail;
use crate::operator::servers::{mail_transferred, recipient};
use crate::servers::stats::{self, Tally};
use crate::servers::{self, ServerRemoval, membership, moderation, whiteboard};
use crate::state::{AppState, Worker};

/// How often the worker looks for deleted accounts without being woken.
pub(crate) const TICK: Duration = Duration::from_secs(2);
/// Messages removed per transaction.
const MESSAGE_BATCH: i64 = 500;
/// Accounts one pass looks at; one that keeps failing does not hold up the
/// others.
const PASS: i64 = 8;

/// What phase one removed, for the work after its commit.
#[derive(Debug)]
pub struct Removed {
    /// Hashes of the sessions that ended, whose sockets and media tickets
    /// close next (`session::disconnect`).
    pub sessions: Vec<Vec<u8>>,
    /// Servers the person left.
    pub servers: Vec<Uuid>,
    /// Servers whose queue lost the person's pending join request.
    pub requests: Vec<Uuid>,
    /// Friends and people with a friend request to or from the person
    /// (#563), whose lists reload.
    pub friends: Vec<Uuid>,
}

/// The servers `user_id` owns, oldest first, as `409 owns_servers` lists
/// them.
pub async fn owned_servers(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<OwnedServer>, ApiError> {
    Ok(sqlx::query_as::<_, OwnedServer>(
        "SELECT s.id, s.name, count(u.id) AS member_count \
         FROM servers s LEFT JOIN server_members m ON m.server_id = s.id \
         LEFT JOIN users u ON u.id = m.user_id AND u.kind = 'person' \
         WHERE s.owner_id = $1 GROUP BY s.id, s.name ORDER BY s.created_at, s.id",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?)
}

/// A server the account owns, locked for its [`Handoff`].
pub(crate) struct LockedServer {
    pub id: Uuid,
    pub name: String,
}

/// Locks `server_id` exclusively, `None` when `owner_id` no longer owns it
/// (deleted or handed on meanwhile). Callers lock several in id order.
pub(crate) async fn lock_owned(
    tx: &mut PgConnection,
    server_id: Uuid,
    owner_id: Uuid,
) -> Result<Option<LockedServer>, ApiError> {
    let locked: Option<(String, Uuid)> =
        sqlx::query_as("SELECT name, owner_id FROM servers WHERE id = $1 FOR UPDATE")
            .bind(server_id)
            .fetch_optional(&mut *tx)
            .await?;
    Ok(locked
        .filter(|(_, owner)| *owner == owner_id)
        .map(|(name, _)| LockedServer {
            id: server_id,
            name,
        }))
}

/// What becomes of the servers an account gives up before [`mark_deleted`],
/// in the same transaction: each is deleted or handed to a member. After
/// the commit, [`Self::finish`] tells their members, and with account mail
/// on each new owner gets [`Mail::ServerTransferred`]. An operator's
/// deletion (`operator::accounts`) and the retention rule
/// (`account::retention`) both go through it.
#[derive(Default)]
pub(crate) struct Handoff {
    removals: Vec<ServerRemoval>,
    handed: Vec<Handed>,
}

struct Handed {
    server_id: Uuid,
    name: String,
    to: Uuid,
    recipient: Option<(String, Locale)>,
}

impl Handoff {
    pub(crate) async fn remove(
        &mut self,
        tx: &mut PgConnection,
        server: &LockedServer,
    ) -> Result<(), ApiError> {
        self.removals.push(servers::remove(tx, server.id).await?);
        Ok(())
    }

    /// `false`, and nothing changed, when `to` is no member who can sign in;
    /// `409 user_deactivated` when its owner deactivated it.
    pub(crate) async fn hand_over(
        &mut self,
        tx: &mut PgConnection,
        server: &LockedServer,
        to: Uuid,
    ) -> Result<bool, ApiError> {
        if servers::hand_over(tx, server.id, to).await?.is_none() {
            return Ok(false);
        }
        self.handed.push(Handed {
            server_id: server.id,
            name: server.name.clone(),
            to,
            recipient: recipient(tx, to).await?,
        });
        Ok(true)
    }

    /// After the commit: members of a deleted server lose it, those of a
    /// handed one learn its new owner, who gets a mail.
    pub(crate) async fn finish(self, state: &AppState, from: Uuid) {
        for removal in self.removals {
            // The server is gone whatever happens here; this ends what its
            // members still hold open.
            if let Err(err) = removal.revoke(state).await {
                warn!(
                    error = err.code(),
                    "members of a deleted server not removed"
                );
            }
            removal.finish(state).await;
        }
        for handed in self.handed {
            servers::announce_owner(state, handed.server_id, from, handed.to).await;
            if let Some(recipient) = handed.recipient {
                mail_transferred(state, recipient, handed.server_id, &handed.name, true);
            }
        }
    }
}

/// What [`schedule`] did, for the work after its commit.
#[derive(Debug)]
pub struct Scheduled {
    /// Hashes of the sessions that ended (`session::end`).
    pub sessions: Vec<Vec<u8>>,
    /// The address and language the mail goes to.
    pub email: String,
    pub locale: Locale,
}

/// Starts the grace period (GEL-291), in the caller's transaction, which
/// commits it: the account is deactivated as by its owner
/// ([`super::deactivation::mark_deactivated`], so every session ends, and
/// it is refused while the account owns a server) and the worker deletes
/// it at `due`, keeping its messages in servers for the others with
/// `keep_messages`.
pub async fn schedule(
    tx: &mut PgConnection,
    user_id: Uuid,
    due: DateTime<Utc>,
    keep_messages: bool,
) -> Result<Scheduled, ApiError> {
    let sessions = super::deactivation::mark_deactivated(tx, user_id).await?;
    let (email, locale): (String, Locale) = sqlx::query_as(
        "UPDATE users SET deletion_due_at = $2, deletion_keep_messages = $3 \
         WHERE id = $1 RETURNING email, locale",
    )
    .bind(user_id)
    .bind(due)
    .bind(keep_messages)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Scheduled {
        sessions,
        email,
        locale,
    })
}

/// After [`schedule`] committed, with account mail on: the address gets
/// [`Mail::AccountDeletionScheduled`] at once.
pub fn mail_scheduled(state: &AppState, user_id: Uuid, scheduled: &Scheduled, due: DateTime<Utc>) {
    let Some(mailer) = state.mail.clone() else {
        return;
    };
    let (email, locale) = (scheduled.email.clone(), scheduled.locale);
    mailer.clone().spawn(async move {
        let mail = Mail::AccountDeletionScheduled { due };
        match mailer.send(&email, &mail, locale).await {
            Ok(()) => info!(%user_id, kind = mail.kind(), "account mail sent"),
            Err(err) => warn!(%user_id, kind = mail.kind(), error = %err, "account mail failed"),
        }
    });
}

/// Phase one, in the caller's transaction, which commits it: marks the
/// account deleted (keeping its messages for the others with
/// `keep_messages`) and removes its sessions, sign-in tokens, memberships
/// (with their roles), the invites it created, its pending join requests
/// (declined ones stay until the purge), its friendships, friend requests
/// and friend code (#563), its blocks both ways (#565) and its data export
/// (the trigger queues the archive). Refuses with `409 owns_servers` while
/// the account owns a server, and with `401` when it is gone or under
/// deletion already. After the commit, [`finish`] tells everyone.
///
/// The row lock (`FOR UPDATE`) also orders this against a server being
/// created by or handed to the person: those key-share lock the row and
/// check `deleted_at` (`servers::account_alive`), so either they wait and
/// then refuse, or this waits and then sees the server they made.
pub async fn mark_deleted(
    tx: &mut PgConnection,
    user_id: Uuid,
    keep_messages: bool,
) -> Result<Removed, ApiError> {
    let found: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if found.is_none() {
        return Err(ApiError::Unauthenticated);
    }
    let owned = owned_servers(tx, user_id).await?;
    if !owned.is_empty() {
        return Err(ApiError::OwnsServers(owned));
    }
    sqlx::query(
        "UPDATE users SET deleted_at = now(), deletion_keep_messages = $2, updated_at = now() \
         WHERE id = $1",
    )
    .bind(user_id)
    .bind(keep_messages)
    .execute(&mut *tx)
    .await?;
    let sessions = session::delete_all(tx, user_id).await?;
    sqlx::query("DELETE FROM account_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    two_factor::remove(tx, user_id).await?;
    passkeys::remove_all(tx, user_id).await?;
    let servers: Vec<Uuid> =
        sqlx::query_scalar("DELETE FROM server_members WHERE user_id = $1 RETURNING server_id")
            .bind(user_id)
            .fetch_all(&mut *tx)
            .await?;
    // What it is going to went with the memberships.
    sqlx::query("UPDATE server_events SET created_by = NULL WHERE created_by = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let requests: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM server_join_requests WHERE user_id = $1 AND status = 'pending' \
         RETURNING server_id",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM server_join_decisions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM server_member_activity WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM invites WHERE created_by = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM account_exports WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    let mut friends: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM friendships WHERE user_low = $1 OR user_high = $1 \
         RETURNING CASE WHEN user_low = $1 THEN user_high ELSE user_low END",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    let asked: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM friend_requests WHERE sender_id = $1 OR recipient_id = $1 \
         RETURNING CASE WHEN sender_id = $1 THEN recipient_id ELSE sender_id END",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    friends.extend(asked);
    friends.sort_unstable();
    friends.dedup();
    sqlx::query("DELETE FROM user_blocks WHERE blocker_id = $1 OR blocked_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE users SET friend_code = NULL WHERE id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    Ok(Removed {
        sessions,
        servers,
        requests,
        friends,
    })
}

/// After phase one committed: the account's sessions and sockets end, the
/// members of every server it left see it go (`k: "x"`), the queues it
/// waited in and its friends' lists reload, and the purge starts.
pub async fn finish(state: &AppState, user_id: Uuid, removed: &Removed) {
    session::disconnect(state, &removed.sessions, session::EndReason::Deleted).await;
    for &server_id in &removed.servers {
        if let Err(err) = count_leave(state, server_id).await {
            warn!(error = err.code(), %server_id, "leave after account deletion not counted");
        }
    }
    if !removed.servers.is_empty() {
        match state.db.acquire().await {
            Ok(mut conn) => {
                for &server_id in &removed.servers {
                    let left = match moderation::channel_ids(&mut conn, server_id).await {
                        Ok(channels) => {
                            moderation::after_removal_with(
                                state,
                                server_id,
                                &[user_id],
                                &channels,
                                "deleted",
                            )
                            .await
                        }
                        Err(err) => Err(err),
                    };
                    if let Err(err) = left {
                        warn!(error = err.code(), %server_id, %user_id, "removal after account deletion failed");
                    }
                }
            }
            Err(err) => {
                warn!(error = %err, %user_id, "removal after account deletion failed");
            }
        }
    }
    // Whoever answers those queues hears the smaller count (`jq`).
    for &server_id in &removed.requests {
        directory::requests::publish_queue(state, server_id).await;
    }
    for &friend in &removed.friends {
        crate::dms::publish(state, friend, UserFrame::Friends { n: None }).await;
    }
    state.gateway.announce_recheck(Recheck::User(user_id)).await;
    wake(state);
    info!(
        %user_id,
        sessions = removed.sessions.len(),
        servers = removed.servers.len(),
        "account deleted, purge queued"
    );
}

/// Counts the person as one who left. Not in [`mark_deleted`]'s transaction,
/// which holds the memberships: a kick holds the server while it waits for
/// one of them.
async fn count_leave(state: &AppState, server_id: Uuid) -> Result<(), ApiError> {
    let mut tx = membership::lock_server(&state.db, server_id, false).await?;
    stats::count(&mut tx, server_id, Tally::Leave, 1).await?;
    tx.commit().await?;
    Ok(())
}

/// Starts the purge worker once per process (see the module comment).
pub fn start(state: AppState) {
    let Some(tick) = state.workers.account_purge else {
        return;
    };
    if state.purge_worker_started.swap(true, Ordering::AcqRel) {
        return;
    }
    tokio::spawn(async move {
        while !state.db.is_closed() {
            let busy = match purge_pending(&state).await {
                Ok(purged) => {
                    state.worker_passes.finished(Worker::AccountPurge);
                    purged > 0
                }
                Err(err) => {
                    warn!(error = ?err, "account purge pass failed");
                    false
                }
            };
            // An account finished: look for the next one at once.
            if !busy {
                let wake = state.account_purge.notified();
                let _ = tokio::time::timeout(tick, wake).await;
            }
        }
    });
}

/// Tells this process's purge worker that an account was marked deleted.
pub fn wake(state: &AppState) {
    state.account_purge.notify_one();
}

/// One pass: phase one for up to [`PASS`] accounts whose grace period
/// ended, then the purge of up to [`PASS`] accounts under deletion, oldest
/// first. Returns how many were purged completely. An account another
/// process is working on is skipped; one that fails is logged and tried
/// next pass.
pub async fn purge_pending(state: &AppState) -> Result<usize, ApiError> {
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE deletion_due_at <= now() AND deleted_at IS NULL \
         ORDER BY deletion_due_at, id LIMIT $1",
    )
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    for user_id in due {
        if let Err(err) = delete_due(state, user_id).await {
            warn!(error = ?err, %user_id, "scheduled account deletion failed, will retry");
        }
    }
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM users WHERE deleted_at IS NOT NULL AND purged_at IS NULL \
         ORDER BY deleted_at, id LIMIT $1",
    )
    .bind(PASS)
    .fetch_all(&state.db)
    .await?;
    let mut purged = 0;
    for user_id in ids {
        match purge(state, user_id).await {
            Ok(true) => purged += 1,
            Ok(false) => {}
            Err(err) => warn!(error = ?err, %user_id, "account purge failed, will retry"),
        }
    }
    Ok(purged)
}

/// Phase one for an account whose grace period ended, unless a sign-in
/// restored it meanwhile (the row lock orders the two).
async fn delete_due(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    let keep: Option<bool> = sqlx::query_scalar(
        "SELECT deletion_keep_messages FROM users \
         WHERE id = $1 AND deleted_at IS NULL AND deletion_due_at <= now() FOR UPDATE",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(keep) = keep else {
        return Ok(());
    };
    let removed = mark_deleted(&mut tx, user_id, keep).await?;
    tx.commit().await?;
    finish(state, user_id, &removed).await;
    Ok(())
}

/// Removes everything of one account under deletion and leaves its
/// tombstone. `false` when another process holds it or it is purged
/// already.
pub async fn purge(state: &AppState, user_id: Uuid) -> Result<bool, ApiError> {
    // 1. Messages: all of them, or with `keep` those nobody else reads and
    // the lines that they joined.
    loop {
        let Some((mut tx, keep)) = begin(state, user_id).await? else {
            return Ok(false);
        };
        let removed = sqlx::query(
            "DELETE FROM messages WHERE id IN \
                 (SELECT id FROM messages WHERE author_id = $1 \
                    AND (NOT $3 OR sender_only OR system->>'kind' = 'member_joined') \
                  LIMIT $2)",
        )
        .bind(user_id)
        .bind(MESSAGE_BATCH)
        .bind(keep)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        if removed < MESSAGE_BATCH as u64 {
            break;
        }
    }

    let Some((mut tx, _)) = begin(state, user_id).await? else {
        return Ok(false);
    };
    let posts = crate::forums::posts::remove_empty(&mut tx, user_id, None).await?;
    tx.commit().await?;
    crate::forums::posts::announce_removed(state, &posts).await;

    // 2. DM channels nobody stays in, and message requests, one per
    // transaction.
    loop {
        let Some((mut tx, _)) = begin(state, user_id).await? else {
            return Ok(false);
        };
        let dm: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
            "SELECT c.id, p.user_id \
             FROM channel_members me JOIN channels c ON c.id = me.channel_id AND c.kind = 'dm' \
             LEFT JOIN channel_members p ON p.channel_id = c.id AND p.user_id <> $1 \
             LEFT JOIN users u ON u.id = p.user_id \
             WHERE me.user_id = $1 \
               AND (u.id IS NULL OR u.deleted_at IS NOT NULL OR c.dm_request_by IS NOT NULL) \
             LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((channel_id, peer)) = dm else {
            tx.commit().await?;
            break;
        };
        // The writers' channel lock: a message being written now commits
        // first, and its queued events go with the channel below.
        delivery::lock_channel(&mut tx, channel_id).await?;
        sqlx::query("DELETE FROM channels WHERE id = $1")
            .bind(channel_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM gateway_outbox WHERE channel_id = $1")
            .bind(channel_id)
            .execute(&mut *tx)
            .await?;
        // As for a new DM: the peer's clients reload their DM list, which
        // no longer has this one.
        if let Some(peer) = peer {
            delivery::enqueue_dm(&mut tx, peer, channel_id).await?;
        }
        tx.commit().await?;
        state.gateway.drop_channel_logs(&[channel_id]).await;
        state
            .gateway
            .announce_recheck(Recheck::Channel(channel_id))
            .await;
        delivery::wake(state);
        info!(%user_id, %channel_id, "dm of a deleted account removed");
    }
    loop {
        let Some((mut tx, _)) = begin(state, user_id).await? else {
            return Ok(false);
        };
        let group: Option<Uuid> = sqlx::query_scalar(
            "SELECT me.channel_id FROM channel_members me \
             JOIN channels c ON c.id = me.channel_id AND c.kind = 'group' \
             WHERE me.user_id = $1 LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(channel_id) = group else {
            tx.commit().await?;
            break;
        };
        let left = crate::dms::group::leave_in(state, &mut tx, channel_id, user_id, None).await?;
        tx.commit().await?;
        crate::dms::group::after_leaving(state, left).await;
        info!(%user_id, %channel_id, "deleted account left a group");
    }

    // What they drew on whiteboards (GEL-284), one board per transaction.
    // Whoever has it open reads it again.
    loop {
        let Some((mut tx, _)) = begin(state, user_id).await? else {
            return Ok(false);
        };
        let board = whiteboard::forget_author(&mut tx, user_id).await?;
        tx.commit().await?;
        let Some((server_id, revision)) = board else {
            break;
        };
        state
            .gateway
            .publish_whiteboard(server_id, revision, WhiteboardChange::Reset(true))
            .await;
    }

    // 3. Uploads not bound to a message.
    let Some((mut tx, _)) = begin(state, user_id).await? else {
        return Ok(false);
    };
    sqlx::query("DELETE FROM attachments WHERE uploader_id = $1 AND message_id IS NULL")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    // 4. Profile and feedback images, the upload ledger, every reference
    // and the row's contents.
    let Some((mut tx, keep)) = begin(state, user_id).await? else {
        return Ok(false);
    };
    // The DMs that stay. Their events need the channel lock, taken before
    // anything a writer there may wait for, in one order for all purges.
    let peers: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.user_id, me.channel_id FROM channel_members me \
         JOIN channels c ON c.id = me.channel_id AND c.kind = 'dm' \
         JOIN channel_members p ON p.channel_id = me.channel_id AND p.user_id <> me.user_id \
         WHERE me.user_id = $1 ORDER BY me.channel_id",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    for &(_, channel_id) in &peers {
        delivery::lock_channel(&mut tx, channel_id).await?;
    }
    let (email, locale, avatar_url, banner_url): (String, Locale, Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT email, locale, avatar_url, banner_url FROM users WHERE id = $1 FOR UPDATE",
        )
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
    let images = [
        (ImageKind::Avatar, avatar_url),
        (ImageKind::Banner, banner_url),
    ];
    for (kind, url) in images {
        let Some(url) = url else { continue };
        for (key, _) in kind.owned_objects(user_id, &url) {
            avatars::queue_cleanup(&mut tx, &key).await?;
        }
    }
    // Recent avatars (GEL-332); their rows go with the references below.
    for (recent, _) in avatars::recent::newest_first(&mut *tx, user_id).await? {
        for key in recent.object_keys() {
            avatars::queue_cleanup(&mut tx, &key).await?;
        }
    }
    // Feedback images and diagnostics go with the account; the entries stay.
    // Staged images under `feedback/{user}/` already have their pending
    // cleanup rows.
    sqlx::query(
        "UPDATE feedback SET image_key = NULL, image_type = NULL, image_bytes = NULL, \
             diagnostics = NULL \
         WHERE user_id = $1 AND (image_key IS NOT NULL OR diagnostics IS NOT NULL)",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    // Queued deletions of the person's uploads still carry the bytes they
    // reserved; with the ledger gone there is nothing to settle them
    // against, so they are released and the objects simply deleted.
    sqlx::query(
        "UPDATE storage_cleanup SET reserved_bytes = 0 \
         WHERE quota_uploader = $1 AND reserved_bytes > 0",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM upload_daily_usage WHERE uploader_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for reference in references(&mut tx).await? {
        let statement = match reference.purge {
            Purge::Keep => continue,
            Purge::Delete(statement) | Purge::Unlink(statement) => statement,
            Purge::Unhandled => {
                return Err(ApiError::Internal(format!(
                    "{}.{} refers to users with a rule the purge does not handle",
                    reference.table, reference.column
                )));
            }
        };
        // Built by Postgres from the catalog, identifiers quoted (`%I`).
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
    // The DMs that stay: their peers' lists reload and show a deleted user.
    for &(peer, channel_id) in &peers {
        delivery::enqueue_dm(&mut tx, peer, channel_id).await?;
    }
    let scrub: String = sqlx::query_scalar(
        "SELECT string_agg(format('%I = DEFAULT', attname), ', ' ORDER BY attnum) \
         FROM pg_attribute \
         WHERE attrelid = 'users'::regclass AND attnum > 0 AND NOT attisdropped \
           AND attname::text <> ALL($1)",
    )
    .bind(TOMBSTONE_KEEPS)
    .fetch_one(&mut *tx)
    .await?;
    // `scrub` lists column names quoted by Postgres (`%I`).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE users SET {scrub}, email = id::text, name = '', username = id::text, \
             purged_at = now() \
         WHERE id = $1"
    )))
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    if !peers.is_empty() {
        delivery::wake(state);
    }
    info!(%user_id, kept_messages = keep, kept_dms = peers.len(), "account purged");

    if let Some(mailer) = state.mail.clone() {
        mailer.clone().spawn(async move {
            let mail = Mail::AccountDeleted {
                kept_messages: keep,
            };
            match mailer.send(&email, &mail, locale).await {
                Ok(()) => info!(%user_id, kind = mail.kind(), "account mail sent"),
                Err(err) => {
                    warn!(%user_id, kind = mail.kind(), error = %err, "account mail failed")
                }
            }
        });
    }
    Ok(true)
}

/// The columns of `users` a tombstone keeps; `email`, `name` and
/// `username` get their own values, every other column its default.
const TOMBSTONE_KEEPS: &[&str] = &[
    "id",
    "created_at",
    "deleted_at",
    "purged_at",
    "email",
    "name",
    "username",
];

/// The references to `users` that stay on a tombstone, as
/// `(table, column)`: kept messages, posts and their files, the memberships of
/// kept DMs, and the owner of a server, which an account under deletion
/// never is ([`mark_deleted`]).
pub const KEPT_REFERENCES: &[(&str, &str)] = &[
    ("messages", "author_id"),
    ("posts", "author_id"),
    ("attachments", "uploader_id"),
    ("channel_members", "user_id"),
    ("servers", "owner_id"),
];

/// A foreign key to `users` and what the purge does with its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub table: String,
    pub column: String,
    pub purge: Purge,
}

/// What the purge does with the rows of a [`Reference`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purge {
    /// [`KEPT_REFERENCES`]: they stay.
    Keep,
    /// `ON DELETE CASCADE`: this statement (`$1` the account) deletes them.
    Delete(String),
    /// `ON DELETE SET NULL`: this statement sets the column `NULL`.
    Unlink(String),
    /// Any other rule: the purge fails rather than leave them behind.
    Unhandled,
}

/// Every foreign key to `users`, read from the catalog, so a table added
/// later is purged as its own `ON DELETE` rule says: the row stays, so
/// the database no longer does it.
pub async fn references(conn: &mut PgConnection) -> Result<Vec<Reference>, ApiError> {
    let rows: Vec<(String, String, String, String, String)> = sqlx::query_as(
        "SELECT c.conrelid::regclass::text, a.attname::text, c.confdeltype::text, \
                format('DELETE FROM %s WHERE %I = $1', c.conrelid::regclass, a.attname), \
                format('UPDATE %s SET %I = NULL WHERE %I = $1', \
                       c.conrelid::regclass, a.attname, a.attname) \
         FROM pg_constraint c \
         JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = c.conkey[1] \
         WHERE c.contype = 'f' AND c.confrelid = 'users'::regclass \
           AND cardinality(c.conkey) = 1 \
         ORDER BY 1, 2",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(table, column, rule, delete, unlink)| {
            let kept = KEPT_REFERENCES
                .iter()
                .any(|&(t, c)| t == table && c == column);
            let purge = match rule.as_str() {
                _ if kept => Purge::Keep,
                "c" => Purge::Delete(delete),
                "n" => Purge::Unlink(unlink),
                _ => Purge::Unhandled,
            };
            Reference {
                table,
                column,
                purge,
            }
        })
        .collect())
}

/// A transaction holding the account's purge lock, with whether its
/// messages stay, or `None` when another process holds it or the account
/// is no longer waiting for its purge.
async fn begin(
    state: &AppState,
    user_id: Uuid,
) -> Result<Option<(Transaction<'static, Postgres>, bool)>, ApiError> {
    let mut tx = state.db.begin().await?;
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtext('account-purge'), hashtext($1::text))",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    if !locked {
        return Ok(None);
    }
    let keep: Option<bool> = sqlx::query_scalar(
        "SELECT deletion_keep_messages FROM users \
         WHERE id = $1 AND deleted_at IS NOT NULL AND purged_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(keep.map(|keep| (tx, keep)))
}
