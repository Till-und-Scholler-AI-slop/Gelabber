//! One change told to many: a status in every server and DM of its owner
//! goes to Redis in few round trips, in order, each event on its own.

use crate::common;

use std::collections::HashMap;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::StreamExt;
use gelabber_api::gateway::protocol::UserFrame;
use gelabber_api::{AppState, EventDraft, EventKind};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::slow_redis::SlowRedis;

/// More than one round trip carries.
const MANY: usize = 150;

async fn through(redis: &SlowRedis, pool: PgPool) -> AppState {
    let state = common::ws_state_with(pool, &[("REDIS_URL", redis.url.clone())]);
    state
        .gateway
        .wait_ready(Duration::from_secs(5))
        .await
        .expect("Redis Pub/Sub");
    state
}

/// Everything published to Redis from now on. Other tests share the server,
/// so readers pick out their own ids.
async fn listen() -> redis::aio::PubSub {
    let client = redis::Client::open(common::redis_url()).unwrap();
    let mut heard = client.get_async_pubsub().await.unwrap();
    heard.psubscribe("gb:*").await.unwrap();
    heard
}

/// The first `count` messages on `channels`, as (channel, JSON).
async fn next_on(
    heard: &mut redis::aio::PubSub,
    channels: &[String],
    count: usize,
) -> Vec<(String, Value)> {
    let mut found = Vec::new();
    let mut messages = heard.on_message();
    let all = async {
        while found.len() < count {
            let message = messages.next().await.expect("Pub/Sub open");
            let channel = message.get_channel_name().to_owned();
            if channels.contains(&channel) {
                let raw: String = message.get_payload().unwrap();
                found.push((channel, serde_json::from_str(&raw).unwrap()));
            }
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(20), all).await;
    assert!(waited.is_ok(), "only {} of {count} arrived", found.len());
    found
}

fn draft(server_id: Uuid, step: usize) -> EventDraft {
    EventDraft {
        kind: EventKind::E,
        server_id,
        channel_id: None,
        entity_id: Some(Uuid::new_v4()),
        delta: Some(json!({ "step": step })),
    }
}

fn on(server_id: Uuid) -> String {
    format!("gb:s:{server_id}")
}

/// Someone in `servers` servers with `peers` DMs.
async fn someone_with(state: &AppState, name: &str, servers: i32, peers: i32) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let email = format!("{name}@example.com");
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id: Uuid = client.user_id().parse().unwrap();
    sqlx::query(
        "WITH s AS (INSERT INTO servers (name, owner_id) \
             SELECT 'Server ' || n, $1 FROM generate_series(1, $2) n RETURNING id) \
         INSERT INTO server_members (server_id, user_id) SELECT id, $1 FROM s",
    )
    .bind(id)
    .bind(servers)
    .execute(&state.db)
    .await
    .unwrap();
    for n in 0..peers {
        sqlx::query(
            "WITH u AS (INSERT INTO users (email, name, password_hash, username) \
                 VALUES ($2 || '@example.com', $2, 'x', $2) RETURNING id), \
             c AS (INSERT INTO channels (name, kind) VALUES ('', 'group') RETURNING id) \
             INSERT INTO channel_members (channel_id, user_id) \
             SELECT c.id, who FROM c, u, unnest(ARRAY[$1, u.id]) who",
        )
        .bind(id)
        .bind(format!("{name}{n}"))
        .execute(&state.db)
        .await
        .unwrap();
    }
    client
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_status_in_many_servers_and_dms_takes_no_more_round_trips(pool: PgPool) {
    let redis = SlowRedis::start().await;
    let state = through(&redis, pool).await;
    let mut few = someone_with(&state, "few", 1, 1).await;
    let mut many = someone_with(&state, "many", 20, 20).await;
    let mut trips = Vec::new();
    for client in [&mut few, &mut many] {
        let before = redis.round_trips();
        let res = client
            .send(
                Method::PATCH,
                "/api/me",
                Some(json!({ "status_text": "da" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        trips.push(redis.round_trips() - before);
    }
    // A pipeline may arrive in two parts, the first answered already.
    assert!(trips[1] <= trips[0] + 2, "round trips {trips:?}");
}

#[sqlx::test(migrations = false)]
async fn one_change_arrives_in_the_order_it_was_told(pool: PgPool) {
    let state = common::ws_state(pool);
    let servers = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let users: Vec<Uuid> = (0..MANY).map(|_| Uuid::new_v4()).collect();
    let mut heard = listen().await;

    let drafts = (0..MANY).map(|n| draft(servers[n % 3], n)).collect();
    assert!(state.gateway.publish_all(drafts).await.is_empty());
    let frame = UserFrame::Rail;
    let frames = users.iter().map(|user| (*user, &frame));
    assert!(state.gateway.publish_users(frames).await.is_empty());

    let to_users: Vec<String> = users.iter().map(|user| format!("gb:u:{user}")).collect();
    let channels: Vec<String> = servers
        .into_iter()
        .map(on)
        .chain(to_users.clone())
        .collect();
    let got = next_on(&mut heard, &channels, 2 * MANY).await;
    let mut seq = HashMap::new();
    for (n, (channel, event)) in got[..MANY].iter().enumerate() {
        assert_eq!(*channel, on(servers[n % 3]));
        assert_eq!(event["d"]["step"], n, "{event}");
        let last = seq.entry(channel.clone()).or_insert(0);
        *last += 1;
        assert_eq!(event["n"], *last, "{event}");
    }
    let order: Vec<&String> = got[MANY..].iter().map(|(channel, _)| channel).collect();
    assert_eq!(order, to_users.iter().collect::<Vec<_>>());
}

#[sqlx::test(migrations = false)]
async fn an_event_redis_refuses_does_not_take_the_others_with_it(pool: PgPool) {
    let state = common::ws_state(pool);
    let [first, refused, last] = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let mut raw = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let _: () = redis::cmd("LPUSH")
        .arg(format!("gb:n:s:{refused}"))
        .arg("not a number")
        .query_async(&mut raw)
        .await
        .unwrap();
    let mut heard = listen().await;

    let drafts = [first, refused, last].map(|server| draft(server, 0));
    let failed = state.gateway.publish_all(drafts.into()).await;
    let failed: Vec<Uuid> = failed.into_iter().map(|(server, _)| server).collect();
    assert_eq!(failed, [refused]);
    let got = next_on(&mut heard, &[on(first), on(refused), on(last)], 2).await;
    assert_eq!([&got[0].0, &got[1].0], [&on(first), &on(last)]);
}

/// The connection ends with the first round trip under way. When the next one
/// ends too, that costs the one event it was for, not everything under way.
#[sqlx::test(migrations = false)]
async fn a_lost_connection_costs_no_more_than_the_event_it_was_for(pool: PgPool) {
    let redis = SlowRedis::start().await;
    let state = through(&redis, pool).await;
    for cuts in [1, 2] {
        let server = Uuid::new_v4();
        let mut heard = listen().await;
        // Opens the connection that is cut.
        let opening = state.gateway.publish_all(vec![draft(server, 0)]).await;
        assert!(opening.is_empty(), "{opening:?}");

        redis.delay(Duration::from_millis(100));
        let drafts = (1..MANY).map(|n| draft(server, n)).collect();
        let publishing = state.gateway.publish_all(drafts);
        let cutting = async {
            for _ in 0..cuts {
                let before = redis.round_trips();
                while redis.round_trips() == before {
                    tokio::task::yield_now().await;
                }
                redis.cut();
            }
            redis.delay(Duration::ZERO);
        };
        let (failed, ()) = tokio::join!(publishing, cutting);
        assert!(failed.len() < cuts, "{cuts} cuts: {failed:?}");

        let got = next_on(&mut heard, &[on(server)], MANY - failed.len()).await;
        let steps: Vec<u64> = got
            .iter()
            .map(|(_, event)| event["d"]["step"].as_u64().unwrap())
            .collect();
        assert!(steps.is_sorted_by(|a, b| a < b), "{cuts} cuts: {steps:?}");
    }
}
