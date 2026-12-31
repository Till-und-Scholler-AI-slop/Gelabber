//! Transactional message/discovery outbox, serialized per channel.
//!
//! HTTP success means the database committed: a Redis failure keeps the
//! outbox row for the next poll and never reverts the write. A DM or group
//! discovery event carries no profile or message; the client fetches those
//! over REST.
use super::{EventDraft, EventKind, Gateway};
use crate::{AppState, Worker, error::ApiError};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::Duration;
use uuid::Uuid;

/// How often the delivery worker looks for rows between wakes: a write
/// wakes it, so this only catches a wake that was lost.
pub(crate) const POLL: Duration = Duration::from_millis(200);

/// Writers take this before modifying messages, and hold it until they commit.
/// IDs allocated while held therefore follow committed channel write order, and
/// every row delivery can see precedes the ones still being written. So
/// delivery needs no lock against writers, only against other deliveries.
/// Debug builds check it when a row is queued ([`assert_writer`]).
pub async fn lock_channel(db: &mut PgConnection, channel: Uuid) -> Result<(), ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 507))")
        .bind(channel.to_string())
        .execute(&mut *db)
        .await?;
    only_writer(db, channel).await
}

/// Says that until this transaction ends nobody else can queue an event for
/// `channel`: it holds the channel's lock, or has just created the channel.
/// Debug builds note the newest revision at that moment, in a setting that
/// ends with the transaction as the lock does; release builds do nothing.
pub(crate) async fn only_writer(db: &mut PgConnection, channel: Uuid) -> Result<(), ApiError> {
    if cfg!(debug_assertions) {
        sqlx::query(
            "SELECT set_config($1, COALESCE(NULLIF(current_setting($1, true), ''), \
               (last_value - (NOT is_called)::int)::text), true) FROM gateway_revision_seq",
        )
        .bind(writer_note(channel))
        .execute(db)
        .await?;
    }
    Ok(())
}

fn writer_note(channel: Uuid) -> String {
    format!("gelabber.writer_{}", channel.simple())
}

