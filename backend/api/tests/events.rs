//! Server events (GEL-280): who sees, plans and changes one, who is going,
//! and what those going hear when it starts, moves or is cancelled.

use crate::common;

use std::net::SocketAddr;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, TimeDelta, Utc};
use common::ws::{self, Ws, connect_to, until};
use common::{Client, Response, SESSION};
use gelabber_api::AppState;
use gelabber_api::servers::events::{MAX, delete_old, start_due};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.com", name.to_lowercase());
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The tests run the passes themselves.
fn by_hand(mut state: AppState) -> AppState {
    state.workers.events = None;
    state
}

struct World {
    /// Owns the server.
    ada: Client,
    /// Ordinary members.
    bob: Client,
    cleo: Client,
    server: String,
    /// A voice channel everyone sees.
    lounge: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "Ada").await;
    let mut bob = person(state, "Bob").await;
    let mut cleo = person(state, "Cleo").await;
    let made = call(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({ "name": "Club" }),
    )
    .await;
    let server = text(&made.body["id"]);
    let lounge = channel(&mut ada, &server, "Lounge", "voice").await;
    for guest in [&mut bob, &mut cleo] {
        let invites = format!("/api/servers/{server}/invites");
        let invite = call(&mut ada, Method::POST, &invites, json!({})).await;
        let code = text(&invite.body["code"]);
        let joined = send(guest, Method::POST, &format!("/api/invites/{code}/join")).await;
        assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    }
    World {
        ada,
        bob,
        cleo,
        server,
        lounge,
    }
}

fn text(value: &Value) -> String {
    value.as_str().expect("a string").to_owned()
}

fn uuid(id: &str) -> Uuid {
    id.parse().expect("a UUID")
}

async fn call(client: &mut Client, method: Method, path: &str, body: Value) -> Response {
    client.send(method, path, Some(body)).await
}

async fn send(client: &mut Client, method: Method, path: &str) -> Response {
    client.send(method, path, None).await
}

