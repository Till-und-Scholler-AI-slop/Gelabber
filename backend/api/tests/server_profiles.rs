//! What a member shows in one server (GEL-94): a picture, a banner, an about
//! text and pronouns in place of the account's, set by themselves, not in a
//! timeout. The card asked for with that server carries them, any other
//! place keeps the account's. They and their stored pictures go with the
//! membership, however it ends. The nickname (GEL-91) is checked in
//! `server_nicknames`, the live event in `member_list_events`, the push in
//! `push`, the export in `account_export`, the report in `reports`.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::{self, Client, Response, pictures};
use crate::server_audit::{join, server_with};
use gelabber_api::AppState;
use gelabber_api::attachments::cleanup;
use gelabber_api::image_size::fixtures;

/// The storage worker is off: the tests run its pass by hand.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.workers.storage_cleanup = None;
    state
}

/// Everyone shares `state`, and with it the object store in memory.
async fn user(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.com", name.to_lowercase());
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn own(server: &str, field: &str) -> String {
    format!("/api/servers/{server}/members/me{field}")
}

async fn set(client: &mut Client, server: &str, texts: Value) -> Response {
    client
        .send(Method::PATCH, &own(server, ""), Some(texts))
        .await
}

/// Uploads a picture as the member's `avatar` or `banner`; its address.
async fn upload(client: &mut Client, server: &str, field: &str) -> String {
    let (status, body) = client
        .send_bytes(
            Method::PUT,
            &own(server, &format!("/{field}")),
            "image/png",
            fixtures::png(64, 64),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body[format!("{field}_url")].as_str().unwrap().to_owned()
}

async fn load(client: &mut Client, url: &str) -> StatusCode {
    client.send_raw(Method::GET, url, None).await.0
}

/// `target`'s card as `viewer` reads it in `server`.
async fn card(viewer: &mut Client, target: &str, server: &str) -> Value {
    let res = viewer
        .send(
            Method::GET,
            &format!("/api/users/{target}?server={server}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// The member list's row of `user` as `viewer` reads it.
async fn row(viewer: &mut Client, server: &str, user: &str) -> Value {
    let res = viewer
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let members = res.body["members"].as_array().unwrap();
    members
        .iter()
        .find(|member| member["user_id"] == user)
        .cloned()
        .unwrap()
}

async fn stored(state: &AppState, url: &str) -> bool {
    let key = url.strip_prefix("/api/").unwrap();
    state.store.head(key).await.is_ok()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_shows_their_own_values_in_one_server_only(pool: PgPool) {
    let state = state(pool);
    let mut ada = user(&state, "Ada").await;
    let mut bob = user(&state, "Bob").await;
    let runde = server_with(&mut ada, &mut bob).await;
    let familie = server_with(&mut ada, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    let res = bob
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "bio": "Konto", "pronouns": "er" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = set(
        &mut bob,
        &runde,
        json!({ "bio": " **Tank** \n", "pronouns": " er/ihm " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let avatar = upload(&mut bob, &runde, "avatar").await;
    assert!(avatar.starts_with(&format!("/api/server-avatars/{runde}/{bob_id}/")));
    let banner = upload(&mut bob, &runde, "banner").await;
    let shown = json!({
        "nickname": null, "avatar_url": avatar, "banner_url": banner,
        "bio": "**Tank**", "pronouns": "er/ihm",
    });

    // The account's own values stay beside them.
    let there = card(&mut ada, &bob_id, &runde).await;
    assert_eq!(there["server_profile"], shown);
    assert_eq!(there["bio"], "Konto");
    assert_eq!(there["avatar_url"], Value::Null);
    let member = row(&mut ada, &runde, &bob_id).await;
    assert_eq!(member["server_avatar_url"], avatar.as_str());
    assert_eq!(member["avatar_url"], Value::Null);
    let (status, _, bytes) = ada.send_raw(Method::GET, &avatar, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, fixtures::png(64, 64));

    let nothing = json!({
        "nickname": null, "avatar_url": null, "banner_url": null, "bio": null, "pronouns": null,
    });
    let elsewhere = card(&mut ada, &bob_id, &familie).await;
    assert_eq!(elsewhere["server_profile"], nothing);
    let member = row(&mut ada, &familie, &bob_id).await;
    assert_eq!(member["server_avatar_url"], Value::Null);
    let res = ada
        .send(Method::GET, &format!("/api/users/{bob_id}"), None)
        .await;
    assert_eq!(res.body["server_profile"], Value::Null, "{}", res.body);

    // A field not sent stays; `null` or blank goes back to the account's.
    let res = set(&mut bob, &runde, json!({ "bio": null })).await;
    assert_eq!(res.body["bio"], Value::Null, "{}", res.body);
    assert_eq!(res.body["pronouns"], "er/ihm", "{}", res.body);
    assert_eq!(res.body["avatar_url"], avatar.as_str(), "{}", res.body);
    let res = set(&mut bob, &runde, json!({ "pronouns": "  " })).await;
    assert_eq!(res.body["pronouns"], Value::Null, "{}", res.body);
    for field in ["/avatar", "/banner"] {
        let res = bob.send(Method::DELETE, &own(&runde, field), None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let there = card(&mut ada, &bob_id, &runde).await;
    assert_eq!(there["server_profile"], nothing);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_fields_follow_the_account_rules(pool: PgPool) {
    let state = state(pool);
    let mut ada = user(&state, "Ada").await;
    let mut bob = user(&state, "Bob").await;
    let server = server_with(&mut ada, &mut bob).await;

    let longest = "ä".repeat(300);
    let res = set(&mut bob, &server, json!({ "bio": longest })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for (texts, fields) in [
        (
            json!({ "bio": "ä".repeat(301) }),
            json!({ "bio": "too_long" }),
        ),
        (
            json!({ "pronouns": "ä".repeat(41) }),
            json!({ "pronouns": "too_long" }),
        ),
        (
            json!({ "pronouns": "er\u{7}" }),
            json!({ "pronouns": "invalid" }),
        ),
    ] {
        let res = set(&mut bob, &server, texts).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{fields}");
        assert_eq!(res.body["fields"], fields);
    }

    // A still picture of the client's size; a banner may be wider.
    let put = |field: &str| own(&server, &format!("/{field}"));
    for (field, image) in [
        ("avatar", pictures::gif(64, 64, 2)),
        ("avatar", fixtures::animated_webp(64, 64, 2)),
        ("avatar", fixtures::png(257, 256)),
        ("avatar", b"<svg/>".to_vec()),
        ("banner", fixtures::animated_webp(64, 64, 2)),
        ("banner", fixtures::png(961, 320)),
    ] {
        let (status, body) = bob
            .send_bytes(Method::PUT, &put(field), "image/png", image)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}: {body}");
    }
    let mut large = fixtures::png(64, 64);
    large.resize(512 * 1024 + 1, 0);
    let (status, _) = bob
        .send_bytes(Method::PUT, &put("avatar"), "image/png", large.clone())
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let (status, body) = bob
        .send_bytes(Method::PUT, &put("banner"), "image/png", large)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["avatar_url"], Value::Null);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_a_member_out_of_a_timeout_changes_them(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = user(&state, "Ada").await;
    let mut bob = user(&state, "Bob").await;
    let mut cara = user(&state, "Cara").await;
    let server = server_with(&mut ada, &mut bob).await;
    let avatar = upload(&mut bob, &server, "avatar").await;
    let bob_id = bob.user_id().to_owned();
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/members/{bob_id}/timeout"),
            Some(json!({ "seconds": 3600 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let usage = "SELECT COALESCE(SUM(reserved + consumed), 0)::bigint FROM upload_daily_usage";
    let used: i64 = sqlx::query_scalar(usage).fetch_one(&pool).await.unwrap();
    assert_eq!(used, fixtures::png(64, 64).len() as i64, "counted once");
    for (client, status, error) in [
        (&mut bob, StatusCode::FORBIDDEN, "timed_out"),
        (&mut cara, StatusCode::NOT_FOUND, "not_found"),
    ] {
        let res = set(client, &server, json!({ "bio": "neu" })).await;
        assert_eq!((res.status, &res.body["error"]), (status, &json!(error)));
        let res = client
            .send(Method::DELETE, &own(&server, "/avatar"), None)
            .await;
        assert_eq!((res.status, &res.body["error"]), (status, &json!(error)));
        for field in ["/avatar", "/banner"] {
            let (got, body) = client
                .send_bytes(
                    Method::PUT,
                    &own(&server, field),
                    "image/png",
                    fixtures::png(64, 64),
                )
                .await;
            assert_eq!((got, &body["error"]), (status, &json!(error)));
        }
    }
    assert_eq!(
        row(&mut ada, &server, &bob_id).await["server_avatar_url"],
        avatar.as_str()
    );
    let after: i64 = sqlx::query_scalar(usage).fetch_one(&pool).await.unwrap();
    assert_eq!(after, used, "a refused upload costs no quota");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_replaced_or_removed_picture_is_deleted(pool: PgPool) {
    let state = state(pool);
    let mut ada = user(&state, "Ada").await;
    let mut bob = user(&state, "Bob").await;
    let server = server_with(&mut ada, &mut bob).await;
    for field in ["avatar", "banner"] {
        let first = upload(&mut bob, &server, field).await;
        let second = upload(&mut bob, &server, field).await;
        assert_eq!(load(&mut ada, &first).await, StatusCode::NOT_FOUND);
        assert_eq!(load(&mut bob, &first).await, StatusCode::NOT_FOUND);
        assert_eq!(load(&mut ada, &second).await, StatusCode::OK);
        cleanup::delete_pending(&state, 32).await.unwrap();
        assert!(!stored(&state, &first).await, "{field} replaced");
        assert!(stored(&state, &second).await, "{field} in use");

        // Another change leaves the picture alone.
        let res = set(&mut bob, &server, json!({ "bio": field })).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        cleanup::delete_pending(&state, 32).await.unwrap();
        assert!(stored(&state, &second).await, "{field} in use");

        let res = bob
            .send(Method::DELETE, &own(&server, &format!("/{field}")), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        cleanup::delete_pending(&state, 32).await.unwrap();
        assert!(!stored(&state, &second).await, "{field} removed");
    }
}

/// The world of [`gone_after`]: Bob, a member of Ada's server with a whole
/// server profile, and a second server where he has a picture too.
struct World {
    state: AppState,
    ada: Client,
    bob: Client,
    server: String,
    pictures: [String; 2],
    elsewhere: String,
}

async fn world(pool: PgPool) -> World {
    let state = state(pool);
    let mut ada = user(&state, "Ada").await;
    let mut bob = user(&state, "Bob").await;
    let server = server_with(&mut ada, &mut bob).await;
    let other = server_with(&mut ada, &mut bob).await;
    let res = set(
        &mut bob,
        &server,
        json!({ "nickname": "Bobby", "bio": "Tank", "pronouns": "er" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let pictures = [
        upload(&mut bob, &server, "avatar").await,
        upload(&mut bob, &server, "banner").await,
    ];
    let elsewhere = upload(&mut bob, &other, "avatar").await;
    World {
        state,
        ada,
        bob,
        server,
        pictures,
        elsewhere,
    }
}

impl World {
    /// Bob's pictures in the server are gone, those elsewhere are not.
    async fn assert_gone(&mut self) {
        for url in &self.pictures {
            assert_eq!(load(&mut self.ada, url).await, StatusCode::NOT_FOUND);
        }
        cleanup::delete_pending(&self.state, 32).await.unwrap();
        for url in &self.pictures {
            assert!(!stored(&self.state, url).await, "{url}");
        }
        assert!(stored(&self.state, &self.elsewhere).await);
    }

    async fn moderate(&mut self, action: &str, body: Value) {
        let path = format!("/api/servers/{}/{action}", self.server);
        let res = self.ada.send(Method::POST, &path, Some(body)).await;
        assert!(res.status.is_success(), "{action}: {}", res.body);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_deletes_the_server_profile(pool: PgPool) {
    let mut w = world(pool).await;
    let path = format!("/api/servers/{}/leave", w.server);
    let res = w.bob.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    w.assert_gone().await;

    // Coming back starts with the account's values.
    join(&mut w.ada, &mut w.bob, &w.server).await;
    let bob = w.bob.user_id().to_owned();
    let shown = card(&mut w.ada, &bob, &w.server).await["server_profile"].clone();
    assert!(
        shown.as_object().unwrap().values().all(Value::is_null),
        "{shown}"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kick_deletes_the_server_profile(pool: PgPool) {
    let mut w = world(pool).await;
    let bob = w.bob.user_id().to_owned();
    w.moderate("kick", json!({ "user_id": bob })).await;
    w.assert_gone().await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ban_deletes_the_server_profile(pool: PgPool) {
    let mut w = world(pool).await;
    let bob = w.bob.user_id().to_owned();
    w.moderate("ban", json!({ "user_id": bob })).await;
    w.assert_gone().await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_prune_deletes_the_server_profile(pool: PgPool) {
    let mut w = world(pool.clone()).await;
    sqlx::query(
        "UPDATE server_members SET last_active_at = now() - interval '40 days' \
         WHERE user_id = $1::uuid",
    )
    .bind(w.bob.user_id())
    .execute(&pool)
    .await
    .unwrap();
    w.moderate("prune", json!({ "days": 30, "roles": false }))
        .await;
    w.assert_gone().await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_the_server_deletes_its_server_profiles(pool: PgPool) {
    let mut w = world(pool).await;
    let path = format!("/api/servers/{}", w.server);
    let res = w.ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    w.assert_gone().await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_the_account_deletes_its_server_profiles(pool: PgPool) {
    let w = world(pool.clone()).await;
    sqlx::query(
        "UPDATE users SET deactivated_at = now(), \
             deletion_due_at = now() - interval '1 second' WHERE id = $1::uuid",
    )
    .bind(w.bob.user_id())
    .execute(&pool)
    .await
    .unwrap();
    gelabber_api::account::deletion::purge_pending(&w.state)
        .await
        .unwrap();
    cleanup::delete_pending(&w.state, 32).await.unwrap();
    for url in w.pictures.iter().chain([&w.elsewhere]) {
        assert!(!stored(&w.state, url).await, "{url}");
    }
}

/// GEL-102, GEL-316: whoever does not read the account's card whole does not
/// read the server's either, and only members load its banner.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn banner_and_texts_hide_as_the_accounts_do(pool: PgPool) {
    let mut w = world(pool).await;
    let mut cara = user(&w.state, "Cara").await;
    let mut dan = user(&w.state, "Dan").await;
    let bob = w.bob.user_id().to_owned();
    let [avatar, banner] = w.pictures.clone();
    join(&mut w.ada, &mut cara, &w.server).await;
    // Dan is Bob's friend but no member of the server.
    dan.befriend(&bob).await;
    assert_eq!(load(&mut dan, &banner).await, StatusCode::NOT_FOUND);
    let seen = card(&mut dan, &bob, &w.server).await;
    assert_eq!(seen["server_profile"], Value::Null);

    let whole = json!({
        "nickname": "Bobby", "avatar_url": avatar, "banner_url": banner,
        "bio": "Tank", "pronouns": "er",
    });
    let reduced = json!({
        "nickname": "Bobby", "avatar_url": avatar, "banner_url": null,
        "bio": null, "pronouns": null,
    });
    assert_eq!(
        card(&mut cara, &bob, &w.server).await["server_profile"],
        whole
    );
    assert_eq!(load(&mut cara, &banner).await, StatusCode::OK);

    // For friends only: Ada is one, Cara is not.
    w.ada.befriend(&bob).await;
    let res = w
        .bob
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "card_friends_only": true })),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let seen = card(&mut cara, &bob, &w.server).await;
    assert_eq!(seen["server_profile"], reduced);
    assert_eq!(load(&mut cara, &banner).await, StatusCode::NOT_FOUND);
    assert_eq!(load(&mut cara, &avatar).await, StatusCode::OK);
    let seen = card(&mut w.ada, &bob, &w.server).await;
    assert_eq!(seen["server_profile"], whole);
    // Bob's own card is whole to himself.
    let seen = card(&mut w.bob, &bob, &w.server).await;
    assert_eq!(seen["server_profile"], whole);

    // A block hides them from a friend too.
    let res = w
        .bob
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", w.ada.user_id()),
            None,
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let seen = card(&mut w.ada, &bob, &w.server).await;
    assert_eq!(seen["server_profile"], reduced);
    assert_eq!(load(&mut w.ada, &banner).await, StatusCode::NOT_FOUND);
}
