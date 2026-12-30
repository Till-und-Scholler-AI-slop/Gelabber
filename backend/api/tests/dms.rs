//! 1:1 DMs as a channel kind: pair uniqueness, same message paths (issue #9).

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;

async fn two_users(pool: PgPool) -> (Client, Client) {
    two_users_of(common::state(pool)).await
}

async fn two_users_of(state: AppState) -> (Client, Client) {
    let mut ada = Client::with_state(state.clone());
    ada.bootstrap().await;
    let res = ada
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut bob = Client::with_state(state);
    bob.bootstrap().await;
    let res = bob
        .register("bob@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    // Friends since #563, so their DM opens as an ordinary one.
    ada.befriend(bob.user_id()).await;
    (ada, bob)
}

async fn third_user(pool: PgPool) -> Client {
    let mut cara = Client::new(pool);
    cara.bootstrap().await;
    let res = cara
        .register("cara@example.com", "test-pass-123", "Cara")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    cara
}

async fn open_dm(client: &mut Client, user_id: &str) -> (StatusCode, Value) {
    let res = client
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": user_id })),
        )
        .await;
    (res.status, res.body)
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_routes_require_a_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let id = "00000000-0000-0000-0000-000000000001";

    let res = client.send(Method::GET, "/api/dms", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let res = client
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": id })))
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let res = client
        .send(Method::GET, &format!("/api/dms/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn open_is_idempotent_and_order_independent(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool).await;

    let (status, first) = open_dm(&mut ada, bob.user_id()).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["kind"], "dm");
    assert_eq!(first["peer"]["id"], bob.user_id());
    assert_eq!(first["peer"]["name"], "Bob");
    assert!(first.get("server_id").is_none());

    let (status, again) = open_dm(&mut ada, bob.user_id()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], first["id"]);

    let (status, from_bob) = open_dm(&mut bob, ada.user_id()).await;
    assert_eq!(status, StatusCode::OK, "{from_bob}");
    assert_eq!(from_bob["id"], first["id"]);
    assert_eq!(from_bob["peer"]["id"], ada.user_id());
    assert_eq!(from_bob["peer"]["name"], "Ada");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn exactly_two_participants_and_self_rejected(pool: PgPool) {
    let (mut ada, bob) = two_users(pool.clone()).await;

    let self_dm = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": ada.user_id() })),
        )
        .await;
    assert_eq!(self_dm.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(self_dm.body["fields"]["user_id"], "invalid");

    let missing = ada
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": "" })))
        .await;
    assert_eq!(missing.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing.body["fields"]["user_id"], "required");

    let unknown = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": "00000000-0000-0000-0000-000000000099" })),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel_id: uuid::Uuid = dm["id"].as_str().unwrap().parse().unwrap();
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM channel_members WHERE channel_id = $1")
            .bind(channel_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(count, 2);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn list_and_get_are_scoped_to_participants(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let mut cara = third_user(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let id = dm["id"].as_str().unwrap();

    let list = ada.send(Method::GET, "/api/dms", None).await;
    assert_eq!(list.status, StatusCode::OK);
    let rows = list.body.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], id);
    assert_eq!(rows[0]["peer"]["name"], "Bob");

    let bob_list = bob.send(Method::GET, "/api/dms", None).await;
    assert_eq!(bob_list.body.as_array().unwrap().len(), 1);
    assert_eq!(bob_list.body[0]["peer"]["name"], "Ada");

    let cara_list = cara.send(Method::GET, "/api/dms", None).await;
    assert_eq!(cara_list.body, json!([]));

    let got = ada.send(Method::GET, &format!("/api/dms/{id}"), None).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.body["peer"]["id"], bob.user_id());

    let hidden = cara
        .send(Method::GET, &format!("/api/dms/{id}"), None)
        .await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn messages_use_the_same_paths(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let mut cara = third_user(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel_id = dm["id"].as_str().unwrap();

    let posted = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "  hallo  " })),
        )
        .await;
    assert_eq!(posted.status, StatusCode::CREATED, "{}", posted.body);
    assert_eq!(posted.body["content"], "hallo");
    assert_eq!(posted.body["channel_id"], channel_id);
    assert_eq!(posted.body["author"]["name"], "Ada");

    let page = bob
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(page.body["messages"][0]["id"], posted.body["id"]);

    let edited = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", posted.body["id"].as_str().unwrap()),
            Some(json!({ "content": "hallo, edit" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    assert_eq!(edited.body["content"], "hallo, edit");

    let stranger = cara
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(stranger.status, StatusCode::NOT_FOUND);

    let stranger_post = cara
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "nein" })),
        )
        .await;
    assert_eq!(stranger_post.status, StatusCode::NOT_FOUND);

    let deleted = ada
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", posted.body["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_is_not_a_server_channel_kind(pool: PgPool) {
    let (mut ada, bob) = two_users(pool).await;
    let server = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(server.status, StatusCode::CREATED);
    let server_id = server.body["id"].as_str().unwrap();

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/channels"),
            Some(json!({ "name": "secret", "kind": "dm" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["kind"], "invalid");

    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let id = dm["id"].as_str().unwrap();

    let patch = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{id}"),
            Some(json!({ "name": "nope" })),
        )
        .await;
    assert_eq!(patch.status, StatusCode::NOT_FOUND);

    let delete = ada
        .send(Method::DELETE, &format!("/api/channels/{id}"), None)
        .await;
    assert_eq!(delete.status, StatusCode::NOT_FOUND);

    let detail = ada
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    let kinds: Vec<&str> = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ch| ch["kind"].as_str().unwrap())
        .collect();
    assert!(!kinds.contains(&"dm"));
}

