//! Bot accounts (GEL-292): creating and managing them, what their token
//! opens and what stays closed, the gateway, their rate limits, and what is
//! left once one is deleted.

use crate::common;

use std::collections::BTreeSet;
use std::path::Path;

use axum::http::header::AUTHORIZATION;
use axum::http::{Method, StatusCode};
use gelabber_api::{AppState, EventKind, publish_channel};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::ws::{self, Ws, until};
use common::{Client, Response, SESSION};

/// The head of a 64x64 PNG: all the server looks at.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";

async fn person(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn text(value: &Value) -> String {
    value.as_str().expect("a string").to_owned()
}

async fn expect(
    client: &mut Client,
    status: StatusCode,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Value {
    let res = client.send(method.clone(), path, body).await;
    assert_eq!(res.status, status, "{method} {path}: {}", res.body);
    res.body
}

struct Place {
    server: String,
    channel: String,
    voice: String,
}

async fn place(owner: &mut Client, name: &str) -> Place {
    let made = expect(
        owner,
        StatusCode::CREATED,
        Method::POST,
        "/api/servers",
        Some(json!({ "name": name })),
    )
    .await;
    let channel = |kind: &str| {
        made["channels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kind"] == kind)
            .map(|c| text(&c["id"]))
            .unwrap()
    };
    Place {
        server: text(&made["id"]),
        channel: channel("text"),
        voice: channel("voice"),
    }
}

async fn join(owner: &mut Client, server: &str, guest: &mut Client) {
    let invites = format!("/api/servers/{server}/invites");
    let invite = expect(
        owner,
        StatusCode::CREATED,
        Method::POST,
        &invites,
        Some(json!({})),
    )
    .await;
    let join = format!("/api/invites/{}/join", text(&invite["code"]));
    expect(guest, StatusCode::OK, Method::POST, &join, None).await;
}

async fn role(owner: &mut Client, server: &str, permissions: &[&str]) -> String {
    // A name holds 32 characters.
    let name: String = format!("Rolle {}", permissions.join(" "))
        .chars()
        .take(32)
        .collect();
    let made = expect(
        owner,
        StatusCode::CREATED,
        Method::POST,
        &format!("/api/servers/{server}/roles"),
        Some(json!({ "name": name.trim(), "color": "blue", "permissions": permissions })),
    )
    .await;
    text(&made["id"])
}

async fn give(actor: &mut Client, server: &str, user: &str, roles: &[&str]) -> Response {
    actor
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/members/{user}/roles"),
            Some(json!({ "role_ids": roles })),
        )
        .await
}

/// A programme with a bot's token.
struct Bot {
    id: String,
    token: String,
    client: Client,
}

impl Bot {
    async fn send(&mut self, method: Method, path: &str, body: Option<Value>) -> Response {
        let header = format!("Bot {}", self.token);
        self.client
            .send_with(method, path, body, |request| {
                request
                    .headers_mut()
                    .unwrap()
                    .insert(AUTHORIZATION, header.parse().unwrap());
            })
            .await
    }

