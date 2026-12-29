//! Raid protection (GEL-157): the waiting period for new members and the
//! pause of joins and new DMs. Time passes by moving the rows' timestamps.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;

const PASSWORD: &str = "test-pass-123";

/// With the directory on, for the joins through it.
pub(crate) fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.directory = true;
    state
}

pub(crate) async fn user(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// A new server's detail.
pub(crate) async fn create_server(owner: &mut Client, name: &str) -> Value {
    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

pub(crate) fn id(server: &Value) -> String {
    server["id"].as_str().unwrap().to_owned()
}

pub(crate) fn channel(server: &Value, kind: &str) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == kind)
        .expect("channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(crate) async fn invite(owner: &mut Client, server_id: &str) -> String {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

pub(crate) async fn join(client: &mut Client, code: &str) -> common::Response {
    client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await
}

pub(crate) async fn preview(client: &mut Client, code: &str) -> common::Response {
    client
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await
}

pub(crate) async fn member_of(owner: &mut Client, client: &mut Client, server_id: &str) {
    let code = invite(owner, server_id).await;
    let res = join(client, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

pub(crate) async fn put_safety(
    client: &mut Client,
    server_id: &str,
    body: Value,
) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/safety"),
            Some(body),
        )
        .await
}

async fn pause(client: &mut Client, server_id: &str, body: Value) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/joins-pause"),
            Some(body),
        )
        .await
}

async fn resume(client: &mut Client, server_id: &str) -> common::Response {
    client
        .send(
            Method::DELETE,
            &format!("/api/servers/{server_id}/joins-pause"),
            None,
        )
        .await
}

pub(crate) async fn view(client: &mut Client, server_id: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

pub(crate) async fn post(client: &mut Client, channel_id: &str, content: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": content })),
        )
        .await
}

pub(crate) async fn react(client: &mut Client, message_id: &str) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/messages/{message_id}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await
}

pub(crate) async fn media_ticket(client: &mut Client, channel_id: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/media-ticket"),
            None,
        )
        .await
}