async fn say(client: &mut Client, channel: &str, content: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

/// The caller's row for DM `channel` in `GET /api/dms`.
async fn listed(client: &mut Client, channel: &str) -> Value {
    let res = client.send(Method::GET, "/api/dms", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .find(|dm| dm["id"] == channel)
        .unwrap_or_else(|| panic!("{channel} not listed: {}", res.body))
        .clone()
}

/// GEL-279: a row says the newest message in one line, without its marks
/// and with spoilers hidden, and the peer's status text. A deleted message
/// hands over to the one before.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_list_shows_the_last_message_and_the_status_text(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    assert!(dm.get("last_message").is_none(), "{dm}");
    assert!(
        listed(&mut bob, &channel)
            .await
            .get("last_message")
            .is_none()
    );

    let res = bob
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "status_text": "Im Urlaub" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        listed(&mut ada, &channel).await["peer"]["status_text"],
        "Im Urlaub"
    );
    // Ada has none: the field is absent.
    assert!(
        listed(&mut bob, &channel).await["peer"]
            .get("status_text")
            .is_none()
    );

    let first = say(&mut ada, &channel, "erst").await;
    let mention = format!("<@{}>", bob.user_id());
    let second = say(
        &mut ada,
        &channel,
        &format!("# Hallo\n- {mention} ||geheim||\n  welt"),
    )
    .await;
    let row = listed(&mut bob, &channel).await;
    let last = &row["last_message"];
    assert_eq!(last["id"], second.as_str(), "{row}");
    assert_eq!(last["author_id"], ada.user_id(), "{row}");
    assert_eq!(
        last["excerpt"],
        format!("Hallo {mention} ▒▒▒ welt"),
        "{row}"
    );
    assert_eq!(last["kind"], "text", "{row}");
    assert!(last["created_at"].is_string(), "{row}");
    // The same for the author, by id too.
    assert_eq!(listed(&mut ada, &channel).await["last_message"], *last);
    let one = ada
        .send(Method::GET, &format!("/api/dms/{channel}"), None)
        .await;
    assert_eq!(one.body["last_message"], *last, "{}", one.body);

    let long = say(&mut bob, &channel, &"a".repeat(300)).await;
    let row = listed(&mut ada, &channel).await;
    assert_eq!(row["last_message"]["id"], long.as_str());
    assert_eq!(
        row["last_message"]["excerpt"]
            .as_str()
            .unwrap()
            .chars()
            .count(),
        gelabber_api::messages::replies::EXCERPT_MAX + 1,
        "{row}"
    );

    for id in [&long, &second] {
        let res = ada
            .send(Method::DELETE, &format!("/api/messages/{id}"), None)
            .await;
        // Ada may not delete Bob's message in a DM: Bob does.
        if res.status == StatusCode::NO_CONTENT {
            continue;
        }
        let res = bob
            .send(Method::DELETE, &format!("/api/messages/{id}"), None)
            .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    let row = listed(&mut bob, &channel).await;
    assert_eq!(row["last_message"]["id"], first.as_str(), "{row}");
    assert_eq!(row["last_message"]["excerpt"], "erst", "{row}");
}

/// GEL-279: the list orders by the newest message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_newest_message_puts_its_dm_first(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let mut cara = third_user(pool).await;
    ada.befriend(cara.user_id()).await;
    let (_, with_bob) = open_dm(&mut ada, bob.user_id()).await;
    let with_bob = with_bob["id"].as_str().unwrap().to_owned();
    let (_, with_cara) = open_dm(&mut ada, cara.user_id()).await;
    let with_cara = with_cara["id"].as_str().unwrap().to_owned();
    let order = |body: &Value| -> Vec<String> {
        body.as_array()
            .unwrap()
            .iter()
            .map(|dm| dm["id"].as_str().unwrap().to_owned())
            .collect()
    };

    say(&mut cara, &with_cara, "hi").await;
    say(&mut bob, &with_bob, "hallo").await;
    let list = ada.send(Method::GET, "/api/dms", None).await;
    assert_eq!(order(&list.body), [with_bob.clone(), with_cara.clone()]);
    say(&mut cara, &with_cara, "noch da?").await;
    let list = ada.send(Method::GET, "/api/dms", None).await;
    assert_eq!(order(&list.body), [with_cara, with_bob]);
}

