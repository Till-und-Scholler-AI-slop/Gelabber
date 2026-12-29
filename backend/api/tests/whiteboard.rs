//! A server's whiteboard (GEL-284): what is drawn, by whom, how much, and
//! who hears of it. The requests go to another API process than the sockets.

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::account::deletion;
use gelabber_api::servers::whiteboard::{MAX_ELEMENTS, PAGE};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::ws::{Ws, connect, send, until, until_skipping, within};
use common::{Client, Response};

/// Ada owns the server, Bob and Cara are members.
struct Team {
    ada: Client,
    bob: Client,
    cara: Client,
    sid: Uuid,
}

async fn register(pool: &PgPool, name: &str) -> Client {
    let mut client = Client::with_redis(pool.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn ok(client: &mut Client, method: Method, path: &str, body: Value) -> Value {
    let res = client.send(method, path, Some(body)).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

async fn team(pool: &PgPool) -> Team {
    let mut ada = register(pool, "ada").await;
    let mut bob = register(pool, "bob").await;
    let mut cara = register(pool, "cara").await;
    let server = json!({"name": "Team"});
    let server = ok(&mut ada, Method::POST, "/api/servers", server).await;
    assert_eq!(server["whiteboard"], true);
    let sid: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let invites = format!("/api/servers/{sid}/invites");
    let invite = ok(&mut ada, Method::POST, &invites, json!({})).await;
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
    for member in [&mut bob, &mut cara] {
        ok(member, Method::POST, &join, Value::Null).await;
    }
    Team {
        ada,
        bob,
        cara,
        sid,
    }
}

fn rect(x: i32) -> Value {
    json!({"kind": "rect", "data": {"color": "red", "size": "m", "x": x, "y": 0, "w": 10, "h": 10}})
}

fn note(text: &str) -> Value {
    json!({"kind": "note", "data": {"color": "text", "x": 0, "y": 0, "text": text}})
}

fn pen(points: Vec<i32>) -> Value {
    json!({"kind": "pen", "data": {"color": "accent", "size": "s", "points": points}})
}

fn element(sid: Uuid, id: Uuid) -> String {
    format!("/api/servers/{sid}/whiteboard/elements/{id}")
}

async fn draw(client: &mut Client, sid: Uuid, id: Uuid, shape: Value) -> Response {
    client
        .send(Method::PUT, &element(sid, id), Some(shape))
        .await
}

async fn erase(client: &mut Client, sid: Uuid, id: Uuid) -> StatusCode {
    client
        .send(Method::DELETE, &element(sid, id), None)
        .await
        .status
}

/// A new element of `client`.
async fn drawn(client: &mut Client, sid: Uuid, shape: Value) -> (Uuid, Value) {
    let id = Uuid::new_v4();
    let res = draw(client, sid, id, shape).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    (id, res.body)
}

async fn clear(client: &mut Client, sid: Uuid) -> Response {
    let path = format!("/api/servers/{sid}/whiteboard");
    client.send(Method::DELETE, &path, None).await
}

async fn board(client: &mut Client, sid: Uuid, since: i64) -> Value {
    let path = format!("/api/servers/{sid}/whiteboard?since={since}");
    let res = client.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

fn ids(page: &Value, list: &str) -> Vec<Uuid> {
    page[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|element| element["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

/// A socket with the board open, and the board's revision it was told.
async fn at_board(addr: std::net::SocketAddr, client: &Client, sid: Uuid) -> (Ws, Value) {
    let mut ws = connect(addr, client).await;
    send(&mut ws, json!({"op": "wb", "s": sid, "on": true})).await;
    let open = until(&mut ws, |f| f["op"] == "wb").await;
    assert_eq!(open["on"], true, "{open}");
    (ws, open["n"].clone())
}

async fn point(ws: &mut Ws, sid: Uuid, x: i32, y: i32) {
    send(ws, json!({"op": "wbc", "s": sid, "x": x, "y": y})).await;
}

async fn set_rights(ada: &mut Client, sid: Uuid, rights: &[&str]) {
    let body = json!({ "member_permissions": rights });
    ok(ada, Method::PATCH, &format!("/api/servers/{sid}"), body).await;
}

/// `count` elements of `author`, as if drawn one after the other.
async fn fill(pool: &PgPool, sid: Uuid, author: &str, count: i64) {
    sqlx::query("INSERT INTO server_whiteboards (server_id, revision) VALUES ($1, $2)")
        .bind(sid)
        .bind(count)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO whiteboard_elements (server_id, id, author_id, kind, data, z, revision) \
         SELECT $1, gen_random_uuid(), $2::uuid, 'rect', $3, n, n FROM generate_series(1, $4) n",
    )
    .bind(sid)
    .bind(author)
    .bind(rect(0)["data"].clone())
    .bind(count)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_has_the_board_open_hears_every_change(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let (mut bob_ws, n) = at_board(addr, &bob, sid).await;
    assert_eq!(n, 0);
    // Cara follows the server without the board, like an older client.
    let mut cara_ws = connect(addr, &cara).await;
    send(&mut cara_ws, json!({"op": "s", "s": sid})).await;
    until(&mut cara_ws, |f| f["op"] == "ok").await;

    let (id, made) = drawn(&mut ada, sid, rect(1)).await;
    assert_eq!(made["author_id"], ada.user_id());
    assert_eq!(made["kind"], "rect");
    assert_eq!(made["data"], rect(1)["data"]);
    let frame = until(&mut bob_ws, |f| f["op"] == "wb").await;
    assert_eq!(frame, json!({"op": "wb", "s": sid, "n": 1, "set": made}));

    let moved = client_patch(&mut ada, sid, id, rect(2)).await;
    assert_eq!(moved.status, StatusCode::OK);
    assert_eq!(moved.body["z"], made["z"]);
    let frame = until(&mut bob_ws, |f| f["op"] == "wb").await;
    assert_eq!(
        frame,
        json!({"op": "wb", "s": sid, "n": 2, "set": moved.body})
    );

    assert_eq!(erase(&mut ada, sid, id).await, StatusCode::NO_CONTENT);
    let frame = until(&mut bob_ws, |f| f["op"] == "wb").await;
    assert_eq!(frame, json!({"op": "wb", "s": sid, "n": 3, "del": id}));
    // Again: nothing changes and nobody hears of it.
    assert_eq!(erase(&mut ada, sid, id).await, StatusCode::NO_CONTENT);
    assert_eq!(
        client_patch(&mut ada, sid, id, rect(3)).await.status,
        StatusCode::NOT_FOUND
    );

    // Undone: back in its old place.
    let back = draw(&mut ada, sid, id, rect(2)).await;
    assert_eq!(back.body["z"], made["z"]);
    assert_eq!(back.body["revision"], 4);
    until(&mut bob_ws, |f| f["op"] == "wb" && f["n"] == 4).await;

    // What changed since a revision, removals too.
    let (other, _) = drawn(&mut bob, sid, note("Hallo\nTeam")).await;
    erase(&mut bob, sid, other).await;
    let page = board(&mut bob, sid, 4).await;
    assert_eq!(page["revision"], 6);
    assert_eq!(page["more"], false);
    assert_eq!(page["limit"], MAX_ELEMENTS);
    assert!(ids(&page, "elements").is_empty());
    assert_eq!(ids(&page, "removed"), [other]);
    assert_eq!(ids(&board(&mut bob, sid, 0).await, "elements"), [id]);

    // Cleared, for everyone who looks.
    assert_eq!(clear(&mut ada, sid).await.status, StatusCode::NO_CONTENT);
    let frame = until(&mut bob_ws, |f| f["op"] == "wb" && f["n"] == 7).await;
    assert_eq!(frame, json!({"op": "wb", "s": sid, "n": 7, "reset": true}));
    let page = board(&mut bob, sid, 6).await;
    assert_eq!((&page["revision"], &page["floor"]), (&json!(7), &json!(7)));
    assert!(ids(&page, "elements").is_empty());

    // The one without the board got none of it.
    send(&mut cara_ws, json!({"op": "wb", "s": sid, "on": true})).await;
    let (first, _) = until_skipping(&mut cara_ws, |f| f["op"] == "wb").await;
    assert_eq!(first, json!({"op": "wb", "s": sid, "n": 7, "on": true}));
}

async fn client_patch(client: &mut Client, sid: Uuid, id: Uuid, shape: Value) -> Response {
    client
        .send(Method::PATCH, &element(sid, id), Some(shape))
        .await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_change_their_own_and_managers_remove_anything(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        mut cara,
        sid,
    } = team(&pool).await;
    let mut eve = register(&pool, "eve").await;
    let (id, _) = drawn(&mut bob, sid, rect(1)).await;

    for method in [Method::PUT, Method::PATCH] {
        let res = cara.send(method, &element(sid, id), Some(rect(9))).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    }
    assert_eq!(erase(&mut cara, sid, id).await, StatusCode::FORBIDDEN);
    assert_eq!(clear(&mut bob, sid).await.status, StatusCode::FORBIDDEN);
    let mine = client_patch(&mut ada, sid, id, rect(9)).await;
    assert_eq!(mine.status, StatusCode::FORBIDDEN, "not even the owner's");

    // No member: no such server.
    let path = format!("/api/servers/{sid}/whiteboard");
    let res = eve.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = draw(&mut eve, sid, Uuid::new_v4(), rect(1)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // Without the right to write one still looks.
    set_rights(&mut ada, sid, &["view_channels"]).await;
    let res = draw(&mut bob, sid, Uuid::new_v4(), rect(1)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    assert_eq!(erase(&mut bob, sid, id).await, StatusCode::FORBIDDEN);
    assert_eq!(ids(&board(&mut bob, sid, 0).await, "elements"), [id]);

    // Managing the server is enough to tidy up.
    set_rights(&mut ada, sid, &["view_channels", "manage_server"]).await;
    assert_eq!(erase(&mut cara, sid, id).await, StatusCode::NO_CONTENT);
    set_rights(&mut ada, sid, &["view_channels", "send_messages"]).await;
    drawn(&mut bob, sid, rect(1)).await;
    set_rights(&mut ada, sid, &["view_channels", "manage_server"]).await;
    assert_eq!(clear(&mut cara, sid).await.status, StatusCode::NO_CONTENT);
    // An empty board is not cleared again.
    assert_eq!(clear(&mut cara, sid).await.status, StatusCode::NO_CONTENT);
    let log = format!("/api/servers/{sid}/audit");
    let log = ok(&mut ada, Method::GET, &log, Value::Null).await;
    let cleared = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["action"] == "server.whiteboard_clear")
        .count();
    assert_eq!(cleared, 1, "{log}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_full_board_takes_nothing_new_and_loses_nothing(pool: PgPool) {
    let Team {
        ada, mut bob, sid, ..
    } = team(&pool).await;
    fill(&pool, sid, ada.user_id(), MAX_ELEMENTS - 1).await;

    let (last, _) = drawn(&mut bob, sid, rect(1)).await;
    let res = draw(&mut bob, sid, Uuid::new_v4(), rect(2)).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "whiteboard_full");
    // What is there still changes, and room is made by removing.
    let res = draw(&mut bob, sid, last, rect(3)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    erase(&mut bob, sid, last).await;
    drawn(&mut bob, sid, rect(4)).await;

    // Read page by page, everything comes once.
    let mut since = 0;
    let mut seen = std::collections::HashSet::new();
    let mut pages = 0;
    loop {
        let page = board(&mut bob, sid, since).await;
        let found = ids(&page, "elements");
        assert!(found.len() as i64 <= PAGE);
        for id in found {
            assert!(seen.insert(id), "{id} came twice");
        }
        pages += 1;
        since = page["revision"].as_i64().unwrap();
        if page["more"] == false {
            break;
        }
    }
    assert_eq!(seen.len() as i64, MAX_ELEMENTS);
    assert_eq!(pages, MAX_ELEMENTS / PAGE + 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_element_keeps_to_the_board_and_its_limits(pool: PgPool) {
    let Team { mut bob, sid, .. } = team(&pool).await;
    let longest = [vec![-100_000; 1000], vec![100_000; 1000]].concat();
    let fine = [
        pen(vec![5, 5]),
        pen(longest.clone()),
        note(&"ä".repeat(500)),
        json!({"kind": "arrow", "data":
            {"color": "violet", "size": "l", "x": 0, "y": 0, "x2": -5, "y2": 100_000}}),
    ];
    for shape in fine {
        drawn(&mut bob, sid, shape).await;
    }
    let refused = [
        pen(vec![]),
        pen(vec![1, 2, 3]),
        pen([longest, vec![0, 0]].concat()),
        pen(vec![0, 100_001]),
        note(" \n"),
        note(&"a".repeat(501)),
        note("a\u{0}"),
        json!({"kind": "rect", "data":
            {"color": "red", "size": "m", "x": 99_999, "y": 0, "w": 2, "h": 1}}),
        json!({"kind": "rect", "data":
            {"color": "red", "size": "m", "x": 1, "y": 0, "w": 0, "h": 1}}),
    ];
    for shape in refused {
        let res = draw(&mut bob, sid, Uuid::new_v4(), shape.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{shape}");
        assert_eq!(res.body["fields"]["data"], "invalid");
    }
    let unknown = [
        json!({"kind": "picture", "data": {}}),
        json!({"kind": "note", "data": {"color": "#fff", "x": 0, "y": 0, "text": "a"}}),
    ];
    for shape in unknown {
        let res = draw(&mut bob, sid, Uuid::new_v4(), shape).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.body);
    }
    let page = board(&mut bob, sid, 0).await;
    assert_eq!(ids(&page, "elements").len(), 4);
    assert_eq!(page["revision"], 4);
}

/// Removals are forgotten after an hour; who was away longer reads anew.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn old_removals_raise_the_floor(pool: PgPool) {
    let Team { mut bob, sid, .. } = team(&pool).await;
    let (first, _) = drawn(&mut bob, sid, rect(1)).await;
    let (second, _) = drawn(&mut bob, sid, rect(2)).await;
    erase(&mut bob, sid, first).await;
    assert_eq!(board(&mut bob, sid, 0).await["floor"], 0);
    sqlx::query(
        "UPDATE whiteboard_elements SET deleted_at = now() - interval '61 minutes' WHERE id = $1",
    )
    .bind(first)
    .execute(&pool)
    .await
    .unwrap();
    erase(&mut bob, sid, second).await;
    let page = board(&mut bob, sid, 0).await;
    assert_eq!(page["floor"], 3);
    assert_eq!(page["revision"], 4);
    assert_eq!(ids(&page, "removed"), [second]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cursors_reach_only_those_at_the_board(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        cara,
        sid,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let (mut ada_ws, _) = at_board(addr, &ada, sid).await;
    let (mut bob_ws, _) = at_board(addr, &bob, sid).await;
    let mut cara_ws = connect(addr, &cara).await;
    send(&mut cara_ws, json!({"op": "s", "s": sid})).await;
    until(&mut cara_ws, |f| f["op"] == "ok").await;

    // Cara points without the board open: nobody sees it.
    point(&mut cara_ws, sid, 1, 1).await;
    point(&mut ada_ws, sid, 12, -40).await;
    let (seen, _) = until_skipping(&mut bob_ws, |f| f["op"] == "wbc").await;
    assert_eq!(
        seen,
        json!({"op": "wbc", "s": sid, "u": ada.user_id(), "x": 12, "y": -40})
    );

    // A burst: at most one each 100 ms goes out.
    let begun = std::time::Instant::now();
    for x in 0..10 {
        point(&mut ada_ws, sid, x, 0).await;
    }
    send(&mut ada_ws, json!({"op": "wb", "s": sid, "on": false})).await;
    let gone = json!({"op": "wbc", "s": sid, "u": ada.user_id()});
    let (_, moves) = until_skipping(&mut bob_ws, |f| *f == gone).await;
    let took = begun.elapsed().as_millis() as usize;
    let moves = moves.iter().filter(|f| f["op"] == "wbc").count();
    assert!(moves <= took / 100 + 1, "{moves} in {took} ms");

    // Closed: neither changes nor cursors, and pointing does nothing.
    let id = drawn(&mut ada, sid, rect(1)).await.0;
    until(&mut bob_ws, |f| f["set"]["id"] == json!(id)).await;
    point(&mut ada_ws, sid, 5, 5).await;
    send(&mut ada_ws, json!({"op": "wb", "s": sid, "on": true})).await;
    let (_, before) = until_skipping(&mut ada_ws, |f| f["op"] == "wb" && f["on"] == true).await;
    assert!(before.iter().all(|f| f["op"] != "wb"), "{before:?}");

    // Losing the socket takes the cursor away as well.
    drop(ada_ws);
    until(&mut bob_ws, |f| *f == gone).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_sees_an_invisible_or_blocking_person_point(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        mut cara,
        sid,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let block = format!("/api/users/me/blocks/{}", bob.user_id());
    let res = cara.send(Method::PUT, &block, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    let (mut ada_ws, _) = at_board(addr, &ada, sid).await;
    let (mut bob_ws, _) = at_board(addr, &bob, sid).await;
    let (mut cara_ws, _) = at_board(addr, &cara, sid).await;

    point(&mut cara_ws, sid, 1, 1).await;
    until(&mut ada_ws, |f| {
        f["op"] == "wbc" && f["u"] == cara.user_id()
    })
    .await;
    let invisible = json!({"mode": "invisible"});
    ok(&mut ada, Method::PUT, "/api/me/presence", invisible).await;
    point(&mut ada_ws, sid, 2, 2).await;
    // Bob's own cursor comes back to him after both.
    until(&mut ada_ws, |f| f["op"] == "pm").await;
    point(&mut bob_ws, sid, 3, 3).await;
    let (own, before) = until_skipping(&mut bob_ws, |f| f["op"] == "wbc").await;
    assert_eq!(own["u"], bob.user_id(), "{before:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_loses_the_server_loses_the_board(pool: PgPool) {
    let Team {
        mut ada,
        bob,
        cara,
        sid,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let (mut bob_ws, _) = at_board(addr, &bob, sid).await;
    let (mut cara_ws, _) = at_board(addr, &cara, sid).await;
    let kick = format!("/api/servers/{sid}/kick");
    let res = ada
        .send(Method::POST, &kick, Some(json!({"user_id": bob.user_id()})))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    until(&mut bob_ws, |f| f["op"] == "err" && f["e"] == "not_found").await;
    drawn(&mut ada, sid, rect(1)).await;
    until(&mut cara_ws, |f| f["op"] == "wb").await;
    let leaked = within(&mut bob_ws, Duration::from_millis(300), |f| f["op"] == "wb").await;
    assert_eq!(leaked, None);
    send(&mut bob_ws, json!({"op": "wb", "s": sid, "on": true})).await;
    let refused = until(&mut bob_ws, |f| f["op"] == "err").await;
    assert_eq!(
        refused,
        json!({"op": "err", "e": "not_found", "r": "whiteboard", "s": sid})
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_account_takes_its_elements_along(pool: PgPool) {
    let Team {
        mut ada,
        mut bob,
        cara,
        sid,
    } = team(&pool).await;
    let (addr, state) = common::serve_ws(pool.clone()).await;
    drawn(&mut bob, sid, rect(1)).await;
    let (kept, _) = drawn(&mut ada, sid, rect(2)).await;
    let (gone, _) = drawn(&mut bob, sid, note("weg")).await;
    erase(&mut bob, sid, gone).await;
    let (mut cara_ws, _) = at_board(addr, &cara, sid).await;

    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let mut tx = pool.begin().await.unwrap();
    deletion::mark_deleted(&mut tx, bob_id, true).await.unwrap();
    tx.commit().await.unwrap();
    assert!(deletion::purge(&state, bob_id).await.unwrap());

    let reset = until(&mut cara_ws, |f| f["op"] == "wb").await;
    assert_eq!(reset, json!({"op": "wb", "s": sid, "n": 5, "reset": true}));
    let page = board(&mut ada, sid, 0).await;
    assert_eq!(ids(&page, "elements"), [kept]);
    assert!(ids(&page, "removed").is_empty());
    assert_eq!(page["floor"], 5);
}