/// Gives the member one custom role with `permissions` (names), or takes
/// every role away with `None`.
pub(crate) async fn set_role(
    owner: &mut Client,
    server_id: &str,
    user_id: &str,
    permissions: Option<Value>,
) {
    let role_ids = match permissions {
        Some(permissions) => {
            let res = owner
                .send(
                    Method::POST,
                    &format!("/api/servers/{server_id}/roles"),
                    Some(
                        json!({ "name": "Stammgast", "color": "blue", "permissions": permissions }),
                    ),
                )
                .await;
            assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
            json!([res.body["id"]])
        }
        None => json!([]),
    };
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/members/{user_id}/roles"),
            Some(json!({ "role_ids": role_ids })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Moves the member's join `minutes` into the past.
async fn joined_ago(pool: &PgPool, server_id: &str, user_id: &str, minutes: i32) {
    sqlx::query(
        "UPDATE server_members SET joined_at = now() - make_interval(mins => $3) \
         WHERE server_id = $1::uuid AND user_id = $2::uuid",
    )
    .bind(server_id)
    .bind(user_id)
    .bind(minutes)
    .execute(pool)
    .await
    .unwrap();
}

pub(crate) fn assert_refused(res: &common::Response, code: &str, what: &str) {
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{what}: {}", res.body);
    assert_eq!(res.body["error"], code, "{what}: {}", res.body);
}

fn assert_waiting(res: &common::Response, until: &Value, what: &str) {
    assert_refused(res, "waiting_period", what);
    assert_eq!(&res.body["until"], until, "{what}");
    assert_eq!(res.body["message"], "You can write in this server soon.");
}

fn time(value: &Value) -> chrono::DateTime<chrono::Utc> {
    value.as_str().expect("a time").parse().unwrap()
}

/// GEL-157: a new member neither writes, reacts nor gets a media ticket
/// until the waiting period ends; their flags stay granted, the owner never
/// waits, and once the time has passed everything works without a refetch.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_member_waits_before_writing_reacting_and_voice(pool: PgPool) {
    let state = state(pool.clone());
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text, voice) = (
        id(&server),
        channel(&server, "text"),
        channel(&server, "voice"),
    );
    let res = put_safety(&mut owner, &server_id, json!({ "wait_minutes": 10 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let code = invite(&mut owner, &server_id).await;
    let joined = join(&mut bob, &code).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let until = joined.body["waiting_until"].clone();
    let joined_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT joined_at FROM server_members WHERE server_id = $1::uuid AND user_id = $2::uuid",
    )
    .bind(&server_id)
    .bind(bob.user_id())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(time(&until), joined_at + chrono::TimeDelta::minutes(10));

    let theirs = post(&mut owner, &text, "Willkommen").await;
    assert_eq!(theirs.status, StatusCode::CREATED, "the owner never waits");
    let theirs = theirs.body["id"].as_str().unwrap().to_owned();
    assert_waiting(&post(&mut bob, &text, "Hallo").await, &until, "send");
    assert_waiting(&react(&mut bob, &theirs).await, &until, "react");
    assert_waiting(&media_ticket(&mut bob, &voice).await, &until, "ticket");
    let seen = view(&mut bob, &server_id).await;
    assert_eq!(seen["waiting_until"], until);
    assert!(
        seen["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("send_messages")),
        "the grant stays: {seen}"
    );
    assert_eq!(
        view(&mut owner, &server_id).await["waiting_until"],
        Value::Null
    );

    joined_ago(&pool, &server_id, bob.user_id(), 11).await;
    let sent = post(&mut bob, &text, "Hallo").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let reacted = react(&mut bob, &theirs).await;
    assert_eq!(reacted.status, StatusCode::OK, "{}", reacted.body);
    let ticket = media_ticket(&mut bob, &voice).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    assert_eq!(
        view(&mut bob, &server_id).await["waiting_until"],
        Value::Null
    );
}

/// GEL-157: the wait ends at the later of the two settings; an older
/// account, a custom role or the time passing each end it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_account_age_a_role_and_the_time_decide_the_wait(pool: PgPool) {
    let state = state(pool.clone());
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    let res = put_safety(
        &mut owner,
        &server_id,
        json!({ "wait_minutes": 5, "min_account_age_days": 1 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    member_of(&mut owner, &mut bob, &server_id).await;
    let bob_id = bob.user_id().to_owned();

    let created: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT created_at FROM users WHERE id = $1::uuid")
            .bind(&bob_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let res = post(&mut bob, &text, "x").await;
    assert_refused(&res, "waiting_period", "a new account");
    assert_eq!(
        time(&res.body["until"]),
        created + chrono::TimeDelta::days(1)
    );

    sqlx::query("UPDATE users SET created_at = now() - interval '2 days' WHERE id = $1::uuid")
        .bind(&bob_id)
        .execute(&pool)
        .await
        .unwrap();
    let res = post(&mut bob, &text, "x").await;
    assert_refused(&res, "waiting_period", "an old account, but just joined");
    assert!(time(&res.body["until"]) < created + chrono::TimeDelta::hours(1));

    set_role(&mut owner, &server_id, &bob_id, Some(json!([]))).await;
    let sent = post(&mut bob, &text, "mit Rolle").await;
    assert_eq!(
        sent.status,
        StatusCode::CREATED,
        "a role ends it: {}",
        sent.body
    );
    assert_eq!(
        view(&mut bob, &server_id).await["waiting_until"],
        Value::Null
    );

    set_role(&mut owner, &server_id, &bob_id, None).await;
    assert_refused(
        &post(&mut bob, &text, "x").await,
        "waiting_period",
        "role taken",
    );
    joined_ago(&pool, &server_id, &bob_id, 6).await;
    let sent = post(&mut bob, &text, "endlich").await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
}

/// GEL-157: switching the waiting period on cuts the voice seat of a member
/// who now waits, and the gateway refuses their join with
/// `waiting_period` until it is off again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_waiting_member_neither_keeps_nor_takes_a_voice_seat(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, voice) = (id(&server), channel(&server, "voice"));
    let sid: uuid::Uuid = server_id.parse().unwrap();
    member_of(&mut owner, &mut bob, &server_id).await;
    let mut ws = common::ws::connect(addr, &bob).await;
    let sig_join = json!({ "op": "sig", "t": "j", "s": server_id, "c": voice });
    common::ws::send(&mut ws, sig_join.clone()).await;
    common::ws::until(&mut ws, |f| f["op"] == "sig" && f["t"] == "j").await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);

    let res = put_safety(&mut owner, &server_id, json!({ "wait_minutes": 60 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    common::ws::send(&mut ws, sig_join.clone()).await;
    let err = common::ws::until(&mut ws, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "waiting_period", "{err}");
    assert_eq!(err["c"], voice.as_str());

    let res = put_safety(&mut owner, &server_id, json!({})).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    common::ws::send(&mut ws, sig_join).await;
    common::ws::until(&mut ws, |f| f["op"] == "sig" && f["t"] == "j").await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
}

/// GEL-157: the waiting settings take only the offered values, need
/// `manage_server`, and their changes are logged with the other safety
/// fields.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_waiting_settings_are_validated_and_logged(pool: PgPool) {
    let state = state(pool);
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let server_id = id(&server);
    member_of(&mut owner, &mut bob, &server_id).await;

    for (body, field) in [
        (json!({ "wait_minutes": 7 }), "wait_minutes"),
        (json!({ "wait_minutes": "5" }), "wait_minutes"),
        (json!({ "min_account_age_days": 3 }), "min_account_age_days"),
        (
            json!({ "min_account_age_days": 1.5 }),
            "min_account_age_days",
        ),
    ] {
        let res = put_safety(&mut owner, &server_id, body.clone()).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}: {}",
            res.body
        );
        assert_eq!(res.body["fields"][field], "invalid", "{body}");
    }
    let res = put_safety(&mut bob, &server_id, json!({ "wait_minutes": 5 })).await;
    assert_refused(&res, "forbidden", "a plain member");

    let res = put_safety(
        &mut owner,
        &server_id,
        json!({ "wait_minutes": 1440, "min_account_age_days": 7 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["wait_minutes"], 1440);
    assert_eq!(res.body["min_account_age_days"], 7);
    assert_eq!(res.body["joins_pause"], Value::Null);
    let read = owner
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/safety"),
            None,
        )
        .await;
    assert_eq!(read.body["wait_minutes"], 1440, "{}", read.body);
    assert_eq!(read.body["min_account_age_days"], 7);
    let res = put_safety(&mut owner, &server_id, json!({ "wait_minutes": 5 })).await;
    assert_eq!(
        res.body["min_account_age_days"],
        Value::Null,
        "absent is off"
    );

    let log = crate::server_audit::entries(&mut owner, &server_id, "server").await;
    let changes: Vec<&Value> = log
        .iter()
        .filter(|e| e["action"] == "server.safety")
        .map(|e| &e["changes"])
        .collect();
    assert_eq!(
        changes,
        [
            &json!({
                "wait_minutes": { "old": 1440, "new": 5 },
                "min_account_age_days": { "old": 7, "new": null },
            }),
            &json!({
                "wait_minutes": { "old": null, "new": 1440 },
                "min_account_age_days": { "old": null, "new": 7 },
            }),
        ]
    );
}

async fn put_listing(owner: &mut Client, server_id: &str, join_mode: &str) {
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{server_id}/listing"),
            Some(json!({
                "listed": true,
                "description": "Kommt vorbei.",
                "language": "de",
                "topic": "other",
                "join_mode": join_mode,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn directory(client: &mut Client, server_id: &str, what: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server_id}/{what}"),
            Some(json!({ "message": "Darf ich?" })),
        )
        .await
}

async fn accept(owner: &mut Client, server_id: &str, user_id: &str) -> common::Response {
    owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/join-requests/{user_id}/accept"),
            None,
        )
        .await
}

fn assert_paused(res: &common::Response, what: &str) {
    assert_refused(res, "joins_paused", what);
    assert_eq!(
        res.body["message"],
        "This server is not accepting new members right now."
    );
}

/// GEL-157: while joins are paused nobody new comes in by invite, the
/// directory or a request, members still open their invites, and only
/// moderators pause, resume and see the pause. Resuming opens every way
/// again; both are logged.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_pause_closes_every_way_in_until_it_is_resumed(pool: PgPool) {
    let state = state(pool.clone());
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut mo = user(&state, "mo@example.com", "Mo").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut lena = user(&state, "lena@example.com", "Lena").await;
    let mut rita = user(&state, "rita@example.com", "Rita").await;
    let server = create_server(&mut owner, "Team").await;
    let server_id = id(&server);
    member_of(&mut owner, &mut mo, &server_id).await;
    member_of(&mut owner, &mut bob, &server_id).await;
    let mo_id = mo.user_id().to_owned();
    set_role(
        &mut owner,
        &server_id,
        &mo_id,
        Some(json!(["moderate_members"])),
    )
    .await;
    put_listing(&mut owner, &server_id, "request").await;
    let res = directory(&mut rita, &server_id, "request").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    put_listing(&mut owner, &server_id, "open").await;
    let code = invite(&mut owner, &server_id).await;

    assert_refused(
        &pause(&mut bob, &server_id, json!({})).await,
        "forbidden",
        "pause",
    );
    assert_refused(&resume(&mut bob, &server_id).await, "forbidden", "resume");
    let res = pause(&mut mo, &server_id, json!({ "hours": 2 })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["hours"], "invalid");

    let res = pause(&mut mo, &server_id, json!({ "hours": 1 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let paused = res.body.clone();
    assert_eq!(paused["dms"], false);
    let until = time(&paused["until"]);
    assert!(
        until > chrono::Utc::now() + chrono::TimeDelta::minutes(59),
        "{paused}"
    );

    assert_paused(&preview(&mut lena, &code).await, "invite preview");
    assert_paused(&join(&mut lena, &code).await, "invite join");
    assert_paused(
        &directory(&mut lena, &server_id, "join").await,
        "directory join",
    );
    put_listing(&mut owner, &server_id, "request").await;
    assert_paused(
        &directory(&mut lena, &server_id, "request").await,
        "request",
    );
    assert_paused(
        &accept(&mut owner, &server_id, rita.user_id()).await,
        "accept",
    );

    let res = preview(&mut bob, &code).await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "a member's preview: {}",
        res.body
    );
    assert_eq!(res.body["member"], true);
    let res = join(&mut bob, &code).await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "a member's repeat: {}",
        res.body
    );

    assert_eq!(view(&mut owner, &server_id).await["joins_pause"], paused);
    assert_eq!(view(&mut mo, &server_id).await["joins_pause"], paused);
    assert_eq!(view(&mut bob, &server_id).await["joins_pause"], Value::Null);
    let list = owner.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body[0]["joins_pause"], paused);
    let safety = mo
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/safety"),
            None,
        )
        .await;
    assert_eq!(safety.body["joins_pause"], paused);

    let res = resume(&mut mo, &server_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = resume(&mut mo, &server_id).await;
    assert_eq!(
        res.status,
        StatusCode::NO_CONTENT,
        "nothing paused: {}",
        res.body
    );
    assert_eq!(
        view(&mut owner, &server_id).await["joins_pause"],
        Value::Null
    );
    let res = accept(&mut owner, &server_id, rita.user_id()).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = join(&mut lena, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let log = crate::server_audit::entries(&mut owner, &server_id, "server").await;
    let summary: Vec<(&Value, &Value, &Value)> = log
        .iter()
        .filter(|e| e["action"] != "server.listing")
        .map(|e| (&e["action"], &e["actor"]["id"], &e["changes"]))
        .collect();
    let mo_id = json!(mo_id);
    assert_eq!(
        summary,
        [
            (&json!("server.joins_resume"), &mo_id, &Value::Null),
            (
                &json!("server.joins_pause"),
                &mo_id,
                &json!({
                    "joins_paused_until": { "old": null, "new": paused["until"] },
                    "dms_paused": { "old": null, "new": false },
                })
            ),
        ]
    );
}

/// GEL-157: a pause without an end lasts until resumed, a new pause
/// replaces it, and one whose end has passed stops nobody.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_pause_lasts_until_its_end(pool: PgPool) {
    let state = state(pool.clone());
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut lena = user(&state, "lena@example.com", "Lena").await;
    let server = create_server(&mut owner, "Team").await;
    let server_id = id(&server);
    let code = invite(&mut owner, &server_id).await;

    let res = pause(&mut owner, &server_id, json!({ "hours": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "until": null, "dms": false }));
    assert_paused(&join(&mut lena, &code).await, "until resumed");

    let res = pause(&mut owner, &server_id, json!({ "hours": 24, "dms": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["dms"], true);
    assert_eq!(view(&mut owner, &server_id).await["joins_pause"], res.body);

    sqlx::query(
        "UPDATE server_safety SET joins_paused_until = now() - interval '1 second' \
         WHERE server_id = $1::uuid",
    )
    .bind(&server_id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        view(&mut owner, &server_id).await["joins_pause"],
        Value::Null
    );
    let res = join(&mut lena, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn open_dm(client: &mut Client, user_id: &str) -> common::Response {
    client
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": user_id })),
        )
        .await
}

/// GEL-157: a pause that covers DMs keeps people who are not friends and
/// share only that server from starting a DM, and the sender of a request
/// from writing into it. Friends and a second shared server still open
/// one; without `dms` nothing changes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_pause_of_dms_stops_new_requests_between_strangers(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut cara = user(&state, "cara@example.com", "Cara").await;
    let mut dan = user(&state, "dan@example.com", "Dan").await;
    let server = create_server(&mut ada, "Team").await;
    let server_id = id(&server);
    for client in [&mut bob, &mut cara, &mut dan] {
        member_of(&mut ada, client, &server_id).await;
    }
    let other = id(&create_server(&mut dan, "Nebenan").await);
    member_of(&mut dan, &mut ada, &other).await;
    cara.befriend(ada.user_id()).await;

    let request = open_dm(&mut bob, ada.user_id()).await;
    assert_eq!(request.status, StatusCode::CREATED, "{}", request.body);
    assert!(request.body["request"].is_object(), "{}", request.body);
    let dm = request.body["id"].as_str().unwrap().to_owned();
    let first = post(&mut bob, &dm, "Hallo Ada").await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let first = first.body["id"].as_str().unwrap().to_owned();

    let res = pause(&mut ada, &server_id, json!({ "dms": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = open_dm(&mut bob, cara.user_id()).await;
    assert_refused(&res, "dms_paused", "a new request");
    assert_eq!(
        res.body["message"],
        "New direct messages are paused right now."
    );
    assert_refused(
        &post(&mut bob, &dm, "Noch da?").await,
        "dms_paused",
        "into the request",
    );
    assert_refused(
        &react(&mut bob, &first).await,
        "dms_paused",
        "a reaction in it",
    );

    let res = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(res.status, StatusCode::CREATED, "friends: {}", res.body);
    assert_eq!(res.body["request"], Value::Null);
    let res = open_dm(&mut dan, ada.user_id()).await;
    assert_eq!(
        res.status,
        StatusCode::CREATED,
        "another server: {}",
        res.body
    );
    assert!(res.body["request"].is_object(), "{}", res.body);

    let res = pause(&mut ada, &server_id, json!({ "dms": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = post(&mut bob, &dm, "Noch da?").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = open_dm(&mut bob, cara.user_id()).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}
