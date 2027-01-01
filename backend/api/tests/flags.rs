//! Flagging a message to the server's moderators (GEL-136): who may flag,
//! who sees the flags, who hears the count, and who hears that a flag was
//! handled.

use crate::common::{self, create_server, post_message as post};

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, Ws};

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "correct horse", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The server "Abend" of Tom and its people: Ben and Ali are plain
/// members, Mia holds `manage_messages` alone, Kai `moderate_members`
/// alone. Eve is in no server with them.
struct World {
    server: String,
    text: String,
    text_name: String,
    tom: Client,
    ben: Client,
    ali: Client,
    mia: Client,
    kai: Client,
    eve: Client,
}

async fn world(state: &AppState) -> World {
    let mut tom = registered(state, "tom@example.test", "Tom").await;
    let mut ben = registered(state, "ben@example.test", "Ben").await;
    let mut ali = registered(state, "ali@example.test", "Ali").await;
    let mut mia = registered(state, "mia@example.test", "Mia").await;
    let mut kai = registered(state, "kai@example.test", "Kai").await;
    let eve = registered(state, "eve@example.test", "Eve").await;
    let res = create_server(&mut tom, "Abend").await;
    let server = res["id"].as_str().unwrap().to_owned();
    let text = res["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()
        .clone();
    let code = common::invite(&mut tom, &server).await;
    for client in [&mut ben, &mut ali, &mut mia, &mut kai] {
        common::join_by_code(client, &code).await;
    }
    let pool = tom.db.clone();
    grant(&pool, &server, mia.user_id(), "Nachrichten", 64).await;
    grant(&pool, &server, kai.user_id(), "Moderation", 256).await;
    World {
        server,
        text: text["id"].as_str().unwrap().to_owned(),
        text_name: text["name"].as_str().unwrap().to_owned(),
        tom,
        ben,
        ali,
        mia,
        kai,
        eve,
    }
}

/// Gives `user` a role of its own holding `permissions` alone.
async fn grant(pool: &PgPool, server: &str, user: &str, name: &str, permissions: i32) {
    let server = Uuid::parse_str(server).unwrap();
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, $2, 'blue', $3, (SELECT count(*) FROM server_roles WHERE server_id = $1)) \
         RETURNING id",
    )
    .bind(server)
    .bind(name)
    .bind(permissions)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(Uuid::parse_str(user).unwrap())
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
}

async fn flag(client: &mut Client, message: &str, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/messages/{message}/flags"),
            Some(body),
        )
        .await
}

async fn flags(client: &mut Client, server: &str) -> common::Response {
    client
        .send(Method::GET, &format!("/api/servers/{server}/flags"), None)
        .await
}

async fn done(client: &mut Client, flag: &str) -> common::Response {
    client
        .send(Method::POST, &format!("/api/flags/{flag}/done"), None)
        .await
}

