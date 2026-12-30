//! Incoming webhooks (GEL-337): managing them, what a post to their address
//! does and answers, whom it mentions, its limits, and what is left once one
//! is deleted.

use crate::common;
use crate::http::LogBuffer;

use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use gelabber_api::{AppState, app};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use common::Client;
use common::ws::{self, until};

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
    text: String,
    voice: String,
}

async fn place(owner: &mut Client) -> Place {
    let name = Some(json!({ "name": "Club" }));
    let made = expect(
        owner,
        StatusCode::CREATED,
        Method::POST,
        "/api/servers",
        name,
    )
    .await;
    let channel = |kind: &str| {
        let channels = made["channels"].as_array().unwrap();
        text(&channels.iter().find(|c| c["kind"] == kind).unwrap()["id"])
    };
    Place {
        server: text(&made["id"]),
        text: channel("text"),
        voice: channel("voice"),
    }
}

async fn join(owner: &mut Client, server: &str, guest: &mut Client) {
    let invites = format!("/api/servers/{server}/invites");
    let body = Some(json!({}));
    let invite = expect(owner, StatusCode::CREATED, Method::POST, &invites, body).await;
    let join = format!("/api/invites/{}/join", text(&invite["code"]));
    expect(guest, StatusCode::OK, Method::POST, &join, None).await;
}

async fn role(owner: &mut Client, server: &str, name: &str, permissions: &[&str]) -> String {
    let roles = format!("/api/servers/{server}/roles");
    let body = json!({ "name": name, "color": "blue", "permissions": permissions });
    let made = expect(owner, StatusCode::CREATED, Method::POST, &roles, Some(body)).await;
    text(&made["id"])
}

async fn give(owner: &mut Client, server: &str, user: &str, role: &str) {
    let path = format!("/api/servers/{server}/members/{user}/roles");
    let res = owner
        .send(Method::PUT, &path, Some(json!({ "role_ids": [role] })))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
}

/// Another service: it knows an address and has no session. It calls from an
/// address of its own, because Redis counts those across tests.
struct Service {
    state: AppState,
    id: String,
    path: String,
    ip: String,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

impl Service {
    fn new(state: &AppState, made: &Value) -> Self {
        let id = text(&made["id"]);
        Self {
            state: state.clone(),
            path: format!("/api/webhooks/{id}/{}", text(&made["token"])),
            id,
            ip: random_ip(),
        }
    }

    async fn send(&self, path: &str, body: impl Into<Body>) -> Answer {
        let request = Request::post(path)
            .header("x-forwarded-for", &self.ip)
            .header("content-type", "application/json")
            .body(body.into())
            .unwrap();
        let response = app(self.state.clone()).oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        Answer {
            status: parts.status,
            headers: parts.headers,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        }
    }

    async fn post(&self, body: Value) -> Answer {
        self.send(&self.path, body.to_string()).await
    }

    /// Posts `content`; the id of the message.
    async fn say(&self, content: &str) -> String {
        let answer = self.post(json!({ "content": content })).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.body);
        text(&answer.body["id"])
    }
}

fn random_ip() -> String {
    let [a, b, c, ..] = *Uuid::new_v4().as_bytes();
    format!("10.{a}.{b}.{c}")
}

fn webhooks_of(channel: &str) -> String {
    format!("/api/channels/{channel}/webhooks")
}

async fn webhook(owner: &mut Client, channel: &str, name: &str) -> Value {
    let body = Some(json!({ "name": name }));
    let path = webhooks_of(channel);
    expect(owner, StatusCode::CREATED, Method::POST, &path, body).await
}

