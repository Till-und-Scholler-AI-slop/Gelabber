//! Thumbnails stay in the browser's cache and are asked for again with
//! their `ETag` (GEL-1034): a browser that still has the picture gets a
//! `304` without the bytes, and only while its user may see the picture.
//! Every way to lose access is tried with a browser that holds the `ETag`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::{HeaderMap, Method, StatusCode, Uri};
use gelabber_api::AppState;
use gelabber_api::config::{AttachmentDelivery, MinioConfig};
use gelabber_api::storage::ObjectStore;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::common::api::{World, world};
use crate::common::pictures::upload;
use crate::common::{self, Client, expect, give_role, person, set_roles};
use crate::pictures::{phone_photo, wait_for_worker};

const EDGES: [&str; 2] = ["400", "800"];

fn state(pool: &PgPool, settings: &[(&str, &str)]) -> AppState {
    let mut state = common::state_with(pool.clone(), settings);
    // The tests wait for the media worker; it looks every 2 s in production.
    state.workers.pictures = Some(Duration::from_millis(50));
    state
}

/// A message by `author` with one photo that has its thumbnails; the ids of
/// the message and the photo.
async fn photo_in(pool: &PgPool, author: &mut Client, channel: &str) -> (String, String) {
    let id = upload(author, channel, "p.jpg", "image/jpeg", &phone_photo()).await;
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": "Strand", "attachment_ids": [id] });
    let sent = expect(author, StatusCode::CREATED, Method::POST, &path, Some(body)).await;
    wait_for_worker(pool, &id).await;
    (sent["id"].as_str().unwrap().to_owned(), id)
}

async fn ask(
    client: &mut Client,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    client
        .send_raw_with(method, path, None, |request| {
            for (name, value) in headers {
                let headers = request.headers_mut().unwrap();
                headers.insert(
                    axum::http::HeaderName::try_from(*name).unwrap(),
                    value.parse().unwrap(),
                );
            }
        })
        .await
}

/// Both thumbnails of a photo as a browser that has shown them holds them.
struct Held(Vec<(String, String)>);

impl Held {
    async fn by(client: &mut Client, photo: &str) -> Self {
        let mut held = Vec::new();
        for edge in EDGES {
            let path = format!("/api/attachments/{photo}?size={edge}");
            let (status, headers, _) = ask(client, Method::GET, &path, &[]).await;
            assert_eq!(status, StatusCode::OK);
            held.push((path, headers["etag"].to_str().unwrap().to_owned()));
        }
        let held = Self(held);
        held.answers(client, StatusCode::NOT_MODIFIED).await;
        held
    }

    /// What a browser gets that asks with the `ETag`.
    async fn answers(&self, client: &mut Client, wanted: StatusCode) {
        for (path, tag) in &self.0 {
            let (status, _, bytes) =
                ask(client, Method::GET, path, &[("if-none-match", tag)]).await;
            assert_eq!(status, wanted, "{path}");
            if wanted == StatusCode::NOT_MODIFIED {
                assert!(bytes.is_empty());
            }
        }
    }

