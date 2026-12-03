//! A voice channel's chat (GEL-211): the message routes, read state,
//! notification settings and gateway events of a text channel, for members
//! who see the voice channel, whether they may join the call or not.

mod common;

use axum::http::header::USER_AGENT;
use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, until, until_skipping};

async fn registered(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "password123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The owner Ada and the member Bob in a server with one text channel and
/// the voice channel "Lounge".
struct Team {
    ada: Client,
    bob: Client,
    server: String,
    text: String,
    voice: String,
}

async fn team(state: &AppState) -> Team {
    let mut ada = registered(state, "Ada").await;
    let mut bob = registered(state, "Bob").await;
    let res = ada
        .send(Method::POST, "/api/servers", Some(json!({"name": "Team"})))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    let text = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let joined = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    let voice = voice_channel(&mut ada, &server, "Lounge", json!([])).await;
    Team {
        ada,
        bob,
        server,
        text,
        voice,
    }
}

async fn voice_channel(owner: &mut Client, server: &str, name: &str, roles: Value) -> String {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({"name": name, "kind": "voice", "role_ids": roles})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn post(client: &mut Client, channel: &str, body: Value) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn say(client: &mut Client, channel: &str, text: &str) -> Value {
    post(client, channel, json!({"content": text})).await
}

async fn history(client: &mut Client, channel: &str) -> common::Response {
    client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await
}

async fn unread(client: &mut Client) -> Vec<Value> {
    let res = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body.as_array().unwrap().clone()
}

fn row<'a>(rows: &'a [Value], channel: &str) -> Option<&'a Value> {
    rows.iter().find(|r| r["channel_id"] == channel)
}