/// GEL-279: what a message without text is goes as its kind, for each
/// client to name.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_last_message_says_what_it_is(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    let channel_id: uuid::Uuid = channel.parse().unwrap();
    let ada_id: uuid::Uuid = ada.user_id().parse().unwrap();

    // Each case turns a fresh text message into what it names, as the
    // routes that send files, GIFs and polls store them.
    let cases: [(&str, &str); 6] = [
        (
            "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
             filename, content_type, size_bytes) \
             VALUES ($1, $2, $3, gen_random_uuid()::text, 'a.pdf', 'application/pdf', 1)",
            "file",
        ),
        (
            "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
             filename, content_type, size_bytes) \
             VALUES ($1, $2, $3, gen_random_uuid()::text, 'a.png', 'image/png', 1)",
            "image",
        ),
        (
            "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
             filename, content_type, size_bytes, voice, duration_ms, waveform) \
             VALUES ($1, $2, $3, gen_random_uuid()::text, 'v.ogg', 'audio/ogg', 1, true, 900, '\\x00')",
            "voice",
        ),
        (
            "UPDATE messages SET gif = '{\"id\":\"x\"}'::jsonb, content = '' \
             WHERE id = $1 AND channel_id = $2 AND author_id = $3",
            "gif",
        ),
        (
            "INSERT INTO polls (message_id, multiple, ends_at) \
             SELECT $1, false, now() + interval '1 day' \
             WHERE $2::uuid IS NOT NULL AND $3::uuid IS NOT NULL",
            "poll",
        ),
        (
            "UPDATE messages SET forward_message_id = gen_random_uuid(), \
             forward_channel_id = $2, forward_created_at = now() \
             WHERE id = $1 AND channel_id = $2 AND author_id = $3",
            "forward",
        ),
    ];
    for (sql, kind) in cases {
        let id = say(&mut ada, &channel, kind).await;
        let message: uuid::Uuid = id.parse().unwrap();
        sqlx::query(sql)
            .bind(message)
            .bind(channel_id)
            .bind(ada_id)
            .execute(&pool)
            .await
            .unwrap_or_else(|error| panic!("{kind}: {error}"));
        if kind != "poll" {
            sqlx::query("UPDATE messages SET content = '' WHERE id = $1")
                .bind(message)
                .execute(&pool)
                .await
                .unwrap();
        }
        let row = listed(&mut bob, &channel).await;
        assert_eq!(row["last_message"]["id"], id.as_str(), "{row}");
        assert_eq!(row["last_message"]["kind"], kind, "{row}");
        let excerpt = if kind == "poll" { "poll" } else { "" };
        assert_eq!(row["last_message"]["excerpt"], excerpt, "{row}");
    }
}