async fn channel(owner: &mut Client, server: &str, name: &str, kind: &str) -> String {
    let path = format!("/api/servers/{server}/channels");
    let made = call(
        owner,
        Method::POST,
        &path,
        json!({ "name": name, "kind": kind }),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    text(&made.body["id"])
}

fn ahead(hours: i64) -> DateTime<Utc> {
    Utc::now() + TimeDelta::hours(hours)
}

fn game_night(channel: &str, starts_at: DateTime<Utc>) -> Value {
    json!({
        "title": "Game night",
        "description": "Bring snacks",
        "channel_id": channel,
        "starts_at": starts_at,
    })
}

async fn plan(client: &mut Client, server: &str, body: Value) -> String {
    let path = format!("/api/servers/{server}/events");
    let made = call(client, Method::POST, &path, body).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    text(&made.body["id"])
}

async fn list(client: &mut Client, server: &str) -> Vec<Value> {
    let list = send(
        client,
        Method::GET,
        &format!("/api/servers/{server}/events"),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    list.body["events"].as_array().unwrap().clone()
}

async fn titles(client: &mut Client, server: &str) -> Vec<String> {
    let events = list(client, server).await;
    events.iter().map(|e| text(&e["title"])).collect()
}

async fn go(client: &mut Client, event: &str) -> Value {
    let marked = send(client, Method::PUT, &format!("/api/events/{event}/going")).await;
    assert_eq!(marked.status, StatusCode::OK, "{}", marked.body);
    marked.body
}

/// Moves the event's times back by `hours`, as if they had passed.
async fn hours_later(pool: &PgPool, event: &str, hours: i32) {
    sqlx::query(
        "UPDATE server_events SET starts_at = starts_at - make_interval(hours => $2), \
             ends_at = ends_at - make_interval(hours => $2) WHERE id = $1",
    )
    .bind(uuid(event))
    .bind(hours)
    .execute(pool)
    .await
    .unwrap();
}

/// A socket of a client that knows events.
async fn socket(addr: SocketAddr, client: &Client) -> Ws {
    connect_to(addr, "/ws?knows=events", Some(&client.jar[SESSION]), None).await
}

async fn notice(ws: &mut Ws) -> Value {
    until(ws, |f| f["op"] == "ev").await["n"].clone()
}

/// The marker frame of `person`'s sockets: what was sent to them before it
/// has arrived, so the frames skipped on the way are all there are.
async fn notices_so_far(state: &AppState, ws: &mut Ws, person: &Client) -> Vec<Value> {
    state
        .gateway
        .publish_user(
            uuid(person.user_id()),
            &gelabber_api::gateway::protocol::UserFrame::Nicknames,
        )
        .await
        .unwrap();
    let (_, before) = ws::until_skipping(ws, |f| f["op"] == "nn").await;
    before.into_iter().filter(|f| f["op"] == "ev").collect()
}

#[sqlx::test]
async fn an_event_is_planned_changed_and_cancelled(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        mut bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let path = format!("/api/servers/{server}/events");
    let refused = call(&mut bob, Method::POST, &path, game_night(&lounge, ahead(1))).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);

    let id = plan(&mut ada, &server, game_night(&lounge, ahead(2))).await;
    let sooner = json!({ "title": "Quiz", "channel_id": lounge, "starts_at": ahead(1) });
    plan(&mut ada, &server, sooner).await;
    assert_eq!(titles(&mut bob, &server).await, ["Quiz", "Game night"]);
    let seen = list(&mut bob, &server).await[1].clone();
    assert_eq!(seen["description"], "Bring snacks");
    assert_eq!(seen["channel_id"], lounge.as_str());
    assert_eq!(seen["ends_at"], Value::Null);
    assert_eq!(seen["creator"]["name"], "Ada");
    assert_eq!(seen["editable"], false);
    assert_eq!(list(&mut ada, &server).await[1]["editable"], true);

    let event = format!("/api/events/{id}");
    let mut changed = game_night(&lounge, ahead(3));
    changed["title"] = json!("Board games");
    changed["ends_at"] = json!(ahead(5));
    let refused = call(&mut bob, Method::PUT, &event, changed.clone()).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let refused = send(&mut bob, Method::DELETE, &event).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let saved = call(&mut ada, Method::PUT, &event, changed).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    assert_eq!(saved.body["title"], "Board games");
    assert!(saved.body["ends_at"].is_string());

    let gone = send(&mut ada, Method::DELETE, &event).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(titles(&mut bob, &server).await, ["Quiz"]);
    let again = send(&mut ada, Method::DELETE, &event).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

/// Whoever planned an event changes it while they are a member, also
/// without "Manage channels" by now; so does whoever holds that flag.
#[sqlx::test]
async fn its_creator_and_the_managers_change_an_event(pool: PgPool) {
    let state = by_hand(common::state(pool.clone()));
    let World {
        mut ada,
        mut bob,
        mut cleo,
        server,
        lounge,
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(2))).await;
    sqlx::query("UPDATE server_events SET created_by = $1")
        .bind(uuid(bob.user_id()))
        .execute(&pool)
        .await
        .unwrap();
    let event = format!("/api/events/{id}");
    for (client, status) in [
        (&mut bob, StatusCode::OK),
        (&mut ada, StatusCode::OK),
        (&mut cleo, StatusCode::FORBIDDEN),
    ] {
        let saved = call(client, Method::PUT, &event, game_night(&lounge, ahead(2))).await;
        assert_eq!(saved.status, status, "{}", saved.body);
    }
    let left = send(
        &mut bob,
        Method::POST,
        &format!("/api/servers/{server}/leave"),
    )
    .await;
    assert!(left.status.is_success(), "{}", left.body);
    let refused = send(&mut bob, Method::DELETE, &event).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn an_event_needs_a_title_a_time_ahead_and_a_voice_channel(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        server,
        lounge,
        ..
    } = world(&state).await;
    let chat = channel(&mut ada, &server, "chat", "text").await;
    let other = call(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({ "name": "Other" }),
    )
    .await;
    let elsewhere = channel(&mut ada, &text(&other.body["id"]), "There", "voice").await;
    let path = format!("/api/servers/{server}/events");
    let with = |field: &str, value: Value| {
        let mut body = game_night(&lounge, ahead(1));
        body[field] = value;
        body
    };
    for (body, field, code) in [
        (with("title", json!(" ")), "title", "required"),
        (with("title", json!("x".repeat(101))), "title", "too_long"),
        (
            with("description", json!("x".repeat(1001))),
            "description",
            "too_long",
        ),
        (with("starts_at", json!(ahead(-1))), "starts_at", "too_soon"),
        (with("ends_at", json!(ahead(0))), "ends_at", "too_soon"),
        (with("channel_id", json!(chat)), "channel_id", "invalid"),
        (
            with("channel_id", json!(elsewhere)),
            "channel_id",
            "invalid",
        ),
    ] {
        let refused = call(&mut ada, Method::POST, &path, body).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused.body["fields"], json!({ field: code }));
    }
    assert!(list(&mut ada, &server).await.is_empty());
}

