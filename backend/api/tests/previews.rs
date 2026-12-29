//! Link previews (#254) against a local stand-in site: cards with title,
//! description and an image served by the API, YouTube through oEmbed, the
//! SSRF guard refusing internal targets and redirects to them, slow pages
//! not holding up sending, removal by the author and the off switch. Each
//! link's outcome is counted for `/metrics` (#349).

use crate::common;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::header::{CONTENT_TYPE, LOCATION};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use gelabber_api::AppState;
use gelabber_api::config::MinioConfig;
use gelabber_api::previews::net::Policy;
use gelabber_api::previews::{self, LinkPreviews};
use gelabber_api::storage::ObjectStore;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const VIDEO: &str = "dQw4w9WgXcQ";

/// PNG signature and an IHDR declaring 1200×630; the rest is never decoded.
fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    bytes.extend_from_slice(&1200u32.to_be_bytes());
    bytes.extend_from_slice(&630u32.to_be_bytes());
    bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    bytes
}

/// A GIF89a with a `width`×`height` screen and `frames` 1×1 frames
/// (red, then blue), 10 s each, looping.
fn gif(width: u16, height: u16, frames: usize) -> Vec<u8> {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&width.to_le_bytes());
    b.extend_from_slice(&height.to_le_bytes());
    b.extend_from_slice(&[0xF1, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 0, 0]);
    if frames > 1 {
        b.extend_from_slice(&[0x21, 0xFF, 0x0B]);
        b.extend_from_slice(b"NETSCAPE2.0");
        b.extend_from_slice(&[3, 1, 0, 0, 0]);
    }
    for i in 0..frames {
        b.extend_from_slice(&[0x21, 0xF9, 4, 0, 0xE8, 0x03, 0, 0]);
        b.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        b.extend_from_slice(&[2, 2, if i == 0 { 0x44 } else { 0x4C }, 1, 0]);
    }
    b.push(0x3B);
    b
}

/// RIFF/WEBP whose first chunk is a `VP8X` with the animation flag and a
/// 400×300 canvas; no frames.
fn animated_webp() -> Vec<u8> {
    let mut chunk = vec![0x02, 0, 0, 0];
    chunk.extend_from_slice(&(400u32 - 1).to_le_bytes()[..3]);
    chunk.extend_from_slice(&(300u32 - 1).to_le_bytes()[..3]);
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(4 + 8 + chunk.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WEBPVP8X");
    bytes.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&chunk);
    bytes
}

/// A media answer whose body sends one chunk and then never ends: a
/// fetcher that read it would wait for its timeout.
fn endless(content_type: &'static str) -> Response {
    use futures_util::StreamExt as _;
    let chunk = axum::body::Bytes::from_static(&[0; 1024]);
    let body = futures_util::stream::iter([Ok::<_, std::io::Error>(chunk)])
        .chain(futures_util::stream::pending());
    (
        [(CONTENT_TYPE, content_type)],
        axum::body::Body::from_stream(body),
    )
        .into_response()
}

#[derive(Clone)]
struct Site {
    origin: String,
    seen: Arc<Mutex<Vec<String>>>,
    /// `/changing`'s title; empty answers 500.
    title: Arc<Mutex<String>>,
    /// `/sometimes-slow` answers like `/slow` while set.
    slow: Arc<AtomicBool>,
    /// `/held` answers once the test adds a permit.
    held: Arc<tokio::sync::Semaphore>,
}

