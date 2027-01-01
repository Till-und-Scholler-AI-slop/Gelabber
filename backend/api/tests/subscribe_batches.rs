//! Subscribes of one server that wait together share one access check
//! (GEL-999). Each still gets its own answer, and access taken away meanwhile
//! counts for all that are not answered yet.

use axum::http::Method;
use gelabber_api::{AppState, EventKind, publish_channel};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::ws::{self, Ws, connect, send, subscribe, until, until_skipping};
use crate::common::{
    self, Client, World, create_server, give_role, join, new_channel, ok, set_roles, world,
};

fn id(raw: &str) -> Uuid {
    raw.parse().unwrap()
}

async fn limit(owner: &mut Client, channel: &str, roles: Value) {
    let path = format!("/api/channels/{channel}");
    let body = json!({ "limited": true, "role_ids": roles, "member_ids": [] });
    ok(owner, Method::PATCH, &path, Some(body)).await;
}

/// Holds `server`'s row, as a change of its members does.
async fn hold(pool: &PgPool, server: &str) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(id(server))
        .execute(&mut *held)
        .await
        .unwrap();
    held
}

/// Sends a subscribe of the server's topic, which waits for the row that
/// [`hold`] holds, and then one per channel, which wait behind it.
async fn wait_in_line(pool: &PgPool, ws: &mut Ws, server: &str, channels: &[String]) {
    send(ws, json!({ "op": "s", "s": server })).await;
    common::lock_waiters(pool, 1, || false).await;
    for channel in channels {
        send(ws, json!({ "op": "s", "s": server, "c": channel })).await;
    }
}

fn answers(frame: &Value) -> bool {
    frame["op"] == "ok" || (frame["op"] == "err" && frame.get("c").is_some())
}

/// The answer to each of the `channels`, in the order they came, with every
/// frame up to the last.
async fn answers_to(ws: &mut Ws, channels: usize) -> (Vec<Value>, Vec<Value>) {
    let (mut answered, mut frames) = (Vec::new(), Vec::new());
    while answered.len() < channels {
        let (answer, before) = until_skipping(ws, |f| answers(f) && f.get("c").is_some()).await;
        frames.extend(before);
        frames.push(answer.clone());
        answered.push(answer);
    }
    (answered, frames)
}

async fn channels(owner: &mut Client, server: &str, count: usize) -> Vec<String> {
    let mut channels = Vec::new();
    for n in 0..count {
        channels.push(new_channel(owner, server, &format!("kanal-{n}"), "text").await);
    }
    channels
}

/// Eight waiting subscribes lock the server's row once, not eight times, and
/// are answered in their order: a hidden and an unknown channel with an error
/// that names it, the others with `ok`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn waiting_subscribes_share_a_check_and_keep_their_own_answers(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        ..
    } = world(&state).await;
    let mut asked = channels(&mut ada, &server, 7).await;
    limit(&mut ada, &asked[2], json!([])).await;
    asked.insert(5, Uuid::new_v4().to_string());

    let mut ws = connect(addr, &bob).await;
    let held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &asked).await;
    let log = crate::http::LogBuffer::default();
    let logging = log.capture_level("sqlx::query=debug");
    held.rollback().await.unwrap();
    let (answered, _) = answers_to(&mut ws, asked.len()).await;
    drop(logging);

    for (n, (channel, answer)) in asked.iter().zip(&answered).enumerate() {
        assert_eq!(answer["c"], channel.as_str(), "{answered:?}");
        if n == 2 || n == 5 {
            assert_eq!(answer["e"], "not_found", "{answer}");
        } else {
            assert_eq!(answer["op"], "ok", "{answer}");
        }
    }
    let locks = log
        .lines_with("sqlx::query")
        .iter()
        .filter(|line| {
            let sql = line["summary"].as_str().unwrap_or_default();
            sql.starts_with("SELECT id FROM servers")
        })
        .count();
    // The one that waited for the row, and one for all behind it.
    assert!(locks <= 2, "{locks} locks of the server's row");
}

