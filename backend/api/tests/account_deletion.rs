//! Deleting an account (#519): `DELETE /api/me`, the grace period after
//! it (GEL-291) and the purge that leaves a tombstone.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::SinkExt;
use gelabber_api::AppState;
use gelabber_api::account::deletion::{self, Purge};
use gelabber_api::mail::Mailer;
use gelabber_api::storage::StoreError;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use common::Client;
use common::ws::{self, connect, until};

use crate::account_export::{built, download, json_entry};

const PASSWORD: &str = "test-pass-123";

async fn signed_up(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// A second browser signed in to the same account.
async fn signed_in(state: &AppState, email: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.login(email, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    client
}

/// The messages go with the account unless `body` chooses otherwise.
async fn delete_me(client: &mut Client, mut body: Value) -> common::Response {
    body.as_object_mut()
        .unwrap()
        .entry("keep_messages")
        .or_insert(json!(false));
    client.send(Method::DELETE, "/api/me", Some(body)).await
}

async fn create_server(client: &mut Client, name: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn invite(client: &mut Client, server_id: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

async fn join(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

fn text_channel_id(server: &Value) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn post(client: &mut Client, channel_id: &str, body: Value) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// The purge and storage cleanup workers are off: the tests run their
/// passes by hand ([`purged`], `cleanup::delete_pending`), so an account
/// stays as phase one left it, and a queued object stays queued, until then.
/// No grace period (`API_ACCOUNT_DELETION_GRACE_DAYS=0`): a deletion is
/// carried out at once, as before GEL-291; [`grace_state`] has the default.
fn state(pool: PgPool) -> AppState {
    let mut state = grace_state(pool);
    state.account_deletion_grace_days = 0;
    state
}

/// [`state`] with the default grace period of 14 days.
fn grace_state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.workers.account_purge = None;
    state.workers.storage_cleanup = None;
    state
}

fn ws_state(pool: PgPool) -> AppState {
    let mut state = common::ws_state(pool);
    state.workers.account_purge = None;
    state.workers.storage_cleanup = None;
    state.account_deletion_grace_days = 0;
    state
}

async fn serve(pool: PgPool) -> (std::net::SocketAddr, AppState) {
    let state = ws_state(pool);
    (common::serve_ws_state(state.clone()).await, state)
}

/// Waits until `mailer` has taken `count` mails, and returns them.
async fn mails(mailer: &Mailer, count: usize) -> Vec<gelabber_api::mail::Sent> {
    tokio::time::timeout(Duration::from_secs(5), async {
        while mailer.outbox().len() < count {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{count} mails expected: {:?}", mailer.outbox()));
    let sent = mailer.outbox();
    assert_eq!(sent.len(), count, "{sent:?}");
    sent
}

/// One purge pass leaves only the account's tombstone: its id and dates,
/// no name, and the id for address and username.
async fn purged(state: &AppState, user_id: Uuid) {
    /// Purged, name, address, username, password hash, avatar.
    type Tombstone = (bool, String, String, String, Option<String>, Option<String>);
    deletion::purge_pending(state).await.unwrap();
    let tombstone: Option<Tombstone> = sqlx::query_as(
        "SELECT purged_at IS NOT NULL, name, email, username, password_hash, avatar_url \
             FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .unwrap();
    let id = user_id.to_string();
    assert_eq!(
        tombstone,
        Some((true, String::new(), id.clone(), id, None, None)),
        "account {user_id} was not purged"
    );
}

/// Moves the end of the account's grace period to the past, as if 14 days
/// had gone by.
async fn grace_over(pool: &PgPool, user_id: Uuid) {
    let moved = sqlx::query(
        "UPDATE users SET deletion_due_at = now() - interval '1 second' \
         WHERE id = $1 AND deletion_due_at IS NOT NULL",
    )
    .bind(user_id)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(
        moved.rows_affected(),
        1,
        "{user_id} is not waiting for deletion"
    );
}

/// No row refers to the purged account but those [`deletion::KEPT_REFERENCES`]
/// names, in every table that has a foreign key to `users`.
async fn nothing_refers_to(pool: &PgPool, user_id: Uuid) {
    let mut conn = pool.acquire().await.unwrap();
    for reference in deletion::references(&mut conn).await.unwrap() {
        if reference.purge == Purge::Keep {
            continue;
        }
        let sql = format!(
            "SELECT COUNT(*) FROM {} WHERE {} = $1",
            reference.table, reference.column
        );
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(user_id)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
        assert_eq!(left, 0, "{}.{}", reference.table, reference.column);
    }
}

async fn count(pool: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_owner_is_told_which_servers_to_hand_over_first(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let home = create_server(&mut ada, "Wohnzimmer").await;
    let code = invite(&mut ada, &id_of(&home)).await;
    join(&mut bob, &code).await;
    // A blocked server cannot be handed over but still counts.
    let blocked = create_server(&mut ada, "Keller").await;
    sqlx::query("UPDATE servers SET blocked_at = now() WHERE id = $1")
        .bind(Uuid::parse_str(&id_of(&blocked)).unwrap())
        .execute(&pool)
        .await
        .unwrap();

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "owns_servers");
    assert_eq!(
        res.body["servers"],
        json!([
            { "id": id_of(&home), "name": "Wohnzimmer", "member_count": 2 },
            { "id": id_of(&blocked), "name": "Keller", "member_count": 1 },
        ])
    );
    // Nothing changed.
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let marked = count(
        &pool,
        "SELECT COUNT(*) FROM users WHERE id = $1 AND deleted_at IS NOT NULL",
        ada_id,
    )
    .await;
    assert_eq!(marked, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_wrong_password_is_refused_and_counts_like_a_failed_login(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;

    let res = delete_me(&mut ada, json!({})).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "required");

    for _ in 0..10 {
        let res = delete_me(&mut ada, json!({ "password": "not the one" })).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["password"], "wrong");
    }
    let res = delete_me(&mut ada, json!({ "password": "not the one" })).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert!(res.headers.contains_key("retry-after"));
    // The count belongs to the account's sessions (GEL-44): signing in
    // still works.
    let mut other = Client::from_state(state.clone());
    other.bootstrap().await;
    let res = other.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_ends_every_session_and_leaves_every_server_at_once(pool: PgPool) {
    let (addr, state) = serve(pool.clone()).await;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut ada_phone = signed_in(&state, "ada@example.com").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut bob, "Team").await;
    let server_id = id_of(&server);
    let code = invite(&mut bob, &server_id).await;
    join(&mut ada, &code).await;
    let ada_id = ada.user_id().to_owned();

    let mut bob_ws = connect(addr, &bob).await;
    bob_ws
        .send(Message::Text(
            json!({ "op": "s", "s": server_id }).to_string().into(),
        ))
        .await
        .unwrap();
    until(&mut bob_ws, |f| f["op"] == "ok").await;
    let mut phone_ws = connect(addr, &ada_phone).await;
    until(&mut phone_ws, |f| f["op"] == "h" || f["op"] == "hello").await;

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert!(res.body["csrf_token"].is_string());
    assert!(
        res.set_cookie(common::SESSION)
            .is_some_and(|c| c.contains("Max-Age=0")),
        "{:?}",
        res.headers
    );
    assert!(!ada.jar.contains_key(common::SESSION));

    // Members see the person leave.
    let frame = until(&mut bob_ws, |f| f["op"] == "e" && f["d"]["k"] == "x").await;
    assert_eq!(frame["t"], "d", "{frame}");
    assert_eq!(frame["s"], server_id.as_str(), "{frame}");
    assert_eq!(frame["i"], ada_id.as_str(), "{frame}");
    let detail = bob
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    let members: Vec<&str> = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["user_id"].as_str().unwrap())
        .collect();
    assert!(!members.contains(&ada_id.as_str()), "{members:?}");

    // The other device is signed out and its socket closed.
    ws::closed(&mut phone_ws).await;
    let res = ada_phone.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    // Nobody can sign in, read the card or open a DM any more.
    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let res = again.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    assert_eq!(res.body["error"], "invalid_credentials");
    let res = bob
        .send(Method::GET, &format!("/api/users/{ada_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_purge_removes_messages_files_reactions_and_the_row(pool: PgPool) {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
    let state = state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_up(&state, "cara@example.com", "Cara").await;
    let server = create_server(&mut bob, "Team").await;
    let server_id = id_of(&server);
    let sid = Uuid::parse_str(&server_id).unwrap();
    let channel_id = text_channel_id(&server);
    let code = invite(&mut bob, &server_id).await;
    join(&mut ada, &code).await;
    join(&mut cara, &code).await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let cara_id = Uuid::parse_str(cara.user_id()).unwrap();

    // Profile images; the first avatar, replaced, is a recent one, and
    // both are animated: a still and an animation each (GEL-330).
    let gif = common::pictures::gif(64, 64, 2);
    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/gif", gif.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let recent_url = body["avatar_url"].as_str().unwrap().to_owned();
    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/gif", gif)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let avatar_url = body["avatar_url"].as_str().unwrap().to_owned();
    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let banner_url = body["banner_url"].as_str().unwrap().to_owned();

    // A message with a file, one without, and an upload never sent.
    let presign =
        |name: &str| json!({ "filename": name, "content_type": "image/png", "size": PNG.len() });
    let signed = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(presign("cat.png")),
        )
        .await;
    assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
    let sent_file = id_of(&signed.body);
    ada.store
        .put(&format!("att/{sent_file}"), "image/png", PNG.to_vec())
        .await
        .unwrap();
    post(
        &mut ada,
        &channel_id,
        json!({ "content": "look", "attachment_ids": [sent_file] }),
    )
    .await;
    post(&mut ada, &channel_id, json!({ "content": "hallo" })).await;
    let pending = ada
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/attachments"),
            Some(presign("later.png")),
        )
        .await;
    assert_eq!(pending.status, StatusCode::CREATED, "{}", pending.body);
    let pending_file = id_of(&pending.body);

    // A reply to her, and her reaction on Bob's message.
    let bobs = post(&mut bob, &channel_id, json!({ "content": "moin" })).await;
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/messages/{}/reactions/%F0%9F%91%8D", id_of(&bobs)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Rows the purge must leave: a ban she issued, a report and a flag she
    // filed and the beta invitation she used. An identity and a notice
    // that one of her reports was handled go.
    sqlx::query("INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3)")
        .bind(sid)
        .bind(cara_id)
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
        .bind(sid)
        .bind(cara_id)
        .execute(&pool)
        .await
        .unwrap();
    let report: Uuid = sqlx::query_scalar(
        "INSERT INTO reports (target_kind, target_id, server_id, reporter_id, reason) \
         VALUES ('server', $1, $1, $2, 'spam') RETURNING id",
    )
    .bind(sid)
    .bind(ada_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let flag: Uuid = sqlx::query_scalar(
        "INSERT INTO message_flags \
             (server_id, channel_id, message_id, reporter_id, reason, snapshot) \
         VALUES ($1, gen_random_uuid(), gen_random_uuid(), $2, 'spam', '{}') RETURNING id",
    )
    .bind(sid)
    .bind(ada_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO report_notices (user_id, target_kind, target_name) \
         VALUES ($1, 'server', 'Keller')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    let invitation: Uuid = sqlx::query_scalar(
        "INSERT INTO beta_invitations (code, used_by, used_at) VALUES ('ABCDEFGHJKMN', $1, now()) \
         RETURNING id",
    )
    .bind(ada_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO user_identities (provider, subject, user_id, email) \
         VALUES ('google', 'ada-sub', $1, 'ada@example.com')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    // The row stays as a tombstone (GEL-291): what the database removed
    // with it, the purge removes now, settings and secrets included.
    sqlx::query("INSERT INTO account_themes (user_id, revision, document) VALUES ($1, 1, '{}')")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_display_settings (user_id, reactions) VALUES ($1, false)")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO gif_favourites (user_id, slug, gif) VALUES ($1, 'hammer', '{}')")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO scheduled_messages (author_id, content, reply_mention, send_at, next_attempt) \
         VALUES ($1, 'später', true, now() + interval '1 day', now() + interval '1 day')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO bookmarks (user_id, message_id, created_at) \
         VALUES ($1, gen_random_uuid(), now())",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO content_acknowledgements (user_id, server_id) \
         SELECT $1, id FROM servers LIMIT 1",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_totp (user_id, secret_enc) VALUES ($1, '\\x00')")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_blocks (blocker_id, blocked_id) VALUES ($1, $2)")
        .bind(cara_id)
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    // The names the two gave each other (GEL-313) go with either account.
    for (owner, target) in [(ada_id, cara_id), (cara_id, ada_id)] {
        sqlx::query(
            "INSERT INTO user_nicknames (owner_id, target_id, nickname, updated_at) \
             VALUES ($1, $2, 'Spitz', now())",
        )
        .bind(owner)
        .bind(target)
        .execute(&pool)
        .await
        .unwrap();
    }

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ada_id).await;
    nothing_refers_to(&pool, ada_id).await;

    for (sql, what) in [
        (
            "SELECT COUNT(*) FROM messages WHERE author_id = $1",
            "messages",
        ),
        (
            "SELECT COUNT(*) FROM attachments WHERE uploader_id = $1",
            "attachments",
        ),
        (
            "SELECT COUNT(*) FROM message_reactions WHERE user_id = $1",
            "reactions",
        ),
        (
            "SELECT COUNT(*) FROM user_identities WHERE user_id = $1",
            "identities",
        ),
        (
            "SELECT COUNT(*) FROM upload_daily_usage WHERE uploader_id = $1",
            "ledger",
        ),
        (
            "SELECT COUNT(*) FROM sessions WHERE user_id = $1",
            "sessions",
        ),
        (
            "SELECT COUNT(*) FROM account_devices_seen WHERE user_id = $1",
            "devices",
        ),
        (
            "SELECT COUNT(*) FROM report_notices WHERE user_id = $1",
            "report notices",
        ),
        (
            "SELECT COUNT(*) FROM user_display_settings WHERE user_id = $1",
            "display settings",
        ),
        (
            "SELECT COUNT(*) FROM gif_favourites WHERE user_id = $1",
            "favourite GIFs",
        ),
        (
            "SELECT COUNT(*) FROM scheduled_messages WHERE author_id = $1",
            "scheduled messages",
        ),
        (
            "SELECT COUNT(*) FROM bookmarks WHERE user_id = $1",
            "bookmarks",
        ),
        (
            "SELECT COUNT(*) FROM content_acknowledgements WHERE user_id = $1",
            "confirmed content notices",
        ),
        (
            "SELECT COUNT(*) FROM user_nicknames WHERE owner_id = $1 OR target_id = $1",
            "nicknames",
        ),
        (
            "SELECT COUNT(*) FROM user_avatar_history WHERE user_id = $1",
            "recent avatars",
        ),
    ] {
        assert_eq!(count(&pool, sql, ada_id).await, 0, "{what}");
    }
    // The files are queued (kept as rows until their upload links have
    // expired), the unsent upload without a reservation left to settle.
    for key in [format!("att/{sent_file}"), format!("att/{pending_file}")] {
        let reserved: Option<i64> =
            sqlx::query_scalar("SELECT reserved_bytes FROM storage_cleanup WHERE object_key = $1")
                .bind(&key)
                .fetch_optional(&pool)
                .await
                .unwrap();
        assert_eq!(reserved, Some(0), "{key}");
    }
    // One pass of the storage worker deletes every object that is due.
    gelabber_api::attachments::cleanup::delete_pending(&state, 32)
        .await
        .unwrap();
    let still_key = |url: &str| {
        assert!(
            gelabber_api::avatars::UploadedAvatar::parse(url)
                .is_some_and(gelabber_api::avatars::UploadedAvatar::animated),
            "{url} is not an animated avatar"
        );
        url.trim_start_matches("/api/").to_owned()
    };
    let (avatar_key, recent_key) = (still_key(&avatar_url), still_key(&recent_url));
    let banner_key = banner_url.trim_start_matches("/api/").to_owned();
    for key in [
        format!("att/{sent_file}"),
        format!("{avatar_key}/animated"),
        format!("{recent_key}/animated"),
        avatar_key,
        banner_key,
        recent_key,
    ] {
        assert!(
            matches!(state.store.head(&key).await, Err(StoreError::NotFound)),
            "{key} is still stored"
        );
    }

    // Bob's own message stays, without her reaction.
    let page = bob
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{}", page.body);
    assert_eq!(messages[0]["id"], id_of(&bobs).as_str());
    assert_eq!(messages[0]["reactions"], json!([]));

    // The ban stays without its issuer; report and invitation stay too.
    let bans = bob
        .send(Method::GET, &format!("/api/servers/{server_id}/bans"), None)
        .await;
    assert_eq!(bans.status, StatusCode::OK, "{}", bans.body);
    assert_eq!(bans.body[0]["user_id"], cara_id.to_string());
    assert_eq!(bans.body[0]["banned_by"], Value::Null);
    let reporter: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT reporter_id FROM reports WHERE id = $1")
            .bind(report)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(reporter, Some(None));
    let flagger: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT reporter_id FROM message_flags WHERE id = $1")
            .bind(flag)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(flagger, Some(None));
    let used_by: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT used_by FROM beta_invitations WHERE id = $1")
            .bind(invitation)
            .fetch_optional(&pool)
            .await
            .unwrap();
    assert_eq!(used_by, Some(None));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn invites_go_at_once_and_the_address_is_free_after_the_purge(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut bob, "Team").await;
    let code = invite(&mut bob, &id_of(&server)).await;
    join(&mut ada, &code).await;
    let hers = invite(&mut ada, &id_of(&server)).await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let mut cara = signed_up(&state, "cara@example.com", "Cara").await;
    let res = cara
        .send(Method::POST, &format!("/api/invites/{hers}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    purged(&state, ada_id).await;
    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let res = again
        .register("ada@example.com", "a new password", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_ne!(again.user_id(), ada_id.to_string());
}

/// The peer keeps the DM with their own messages (GEL-291): it stays
/// readable, shows a deleted user and takes nothing new. Once the peer is
/// deleted too, it goes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_peer_keeps_a_dm_with_their_own_messages(pool: PgPool) {
    let (addr, state) = serve(pool.clone()).await;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let bob_id = Uuid::parse_str(bob.user_id()).unwrap();
    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let dm = id_of(&res.body);
    post(&mut ada, &dm, json!({ "content": "hi" })).await;
    let bobs = post(&mut bob, &dm, json!({ "content": "hey" })).await;

    let mut bob_ws = connect(addr, &bob).await;
    until(&mut bob_ws, |f| f["op"] == "h" || f["op"] == "hello").await;

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ada_id).await;

    // Bob's list reloads and shows a deleted user.
    let frame = until(&mut bob_ws, |f| f["op"] == "dm").await;
    assert_eq!(frame["c"], dm.as_str(), "{frame}");
    let list = bob.send(Method::GET, "/api/dms", None).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(
        list.body[0]["peer"],
        json!({
            "id": ada_id, "name": "", "avatar_url": null, "deleted": true, "status_emoji": null,
            "name_font": null, "name_color": null, "avatar_decoration": null, "accent_color": null,
            "tag": null,
        }),
        "{}",
        list.body
    );
    let page = bob
        .send(Method::GET, &format!("/api/channels/{dm}/messages"), None)
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{}", page.body);
    assert_eq!(messages[0]["id"], id_of(&bobs).as_str());
    let res = bob
        .send(
            Method::POST,
            &format!("/api/channels/{dm}/messages"),
            Some(json!({ "content": "still there?" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "peer_deleted");

    let res = delete_me(&mut bob, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, bob_id).await;
    let dm_id = Uuid::parse_str(&dm).unwrap();
    for sql in [
        "SELECT COUNT(*) FROM channels WHERE id = $1",
        "SELECT COUNT(*) FROM messages WHERE channel_id = $1",
    ] {
        assert_eq!(count(&pool, sql, dm_id).await, 0, "{sql}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_purge_mails_the_old_address_in_its_language(pool: PgPool) {
    let mut state = state(pool.clone());
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    // With mail on, a registration must be confirmed before it signs in.
    let mut ada = Client::from_state(state.clone());
    ada.bootstrap().await;
    let res = ada.register("ada@example.com", PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    // The confirmation mail goes out in the background; it is the first.
    mails(&mailer, 1).await;
    sqlx::query(
        "UPDATE users SET email_verified_at = now(), registration_pending = false, locale = 'en' \
         WHERE email = 'ada@example.com'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = ada.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ada_id).await;
    let sent = mails(&mailer, 2).await;
    let last = sent.last().expect("a mail");
    assert_eq!(last.to, "ada@example.com");
    assert_eq!(last.subject, "Your Gelabber account has been deleted");
}

/// GEL-179: an operator's deletion is the same deletion. The person is
/// signed out at once and leaves the servers, and the purge removes the
/// account and mails its address in its language.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_operator_deletes_an_account_like_its_owner_does(pool: PgPool) {
    let mut state = state(pool.clone());
    state.operators = Arc::new(HashSet::from(["lena@example.com".to_owned()]));
    let mut lena = signed_up(&state, "lena@example.com", "Lena").await;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let home = create_server(&mut lena, "Wohnzimmer").await;
    let code = invite(&mut lena, &id_of(&home)).await;
    join(&mut ada, &code).await;
    sqlx::query("UPDATE users SET locale = 'en' WHERE email = 'ada@example.com'")
        .execute(&pool)
        .await
        .unwrap();
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/accounts/{ada_id}/delete"),
            Some(json!({ "email": "ada@example.com", "note": "Asked by mail", "servers": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let detail = lena
        .send(Method::GET, &format!("/api/servers/{}", id_of(&home)), None)
        .await;
    assert_eq!(detail.body["members"].as_array().unwrap().len(), 1);

    let mut mailed = state.clone();
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    mailed.mail = Some(mailer.clone());
    purged(&mailed, ada_id).await;
    let sent = common::settled_mails(&mailer).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].to, "ada@example.com");
    assert_eq!(sent[0].subject, "Your Gelabber account has been deleted");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_without_a_password_confirms_with_its_address(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["email"], "required");
    let res = delete_me(&mut ada, json!({ "email": "bob@example.com" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["email"], "wrong");

    // A sign-in older than the window must be repeated first.
    sqlx::query(
        "UPDATE sessions SET created_at = now() - interval '11 minutes' WHERE user_id = $1",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    let res = delete_me(&mut ada, json!({ "email": "ada@example.com" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "reauth_required");

    sqlx::query("UPDATE sessions SET created_at = now() WHERE user_id = $1")
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    let res = delete_me(&mut ada, json!({ "email": " ADA@example.com " })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_provider_sign_in_does_not_find_an_account_under_deletion(pool: PgPool) {
    use gelabber_api::auth::oidc::link::{self, Identity, SignIn};

    let state = state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    sqlx::query(
        "INSERT INTO user_identities (provider, subject, user_id, email) \
         VALUES ('google', 'ada-sub', $1, 'ada@example.com')",
    )
    .bind(ada_id)
    .execute(&pool)
    .await
    .unwrap();
    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let marked = count(
        &pool,
        "SELECT COUNT(*) FROM users WHERE id = $1 AND deleted_at IS NOT NULL",
        ada_id,
    )
    .await;
    assert_eq!(marked, 1);

    let mut conn = pool.acquire().await.unwrap();
    let identity = Identity {
        provider: "google",
        subject: "ada-sub",
        email: Some("ada@example.com"),
        email_verified: true,
    };
    let found = link::sign_in(&mut conn, &identity, None).await.unwrap();
    assert_eq!(found, SignIn::New { takeover: None });
}

/// A server created while the deletion runs is either seen by it (409) or
/// refused, never left owned by a deleted account.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_created_during_the_deletion_is_never_left_behind(pool: PgPool) {
    let state = state(pool.clone());
    let ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let browser = |client: &Client| {
        let mut other = Client::from_state(state.clone());
        other.jar = client.jar.clone();
        other.csrf = client.csrf.clone();
        other
    };

    // The deletion holds the row first: the server is refused.
    let mut deleting = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(ada_id)
        .execute(&mut *deleting)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(ada_id)
        .execute(&mut *deleting)
        .await
        .unwrap();
    let mut creator = browser(&ada);
    let create = tokio::spawn(async move {
        creator
            .send(
                Method::POST,
                "/api/servers",
                Some(json!({ "name": "Spät" })),
            )
            .await
    });
    // The create waits for the row.
    common::lock_waiters(&pool, 1, || create.is_finished()).await;
    deleting.rollback().await.unwrap();
    let res = create.await.unwrap();
    // Rolled back, so this time the account is alive and the server made.
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server_id = id_of(&res.body);

    // Committed instead: refused.
    let mut deleting = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(ada_id)
        .execute(&mut *deleting)
        .await
        .unwrap();
    // Phase one would refuse while she owns a server; hand it away first.
    sqlx::query("DELETE FROM servers WHERE id = $1")
        .bind(Uuid::parse_str(&server_id).unwrap())
        .execute(&mut *deleting)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(ada_id)
        .execute(&mut *deleting)
        .await
        .unwrap();
    let mut creator = browser(&ada);
    let create = tokio::spawn(async move {
        creator
            .send(
                Method::POST,
                "/api/servers",
                Some(json!({ "name": "Spät" })),
            )
            .await
    });
    common::lock_waiters(&pool, 1, || create.is_finished()).await;
    deleting.commit().await.unwrap();
    let res = create.await.unwrap();
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let owned = count(
        &pool,
        "SELECT COUNT(*) FROM servers WHERE owner_id = $1",
        ada_id,
    )
    .await;
    assert_eq!(owned, 0);
}

/// The other order: a server created first holds the row, and the deletion
/// that waited for it then answers 409.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deletion_waits_for_a_server_being_created(pool: PgPool) {
    let state = state(pool.clone());
    let ada = signed_up(&state, "ada@example.com", "Ada").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let mut creating = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR KEY SHARE")
        .bind(ada_id)
        .execute(&mut *creating)
        .await
        .unwrap();
    sqlx::query("INSERT INTO servers (name, owner_id, member_permissions) VALUES ('Neu', $1, 0)")
        .bind(ada_id)
        .execute(&mut *creating)
        .await
        .unwrap();
    let mut deleter = Client::from_state(state.clone());
    deleter.jar = ada.jar.clone();
    deleter.csrf = ada.csrf.clone();
    let delete =
        tokio::spawn(async move { delete_me(&mut deleter, json!({ "password": PASSWORD })).await });
    // The deletion waits for the row.
    common::lock_waiters(&pool, 1, || delete.is_finished()).await;
    creating.commit().await.unwrap();
    let res = delete.await.unwrap();
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["servers"][0]["name"], "Neu");
}

/// A queued object deletion whose reservation was released goes through
/// without a ledger row to settle against. One that still holds reserved
/// bytes waits for its ledger row and stays queued, which is why the purge
/// releases the person's reservations before it deletes their ledger.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_released_reservation_needs_no_ledger_row(pool: PgPool) {
    use gelabber_api::attachments::cleanup;

    let state = state(pool.clone());
    let uploader = Uuid::new_v4();
    for key in ["att/orphan", "att/reserved"] {
        state
            .store
            .put(key, "image/png", vec![1, 2, 3])
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, retain_until, quota_uploader, quota_day, \
             reserved_bytes) \
         VALUES ('att/orphan', now(), $1, CURRENT_DATE, 0), \
                ('att/reserved', now(), $1, CURRENT_DATE, 3)",
    )
    .bind(uploader)
    .execute(&pool)
    .await
    .unwrap();
    let queued = |key: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM storage_cleanup WHERE object_key = $1)",
            )
            .bind(key)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    cleanup::delete_pending(&state, 32).await.unwrap();
    assert!(
        !queued("att/orphan").await,
        "the queued object was not deleted"
    );
    // Tried again once its retry delay is over, the reserved one still waits.
    sqlx::query(
        "UPDATE storage_cleanup SET next_attempt = now() WHERE object_key = 'att/reserved'",
    )
    .execute(&pool)
    .await
    .unwrap();
    cleanup::delete_pending(&state, 32).await.unwrap();
    assert!(queued("att/reserved").await);
    assert!(state.store.fetch("att/reserved").await.is_ok());
}

/// Pending requests to join a listed server go with phase one, like the
/// memberships: the queue no longer lists the person and its handlers hear
/// the smaller count. A declined request stays until the purge.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_join_requests_go_at_once_and_the_queue_hears_it(pool: PgPool) {
    let mut state = ws_state(pool.clone());
    state.directory = true;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut lena = signed_up(&state, "lena@example.com", "Lena").await;
    let lena_id = Uuid::parse_str(lena.user_id()).unwrap();
    let keller = id_of(&create_server(&mut ada, "Modellbau-Keller").await);
    let werkstatt = id_of(&create_server(&mut ada, "Werkstatt").await);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{keller}/listing"),
            Some(json!({
                "listed": true,
                "description": "Kommt vorbei.",
                "language": "de",
                "topic": "other",
                "join_mode": "request",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    sqlx::query(
        "INSERT INTO server_join_requests (server_id, user_id, status, decided_at, decided_by) \
         VALUES ($1, $2, 'declined', now(), $3)",
    )
    .bind(Uuid::parse_str(&werkstatt).unwrap())
    .bind(lena_id)
    .bind(Uuid::parse_str(ada.user_id()).unwrap())
    .execute(&pool)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO server_join_decisions (server_id, user_id, decision, decided_by) \
         VALUES ($1, $2, 'declined', $3)",
    )
    .bind(Uuid::parse_str(&werkstatt).unwrap())
    .bind(lena_id)
    .bind(Uuid::parse_str(ada.user_id()).unwrap())
    .execute(&pool)
    .await
    .unwrap();

    let mut ada_ws = connect(addr, &ada).await;
    ada_ws
        .send(Message::Text(json!({ "op": "h" }).to_string().into()))
        .await
        .unwrap();
    until(&mut ada_ws, |f| f["op"] == "h").await;
    let res = lena
        .send(
            Method::POST,
            &format!("/api/directory/listings/{keller}/request"),
            Some(json!({ "message": "Darf ich?" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let frame = until(&mut ada_ws, |f| f["op"] == "jq").await;
    assert_eq!((&frame["s"], &frame["n"]), (&json!(keller), &json!(1)));

    let res = delete_me(&mut lena, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let frame = until(&mut ada_ws, |f| f["op"] == "jq").await;
    assert_eq!(frame, json!({ "op": "jq", "s": keller, "n": 0 }));
    let res = ada
        .send(
            Method::GET,
            &format!("/api/servers/{keller}/join-requests"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!([]));
    // Before the purge: the pending row is gone, the declined one stays.
    let left: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT server_id, status FROM server_join_requests WHERE user_id = $1")
            .bind(lena_id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        left,
        vec![(Uuid::parse_str(&werkstatt).unwrap(), "declined".to_owned())]
    );
    // No history names an account under deletion.
    let decisions: i64 = sqlx::query_scalar("SELECT count(*) FROM server_join_decisions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(decisions, 0);
}

/// Feedback outlives its sender's account (#542): the entry stays for the
/// operators, unlinked and without its image and diagnostics; an operator's deleted
/// account leaves its replies as operator replies without an author.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn feedback_stays_unlinked_and_its_image_is_queued(pool: PgPool) {
    let mut state = state(pool.clone());
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([
        "lena@example.com".to_owned(),
        "max@example.com".to_owned(),
    ]));
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut lena = signed_up(&state, "lena@example.com", "Lena").await;
    let mut max = signed_up(&state, "max@example.com", "Max").await;
    let ada_id: Uuid = ada.user_id().parse().unwrap();
    let lena_id: Uuid = lena.user_id().parse().unwrap();

    let key = format!("feedback/{ada_id}/{}", Uuid::new_v4());
    let entry: Uuid = sqlx::query_scalar(
        "INSERT INTO feedback (kind, user_id, client, os, app_version, locale, page, body, \
             image_key, image_type, image_bytes, diagnostics) \
         VALUES ('idea', $1, 'web', 'linux', '0.10.0', 'de', '/', 'Bitte mehr', $2, \
             'image/png', 100, '{}') RETURNING id",
    )
    .bind(ada_id)
    .bind(&key)
    .fetch_one(&pool)
    .await
    .unwrap();
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/feedback/{entry}/messages"),
            Some(json!({ "text": "Danke" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ada_id).await;
    let (user_id, image_key): (Option<Uuid>, Option<String>) =
        sqlx::query_as("SELECT user_id, image_key FROM feedback WHERE id = $1")
            .bind(entry)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((user_id, image_key), (None, None));
    let queued: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM storage_cleanup WHERE object_key = $1)")
            .bind(&key)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(queued);
    let res = max
        .send(
            Method::GET,
            &format!("/api/operator/feedback/{entry}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["sender"], json!({ "type": "deleted" }));
    assert_eq!(res.body["image"], Value::Null);
    assert_eq!(res.body["diagnostics"], Value::Null);
    assert_eq!(res.body["text"], "Bitte mehr");

    let res = delete_me(&mut lena, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, lena_id).await;
    let res = max
        .send(
            Method::GET,
            &format!("/api/operator/feedback/{entry}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["messages"][0]["from"], "operator");
    assert_eq!(res.body["messages"][0]["author"], Value::Null);
    let kind: String =
        sqlx::query_scalar("SELECT author_kind FROM feedback_messages WHERE feedback_id = $1")
            .bind(entry)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(kind, "operator");
}

/// Every foreign key to `users` is one the purge handles: a table added
/// with a rule it cannot follow (`RESTRICT`, `NO ACTION`, `SET DEFAULT`)
/// fails here, so no row of it survives a deletion unnoticed. Those it
/// keeps on purpose all exist.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_table_that_refers_to_accounts_is_purged(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    let references = deletion::references(&mut conn).await.unwrap();
    let unhandled: Vec<String> = references
        .iter()
        .filter(|reference| reference.purge == Purge::Unhandled)
        .map(|reference| format!("{}.{}", reference.table, reference.column))
        .collect();
    assert!(
        unhandled.is_empty(),
        "the purge leaves {unhandled:?} behind"
    );
    for &(table, column) in deletion::KEPT_REFERENCES {
        assert!(
            references
                .iter()
                .any(|r| r.table == table && r.column == column && r.purge == Purge::Keep),
            "{table}.{column} is no reference to users"
        );
    }
    for (table, column) in [("user_totp", "user_id"), ("user_identities", "user_id")] {
        assert!(
            references.iter().any(|r| r.table == table
                && r.column == column
                && matches!(r.purge, Purge::Delete(_))),
            "{table}.{column}"
        );
    }
}

/// GEL-291: deleting starts the grace period. The account is deactivated
/// and signed out; a sign-in is refused with the date until a restore,
/// which cancels the deletion and keeps everything.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_in_during_the_grace_period_restores_everything(pool: PgPool) {
    let state = grace_state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut bob, "Team").await;
    let server_id = id_of(&server);
    let channel_id = text_channel_id(&server);
    let code = invite(&mut bob, &server_id).await;
    join(&mut ada, &code).await;
    post(&mut ada, &channel_id, json!({ "content": "hallo" })).await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let terms = ada.send(Method::GET, "/api/me/deletion", None).await;
    assert_eq!(terms.status, StatusCode::OK, "{}", terms.body);
    assert_eq!(terms.body["grace_days"], 14);
    let due: chrono::DateTime<chrono::Utc> =
        terms.body["due_at"].as_str().unwrap().parse().unwrap();
    let in_14_days = chrono::Utc::now() + chrono::Duration::days(14);
    assert!((due - in_14_days).num_minutes().abs() < 1, "{due}");

    let res = delete_me(
        &mut ada,
        json!({ "password": PASSWORD, "keep_messages": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert!(!ada.jar.contains_key(common::SESSION));
    // A pass of the worker changes nothing before the date.
    deletion::purge_pending(&state).await.unwrap();

    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let res = again.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_deactivated");
    assert_eq!(
        res.body["message"],
        "This account is scheduled for deletion."
    );
    let until: chrono::DateTime<chrono::Utc> = res.body["until"].as_str().unwrap().parse().unwrap();
    assert!((until - in_14_days).num_minutes().abs() < 1, "{until}");

    let res = again
        .send(
            Method::POST,
            "/api/auth/login",
            Some(json!({ "email": "ada@example.com", "password": PASSWORD, "restore": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (due, deactivated): (Option<chrono::DateTime<chrono::Utc>>, bool) = sqlx::query_as(
        "SELECT deletion_due_at, deactivated_at IS NOT NULL FROM users WHERE id = $1",
    )
    .bind(ada_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((due, deactivated), (None, false));
    let detail = bob
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    assert!(
        detail.body["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["user_id"] == ada_id.to_string()),
        "{}",
        detail.body
    );
    let page = again
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(
        page.body["messages"].as_array().unwrap().len(),
        1,
        "{}",
        page.body
    );
}

/// After the grace period the account is purged. With "keep" its messages
/// in servers stay for the others as a deleted user's, without name or
/// avatar, also in replies and in the DM the peer keeps.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn after_the_grace_period_kept_messages_show_a_deleted_user(pool: PgPool) {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
    let state = grace_state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut bob, "Team").await;
    let server_id = id_of(&server);
    let channel_id = text_channel_id(&server);
    let code = invite(&mut bob, &server_id).await;
    join(&mut ada, &code).await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hers = post(&mut ada, &channel_id, json!({ "content": "hallo" })).await;
    post(
        &mut bob,
        &channel_id,
        json!({ "content": "moin", "reply_to": id_of(&hers) }),
    )
    .await;
    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    let dm = id_of(&res.body);
    post(&mut ada, &dm, json!({ "content": "hi" })).await;
    post(&mut bob, &dm, json!({ "content": "hey" })).await;

    let res = delete_me(
        &mut ada,
        json!({ "password": PASSWORD, "keep_messages": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    grace_over(&pool, ada_id).await;
    purged(&state, ada_id).await;
    nothing_refers_to(&pool, ada_id).await;

    let deleted = json!({ "id": ada_id, "name": "", "avatar_url": null, "deleted": true });
    let page = bob
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{}", page.body);
    let kept = messages.iter().find(|m| m["id"] == id_of(&hers)).unwrap();
    assert_eq!(kept["author"], deleted);
    assert_eq!(kept["content"], "hallo");
    let reply = messages.iter().find(|m| m["content"] == "moin").unwrap();
    assert_eq!(
        reply["reply"]["author"],
        json!({ "id": ada_id, "name": "", "deleted": true }),
        "{reply}"
    );
    let page = bob
        .send(Method::GET, &format!("/api/channels/{dm}/messages"), None)
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{}", page.body);
    // The address is free again.
    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let res = again.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = again.register("ada@example.com", PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deletion_says_what_happens_to_the_messages(pool: PgPool) {
    let state = grace_state(pool);
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let body = json!({ "password": PASSWORD });
    let res = ada.send(Method::DELETE, "/api/me", Some(body)).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "keep_messages": "required" }));
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_messages_go_after_the_grace_period(pool: PgPool) {
    let state = grace_state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut bob, "Team").await;
    let server_id = id_of(&server);
    let channel_id = text_channel_id(&server);
    let code = invite(&mut bob, &server_id).await;
    join(&mut ada, &code).await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    post(&mut ada, &channel_id, json!({ "content": "hallo" })).await;
    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    let dm = id_of(&res.body);
    post(&mut ada, &dm, json!({ "content": "hi" })).await;
    let bobs = post(&mut bob, &dm, json!({ "content": "hey" })).await;

    let res = delete_me(&mut ada, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    grace_over(&pool, ada_id).await;
    purged(&state, ada_id).await;

    assert_eq!(
        count(
            &pool,
            "SELECT COUNT(*) FROM messages WHERE author_id = $1",
            ada_id
        )
        .await,
        0
    );
    let page = bob
        .send(Method::GET, &format!("/api/channels/{dm}/messages"), None)
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{}", page.body);
    assert_eq!(messages[0]["id"], id_of(&bobs).as_str());
}

/// The mail about the date goes out at once, in the account's language,
/// and the one about the deletion once the purge is done.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_date_is_mailed_at_once_and_the_deletion_after_the_purge(pool: PgPool) {
    let mut state = grace_state(pool.clone());
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    let mut ada = Client::from_state(state.clone());
    ada.bootstrap().await;
    let res = ada.register("ada@example.com", PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    mails(&mailer, 1).await;
    sqlx::query(
        "UPDATE users SET email_verified_at = now(), registration_pending = false, locale = 'en' \
         WHERE email = 'ada@example.com'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let res = ada.login("ada@example.com", PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();

    let res = delete_me(
        &mut ada,
        json!({ "password": PASSWORD, "keep_messages": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = mails(&mailer, 2).await;
    let due = (chrono::Utc::now() + chrono::Duration::days(14)).format("%d/%m/%Y");
    assert_eq!(sent[1].to, "ada@example.com");
    assert_eq!(
        sent[1].subject,
        format!("Your Gelabber account will be deleted on {due}")
    );
    assert!(
        sent[1].body.contains("https://chat.example.org/login"),
        "{}",
        sent[1].body
    );
    assert!(sent[1].body.contains("Restore account"), "{}", sent[1].body);

    grace_over(&pool, ada_id).await;
    purged(&state, ada_id).await;
    let sent = mails(&mailer, 3).await;
    assert_eq!(sent[2].to, "ada@example.com");
    assert_eq!(sent[2].subject, "Your Gelabber account has been deleted");
    assert!(
        sent[2].body.contains("stay readable for the others"),
        "{}",
        sent[2].body
    );
}

/// GEL-311: a deleted account leaves its groups without a line, with its
/// messages as it chose; the others hear of it, and the last one to go
/// deletes the group with what is in it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_account_leaves_its_groups(pool: PgPool) {
    let (addr, state) = serve(pool.clone()).await;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_up(&state, "cara@example.com", "Cara").await;
    let ids: Vec<Uuid> = [&ada, &bob, &cara]
        .iter()
        .map(|client| Uuid::parse_str(client.user_id()).unwrap())
        .collect();
    ada.befriend(bob.user_id()).await;
    ada.befriend(cara.user_id()).await;
    let created = ada
        .send(
            Method::POST,
            "/api/dms/groups",
            Some(json!({ "user_ids": [bob.user_id(), cara.user_id()] })),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let group = id_of(&created.body);
    let group_id = Uuid::parse_str(&group).unwrap();
    post(&mut ada, &group, json!({ "content": "von Ada" })).await;
    post(&mut bob, &group, json!({ "content": "von Bob" })).await;
    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::registered(&mut bob_ws).await;

    let res = delete_me(
        &mut ada,
        json!({ "password": PASSWORD, "keep_messages": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ids[0]).await;
    until(&mut bob_ws, |f| {
        f["op"] == "group" && f["c"] == group.as_str()
    })
    .await;
    let got = bob
        .send(Method::GET, &format!("/api/dms/{group}"), None)
        .await;
    assert_eq!(got.status, StatusCode::OK, "{}", got.body);
    assert_eq!(
        got.body["members"].as_array().unwrap().len(),
        2,
        "{}",
        got.body
    );
    let page = bob
        .send(
            Method::GET,
            &format!("/api/channels/{group}/messages"),
            None,
        )
        .await;
    let messages = page.body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "kept, and no line: {}", page.body);

    let res = delete_me(&mut bob, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ids[1]).await;
    let sql = "SELECT COUNT(*) FROM messages WHERE channel_id = $1";
    assert_eq!(count(&pool, sql, group_id).await, 1, "Ada's kept one");
    let res = delete_me(&mut cara, json!({ "password": PASSWORD })).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ids[2]).await;
    for sql in [
        "SELECT COUNT(*) FROM channels WHERE id = $1",
        "SELECT COUNT(*) FROM messages WHERE channel_id = $1",
    ] {
        assert_eq!(count(&pool, sql, group_id).await, 0, "{sql}");
    }
}

/// One account with something in every feature v0.32 brings: its archive
/// holds all of it, and the deletion leaves nothing behind.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_with_everything_new_is_exported_and_purged(pool: PgPool) {
    let mut state = state(pool.clone());
    state.workers.account_export = None;
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let ada_id = Uuid::parse_str(ada.user_id()).unwrap();
    let made = create_server(&mut bob, "Team").await;
    let server = id_of(&made);
    let text = text_channel_id(&made);
    let code = invite(&mut bob, &server).await;
    join(&mut ada, &code).await;
    let call = async |client: &mut Client, method: Method, path: String, body: Value| {
        let res = client.send(method, &path, Some(body)).await;
        assert!(res.status.is_success(), "{path}: {}", res.body);
        res.body
    };
    let (post, put) = (Method::POST, Method::PUT);
    let of_server = |what: &str| format!("/api/servers/{server}/{what}");
    let roles = json!({ "name": "Technik", "color": "blue", "permissions": ["administrator"] });
    let role = id_of(&call(&mut bob, post.clone(), of_server("roles"), roles).await);
    let given = of_server(&format!("members/{ada_id}/roles"));
    call(&mut bob, put.clone(), given, json!({ "role_ids": [role] })).await;
    let mut channels = Vec::new();
    for body in [
        json!({ "name": "hilfe", "kind": "forum", "content_warning": "spoiler" }),
        json!({ "name": "fotos", "kind": "media" }),
        json!({ "name": "Werkbank", "kind": "voice" }),
    ] {
        channels.push(id_of(
            &call(&mut bob, post.clone(), of_server("channels"), body).await,
        ));
    }
    let [forum, media, voice] = <[String; 3]>::try_from(channels).unwrap();

    let bot = json!({ "name": "Wetter" });
    call(&mut ada, post.clone(), of_server("bots"), bot).await;
    let webhooks = format!("/api/channels/{text}/webhooks");
    call(&mut ada, post.clone(), webhooks, json!({ "name": "CI" })).await;
    let event = json!({
        "title": "Basteln",
        "channel_id": voice,
        "starts_at": chrono::Utc::now() + chrono::TimeDelta::hours(1),
    });
    let event = id_of(&call(&mut ada, post.clone(), of_server("events"), event).await);
    let going = format!("/api/events/{event}/going");
    call(&mut ada, put.clone(), going, json!({})).await;
    let note = json!({ "color": "red", "x": 1, "y": 2, "text": "Hallo" });
    let element = of_server(&format!("whiteboard/elements/{}", Uuid::new_v4()));
    let note = json!({ "kind": "note", "data": note });
    call(&mut ada, put.clone(), element, note).await;
    let warning = json!({ "content_warning": "spoiler" });
    let confirm = format!("/api/channels/{forum}/acknowledge");
    call(&mut ada, post.clone(), confirm, warning).await;
    let question = json!({ "title": "Drucker klemmt", "content": "Papierstau" });
    let posts = format!("/api/channels/{forum}/posts");
    let question = id_of(&call(&mut ada, post.clone(), posts, question).await);
    let files = format!("/api/channels/{media}/attachments");
    let file = json!({ "filename": "eins.txt", "content_type": "text/plain", "size": 5 });
    let file = id_of(&call(&mut ada, post.clone(), files, file).await);
    let object = format!("att/{file}");
    let hallo = b"hallo".to_vec();
    ada.store.put(&object, "text/plain", hallo).await.unwrap();
    let posts = format!("/api/channels/{media}/posts");
    let picture = json!({ "title": "Strand", "attachment_ids": [file] });
    let picture = id_of(&call(&mut ada, post.clone(), posts, picture).await);
    let clock = json!({ "time_format": "h23" });
    call(&mut ada, put.clone(), "/api/me/locale".into(), clock).await;
    let shown = json!({ "reactions": false });
    call(&mut ada, put, "/api/me/display-settings".into(), shown).await;

    let parts = json!({ "account": true, "messages": true });
    call(&mut ada, post, "/api/me/export".into(), parts).await;
    assert_eq!(built(&state, ada_id).await, "ready");
    let entries = download(&mut ada).await;
    let account = json_entry(&entries, "account.json");
    assert_eq!(account["bots"][0]["name"], "Wetter");
    assert_eq!(account["webhooks"][0]["name"], "CI");
    assert_eq!(account["active_weeks"][0]["server_id"], server.as_str());
    let confirmed = &account["content_acknowledgements"][0];
    assert_eq!(confirmed["channel_id"], forum.as_str());
    assert_eq!(account["time_format"], "h23");
    assert_eq!(account["display_settings"]["reactions"], false);
    let events = json_entry(&entries, "events.json");
    assert_eq!(events["created"][0]["title"], "Basteln");
    assert_eq!(events["going"][0]["title"], "Basteln");
    let drawn = json_entry(&entries, "whiteboard.json");
    assert_eq!(drawn[0]["data"]["text"], "Hallo");
    let followed = json_entry(&entries, "followed_posts.json");
    assert_eq!(followed.as_array().unwrap().len(), 2, "{followed}");
    for (post, title, forum) in [
        (question, "Drucker klemmt", "hilfe"),
        (picture, "Strand", "fotos"),
    ] {
        let file = json_entry(&entries, &format!("messages/servers/{server}/{post}.json"));
        assert_eq!(file["channel"]["name"], title);
        assert_eq!(file["channel"]["forum"]["name"], forum);
    }

    let body = json!({ "password": PASSWORD, "keep_messages": false });
    let res = delete_me(&mut ada, body).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, ada_id).await;
    nothing_refers_to(&pool, ada_id).await;
    let posts: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE kind = 'post'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(posts, 0, "their posts without a reply");
}

/// GEL-272: with the messages a post nobody else wrote in goes too. One with
/// replies stays for those who wrote them, under its title.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_posts_without_a_reply_go_with_the_messages(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_up(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_up(&state, "bob@example.com", "Bob").await;
    let server = id_of(&create_server(&mut bob, "Team").await);
    let code = invite(&mut bob, &server).await;
    join(&mut ada, &code).await;
    let create = async |client: &mut Client, path: String, body: Value| {
        let res = client.send(Method::POST, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{path}: {}", res.body);
        id_of(&res.body)
    };
    let forum = json!({ "name": "hilfe", "kind": "forum" });
    let forum = create(&mut bob, format!("/api/servers/{server}/channels"), forum).await;
    let posts = format!("/api/channels/{forum}/posts");
    let alone = json!({ "title": "allein", "content": "x" });
    create(&mut ada, posts.clone(), alone).await;
    let answered = json!({ "title": "beantwortet", "content": "x" });
    let answered = create(&mut ada, posts.clone(), answered).await;
    let reply = json!({ "content": "so geht das" });
    create(
        &mut bob,
        format!("/api/channels/{answered}/messages"),
        reply,
    )
    .await;

    let body = json!({ "password": PASSWORD, "keep_messages": false });
    let res = delete_me(&mut ada, body).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    purged(&state, Uuid::parse_str(ada.user_id()).unwrap()).await;

    let left: Vec<String> = sqlx::query_scalar("SELECT name FROM channels WHERE kind = 'post'")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["beantwortet"]);
}
