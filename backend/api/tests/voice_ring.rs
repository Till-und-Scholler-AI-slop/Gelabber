//! A ring into a voice channel (GEL-202): who may ring whom, how often, and
//! what the one rung hears. The requests go to another API process than the
//! sockets, as they may in production. Its push is in `push.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::ws::{Ws, connect, send, until};
use common::{Client, Response, redis_url};

/// Ada owns the server with the voice channel "Lounge"; Bob and Cara are
/// members.
struct Team {
    ada: Client,
    bob: Client,
    cara: Client,
    sid: Uuid,
    lounge: Uuid,
}

async fn register(pool: &PgPool, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

async fn ok(client: &mut Client, method: Method, path: String, body: Value) -> Value {
    let res = client.send(method, &path, Some(body)).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

async fn team(pool: &PgPool) -> Team {
    let mut ada = register(pool, "ada").await;
    let mut bob = register(pool, "bob").await;
    let mut cara = register(pool, "cara").await;
    let team = json!({"name": "Team"});
    let sid = id(&ok(&mut ada, Method::POST, "/api/servers".into(), team).await["id"]);
    let invites = format!("/api/servers/{sid}/invites");
    let invite = ok(&mut ada, Method::POST, invites, json!({})).await;
    let code = invite["code"].as_str().unwrap();
    for client in [&mut bob, &mut cara] {
        ok(
            client,
            Method::POST,
            format!("/api/invites/{code}/join"),
            Value::Null,
        )
        .await;
    }
    let lounge = voice_channel(&mut ada, sid, json!({"name": "Lounge", "kind": "voice"})).await;
    Team {
        ada,
        bob,
        cara,
        sid,
        lounge,
    }
}

async fn voice_channel(ada: &mut Client, sid: Uuid, body: Value) -> Uuid {
    let path = format!("/api/servers/{sid}/channels");
    id(&ok(ada, Method::POST, path, body).await["id"])
}

/// Joins `room` and waits until the server says so.
async fn sit(ws: &mut Ws, client: &Client, sid: Uuid, room: Uuid) {
    send(ws, json!({"op": "sig", "t": "j", "s": sid, "c": room})).await;
    until(ws, |f| {
        f["op"] == "sig" && f["t"] == "j" && f["u"] == client.user_id() && f["c"] == json!(room)
    })
    .await;
}

async fn ring(client: &mut Client, room: Uuid, person: &str) -> Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{room}/ring"),
            Some(json!({"user_id": person})),
        )
        .await
}

