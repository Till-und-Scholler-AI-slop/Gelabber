//! Profile card customisation: bio, pronouns, status text, colors, avatar
//! decoration, name style and an uploaded banner on `PATCH /api/me`, and who
//! may read someone else's card on `GET /api/users/{id}`.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, Ws};
use gelabber_api::AppState;

/// A 64×64 PNG header (signature + IHDR): enough for the API's size check.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
/// A 64×64 lossy WebP header (`VP8 ` key frame).
const WEBP: &[u8] = b"RIFF\x16\0\0\0WEBPVP8 \x0a\0\0\0\x10\x02\x00\x9d\x01\x2a\x40\x00\x40\x00";

async fn signed_in(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn patch_me(client: &mut Client, body: Value) -> common::Response {
    client.send(Method::PATCH, "/api/me", Some(body)).await
}

#[sqlx::test(migrations = "./migrations")]
async fn card_fields_are_saved_normalised_and_cleared(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    let me = ada.send(Method::GET, "/api/me", None).await;
    for field in [
        "bio",
        "pronouns",
        "status_text",
        "accent_color",
        "banner_color",
        "banner_url",
        "avatar_decoration",
        "profile_effect",
        "card_frame",
        "name_font",
        "name_color",
    ] {
        assert_eq!(me.body[field], Value::Null, "{field} starts unset");
    }
    assert_eq!(me.body["card_tinted"], false, "{}", me.body);

    let res = patch_me(
        &mut ada,
        json!({
            "bio": "  Mathematikerin.\r\nSchreibt Programme. ",
            "pronouns": " sie/ihr ",
            "status_text": "Rechnet gerade",
            "accent_color": "#FF8800",
            "banner_color": "#1a2B3c",
            "avatar_decoration": "rainbow",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["bio"], "Mathematikerin.\nSchreibt Programme.");
    assert_eq!(res.body["pronouns"], "sie/ihr");
    assert_eq!(res.body["status_text"], "Rechnet gerade");
    assert_eq!(res.body["accent_color"], "#ff8800");
    assert_eq!(res.body["banner_color"], "#1a2b3c");
    assert_eq!(res.body["avatar_decoration"], "rainbow");
    assert_eq!(res.body["name"], "Ada", "untouched fields stay");

    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(
        me.body["accent_color"], "#ff8800",
        "the session reads it too"
    );

    // A partial patch leaves the rest alone; empty strings clear.
    let res = patch_me(&mut ada, json!({ "status_text": "", "accent_color": "" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["status_text"], Value::Null);
    assert_eq!(res.body["accent_color"], Value::Null);
    assert_eq!(res.body["pronouns"], "sie/ihr");
    assert_eq!(res.body["avatar_decoration"], "rainbow");

    let res = patch_me(&mut ada, json!({ "avatar_decoration": "" })).await;
    assert_eq!(res.body["avatar_decoration"], Value::Null);
}

/// GEL-87: "Über mich" holds 300 characters, its formatting marks counted.
#[sqlx::test(migrations = "./migrations")]
async fn a_bio_holds_300_characters(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    let full = format!("**{}**", "ä".repeat(296));
    let res = patch_me(&mut ada, json!({ "bio": full })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["bio"], full.as_str());

    let res = patch_me(&mut ada, json!({ "bio": format!("{full}x") })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["bio"], "too_long");
}

#[sqlx::test(migrations = "./migrations")]
async fn invalid_card_fields_are_rejected_as_a_whole(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    let res = patch_me(
        &mut ada,
        json!({
            "bio": "x".repeat(301),
            "pronouns": "x".repeat(41),
            "status_text": "zwei\nZeilen",
            "accent_color": "orange",
            "banner_color": "#abc",
            "avatar_decoration": "crown",
            "name_font": "Italic",
            "name_color": "none",
            "banner_url": "https://cdn.example/banner.png",
            "name": "Ada L",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let fields = &res.body["fields"];
    assert_eq!(fields["bio"], "too_long");
    assert_eq!(fields["pronouns"], "too_long");
    assert_eq!(fields["status_text"], "invalid");
    assert_eq!(fields["accent_color"], "invalid");
    assert_eq!(fields["banner_color"], "invalid");
    assert_eq!(fields["avatar_decoration"], "invalid");
    assert_eq!(fields["name_font"], "invalid");
    assert_eq!(fields["name_color"], "invalid");
    assert_eq!(fields["banner_url"], "invalid", "banners are never links");

    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["name"], "Ada", "nothing of a rejected patch lands");
}

#[sqlx::test(migrations = "./migrations")]
async fn banner_upload_replace_and_remove(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    let (status, avatar) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{avatar}");
    let avatar_url = avatar["avatar_url"].as_str().unwrap().to_owned();

    let (status, first) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    let first_url = first["banner_url"].as_str().unwrap().to_owned();
    assert!(first_url.starts_with(&format!("/api/banners/{}/", ada.user_id())));
    assert_eq!(first["avatar_url"], avatar_url.as_str(), "avatar untouched");

    let (status, headers, bytes) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, PNG);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");

    // The profile form echoes the current banner: no change, no delete.
    let res = patch_me(&mut ada, json!({ "banner_url": first_url, "bio": "Hi" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (status, _, _) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, second) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/webp", WEBP.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{second}");
    let second_url = second["banner_url"].as_str().unwrap().to_owned();
    assert_ne!(second_url, first_url);
    let (status, _, _) = ada.send_raw(Method::GET, &first_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "replaced banner is deleted");
    let (status, _, _) = ada.send_raw(Method::GET, &avatar_url, None).await;
    assert_eq!(status, StatusCode::OK, "a banner never deletes the avatar");

    // A stale tab echoing the earlier banner is refused.
    let res = patch_me(&mut ada, json!({ "banner_url": first_url })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["banner_url"], "stale");
    // So is pointing the banner at the avatar object.
    let res = patch_me(&mut ada, json!({ "banner_url": avatar_url })).await;
    assert_eq!(res.body["fields"]["banner_url"], "invalid");

    let res = patch_me(&mut ada, json!({ "banner_url": "" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["banner_url"], Value::Null);
    let (status, _, _) = ada.send_raw(Method::GET, &second_url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "removed banner is deleted");
    let (status, _, _) = ada.send_raw(Method::GET, &avatar_url, None).await;
    assert_eq!(status, StatusCode::OK);
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0, "nothing left for the cleanup worker");
}

#[sqlx::test(migrations = "./migrations")]
async fn banner_upload_refuses_non_images_and_oversize(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let (status, _) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/banner",
            "image/png",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec(),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/banner",
            "image/png",
            [PNG, &vec![0; 1024 * 1024]].concat(),
        )
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    // Larger than an avatar may be, within the banner limit.
    let (status, body) = ada
        .send_bytes(
            Method::PUT,
            "/api/me/banner",
            "image/png",
            [PNG, &vec![0; 700 * 1024]].concat(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let mut anonymous = Client::from_state(state);
    let url = body["banner_url"].as_str().unwrap();
    let (status, _, _) = anonymous.send_raw(Method::GET, url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "./migrations")]
async fn cards_are_visible_to_server_members_and_dm_peers_only(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_in(&state, "cara@example.com", "Cara").await;
    let ada_id = ada.user_id().to_owned();
    let bob_id = bob.user_id().to_owned();
    let ada_card = format!("/api/users/{ada_id}");

    let res = patch_me(
        &mut ada,
        json!({ "bio": "Hallo", "pronouns": "sie/ihr", "status_text": "Da",
                "accent_color": "#00aa88", "avatar_decoration": "glow" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let own = ada.send(Method::GET, &ada_card, None).await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.body);
    assert_eq!(own.body["bio"], "Hallo");

    // Strangers see nothing, same as for an unknown or malformed id.
    let res = bob.send(Method::GET, &ada_card, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = bob
        .send(
            Method::GET,
            "/api/users/00000000-0000-0000-0000-000000000001",
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = bob.send(Method::GET, "/api/users/nope", None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // A shared server makes the card visible, without the e-mail address.
    let server = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    let server_id = server.body["id"].as_str().unwrap().to_owned();
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let card = bob.send(Method::GET, &ada_card, None).await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    assert_eq!(card.body["id"], ada_id.as_str());
    assert_eq!(card.body["name"], "Ada");
    assert_eq!(card.body["bio"], "Hallo");
    assert_eq!(card.body["pronouns"], "sie/ihr");
    assert_eq!(card.body["accent_color"], "#00aa88");
    assert!(card.body.get("email").is_none(), "{}", card.body);

    // The member list carries the short parts of the card.
    let detail = bob
        .send(Method::GET, &format!("/api/servers/{server_id}"), None)
        .await;
    let row = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["user_id"] == ada_id.as_str())
        .unwrap()
        .clone();
    assert_eq!(row["status_text"], "Da");
    assert_eq!(row["accent_color"], "#00aa88");
    assert_eq!(row["avatar_decoration"], "glow");
    assert!(row.get("bio").is_none(), "the bio loads with the card only");

    // Cara has no server with Ada; a DM with Bob does not reveal Ada.
    cara.befriend(&bob_id.to_string()).await;
    let res = cara
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": bob_id })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = cara.send(Method::GET, &ada_card, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = cara
        .send(Method::GET, &format!("/api/users/{bob_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "a DM peer's card is visible");

    // Leaving the only shared server hides the card again.
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/leave"),
            None,
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let res = bob.send(Method::GET, &ada_card, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

/// Decompression bombs: a file under the byte limit may declare a huge
/// canvas. The API refuses anything beyond what the web client produces,
/// and does not serve such an object even if it is already stored.
#[sqlx::test(migrations = "./migrations")]
async fn uploads_beyond_the_client_pixel_size_are_refused(pool: PgPool) {
    use gelabber_api::image_size::fixtures;

    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let refused = [
        ("/api/me/banner", "image/png", fixtures::png(15000, 15000)),
        ("/api/me/banner", "image/png", fixtures::png(961, 320)),
        ("/api/me/banner", "image/webp", fixtures::webp(960, 321)),
        ("/api/me/banner", "image/jpeg", fixtures::jpeg(16000, 16000)),
        ("/api/me/avatar", "image/png", fixtures::png(257, 256)),
        ("/api/me/avatar", "image/webp", fixtures::webp(960, 320)),
        ("/api/me/avatar", "image/jpeg", fixtures::jpeg(256, 0)),
    ];
    for (path, content_type, bytes) in refused {
        let (status, body) = ada.send_bytes(Method::PUT, path, content_type, bytes).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path} {body}");
    }
    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(me.body["avatar_url"], Value::Null);
    assert_eq!(me.body["banner_url"], Value::Null);
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0, "refused before anything was stored");

    for (path, content_type, bytes) in [
        ("/api/me/banner", "image/jpeg", fixtures::jpeg(960, 320)),
        ("/api/me/banner", "image/webp", fixtures::webp(480, 160)),
        ("/api/me/avatar", "image/jpeg", fixtures::jpeg(256, 256)),
    ] {
        let (status, body) = ada.send_bytes(Method::PUT, path, content_type, bytes).await;
        assert_eq!(status, StatusCode::OK, "{path} {body}");
    }

    // Stored before the check existed (or by another write path).
    let id = ada.user_id().to_owned();
    let file = uuid::Uuid::new_v4();
    state
        .store
        .put(
            &format!("avatars/{id}/{file}"),
            "image/png",
            fixtures::png(15000, 15000),
        )
        .await
        .unwrap();
    let (status, _, _) = ada
        .send_raw(Method::GET, &format!("/api/avatars/{id}/{file}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A banner appears only on the profile card, so its bytes follow the
/// card's visibility; avatars stay readable for every signed-in account.
#[sqlx::test(migrations = "./migrations")]
async fn banner_downloads_follow_card_visibility(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let (_, me) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/webp", WEBP.to_vec())
        .await;
    let banner = me["banner_url"].as_str().unwrap().to_owned();
    let (_, me) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    let avatar = me["avatar_url"].as_str().unwrap().to_owned();

    let (status, _, _) = ada.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::OK, "own banner");
    let (status, _, _) = bob.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a stranger's banner");
    let (status, _, _) = bob.send_raw(Method::GET, &avatar, None).await;
    assert_eq!(status, StatusCode::OK, "avatars are not gated");

    bob.befriend(ada.user_id()).await;
    let res = bob
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": ada.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let (status, _, bytes) = bob.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::OK, "a DM peer sees the card");
    assert_eq!(bytes, WEBP);
}

/// One `PATCH /api/me` clearing both uploads deletes both objects.
#[sqlx::test(migrations = "./migrations")]
async fn clearing_avatar_and_banner_together_deletes_both(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let (_, me) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    let avatar = me["avatar_url"].as_str().unwrap().to_owned();
    let (_, me) = ada
        .send_bytes(Method::PUT, "/api/me/banner", "image/webp", WEBP.to_vec())
        .await;
    let banner = me["banner_url"].as_str().unwrap().to_owned();

    let res = patch_me(&mut ada, json!({ "avatar_url": "", "banner_url": "" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["avatar_url"], Value::Null);
    assert_eq!(res.body["banner_url"], Value::Null);
    for url in [&avatar, &banner] {
        let (status, _, _) = ada.send_raw(Method::GET, url, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{url} deleted");
    }
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0);
}

async fn server_with(owner: &mut Client, member: &mut Client) -> String {
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    let invite = owner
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
    server
}

async fn watch(addr: std::net::SocketAddr, client: &Client, server: &str) -> Ws {
    let mut ws = ws::connect(addr, client).await;
    ws::send(&mut ws, json!({ "op": "s", "s": server })).await;
    ws::until(&mut ws, |f| f["op"] == "ok").await;
    ws
}

/// A profile change (GEL-278) reaches every server the person is in as one
/// `{"k": "m", "profile": …, "nickname": …, "server_avatar_url": …}`, with
/// their nickname (GEL-91) and picture (GEL-94) in that server, and every DM peer as `pf`; a stranger hears neither.
#[sqlx::test(migrations = "./migrations")]
async fn profile_changes_reach_servers_and_dm_peers(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_in(&state, "cara@example.com", "Cara").await;
    let mut dan = signed_in(&state, "dan@example.com", "Dan").await;
    let mut eve = signed_in(&state, "eve@example.com", "Eve").await;
    let mut finn = signed_in(&state, "finn@example.com", "Finn").await;
    let ada_id = ada.user_id().to_owned();
    // Ada owns one server with Bob and is a member of Cara's; Dan shares a
    // DM with her; Eve and Finn share only a server of their own.
    let own = server_with(&mut ada, &mut bob).await;
    let joined = server_with(&mut cara, &mut ada).await;
    let other = server_with(&mut eve, &mut finn).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{joined}/members/me"),
            Some(json!({ "nickname": "Ada bei Cara" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (status, shown) = ada
        .send_bytes(
            Method::PUT,
            &format!("/api/servers/{joined}/members/me/avatar"),
            "image/png",
            PNG.to_vec(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    ada.befriend(dan.user_id()).await;
    let res = dan
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let mut bob_ws = watch(addr, &bob, &own).await;
    let mut cara_ws = watch(addr, &cara, &joined).await;
    let mut eve_ws = watch(addr, &eve, &other).await;
    let mut dan_ws = ws::connect(addr, &dan).await;
    ws::registered(&mut dan_ws).await;

    let res = patch_me(
        &mut ada,
        json!({ "name": "Ada L.", "username": "ada_l", "status_text": "Im Urlaub",
                "status_emoji": "🌴", "accent_color": "#3366ff", "avatar_decoration": "rainbow",
                "bio": "nicht im Event", "name_font": "bold", "name_color": "teal" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let profile = json!({
        "user_id": ada_id, "name": "Ada L.", "username": "ada_l", "avatar_url": null,
        "status_text": "Im Urlaub", "status_emoji": "🌴", "accent_color": "#3366ff",
        "avatar_decoration": "rainbow", "name_font": "bold", "name_color": "teal",
        "tag": null,
    });
    for (ws, server, nickname, avatar) in [
        (&mut bob_ws, &own, Value::Null, &Value::Null),
        (
            &mut cara_ws,
            &joined,
            json!("Ada bei Cara"),
            &shown["avatar_url"],
        ),
    ] {
        let frame = ws::until(ws, |f| f["op"] == "e" && f.get("c").is_none()).await;
        assert_eq!(frame["t"], "e", "{frame}");
        assert_eq!(frame["s"], server.as_str(), "{frame}");
        assert_eq!(frame["i"], ada_id.as_str(), "{frame}");
        assert_eq!(
            frame["d"],
            json!({ "k": "m", "profile": profile, "nickname": nickname, "server_avatar_url": avatar }),
            "{frame}"
        );
        let sid = server.parse().unwrap();
        assert_eq!(
            ws::server_deltas(&state, ws, sid).await,
            Vec::<Value>::new()
        );
    }
    let frame = ws::until(&mut dan_ws, |f| f["op"] == "pf").await;
    assert_eq!(frame, json!({ "op": "pf", "p": profile }));

    // An avatar upload goes the same way.
    let (status, avatar) = ada
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{avatar}");
    let frame = ws::until(&mut dan_ws, |f| f["op"] == "pf").await;
    assert_eq!(frame["p"]["avatar_url"], avatar["avatar_url"], "{frame}");

    // Eve's own server and her own sockets heard nothing of Ada.
    let sid = other.parse().unwrap();
    assert_eq!(
        ws::server_deltas(&state, &mut eve_ws, sid).await,
        Vec::<Value>::new()
    );
    let res = eve
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (_, before) = ws::until_skipping(&mut eve_ws, |f| f["op"] == "lc").await;
    assert!(before.iter().all(|f| f["op"] != "pf"), "{before:?}");
}

/// GEL-82: a font and a colour from fixed lists for one's name, set and
/// cleared on `PATCH /api/me`.
#[sqlx::test(migrations = "./migrations")]
async fn a_name_style_is_set_and_cleared(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;

    let res = patch_me(
        &mut ada,
        json!({ "name_font": "italic", "name_color": "teal" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name_font"], "italic");
    assert_eq!(res.body["name_color"], "teal");
    for font in ["bold", "light"] {
        let res = patch_me(&mut ada, json!({ "name_font": font })).await;
        assert_eq!(res.body["name_font"], font, "{}", res.body);
        assert_eq!(res.body["name_color"], "teal", "absent keeps it");
    }

    for (field, raw) in [
        ("name_font", "regular"),
        ("name_font", "800"),
        ("name_color", "#3366ff"),
        ("name_color", "Teal"),
        ("name_color", "none"),
    ] {
        let res = patch_me(&mut ada, json!({ field: raw })).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{raw}: {}",
            res.body
        );
        assert_eq!(res.body["fields"][field], "invalid", "{raw}");
    }
    let me = ada.send(Method::GET, "/api/me", None).await;
    assert_eq!(
        (&me.body["name_font"], &me.body["name_color"]),
        (&json!("light"), &json!("teal"))
    );

    let res = patch_me(&mut ada, json!({ "name_font": "", "name_color": "" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["name_font"], &res.body["name_color"]),
        (&Value::Null, &Value::Null)
    );
}

/// GEL-335: an effect, a frame and the tint of one's card, from fixed lists
/// and each on its own.
#[sqlx::test(migrations = "./migrations")]
async fn a_card_effect_frame_and_tint_are_set_and_cleared(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    server_with(&mut bob, &mut ada).await;
    let ada_id = ada.user_id().to_owned();
    let drawn = |value: &Value| {
        (
            value["profile_effect"].clone(),
            value["card_frame"].clone(),
            value["card_tinted"].clone(),
        )
    };

    for (effect, frame) in [
        ("shimmer", "line"),
        ("stars", "double"),
        ("confetti", "gradient"),
    ] {
        let res = patch_me(
            &mut ada,
            json!({ "profile_effect": effect, "card_frame": frame, "card_tinted": true }),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let expected = (json!(effect), json!(frame), json!(true));
        assert_eq!(drawn(&res.body), expected);
        let card = bob
            .send(Method::GET, &format!("/api/users/{ada_id}"), None)
            .await;
        assert_eq!(drawn(&card.body), expected, "to others: {}", card.body);
    }

    for (field, raw) in [
        ("profile_effect", "snow"),
        ("profile_effect", "Stars"),
        ("card_frame", "stars"),
        ("card_frame", "../x"),
    ] {
        let res = patch_me(&mut ada, json!({ field: raw })).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{raw}: {}",
            res.body
        );
        assert_eq!(res.body["fields"][field], "invalid", "{raw}");
    }

    let res = patch_me(&mut ada, json!({ "profile_effect": "" })).await;
    assert_eq!(
        drawn(&res.body),
        (Value::Null, json!("gradient"), json!(true)),
        "the others stay"
    );
    let res = patch_me(&mut ada, json!({ "card_frame": "", "card_tinted": false })).await;
    assert_eq!(drawn(&res.body), (Value::Null, Value::Null, json!(false)));
}

/// GEL-335: the avatar frame and its colour ride wherever the clients draw
/// it: the friends list, the DM list and a group's members, where someone
/// who may not read the whole card gets the frame without its colour.
#[sqlx::test(migrations = "./migrations")]
async fn others_see_the_avatar_frame_wherever_it_is_drawn(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let mut cara = signed_in(&state, "cara@example.com", "Cara").await;
    let ada_id = ada.user_id().to_owned();
    let res = patch_me(
        &mut ada,
        json!({ "avatar_decoration": "glow", "accent_color": "#3366ff" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    bob.befriend(&ada_id).await;
    bob.befriend(cara.user_id()).await;
    let frame = |value: &Value| {
        (
            value["avatar_decoration"].clone(),
            value["accent_color"].clone(),
        )
    };
    let whole = (json!("glow"), json!("#3366ff"));

    let friends = bob.send(Method::GET, "/api/friends", None).await;
    let friend = friends.body["friends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|friend| friend["user"]["id"] == ada_id.as_str())
        .unwrap();
    assert_eq!(frame(friend), whole, "friend: {friend}");
    let opened = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert_eq!(frame(&opened.body["peer"]), whole, "{}", opened.body);

    let knows = |builder: &mut axum::http::request::Builder| {
        builder
            .headers_mut()
            .unwrap()
            .insert("x-gelabber-knows", "groups".parse().unwrap());
    };
    let group = bob
        .send_with(
            Method::POST,
            "/api/dms/groups",
            Some(json!({ "user_ids": [ada_id, cara.user_id()] })),
            knows,
        )
        .await;
    assert_eq!(group.status, StatusCode::CREATED, "{}", group.body);
    let path = format!("/api/dms/{}", group.body["id"].as_str().unwrap());
    let ada_in = |group: &Value| {
        let members = group["members"].as_array().unwrap();
        members
            .iter()
            .find(|member| member["id"] == ada_id.as_str())
            .unwrap()
            .clone()
    };
    assert_eq!(frame(&ada_in(&group.body)), whole);

    let res = ada
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "card_friends_only": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let to_cara = cara.send_with(Method::GET, &path, None, knows).await;
    assert_eq!(
        frame(&ada_in(&to_cara.body)),
        (json!("glow"), Value::Null),
        "no friend of Ada's: {}",
        to_cara.body
    );
    let to_bob = bob.send_with(Method::GET, &path, None, knows).await;
    assert_eq!(frame(&ada_in(&to_bob.body)), whole, "{}", to_bob.body);
}

/// GEL-82: the name style rides wherever others read the name it styles:
/// the card, the member list, the friends list, the DM list and a group's
/// members.
#[sqlx::test(migrations = "./migrations")]
async fn others_see_the_name_style_wherever_the_name_is_styled(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let cara = signed_in(&state, "cara@example.com", "Cara").await;
    let ada_id = ada.user_id().to_owned();
    let res = patch_me(
        &mut ada,
        json!({ "name_font": "bold", "name_color": "fuchsia" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let style = |value: &Value| (value["name_font"].clone(), value["name_color"].clone());
    let expected = (json!("bold"), json!("fuchsia"));

    let server = server_with(&mut bob, &mut ada).await;
    let card = bob
        .send(Method::GET, &format!("/api/users/{ada_id}"), None)
        .await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    assert_eq!(style(&card.body), expected, "card: {}", card.body);
    let detail = bob
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    let row = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["user_id"] == ada_id.as_str())
        .unwrap();
    assert_eq!(style(row), expected, "member row: {row}");

    bob.befriend(&ada_id).await;
    bob.befriend(cara.user_id()).await;
    let friends = bob.send(Method::GET, "/api/friends", None).await;
    let friend = friends.body["friends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|friend| friend["user"]["id"] == ada_id.as_str())
        .unwrap();
    assert_eq!(style(&friend["user"]), expected, "friend: {friend}");

    let opened = bob
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": ada_id })))
        .await;
    assert!(opened.status.is_success(), "{}", opened.body);
    assert_eq!(
        style(&opened.body["peer"]),
        expected,
        "opened: {}",
        opened.body
    );
    let dms = bob.send(Method::GET, "/api/dms", None).await;
    let peer = &dms
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|dm| dm["peer"]["id"] == ada_id.as_str())
        .unwrap()["peer"];
    assert_eq!(style(peer), expected, "DM list: {peer}");

    let group = bob
        .send_with(
            Method::POST,
            "/api/dms/groups",
            Some(json!({ "user_ids": [ada_id, cara.user_id()] })),
            |builder| {
                builder
                    .headers_mut()
                    .unwrap()
                    .insert("x-gelabber-knows", "groups".parse().unwrap());
            },
        )
        .await;
    assert_eq!(group.status, StatusCode::CREATED, "{}", group.body);
    let member = group.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["id"] == ada_id.as_str())
        .unwrap();
    assert_eq!(style(member), expected, "group member: {member}");
    let unstyled = group.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["id"] == cara.user_id())
        .unwrap();
    assert_eq!(style(unstyled), (Value::Null, Value::Null), "{unstyled}");
}
