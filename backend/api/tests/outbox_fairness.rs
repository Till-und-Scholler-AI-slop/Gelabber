//! A fixed candidate window must not starve later channels.
use crate::common;
use gelabber_api::gateway::{EventDraft, EventKind, Topic, delivery};
use sqlx::PgPool;
use uuid::Uuid;

async fn insert(pool: &PgPool, count: usize) -> Vec<Uuid> {
    let mut channels = Vec::new();
    let mut tx = pool.begin().await.unwrap();
    for _ in 0..count {
        let channel = Uuid::new_v4();
        channels.push(channel);
        delivery::lock_channel(&mut tx, channel).await.unwrap();
        let id = delivery::revision(&mut tx).await.unwrap();
        delivery::enqueue(
            &mut tx,
            id,
            EventDraft {
                kind: EventKind::C,
                server_id: Uuid::new_v4(),
                channel_id: Some(channel),
                entity_id: None,
                delta: None,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    channels
}

/// `count` rows of one channel, committed together; their revisions.
async fn backlog(pool: &PgPool, channel: Uuid, count: usize) -> Vec<i64> {
    let mut tx = pool.begin().await.unwrap();
    delivery::lock_channel(&mut tx, channel).await.unwrap();
    let mut ids = Vec::new();
    for _ in 0..count {
        let id = delivery::revision(&mut tx).await.unwrap();
        let draft = EventDraft {
            kind: EventKind::C,
            server_id: channel,
            channel_id: Some(channel),
            entity_id: None,
            delta: None,
        };
        delivery::enqueue(&mut tx, id, draft).await.unwrap();
        ids.push(id);
    }
    tx.commit().await.unwrap();
    ids
}

/// Holds these rows as another instance does while it delivers them.
async fn deliver_elsewhere(
    pool: &PgPool,
    ids: &[i64],
) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut other = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM gateway_outbox WHERE id=ANY($1) FOR UPDATE")
        .bind(ids)
        .execute(&mut *other)
        .await
        .unwrap();
    other
}

async fn waiting(pool: &PgPool, channel: Uuid) -> Vec<i64> {
    sqlx::query_scalar("SELECT id FROM gateway_outbox WHERE channel_id=$1 ORDER BY id")
        .bind(channel)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// The channel's published revisions, oldest first (the last 8), and how many
/// were ever published. Redis drops a revision below the newest one, so a
/// count that matches the rows says that none was overtaken, lost or doubled.
async fn published(state: &gelabber_api::AppState, channel: Uuid) -> (Vec<i64>, u64) {
    let topic = Topic::Channel(channel);
    let log = state.gateway.load_log(topic).await.unwrap();
    let revisions = log.iter().rev().map(|event| event.r.unwrap()).collect();
    (revisions, state.gateway.current_seq(topic).await.unwrap())
}

async fn retry_now(pool: &PgPool) {
    sqlx::query("UPDATE gateway_outbox SET next_attempt=now()")
        .execute(pool)
        .await
        .unwrap();
}

/// While people post fast there is always a writer with the channel's lock.
/// What was committed before it goes out all the same.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn committed_rows_go_out_while_a_writer_holds_the_channel(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let channel = Uuid::new_v4();
    let ids = backlog(&pool, channel, 3).await;
    let mut writer = pool.begin().await.unwrap();
    delivery::lock_channel(&mut writer, channel).await.unwrap();
    let last = delivery::revision(&mut writer).await.unwrap();
    let draft = EventDraft {
        kind: EventKind::C,
        server_id: channel,
        channel_id: Some(channel),
        entity_id: None,
        delta: None,
    };
    delivery::enqueue(&mut writer, last, draft).await.unwrap();
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 3);
    assert_eq!(published(&state, channel).await, (ids.clone(), 3));
    writer.commit().await.unwrap();
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 1);
    let all = [ids, vec![last]].concat();
    assert_eq!(published(&state, channel).await, (all, 4));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_long_backlog_does_not_hold_back_another_channel(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let (hot, other) = (Uuid::new_v4(), Uuid::new_v4());
    backlog(&pool, hot, 200).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 32);
    // It comes after every row of the backlog.
    backlog(&pool, other, 1).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 32);
    assert_eq!(waiting(&pool, other).await, [0i64; 0]);
    assert_eq!(waiting(&pool, hot).await.len(), 200 - 63);
}

