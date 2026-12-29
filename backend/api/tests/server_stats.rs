//! A server's statistics (GEL-288): `GET /api/servers/{id}/stats` for the
//! owner and `manage_server`. Time does not pass in these tests: they move
//! the weeks in the database and what Redis knows of a stay in voice.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::servers::stats::{self, ACTIVITY_WEEKS, KEPT_WEEKS};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::voice_moderation::{Team, join, team, voice, voice_channel};
use common::ws::{Ws, connect, send, until};
use common::{Client, redis_url};

const PASSWORD: &str = "correct horse";

/// The directory is on, an account is deleted at once, and the purge worker
/// is off.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.directory = true;
    state.account_deletion_grace_days = 0;
    state.workers.account_purge = None;
    state
}

async fn registered(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), PASSWORD, name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn ok(client: &mut Client, method: Method, path: &str, body: Option<Value>) -> Value {
    let res = client.send(method.clone(), path, body).await;
    assert!(
        res.status.is_success(),
        "{method} {path}: {} {}",
        res.status,
        res.body
    );
    res.body
}

/// Ada's server with its first text channel.
async fn server(ada: &mut Client) -> (Uuid, Uuid) {
    let body = ok(
        ada,
        Method::POST,
        "/api/servers",
        Some(json!({"name": "Werkstatt"})),
    )
    .await;
    let text = body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["kind"] == "text")
        .unwrap();
    (id(&body["id"]), id(&text["id"]))
}

fn id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

/// `names` as new members of the server, through one link.
async fn members(state: &AppState, ada: &mut Client, server: Uuid, names: &[&str]) -> Vec<Client> {
    let invites = format!("/api/servers/{server}/invites");
    let code = ok(ada, Method::POST, &invites, Some(json!({}))).await["code"].clone();
    let mut members = Vec::new();
    for name in names {
        let mut client = registered(state, name).await;
        let path = format!("/api/invites/{}/join", code.as_str().unwrap());
        ok(&mut client, Method::POST, &path, None).await;
        members.push(client);
    }
    members
}

async fn say(client: &mut Client, channel: Uuid, times: usize) {
    for n in 0..times {
        let path = format!("/api/channels/{channel}/messages");
        let body = json!({"content": format!("Nachricht {n}")});
        ok(client, Method::POST, &path, Some(body)).await;
    }
}

async fn stats(client: &mut Client, server: Uuid) -> Value {
    let path = format!("/api/servers/{server}/stats");
    ok(client, Method::GET, &path, None).await
}

async fn this_week(client: &mut Client, server: Uuid) -> Value {
    let stats = stats(client, server).await;
    stats["weeks"].as_array().unwrap().last().unwrap().clone()
}

/// Everything counted so far, and the start of counting, is `weeks` older.
async fn age(pool: &PgPool, weeks: i32) {
    for sql in [
        "UPDATE server_stats_weekly SET week = week - 7 * $1",
        "UPDATE channel_stats_weekly SET week = week - 7 * $1",
        "UPDATE server_member_activity SET week = week - 7 * $1",
        "UPDATE servers SET stats_since = stats_since - make_interval(weeks => $1)",
    ] {
        sqlx::query(sql).bind(weeks).execute(pool).await.unwrap();
    }
}

