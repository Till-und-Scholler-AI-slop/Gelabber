//! Real DB quotas/cascades, plus a local S3 failure proxy backed by real MinIO.
use crate::common::pictures::PNG;
use crate::common::{self, create_server, registered, text_channel_id};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, Response, StatusCode};
use gelabber_api::attachments::cleanup;
use gelabber_api::storage::{ObjectStore, StoreError};
use gelabber_api::{AppState, Config};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

fn state(pool: PgPool, quota: u64) -> AppState {
    let mut state = common::state(pool);
    // Tests drive every cleanup and expiry step by hand.
    state.workers.storage_cleanup = None;
    state.limits.upload_bytes_per_day = quota;
    state.limits.upload_per_hour = 0;
    state.limits.api_per_min = 0;
    state
}

async fn owner(state: &AppState) -> (Client, Value, String) {
    let mut client = registered(state, "ada@example.com", "Ada").await;
    let server = create_server(&mut client, "Storage").await;
    let channel = text_channel_id(&server);
    (client, server, channel)
}

async fn presign(client: &mut Client, channel: &str) -> Value {
    presign_named(client, channel, "x.png").await
}

async fn presign_named(client: &mut Client, channel: &str, filename: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":filename,"content_type":"text/plain","size":4})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    res.body
}

/// A picture: shown inline, unlike the text files the quota tests use.
async fn presign_png(client: &mut Client, channel: &str, filename: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":filename,"content_type":"image/png","size":PNG.len()})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    res.body
}

async fn message(client: &mut Client, channel: &str, id: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content":"file","attachment_ids":[id]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    res.body
}

async fn usage(state: &AppState, user: &str) -> (i64, i64) {
    sqlx::query_as("SELECT reserved, consumed FROM upload_daily_usage WHERE uploader_id=$1 AND day=(now() AT TIME ZONE 'UTC')::date")
        .bind(Uuid::parse_str(user).unwrap()).fetch_one(&state.db).await.unwrap()
}

/// One pass of the delete jobs removes `key` (the app's own cleanup worker
/// is off in these tests, see [`state`]).
async fn deleted(state: &AppState, key: &str) {
    cleanup::delete_pending(state, 32).await.unwrap();
    assert!(
        matches!(state.store.head(key).await, Err(StoreError::NotFound)),
        "{key} still stored"
    );
}

async fn due(state: &AppState) {
    sqlx::query("UPDATE storage_cleanup SET next_attempt=now(), retain_until=now()-interval '1 second', claimed_until=now()-interval '1 second'")
        .execute(&state.db).await.unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_reservations_are_atomic_and_deleted_messages_keep_daily_consumption(
    pool: PgPool,
) {
    let state = state(pool, 8);
    let (client, _, channel) = owner(&state).await;
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..12 {
        let mut seat = Client::from_state(state.clone());
        seat.jar = client.jar.clone();
        seat.csrf = client.csrf.clone();
        let channel = channel.clone();
        tasks.spawn(async move {
            seat.send(
                Method::POST,
                &format!("/api/channels/{channel}/attachments"),
                Some(json!({"filename":"x.png","content_type":"text/plain","size":4})),
            )
            .await
        });
    }
    let mut accepted = Vec::new();
    while let Some(res) = tasks.join_next().await {
        let res = res.unwrap();
        if res.status == StatusCode::CREATED {
            accepted.push(res.body);
        } else {
            assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
            assert_eq!(res.body["error"], "quota_exceeded");
        }
    }
    assert_eq!(accepted.len(), 2);
    assert_eq!(usage(&state, client.user_id()).await, (8, 0));
    let mut client = client;
    for signed in accepted {
        let id = signed["id"].as_str().unwrap();
        state
            .store
            .put(&format!("att/{id}"), "text/plain", vec![1, 2, 3, 4])
            .await
            .unwrap();
        let msg = message(&mut client, &channel, id).await;
        assert_eq!(
            client
                .send(
                    Method::DELETE,
                    &format!("/api/messages/{}", msg["id"].as_str().unwrap()),
                    None
                )
                .await
                .status,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(usage(&state, client.user_id()).await, (0, 8));
    let rejected = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":"x.png","content_type":"text/plain","size":1})),
        )
        .await;
    assert_eq!(rejected.status, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_expiry_refunds_missing_uploads_but_charges_uploaded_bytes(pool: PgPool) {
    let state = state(pool, 8);
    let (mut client, _, channel) = owner(&state).await;
    let absent = presign(&mut client, &channel).await;
    let present = presign(&mut client, &channel).await;
    let present_id = present["id"].as_str().unwrap();
    let key = format!("att/{present_id}");
    state
        .store
        .put(&key, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    sqlx::query("UPDATE attachments SET expires_at=now()-interval '16 minutes'")
        .execute(&state.db)
        .await
        .unwrap();
    let invalid = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"attachment_ids":[present_id]})),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::UNPROCESSABLE_ENTITY);
    cleanup::expire_pending(&state, 32).await.unwrap();
    deleted(&state, &key).await;
    assert_eq!(usage(&state, client.user_id()).await, (0, 4));
    for signed in [absent, present] {
        let res = client
            .send(
                Method::GET,
                &format!("/api/attachments/{}", signed["id"].as_str().unwrap()),
                None,
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM attachments")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        0
    );
    presign(&mut client, &channel).await; // released missing-object reservation is reusable
}

/// The app's own cleanup worker, as a server runs it (the other tests here
/// switch it off and run its passes by hand): a deleted message's file is
/// gone from the store without anything else asking for it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_running_cleanup_worker_deletes_a_queued_object(pool: PgPool) {
    let mut state = common::state(pool.clone());
    // As on a server, only sooner.
    state.workers.storage_cleanup = state
        .workers
        .storage_cleanup
        .map(|_| Duration::from_millis(50));
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign(&mut client, &channel).await;
    let id = signed["id"].as_str().unwrap();
    let key = format!("att/{id}");
    state
        .store
        .put(&key, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    let msg = message(&mut client, &channel, id).await;
    let deleted = client
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", msg["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    // Past the time the upload link could still be replayed.
    due(&state).await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(state.store.head(&key).await, Err(StoreError::NotFound)) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the cleanup worker deletes the queued object");
}

/// GEL-108: an attachment the author removes by editing leaves the storage;
/// the rest of the message keeps its files.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_attachment_removed_by_an_edit_is_deleted(pool: PgPool) {
    let state = state(pool, 0);
    let (mut client, _server, channel) = owner(&state).await;
    let mut ids = Vec::new();
    for name in ["falsch.txt", "richtig.txt"] {
        let signed = presign_named(&mut client, &channel, name).await;
        let id = signed["id"].as_str().unwrap().to_owned();
        state
            .store
            .put(&format!("att/{id}"), "text/plain", vec![1, 2, 3, 4])
            .await
            .unwrap();
        ids.push(id);
    }
    let sent = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "attachment_ids": ids })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let edited = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", sent.body["id"].as_str().unwrap()),
            Some(json!({ "remove_attachment_ids": [ids[0]] })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    due(&state).await;
    deleted(&state, &format!("att/{}", ids[0])).await;
    let kept = state.store.head(&format!("att/{}", ids[1])).await.unwrap();
    assert_eq!(kept.size, 4);
}