/// The third of five rows cannot be published: the two before it are done,
/// the two behind it wait for it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_failed_row_is_neither_lost_nor_overtaken(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let (channel, user) = (Uuid::new_v4(), Uuid::new_v4());
    let ids = backlog(&pool, channel, 5).await;
    sqlx::query("UPDATE gateway_outbox SET target_user=$2, kind='dm' WHERE id=$1")
        .bind(ids[2])
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let key = format!("gb:dm:delivered:{user}:{channel}");
    redis::cmd("LPUSH")
        .arg(&key)
        .arg("not a revision")
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    assert!(delivery::deliver_pending(&state).await.is_err());
    assert_eq!(waiting(&pool, channel).await, ids[2..]);
    assert_eq!(published(&state, channel).await, (ids[..2].to_vec(), 2));
    // Before its next attempt is due, nothing passes it.
    sqlx::query("UPDATE gateway_outbox SET next_attempt=now()+interval '1 hour' WHERE id=$1")
        .bind(ids[2])
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 0);

    redis::cmd("DEL")
        .arg(&key)
        .query_async::<()>(&mut redis)
        .await
        .unwrap();
    retry_now(&pool).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 3);
    assert_eq!(waiting(&pool, channel).await, [0i64; 0]);
    let messages = vec![ids[0], ids[1], ids[3], ids[4]];
    assert_eq!(published(&state, channel).await, (messages, 4));
}

/// As when the process ends between the publications and the commit: the rows
/// stay, and the next delivery repeats none of them to the clients.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_delivery_cut_off_before_its_commit_is_repeated_without_doubles(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let channel = Uuid::new_v4();
    let mut ids = backlog(&pool, channel, 5).await;
    sqlx::raw_sql(
        "CREATE FUNCTION cut_off() RETURNS trigger LANGUAGE plpgsql AS \
           $$ BEGIN RAISE EXCEPTION 'cut off'; END $$; \
         CREATE TRIGGER cut_off BEFORE DELETE ON gateway_outbox EXECUTE FUNCTION cut_off()",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(delivery::deliver_pending(&state).await.is_err());
    assert_eq!(waiting(&pool, channel).await, ids);
    assert!(published(&state, channel).await.1 > 0);
    sqlx::raw_sql("DROP TRIGGER cut_off ON gateway_outbox")
        .execute(&pool)
        .await
        .unwrap();
    ids.extend(backlog(&pool, channel, 1).await);
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 6);
    assert_eq!(waiting(&pool, channel).await, [0i64; 0]);
    assert_eq!(published(&state, channel).await, (ids, 6));
}