async fn rings(client: &mut Client, room: Uuid, person: &str) {
    let res = ring(client, room, person).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

async fn refused(client: &mut Client, room: Uuid, person: &str, error: &str) -> Value {
    let res = ring(client, room, person).await;
    assert_eq!(res.body["error"], error, "{}", res.body);
    res.body
}

async fn answer(client: &mut Client, room: Uuid) -> StatusCode {
    client
        .send(Method::DELETE, &format!("/api/channels/{room}/ring"), None)
        .await
        .status
}

/// Whom `client` may ring into `room`, each with whether they wait for an
/// answer.
async fn candidates(client: &mut Client, room: Uuid) -> Vec<(String, bool)> {
    let res = client
        .send(Method::GET, &format!("/api/channels/{room}/ring"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let wait = row["retry_after"].as_u64();
            assert!(wait.is_none_or(|wait| (1..=120).contains(&wait)), "{row}");
            (row["user_id"].as_str().unwrap().to_owned(), wait.is_some())
        })
        .collect()
}

/// The next ring the socket hears.
async fn heard(ws: &mut Ws) -> Value {
    until(ws, |f| f["op"] == "rg").await
}

/// As if `caller`'s rings were all `seconds` older.
async fn rung_earlier(caller: &Client, seconds: i64) {
    let mut redis = redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let key = format!("gb:ring:by:{}", caller.user_id());
    let people: Vec<String> = redis::cmd("ZRANGE")
        .arg(&key)
        .arg(0)
        .arg(-1)
        .query_async(&mut redis)
        .await
        .unwrap();
    assert!(!people.is_empty());
    for person in people {
        redis::cmd("ZINCRBY")
            .arg(&key)
            .arg(-seconds * 1000)
            .arg(person)
            .query_async::<f64>(&mut redis)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ring_reaches_every_device_until_one_answers(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, lounge).await;
    let mut phone = connect(addr, &bob).await;
    let mut laptop = connect(addr, &bob).await;
    let (bob_id, cara_id) = (bob.user_id().to_owned(), cara.user_id().to_owned());

    let both = [(bob_id.clone(), false), (cara_id.clone(), false)];
    assert_eq!(candidates(&mut ada, lounge).await, both);
    assert_eq!(answer(&mut bob, lounge).await, StatusCode::NOT_FOUND);

    rings(&mut ada, lounge, &bob_id).await;
    for ws in [&mut phone, &mut laptop] {
        let frame = heard(ws).await;
        let notice = &frame["n"];
        let who = json!({"id": ada.user_id(), "name": "ada", "avatar_url": null});
        assert_eq!(
            frame,
            json!({"op": "rg", "s": sid, "c": lounge,
                   "n": {"id": notice["id"], "at": notice["at"], "u": who}})
        );
        assert!(notice["id"].is_string() && notice["at"].is_string());
    }
    let asked = [(bob_id.clone(), true), (cara_id.clone(), false)];
    assert_eq!(candidates(&mut ada, lounge).await, asked);

    // Answered once; another tap finds nothing to answer.
    assert_eq!(answer(&mut bob, lounge).await, StatusCode::NO_CONTENT);
    for ws in [&mut phone, &mut laptop] {
        let over = json!({"op": "rg", "s": sid, "c": lounge});
        assert_eq!(heard(ws).await, over);
    }
    assert_eq!(answer(&mut bob, lounge).await, StatusCode::NOT_FOUND);

    // In the channel he is neither offered nor rung.
    sit(&mut phone, &bob, sid, lounge).await;
    assert_eq!(candidates(&mut ada, lounge).await, [(cara_id, false)]);
    rings(&mut ada, lounge, &bob_id).await;
    assert_eq!(answer(&mut bob, lounge).await, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ringing_needs_a_seat_and_someone_who_may_join(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        lounge,
    } = team(&pool).await;
    let stranger = register(&pool, "dora").await;
    let (addr, _state) = common::serve_ws(pool).await;
    let (bob_id, cara_id) = (bob.user_id().to_owned(), cara.user_id().to_owned());

    // Not in the channel, or in another one of the server.
    refused(&mut bob, lounge, &cara_id, "forbidden").await;
    let locked = voice_channel(
        &mut ada,
        sid,
        json!({"name": "Leitung", "kind": "voice", "limited": true, "role_ids": []}),
    )
    .await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, locked).await;
    refused(&mut ada, lounge, &bob_id, "forbidden").await;

    // Nobody but the owner sees the limited one.
    assert_eq!(candidates(&mut ada, locked).await, []);
    refused(&mut ada, locked, &bob_id, "forbidden").await;
    refused(&mut bob, locked, &cara_id, "not_found").await;

    // Neither someone outside the server nor oneself.
    let mut bob_ws = connect(addr, &bob).await;
    sit(&mut bob_ws, &bob, sid, lounge).await;
    refused(&mut bob, lounge, stranger.user_id(), "forbidden").await;
    refused(&mut bob, lounge, &bob_id, "validation_failed").await;

    // In a timeout: not rung, and no caller.
    let timeout = format!("/api/servers/{sid}/members/{cara_id}/timeout");
    ok(&mut ada, Method::PUT, timeout, json!({"seconds": 3600})).await;
    let ada_alone = [(ada.user_id().to_owned(), false)];
    assert_eq!(candidates(&mut bob, lounge).await, ada_alone);
    refused(&mut bob, lounge, &cara_id, "forbidden").await;
    refused(&mut cara, lounge, &bob_id, "timed_out").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_block_keeps_rings_away_and_shows_only_to_the_blocker(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let (ada_id, cara_id) = (ada.user_id().to_owned(), cara.user_id().to_owned());
    let block = |user: &str| format!("/api/users/me/blocks/{user}");
    ok(&mut cara, Method::PUT, block(&ada_id), Value::Null).await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, lounge).await;
    let mut bob_ws = connect(addr, &bob).await;
    sit(&mut bob_ws, &bob, sid, lounge).await;
    let mut cara_ws = connect(addr, &cara).await;

    // For Ada all is as with anyone, and Cara hears only Bob.
    assert_eq!(
        candidates(&mut ada, lounge).await,
        [(cara_id.clone(), false)]
    );
    rings(&mut ada, lounge, &cara_id).await;
    assert_eq!(
        candidates(&mut ada, lounge).await,
        [(cara_id.clone(), true)]
    );
    refused(&mut ada, lounge, &cara_id, "rate_limited").await;
    rings(&mut bob, lounge, &cara_id).await;
    assert_eq!(heard(&mut cara_ws).await["n"]["u"]["name"], "bob");

    // Whom Bob blocks himself he is not offered, and told why.
    ok(&mut bob, Method::PUT, block(&cara_id), Value::Null).await;
    assert_eq!(candidates(&mut bob, lounge).await, []);
    refused(&mut bob, lounge, &cara_id, "blocked").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn rings_are_limited_per_person_and_per_caller(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        mut cara,
        sid,
        lounge,
    } = team(&pool).await;
    let others: Vec<String> = sqlx::query_scalar(
        "WITH made AS (
            INSERT INTO users (email, name, username, password_hash)
            SELECT 'm' || n || '@example.test', 'M' || n, 'member' || n, 'x'
            FROM generate_series(1, 10) n RETURNING id)
         INSERT INTO server_members (server_id, user_id) SELECT $1, id FROM made
         RETURNING user_id::text",
    )
    .bind(sid)
    .fetch_all(&pool)
    .await
    .unwrap();
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, lounge).await;
    let mut cara_ws = connect(addr, &cara).await;
    sit(&mut cara_ws, &cara, sid, lounge).await;
    let mut bob_ws = connect(addr, &bob).await;
    let bob_id = bob.user_id().to_owned();

    // The same person again only after two minutes.
    rings(&mut ada, lounge, &bob_id).await;
    heard(&mut bob_ws).await;
    let wait = refused(&mut ada, lounge, &bob_id, "rate_limited").await["retry_after"]
        .as_u64()
        .unwrap();
    assert!((60..=120).contains(&wait), "{wait}");

    // Bob takes five in ten minutes, whoever rings. The sixth answers like
    // the others and does not arrive: after it he hears only that he
    // answered the last one.
    for _ in 0..4 {
        rung_earlier(&ada, 121).await;
        rings(&mut ada, lounge, &bob_id).await;
        assert_eq!(heard(&mut bob_ws).await["n"]["u"]["name"], "ada");
    }
    rings(&mut cara, lounge, &bob_id).await;

    // Ada rings ten people in ten minutes, Bob among them.
    for person in &others[..9] {
        rings(&mut ada, lounge, person).await;
    }
    let wait = refused(&mut ada, lounge, &others[9], "rate_limited").await["retry_after"]
        .as_u64()
        .unwrap();
    assert!((120..=600).contains(&wait), "{wait}");

    let mut bob = bob;
    assert_eq!(answer(&mut bob, lounge).await, StatusCode::NO_CONTENT);
    assert_eq!(heard(&mut bob_ws).await.get("n"), None);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn do_not_disturb_and_a_muted_server_make_a_ring_quiet(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        lounge,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, lounge).await;
    let mut bob_ws = connect(addr, &bob).await;
    let mut cara_ws = connect(addr, &cara).await;
    let dnd = json!({"mode": "dnd", "duration": "1h"});
    ok(&mut bob, Method::PUT, "/api/me/presence".into(), dnd).await;
    ok(
        &mut cara,
        Method::PUT,
        format!("/api/servers/{sid}/notification-settings"),
        json!({"level": null, "muted": true}),
    )
    .await;

    for (client, ws) in [(&bob, &mut bob_ws), (&cara, &mut cara_ws)] {
        rings(&mut ada, lounge, client.user_id()).await;
        let ring = heard(ws).await;
        assert_eq!(ring["n"]["q"], true, "{ring}");
    }
}