#[sqlx::test]
async fn the_101st_event_is_refused(pool: PgPool) {
    let state = by_hand(common::state(pool.clone()));
    let World {
        mut ada,
        server,
        lounge,
        ..
    } = world(&state).await;
    let first = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    sqlx::query(
        "INSERT INTO server_events (server_id, channel_id, title, description, starts_at) \
         SELECT $1, $2, 'Filler', '', now() + interval '1 day' FROM generate_series(1, $3)",
    )
    .bind(uuid(&server))
    .bind(uuid(&lounge))
    .bind(MAX as i32 - 1)
    .execute(&pool)
    .await
    .unwrap();
    let path = format!("/api/servers/{server}/events");
    let refused = call(&mut ada, Method::POST, &path, game_night(&lounge, ahead(1))).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["error"], "events_full");
    // One that is over makes room.
    hours_later(&pool, &first, 4).await;
    plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
}

#[sqlx::test]
async fn everyone_marks_only_themselves_as_going(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        mut bob,
        mut cleo,
        server,
        lounge,
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    go(&mut bob, &id).await;
    // Once more changes nothing.
    let seen = go(&mut bob, &id).await;
    assert_eq!(
        (&seen["going"], &seen["going_count"]),
        (&json!(true), &json!(1))
    );
    go(&mut cleo, &id).await;

    let seen = list(&mut ada, &server).await[0].clone();
    assert_eq!(
        (&seen["going"], &seen["going_count"]),
        (&json!(false), &json!(2))
    );
    let names: Vec<&Value> = seen["people"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["name"])
        .collect();
    assert_eq!(names, ["Bob", "Cleo"]);

    let path = format!("/api/events/{id}/going");
    let seen = send(&mut bob, Method::DELETE, &path).await.body;
    assert_eq!(
        (&seen["going"], &seen["going_count"]),
        (&json!(false), &json!(1))
    );
    // Whoever leaves the server is not going any more.
    send(
        &mut cleo,
        Method::POST,
        &format!("/api/servers/{server}/leave"),
    )
    .await;
    assert_eq!(list(&mut ada, &server).await[0]["going_count"], 0);
}

/// An event in a limited voice channel does not exist for whoever does not
/// see the channel, neither in the list nor by its id nor as news.
#[sqlx::test]
async fn an_event_is_seen_where_its_channel_is(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        mut cleo,
        server,
        lounge,
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    go(&mut bob, &id).await;
    go(&mut cleo, &id).await;
    let limited = json!({ "limited": true, "role_ids": [], "member_ids": [cleo.user_id()] });
    let set = call(
        &mut ada,
        Method::PATCH,
        &format!("/api/channels/{lounge}"),
        limited,
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);

    assert!(list(&mut bob, &server).await.is_empty());
    assert_eq!(titles(&mut cleo, &server).await, ["Game night"]);
    let hidden = send(&mut bob, Method::PUT, &format!("/api/events/{id}/going")).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);

    let mut bobs = socket(addr, &bob).await;
    let mut cleos = socket(addr, &cleo).await;
    hours_later(&pool, &id, 1).await;
    start_due(&state).await.unwrap();
    assert_eq!(notice(&mut cleos).await["event"], id.as_str());
    assert!(notices_so_far(&state, &mut bobs, &bob).await.is_empty());

    // Nor does a manager who does not see it plan something there.
    let path = format!("/api/servers/{server}");
    let rights = json!({ "member_permissions": ["view_channels", "manage_channels"] });
    let set = call(&mut ada, Method::PATCH, &path, rights).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let path = format!("{path}/events");
    let refused = call(&mut bob, Method::POST, &path, game_night(&lounge, ahead(1))).await;
    assert_eq!(refused.body["fields"]["channel_id"], "invalid");
}

