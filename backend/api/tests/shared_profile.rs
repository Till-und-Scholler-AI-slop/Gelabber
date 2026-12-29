//! A profile card only friends read whole (`card_friends_only`), and what a
//! profile says the viewer shares with the person (GEL-102): since when they
//! are friends, mutual servers and mutual friends.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws;

const HIDDEN: [&str; 9] = [
    "bio",
    "pronouns",
    "status_text",
    "status_emoji",
    "accent_color",
    "banner_color",
    "banner_url",
    "profile_effect",
    "card_frame",
];

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.com", name.to_lowercase());
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn server_of(owner: &mut Client, name: &str, members: &mut [&mut Client]) -> String {
    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    for member in members {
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
    }
    server
}

async fn fill_card(client: &mut Client) -> String {
    let card = json!({
        "bio": "Über mich", "pronouns": "sie/ihr", "status_text": "Im Urlaub",
        "status_emoji": "🌴", "accent_color": "#3366ff", "banner_color": "#112233",
        "avatar_decoration": "rainbow", "name_font": "light", "name_color": "coral",
        "profile_effect": "stars", "card_frame": "double", "card_tinted": true,
    });
    let res = client.send(Method::PATCH, "/api/me", Some(card)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut png = Vec::new();
    image::RgbImage::from_pixel(8, 4, image::Rgb([20, 40, 200]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let (status, me) = client
        .send_bytes(Method::PUT, "/api/me/banner", "image/png", png)
        .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    me["banner_url"].as_str().unwrap().to_owned()
}

async fn friends_only(client: &mut Client, on: bool) {
    let res = client
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "card_friends_only": on })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["card_friends_only"], on, "{}", res.body);
}