/// In debug builds, and so in every test: fails the writer that queues
/// `revision` without the channel's lock, or drew it before it had the lock.
/// Readers would lose such an event or see it out of order.
async fn assert_writer(
    db: &mut PgConnection,
    channel: Uuid,
    revision: i64,
) -> Result<(), ApiError> {
    if cfg!(debug_assertions) {
        let before: Option<i64> =
            sqlx::query_scalar("SELECT NULLIF(current_setting($1, true), '')::bigint")
                .bind(writer_note(channel))
                .fetch_one(db)
                .await?;
        assert!(
            before.is_some_and(|before| before < revision),
            "take delivery::lock_channel before you draw the revision and queue the event"
        );
    }
    Ok(())
}
pub async fn revision(db: &mut PgConnection) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar("SELECT nextval('gateway_revision_seq')")
        .fetch_one(db)
        .await?)
}
pub async fn enqueue(db: &mut PgConnection, id: i64, draft: EventDraft) -> Result<(), ApiError> {
    let channel = draft
        .channel_id
        .ok_or_else(|| ApiError::Internal("message outbox requires channel".into()))?;
    assert_writer(db, channel, id).await?;
    sqlx::query("INSERT INTO gateway_outbox (id, channel_id, server_id, kind, entity_id, delta) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(id).bind(channel).bind(draft.server_id).bind(draft.kind.as_str()).bind(draft.entity_id).bind(draft.delta).execute(db).await?;
    Ok(())
}
pub async fn enqueue_dm(db: &mut PgConnection, user: Uuid, channel: Uuid) -> Result<(), ApiError> {
    enqueue_discovery(db, user, channel, "dm").await
}
/// The `group` frame for `user` about group `channel` (GEL-311).
pub async fn enqueue_group(
    db: &mut PgConnection,
    user: Uuid,
    channel: Uuid,
) -> Result<(), ApiError> {
    enqueue_discovery(db, user, channel, "group").await
}
async fn enqueue_discovery(
    db: &mut PgConnection,
    user: Uuid,
    channel: Uuid,
    op: &'static str,
) -> Result<(), ApiError> {
    let id = revision(db).await?;
    assert_writer(db, channel, id).await?;
    sqlx::query("INSERT INTO gateway_outbox (id, channel_id, server_id, target_user, kind) VALUES ($1,$2,$2,$3,$4)")
        .bind(id).bind(channel).bind(user).bind(op).execute(db).await?;
    Ok(())
}
#[derive(FromRow)]
struct Pending {
    /// Place among all waiting rows of the channel, from 1.
    place: i64,
    id: i64,
    channel_id: Uuid,
    server_id: Uuid,
    target_user: Option<Uuid>,
    kind: String,
    entity_id: Option<Uuid>,
    delta: Option<Value>,
}

/// The channels a round has yet to visit. A round visits every channel with
/// waiting rows once, so neither a long backlog nor channels another instance
/// is delivering keep the others waiting.
#[derive(Default)]
pub(super) struct ScanCursor {
    waiting: VecDeque<Uuid>,
}

/// Up to `limit` channels of the current round, or of a new one if that is
/// over and `new_round` allows it.
async fn next_channels(
    state: &AppState,
    limit: usize,
    new_round: bool,
) -> Result<Vec<Uuid>, ApiError> {
    // Hold only the scan cursor across DB selection, never across row locks
    // or Redis I/O. The worker and any direct caller share the same cursor.
    let mut scan = state.connections.inner.delivery_scan.lock().await;
    if scan.waiting.is_empty() && new_round {
        let channels: Vec<Uuid> = sqlx::query_scalar(
            "SELECT o.channel_id FROM gateway_outbox o WHERE o.next_attempt<=now() AND NOT EXISTS \
               (SELECT 1 FROM gateway_outbox earlier WHERE earlier.channel_id=o.channel_id AND earlier.id<o.id) \
             ORDER BY o.id",
        )
        .fetch_all(&state.db)
        .await?;
        scan.waiting = channels.into();
    }
    let count = limit.min(scan.waiting.len());
    Ok(scan.waiting.drain(..count).collect())
}

/// Tell this instance's delivery worker that a committed write left outbox
/// rows. The worker publishes them right away, so write handlers no longer
/// run a delivery pass before their response (#294). A wake that arrives
/// during a pass is kept and starts another pass right after it.
pub fn wake(state: &AppState) {
    state.connections.inner.delivery_wake.notify_one();
}

/// Channels and publications of one pass at most.
const BATCH: usize = 32;

/// At most [`BATCH`] channels and publications per invocation. The channels at
/// hand share what is left of it, so a backlog drains many rows at a time when
/// it is alone and yields when it is not.
pub async fn deliver_pending(state: &AppState) -> Result<usize, ApiError> {
    let mut delivered = 0;
    let mut spent = 0;
    let mut progress = true;
    while spent < BATCH {
        let channels = next_channels(state, BATCH - spent, progress).await?;
        if channels.is_empty() {
            break;
        }
        let share = (BATCH - spent) / channels.len();
        progress = false;
        for channel in channels {
            let sent = deliver_channel(state, channel, share).await?;
            progress |= sent > 0;
            delivered += sent;
            spent += sent.max(1);
        }
    }
    Ok(delivered)
}

/// Publishes the first rows of `channel`, at most `limit`, in revision order,
/// and deletes them in the same transaction. If that ends early, the rows stay
/// and Redis drops the revisions it already has. Returns how many were sent.
async fn deliver_channel(state: &AppState, channel: Uuid, limit: usize) -> Result<usize, ApiError> {
    let mut tx = state.db.begin().await?;
    // The row locks keep other instances out. SKIP LOCKED can leave a gap,
    // also at the head; `place` shows it, and nothing behind it may go first.
    let rows: Vec<Pending> = sqlx::query_as(
        "WITH first AS MATERIALIZED (SELECT id, row_number() OVER (ORDER BY id) AS place FROM \
           (SELECT id FROM gateway_outbox WHERE channel_id=$1 ORDER BY id LIMIT $2) ids) \
         SELECT first.place,o.id,o.channel_id,o.server_id,o.target_user,o.kind,o.entity_id,o.delta \
         FROM first JOIN gateway_outbox o ON o.id=first.id WHERE o.next_attempt<=now() \
         ORDER BY first.place FOR UPDATE OF o SKIP LOCKED",
    )
    .bind(channel)
    .bind(limit as i64)
    .fetch_all(&mut *tx)
    .await?;
    let mut sent = Vec::with_capacity(rows.len());
    let mut failure = None;
    for (place, row) in (1..).zip(rows) {
        if row.place != place {
            break;
        }
        let id = row.id;
        if let Err(err) = publish(state, row).await {
            sqlx::query(
                "UPDATE gateway_outbox SET next_attempt=now()+interval '1 second' WHERE id=$1",
            )
            .bind(id)
            .execute(&mut *tx)
            .await?;
            failure = Some(err);
            break;
        }
        sent.push(id);
    }
    if !sent.is_empty() {
        sqlx::query("DELETE FROM gateway_outbox WHERE id=ANY($1)")
            .bind(&sent)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    failure.map_or(Ok(sent.len()), Err)
}

async fn publish(state: &AppState, row: Pending) -> Result<(), ApiError> {
    if let Some(user) = row.target_user {
        return state
            .gateway
            .publish_discovery(user, row.channel_id, row.id, &row.kind)
            .await;
    }
    let kind = match row.kind.as_str() {
        "c" => EventKind::C,
        "e" => EventKind::E,
        "d" => EventKind::D,
        _ => return Err(ApiError::Internal("invalid outbox kind".into())),
    };
    let draft = EventDraft {
        kind,
        server_id: row.server_id,
        channel_id: Some(row.channel_id),
        entity_id: row.entity_id,
        delta: row.delta,
    };
    state.events.publish_revision(draft, Some(row.id)).await?;
    Ok(())
}
impl Gateway {
    pub fn ensure_delivery(&self, state: AppState) {
        let Some(poll) = state.workers.delivery else {
            return;
        };
        if self
            .connections
            .inner
            .delivery_started
            .swap(true, Ordering::SeqCst)
        {
            return;
        }
        tokio::spawn(async move {
            while !state.db.is_closed() {
                let full = match deliver_pending(&state).await {
                    Ok(delivered) => {
                        state.worker_passes.finished(Worker::Delivery);
                        delivered == BATCH
                    }
                    Err(err) => {
                        tracing::debug!(error = err.code(), "outbox delivery will retry");
                        false
                    }
                };
                // A full batch may have left more behind: go again at once.
                // Otherwise wait for the next write's wake, or the poll.
                if !full {
                    let wake = state.connections.inner.delivery_wake.notified();
                    let _ = tokio::time::timeout(poll, wake).await;
                }
            }
        });
    }
    /// `op` is the outbox row's kind: `dm` or `group`.
    async fn publish_discovery(
        &self,
        user: Uuid,
        channel: Uuid,
        revision: i64,
        op: &str,
    ) -> Result<(), ApiError> {
        let payload = serde_json::json!({"op":op,"c":channel}).to_string();
        self.with_redis(|mut conn| {
            let payload = payload.clone();
            async move {
            redis::Script::new("local last=tonumber(redis.call('GET',KEYS[2]) or '0'); if last >= tonumber(ARGV[1]) then return 0 end; redis.call('PUBLISH',KEYS[1],ARGV[2]); redis.call('SET',KEYS[2],ARGV[1]); return 1")
                .key(format!("gb:dm:{user}")).key(format!("gb:dm:delivered:{user}:{channel}")).arg(revision).arg(payload).invoke_async::<i32>(&mut conn).await
            }
        }).await.map_err(super::hub::redis_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[sqlx::test(migrator = "crate::migrations::MIGRATOR")]
    async fn busy_channel_does_not_starve_another_channels_outbox(pool: sqlx::PgPool) {
        let config = crate::Config::from_source(|key| match key {
            "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
            "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".into()),
            "REDIS_URL" => Some(std::env::var("REDIS_URL").unwrap()),
            _ => None,
        })
        .unwrap();
        let state = AppState::with_pool(&config, pool.clone()).unwrap();
        let (hot, other, s) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut tx = pool.begin().await.unwrap();
        for c in [hot, other] {
            lock_channel(&mut tx, c).await.unwrap();
            let id = revision(&mut tx).await.unwrap();
            enqueue(
                &mut tx,
                id,
                EventDraft {
                    kind: EventKind::C,
                    server_id: s,
                    channel_id: Some(c),
                    entity_id: None,
                    delta: None,
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        let mut busy = pool.begin().await.unwrap();
        // As another instance does while it delivers the row.
        sqlx::query("SELECT id FROM gateway_outbox WHERE channel_id=$1 FOR UPDATE")
            .bind(hot)
            .execute(&mut *busy)
            .await
            .unwrap();
        assert_eq!(deliver_pending(&state).await.unwrap(), 1);
        let remaining: Vec<Uuid> = sqlx::query_scalar("SELECT channel_id FROM gateway_outbox")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(remaining, vec![hot]);
        busy.commit().await.unwrap();
        assert_eq!(deliver_pending(&state).await.unwrap(), 1);
    }
}
