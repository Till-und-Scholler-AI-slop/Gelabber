//! Server tags (GEL-98): a listed server's tag, who may wear it, where it
//! shows, and that it goes from everywhere once the server is not listed.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::{AppState, Workers};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;

use common::Client;
use common::ws;

fn directory_on(pool: PgPool) -> AppState {
    let mut state = common::ws_state(pool);
    state.directory = true;
    state
}

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.test", name.to_lowercase());
    let res = client.register(&email, "correct horse", name).await;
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
        join(owner, member, &server).await;
    }
    server
}

async fn join(owner: &mut Client, member: &mut Client, server: &str) {
    let path = format!("/api/servers/{server}/invites");
    let invite = owner.send(Method::POST, &path, Some(json!({}))).await;
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Saves the listing form as the web sends it, with `more` on top.
async fn save(owner: &mut Client, server: &str, more: Value) -> common::Response {
    let mut form = json!({
        "listed": true, "description": "Jeden Freitag ein Film.",
        "language": "de", "join_mode": "open",
    });
    let more = more.as_object().unwrap().clone();
    form.as_object_mut().unwrap().extend(more);
    let path = format!("/api/servers/{server}/listing");
    owner.send(Method::PUT, &path, Some(form)).await
}

async fn tag(owner: &mut Client, server: &str, text: &str, emoji: &str) {
    let res = save(owner, server, json!({ "tag": text, "tag_emoji": emoji })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn wear(client: &mut Client, server: Option<&str>) -> common::Response {
    let body = json!({ "server_id": server });
    client
        .send(Method::PUT, "/api/me/server-tag", Some(body))
        .await
}

fn knows_groups(request: &mut axum::http::request::Builder) {
    let headers = request.headers_mut().unwrap();
    headers.insert(gelabber_api::knows::HEADER, "groups".parse().unwrap());
}

async fn choices(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/me/server-tag", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// `user`'s tag as `viewer` gets it on their card and in `server`'s list.
async fn seen(viewer: &mut Client, server: &str, user: &str) -> [Value; 2] {
    let card = viewer
        .send(Method::GET, &format!("/api/users/{user}"), None)
        .await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    let detail = viewer
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    let members = detail.body["members"].as_array().unwrap();
    let row = members.iter().find(|m| m["user_id"] == user).unwrap();
    [card.body["tag"].clone(), row["tag"].clone()]
}

async fn mark(pool: &PgPool, column: &str, server: &str, on: bool) {
    let value = if on { "now()" } else { "NULL" };
    let sql = format!("UPDATE servers SET {column} = {value} WHERE id = $1::uuid");
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(server)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrations = "./migrations")]
async fn only_a_listed_server_takes_a_tag_and_a_save_without_one_keeps_it(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let server = server_of(&mut ada, "Filmclub", &mut [&mut bob]).await;

    let res = save(&mut ada, &server, json!({ "listed": false, "tag": "Film" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "tag": "not_listed" }));
    let res = save(&mut bob, &server, json!({ "tag": "Film" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = save(&mut ada, &server, json!({ "tag": "Filme" })).await;
    assert_eq!(res.body["fields"], json!({ "tag": "too_long" }));

    let res = save(
        &mut ada,
        &server,
        json!({ "tag": "fIlm", "tag_emoji": "❤" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["tag"], "fIlm");
    assert_eq!(res.body["tag_emoji"], "❤️");
    let log = ada
        .send(Method::GET, &format!("/api/servers/{server}/audit"), None)
        .await;
    assert!(log.body.to_string().contains("fIlm"), "{}", log.body);

    // As a v0.28 client saves, which knows no tag.
    let res = save(&mut ada, &server, json!({ "description": "Neu." })).await;
    assert_eq!(res.body["tag"], "fIlm", "{}", res.body);
    // Unlisted, the owner still finds it in the form; a member does not.
    let res = save(&mut ada, &server, json!({ "listed": false })).await;
    assert_eq!(res.body["tag"], "fIlm", "{}", res.body);
    let path = format!("/api/servers/{server}/listing");
    let form = bob.send(Method::GET, &path, None).await;
    assert_eq!(form.body["tag"], Value::Null, "{}", form.body);
    assert_eq!(form.body["tag_emoji"], Value::Null, "{}", form.body);
    // Listed again without its emoji, then without a tag.
    let res = save(&mut ada, &server, json!({ "tag": "fIlm" })).await;
    assert_eq!(res.body["tag_emoji"], Value::Null, "{}", res.body);
    let res = save(&mut ada, &server, json!({ "tag": "" })).await;
    assert_eq!(res.body["tag"], Value::Null, "{}", res.body);
}

#[sqlx::test(migrations = "./migrations")]
async fn a_member_wears_one_tag_of_their_own_servers(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut eve = person(&state, "Eve").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob, &mut eve]).await;
    let chess = server_of(&mut ada, "Schach", &mut [&mut bob]).await;
    let plain = server_of(&mut ada, "Ohne", &mut [&mut bob]).await;
    tag(&mut ada, &film, "Film", "🎬").await;
    tag(&mut ada, &chess, "ELO", "").await;
    let bob_id = bob.user_id().to_owned();

    // Nobody wears a tag they did not choose.
    let offered = choices(&mut bob).await;
    assert_eq!(offered["server_id"], Value::Null);
    assert_eq!(
        offered["tags"],
        json!([
            { "server_id": film, "name": "Filmclub", "icon_url": null, "text": "Film", "emoji": "🎬" },
            { "server_id": chess, "name": "Schach", "icon_url": null, "text": "ELO", "emoji": null },
        ])
    );
    assert_eq!(
        seen(&mut eve, &film, &bob_id).await,
        [Value::Null, Value::Null]
    );

    let worn = json!({ "server_id": film, "text": "Film", "emoji": "🎬" });
    let res = wear(&mut bob, Some(&film)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["server_id"], json!(film));
    assert_eq!(seen(&mut eve, &film, &bob_id).await, [worn.clone(), worn]);
    let res = wear(&mut bob, Some(&chess)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let [card, row] = seen(&mut eve, &film, &bob_id).await;
    assert_eq!(
        (&card["text"], &row["text"]),
        (&json!("ELO"), &json!("ELO"))
    );

    // Not a member there, no tag there, no such server, no id at all.
    let unknown = "7b0f8a52-95a8-4a9e-9d7b-0b6c0d6f0c11";
    let refused = [
        wear(&mut eve, Some(&chess)).await,
        wear(&mut bob, Some(&plain)).await,
        wear(&mut bob, Some(unknown)).await,
        wear(&mut bob, Some("film")).await,
    ];
    for res in refused {
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({ "server_id": "unavailable" }));
    }
    let res = wear(&mut bob, None).await;
    assert_eq!(res.body["server_id"], Value::Null, "{}", res.body);
    assert_eq!(
        seen(&mut eve, &film, &bob_id).await,
        [Value::Null, Value::Null]
    );
}

/// Unlisted, delisted, blocked or with the directory off, the tag is hidden
/// from everyone, its members and wearer included, and back afterwards.
#[sqlx::test(migrations = "./migrations")]
async fn a_tag_shows_only_while_its_server_is_in_the_directory(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob]).await;
    let home = server_of(&mut ada, "Zuhause", &mut [&mut bob]).await;
    tag(&mut ada, &film, "Film", "").await;
    assert_eq!(wear(&mut bob, Some(&film)).await.status, StatusCode::OK);
    let bob_id = bob.user_id().to_owned();
    let none = [Value::Null, Value::Null];
    let shown = |[card, row]: [Value; 2]| card["text"] == "Film" && row["text"] == "Film";
    assert!(shown(seen(&mut ada, &home, &bob_id).await));

    let res = save(&mut ada, &film, json!({ "listed": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(seen(&mut ada, &home, &bob_id).await, none);
    assert_eq!(seen(&mut bob, &home, &bob_id).await, none);
    assert_eq!(
        choices(&mut bob).await,
        json!({ "server_id": film, "tags": [] })
    );
    assert_eq!(
        wear(&mut ada, Some(&film)).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    save(&mut ada, &film, json!({})).await;
    assert!(shown(seen(&mut ada, &home, &bob_id).await));

    for column in ["delisted_at", "blocked_at"] {
        mark(&pool, column, &film, true).await;
        assert_eq!(seen(&mut ada, &home, &bob_id).await, none, "{column}");
        assert_eq!(choices(&mut bob).await["tags"], json!([]), "{column}");
        mark(&pool, column, &film, false).await;
        assert!(shown(seen(&mut ada, &home, &bob_id).await), "{column}");
    }

    let mut off = state.clone();
    off.directory = false;
    let mut ada = Client::from_state(off);
    ada.bootstrap().await;
    ada.login("ada@example.test", "correct horse").await;
    assert_eq!(seen(&mut ada, &home, &bob_id).await, none);
    let res = ada.send(Method::GET, "/api/me/server-tag", None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// Leaving, a kick, a ban and the server's deletion each end the choice for
/// good.
#[sqlx::test(migrations = "./migrations")]
async fn a_membership_that_ends_takes_the_tag_with_it(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob]).await;
    tag(&mut ada, &film, "Film", "").await;
    let bob_id = bob.user_id().to_owned();

    let leave = format!("/api/servers/{film}/leave");
    let kick = format!("/api/servers/{film}/kick");
    for by_owner in [false, true] {
        assert_eq!(wear(&mut bob, Some(&film)).await.status, StatusCode::OK);
        let res = if by_owner {
            ada.send(Method::POST, &kick, Some(json!({ "user_id": bob_id })))
                .await
        } else {
            bob.send(Method::POST, &leave, None).await
        };
        assert!(res.status.is_success(), "{} {}", res.status, res.body);
        assert_eq!(
            choices(&mut bob).await,
            json!({ "server_id": null, "tags": [] })
        );
        join(&mut ada, &mut bob, &film).await;
        assert_eq!(choices(&mut bob).await["server_id"], Value::Null);
        assert_eq!(
            seen(&mut ada, &film, &bob_id).await,
            [Value::Null, Value::Null]
        );
    }

    assert_eq!(wear(&mut bob, Some(&film)).await.status, StatusCode::OK);
    let res = ada
        .send(Method::DELETE, &format!("/api/servers/{film}"), None)
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    assert_eq!(
        choices(&mut bob).await,
        json!({ "server_id": null, "tags": [] })
    );
}

/// A tag names a server the person is in, so it is part of the card they
/// keep from people they block and, with the setting, from non-friends.
#[sqlx::test(migrations = "./migrations")]
async fn whoever_reads_the_reduced_card_gets_no_tag(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut cara = person(&state, "Cara").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob, &mut cara]).await;
    tag(&mut ada, &film, "Film", "").await;
    assert_eq!(wear(&mut bob, Some(&film)).await.status, StatusCode::OK);
    let bob_id = bob.user_id().to_owned();
    bob.befriend(ada.user_id()).await;
    bob.befriend(cara.user_id()).await;

    let dm = json!({ "user_id": bob_id });
    let group = json!({ "user_ids": [ada.user_id(), cara.user_id()] });
    let res = bob
        .send_with(Method::POST, "/api/dms/groups", Some(group), knows_groups)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let group = res.body["id"].as_str().unwrap().to_owned();
    for client in [&mut ada, &mut cara] {
        let res = client
            .send(Method::POST, "/api/dms", Some(dm.clone()))
            .await;
        assert_eq!(res.body["peer"]["tag"]["text"], "Film", "{}", res.body);
    }
    let in_group = |body: &Value| {
        let members = body["members"].as_array().unwrap();
        let bob = members.iter().find(|m| m["id"] == json!(bob_id)).unwrap();
        bob["tag"].clone()
    };
    let path = format!("/api/dms/{group}");
    let res = cara.send_with(Method::GET, &path, None, knows_groups).await;
    assert_eq!(in_group(&res.body)["text"], "Film", "{}", res.body);

    let block = format!("/api/users/me/blocks/{}", cara.user_id());
    let res = bob.send(Method::PUT, &block, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let none = [Value::Null, Value::Null];
    assert_eq!(seen(&mut cara, &film, &bob_id).await, none);
    assert_ne!(seen(&mut ada, &film, &bob_id).await, none);
    let res = cara.send_with(Method::GET, &path, None, knows_groups).await;
    assert_eq!(in_group(&res.body), Value::Null, "{}", res.body);
    let res = cara.send(Method::GET, "/api/dms", None).await;
    assert_eq!(res.body[0]["peer"]["tag"], Value::Null, "{}", res.body);
}

/// The card a tag opens: the same row as in the search, for whoever sees it
/// there, and `404` for everyone else.
#[sqlx::test(migrations = "./migrations")]
async fn the_listing_card_follows_the_rules_of_the_directory(pool: PgPool) {
    let state = directory_on(pool.clone());
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut eve = person(&state, "Eve").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob]).await;
    let path = format!("/api/directory/listings/{film}");
    let res = eve.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    tag(&mut ada, &film, "Film", "").await;

    for client in [&mut bob, &mut eve] {
        let card = client.send(Method::GET, &path, None).await;
        assert_eq!(card.status, StatusCode::OK, "{}", card.body);
        let found = client
            .send(Method::GET, "/api/directory/listings", None)
            .await;
        assert_eq!(card.body, found.body["listings"][0]);
    }
    let ban = format!("/api/servers/{film}/ban");
    let banned = json!({ "user_id": bob.user_id() });
    let res = ada.send(Method::POST, &ban, Some(banned)).await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    let res = bob.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    mark(&pool, "delisted_at", &film, true).await;
    let res = eve.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// The worker tells everyone who sees a wearer, on any server, when the tag
/// is chosen, changed, hidden, shown again or lost with the membership.
#[sqlx::test(migrations = "./migrations")]
async fn open_clients_hear_of_every_change_of_a_worn_tag(pool: PgPool) {
    let mut state = directory_on(pool.clone());
    state.workers = Workers {
        server_tags: Some(Duration::from_millis(50)),
        ..state.workers
    };
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "Ada").await;
    let mut bob = person(&state, "Bob").await;
    let mut eve = person(&state, "Eve").await;
    let film = server_of(&mut ada, "Filmclub", &mut [&mut bob]).await;
    let home = server_of(&mut eve, "Zuhause", &mut [&mut bob]).await;
    tag(&mut ada, &film, "Film", "").await;

    // Eve shares only the other server with Bob.
    let mut socket = ws::connect(addr, &eve).await;
    ws::send(&mut socket, json!({ "op": "s", "s": home })).await;
    ws::until(&mut socket, |f| f["op"] == "ok").await;
    let mut own = ws::connect(addr, &bob).await;
    ws::registered(&mut own).await;

    macro_rules! hears {
        ($want:expr) => {{
            let want: Value = $want;
            let told = |f: &Value| f["d"]["k"] == "m" && f["d"]["profile"]["tag"] == want;
            ws::until(&mut socket, told).await;
            let told = |f: &Value| f["op"] == "pf" && f["p"]["tag"] == want;
            ws::until(&mut own, told).await;
        }};
    }
    let worn = |text: &str| json!({ "server_id": film, "text": text, "emoji": null });
    assert_eq!(wear(&mut bob, Some(&film)).await.status, StatusCode::OK);
    hears!(worn("Film"));
    tag(&mut ada, &film, "Kino", "").await;
    hears!(worn("Kino"));
    save(&mut ada, &film, json!({ "listed": false })).await;
    hears!(Value::Null);
    save(&mut ada, &film, json!({})).await;
    hears!(worn("Kino"));
    for column in ["delisted_at", "blocked_at"] {
        mark(&pool, column, &film, true).await;
        hears!(Value::Null);
        mark(&pool, column, &film, false).await;
        hears!(worn("Kino"));
    }
    // A change of what Bob shows in a server (GEL-94) keeps the tag.
    let own_profile = format!("/api/servers/{home}/members/me");
    let named = json!({ "nickname": "Bobby" });
    let res = bob.send(Method::PATCH, &own_profile, Some(named)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let event = ws::until(&mut socket, |f| f["d"]["nickname"] == "Bobby").await;
    assert_eq!(event["d"]["profile"]["tag"], worn("Kino"));
    let leave = format!("/api/servers/{film}/leave");
    bob.send(Method::POST, &leave, None).await;
    hears!(Value::Null);
}
