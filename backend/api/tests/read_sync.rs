//! Marking whole servers and everything as read (#245).
use crate::common;

use axum::http::{Method, StatusCode};
use common::Client;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let r = client.register(email, "test-pass-123", name).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    client
}

async fn server(owner: &mut Client, member: &mut Client, name: &str) -> (String, String) {
    let server = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(server.status, StatusCode::CREATED, "{}", server.body);
    let sid = server.body["id"].as_str().unwrap().to_owned();
    let cid = server.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    (sid, cid)
}

async fn channel(owner: &mut Client, server: &str, name: &str) -> String {
    let r = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({ "name": name, "kind": "text" })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body["id"].as_str().unwrap().to_owned()
}

async fn post(client: &mut Client, channel: &str, text: &str) -> Value {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": text })),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body
}

async fn unread(client: &mut Client) -> Vec<Value> {
    let r = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body.as_array().unwrap().clone()
}

fn count(rows: &[Value], channel: &str) -> i64 {
    rows.iter()
        .find(|r| r["channel_id"] == channel)
        .map_or(-1, |r| r["unread_count"].as_i64().unwrap())
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_is_read_in_one_request_and_nothing_else(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut b, "Eins").await;
    let other = channel(&mut a, &sid, "zwei").await;
    let (_, elsewhere) = server(&mut a, &mut b, "Anders").await;
    for c in [&general, &other, &elsewhere] {
        post(&mut a, c, "hallo").await;
        post(&mut a, c, "noch was").await;
    }
    let r = b
        .send(Method::PUT, &format!("/api/servers/{sid}/read"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    // The answer is the rows that moved, already read.
    let moved: Vec<&str> = r
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            assert_eq!(row["unread_count"], 0);
            row["channel_id"].as_str().unwrap()
        })
        .collect();
    assert_eq!(moved.len(), 2);
    assert!(moved.contains(&general.as_str()) && moved.contains(&other.as_str()));
    let rows = unread(&mut b).await;
    assert_eq!(count(&rows, &general), 0);
    assert_eq!(count(&rows, &other), 0);
    assert_eq!(count(&rows, &elsewhere), 2);
    // Nothing more to move: an empty answer.
    let again = b
        .send(Method::PUT, &format!("/api/servers/{sid}/read"), None)
        .await;
    assert_eq!(again.body, json!([]));
    // Not a member: as if the server did not exist.
    let mut c = user(&pool, "c@test.example", "Cem").await;
    let r = c
        .send(Method::PUT, &format!("/api/servers/{sid}/read"), None)
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

/// GEL-171: a category is read in one request: the channels in it that the
/// member sees, told to the account's other sockets in one `rd` frame.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_category_is_read_in_one_request_and_nothing_else(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, outside) = server(&mut a, &mut b, "Eins").await;
    let created = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/categories"),
            Some(json!({ "name": "Orga" })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let category = created.body["id"].as_str().unwrap().to_owned();
    let mut inside = Vec::new();
    for (name, limited) in [("eins", false), ("zwei", false), ("leitung", true)] {
        let r = a
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/channels"),
                Some(json!({
                    "name": name, "kind": "text", "category_id": category,
                    "limited": limited, "role_ids": [],
                })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
        inside.push(r.body["id"].as_str().unwrap().to_owned());
    }
    for c in inside.iter().chain([&outside]) {
        post(&mut a, c, "hallo").await;
    }

    let (addr, _state) = common::serve_ws(pool.clone()).await;
    let mut other_device = common::ws::connect(addr, &b).await;
    let path = format!("/api/categories/{category}/read");
    let r = b.send(Method::PUT, &path, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let ids = |rows: &Value| {
        let mut ids: Vec<String> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["channel_id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort_unstable();
        ids
    };
    let mut seen = inside[..2].to_vec();
    seen.sort_unstable();
    assert_eq!(ids(&r.body), seen);
    let rows = unread(&mut b).await;
    assert_eq!(count(&rows, &inside[0]), 0);
    assert_eq!(count(&rows, &inside[1]), 0);
    assert_eq!(count(&rows, &outside), 1);
    let frame = common::ws::until(&mut other_device, |f| f["op"] == "rd").await;
    assert_eq!(ids(&frame["d"]), seen, "{frame}");

    let again = b.send(Method::PUT, &path, None).await;
    assert_eq!(again.body, json!([]));
    let mut c = user(&pool, "c@test.example", "Cem").await;
    let r = c.send(Method::PUT, &path, None).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn read_all_and_dms_only(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (_, general) = server(&mut a, &mut b, "Eins").await;
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id": b.user_id()})),
        )
        .await;
    assert!(dm.status.is_success(), "{}", dm.body);
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    post(&mut a, &general, "hallo").await;
    post(&mut a, &dm, "psst").await;
    let r = b
        .send(
            Method::PUT,
            "/api/messages/read-all",
            Some(json!({"scope":"dms"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let rows = unread(&mut b).await;
    assert_eq!(count(&rows, &dm), 0);
    assert_eq!(count(&rows, &general), 1);
    let r = b
        .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(count(&unread(&mut b).await, &general), 0);
    // Only the conversations that moved, with the position clients order by.
    let moved = r.body.as_array().unwrap();
    assert_eq!(moved.len(), 1, "{}", r.body);
    assert_eq!(moved[0]["channel_id"], general.as_str());
    assert!(moved[0]["read_order"].is_i64(), "{}", r.body);
    assert_eq!(moved[0]["read_order"], moved[0]["latest_order"]);
    assert!(moved[0]["membership_at"].is_string(), "{}", r.body);
    // A loop is held back.
    let mut status = StatusCode::OK;
    for _ in 0..25 {
        status = b
            .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
            .await
            .status;
    }
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bulk_read_never_moves_a_cursor_back(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut b, "Eins").await;
    post(&mut a, &general, "eins").await;
    let newest = post(&mut a, &general, "zwei").await;
    // Read to the newest, then delete it: the newest left is older than
    // the cursor, and a bulk read must not pull the cursor back to it.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({"message_id": newest["id"]})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let id = newest["id"].as_str().unwrap();
    let r = a
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert!(r.status.is_success(), "{}", r.body);
    let r = b
        .send(Method::PUT, &format!("/api/servers/{sid}/read"), None)
        .await;
    assert_eq!(r.body, json!([]));
    let rows = unread(&mut b).await;
    let row = rows.iter().find(|r| r["channel_id"] == general).unwrap();
    assert_eq!(row["read_message_id"], newest["id"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_without_a_message_id_is_read_to_its_newest(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (_, general) = server(&mut a, &mut b, "Eins").await;
    let empty = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({})),
        )
        .await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.body);
    assert_eq!(empty.body["read_message_id"], Value::Null);
    post(&mut a, &general, "eins").await;
    let newest = post(&mut a, &general, "zwei").await;
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["read_message_id"], newest["id"]);
    assert_eq!(r.body["unread_count"], 0);
}

/// Everything read holds no server row, so a channel deleted while its
/// upsert runs fails the foreign key. The request tries again and succeeds
/// without the deleted channel instead of answering 500.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn read_all_survives_a_channel_deleted_meanwhile(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut b, "Eins").await;
    let doomed = channel(&mut a, &sid, "weg").await;
    post(&mut a, &general, "hallo").await;
    post(&mut a, &doomed, "gleich weg").await;

    // The delete has run but not committed: the read-all still sees the
    // channel and waits on its row in the foreign key check.
    let mut delete = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM channels WHERE id=$1::uuid")
        .bind(&doomed)
        .execute(&mut *delete)
        .await
        .unwrap();
    let reading = tokio::spawn(async move {
        let r = b
            .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
            .await;
        (b, r)
    });
    common::lock_waiters(&pool, 1, || reading.is_finished()).await;
    delete.commit().await.unwrap();
    let (mut b, r) = reading.await.unwrap();
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let moved: Vec<&str> = r
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["channel_id"].as_str().unwrap())
        .collect();
    assert_eq!(moved, [general.as_str()]);
    assert_eq!(count(&unread(&mut b).await, &general), 0);
}

/// History from before joining stays out of the counts and the bulk reads,
/// whether there is no read position yet or one on an old message (#277:
/// both are now found through the time index, not by walking the history).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn history_before_joining_stays_read(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut c = user(&pool, "c@test.example", "Cem").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut c, "Eins").await;
    let quiet = channel(&mut a, &sid, "ruhig").await;
    let old = post(&mut a, &general, "alt @everyone").await;
    post(&mut a, &quiet, "auch alt @everyone").await;
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = b
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);

    let rows = unread(&mut b).await;
    for id in [&general, &quiet] {
        let row = rows.iter().find(|r| r["channel_id"] == *id).unwrap();
        assert_eq!(row["unread_count"], 0, "{row}");
        assert_eq!(row["mention_count"], 0, "{row}");
    }
    // Read up to an old message: still nothing before joining counts.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({ "message_id": old["id"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["unread_count"], 0);
    post(&mut a, &general, "neu @everyone").await;
    let rows = unread(&mut b).await;
    let row = rows.iter().find(|r| r["channel_id"] == general).unwrap();
    assert_eq!(row["unread_count"], 1, "{row}");
    assert_eq!(row["mention_count"], 1, "{row}");

    // The quiet channel has nothing to read, so nothing to write.
    let r = b
        .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let moved: Vec<&Value> = r.body.as_array().unwrap().iter().collect();
    assert_eq!(moved.len(), 1, "{}", r.body);
    assert_eq!(moved[0]["channel_id"], general.as_str());
    assert_eq!(moved[0]["unread_count"], 0);
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{quiet}/read"),
            Some(json!({})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["read_message_id"], Value::Null);
}

fn row<'a>(rows: &'a [Value], channel: &str) -> &'a Value {
    rows.iter().find(|r| r["channel_id"] == channel).unwrap()
}

/// "Als ungelesen markieren" (GEL-225): the position goes back to just
/// before the message, which and everything after count again, mentions too.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn marking_unread_moves_the_position_back(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut b, "Eins").await;
    let first = post(&mut a, &general, "eins").await;
    let second = post(&mut a, &general, "zwei @everyone").await;
    post(&mut a, &general, "drei").await;
    let r = b
        .send(Method::PUT, &format!("/api/servers/{sid}/read"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(count(&unread(&mut b).await, &general), 0);

    let path = format!("/api/channels/{general}/unread");
    let r = b
        .send(
            Method::PUT,
            &path,
            Some(json!({ "message_id": second["id"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["read_message_id"], first["id"]);
    assert_eq!(r.body["unread_count"], 2);
    assert_eq!(r.body["mention_count"], 1);
    let rows = unread(&mut b).await;
    assert_eq!(row(&rows, &general)["unread_count"], 2);
    assert_eq!(row(&rows, &general)["mention_count"], 1);

    // From the first message: no position, everything since joining.
    let r = b
        .send(
            Method::PUT,
            &path,
            Some(json!({ "message_id": first["id"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body["read_message_id"], Value::Null);
    assert_eq!(r.body["unread_count"], 3);

    // A normal read still only moves forward.
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({ "message_id": second["id"] })),
        )
        .await;
    assert_eq!(r.body["read_message_id"], second["id"]);
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({ "message_id": first["id"] })),
        )
        .await;
    assert_eq!(r.body["read_message_id"], second["id"]);
    assert_eq!(r.body["unread_count"], 1);

    // A message of another conversation, or a conversation not seen.
    let other = channel(&mut a, &sid, "zwei").await;
    let elsewhere = post(&mut a, &other, "dort").await;
    let r = b
        .send(
            Method::PUT,
            &path,
            Some(json!({ "message_id": elsewhere["id"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
    let mut c = user(&pool, "c@test.example", "Cem").await;
    let r = c
        .send(
            Method::PUT,
            &path,
            Some(json!({ "message_id": first["id"] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "{}", r.body);
}

/// "Rückgängig" after marking read (GEL-225) puts the positions back as
/// they were, backwards.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_restore_puts_positions_back(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, general) = server(&mut a, &mut b, "Eins").await;
    let other = channel(&mut a, &sid, "zwei").await;
    let seen = post(&mut a, &general, "gelesen").await;
    post(&mut a, &general, "neu @everyone").await;
    post(&mut a, &other, "auch neu").await;
    let r = b
        .send(
            Method::PUT,
            &format!("/api/channels/{general}/read"),
            Some(json!({ "message_id": seen["id"] })),
        )
        .await;
    let before = r.body["read_order"].clone();
    assert!(before.is_i64(), "{}", r.body);

    let r = b
        .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body.as_array().unwrap().len(), 2, "{}", r.body);

    let r = b
        .send(
            Method::PUT,
            "/api/messages/read-restore",
            Some(json!({ "positions": [
                { "channel_id": general, "read_order": before },
                { "channel_id": other, "read_order": null },
            ] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let changed = r.body.as_array().unwrap();
    assert_eq!(changed.len(), 2, "{}", r.body);
    assert_eq!(row(changed, &general)["read_message_id"], seen["id"]);
    let rows = unread(&mut b).await;
    assert_eq!(row(&rows, &general)["unread_count"], 1);
    assert_eq!(row(&rows, &general)["mention_count"], 1);
    assert_eq!(row(&rows, &other)["unread_count"], 1);
    assert_eq!(row(&rows, &other)["read_message_id"], Value::Null);

    // The same again changes nothing; nothing asked, nothing done.
    let again = b
        .send(
            Method::PUT,
            "/api/messages/read-restore",
            Some(json!({ "positions": [{ "channel_id": general, "read_order": before }] })),
        )
        .await;
    assert_eq!(again.body, json!([]));
    let none = b
        .send(
            Method::PUT,
            "/api/messages/read-restore",
            Some(json!({ "positions": [] })),
        )
        .await;
    assert_eq!(none.body, json!([]));

    // Someone else's conversation is skipped.
    let mut c = user(&pool, "c@test.example", "Cem").await;
    let r = c
        .send(
            Method::PUT,
            "/api/messages/read-restore",
            Some(json!({ "positions": [{ "channel_id": general, "read_order": null }] })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(r.body, json!([]));
    assert_eq!(count(&unread(&mut b).await, &general), 1);

    // At most 500 at once.
    let many: Vec<Value> = (0..501)
        .map(|_| json!({ "channel_id": general, "read_order": null }))
        .collect();
    let r = b
        .send(
            Method::PUT,
            "/api/messages/read-restore",
            Some(json!({ "positions": many })),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", r.body);
    assert_eq!(r.body["fields"]["positions"], "too_many", "{}", r.body);
}

/// Whoever writes in a channel holds its lock until they commit; its readers
/// do not queue behind them (GEL-861). What is not committed yet has a later
/// position than everything a reader sees, so it stays unread.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reading_a_channel_does_not_wait_for_its_writers(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (_, general) = server(&mut a, &mut b, "Eins").await;
    let seen = post(&mut a, &general, "gesehen").await;

    let mut writer = pool.begin().await.unwrap();
    gelabber_api::gateway::delivery::lock_channel(&mut writer, general.parse().unwrap())
        .await
        .unwrap();
    let pending: i64 = sqlx::query_scalar(
        "INSERT INTO messages (channel_id, author_id, content) \
         VALUES ($1::uuid, $2::uuid, 'noch nicht da') RETURNING created_order",
    )
    .bind(&general)
    .bind(a.user_id())
    .fetch_one(&mut *writer)
    .await
    .unwrap();

    let path = format!("/api/channels/{general}/read");
    for body in [json!({ "message_id": seen["id"] }), json!({})] {
        let mut reader = Client::new(pool.clone());
        reader.jar = b.jar.clone();
        reader.csrf = b.csrf.clone();
        let path = path.clone();
        let reading =
            tokio::spawn(async move { reader.send(Method::PUT, &path, Some(body)).await });
        let waited =
            common::waiters_or(&pool, common::Wait::Advisory, 1, || reading.is_finished()).await;
        assert!(!waited, "the read waits for the writer");
        let r = reading.await.unwrap();
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_eq!(r.body["read_message_id"], seen["id"]);
        assert_eq!(r.body["unread_count"], 0);
        assert!(r.body["read_order"].as_i64().unwrap() < pending);
    }

    writer.commit().await.unwrap();
    assert_eq!(count(&unread(&mut b).await, &general), 1);
}

/// A post is deleted without the server's row, so it can go while it is
/// being read: `404`, as when it was gone before.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reading_a_post_deleted_meanwhile_finds_nothing(pool: PgPool) {
    let mut a = user(&pool, "a@test.example", "Ada").await;
    let mut b = user(&pool, "b@test.example", "Bob").await;
    let (sid, _) = server(&mut a, &mut b, "Eins").await;
    let forum = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/channels"),
            Some(json!({ "name": "hilfe", "kind": "forum" })),
        )
        .await;
    assert_eq!(forum.status, StatusCode::CREATED, "{}", forum.body);
    let posts = format!("/api/channels/{}/posts", forum.body["id"].as_str().unwrap());

    // Where the read is when the post goes: before it looks for the newest
    // message, at its first position there, or moving an earlier one.
    for (held_back, read_before) in [(true, false), (false, false), (false, true)] {
        let made = a
            .send(
                Method::POST,
                &posts,
                Some(json!({ "title": "weg", "content": "gleich weg" })),
            )
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        let doomed = made.body["id"].as_str().unwrap().to_owned();
        let path = format!("/api/channels/{doomed}/read");
        if read_before {
            let r = b.send(Method::PUT, &path, Some(json!({}))).await;
            assert_eq!(r.status, StatusCode::OK, "{}", r.body);
            post(&mut a, &doomed, "noch eine").await;
        }

        let mut delete = pool.begin().await.unwrap();
        if held_back {
            sqlx::query("SELECT 1 FROM server_members WHERE user_id = $1::uuid FOR UPDATE")
                .bind(b.user_id())
                .execute(&mut *delete)
                .await
                .unwrap();
        } else {
            sqlx::query("DELETE FROM channels WHERE id = $1::uuid")
                .bind(&doomed)
                .execute(&mut *delete)
                .await
                .unwrap();
        }
        let reading = tokio::spawn(async move {
            let r = b.send(Method::PUT, &path, Some(json!({}))).await;
            (b, r)
        });
        common::lock_waiters(&pool, 1, || reading.is_finished()).await;
        if held_back {
            sqlx::query("DELETE FROM channels WHERE id = $1::uuid")
                .bind(&doomed)
                .execute(&mut *delete)
                .await
                .unwrap();
        }
        delete.commit().await.unwrap();
        let r;
        (b, r) = reading.await.unwrap();
        assert_eq!(
            r.status,
            StatusCode::NOT_FOUND,
            "held back {held_back}, read before {read_before}: {}",
            r.body
        );
    }
}

/// A message that commits while a read counts can reach the account's other
/// devices before the read does. "Nothing unread" after it would close its
/// notification in a browser and clear the badge in the desktop app
/// (GEL-861).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_written_while_a_read_counts_is_unread(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let addr = common::serve_ws_state(state.clone()).await;
    let mut a = Client::with_state(state.clone());
    let mut b = Client::with_state(state.clone());
    for (client, email, name) in [
        (&mut a, "a@test.example", "Ada"),
        (&mut b, "b@test.example", "Bob"),
    ] {
        client.bootstrap().await;
        let r = client.register(email, "test-pass-123", name).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    }
    let (_, general) = server(&mut a, &mut b, "Eins").await;
    let seen = post(&mut a, &general, "gesehen").await;
    let mut phone = common::ws::connect(addr, &b).await;
    common::ws::registered(&mut phone).await;

    // The count stops in a function it calls, its snapshot already taken.
    sqlx::raw_sql(
        "ALTER FUNCTION content_hidden_from(UUID, UUID) RENAME TO content_hidden_now; \
         CREATE FUNCTION content_hidden_from(c UUID, u UUID) RETURNS BOOLEAN \
         LANGUAGE plpgsql VOLATILE AS $$ BEGIN \
             PERFORM pg_advisory_xact_lock_shared(861); \
             RETURN content_hidden_now(c, u); \
         END $$",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut gate = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(861)")
        .execute(&mut *gate)
        .await
        .unwrap();
    let path = format!("/api/channels/{general}/read");
    let reading = tokio::spawn(async move { b.send(Method::PUT, &path, Some(json!({}))).await });
    common::advisory_waiters(&pool, 1, || reading.is_finished()).await;
    let missed = post(&mut a, &general, "gerade erst").await;
    gate.commit().await.unwrap();

    let r = reading.await.unwrap();
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let frame = common::ws::until(&mut phone, |f| f["op"] == "rd").await;
    for row in [&r.body, &frame["d"][0]] {
        assert_eq!(row["read_message_id"], seen["id"], "{row}");
        assert_eq!(row["unread_count"], 1, "{row}");
        assert_eq!(row["latest_order"], missed["created_order"], "{row}");
    }
}
