//! How each member joined (GEL-166): every join path records its source,
//! and only moderators read it at `GET /api/servers/{id}/members/joins`. And
//! the line about it in the channel the server chose (GEL-138).

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::account::deletion;
use gelabber_api::servers::joins::{self, JoinedVia};
use gelabber_api::servers::membership;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const PASSWORD: &str = "correct horse";

/// The directory is on; the purge worker is off, so the test runs it.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.directory = true;
    state.workers.account_purge = None;
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn id_of(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

/// A server as everyone gets it: with the lines on (`Client::send`).
async fn create_server(client: &mut Client, name: &str) -> Uuid {
    let (status, _, body) = client
        .send_raw(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let server: Value = serde_json::from_slice(&body).unwrap();
    server["id"].as_str().unwrap().parse().unwrap()
}

async fn invite(client: &mut Client, server: Uuid) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

async fn join_by_invite(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn list_in_directory(client: &mut Client, server: Uuid, join_mode: &str) {
    let res = client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/listing"),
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

async fn joins(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{server}/members/joins"),
            None,
        )
        .await
}

/// The list as a moderator reads it.
async fn joins_ok(client: &mut Client, server: Uuid) -> Value {
    let res = joins(client, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

fn entry(list: &Value, user: Uuid) -> &Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|e| e["user_id"] == user.to_string())
        .unwrap_or_else(|| panic!("no entry for {user} in {list}"))
}

/// Bob joins by an invite of Ada's, Cara from the directory, and Dora asks
/// and is let in. Returns the invite's code.
async fn join_every_way(
    ada: &mut Client,
    bob: &mut Client,
    cara: &mut Client,
    dora: &mut Client,
    server: Uuid,
) -> String {
    let code = invite(ada, server).await;
    join_by_invite(bob, &code).await;
    list_in_directory(ada, server, "open").await;
    let res = cara
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/join"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    list_in_directory(ada, server, "request").await;
    let res = dora
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/request"),
            Some(json!({ "message": "" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/join-requests/{}/accept", id_of(dora)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    code
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn each_join_path_records_its_source(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let mut dora = registered(&state, "dora@example.test", "Dora").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let code = join_every_way(&mut ada, &mut bob, &mut cara, &mut dora, server).await;

    let list = joins_ok(&mut ada, server).await;
    let ada_id = id_of(&ada).to_string();
    assert_eq!(
        list,
        json!([
            {"user_id": ada_id, "via": "created", "invite_code": null, "invited_by": null},
            {"user_id": bob.user_id(), "via": "invite", "invite_code": code,
             "invited_by": {"id": ada_id, "name": "Ada"}},
            {"user_id": cara.user_id(), "via": "directory", "invite_code": null, "invited_by": null},
            {"user_id": dora.user_id(), "via": "request", "invite_code": null, "invited_by": null},
        ]),
        "{list}"
    );
}

/// The code stays when the inviter's account goes; their name does not,
/// from the moment they delete it, and the purge leaves the entry intact.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_inviter_leaves_the_code_without_a_name(pool: PgPool) {
    // Without a grace period (GEL-291): phase one runs at once.
    let mut state = state(pool);
    state.account_deletion_grace_days = 0;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    join_by_invite(&mut bob, &invite(&mut ada, server).await).await;
    let bobs = invite(&mut bob, server).await;
    join_by_invite(&mut cara, &bobs).await;
    let bob_id = id_of(&bob);

    let list = joins_ok(&mut ada, server).await;
    assert_eq!(
        entry(&list, id_of(&cara))["invited_by"],
        json!({"id": bob_id, "name": "Bob"}),
        "{list}"
    );

    let res = bob
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": PASSWORD, "keep_messages": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let gone = json!({
        "user_id": cara.user_id(), "via": "invite", "invite_code": bobs, "invited_by": null,
    });
    let list = joins_ok(&mut ada, server).await;
    assert_eq!(entry(&list, id_of(&cara)), &gone, "{list}");

    deletion::purge_pending(&state).await.unwrap();
    let purged: bool = sqlx::query_scalar("SELECT purged_at IS NOT NULL FROM users WHERE id = $1")
        .bind(bob_id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert!(purged, "Bob's account was not purged");
    let list = joins_ok(&mut ada, server).await;
    assert_eq!(entry(&list, id_of(&cara)), &gone, "{list}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_moderators_read_the_joins(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut eve = registered(&state, "eve@example.test", "Eve").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    join_by_invite(&mut bob, &invite(&mut ada, server).await).await;

    let res = joins(&mut bob, server).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = joins(&mut eve, server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // moderate_members (256) on a role of Bob's opens it.
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, 'Moderation', 'blue', 256, 0) RETURNING id",
    )
    .bind(server)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(id_of(&bob))
    .bind(role)
    .execute(&pool)
    .await
    .unwrap();
    let list = joins_ok(&mut bob, server).await;
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
}

/// A member from before the source was recorded has no entry; the clients
/// show "Unknown" for them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_without_a_recorded_source_is_left_out(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
        .bind(server)
        .bind(id_of(&bob))
        .execute(&pool)
        .await
        .unwrap();

    let list = joins_ok(&mut ada, server).await;
    assert_eq!(
        list,
        json!([{"user_id": ada.user_id(), "via": "created", "invite_code": null, "invited_by": null}]),
        "{list}"
    );
}

/// The server as `client` reads it.
async fn detail(client: &mut Client, server: Uuid) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn change(client: &mut Client, server: Uuid, settings: Value) -> common::Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(settings),
        )
        .await
}

async fn new_channel(client: &mut Client, server: Uuid, name: &str, kind: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({ "name": name, "kind": kind })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

/// The channel that gets the lines.
async fn line_channel(client: &mut Client, server: Uuid) -> String {
    detail(client, server).await["system_channel_id"]
        .as_str()
        .expect("a channel for the lines")
        .to_owned()
}

/// The messages of `channel`, oldest first.
async fn messages(client: &mut Client, channel: &str) -> Vec<Value> {
    let res = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["messages"].as_array().unwrap().clone()
}

/// Whose joining the messages of `channel` tell, in order.
async fn announced(client: &mut Client, channel: &str) -> Vec<String> {
    messages(client, channel)
        .await
        .iter()
        .filter(|message| message["system"]["kind"] == "member_joined")
        .map(|message| message["author"]["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn leave(client: &mut Client, server: Uuid) {
    let res = client
        .send(Method::POST, &format!("/api/servers/{server}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

/// Every line there is was written `interval` earlier.
async fn lines_age(pool: &PgPool, interval: &str) {
    sqlx::query(
        "UPDATE messages SET created_at = created_at - $1::text::interval WHERE system IS NOT NULL",
    )
    .bind(interval)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn each_join_path_writes_one_line_in_the_starter_channel(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let mut dora = registered(&state, "dora@example.test", "Dora").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let created = detail(&mut ada, server).await;
    let starter = created["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(created["system_channel_id"], json!(starter));
    let code = join_every_way(&mut ada, &mut bob, &mut cara, &mut dora, server).await;
    // A member who follows an invite again does not join again.
    join_by_invite(&mut bob, &code).await;

    let lines = messages(&mut ada, &starter).await;
    let who: Vec<&Value> = lines.iter().map(|line| &line["author"]["id"]).collect();
    assert_eq!(
        who,
        [bob.user_id(), cara.user_id(), dora.user_id()],
        "{lines:?}"
    );
    for (line, name) in lines.iter().zip(["Bob", "Cara", "Dora"]) {
        assert_eq!(
            line["system"],
            json!({ "kind": "member_joined", "params": {} })
        );
        assert_eq!(line["content"], name);
        assert_eq!(line["mentions"], json!([]));
        assert_eq!(line["mention_everyone"], false);
    }

    // Unread like other messages, for everyone but the one it is about.
    for (client, unread) in [(&mut ada, 3), (&mut dora, 0)] {
        let res = client.send(Method::GET, "/api/messages/unread", None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let entry = res
            .body
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["channel_id"] == json!(starter))
            .unwrap_or_else(|| panic!("{}", res.body));
        assert_eq!(entry["unread_count"], unread, "{entry}");
        assert_eq!(entry["mention_count"], 0, "{entry}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_react_to_a_line_and_nobody_edits_it(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let code = invite(&mut ada, server).await;
    join_by_invite(&mut bob, &code).await;
    join_by_invite(&mut cara, &code).await;
    let channel = line_channel(&mut ada, server).await;
    let line = messages(&mut ada, &channel).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/api/messages/{line}");

    let res = cara
        .send(Method::PUT, &format!("{path}/reactions/%F0%9F%91%8B"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let lines = messages(&mut ada, &channel).await;
    assert_eq!(
        lines[0]["reactions"],
        json!([{ "emoji": "👋", "user_ids": [cara.user_id()] }])
    );

    // An answer quotes it as what it says, not as a message "Bob".
    let res = cara
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": "Moin!", "reply_to": line })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["reply"]["joined"], true, "{}", res.body);
    assert_eq!(res.body["reply"]["author"]["name"], "Bob", "{}", res.body);

    let res = bob
        .send(Method::PATCH, &path, Some(json!({ "content": "Ada" })))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    // `manage_messages` takes it away, as any message of someone else.
    let res = cara.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(announced(&mut ada, &channel).await, ["Cara"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_rejoins_within_a_day_gets_no_second_line(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let elsewhere = create_server(&mut ada, "Garten").await;
    let code = invite(&mut ada, server).await;
    let first = line_channel(&mut ada, server).await;
    join_by_invite(&mut bob, &code).await;

    // A line in another server does not count, one in another channel does.
    let other = invite(&mut ada, elsewhere).await;
    join_by_invite(&mut bob, &other).await;
    let garden = line_channel(&mut ada, elsewhere).await;
    assert_eq!(announced(&mut ada, &garden).await, ["Bob"]);
    let second = new_channel(&mut ada, server, "ankunft", "text").await;
    let res = change(&mut ada, server, json!({ "system_channel_id": second })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    lines_age(&pool, "23 hours 50 minutes").await;
    leave(&mut bob, server).await;
    join_by_invite(&mut bob, &code).await;
    assert_eq!(announced(&mut ada, &first).await, ["Bob"]);
    assert!(announced(&mut ada, &second).await.is_empty());

    lines_age(&pool, "10 minutes").await;
    leave(&mut bob, server).await;
    join_by_invite(&mut bob, &code).await;
    assert_eq!(announced(&mut ada, &second).await, ["Bob"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_rush_writes_ten_lines_a_minute(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let channel = line_channel(&mut ada, server).await;
    let people: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO users (email, name, username, password_hash) \
         SELECT 'rush-' || n || '@example.test', 'Rush ' || n, 'rush' || n, 'unused' \
         FROM generate_series(1, 13) AS n RETURNING id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let join = async |person: Uuid| {
        let mut tx = membership::lock_server(&pool, server, true).await.unwrap();
        joins::insert_member(&mut tx, server, person, &JoinedVia::Directory)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };

    for &person in &people[..12] {
        join(person).await;
    }
    assert_eq!(announced(&mut ada, &channel).await.len(), 10);
    assert_eq!(
        joins_ok(&mut ada, server).await.as_array().unwrap().len(),
        13
    );

    lines_age(&pool, "1 minute").await;
    join(people[12]).await;
    assert_eq!(announced(&mut ada, &channel).await.len(), 11);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_manages_the_server_chooses_the_channel_or_none(pool: PgPool) {
    let state = state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut cara = registered(&state, "cara@example.test", "Cara").await;
    let mut dora = registered(&state, "dora@example.test", "Dora").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let elsewhere = create_server(&mut ada, "Garten").await;
    let foreign = line_channel(&mut ada, elsewhere).await;
    let starter = line_channel(&mut ada, server).await;
    let arrivals = new_channel(&mut ada, server, "ankunft", "text").await;
    let voice = new_channel(&mut ada, server, "Werkbank", "voice").await;
    let code = invite(&mut ada, server).await;

    for bad in [foreign.as_str(), voice.as_str(), "nope"] {
        let res = change(&mut ada, server, json!({ "system_channel_id": bad })).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["system_channel_id"], "invalid");
    }
    let res = change(&mut ada, server, json!({ "system_channel_id": arrivals })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["system_channel_id"], json!(arrivals));
    let log = crate::server_audit::entries(&mut ada, &server.to_string(), "server").await;
    let names = &log[0]["changes"]["system_channel"];
    assert_eq!(names["new"], "ankunft", "{log:?}");
    join_by_invite(&mut bob, &code).await;
    assert_eq!(announced(&mut ada, &arrivals).await, ["Bob"]);
    assert!(announced(&mut ada, &starter).await.is_empty());
    let res = change(&mut bob, server, json!({ "system_channel_id": "" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);

    // Another setting leaves it; an empty id turns the lines off.
    let res = change(&mut ada, server, json!({ "name": "Schreinerei" })).await;
    assert_eq!(res.body["system_channel_id"], json!(arrivals));
    let res = change(&mut ada, server, json!({ "system_channel_id": "" })).await;
    assert_eq!(res.body["system_channel_id"], Value::Null, "{}", res.body);
    join_by_invite(&mut cara, &code).await;
    assert_eq!(announced(&mut ada, &arrivals).await, ["Bob"]);

    // So does deleting the channel.
    let res = change(&mut ada, server, json!({ "system_channel_id": arrivals })).await;
    assert_eq!(res.body["system_channel_id"], json!(arrivals));
    let res = ada
        .send(Method::DELETE, &format!("/api/channels/{arrivals}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        detail(&mut bob, server).await["system_channel_id"],
        Value::Null
    );
    join_by_invite(&mut dora, &code).await;
    assert!(announced(&mut ada, &starter).await.is_empty());
}

/// The line holds their name, so it does not stay with the messages they
/// leave to the others.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_account_takes_its_line_along(pool: PgPool) {
    let mut state = state(pool);
    state.account_deletion_grace_days = 0;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Werkstatt").await;
    let channel = line_channel(&mut ada, server).await;
    join_by_invite(&mut bob, &invite(&mut ada, server).await).await;
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": "Moin" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = bob
        .send(
            Method::DELETE,
            "/api/me",
            Some(json!({ "password": PASSWORD, "keep_messages": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    deletion::purge_pending(&state).await.unwrap();

    let left = messages(&mut ada, &channel).await;
    let texts: Vec<&Value> = left.iter().map(|message| &message["content"]).collect();
    assert_eq!(texts, ["Moin"], "{left:?}");
}