/// What a client sends right behind its subscribes of one server is not
/// lost: here the subscribe of another server, which ends their batch.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_frame_behind_waiting_subscribes_is_answered(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        ..
    } = world(&state).await;
    let asked = channels(&mut ada, &server, 2).await;
    let made = create_server(&mut ada, "Zweiter").await;
    let other = made["id"].as_str().unwrap();
    join(&mut ada, &mut bob, other).await;

    let mut ws = connect(addr, &bob).await;
    let held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &asked).await;
    send(&mut ws, json!({ "op": "s", "s": other })).await;
    held.rollback().await.unwrap();
    let (answered, _) = answers_to(&mut ws, asked.len()).await;
    assert!(answered.iter().all(|f| f["op"] == "ok"), "{answered:?}");
    until(&mut ws, |f| f["op"] == "ok" && f["s"] == other).await;
}

/// A channel whose event log cannot be read fails alone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_broken_topic_fails_alone(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        ..
    } = world(&state).await;
    let asked = channels(&mut ada, &server, 3).await;
    let log = gelabber_api::gateway::Topic::Channel(id(&asked[0])).log_key();
    redis::cmd("SET")
        .arg(&log)
        .arg("not a list")
        .query_async::<()>(&mut common::redis().await)
        .await
        .unwrap();

    let mut ws = connect(addr, &bob).await;
    let held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &asked).await;
    held.rollback().await.unwrap();
    let (answered, _) = answers_to(&mut ws, 3).await;
    let codes: Vec<_> = answered.iter().map(|f| (&f["op"], &f["e"])).collect();
    assert_eq!(answered[0]["e"], "internal", "{answered:?}");
    assert_eq!(codes[1..], [(&json!("ok"), &Value::Null); 2]);

    say(&state, &server, &asked[2]).await;
    until(&mut ws, |f| f["op"] == "e" && f["c"] == asked[2]).await;
}

/// Subscribes that resume each get what they missed, before their own `ok`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn waiting_subscribes_each_replay_their_own_events(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        ..
    } = world(&state).await;
    let asked = channels(&mut ada, &server, 3).await;
    for (channel, count) in asked.iter().zip([2, 0, 1]) {
        for _ in 0..count {
            say(&state, &server, channel).await;
        }
    }
    let mut ws = connect(addr, &bob).await;
    let held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &[]).await;
    for channel in &asked {
        send(
            &mut ws,
            json!({ "op": "s", "s": server, "c": channel, "n": 0 }),
        )
        .await;
    }
    held.rollback().await.unwrap();
    let (_, frames) = answers_to(&mut ws, 3).await;
    let got: Vec<(&str, usize)> = (frames.iter())
        .filter(|f| f.get("c").is_some() && (f["op"] == "e" || f["op"] == "ok"))
        .map(|f| {
            let channel = asked.iter().position(|c| f["c"] == c.as_str());
            (f["op"].as_str().unwrap(), channel.unwrap())
        })
        .collect();
    let expected = [
        ("e", 0),
        ("e", 0),
        ("ok", 0),
        ("ok", 1),
        ("e", 2),
        ("ok", 2),
    ];
    assert_eq!(got, expected, "{frames:?}");
}

async fn say(state: &AppState, server: &str, channel: &str) {
    let (server, channel, message) = (id(server), id(channel), Uuid::new_v4());
    publish_channel(
        state,
        server,
        channel,
        EventKind::C,
        Some(message),
        Some(json!({ "content": "geheim" })),
    )
    .await
    .unwrap();
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Kick,
    Ban,
    Leave,
    Limit,
    Role,
}