/// The list goes 30 days ahead; whoever may change a later event finds it.
#[sqlx::test]
async fn later_events_wait_and_past_ones_are_gone(pool: PgPool) {
    let state = by_hand(common::state(pool.clone()));
    let World {
        mut ada,
        mut bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let mut later = game_night(&lounge, ahead(24 * 40));
    later["title"] = json!("Later");
    plan(&mut ada, &server, later).await;
    let open = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    let mut long = game_night(&lounge, ahead(1));
    long["title"] = json!("Long night");
    long["ends_at"] = json!(ahead(9));
    let long = plan(&mut ada, &server, long).await;
    assert_eq!(titles(&mut ada, &server).await.len(), 3);
    assert_eq!(
        titles(&mut bob, &server).await,
        ["Game night", "Long night"]
    );

    // Both began two hours and a half ago; the one without an end is over.
    for id in [&open, &long] {
        hours_later(&pool, id, 3).await;
    }
    hours_later(&pool, &open, 1).await;
    assert_eq!(titles(&mut bob, &server).await, ["Long night"]);
    let over = send(&mut bob, Method::PUT, &format!("/api/events/{open}/going")).await;
    assert_eq!(over.status, StatusCode::NOT_FOUND);

    // 30 days after its end an event is deleted, not a day earlier.
    hours_later(&pool, &long, 24 * 30).await;
    hours_later(&pool, &open, 24 * 30).await;
    delete_old(&state).await.unwrap();
    let left: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM server_events WHERE starts_at < now()")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(left, [uuid(&long)]);
}

#[sqlx::test]
async fn a_start_is_announced_once_to_those_going(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        cleo,
        server,
        lounge,
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    go(&mut ada, &id).await;
    go(&mut bob, &id).await;
    let mut adas = socket(addr, &ada).await;
    let mut bobs = socket(addr, &bob).await;
    let mut cleos = socket(addr, &cleo).await;
    // A client of v0.31 hears nothing of events.
    let mut old = ws::connect(addr, &bob).await;

    start_due(&state).await.unwrap();
    assert!(
        notices_so_far(&state, &mut bobs, &bob).await.is_empty(),
        "not yet"
    );
    hours_later(&pool, &id, 1).await;
    // Two processes at once, and one after a restart.
    let (one, two) = tokio::join!(start_due(&state), start_due(&state));
    one.unwrap();
    two.unwrap();
    start_due(&state).await.unwrap();

    let seen = notices_so_far(&state, &mut bobs, &bob).await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    let news = &seen[0]["n"];
    assert_eq!(news["k"], "started");
    assert_eq!(news["event"], id.as_str());
    assert_eq!(news["title"], "Game night");
    assert_eq!(news["server"], server.as_str());
    assert_eq!(news["server_name"], "Club");
    assert_eq!(news["channel"], lounge.as_str());
    assert_eq!(news["voice"], "Lounge");
    assert_eq!(news["q"], Value::Null);
    assert_eq!(notices_so_far(&state, &mut adas, &ada).await.len(), 1);
    assert!(notices_so_far(&state, &mut cleos, &cleo).await.is_empty());
    let late = notices_so_far(&state, &mut old, &bob).await;
    assert!(late.is_empty(), "{late:?}");
}

/// Do not disturb and a muted server let the notice through without a sound.
#[sqlx::test]
async fn a_start_is_quiet_for_whoever_does_not_want_to_be_disturbed(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        mut cleo,
        server,
        lounge,
    } = world(&state).await;
    let dnd = json!({ "mode": "dnd", "duration": "1h" });
    call(&mut bob, Method::PUT, "/api/me/presence", dnd).await;
    let settings = format!("/api/servers/{server}/notification-settings");
    let muted = json!({ "level": null, "muted": true });
    call(&mut cleo, Method::PUT, &settings, muted).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    for client in [&mut bob, &mut cleo] {
        go(client, &id).await;
    }
    let mut bobs = socket(addr, &bob).await;
    let mut cleos = socket(addr, &cleo).await;
    hours_later(&pool, &id, 1).await;
    start_due(&state).await.unwrap();
    for ws in [&mut bobs, &mut cleos] {
        assert_eq!(notice(ws).await["q"], true);
    }
}

