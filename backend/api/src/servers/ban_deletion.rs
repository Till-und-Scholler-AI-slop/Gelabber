//! The deletion of a banned person's messages (GEL-118, GEL-879). The ban's
//! transaction stores what to delete. A task of its own then deletes it, so
//! the moderator's request may end early, and the worker finishes what a
//! restart or an error left behind.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use sqlx::{FromRow, PgConnection};
use tokio::task::JoinHandle;
use tracing::warn;
use uuid::Uuid;

use crate::error::ApiError;
use crate::messages;
use crate::state::{AppState, Worker};

/// How often the worker looks for deletions left behind.
pub(crate) const TICK: Duration = Duration::from_secs(30);

/// How long a ban's answer waits for its deletion
/// (`AppState::ban_deletion_wait`): well under the 10 s after which the web
/// client gives a request up.
pub(crate) const ANSWER_WAIT: Duration = Duration::from_secs(5);

/// One person's messages in one server to delete.
#[derive(Debug, FromRow)]
pub(super) struct Deletion {
    id: Uuid,
    server_id: Uuid,
    user_id: Uuid,
    written_from: DateTime<Utc>,
    written_to: DateTime<Utc>,
}

/// Stores the deletion of what `targets`, banned in this transaction, wrote
/// from `window` before their ban until now. The caller holds the server
/// lock, so nothing of theirs is still being written.
pub(super) async fn store(
    tx: &mut PgConnection,
    server_id: Uuid,
    targets: &[Uuid],
    window: TimeDelta,
) -> Result<Vec<Deletion>, ApiError> {
    Ok(sqlx::query_as(
        "INSERT INTO ban_deletions (server_id, user_id, written_from, written_to) \
         SELECT server_id, user_id, banned_at - $3, clock_timestamp() \
         FROM server_bans WHERE server_id = $1 AND user_id = ANY($2) \
         RETURNING id, server_id, user_id, written_from, written_to",
    )
    .bind(server_id)
    .bind(targets)
    .bind(window)
    .fetch_all(tx)
    .await?)
}

/// Runs stored `deletions` in a task that outlives the request.
pub(super) fn spawn(state: &AppState, deletions: Vec<Deletion>) -> JoinHandle<()> {
    let state = state.clone();
    tokio::spawn(async move { run(&state, deletions).await })
}

/// One that fails is logged and stays stored for the worker's next pass.
async fn run(state: &AppState, deletions: Vec<Deletion>) {
    for deletion in deletions {
        if let Err(err) = finish(state, &deletion).await {
            warn!(
                error = ?err,
                server_id = %deletion.server_id,
                user_id = %deletion.user_id,
                "deleting a banned member's messages failed, will retry"
            );
        }
    }
}

/// Two at once do no harm: the channel lock orders them, and each message is
/// deleted and announced by one.
async fn finish(state: &AppState, deletion: &Deletion) -> Result<(), ApiError> {
    messages::delete_written_in_server(
        state,
        deletion.server_id,
        deletion.user_id,
        deletion.written_from,
        deletion.written_to,
    )
    .await?;
    sqlx::query("DELETE FROM ban_deletions WHERE id = $1")
        .bind(deletion.id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Starts the worker once per process.
pub fn start(state: AppState) {
    let Some(every) = state.workers.ban_deletions else {
        return;
    };
    if state
        .ban_deletion_worker_started
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            if state.db.is_closed() {
                break;
            }
            match left_behind(&state).await {
                Ok(deletions) => {
                    run(&state, deletions).await;
                    state.worker_passes.finished(Worker::BanDeletions);
                }
                Err(err) => warn!(error = ?err, "ban deletion pass failed"),
            }
        }
    });
}

/// The stored deletions older than a minute: younger ones are most likely
/// still running in the task of their ban.
async fn left_behind(state: &AppState) -> Result<Vec<Deletion>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, server_id, user_id, written_from, written_to FROM ban_deletions \
         WHERE written_to < now() - interval '1 minute' ORDER BY written_to",
    )
    .fetch_all(&state.db)
    .await?)
}