/// Posts a picture with its thumbnails stored and forwards it into the same channel; the two
/// messages and the file's key.
async fn file_and_forward(
    state: &AppState,
    client: &mut Client,
    channel: &str,
) -> (String, String, String) {
    let signed = presign_png(client, channel, "x.png").await;
    let id = signed["id"].as_str().unwrap();
    let key = format!("att/{id}");
    for object in [key.clone(), format!("{key}/t400"), format!("{key}/t800")] {
        state
            .store
            .put(&object, "image/png", PNG.to_vec())
            .await
            .unwrap();
    }
    let original = message(client, channel, id).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let copy = forward(client, channel, &original).await;
    assert_eq!(copy.status, StatusCode::CREATED, "{}", copy.body);
    (original, copy.body["id"].as_str().unwrap().to_owned(), key)
}

async fn forward(client: &mut Client, channel: &str, original: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "forward_of": original })),
        )
        .await
}

async fn delete(client: &mut Client, message: &str) {
    let path = format!("/api/messages/{message}");
    let res = client.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

/// Runs every cleanup that is due and tells which of the file and its two
/// thumbnails are still stored.
async fn stored(state: &AppState, key: &str) -> [bool; 3] {
    cleanup::delete_pending(state, 32).await.unwrap();
    due(state).await;
    cleanup::delete_pending(state, 32).await.unwrap();
    let mut left = [false; 3];
    for (left, object) in
        left.iter_mut()
            .zip([key.to_owned(), format!("{key}/t400"), format!("{key}/t800")])
    {
        *left = match state.store.head(&object).await {
            Ok(_) => true,
            Err(StoreError::NotFound) => false,
            Err(error) => panic!("{object}: {error:?}"),
        };
    }
    left
}

/// GEL-151: a forward names the same stored file. It stays, thumbnails
/// included, until the last message that shows it is gone, whichever that is.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_forwarded_file_is_deleted_with_the_last_message_that_shows_it(pool: PgPool) {
    let state = state(pool, 0);
    let (mut client, _, channel) = owner(&state).await;
    for original_first in [true, false] {
        let (original, copy, key) = file_and_forward(&state, &mut client, &channel).await;
        let second = forward(&mut client, &channel, &copy).await;
        let second = second.body["id"].as_str().unwrap().to_owned();
        let mut order = [original, copy, second];
        if !original_first {
            order.reverse();
        }
        let [first, next, last] = order;
        delete(&mut client, &first).await;
        assert_eq!(stored(&state, &key).await, [true; 3]);
        delete(&mut client, &next).await;
        assert_eq!(stored(&state, &key).await, [true; 3]);
        delete(&mut client, &last).await;
        assert_eq!(stored(&state, &key).await, [false; 3]);
    }
}

/// The last two messages deleted at once each still see the other's file;
/// it must not stay behind for good.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn two_last_deletes_at_once_leave_no_forwarded_file(pool: PgPool) {
    let state = state(pool.clone(), 0);
    let (mut client, _, channel) = owner(&state).await;
    let (original, copy, key) = file_and_forward(&state, &mut client, &channel).await;
    let mut first = pool.begin().await.unwrap();
    let mut second = pool.begin().await.unwrap();
    for (tx, message) in [(&mut first, &original), (&mut second, &copy)] {
        sqlx::query("DELETE FROM messages WHERE id = $1::uuid")
            .bind(message)
            .execute(&mut **tx)
            .await
            .unwrap();
    }
    first.commit().await.unwrap();
    assert_eq!(stored(&state, &key).await, [true; 3], "one message is left");
    second.commit().await.unwrap();
    assert_eq!(stored(&state, &key).await, [false; 3]);
}

/// A file never forwarded before, whose message is deleted while the first
/// forward of it is being written: the delete waits and the copy keeps it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_delete_during_the_first_forward_keeps_the_file(pool: PgPool) {
    let state = state(pool.clone(), 0);
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign_png(&mut client, &channel, "x.png").await;
    let id = signed["id"].as_str().unwrap();
    let key = format!("att/{id}");
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();
    let original = message(&mut client, &channel, id).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let target = message_id(&mut client, &channel, "Ziel").await;

    let mut forwarding = pool.begin().await.unwrap();
    let copies = gelabber_api::attachments::share(
        &mut forwarding,
        original.parse().unwrap(),
        target.parse().unwrap(),
        channel.parse().unwrap(),
        client.user_id().parse().unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(copies.len(), 1);
    let deleting = tokio::spawn(async move {
        delete(&mut client, &original).await;
        client
    });
    common::lock_waiters(&pool, 1, || deleting.is_finished()).await;
    forwarding.commit().await.unwrap();
    let mut client = deleting.await.unwrap();
    assert!(stored(&state, &key).await[0], "the copy shows it");
    delete(&mut client, &target).await;
    assert!(!stored(&state, &key).await[0]);
}