async fn profile(client: &mut Client, user: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/users/{user}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn member_row(client: &mut Client, server: &str, user: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let members = res.body["members"].as_array().unwrap();
    members
        .iter()
        .find(|m| m["user_id"] == user)
        .unwrap()
        .clone()
}

async fn open_dm(client: &mut Client, user: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/dms", Some(json!({ "user_id": user })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    res.body["peer"].clone()
}

async fn dm_peer(client: &mut Client, user: &str) -> Value {
    let res = client.send(Method::GET, "/api/dms", None).await;
    let dms = res.body.as_array().unwrap();
    dms.iter().find(|dm| dm["peer"]["id"] == user).unwrap()["peer"].clone()
}

fn names(list: &Value) -> Vec<&str> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_friends_only_card_reaches_friends_alone(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut cara = person(&state, "Cara").await;
    let server = server_of(&mut ada, "Club", &mut [&mut bob, &mut cara]).await;
    let ada_id = ada.user_id().to_owned();
    cara.befriend(&ada_id).await;
    let banner = fill_card(&mut ada).await;

    let whole = profile(&mut bob, &ada_id).await;
    assert_eq!(whole["bio"], "Über mich", "off by default: {whole}");
    assert_eq!(whole["banner_url"], banner.as_str(), "{whole}");

    friends_only(&mut ada, true).await;
    let reduced = profile(&mut bob, &ada_id).await;
    for field in HIDDEN {
        assert_eq!(reduced[field], Value::Null, "{field}: {reduced}");
    }
    assert_eq!(whole["card_tinted"], true, "{whole}");
    assert_eq!(reduced["card_tinted"], false, "{reduced}");
    for field in [
        "name",
        "username",
        "avatar_url",
        "avatar_decoration",
        "name_font",
        "name_color",
        "created_at",
        "can_message",
        "can_friend",
    ] {
        assert_eq!(reduced[field], whole[field], "{field}: {reduced}");
    }
    let row = member_row(&mut bob, &server, &ada_id).await;
    for field in ["status_text", "status_emoji", "accent_color"] {
        assert_eq!(row[field], Value::Null, "{field}: {row}");
    }
    assert_eq!(row["avatar_decoration"], "rainbow", "{row}");
    for peer in [
        open_dm(&mut bob, &ada_id).await,
        dm_peer(&mut bob, &ada_id).await,
    ] {
        assert_eq!(peer["name"], "Ada", "{peer}");
        assert!(peer.get("status_text").is_none(), "{peer}");
        assert_eq!(peer["status_emoji"], Value::Null, "{peer}");
        assert_eq!(peer["avatar_decoration"], "rainbow", "{peer}");
        assert_eq!(peer["accent_color"], Value::Null, "{peer}");
    }
    let (status, _, _) = bob.send_raw(Method::GET, &banner, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the banner is the card's");

    for reader in [&mut cara, &mut ada] {
        let card = profile(reader, &ada_id).await;
        for field in HIDDEN {
            assert_eq!(card[field], whole[field], "{field}: {card}");
        }
        let row = member_row(reader, &server, &ada_id).await;
        assert_eq!(row["status_text"], "Im Urlaub", "{row}");
        let (status, _, _) = reader.send_raw(Method::GET, &banner, None).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(
        open_dm(&mut cara, &ada_id).await["status_text"],
        "Im Urlaub"
    );

    let res = bob
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({ "user_id": ada_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let path = format!("/api/friends/requests/{}/accept", bob.user_id());
    let res = ada.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(profile(&mut bob, &ada_id).await["bio"], "Über mich");
    let peer = dm_peer(&mut bob, &ada_id).await;
    assert_eq!(peer["status_text"], "Im Urlaub", "{peer}");
    assert_eq!(peer["accent_color"], "#3366ff", "{peer}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_friends_only_card_changes_at_once_on_open_sockets(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let server = server_of(&mut ada, "Club", &mut [&mut bob]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    fill_card(&mut ada).await;
    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::send(&mut bob_ws, json!({ "op": "s", "s": server })).await;
    ws::until(&mut bob_ws, |f| f["op"] == "ok").await;
    let member_event = |f: &Value| f["op"] == "e" && f["d"]["k"] == "m";
    let about_ada = {
        let ada_id = ada_id.clone();
        move |f: &Value| f["op"] == "pf" && f["p"]["user_id"] == ada_id.as_str()
    };

    friends_only(&mut ada, true).await;
    let event = ws::until(&mut bob_ws, member_event).await;
    let shown = &event["d"]["profile"];
    assert_eq!(shown["name"], "Ada", "{event}");
    assert_eq!(shown["avatar_decoration"], "rainbow", "{event}");
    for field in ["status_text", "status_emoji", "accent_color"] {
        assert_eq!(shown[field], Value::Null, "{field}: {event}");
    }

    bob.befriend(&ada_id).await;
    let res = ada
        .send(Method::DELETE, &format!("/api/friends/{bob_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let pf = ws::until(&mut bob_ws, &about_ada).await;
    assert_eq!(pf["p"]["status_text"], Value::Null, "ended: {pf}");
    assert_eq!(pf["p"]["accent_color"], Value::Null, "ended: {pf}");

    let res = bob
        .send(
            Method::POST,
            "/api/friends/requests",
            Some(json!({ "user_id": ada_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let path = format!("/api/friends/requests/{bob_id}/accept");
    let res = ada.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let pf = ws::until(&mut bob_ws, &about_ada).await;
    assert_eq!(pf["p"]["status_text"], "Im Urlaub", "begun: {pf}");

    let path = format!("/api/users/me/blocks/{ada_id}");
    let res = bob.send(Method::PUT, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let pf = ws::until(&mut bob_ws, &about_ada).await;
    assert_eq!(pf["p"]["status_text"], Value::Null, "blocked: {pf}");

    let res = ada
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "name": "Ada L.", "status_text": "Zurück" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let event = ws::until(&mut bob_ws, member_event).await;
    assert_eq!(event["d"]["profile"]["name"], "Ada L.", "{event}");
    assert_eq!(event["d"]["profile"]["status_text"], Value::Null, "{event}");

    friends_only(&mut ada, false).await;
    let event = ws::until(&mut bob_ws, member_event).await;
    assert_eq!(event["d"]["profile"]["status_text"], "Zurück", "{event}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn replayed_events_keep_a_friends_only_card_back(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let server = server_of(&mut ada, "Club", &mut [&mut bob]).await;
    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::send(&mut bob_ws, json!({ "op": "s", "s": server })).await;
    let at = ws::until(&mut bob_ws, |f| f["op"] == "ok").await;
    drop(bob_ws);

    fill_card(&mut ada).await;
    friends_only(&mut ada, true).await;

    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::send(
        &mut bob_ws,
        json!({ "op": "s", "s": server, "n": at["n"], "ep": at["ep"] }),
    )
    .await;
    let (_, replayed) = ws::until_skipping(&mut bob_ws, |f| f["op"] == "ok").await;
    let profiles: Vec<&Value> = replayed
        .iter()
        .filter(|f| f["d"]["k"] == "m")
        .map(|f| &f["d"]["profile"])
        .collect();
    assert!(profiles.len() >= 2, "{replayed:?}");
    for shown in profiles {
        assert_eq!(shown["status_text"], Value::Null, "{replayed:?}");
        assert_eq!(shown["accent_color"], Value::Null, "{replayed:?}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_profile_shows_what_the_two_share_and_nothing_else(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut cara = person(&state, "Cara").await;
    let mut dan = person(&state, "Dan").await;
    let club = server_of(&mut ada, "club", &mut [&mut bob, &mut cara]).await;
    server_of(&mut bob, "Atelier", &mut [&mut ada]).await;
    server_of(&mut ada, "Nur Ada", &mut [&mut dan]).await;
    server_of(&mut bob, "Nur Bob", &mut []).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    cara.befriend(&ada_id).await;
    cara.befriend(&bob_id).await;
    dan.befriend(&ada_id).await;

    let seen = profile(&mut bob, &ada_id).await;
    assert_eq!(seen["friends_since"], Value::Null, "{seen}");
    assert_eq!(names(&seen["mutual_servers"]), ["Atelier", "club"]);
    assert_eq!(seen["mutual_servers"]["more"], 0, "{seen}");
    assert_eq!(seen["mutual_servers"]["items"][1]["id"], club.as_str());
    assert_eq!(names(&seen["mutual_friends"]), ["Cara"], "{seen}");
    assert_eq!(
        seen["mutual_friends"]["items"][0]["id"],
        cara.user_id(),
        "{seen}"
    );

    bob.befriend(&ada_id).await;
    let listed = bob.send(Method::GET, "/api/friends", None).await;
    let since = listed.body["friends"]
        .as_array()
        .unwrap()
        .iter()
        .find(|friend| friend["user"]["id"] == ada_id.as_str())
        .unwrap()["since"]
        .clone();
    let seen = profile(&mut bob, &ada_id).await;
    assert_eq!(seen["friends_since"], since, "{seen}");

    assert_eq!(
        names(&profile(&mut cara, &ada_id).await["mutual_friends"]),
        ["Bob"]
    );
    let own = profile(&mut ada, &ada_id).await;
    assert_eq!(own["friends_since"], Value::Null, "{own}");
    for list in ["mutual_servers", "mutual_friends"] {
        assert_eq!(own[list], json!({ "items": [], "more": 0 }), "{own}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reduced_card_names_nothing_shared(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let cara = person(&state, "Cara").await;
    server_of(&mut ada, "Club", &mut [&mut bob]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    cara.befriend(&ada_id).await;
    cara.befriend(&bob_id).await;
    let nothing = json!({ "items": [], "more": 0 });

    friends_only(&mut ada, true).await;
    let seen = profile(&mut bob, &ada_id).await;
    assert_eq!(seen["mutual_servers"], nothing, "{seen}");
    assert_eq!(seen["mutual_friends"], nothing, "{seen}");
    friends_only(&mut ada, false).await;

    let path = format!("/api/users/me/blocks/{bob_id}");
    let res = ada.send(Method::PUT, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let seen = profile(&mut bob, &ada_id).await;
    assert_eq!(seen["mutual_servers"], nothing, "{seen}");
    assert_eq!(seen["mutual_friends"], nothing, "{seen}");
    let seen = profile(&mut ada, &bob_id).await;
    assert_eq!(names(&seen["mutual_servers"]), ["Club"], "{seen}");
    assert_eq!(names(&seen["mutual_friends"]), ["Cara"], "{seen}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn mutual_friends_leave_out_the_blocked_and_the_gone(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let cara = person(&state, "Cara").await;
    server_of(&mut ada, "Club", &mut [&mut bob]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    let cara_id = cara.user_id().to_owned();
    cara.befriend(&ada_id).await;
    cara.befriend(&bob_id).await;
    assert_eq!(
        names(&profile(&mut bob, &ada_id).await["mutual_friends"]),
        ["Cara"]
    );

    for (blocker, blocked) in [
        (&cara_id, &ada_id),
        (&ada_id, &cara_id),
        (&cara_id, &bob_id),
        (&bob_id, &cara_id),
    ] {
        sqlx::query("INSERT INTO user_blocks (blocker_id, blocked_id) VALUES ($1::uuid, $2::uuid)")
            .bind(blocker)
            .bind(blocked)
            .execute(&state.db)
            .await
            .unwrap();
        let seen = profile(&mut bob, &ada_id).await;
        assert_eq!(seen["mutual_friends"]["items"], json!([]), "{seen}");
        assert_eq!(seen["mutual_friends"]["more"], 0, "{seen}");
        sqlx::query("DELETE FROM user_blocks")
            .execute(&state.db)
            .await
            .unwrap();
    }
    for column in ["deactivated_at", "deleted_at"] {
        let set = |value: &str| format!("UPDATE users SET {column} = {value} WHERE id = $1::uuid");
        for (value, listed) in [("now()", 0), ("NULL", 1)] {
            sqlx::query(sqlx::AssertSqlSafe(set(value)))
                .bind(&cara_id)
                .execute(&state.db)
                .await
                .unwrap();
            let seen = profile(&mut bob, &ada_id).await;
            assert_eq!(
                names(&seen["mutual_friends"]).len(),
                listed,
                "{column}: {seen}"
            );
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_shared_lists_show_twenty_and_count_the_rest(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    server_of(&mut ada, "Server 00", &mut [&mut bob]).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    sqlx::query(
        "WITH s AS (INSERT INTO servers (name, owner_id, member_permissions) \
             SELECT 'Server ' || lpad(n::text, 2, '0'), $1::uuid, 0 \
             FROM generate_series(1, 22) n RETURNING id) \
         INSERT INTO server_members (server_id, user_id) \
         SELECT s.id, who FROM s, unnest(ARRAY[$1::uuid, $2::uuid]) who",
    )
    .bind(&ada_id)
    .bind(&bob_id)
    .execute(&state.db)
    .await
    .unwrap();
    sqlx::query(
        "WITH f AS (INSERT INTO users (email, name, password_hash, username) \
             SELECT 'f' || n || '@example.com', 'Freund ' || lpad(n::text, 2, '0'), 'x', \
                    'freund' || n \
             FROM generate_series(1, 21) n RETURNING id) \
         INSERT INTO friendships (user_low, user_high) \
         SELECT LEAST(f.id, who), GREATEST(f.id, who) \
         FROM f, unnest(ARRAY[$1::uuid, $2::uuid]) who",
    )
    .bind(&ada_id)
    .bind(&bob_id)
    .execute(&state.db)
    .await
    .unwrap();

    let seen = profile(&mut bob, &ada_id).await;
    let servers = names(&seen["mutual_servers"]);
    assert_eq!(servers.len(), 20, "{seen}");
    assert_eq!((servers[0], servers[19]), ("Server 00", "Server 19"));
    assert_eq!(seen["mutual_servers"]["more"], 3, "{seen}");
    let friends = names(&seen["mutual_friends"]);
    assert_eq!(friends.len(), 20, "{seen}");
    assert_eq!((friends[0], friends[19]), ("Freund 01", "Freund 20"));
    assert_eq!(seen["mutual_friends"]["more"], 1, "{seen}");
}