async fn member_permissions(owner: &mut Client, server: &str, permissions: Value) {
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"member_permissions": permissions})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// History, reply, reaction, edit, search, context and delete, on the
/// routes a text channel has.
#[sqlx::test]
async fn a_voice_channel_has_a_chat_like_a_text_channel(pool: PgPool) {
    let state = common::state(pool);
    let Team {
        mut ada,
        mut bob,
        voice,
        ..
    } = team(&state).await;

    let first = say(&mut ada, &voice, "Der Link zum Stream: rot").await;
    assert_eq!(first["channel_id"], voice.as_str());
    let first_id = first["id"].as_str().unwrap();
    let answer = post(
        &mut bob,
        &voice,
        json!({"content": "danke", "reply_to": first_id}),
    )
    .await;
    assert_eq!(answer["reply"]["id"], first_id, "{answer}");
    assert_eq!(answer["author"]["name"], "Bob");

    let page = history(&mut bob, &voice).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let contents: Vec<&str> = page.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(contents, ["Der Link zum Stream: rot", "danke"]);

    let reacted = bob
        .send(
            Method::PUT,
            &format!("/api/messages/{first_id}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await;
    assert_eq!(reacted.status, StatusCode::OK, "{}", reacted.body);
    assert_eq!(reacted.body["reactions"][0]["emoji"], "👍");

    let answer_id = answer["id"].as_str().unwrap();
    let edited = bob
        .send(
            Method::PATCH,
            &format!("/api/messages/{answer_id}"),
            Some(json!({"content": "danke dir"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["content"], "danke dir");

    let found = bob
        .send(
            Method::GET,
            &format!("/api/channels/{voice}/messages/search?q=rot"),
            None,
        )
        .await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["messages"][0]["id"], first_id, "{}", found.body);

    let around = bob
        .send(
            Method::GET,
            &format!("/api/channels/{voice}/messages/{answer_id}/context"),
            None,
        )
        .await;
    assert_eq!(around.status, StatusCode::OK, "{}", around.body);
    assert_eq!(around.body["messages"].as_array().unwrap().len(), 2);

    let deleted = bob
        .send(Method::DELETE, &format!("/api/messages/{answer_id}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.body);
    let page = history(&mut ada, &voice).await;
    assert_eq!(page.body["messages"].as_array().unwrap().len(), 1);
}

/// Writing needs `send_messages`, as in a text channel; the call's own
/// permission (`join_voice`) is not asked for: the chat is reachable
/// without joining the call.
#[sqlx::test]
async fn the_chat_asks_for_the_rights_of_a_text_channel(pool: PgPool) {
    let state = common::state(pool);
    let Team {
        mut ada,
        mut bob,
        server,
        voice,
        ..
    } = team(&state).await;
    say(&mut ada, &voice, "hallo").await;

    // May write, may not join the call.
    member_permissions(&mut ada, &server, json!(["send_messages"])).await;
    let written = say(&mut bob, &voice, "ich lese nur mit").await;
    assert_eq!(written["content"], "ich lese nur mit");

    // May join the call, may not write: reads, and is refused as in a text
    // channel.
    member_permissions(&mut ada, &server, json!(["join_voice"])).await;
    let page = history(&mut bob, &voice).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(page.body["messages"].as_array().unwrap().len(), 2);
    let refused = bob
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/messages"),
            Some(json!({"content": "nein"})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);

    // Uploads ask for `send_files`, as in a text channel.
    let upload = |client: &mut Client| {
        let path = format!("/api/channels/{voice}/attachments");
        let body = json!({"filename": "a.png", "content_type": "image/png", "size": 12});
        let mut client = Client {
            jar: client.jar.clone(),
            csrf: client.csrf.clone(),
            ..Client::with_state(state.clone())
        };
        async move { client.send(Method::POST, &path, Some(body)).await }
    };
    let refused = upload(&mut bob).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let granted = upload(&mut ada).await;
    assert_eq!(granted.status, StatusCode::CREATED, "{}", granted.body);
}

/// A voice channel limited to roles: whoever does not see it gets neither
/// its chat nor a row for it, as for a limited text channel.
#[sqlx::test]
async fn a_hidden_voice_channel_hides_its_chat(pool: PgPool) {
    let state = common::state(pool);
    let Team {
        mut ada,
        mut bob,
        server,
        ..
    } = team(&state).await;
    let role = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/roles"),
            Some(json!({"name": "Stamm", "color": "green"})),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let hidden = voice_channel(&mut ada, &server, "Stammtisch", json!([role.body["id"]])).await;
    say(&mut ada, &hidden, "nur für uns").await;

    let page = history(&mut bob, &hidden).await;
    assert_eq!(page.status, StatusCode::NOT_FOUND, "{}", page.body);
    let refused = bob
        .send(
            Method::POST,
            &format!("/api/channels/{hidden}/messages"),
            Some(json!({"content": "hallo?"})),
        )
        .await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
    assert!(row(&unread(&mut bob).await, &hidden).is_none());
    assert!(row(&unread(&mut ada).await, &hidden).is_some());
}

/// Unread and mention counts, the read position, and the bulk reads.
#[sqlx::test]
async fn a_voice_chat_is_unread_and_read_like_a_text_channel(pool: PgPool) {
    let state = common::state(pool);
    let Team {
        mut ada,
        mut bob,
        server,
        text,
        voice,
    } = team(&state).await;
    let bob_id = bob.user_id().to_owned();

    // A row from the start, as for a text channel: the clients show the
    // chat where the server lists one.
    let rows = unread(&mut bob).await;
    let quiet = row(&rows, &voice).expect("a row for the voice channel");
    assert_eq!(quiet["unread_count"], 0);
    assert_eq!(quiet["server_id"], server.as_str());

    say(&mut ada, &voice, "eins").await;
    let last = say(&mut ada, &voice, &format!("<@{bob_id}> zwei")).await;
    let rows = unread(&mut bob).await;
    let waiting = row(&rows, &voice).unwrap();
    assert_eq!(waiting["unread_count"], 2, "{waiting}");
    assert_eq!(waiting["mention_count"], 1, "{waiting}");
    assert_eq!(row(&rows, &text).unwrap()["unread_count"], 0);

    let read = bob
        .send(
            Method::PUT,
            &format!("/api/channels/{voice}/read"),
            Some(json!({"message_id": last["id"]})),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["unread_count"], 0, "{}", read.body);
    assert_eq!(read.body["mention_count"], 0, "{}", read.body);
    assert_eq!(read.body["read_message_id"], last["id"]);

    // "Server als gelesen markieren" and "Alles als gelesen markieren".
    for (path, body) in [
        (format!("/api/servers/{server}/read"), None),
        ("/api/messages/read-all".to_owned(), Some(json!({}))),
    ] {
        say(&mut ada, &voice, "noch eins").await;
        assert_eq!(
            row(&unread(&mut bob).await, &voice).unwrap()["unread_count"],
            1
        );
        let moved = bob.send(Method::PUT, &path, body).await;
        assert_eq!(moved.status, StatusCode::OK, "{}", moved.body);
        assert!(
            row(moved.body.as_array().unwrap(), &voice).is_some(),
            "{path}"
        );
        assert_eq!(
            row(&unread(&mut bob).await, &voice).unwrap()["unread_count"],
            0,
            "{path}"
        );
    }
}

/// The notification level and the mute of a voice channel are its chat's.
#[sqlx::test]
async fn a_voice_channel_takes_a_level_and_a_mute(pool: PgPool) {
    let state = common::state(pool);
    let Team { mut bob, voice, .. } = team(&state).await;
    let path = format!("/api/channels/{voice}/notification-settings");
    let set = bob
        .send(
            Method::PUT,
            &path,
            Some(json!({"level": "mentions", "muted": true})),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(set.body["scope"], "channel");
    let rows = unread(&mut bob).await;
    let settings = row(&rows, &voice).unwrap();
    assert_eq!(settings["level"], "mentions", "{settings}");
    assert_eq!(settings["muted"], true, "{settings}");
}

/// A desktop app that does not ask for voice chats (v0.15) gets no rows for
/// them: it would add them to the server's badge and has no place to read
/// them. For v0.15 apps, remove in v0.17 with `knows_voice_chat`.
#[sqlx::test]
async fn an_app_that_does_not_ask_gets_no_rows_for_voice_chats(pool: PgPool) {
    let state = common::state(pool);
    let Team {
        mut ada,
        mut bob,
        text,
        voice,
        ..
    } = team(&state).await;
    say(&mut ada, &voice, "im Sprachkanal").await;
    say(&mut ada, &text, "im Textkanal").await;
    let v015 = |builder: &mut axum::http::request::Builder| {
        let taken = std::mem::take(builder);
        *builder = taken.header(USER_AGENT, "Gelabber-Desktop/0.15.0 (linux)");
    };

    let old = bob
        .send_with(Method::GET, "/api/messages/unread", None, v015)
        .await;
    assert_eq!(old.status, StatusCode::OK, "{}", old.body);
    let rows = old.body.as_array().unwrap();
    assert!(row(rows, &voice).is_none(), "{}", old.body);
    assert_eq!(row(rows, &text).unwrap()["unread_count"], 1);

    // The app that shows them asks.
    let new = bob
        .send_with(Method::GET, "/api/messages/unread?voice=1", None, v015)
        .await;
    assert_eq!(
        row(new.body.as_array().unwrap(), &voice).unwrap()["unread_count"],
        1,
        "{}",
        new.body
    );
}

/// A message in a voice channel's chat and someone typing there reach the
/// sockets subscribed to the channel, as in a text channel. The socket of a
/// desktop app that does not say `vc` (v0.15) sits on the same topic for its
/// call and hears neither.
#[sqlx::test]
async fn the_chat_reaches_the_sockets_on_the_voice_channel(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let Team {
        mut ada,
        bob,
        server,
        voice,
        ..
    } = team(&state).await;
    let subscribed = |f: &Value| f["op"] == "ok" && f["c"] == voice.as_str();

    let mut web = ws::connect(addr, &bob).await;
    let mut app = ws::connect_app(addr, "/ws?caps=dnd,vc", &bob, "0.16.0").await;
    // For v0.15 apps, remove in v0.17.
    let mut old_app = ws::connect_app(addr, "/ws?caps=dnd", &bob, "0.15.0").await;
    for socket in [&mut web, &mut app, &mut old_app] {
        ws::send(socket, json!({"op": "s", "s": server, "c": voice})).await;
        until(socket, subscribed).await;
    }
    let mut ada_ws = ws::connect(addr, &ada).await;
    ws::send(&mut ada_ws, json!({"op": "s", "s": server, "c": voice})).await;
    until(&mut ada_ws, subscribed).await;

    ws::send(
        &mut ada_ws,
        json!({"op": "y", "s": server, "c": voice, "on": true}),
    )
    .await;
    let sent = say(&mut ada, &voice, "hört ihr mich?").await;
    let created = |f: &Value| f["op"] == "e" && f["t"] == "c";
    for socket in [&mut web, &mut app] {
        let (event, before) = until_skipping(socket, created).await;
        assert_eq!(event["c"], voice.as_str(), "{event}");
        assert_eq!(event["d"]["id"], sent["id"], "{event}");
        assert!(
            before
                .iter()
                .any(|f| f["op"] == "y" && f["c"] == voice.as_str()),
            "typing came first: {before:?}"
        );
    }

    // The event went to every socket on the topic in one pass, so whatever
    // the old app was sent of it is queued before the answer to its next
    // subscribe.
    ws::send(&mut old_app, json!({"op": "s", "s": server})).await;
    let (_, before) = until_skipping(&mut old_app, |f| {
        f["op"] == "ok" && f["s"] == server.as_str() && f["c"].is_null()
    })
    .await;
    assert!(
        !before
            .iter()
            .any(|f| f["c"] == voice.as_str() && (f["op"] == "e" || f["op"] == "y")),
        "{before:?}"
    );
}
