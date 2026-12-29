//! Server icons and banners: uploaded by `manage_server`, served by the API,
//! replaced, removed and deleted with their server.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use gelabber_api::AppState;

/// A 64×64 PNG header (signature + IHDR): enough for the API's size check.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
/// A 64×64 lossy WebP header (`VP8 ` key frame).
const WEBP: &[u8] = b"RIFF\x16\0\0\0WEBPVP8 \x0a\0\0\0\x10\x02\x00\x9d\x01\x2a\x40\x00\x40\x00";
/// A 512×512 PNG header: twice the accepted edge.
const BIG_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\0\0\0\x02\0\x08\x06\0\0\0\0\0\0\0";

/// A 960×320 PNG header, the size the clients send a banner in.
const BANNER: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x03\xc0\0\0\x01\x40\x08\x06\0\0\0\0\0\0\0";
/// A 1200×400 PNG header: the right shape, too large.
const BIG_BANNER: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x04\xb0\0\0\x01\x90\x08\x06\0\0\0\0\0\0\0";

async fn signed_in(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn create_server(client: &mut Client) -> String {
    let res = client
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["icon_url"], Value::Null);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn put_icon(client: &mut Client, server: &str, bytes: &[u8]) -> (StatusCode, Value) {
    client
        .send_bytes(
            Method::PUT,
            &format!("/api/servers/{server}/icon"),
            "image/png",
            bytes.to_vec(),
        )
        .await
}

async fn put_banner(client: &mut Client, server: &str, bytes: &[u8]) -> (StatusCode, Value) {
    client
        .send_bytes(
            Method::PUT,
            &format!("/api/servers/{server}/banner"),
            "image/png",
            bytes.to_vec(),
        )
        .await
}

async fn join(owner: &mut Client, member: &mut Client, server: &str) {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let code = res.body["code"].as_str().unwrap().to_owned();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

fn key_of(url: &str) -> String {
    format!(
        "server-icons/{}",
        url.strip_prefix("/api/server-icons/").unwrap()
    )
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn upload_serves_replaces_and_removes(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let server = create_server(&mut ada).await;

    let (status, first) = put_icon(&mut ada, &server, PNG).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_url = first["icon_url"].as_str().unwrap().to_owned();
    assert!(first_url.starts_with(&format!("/api/server-icons/{server}/")));
    assert_eq!(first["role"], "owner");

    let (status, headers, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");

    // The list and the detail carry it.
    let res = ada.send(Method::GET, "/api/servers", None).await;
    assert_eq!(res.body[0]["icon_url"], first_url.as_str());
    let res = ada
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.body["icon_url"], first_url.as_str());

    let (status, second) = put_icon(&mut ada, &server, WEBP).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second_url = second["icon_url"].as_str().unwrap().to_owned();
    assert_ne!(second_url, first_url);
    let (status, _, _) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "replaced icon is deleted");

    let res = ada
        .send(Method::DELETE, &format!("/api/servers/{server}/icon"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["icon_url"], Value::Null);
    let (status, _, _) = ada.send_raw(Method::GET, &second_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "removed icon is deleted");
    assert!(state.store.head(&key_of(&second_url)).await.is_err());
}

/// GEL-123: without a session the picture comes through an invite, by an
/// address that names neither server nor file, until the link ends.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_invite_shows_the_picture_without_a_session_while_it_works(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let server = create_server(&mut ada).await;
    let (status, icon) = put_icon(&mut ada, &server, PNG).await;
    assert_eq!(status, StatusCode::OK, "{icon}");
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = res.body["code"].as_str().unwrap().to_owned();

    let mut visitor = Client::from_state(state);
    let res = visitor
        .send(Method::GET, &format!("/api/invites/{code}/public"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let picture = res.body["server"]["icon_url"].as_str().unwrap().to_owned();
    assert!(!picture.contains(&server), "{picture}");
    let (status, headers, bytes) = visitor.send_raw(Method::GET, &picture, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["cache-control"], "no-store");
    let (status, _, _) = visitor
        .send_raw(Method::GET, icon["icon_url"].as_str().unwrap(), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let res = ada
        .send(Method::DELETE, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let (status, _, _) = visitor.send_raw(Method::GET, &picture, None).await;
    assert_eq!(status, StatusCode::GONE);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn needs_manage_server_and_a_small_raster_image(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada).await;

    let (status, _) = put_icon(&mut bob, &server, PNG).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a stranger sees no server");

    join(&mut ada, &mut bob, &server).await;
    let (status, _) = put_icon(&mut bob, &server, PNG).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let res = bob
        .send(Method::DELETE, &format!("/api/servers/{server}/icon"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    let (status, _) = put_icon(&mut ada, &server, b"<svg/>").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = put_icon(&mut ada, &server, BIG_PNG).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = put_icon(&mut ada, &server, &[PNG, &vec![0; 512 * 1024]].concat()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    // Granted the flag, a member may set it; every signed-in account,
    // member or not, may load it (invite previews).
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({ "member_permissions": ["view_channels", "manage_server", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (status, body) = put_icon(&mut bob, &server, PNG).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let url = body["icon_url"].as_str().unwrap().to_owned();
    let mut cleo = signed_in(&state, "cleo@example.com", "Cleo").await;
    let (status, _, _) = cleo.send_raw(Method::GET, &url, None).await;
    assert_eq!(status, StatusCode::OK);
    let mut anonymous = Client::from_state(state);
    let (status, _, _) = anonymous.send_raw(Method::GET, &url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_the_server_deletes_its_icon_and_banner(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let server = create_server(&mut ada).await;
    let (_, body) = put_icon(&mut ada, &server, PNG).await;
    let key = key_of(body["icon_url"].as_str().unwrap());
    let (_, body) = put_banner(&mut ada, &server, BANNER).await;
    let banner = body["banner_url"].as_str().unwrap();
    let banner = banner.strip_prefix("/api/").unwrap().to_owned();
    for key in [&key, &banner] {
        assert!(state.store.head(key).await.is_ok(), "{key}");
    }

    let res = ada
        .send(Method::DELETE, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for key in [&key, &banner] {
        assert!(state.store.head(key).await.is_err(), "{key}");
    }
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "nothing left for the worker");
}

/// Setting and removing the icon each reach a member's socket as one
/// `{"k": "a"}` (GEL-278).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn icon_changes_reach_members(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada).await;
    join(&mut ada, &mut bob, &server).await;
    let sid = server.parse().unwrap();
    let mut ws = common::ws::connect(addr, &bob).await;
    common::ws::send(&mut ws, json!({ "op": "s", "s": server })).await;
    common::ws::until(&mut ws, |f| f["op"] == "ok").await;

    let (status, body) = put_icon(&mut ada, &server, PNG).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        common::ws::server_deltas(&state, &mut ws, sid).await,
        vec![json!({ "k": "a" })]
    );
    let res = ada
        .send(Method::DELETE, &format!("/api/servers/{server}/icon"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        common::ws::server_deltas(&state, &mut ws, sid).await,
        vec![json!({ "k": "a" })]
    );
}

/// Setting, replacing and removing the icon write their entries to the
/// server's audit log (GEL-140); a refused upload and removing an icon the
/// server does not have write none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn icon_changes_are_logged(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada).await;
    join(&mut ada, &mut bob, &server).await;
    let icon = format!("/api/servers/{server}/icon");

    let (status, body) = put_icon(&mut bob, &server, PNG).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let res = ada.send(Method::DELETE, &icon, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for bytes in [PNG, WEBP] {
        let (status, body) = put_icon(&mut ada, &server, bytes).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let res = ada.send(Method::DELETE, &icon, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let log = crate::server_audit::entries(&mut ada, &server, "server").await;
    let actions: Vec<&str> = log.iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(
        actions,
        ["server.icon_remove", "server.icon", "server.icon"]
    );
    assert!(log.iter().all(|e| e["actor"]["name"] == "Ada"));
}

/// GEL-130: the banner follows the icon's rules, in a file of its own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_banner_is_served_replaced_removed_and_logged(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let server = create_server(&mut ada).await;
    let (status, icon) = put_icon(&mut ada, &server, PNG).await;
    assert_eq!(status, StatusCode::OK, "{icon}");
    assert_eq!(icon["banner_url"], Value::Null);
    let icon_url = icon["icon_url"].as_str().unwrap();

    let (status, first) = put_banner(&mut ada, &server, BANNER).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_url = first["banner_url"].as_str().unwrap().to_owned();
    assert!(first_url.starts_with(&format!("/api/server-banners/{server}/")));
    assert_eq!(first["icon_url"], icon_url);
    let (status, headers, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, BANNER);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let list = ada.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body[0]["banner_url"], first_url.as_str());

    let (status, second) = put_banner(&mut ada, &server, WEBP).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second_url = second["banner_url"].as_str().unwrap().to_owned();
    assert_ne!(second_url, first_url);
    let (status, _, _) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "replaced banner is deleted");

    let banner = format!("/api/servers/{server}/banner");
    let res = ada.send(Method::DELETE, &banner, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["banner_url"], Value::Null);
    assert_eq!(res.body["icon_url"], icon_url, "the icon stays");
    let (status, _, _) = ada.send_raw(Method::GET, &second_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "removed banner is deleted");
    let (status, _, _) = ada.send_raw(Method::GET, icon_url, None).await;
    assert_eq!(status, StatusCode::OK);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0, "nothing left for the worker");

    let log = crate::server_audit::entries(&mut ada, &server, "server").await;
    let actions: Vec<&str> = log.iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(
        actions,
        [
            "server.banner_remove",
            "server.banner",
            "server.banner",
            "server.icon"
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_banner_needs_manage_server_and_a_picture_of_its_size(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada).await;
    let (status, _) = put_banner(&mut bob, &server, BANNER).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a stranger sees no server");
    join(&mut ada, &mut bob, &server).await;
    let (status, _) = put_banner(&mut bob, &server, BANNER).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let banner = format!("/api/servers/{server}/banner");
    let res = bob.send(Method::DELETE, &banner, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    for (bytes, refused) in [
        (b"<svg/>".to_vec(), StatusCode::BAD_REQUEST),
        (b"GIF89a\x01\0\x01\0".to_vec(), StatusCode::BAD_REQUEST),
        (BIG_BANNER.to_vec(), StatusCode::BAD_REQUEST),
        (
            [BANNER, &vec![0; 1024 * 1024]].concat(),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        let (status, body) = put_banner(&mut ada, &server, &bytes).await;
        assert_eq!(status, refused, "{body}");
    }
}

/// GEL-130: like the picture, without a session only through an invite that
/// works.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_invite_shows_banner_and_description(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada).await;
    let (status, set) = put_banner(&mut ada, &server, BANNER).await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let own = set["banner_url"].as_str().unwrap();
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({ "description": "Jeden Freitag ein Film." })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = res.body["code"].as_str().unwrap().to_owned();

    let res = bob
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["server"]["banner_url"], own);
    assert_eq!(res.body["server"]["description"], "Jeden Freitag ein Film.");
    let (status, _, _) = bob.send_raw(Method::GET, own, None).await;
    assert_eq!(status, StatusCode::OK, "before joining");

    let mut visitor = Client::from_state(state);
    let res = visitor
        .send(Method::GET, &format!("/api/invites/{code}/public"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["server"]["description"], "Jeden Freitag ein Film.");
    let banner = res.body["server"]["banner_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!banner.contains(&server), "{banner}");
    let (status, headers, bytes) = visitor.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, BANNER);
    assert_eq!(headers["cache-control"], "no-store");
    let (status, _, _) = visitor.send_raw(Method::GET, own, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let res = ada
        .send(Method::DELETE, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let (status, _, _) = visitor.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::GONE);
}
