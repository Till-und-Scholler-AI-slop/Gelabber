//! Replies (issue #251): same-channel target, compact preview of the
//! original in every payload, and a marker once the original is gone.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, send, until};

async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn text_channel(client: &mut Client, name: &str) -> String {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn post(client: &mut Client, channel: &str, body: Value) -> (StatusCode, Value) {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(body),
        )
        .await;
    (res.status, res.body)
}

async fn history(client: &mut Client, channel: &str) -> Vec<Value> {
    let res = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["messages"].as_array().unwrap().clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reply_carries_a_preview_of_the_original(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let channel = text_channel(&mut ada, "Team").await;
    let long = format!("erste Zeile\nzweite {}", "x".repeat(150));
    let (_, original) = post(&mut ada, &channel, json!({ "content": long })).await;
    let (status, reply) = post(
        &mut ada,
        &channel,
        json!({ "content": "stimmt", "reply_to": original["id"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    let preview = &reply["reply"];
    assert_eq!(preview["id"], original["id"]);
    assert_eq!(preview["deleted"], false);
    assert_eq!(preview["author"]["name"], "Ada");
    let excerpt = preview["excerpt"].as_str().unwrap();
    assert!(excerpt.starts_with("erste Zeile zweite x"), "{excerpt}");
    assert_eq!(excerpt.chars().count(), 101);
    assert!(preview.get("has_attachment").is_none());

    let rows = history(&mut ada, &channel).await;
    assert!(rows[0].get("reply").is_none(), "plain message has no reply");
    assert_eq!(rows[1]["reply"], *preview);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn foreign_or_gone_original_is_quoted_as_deleted(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let here = text_channel(&mut ada, "Hier").await;
    let there = text_channel(&mut ada, "Dort").await;
    let (_, elsewhere) = post(&mut ada, &there, json!({ "content": "geheim" })).await;

    // Another channel's message and one that is gone (deleted while the
    // reply was written, or before a retry) answer the same: the reply is
    // kept and quotes nothing but "deleted".
    for target in [elsewhere["id"].clone(), json!(uuid::Uuid::new_v4())] {
        let (status, body) = post(
            &mut ada,
            &here,
            json!({ "content": "x", "reply_to": target }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["reply"], json!({ "id": target, "deleted": true }));
    }
    let rows = history(&mut ada, &here).await;
    assert!(rows.iter().all(|m| !m.to_string().contains("geheim")));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn original_edit_and_delete_show_in_the_reply(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let channel = text_channel(&mut ada, "Team").await;
    let (_, original) = post(&mut ada, &channel, json!({ "content": "alt" })).await;
    let original_id = original["id"].as_str().unwrap().to_owned();
    let (_, reply) = post(
        &mut ada,
        &channel,
        json!({ "content": "antwort", "reply_to": original_id }),
    )
    .await;

    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{original_id}"),
            Some(json!({ "content": "neu" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        history(&mut ada, &channel).await[1]["reply"]["excerpt"],
        "neu"
    );

    // An edit of the reply itself keeps its preview.
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", reply["id"].as_str().unwrap()),
            Some(json!({ "content": "antwort 2" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["reply"]["excerpt"], "neu");

    let res = ada
        .send(
            Method::DELETE,
            &format!("/api/messages/{original_id}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let rows = history(&mut ada, &channel).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["content"], "antwort 2");
    assert_eq!(
        rows[0]["reply"],
        json!({ "id": original_id, "deleted": true })
    );

    // Search and jump-to context use the same payload.
    let res = ada
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages/search?q=antwort"),
            None,
        )
        .await;
    assert_eq!(res.body["messages"][0]["reply"]["deleted"], true);
    let res = ada
        .send(
            Method::GET,
            &format!(
                "/api/channels/{channel}/messages/{}/context",
                reply["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(res.body["messages"][0]["reply"]["deleted"], true);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reaction_event_keeps_the_reply(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let channel = text_channel(&mut ada, "Team").await;
    let (_, original) = post(&mut ada, &channel, json!({ "content": "frage" })).await;
    let (_, reply) = post(
        &mut ada,
        &channel,
        json!({ "content": "antwort", "reply_to": original["id"] }),
    )
    .await;
    let id = reply["id"].as_str().unwrap();
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/messages/{id}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    assert_eq!(res.body["reply"]["excerpt"], "frage", "{}", res.body);
}

/// GEL-607: a member without `read_history` reads nothing written before
/// they joined through the socket either. An older message's edit and
/// reaction send them no event, live or in the catch-up, and a reply to it
/// quotes it as unavailable: live, in the catch-up, in the history and in
/// the answer to their own reply.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_read_history_older_originals_stay_hidden(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let user = async |email: &str, name: &str| {
        let mut client = Client::with_state(state.clone());
        client.bootstrap().await;
        let res = client.register(email, "test-pass-123", name).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        client
    };
    let mut ada = user("ada@example.com", "Ada").await;
    let mut bob = user("bob@example.com", "Bob").await;
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let sid = res.body["id"].as_str().unwrap().to_owned();
    let channel = res.body["channels"][0]["id"].as_str().unwrap().to_owned();
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "add_reactions"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (_, old) = post(&mut ada, &channel, json!({ "content": "alt" })).await;
    let old = old["id"].as_str().unwrap().to_owned();
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let mut ws = ws::connect(addr, &bob).await;
    send(&mut ws, json!({ "op": "s", "s": sid, "c": channel })).await;
    let ok = until(&mut ws, |f| f["op"] == "ok").await;

    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{old}"),
            Some(json!({ "content": "alt, bearbeitet" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ada
        .send(
            Method::PUT,
            &format!("/api/messages/{old}/reactions/%F0%9F%91%8D"),
            None,
        )
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    let (status, reply) = post(
        &mut ada,
        &channel,
        json!({ "content": "antwort", "reply_to": old }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    assert_eq!(reply["reply"]["excerpt"], "alt, bearbeitet", "{reply}");
    let reply_id = reply["id"].as_str().unwrap().to_owned();

    let unavailable = json!({ "id": old, "deleted": true, "unavailable": true });
    let is_reply = |f: &Value| f["op"] == "e" && f["i"] == reply_id.as_str();
    let (live, before) = ws::until_skipping(&mut ws, is_reply).await;
    assert_eq!(live["d"]["reply"], unavailable, "{live}");
    assert!(
        before.iter().all(|f| f["i"] != old.as_str()),
        "an older message's event reached Bob: {before:?}"
    );

    // The catch-up from before the edit replays the same.
    let mut again = ws::connect(addr, &bob).await;
    send(
        &mut again,
        json!({ "op": "s", "s": sid, "c": channel, "n": ok["n"], "ep": ok["ep"] }),
    )
    .await;
    let (_, replayed) = ws::until_skipping(&mut again, |f| f["op"] == "ok").await;
    let events: Vec<&Value> = replayed.iter().filter(|f| f["op"] == "e").collect();
    assert_eq!(events.len(), 1, "only the reply: {replayed:?}");
    assert_eq!(events[0]["d"]["reply"], unavailable, "{replayed:?}");

    let rows = history(&mut bob, &channel).await;
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["reply"], unavailable);
    let (status, own) = post(
        &mut bob,
        &channel,
        json!({ "content": "worauf?", "reply_to": old }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{own}");
    assert_eq!(own["reply"], unavailable);

    // Ada, who reads the whole history, still reads the quote.
    let rows = history(&mut ada, &channel).await;
    assert_eq!(rows[1]["reply"]["excerpt"], "alt, bearbeitet");
}

/// A server of Ada's with Bob as a member: its id and its text channel.
async fn shared_server(ada: &mut Client, bob: &mut Client) -> (String, String) {
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let sid = res.body["id"].as_str().unwrap().to_owned();
    let channel = res.body["channels"][0]["id"].as_str().unwrap().to_owned();
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    (sid, channel)
}

async fn edit(client: &mut Client, id: &Value, content: &str) -> Value {
    let id = id.as_str().unwrap();
    let res = client
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// GEL-228: a reply mentions the original's author unless the replier
/// switched that off, without an `@Name` in its text, and also after an
/// edit. Replying to oneself mentions nobody.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reply_mentions_the_original_author_unless_switched_off(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let (_, channel) = shared_server(&mut ada, &mut bob).await;
    let (_, original) = post(&mut ada, &channel, json!({ "content": "frage" })).await;

    let (status, mentioned) = post(
        &mut bob,
        &channel,
        json!({ "content": "antwort", "reply_to": original["id"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mentioned}");
    assert_eq!(mentioned["mentions"], json!([ada.user_id()]), "{mentioned}");
    assert_eq!(mentioned["content"], "antwort");
    let (_, quiet) = post(
        &mut bob,
        &channel,
        json!({ "content": "leise", "reply_to": original["id"], "reply_mention": false }),
    )
    .await;
    assert_eq!(quiet["mentions"], json!([]), "{quiet}");
    let (_, own) = post(
        &mut ada,
        &channel,
        json!({ "content": "nachtrag", "reply_to": original["id"] }),
    )
    .await;
    assert_eq!(own["mentions"], json!([]), "{own}");

    // Ada reads herself mentioned, in the history too.
    let rows = history(&mut ada, &channel).await;
    let read = rows.iter().find(|m| m["id"] == mentioned["id"]).unwrap();
    assert_eq!(read["mentions"], json!([ada.user_id()]), "{read}");

    // An edit resolves the mentions from the text again and keeps the
    // reply's; it adds none to a reply that had it off.
    let edited = edit(&mut bob, &mentioned["id"], "antwort, bearbeitet").await;
    assert_eq!(edited["mentions"], json!([ada.user_id()]), "{edited}");
    let edited = edit(&mut bob, &quiet["id"], "leise, bearbeitet").await;
    assert_eq!(edited["mentions"], json!([]), "{edited}");
}

/// GEL-228: an original's author who left the server is not mentioned.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reply_to_someone_who_left_mentions_nobody(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bob").await;
    let (sid, channel) = shared_server(&mut ada, &mut bob).await;
    let (_, original) = post(&mut bob, &channel, json!({ "content": "tschüss" })).await;
    let res = bob
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);

    let (status, reply) = post(
        &mut ada,
        &channel,
        json!({ "content": "schade", "reply_to": original["id"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    assert_eq!(reply["mentions"], json!([]), "{reply}");
}