    async fn expect(
        &mut self,
        status: StatusCode,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Value {
        let res = self.send(method.clone(), path, body).await;
        assert_eq!(res.status, status, "{method} {path}: {}", res.body);
        res.body
    }

    async fn post(&mut self, channel: &str, content: &str) -> Value {
        self.expect(
            StatusCode::CREATED,
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await
    }

    async fn connect(&self, addr: std::net::SocketAddr) -> Ws {
        ws::connect_bot(addr, "/ws", &self.token).await
    }
}

async fn bot(state: &AppState, owner: &mut Client, server: &str, name: &str) -> Bot {
    let made = expect(
        owner,
        StatusCode::CREATED,
        Method::POST,
        &format!("/api/servers/{server}/bots"),
        Some(json!({ "name": name })),
    )
    .await;
    Bot {
        id: text(&made["user_id"]),
        token: text(&made["token"]),
        client: Client::from_state(state.clone()),
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_is_created_changed_and_deleted_by_who_manages_the_server(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada, "Club").await;
    join(&mut ada, &place.server, &mut bob).await;
    let bots = format!("/api/servers/{}/bots", place.server);

    let name = Some(json!({ "name": "Wetter" }));
    expect(
        &mut bob,
        StatusCode::FORBIDDEN,
        Method::POST,
        &bots,
        name.clone(),
    )
    .await;
    expect(&mut bob, StatusCode::FORBIDDEN, Method::GET, &bots, None).await;

    let made = expect(&mut ada, StatusCode::CREATED, Method::POST, &bots, name).await;
    let token = text(&made["token"]);
    let id = text(&made["user_id"]);
    assert_eq!(made["name"], "Wetter");
    assert_eq!(made["created_by"]["name"], "Ada");
    assert_eq!(made["last_used_at"], Value::Null);

    // The token is in this one answer: the list and the database hold no
    // way back to it.
    let list = expect(&mut ada, StatusCode::OK, Method::GET, &bots, None).await;
    assert_eq!(list[0]["user_id"], id.as_str());
    assert!(!list.to_string().contains(&token), "{list}");
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM bot_tokens")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, gelabber_api::token::hash(&token));

    let one = format!("{bots}/{id}");
    let renamed = expect(
        &mut ada,
        StatusCode::OK,
        Method::PATCH,
        &one,
        Some(json!({ "name": "Wetterfrosch" })),
    )
    .await;
    assert_eq!(renamed["name"], "Wetterfrosch");
    let (status, pictured) = ada
        .send_bytes(
            Method::PUT,
            &format!("{one}/avatar"),
            "image/png",
            PNG.to_vec(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{pictured}");
    assert!(pictured["avatar_url"].is_string(), "{pictured}");
    let cleared = expect(
        &mut ada,
        StatusCode::OK,
        Method::DELETE,
        &format!("{one}/avatar"),
        None,
    )
    .await;
    assert_eq!(cleared["avatar_url"], Value::Null);
    let helper = role(&mut ada, &place.server, &["pin_messages"]).await;
    let given = give(&mut ada, &place.server, &id, &[&helper]).await;
    assert!(given.status.is_success(), "{}", given.body);
    let list = expect(&mut ada, StatusCode::OK, Method::GET, &bots, None).await;
    assert_eq!(list[0]["role_ids"], json!([helper]));

    expect(&mut bob, StatusCode::FORBIDDEN, Method::DELETE, &one, None).await;
    expect(&mut ada, StatusCode::NO_CONTENT, Method::DELETE, &one, None).await;
    expect(&mut ada, StatusCode::NOT_FOUND, Method::DELETE, &one, None).await;
    let list = expect(&mut ada, StatusCode::OK, Method::GET, &bots, None).await;
    assert_eq!(list, json!([]));

    let log = expect(
        &mut ada,
        StatusCode::OK,
        Method::GET,
        &format!("/api/servers/{}/audit?kind=server", place.server),
        None,
    )
    .await;
    let bot_actions: Vec<&str> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["action"].as_str())
        .filter(|action| action.starts_with("server.bot_"))
        .collect();
    assert_eq!(
        bot_actions,
        [
            "server.bot_delete",
            "server.bot_update",
            "server.bot_update",
            "server.bot_update",
            "server.bot_create",
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_has_ten_bots_at_most(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let bots = format!("/api/servers/{}/bots", place.server);
    let mut last = String::new();
    for n in 0..10 {
        last = bot(&state, &mut ada, &place.server, &format!("Bot {n}"))
            .await
            .id;
    }
    let name = Some(json!({ "name": "Elf" }));
    let full = expect(
        &mut ada,
        StatusCode::CONFLICT,
        Method::POST,
        &bots,
        name.clone(),
    )
    .await;
    assert_eq!(full["error"], "bots_full", "{full}");
    expect(
        &mut ada,
        StatusCode::NO_CONTENT,
        Method::DELETE,
        &format!("{bots}/{last}"),
        None,
    )
    .await;
    expect(&mut ada, StatusCode::CREATED, Method::POST, &bots, name).await;
}

/// Bob manages the server with a role in the middle: he gives a bot no role
/// from above it, and gets no token that does or reads more than he does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_gains_rights_through_a_bot(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada, "Club").await;
    join(&mut ada, &place.server, &mut bob).await;
    // The newer role is the lower one.
    let high = role(&mut ada, &place.server, &["manage_messages"]).await;
    let middle = role(&mut ada, &place.server, &["manage_server"]).await;
    let low = role(&mut ada, &place.server, &["pin_messages"]).await;
    let bob_id = bob.user_id().to_owned();
    assert!(
        give(&mut ada, &place.server, &bob_id, &[&middle])
            .await
            .status
            .is_success()
    );

    let helper = bot(&state, &mut bob, &place.server, "Helfer").await;
    let refused = give(&mut bob, &place.server, &helper.id, &[&high]).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);

    let token = format!("/api/servers/{}/bots/{}/token", place.server, helper.id);
    // A role below Bob's with a flag he does not have.
    assert!(
        give(&mut ada, &place.server, &helper.id, &[&low])
            .await
            .status
            .is_success()
    );
    let refused = expect(&mut bob, StatusCode::FORBIDDEN, Method::POST, &token, None).await;
    assert_eq!(refused["error"], "permission_not_held", "{refused}");
    // A bot ranked above him is not his to change.
    assert!(
        give(&mut ada, &place.server, &helper.id, &[&high])
            .await
            .status
            .is_success()
    );
    let refused = expect(&mut bob, StatusCode::FORBIDDEN, Method::POST, &token, None).await;
    assert_eq!(refused["error"], "role_hierarchy", "{refused}");
    expect(&mut ada, StatusCode::OK, Method::POST, &token, None).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_works_in_its_channels(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    let messages = format!("/api/channels/{}/messages", place.channel);

    let servers = bot
        .expect(StatusCode::OK, Method::GET, "/api/servers", None)
        .await;
    assert_eq!(servers.as_array().unwrap().len(), 1, "{servers}");
    let detail = format!("/api/servers/{}", place.server);
    let detail = bot.expect(StatusCode::OK, Method::GET, &detail, None).await;
    let flags: Vec<(&str, bool)> = detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["name"].as_str().unwrap(), m["bot"].as_bool().unwrap()))
        .collect();
    assert!(
        flags.contains(&("Ada", false)) && flags.contains(&("Wetter", true)),
        "{flags:?}"
    );

    let sent = bot.post(&place.channel, "Morgen Regen").await;
    let id = text(&sent["id"]);
    let edited = bot
        .expect(
            StatusCode::OK,
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "Morgen Sonne" })),
        )
        .await;
    assert_eq!(edited["content"], "Morgen Sonne");

    let mine = expect(
        &mut ada,
        StatusCode::CREATED,
        Method::POST,
        &messages,
        Some(json!({ "content": "Danke", "reply_to": id })),
    )
    .await;
    assert_eq!(mine["reply"]["author"]["bot"], true, "{mine}");
    let theirs = text(&mine["id"]);
    let history = bot
        .expect(StatusCode::OK, Method::GET, &messages, None)
        .await;
    let labels: Vec<(&str, &Value)> = history["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["content"].as_str().unwrap(), &m["author"]["bot"]))
        .collect();
    assert_eq!(
        labels,
        [("Morgen Sonne", &json!(true)), ("Danke", &Value::Null)]
    );

    let thumbs = format!("/api/messages/{theirs}/reactions/%F0%9F%91%8D");
    let reacted = bot.send(Method::PUT, &thumbs, None).await;
    assert!(reacted.status.is_success(), "{}", reacted.body);
    let taken = bot.send(Method::DELETE, &thumbs, None).await;
    assert!(taken.status.is_success(), "{}", taken.body);

    // Pins and other people's messages: what the roles say, and for
    // deleting not even then.
    let pin = format!("/api/channels/{}/pins/{theirs}", place.channel);
    bot.expect(StatusCode::FORBIDDEN, Method::PUT, &pin, None)
        .await;
    let strong = role(
        &mut ada,
        &place.server,
        &["pin_messages", "manage_messages"],
    )
    .await;
    assert!(
        give(&mut ada, &place.server, &bot.id, &[&strong])
            .await
            .status
            .is_success()
    );
    let pinned = bot.send(Method::PUT, &pin, None).await;
    assert!(pinned.status.is_success(), "{}", pinned.body);
    let unpinned = bot.send(Method::DELETE, &pin, None).await;
    assert!(unpinned.status.is_success(), "{}", unpinned.body);
    bot.expect(
        StatusCode::FORBIDDEN,
        Method::DELETE,
        &format!("/api/messages/{theirs}"),
        None,
    )
    .await;
    bot.expect(
        StatusCode::NO_CONTENT,
        Method::DELETE,
        &format!("/api/messages/{id}"),
        None,
    )
    .await;

    let used: Value = expect(
        &mut ada,
        StatusCode::OK,
        Method::GET,
        &format!("/api/servers/{}/bots", place.server),
        None,
    )
    .await;
    assert!(used[0]["last_used_at"].is_string(), "{used}");
}

/// Every route a token opens answers a bot in another server, and in a
/// channel its roles do not show, as it answers a person who is not in it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_reaches_nothing_outside_its_server_and_roles(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let home = place(&mut ada, "Club").await;
    let other = place(&mut ada, "Anderswo").await;
    let mut bot = bot(&state, &mut ada, &home.server, "Wetter").await;
    let inner = role(&mut ada, &home.server, &[]).await;
    let hidden = expect(
        &mut ada,
        StatusCode::CREATED,
        Method::POST,
        &format!("/api/servers/{}/channels", home.server),
        Some(json!({ "name": "intern", "kind": "text", "role_ids": [inner] })),
    )
    .await;
    let hidden = text(&hidden["id"]);

    let away = format!("/api/servers/{}", other.server);
    bot.expect(StatusCode::NOT_FOUND, Method::GET, &away, None)
        .await;
    for channel in [&other.channel, &hidden] {
        let messages = format!("/api/channels/{channel}/messages");
        let written = expect(
            &mut ada,
            StatusCode::CREATED,
            Method::POST,
            &messages,
            Some(json!({ "content": "Unter uns" })),
        )
        .await;
        let message = format!("/api/messages/{}", text(&written["id"]));
        let reaction = format!("{message}/reactions/%F0%9F%91%8D");
        let pins = format!("/api/channels/{channel}/pins");
        let pin = format!("{pins}/{}", text(&written["id"]));
        let content = Some(json!({ "content": "Hallo" }));
        for (method, path, body) in [
            (Method::GET, &messages, None),
            (Method::POST, &messages, content.clone()),
            (Method::PATCH, &message, content),
            (Method::DELETE, &message, None),
            (Method::PUT, &reaction, None),
            (Method::DELETE, &reaction, None),
            (Method::GET, &pins, None),
            (Method::PUT, &pin, None),
            (Method::DELETE, &pin, None),
        ] {
            bot.expect(StatusCode::NOT_FOUND, method, path, body).await;
        }
    }
}

/// The routes a bot's token opens, as `docs/native/bot-api.md` lists them.
const OPEN: [(&str, &str); 12] = [
    ("GET", "/ws"),
    ("GET", "/api/servers"),
    ("GET", "/api/servers/{id}"),
    ("GET", "/api/channels/{id}/messages"),
    ("POST", "/api/channels/{id}/messages"),
    ("PATCH", "/api/messages/{id}"),
    ("DELETE", "/api/messages/{id}"),
    ("PUT", "/api/messages/{id}/reactions/{emoji}"),
    ("DELETE", "/api/messages/{id}/reactions/{emoji}"),
    ("GET", "/api/channels/{id}/pins"),
    ("PUT", "/api/channels/{id}/pins/{message_id}"),
    ("DELETE", "/api/channels/{id}/pins/{message_id}"),
];

/// Every path given to `.route(` in the sources.
fn routes() -> BTreeSet<String> {
    fn read(dir: &Path, found: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for call in source.split(".route(").skip(1) {
                    let route = call
                        .trim_start()
                        .strip_prefix('"')
                        .and_then(|rest| rest.split('"').next())
                        .unwrap_or_else(|| {
                            panic!("{}: write the path of a route as a literal", path.display())
                        });
                    found.insert(route.to_owned());
                }
            }
        }
    }
    let mut found = BTreeSet::new();
    read(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    found
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_other_route_answers_403_to_a_bot(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    // The strongest bot: its roles open none of these.
    let all = role(&mut ada, &place.server, &["administrator"]).await;
    let given = give(&mut ada, &place.server, &bot.id, &[&all]).await;
    assert!(given.status.is_success(), "{}", given.body);

    let routes = routes();
    for (_, path) in OPEN {
        assert!(routes.contains(path), "no route {path}");
    }
    assert!(routes.len() > 200, "{} routes found", routes.len());
    let mut wrong = Vec::new();
    for route in &routes {
        let path: String = route
            .split('/')
            .map(|part| match part {
                "{id}" if route.starts_with("/api/servers/") => place.server.as_str(),
                "{id}" if route.starts_with("/api/channels/") => place.channel.as_str(),
                part if part.starts_with('{') => bot.id.as_str(),
                part => part,
            })
            .collect::<Vec<_>>()
            .join("/");
        for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"] {
            if OPEN.contains(&(method, route.as_str())) {
                continue;
            }
            let header = format!("Bot {}", bot.token);
            let (status, _, _) = bot
                .client
                .send_raw_with(method.parse().unwrap(), &path, None, |request| {
                    request
                        .headers_mut()
                        .unwrap()
                        .insert(AUTHORIZATION, header.parse().unwrap());
                })
                .await;
            if status != StatusCode::FORBIDDEN {
                wrong.push(format!("{method} {route}: {status}"));
            }
        }
    }
    assert!(wrong.is_empty(), "open to bots: {wrong:#?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_token_goes_alone_and_only_while_it_is_valid(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut bot = bot(&state, &mut ada, &place.server, "Wetter").await;

    bot.client
        .jar
        .insert(SESSION.to_owned(), ada.jar[SESSION].clone());
    bot.expect(StatusCode::BAD_REQUEST, Method::GET, "/api/servers", None)
        .await;
    bot.client.jar.clear();
    // No CSRF token went with this one, nor has any other request here.
    bot.post(&place.channel, "Hallo").await;

    let bots = format!("/api/servers/{}/bots", place.server);
    let one = format!("{bots}/{}", bot.id);
    let new = expect(
        &mut ada,
        StatusCode::OK,
        Method::POST,
        &format!("{one}/token"),
        None,
    )
    .await;
    bot.expect(StatusCode::UNAUTHORIZED, Method::GET, "/api/servers", None)
        .await;
    bot.token = text(&new["token"]);
    bot.expect(StatusCode::OK, Method::GET, "/api/servers", None)
        .await;

    expect(&mut ada, StatusCode::NO_CONTENT, Method::DELETE, &one, None).await;
    bot.expect(StatusCode::UNAUTHORIZED, Method::GET, "/api/servers", None)
        .await;
    let history = format!("/api/channels/{}/messages", place.channel);
    let history = expect(&mut ada, StatusCode::OK, Method::GET, &history, None).await;
    assert_eq!(
        history["messages"][0]["author"]["name"], "Wetter",
        "{history}"
    );
    assert_eq!(history["messages"][0]["author"]["bot"], true, "{history}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_befriends_messages_or_removes_a_bot_as_a_person(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    let user = Some(json!({ "user_id": bot.id }));

    expect(
        &mut ada,
        StatusCode::NOT_FOUND,
        Method::POST,
        "/api/friends/requests",
        user.clone(),
    )
    .await;
    let dm = ada.send(Method::POST, "/api/dms", user.clone()).await;
    assert!(dm.status.is_client_error(), "{} {}", dm.status, dm.body);
    for action in ["kick", "ban"] {
        let path = format!("/api/servers/{}/{action}", place.server);
        expect(
            &mut ada,
            StatusCode::FORBIDDEN,
            Method::POST,
            &path,
            user.clone(),
        )
        .await;
    }
    let transfer = format!("/api/servers/{}/transfer", place.server);
    let handed = ada.send(Method::POST, &transfer, user).await;
    assert!(
        handed.status.is_client_error(),
        "{} {}",
        handed.status,
        handed.body
    );
}

/// The directory, invites and the account's own list count people.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_counts_leave_bots_out(pool: PgPool) {
    let state = crate::directory::directory_state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada, "Club").await;
    bot(&state, &mut ada, &place.server, "Wetter").await;

    let invites = format!("/api/servers/{}/invites", place.server);
    let invite = expect(
        &mut ada,
        StatusCode::CREATED,
        Method::POST,
        &invites,
        Some(json!({})),
    )
    .await;
    let shown = format!("/api/invites/{}", text(&invite["code"]));
    let shown = expect(&mut bob, StatusCode::OK, Method::GET, &shown, None).await;
    assert_eq!(shown["server"]["member_count"], 1, "{shown}");

    crate::directory::list(&mut ada, place.server.parse().unwrap(), "de", "Ein Verein.").await;
    let found = crate::directory::search(&mut bob, "").await;
    assert_eq!(
        found.body["listings"][0]["member_count"], 1,
        "{}",
        found.body
    );
}