/// The channel's messages, oldest first.
async fn messages(reader: &mut Client, channel: &str) -> Vec<Value> {
    let path = format!("/api/channels/{channel}/messages");
    let page = expect(reader, StatusCode::OK, Method::GET, &path, None).await;
    let mut messages = page["messages"].as_array().unwrap().clone();
    messages.sort_by_key(|m| text(&m["created_at"]));
    messages
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_webhook_is_managed_by_who_manages_the_server(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada).await;
    join(&mut ada, &place.server, &mut bob).await;
    let all = webhooks_of(&place.text);
    let of_server = format!("/api/servers/{}/webhooks", place.server);
    let name = || Some(json!({ "name": "CI" }));
    let forbidden = StatusCode::FORBIDDEN;

    expect(&mut bob, forbidden, Method::POST, &all, name()).await;
    expect(&mut bob, forbidden, Method::GET, &of_server, None).await;
    let voice = webhooks_of(&place.voice);
    expect(&mut ada, forbidden, Method::POST, &voice, name()).await;
    for kind in ["forum", "media"] {
        let channels = format!("/api/servers/{}/channels", place.server);
        let body = Some(json!({ "name": kind, "kind": kind }));
        let made = ada.send(Method::POST, &channels, body).await;
        let theirs = webhooks_of(&text(&made.body["id"]));
        let refused = ada.send(Method::POST, &theirs, name()).await;
        assert_eq!(refused.status, forbidden, "{kind}: {}", refused.body);
    }

    let made = webhook(&mut ada, &place.text, "CI").await;
    let token = text(&made["token"]);
    assert_eq!(made["name"], "CI");
    assert_eq!(made["channel_id"], place.text.as_str());
    assert_eq!(made["created_by"]["name"], "Ada");
    assert_eq!(made["allow_mentions"], false);
    assert_eq!(made["token_end"], token[token.len() - 4..]);

    let list = expect(&mut ada, StatusCode::OK, Method::GET, &of_server, None).await;
    assert_eq!(list[0]["id"], made["id"], "{list}");
    assert!(!list.to_string().contains(&token), "{list}");
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM webhooks")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, gelabber_api::token::hash(&token));

    let one = format!("{all}/{}", text(&made["id"]));
    let change = Some(json!({ "name": "Build", "allow_mentions": true }));
    expect(&mut bob, forbidden, Method::PATCH, &one, change.clone()).await;
    let changed = expect(&mut ada, StatusCode::OK, Method::PATCH, &one, change).await;
    assert_eq!(changed["name"], "Build");
    assert_eq!(changed["allow_mentions"], true);
    let avatar = format!("{one}/avatar");
    let (status, pictured) = ada
        .send_bytes(Method::PUT, &avatar, "image/png", PNG.to_vec())
        .await;
    assert_eq!(status, StatusCode::OK, "{pictured}");
    assert!(pictured["avatar_url"].is_string(), "{pictured}");

    let service = Service::new(&state, &made);
    service.say("done").await;
    let shown = messages(&mut bob, &place.text).await;
    assert_eq!(shown[0]["author"]["name"], "Build");
    assert_eq!(shown[0]["author"]["avatar_url"], pictured["avatar_url"]);

    let cleared = expect(&mut ada, StatusCode::OK, Method::DELETE, &avatar, None).await;
    assert_eq!(cleared["avatar_url"], Value::Null);
    let renewed = format!("{one}/token");
    expect(&mut bob, forbidden, Method::POST, &renewed, None).await;
    expect(&mut ada, StatusCode::OK, Method::POST, &renewed, None).await;
    expect(&mut bob, forbidden, Method::DELETE, &one, None).await;
    expect(&mut ada, StatusCode::NO_CONTENT, Method::DELETE, &one, None).await;
    expect(&mut ada, StatusCode::NOT_FOUND, Method::DELETE, &one, None).await;

    let path = format!("/api/servers/{}/audit?kind=server", place.server);
    let log = expect(&mut ada, StatusCode::OK, Method::GET, &path, None).await;
    let actions: Vec<&str> = log["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["action"].as_str())
        .filter_map(|action| action.strip_prefix("server.webhook_"))
        .collect();
    assert_eq!(
        actions,
        ["delete", "token", "update", "update", "update", "create"]
    );
}

/// Only this route needs neither a session nor a CSRF token.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_post_becomes_a_message_with_the_webhook_label(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let made = webhook(&mut ada, &place.text, "CI").await;
    let service = Service::new(&state, &made);
    let mut socket = ws::connect(addr, &ada).await;
    let scope = json!({ "op": "s", "s": place.server, "c": place.text });
    ws::send(&mut socket, scope).await;
    until(&mut socket, |f| f["op"] == "ok").await;

    let first = service.say("**Build** fertig").await;
    let live = until(&mut socket, |f| f["op"] == "e" && f["i"] == first.as_str()).await;
    let named = json!({ "content": "Neu", "username": "Release", "embeds": [{}] });
    let named = service.post(named).await;
    assert_eq!(named.status, StatusCode::CREATED, "{}", named.body);

    let shown = messages(&mut ada, &place.text).await;
    assert_eq!(live["d"]["author"], shown[0]["author"], "{live}");
    assert_eq!(shown[0]["content"], "**Build** fertig");
    assert_eq!(shown[0]["author"]["name"], "CI");
    assert_eq!(shown[1]["author"]["name"], "Release");
    for message in &shown {
        assert_eq!(message["author"]["id"], made["id"]);
        assert_eq!(message["author"]["webhook"], true);
        assert_eq!(message["author"]["bot"], true);
    }

    let path = format!("/api/channels/{}/messages", place.text);
    let reply = json!({ "content": "Danke", "reply_to": named.body["id"] });
    let reply = expect(
        &mut ada,
        StatusCode::CREATED,
        Method::POST,
        &path,
        Some(reply),
    )
    .await;
    assert!(
        reply.to_string().contains("Release") && reply.to_string().contains("\"webhook\":true"),
        "{reply}"
    );
    assert_eq!(reply["author"]["webhook"], Value::Null, "{reply}");

    let sibling = service.send("/api/webhooks", "{}").await;
    assert_ne!(sibling.status, StatusCode::CREATED);
    let forged = service.send(&webhooks_of(&place.text), "{}").await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN, "{}", forged.body);

    let path = format!("/api/servers/{}", place.server);
    let detail = expect(&mut ada, StatusCode::OK, Method::GET, &path, None).await;
    assert_eq!(detail["webhooks"], true);
    assert_eq!(detail["members"].as_array().unwrap().len(), 1, "{detail}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_post_that_cannot_be_a_message_says_why(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let service = Service::new(&state, &webhook(&mut ada, &place.text, "CI").await);

    for body in [
        "not json".to_owned(),
        "{}".to_owned(),
        json!({ "content": " " }).to_string(),
        json!({ "content": "x", "username": "n".repeat(33) }).to_string(),
        json!({ "content": "x", "username": "" }).to_string(),
    ] {
        let answer = service.send(&service.path, body.clone()).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{body}");
        assert!(answer.body["message"].is_string(), "{}", answer.body);
    }
    for body in [
        json!({ "content": "x".repeat(2001) }).to_string(),
        json!({ "content": "x", "embeds": "x".repeat(70_000) }).to_string(),
    ] {
        let answer = service.send(&service.path, body).await;
        assert_eq!(answer.status, StatusCode::PAYLOAD_TOO_LARGE);
    }
    let other = gelabber_api::token::generate();
    for path in [
        format!("/api/webhooks/{}/{other}", service.id),
        format!("/api/webhooks/{}/x", service.id),
        format!("/api/webhooks/{}/{other}", Uuid::new_v4()),
        format!("/api/webhooks/x/{other}"),
    ] {
        let answer = service.send(&path, r#"{"content":"x"}"#).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{path}");
    }
    assert!(messages(&mut ada, &place.text).await.is_empty());

    service.say(&"x".repeat(2000)).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_address_or_a_deletion_ends_the_old_one_at_once(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let made = webhook(&mut ada, &place.text, "CI").await;
    let old = Service::new(&state, &made);
    old.say("eins").await;

    let one = format!("{}/{}", webhooks_of(&place.text), old.id);
    let path = format!("{one}/token");
    let renewed = expect(&mut ada, StatusCode::OK, Method::POST, &path, None).await;
    let new = Service::new(&state, &renewed);
    let hello = json!({ "content": "x" });
    assert_eq!(old.post(hello.clone()).await.status, StatusCode::NOT_FOUND);
    new.say("zwei").await;

    expect(&mut ada, StatusCode::NO_CONTENT, Method::DELETE, &one, None).await;
    assert_eq!(new.post(hello).await.status, StatusCode::NOT_FOUND);

    let left = messages(&mut ada, &place.text).await;
    let contents: Vec<&Value> = left.iter().map(|m| &m["content"]).collect();
    assert_eq!(contents, ["eins", "zwei"]);
    for message in &left {
        assert_eq!(message["author"]["name"], "CI");
        assert_eq!(message["author"]["webhook"], true);
    }
}

/// `@everyone`, `@here` and roles reach people only once the webhook may
/// mention them. A single person is always reached.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_webhook_mentions_a_crowd_only_when_allowed(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada).await;
    join(&mut ada, &place.server, &mut bob).await;
    let bob_id = bob.user_id().to_owned();
    let team = role(&mut ada, &place.server, "Team", &[]).await;
    give(&mut ada, &place.server, &bob_id, &team).await;
    let made = webhook(&mut ada, &place.text, "CI").await;
    let service = Service::new(&state, &made);

    let crowd = format!("@everyone @here <@&{team}>");
    service.say(&crowd).await;
    service.say(&format!("Hallo <@{bob_id}>")).await;
    let shown = messages(&mut bob, &place.text).await;
    assert_eq!(shown[0]["mention_everyone"], false, "{}", shown[0]);
    assert_eq!(shown[0]["mentions"], json!([]), "{}", shown[0]);
    assert_eq!(shown[1]["mentions"], json!([bob_id]), "{}", shown[1]);

    let one = format!("{}/{}", webhooks_of(&place.text), service.id);
    let allow = Some(json!({ "allow_mentions": true }));
    expect(&mut ada, StatusCode::OK, Method::PATCH, &one, allow).await;
    service.say(&crowd).await;
    let shown = messages(&mut bob, &place.text).await;
    assert_eq!(shown[2]["mention_everyone"], true, "{}", shown[2]);
    assert!(shown[2].to_string().contains(&team), "{}", shown[2]);
}

/// Bob manages the server but may not mention everyone: no webhook does it
/// for him.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_mentions_a_crowd_through_a_webhook(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let mut bob = person(&state, "bob@example.com", "Bob").await;
    let place = place(&mut ada).await;
    join(&mut ada, &place.server, &mut bob).await;
    let helper = role(&mut ada, &place.server, "Helfer", &["manage_server"]).await;
    let bob_id = bob.user_id().to_owned();
    give(&mut ada, &place.server, &bob_id, &helper).await;

    let his = webhook(&mut bob, &place.text, "Seins").await;
    let all = webhooks_of(&place.text);
    let one = format!("{all}/{}", text(&his["id"]));
    let allow = || Some(json!({ "allow_mentions": true }));
    let refused = expect(
        &mut bob,
        StatusCode::FORBIDDEN,
        Method::PATCH,
        &one,
        allow(),
    )
    .await;
    assert_eq!(refused["error"], "permission_not_held", "{refused}");

    // Nor does he get the address of one that may.
    expect(&mut ada, StatusCode::OK, Method::PATCH, &one, allow()).await;
    let path = format!("{one}/token");
    let refused = expect(&mut bob, StatusCode::FORBIDDEN, Method::POST, &path, None).await;
    assert_eq!(refused["error"], "permission_not_held", "{refused}");
    let renamed = Some(json!({ "name": "Unseres", "allow_mentions": true }));
    expect(&mut bob, StatusCode::OK, Method::PATCH, &one, renamed).await;

    // A webhook's links get previews, so whoever may not embed links gets
    // no address.
    let path = format!("/api/servers/{}", place.server);
    let body = json!({ "member_permissions": ["view_channels", "send_messages"] });
    expect(&mut ada, StatusCode::OK, Method::PATCH, &path, Some(body)).await;
    let body = Some(json!({ "name": "Noch eins" }));
    expect(&mut bob, StatusCode::FORBIDDEN, Method::POST, &all, body).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn posts_are_limited_per_webhook_and_per_address(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let busy = Service::new(&state, &webhook(&mut ada, &place.text, "CI").await);
    let calm = Service::new(&state, &webhook(&mut ada, &place.text, "News").await);
    for n in 0..30 {
        busy.say(&n.to_string()).await;
    }
    let over = busy.post(json!({ "content": "x" })).await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
    assert!(over.headers.contains_key("retry-after"));
    calm.say("x").await;

    // Guessing addresses counts too.
    let guess = format!(
        "/api/webhooks/{}/{}",
        Uuid::new_v4(),
        gelabber_api::token::generate()
    );
    for _ in 0..59 {
        assert_eq!(calm.send(&guess, "{}").await.status, StatusCode::NOT_FOUND);
    }
    let over = calm.post(json!({ "content": "x" })).await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_has_ten_webhooks_and_a_server_fifty(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let name = || Some(json!({ "name": "Elf" }));
    let mut channels = vec![place.text.clone()];
    for n in 2..=6 {
        let path = format!("/api/servers/{}/channels", place.server);
        let body = Some(json!({ "name": format!("kanal-{n}"), "kind": "text" }));
        let made = expect(&mut ada, StatusCode::CREATED, Method::POST, &path, body).await;
        channels.push(text(&made["id"]));
    }
    let sixth = channels.pop().unwrap();
    for channel in &channels {
        for n in 0..10 {
            webhook(&mut ada, channel, &format!("Nr {n}")).await;
        }
        let path = webhooks_of(channel);
        let full = expect(&mut ada, StatusCode::CONFLICT, Method::POST, &path, name()).await;
        assert_eq!(full["error"], "webhooks_full", "{full}");
    }
    let path = webhooks_of(&sixth);
    expect(&mut ada, StatusCode::CONFLICT, Method::POST, &path, name()).await;

    let gone = format!("/api/channels/{}", channels[0]);
    let res = ada.send(Method::DELETE, &gone, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    webhook(&mut ada, &sixth, "Elf").await;
}

/// The access line and the webhook's own line name the webhook, never its
/// token or what it posted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_log_holds_neither_token_nor_content(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = person(&state, "ada@example.com", "Ada").await;
    let place = place(&mut ada).await;
    let made = webhook(&mut ada, &place.text, "CI").await;
    let service = Service::new(&state, &made);

    let log = LogBuffer::default();
    let _logging = log.capture();
    service.say("streng-geheim").await;
    let lines = log.lines_with(&service.id);
    assert!(
        lines
            .iter()
            .any(|line| line["webhook_id"] == service.id.as_str() && line["status"] == 201),
        "{lines:?}"
    );
    assert!(log.lines_with(&text(&made["token"])).is_empty());
    assert!(log.lines_with("streng-geheim").is_empty());
}