/// Rows another transaction holds are skipped, at the head and further back,
/// and nothing behind them goes first.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn rows_held_elsewhere_are_not_overtaken(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let channel = Uuid::new_v4();
    let ids = backlog(&pool, channel, 4).await;
    let head = deliver_elsewhere(&pool, &ids[..1]).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 0);
    head.rollback().await.unwrap();
    let middle = deliver_elsewhere(&pool, &ids[2..3]).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 2);
    assert_eq!(published(&state, channel).await, (ids[..2].to_vec(), 2));
    middle.rollback().await.unwrap();
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 2);
    assert_eq!(published(&state, channel).await, (ids, 4));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn instances_side_by_side_deliver_each_row_once_and_in_order(pool: PgPool) {
    let channel = Uuid::new_v4();
    let ids = backlog(&pool, channel, 150).await;
    let instances = [(); 3].map(|()| common::ws_state(pool.clone()));
    let deliver = |state: gelabber_api::AppState| {
        let pool = pool.clone();
        async move {
            let mut delivered = 0;
            while !waiting(&pool, channel).await.is_empty() {
                delivered += delivery::deliver_pending(&state).await.unwrap();
            }
            delivered
        }
    };
    let [a, b, c] = instances.clone().map(deliver);
    let (a, b, c) = tokio::join!(a, b, c);
    assert_eq!(a + b + c, 150);
    let last = ids[142..].to_vec();
    assert_eq!(published(&instances[0], channel).await, (last, 150));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn finite_scan_pass_revisits_old_heads_despite_continuous_new_channels(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let channels = insert(&pool, 65).await;
    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM gateway_outbox WHERE channel_id=ANY($1)")
            .bind(&channels[..64])
            .fetch_all(&pool)
            .await
            .unwrap();
    let busy = deliver_elsewhere(&pool, &ids).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 0);
    insert(&pool, 32).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 0);
    insert(&pool, 32).await;
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 1);
    // After reaching the captured pass ceiling, growing tails must not keep
    // the cursor away from the now-unlocked original heads indefinitely.
    busy.commit().await.unwrap();
    for _ in 0..8 {
        insert(&pool, 32).await;
        assert!(delivery::deliver_pending(&state).await.unwrap() <= 32);
    }
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id=ANY($1)")
            .bind(&channels[..64])
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn one_channel_can_deliver_a_full_batch_in_revision_order(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let channel = Uuid::new_v4();
    let server = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    delivery::lock_channel(&mut tx, channel).await.unwrap();
    for _ in 0..32 {
        let id = delivery::revision(&mut tx).await.unwrap();
        delivery::enqueue(
            &mut tx,
            id,
            EventDraft {
                kind: EventKind::C,
                server_id: server,
                channel_id: Some(channel),
                entity_id: None,
                delta: None,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(delivery::deliver_pending(&state).await.unwrap(), 32);
    let mut redis = state
        .redis
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let key = format!("gb:l:c:{channel}");
    let events: Vec<String> = redis::cmd("LRANGE")
        .arg(key)
        .arg(0)
        .arg(-1)
        .query_async(&mut redis)
        .await
        .unwrap();
    let revisions: Vec<i64> = events
        .iter()
        .map(|raw| {
            serde_json::from_str::<serde_json::Value>(raw).unwrap()["r"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert_eq!(revisions.len(), 8);
    // Redis replay is newest-first, so revisions strictly descend.
    assert!(revisions.windows(2).all(|pair| pair[0] > pair[1]));
}

/// Write handlers no longer run a delivery pass before their response; they
/// wake the worker instead (#294). The worker's poll is an hour here, so a
/// row is only delivered in time if the wake reached the worker.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_wake_delivers_without_waiting_for_the_poll(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.workers.delivery = Some(std::time::Duration::from_secs(3600));
    state.gateway.ensure_delivery(state.clone());
    for _ in 0..10 {
        let channel = insert(&pool, 1).await[0];
        delivery::wake(&state);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let left: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id=$1")
                        .bind(channel)
                        .fetch_one(&pool)
                        .await
                        .unwrap();
                if left == 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the woken worker delivers the row");
    }
}

async fn queue(tx: &mut sqlx::PgConnection, channel: Uuid, revision: i64) {
    let draft = EventDraft {
        kind: EventKind::C,
        server_id: channel,
        channel_id: Some(channel),
        entity_id: None,
        delta: None,
    };
    delivery::enqueue(tx, revision, draft).await.unwrap();
}

/// The relay takes no lock against writers, so a writer without the channel's
/// lock would make readers miss messages. It fails here, not at a user's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
#[should_panic(expected = "take delivery::lock_channel before")]
async fn a_writer_without_the_channel_lock_is_caught(pool: PgPool) {
    let channel = Uuid::new_v4();
    // An earlier transaction of the same connection held it.
    let mut db = pool.acquire().await.unwrap();
    let mut earlier = sqlx::Connection::begin(&mut *db).await.unwrap();
    delivery::lock_channel(&mut earlier, channel).await.unwrap();
    earlier.commit().await.unwrap();
    let mut tx = sqlx::Connection::begin(&mut *db).await.unwrap();
    delivery::lock_channel(&mut tx, Uuid::new_v4())
        .await
        .unwrap();
    let id = delivery::revision(&mut tx).await.unwrap();
    queue(&mut tx, channel, id).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
#[should_panic(expected = "take delivery::lock_channel before")]
async fn a_revision_drawn_before_the_channel_lock_is_caught(pool: PgPool) {
    let channel = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    let id = delivery::revision(&mut tx).await.unwrap();
    delivery::lock_channel(&mut tx, channel).await.unwrap();
    queue(&mut tx, channel, id).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
#[should_panic(expected = "take delivery::lock_channel before")]
async fn a_list_event_without_the_channel_lock_is_caught(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    delivery::enqueue_dm(&mut tx, Uuid::new_v4(), Uuid::new_v4())
        .await
        .unwrap();
}