async fn notices(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/report-notices", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// A socket of `client`, registered once it answered a heartbeat.
async fn connect(addr: std::net::SocketAddr, client: &Client) -> Ws {
    let mut ws = ws::connect(addr, client).await;
    ws::registered(&mut ws).await;
    ws
}

/// The frames `client`'s socket got before a frame the test asks for now:
/// `ns`, sent to the account's own sockets in order after anything
/// published to it earlier.
async fn heard_before_now(client: &mut Client, ws: &mut Ws) -> Vec<Value> {
    let res = client
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({ "hide_content": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    ws::until_skipping(ws, |f| f["op"] == "ns").await.1
}

/// Fails if `client`'s socket got `fl` or `rh` before now.
async fn heard_no_flags(client: &mut Client, ws: &mut Ws) {
    let heard = heard_before_now(client, ws).await;
    assert!(
        !heard.iter().any(|f| f["op"] == "fl" || f["op"] == "rh"),
        "{heard:?}"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_flag_a_message_once_while_it_is_open(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut w = world(&state).await;
    let text = format!("Kauft bei mir, <@{}>", w.ben.user_id());
    let message = post(&mut w.ali, &w.text, &text).await;
    let id = message["id"].as_str().unwrap().to_owned();

    let res = flag(&mut w.ben, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let filed = res.body.clone();
    assert!(filed["id"].is_string() && filed["created_at"].is_string());
    // Again while open: the same flag.
    let res = flag(&mut w.ben, &id, json!({ "reason": "harassment" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, filed);
    // It keeps what Ben read, like a message report.
    let snapshot: Value = sqlx::query_scalar("SELECT snapshot FROM message_flags WHERE id = $1")
        .bind(Uuid::parse_str(filed["id"].as_str().unwrap()).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        snapshot,
        json!({
            "message_id": id,
            "author": { "id": w.ali.user_id(), "name": "Ali", "avatar_url": null },
            "content": "Kauft bei mir, @Ben",
            "attachments": [],
            "created_at": message["created_at"],
            "edited_at": null,
            "server": { "id": w.server, "name": "Abend" },
            "channel": { "id": w.text, "name": w.text_name },
        })
    );

    // Nobody flags their own message; the reason is checked like a report's.
    let res = flag(&mut w.ali, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["target"], "self");
    let res = flag(&mut w.mia, &id, json!({ "reason": "other" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["details"], "required");
    // Someone who cannot read it, or no such message: 404.
    let res = flag(&mut w.eve, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = flag(
        &mut w.ben,
        &Uuid::new_v4().to_string(),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // A DM has no moderators: its messages cannot be flagged.
    w.ben.befriend(w.eve.user_id()).await;
    let res = w
        .eve
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": w.ben.user_id() })),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let dm = res.body["id"].as_str().unwrap().to_owned();
    let private = post(&mut w.eve, &dm, "Na du").await;
    let res = flag(
        &mut w.ben,
        private["id"].as_str().unwrap(),
        json!({ "reason": "harassment" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM message_flags")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn flags_count_against_the_report_limit(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let message = post(&mut w.ali, &w.text, "Hallo").await;
    let id = message["id"].as_str().unwrap();
    for n in 0..10 {
        let res = w
            .ben
            .send(
                Method::POST,
                &format!("/api/messages/{id}/reports"),
                Some(json!({ "reason": "spam" })),
            )
            .await;
        assert!(res.status.is_success(), "{n}: {}", res.body);
    }
    let res = flag(&mut w.ben, id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_flag_moderators_see_flags_and_the_reporter(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let message = post(&mut w.ali, &w.text, "Kauft bei mir").await;
    let id = message["id"].as_str().unwrap().to_owned();
    let res = flag(
        &mut w.ben,
        &id,
        json!({ "reason": "other", "details": " Werbung " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let flag_id = res.body["id"].as_str().unwrap().to_owned();

    // Plain members, the flagged author among them, may not list them;
    // someone outside the server does not see the server at all.
    for client in [&mut w.ben, &mut w.ali] {
        let res = flags(client, &w.server).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    }
    let res = flags(&mut w.eve, &w.server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // Either flag is enough, and the owner holds both.
    for client in [&mut w.mia, &mut w.kai, &mut w.tom] {
        let res = flags(client, &w.server).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["total"], 1);
        let listed = &res.body["flags"][0];
        assert_eq!(listed["id"], flag_id.as_str());
        assert_eq!(listed["message_id"], id.as_str());
        assert_eq!(listed["channel_id"], w.text.as_str());
        assert_eq!(
            listed["reporter"],
            json!({ "id": w.ben.user_id(), "name": "Ben" })
        );
        assert_eq!(listed["reason"], "other");
        assert_eq!(listed["details"], "Werbung");
        assert_eq!(listed["message_exists"], true);
        assert_eq!(listed["snapshot"]["content"], "Kauft bei mir");
    }

    // A moderator who wrote the flagged message sees the flag, not who
    // filed it.
    let own = post(&mut w.kai, &w.text, "Ich bin Moderator").await;
    let res = flag(
        &mut w.ben,
        own["id"].as_str().unwrap(),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = flags(&mut w.kai, &w.server).await;
    assert_eq!(res.body["total"], 2);
    let reporters: Vec<&Value> = res.body["flags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["reporter"])
        .collect();
    assert_eq!(
        reporters,
        [
            &json!({ "id": w.ben.user_id(), "name": "Ben" }),
            &Value::Null
        ]
    );
    let res = flags(&mut w.mia, &w.server).await;
    assert_eq!(res.body["flags"][1]["reporter"]["name"], "Ben");

    // Only moderators mark a flag done; to anyone else it does not exist.
    for client in [&mut w.ali, &mut w.ben, &mut w.eve] {
        let res = done(client, &flag_id).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    let res = done(&mut w.mia, &Uuid::new_v4().to_string()).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_message_keeps_its_flag(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let message = post(&mut w.ali, &w.text, "Gleich weg").await;
    let id = message["id"].as_str().unwrap().to_owned();
    let res = flag(&mut w.ben, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let before = flags(&mut w.mia, &w.server).await.body["flags"][0].clone();
    assert_eq!(before["message_exists"], true);

    let res = w
        .mia
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let after = flags(&mut w.mia, &w.server).await.body["flags"][0].clone();
    assert_eq!(after["message_exists"], false);
    assert_eq!(after["snapshot"], before["snapshot"]);
    assert_eq!(after["snapshot"]["content"], "Gleich weg");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moderators_hear_the_count_and_the_reporter_hears_it_was_handled(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut w = world(&state).await;
    let message = post(&mut w.ali, &w.text, "Kauft bei mir").await;
    let id = message["id"].as_str().unwrap().to_owned();
    let mut tom_ws = connect(addr, &w.tom).await;
    let mut mia_ws = connect(addr, &w.mia).await;
    let mut kai_ws = connect(addr, &w.kai).await;
    let mut ben_ws = connect(addr, &w.ben).await;
    let mut ali_ws = connect(addr, &w.ali).await;
    let s = w.server.clone();
    let count = |n: i64| json!({ "op": "fl", "s": s, "n": n });

    let res = flag(&mut w.ben, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let flag_id = res.body["id"].as_str().unwrap().to_owned();
    for ws in [&mut tom_ws, &mut mia_ws, &mut kai_ws] {
        assert_eq!(ws::until(ws, |f| f["op"] == "fl").await, count(1));
    }
    // Plain members, the reporter and the author, hear no count.
    heard_no_flags(&mut w.ben, &mut ben_ws).await;
    heard_no_flags(&mut w.ali, &mut ali_ws).await;

    let res = done(&mut w.mia, &flag_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let heard = ws::until(&mut ben_ws, |f| f["op"] == "rh").await;
    let notice = &heard["n"];
    assert_eq!(notice["target_kind"], "message");
    assert_eq!(notice["target_name"], "Ali");
    assert_eq!(notices(&mut w.ben).await, json!([notice]));
    for ws in [&mut tom_ws, &mut mia_ws, &mut kai_ws] {
        assert_eq!(ws::until(ws, |f| f["op"] == "fl").await, count(0));
    }
    // The author hears nothing and has no notice; the list is empty now.
    heard_no_flags(&mut w.ali, &mut ali_ws).await;
    assert_eq!(notices(&mut w.ali).await, json!([]));
    let res = flags(&mut w.tom, &w.server).await;
    assert_eq!(res.body, json!({ "total": 0, "flags": [] }));

    // Done again: still done, and nobody is told twice.
    let res = done(&mut w.kai, &flag_id).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    heard_no_flags(&mut w.ben, &mut ben_ws).await;
    heard_no_flags(&mut w.kai, &mut kai_ws).await;
    assert_eq!(notices(&mut w.ben).await.as_array().unwrap().len(), 1);
    let handled: (String, Option<Uuid>) =
        sqlx::query_as("SELECT status, handled_by FROM message_flags WHERE id = $1")
            .bind(Uuid::parse_str(&flag_id).unwrap())
            .fetch_one(&w.tom.db)
            .await
            .unwrap();
    assert_eq!(
        handled,
        (
            "done".to_owned(),
            Some(Uuid::parse_str(w.mia.user_id()).unwrap())
        )
    );

    // A new flag on the same message after the first was handled.
    let res = flag(&mut w.ben, &id, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_ne!(res.body["id"], flag_id.as_str());
}

/// Telling the moderators the new count asks what they see once per channel,
/// however many flags are open in it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_count_does_not_cost_more_with_every_open_flag(pool: PgPool) {
    // The same answers as migration 0073 gives, and how often it was asked.
    sqlx::raw_sql(
        "CREATE SEQUENCE asked; \
         CREATE OR REPLACE FUNCTION flag_visible_to(p_channel UUID, p_server UUID, p_user UUID) \
         RETURNS BOOLEAN LANGUAGE sql VOLATILE AS $$ \
           SELECT nextval('asked') > 0 AND COALESCE(channel_visible_to(p_channel, p_user), \
             EXISTS (SELECT 1 FROM servers WHERE id = p_server AND owner_id = p_user)) $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = common::ws_state(pool);
    let mut w = world(&state).await;
    let mut costs = Vec::new();
    for text in ["eins", "zwei", "drei", "vier"] {
        let message = post(&mut w.ali, &w.text, text).await;
        let asked = "SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM asked";
        let before: i64 = sqlx::query_scalar(asked)
            .fetch_one(&w.tom.db)
            .await
            .unwrap();
        let id = message["id"].as_str().unwrap();
        let res = flag(&mut w.ben, id, json!({ "reason": "spam" })).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let after: i64 = sqlx::query_scalar(asked)
            .fetch_one(&w.tom.db)
            .await
            .unwrap();
        costs.push(after - before);
    }
    assert!(costs[0] > 0);
    assert_eq!(costs, vec![costs[0]; 4]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moderators_see_only_the_flags_of_channels_they_see(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut w = world(&state).await;
    // "intern" is limited to Ben, Ali and Mia: Kai moderates members but
    // does not see it.
    let res = w
        .tom
        .send(
            Method::POST,
            &format!("/api/servers/{}/channels", w.server),
            Some(
                json!({ "name": "intern", "kind": "text", "limited": true, "role_ids": [],
                         "member_ids": [w.ben.user_id(), w.ali.user_id(), w.mia.user_id()] }),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let intern = res.body["id"].as_str().unwrap().to_owned();
    let mut tom_ws = connect(addr, &w.tom).await;
    let mut mia_ws = connect(addr, &w.mia).await;
    let mut kai_ws = connect(addr, &w.kai).await;
    let s = w.server.clone();
    let count = |n: i64| json!({ "op": "fl", "s": s, "n": n });

    let hidden = post(&mut w.ali, &intern, "Nur für uns").await;
    let res = flag(
        &mut w.ben,
        hidden["id"].as_str().unwrap(),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let hidden_flag = res.body["id"].as_str().unwrap().to_owned();
    for ws in [&mut tom_ws, &mut mia_ws] {
        assert_eq!(ws::until(ws, |f| f["op"] == "fl").await, count(1));
    }
    heard_no_flags(&mut w.kai, &mut kai_ws).await;
    let res = flags(&mut w.kai, &w.server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "total": 0, "flags": [] }));
    let res = done(&mut w.kai, &hidden_flag).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = flags(&mut w.mia, &w.server).await;
    assert_eq!(res.body["total"], 1);
    assert_eq!(res.body["flags"][0]["snapshot"]["content"], "Nur für uns");

    // A flag in a channel everyone sees: each moderator hears the count
    // they see.
    let open = post(&mut w.ali, &w.text, "Kauft bei mir").await;
    let res = flag(
        &mut w.ben,
        open["id"].as_str().unwrap(),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(ws::until(&mut kai_ws, |f| f["op"] == "fl").await, count(1));
    for ws in [&mut tom_ws, &mut mia_ws] {
        assert_eq!(ws::until(ws, |f| f["op"] == "fl").await, count(2));
    }
    let res = flags(&mut w.kai, &w.server).await;
    assert_eq!(res.body["total"], 1);
    assert_eq!(res.body["flags"][0]["snapshot"]["content"], "Kauft bei mir");

    // Once "intern" is gone, only the owner still sees its flag.
    let res = w
        .tom
        .send(Method::DELETE, &format!("/api/channels/{intern}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    assert_eq!(flags(&mut w.mia, &w.server).await.body["total"], 1);
    assert_eq!(flags(&mut w.tom, &w.server).await.body["total"], 2);
    let res = done(&mut w.mia, &hidden_flag).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = done(&mut w.tom, &hidden_flag).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}