/// Moving the start and cancelling are news; a new title is not. The one
/// who did it is not told.
#[sqlx::test]
async fn those_going_hear_of_a_moved_and_a_cancelled_event(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    go(&mut ada, &id).await;
    go(&mut bob, &id).await;
    let mut adas = socket(addr, &ada).await;
    let mut bobs = socket(addr, &bob).await;
    let event = format!("/api/events/{id}");

    let mut body = game_night(&lounge, ahead(1));
    body["title"] = json!("Board games");
    body["starts_at"] = list(&mut ada, &server).await[0]["starts_at"].clone();
    call(&mut ada, Method::PUT, &event, body.clone()).await;
    assert!(notices_so_far(&state, &mut bobs, &bob).await.is_empty());

    // It began, then moves: its new start is announced again.
    hours_later(&pool, &id, 1).await;
    start_due(&state).await.unwrap();
    assert_eq!(notice(&mut bobs).await["k"], "started");
    body["starts_at"] = json!(ahead(1));
    let moved = call(&mut ada, Method::PUT, &event, body).await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
    let news = notice(&mut bobs).await;
    assert_eq!(news["k"], "moved");
    assert_eq!(news["starts_at"], moved.body["starts_at"]);
    hours_later(&pool, &id, 1).await;
    start_due(&state).await.unwrap();
    assert_eq!(notice(&mut bobs).await["k"], "started");

    send(&mut ada, Method::DELETE, &event).await;
    let news = notice(&mut bobs).await;
    assert_eq!(
        (&news["k"], &news["title"]),
        (&json!("cancelled"), &json!("Board games"))
    );
    let own = notices_so_far(&state, &mut adas, &ada).await;
    let own: Vec<&Value> = own.iter().map(|f| &f["n"]["k"]).collect();
    assert_eq!(own, ["started", "started"]);
}

#[sqlx::test]
async fn a_cancelled_event_never_starts(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    go(&mut bob, &id).await;
    let mut bobs = socket(addr, &bob).await;
    hours_later(&pool, &id, 1).await;
    // Deleting the voice channel cancels what was planned there.
    let gone = send(&mut ada, Method::DELETE, &format!("/api/channels/{lounge}")).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    start_due(&state).await.unwrap();
    let seen = notices_so_far(&state, &mut bobs, &bob).await;
    let seen: Vec<&Value> = seen.iter().map(|f| &f["n"]["k"]).collect();
    assert_eq!(seen, ["cancelled"]);
    assert!(list(&mut ada, &server).await.is_empty());
}

/// Whoever follows the server hears that its events changed, and nothing
/// that would tell of one in a channel they do not see. A client of v0.31
/// hears nothing, neither live nor when it catches up.
#[sqlx::test]
async fn a_change_reaches_the_clients_that_know_events(pool: PgPool) {
    let state = by_hand(common::ws_state(pool));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let mut new = socket(addr, &bob).await;
    let mut old = ws::connect(addr, &bob).await;
    let mut start = Value::Null;
    for ws in [&mut new, &mut old] {
        ws::send(ws, json!({ "op": "s", "s": server })).await;
        start = until(ws, |f| f["op"] == "ok").await;
    }
    plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    let changed = json!({ "k": "ev" });
    let seen = ws::server_deltas(&state, &mut new, uuid(&server)).await;
    assert_eq!(seen, std::slice::from_ref(&changed));
    let seen = ws::server_deltas(&state, &mut old, uuid(&server)).await;
    assert!(!seen.contains(&changed), "{seen:?}");

    // Both missed it and subscribe again from where they were.
    for (path, told) in [("/ws?knows=events", true), ("/ws", false)] {
        let mut back = connect_to(addr, path, Some(&bob.jar[SESSION]), None).await;
        let again = json!({ "op": "s", "s": server, "n": start["n"], "ep": start["ep"] });
        ws::send(&mut back, again).await;
        let (_, before) = ws::until_skipping(&mut back, |f| f["op"] == "ok").await;
        let replayed = before.iter().any(|f| f["op"] == "e" && f["d"] == changed);
        assert_eq!(replayed, told, "{path}: {before:?}");
    }
}

/// A deleted account is not going any more; what it planned stays, without
/// its name.
#[sqlx::test]
async fn a_deleted_accounts_events_stay_without_its_name(pool: PgPool) {
    let mut state = by_hand(common::state(pool.clone()));
    state.account_deletion_grace_days = 0;
    let World {
        mut ada,
        mut bob,
        server,
        lounge,
        ..
    } = world(&state).await;
    let id = plan(&mut ada, &server, game_night(&lounge, ahead(1))).await;
    sqlx::query("UPDATE server_events SET created_by = $1")
        .bind(uuid(bob.user_id()))
        .execute(&pool)
        .await
        .unwrap();
    go(&mut bob, &id).await;
    assert_eq!(list(&mut ada, &server).await[0]["creator"]["name"], "Bob");
    let deleted = call(
        &mut bob,
        Method::DELETE,
        "/api/me",
        json!({ "password": "test-pass-123", "keep_messages": true }),
    )
    .await;
    assert!(deleted.status.is_success(), "{}", deleted.body);
    let seen = list(&mut ada, &server).await[0].clone();
    assert_eq!(seen["creator"], Value::Null);
    assert_eq!(seen["going_count"], 0);
}
