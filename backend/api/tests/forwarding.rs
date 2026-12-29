//! Forwards (GEL-151): what may be sent on, by whom and into which
//! conversation, what the copy carries, and who learns where the original is.
//! The files' lifetime is `storage_lifecycle.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::ws::{connect, send, until};
use common::{Client, Response};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.com"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn ok(client: &mut Client, method: Method, path: &str, body: Option<Value>) -> Value {
    let res = client.send(method, path, body).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

fn id(value: &Value) -> String {
    value["id"].as_str().expect("an id").to_owned()
}

/// Ada's server with Bob in it: a channel both read, and one only she does.
struct World {
    ada: Client,
    bob: Client,
    server: String,
    open: String,
    secret: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "ada").await;
    let mut bob = person(state, "bob").await;
    let made = ok(
        &mut ada,
        Method::POST,
        "/api/servers",
        Some(json!({ "name": "Club" })),
    )
    .await;
    let server = id(&made);
    let invites = format!("/api/servers/{server}/invites");
    let invite = ok(&mut ada, Method::POST, &invites, Some(json!({}))).await;
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
    ok(&mut bob, Method::POST, &join, None).await;
    let channels = format!("/api/servers/{server}/channels");
    let mut made = Vec::new();
    for body in [
        json!({ "name": "offen", "kind": "text" }),
        json!({ "name": "geheim", "kind": "text", "limited": true }),
    ] {
        made.push(id(&ok(&mut ada, Method::POST, &channels, Some(body)).await));
    }
    let secret = made.pop().unwrap();
    let open = made.pop().unwrap();
    World {
        ada,
        bob,
        server,
        open,
        secret,
    }
}

async fn open_dm(from: &mut Client, to: &Client) -> String {
    from.befriend(to.user_id()).await;
    let body = json!({ "user_id": to.user_id() });
    id(&ok(from, Method::POST, "/api/dms", Some(body)).await)
}

async fn post(client: &mut Client, channel: &str, body: Value) -> Response {
    let path = format!("/api/channels/{channel}/messages");
    client.send(Method::POST, &path, Some(body)).await
}