/// The owner's statistics (GEL-288) count people: neither a bot nor what it
/// wrote.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_statistics_leave_bots_out(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut wetter = bot(&state, &mut ada, &place.server, "Wetter").await;
    let messages = format!("/api/channels/{}/messages", place.channel);
    for _ in 0..3 {
        let body = Some(json!({"content": "Regen"}));
        wetter
            .expect(StatusCode::CREATED, Method::POST, &messages, body)
            .await;
    }

    let path = format!("/api/servers/{}/stats", place.server);
    let stats = expect(&mut ada, StatusCode::OK, Method::GET, &path, None).await;
    let week = &stats["weeks"][0];
    assert_eq!(week["active_members"], 0, "{stats}");
    assert_eq!(week["joins"], 0, "{stats}");
    assert_eq!(stats["text_channels"], json!([]), "{stats}");

    let gone = format!("/api/servers/{}/bots/{}", place.server, wetter.id);
    expect(
        &mut ada,
        StatusCode::NO_CONTENT,
        Method::DELETE,
        &gone,
        None,
    )
    .await;
    let stats = expect(&mut ada, StatusCode::OK, Method::GET, &path, None).await;
    assert_eq!(stats["weeks"][0]["leaves"], 0, "{stats}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_has_its_own_message_limit(pool: PgPool) {
    let state = common::state_with(pool, &[("API_RATE_MSG_PER_MIN", "2")]);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut one = bot(&state, &mut ada, &place.server, "Eins").await;
    let mut two = bot(&state, &mut ada, &place.server, "Zwei").await;
    let messages = format!("/api/channels/{}/messages", place.channel);

    one.post(&place.channel, "a").await;
    one.post(&place.channel, "b").await;
    let over = one
        .send(Method::POST, &messages, Some(json!({ "content": "c" })))
        .await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
    assert!(over.headers.contains_key("retry-after"));
    two.post(&place.channel, "a").await;
    let hers = Some(json!({ "content": "a" }));
    expect(&mut ada, StatusCode::CREATED, Method::POST, &messages, hers).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_hears_its_server_on_the_gateway_and_nothing_else(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let home = place(&mut ada, "Club").await;
    let other = place(&mut ada, "Anderswo").await;
    let bot = bot(&state, &mut ada, &home.server, "Wetter").await;
    let mut hers = ws::connect(addr, &ada).await;
    ws::send(&mut hers, json!({ "op": "s", "s": home.server })).await;
    until(&mut hers, |f| f["op"] == "ok").await;

    let mut socket = bot.connect(addr).await;
    let scope = json!({ "op": "s", "s": home.server, "c": home.channel });
    ws::send(&mut socket, scope).await;
    let frames = frames_until(&mut socket, |f| f["op"] == "ok").await;
    assert!(
        frames.iter().all(|f| f["op"] == "ok" || f["op"] == "h"),
        "{frames:?}"
    );
    let (server, channel): (Uuid, Uuid) =
        (home.server.parse().unwrap(), home.channel.parse().unwrap());
    publish_channel(
        &state,
        server,
        channel,
        EventKind::C,
        None,
        Some(json!({ "x": 1 })),
    )
    .await
    .unwrap();
    until(&mut socket, |f| f["op"] == "e").await;

    ws::send(
        &mut socket,
        json!({ "op": "s", "s": other.server, "c": other.channel }),
    )
    .await;
    let refused = until(&mut socket, |f| f["op"] == "err").await;
    assert_eq!(refused["s"], other.server.as_str(), "{refused}");
    for frame in [
        json!({ "op": "sig", "s": home.server, "c": home.voice, "t": "j" }),
        json!({ "op": "p", "st": "o" }),
    ] {
        ws::send(&mut socket, frame).await;
        let refused = until(&mut socket, |f| f["op"] == "err").await;
        assert_eq!(refused["e"], "forbidden", "{refused}");
    }

    // The bot is online for nobody.
    publish_channel(
        &state,
        server,
        channel,
        EventKind::C,
        None,
        Some(json!({ "x": 2 })),
    )
    .await
    .unwrap();
    until(&mut socket, |f| f["op"] == "e").await;
    let online = ws::within(&mut hers, std::time::Duration::from_millis(300), |f| {
        f["op"] == "p" && f.to_string().contains(&bot.id)
    })
    .await;
    assert_eq!(online, None);
}

/// A bot has no route to the events (GEL-280), so it hears nothing of them,
/// live or on catching up.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_hears_nothing_of_events(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    let mut socket = bot.connect(addr).await;
    ws::send(&mut socket, json!({ "op": "s", "s": place.server })).await;
    let start = until(&mut socket, |f| f["op"] == "ok").await;

    let event = json!({
        "title": "Spieleabend",
        "channel_id": place.voice,
        "starts_at": chrono::Utc::now() + chrono::TimeDelta::hours(1),
    });
    let events = format!("/api/servers/{}/events", place.server);
    expect(
        &mut ada,
        StatusCode::CREATED,
        Method::POST,
        &events,
        Some(event),
    )
    .await;
    let changed = json!({ "k": "ev" });
    let server = place.server.parse().unwrap();
    let live = ws::server_deltas(&state, &mut socket, server).await;
    assert!(!live.contains(&changed), "{live:?}");

    let mut back = bot.connect(addr).await;
    let again = json!({ "op": "s", "s": place.server, "n": start["n"], "ep": start["ep"] });
    ws::send(&mut back, again).await;
    let missed = frames_until(&mut back, |f| f["op"] == "ok").await;
    assert!(missed.iter().any(|f| f["op"] == "e"), "{missed:?}");
    assert!(missed.iter().all(|f| f["d"] != changed), "{missed:?}");
}

