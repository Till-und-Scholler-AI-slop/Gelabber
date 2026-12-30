use crate::common;

use axum::http::{Method, StatusCode};
use common::Client;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup(pool: PgPool) -> (Client, Client, String, String) {
    let mut a = Client::new(pool.clone());
    a.bootstrap().await;
    assert_eq!(
        a.register("a@test.example", "test-pass-123", "Ada")
            .await
            .status,
        StatusCode::CREATED
    );
    let mut b = Client::new(pool);
    b.bootstrap().await;
    assert_eq!(
        b.register("b@test.example", "test-pass-123", "Bob")
            .await
            .status,
        StatusCode::CREATED
    );
    let server = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Chat"})))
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
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let joined = b
        .send(
            Method::POST,
            &format!(
                "/api/invites/{}/join",
                invite.body["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    (a, b, sid, cid)
}
async fn post(client: &mut Client, channel: &str, text: &str) -> Value {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content":text})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body
}
async fn read(client: &mut Client, channel: &str, message: &Value) -> Value {
    let r = client
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/read"),
            Some(json!({"message_id":message["id"]})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}
async fn summary(client: &mut Client, channel: &str) -> Value {
    let r = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["channel_id"] == channel)
        .unwrap()
        .clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cursors_are_monotonic_cross_device_and_preserve_later_messages(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let first = post(&mut a, &channel, "first").await;
    post(&mut b, &channel, "mine").await;
    let second = post(&mut a, &channel, "second").await;
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 2);
    let through_first = read(&mut b, &channel, &first).await;
    assert_eq!(through_first["unread_count"], 1);
    // Another device shares the account, not the frontend state.
    let mut device = Client::new(pool);
    device.jar = b.jar.clone();
    device.csrf = b.csrf.clone();
    device.user_id = b.user_id.clone();
    assert_eq!(
        read(&mut device, &channel, &second).await["unread_count"],
        0
    );
    let third = post(&mut a, &channel, "arrived later").await;
    let stale = read(&mut b, &channel, &first).await;
    assert_eq!(stale["read_message_id"], second["id"]);
    assert_eq!(stale["unread_count"], 1);
    // A deleted boundary must not erase the read floor or include old history again.
    assert_eq!(
        a.send(
            Method::DELETE,
            &format!("/api/messages/{}", second["id"].as_str().unwrap()),
            None
        )
        .await
        .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 1);
    read(&mut b, &channel, &third).await;
    assert_eq!(summary(&mut device, &channel).await["unread_count"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_devices_cannot_move_a_read_cursor_backwards(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let first = post(&mut a, &channel, "one").await;
    let second = post(&mut a, &channel, "two").await;
    let mut other = Client::new(pool);
    other.jar = b.jar.clone();
    other.csrf = b.csrf.clone();
    other.user_id = b.user_id.clone();
    let (_, _) = tokio::join!(
        read(&mut b, &channel, &second),
        read(&mut other, &channel, &first)
    );
    let state = summary(&mut b, &channel).await;
    assert_eq!(state["read_message_id"], second["id"]);
    assert_eq!(state["unread_count"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn workflows_are_private_and_rejoin_starts_a_new_scope(pool: PgPool) {
    let (mut a, mut b, sid, channel) = setup(pool.clone()).await;
    let message = post(&mut a, &channel, "secret word").await;
    let private = a
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({"name":"Private"})),
        )
        .await;
    let private_channel = private.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let other = post(&mut a, private_channel, "secret word").await;
    for path in [
        format!("/api/channels/{private_channel}/messages/search?q=secret"),
        format!("/api/channels/{sid}/messages/search?q=secret"),
    ] {
        assert_eq!(
            b.send(Method::GET, &path, None).await.status,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        b.send(
            Method::PUT,
            &format!("/api/channels/{channel}/read"),
            Some(json!({"message_id":other["id"]}))
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    read(&mut b, &channel, &message).await;
    let user: Uuid = b.user_id().parse().unwrap();
    let server: Uuid = sid.parse().unwrap();
    sqlx::query("DELETE FROM server_members WHERE server_id=$1 AND user_id=$2")
        .bind(server)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        b.send(
            Method::PUT,
            &format!("/api/channels/{channel}/read"),
            Some(json!({"message_id":message["id"]}))
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
    let states = b.send(Method::GET, "/api/messages/unread", None).await;
    assert!(
        !states
            .body
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["channel_id"] == channel)
    );
    sqlx::query(
        "INSERT INTO server_members(server_id,user_id,joined_at) VALUES($1,$2,clock_timestamp())",
    )
    .bind(server)
    .bind(user)
    .execute(&pool)
    .await
    .unwrap();
    let reset = summary(&mut b, &channel).await;
    assert!(reset["read_message_id"].is_null());
    assert_eq!(reset["unread_count"], 0);
    post(&mut a, &channel, "after rejoin").await;
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn postgres_search_tracks_edits_deletes_and_pages_stably(pool: PgPool) {
    let (mut a, mut b, sid, channel) = setup(pool.clone()).await;
    let first = post(&mut a, &channel, "red fox").await;
    let second = post(&mut a, &channel, "red bird").await;
    post(&mut a, &channel, "a red fox jumps").await;
    let route = format!("/api/channels/{channel}/messages/search?q=red&limit=1");
    let page = b.send(Method::GET, &route, None).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["has_more"], true);
    let row = &page.body["messages"][0];
    let before = format!(
        "{}|{}",
        row["created_at"].as_str().unwrap(),
        row["id"].as_str().unwrap()
    );
    let older = b
        .send(Method::GET, &format!("{route}&before={before}"), None)
        .await;
    assert_eq!(older.body["messages"][0]["id"], second["id"]);
    a.send(
        Method::PATCH,
        &format!("/api/messages/{}", first["id"].as_str().unwrap()),
        Some(json!({"content":"blue fox"})),
    )
    .await;
    a.send(
        Method::DELETE,
        &format!("/api/messages/{}", second["id"].as_str().unwrap()),
        None,
    )
    .await;
    // Read/search rights remain even when posting is revoked.
    assert_eq!(
        a.send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions":["view_channels"]}))
        )
        .await
        .status,
        StatusCode::OK
    );
    let result = b
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=red"),
            None,
        )
        .await;
    assert_eq!(result.status, StatusCode::OK, "{}", result.body);
    assert_eq!(result.body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(
        b.send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=%22blue%20fox%22"),
            None
        )
        .await
        .body["messages"][0]["id"],
        first["id"]
    );
    assert_eq!(
        b.send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=%20"),
            None
        )
        .await
        .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Postgres refuses NUL in text; that is the caller's error, not a 500.
    let nul = b
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=a%00b"),
            None,
        )
        .await;
    assert_eq!(nul.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", nul.body);
    assert_eq!(nul.body["fields"]["q"], "invalid");
    let missing = b
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search"),
            None,
        )
        .await;
    assert_eq!(
        missing.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        missing.body
    );
    assert_eq!(missing.body["fields"]["q"], "required");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dm_unread_and_search_are_participant_scoped(pool: PgPool) {
    let (mut a, mut b, _, _) = setup(pool.clone()).await;
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id":b.user_id()})),
        )
        .await;
    assert_eq!(dm.status, StatusCode::CREATED, "{}", dm.body);
    let channel = dm.body["id"].as_str().unwrap();
    let message = post(&mut a, channel, "private fox").await;
    assert_eq!(summary(&mut a, channel).await["unread_count"], 0);
    assert_eq!(summary(&mut b, channel).await["unread_count"], 1);
    assert!(summary(&mut b, channel).await["server_id"].is_null());
    assert_eq!(
        b.send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=fox"),
            None
        )
        .await
        .body["messages"][0]["id"],
        message["id"]
    );
    read(&mut b, channel, &message).await;
    let mut foreign = Client::new(pool);
    foreign.bootstrap().await;
    foreign
        .register("c@test.example", "test-pass-123", "Cara")
        .await;
    assert_eq!(
        foreign
            .send(
                Method::GET,
                &format!("/api/channels/{channel}/messages/search?q=fox"),
                None
            )
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        foreign
            .send(
                Method::PUT,
                &format!("/api/channels/{channel}/read"),
                Some(json!({"message_id":message["id"]}))
            )
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_transaction_started_before_read_still_creates_an_unread_later_message(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let mut delayed = pool.begin().await.unwrap();
    // Freeze the older transaction's now() before the later message is read.
    let started_at: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *delayed)
        .await
        .unwrap();
    let first = post(&mut a, &channel, "already visible").await;
    read(&mut b, &channel, &first).await;
    let cid: Uuid = channel.parse().unwrap();
    let uid: Uuid = a.user_id().parse().unwrap();
    gelabber_api::gateway::delivery::lock_channel(&mut delayed, cid)
        .await
        .unwrap();
    let (id,at,order):(Uuid,chrono::DateTime<chrono::Utc>,i64)=sqlx::query_as("INSERT INTO messages(channel_id,author_id,content) VALUES($1,$2,'delayed transaction') RETURNING id,created_at,created_order").bind(cid).bind(uid).fetch_one(&mut *delayed).await.unwrap();
    delayed.commit().await.unwrap();
    let original: chrono::DateTime<chrono::Utc> =
        first["created_at"].as_str().unwrap().parse().unwrap();
    assert!(started_at < original);
    assert!(
        at > original,
        "INSERT time, rather than transaction start, preserves catch-up"
    );
    let catchup = b
        .send(
            Method::GET,
            &format!(
                "/api/channels/{channel}/messages?after={}",
                first["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(catchup.status, StatusCode::OK, "{}", catchup.body);
    assert!(
        catchup.body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|message| message["id"] == id.to_string())
    );
    assert!(order > first["created_order"].as_i64().unwrap());
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 1);
    read(&mut b, &channel, &json!({"id":id})).await;
    let edited = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", first["id"].as_str().unwrap()),
            Some(json!({"content":"edited old message"})),
        )
        .await;
    assert_eq!(edited.body["created_order"], first["created_order"]);
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn equal_timestamp_and_lower_uuid_cannot_hide_a_later_unread_insert(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let first = post(&mut a, &channel, "visible boundary").await;
    read(&mut b, &channel, &first).await;
    let at: chrono::DateTime<chrono::Utc> = first["created_at"].as_str().unwrap().parse().unwrap();
    let channel_id: Uuid = channel.parse().unwrap();
    let user_id: Uuid = a.user_id().parse().unwrap();
    let mut tx = pool.begin().await.unwrap();
    gelabber_api::gateway::delivery::lock_channel(&mut tx, channel_id)
        .await
        .unwrap();
    sqlx::query("INSERT INTO messages(id,channel_id,author_id,content,created_at) VALUES($1,$2,$3,'same timestamp',$4)")
        .bind(Uuid::nil()).bind(channel_id).bind(user_id).bind(at).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 1);
    let latest = read(&mut b, &channel, &json!({"id":Uuid::nil()})).await;
    assert_eq!(latest["unread_count"], 0);
    let stale = read(&mut b, &channel, &first).await;
    assert_eq!(stale["read_message_id"], Uuid::nil().to_string());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn search_context_is_bounded_scoped_and_keeps_the_read_cursor(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let channel_uuid = Uuid::parse_str(&channel).unwrap();
    let author_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email='a@test.example'")
        .fetch_one(&pool)
        .await
        .unwrap();
    // Deep history is independent of the current latest page and HTTP paging cost.
    let ids: Vec<Uuid> = sqlx::query_scalar("INSERT INTO messages(channel_id,author_id,content,created_at)
        SELECT $1,$2,'context-'||n,clock_timestamp()+n*interval '1 second' FROM generate_series(1,150) n
        RETURNING id")
        .bind(channel_uuid).bind(author_id).fetch_all(&pool).await.unwrap();
    let target = ids[69];
    let reaction = a
        .send(
            Method::PUT,
            &format!("/api/messages/{target}/reactions/%F0%9F%98%80"),
            None,
        )
        .await;
    assert_eq!(reaction.status, StatusCode::OK, "{}", reaction.body);
    let before = summary(&mut b, &channel).await;
    let path = format!("/api/channels/{channel}/messages/{target}/context");
    let context = b.send(Method::GET, &path, None).await;
    assert_eq!(context.status, StatusCode::OK, "{}", context.body);
    let messages = context.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 61);
    assert_eq!(context.body["target_id"], target.to_string());
    assert_eq!(messages[30]["id"], target.to_string());
    assert_eq!(messages[30]["reactions"], reaction.body["reactions"]);
    assert_eq!(messages[0]["content"], "context-40");
    assert_eq!(messages[60]["content"], "context-100");
    assert!(context.body["before"].as_str().unwrap().contains('|'));
    assert!(context.body["after"].as_str().unwrap().contains('|'));
    assert_eq!(summary(&mut b, &channel).await, before);
    // The target sits outside the standard latest page but its snapshot updates.
    let edited = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{target}"),
            Some(json!({"content":"edited context"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    let updated = b.send(Method::GET, &path, None).await;
    assert_eq!(updated.body["messages"][30]["content"], "edited context");
    assert_eq!(
        a.send(Method::DELETE, &format!("/api/messages/{target}"), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        b.send(Method::GET, &path, None).await.status,
        StatusCode::NOT_FOUND
    );
}

/// Entries read from the indexes that hold `messages` by time. The pool must
/// hold one connection: only that connection's counts are flushed.
async fn messages_walked(pool: &PgPool) -> i64 {
    sqlx::query("SELECT pg_stat_force_next_flush()")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT sum(idx_tup_read)::bigint FROM pg_stat_user_indexes \
         WHERE indexrelname IN ('messages_channel_created_id_idx', 'messages_created_at_idx')",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// GEL-787: a jump walks what it shows, however many messages lie between
/// the target and either end of the channel, or in other channels.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_jump_walks_only_the_messages_around_its_target(
    options: sqlx::postgres::PgPoolOptions,
    connect: sqlx::postgres::PgConnectOptions,
) {
    let pool = options
        .max_connections(1)
        .connect_with(connect)
        .await
        .unwrap();
    let (a, mut b, server, channel) = setup(pool.clone()).await;
    let channel_id: Uuid = channel.parse().unwrap();
    let author: Uuid = a.user_id().parse().unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "WITH other AS (
            INSERT INTO channels (server_id, name, kind) VALUES ($3, 'other', 'text') RETURNING id
        ), elsewhere AS (
            INSERT INTO messages (channel_id, author_id, content, created_at)
            SELECT other.id, $2, 'other ' || n, now() + n * interval '1 second'
            FROM other, generate_series(1, 4000) n
        )
        INSERT INTO messages (channel_id, author_id, content, created_at)
        SELECT $1, $2, 'message ' || n, now() + n * interval '1 second'
        FROM generate_series(1, 4000) n RETURNING id",
    )
    .bind(channel_id)
    .bind(author)
    .bind(server.parse::<Uuid>().unwrap())
    .fetch_all(&pool)
    .await
    .unwrap();
    sqlx::query("ANALYZE messages")
        .execute(&pool)
        .await
        .unwrap();
    for target in [ids[100], ids[2000], ids[3900]] {
        let before = messages_walked(&pool).await;
        let path = format!("/api/channels/{channel}/messages/{target}/context");
        let context = b.send(Method::GET, &path, None).await;
        assert_eq!(context.status, StatusCode::OK, "{}", context.body);
        assert_eq!(context.body["messages"].as_array().unwrap().len(), 61);
        let walked = messages_walked(&pool).await - before;
        assert!(walked >= 61, "the counters missed the request: {walked}");
        assert!(walked < 1000, "{walked} messages walked to show 61");
    }
    // Dropping the test's database waits for its connections.
    pool.close().await;
}

/// Messages of one moment are ordered by their id; the target's page starts
/// and ends in the right place among them and at the ends of the channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_jump_keeps_the_order_among_messages_of_one_moment(pool: PgPool) {
    let (a, mut b, _, channel) = setup(pool.clone()).await;
    let channel_id: Uuid = channel.parse().unwrap();
    let author: Uuid = a.user_id().parse().unwrap();
    sqlx::query(
        "INSERT INTO messages (channel_id, author_id, content, created_at)
         SELECT $1, $2, 'same moment', now() + (n / 50) * interval '1 second'
         FROM generate_series(0, 99) n",
    )
    .bind(channel_id)
    .bind(author)
    .execute(&pool)
    .await
    .unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM messages WHERE channel_id = $1 ORDER BY created_at, id")
            .bind(channel_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    for at in [0, 1, 29, 30, 49, 50, 51, 69, 70, ids.len() - 1] {
        let path = format!("/api/channels/{channel}/messages/{}/context", ids[at]);
        let context = b.send(Method::GET, &path, None).await;
        assert_eq!(context.status, StatusCode::OK, "{}", context.body);
        let shown: Vec<Uuid> = context.body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().parse().unwrap())
            .collect();
        let expected = &ids[at.saturating_sub(30)..ids.len().min(at + 31)];
        assert_eq!(shown, expected, "around message {at}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn message_context_requires_channel_or_dm_membership(pool: PgPool) {
    let (mut a, mut b, _, channel) = setup(pool.clone()).await;
    let message = post(&mut a, &channel, "private context").await;
    let target = message["id"].as_str().unwrap();
    let mut outsider = Client::new(pool);
    outsider.bootstrap().await;
    assert_eq!(
        outsider
            .register("outsider@test.example", "test-pass-123", "Outsider")
            .await
            .status,
        StatusCode::CREATED
    );
    let path = format!("/api/channels/{channel}/messages/{target}/context");
    assert_eq!(
        outsider.send(Method::GET, &path, None).await.status,
        StatusCode::NOT_FOUND
    );
    let peer = b.send(Method::GET, "/api/auth/session", None).await.body["user"]["id"].clone();
    let malformed = a
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/not-a-uuid/context"),
            None,
        )
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
    assert_eq!(malformed.body["error"], "not_found");
    a.befriend(peer.as_str().unwrap()).await;
    let dm = a
        .send(Method::POST, "/api/dms", Some(json!({"user_id":peer})))
        .await;
    assert_eq!(dm.status, StatusCode::CREATED);
    let dm_id = dm.body["id"].as_str().unwrap();
    let dm_message = post(&mut a, dm_id, "private DM context").await;
    let dm_path = format!(
        "/api/channels/{dm_id}/messages/{}/context",
        dm_message["id"].as_str().unwrap()
    );
    assert_eq!(
        b.send(Method::GET, &dm_path, None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        outsider.send(Method::GET, &dm_path, None).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        b.send(
            Method::GET,
            &format!(
                "/api/channels/{channel}/messages/{}/context",
                dm_message["id"].as_str().unwrap()
            ),
            None
        )
        .await
        .status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unread_is_capped_and_returns_to_exact_counts_after_read(pool: PgPool) {
    let (a, mut b, _, channel) = setup(pool.clone()).await;
    let cid: Uuid = channel.parse().unwrap();
    let author: Uuid = a.user_id().parse().unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO messages(channel_id,author_id,content) SELECT $1,$2,'unread' FROM generate_series(1,150) RETURNING id",
    ).bind(cid).bind(author).fetch_all(&pool).await.unwrap();
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 100);
    let boundary = json!({"id": ids[139]});
    assert_eq!(read(&mut b, &channel, &boundary).await["unread_count"], 10);
    assert_eq!(summary(&mut b, &channel).await["unread_count"], 10);
    // Behind a read position too, and the mentions are not cut at 100.
    let reader: Uuid = b.user_id().parse().unwrap();
    sqlx::query(
        "INSERT INTO messages(channel_id,author_id,content,mentions) SELECT $1,$2,'@',ARRAY[$3] FROM generate_series(1,150)",
    ).bind(cid).bind(author).bind(reader).execute(&pool).await.unwrap();
    let row = summary(&mut b, &channel).await;
    assert_eq!(row["unread_count"], 100, "{row}");
    assert_eq!(row["mention_count"], 150, "{row}");
}

/// GEL-795: after an event a client asks for the conversations it was in.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unread_of_named_channels_shows_only_what_the_caller_sees(pool: PgPool) {
    let (mut a, mut b, sid, channel) = setup(pool.clone()).await;
    let second = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/channels"),
            Some(json!({"name":"second","kind":"text"})),
        )
        .await;
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.body);
    let second = second.body["id"].as_str().unwrap().to_owned();
    // A server b is no member of.
    let foreign = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Other"})))
        .await;
    let foreign = foreign.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for id in [&channel, &second, &foreign] {
        post(&mut a, id, "hello").await;
    }
    let ask = |ids: String| format!("/api/messages/unread?channels={ids}");

    let all = b.send(Method::GET, "/api/messages/unread", None).await;
    let one = b.send(Method::GET, &ask(channel.clone()), None).await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.body);
    let rows = one.body.as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["unread_count"], 1);
    // The same row as in the whole list.
    assert!(all.body.as_array().unwrap().contains(&rows[0]));

    let both = b
        .send(Method::GET, &ask(format!("{channel},{second}")), None)
        .await;
    assert_eq!(both.body.as_array().unwrap().len(), 2);

    // A channel out of sight and one that does not exist look the same.
    let hidden = b.send(Method::GET, &ask(foreign), None).await;
    let unknown = b
        .send(Method::GET, &ask(Uuid::new_v4().to_string()), None)
        .await;
    assert_eq!(hidden.status, StatusCode::OK);
    assert_eq!(unknown.status, StatusCode::OK);
    assert_eq!(hidden.body, json!([]));
    assert_eq!(unknown.body, json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unread_names_at_most_fifty_channels(pool: PgPool) {
    let (_a, mut b, _sid, channel) = setup(pool).await;
    let ask = |count: usize| {
        let ids = vec![channel.as_str(); count].join(",");
        format!("/api/messages/unread?channels={ids}")
    };
    let most = b.send(Method::GET, &ask(50), None).await;
    assert_eq!(most.status, StatusCode::OK, "{}", most.body);
    assert_eq!(most.body.as_array().unwrap().len(), 1);
    let more = b.send(Method::GET, &ask(51), None).await;
    assert_eq!(more.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(more.body["fields"]["channels"], "too_many");
    let broken = b
        .send(Method::GET, "/api/messages/unread?channels=nonsense", None)
        .await;
    assert_eq!(broken.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(broken.body["fields"]["channels"], "invalid");
}