/// GEL-279: the row shows only what its reader reads in the conversation.
/// Under a block (#619) the one blocked sees their messages kept for
/// themselves and their own text of an edit (GEL-21); the blocker sees
/// neither. The blocker keeps the preview but not the status text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_last_message_is_the_one_the_reader_reads(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    let res = bob
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "status_text": "Im Urlaub" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let seen = say(&mut bob, &channel, "alter text").await;
    let history = ada
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(history.status, StatusCode::OK, "{}", history.body);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", bob.user_id()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/messages/{seen}"),
            Some(json!({ "content": "neuer text" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let his = listed(&mut bob, &channel).await;
    assert_eq!(his["last_message"]["id"], seen.as_str(), "{his}");
    assert_eq!(his["last_message"]["excerpt"], "neuer text", "{his}");
    let hers = listed(&mut ada, &channel).await;
    assert_eq!(hers["last_message"]["excerpt"], "alter text", "{hers}");
    assert_eq!(hers["blocked"], true, "{hers}");
    assert!(hers["peer"].get("status_text").is_none(), "{hers}");

    let own = say(&mut bob, &channel, "nur für mich").await;
    let his = listed(&mut bob, &channel).await;
    assert_eq!(his["last_message"]["id"], own.as_str(), "{his}");
    assert_eq!(his["last_message"]["excerpt"], "nur für mich", "{his}");
    let hers = listed(&mut ada, &channel).await;
    assert_eq!(hers["last_message"]["id"], seen.as_str(), "{hers}");
    assert_eq!(hers["last_message"]["excerpt"], "alter text", "{hers}");
}

/// The ids of the caller's `GET /api/dms`, in its order.
async fn list_order(client: &mut Client) -> Vec<String> {
    let res = client.send(Method::GET, "/api/dms", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .map(|dm| dm["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn dm_action(client: &mut Client, method: Method, channel: &str, action: &str) -> Value {
    let res = client
        .send(method, &format!("/api/dms/{channel}/{action}"), None)
        .await;
    assert!(
        res.status.is_success(),
        "{action}: {} {}",
        res.status,
        res.body
    );
    res.body
}

/// The caller's unread count in `channel`, 0 when it is not listed.
async fn unread_in(client: &mut Client, channel: &str) -> i64 {
    let res = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["channel_id"] == channel)
        .map_or(0, |row| row["unread_count"].as_i64().unwrap())
}

/// GEL-282: pinned DMs lead the list, the most recently pinned first, and
/// a new message does not move them past each other. The peer's list does
/// not change.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pinned_dms_lead_the_list_most_recently_pinned_first(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let mut cara = third_user(pool.clone()).await;
    ada.befriend(cara.user_id()).await;
    let mut dan = Client::new(pool);
    dan.bootstrap().await;
    let res = dan
        .register("dan@example.com", "test-pass-123", "Dan")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    ada.befriend(dan.user_id()).await;
    let mut ids = Vec::new();
    for peer in [bob.user_id(), cara.user_id(), dan.user_id()] {
        let (_, dm) = open_dm(&mut ada, peer).await;
        ids.push(dm["id"].as_str().unwrap().to_owned());
    }
    let [with_bob, with_cara, with_dan] = <[String; 3]>::try_from(ids).unwrap();
    say(&mut bob, &with_bob, "1").await;
    say(&mut cara, &with_cara, "2").await;
    say(&mut dan, &with_dan, "3").await;
    assert_eq!(
        list_order(&mut ada).await,
        [with_dan.clone(), with_cara.clone(), with_bob.clone()]
    );

    let pinned = dm_action(&mut ada, Method::PUT, &with_bob, "pin").await;
    assert!(pinned["pinned_at"].is_string(), "{pinned}");
    dm_action(&mut ada, Method::PUT, &with_cara, "pin").await;
    assert_eq!(
        list_order(&mut ada).await,
        [with_cara.clone(), with_bob.clone(), with_dan.clone()]
    );
    // Pinning again keeps the place; a message moves no pinned DM.
    let again = dm_action(&mut ada, Method::PUT, &with_bob, "pin").await;
    assert_eq!(again["pinned_at"], pinned["pinned_at"]);
    say(&mut bob, &with_bob, "4").await;
    assert_eq!(
        list_order(&mut ada).await,
        [with_cara.clone(), with_bob.clone(), with_dan.clone()]
    );
    assert!(listed(&mut bob, &with_bob).await.get("pinned_at").is_none());

    let unpinned = dm_action(&mut ada, Method::DELETE, &with_cara, "pin").await;
    assert!(unpinned.get("pinned_at").is_none(), "{unpinned}");
    assert_eq!(
        list_order(&mut ada).await,
        [with_bob, with_dan, with_cara.clone()]
    );

    // Only a participant pins.
    let res = bob
        .send(Method::PUT, &format!("/api/dms/{with_cara}/pin"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// GEL-282: closing takes the DM out of the closer's list, read, with its
/// history; the peer sees nothing. A message from either side brings it
/// back, and so does opening it again. The pin stays through it all.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_closed_dm_comes_back_with_a_message_or_when_opened(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    say(&mut bob, &channel, "hallo").await;
    dm_action(&mut ada, Method::PUT, &channel, "pin").await;
    assert_eq!(unread_in(&mut ada, &channel).await, 1);

    let res = ada
        .send(Method::POST, &format!("/api/dms/{channel}/close"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(list_order(&mut ada).await.is_empty());
    assert_eq!(unread_in(&mut ada, &channel).await, 0);
    let one = ada
        .send(Method::GET, &format!("/api/dms/{channel}"), None)
        .await;
    assert!(one.body["closed_at"].is_string(), "{}", one.body);
    let history = ada
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(history.status, StatusCode::OK, "{}", history.body);
    assert!(
        history.body.to_string().contains("hallo"),
        "{}",
        history.body
    );
    let theirs = listed(&mut bob, &channel).await;
    assert!(theirs.get("closed_at").is_none(), "{theirs}");

    // From the peer.
    say(&mut bob, &channel, "noch da?").await;
    let row = listed(&mut ada, &channel).await;
    assert!(row.get("closed_at").is_none(), "{row}");
    assert!(row["pinned_at"].is_string(), "the pin stays: {row}");
    assert_eq!(unread_in(&mut ada, &channel).await, 1);

    // From the closer.
    dm_action(&mut ada, Method::POST, &channel, "close").await;
    say(&mut ada, &channel, "doch").await;
    assert_eq!(list_order(&mut ada).await, std::slice::from_ref(&channel));

    // "Neue Nachricht" with the peer.
    dm_action(&mut ada, Method::POST, &channel, "close").await;
    assert!(list_order(&mut ada).await.is_empty());
    let (status, opened) = open_dm(&mut ada, bob.user_id()).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert!(opened.get("closed_at").is_none(), "{opened}");
    assert_eq!(list_order(&mut ada).await, std::slice::from_ref(&channel));
    assert_eq!(list_order(&mut bob).await, [channel]);
}

/// The closer hears that the DM is back before they hear of the message that
/// brought it back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_closed_dm_is_back_before_its_message(pool: PgPool) {
    let mut state = common::state(pool.clone());
    // The events stay in the outbox.
    state.workers.delivery = None;
    let (mut ada, mut bob) = two_users_of(state).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    say(&mut bob, &channel, "hallo").await;
    dm_action(&mut ada, Method::POST, &channel, "close").await;
    sqlx::query("DELETE FROM gateway_outbox")
        .execute(&pool)
        .await
        .unwrap();

    say(&mut bob, &channel, "noch da?").await;
    let events: Vec<String> = sqlx::query_scalar("SELECT kind FROM gateway_outbox ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(events, ["dm", "c"]);
}

/// GEL-282: what the peer writes under the closer's block reaches only the
/// peer (#619), so it brings nothing back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_the_closer_does_not_read_leaves_the_dm_closed(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    say(&mut ada, &channel, "hi").await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", bob.user_id()),
            None,
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    dm_action(&mut ada, Method::POST, &channel, "close").await;
    dm_action(&mut bob, Method::POST, &channel, "close").await;

    say(&mut bob, &channel, "hörst du mich?").await;
    assert!(list_order(&mut ada).await.is_empty());
    // Bob reads his own message: his side comes back.
    assert_eq!(list_order(&mut bob).await, [channel]);
}

/// GEL-282: each change reaches the account's sockets as `dm`, so the
/// other devices read the list again; the peer hears nothing of it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pin_close_and_reopen_tell_the_own_sockets(pool: PgPool) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let (addr, _) = common::serve_ws(pool).await;
    let mut ada_ws = common::ws::connect(addr, &ada).await;
    let mut bob_ws = common::ws::connect(addr, &bob).await;
    common::ws::registered(&mut ada_ws).await;
    common::ws::registered(&mut bob_ws).await;
    let (_, dm) = open_dm(&mut ada, bob.user_id()).await;
    let channel = dm["id"].as_str().unwrap().to_owned();
    let is_dm = |frame: &Value| frame["op"] == "dm" && frame["c"] == channel.as_str();
    // Opening tells both sides with the same frame, some time after the
    // response: take it here, or it passes for one of the changes below.
    common::ws::until(&mut ada_ws, is_dm).await;
    common::ws::until(&mut bob_ws, is_dm).await;

    dm_action(&mut ada, Method::PUT, &channel, "pin").await;
    common::ws::until(&mut ada_ws, is_dm).await;
    dm_action(&mut ada, Method::POST, &channel, "close").await;
    common::ws::until(&mut ada_ws, is_dm).await;
    say(&mut bob, &channel, "hallo").await;
    common::ws::until(&mut ada_ws, is_dm).await;
    let leak = common::ws::within(&mut bob_ws, std::time::Duration::from_millis(150), is_dm).await;
    assert_eq!(leak, None, "the peer hears of no pin or close");
}

// ---- Message requests turned off (GEL-320) --------------------------------

/// Ada owns a server that Bob and Cara joined; Ada and Bob are friends,
/// Ada and Cara are not. Returns the server's id.
async fn club(pool: PgPool) -> (Client, Client, Client, String) {
    let (mut ada, mut bob) = two_users(pool.clone()).await;
    let mut cara = third_user(pool).await;
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Club" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    for member in [&mut bob, &mut cara] {
        let invite = ada
            .send(
                Method::POST,
                &format!("/api/servers/{server}/invites"),
                Some(json!({})),
            )
            .await;
        let code = invite.body["code"].as_str().unwrap();
        let res = member
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    (ada, bob, cara, server)
}

async fn take_message_requests(client: &mut Client, on: bool) {
    let res = client
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "message_requests": on })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn no_new_request_from_a_shared_server_while_requests_are_off(pool: PgPool) {
    let (mut ada, mut bob, mut cara, _) = club(pool.clone()).await;
    take_message_requests(&mut ada, false).await;

    // Cara hears what a stranger hears.
    let mut dan = Client::new(pool.clone());
    dan.bootstrap().await;
    let res = dan
        .register("dan@example.com", "test-pass-123", "Dan")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let (status, stranger) = open_dm(&mut dan, ada.user_id()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{stranger}");
    let (status, refused) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"], "dm_not_allowed");
    assert_eq!(refused, stranger);

    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE kind = 'dm'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);

    // A friend still opens an ordinary DM.
    let (status, dm) = open_dm(&mut bob, ada.user_id()).await;
    assert_eq!(status, StatusCode::CREATED, "{dm}");
    assert!(dm.get("request").is_none(), "{dm}");

    // Turned on again, Cara starts a request.
    take_message_requests(&mut ada, true).await;
    let (status, dm) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::CREATED, "{dm}");
    assert_eq!(dm["request"]["incoming"], false, "{dm}");
}

/// Ada takes no message requests and opens a DM with Cara without writing:
/// that does not let Cara start one (GEL-804).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_empty_request_is_not_turned_around_while_requests_are_off(pool: PgPool) {
    let (mut ada, _bob, mut cara, _) = club(pool).await;
    take_message_requests(&mut ada, false).await;
    let (status, dm) = open_dm(&mut ada, cara.user_id()).await;
    assert_eq!(status, StatusCode::CREATED, "{dm}");

    let (status, refused) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"], "dm_not_allowed");
    let profile = format!("/api/users/{}", ada.user_id());
    let res = cara.send(Method::GET, &profile, None).await;
    assert_eq!(res.body["can_message"], false, "{}", res.body);

    // Ada's own request is still hers to write.
    let channel = dm["id"].as_str().unwrap().to_owned();
    say(&mut ada, &channel, "Hallo Cara").await;

    // It is Cara's to answer now, whatever Ada's setting.
    let (status, dm) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::OK, "{dm}");
    assert_eq!(dm["request"]["incoming"], true, "{dm}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_request_stays_writable_when_requests_go_off(pool: PgPool) {
    let (mut ada, _bob, mut cara, _) = club(pool).await;
    let (status, dm) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::CREATED, "{dm}");
    let channel = dm["id"].as_str().unwrap().to_owned();
    say(&mut cara, &channel, "Hallo Ada").await;

    take_message_requests(&mut ada, false).await;
    say(&mut cara, &channel, "Noch da?").await;
    let (status, again) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], channel.as_str());
    assert_eq!(again["request"]["remaining"], 1, "{again}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_paused_server_still_says_dms_paused_while_requests_are_off(pool: PgPool) {
    let (mut ada, _bob, mut cara, server) = club(pool).await;
    take_message_requests(&mut ada, false).await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/joins-pause"),
            Some(json!({ "dms": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (status, refused) = open_dm(&mut cara, ada.user_id()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"], "dms_paused");
}