async fn message_id(client: &mut Client, channel: &str, content: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": content });
    let res = client.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cascades_enqueue_objects_and_rollback_never_deletes_bytes(pool: PgPool) {
    let state = state(pool.clone(), 0);
    let (mut client, server, channel) = owner(&state).await;
    let signed = presign(&mut client, &channel).await;
    let id = signed["id"].as_str().unwrap();
    let key = format!("att/{id}");
    state
        .store
        .put(&key, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    let msg = message(&mut client, &channel, id).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM messages WHERE id=$1")
        .bind(Uuid::parse_str(msg["id"].as_str().unwrap()).unwrap())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    cleanup::delete_pending(&state, 32).await.unwrap();
    assert_eq!(state.store.head(&key).await.unwrap().size, 4);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        client
            .send(Method::DELETE, &format!("/api/channels/{channel}"), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    due(&state).await;
    deleted(&state, &key).await;
    // A still-pending upload is also covered by the server cascade.
    let ch = client
        .send(
            Method::POST,
            &format!("/api/servers/{}/channels", server["id"].as_str().unwrap()),
            Some(json!({"name":"files","kind":"text"})),
        )
        .await;
    assert_eq!(ch.status, StatusCode::CREATED);
    let signed = presign(&mut client, ch.body["id"].as_str().unwrap()).await;
    let key = format!("att/{}", signed["id"].as_str().unwrap());
    state
        .store
        .put(&key, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    assert_eq!(
        client
            .send(
                Method::DELETE,
                &format!("/api/servers/{}", server["id"].as_str().unwrap()),
                None
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    due(&state).await;
    deleted(&state, &key).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn valid_and_foreign_pending_objects_survive_failed_attachment_bind(pool: PgPool) {
    let state = state(pool, 0);
    let (mut client, server, channel) = owner(&state).await;
    let good = presign(&mut client, &channel).await;
    let bad = presign(&mut client, &channel).await;
    let goodkey = format!("att/{}", good["id"].as_str().unwrap());
    let badkey = format!("att/{}", bad["id"].as_str().unwrap());
    state
        .store
        .put(&goodkey, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    state
        .store
        .put(&badkey, "text/plain", vec![1])
        .await
        .unwrap();
    let failed = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"attachment_ids":[bad["id"]]})),
        )
        .await;
    assert_eq!(failed.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(state.store.head(&goodkey).await.unwrap().size, 4);
    deleted(&state, &badkey).await;
    message(&mut client, &channel, good["id"].as_str().unwrap()).await;
    let mut other = registered(&state, "bob@example.com", "Bob").await;
    let invite = client
        .send(
            Method::POST,
            &format!("/api/servers/{}/invites", server["id"].as_str().unwrap()),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        other
            .send(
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
    let foreign = presign(&mut other, &channel).await;
    let foreignkey = format!("att/{}", foreign["id"].as_str().unwrap());
    state
        .store
        .put(&foreignkey, "text/plain", vec![1])
        .await
        .unwrap();
    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"attachment_ids":[foreign["id"]]})),
        )
        .await;
    assert_eq!(denied.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(state.store.head(&foreignkey).await.unwrap().size, 1);
}

struct Proxy {
    endpoint: String,
    fail_delete: Arc<AtomicBool>,
    deletes: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn proxy(endpoint: String) -> Proxy {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let fail_delete = Arc::new(AtomicBool::new(true));
    let deletes = Arc::new(AtomicUsize::new(0));
    let fail = fail_delete.clone();
    let calls = deletes.clone();
    let http = reqwest::Client::new();
    let router = axum::Router::new().fallback(move |request: Request<Body>| {
        let endpoint = endpoint.clone();
        let fail = fail.clone();
        let calls = calls.clone();
        let http = http.clone();
        async move {
            if request.method() == Method::DELETE {
                calls.fetch_add(1, Ordering::SeqCst);
                if fail.load(Ordering::SeqCst) {
                    return Response::builder().status(503).body(Body::empty()).unwrap();
                }
            }
            let (parts, body) = request.into_parts();
            let body = to_bytes(body, 8 << 20).await.unwrap();
            let target = format!(
                "{}{}",
                endpoint.trim_end_matches('/'),
                parts.uri.path_and_query().unwrap()
            );
            let res = http
                .request(parts.method, target)
                .headers(parts.headers)
                .body(body)
                .send()
                .await
                .unwrap();
            let status = res.status();
            let headers = res.headers().clone();
            // HEAD has no response body despite the object's Content-Length.
            let bytes = res.bytes().await.unwrap();
            let mut response = Response::builder()
                .status(status)
                .body(Body::from(bytes))
                .unwrap();
            *response.headers_mut() = headers;
            response
        }
    });
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Proxy {
        endpoint: format!("http://{addr}"),
        fail_delete,
        deletes,
        task,
    }
}

fn minio_config(endpoint: &str) -> gelabber_api::config::MinioConfig {
    let local = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    assert!(
        local.starts_with("http://127.0.0.1:"),
        "only the local test service is allowed"
    );
    gelabber_api::config::MinioConfig {
        endpoint: endpoint.to_owned(),
        public_endpoint: local,
        access_key: std::env::var("MINIO_ROOT_USER").expect("local test username"),
        secret_key: std::env::var("MINIO_ROOT_PASSWORD").expect("local test password"),
        bucket: format!("gb-test-{}", Uuid::new_v4().simple()),
        root_credentials: true,
        delivery: gelabber_api::config::AttachmentDelivery::Redirect,
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_failed_delete_retains_job_and_later_retry_removes_only_its_object(
    pool: PgPool,
) {
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let proxy = proxy(endpoint).await;
    let config = minio_config(&proxy.endpoint);
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign(&mut client, &channel).await;
    let key = format!("att/{}", signed["id"].as_str().unwrap());
    let foreign = format!("att/{}", Uuid::new_v4());
    state
        .store
        .put(&key, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    state
        .store
        .put(&foreign, "text/plain", vec![5, 6, 7, 8])
        .await
        .unwrap();
    let msg = message(&mut client, &channel, signed["id"].as_str().unwrap()).await;
    let deleted = client
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", msg["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    // The job's first try fails at the store.
    cleanup::delete_pending(&state, 32).await.unwrap();
    assert_eq!(proxy.deletes.load(Ordering::SeqCst), 1);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM attachments")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        1
    );
    assert_eq!(state.store.head(&key).await.unwrap().size, 4);
    assert_eq!(state.store.head(&foreign).await.unwrap().size, 4);
    // A fresh store handle can resume the durable job independently.
    let mut restarted = state.clone();
    restarted.store = ObjectStore::from_minio(Some(&config)).unwrap();
    proxy.fail_delete.store(false, Ordering::SeqCst);
    sqlx::query(
        "UPDATE storage_cleanup SET next_attempt=now(),claimed_until=now()-interval '1 second'",
    )
    .execute(&state.db)
    .await
    .unwrap();
    cleanup::delete_pending(&restarted, 32).await.unwrap();
    assert!(matches!(
        state.store.head(&key).await,
        Err(StoreError::NotFound)
    ));
    assert_eq!(state.store.head(&foreign).await.unwrap().size, 4);
    // Keep intent while the original PUT URL is valid. Replaying it after
    // message deletion must not leave a permanent orphan behind.
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        1
    );
    let mut request = reqwest::Client::new().put(signed["upload_url"].as_str().unwrap());
    for (name, value) in signed["headers"].as_object().unwrap() {
        request = request.header(name, value.as_str().unwrap());
    }
    let response = request
        .body(vec![1, 2, 3, 4])
        .send()
        .await
        .unwrap_or_else(|_| panic!("local presigned PUT failed"));
    assert!(response.status().is_success());
    assert_eq!(state.store.head(&key).await.unwrap().size, 4);
    due(&restarted).await;
    cleanup::delete_pending(&restarted, 32).await.unwrap();
    assert!(matches!(
        state.store.head(&key).await,
        Err(StoreError::NotFound)
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        0
    );
    state.store.delete(&foreign).await.unwrap();
}

/// A delete that keeps failing is retried later each time, up to a cap,
/// not every second forever.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_failed_deletes_back_off(pool: PgPool) {
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let proxy = proxy(endpoint).await;
    let config = minio_config(&proxy.endpoint);
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    sqlx::query(
        "INSERT INTO storage_cleanup (object_key, retain_until) VALUES ('att/stuck', now())",
    )
    .execute(&state.db)
    .await
    .unwrap();
    let mut delays = Vec::new();
    for attempts in [0, 1, 2, 5, 40] {
        sqlx::query("UPDATE storage_cleanup SET attempts=$1, next_attempt=now()")
            .bind(attempts)
            .execute(&state.db)
            .await
            .unwrap();
        cleanup::delete_pending(&state, 32).await.unwrap();
        let delay: f64 = sqlx::query_scalar(
            "SELECT EXTRACT(EPOCH FROM next_attempt - now())::float8 FROM storage_cleanup",
        )
        .fetch_one(&state.db)
        .await
        .unwrap();
        delays.push(delay.round() as i64);
    }
    assert_eq!(delays, [1, 2, 4, 32, 300]);
    assert_eq!(proxy.deletes.load(Ordering::SeqCst), 5);
}

/// The windowed download link (#201) and its save variant against real
/// MinIO: the redirect is cacheable per session for the rest of its window,
/// the signed link serves the bytes with the signed cache header, and the
/// variant makes MinIO itself answer `Content-Disposition: attachment`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_download_links_serve_the_object(pool: PgPool) {
    use axum::http::header::{CACHE_CONTROL, LOCATION, VARY};
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let config = minio_config(&endpoint);
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign_png(&mut client, &channel, "x.png").await;
    let id = signed["id"].as_str().unwrap().to_owned();
    let key = format!("att/{id}");
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();
    message(&mut client, &channel, &id).await;
    let http = reqwest::Client::new();

    let (status, headers, _) = client
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers[VARY], "Cookie");
    let cache = headers[CACHE_CONTROL].to_str().unwrap();
    let left: u64 = cache
        .strip_prefix("private, max-age=")
        .unwrap_or_else(|| panic!("{cache}"))
        .parse()
        .unwrap();
    assert!((1..=1_800).contains(&left), "{cache}");
    let link = headers[LOCATION].to_str().unwrap().to_owned();
    let (_, again, _) = client
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    if left > 5 {
        assert_eq!(again[LOCATION], link.as_str(), "same window, same link");
    }
    let object = http.get(&link).send().await.unwrap();
    assert_eq!(object.status(), reqwest::StatusCode::OK);
    assert_eq!(
        object.headers()[reqwest::header::CACHE_CONTROL],
        "private, max-age=1800"
    );
    // The checked type is signed into the link; MinIO adds `nosniff` itself
    // (the API's byte path sets it in `inline_bytes`).
    assert_eq!(object.headers()[reqwest::header::CONTENT_TYPE], "image/png");
    assert_eq!(object.headers()["x-content-type-options"], "nosniff");
    assert_eq!(object.bytes().await.unwrap().as_ref(), PNG);

    let (status, headers, _) = client
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{id}?download=1"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(headers[CACHE_CONTROL], "private, no-store");
    assert_eq!(headers[VARY], "Cookie");
    state.store.delete(&key).await.unwrap();

    // A name with a quote and a non-ASCII letter survives signing into the
    // link and MinIO's answer: quoted fallback plus RFC 6266 `filename*`.
    let signed = presign_png(&mut client, &channel, "Bär \"1\".png").await;
    let id = signed["id"].as_str().unwrap().to_owned();
    let key = format!("att/{id}");
    state
        .store
        .put(&key, "image/png", PNG.to_vec())
        .await
        .unwrap();
    message(&mut client, &channel, &id).await;
    let (status, headers, _) = client
        .send_raw(
            Method::GET,
            &format!("/api/attachments/{id}?download=1"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    let object = http
        .get(headers[LOCATION].to_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(object.status(), reqwest::StatusCode::OK);
    assert_eq!(
        object.headers()[reqwest::header::CONTENT_DISPOSITION],
        "attachment; filename=\"B_r _1_.png\"; filename*=UTF-8''B%C3%A4r%20%221%22.png"
    );
    assert_eq!(object.bytes().await.unwrap().as_ref(), PNG);
    state.store.delete(&key).await.unwrap();
}

/// Proxy delivery against real MinIO: a slow but steady upload lands, and
/// one cut at its deadline leaves no object behind for cleanup to miss.
#[tokio::test]
async fn real_minio_proxy_upload_deadline_leaves_no_object() {
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let mut config = minio_config(&endpoint);
    config.delivery = gelabber_api::config::AttachmentDelivery::Proxy;
    let store = ObjectStore::from_minio(Some(&config)).unwrap();
    store.ensure_ready().await.unwrap();
    let trickle = |len: usize| {
        Body::from_stream(futures_util::stream::unfold(0, move |sent| async move {
            (sent < len).then_some(())?;
            tokio::time::sleep(Duration::from_millis(100)).await;
            Some((Ok::<_, std::io::Error>(vec![b'x']), sent + 1))
        }))
    };
    let minute = Duration::from_secs(60);
    store
        .upload("att/steady", "text/plain", 8, trickle(8), minute)
        .await
        .unwrap();
    assert_eq!(store.head("att/steady").await.unwrap().size, 8);
    assert!(matches!(
        store
            .upload(
                "att/late",
                "text/plain",
                8,
                trickle(8),
                Duration::from_millis(300)
            )
            .await,
        Err(StoreError::TimedOut)
    ));
    // A short window on purpose: MinIO gives no event that shows it has
    // finished with the aborted PUT, so the check gives it a second.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(matches!(
        store.head("att/late").await,
        Err(StoreError::NotFound)
    ));
    store.delete("att/steady").await.unwrap();
}

/// Headers the uploader adds to the presigned PUT are stored by MinIO, but
/// the signed link overrides them: no content coding the viewer's browser
/// would undo (the content check read the raw bytes), and the API's own
/// disposition.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_links_never_replay_the_uploaders_headers(pool: PgPool) {
    use axum::http::header::LOCATION;
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let config = minio_config(&endpoint);
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign_png(&mut client, &channel, "x.png").await;
    let id = signed["id"].as_str().unwrap().to_owned();
    let http = reqwest::Client::new();
    let mut request = http.put(signed["upload_url"].as_str().unwrap());
    for (name, value) in signed["headers"].as_object().unwrap() {
        request = request.header(name, value.as_str().unwrap());
    }
    let response = request
        .header("Content-Encoding", "gzip")
        .header("Content-Disposition", "attachment; filename=\"evil.html\"")
        .body(PNG.to_vec())
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success(), "{}", response.status());
    message(&mut client, &channel, &id).await;

    for (query, disposition) in [
        ("", "inline; filename=\"x.png\""),
        ("?download=1", "attachment; filename=\"x.png\""),
    ] {
        let (status, headers, _) = client
            .send_raw(Method::GET, &format!("/api/attachments/{id}{query}"), None)
            .await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        let object = http
            .get(headers[LOCATION].to_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(object.status(), reqwest::StatusCode::OK);
        let encoding = object
            .headers()
            .get(reqwest::header::CONTENT_ENCODING)
            .map(|value| value.to_str().unwrap().to_owned());
        assert!(
            encoding.is_none() || encoding.as_deref() == Some("identity"),
            "{query}: {encoding:?}"
        );
        assert_eq!(
            object.headers()[reqwest::header::CONTENT_DISPOSITION],
            disposition,
            "{query}"
        );
        assert_eq!(object.bytes().await.unwrap().as_ref(), PNG);
    }
    state.store.delete(&format!("att/{id}")).await.unwrap();
}

/// #348 against real MinIO: with `ATTACHMENT_DELIVERY=proxy` and a public
/// endpoint nobody can reach, the browser's upload and download both go
/// through the API, a media player's range included.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_proxy_delivery_never_needs_the_public_endpoint(pool: PgPool) {
    use axum::http::header::{ACCEPT_RANGES, CONTENT_RANGE, RANGE};
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let mut config = minio_config(&endpoint);
    config.public_endpoint = "https://unreachable.invalid:9000".into();
    config.delivery = gelabber_api::config::AttachmentDelivery::Proxy;
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign_png(&mut client, &channel, "x.png").await;
    let id = signed["id"].as_str().unwrap().to_owned();
    assert_eq!(
        signed["upload_url"],
        format!("/api/attachments/{id}/upload")
    );

    let (status, body) = client.put_upload(&signed, PNG.to_vec(), |_| {}).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(
        state.store.head(&format!("att/{id}")).await.unwrap().size,
        PNG.len() as i64
    );
    message(&mut client, &channel, &id).await;

    let (status, headers, bytes) = client
        .send_raw(Method::GET, &format!("/api/attachments/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers[ACCEPT_RANGES], "bytes");

    let ranged = |range: &'static str| {
        move |b: &mut axum::http::request::Builder| {
            b.headers_mut()
                .unwrap()
                .insert(RANGE, range.parse().unwrap());
        }
    };
    let (status, headers, bytes) = client
        .send_raw_with(
            Method::GET,
            &format!("/api/attachments/{id}"),
            None,
            ranged("bytes=1-3"),
        )
        .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(headers[CONTENT_RANGE], format!("bytes 1-3/{}", PNG.len()));
    assert_eq!(headers["content-length"], "3");
    assert_eq!(bytes, &PNG[1..4]);

    let (status, headers, _) = client
        .send_raw_with(
            Method::GET,
            &format!("/api/attachments/{id}"),
            None,
            ranged("bytes=500-"),
        )
        .await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(headers[CONTENT_RANGE], format!("bytes */{}", PNG.len()));
    state.store.delete(&format!("att/{id}")).await.unwrap();
}

/// Behind proxy delivery, a range past the end of an export or a feedback
/// image says how long the object is, as an attachment's does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn real_minio_names_the_size_for_a_range_past_an_export_or_feedback_image(pool: PgPool) {
    use axum::http::header::{CONTENT_RANGE, RANGE};
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let mut config = minio_config(&endpoint);
    config.delivery = gelabber_api::config::AttachmentDelivery::Proxy;
    let operators = [("API_OPERATOR_EMAILS", "lena@example.test")];
    let mut state = common::state_with(pool.clone(), &operators);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let ada_id: Uuid = ada.user_id().parse().unwrap();
    let key = format!("feedback/{ada_id}/{}", Uuid::new_v4());
    let put = state.store.put(&key, "image/png", PNG.to_vec()).await;
    put.unwrap();
    let size = PNG.len() as i64;
    let entry: Uuid = sqlx::query_scalar(
        "INSERT INTO feedback (kind, user_id, client, os, app_version, page, locale, body, \
                               image_key, image_type, image_bytes) \
         VALUES ('idea', $1, 'web', 'linux', '0.34.0', '/', 'de', 'x', $2, 'image/png', $3) \
         RETURNING id",
    )
    .bind(ada_id)
    .bind(&key)
    .bind(size as i32)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO account_exports (user_id, state, finished_at, expires_at, object_key, size_bytes) \
         VALUES ($1, 'ready', now(), now() + interval '1 day', $2, $3)",
    )
    .bind(ada_id)
    .bind(&key)
    .bind(size)
    .execute(&pool)
    .await
    .unwrap();
    for path in [
        format!("/api/feedback/{entry}/image"),
        "/api/me/export/download".to_owned(),
    ] {
        let past = |b: &mut axum::http::request::Builder| {
            let headers = b.headers_mut().unwrap();
            headers.insert(RANGE, "bytes=500-".parse().unwrap());
        };
        let (status, headers, _) = ada.send_raw_with(Method::GET, &path, None, past).await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE, "{path}");
        assert_eq!(headers[CONTENT_RANGE], format!("bytes */{size}"), "{path}");
    }
    state.store.delete(&key).await.unwrap();
}

#[tokio::test]
async fn real_minio_says_that_an_object_is_not_there() {
    let endpoint = std::env::var("MINIO_ENDPOINT").expect("source local minio-test.env");
    let store = ObjectStore::from_minio(Some(&minio_config(&endpoint))).unwrap();
    store.ensure_ready().await.unwrap();
    let gone = format!("att/{}", Uuid::new_v4());
    let first = store.prefix(&gone, 16).await;
    assert!(matches!(first, Err(StoreError::NotFound)), "{first:?}");
    let whole = store.fetch(&gone).await;
    assert!(matches!(whole, Err(StoreError::NotFound)), "{whole:?}");
}

#[tokio::test]
async fn missing_production_storage_is_rejected_and_memory_requires_explicit_opt_in() {
    let config = Config::from_source(|key| match key {
        "DATABASE_URL" => Some("postgres://gelabber@127.0.0.1:55432/gelabber".to_owned()),
        "REDIS_URL" => Some("redis://127.0.0.1:56379".to_owned()),
        _ => None,
    })
    .unwrap();
    assert!(!config.allow_memory_store);
    assert!(matches!(
        ObjectStore::from_minio(None),
        Err(StoreError::Unconfigured)
    ));
    assert!(AppState::from_config(&config).is_err());
    let mut config = config;
    config.allow_memory_store = true;
    assert!(matches!(
        AppState::from_config(&config).unwrap().store,
        ObjectStore::Memory(_)
    ));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn stale_cleanup_ack_cannot_remove_a_new_claim_and_s3_does_not_hold_pool_connection(
    pool: PgPool,
) {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let seen = entered.clone();
    let resume = release.clone();
    let router = axum::Router::new().fallback(move || {
        let seen = seen.clone();
        let resume = resume.clone();
        async move {
            seen.notify_one();
            resume.notified().await;
            StatusCode::NO_CONTENT
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let mut state = state(pool, 0);
    state.store = ObjectStore::from_minio(Some(&gelabber_api::config::MinioConfig {
        endpoint: endpoint.clone(),
        public_endpoint: endpoint,
        access_key: "test".into(),
        secret_key: "test".into(),
        bucket: "test".into(),
        root_credentials: true,
        delivery: gelabber_api::config::AttachmentDelivery::Redirect,
    }))
    .unwrap();
    let key = format!("att/{}", Uuid::new_v4());
    sqlx::query("INSERT INTO storage_cleanup (object_key,retain_until) VALUES ($1,now()-interval '1 second')")
        .bind(&key).execute(&state.db).await.unwrap();
    let deleting = state.clone();
    let attempt = tokio::spawn(async move { cleanup::delete_pending(&deleting, 32).await });
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    let replacement = Uuid::new_v4();
    // Pool=1: this query must complete while the storage request is stalled.
    tokio::time::timeout(Duration::from_secs(1),sqlx::query("UPDATE storage_cleanup SET claim=$2,claimed_until=now()+interval '6 minutes' WHERE object_key=$1")
        .bind(&key).bind(replacement).execute(&state.db)).await.unwrap().unwrap();
    release.notify_one();
    attempt.await.unwrap().unwrap();
    let claim: Uuid = sqlx::query_scalar("SELECT claim FROM storage_cleanup WHERE object_key=$1")
        .bind(&key)
        .fetch_one(&state.db)
        .await
        .unwrap();
    assert_eq!(claim, replacement);
    task.abort();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cleanup_batches_are_bounded_and_never_delete_a_referenced_object(pool: PgPool) {
    let state = state(pool, 0); // no router/worker: deterministic batch observation
    let user:Uuid=sqlx::query_scalar("INSERT INTO users (email,name,username,password_hash) VALUES ('test@example.com','Test','test','unused') RETURNING id")
        .fetch_one(&state.db).await.unwrap();
    let server: Uuid =
        sqlx::query_scalar("INSERT INTO servers (name,owner_id) VALUES ('Test',$1) RETURNING id")
            .bind(user)
            .fetch_one(&state.db)
            .await
            .unwrap();
    let channel: Uuid = sqlx::query_scalar(
        "INSERT INTO channels (name,kind,server_id) VALUES ('text','text',$1) RETURNING id",
    )
    .bind(server)
    .fetch_one(&state.db)
    .await
    .unwrap();
    let referenced = format!("att/{}", Uuid::new_v4());
    sqlx::query("INSERT INTO attachments (channel_id,uploader_id,object_key,filename,content_type,size_bytes) VALUES ($1,$2,$3,'x.png','image/png',4)")
        .bind(channel).bind(user).bind(&referenced).execute(&state.db).await.unwrap();
    state
        .store
        .put(&referenced, "text/plain", vec![1, 2, 3, 4])
        .await
        .unwrap();
    let mut keys = vec![referenced.clone()];
    for _ in 0..100 {
        let key = format!("att/{}", Uuid::new_v4());
        state
            .store
            .put(&key, "text/plain", vec![1, 2, 3, 4])
            .await
            .unwrap();
        keys.push(key);
    }
    sqlx::query("INSERT INTO storage_cleanup (object_key,retain_until) SELECT k,now()-interval '1 second' FROM unnest($1::text[]) k")
        .bind(&keys).execute(&state.db).await.unwrap();
    cleanup::delete_pending(&state, i64::MAX).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        69
    );
    assert_eq!(state.store.head(&referenced).await.unwrap().size, 4);
    for _ in 0..3 {
        cleanup::delete_pending(&state, 32).await.unwrap();
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM storage_cleanup")
            .fetch_one(&state.db)
            .await
            .unwrap(),
        1
    );
    assert_eq!(state.store.head(&referenced).await.unwrap().size, 4);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn presign_parent_lock_precedes_quota_and_cannot_deadlock_a_channel_cascade(pool: PgPool) {
    let state = state(pool.clone(), 0);
    let (mut client, _, channel) = owner(&state).await;
    presign(&mut client, &channel).await; // existing daily ledger row
    let user = Uuid::parse_str(client.user_id()).unwrap();
    let id = Uuid::parse_str(&channel).unwrap();
    let mut deleting = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM channels WHERE id=$1 FOR UPDATE")
        .bind(id)
        .execute(&mut *deleting)
        .await
        .unwrap();
    let mut seat = Client::from_state(state.clone());
    seat.jar = client.jar.clone();
    seat.csrf = client.csrf.clone();
    let request = tokio::spawn(async move {
        seat.send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":"x.png","content_type":"text/plain","size":4})),
        )
        .await
    });
    // Observe the actual request waiting on the held channel parent row.
    // No deadline: a loaded host only takes longer to get there (GEL-488).
    loop {
        let waiting:bool=sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND (query LIKE 'INSERT INTO attachments%' OR query LIKE 'SELECT id FROM channels%'))")
            .fetch_one(&pool).await.unwrap();
        if waiting {
            break;
        }
        if request.is_finished() {
            let response = request.await.unwrap();
            panic!(
                "presign ended without waiting for the channel row: {} {}",
                response.status, response.body
            );
        }
        // A poll interval, not a deadline.
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // A cascade holds the parent before its quota transition. Presign must
    // not already own the ledger while it waits for that parent.
    sqlx::query("SELECT reserved FROM upload_daily_usage WHERE uploader_id=$1 FOR UPDATE NOWAIT")
        .bind(user)
        .execute(&mut *deleting)
        .await
        .expect("parent-before-ledger prevents the lock cycle");
    deleting.commit().await.unwrap();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), request)
            .await
            .unwrap()
            .unwrap()
            .status,
        StatusCode::CREATED
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_channel_cascade_commits_without_waiting_for_another_quota_owner(pool: PgPool) {
    let state = state(pool.clone(), 0);
    let (mut client, _, channel) = owner(&state).await;
    presign(&mut client, &channel).await;
    let user = Uuid::parse_str(client.user_id()).unwrap();
    let mut quota_owner = pool.begin().await.unwrap();
    sqlx::query("SELECT reserved FROM upload_daily_usage WHERE uploader_id=$1 FOR UPDATE")
        .bind(user)
        .execute(&mut *quota_owner)
        .await
        .unwrap();
    // Cascades preserve the charge in the intent, with no cross-uploader
    // ledger locks while parent/attachment rows are held.
    let deleted = tokio::time::timeout(
        Duration::from_secs(2),
        client.send(Method::DELETE, &format!("/api/channels/{channel}"), None),
    )
    .await
    .unwrap();
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(usage(&state, client.user_id()).await, (4, 0));
    quota_owner.commit().await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            cleanup::delete_pending(&state, 32).await.unwrap();
            if usage(&state, client.user_id()).await == (0, 4) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_upload_expiring_during_storage_head_cannot_bind(pool: PgPool) {
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let first = Arc::new(AtomicBool::new(true));
    let seen = entered.clone();
    let resume = release.clone();
    let router = axum::Router::new().fallback(move |request: Request<Body>| {
        let seen = seen.clone();
        let resume = resume.clone();
        let first = first.clone();
        async move {
            if request.method() == Method::HEAD {
                if first.swap(false, Ordering::SeqCst) {
                    seen.notify_one();
                    resume.notified().await;
                }
                Response::builder()
                    .status(200)
                    .header("content-length", "4")
                    .header("content-type", "text/plain")
                    .body(Body::empty())
                    .unwrap()
            } else {
                Response::builder().status(200).body(Body::empty()).unwrap()
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let mut state = state(pool.clone(), 0);
    state.store = ObjectStore::from_minio(Some(&gelabber_api::config::MinioConfig {
        endpoint: endpoint.clone(),
        public_endpoint: endpoint,
        access_key: "test".into(),
        secret_key: "test".into(),
        bucket: "test".into(),
        root_credentials: true,
        delivery: gelabber_api::config::AttachmentDelivery::Redirect,
    }))
    .unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign(&mut client, &channel).await;
    let id = Uuid::parse_str(signed["id"].as_str().unwrap()).unwrap();
    sqlx::query("UPDATE attachments SET expires_at=clock_timestamp()+interval '500 milliseconds' WHERE id=$1")
        .bind(id).execute(&pool).await.unwrap();
    let request = tokio::spawn(async move {
        client
            .send(
                Method::POST,
                &format!("/api/channels/{channel}/messages"),
                Some(json!({"attachment_ids":[id]})),
            )
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    // Observe DB wall time past expiry while the binding transaction still
    // has its old now() snapshot and is awaiting an actual storage HEAD.
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let expired: bool = sqlx::query_scalar(
                "SELECT clock_timestamp()>expires_at FROM attachments WHERE id=$1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
            if expired {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    release.notify_one();
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(2), request)
            .await
            .unwrap()
            .unwrap()
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM messages")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    server.abort();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn inflight_put_after_expiry_is_not_lost_from_daily_usage(pool: PgPool) {
    use rusty_s3::actions::S3Action;
    use rusty_s3::{Bucket, Credentials, UrlStyle};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let endpoint = std::env::var("MINIO_ENDPOINT").unwrap();
    let config = minio_config(&endpoint);
    let mut state = state(pool.clone(), 4);
    state.store = ObjectStore::from_minio(Some(&config)).unwrap();
    state.store.ensure_ready().await.unwrap();
    let (mut client, _, channel) = owner(&state).await;
    let first = presign(&mut client, &channel).await;
    let id = Uuid::parse_str(first["id"].as_str().unwrap()).unwrap();
    let key = format!("att/{id}");
    // Compress the otherwise ten-minute boundary to three seconds; the actual
    // valid signed request and DB pending deadline agree, and it starts before both.
    let bucket = Bucket::new(
        url::Url::parse(&endpoint).unwrap(),
        UrlStyle::Path,
        config.bucket.clone(),
        "us-east-1".to_owned(),
    )
    .unwrap();
    let credentials = Credentials::new(config.access_key.clone(), config.secret_key.clone());
    let mut action = bucket.put_object(Some(&credentials), &key);
    action
        .headers_mut()
        .insert("content-type", "text/plain".to_owned());
    action
        .headers_mut()
        .insert("content-length", "4".to_owned());
    let signed = action.sign(Duration::from_secs(3));
    let date = signed
        .query_pairs()
        .find(|(k, _)| k == "X-Amz-Date")
        .unwrap()
        .1
        .to_string();
    let expiry = chrono::NaiveDateTime::parse_from_str(&date, "%Y%m%dT%H%M%SZ")
        .unwrap()
        .and_utc()
        + chrono::Duration::seconds(3);
    sqlx::query("UPDATE attachments SET expires_at=$2 WHERE id=$1")
        .bind(id)
        .bind(expiry)
        .execute(&pool)
        .await
        .unwrap();
    let host = signed.host_str().unwrap();
    let port = signed.port_or_known_default().unwrap();
    let mut socket = tokio::net::TcpStream::connect((host, port)).await.unwrap();
    let target = format!("{}?{}", signed.path(), signed.query().unwrap());
    let request = format!(
        "PUT {target} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: text/plain\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"
    );
    socket.write_all(request.as_bytes()).await.unwrap();
    socket.write_all(&[1, 2]).await.unwrap();
    let initial = tokio::time::timeout(Duration::from_secs(1), state.store.head(&key))
        .await
        .expect("local MinIO HEAD must finish while the PUT is incomplete");
    assert!(matches!(initial, Err(StoreError::NotFound)));
    while chrono::Utc::now() <= expiry {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cleanup::expire_pending(&state, 32).await.unwrap();
    assert_eq!(usage(&state, client.user_id()).await, (4, 0));
    socket.write_all(&[3, 4]).await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), socket.read_to_end(&mut response))
        .await
        .unwrap()
        .unwrap();
    assert!(
        response.starts_with(b"HTTP/1.1 200"),
        "request started before signed expiry must complete successfully"
    );
    assert_eq!(state.store.head(&key).await.unwrap().size, 4);
    let second = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":"second.png","content_type":"text/plain","size":4})),
        )
        .await;
    assert_eq!(
        second.status,
        StatusCode::TOO_MANY_REQUESTS,
        "completed first upload must still consume the 4-byte daily cap"
    );
    // Still reserved: nothing has looked at the upload since its expiry.
    assert_eq!(usage(&state, client.user_id()).await, (4, 0));
    // Advance only the test's DB deadline; settle the actual late-completed PUT
    // once and verify final object cleanup without refunding its consumed bytes.
    sqlx::query("UPDATE attachments SET expires_at=now()-interval '16 minutes',expiry_retry_at=now() WHERE id=$1")
  .bind(id).execute(&pool).await.unwrap();
    cleanup::expire_pending(&state, 32).await.unwrap();
    deleted(&state, &key).await;
    assert_eq!(usage(&state, client.user_id()).await, (0, 4));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn absent_upload_keeps_quota_through_grace_and_concurrent_expiry_refunds_once(pool: PgPool) {
    let state = state(pool.clone(), 4);
    let (mut client, _, channel) = owner(&state).await;
    let signed = presign(&mut client, &channel).await;
    let id = Uuid::parse_str(signed["id"].as_str().unwrap()).unwrap();
    sqlx::query(
        "UPDATE attachments SET expires_at=clock_timestamp()-interval '1 minute' WHERE id=$1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    cleanup::expire_pending(&state, 32).await.unwrap();
    assert_eq!(usage(&state, client.user_id()).await, (4, 0));
    let deferred: bool = sqlx::query_scalar(
        "SELECT expiry_retry_at>=expires_at+interval '15 minutes' FROM attachments WHERE id=$1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(deferred);
    assert_eq!(
        client
            .send(Method::GET, &format!("/api/attachments/{id}"), None)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        client
            .send(
                Method::POST,
                &format!("/api/channels/{channel}/messages"),
                Some(json!({"attachment_ids":[id]}))
            )
            .await
            .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename":"y.png","content_type":"text/plain","size":4})),
        )
        .await;
    assert_eq!(denied.status, StatusCode::TOO_MANY_REQUESTS);
    sqlx::query("UPDATE attachments SET expires_at=clock_timestamp()-interval '16 minutes',expiry_retry_at=now() WHERE id=$1")
        .bind(id).execute(&pool).await.unwrap();
    let (first, second) = tokio::join!(
        cleanup::expire_pending(&state, 32),
        cleanup::expire_pending(&state, 32)
    );
    first.unwrap();
    second.unwrap();
    cleanup::delete_pending(&state, 32).await.unwrap();
    assert_eq!(usage(&state, client.user_id()).await, (0, 0));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM attachments")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    presign(&mut client, &channel).await;
    assert_eq!(usage(&state, client.user_id()).await, (4, 0));
}

/// An export's archive goes to `storage_cleanup` when its row is deleted or
/// its object is replaced, never while a row still points at it (#519).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_export_archive_is_queued_with_its_row(pool: PgPool) {
    let state = common::state(pool.clone());
    let (client, _, _) = owner(&state).await;
    let user = Uuid::parse_str(client.user_id()).unwrap();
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
    let ready = |key: &'static str| {
        sqlx::query(
            "INSERT INTO account_exports (user_id, state, object_key, size_bytes, expires_at) \
             VALUES ($1, 'ready', $2, 10, now() + interval '1 day') \
             ON CONFLICT (user_id) DO UPDATE SET object_key = EXCLUDED.object_key",
        )
        .bind(user)
        .bind(key)
        .execute(&pool)
    };

    ready("exports/a.zip").await.unwrap();
    assert!(!queued("exports/a.zip").await);
    // A ready row without its object breaks the row's shape.
    assert!(
        sqlx::query("UPDATE account_exports SET object_key = NULL")
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(!queued("exports/a.zip").await);

    // Replacing the archive queues the old one only.
    ready("exports/b.zip").await.unwrap();
    assert!(queued("exports/a.zip").await);
    assert!(!queued("exports/b.zip").await);
    // A write that keeps the key queues nothing.
    sqlx::query("UPDATE account_exports SET object_key = object_key, attempts = 2")
        .execute(&pool)
        .await
        .unwrap();
    assert!(!queued("exports/b.zip").await);

    // Deleting the row queues its archive.
    sqlx::query("DELETE FROM account_exports WHERE user_id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert!(queued("exports/b.zip").await);
}
