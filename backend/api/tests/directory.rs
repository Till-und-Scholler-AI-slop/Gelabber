//! The server directory "Entdecken" (#520): the switch, the status route,
//! the owner's listing form, the search, joining, requests to join and
//! their queue with its frames.

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::directory::requests;
use gelabber_api::operator::measure;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, Ws, until};

const PASSWORD: &str = "correct horse";

pub fn directory_state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.directory = true;
    state
}

pub async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

pub async fn create_server(client: &mut Client, name: &str) -> Uuid {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().parse().unwrap()
}

async fn invite_and_join(owner: &mut Client, member: &mut Client, server: Uuid) {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

pub async fn put_listing(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/listing"),
            Some(body),
        )
        .await
}

pub async fn get_listing(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(Method::GET, &format!("/api/servers/{server}/listing"), None)
        .await
}

pub async fn patch(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(Method::PATCH, &format!("/api/servers/{server}"), Some(body))
        .await
}

pub async fn list(client: &mut Client, server: Uuid, language: &str, description: &str) {
    let res = put_listing(
        client,
        server,
        json!({
            "listed": true,
            "description": description,
            "language": language,
            "topic": "other",
            "join_mode": "open",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// The status route's `listings` per language code.
async fn counts(client: &mut Client) -> Vec<(String, i64)> {
    let res = client.send(Method::GET, "/api/directory", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["enabled"], true);
    res.body["languages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["code"].as_str().unwrap().to_owned(),
                l["listings"].as_i64().unwrap(),
            )
        })
        .filter(|(_, n)| *n > 0)
        .collect()
}

fn pairs(list: &[(&str, i64)]) -> Vec<(String, i64)> {
    list.iter().map(|(c, n)| ((*c).to_owned(), *n)).collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn while_off_the_status_says_so_and_the_form_is_not_found(pool: PgPool) {
    let state = common::state(pool);
    assert!(!state.directory);
    let mut anonymous = Client::from_state(state.clone());
    anonymous.bootstrap().await;
    let res = anonymous.send(Method::GET, "/api/directory", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let res = ada.send(Method::GET, "/api/directory", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "enabled": false, "languages": [], "topics": [] })
    );

    let server = create_server(&mut ada, "Filmclub").await;
    let res = get_listing(&mut ada, server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(res.body["error"], "not_found");
    let res = put_listing(
        &mut ada,
        server,
        json!({ "listed": true, "description": "x", "language": "de", "join_mode": "open" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_status_lists_every_language_with_its_endonym(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let res = ada.send(Method::GET, "/api/directory", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let languages = res.body["languages"].as_array().unwrap();
    let codes: Vec<&str> = languages
        .iter()
        .map(|l| l["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        ["de", "en", "es", "fr", "it", "nl", "pl", "pt", "tr", "uk"]
    );
    assert_eq!(
        languages[0],
        json!({ "code": "de", "name": "Deutsch", "listings": 0 })
    );
    assert_eq!(languages[9]["name"], "Українська");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_saves_the_form_and_members_read_it(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut eve = registered(&state, "eve@example.test", "Eve").await;
    let server = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut bob, server).await;

    // Before the first save: the defaults, without a language.
    let res = get_listing(&mut bob, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "listed": false,
            "description": "",
            "language": null,
            "topic": null,
            "join_mode": "request",
            "tag": null,
            "tag_emoji": null,
            "request_prompt": null,
            "message_required": false,
            "adult": false,
            "delisted": false,
            "listed_at": null,
            "delisting": null,
        })
    );
    // A non-member does not learn that the server exists.
    let res = get_listing(&mut eve, server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // Saved unlisted first: no listed_at yet.
    let res = put_listing(
        &mut ada,
        server,
        json!({
            "listed": false,
            "description": "",
            "language": "en",
            "join_mode": "request",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["language"], "en");
    assert_eq!(res.body["listed_at"], Value::Null);

    let res = put_listing(
        &mut ada,
        server,
        json!({
            "listed": true,
            "description": "  Jeden Freitag ein Film.  ",
            "language": "de",
            "topic": "art",
            "join_mode": "open",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["listed"], true);
    assert_eq!(res.body["description"], "Jeden Freitag ein Film.");
    assert_eq!(res.body["language"], "de");
    assert_eq!(res.body["join_mode"], "open");
    assert_eq!(res.body["delisted"], false);
    let listed_at = res.body["listed_at"].clone();
    assert!(listed_at.is_string(), "{}", res.body);
    let keys: Vec<&String> = res.body.as_object().unwrap().keys().collect();
    assert_eq!(
        keys,
        [
            "adult",
            "delisted",
            "delisting",
            "description",
            "join_mode",
            "language",
            "listed",
            "listed_at",
            "message_required",
            "request_prompt",
            "tag",
            "tag_emoji",
            "topic"
        ]
    );

    // Members read what the owner saved.
    let res = get_listing(&mut bob, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["description"], "Jeden Freitag ein Film.");

    // Unlisting and listing again keep the first listed_at.
    for listed in [false, true] {
        let res = put_listing(
            &mut ada,
            server,
            json!({
                "listed": listed,
                "description": "Jeden Freitag ein Film.",
                "language": "de",
                "topic": "art",
                "join_mode": "request",
            }),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["listed"], listed);
        assert_eq!(res.body["listed_at"], listed_at);
    }
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM server_listings WHERE server_id = $1")
        .bind(server)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

/// GEL-130: the server has one description, whoever changes it where.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_form_and_the_server_share_one_description(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let server = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut bob, server).await;
    let detail = format!("/api/servers/{server}");

    let res = patch(&mut bob, server, json!({ "description": "Meins" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    // Unlisted servers have one too, and may drop it.
    for (sent, kept) in [("  Wir schauen Filme. ", "Wir schauen Filme."), ("", "")] {
        let res = patch(&mut ada, server, json!({ "description": sent })).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["description"], kept);
        assert_eq!(
            get_listing(&mut ada, server).await.body["description"],
            kept
        );
    }
    for (sent, code) in [("x".repeat(301), "too_long"), ("a\nb".into(), "invalid")] {
        let res = patch(&mut ada, server, json!({ "description": sent })).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["description"], code);
    }

    // The form writes the server's.
    list(&mut ada, server, "de", "Jeden Freitag ein Film.").await;
    let res = bob.send(Method::GET, &detail, None).await;
    assert_eq!(res.body["description"], "Jeden Freitag ein Film.");
    // The server's settings write the form's and the directory's.
    let res = patch(&mut ada, server, json!({ "description": "Zwei Filme." })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = get_listing(&mut ada, server).await;
    assert_eq!(res.body["description"], "Zwei Filme.");
    let found = search(&mut lena, "?q=zwei").await;
    assert_eq!(found.body["listings"][0]["description"], "Zwei Filme.");

    // The directory needs one for as long as the server is listed.
    let res = patch(&mut ada, server, json!({ "description": " " })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["description"], "required");
    let log = crate::server_audit::entries(&mut ada, &server.to_string(), "server").await;
    assert_eq!(log[0]["action"], "server.update");
    assert_eq!(
        log[0]["changes"],
        json!({ "description": { "old": "Jeden Freitag ein Film.", "new": "Zwei Filme." } })
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_saves_the_form(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut eve = registered(&state, "eve@example.test", "Eve").await;
    let server = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut bob, server).await;
    // Even a member holding every flag is not the owner.
    sqlx::query("UPDATE servers SET member_permissions = 511 WHERE id = $1")
        .bind(server)
        .execute(&pool)
        .await
        .unwrap();

    let body = json!({
        "listed": true,
        "description": "Kino",
        "language": "de",
        "join_mode": "open",
    });
    let res = put_listing(&mut bob, server, body.clone()).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = put_listing(&mut eve, server, body.clone()).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = put_listing(&mut ada, Uuid::new_v4(), body).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM server_listings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_form_is_validated(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let server = create_server(&mut ada, "Filmclub").await;

    let cases = [
        (json!({}), "listed", "required"),
        (json!({}), "description", "required"),
        (json!({}), "language", "required"),
        (json!({}), "join_mode", "required"),
        (
            json!({ "listed": true, "description": "  ", "language": "de", "join_mode": "open" }),
            "description",
            "required",
        ),
        (
            json!({ "listed": false, "description": "x".repeat(301), "language": "de", "join_mode": "open" }),
            "description",
            "too_long",
        ),
        (
            json!({ "listed": false, "description": "zwei\nZeilen", "language": "de", "join_mode": "open" }),
            "description",
            "invalid",
        ),
        (
            json!({ "listed": false, "description": "", "language": "xx", "join_mode": "open" }),
            "language",
            "invalid",
        ),
        (
            json!({ "listed": false, "description": "", "language": "de", "join_mode": "closed" }),
            "join_mode",
            "invalid",
        ),
    ];
    for (body, field, code) in cases {
        let res = put_listing(&mut ada, server, body.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(res.body["error"], "validation_failed", "{body}");
        assert_eq!(res.body["fields"][field], code, "{body}: {}", res.body);
    }
    // 300 characters (not bytes) fit.
    let res = put_listing(
        &mut ada,
        server,
        json!({ "listed": true, "description": "ä".repeat(300), "language": "uk", "topic": "other", "join_mode": "request" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_status_counts_the_listings_the_caller_can_see(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let lena_id: Uuid = lena.user_id().parse().unwrap();
    let ada_id: Uuid = ada.user_id().parse().unwrap();

    let filmclub = create_server(&mut ada, "Filmclub").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    let rust = create_server(&mut mira, "Rust Study Hall").await;
    let hidden = create_server(&mut mira, "Privat").await;
    list(&mut ada, filmclub, "de", "Jeden Freitag ein Film.").await;
    list(&mut ada, keller, "de", "Wir bauen Modelle.").await;
    list(&mut mira, rust, "en", "Learning Rust together.").await;
    // Saved, but not listed.
    let res = put_listing(
        &mut mira,
        hidden,
        json!({ "listed": false, "description": "", "language": "fr", "join_mode": "open" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let all = pairs(&[("de", 2), ("en", 1)]);
    assert_eq!(counts(&mut lena).await, all);

    // A banned person does not see the server's listing.
    sqlx::query("INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3)")
        .bind(keller)
        .bind(lena_id)
        .bind(ada_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(counts(&mut lena).await, pairs(&[("de", 1), ("en", 1)]));
    assert_eq!(counts(&mut mira).await, all);

    // Delisted by the operator: hidden, and the owner's save keeps it so.
    sqlx::query("UPDATE servers SET delisted_at = now() WHERE id = $1")
        .bind(rust)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(counts(&mut mira).await, pairs(&[("de", 2)]));
    let res = put_listing(
        &mut mira,
        rust,
        json!({ "listed": true, "description": "Neu", "language": "en", "topic": "other", "join_mode": "open" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["delisted"], true);
    assert_eq!(res.body["description"], "Neu");
    assert_eq!(get_listing(&mut mira, rust).await.body["delisted"], true);
    assert_eq!(counts(&mut mira).await, pairs(&[("de", 2)]));

    // Relisted by the operator: visible again with the owner's fields.
    sqlx::query("UPDATE servers SET delisted_at = NULL WHERE id = $1")
        .bind(rust)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(counts(&mut mira).await, all);

    // A blocked server is never listed, and its form is closed to members.
    sqlx::query("UPDATE servers SET blocked_at = now(), blocked_reason = 'x' WHERE id = $1")
        .bind(filmclub)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(counts(&mut mira).await, pairs(&[("de", 1), ("en", 1)]));
    let res = get_listing(&mut ada, filmclub).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "server_blocked");

    // Unlisting takes it out at once.
    let res = put_listing(
        &mut ada,
        keller,
        json!({ "listed": false, "description": "Wir bauen Modelle.", "language": "de", "join_mode": "open" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(counts(&mut mira).await, pairs(&[("en", 1)]));

    // A deleted server takes its listing with it.
    let res = mira
        .send(Method::DELETE, &format!("/api/servers/{rust}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM server_listings WHERE server_id = $1")
        .bind(rust)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

async fn list_with(client: &mut Client, server: Uuid, language: &str, join_mode: &str) {
    let res = put_listing(
        client,
        server,
        json!({
            "listed": true,
            "description": "Kommt vorbei.",
            "language": language,
            "topic": "other",
            "join_mode": join_mode,
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

pub async fn search(client: &mut Client, query: &str) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/directory/listings{query}"),
            None,
        )
        .await
}

/// The names of the search's page, in order.
async fn names(client: &mut Client, query: &str) -> Vec<String> {
    let res = search(client, query).await;
    assert_eq!(res.status, StatusCode::OK, "{query}: {}", res.body);
    res.body["listings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The listing of `server` in the caller's unfiltered search.
async fn listing_of(client: &mut Client, server: Uuid) -> Option<Value> {
    let res = search(client, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["listings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["server_id"] == server.to_string())
        .cloned()
}

async fn join(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/join"),
            None,
        )
        .await
}

pub async fn ask(client: &mut Client, server: Uuid, message: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/directory/listings/{server}/request"),
            Some(json!({ "message": message })),
        )
        .await
}

pub async fn request_rows(pool: &PgPool, server: Uuid) -> Vec<(Uuid, String)> {
    sqlx::query_as(
        "SELECT user_id, status FROM server_join_requests WHERE server_id = $1 ORDER BY user_id",
    )
    .bind(server)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn is_member(pool: &PgPool, server: Uuid, user: Uuid) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM server_members WHERE server_id = $1 AND user_id = $2)",
    )
    .bind(server)
    .bind(user)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn id_of(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn while_off_the_listing_routes_are_not_found(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let server = create_server(&mut ada, "Filmclub").await;
    // Listed while the directory was on, then switched off.
    sqlx::query(
        "INSERT INTO server_listings (server_id, listed, language, topic, join_mode, listed_at) \
         VALUES ($1, true, 'de', 'other', 'open', now())",
    )
    .bind(server)
    .execute(&pool)
    .await
    .unwrap();

    for res in [
        search(&mut lena, "").await,
        join(&mut lena, server).await,
        ask(&mut lena, server, "").await,
        report(&mut lena, server, json!({ "reason": "spam" })).await,
    ] {
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
        assert_eq!(res.body["error"], "not_found");
    }
    assert!(!is_member(&pool, server, id_of(&lena)).await);
    assert!(report_rows(&pool, server).await.is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_search_shows_only_visible_listings_and_nothing_more(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    let privat = create_server(&mut ada, "Privat").await;
    invite_and_join(&mut ada, &mut bob, filmclub).await;
    list(&mut ada, filmclub, "de", "Jeden Freitag ein Film.").await;
    list_with(&mut ada, keller, "de", "request").await;
    let res = put_listing(
        &mut ada,
        privat,
        json!({ "listed": false, "description": "", "language": "de", "join_mode": "open" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Biggest first; the unlisted one is missing.
    let res = search(&mut lena, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["next_offset"], Value::Null);
    let listings = res.body["listings"].as_array().unwrap();
    assert_eq!(listings.len(), 2, "{}", res.body);
    assert_eq!(
        listings[0],
        json!({
            "server_id": filmclub.to_string(),
            "name": "Filmclub",
            "icon_url": null,
            "description": "Jeden Freitag ein Film.",
            "language": "de",
            "topic": "other",
            "member_count": 2,
            "join_mode": "open",
            "request_prompt": null,
            "message_required": false,
            "member": false,
            "request": null,
            "retry_at": null,
        })
    );
    assert_eq!(listings[1]["name"], "Modellbau-Keller");
    assert_eq!(listings[1]["join_mode"], "request");
    // A member sees the listing as one.
    assert_eq!(
        listing_of(&mut bob, filmclub).await.unwrap()["member"],
        true
    );
    // Seeing the listing does not open the server itself.
    let res = lena
        .send(Method::GET, &format!("/api/servers/{filmclub}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // Banned, delisted and blocked servers are out, and every listing route
    // answers 404 for them.
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{filmclub}/ban"),
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(listing_of(&mut bob, filmclub).await.is_none());
    assert!(listing_of(&mut lena, filmclub).await.is_some());
    for res in [
        join(&mut bob, filmclub).await,
        ask(&mut bob, filmclub, "").await,
    ] {
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert!(!is_member(&pool, filmclub, id_of(&bob)).await);

    sqlx::query("UPDATE servers SET delisted_at = now() WHERE id = $1")
        .bind(keller)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE servers SET blocked_at = now(), blocked_reason = 'x' WHERE id = $1")
        .bind(filmclub)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(names(&mut lena, "").await, Vec::<String>::new());
    for server in [filmclub, keller, privat, Uuid::new_v4()] {
        let res = join(&mut lena, server).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
        let res = ask(&mut lena, server, "").await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert!(request_rows(&pool, keller).await.is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_search_matches_name_and_description_literally(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let rust = create_server(&mut ada, "Rust Study Hall").await;
    let percent = create_server(&mut ada, "100% Kaffee").await;
    let under = create_server(&mut ada, "a_b").await;
    list(&mut ada, filmclub, "de", "Jeden Freitag ein Film.").await;
    list(&mut ada, rust, "en", "Learning RUST together.").await;
    list(&mut ada, percent, "de", "Bohnen").await;
    list(&mut ada, under, "de", "Unterstrich").await;

    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    assert_eq!(names(&mut lena, "?q=FILM").await, ["Filmclub"]);
    // Name and description both match, either case.
    assert_eq!(names(&mut lena, "?q=rust").await, ["Rust Study Hall"]);
    assert_eq!(names(&mut lena, "?q=freitag").await, ["Filmclub"]);
    // % and _ are no wildcards.
    assert_eq!(names(&mut lena, "?q=%25").await, ["100% Kaffee"]);
    assert_eq!(names(&mut lena, "?q=_").await, ["a_b"]);
    assert_eq!(names(&mut lena, "?q=a%25b").await, Vec::<String>::new());
    // Blank is no search; trimmed.
    assert_eq!(names(&mut lena, "?q=%20%20").await.len(), 4);
    assert_eq!(names(&mut lena, "?q=%20film%20").await, ["Filmclub"]);

    assert_eq!(
        sorted(names(&mut lena, "?language=de").await),
        ["100% Kaffee", "Filmclub", "a_b"]
    );
    assert_eq!(names(&mut lena, "?language=en").await, ["Rust Study Hall"]);
    assert_eq!(names(&mut lena, "?language=fr").await, Vec::<String>::new());
    assert_eq!(
        names(&mut lena, "?language=en&q=film").await,
        Vec::<String>::new()
    );
    assert_eq!(names(&mut lena, "?language=").await.len(), 4);

    for (query, field, code) in [
        ("?language=xx", "language", "invalid"),
        ("?offset=15", "offset", "invalid"),
        ("?offset=-30", "offset", "invalid"),
        ("?offset=1020", "offset", "invalid"),
        ("?offset=x", "offset", "invalid"),
        ("?q=a%0Ab", "q", "invalid"),
    ] {
        let res = search(&mut lena, query).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(res.body["fields"][field], code, "{query}: {}", res.body);
    }
    let long = "q".repeat(101);
    let res = search(&mut lena, &format!("?q={long}")).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["q"], "too_long");
}

/// GEL-168: a listing on `topic` that `language` speakers read.
async fn list_about(client: &mut Client, server: Uuid, language: &str, topic: &str) {
    let form = json!({
        "listed": true, "description": "Kommt vorbei.", "language": language,
        "topic": topic, "join_mode": "open",
    });
    let res = put_listing(client, server, form).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["topic"], topic, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_search_filters_by_topic(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    for (name, language, topic) in [
        ("Chor", "de", "music"),
        ("Jazzkeller", "en", "music"),
        ("Rust Study Hall", "en", "tech"),
    ] {
        let server = create_server(&mut ada, name).await;
        list_about(&mut ada, server, language, topic).await;
    }

    for (query, found) in [
        ("?topic=", &["Chor", "Jazzkeller", "Rust Study Hall"][..]),
        ("?topic=music", &["Chor", "Jazzkeller"]),
        ("?topic=music&language=en", &["Jazzkeller"]),
        ("?topic=music&q=chor", &["Chor"]),
        ("?topic=gaming", &[]),
    ] {
        assert_eq!(names(&mut lena, query).await, found, "{query}");
    }
    let res = search(&mut lena, "?topic=Musik").await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "topic": "invalid" }));
    let res = search(&mut lena, "?topic=tech").await;
    assert_eq!(res.body["listings"][0]["topic"], "tech", "{}", res.body);

    // Every topic, with the listings the caller can see on it.
    let res = lena.send(Method::GET, "/api/directory", None).await;
    let topics = [
        ("gaming", 0),
        ("music", 2),
        ("art", 0),
        ("tech", 1),
        ("study", 0),
        ("community", 0),
        ("other", 0),
    ]
    .map(|(key, listings)| json!({ "key": key, "listings": listings }));
    assert_eq!(res.body["topics"], json!(topics));
    assert_eq!(counts(&mut lena).await, pairs(&[("de", 1), ("en", 2)]));
}

/// GEL-168: a listed server needs a topic; an unlisted one may have none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_listed_server_has_a_topic(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let form = |listed: bool, topic: Option<&str>| {
        let mut form = json!({
            "listed": listed, "description": "Kommt vorbei.", "language": "de",
            "join_mode": "open",
        });
        if let Some(topic) = topic {
            form["topic"] = json!(topic);
        }
        form
    };

    let filmclub = create_server(&mut ada, "Filmclub").await;
    let refused = [
        (None, "required"),
        (Some(""), "required"),
        (Some("film"), "invalid"),
    ];
    for (topic, code) in refused {
        let res = put_listing(&mut ada, filmclub, form(true, topic)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({ "topic": code }));
    }
    for (listed, sent, stored) in [
        (false, Some(""), Value::Null),
        (true, Some("art"), json!("art")),
        (false, Some("art"), json!("art")),
        (false, None, Value::Null),
    ] {
        let res = put_listing(&mut ada, filmclub, form(listed, sent)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["topic"], stored, "{listed} {sent:?}");
    }
}

/// GEL-168: every member reads in the server detail how strangers get in
/// through the directory, and hears when that changes, whoever changed it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_see_that_strangers_find_their_server(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([
        "op@example.test".to_owned()
    ]));
    let addr = common::serve_ws_state(state.clone()).await;
    let mut op = registered(&state, "op@example.test", "Betrieb").await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut bob, server).await;
    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::send(&mut bob_ws, json!({ "op": "s", "s": server })).await;
    until(&mut bob_ws, |f| f["op"] == "ok").await;

    async fn shown(client: &mut Client, server: Uuid) -> Value {
        let path = format!("/api/servers/{server}");
        let res = client.send(Method::GET, &path, None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let detail = res.body.as_object().unwrap();
        detail["directory_join_mode"].clone()
    }
    let form = |listed: bool, join_mode: &str| {
        json!({
            "listed": listed, "description": "Jeden Freitag ein Film.", "language": "de",
            "topic": "art", "join_mode": join_mode,
        })
    };
    let changed = vec![json!({ "k": "a" })];
    let measure = |name: &str| format!("/api/operator/servers/{server}/{name}");

    assert_eq!(shown(&mut bob, server).await, Value::Null);
    let path = format!("/api/servers/{server}/listing");
    for (listed, join_mode, seen) in [
        (true, "request", json!("request")),
        (true, "open", json!("open")),
        (false, "open", Value::Null),
        (true, "open", json!("open")),
    ] {
        sent(&mut ada, Method::PUT, path.clone(), form(listed, join_mode)).await;
        assert_eq!(
            ws::server_deltas(&state, &mut bob_ws, server).await,
            changed
        );
        assert_eq!(shown(&mut bob, server).await, seen);
    }

    let reason = json!({ "reason": "Werbung" });
    sent(&mut op, Method::POST, measure("delist"), reason.clone()).await;
    assert_eq!(
        ws::server_deltas(&state, &mut bob_ws, server).await,
        changed
    );
    assert_eq!(shown(&mut bob, server).await, Value::Null);
    sent(&mut op, Method::POST, measure("relist"), json!({})).await;
    assert_eq!(
        ws::server_deltas(&state, &mut bob_ws, server).await,
        changed
    );
    assert_eq!(shown(&mut bob, server).await, "open");
    // A delisting whose end date passed.
    sent(&mut op, Method::POST, measure("delist"), reason).await;
    assert_eq!(
        ws::server_deltas(&state, &mut bob_ws, server).await,
        changed
    );
    sqlx::query("UPDATE servers SET delisted_until = now() WHERE id = $1")
        .bind(server)
        .execute(&pool)
        .await
        .unwrap();
    measure::sweep(&state).await.unwrap();
    assert_eq!(
        ws::server_deltas(&state, &mut bob_ws, server).await,
        changed
    );
    assert_eq!(shown(&mut bob, server).await, "open");

    // The operator switched the directory off.
    state.directory = false;
    let mut off = Client::from_state(state);
    off.jar = bob.jar.clone();
    assert_eq!(shown(&mut off, server).await, Value::Null);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_search_pages_thirty_at_a_time(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let big = create_server(&mut ada, "Zuerst").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    invite_and_join(&mut ada, &mut tom, big).await;
    list(&mut ada, big, "de", "Am meisten Mitglieder.").await;
    // 31 more without members, listed one second apart.
    sqlx::query(
        "WITH s AS (INSERT INTO servers (name, owner_id, description) \
                    SELECT 'Bulk ' || lpad(g::text, 2, '0'), $1, 'Viele' FROM generate_series(1, 31) g \
                    RETURNING id, name) \
         INSERT INTO server_listings (server_id, listed, language, topic, join_mode, listed_at) \
         SELECT id, true, 'en', 'other', 'open', \
                now() + make_interval(secs => substr(name, 6)::int) FROM s",
    )
    .bind(id_of(&ada))
    .execute(&pool)
    .await
    .unwrap();

    let res = search(&mut lena, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let first: Vec<&str> = res.body["listings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(first.len(), 30);
    // Most members first, then the oldest listing.
    assert_eq!(first[0], "Zuerst");
    assert_eq!(first[1], "Bulk 01");
    assert_eq!(first[29], "Bulk 29");
    assert_eq!(res.body["next_offset"], 30);

    let res = search(&mut lena, "?offset=30").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rest: Vec<&str> = res.body["listings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(rest, ["Bulk 30", "Bulk 31"]);
    assert_eq!(res.body["next_offset"], Value::Null);

    // Filtered searches page the same way.
    let res = search(&mut lena, "?q=bulk&offset=30").await;
    assert_eq!(res.body["listings"].as_array().unwrap().len(), 1);
    let res = search(&mut lena, "?language=en").await;
    assert_eq!(res.body["next_offset"], 30);
    let res = search(&mut lena, "?offset=990").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["listings"], json!([]));
    assert_eq!(res.body["next_offset"], Value::Null);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_open_server_is_joined_at_once(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list(&mut ada, filmclub, "de", "Kino").await;
    list_with(&mut ada, keller, "de", "request").await;

    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], filmclub.to_string());
    assert_eq!(res.body["name"], "Filmclub");
    assert_eq!(res.body["role"], "member");
    assert!(is_member(&pool, filmclub, id_of(&lena)).await);
    // Idempotent.
    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], filmclub.to_string());
    let listing = listing_of(&mut lena, filmclub).await.unwrap();
    assert_eq!(listing["member"], true);
    assert_eq!(listing["member_count"], 2);
    let res = lena
        .send(Method::GET, &format!("/api/servers/{filmclub}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Request mode takes no direct joins.
    let res = join(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "join_request_required");
    assert!(!is_member(&pool, keller, id_of(&lena)).await);

    // A kicked person joins again; a request left from before goes away.
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{filmclub}/kick"),
            Some(json!({ "user_id": lena.user_id() })),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let res = ask(&mut lena, filmclub, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(request_rows(&pool, filmclub).await.is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn requests_are_filed_repeated_and_withdrawn(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;
    let lena_id = id_of(&lena);

    let res = ask(&mut lena, keller, "  Ich baue Schiffe.  ").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body, json!({ "request": "pending" }));
    // Again: 200, and the first message stays.
    let res = ask(&mut lena, keller, "Anders").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "request": "pending" }));
    let message: String = sqlx::query_scalar(
        "SELECT message FROM server_join_requests WHERE server_id = $1 AND user_id = $2",
    )
    .bind(keller)
    .bind(lena_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(message, "Ich baue Schiffe.");
    assert_eq!(
        listing_of(&mut lena, keller).await.unwrap()["request"],
        "pending"
    );

    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(request_rows(&pool, keller).await.is_empty());
    assert_eq!(
        listing_of(&mut lena, keller).await.unwrap()["request"],
        Value::Null
    );
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // An open server takes a request too; a missing body message is empty.
    let filmclub = create_server(&mut ada, "Filmclub").await;
    list(&mut ada, filmclub, "de", "Kino").await;
    let res = lena
        .send(
            Method::POST,
            &format!("/api/directory/listings/{filmclub}/request"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    // Withdrawing still works after the operator delisted the server.
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    sqlx::query("UPDATE servers SET delisted_at = now() WHERE id = $1")
        .bind(keller)
        .execute(&pool)
        .await
        .unwrap();
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    // The message is one line of at most 300 characters.
    for (message, code) in [
        ("x".repeat(301), "too_long"),
        ("a\nb".to_owned(), "invalid"),
    ] {
        let res = ask(&mut lena, filmclub, &message).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["message"], code);
    }

    // A member cannot ask.
    let res = ask(&mut ada, filmclub, "").await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "already_member");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_declined_request_waits_seven_days(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;
    let res = ask(&mut lena, keller, "Erstes Mal").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    sqlx::query(
        "UPDATE server_join_requests SET status = 'declined', decided_at = now(), decided_by = $2 \
         WHERE server_id = $1",
    )
    .bind(keller)
    .bind(id_of(&ada))
    .execute(&pool)
    .await
    .unwrap();

    let listing = listing_of(&mut lena, keller).await.unwrap();
    assert_eq!(listing["request"], "declined");
    // The row names the moment the cooldown ends.
    let retry_at: chrono::DateTime<chrono::Utc> =
        listing["retry_at"].as_str().unwrap().parse().unwrap();
    let left = (retry_at - common::db_now(&pool).await).num_seconds();
    assert!((7 * 86_400 - 60..=7 * 86_400).contains(&left), "{left}");
    let res = ask(&mut lena, keller, "Zweites Mal").await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "join_request_declined");
    let retry_after = res.body["retry_after"].as_u64().unwrap();
    assert!(
        (7 * 86_400 - 60..=7 * 86_400).contains(&retry_after),
        "{retry_after}"
    );
    // A declined request is no pending one to withdraw.
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // Once the seven days are over, a new request replaces the row.
    sqlx::query(
        "UPDATE server_join_requests SET decided_at = now() - interval '7 days 1 second' \
         WHERE server_id = $1",
    )
    .bind(keller)
    .execute(&pool)
    .await
    .unwrap();
    let listing = listing_of(&mut lena, keller).await.unwrap();
    assert_eq!(listing["request"], Value::Null);
    assert_eq!(listing["retry_at"], Value::Null);
    let res = ask(&mut lena, keller, "Zweites Mal").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let row: (String, String, Option<Uuid>) = sqlx::query_as(
        "SELECT status, message, decided_by FROM server_join_requests WHERE server_id = $1",
    )
    .bind(keller)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, ("pending".to_owned(), "Zweites Mal".to_owned(), None));
}

pub async fn own_requests(client: &mut Client) -> Vec<Value> {
    let res = client
        .send(Method::GET, "/api/users/me/join-requests", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body.as_array().unwrap().clone()
}

pub async fn withdraw(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(
            Method::DELETE,
            &format!("/api/users/me/join-requests/{server}"),
            None,
        )
        .await
}

/// GEL-150: what waits and what was declined within the waiting time, also
/// after the server left the directory or the directory was turned off.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn people_see_and_withdraw_their_own_requests(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut servers = Vec::new();
    for name in ["Modellbau-Keller", "Filmclub", "Garten"] {
        let server = create_server(&mut ada, name).await;
        list_with(&mut ada, server, "de", "request").await;
        let res = ask(&mut lena, server, "Hallo").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        servers.push(server);
    }
    let [keller, filmclub, garten] = servers[..] else {
        unreachable!()
    };
    let res = answer(&mut ada, filmclub, id_of(&lena), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    sqlx::query("UPDATE servers SET delisted_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let mut off = state.clone();
    off.directory = false;
    lena.app = gelabber_api::app(off);

    let mine = own_requests(&mut lena).await;
    let shown: Vec<(&str, &str)> = mine
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Garten", "pending"),
            ("Filmclub", "declined"),
            ("Modellbau-Keller", "pending")
        ]
    );
    assert_eq!(
        mine[0],
        json!({
            "server_id": garten,
            "name": "Garten",
            "icon_url": null,
            "state": "pending",
            "created_at": mine[0]["created_at"],
            "retry_at": null,
        })
    );
    let retry_at: chrono::DateTime<chrono::Utc> =
        mine[1]["retry_at"].as_str().unwrap().parse().unwrap();
    let left = (retry_at - common::db_now(&pool).await).num_seconds();
    assert!((7 * 86_400 - 60..=7 * 86_400).contains(&left), "{left}");
    // Only one's own.
    assert!(own_requests(&mut ada).await.is_empty());

    // A pending one goes, a declined one keeps its waiting time.
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for server in [keller, filmclub] {
        let res = withdraw(&mut lena, server).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert!(request_rows(&pool, keller).await.is_empty());

    // Over with the waiting time, and out of sight with a blocked server.
    sqlx::query("UPDATE server_join_requests SET decided_at = now() - interval '7 days 1 second' WHERE status = 'declined'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(own_requests(&mut lena).await.len(), 1);
    sqlx::query("UPDATE servers SET blocked_at = now(), blocked_reason = 'x' WHERE id = $1")
        .bind(garten)
        .execute(&pool)
        .await
        .unwrap();
    assert!(own_requests(&mut lena).await.is_empty());
}

/// GEL-150: the question and the required message are the server's: a save
/// without them keeps them, and a request without a message is refused.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_asks_a_question_and_requires_a_message(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    let form = |extra: Value| {
        let mut form = json!({
            "listed": true, "description": "Schiffe.", "language": "de", "topic": "art",
            "join_mode": "request",
        });
        form.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        form
    };
    for (prompt, code) in [
        ("x".repeat(201), "too_long"),
        ("a\nb".to_owned(), "invalid"),
    ] {
        let res = put_listing(&mut ada, keller, form(json!({ "request_prompt": prompt }))).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["request_prompt"], code);
    }
    let asked = json!({ "request_prompt": " Was baust du? ", "message_required": true });
    let res = put_listing(&mut ada, keller, form(asked)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Saved without either field, as a form that does not show them does.
    let res = put_listing(&mut ada, keller, form(json!({}))).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for shown in [
        res.body,
        get_listing(&mut ada, keller).await.body,
        listing_of(&mut lena, keller).await.unwrap(),
    ] {
        assert_eq!(shown["request_prompt"], "Was baust du?", "{shown}");
        assert_eq!(shown["message_required"], true, "{shown}");
    }

    for empty in ["", "   "] {
        let res = ask(&mut lena, keller, empty).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({ "message": "required" }));
    }
    assert!(request_rows(&pool, keller).await.is_empty());
    let res = ask(&mut lena, keller, "Schiffe").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let freed = json!({ "request_prompt": "", "message_required": false });
    let res = put_listing(&mut ada, keller, form(freed)).await;
    assert_eq!(res.body["request_prompt"], Value::Null, "{}", res.body);
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let log = crate::server_audit::entries(&mut ada, &keller.to_string(), "server").await;
    assert_eq!(
        log[0]["changes"],
        json!({
            "request_prompt": { "old": "Was baust du?", "new": null },
            "message_required": { "old": true, "new": false },
        })
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pending_requests_are_capped_per_person_and_per_server(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;

    // Lena has 10 pending requests elsewhere (a declined one does not count).
    sqlx::query(
        "WITH s AS (INSERT INTO servers (name, owner_id) \
                    SELECT 'Andere ' || g, $1 FROM generate_series(1, 11) g RETURNING id) \
         INSERT INTO server_join_requests (server_id, user_id, status, decided_at) \
         SELECT id, $2, CASE WHEN row_number() OVER () = 1 THEN 'declined' ELSE 'pending' END, \
                CASE WHEN row_number() OVER () = 1 THEN now() END FROM s",
    )
    .bind(id_of(&ada))
    .bind(id_of(&lena))
    .execute(&pool)
    .await
    .unwrap();
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "join_requests_full");
    sqlx::query(
        "DELETE FROM server_join_requests WHERE user_id = $1 AND server_id = \
         (SELECT server_id FROM server_join_requests WHERE user_id = $1 AND status = 'pending' LIMIT 1)",
    )
    .bind(id_of(&lena))
    .execute(&pool)
    .await
    .unwrap();
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    // The server holds 100 pending requests, Lena's included.
    sqlx::query(
        "WITH u AS (INSERT INTO users (email, name, username, password_hash) \
                    SELECT 'bulk' || g || '@example.test', 'Bulk ' || g, 'bulk_' || g, 'x' \
                    FROM generate_series(1, 99) g RETURNING id) \
         INSERT INTO server_join_requests (server_id, user_id) SELECT $1, id FROM u",
    )
    .bind(keller)
    .execute(&pool)
    .await
    .unwrap();
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "join_requests_full");
    // Lena's own pending request still answers 200.
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn joins_and_requests_share_ten_per_hour(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut open = Vec::new();
    for n in 0..6 {
        let server = create_server(&mut ada, &format!("Filmclub {n}")).await;
        list(&mut ada, server, "de", "Kino").await;
        open.push(server);
    }
    let filmclub = open[0];
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;

    for &server in &open[..5] {
        let res = join(&mut lena, server).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let res = ask(&mut lena, keller, "").await;
        assert!(res.status.is_success(), "{}", res.body);
    }
    for res in [
        join(&mut lena, open[5]).await,
        ask(&mut lena, keller, "").await,
    ] {
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
        assert_eq!(res.body["error"], "rate_limited");
        assert!(res.body["retry_after"].as_u64().unwrap() > 0);
    }
    assert!(!is_member(&pool, open[5], id_of(&lena)).await);
    // A member's repeat is idempotent and not refused by the limit.
    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], filmclub.to_string());
    // Per person: Tom still gets in, and withdrawing is not limited.
    let res = join(&mut tom, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_members_repeated_join_spends_nothing_of_the_limit(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list(&mut ada, filmclub, "de", "Kino").await;
    list_with(&mut ada, keller, "de", "request").await;

    for _ in 0..12 {
        let res = join(&mut lena, filmclub).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    // Only the first join counted: nine requests still go through.
    for _ in 0..9 {
        let res = ask(&mut lena, keller, "").await;
        assert!(res.status.is_success(), "{}", res.body);
    }
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_search_is_limited_per_account(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    for _ in 0..60 {
        let res = search(&mut lena, "?q=kino").await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = search(&mut lena, "?q=kino").await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert_eq!(res.body["error"], "rate_limited");
    let res = search(&mut tom, "?q=kino").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_invite_join_and_a_ban_remove_the_request(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;

    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    invite_and_join(&mut ada, &mut lena, keller).await;
    assert_eq!(
        request_rows(&pool, keller).await,
        [(id_of(&tom), "pending".to_owned())]
    );
    assert_eq!(listing_of(&mut lena, keller).await.unwrap()["member"], true);

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/ban"),
            Some(json!({ "user_id": tom.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(request_rows(&pool, keller).await.is_empty());
}

/// A custom role with `moderate_members` (bit 256) for `user`, put in
/// directly.
pub async fn make_moderator(pool: &PgPool, server: Uuid, user: Uuid) {
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, 'Moderation', 'blue', 256, 0) RETURNING id",
    )
    .bind(server)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(user)
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
}

pub async fn queue(client: &mut Client, server: Uuid) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{server}/join-requests"),
            None,
        )
        .await
}

/// `accept` or `decline` the request of `requester`.
pub async fn answer(
    client: &mut Client,
    server: Uuid,
    requester: Uuid,
    action: &str,
) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/join-requests/{requester}/{action}"),
            None,
        )
        .await
}

/// A pending request put in directly, for set-ups the request route
/// refuses (a banned requester, a member, the directory off).
async fn insert_request(pool: &PgPool, server: Uuid, user: Uuid, message: &str) {
    sqlx::query(
        "INSERT INTO server_join_requests (server_id, user_id, message) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(user)
    .bind(message)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_and_moderators_answer_the_queue(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let mut jonas = registered(&state, "jonas@example.test", "Jonas").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    invite_and_join(&mut ada, &mut jonas, keller).await;
    make_moderator(&pool, keller, id_of(&mira)).await;
    list_with(&mut ada, keller, "de", "request").await;

    for (client, message) in [
        (&mut lena, "Ich baue Schiffe."),
        (&mut tom, ""),
        (&mut kai, "Hallo"),
    ] {
        let res = ask(client, keller, message).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    // Tom's request is the oldest; the queue is ordered by creation.
    sqlx::query(
        "UPDATE server_join_requests SET created_at = now() - interval '1 hour' \
         WHERE server_id = $1 AND user_id = $2",
    )
    .bind(keller)
    .bind(id_of(&tom))
    .execute(&pool)
    .await
    .unwrap();

    let res = queue(&mut ada, keller).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rows = res.body.as_array().unwrap();
    let order: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(order[0], "Tom");
    assert_eq!(rows.len(), 3);
    let first = rows[0].as_object().unwrap();
    let mut keys: Vec<&str> = first.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "avatar_url",
            "created_at",
            "invite",
            "message",
            "name",
            "user_id"
        ]
    );
    assert_eq!(first["invite"], Value::Null);
    assert_eq!(first["user_id"], tom.user_id());
    assert_eq!(first["message"], "");
    let lena_row = rows.iter().find(|r| r["name"] == "Lena").unwrap();
    assert_eq!(lena_row["message"], "Ich baue Schiffe.");

    // A moderator reads it too; a plain member may not, a stranger finds nothing.
    let res = queue(&mut mira, keller).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body.as_array().unwrap().len(), 3);
    let res = queue(&mut jonas, keller).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = queue(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    for action in ["accept", "decline"] {
        let res = answer(&mut jonas, keller, id_of(&lena), action).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        let res = answer(&mut kai, keller, id_of(&lena), action).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert_eq!(request_rows(&pool, keller).await.len(), 3);

    // The moderator accepts Lena: she is a member, her request is gone.
    let res = answer(&mut mira, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(is_member(&pool, keller, id_of(&lena)).await);
    let res = lena
        .send(Method::GET, &format!("/api/servers/{keller}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(listing_of(&mut lena, keller).await.unwrap()["member"], true);

    // The owner declines Tom: the row stays as declined, by her.
    let res = answer(&mut ada, keller, id_of(&tom), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let row: (String, Option<Uuid>, bool) = sqlx::query_as(
        "SELECT status, decided_by, decided_at IS NOT NULL FROM server_join_requests \
         WHERE server_id = $1 AND user_id = $2",
    )
    .bind(keller)
    .bind(id_of(&tom))
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(row, ("declined".to_owned(), Some(id_of(&ada)), true));
    assert!(!is_member(&pool, keller, id_of(&tom)).await);
    assert_eq!(
        listing_of(&mut tom, keller).await.unwrap()["request"],
        "declined"
    );

    // Neither is pending any more.
    for (requester, action) in [
        (id_of(&lena), "accept"),
        (id_of(&tom), "accept"),
        (id_of(&tom), "decline"),
        (id_of(&jonas), "accept"),
        (Uuid::new_v4(), "decline"),
    ] {
        let res = answer(&mut ada, keller, requester, action).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{action}: {}", res.body);
    }
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/join-requests/nope/accept"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = queue(&mut ada, keller).await;
    let names: Vec<&str> = res
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Kai"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_queue_works_while_off_and_accept_settles_races(pool: PgPool) {
    // The directory is off and the server is not listed: the queue still
    // answers what is pending.
    let state = common::state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let tom = registered(&state, "tom@example.test", "Tom").await;
    let kai = registered(&state, "kai@example.test", "Kai").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut lena, keller).await;
    for (client, message) in [(&lena, "schon drin"), (&tom, "gesperrt"), (&kai, "neu")] {
        insert_request(&pool, keller, id_of(client), message).await;
    }
    sqlx::query("INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3)")
        .bind(keller)
        .bind(id_of(&tom))
        .bind(id_of(&ada))
        .execute(&pool)
        .await
        .unwrap();

    let res = queue(&mut ada, keller).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body.as_array().unwrap().len(), 3);

    // A member already: the request goes, nothing else changes.
    let res = answer(&mut ada, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    // Banned since asking: the request goes and the accept finds nothing.
    let res = answer(&mut ada, keller, id_of(&tom), "accept").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert!(!is_member(&pool, keller, id_of(&tom)).await);
    // Neither listed nor on: an accept still lets Kai in.
    let res = answer(&mut ada, keller, id_of(&kai), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(is_member(&pool, keller, id_of(&kai)).await);
    assert!(request_rows(&pool, keller).await.is_empty());
}

/// An account marked deleted whose pending request is still there (a row
/// from before the deletion withdrew requests, or one filed in the race):
/// the queue cannot let it in.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_under_deletion_is_not_accepted(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    insert_request(&pool, keller, id_of(&lena), "hallo").await;
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(id_of(&lena))
        .execute(&pool)
        .await
        .unwrap();

    let res = answer(&mut ada, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(res.body["error"], "not_found");
    assert!(!is_member(&pool, keller, id_of(&lena)).await);
}

/// Holds the account's row the way phase one of a deletion does, starts
/// `call` with a second browser of `client`, marks the account deleted
/// while the call waits, commits, and returns the call's answer.
async fn racing_the_deletion<F, Fut>(
    state: &AppState,
    pool: &PgPool,
    client: &Client,
    call: F,
) -> common::Response
where
    F: FnOnce(Client) -> Fut,
    Fut: std::future::Future<Output = common::Response> + Send + 'static,
{
    let user = id_of(client);
    let mut deleting = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE")
        .bind(user)
        .execute(&mut *deleting)
        .await
        .unwrap();
    let mut browser = Client::from_state(state.clone());
    browser.jar = client.jar.clone();
    browser.csrf = client.csrf.clone();
    let pending = tokio::spawn(call(browser));
    // The call waits for the account's row.
    common::lock_waiters(pool, 1, || pending.is_finished()).await;
    sqlx::query("UPDATE users SET deleted_at = now() WHERE id = $1")
        .bind(user)
        .execute(&mut *deleting)
        .await
        .unwrap();
    deleting.commit().await.unwrap();
    pending.await.unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_join_or_request_racing_the_deletion_is_refused(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let lena = registered(&state, "lena@example.test", "Lena").await;
    let tom = registered(&state, "tom@example.test", "Tom").await;
    let offen = create_server(&mut ada, "Offene Runde").await;
    list_with(&mut ada, offen, "de", "open").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;

    let res = racing_the_deletion(&state, &pool, &lena, move |mut lena| async move {
        join(&mut lena, offen).await
    })
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert!(!is_member(&pool, offen, id_of(&lena)).await);

    let res = racing_the_deletion(&state, &pool, &tom, move |mut tom| async move {
        ask(&mut tom, keller, "hallo").await
    })
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert!(request_rows(&pool, keller).await.is_empty());
}

/// A socket of `client`, registered once it answered a heartbeat.
async fn connect(addr: std::net::SocketAddr, client: &Client) -> Ws {
    let mut ws = ws::connect(addr, client).await;
    ws::registered(&mut ws).await;
    ws
}

/// The next `jq` frame on the socket.
async fn next_count(ws: &mut Ws) -> Value {
    until(ws, |f| f["op"] == "jq").await
}

/// Fails if a frame with `op` arrives within 300 ms.
async fn hears_no(ws: &mut Ws, op: &str) {
    let heard = ws::within(ws, Duration::from_millis(300), |f| f["op"] == op).await;
    assert!(heard.is_none(), "unexpected {op}: {heard:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_queue_handlers_hear_the_count_and_the_accepted_hear_jn(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let mut jonas = registered(&state, "jonas@example.test", "Jonas").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    invite_and_join(&mut ada, &mut jonas, keller).await;
    make_moderator(&pool, keller, id_of(&mira)).await;
    list_with(&mut ada, keller, "de", "request").await;

    let mut owner_ws = connect(addr, &ada).await;
    let mut moderator_ws = connect(addr, &mira).await;
    let mut member_ws = connect(addr, &jonas).await;
    let mut lena_ws = connect(addr, &lena).await;
    let s = keller.to_string();
    let count = |n: i64| json!({ "op": "jq", "s": s, "n": n });

    // A new request, a withdrawal, the request again and a second one. The
    // first is news; what comes within five minutes of it only counts.
    let res = ask(&mut lena, keller, "Ich baue Züge.").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let first = next_count(&mut owner_ws).await;
    assert_eq!(first["n"], 1, "{first}");
    assert_eq!(first["w"]["n"], 1, "{first}");
    assert_eq!(first["w"]["u"]["name"], "Lena", "{first}");
    assert!(!first.to_string().contains("Züge"), "{first}");
    assert_eq!(next_count(&mut moderator_ws).await, first);
    let res = withdraw(&mut lena, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(next_count(&mut owner_ws).await, count(0));
    assert_eq!(next_count(&mut moderator_ws).await, count(0));
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(next_count(&mut owner_ws).await, count(1));
    assert_eq!(next_count(&mut owner_ws).await, count(2));
    assert_eq!(next_count(&mut moderator_ws).await, count(1));
    assert_eq!(next_count(&mut moderator_ws).await, count(2));
    // A repeated request changes nothing and says nothing.
    let res = ask(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    hears_no(&mut owner_ws, "jq").await;

    // The moderator accepts Lena: she hears jn, the handlers the new count.
    let res = answer(&mut mira, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let joined = until(&mut lena_ws, |f| f["op"] == "jn").await;
    assert_eq!(joined, json!({ "op": "jn", "s": s }));
    assert_eq!(next_count(&mut owner_ws).await, count(1));
    assert_eq!(next_count(&mut moderator_ws).await, count(1));
    // The new member answers no requests.
    hears_no(&mut lena_ws, "jq").await;

    // The owner declines Tom.
    let res = answer(&mut ada, keller, id_of(&tom), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(next_count(&mut owner_ws).await, count(0));
    assert_eq!(next_count(&mut moderator_ws).await, count(0));

    // A plain member hears none of it, nobody else hears jn.
    hears_no(&mut member_ws, "jq").await;
    hears_no(&mut owner_ws, "jn").await;
}

/// GEL-150: whoever was declined hears which server it was and from when they
/// may ask again, one by one or with all others; not who decided. Someone who
/// is banned hears nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_declined_hear_jd(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;
    let mut owner_ws = connect(addr, &ada).await;
    let mut lena_ws = connect(addr, &lena).await;
    let mut tom_ws = connect(addr, &tom).await;
    let mut kai_ws = connect(addr, &kai).await;
    for person in [&mut lena, &mut tom, &mut kai] {
        let res = ask(person, keller, "Hallo").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/ban"),
            Some(json!({ "user_id": kai.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = answer(&mut ada, keller, id_of(&lena), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/join-requests/decline-all"),
            Some(json!({ "user_ids": [tom.user_id(), kai.user_id(), lena.user_id()] })),
        )
        .await;
    assert_eq!(res.body, json!({ "declined": 1 }));

    for (ws, person) in [(&mut lena_ws, &mut lena), (&mut tom_ws, &mut tom)] {
        let heard = until(ws, |f| f["op"] == "jd").await;
        assert_eq!(
            heard,
            json!({
                "op": "jd",
                "s": keller,
                "n": "Modellbau-Keller",
                "u": own_requests(person).await[0]["retry_at"],
            })
        );
        // Once: the later call found nothing of Lena's to decline.
        hears_no(ws, "jd").await;
    }
    hears_no(&mut kai_ws, "jd").await;
    hears_no(&mut owner_ws, "jd").await;
}

/// Every notice's window over, as after five minutes.
async fn windows_end(pool: &PgPool) {
    sqlx::query("UPDATE server_join_notices SET sent_at = sent_at - interval '5 minutes'")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_socket_opens_with_the_counts_of_the_servers_one_answers_for(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    let quiet = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    invite_and_join(&mut ada, &mut mira, quiet).await;
    insert_request(&pool, keller, id_of(&lena), "").await;

    let counts = |frame: Value| {
        assert!(
            frame.get("w").is_none(),
            "an old request is no news: {frame}"
        );
        (
            frame["s"].as_str().unwrap().parse::<Uuid>().unwrap(),
            frame["n"].as_i64().unwrap(),
        )
    };
    let mut ada_ws = ws::connect(addr, &ada).await;
    let mut heard = vec![
        counts(next_count(&mut ada_ws).await),
        counts(next_count(&mut ada_ws).await),
    ];
    heard.sort_by_key(|(_, n)| *n);
    assert_eq!(heard, [(quiet, 0), (keller, 1)]);

    // A plain member hears nothing, until a role lets them answer.
    let mut mira_ws = connect(addr, &mira).await;
    hears_no(&mut mira_ws, "jq").await;
    let role = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/roles"),
            Some(json!({ "name": "Moderation", "color": "blue", "permissions": ["moderate_members"] })),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let given = ada
        .send(
            Method::PUT,
            &format!("/api/servers/{keller}/members/{}/roles", mira.user_id()),
            Some(json!({ "role_ids": [role.body["id"]] })),
        )
        .await;
    assert!(given.status.is_success(), "{}", given.body);
    assert_eq!(counts(next_count(&mut mira_ws).await), (keller, 1));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_invite_join_and_a_ban_lower_the_count(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let tom = registered(&state, "tom@example.test", "Tom").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    insert_request(&pool, keller, id_of(&lena), "").await;
    insert_request(&pool, keller, id_of(&tom), "").await;
    let mut ws = connect(addr, &ada).await;

    invite_and_join(&mut ada, &mut lena, keller).await;
    assert_eq!(next_count(&mut ws).await["n"], 1);
    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{keller}/ban"),
            Some(json!({ "user_id": tom.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(next_count(&mut ws).await["n"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn requests_within_five_minutes_are_announced_together(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    // The sweep runs by hand.
    state.workers.join_requests = None;
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    make_moderator(&pool, keller, id_of(&mira)).await;
    list_with(&mut ada, keller, "de", "request").await;
    let mut people = Vec::new();
    for name in ["Lena", "Tom", "Uwe", "Vera"] {
        people.push(registered(&state, &format!("{name}@example.test"), name).await);
    }
    // Mira blocks Lena: she hears the count, not who asked.
    let blocked = mira
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", people[0].user_id()),
            None,
        )
        .await;
    assert!(blocked.status.is_success(), "{}", blocked.body);
    let mut ws = connect(addr, &ada).await;
    let mut mira_ws = connect(addr, &mira).await;

    for person in &mut people {
        let res = ask(person, keller, "").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let first = next_count(&mut ws).await;
    assert_eq!(first["w"]["u"]["name"], "Lena", "{first}");
    for n in 2..=4 {
        let frame = next_count(&mut ws).await;
        assert_eq!(frame["n"], n, "{frame}");
        assert!(frame.get("w").is_none(), "within the window: {frame}");
    }
    for n in 1..=4 {
        let frame = next_count(&mut mira_ws).await;
        assert_eq!(frame["n"], n, "{frame}");
        assert!(frame.get("w").is_none(), "{frame}");
    }

    // Still in the window: the sweep says nothing. One withdraws meanwhile.
    requests::sweep(&state).await.unwrap();
    hears_no(&mut ws, "jq").await;
    let res = withdraw(&mut people[3], keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(next_count(&mut ws).await["n"], 3);
    assert_eq!(next_count(&mut mira_ws).await["n"], 3);

    windows_end(&pool).await;
    requests::sweep(&state).await.unwrap();
    let together = next_count(&mut ws).await;
    assert_eq!(together["n"], 3, "{together}");
    assert_eq!(together["w"], json!({ "n": 2 }), "{together}");
    assert_eq!(next_count(&mut mira_ws).await, together);

    // Everything is told: the end of the next window says nothing.
    windows_end(&pool).await;
    requests::sweep(&state).await.unwrap();
    hears_no(&mut ws, "jq").await;
}

/// Someone who may answer the requests to join from now on hears how many
/// wait, 0 included, without connecting again.
async fn hears_the_count(ws: &mut Ws, server: Uuid, n: i64) {
    let count = next_count(ws).await;
    assert_eq!(count, json!({ "op": "jq", "s": server, "n": n }));
}

/// A server of Ada's with Lena's request, on a state with an operator.
async fn waiting(pool: &PgPool) -> (AppState, std::net::SocketAddr, Client, Uuid, Uuid) {
    let mut state = common::ws_state(pool.clone());
    state.directory = true;
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([
        "op@example.test".to_owned()
    ]));
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    insert_request(pool, keller, id_of(&lena), "").await;
    (state, addr, ada, keller, id_of(&lena))
}

async fn sent(client: &mut Client, method: Method, path: String, body: Value) -> Value {
    let res = client.send(method, &path, Some(body)).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

/// By a link with a moderator's role (GEL-127), or where every member may
/// moderate.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn joining_as_a_moderator_tells_how_many_wait(pool: PgPool) {
    let (state, addr, mut ada, keller, _) = waiting(&pool).await;
    let of = |path: &str| format!("/api/servers/{keller}{path}");
    let role =
        json!({ "name": "Moderation", "color": "blue", "permissions": ["moderate_members"] });
    let role = sent(&mut ada, Method::POST, of("/roles"), role).await;
    let with_role = json!({ "role_ids": [role["id"]] });
    let link = sent(&mut ada, Method::POST, of("/invites"), with_role).await;
    let plain = sent(&mut ada, Method::POST, of("/invites"), json!({})).await;

    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    for (person, invite) in [(&mut mira, link), (&mut tom, plain)] {
        let mut ws = connect(addr, person).await;
        let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
        sent(person, Method::POST, join, json!({})).await;
        hears_the_count(&mut ws, keller, 1).await;
        // From now on for whoever joins without a role.
        let all = json!({ "member_permissions": ["moderate_members"] });
        sent(&mut ada, Method::PATCH, of(""), all).await;
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_owner_hears_how_many_wait(pool: PgPool) {
    let (state, addr, mut ada, keller, _) = waiting(&pool).await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    let mut ws = connect(addr, &mira).await;
    let to = json!({ "user_id": mira.user_id() });
    let path = format!("/api/servers/{keller}/transfer");
    sent(&mut ada, Method::POST, path, to).await;
    hears_the_count(&mut ws, keller, 1).await;
}

/// The clients keep the last count while someone may not answer.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_moderator_again_hears_that_none_wait_any_more(pool: PgPool) {
    let (state, addr, mut ada, keller, lena) = waiting(&pool).await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    let of = |path: &str| format!("/api/servers/{keller}{path}");
    let role =
        json!({ "name": "Moderation", "color": "blue", "permissions": ["moderate_members"] });
    let role = sent(&mut ada, Method::POST, of("/roles"), role).await;
    let mut ws = connect(addr, &mira).await;
    let roles = of(&format!("/members/{}/roles", mira.user_id()));
    let given = json!({ "role_ids": [role["id"]] });
    sent(&mut ada, Method::PUT, roles.clone(), given.clone()).await;
    hears_the_count(&mut ws, keller, 1).await;
    sent(
        &mut ada,
        Method::PUT,
        roles.clone(),
        json!({ "role_ids": [] }),
    )
    .await;
    let decline = of(&format!("/join-requests/{lena}/decline"));
    sent(&mut ada, Method::POST, decline, json!({})).await;
    sent(&mut ada, Method::PUT, roles, given).await;
    hears_the_count(&mut ws, keller, 0).await;
}

/// Nobody is told while an operator blocks the server.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unblocked_server_tells_how_many_wait(pool: PgPool) {
    let (state, addr, ada, keller, _) = waiting(&pool).await;
    let mut op = registered(&state, "op@example.test", "Betrieb").await;
    let of = |path: &str| format!("/api/operator/servers/{keller}/{path}");
    let reason = json!({ "reason": "Spam" });
    sent(&mut op, Method::POST, of("block"), reason.clone()).await;
    let mut ws = connect(addr, &ada).await;
    sent(&mut op, Method::POST, of("unblock"), json!({})).await;
    hears_the_count(&mut ws, keller, 1).await;

    sent(&mut op, Method::POST, of("block"), reason).await;
    sqlx::query("UPDATE servers SET blocked_until = now() WHERE id = $1")
        .bind(keller)
        .execute(&pool)
        .await
        .unwrap();
    gelabber_api::operator::measure::sweep(&state)
        .await
        .unwrap();
    hears_the_count(&mut ws, keller, 1).await;
}

async fn history(client: &mut Client, server: Uuid, query: &str) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/servers/{server}/join-requests/history{query}"),
            None,
        )
        .await
}

/// `(name, decision, who decided)` of a page, newest first.
fn decided(page: &Value) -> Vec<(String, String, Option<String>)> {
    page["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["user"]["name"].as_str().unwrap().to_owned(),
                entry["decision"].as_str().unwrap().to_owned(),
                entry["by"]["name"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn decided_requests_are_kept_for_thirty_days(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mira = registered(&state, "mira@example.test", "Mira").await;
    let mut jonas = registered(&state, "jonas@example.test", "Jonas").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut uwe = registered(&state, "uwe@example.test", "Uwe").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut mira, keller).await;
    invite_and_join(&mut ada, &mut jonas, keller).await;
    make_moderator(&pool, keller, id_of(&mira)).await;
    list_with(&mut ada, keller, "de", "request").await;
    for person in [&mut lena, &mut tom, &mut uwe] {
        let res = ask(person, keller, "Mein Geheimnis").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }

    let res = answer(&mut mira, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = answer(&mut ada, keller, id_of(&tom), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    // A withdrawn request is in no history.
    let res = withdraw(&mut uwe, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let page = history(&mut mira, keller, "").await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let both = |by_ada: Option<&str>| {
        vec![
            (
                "Tom".to_owned(),
                "declined".to_owned(),
                by_ada.map(str::to_owned),
            ),
            (
                "Lena".to_owned(),
                "accepted".to_owned(),
                Some("Mira".to_owned()),
            ),
        ]
    };
    assert_eq!(decided(&page.body), both(Some("Ada")));
    assert_eq!(page.body["next"], Value::Null);
    assert!(
        !page.body.to_string().contains("Geheimnis"),
        "{}",
        page.body
    );
    // The cooldown's row loses the text, too.
    let texts = "SELECT message FROM server_join_requests";
    let left: Vec<String> = sqlx::query_scalar(texts).fetch_all(&pool).await.unwrap();
    assert_eq!(left, [""]);

    // Page by page.
    let first = page.body["entries"][0]["id"].as_i64().unwrap();
    let older = history(&mut ada, keller, &format!("?before={first}")).await;
    assert_eq!(decided(&older.body), both(None)[1..]);
    let res = history(&mut ada, keller, "?before=x").await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);

    // Only for those who answer.
    let res = history(&mut jonas, keller, "").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = history(&mut tom, keller, "").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    // After 30 days an entry is gone, first from the page, then deleted.
    for table in ["server_join_decisions", "server_join_requests"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET decided_at = now() - interval '30 days' WHERE user_id = $1"
        )))
        .bind(id_of(&tom))
        .execute(&pool)
        .await
        .unwrap();
    }
    let page = history(&mut ada, keller, "").await;
    assert_eq!(decided(&page.body), both(None)[1..]);
    requests::sweep(&state).await.unwrap();
    let kept: Vec<Uuid> = sqlx::query_scalar("SELECT user_id FROM server_join_decisions")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(kept, [id_of(&lena)]);
    let left: Vec<String> = sqlx::query_scalar(texts).fetch_all(&pool).await.unwrap();
    assert!(left.is_empty(), "the declined row stayed");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn declining_all_spares_what_was_not_on_screen(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut uwe = registered(&state, "uwe@example.test", "Uwe").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;
    for person in [&mut lena, &mut tom] {
        let res = ask(person, keller, "").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let shown: Vec<Value> = queue(&mut ada, keller)
        .await
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|request| request["user_id"].clone())
        .collect();
    let res = ask(&mut uwe, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let decline_all = |user_ids: Value| {
        (
            Method::POST,
            format!("/api/servers/{keller}/join-requests/decline-all"),
            Some(json!({ "user_ids": user_ids })),
        )
    };
    let (method, path, body) = decline_all(json!(shown));
    let res = ada.send(method, &path, body).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "declined": 2 }));

    let left = queue(&mut ada, keller).await.body;
    assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
    assert_eq!(left[0]["name"], "Uwe");
    // Each cooldown runs, and the history names them.
    for person in [&mut lena, &mut tom] {
        let res = ask(person, keller, "").await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "join_request_declined");
    }
    assert_eq!(decided(&history(&mut ada, keller, "").await.body).len(), 2);

    // Again changes nothing; nobody named is an error, and so is a stranger.
    let (method, path, body) = decline_all(json!(shown));
    let res = ada.send(method, &path, body).await;
    assert_eq!(res.body, json!({ "declined": 0 }));
    let (method, path, body) = decline_all(json!([]));
    let res = ada.send(method, &path, body).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let (method, path, body) = decline_all(json!([uwe.user_id()]));
    let res = lena.send(method, &path, body).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

async fn profile(client: &mut Client, of: &Client) -> common::Response {
    client
        .send(Method::GET, &format!("/api/users/{}", of.user_id()), None)
        .await
}

async fn open_dm(client: &mut Client, with: &Client) -> common::Response {
    client
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": with.user_id() })),
        )
        .await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_answers_a_request_sees_the_profile_until_the_decision(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut jonas = registered(&state, "jonas@example.test", "Jonas").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut jonas, keller).await;
    list_with(&mut ada, keller, "de", "request").await;
    let bio = lena
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "bio": "Baut Züge." })),
        )
        .await;
    assert_eq!(bio.status, StatusCode::OK, "{}", bio.body);

    assert_eq!(profile(&mut ada, &lena).await.status, StatusCode::NOT_FOUND);
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let seen = profile(&mut ada, &lena).await;
    assert_eq!(seen.status, StatusCode::OK, "{}", seen.body);
    assert_eq!(seen.body["bio"], "Baut Züge.");
    assert!(seen.body["created_at"].is_string(), "{}", seen.body);
    assert_eq!(seen.body["can_message"], true);
    // Not a plain member, and not the other way round.
    assert_eq!(
        profile(&mut jonas, &lena).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(profile(&mut lena, &ada).await.status, StatusCode::NOT_FOUND);

    // Shown to friends only (GEL-102): the reduced card.
    let limited = lena
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "card_friends_only": true })),
        )
        .await;
    assert_eq!(limited.status, StatusCode::OK, "{}", limited.body);
    let seen = profile(&mut ada, &lena).await;
    assert_eq!(seen.status, StatusCode::OK, "{}", seen.body);
    assert_eq!(seen.body["bio"], Value::Null);

    let res = answer(&mut ada, keller, id_of(&lena), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(profile(&mut ada, &lena).await.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_answers_a_request_may_ask_back(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut jonas = registered(&state, "jonas@example.test", "Jonas").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut uwe = registered(&state, "uwe@example.test", "Uwe").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    invite_and_join(&mut ada, &mut jonas, keller).await;
    list_with(&mut ada, keller, "de", "request").await;
    let refused = |res: common::Response| {
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "dm_not_allowed");
    };
    refused(open_dm(&mut ada, &lena).await);
    for person in [&mut lena, &mut tom, &mut uwe] {
        let res = ask(person, keller, "").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }

    // A plain member is still a stranger, and so is Ada to the requester,
    // also once her DM is open and empty.
    refused(open_dm(&mut jonas, &lena).await);
    refused(open_dm(&mut lena, &ada).await);
    let dm = open_dm(&mut ada, &lena).await;
    assert_eq!(dm.status, StatusCode::CREATED, "{}", dm.body);
    assert_eq!(dm.body["request"]["incoming"], false, "{}", dm.body);
    refused(open_dm(&mut lena, &ada).await);

    // It arrives as a message request, with the rules of one.
    let path = format!("/api/channels/{}/messages", dm.body["id"].as_str().unwrap());
    let link = ada
        .send(
            Method::POST,
            &path,
            Some(json!({ "content": "https://evil.example", "nonce": Uuid::new_v4() })),
        )
        .await;
    assert_eq!(
        link.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        link.body
    );
    let sent = ada
        .send(
            Method::POST,
            &path,
            Some(json!({ "content": "Was baust du?", "nonce": Uuid::new_v4() })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let inbox = lena.send(Method::GET, "/api/dms/requests", None).await;
    assert_eq!(inbox.body[0]["first_message"]["excerpt"], "Was baust du?");

    // Someone who takes no message requests is as unreachable as a stranger,
    // and so is someone who blocks the one who asks.
    let closed = tom
        .send(
            Method::PUT,
            "/api/privacy",
            Some(json!({ "message_requests": false })),
        )
        .await;
    assert_eq!(closed.status, StatusCode::OK, "{}", closed.body);
    refused(open_dm(&mut ada, &tom).await);
    let blocked = uwe
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", ada.user_id()),
            None,
        )
        .await;
    assert!(blocked.status.is_success(), "{}", blocked.body);
    refused(open_dm(&mut ada, &uwe).await);
}

// ---- Reports of listings and the operator's delist ----

async fn report(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/reports"),
            Some(body),
        )
        .await
}

/// The reports of `server` as (reporter, reason, snapshot, status), oldest
/// first.
async fn report_rows(pool: &PgPool, server: Uuid) -> Vec<(Uuid, String, Option<Value>, String)> {
    sqlx::query_as(
        "SELECT reporter_id, reason, snapshot, status FROM reports \
         WHERE server_id = $1 ORDER BY created_at, id",
    )
    .bind(server)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_listing_is_reported_with_a_snapshot_of_it(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let privat = create_server(&mut ada, "Privat").await;
    invite_and_join(&mut ada, &mut bob, filmclub).await;
    let tagged = json!({
        "listed": true, "description": "Jeden Freitag ein Film.", "language": "de",
        "topic": "art", "join_mode": "open", "tag": "Film", "tag_emoji": "🎬",
        "request_prompt": "Welcher Film?",
    });
    let res = put_listing(&mut ada, filmclub, tagged).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let snapshot = json!({
        "name": "Filmclub", "icon_url": null, "banner_url": null,
        "description": "Jeden Freitag ein Film.",
        "language": "de", "topic": "art", "join_mode": "open",
        "tag": "Film", "tag_emoji": "🎬", "request_prompt": "Welcher Film?",
    });

    // A signed-in non-member who sees the listing reports it.
    let res = report(&mut lena, filmclub, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id = res.body["id"].clone();
    assert_eq!(
        report_rows(&pool, filmclub).await,
        [(
            id_of(&lena),
            "spam".to_owned(),
            Some(snapshot.clone()),
            "open".to_owned()
        )]
    );
    assert!(!is_member(&pool, filmclub, id_of(&lena)).await);

    // Later edits do not change what was reported; a repeat while it is open
    // is the same report.
    let edited = json!({
        "listed": true, "description": "Etwas ganz anderes.", "language": "de",
        "topic": "other", "join_mode": "open", "tag": "", "request_prompt": "",
    });
    let res = put_listing(&mut ada, filmclub, edited).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = report(&mut lena, filmclub, json!({ "reason": "illegal" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], id);
    assert_eq!(report_rows(&pool, filmclub).await.len(), 1);
    assert_eq!(report_rows(&pool, filmclub).await[0].2, Some(snapshot));

    // A member reporting a listed server keeps the listing as it is now.
    let res = report(&mut bob, filmclub, json!({ "reason": "harassment" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(
        report_rows(&pool, filmclub).await[1].2,
        Some(json!({
            "name": "Filmclub", "icon_url": null, "banner_url": null,
            "description": "Etwas ganz anderes.",
            "language": "de", "topic": "other", "join_mode": "open",
            "tag": null, "tag_emoji": null, "request_prompt": null,
        }))
    );
    // A member's report of an unlisted server keeps what members see of it.
    let res = patch(&mut ada, privat, json!({ "description": "Nur wir." })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = report(&mut ada, privat, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(
        report_rows(&pool, privat).await[0].2,
        Some(json!({
            "name": "Privat", "icon_url": null, "banner_url": null, "description": "Nur wir.",
        }))
    );

    // The operator package's validation holds for non-members too.
    let res = report(&mut kai, filmclub, json!({ "reason": "other" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["details"], "required");
    let res = report(&mut kai, filmclub, json!({ "reason": "abuse" })).await;
    assert_eq!(res.body["fields"]["reason"], "invalid");

    // An unlisted server, a banned caller and a blocked server: 404.
    let res = report(&mut kai, privat, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    sqlx::query("INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3)")
        .bind(filmclub)
        .bind(id_of(&kai))
        .bind(id_of(&ada))
        .execute(&pool)
        .await
        .unwrap();
    let res = report(&mut kai, filmclub, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    sqlx::query("DELETE FROM server_bans WHERE user_id = $1")
        .bind(id_of(&kai))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE servers SET blocked_at = now(), blocked_reason = 'x' WHERE id = $1")
        .bind(filmclub)
        .execute(&pool)
        .await
        .unwrap();
    let res = report(&mut kai, filmclub, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(report_rows(&pool, filmclub).await.len(), 2);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reports_of_listings_count_against_the_report_limit(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    list(&mut ada, filmclub, "de", "Jeden Freitag ein Film.").await;
    for _ in 0..10 {
        let res = report(&mut lena, filmclub, json!({ "reason": "spam" })).await;
        assert!(res.status.is_success(), "{}", res.body);
    }
    let res = report(&mut lena, filmclub, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    assert_eq!(res.body["error"], "rate_limited");
    assert_eq!(report_rows(&pool, filmclub).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_operator_reads_the_listing_as_it_was_reported(pool: PgPool) {
    let mut state = directory_state(pool.clone());
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([
        "op@example.test".to_owned()
    ]));
    let mut op = registered(&state, "op@example.test", "Betrieb").await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let privat = create_server(&mut ada, "Privat").await;
    list(&mut ada, filmclub, "de", "Jeden Freitag ein Film.").await;
    let res = report(
        &mut lena,
        filmclub,
        json!({ "reason": "other", "details": "Wirbt für Fremdseiten." }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let filed = res.body["id"].clone();
    let res = report(&mut ada, privat, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    // The owner edits the listing afterwards; the report keeps the old one.
    list(&mut ada, filmclub, "en", "Nothing to see here.").await;

    let snapshot = json!({
        "name": "Filmclub", "icon_url": null, "banner_url": null,
        "description": "Jeden Freitag ein Film.",
        "language": "de", "topic": "other", "join_mode": "open",
        "tag": null, "tag_emoji": null, "request_prompt": null,
    });
    let res = op.send(Method::GET, "/api/operator/reports", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let reports = res.body["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["id"], filed);
    assert_eq!(reports[0]["reason"], "other");
    assert_eq!(reports[0]["details"], "Wirbt für Fremdseiten.");
    assert_eq!(reports[0]["snapshot"], snapshot);
    assert_eq!(reports[1]["server"]["id"], privat.to_string());
    assert_eq!(reports[1]["snapshot"]["name"], "Privat");
    assert!(reports[1]["snapshot"]["language"].is_null());

    // Closing the report keeps the snapshot, in the answer and the list.
    let res = op
        .send(
            Method::POST,
            &format!("/api/operator/reports/{}/resolve", filed.as_str().unwrap()),
            Some(json!({ "status": "dismissed" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["snapshot"], snapshot);
    let res = op
        .send(Method::GET, "/api/operator/reports?status=closed", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["reports"][0]["snapshot"], snapshot);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_delist_hides_the_listing_and_keeps_its_requests(pool: PgPool) {
    let mut state = directory_state(pool.clone());
    state.operators = std::sync::Arc::new(std::collections::HashSet::from([
        "op@example.test".to_owned()
    ]));
    let mut op = registered(&state, "op@example.test", "Betrieb").await;
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list_with(&mut ada, keller, "de", "request").await;
    for client in [&mut lena, &mut kai] {
        let res = ask(client, keller, "Hallo").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let res = report(&mut tom, keller, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    // The console shows the listed server under `listed`.
    let unlisted = create_server(&mut ada, "Privat").await;
    let res = op
        .send(Method::GET, "/api/operator/servers?filter=listed", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["total"], 1);
    assert_eq!(res.body["servers"][0]["id"], keller.to_string());
    assert_eq!(res.body["servers"][0]["directory"], "listed");
    let res = op.send(Method::GET, "/api/operator/servers", None).await;
    let state_of = |id: Uuid| {
        res.body["servers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id.to_string())
            .unwrap()["directory"]
            .clone()
    };
    assert_eq!(state_of(keller), "listed");
    assert_eq!(state_of(unlisted), "off");
    let res = op.send(Method::GET, "/api/operator/reports", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["reports"][0]["server"]["directory"], "listed");

    // Someone who is not an operator cannot delist.
    let res = ada
        .send(
            Method::POST,
            &format!("/api/operator/servers/{keller}/delist"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert!(listing_of(&mut tom, keller).await.is_some());

    let res = op
        .send(
            Method::POST,
            &format!("/api/operator/servers/{keller}/delist"),
            Some(json!({ "reason": "Werbung" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["directory"], "delisted");
    let res = op
        .send(Method::GET, "/api/operator/servers?filter=listed", None)
        .await;
    assert_eq!(res.body["total"], 0, "{}", res.body);

    // The listing is gone: no search, no request, no report.
    assert!(listing_of(&mut tom, keller).await.is_none());
    assert_eq!(
        ask(&mut tom, keller, "").await.status,
        StatusCode::NOT_FOUND
    );
    let res = report(&mut tom, keller, json!({ "reason": "illegal" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    // Its open report is closed as actioned.
    let rows = report_rows(&pool, keller).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].3, "actioned");
    // The owner still sees the form, delisted, and a save keeps it hidden.
    list_with(&mut ada, keller, "de", "request").await;
    assert_eq!(get_listing(&mut ada, keller).await.body["delisted"], true);
    assert!(listing_of(&mut tom, keller).await.is_none());

    // The pending requests stay: one is withdrawn, the other accepted.
    let res = queue(&mut ada, keller).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body.as_array().unwrap().len(), 2);
    let res = withdraw(&mut kai, keller).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = answer(&mut ada, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(is_member(&pool, keller, id_of(&lena)).await);
    assert!(request_rows(&pool, keller).await.is_empty());

    // The operator's relist brings the owner's listing back.
    let res = op
        .send(
            Method::POST,
            &format!("/api/operator/servers/{keller}/relist"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["directory"], "listed");
    assert_eq!(get_listing(&mut ada, keller).await.body["delisted"], false);
    let listing = listing_of(&mut tom, keller).await.expect("listed again");
    assert_eq!(listing["member_count"], 2);
    let res = report(&mut tom, keller, json!({ "reason": "illegal" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

async fn block_words(client: &mut Client, server: Uuid, words: &[&str]) {
    let res = client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/safety"),
            Some(json!({ "mention_limit": null, "blocked_name_words": words })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// GEL-154: a name with a blocked word neither joins an open server nor
/// asks to join one; a request filed before the word was blocked is still
/// the moderators' to accept.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_name_neither_joins_nor_asks(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut lena = registered(&state, "lena@example.test", "Lena Spambot").await;
    let filmclub = create_server(&mut ada, "Filmclub").await;
    let keller = create_server(&mut ada, "Modellbau-Keller").await;
    list(&mut ada, filmclub, "de", "Kino").await;
    list_with(&mut ada, keller, "de", "request").await;
    block_words(&mut ada, filmclub, &["SPAM"]).await;
    block_words(&mut ada, keller, &["bot"]).await;

    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "name_blocked");
    assert_eq!(
        res.body["message"],
        "Your name is not allowed on this server."
    );
    assert!(!is_member(&pool, filmclub, id_of(&lena)).await);
    let res = ask(&mut lena, keller, "").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "name_blocked");
    assert!(request_rows(&pool, keller).await.is_empty());

    insert_request(&pool, keller, id_of(&lena), "").await;
    let res = answer(&mut ada, keller, id_of(&lena), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(is_member(&pool, keller, id_of(&lena)).await);

    block_words(&mut ada, filmclub, &[]).await;
    let res = join(&mut lena, filmclub).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Each save of the form writes a `server.listing` entry with the fields it
/// changed (GEL-140), the first against the defaults; a save that changes
/// nothing or is refused writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn saving_the_form_is_logged(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Filmclub").await;
    invite_and_join(&mut ada, &mut bob, server).await;
    let unlisted = json!({
        "listed": false,
        "description": "",
        "language": "en",
        "join_mode": "request",
    });

    let res = put_listing(&mut bob, server, unlisted.clone()).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = put_listing(&mut ada, server, json!({ "language": "en" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    for _ in 0..2 {
        let res = put_listing(&mut ada, server, unlisted.clone()).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = put_listing(
        &mut ada,
        server,
        json!({
            "listed": true,
            "description": "Kino",
            "language": "en",
            "topic": "art",
            "join_mode": "open",
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let log = crate::server_audit::entries(&mut ada, &server.to_string(), "server").await;
    let changes: Vec<&Value> = log.iter().map(|e| &e["changes"]).collect();
    assert_eq!(
        changes,
        [
            &json!({
                "listed": { "old": false, "new": true },
                "description": { "old": "", "new": "Kino" },
                "topic": { "old": null, "new": "art" },
                "join_mode": { "old": "request", "new": "open" },
            }),
            &json!({ "language": { "old": null, "new": "en" } }),
        ]
    );
    assert!(log.iter().all(|e| e["action"] == "server.listing"));
}

/// GEL-264: a server marked "18+" leaves the directory, says so on its form,
/// and comes back only when its owner lists it again without the mark.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_adult_server_is_never_listed(pool: PgPool) {
    let state = directory_state(pool);
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    let server = create_server(&mut ada, "Filmclub").await;
    list(&mut ada, server, "de", "Kino").await;
    assert_eq!(names(&mut bob, "").await, ["Filmclub"]);

    let res = patch(&mut ada, server, json!({ "adult": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(names(&mut bob, "").await.is_empty());
    assert!(counts(&mut bob).await.is_empty());
    assert_eq!(join(&mut bob, server).await.status, StatusCode::NOT_FOUND);
    let form = get_listing(&mut ada, server).await.body;
    assert_eq!(
        (&form["adult"], &form["listed"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(form["description"], "Kino", "the form keeps the rest");
    let log = crate::server_audit::entries(&mut ada, &server.to_string(), "server").await;
    assert_eq!(
        log[0]["changes"],
        json!({
            "adult": { "old": false, "new": true },
            "listed": { "old": true, "new": false },
        })
    );

    let saved = |listed: bool| {
        json!({
            "listed": listed, "description": "Kino", "language": "de",
            "topic": "other", "join_mode": "open",
        })
    };
    let res = put_listing(&mut ada, server, saved(true)).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["listed"], "adult");
    let res = put_listing(&mut ada, server, saved(false)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = patch(&mut ada, server, json!({ "adult": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(names(&mut bob, "").await.is_empty(), "not by itself");
    list(&mut ada, server, "de", "Kino").await;
    assert_eq!(names(&mut bob, "").await, ["Filmclub"]);
}
