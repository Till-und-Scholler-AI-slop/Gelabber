//! Uploaded avatars (#208): stored and served by the API, replaced ones
//! kept as recent avatars for their owner (GEL-332), cleared and pushed-out
//! objects deleted, foreign upload paths refused on `PATCH /api/me`.
//! Animated ones (GEL-330) keep a still and the animation.

use crate::common;
use crate::common::pictures;

use axum::http::{Method, StatusCode};
use serde_json::json;
use sqlx::PgPool;

use common::Client;
use gelabber_api::AppState;
use gelabber_api::avatars::{NewImage, UploadedAvatar};

/// A 64×64 PNG header (signature + IHDR): enough for the API's size check.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
/// A 64×64 lossy WebP header (`VP8 ` key frame).
const WEBP: &[u8] = b"RIFF\x16\0\0\0WEBPVP8 \x0a\0\0\0\x10\x02\x00\x9d\x01\x2a\x40\x00\x40\x00";

/// The cleanup worker is off: the tests run its steps by hand, and one
/// plays a claim it has made.
fn state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.workers.storage_cleanup = None;
    state
}

async fn signed_in(state: &AppState, email: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn upload_serves_bytes_and_replaces_the_old_object(pool: PgPool) {
    let mut ada = signed_in(&state(pool), "ada@example.com").await;

    let (status, first) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_url = first["avatar_url"].as_str().unwrap().to_owned();
    assert!(first_url.starts_with(&format!("/api/avatars/{}/", ada.user_id())));

    let (status, headers, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert!(
        headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");

    // Saving the profile form sends the uploaded path back unchanged.
    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "name": "Ada L", "avatar_url": first_url })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["avatar_url"], first_url.as_str());
    let (status, _, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK, "an echo must not delete the upload");
    assert_eq!(bytes, PNG);

    let (status, second) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/webp", WEBP.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second_url = second["avatar_url"].as_str().unwrap().to_owned();
    assert_ne!(second_url, first_url);
    let (status, _, _) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a replaced avatar stays a recent one"
    );

    // A stale form (other tab) echoing the earlier upload must neither
    // point at the recent one nor move the current one.
    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "name": "Ada S", "avatar_url": first_url })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["avatar_url"], "stale");
    let (status, _, bytes) = ada.send_raw(Method::GET, &second_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, WEBP);

    // Switching to an external URL keeps the upload as a recent one too.
    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "avatar_url": "https://cdn.example/a.png" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(recent_urls(&mut ada).await, [second_url, first_url]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn refuses_non_images_strangers_and_foreign_paths(pool: PgPool) {
    // One state: the in-memory store is per state.
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com").await;
    let (status, _) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/avatar",
            "image/png",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/avatar",
            "image/png",
            [PNG, &vec![0; 512 * 1024]].concat(),
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let (_, uploaded) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    let url = uploaded["avatar_url"].as_str().unwrap().to_owned();

    let mut bob = signed_in(&state, "bob@example.com").await;
    let res = bob
        .send(Method::PATCH, "/api/me", Some(json!({ "avatar_url": url })))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    // Other signed-in users see it; signed-out requests do not.
    let (status, _, _) = bob.send_raw(Method::GET, &url, None).await;
    assert_eq!(status, StatusCode::OK);
    let mut anonymous = Client::from_state(state);
    let (status, _, _) = anonymous.send_raw(Method::GET, &url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = bob
        .send_raw(Method::GET, "/api/avatars/not-a-uuid/x", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// `GET /api/me/avatars`, newest first.
async fn recent_urls(client: &mut Client) -> Vec<String> {
    let res = client.send(Method::GET, "/api/me/avatars", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["url"].as_str().unwrap().to_owned())
        .collect()
}

async fn upload_avatar(client: &mut Client) -> String {
    let (status, body) = client
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["avatar_url"].as_str().unwrap().to_owned()
}

/// The `{file}` of an avatar URL.
fn file_of(url: &str) -> &str {
    url.rsplit_once('/').unwrap().1
}

async fn cleanup_rows(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT object_key FROM storage_cleanup ORDER BY object_key")
        .fetch_all(pool)
        .await
        .unwrap()
}

fn key_of(url: &str) -> String {
    format!("avatars/{}", url.strip_prefix("/api/avatars/").unwrap())
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn clearing_an_uploaded_avatar_deletes_it(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let (status, uploaded) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{uploaded}");
    let url = uploaded["avatar_url"].as_str().unwrap().to_owned();
    assert!(
        cleanup_rows(&pool).await.is_empty(),
        "saved upload has no pending cleanup"
    );

    let res = ada
        .send(Method::PATCH, "/api/me", Some(json!({ "avatar_url": "" })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body["avatar_url"].is_null());
    let (status, _, _) = ada.send_raw(Method::GET, &url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(cleanup_rows(&pool).await.is_empty());
    assert!(
        recent_urls(&mut ada).await.is_empty(),
        "a cleared avatar is not kept"
    );
}

/// Each replaced upload goes first in the list; the seventh earlier one is
/// pushed out and its object deleted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn replacing_keeps_six_earlier_avatars_newest_first(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let mut uploads = Vec::new();
    for _ in 0..8 {
        uploads.push(upload_avatar(&mut ada).await);
    }

    let res = ada.send(Method::GET, "/api/me/avatars", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let first = &res.body[0];
    assert_eq!(first["file"], file_of(&uploads[6]));
    assert_eq!(first["url"], uploads[6].as_str());
    assert!(
        chrono::DateTime::parse_from_rfc3339(first["replaced_at"].as_str().unwrap()).is_ok(),
        "{first}"
    );
    let newest_first: Vec<String> = uploads[1..7].iter().rev().cloned().collect();
    assert_eq!(recent_urls(&mut ada).await, newest_first);
    for url in &newest_first {
        let (status, _, _) = ada.send_raw(Method::GET, url, None).await;
        assert_eq!(status, StatusCode::OK, "{url}");
    }
    assert!(
        state.store.head(&key_of(&uploads[0])).await.is_err(),
        "the pushed-out avatar is deleted"
    );
    assert!(cleanup_rows(&pool).await.is_empty());
}

/// Choosing a recent avatar makes it current and puts the current one in
/// its place; it stores nothing, so the upload quota stays as it was.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn switching_back_swaps_without_using_the_quota(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let a = upload_avatar(&mut ada).await;
    let b = upload_avatar(&mut ada).await;
    let used = || async {
        sqlx::query_scalar::<_, i64>("SELECT sum(consumed)::bigint FROM upload_daily_usage")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let before = used().await;

    let res = ada
        .send(
            Method::PUT,
            &format!("/api/me/avatar/{}", file_of(&a)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["avatar_url"], a.as_str());
    let res = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.body["avatar_url"], a.as_str());
    assert_eq!(recent_urls(&mut ada).await, std::slice::from_ref(&b));
    assert_eq!(used().await, before);
    for url in [&a, &b] {
        let (status, _, _) = ada.send_raw(Method::GET, url, None).await;
        assert_eq!(status, StatusCode::OK, "{url}");
    }
    assert!(cleanup_rows(&pool).await.is_empty());

    // The current one is not in the list.
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/me/avatar/{}", file_of(&a)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = ada
        .send(Method::PUT, "/api/me/avatar/not-a-uuid", None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn removing_a_recent_avatar_deletes_it(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let a = upload_avatar(&mut ada).await;
    let b = upload_avatar(&mut ada).await;
    let path = format!("/api/me/avatars/{}", file_of(&a));

    let res = ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(recent_urls(&mut ada).await.is_empty());
    assert!(
        state.store.head(&key_of(&a)).await.is_err(),
        "object deleted"
    );
    assert!(cleanup_rows(&pool).await.is_empty());
    let res = ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/me/avatar/{}", file_of(&a)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // The current one is not in the list either.
    let res = ada
        .send(
            Method::DELETE,
            &format!("/api/me/avatars/{}", file_of(&b)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let (status, _, _) = ada.send_raw(Method::GET, &b, None).await;
    assert_eq!(status, StatusCode::OK);
}

/// Another account sees only the current avatar and can neither choose nor
/// remove someone else's recent one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_reaches_recent_avatars(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com").await;
    let earlier = upload_avatar(&mut ada).await;
    let current = upload_avatar(&mut ada).await;
    let mut bob = signed_in(&state, "bob@example.com").await;
    upload_avatar(&mut bob).await;

    let (status, _, _) = bob.send_raw(Method::GET, &current, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = bob.send_raw(Method::GET, &earlier, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a recent avatar is private");
    let (status, _, bytes) = ada.send_raw(Method::GET, &earlier, None).await;
    assert_eq!(status, StatusCode::OK, "its owner loads it");
    assert_eq!(bytes, PNG);

    let file = file_of(&earlier);
    let res = bob
        .send(Method::PUT, &format!("/api/me/avatar/{file}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = bob
        .send(Method::DELETE, &format!("/api/me/avatars/{file}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert!(recent_urls(&mut bob).await.is_empty());
    assert_eq!(recent_urls(&mut ada).await, std::slice::from_ref(&earlier));
    assert!(state.store.head(&key_of(&earlier)).await.is_ok());
}

/// A request that dies after the PUT (client abort, crash) leaves its
/// pending cleanup row; the worker deletes the orphan once it is due. A
/// late profile update for it is then refused instead of pointing at a
/// deleted object.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn abandoned_upload_is_removed_by_the_cleanup_worker(pool: PgPool) {
    let state = state(pool.clone());
    let ada = signed_in(&state, "ada@example.com").await;
    let id = uuid::Uuid::parse_str(ada.user_id()).unwrap();
    let url = format!("/api/avatars/{id}/{}", uuid::Uuid::new_v4());
    let key = key_of(&url);
    // What `PUT /api/me/avatar` records before storing the bytes.
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now() + interval '10 minutes', now() + interval '10 minutes')",
    )
    .bind(&key)
    .execute(&pool)
    .await
    .unwrap();
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();

    gelabber_api::attachments::cleanup::delete_pending(&state, 32)
        .await
        .unwrap();
    assert!(state.store.head(&key).await.is_ok(), "not due yet");

    sqlx::query("UPDATE storage_cleanup SET next_attempt=now(), retain_until=now()")
        .execute(&pool)
        .await
        .unwrap();
    gelabber_api::attachments::cleanup::delete_pending(&state, 32)
        .await
        .unwrap();
    assert!(state.store.head(&key).await.is_err(), "orphan deleted");
    assert!(cleanup_rows(&pool).await.is_empty());

    let patch = gelabber_api::auth::user::ProfilePatch {
        name: None,
        avatar_url: Some(Some(url)),
        ..Default::default()
    };
    assert!(
        gelabber_api::avatars::save_profile(
            &state,
            id,
            &patch,
            NewImage::Upload(std::slice::from_ref(&key))
        )
        .await
        .is_err()
    );
    let avatar: Option<String> = sqlx::query_scalar("SELECT avatar_url FROM users WHERE id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(avatar, None);
}

/// The same overlap with real concurrency: the other write (upload B) holds
/// the row lock while our clear starts. Our statement must read the
/// predecessor under its own lock, i.e. after B commits, and delete B. An
/// unlocked read sees A from the statement snapshot and deletes A instead.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_write_reads_its_predecessor_under_the_row_lock(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let id = uuid::Uuid::parse_str(ada.user_id()).unwrap();
    let (_, first) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    let a = first["avatar_url"].as_str().unwrap().to_owned();
    let b = format!("/api/avatars/{id}/{}", uuid::Uuid::new_v4());
    state
        .store
        .put(&key_of(&b), "image/webp", WEBP.to_vec())
        .await
        .unwrap();

    let mut other = pool.begin().await.unwrap();
    sqlx::query("UPDATE users SET avatar_url=$2 WHERE id=$1")
        .bind(id)
        .bind(&b)
        .execute(&mut *other)
        .await
        .unwrap();
    let writer = state.clone();
    let clearing = tokio::spawn(async move {
        let patch = gelabber_api::auth::user::ProfilePatch {
            name: None,
            avatar_url: Some(None),
            ..Default::default()
        };
        gelabber_api::avatars::save_profile(&writer, id, &patch, NewImage::Form).await
    });
    common::lock_waiters(&pool, 1, || clearing.is_finished()).await;
    other.commit().await.unwrap();
    let updated = clearing.await.unwrap().unwrap().unwrap();
    assert_eq!(updated.avatar_url, None);

    let (status, _, _) = ada.send_raw(Method::GET, &b, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "B was really replaced");
    let (status, _, _) = ada.send_raw(Method::GET, &a, None).await;
    assert_eq!(status, StatusCode::OK, "A was not this write's predecessor");
    assert!(cleanup_rows(&pool).await.is_empty());
}

/// The banner analogue: an upload holding the row lock commits banner B
/// while our clear waits; the clear must delete B, not the earlier A.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_banner_write_reads_its_predecessor_under_the_row_lock(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let id = uuid::Uuid::parse_str(ada.user_id()).unwrap();
    let (_, first) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/png", PNG.to_vec())
        .await;
    let a = first["banner_url"].as_str().unwrap().to_owned();
    let file = uuid::Uuid::new_v4();
    let b = format!("/api/banners/{id}/{file}");
    state
        .store
        .put(&format!("banners/{id}/{file}"), "image/webp", WEBP.to_vec())
        .await
        .unwrap();

    let mut other = pool.begin().await.unwrap();
    sqlx::query("UPDATE users SET banner_url=$2 WHERE id=$1")
        .bind(id)
        .bind(&b)
        .execute(&mut *other)
        .await
        .unwrap();
    let writer = state.clone();
    let clearing = tokio::spawn(async move {
        let patch = gelabber_api::auth::user::ProfilePatch {
            banner_url: Some(None),
            ..Default::default()
        };
        gelabber_api::avatars::save_profile(&writer, id, &patch, NewImage::Form).await
    });
    common::lock_waiters(&pool, 1, || clearing.is_finished()).await;
    other.commit().await.unwrap();
    let updated = clearing.await.unwrap().unwrap().unwrap();
    assert_eq!(updated.card.banner_url, None);

    let (status, _, _) = ada.send_raw(Method::GET, &b, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "B was really replaced");
    let (status, _, _) = ada.send_raw(Method::GET, &a, None).await;
    assert_eq!(status, StatusCode::OK, "A was not this write's predecessor");
    assert!(cleanup_rows(&pool).await.is_empty());
}

/// A foreign-key check (e.g. inserting a message by this user) holds a
/// key-share lock on the user row. A profile write must not wait for it:
/// the row lock is `FOR NO KEY UPDATE`, not `FOR UPDATE`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn profile_write_does_not_wait_for_foreign_key_share_locks(pool: PgPool) {
    let state = state(pool.clone());
    let ada = signed_in(&state, "ada@example.com").await;
    let id = uuid::Uuid::parse_str(ada.user_id()).unwrap();

    let mut fk_check = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id=$1 FOR KEY SHARE")
        .bind(id)
        .execute(&mut *fk_check)
        .await
        .unwrap();
    let patch = gelabber_api::auth::user::ProfilePatch {
        name: Some("Ada L".into()),
        avatar_url: None,
        ..Default::default()
    };
    let updated = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        gelabber_api::avatars::save_profile(&state, id, &patch, NewImage::Form),
    )
    .await
    .expect("profile write blocked behind a key-share lock")
    .unwrap()
    .unwrap();
    assert_eq!(updated.name, "Ada L");
    fk_check.rollback().await.unwrap();
}

/// The worker has claimed the abandoned upload's row (and may be deleting
/// the object) but has not removed the row yet. A late profile save must not
/// withdraw that row and point the profile at the object being deleted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn late_save_is_refused_once_the_worker_claimed_the_upload(pool: PgPool) {
    let state = state(pool.clone());
    let ada = signed_in(&state, "ada@example.com").await;
    let id = uuid::Uuid::parse_str(ada.user_id()).unwrap();
    let url = format!("/api/avatars/{id}/{}", uuid::Uuid::new_v4());
    let key = key_of(&url);
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, next_attempt, retain_until) \
         VALUES ($1, now(), now())",
    )
    .bind(&key)
    .execute(&pool)
    .await
    .unwrap();
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();
    // What the worker's claim statement does before its S3 delete.
    sqlx::query(
        "UPDATE storage_cleanup SET claim=gen_random_uuid(), \
         claimed_until=now()+interval '6 minutes', attempts=attempts+1 \
         WHERE object_key=$1",
    )
    .bind(&key)
    .execute(&pool)
    .await
    .unwrap();

    let patch = gelabber_api::auth::user::ProfilePatch {
        name: None,
        avatar_url: Some(Some(url)),
        ..Default::default()
    };
    assert!(
        gelabber_api::avatars::save_profile(
            &state,
            id,
            &patch,
            NewImage::Upload(std::slice::from_ref(&key))
        )
        .await
        .is_err(),
        "a claimed upload is not the profile's to keep"
    );
    let avatar: Option<String> = sqlx::query_scalar("SELECT avatar_url FROM users WHERE id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(avatar, None);
    assert_eq!(
        cleanup_rows(&pool).await,
        vec![key],
        "the worker's claimed row stays"
    );
}

/// A PUT that fails (or only times out on our side) may still complete in
/// the store later. The pending cleanup row must stay so the worker removes
/// that object; an immediate delete that also withdrew the row would leak it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn failed_put_keeps_its_pending_cleanup(pool: PgPool) {
    use axum::body::Body;
    use axum::http::Request;
    // Fake S3: every PUT fails, every DELETE (of a not yet stored object)
    // succeeds.
    let router = axum::Router::new().fallback(|request: Request<Body>| async move {
        if request.method() == Method::PUT {
            StatusCode::SERVICE_UNAVAILABLE
        } else {
            StatusCode::NO_CONTENT
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let mut state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    state.store =
        gelabber_api::storage::ObjectStore::from_minio(Some(&gelabber_api::config::MinioConfig {
            endpoint: endpoint.clone(),
            public_endpoint: endpoint,
            access_key: "test".into(),
            secret_key: "test".into(),
            bucket: "test".into(),
            root_credentials: true,
            delivery: gelabber_api::config::AttachmentDelivery::Redirect,
        }))
        .unwrap();
    // Same session cookies, now against the failing store.
    ada.app = gelabber_api::app(state.clone());
    ada.store = state.store.clone();

    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    let rows = cleanup_rows(&pool).await;
    assert_eq!(rows.len(), 1, "pending cleanup kept: {rows:?}");
    assert!(rows[0].starts_with(&format!("avatars/{}/", ada.user_id())));
    let due: bool = sqlx::query_scalar(
        "SELECT next_attempt > now() + interval '9 minutes' FROM storage_cleanup",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(due, "deleted only after the PUT can no longer land");
    task.abort();
}

/// The same flow against the local MinIO test service (CI starts it). The
/// public endpoint is unreachable on purpose: avatars must only use the
/// internal one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_avatar_upload_fetch_and_replace(pool: PgPool) {
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    assert!(
        endpoint.starts_with("http://127.0.0.1:"),
        "only the local test service is allowed"
    );
    let config = gelabber_api::config::MinioConfig {
        endpoint,
        public_endpoint: "http://127.0.0.1:1".into(),
        access_key: std::env::var("MINIO_ROOT_USER").expect("local test username"),
        secret_key: std::env::var("MINIO_ROOT_PASSWORD").expect("local test password"),
        bucket: format!("gb-test-{}", uuid::Uuid::new_v4().simple()),
        root_credentials: true,
        delivery: gelabber_api::config::AttachmentDelivery::Redirect,
    };
    let mut state = state(pool);
    state.store = gelabber_api::storage::ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let mut ada = signed_in(&state, "ada@example.com").await;

    let (status, first) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_url = first["avatar_url"].as_str().unwrap().to_owned();
    let (status, headers, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");

    let (status, second) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/webp", WEBP.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let (status, _, bytes) = ada
        .send_raw(Method::GET, second["avatar_url"].as_str().unwrap(), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, WEBP);
    let (status, _, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK, "kept as a recent avatar");
    assert_eq!(bytes, PNG);
}

/// `PUT /api/me/avatar` with `bytes`, expecting success: the new URL.
async fn upload_bytes(client: &mut Client, content_type: &str, bytes: &[u8]) -> String {
    let (status, body) = client
        .send_bytes(Method::PUT, "/api/me/avatar", content_type, bytes.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["avatar_url"].as_str().unwrap().to_owned()
}

/// The still and animation paths of an animated avatar's URL.
fn animated_paths(url: &str) -> (String, String) {
    assert!(
        UploadedAvatar::parse(url).is_some_and(UploadedAvatar::animated),
        "{url} is not animated"
    );
    (url.to_owned(), format!("{url}/animated"))
}

/// The objects of an animated avatar's URL: still, then animation.
fn animated_keys(url: &str) -> [String; 2] {
    let (still, animation) = animated_paths(url);
    [key_of(&still), key_of(&animation)]
}

/// GETs `path` and expects the 256×256 PNG still of a picture whose first
/// frame is [`pictures::colour`]`(0)`.
async fn assert_still(client: &mut Client, path: &str) {
    let (status, headers, bytes) = client.send_raw(Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    assert_eq!(headers["content-type"], "image/png");
    let still = image::load_from_memory(&bytes).unwrap().into_rgba8();
    assert_eq!(still.dimensions(), (256, 256));
    // GIF palettes may shift a colour slightly.
    let (shown, first) = (still.get_pixel(128, 128).0, pictures::colour(0).0);
    assert!(
        shown.iter().zip(first).all(|(a, b)| a.abs_diff(b) <= 8),
        "{shown:?} is not the first frame's {first:?}"
    );
}

/// An animated GIF is stored as it is, next to a still of its first frame:
/// its URL is an ordinary upload's path and serves the still, which clients
/// that know nothing of animations show, `/animated` the GIF. Its
/// bytes count against the upload quota.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn animated_gif_is_stored_with_a_still_of_its_first_frame(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let gif = pictures::gif(300, 300, 3);
    let url = upload_bytes(&mut ada, "image/gif", &gif).await;
    assert!(url.starts_with(&format!("/api/avatars/{}/", ada.user_id())));
    let (still, animation) = animated_paths(&url);
    assert_still(&mut ada, &still).await;
    let (status, headers, bytes) = ada.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/gif");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, gif);
    let used: i64 = sqlx::query_scalar("SELECT sum(consumed)::bigint FROM upload_daily_usage")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(used, gif.len() as i64);
    assert!(cleanup_rows(&pool).await.is_empty());

    // Anyone signed in loads a current one, animation included.
    let mut bob = signed_in(&state, "bob@example.com").await;
    let (status, _, bytes) = bob.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, gif);

    // The profile form echoes it back unchanged.
    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "name": "Ada L", "avatar_url": url })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["avatar_url"], url.as_str());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn animated_webp_is_stored_with_a_still_of_its_first_frame(pool: PgPool) {
    let mut ada = signed_in(&state(pool), "ada@example.com").await;
    let webp = pictures::animated_webp(300, 3);
    let url = upload_bytes(&mut ada, "image/webp", &webp).await;
    let (_, animation) = animated_paths(&url);
    assert_still(&mut ada, &url).await;
    let (status, headers, bytes) = ada.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/webp");
    assert_eq!(bytes, webp);
}

/// The limits are read from the headers: square, at most 512×512, 200
/// frames and 2 MiB. Nothing is stored or counted for a refused upload.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn animated_uploads_outside_the_limits_are_refused(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    for (what, gif) in [
        ("201 frames", pictures::gif(8, 8, 201)),
        ("larger than 512x512", pictures::gif(520, 520, 2)),
        ("not square", pictures::gif(64, 32, 2)),
        ("not walkable", pictures::gif(64, 64, 2)[..40].to_vec()),
    ] {
        let (status, body) = ada
            .send_bytes(Method::PUT, "/api/me/avatar", "image/gif", gif)
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{what}: {body}");
    }
    let webp = pictures::animated_webp(300, 2);
    let (status, _) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/avatar",
            "image/webp",
            webp[..200].to_vec(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a cut WebP");
    // Past 2 MiB the route's body limit answers.
    let mut large = pictures::gif(64, 64, 2);
    large.resize(2 * 1024 * 1024 + 1, 0);
    let (status, _) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/gif", large)
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let res = ada.send(Method::GET, "/api/me", None).await;
    assert!(res.body["avatar_url"].is_null(), "{}", res.body);
    assert!(cleanup_rows(&pool).await.is_empty());
    let used: Option<i64> =
        sqlx::query_scalar("SELECT sum(consumed)::bigint FROM upload_daily_usage")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used.unwrap_or(0), 0);
}

/// A WebP frame whose picture is larger than the frame says is refused
/// before anything is decoded: with an alpha plane the decoder would panic
/// (a 500), without one it would decode the picture at its own size first.
/// The same frame with a picture of its size is an ordinary upload.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_webp_frame_with_a_picture_of_another_size_is_refused(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let crafted = pictures::lossy_animated_webp(8);
    let (status, body) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/webp", crafted)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(cleanup_rows(&pool).await.is_empty());

    let sound = pictures::lossy_animated_webp(16);
    let url = upload_bytes(&mut ada, "image/webp", &sound).await;
    let (_, animation) = animated_paths(&url);
    let (status, _, bytes) = ada.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, sound);
}

/// A GIF of one frame is an ordinary picture: a still, a plain URL and no
/// animation.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_gif_of_one_frame_becomes_a_still(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let url = upload_bytes(&mut ada, "image/gif", &pictures::gif(400, 400, 1)).await;
    assert!(!url.contains('?'), "{url}");
    assert_still(&mut ada, &url).await;
    let (status, _, _) = ada
        .send_raw(Method::GET, &format!("{url}/animated"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A replaced animated avatar is a recent one with its animation; made
/// current again it is still animated. Clearing it deletes both objects.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_recent_animated_avatar_keeps_its_animation(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let animated = upload_bytes(&mut ada, "image/gif", &pictures::gif(64, 64, 2)).await;
    let still = upload_avatar(&mut ada).await;
    assert_eq!(recent_urls(&mut ada).await, std::slice::from_ref(&animated));
    let (_, animation) = animated_paths(&animated);
    let (status, _, _) = ada.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK, "its owner loads a recent animation");

    let (still_path, _) = animated_paths(&animated);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/me/avatar/{}", file_of(&still_path)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["avatar_url"], animated.as_str());
    assert_eq!(recent_urls(&mut ada).await, std::slice::from_ref(&still));

    let res = ada
        .send(Method::PATCH, "/api/me", Some(json!({ "avatar_url": "" })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for key in animated_keys(&animated) {
        assert!(state.store.head(&key).await.is_err(), "{key} deleted");
    }
    assert!(cleanup_rows(&pool).await.is_empty());
}

/// Removing a recent animated avatar, or pushing it out of the list,
/// deletes its still and its animation.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn removing_or_pushing_out_an_animated_avatar_deletes_both_objects(pool: PgPool) {
    let state = state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com").await;
    let removed = upload_bytes(&mut ada, "image/gif", &pictures::gif(64, 64, 2)).await;
    let pushed_out = upload_bytes(&mut ada, "image/gif", &pictures::gif(64, 64, 2)).await;
    upload_avatar(&mut ada).await;
    for key in animated_keys(&removed) {
        assert!(state.store.head(&key).await.is_ok(), "{key} kept as recent");
    }

    let (still, _) = animated_paths(&removed);
    let res = ada
        .send(
            Method::DELETE,
            &format!("/api/me/avatars/{}", file_of(&still)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for key in animated_keys(&removed) {
        assert!(state.store.head(&key).await.is_err(), "{key} deleted");
    }

    // Six newer replaced ones push it out.
    for _ in 0..6 {
        upload_avatar(&mut ada).await;
    }
    assert!(!recent_urls(&mut ada).await.contains(&pushed_out));
    for key in animated_keys(&pushed_out) {
        assert!(state.store.head(&key).await.is_err(), "{key} deleted");
    }
    assert!(cleanup_rows(&pool).await.is_empty());
}

/// A recent animated avatar is its owner's alone, still and animation.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_stranger_cannot_load_a_recent_animated_avatar(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com").await;
    let mut bob = signed_in(&state, "bob@example.com").await;
    let animated = upload_bytes(&mut ada, "image/gif", &pictures::gif(64, 64, 2)).await;
    let (still, animation) = animated_paths(&animated);
    let (status, _, _) = bob.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::OK, "current: anyone signed in");

    upload_avatar(&mut ada).await;
    for path in [&animated, &still, &animation] {
        let (status, _, _) = bob.send_raw(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        let (status, _, _) = ada.send_raw(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
    let mut anonymous = Client::from_state(state);
    let (status, _, _) = anonymous.send_raw(Method::GET, &animation, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// The animation route serves only an animation: a still stored where an
/// animation belongs is not served.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_animation_route_serves_only_animations(pool: PgPool) {
    let state = state(pool);
    let mut ada = signed_in(&state, "ada@example.com").await;
    let url = upload_avatar(&mut ada).await;
    state
        .store
        .put(
            &format!("{}/animated", key_of(&url)),
            "image/png",
            PNG.to_vec(),
        )
        .await
        .unwrap();
    let (status, _, _) = ada
        .send_raw(Method::GET, &format!("{url}/animated"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