/// What `docs/native/bot-api.md` says about writing in a forum (GEL-272), a
/// media channel (GEL-276), their posts and a channel the bot does not see.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bot_writes_in_open_posts_it_sees_and_nowhere_else_in_a_forum(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    let mut create = async |method: Method, path: String, body: Value| {
        let res = ada.send(method, &path, Some(body)).await;
        assert!(res.status.is_success(), "{path}: {}", res.body);
        res.body
    };
    let channels = format!("/api/servers/{}/channels", place.server);
    let mut made = Vec::new();
    for body in [
        json!({ "name": "hilfe", "kind": "forum" }),
        json!({ "name": "fotos", "kind": "media" }),
        json!({ "name": "vorstand", "kind": "forum", "limited": true }),
    ] {
        made.push(text(
            &create(Method::POST, channels.clone(), body).await["id"],
        ));
    }
    let [forum, media, hidden] = <[String; 3]>::try_from(made).unwrap();
    let mut open = async |forum: &str| {
        let body = json!({ "title": "Drucker klemmt", "content": "Papierstau" });
        let posts = format!("/api/channels/{forum}/posts");
        text(&create(Method::POST, posts, body).await["id"])
    };
    let [post, closed, unseen] = [open(&forum).await, open(&forum).await, open(&hidden).await];
    let close = json!({ "closed": true });
    create(Method::PATCH, format!("/api/posts/{closed}"), close).await;

    let server = format!("/api/servers/{}", place.server);
    let detail = bot.expect(StatusCode::OK, Method::GET, &server, None).await;
    let listed = detail["channels"].as_array().unwrap().iter();
    let listed: Vec<&str> = listed
        .filter_map(|channel| channel["id"].as_str())
        .collect();
    for (channel, seen) in [(&forum, true), (&media, true), (&hidden, false)] {
        assert_eq!(listed.contains(&channel.as_str()), seen, "{detail}");
    }

    let mut write = async |channel: &str| {
        let messages = format!("/api/channels/{channel}/messages");
        let body = Some(json!({ "content": "Klappe auf" }));
        let res = bot.send(Method::POST, &messages, body).await;
        (res.status, res.body["error"].as_str().map(str::to_owned))
    };
    let refused = |status, error: &str| (status, Some(error.to_owned()));
    assert_eq!(write(&post).await, (StatusCode::CREATED, None));
    for channel in [&forum, &media] {
        let answer = write(channel).await;
        assert_eq!(answer, refused(StatusCode::FORBIDDEN, "forbidden"));
    }
    let answer = write(&closed).await;
    assert_eq!(answer, refused(StatusCode::CONFLICT, "post_closed"));
    for channel in [&hidden, &unseen] {
        let answer = write(channel).await;
        assert_eq!(answer, refused(StatusCode::NOT_FOUND, "not_found"));
    }
}

