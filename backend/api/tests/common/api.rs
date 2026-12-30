//! The requests most tests start with: an account, a server, somebody who
//! joins it, a message. Each one fails the test when it does not succeed.

use std::fmt::Display;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_shared::ticket::redis_key;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::Client;

/// The password of every account made here.
pub const PASSWORD: &str = "test-pass-123";

/// A browser on `state` signed in to a new account.
pub async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// [`registered`] with the address `<name>@example.com`.
pub async fn person(state: &AppState, name: &str) -> Client {
    let email = format!("{}@example.com", name.to_lowercase());
    registered(state, &email, name).await
}

/// Ada (`owner@example.com`) and Bob (`member@example.com`) on one database.
pub async fn two_users(pool: PgPool) -> (Client, Client) {
    let owner = registered(&super::state(pool.clone()), "owner@example.com", "Ada").await;
    let member = registered(&super::state(pool), "member@example.com", "Bob").await;
    (owner, member)
}

/// A new server of `owner`'s, as the answer describes it.
pub async fn create_server(owner: &mut Client, name: &str) -> Value {
    let body = json!({ "name": name });
    let res = owner.send(Method::POST, "/api/servers", Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// The first text channel of the `server` that [`create_server`] returned.
pub fn text_channel_id(server: &Value) -> String {
    let channels = server["channels"].as_array().unwrap();
    let text = channels.iter().find(|channel| channel["kind"] == "text");
    text.expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The code of a new invite to `server`.
pub async fn invite(owner: &mut Client, server: impl Display) -> String {
    let path = format!("/api/servers/{server}/invites");
    let res = owner.send(Method::POST, &path, Some(json!({}))).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

/// `client` joins the server of the invite `code`.
pub async fn join_by_code(client: &mut Client, code: &str) {
    let path = format!("/api/invites/{code}/join");
    let res = client.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// `client` joins `server` through a fresh invite of `owner`'s.
pub async fn join(owner: &mut Client, client: &mut Client, server: impl Display) {
    let code = invite(owner, server).await;
    join_by_code(client, &code).await;
}

/// Ada's server "Club" with Bob in it.
pub struct World {
    pub ada: Client,
    pub bob: Client,
    pub server: String,
    /// The server's text channel.
    pub channel: String,
}

pub async fn world(state: &AppState) -> World {
    let mut ada = person(state, "Ada").await;
    let mut bob = person(state, "Bob").await;
    let made = create_server(&mut ada, "Club").await;
    let server = made["id"].as_str().unwrap().to_owned();
    join(&mut ada, &mut bob, &server).await;
    World {
        ada,
        bob,
        channel: text_channel_id(&made),
        server,
    }
}

/// The id of a new channel of `kind` ("text" or "voice").
pub async fn new_channel(
    client: &mut Client,
    server: impl Display,
    name: &str,
    kind: &str,
) -> String {
    let path = format!("/api/servers/{server}/channels");
    let body = json!({ "name": name, "kind": kind });
    let res = client.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

/// Posts `content` and returns the created message.
pub async fn post_message(client: &mut Client, channel: impl Display, content: &str) -> Value {
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": content });
    let res = client.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// [`post_message`], but only the id of the message.
pub async fn post_for_id(client: &mut Client, channel: impl Display, content: &str) -> String {
    let message = post_message(client, channel, content).await;
    message["id"].as_str().unwrap().to_owned()
}

/// The newest page of `channel` as `client` reads it, oldest message first.
pub async fn history(client: &mut Client, channel: impl Display) -> Vec<Value> {
    let path = format!("/api/channels/{channel}/messages");
    let res = client.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["messages"].as_array().unwrap().clone()
}

/// The answer to a request that must succeed.
pub async fn ok(
    client: &mut Client,
    method: Method,
    path: impl AsRef<str>,
    body: impl Into<Option<Value>>,
) -> Value {
    let path = path.as_ref();
    let res = client.send(method.clone(), path, body.into()).await;
    assert!(
        res.status.is_success(),
        "{method} {path}: {} {}",
        res.status,
        res.body
    );
    res.body
}

/// The answer to a request that must end with `status`.
pub async fn expect(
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

/// The claim of a media ticket `client` gets for `room`, read back from Redis.
pub async fn ticket_claim(client: &mut Client, room: impl Display) -> Value {
    let path = format!("/api/channels/{room}/media-ticket");
    let res = client.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let key = redis_key(res.body["ticket"].as_str().unwrap());
    let raw = super::redis_get(key).await.expect("ticket in Redis");
    serde_json::from_str(&raw).unwrap()
}

/// `client`'s session, in a browser on another state of the same database.
pub fn moved(client: &Client, state: &AppState) -> Client {
    let mut moved = Client::from_state(state.clone());
    moved.jar = client.jar.clone();
    moved.csrf = client.csrf.clone();
    moved.user_id = client.user_id.clone();
    moved
}

/// The member list's row of `user` in `server`, as `viewer` reads it.
pub async fn member_row(viewer: &mut Client, server: impl Display, user: &str) -> Value {
    let path = format!("/api/servers/{server}");
    let detail = ok(viewer, Method::GET, &path, None).await;
    let members = detail["members"].as_array().unwrap();
    let row = members.iter().find(|member| member["user_id"] == user);
    row.unwrap_or_else(|| panic!("{user} not listed: {detail}"))
        .clone()
}

/// The permissions every member of a new server has.
pub fn default_member_permissions() -> Value {
    json!([
        "view_channels",
        "create_invites",
        "send_messages",
        "send_files",
        "add_reactions",
        "embed_links",
        "read_history",
        "join_voice",
        "speak",
        "camera",
        "voice_activity",
        "go_live",
    ])
}

/// Sets the roles `member` holds in `server`.
pub async fn set_roles(owner: &mut Client, server: impl Display, member: &str, roles: Value) {
    let path = format!("/api/servers/{server}/members/{member}/roles");
    let body = json!({ "role_ids": roles });
    let res = owner.send(Method::PUT, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// A new role `name` with `permissions`, below the roles before it, as the
/// only one `member` holds; its id.
pub async fn give_role(
    owner: &mut Client,
    server: impl Display,
    member: &str,
    name: &str,
    permissions: Value,
) -> String {
    let path = format!("/api/servers/{server}/roles");
    let body = json!({ "name": name, "color": "blue", "permissions": permissions });
    let res = owner.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let role = res.body["id"].as_str().unwrap().to_owned();
    set_roles(owner, server, member, json!([role])).await;
    role
}

/// Lists `server` in the directory, with how people join it.
pub async fn list_in_directory(client: &mut Client, server: impl Display, join_mode: &str) {
    let path = format!("/api/servers/{server}/listing");
    let body = json!({
        "listed": true,
        "description": "Kommt vorbei.",
        "language": "de",
        "topic": "other",
        "join_mode": join_mode,
    });
    let res = client.send(Method::PUT, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}