/// `change` arrives while subscribes of twenty channels wait, more than one
/// batch. Whatever the order, nothing published in a channel it closes
/// arrives after its answer, and the same goes for a subscribe sent then.
async fn taken_away_among_subscribes(pool: PgPool, change: Change) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        ..
    } = world(&state).await;
    let role = give_role(&mut ada, &server, bob.user_id(), "Stammgäste", json!([])).await;
    let asked = channels(&mut ada, &server, 20).await;
    // Bob sees two of them, one in each batch, through the role alone.
    let closing = [asked[3].clone(), asked[18].clone()];
    for channel in &closing {
        limit(&mut ada, channel, json!([role])).await;
    }
    // Still theirs afterwards: a marker there follows all that was sent.
    let elsewhere = create_server(&mut bob, "Elsewhere").await;
    let elsewhere = id(elsewhere["id"].as_str().unwrap());
    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({ "op": "s", "s": elsewhere })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    let held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &asked).await;
    let (path, member) = (format!("/api/servers/{server}"), bob.user_id().to_owned());
    let (gone, closed) = (closing.clone(), server.clone());
    let changing = tokio::spawn(async move {
        let one = json!({ "user_id": member });
        match change {
            Change::Kick => {
                drop(ok(&mut ada, Method::POST, &format!("{path}/kick"), Some(one)).await)
            }
            Change::Ban => {
                drop(ok(&mut ada, Method::POST, &format!("{path}/ban"), Some(one)).await)
            }
            Change::Leave => {
                let left = bob.send(Method::POST, &format!("{path}/leave"), None).await;
                assert!(left.status.is_success(), "{}", left.body);
            }
            Change::Limit => {
                for channel in &gone {
                    limit(&mut ada, channel, json!([])).await;
                }
            }
            Change::Role => set_roles(&mut ada, &closed, &member, json!([])).await,
        }
    });
    common::lock_waiters(&pool, 2, || changing.is_finished()).await;
    held.rollback().await.unwrap();
    changing.await.unwrap();
    for channel in &closing {
        say(&state, &server, channel).await;
    }

    let (answered, mut frames) = answers_to(&mut ws, asked.len()).await;
    for (channel, answer) in asked.iter().zip(&answered) {
        assert_eq!(answer["c"], channel.as_str(), "{answered:?}");
    }
    frames.extend(ws::before_marker(&state, &mut ws, elsewhere).await);
    let heard = |f: &Value| f["op"] == "e" && closing.iter().any(|c| f["c"] == c.as_str());
    assert!(!frames.iter().any(heard), "{frames:?}");

    for channel in &closing {
        send(&mut ws, json!({ "op": "s", "s": server, "c": channel })).await;
    }
    let (late, _) = answers_to(&mut ws, closing.len()).await;
    assert!(late.iter().all(|f| f["e"] == "not_found"), "{late:?}");
    // The others stay open to someone who is still a member.
    if matches!(change, Change::Limit | Change::Role) {
        subscribe(&mut ws, id(&server), id(&asked[0])).await;
        say(&state, &server, &asked[0]).await;
        until(&mut ws, heard_in(&asked[0])).await;
    }
}

fn heard_in(channel: &str) -> impl Fn(&Value) -> bool + '_ {
    move |f| f["op"] == "e" && f["c"] == channel
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kick_among_waiting_subscribes_closes_them(pool: PgPool) {
    taken_away_among_subscribes(pool, Change::Kick).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_among_waiting_subscribes_closes_them(pool: PgPool) {
    taken_away_among_subscribes(pool, Change::Ban).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_among_waiting_subscribes_closes_them(pool: PgPool) {
    taken_away_among_subscribes(pool, Change::Leave).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_limited_among_waiting_subscribes_closes(pool: PgPool) {
    taken_away_among_subscribes(pool, Change::Limit).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_taken_among_waiting_subscribes_closes_its_channels(pool: PgPool) {
    taken_away_among_subscribes(pool, Change::Role).await;
}

/// A removal that comes before the batch refuses every one of it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_removal_before_the_batch_refuses_all_of_it(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        ..
    } = world(&state).await;
    let asked = channels(&mut ada, &server, 6).await;
    let mut ws = connect(addr, &bob).await;
    let mut held = hold(&pool, &server).await;
    wait_in_line(&pool, &mut ws, &server, &asked).await;
    sqlx::query("DELETE FROM server_members WHERE user_id = $1")
        .bind(id(bob.user_id()))
        .execute(&mut *held)
        .await
        .unwrap();
    held.commit().await.unwrap();
    let (answered, frames) = answers_to(&mut ws, asked.len()).await;
    assert!(
        answered.iter().all(|f| f["e"] == "not_found"),
        "{answered:?}"
    );
    let snapshot = |f: &Value| f.get("snap").is_some() && f["s"] == server.as_str();
    assert!(!frames.iter().any(snapshot), "{frames:?}");
}