async fn frames_until(ws: &mut Ws, last: impl Fn(&Value) -> bool) -> Vec<Value> {
    let mut frames = Vec::new();
    loop {
        let frame = ws::recv(ws).await;
        let done = last(&frame);
        frames.push(frame);
        if done {
            return frames;
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_token_and_a_deletion_end_the_bots_sockets(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada, "Club").await;
    let mut bot = bot(&state, &mut ada, &place.server, "Wetter").await;
    let one = format!("/api/servers/{}/bots/{}", place.server, bot.id);

    let mut socket = bot.connect(addr).await;
    ws::registered(&mut socket).await;
    let new = expect(
        &mut ada,
        StatusCode::OK,
        Method::POST,
        &format!("{one}/token"),
        None,
    )
    .await;
    assert_eq!(
        ws::close_frame(&mut socket).await,
        Some((4401, "signed_out".to_owned()))
    );

    bot.token = text(&new["token"]);
    let mut socket = bot.connect(addr).await;
    ws::registered(&mut socket).await;
    expect(&mut ada, StatusCode::NO_CONTENT, Method::DELETE, &one, None).await;
    assert_eq!(
        ws::close_frame(&mut socket).await,
        Some((4401, "deleted".to_owned()))
    );

    let mut last = self::bot(&state, &mut ada, &place.server, "Letzter").await;
    last.post(&place.channel, "Bis bald").await;
    let mut socket = last.connect(addr).await;
    ws::registered(&mut socket).await;
    let server = format!("/api/servers/{}", place.server);
    expect(
        &mut ada,
        StatusCode::NO_CONTENT,
        Method::DELETE,
        &server,
        None,
    )
    .await;
    assert_eq!(
        ws::close_frame(&mut socket).await,
        Some((4401, "deleted".to_owned()))
    );
    last.expect(StatusCode::UNAUTHORIZED, Method::GET, "/api/servers", None)
        .await;
}