async fn rows(pool: &PgPool, table: &'static str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

/// `user` sat down in `channel` `minutes` earlier than they did.
async fn seated_for(channel: Uuid, user: &str, minutes: i64) {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let _: i64 = redis::cmd("HINCRBY")
        .arg(format!("gb:voice:since:{channel}"))
        .arg(user)
        .arg(-minutes * 60_000)
        .query_async(&mut redis)
        .await
        .unwrap();
}

/// Everything sent on `ws` before is handled: it answered a bad frame.
async fn settled(ws: &mut Ws) {
    send(ws, json!({"op": "sig"})).await;
    until(ws, |f| f["op"] == "err" && f["e"] == "bad_request").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn joins_and_every_way_out_are_counted(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada").await;
    let (server, _) = server(&mut ada).await;
    assert_eq!(this_week(&mut ada, server).await["joins"], 0, "her own");

    let mut left = members(&state, &mut ada, server, &["bob", "cara"]).await;
    let week = this_week(&mut ada, server).await;
    assert_eq!(week["joins"], Value::Null, "two are fewer than three");
    assert_eq!(week["leaves"], 0);

    left.extend(members(&state, &mut ada, server, &["dora", "eve"]).await);
    assert_eq!(this_week(&mut ada, server).await["joins"], 4);

    let [bob, cara, dora, eve] = left.as_mut_slice() else {
        unreachable!()
    };
    let path = |action: &str| format!("/api/servers/{server}/{action}");
    ok(bob, Method::POST, &path("leave"), None).await;
    let target = json!({"user_id": cara.user_id()});
    ok(&mut ada, Method::POST, &path("kick"), Some(target)).await;
    let week = this_week(&mut ada, server).await;
    assert_eq!(week["leaves"], Value::Null);
    let target = json!({"user_id": dora.user_id()});
    ok(&mut ada, Method::POST, &path("ban"), Some(target.clone())).await;
    // Neither a second ban nor one of a stranger is a leave.
    ok(&mut ada, Method::POST, &path("ban"), Some(target)).await;
    let gone = json!({"user_id": bob.user_id()});
    ok(&mut ada, Method::POST, &path("ban"), Some(gone)).await;
    assert_eq!(this_week(&mut ada, server).await["leaves"], 3);

    let farewell = json!({"password": PASSWORD, "keep_messages": true});
    ok(eve, Method::DELETE, "/api/me", Some(farewell)).await;
    assert_eq!(this_week(&mut ada, server).await["leaves"], 4);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn requests_are_counted_when_they_are_filed(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada").await;
    let (server, _) = server(&mut ada).await;
    assert_eq!(stats(&mut ada, server).await["takes_requests"], false);
    let listing = json!({
        "listed": true, "description": "Kommt vorbei.", "language": "de", "topic": "gaming",
        "join_mode": "request",
    });
    let path = format!("/api/servers/{server}/listing");
    ok(&mut ada, Method::PUT, &path, Some(listing)).await;
    let answer = stats(&mut ada, server).await;
    assert_eq!(answer["takes_requests"], true);
    assert_eq!(answer["weeks"][0]["requests"], 0);

    for name in ["bob", "cara", "dora"] {
        let mut client = registered(&state, name).await;
        let path = format!("/api/directory/listings/{server}/request");
        for _ in 0..2 {
            // The second one finds the first still waiting.
            ok(
                &mut client,
                Method::POST,
                &path,
                Some(json!({"message": ""})),
            )
            .await;
        }
    }
    let week = this_week(&mut ada, server).await;
    assert_eq!(week["requests"], 3);
    assert_eq!(week["joins"], 0, "nobody was let in");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_is_active_once_a_week(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada").await;
    let (server, text) = server(&mut ada).await;
    let mut others = members(&state, &mut ada, server, &["bob", "cara"]).await;
    assert_eq!(this_week(&mut ada, server).await["active_members"], 0);
    say(&mut ada, text, 3).await;
    say(&mut others[0], text, 1).await;
    let week = this_week(&mut ada, server).await;
    assert_eq!(week["active_members"], Value::Null);
    say(&mut others[1], text, 1).await;
    assert_eq!(this_week(&mut ada, server).await["active_members"], 3);

    // The next week starts at zero, and the last one keeps its number when
    // an account goes.
    age(&pool, 1).await;
    let farewell = json!({"password": PASSWORD, "keep_messages": true});
    ok(&mut others[1], Method::DELETE, "/api/me", Some(farewell)).await;
    assert_eq!(rows(&pool, "server_member_activity").await, 2);
    let answer = stats(&mut ada, server).await;
    let active: Vec<&Value> = answer["weeks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|week| &week["active_members"])
        .collect();
    assert_eq!(active, [&json!(3), &json!(0)]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_and_manage_server_read_it(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada").await;
    let mut eve = registered(&state, "eve").await;
    let (server, text) = server(&mut ada).await;
    let mut bob = members(&state, &mut ada, server, &["bob"]).await.remove(0);
    let path = format!("/api/servers/{server}/stats");
    let res = eve.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = bob.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);

    let role = json!({"name": "Leitung", "color": "blue", "permissions": ["manage_server"]});
    let roles = format!("/api/servers/{server}/roles");
    let role = ok(&mut ada, Method::POST, &roles, Some(role)).await["id"].clone();
    let holders = format!("/api/servers/{server}/members/{}/roles", bob.user_id());
    let body = json!({"role_ids": [role]});
    ok(&mut ada, Method::PUT, &holders, Some(body)).await;

    // Bob reads it, without the channel he cannot see.
    let secret = json!({"name": "vorstand", "kind": "text", "limited": true});
    let channels = format!("/api/servers/{server}/channels");
    let secret = id(&ok(&mut ada, Method::POST, &channels, Some(secret)).await["id"]);
    say(&mut ada, secret, 5).await;
    say(&mut ada, text, 3).await;
    let open = json!({"channel_id": text, "count": 3});
    let hidden = json!({"channel_id": secret, "count": 5});
    let answer = stats(&mut ada, server).await;
    assert_eq!(answer["text_channels"], json!([hidden, open]));
    let answer = stats(&mut bob, server).await;
    assert_eq!(answer["text_channels"], json!([open]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_five_busiest_channels_of_four_weeks(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada").await;
    let (server, first) = server(&mut ada).await;
    let path = format!("/api/servers/{server}/channels");
    let mut channels = vec![first];
    for n in 0..6 {
        let body = json!({"name": format!("kanal-{n}"), "kind": "text"});
        channels.push(id(
            &ok(&mut ada, Method::POST, &path, Some(body)).await["id"],
        ));
    }
    // The last stays unused; 1 and 2 messages look the same.
    for (n, channel) in [1, 2, 4, 5, 3, 6].into_iter().zip(&channels) {
        say(&mut ada, *channel, n).await;
    }
    let busy = |n: usize, count: Value| json!({"channel_id": channels[n], "count": count});
    let expected = json!([
        busy(5, json!(6)),
        busy(3, json!(5)),
        busy(2, json!(4)),
        busy(4, json!(3)),
        busy(0, Value::Null),
    ]);
    assert_eq!(stats(&mut ada, server).await["text_channels"], expected);
    age(&pool, 3).await;
    assert_eq!(stats(&mut ada, server).await["text_channels"], expected);
    age(&pool, 1).await;
    assert_eq!(stats(&mut ada, server).await["text_channels"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn voice_minutes_count_a_person_once_and_not_the_afk_channel(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let pause = json!({"name": "Pause", "kind": "voice"});
    let pause = voice_channel(&mut ada, sid, pause).await;
    let afk = json!({"afk_channel_id": pause, "afk_timeout_s": 300});
    ok(
        &mut ada,
        Method::PATCH,
        &format!("/api/servers/{sid}"),
        Some(afk),
    )
    .await;
    let (addr, state) = common::serve_ws(pool.clone()).await;

    let mut phone = connect(addr, &bob).await;
    join(&mut phone, &bob, sid, lounge).await;
    let mut laptop = connect(addr, &bob).await;
    join(&mut laptop, &bob, sid, lounge).await;
    let mut idle = connect(addr, &ada).await;
    join(&mut idle, &ada, sid, pause).await;
    let week = this_week(&mut ada, sid).await;
    assert_eq!(week["active_members"], Value::Null, "both joined voice");

    seated_for(lounge, bob.user_id(), 10).await;
    seated_for(pause, ada.user_id(), 60).await;
    let leave = |c: Uuid| json!({"op": "sig", "s": sid, "c": c, "t": "l"});
    send(&mut phone, leave(lounge)).await;
    settled(&mut phone).await;
    stats::sweep(&state).await.unwrap();
    let answer = stats(&mut ada, sid).await;
    assert_eq!(answer["voice_channels"], json!([]), "Bob is still there");

    // Taken out by a moderator, on the device that is left.
    let target = json!({"user_id": bob.user_id()});
    let res = voice(&mut ada, sid, "disconnect", target).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    until(&mut laptop, |f| f["op"] == "vr").await;
    send(&mut idle, leave(pause)).await;
    settled(&mut idle).await;
    stats::sweep(&state).await.unwrap();
    let answer = stats(&mut ada, sid).await;
    let minutes = json!([{"channel_id": lounge, "count": 11}]);
    assert_eq!(answer["voice_channels"], minutes, "a started one counts");

    // A lost connection ends the stay, too; the next one adds to it.
    let mut again = connect(addr, &bob).await;
    join(&mut again, &bob, sid, lounge).await;
    seated_for(lounge, bob.user_id(), 5).await;
    drop(again);
    loop {
        stats::sweep(&state).await.unwrap();
        let count = stats(&mut ada, sid).await["voice_channels"][0]["count"].clone();
        if count != 11 {
            assert_eq!(count, 16);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn twelve_weeks_show_and_old_ones_are_deleted(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada").await;
    let (server, text) = server(&mut ada).await;
    let answer = stats(&mut ada, server).await;
    assert_eq!(answer["weeks"].as_array().unwrap().len(), 1, "it began now");
    say(&mut ada, text, 3).await;

    age(&pool, 11).await;
    let answer = stats(&mut ada, server).await;
    let weeks = answer["weeks"].as_array().unwrap();
    assert_eq!(weeks.len(), 12);
    assert_eq!(weeks[0]["active_members"], Value::Null);
    age(&pool, 1).await;
    let answer = stats(&mut ada, server).await;
    let weeks = answer["weeks"].as_array().unwrap();
    assert_eq!(weeks.len(), 12);
    assert_eq!(weeks[0]["active_members"], 0);

    stats::sweep(&state).await.unwrap();
    assert_eq!(rows(&pool, "server_member_activity").await, 1);
    age(&pool, ACTIVITY_WEEKS - 12).await;
    stats::sweep(&state).await.unwrap();
    assert_eq!(rows(&pool, "server_member_activity").await, 0);
    assert_eq!(rows(&pool, "server_stats_weekly").await, 1);
    assert_eq!(rows(&pool, "channel_stats_weekly").await, 1);
    age(&pool, KEPT_WEEKS - ACTIVITY_WEEKS).await;
    stats::sweep(&state).await.unwrap();
    assert_eq!(rows(&pool, "server_stats_weekly").await, 0);
    assert_eq!(rows(&pool, "channel_stats_weekly").await, 0);
}