    /// `client` gets `wanted`, never a `304` and never a picture, however it
    /// asks.
    async fn refused(&self, client: &mut Client, wanted: StatusCode) {
        for (path, tag) in &self.0 {
            for method in [Method::GET, Method::HEAD] {
                for headers in [
                    &[][..],
                    &[("if-none-match", tag.as_str())],
                    &[("if-none-match", "*")],
                    &[("range", "bytes=0-9")],
                    &[("range", "bytes=0-9"), ("if-none-match", tag.as_str())],
                    &[("range", "bytes=0-9"), ("if-range", tag.as_str())],
                ] {
                    let (status, answer, bytes) = ask(client, method.clone(), path, headers).await;
                    assert_eq!(status, wanted, "{method} {path} {headers:?}");
                    assert!(!answer.contains_key("etag"), "{method} {path} {headers:?}");
                    assert!(
                        method == Method::HEAD || serde_json::from_slice::<Value>(&bytes).is_ok(),
                        "{method} {path} {headers:?}"
                    );
                }
            }
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_thumbnail_the_browser_has_costs_no_bytes(pool: PgPool) {
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state(&pool, &[])).await;
    let (_, photo) = photo_in(&pool, &mut ada, &channel).await;
    for edge in EDGES {
        let path = format!("/api/attachments/{photo}?size={edge}");
        let (status, headers, whole) = ask(&mut bob, Method::GET, &path, &[]).await;
        assert_eq!(status, StatusCode::OK);
        let tag = headers["etag"].to_str().unwrap().to_owned();
        assert_eq!(headers["cache-control"], "private, max-age=1800");
        assert_eq!(headers["vary"], "Cookie");

        for held in [tag.clone(), format!("W/{tag}"), format!("\"other\", {tag}")] {
            let (status, headers, bytes) =
                ask(&mut bob, Method::GET, &path, &[("if-none-match", &held)]).await;
            assert_eq!(status, StatusCode::NOT_MODIFIED, "{held}");
            assert!(bytes.is_empty());
            // What the browser goes by for the next half hour.
            assert_eq!(headers["cache-control"], "private, max-age=1800");
            assert_eq!(headers["vary"], "Cookie");
            assert_eq!(headers["etag"], tag.as_str());
        }
        let other = [("if-none-match", "\"other\"")];
        let (status, _, bytes) = ask(&mut bob, Method::GET, &path, &other).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bytes, whole);
        let part = [("range", "bytes=0-9"), ("if-range", "\"other\"")];
        let (status, _, bytes) = ask(&mut bob, Method::GET, &path, &part).await;
        assert_eq!(status, StatusCode::OK, "never a part of other bytes");
        assert_eq!(bytes, whole);
    }

    // Made anew, the thumbnail is a new one for the browser.
    let held = Held::by(&mut bob, &photo).await;
    sqlx::query("UPDATE attachments SET media_version = media_version + 1 WHERE id = $1::uuid")
        .bind(&photo)
        .execute(&pool)
        .await
        .unwrap();
    held.answers(&mut bob, StatusCode::OK).await;
}

/// With signed links (the default delivery) the original still redirects to
/// the store. The thumbnail does not: its link would change every half hour.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn thumbnails_stay_at_their_address_while_originals_redirect(pool: PgPool) {
    let memory = state(&pool, &[]);
    let World {
        mut ada,
        bob,
        channel,
        ..
    } = world(&memory).await;
    let (_, photo) = photo_in(&pool, &mut ada, &channel).await;

    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let minio = axum::Router::new().fallback(move |uri: Uri| {
        log.lock().unwrap().push(uri.path().to_owned());
        async { "stored" }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, minio).await.unwrap() });
    let mut signed = common::state(pool.clone());
    signed.store = ObjectStore::from_minio(Some(&MinioConfig {
        endpoint: format!("http://{addr}"),
        public_endpoint: "https://minio.example.org".into(),
        access_key: "gelabber".into(),
        secret_key: "gelabbergelabber".into(),
        bucket: "gelabber".into(),
        root_credentials: false,
        delivery: AttachmentDelivery::Redirect,
    }))
    .unwrap();
    let mut bob = common::moved(&bob, &signed);

    let original = format!("/api/attachments/{photo}");
    let (status, headers, _) = ask(&mut bob, Method::GET, &original, &[]).await;
    assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
    let location = headers["location"].to_str().unwrap();
    assert!(
        location.starts_with("https://minio.example.org/"),
        "{location}"
    );
    assert!(!headers.contains_key("etag"));

    let small = format!("{original}?size=400");
    let (status, headers, bytes) = ask(&mut bob, Method::GET, &small, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"stored");
    assert_eq!(headers["content-type"], "image/jpeg");
    let tag = headers["etag"].to_str().unwrap().to_owned();
    let (status, _, _) = ask(&mut bob, Method::GET, &small, &[("if-none-match", &tag)]).await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert_eq!(
        *asked.lock().unwrap(),
        [format!("/gelabber/att/{photo}/t400")],
        "the 304 needs nothing from the store"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kicked_member_is_refused(pool: PgPool) {
    let mut w = world(&state(&pool, &[])).await;
    let (_, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;
    let path = format!("/api/servers/{}/kick", w.server);
    let body = json!({ "user_id": w.bob.user_id() });
    let res = w.ada.send(Method::POST, &path, Some(body)).await;
    assert!(res.status.is_success(), "{}", res.body);
    held.refused(&mut w.bob, StatusCode::NOT_FOUND).await;
    held.answers(&mut w.ada, StatusCode::NOT_MODIFIED).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_lost_role_and_a_channel_made_private_are_refused(pool: PgPool) {
    let mut w = world(&state(&pool, &[])).await;
    let bob = w.bob.user_id().to_owned();
    let (_, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;

    // Private: only for a role that Bob does not hold.
    let role = give_role(&mut w.ada, &w.server, &bob, "Crew", json!([])).await;
    set_roles(&mut w.ada, &w.server, &bob, json!([])).await;
    let path = format!("/api/channels/{}", w.channel);
    let body = json!({ "role_ids": [role] });
    expect(&mut w.ada, StatusCode::OK, Method::PATCH, &path, Some(body)).await;
    held.refused(&mut w.bob, StatusCode::NOT_FOUND).await;

    set_roles(&mut w.ada, &w.server, &bob, json!([role])).await;
    held.answers(&mut w.bob, StatusCode::NOT_MODIFIED).await;
    set_roles(&mut w.ada, &w.server, &bob, json!([])).await;
    held.refused(&mut w.bob, StatusCode::NOT_FOUND).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_message_and_a_removed_picture_are_refused(pool: PgPool) {
    let mut w = world(&state(&pool, &[])).await;
    let (message, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;
    let path = format!("/api/messages/{message}");
    let res = w.ada.send(Method::DELETE, &path, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    held.refused(&mut w.bob, StatusCode::NOT_FOUND).await;

    let (message, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;
    let path = format!("/api/messages/{message}");
    let body = json!({ "content": "Strand", "remove_attachment_ids": [photo] });
    expect(&mut w.ada, StatusCode::OK, Method::PATCH, &path, Some(body)).await;
    held.refused(&mut w.bob, StatusCode::NOT_FOUND).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_server_is_refused(pool: PgPool) {
    let mut w = world(&state(&pool, &[])).await;
    let (_, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;
    sqlx::query("UPDATE servers SET blocked_at = now(), blocked_reason = 'x' WHERE id = $1::uuid")
        .bind(&w.server)
        .execute(&pool)
        .await
        .unwrap();
    held.refused(&mut w.bob, StatusCode::FORBIDDEN).await;
    held.refused(&mut w.ada, StatusCode::FORBIDDEN).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_signed_out_or_expired_session_is_refused(pool: PgPool) {
    let mut w = world(&state(&pool, &[])).await;
    let (_, photo) = photo_in(&pool, &mut w.ada, &w.channel).await;
    let held = Held::by(&mut w.bob, &photo).await;
    // The browser still sends the old cookie.
    let jar = w.bob.jar.clone();
    let res = w.bob.send(Method::POST, "/api/auth/logout", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    held.refused(&mut w.bob, StatusCode::UNAUTHORIZED).await;
    w.bob.jar = jar;
    held.refused(&mut w.bob, StatusCode::UNAUTHORIZED).await;

    let held = Held::by(&mut w.ada, &photo).await;
    sqlx::query("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    held.refused(&mut w.ada, StatusCode::UNAUTHORIZED).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn direct_messages_and_groups_are_for_their_members(pool: PgPool) {
    let state = state(&pool, &[]);
    let mut w = world(&state).await;
    let mut cara = person(&state, "Cara").await;
    let (bob, cara_id) = (w.bob.user_id().to_owned(), cara.user_id().to_owned());
    w.ada.befriend(&bob).await;
    w.ada.befriend(&cara_id).await;

    let body = json!({ "user_id": bob });
    let res = w.ada.send(Method::POST, "/api/dms", Some(body)).await;
    assert!(res.status.is_success(), "{}", res.body);
    let dm = res.body["id"].as_str().unwrap().to_owned();
    let (_, photo) = photo_in(&pool, &mut w.ada, &dm).await;
    let held = Held::by(&mut w.bob, &photo).await;
    held.refused(&mut cara, StatusCode::NOT_FOUND).await;

    let body = json!({ "user_ids": [bob, cara_id], "name": "Wandern" });
    let made = StatusCode::CREATED;
    let group = expect(
        &mut w.ada,
        made,
        Method::POST,
        "/api/dms/groups",
        Some(body),
    )
    .await;
    let group = group["id"].as_str().unwrap().to_owned();
    let (_, photo) = photo_in(&pool, &mut w.ada, &group).await;
    let held = Held::by(&mut cara, &photo).await;
    let leave = format!("/api/dms/{group}/members/me");
    let res = cara.send(Method::DELETE, &leave, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    held.refused(&mut cara, StatusCode::NOT_FOUND).await;
    held.answers(&mut w.bob, StatusCode::NOT_MODIFIED).await;
}