/// GEL-171: a muted category makes a ring into its voice channels quiet,
/// unless the channel has a level of its own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_muted_category_makes_a_ring_quiet(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
        ..
    } = team(&pool).await;
    let category = json!({"name": "Runden"});
    let categories = format!("/api/servers/{sid}/categories");
    let category = id(&ok(&mut ada, Method::POST, categories, category).await["id"]);
    let room = json!({"name": "Runde", "kind": "voice", "category_id": category});
    let room = voice_channel(&mut ada, sid, room).await;
    let muted = format!("/api/categories/{category}/notification-settings");
    for client in [&mut bob, &mut cara] {
        ok(client, Method::PUT, muted.clone(), json!({"muted": true})).await;
    }
    let own = format!("/api/channels/{room}/notification-settings");
    ok(&mut cara, Method::PUT, own, json!({"level": "all"})).await;

    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    sit(&mut ada_ws, &ada, sid, room).await;
    let mut bob_ws = connect(addr, &bob).await;
    let mut cara_ws = connect(addr, &cara).await;
    for (client, ws, quiet) in [(&bob, &mut bob_ws, true), (&cara, &mut cara_ws, false)] {
        rings(&mut ada, room, client.user_id()).await;
        let ring = heard(ws).await;
        assert_eq!(ring["n"]["q"] == true, quiet, "{ring}");
    }
}