/// Posts `body` and returns the message's id.
async fn posted(client: &mut Client, channel: &str, body: Value) -> String {
    let res = post(client, channel, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    id(&res.body)
}

async fn text(client: &mut Client, channel: &str, content: &str) -> String {
    posted(client, channel, json!({ "content": content })).await
}

async fn forward(client: &mut Client, message: &str, channel: &str) -> Response {
    post(client, channel, json!({ "forward_of": message })).await
}

async fn forwarded(client: &mut Client, message: &str, channel: &str) -> Value {
    let res = forward(client, message, channel).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

#[track_caller]
fn refused(res: &Response, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["forward_of"], code, "{}", res.body);
}

/// The newest message of the conversation as `client` reads it.
async fn newest(client: &mut Client, channel: &str) -> Value {
    let path = format!("/api/channels/{channel}/messages");
    let page = ok(client, Method::GET, &path, None).await;
    page["messages"].as_array().unwrap().last().unwrap().clone()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40\x08\x06\0\0\0\0\0\0\0";
const TEXT: &[u8] = b"hallo";

async fn upload(client: &mut Client, channel: &str, name: &str, bytes: &[u8]) -> String {
    let kind = if bytes == PNG {
        "image/png"
    } else {
        "text/plain"
    };
    let path = format!("/api/channels/{channel}/attachments");
    let body = json!({ "filename": name, "content_type": kind, "size": bytes.len() });
    let file = id(&ok(client, Method::POST, &path, Some(body)).await);
    client
        .store
        .put(&format!("att/{file}"), kind, bytes.to_vec())
        .await
        .unwrap();
    file
}

/// The copy has the text and the files, each under an id of its own that the
/// readers of the target may load, and the marks everyone saw. It costs its
/// sender no upload quota.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_forward_carries_text_and_files_without_an_upload(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let mut cleo = person(&state, "cleo").await;
    let dm = open_dm(&mut w.bob, &cleo).await;
    let picture = upload(&mut w.ada, &w.open, "ende.png", PNG).await;
    let notes = upload(&mut w.ada, &w.open, "notiz.txt", TEXT).await;
    let original = posted(
        &mut w.ada,
        &w.open,
        json!({
            "content": "Das **Ende**",
            "attachment_ids": [&picture, &notes],
            "attachment_descriptions": { &picture: "Ein Schiff" },
            "attachment_spoilers": { &picture: true },
        }),
    )
    .await;

    let copy = forwarded(&mut w.bob, &original, &dm).await;
    assert_eq!(copy["author"]["id"], w.bob.user_id(), "{copy}");
    let read = newest(&mut cleo, &dm).await;
    assert_eq!(read["id"], copy["id"]);
    assert_eq!(read["content"], "Das **Ende**");
    let files = read["attachments"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{read}");
    assert_eq!(files[0]["filename"], "ende.png");
    assert_eq!(files[0]["description"], "Ein Schiff");
    assert_eq!(files[0]["spoiler"], true);
    assert_eq!(files[1]["filename"], "notiz.txt");
    for (file, stored) in files.iter().zip([PNG, TEXT]) {
        let file = id(file);
        assert!(file != picture && file != notes);
        let path = format!("/api/attachments/{file}");
        let (status, _, bytes) = cleo.send_raw(Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bytes, stored);
    }
    let (status, _, _) = cleo
        .send_raw(Method::GET, &format!("/api/attachments/{picture}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the original's stays hers");
    let used: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(reserved + consumed), 0)::bigint FROM upload_daily_usage \
         WHERE uploader_id = $1::uuid",
    )
    .bind(w.bob.user_id())
    .fetch_one(&state.db)
    .await
    .unwrap();
    assert_eq!(used, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_gif_is_forwarded(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let original = text(&mut w.ada, &w.open, "so").await;
    let gif = json!({
        "provider": "klipy", "slug": "hallo", "title": "Hallo", "width": 4, "height": 3,
        "url": "https://static.klipy.com/hallo.webp", "still": null,
    });
    sqlx::query("UPDATE messages SET content = '', gif = $2 WHERE id = $1::uuid")
        .bind(&original)
        .bind(&gif)
        .execute(&state.db)
        .await
        .unwrap();
    let copy = forwarded(&mut w.bob, &original, &w.open).await;
    assert_eq!(copy["gif"], gif, "{copy}");
}

/// Who sees the original's channel reads its name and may go there; the
/// others read that it was forwarded and when it was written. That holds for
/// the answer, the history, and the live and the replayed event.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_who_sees_the_original_learns_where_it_is(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let mut w = world(&state).await;
    let original = text(&mut w.ada, &w.secret, "Überraschung am Freitag").await;
    let written = newest(&mut w.ada, &w.secret).await["created_at"].clone();
    let mut ada_ws = connect(addr, &w.ada).await;
    let mut bob_ws = connect(addr, &w.bob).await;
    let subscribe = json!({ "op": "s", "s": w.server, "c": w.open });
    send(&mut ada_ws, subscribe.clone()).await;
    send(&mut bob_ws, subscribe).await;
    let before = until(&mut ada_ws, |f| f["op"] == "ok").await["n"].clone();
    until(&mut bob_ws, |f| f["op"] == "ok").await;

    let sent = forwarded(&mut w.ada, &original, &w.open).await;
    let known = json!({
        "created_at": written,
        "origin": {
            "server_id": w.server,
            "channel_id": w.secret,
            "channel_name": "geheim",
            "message_id": original,
        },
    });
    let unknown = json!({ "created_at": written });
    assert_eq!(sent["forward"], known);
    assert_eq!(newest(&mut w.ada, &w.open).await["forward"], known);
    assert_eq!(without_null(newest(&mut w.bob, &w.open).await), unknown);

    let created = |f: &Value| f["op"] == "e" && f["i"] == sent["id"];
    assert_eq!(until(&mut ada_ws, created).await["d"]["forward"], known);
    let his = until(&mut bob_ws, created).await;
    assert_eq!(without_null(his["d"].clone()), unknown);
    assert!(!his.to_string().contains(&w.secret), "{his}");
    for (client, wanted) in [(&w.ada, &known), (&w.bob, &unknown)] {
        let mut later = connect(addr, client).await;
        let resume = json!({ "op": "s", "s": w.server, "c": w.open, "n": before });
        send(&mut later, resume).await;
        let replayed = until(&mut later, created).await;
        assert_eq!(&without_null(replayed["d"].clone()), wanted);
    }
    let pins = format!("/api/channels/{}/pins", w.open);
    let pin = format!("{pins}/{}", id(&sent));
    ok(&mut w.ada, Method::PUT, &pin, None).await;
    for (client, wanted) in [(&mut w.ada, &known), (&mut w.bob, &unknown)] {
        let listed = ok(client, Method::GET, &pins, None).await;
        assert_eq!(&without_null(listed["pins"][0]["message"].clone()), wanted);
    }

    // Bob is let in, and from then on he reads where it is.
    ok(
        &mut w.ada,
        Method::PATCH,
        &format!("/api/channels/{}", w.secret),
        Some(json!({ "limited": false })),
    )
    .await;
    assert_eq!(newest(&mut w.bob, &w.open).await["forward"], known);
}

/// The message's `forward`; a missing origin is left out.
fn without_null(message: Value) -> Value {
    let forward = &message["forward"];
    assert!(
        forward.get("origin").is_none_or(Value::is_object),
        "{forward}"
    );
    forward.clone()
}

/// A forward of a forward names the first original, and one out of a direct
/// message names it only to the two in it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_forward_of_a_forward_names_the_first_original(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let mut cleo = person(&state, "cleo").await;
    let with_ada = open_dm(&mut w.bob, &w.ada).await;
    let with_cleo = open_dm(&mut w.bob, &cleo).await;
    let original = text(&mut w.ada, &with_ada, "Treffen um acht").await;
    let first = forwarded(&mut w.bob, &original, &w.open).await;
    let second = forwarded(&mut w.bob, first["id"].as_str().unwrap(), &with_cleo).await;
    assert_eq!(second["forward"], first["forward"]);
    assert_eq!(
        second["forward"]["origin"],
        json!({ "channel_id": with_ada, "message_id": original })
    );
    assert_eq!(second["content"], "Treffen um acht");
    let hers = newest(&mut cleo, &with_cleo).await;
    assert!(hers["forward"]["created_at"].is_string(), "{hers}");
    assert!(hers["forward"].get("origin").is_none(), "{hers}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn forwarding_needs_read_access_there_and_write_access_here(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let hidden = text(&mut w.ada, &w.secret, "nur für mich").await;
    let seen = text(&mut w.ada, &w.open, "für alle").await;
    let file = upload(&mut w.ada, &w.open, "plan.png", PNG).await;
    let with_file = posted(&mut w.ada, &w.open, json!({ "attachment_ids": [file] })).await;
    let gone = text(&mut w.ada, &w.open, "gleich weg").await;
    let path = format!("/api/messages/{gone}");
    ok(&mut w.ada, Method::DELETE, &path, None).await;

    // Unreadable and deleted answer alike.
    refused(&forward(&mut w.bob, &hidden, &w.open).await, "invalid");
    refused(&forward(&mut w.bob, &gone, &w.open).await, "invalid");
    let res = forward(&mut w.bob, &seen, &w.secret).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let server = format!("/api/servers/{}", w.server);
    let only = |flags: Value| Some(json!({ "member_permissions": flags }));
    let no_files = only(json!(["view_channels", "send_messages"]));
    ok(&mut w.ada, Method::PATCH, &server, no_files).await;
    let res = forward(&mut w.bob, &with_file, &w.open).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    forwarded(&mut w.bob, &seen, &w.open).await;
    let reading = only(json!(["view_channels"]));
    ok(&mut w.ada, Method::PATCH, &server, reading).await;
    let res = forward(&mut w.bob, &seen, &w.open).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn polls_and_the_servers_own_lines_are_not_forwarded(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let poll = json!({ "poll": {
        "question": "Wann?", "answers": ["Fr", "Sa"], "multiple": false, "duration_hours": 24,
    }});
    let poll = posted(&mut w.ada, &w.open, poll).await;
    refused(
        &forward(&mut w.bob, &poll, &w.open).await,
        "not_forwardable",
    );
    let end = format!("/api/messages/{poll}/poll/end");
    ok(&mut w.ada, Method::POST, &end, None).await;
    let line = newest(&mut w.ada, &w.open).await;
    assert_eq!(line["system"]["kind"], "poll_ended", "{line}");
    let line = forward(&mut w.bob, &id(&line), &w.open).await;
    refused(&line, "not_forwardable");
}

/// The one blocked cannot carry the DM elsewhere, neither what the blocker
/// wrote nor what only they themselves read (#619); the blocker still can.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_block_keeps_the_dm_from_being_forwarded(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let dm = open_dm(&mut w.bob, &w.ada).await;
    let hers = text(&mut w.ada, &dm, "von Ada").await;
    let his = text(&mut w.bob, &dm, "von Bob").await;
    let path = format!("/api/users/me/blocks/{}", w.bob.user_id());
    ok(&mut w.ada, Method::PUT, &path, None).await;
    let unseen = text(&mut w.bob, &dm, "sieht sie nicht").await;
    // His edit under the block is his own view (GEL-21).
    let edit = Some(json!({ "content": "sein neuer Text" }));
    let edited = format!("/api/messages/{his}");
    ok(&mut w.bob, Method::PATCH, &edited, edit).await;
    for message in [&hers, &his, &unseen] {
        let res = forward(&mut w.bob, message, &w.open).await;
        refused(&res, "not_forwardable");
    }
    forwarded(&mut w.ada, &hers, &w.open).await;

    // After the unblock he sends on what both read.
    ok(&mut w.ada, Method::DELETE, &path, None).await;
    let res = forward(&mut w.bob, &unseen, &w.open).await;
    refused(&res, "not_forwardable");
    let copy = forwarded(&mut w.bob, &his, &w.open).await;
    assert_eq!(copy["content"], "von Bob", "{copy}");
}

/// A forward says what the original says: nothing is put beside it and
/// nobody edits it. Its sender deletes it, and the original's author does
/// not reach it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_forward_is_not_edited_only_deleted(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let dm = open_dm(&mut w.bob, &w.ada).await;
    let picture = upload(&mut w.ada, &w.open, "ende.png", PNG).await;
    let original = posted(
        &mut w.ada,
        &w.open,
        json!({ "content": "Original", "attachment_ids": [picture] }),
    )
    .await;
    for beside in [
        json!({ "content": "Ada schuldet mir Geld" }),
        json!({ "reply_to": original }),
        json!({ "attachment_spoilers": { &original: true } }),
    ] {
        let mut body = beside;
        body["forward_of"] = json!(original);
        refused(&post(&mut w.bob, &w.open, body).await, "exclusive");
    }

    let copy = forwarded(&mut w.bob, &original, &dm).await;
    let path = format!("/api/messages/{}", id(&copy));
    let file = id(&copy["attachments"][0]);
    for edit in [
        json!({ "content": "gefälscht" }),
        json!({ "remove_attachment_ids": [&file] }),
        json!({ "attachment_descriptions": { &file: "gefälscht" } }),
    ] {
        let res = w.bob.send(Method::PATCH, &path, Some(edit)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(
            res.body["fields"]["forward"], "not_editable",
            "{}",
            res.body
        );
    }
    let hers = w.ada.send(Method::DELETE, &path, None).await;
    assert_eq!(hers.status, StatusCode::FORBIDDEN, "{}", hers.body);
    ok(&mut w.bob, Method::DELETE, &path, None).await;
}

/// The copied text is not addressed to whom it names.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_forward_mentions_nobody(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let content = format!("<@{}> und @everyone: los!", w.bob.user_id());
    let original = text(&mut w.ada, &w.secret, &content).await;
    let copy = forwarded(&mut w.ada, &original, &w.open).await;
    assert_eq!(copy["content"], content.as_str());
    let mentions = ok(&mut w.bob, Method::GET, "/api/me/mentions", None).await;
    assert_eq!(
        mentions["mentions"].as_array().map(Vec::len),
        Some(0),
        "{mentions}"
    );
}

/// A retry after a lost answer does not send it twice.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_repeated_forward_answers_the_first(pool: PgPool) {
    let state = common::state(pool);
    let mut w = world(&state).await;
    let original = text(&mut w.ada, &w.open, "einmal").await;
    let body = json!({ "forward_of": original, "nonce": "5f0c2d6e-8a51-4c3b-9e57-1d2f3a4b5c6d" });
    let first = posted(&mut w.bob, &w.open, body.clone()).await;
    let again = post(&mut w.bob, &w.open, body).await;
    assert_eq!(id(&again.body), first, "{}", again.body);
    assert_eq!(again.body["forward"]["origin"]["message_id"], original);
}
