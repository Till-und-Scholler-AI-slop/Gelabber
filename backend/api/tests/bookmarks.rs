//! Saved messages and their reminders (GEL-120): who sees them, what is
//! left of one whose message is gone, how many there are, and what goes out
//! when a reminder is due.

use crate::common;

use axum::http::{Method, StatusCode};
use chrono::{TimeDelta, Utc};
use common::ws::{connect, until};
use common::{Client, Response};
use gelabber_api::AppState;
use gelabber_api::messages::bookmarks::{MAX, remind_due};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn person(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The tests run the passes themselves.
fn by_hand(mut state: AppState) -> AppState {
    state.workers.reminders = None;
    state
}

struct World {
    /// Owns the server.
    ada: Client,
    /// An ordinary member.
    bob: Client,
    server: String,
    channel: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "ada@example.com", "Ada").await;
    let mut bob = person(state, "bob@example.com", "Bob").await;
    let made = call(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({ "name": "Club" }),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let server = text(&made.body["id"]);
    let channel = made.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .map(|c| text(&c["id"]))
        .unwrap();
    join(&mut ada, &server, &mut bob).await;
    World {
        ada,
        bob,
        server,
        channel,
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

async fn join(owner: &mut Client, server: &str, guest: &mut Client) {
    let invites = format!("/api/servers/{server}/invites");
    let invite = call(owner, Method::POST, &invites, json!({})).await;
    let code = text(&invite.body["code"]);
    let joined = guest
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
}

async fn post(client: &mut Client, channel: &str, content: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    let sent = call(client, Method::POST, &path, json!({ "content": content })).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    text(&sent.body["id"])
}

async fn bookmark(client: &mut Client, method: Method, message: &str, body: Value) -> Response {
    call(
        client,
        method,
        &format!("/api/me/bookmarks/{message}"),
        body,
    )
    .await
}

async fn save(client: &mut Client, message: &str) {
    let saved = bookmark(client, Method::PUT, message, json!({})).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
}

async fn list(client: &mut Client) -> Vec<Value> {
    let list = client.send(Method::GET, "/api/me/bookmarks", None).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    list.body["bookmarks"].as_array().unwrap().clone()
}

/// The texts of the list in its order, `None` where the message is gone.
async fn texts(client: &mut Client) -> Vec<Option<String>> {
    list(client)
        .await
        .iter()
        .map(|b| b["saved"]["message"]["content"].as_str().map(str::to_owned))
        .collect()
}

async fn marks(client: &mut Client) -> Vec<Value> {
    let marks = client
        .send(Method::GET, "/api/me/bookmarks/marks", None)
        .await;
    assert_eq!(marks.status, StatusCode::OK, "{}", marks.body);
    marks.body["marks"].as_array().unwrap().clone()
}

/// Saves `message` with a reminder whose time has come.
async fn save_due(pool: &PgPool, client: &mut Client, message: &str) {
    let later = json!({ "remind_at": Utc::now() + TimeDelta::hours(1) });
    let saved = bookmark(client, Method::PUT, message, later).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    sqlx::query(
        "UPDATE bookmarks SET remind_at = now() - interval '1 minute' WHERE message_id = $1",
    )
    .bind(uuid(message))
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_newest_saved_comes_first_and_only_its_owner_sees_it(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let first = post(&mut ada, &channel, "first").await;
    let second = post(&mut ada, &channel, "second").await;
    save(&mut bob, &first).await;
    save(&mut bob, &second).await;
    // Saved again, it keeps its place.
    save(&mut bob, &first).await;

    let saved = list(&mut bob).await;
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0]["message_id"], second.as_str());
    let there = &saved[0]["saved"];
    assert_eq!(there["message"]["content"], "second");
    assert_eq!(there["message"]["author"]["name"], "Ada");
    assert_eq!(there["server_id"], server.as_str());
    assert_eq!(there["server_name"], "Club");
    assert_eq!(there["channel_kind"], "text");
    assert_eq!(there["peer"], Value::Null);
    assert_eq!(saved[1]["message_id"], first.as_str());

    assert!(list(&mut ada).await.is_empty());
    assert!(marks(&mut ada).await.is_empty());
    // Nor does she change or remove what is his.
    let change = bookmark(
        &mut ada,
        Method::PATCH,
        &first,
        json!({ "remind_at": null }),
    )
    .await;
    assert_eq!(change.status, StatusCode::NOT_FOUND);
    bookmark(&mut ada, Method::DELETE, &first, json!({})).await;
    assert_eq!(marks(&mut bob).await.len(), 2);

    let gone = bookmark(&mut bob, Method::DELETE, &second, json!({})).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(texts(&mut bob).await, [Some("first".to_owned())]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_direct_message_names_the_other_person(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada, mut bob, ..
    } = world(&state).await;
    ada.befriend(bob.user_id()).await;
    let body = json!({ "user_id": bob.user_id() });
    let dm = text(&call(&mut ada, Method::POST, "/api/dms", body).await.body["id"]);
    let own = post(&mut ada, &dm, "from Ada").await;
    save(&mut ada, &own).await;

    let saved = list(&mut ada).await;
    let there = &saved[0]["saved"];
    assert_eq!(there["channel_kind"], "dm");
    assert_eq!(there["server_id"], Value::Null);
    assert_eq!(there["peer"]["id"], bob.user_id());
    assert_eq!(there["peer"]["name"], "Bob");
    assert!(list(&mut bob).await.is_empty());
}

/// Nothing of a message leaks once access to it is lost, and its bookmark
/// stays until its owner removes it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_out_of_reach_stays_without_its_content(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let deleted = post(&mut ada, &channel, "deleted").await;
    let kept = post(&mut ada, &channel, "kept").await;
    save(&mut bob, &deleted).await;
    save(&mut bob, &kept).await;
    ada.send(Method::DELETE, &format!("/api/messages/{deleted}"), None)
        .await;
    assert_eq!(texts(&mut bob).await, [Some("kept".to_owned()), None]);

    // The channel closes to him, then opens again.
    let path = format!("/api/channels/{channel}");
    for (limited, seen) in [(true, None), (false, Some("kept".to_owned()))] {
        let set = json!({ "limited": limited, "role_ids": [] });
        let set = call(&mut ada, Method::PATCH, &path, set).await;
        assert_eq!(set.status, StatusCode::OK, "{}", set.body);
        assert_eq!(texts(&mut bob).await, [seen, None]);
    }

    let left = bob
        .send(Method::POST, &format!("/api/servers/{server}/leave"), None)
        .await;
    assert!(left.status.is_success(), "{}", left.body);
    let saved = list(&mut bob).await;
    for bookmark in &saved {
        assert_eq!(bookmark["saved"], Value::Null, "{bookmark}");
    }
    let refused = bookmark(&mut bob, Method::PUT, &kept, json!({})).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    for id in [&deleted, &kept] {
        bookmark(&mut bob, Method::DELETE, id, json!({})).await;
    }
    assert!(list(&mut bob).await.is_empty());
}

/// Who joins without the right to read the history does not read it through
/// a bookmark from an earlier membership either.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_history_before_joining_stays_hidden(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let old = post(&mut ada, &channel, "old").await;
    save(&mut bob, &old).await;
    let rights = json!({ "member_permissions": ["view_channels"] });
    let path = format!("/api/servers/{server}");
    let set = call(&mut ada, Method::PATCH, &path, rights).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(texts(&mut bob).await, [Some("old".to_owned())]);

    let left = bob.send(Method::POST, &format!("{path}/leave"), None).await;
    assert!(left.status.is_success(), "{}", left.body);
    join(&mut ada, &server, &mut bob).await;
    let new = post(&mut ada, &channel, "new").await;
    save(&mut bob, &new).await;
    assert_eq!(texts(&mut bob).await, [Some("new".to_owned()), None]);
    let refused = bookmark(&mut bob, Method::PUT, &old, json!({})).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_501st_is_refused(pool: PgPool) {
    let state = by_hand(common::state(pool.clone()));
    let World {
        mut bob, channel, ..
    } = world(&state).await;
    let first = post(&mut bob, &channel, "first").await;
    save(&mut bob, &first).await;
    sqlx::query(
        "INSERT INTO bookmarks (user_id, message_id, created_at) \
         SELECT $1, gen_random_uuid(), now() FROM generate_series(1, $2)",
    )
    .bind(uuid(bob.user_id()))
    .bind(MAX as i32 - 1)
    .execute(&pool)
    .await
    .unwrap();
    let late = post(&mut bob, &channel, "late").await;

    let refused = bookmark(&mut bob, Method::PUT, &late, json!({})).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["error"], "bookmarks_full");
    assert_eq!(
        refused.body["message"],
        "You can save up to 500 messages. Remove some first."
    );
    // One saved already still takes a reminder.
    let later = json!({ "remind_at": Utc::now() + TimeDelta::hours(1) });
    let kept = bookmark(&mut bob, Method::PUT, &first, later).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    bookmark(&mut bob, Method::DELETE, &first, json!({})).await;
    save(&mut bob, &late).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reminder_is_set_moved_and_done(pool: PgPool) {
    let state = by_hand(common::state(pool));
    let World {
        mut bob, channel, ..
    } = world(&state).await;
    let id = post(&mut bob, &channel, "plan").await;
    let at = |hours| json!({ "remind_at": Utc::now() + TimeDelta::hours(hours) });

    for (time, code) in [(at(-1), "too_soon"), (at(24 * 400), "too_late")] {
        let refused = bookmark(&mut bob, Method::PUT, &id, time).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused.body["fields"]["remind_at"], code);
    }
    assert!(marks(&mut bob).await.is_empty());

    let set = bookmark(&mut bob, Method::PUT, &id, at(1)).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let first = text(&set.body["remind_at"]);
    // Saving it once more leaves the reminder.
    save(&mut bob, &id).await;
    assert_eq!(marks(&mut bob).await[0]["remind_at"], first.as_str());

    let moved = bookmark(&mut bob, Method::PATCH, &id, at(3)).await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
    assert_ne!(moved.body["remind_at"], first.as_str());
    let done = bookmark(&mut bob, Method::PATCH, &id, json!({ "remind_at": null })).await;
    assert_eq!(
        done.body,
        json!({ "message_id": id, "remind_at": null, "due": false })
    );
    assert_eq!(texts(&mut bob).await, [Some("plan".to_owned())]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_due_reminder_goes_out_once_to_its_owner(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let id = post(&mut ada, &channel, "the plan").await;
    let later = post(&mut ada, &channel, "later").await;
    let mut ws = connect(addr, &bob).await;

    let saved = json!({ "remind_at": Utc::now() + TimeDelta::hours(1) });
    bookmark(&mut bob, Method::PUT, &later, saved).await;
    let is_bookmark = |f: &Value| f["op"] == "bm";
    assert_eq!(
        until(&mut ws, is_bookmark).await,
        json!({ "op": "bm" }),
        "his other devices hear of the change"
    );
    save_due(&pool, &mut bob, &id).await;
    until(&mut ws, is_bookmark).await;

    remind_due(&state).await.unwrap();
    // The second pass finds nothing left to send.
    remind_due(&state).await.unwrap();
    let notice = until(&mut ws, is_bookmark).await["n"].clone();
    assert_eq!(notice["message"], id.as_str(), "{notice}");
    assert_eq!(notice["channel"], channel.as_str());
    assert_eq!(notice["server"], server.as_str());
    assert_eq!(notice["from"]["name"], "Ada");
    assert_eq!(notice["excerpt"], "the plan");
    let due: Vec<(Value, Value)> = marks(&mut bob)
        .await
        .iter()
        .map(|m| (m["message_id"].clone(), m["due"].clone()))
        .collect();
    assert_eq!(
        due,
        [(json!(id), json!(true)), (json!(later), json!(false))]
    );

    // Done: the next frame is that change, not a second reminder.
    bookmark(&mut bob, Method::PATCH, &id, json!({ "remind_at": null })).await;
    assert_eq!(until(&mut ws, is_bookmark).await, json!({ "op": "bm" }));
    assert_eq!(marks(&mut bob).await[0]["due"], false);
}

/// The reminder of a message its owner can no longer read turns due in the
/// list and tells nothing of the message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reminder_without_access_says_nothing(pool: PgPool) {
    let state = by_hand(common::ws_state(pool.clone()));
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let id = post(&mut ada, &channel, "secret").await;
    save_due(&pool, &mut bob, &id).await;
    bob.send(Method::POST, &format!("/api/servers/{server}/leave"), None)
        .await;
    let mut ws = connect(addr, &bob).await;

    remind_due(&state).await.unwrap();
    assert_eq!(
        until(&mut ws, |f| f["op"] == "bm").await,
        json!({ "op": "bm" })
    );
    let saved = list(&mut bob).await;
    assert_eq!(saved[0]["due"], true);
    assert_eq!(saved[0]["saved"], Value::Null);
}