async fn handle(State(site): State<Site>, uri: Uri) -> Response {
    let path = uri.path().to_owned();
    site.seen.lock().unwrap().push(uri.to_string());
    match path.as_str() {
        "/page" => (
            [(CONTENT_TYPE, "text/html; charset=utf-8")],
            format!(
                r#"<!doctype html><html><head><title>Fallback</title>
                <meta property="og:title" content="Kaffee &amp; Kuchen">
                <meta property="og:description" content="Alles über <b>Kuchen</b>.">
                <meta property="og:site_name" content="Backstube">
                <meta property="og:image" content="{}/card.png">
                </head><body>…</body></html>"#,
                site.origin
            ),
        )
            .into_response(),
        "/card.png" | "/vi/dQw4w9WgXcQ/hqdefault.jpg" => {
            ([(CONTENT_TYPE, "image/png")], png()).into_response()
        }
        "/artikel" | "/artikel-langsam" | "/artikel-gross" => {
            let images = match path.as_str() {
                "/artikel" => ["/b/1.png", "/b/1.png", "/fehlt.png", "/b/2.png", "/b/3.png"],
                "/artikel-langsam" => ["/b/1.png", "/b/2.png", "/slow", "/b/3.png", "/b/4.png"],
                _ => ["/b/1.png", "/schwer.png", "/schwer.png?2", "/b/2.png", "/b/3.png"],
            };
            let images: String = images
                .iter()
                .map(|image| format!(r#"<meta property="og:image" content="{image}">"#))
                .collect();
            (
                [(CONTENT_TYPE, "text/html; charset=utf-8")],
                format!(
                    r##"<head><meta property="og:title" content="Artikel">{images}
                    <meta name="theme-color" content="#F80">
                    <meta property="article:published_time" content="2026-03-01T23:30:00-05:00">
                    </head><body><script type="application/ld+json">
                    {{"@type": "NewsArticle", "author": [{{"name": "Ada"}}, {{"name": "Ben"}}]}}
                    </script></body>"##
                ),
            )
                .into_response()
        }
        "/b/1.png" | "/b/2.png" | "/b/3.png" | "/b/4.png" => {
            ([(CONTENT_TYPE, "image/png")], png()).into_response()
        }
        "/schwer.png" => {
            let mut bytes = png();
            bytes.resize(3 * 1024 * 1024, 0);
            ([(CONTENT_TYPE, "image/png")], bytes).into_response()
        }
        "/svg-card" => (
            [(CONTENT_TYPE, "text/html")],
            format!(
                r#"<meta property="og:title" content="SVG"><meta property="og:image" content="{}/evil.svg">"#,
                site.origin
            ),
        )
            .into_response(),
        "/evil.svg" => (
            [(CONTENT_TYPE, "image/png")],
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
        )
            .into_response(),
        "/oembed" => (
            [(CONTENT_TYPE, "application/json")],
            json!({ "title": "Never Gonna Give You Up", "author_name": "Rick Astley" })
                .to_string(),
        )
            .into_response(),
        "/to-private" => (StatusCode::FOUND, [(LOCATION, "http://10.0.0.1/")]).into_response(),
        "/to-metadata" => (
            StatusCode::FOUND,
            [(LOCATION, "http://169.254.169.254/latest/meta-data/")],
        )
            .into_response(),
        "/loop" => (StatusCode::FOUND, [(LOCATION, "/loop")]).into_response(),
        "/slow" => {
            tokio::time::sleep(Duration::from_secs(20)).await;
            "late".into_response()
        }
        "/held" => {
            let _ = site.held.acquire().await;
            "late".into_response()
        }
        "/text" => ([(CONTENT_TYPE, "text/plain")], "og:title").into_response(),
        "/foto.png" => ([(CONTENT_TYPE, "image/png")], png()).into_response(),
        "/katze.gif" => ([(CONTENT_TYPE, "image/gif")], gif(640, 360, 2)).into_response(),
        "/still.gif" => ([(CONTENT_TYPE, "image/gif")], gif(320, 200, 1)).into_response(),
        "/animiert.webp" => ([(CONTENT_TYPE, "image/webp")], animated_webp()).into_response(),
        "/gross.gif" => {
            let mut bytes = gif(10, 10, 1);
            bytes.resize(5 * 1024 * 1024 + 1, 0);
            ([(CONTENT_TYPE, "image/gif")], bytes).into_response()
        }
        "/riesig.png" => (
            [(CONTENT_TYPE, "image/png")],
            gelabber_api::image_size::fixtures::png(4097, 10),
        )
            .into_response(),
        "/falsch.gif" => (
            [(CONTENT_TYPE, "image/gif")],
            "<html><script>alert(1)</script></html>",
        )
            .into_response(),
        "/vektor.svg" => (
            [(CONTENT_TYPE, "image/svg+xml")],
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
        )
            .into_response(),
        "/clip.mp4" => endless("video/mp4"),
        "/lied.mp3" => endless("audio/mpeg"),
        "/ton.m4a" => ([(CONTENT_TYPE, "audio/x-m4a")], Vec::<u8>::new()).into_response(),
        "/bild-weiter" => (StatusCode::FOUND, [(LOCATION, "/katze.gif")]).into_response(),
        "/gif-nach-intern" => (
            StatusCode::FOUND,
            [(LOCATION, "http://10.0.0.1/a.gif")],
        )
            .into_response(),
        "/sometimes-slow" => {
            if site.slow.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_secs(20)).await;
            }
            (
                [(CONTENT_TYPE, "text/html")],
                r#"<meta property="og:title" content="Manchmal langsam">"#,
            )
                .into_response()
        }
        "/changing" => {
            let title = site.title.lock().unwrap().clone();
            if title.is_empty() {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            (
                [(CONTENT_TYPE, "text/html")],
                format!(r#"<meta property="og:title" content="{title}">"#),
            )
                .into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The stand-in answers as `site.test` on a local port, which only this
/// policy treats as public, and so do `other.test` and `third.test` on the
/// same address. `evil.test` resolves to a private address.
async fn serve_site() -> (Site, Policy) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let site = Site {
        origin: format!("http://site.test:{}", addr.port()),
        seen: Arc::default(),
        title: Arc::default(),
        slow: Arc::default(),
        held: Arc::new(tokio::sync::Semaphore::new(0)),
    };
    let router = Router::new().fallback(handle).with_state(site.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let mut policy = Policy {
        trusted: vec![addr],
        ..Policy::default()
    };
    for host in ["site.test", "other.test", "third.test"] {
        policy.hosts.insert(host.into(), vec![addr.ip()]);
    }
    policy
        .hosts
        .insert("evil.test".into(), vec!["10.1.2.3".parse().unwrap()]);
    (site, policy)
}

/// A request gives up after 2 s and a message's links after 3 s, instead
/// of 5 s and 8 s: the first slow link times out on its own, a second runs
/// into the end of the budget. The job may spend up to a second before its
/// first request without changing that.
fn quick(policy: Policy) -> Policy {
    Policy {
        request_timeout: Some(Duration::from_secs(2)),
        job_budget: Some(Duration::from_secs(3)),
        ..policy
    }
}

async fn signed_in(pool: PgPool, previews: Option<LinkPreviews>) -> (Client, String) {
    let mut state = common::state(pool);
    state.previews = previews;
    signed_in_with(state).await
}

async fn signed_in_with(state: AppState) -> (Client, String) {
    let mut client = Client::from_state(state);
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = client
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let channel = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (client, channel)
}

async fn post(client: &mut Client, channel: &str, content: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn message(client: &mut Client, channel: &str, id: &str) -> Value {
    let res = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .cloned()
        .expect("message")
}

/// The API's Prometheus text.
async fn metrics(client: &mut Client) -> String {
    let (status, _, bytes) = client.send_raw(Method::GET, "/metrics", None).await;
    assert_eq!(status, StatusCode::OK);
    String::from_utf8(bytes).unwrap()
}

/// The message once its previews are in, or after `limit` without them.
async fn wait_previews(client: &mut Client, channel: &str, id: &str, limit: Duration) -> Value {
    let start = Instant::now();
    loop {
        let message = message(client, channel, id).await;
        if message.get("previews").is_some() || start.elapsed() > limit {
            return message;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until every preview job queued so far has ended
/// ([`LinkPreviews::settled`]). Fails after 15 s.
async fn settled(previews: &LinkPreviews) {
    tokio::time::timeout(Duration::from_secs(15), previews.settled())
        .await
        .expect("preview jobs still running");
}

/// Waits until every URL has a stored result (a card or a refusal).
async fn wait_settled(pool: &PgPool, count: i64) {
    let start = Instant::now();
    loop {
        let done: i64 = sqlx::query_scalar("SELECT count(*) FROM link_previews")
            .fetch_one(pool)
            .await
            .unwrap();
        if done >= count {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "{done}/{count} settled"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// GEL-333: the address behind a link's own text, not one in that text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_behind_its_own_text_gets_a_card(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/page", site.origin);
    let text = format!("- Lies [das https://other.example/ hier]({url})");
    let sent = post(&mut client, &channel, &text).await;
    let id = sent["id"].as_str().unwrap();
    let message = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    let previews = message["previews"].as_array().expect("previews");
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0]["url"], url);
    assert_eq!(previews[0]["title"], "Kaffee & Kuchen");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_gets_a_card_with_an_image_from_the_api(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/page", site.origin);
    let sent = post(&mut client, &channel, &format!("schau: {url} **lecker**")).await;
    assert!(sent.get("previews").is_none(), "sending does not wait");

    let id = sent["id"].as_str().unwrap();
    let message = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    let previews = message["previews"].as_array().expect("previews");
    assert_eq!(previews.len(), 1);
    let card = &previews[0];
    assert_eq!(card["url"], url);
    assert_eq!(card["title"], "Kaffee & Kuchen");
    assert_eq!(card["description"], "Alles über <b>Kuchen</b>.");
    assert_eq!(card["site_name"], "Backstube");
    assert_eq!(card["image"]["width"], 1200);
    assert_eq!(card["image"]["height"], 630);
    for field in [
        "youtube_id",
        "author",
        "published_on",
        "theme_color",
        "more_images",
    ] {
        assert!(card.get(field).is_none(), "{field}: {card}");
    }

    let image = card["image"]["url"].as_str().unwrap();
    assert!(image.starts_with("/api/previews/"), "{image}");
    let (status, headers, bytes) = client.send_raw(Method::GET, image, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, png());

    // A second message with the same link uses the stored card.
    let fetched = site.seen.lock().unwrap().len();
    let again = post(&mut client, &channel, &url).await;
    let again = wait_previews(
        &mut client,
        &channel,
        again["id"].as_str().unwrap(),
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(again["previews"][0]["title"], "Kaffee & Kuchen");
    assert_eq!(site.seen.lock().unwrap().len(), fetched);

    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_previews_total{outcome=\"ok\"} 1",
        "gelabber_link_previews_total{outcome=\"cached\"} 1",
        "gelabber_link_preview_images_total{outcome=\"stored\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// How many images a card has beside its first.
fn more(card: &Value) -> usize {
    card["more_images"].as_array().map_or(0, Vec::len)
}

/// Author, day, colour and several images (GEL-124): the card's first
/// picture stays in `image`, one that cannot be fetched is left out, and the
/// API serves every one it names until the sweep drops the preview.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_article_shows_its_author_day_color_and_images(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) =
        signed_in(pool.clone(), Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/artikel", site.origin);
    let sent = post(&mut client, &channel, &url).await;
    let id = sent["id"].as_str().unwrap();
    let message = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    let card = &message["previews"][0];
    assert_eq!(card["title"], "Artikel", "{message}");
    assert_eq!(card["author"], "Ada, Ben");
    assert_eq!(card["published_on"], "2026-03-01");
    assert_eq!(card["theme_color"], "#ff8800");
    assert_eq!(card["image"]["width"], 1200);
    assert_eq!(more(card), 2, "{card}");

    let mut images = vec![card["image"]["url"].as_str().unwrap().to_owned()];
    for image in card["more_images"].as_array().unwrap() {
        assert_eq!(image["width"], 1200);
        assert_eq!(image["height"], 630);
        images.push(image["url"].as_str().unwrap().to_owned());
    }
    for image in &images {
        let (status, headers, bytes) = client.send_raw(Method::GET, image, None).await;
        assert_eq!(status, StatusCode::OK, "{image}");
        assert_eq!(headers[CONTENT_TYPE], "image/png");
        assert_eq!(bytes, png());
    }

    // Once no message shows the card and it is old, every image goes.
    let res = client
        .send(
            Method::DELETE,
            &format!("/api/messages/{id}/previews"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    sqlx::query("UPDATE link_previews SET fetched_at = fetched_at - interval '8 days'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(gelabber_api::previews::sweep(&pool).await.unwrap(), 1);
    let mut queued: Vec<String> =
        sqlx::query_scalar("SELECT '/api/' || object_key FROM storage_cleanup")
            .fetch_all(&pool)
            .await
            .unwrap();
    queued.sort();
    images.sort();
    assert_eq!(queued, images);
}

/// The images after the first pay with the limits the link already has:
/// the message's time, the bytes of one image, the author's quota. The card
/// keeps what came before the limit.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn further_images_stop_at_the_links_limits(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let mut state = common::state(pool);
    state.previews = Some(LinkPreviews::with_policy(quick(policy)));
    let image = png().len() as u64;
    let heavy = 3 * 1024 * 1024;
    // Enough for the two pages below and one image more.
    state.limits.upload_bytes_per_day = heavy + 4 * image + image / 2;
    let (mut client, channel) = signed_in_with(state).await;
    for (path, images, reason) in [
        // The third image never answers.
        ("/artikel-langsam", 2, "budget"),
        // The second heavy one would pass the bytes of one image.
        ("/artikel-gross", 2, "too_large"),
        ("/artikel", 1, "quota"),
    ] {
        let card = previews_of(&mut client, &channel, &format!("{}{path}", site.origin)).await;
        let card = &card[0];
        assert_eq!(card["title"], "Artikel", "{path}: {card}");
        assert!(card.get("image").is_some(), "{path}: {card}");
        assert_eq!(more(card), images - 1, "{path}: {card}");
        let text = metrics(&mut client).await;
        let line = format!("gelabber_link_preview_images_total{{outcome=\"{reason}\"}} 1");
        assert!(text.contains(&line), "{line}\n{text}");
    }
}

/// An object store that cannot take the image costs the card its image,
/// not its text (#349).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_card_keeps_its_text_when_the_image_cannot_be_stored(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let mut state = common::state(pool);
    state.previews = Some(LinkPreviews::with_policy(policy));
    // Nothing listens on port 1.
    state.store = ObjectStore::from_minio(Some(&MinioConfig {
        endpoint: "http://127.0.0.1:1".into(),
        public_endpoint: "http://127.0.0.1:1".into(),
        access_key: "gelabber".into(),
        secret_key: "gelabber-secret".into(),
        bucket: "gelabber".into(),
        root_credentials: false,
        delivery: gelabber_api::config::AttachmentDelivery::Redirect,
    }))
    .unwrap();
    let (mut client, channel) = signed_in_with(state).await;
    let sent = post(&mut client, &channel, &format!("{}/page", site.origin)).await;
    let message = wait_previews(
        &mut client,
        &channel,
        sent["id"].as_str().unwrap(),
        Duration::from_secs(15),
    )
    .await;
    let card = &message["previews"][0];
    assert_eq!(card["title"], "Kaffee & Kuchen");
    assert_eq!(card["description"], "Alles über <b>Kuchen</b>.");
    assert!(card.get("image").is_none(), "{card}");

    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_previews_total{outcome=\"ok\"} 1",
        "gelabber_link_preview_images_total{outcome=\"store_failed\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// Stored preview images count against the author's daily upload quota:
/// once it is used up, cards come without their image.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn preview_images_are_charged_to_the_authors_upload_quota(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let mut state = common::state(pool.clone());
    state.previews = Some(LinkPreviews::with_policy(policy));
    let image = png().len() as u64;
    state.limits.upload_bytes_per_day = image + image / 2;
    let (mut client, channel) = signed_in_with(state).await;

    let mut cards = Vec::new();
    for query in ["eins", "zwei"] {
        let sent = post(
            &mut client,
            &channel,
            &format!("{}/page?{query}", site.origin),
        )
        .await;
        let message = wait_previews(
            &mut client,
            &channel,
            sent["id"].as_str().unwrap(),
            Duration::from_secs(10),
        )
        .await;
        cards.push(message["previews"][0].clone());
    }
    assert!(cards[0].get("image").is_some(), "{}", cards[0]);
    assert_eq!(cards[1]["title"], "Kaffee & Kuchen");
    assert!(cards[1].get("image").is_none(), "{}", cards[1]);
    let consumed: i64 = sqlx::query_scalar("SELECT consumed FROM upload_daily_usage")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(consumed, image as i64);
    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_preview_images_total{outcome=\"stored\"} 1",
        "gelabber_link_preview_images_total{outcome=\"quota\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// A refetch is a new row: messages keep the card they got, and a failed
/// refetch leaves the last good card for new messages.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn old_messages_keep_their_card_when_the_page_changes(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) =
        signed_in(pool.clone(), Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/changing", site.origin);
    let card_of = async |client: &mut Client, title: &str| {
        *site.title.lock().unwrap() = title.to_owned();
        sqlx::query("UPDATE link_previews SET fetched_at = fetched_at - interval '2 days'")
            .execute(&pool)
            .await
            .unwrap();
        let sent = post(client, &channel, &url).await;
        let id = sent["id"].as_str().unwrap().to_owned();
        let message = wait_previews(client, &channel, &id, Duration::from_secs(10)).await;
        (id, message["previews"][0]["title"].clone())
    };
    let (first, title) = card_of(&mut client, "Eins").await;
    assert_eq!(title, "Eins");
    let (second, title) = card_of(&mut client, "Zwei").await;
    assert_eq!(title, "Zwei");
    let (_, title) = card_of(&mut client, "").await;
    assert_eq!(title, "Zwei", "a failed refetch keeps the last card");

    assert_eq!(
        message(&mut client, &channel, &first).await["previews"][0]["title"],
        "Eins"
    );
    assert_eq!(
        message(&mut client, &channel, &second).await["previews"][0]["title"],
        "Zwei"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn youtube_links_use_oembed_and_the_thumbnail(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy)
        .with_youtube(&format!("{}/oembed", site.origin), &site.origin);
    let (mut client, channel) = signed_in(pool, Some(previews)).await;
    let sent = post(&mut client, &channel, &format!("https://youtu.be/{VIDEO}")).await;
    let message = wait_previews(
        &mut client,
        &channel,
        sent["id"].as_str().unwrap(),
        Duration::from_secs(10),
    )
    .await;
    let card = &message["previews"][0];
    assert_eq!(card["youtube_id"], VIDEO);
    assert_eq!(card["title"], "Never Gonna Give You Up");
    assert_eq!(card["description"], "Rick Astley");
    assert_eq!(card["site_name"], "YouTube");
    assert!(card["image"]["url"].as_str().is_some());
    let seen = site.seen.lock().unwrap().clone();
    assert!(
        seen.iter()
            .any(|s| s.starts_with("/oembed?format=json&url=")),
        "{seen:?}"
    );
}

/// One message with `url`, its previews once they are in.
async fn previews_of(client: &mut Client, channel: &str, url: &str) -> Value {
    let sent = post(client, channel, url).await;
    let id = sent["id"].as_str().unwrap().to_owned();
    wait_previews(client, channel, &id, Duration::from_secs(10)).await["previews"].clone()
}

/// A link straight at a picture (GEL-159) shows the picture alone, a copy
/// served by the API, without text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_direct_picture_link_is_stored_and_served_by_the_api(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/foto.png", site.origin);
    let previews = previews_of(&mut client, &channel, &url).await;
    let list = previews.as_array().expect("previews");
    assert_eq!(list.len(), 1, "{previews}");
    let picture = &list[0];
    let image = picture["image"]["url"].as_str().expect("image").to_owned();
    assert!(image.starts_with("/api/previews/"), "{image}");
    assert_eq!(
        *picture,
        json!({
            "url": url,
            "kind": "image",
            "image": {"url": image, "width": 1200, "height": 630}
        })
    );

    let (status, headers, bytes) = client.send_raw(Method::GET, &image, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(bytes, png());
    let seen = site.seen.lock().unwrap().clone();
    assert_eq!(seen, ["/foto.png"], "fetched once, nothing else");

    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_previews_total{outcome=\"ok\"} 1",
        "gelabber_link_preview_images_total{outcome=\"stored\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// GIFs are stored whole, frames and all, and served as GIF; a picture
/// with more than one frame says so.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_gif_link_is_stored_whole_and_marked_animated(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let o = &site.origin;

    let katze = previews_of(&mut client, &channel, &format!("{o}/katze.gif")).await;
    let picture = &katze[0];
    assert_eq!(picture["kind"], "image", "{katze}");
    assert_eq!(picture["image"]["width"], 640);
    assert_eq!(picture["image"]["height"], 360);
    assert_eq!(picture["image"]["animated"], true);
    let (status, headers, bytes) = client
        .send_raw(Method::GET, picture["image"]["url"].as_str().unwrap(), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/gif");
    assert_eq!(bytes, gif(640, 360, 2));

    let still = previews_of(&mut client, &channel, &format!("{o}/still.gif")).await;
    assert_eq!(still[0]["kind"], "image", "{still}");
    assert_eq!(still[0]["image"]["width"], 320);
    assert_eq!(still[0]["image"]["height"], 200);
    assert!(still[0]["image"].get("animated").is_none(), "{still}");

    let webp = previews_of(&mut client, &channel, &format!("{o}/animiert.webp")).await;
    assert_eq!(webp[0]["kind"], "image", "{webp}");
    assert_eq!(webp[0]["image"]["width"], 400);
    assert_eq!(webp[0]["image"]["height"], 300);
    assert_eq!(webp[0]["image"]["animated"], true);
    let (status, headers, _) = client
        .send_raw(Method::GET, webp[0]["image"]["url"].as_str().unwrap(), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[CONTENT_TYPE], "image/webp");
}

/// The preview belongs to the address in the message, not to where it led.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picture_link_behind_a_redirect_keeps_the_messages_address(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/bild-weiter", site.origin);
    let previews = previews_of(&mut client, &channel, &url).await;
    assert_eq!(previews.as_array().map(Vec::len), Some(1), "{previews}");
    assert_eq!(previews[0]["url"], url);
    assert_eq!(previews[0]["kind"], "image");
    assert_eq!(previews[0]["image"]["width"], 640);
    assert_eq!(previews[0]["image"]["height"], 360);
}

/// Pictures over the card images' limits, and anything whose bytes are no
/// picture, stay plain links: nothing is stored or served.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picture_over_the_limits_keeps_the_plain_link(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let mut ids = Vec::new();
    for path in ["/gross.gif", "/riesig.png", "/falsch.gif", "/vektor.svg"] {
        let sent = post(&mut client, &channel, &format!("{}{path}", site.origin)).await;
        ids.push(sent["id"].as_str().unwrap().to_owned());
    }
    settled(&previews).await;
    for id in &ids {
        assert!(
            message_has_no_previews(&mut client, &channel, id).await,
            "{id}"
        );
    }
    for query in [
        "SELECT count(*) FROM link_previews WHERE status = 'ok'",
        "SELECT count(*) FROM link_previews WHERE image_key IS NOT NULL",
    ] {
        let count: i64 = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "{query}");
    }
    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_previews_total{outcome=\"too_large\"} 1",
        "gelabber_link_previews_total{outcome=\"dimensions\"} 1",
        "gelabber_link_previews_total{outcome=\"not_an_image\"} 1",
        "gelabber_link_previews_total{outcome=\"content_type\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// A picture that cannot be paid for from the author's upload quota is no
/// preview: it has nothing else to show.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picture_link_without_quota_keeps_the_plain_link(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let mut state = common::state(pool.clone());
    state.previews = Some(previews.clone());
    state.limits.upload_bytes_per_day = png().len() as u64 - 1;
    let (mut client, channel) = signed_in_with(state).await;
    let sent = post(&mut client, &channel, &format!("{}/foto.png", site.origin)).await;
    settled(&previews).await;
    assert!(message_has_no_previews(&mut client, &channel, sent["id"].as_str().unwrap()).await);
    let status: String = sqlx::query_scalar("SELECT status FROM link_previews")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "failed");
    let text = metrics(&mut client).await;
    let line = "gelabber_link_preview_images_total{outcome=\"quota\"} 1";
    assert!(text.contains(line), "{line}\n{text}");
}

/// The SSRF guard holds for picture links: a redirect to an internal
/// address is refused like a page's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_redirect_from_a_picture_link_to_an_internal_address_is_refused(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let sent = post(
        &mut client,
        &channel,
        &format!("{}/gif-nach-intern", site.origin),
    )
    .await;
    settled(&previews).await;
    assert!(message_has_no_previews(&mut client, &channel, sent["id"].as_str().unwrap()).await);
    let status: String = sqlx::query_scalar("SELECT status FROM link_previews")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "failed");
    let text = metrics(&mut client).await;
    let line = "gelabber_link_previews_total{outcome=\"refused\"} 1";
    assert!(text.contains(line), "{line}\n{text}");
}

/// A link straight at a video or audio file gets a card with its kind and
/// file name; the file is neither downloaded nor stored, so an endless
/// body does not hold up the worker (the requests here give up after 2 s).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_video_or_audio_link_stores_only_its_kind_and_name(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) =
        signed_in(pool.clone(), Some(LinkPreviews::with_policy(quick(policy)))).await;
    for (path, kind, title) in [
        ("/clip.mp4", "video", "clip.mp4"),
        ("/lied.mp3", "audio", "lied.mp3"),
        ("/ton.m4a", "audio", "ton.m4a"),
    ] {
        let url = format!("{}{path}", site.origin);
        let previews = previews_of(&mut client, &channel, &url).await;
        assert_eq!(
            previews,
            json!([{ "url": url, "kind": kind, "title": title }]),
            "{path}"
        );
    }
    for query in [
        "SELECT count(*) FROM link_previews WHERE image_key IS NOT NULL",
        "SELECT count(*) FROM upload_daily_usage",
    ] {
        let count: i64 = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "{query}");
    }
    let text = metrics(&mut client).await;
    let ok = "gelabber_link_previews_total{outcome=\"ok\"} 3";
    assert!(
        text.contains(ok),
        "{ok}
{text}"
    );
    assert!(!text.contains("outcome=\"timeout\""), "{text}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn internal_targets_and_redirects_to_them_are_refused(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) =
        signed_in(pool.clone(), Some(LinkPreviews::with_policy(policy))).await;
    let o = &site.origin;
    let targets = [
        "http://127.0.0.1/".to_owned(),
        "http://10.0.0.1/".to_owned(),
        "http://169.254.169.254/latest/meta-data/".to_owned(),
        "http://[::1]/".to_owned(),
        "http://evil.test/".to_owned(),
        "http://localhost/".to_owned(),
        format!("{o}/to-private"),
        format!("{o}/to-metadata"),
        format!("{o}/loop"),
        format!("{o}/text"),
        format!("{o}/svg-card"),
    ];
    let mut ids = Vec::new();
    for chunk in targets.chunks(3) {
        let sent = post(&mut client, &channel, &chunk.join(" ")).await;
        ids.push(sent["id"].as_str().unwrap().to_owned());
    }
    wait_settled(&pool, targets.len() as i64).await;
    // Only the SVG page has something to show, and its "image" is refused.
    let ok: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT url, image_key FROM link_previews WHERE status = 'ok'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(ok, [(format!("{o}/svg-card"), None)]);
    // A redirect loop ends after three hops.
    let seen = site.seen.lock().unwrap().clone();
    assert_eq!(seen.iter().filter(|s| *s == "/loop").count(), 4, "{seen:?}");

    // Every link counts once, under the reason it got no card.
    let text = metrics(&mut client).await;
    for line in [
        "gelabber_link_previews_total{outcome=\"refused\"} 8",
        "gelabber_link_previews_total{outcome=\"redirects\"} 1",
        "gelabber_link_previews_total{outcome=\"content_type\"} 1",
        "gelabber_link_previews_total{outcome=\"ok\"} 1",
        "gelabber_link_preview_images_total{outcome=\"not_an_image\"} 1",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
}

/// The page answers only when the test lets it, so a message that waited
/// for it would never be sent: the post's answer comes while the fetch is
/// still open, with nothing stored yet.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_slow_page_does_not_hold_up_sending(pool: PgPool) {
    let (site, policy) = serve_site().await;
    // No timeout ends the fetch while the test looks: only the page does.
    let policy = Policy {
        request_timeout: Some(Duration::from_secs(600)),
        job_budget: Some(Duration::from_secs(600)),
        ..policy
    };
    let (mut client, channel) =
        signed_in(pool.clone(), Some(LinkPreviews::with_policy(policy))).await;
    let sent = tokio::time::timeout(
        Duration::from_secs(10),
        post(&mut client, &channel, &format!("{}/held", site.origin)),
    )
    .await
    .expect("sending does not wait for the page");
    assert!(sent.get("previews").is_none(), "{sent}");
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM link_previews")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0, "the fetch is still open");
    site.held.add_permits(1);
    wait_settled(&pool, 1).await;
    let status: String = sqlx::query_scalar("SELECT status FROM link_previews")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "failed");
}

/// Only the host that timed out is skipped afterwards: not other names on
/// its address (a CDN), and not links that were merely left when the
/// message's budget ran out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_timeout_holds_up_only_its_own_host(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(quick(policy));
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let port = site.origin.rsplit(':').next().unwrap();
    let on = |host: &str, path: &str| format!("http://{host}:{port}{path}");
    // The first link times out on its own, the second runs into the end of
    // the budget, the third is never tried.
    post(
        &mut client,
        &channel,
        &format!(
            "{} {} {}",
            on("site.test", "/slow"),
            on("other.test", "/slow"),
            on("third.test", "/text")
        ),
    )
    .await;
    wait_settled(&pool, 1).await;
    // The message's budget ran out on the second link.
    let spent = "gelabber_link_previews_total{outcome=\"budget\"} 1";
    tokio::time::timeout(Duration::from_secs(15), async {
        while !metrics(&mut client).await.contains(spent) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the message's budget is spent");

    let card = async |client: &mut Client, url: String| {
        let sent = post(client, &channel, &url).await;
        let id = sent["id"].as_str().unwrap().to_owned();
        wait_previews(client, &channel, &id, Duration::from_secs(10)).await["previews"].clone()
    };
    assert_eq!(
        card(&mut client, on("other.test", "/page")).await[0]["title"],
        "Kaffee & Kuchen"
    );
    assert_eq!(
        card(&mut client, on("third.test", "/page")).await[0]["title"],
        "Kaffee & Kuchen"
    );
    let seen = site.seen.lock().unwrap().len();
    let held = post(&mut client, &channel, &on("site.test", "/page")).await;
    settled(&previews).await;
    assert!(
        message_has_no_previews(&mut client, &channel, held["id"].as_str().unwrap()).await,
        "site.test is in backoff"
    );
    assert_eq!(
        site.seen.lock().unwrap().len(),
        seen,
        "site.test was not asked"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_author_removes_previews_and_edits_keep_them_off(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let url = format!("{}/page", site.origin);
    let sent = post(&mut client, &channel, &url).await;
    let id = sent["id"].as_str().unwrap();
    let message = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    assert!(message.get("previews").is_some());

    // An edit that drops the link drops its card at once.
    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "kein Link mehr" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body.get("previews").is_none(), "{}", res.body);

    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": url })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    let message = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    assert!(message.get("previews").is_some());

    let res = client
        .send(
            Method::DELETE,
            &format!("/api/messages/{id}/previews"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(message_has_no_previews(&mut client, &channel, id).await);

    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": format!("{url} nochmal") })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    settled(&previews).await;
    assert!(message_has_no_previews(&mut client, &channel, id).await);
}

/// An edit keeps the cards of the links it did not change: they are not
/// fetched again, so a site that is slow today cannot take them away.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_keeps_the_cards_of_unchanged_links(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let links = format!("{0}/sometimes-slow {0}/page", site.origin);
    let sent = post(&mut client, &channel, &links).await;
    let id = sent["id"].as_str().unwrap();
    let before = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    assert_eq!(before["previews"].as_array().unwrap().len(), 2, "{before}");

    site.slow.store(true, Ordering::SeqCst);
    sqlx::query("UPDATE link_previews SET fetched_at = fetched_at - interval '2 days'")
        .execute(&pool)
        .await
        .unwrap();
    let asked = |site: &Site| {
        site.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|uri| uri.contains("sometimes-slow"))
            .count()
    };
    assert_eq!(asked(&site), 1);
    // A new link last: its stored refusal shows the edit's job ran.
    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": format!("{links} {}/text Tippfehler", site.origin) })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    settled(&previews).await;
    let fetched: i64 =
        sqlx::query_scalar("SELECT count(*) FROM link_previews WHERE url LIKE '%/text'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(fetched, 1, "the new link was fetched");

    let after = message(&mut client, &channel, id).await;
    assert_eq!(after["previews"], before["previews"], "{after}");
    assert_eq!(asked(&site), 1, "the unchanged link was not fetched again");
}

/// GEL-112: the card of a link in `||…||` says so, and an edit that opens
/// the link opens its card.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_card_of_a_hidden_link_is_a_spoiler(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut client, channel) = signed_in(pool, Some(LinkPreviews::with_policy(policy))).await;
    let url = format!("{}/page", site.origin);
    let sent = post(&mut client, &channel, &format!("Ende: ||{url}||")).await;
    let id = sent["id"].as_str().unwrap();
    let hidden = wait_previews(&mut client, &channel, id, Duration::from_secs(10)).await;
    assert_eq!(hidden["previews"][0]["url"], url, "{hidden}");
    assert_eq!(hidden["previews"][0]["spoiler"], true, "{hidden}");

    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": format!("Ende: {url}") })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let open = message(&mut client, &channel, id).await;
    assert_eq!(open["previews"][0]["url"], url, "{open}");
    assert!(open["previews"][0].get("spoiler").is_none(), "{open}");
}

/// Links to the instance the message was sent to get no card and no
/// request back: the clients draw an invite of their own instance as a join
/// card instead (GEL-310). Another site in the same message still gets one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn links_to_the_own_instance_get_no_preview(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut client, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let own = site.origin.trim_start_matches("http://").to_owned();
    let invite = format!("{}/invite/abc123", site.origin);
    let other = format!("{}/page", site.origin.replace("site.test", "other.test"));
    let res = client
        .send_with(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": format!("komm rein: {invite} und {other}") })),
            |b| {
                b.headers_mut()
                    .unwrap()
                    .insert(axum::http::header::HOST, own.parse().unwrap());
            },
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    settled(&previews).await;

    let message = message(&mut client, &channel, res.body["id"].as_str().unwrap()).await;
    let cards = message["previews"].as_array().expect("previews");
    assert_eq!(cards.len(), 1, "{message}");
    assert_eq!(cards[0]["url"], other);
    let stored: Vec<String> = sqlx::query_scalar("SELECT url FROM link_previews")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(stored, [other]);
    assert!(
        !site
            .seen
            .lock()
            .unwrap()
            .iter()
            .any(|uri| uri.contains("/invite/")),
        "no request back to the own instance"
    );
}

async fn message_has_no_previews(client: &mut Client, channel: &str, id: &str) -> bool {
    message(client, channel, id).await.get("previews").is_none()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn strangers_cannot_remove_previews(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let (mut ada, channel) = signed_in(pool.clone(), Some(LinkPreviews::with_policy(policy))).await;
    let sent = post(&mut ada, &channel, &format!("{}/page", site.origin)).await;
    let id = sent["id"].as_str().unwrap();

    let mut bob = Client::new(pool);
    bob.bootstrap().await;
    let res = bob
        .register("bob@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let res = bob
        .send(
            Method::DELETE,
            &format!("/api/messages/{id}/previews"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "not a member");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn with_previews_off_links_stay_plain(pool: PgPool) {
    let (site, _) = serve_site().await;
    let (mut client, channel) = signed_in(pool.clone(), None).await;
    let url = format!("{}/page", site.origin);
    let sent = post(&mut client, &channel, &url).await;
    // A short window on purpose: with previews off there is no worker
    // whose end could be awaited, so a fetch that must not happen gets
    // 300 ms to show.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let message = message(&mut client, &channel, sent["id"].as_str().unwrap()).await;
    assert_eq!(message["content"], url);
    assert!(message.get("previews").is_none());
    assert!(site.seen.lock().unwrap().is_empty());
}

/// GEL-329: without `embed_links` a member's links stay plain; the owner's
/// same link still gets its card.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_embed_links_a_members_links_stay_plain(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let (mut ada, channel) = signed_in(pool.clone(), Some(previews.clone())).await;
    let servers = ada.send(Method::GET, "/api/servers", None).await;
    let server = servers.body[0]["id"].as_str().unwrap().to_owned();
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let mut state = common::state(pool);
    state.previews = Some(previews.clone());
    let mut bob = Client::from_state(state);
    bob.bootstrap().await;
    let res = bob
        .register("bob@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(
                json!({ "member_permissions": ["view_channels", "send_messages", "read_history"] }),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let url = format!("{}/page", site.origin);
    let plain = post(&mut bob, &channel, &url).await;
    settled(&previews).await;
    assert!(
        message_has_no_previews(&mut bob, &channel, plain["id"].as_str().unwrap()).await,
        "no card for a member without embed_links"
    );
    assert!(site.seen.lock().unwrap().is_empty(), "nothing fetched");

    let carded = post(&mut ada, &channel, &url).await;
    let carded = wait_previews(
        &mut ada,
        &channel,
        carded["id"].as_str().unwrap(),
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(carded["previews"][0]["url"], url, "{carded}");
}

/// GEL-884: when a message's stored cards cannot be read, its preview job
/// leaves them alone instead of replacing them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cards_stay_when_reading_them_fails(pool: PgPool) {
    let (site, policy) = serve_site().await;
    let previews = LinkPreviews::with_policy(policy);
    let mut state = common::state(pool.clone());
    state.previews = Some(previews.clone());
    let (mut client, channel) = signed_in_with(state.clone()).await;
    let link = format!("{}/page", site.origin);
    let sent = post(&mut client, &channel, &link).await;
    settled(&previews).await;
    let cards = async || -> Vec<Uuid> {
        sqlx::query_scalar("SELECT preview_id FROM message_previews")
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    let before = cards().await;
    assert_eq!(before.len(), 1);

    // Old enough to be fetched again, and without the address that the query
    // for the stored cards reads.
    sqlx::raw_sql(
        "ALTER TABLE link_previews ALTER COLUMN url DROP NOT NULL; \
         UPDATE link_previews SET url = NULL, fetched_at = fetched_at - interval '2 days'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (author, server): (Uuid, Uuid) = sqlx::query_as(
        "SELECT m.author_id, c.server_id FROM messages m JOIN channels c ON c.id = m.channel_id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    previews::enqueue(
        &state,
        author,
        previews::Job {
            message_id: sent["id"].as_str().unwrap().parse().unwrap(),
            channel_id: channel.parse().unwrap(),
            server_id: server,
            urls: vec![link.parse().unwrap()],
            own_host: None,
        },
    );
    settled(&previews).await;
    assert_eq!(cards().await, before);
}

#[test]
fn previews_are_on_by_default_and_off_by_switch() {
    let config = |off: Option<&str>| {
        gelabber_api::Config::from_source(|key| match key {
            "DATABASE_URL" => Some("postgres://u:p@db.example.org:5432/x".into()),
            "REDIS_URL" => Some("redis://cache.example.org:6379".into()),
            "TURN_URLS" => Some(
                "turn:turn.example.org:3478?transport=udp,turns:[2001:db8::1]:5349,\
                 turn://turn2.example.org:3478"
                    .into(),
            ),
            "API_LINK_PREVIEW_DENY_HOSTS" => Some(" Intranet.Example.org ,".into()),
            "API_LINK_PREVIEWS" => off.map(str::to_owned),
            _ => None,
        })
        .unwrap()
    };
    let on = config(None).previews.expect("on by default");
    assert_eq!(
        on.deny_hosts,
        [
            "db.example.org",
            "cache.example.org",
            "turn.example.org",
            "2001:db8::1",
            "turn2.example.org",
            "intranet.example.org"
        ]
    );
    assert!(config(Some("false")).previews.is_none());
}
