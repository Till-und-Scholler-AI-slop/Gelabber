//! Idempotency, permission loss and reaction/edit/delete serialization.
use crate::common;
use axum::http::{Method, StatusCode};
use common::Client;
use gelabber_api::{AppState, Config};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn offline_client(pool: PgPool) -> Client {
    let config = Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".into()),
        "DATABASE_URL" => Some("postgres://unused@127.0.0.1:1/unused".into()),
        "REDIS_URL" => Some("redis://127.0.0.1:1".into()),
        _ => None,
    })
    .unwrap();
    Client::with_state(AppState::with_pool(&config, pool).unwrap())
}

async fn users(pool: &PgPool, offline: bool) -> (Client, Client) {
    let mut a = if offline {
        offline_client(pool.clone())
    } else {
        Client::new(pool.clone())
    };
    a.bootstrap().await;
    assert_eq!(
        a.register("a@test.invalid", "test-pass-123", "Ada")
            .await
            .status,
        StatusCode::CREATED
    );
    let mut b = if offline {
        offline_client(pool.clone())
    } else {
        Client::new(pool.clone())
    };
    b.bootstrap().await;
    assert_eq!(
        b.register("b@test.invalid", "test-pass-123", "Bob")
            .await
            .status,
        StatusCode::CREATED
    );
    (a, b)
}
async fn channel(a: &mut Client, b: &mut Client) -> (String, String) {
    let server = a
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({"name":"Reactions"})),
        )
        .await;
    assert_eq!(server.status, StatusCode::CREATED);
    let id = server.body["id"].as_str().unwrap().to_owned();
    let text = server.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        b.send(
            Method::POST,
            &format!(
                "/api/invites/{}/join",
                invite.body["code"].as_str().unwrap()
            ),
            None
        )
        .await
        .status,
        StatusCode::OK
    );
    (id, text)
}
async fn message(a: &mut Client, channel: &str) -> Value {
    let res = a
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content":"original"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    res.body
}
fn path(m: &Value, emoji: &str) -> String {
    // Percent-encode UTF-8, including selectors and ZWJ, as the web client does.
    let encoded = emoji
        .as_bytes()
        .iter()
        .map(|b| format!("%{b:02X}"))
        .collect::<String>();
    format!(
        "/api/messages/{}/reactions/{encoded}",
        m["id"].as_str().unwrap()
    )
}
fn same_session(pool: &PgPool, original: &Client) -> Client {
    let mut client = Client::new(pool.clone());
    client.jar = original.jar.clone();
    client.csrf = original.csrf.clone();
    client.user_id = original.user_id.clone();
    client
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn idempotent_canonical_votes_preserve_content_and_edit_time(pool: PgPool) {
    let (mut a, mut b) = users(&pool, true).await;
    let (_, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    let read = b
        .send(
            Method::PUT,
            &format!("/api/channels/{ch}/read"),
            Some(json!({"message_id": m["id"]})),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.body["unread_count"], 0);
    let first = b.send(Method::PUT, &path(&m, "❤"), None).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(
        first.body["reactions"],
        json!([{"emoji":"❤️","user_ids":[b.user_id()]}])
    );
    assert_eq!(first.body["content"], m["content"]);
    assert_eq!(first.body["edited_at"], m["edited_at"]);
    let again = b.send(Method::PUT, &path(&m, "❤️"), None).await;
    assert_eq!(again.body, first.body);
    let second = b.send(Method::PUT, &path(&m, "👍🏽"), None).await;
    assert_eq!(second.body["reactions"].as_array().unwrap().len(), 2);
    let edited = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", m["id"].as_str().unwrap()),
            Some(json!({"content":"edited"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    assert_eq!(edited.body["reactions"], second.body["reactions"]);
    let removed = b.send(Method::DELETE, &path(&m, "❤"), None).await;
    assert_eq!(removed.body["edited_at"], edited.body["edited_at"]);
    let repeat = b.send(Method::DELETE, &path(&m, "❤️"), None).await;
    assert_eq!(repeat.body, removed.body);
    let history = a
        .send(Method::GET, &format!("/api/channels/{ch}/messages"), None)
        .await;
    assert_eq!(history.body["messages"][0], removed.body);
    let search = a
        .send(
            Method::GET,
            &format!("/api/channels/{ch}/messages/search?q=edited"),
            None,
        )
        .await;
    assert_eq!(search.status, StatusCode::OK, "{}", search.body);
    assert_eq!(search.body["messages"][0], removed.body);
    assert_eq!(removed.body["created_order"], m["created_order"]);
    let unread = b.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(unread.status, StatusCode::OK);
    let cursor = unread
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["channel_id"] == ch)
        .unwrap();
    assert_eq!(
        cursor["unread_count"], 0,
        "reactions and edits must not create unread messages"
    );
    let id: Uuid = m["id"].as_str().unwrap().parse().unwrap();
    let changes: Vec<(String, Value)> =
        sqlx::query_as("SELECT kind,delta FROM gateway_outbox WHERE entity_id=$1 ORDER BY id")
            .bind(id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(changes.len(), 5); // create, two adds, edit, one remove.
    assert_eq!(
        changes.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        ["c", "e", "e", "e", "e"]
    );
    assert_eq!(changes.last().unwrap().1, removed.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn removal_requires_read_but_does_not_require_write(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    let (server, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    assert_eq!(
        b.send(Method::PUT, &path(&m, "😀"), None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        a.send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"member_permissions":["view_channels", "join_voice"]}))
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(
        b.send(Method::PUT, &path(&m, "👍"), None).await.status,
        StatusCode::FORBIDDEN
    );
    let removed = b.send(Method::DELETE, &path(&m, "😀"), None).await;
    assert_eq!(removed.status, StatusCode::OK);
    assert_eq!(removed.body["reactions"], json!([]));
    assert_eq!(
        b.send(Method::POST, &format!("/api/servers/{server}/leave"), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        b.send(Method::DELETE, &path(&m, "😀"), None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        b.send(Method::PUT, &path(&m, "😀"), None).await.status,
        StatusCode::NOT_FOUND
    );
}

/// GEL-329: reacting follows `add_reactions`, not `send_messages`, so a
/// member who may not write still reacts.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reacting_needs_add_reactions_and_not_send_messages(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    let (server, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    let base = async |a: &mut Client, flags: Value| {
        let res = a
            .send(
                Method::PATCH,
                &format!("/api/servers/{server}"),
                Some(json!({ "member_permissions": flags })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };

    base(
        &mut a,
        json!(["view_channels", "add_reactions", "read_history"]),
    )
    .await;
    let reacted = b.send(Method::PUT, &path(&m, "😀"), None).await;
    assert_eq!(reacted.status, StatusCode::OK, "{}", reacted.body);
    let written = b
        .send(
            Method::POST,
            &format!("/api/channels/{ch}/messages"),
            Some(json!({"content": "darf ich nicht"})),
        )
        .await;
    assert_eq!(written.status, StatusCode::FORBIDDEN, "still read-only");

    base(
        &mut a,
        json!(["view_channels", "send_messages", "read_history"]),
    )
    .await;
    let refused = b.send(Method::PUT, &path(&m, "👍"), None).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(
        refused.body["message"], "You need the add_reactions permission.",
        "{}",
        refused.body
    );
    let removed = b.send(Method::DELETE, &path(&m, "😀"), None).await;
    assert_eq!(
        removed.status,
        StatusCode::OK,
        "taking one's own back is free"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_votes_are_private_and_invalid_sequences_are_rejected(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id":b.user_id()})),
        )
        .await;
    assert_eq!(dm.status, StatusCode::CREATED);
    let ch = dm.body["id"].as_str().unwrap();
    let m = message(&mut a, ch).await;
    let reacted = b.send(Method::PUT, &path(&m, "👩‍💻"), None).await;
    assert_eq!(reacted.status, StatusCode::OK);
    let mut other = offline_client(pool.clone());
    other.bootstrap().await;
    other
        .register("other@test.invalid", "test-pass-123", "Other")
        .await;
    assert_eq!(
        other.send(Method::PUT, &path(&m, "😀"), None).await.status,
        StatusCode::NOT_FOUND
    );
    for invalid in ["text", "😀😀", "🧑‍unknown"] {
        let res = a.send(Method::PUT, &path(&m, invalid), None).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(res.body["fields"]["emoji"], "invalid");
    }
    let malformed = a
        .send(
            Method::PUT,
            "/api/messages/not-an-id/reactions/%F0%9F%98%80",
            None,
        )
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
    assert_eq!(malformed.body["error"], "not_found");
    let deleted = a
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", m["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(
        b.send(Method::PUT, &path(&m, "😀"), None).await.status,
        StatusCode::NOT_FOUND
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM message_reactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn simultaneous_votes_edits_and_delete_keep_canonical_revisions(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    let (_, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    let mut duplicate = same_session(&pool, &b);
    let heart = path(&m, "❤️");
    let thumb = path(&m, "👍");
    let (one, two, three) = tokio::join!(
        b.send(Method::PUT, &heart, None),
        duplicate.send(Method::PUT, &heart, None),
        a.send(Method::PUT, &thumb, None)
    );
    assert_eq!(one.status, StatusCode::OK);
    assert_eq!(two.status, StatusCode::OK);
    assert_eq!(three.status, StatusCode::OK);
    let history = a
        .send(Method::GET, &format!("/api/channels/{ch}/messages"), None)
        .await;
    assert_eq!(
        history.body["messages"][0]["reactions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let before = history.body["messages"][0]["revision"].as_i64().unwrap();
    let edit_path = format!("/api/messages/{}", m["id"].as_str().unwrap());
    let (edited, removed) = tokio::join!(
        a.send(
            Method::PATCH,
            &edit_path,
            Some(json!({"content":"new text"}))
        ),
        b.send(Method::DELETE, &heart, None)
    );
    assert_eq!(edited.status, StatusCode::OK);
    assert_eq!(removed.status, StatusCode::OK);
    let history = a
        .send(Method::GET, &format!("/api/channels/{ch}/messages"), None)
        .await;
    let latest = &history.body["messages"][0];
    assert_eq!(latest["content"], "new text");
    assert_eq!(
        latest["reactions"],
        json!([{"emoji":"👍","user_ids":[a.user_id()]}])
    );
    assert!(latest["revision"].as_i64().unwrap() > before);
    let (deleted, reaction) = tokio::join!(
        a.send(Method::DELETE, &edit_path, None),
        b.send(Method::PUT, &heart, None)
    );
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert!([StatusCode::OK, StatusCode::NOT_FOUND].contains(&reaction.status));
    let history = a
        .send(Method::GET, &format!("/api/channels/{ch}/messages"), None)
        .await;
    assert_eq!(history.body["messages"], json!([]));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM message_reactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn in_flight_reaction_rechecks_membership_after_the_writer_lock(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    let (server, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    let server: Uuid = server.parse().unwrap();
    let member: Uuid = b.user_id().parse().unwrap();
    let mut removal = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM servers WHERE id=$1 FOR UPDATE")
        .bind(server)
        .fetch_one(&mut *removal)
        .await
        .unwrap();
    let path = path(&m, "😀");
    let reaction = tokio::spawn(async move { b.send(Method::PUT, &path, None).await });
    // A permission writer can hold the row while a request has already read old access.
    common::lock_waiters(&pool, 1, || reaction.is_finished()).await;
    assert!(
        !reaction.is_finished(),
        "the reaction waits for the server's row"
    );
    sqlx::query("DELETE FROM server_members WHERE server_id=$1 AND user_id=$2")
        .bind(server)
        .bind(member)
        .execute(&mut *removal)
        .await
        .unwrap();
    removal.commit().await.unwrap();
    let response = tokio::time::timeout(std::time::Duration::from_secs(2), reaction)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status, StatusCode::NOT_FOUND);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM message_reactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_new_emojis_cannot_exceed_twenty_and_existing_votes_still_work(pool: PgPool) {
    let (mut a, mut b) = users(&pool, true).await;
    let (_, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    let emojis = [
        "😀", "😃", "😄", "😁", "😆", "😅", "😂", "🤣", "😊", "😇", "🙂", "🙃", "😉", "😌", "🥰",
        "😗", "😙", "😚", "😋",
    ];
    for emoji in emojis {
        let result = a.send(Method::PUT, &path(&m, emoji), None).await;
        assert_eq!(result.status, StatusCode::OK);
    }
    let first_path = path(&m, "😍");
    let second_path = path(&m, "😘");
    let (one, two) = tokio::join!(
        a.send(Method::PUT, &first_path, None),
        b.send(Method::PUT, &second_path, None),
    );
    assert_eq!(
        usize::from(one.status == StatusCode::OK) + usize::from(two.status == StatusCode::OK),
        1
    );
    assert!(
        one.status == StatusCode::UNPROCESSABLE_ENTITY
            || two.status == StatusCode::UNPROCESSABLE_ENTITY
    );
    let existing = b.send(Method::PUT, &path(&m, "😀"), None).await;
    assert_eq!(existing.status, StatusCode::OK);
    assert_eq!(existing.body["reactions"].as_array().unwrap().len(), 20);
    assert_eq!(
        b.send(Method::PUT, &path(&m, "😀"), None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        a.send(Method::DELETE, &path(&m, "😃"), None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        b.send(Method::PUT, &path(&m, "😎"), None).await.status,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_vote_that_changes_nothing_still_returns_the_previews(pool: PgPool) {
    let (mut a, mut b) = users(&pool, true).await;
    let (_, ch) = channel(&mut a, &mut b).await;
    let m = message(&mut a, &ch).await;
    sqlx::query(
        "WITH p AS (INSERT INTO link_previews (url_hash, url, status, title) \
         VALUES (sha256('https://example.org/'), 'https://example.org/', 'ok', 'Beispiel') RETURNING id) \
         INSERT INTO message_previews (message_id, preview_id, position) SELECT $1::uuid, id, 0 FROM p",
    )
    .bind(m["id"].as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let first = b.send(Method::PUT, &path(&m, "😀"), None).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["previews"][0]["title"], "Beispiel");
    // A retry or a second device: the vote is already there.
    let again = b.send(Method::PUT, &path(&m, "😀"), None).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(
        again.body["previews"][0]["title"], "Beispiel",
        "{}",
        again.body
    );
    let removed = b.send(Method::DELETE, &path(&m, "😀"), None).await;
    assert_eq!(removed.status, StatusCode::OK);
    let absent = b.send(Method::DELETE, &path(&m, "😀"), None).await;
    assert_eq!(absent.status, StatusCode::OK, "{}", absent.body);
    assert_eq!(
        absent.body["previews"][0]["title"], "Beispiel",
        "{}",
        absent.body
    );
}

/// `/users/{id}` of a reaction on message `m`.
fn of(m: &Value, emoji: &str, user: &str) -> String {
    format!("{}/users/{user}", path(m, emoji))
}

/// GEL-149: `manage_messages` takes one member's reaction or every reaction
/// of one emoji off a message; everyone else gets `403`. Each removal goes
/// out as an edit event and into the audit log.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moderators_remove_one_members_reaction_or_all_of_one_emoji(pool: PgPool) {
    // Offline: no gateway drains the outbox before it is read below.
    let (mut a, mut b) = users(&pool, true).await;
    let (server, ch) = channel(&mut a, &mut b).await;
    let mut c = offline_client(pool.clone());
    c.bootstrap().await;
    let registered = c.register("c@test.invalid", "test-pass-123", "Cleo").await;
    assert_eq!(registered.status, StatusCode::CREATED);
    crate::server_audit::join(&mut a, &mut c, &server).await;
    let m = message(&mut a, &ch).await;
    for (client, emoji) in [(&mut b, "😀"), (&mut c, "😀")] {
        let res = client.send(Method::PUT, &path(&m, emoji), None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let thumb = b.send(Method::PUT, &path(&m, "👍"), None).await;
    assert_eq!(thumb.status, StatusCode::OK, "{}", thumb.body);
    let (bob, cleo) = (b.user_id().to_owned(), c.user_id().to_owned());

    for route in [of(&m, "😀", &cleo), format!("{}/all", path(&m, "😀"))] {
        let refused = b.send(Method::DELETE, &route, None).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(
            refused.body["message"],
            "You need the manage_messages permission."
        );
    }

    let one = a.send(Method::DELETE, &of(&m, "😀", &bob), None).await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.body);
    assert_eq!(
        one.body["reactions"],
        json!([{"emoji":"👍","user_ids":[bob]},{"emoji":"😀","user_ids":[cleo]}])
    );
    let all = a
        .send(Method::DELETE, &format!("{}/all", path(&m, "😀")), None)
        .await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.body);
    assert_eq!(
        all.body["reactions"],
        json!([{"emoji":"👍","user_ids":[bob]}])
    );
    let again = a
        .send(Method::DELETE, &format!("{}/all", path(&m, "😀")), None)
        .await;
    assert_eq!(
        again.body, all.body,
        "nothing left to remove changes nothing"
    );
    let invalid = a
        .send(Method::DELETE, &format!("{}/all", path(&m, "x")), None)
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);

    let id: Uuid = m["id"].as_str().unwrap().parse().unwrap();
    let changes: Vec<(String, Value)> =
        sqlx::query_as("SELECT kind,delta FROM gateway_outbox WHERE entity_id=$1 ORDER BY id")
            .bind(id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        changes.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        ["c", "e", "e", "e", "e", "e"],
        "create, three votes, two removals; the repeat sends nothing"
    );
    assert_eq!(changes[4].1["reactions"], one.body["reactions"]);
    assert_eq!(changes[5].1["reactions"], all.body["reactions"]);

    let log = crate::server_audit::entries(&mut a, &server, "message").await;
    let summary: Vec<(&Value, &Value, &Value)> = log
        .iter()
        .map(|e| (&e["action"], &e["user"]["id"], &e["target"]["name"]))
        .collect();
    assert_eq!(
        summary,
        [
            (&json!("message.reaction_clear"), &Value::Null, &json!("😀")),
            (&json!("message.reaction_remove"), &json!(bob), &json!("😀")),
        ]
    );
}

/// GEL-149: in a DM nobody takes away someone else's reaction.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_removes_someone_elses_reaction_in_a_dm(pool: PgPool) {
    let (mut a, mut b) = users(&pool, false).await;
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id":b.user_id()})),
        )
        .await;
    assert_eq!(dm.status, StatusCode::CREATED);
    let m = message(&mut a, dm.body["id"].as_str().unwrap()).await;
    let reacted = b.send(Method::PUT, &path(&m, "😀"), None).await;
    assert_eq!(reacted.status, StatusCode::OK);
    let bob = b.user_id().to_owned();
    for route in [of(&m, "😀", &bob), format!("{}/all", path(&m, "😀"))] {
        let refused = a.send(Method::DELETE, &route, None).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(
            refused.body["message"],
            "You can only remove your own reactions."
        );
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM message_reactions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

/// GEL-231: Ada wrote the messages; Bob and Cara react to them. Ada's
/// socket hears the notices.
struct Notices {
    state: AppState,
    ada: Client,
    bob: Client,
    cara: Client,
    server: String,
    channel: String,
    dm: String,
    ws: common::ws::Ws,
}

async fn notices(pool: PgPool) -> Notices {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut clients = Vec::new();
    for (email, name) in [
        ("a@test.invalid", "Ada"),
        ("b@test.invalid", "Bob"),
        ("c@test.invalid", "Cara"),
    ] {
        let mut client = Client::from_state(state.clone());
        client.bootstrap().await;
        let res = client.register(email, "test-pass-123", name).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        clients.push(client);
    }
    let [mut ada, mut bob, mut cara] = clients.try_into().ok().unwrap();
    let (server, channel) = channel(&mut ada, &mut bob).await;
    crate::server_audit::join(&mut ada, &mut cara, &server).await;
    ada.befriend(bob.user_id()).await;
    let dm = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id": bob.user_id()})),
        )
        .await;
    assert_eq!(dm.status, StatusCode::CREATED, "{}", dm.body);
    let mut ws = common::ws::connect(addr, &ada).await;
    common::ws::registered(&mut ws).await;
    Notices {
        state,
        ada,
        bob,
        cara,
        server,
        channel,
        dm: dm.body["id"].as_str().unwrap().to_owned(),
        ws,
    }
}

async fn said(client: &mut Client, channel: &str, text: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content": text})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn react(client: &mut Client, m: &Value, emoji: &str) {
    let res = client.send(Method::PUT, &path(m, emoji), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn reactions_setting(client: &mut Client, reactions: &str) {
    let res = client
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": false, "reactions": reactions})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["reactions"], reactions);
}

/// The reaction notices Ada's socket got before now: the `ns` her own
/// request publishes comes after anything published to her earlier.
async fn notices_before_now(n: &mut Notices) -> Vec<Value> {
    let res = n
        .ada
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": false})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    common::ws::until_skipping(&mut n.ws, |f| f["op"] == "ns")
        .await
        .1
        .into_iter()
        .filter(|f| f["op"] == "rx")
        .collect()
}

/// The notice's fields but its time, which must be the server's RFC 3339.
fn timeless(mut notice: Value) -> Value {
    let at = notice["at"].as_str().expect("at");
    assert!(chrono::DateTime::parse_from_rfc3339(at).is_ok(), "{at}");
    notice.as_object_mut().unwrap().remove("at");
    notice
}

/// By default a reaction in a DM reaches its author, once it is added by
/// someone else; taking it back or reacting to one's own message says
/// nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reaction_in_a_dm_reaches_its_author(pool: PgPool) {
    let mut n = notices(pool).await;
    let dm = n.dm.clone();
    let m = said(&mut n.ada, &dm, "hallo   zusammen").await;
    react(&mut n.bob, &m, "👍").await;
    let notice = common::ws::until(&mut n.ws, |f| f["op"] == "rx").await;
    assert_eq!(
        timeless(notice),
        json!({
            "op": "rx",
            "message": m["id"],
            "channel": dm,
            "emoji": "👍",
            "from": {"id": n.bob.user_id(), "name": "Bob", "avatar_url": null},
            "others": 0,
            "excerpt": "hallo zusammen",
        })
    );

    // The window over, Bob takes it back: nothing.
    n.state
        .limiter
        .refund("push-reaction", m["id"].as_str().unwrap());
    let res = n.bob.send(Method::DELETE, &path(&m, "👍"), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Ada on a message of her own: nothing.
    let own = said(&mut n.ada, &dm, "meins").await;
    react(&mut n.ada, &own, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());
}

/// In a server channel only "all" reaches the author, and "off" silences a
/// DM too.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_authors_setting_decides_where_reactions_reach_them(pool: PgPool) {
    let mut n = notices(pool).await;
    let (server, channel, dm) = (n.server.clone(), n.channel.clone(), n.dm.clone());
    let m = said(&mut n.ada, &channel, "im Kanal").await;
    react(&mut n.bob, &m, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());

    reactions_setting(&mut n.ada, "all").await;
    react(&mut n.cara, &m, "🎉").await;
    let notice = common::ws::until(&mut n.ws, |f| f["op"] == "rx").await;
    assert_eq!(notice["server"], server.as_str());
    assert_eq!(notice["channel"], channel.as_str());
    assert_eq!(notice["emoji"], "🎉");
    assert_eq!(notice["from"]["name"], "Cara");
    assert_eq!(notice["others"], 1);
    assert_eq!(notice["excerpt"], "im Kanal");

    reactions_setting(&mut n.ada, "off").await;
    let m = said(&mut n.ada, &dm, "privat").await;
    react(&mut n.bob, &m, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());
}

/// Nothing from someone Ada blocks, and they do not count among the
/// others; nothing where she muted the channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_reactor_or_a_muted_channel_tells_nothing(pool: PgPool) {
    let mut n = notices(pool).await;
    let channel = n.channel.clone();
    reactions_setting(&mut n.ada, "all").await;
    let res = n
        .ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", n.bob.user_id()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let m = said(&mut n.ada, &channel, "hallo").await;
    react(&mut n.bob, &m, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());
    react(&mut n.cara, &m, "👍").await;
    let notice = common::ws::until(&mut n.ws, |f| f["op"] == "rx").await;
    assert_eq!(notice["from"]["name"], "Cara");
    assert_eq!(notice["others"], 0);

    let res = n
        .ada
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/notification-settings"),
            Some(json!({"muted": true})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let m = said(&mut n.ada, &channel, "stumm").await;
    react(&mut n.cara, &m, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());
}

/// A message's author hears of its reactions at most once per window; the
/// next notice counts everyone who reacted in between, but not the author.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reactions_within_the_window_are_told_together(pool: PgPool) {
    let mut n = notices(pool).await;
    let channel = n.channel.clone();
    reactions_setting(&mut n.ada, "all").await;
    let m = said(&mut n.ada, &channel, "beliebt").await;
    react(&mut n.bob, &m, "👍").await;
    let notice = common::ws::until(&mut n.ws, |f| f["op"] == "rx").await;
    assert_eq!(notice["from"]["name"], "Bob");
    assert_eq!(notice["others"], 0);
    react(&mut n.cara, &m, "👍").await;
    react(&mut n.ada, &m, "👍").await;
    assert_eq!(notices_before_now(&mut n).await, Vec::<Value>::new());

    n.state
        .limiter
        .refund("push-reaction", m["id"].as_str().unwrap());
    react(&mut n.bob, &m, "❤️").await;
    let notice = common::ws::until(&mut n.ws, |f| f["op"] == "rx").await;
    assert_eq!(notice["from"]["name"], "Bob");
    assert_eq!(notice["emoji"], "❤️");
    assert_eq!(notice["others"], 1);
}

/// `reactions` is "dms" until changed; a `PUT` without it, as the web client
/// sends to change another switch, keeps it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_reaction_setting_outlives_a_put_without_it(pool: PgPool) {
    let (mut a, _) = users(&pool, true).await;
    let read = a.send(Method::GET, "/api/notification-privacy", None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(
        read.body,
        json!({"hide_content": false, "reactions": "dms", "live_notices": true})
    );
    reactions_setting(&mut a, "all").await;
    let res = a
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({"hide_content": true, "reactions": "all", "live_notices": true})
    );
    let read = a.send(Method::GET, "/api/notification-privacy", None).await;
    assert_eq!(
        read.body,
        json!({"hide_content": true, "reactions": "all", "live_notices": true})
    );
    let res = a
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({"hide_content": true, "reactions": "always"})),
        )
        .await;
    assert!(res.status.is_client_error(), "{} {}", res.status, res.body);
}
