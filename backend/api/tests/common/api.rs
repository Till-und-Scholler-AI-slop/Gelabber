//! The requests most tests start with: an account, a server, somebody who
//! joins it, a message. Each one fails the test when it does not succeed.

use std::fmt::Display;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};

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
