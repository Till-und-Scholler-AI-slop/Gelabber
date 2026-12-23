//! Forum channels (GEL-272): posts with a title and tags, their replies as
//! messages of a channel of their own, who follows them, and what a client
//! that does not know forums gets to see.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::ws::{self, Ws, until, until_skipping};
use common::{Client, Response};

const NEW: &str = "forums";
/// A v0.31 client names nothing it knows.
const OLD: &str = "";

async fn call_as(
    knows: &str,
    client: &mut Client,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Response {
    client
        .send_with(method, path, body, |request| {
            if !knows.is_empty() {
                let known = std::mem::take(request);
                *request = known.header("x-gelabber-knows", knows);
            }
        })
        .await
}

async fn call(client: &mut Client, method: Method, path: &str, body: Option<Value>) -> Response {
    call_as(NEW, client, method, path, body).await
}

#[track_caller]
fn fine(res: Response) -> Value {
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    res.body
}

async fn get(client: &mut Client, path: &str) -> Value {
    fine(call(client, Method::GET, path, None).await)
}

async fn patch(client: &mut Client, path: &str, body: Value) -> Response {
    call(client, Method::PATCH, path, Some(body)).await
}

fn id(value: &Value) -> String {
    value["id"].as_str().expect("an id").to_owned()
}

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.test", name.to_lowercase());
    fine(client.register(&email, "test-pass-123", name).await);
    client
}

/// The owner Ada, the members Bob and Cem, and the forum "hilfe" with the
/// tags "Frage" and "Idee".
struct World {
    ada: Client,
    bob: Client,
    cem: Client,
    server: String,
    forum: String,
    question: String,
    idea: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "Ada").await;
    let mut bob = person(state, "Bob").await;
    let mut cem = person(state, "Cem").await;
    let server = ada
        .send(Method::POST, "/api/servers", Some(json!({"name": "Team"})))
        .await;
    let server = id(&fine(server));
    for member in [&mut bob, &mut cem] {
        let path = format!("/api/servers/{server}/invites");
        let invite = fine(ada.send(Method::POST, &path, Some(json!({}))).await);
        let path = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
        fine(member.send(Method::POST, &path, None).await);
    }
    let forum = make_forum(&mut ada, &server, json!({"name": "Hilfe"})).await;
    let question = tag(&mut ada, &forum, "Frage").await;
    let idea = tag(&mut ada, &forum, "Idee").await;
    World {
        ada,
        bob,
        cem,
        server,
        forum,
        question,
        idea,
    }
}

async fn make_forum(owner: &mut Client, server: &str, mut body: Value) -> String {
    body["kind"] = json!("forum");
    let path = format!("/api/servers/{server}/channels");
    let made = fine(call(owner, Method::POST, &path, Some(body)).await);
    assert_eq!(made["kind"], "forum", "{made}");
    id(&made)
}

/// The media channel "fotos" of `w`'s server (GEL-276).
async fn make_gallery(w: &mut World) -> String {
    let body = json!({"name": "Fotos", "kind": "media", "topic": "Eigene Bilder"});
    let path = format!("/api/servers/{}/channels", w.server);
    let made = fine(call(&mut w.ada, Method::POST, &path, Some(body)).await);
    assert_eq!(made["kind"], "media", "{made}");
    id(&made)
}

/// The file `name` of `client`, uploaded to `channel` and not sent yet.
async fn upload(client: &mut Client, channel: &str, name: &str, kind: &str, of: &[u8]) -> String {
    let path = format!("/api/channels/{channel}/attachments");
    let body = json!({"filename": name, "content_type": kind, "size": of.len()});
    let file = id(&fine(call(client, Method::POST, &path, Some(body)).await));
    let object = format!("att/{file}");
    client.store.put(&object, kind, of.to_vec()).await.unwrap();
    file
}

async fn upload_text(client: &mut Client, channel: &str, name: &str) -> String {
    upload(client, channel, name, "text/plain", b"hallo").await
}

async fn tag(owner: &mut Client, forum: &str, name: &str) -> String {
    let path = format!("/api/channels/{forum}/tags");
    let body = json!({"name": name});
    id(&fine(call(owner, Method::POST, &path, Some(body)).await))
}

async fn open(client: &mut Client, forum: &str, body: Value) -> Response {
    let path = format!("/api/channels/{forum}/posts");
    call(client, Method::POST, &path, Some(body)).await
}

async fn opened(client: &mut Client, forum: &str, title: &str) -> String {
    let body = json!({"title": title, "content": format!("Text zu {title}")});
    id(&fine(open(client, forum, body).await))
}

async fn reply(client: &mut Client, post: &str, text: &str) -> Response {
    let path = format!("/api/channels/{post}/messages");
    call(client, Method::POST, &path, Some(json!({"content": text}))).await
}

async fn listed(client: &mut Client, forum: &str, query: &str) -> Value {
    get(client, &format!("/api/channels/{forum}/posts{query}")).await
}

fn titles(cards: &Value) -> Vec<&str> {
    each(cards, "title")
}

fn each<'a>(rows: &'a Value, field: &str) -> Vec<&'a str> {
    let rows = rows.as_array().expect("a list").iter();
    rows.map(|row| row[field].as_str().unwrap()).collect()
}

async fn unread(client: &mut Client) -> Vec<Value> {
    let rows = get(client, "/api/messages/unread").await;
    rows.as_array().unwrap().clone()
}

async fn unread_of(client: &mut Client, channel: &str) -> Option<Value> {
    let rows = unread(client).await;
    rows.into_iter().find(|row| row["channel_id"] == channel)
}

#[track_caller]
fn field_error(res: &Response, field: &str, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"][field], code, "{}", res.body);
}

#[sqlx::test]
async fn a_post_lists_with_its_text_tags_and_replies(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let made = fine(
        open(
            &mut w.bob,
            &w.forum,
            json!({
                "title": "  Mikrofon knackt  ",
                "content": "Seit gestern\n||geheim||",
                "tag_ids": [w.question],
            }),
        )
        .await,
    );
    let post = id(&made);
    assert_eq!(made["title"], "Mikrofon knackt");
    assert_eq!(made["following"], true);
    fine(reply(&mut w.cem, &post, "Kabel tauschen").await);

    let page = listed(&mut w.ada, &w.forum, "").await;
    let card = &page["posts"][0];
    assert_eq!(card["title"], "Mikrofon knackt");
    assert_eq!(card["author"]["name"], "Bob");
    assert_eq!(card["excerpt"], "Seit gestern ▒▒▒");
    assert_eq!(card["tag_ids"], json!([w.question]));
    assert_eq!(card["reply_count"], 1);
    assert_eq!(card["following"], false, "Ada only read it");
    assert_ne!(card["last_activity_at"], card["created_at"]);

    // The replies are the messages of the post, its text the first of them.
    let history = get(&mut w.ada, &format!("/api/channels/{post}/messages")).await;
    let texts = each(&history["messages"], "content");
    assert_eq!(texts, ["Seit gestern\n||geheim||", "Kabel tauschen"]);
    assert_eq!(history["messages"][0]["id"], card["first_message_id"]);

    // A post is no channel of the server's list.
    let server = get(&mut w.ada, &format!("/api/servers/{}", w.server)).await;
    assert_eq!(server["forums"], true, "what clients offer a forum by");
    let channels = server["channels"].as_array().unwrap();
    assert!(channels.iter().all(|c| c["id"] != post.as_str()));
    let forum = channels.iter().find(|c| c["id"] == w.forum.as_str());
    assert_eq!(forum.unwrap()["tags"][0]["name"], "Frage");
}

#[sqlx::test]
async fn the_list_sorts_filters_and_pages(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let first = opened(&mut w.bob, &w.forum, "eins").await;
    opened(&mut w.bob, &w.forum, "zwei").await;
    let body = json!({"title": "drei", "content": "x", "tag_ids": [w.idea]});
    fine(open(&mut w.cem, &w.forum, body).await);
    fine(reply(&mut w.ada, &first, "nach oben").await);

    let page = listed(&mut w.ada, &w.forum, "").await;
    assert_eq!(titles(&page["posts"]), ["eins", "drei", "zwei"]);
    let page = listed(&mut w.ada, &w.forum, "?sort=newest").await;
    assert_eq!(titles(&page["posts"]), ["drei", "zwei", "eins"]);
    let page = listed(&mut w.ada, &w.forum, &format!("?tags={}", w.idea)).await;
    assert_eq!(titles(&page["posts"]), ["drei"]);

    let page = listed(&mut w.ada, &w.forum, "?limit=2").await;
    assert_eq!(titles(&page["posts"]), ["eins", "drei"]);
    let next = page["next"].as_str().unwrap().replace('|', "%7C");
    let page = listed(&mut w.ada, &w.forum, &format!("?limit=2&before={next}")).await;
    assert_eq!(titles(&page["posts"]), ["zwei"]);
    assert!(page.get("next").is_none(), "{page}");
}

#[sqlx::test]
async fn a_post_needs_a_title_a_text_and_where_asked_a_tag(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let res = open(&mut w.bob, &w.forum, json!({"title": " ", "content": "x"})).await;
    field_error(&res, "title", "required");
    let res = open(&mut w.bob, &w.forum, json!({"title": "x"})).await;
    field_error(&res, "content", "required");
    let body = json!({"title": "x", "content": "x", "tag_ids": [uuid::Uuid::new_v4()]});
    let res = open(&mut w.bob, &w.forum, body).await;
    field_error(&res, "tag_ids", "invalid");

    let forum = format!("/api/channels/{}", w.forum);
    fine(patch(&mut w.ada, &forum, json!({"require_tag": true})).await);
    let res = open(&mut w.bob, &w.forum, json!({"title": "x", "content": "x"})).await;
    field_error(&res, "tag_ids", "required");
    let body = json!({"title": "x", "content": "x", "tag_ids": [w.idea]});
    let post = id(&fine(open(&mut w.bob, &w.forum, body).await));
    let res = patch(
        &mut w.bob,
        &format!("/api/posts/{post}"),
        json!({"tag_ids": []}),
    )
    .await;
    field_error(&res, "tag_ids", "required");

    let page = listed(&mut w.ada, &w.forum, "").await;
    assert_eq!(titles(&page["posts"]), ["x"], "a refused post leaves none");
    // A forum itself takes no message.
    let res = reply(&mut w.bob, &w.forum, "hallo").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
}

#[sqlx::test]
async fn a_repeated_create_answers_with_the_same_post(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let body = json!({"title": "x", "content": "x", "nonce": uuid::Uuid::new_v4()});
    let first = open(&mut w.bob, &w.forum, body.clone()).await;
    let again = open(&mut w.bob, &w.forum, body).await;
    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(id(&first.body), id(&again.body));
    let page = listed(&mut w.ada, &w.forum, "").await;
    assert_eq!(page["posts"].as_array().unwrap().len(), 1);
}

/// The file is uploaded to the forum, before there is a post.
#[sqlx::test]
async fn a_post_takes_the_files_uploaded_to_its_forum(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let file = upload_text(&mut w.bob, &w.forum, "log.txt").await;
    let body = json!({"title": "Protokoll", "attachment_ids": [file]});
    let made = fine(open(&mut w.bob, &w.forum, body).await);
    assert_eq!(made["files"], 1, "{made}");
    assert!(
        made.get("media").is_none(),
        "a forum shows no tiles: {made}"
    );
    let post = id(&made);
    let history = get(&mut w.cem, &format!("/api/channels/{post}/messages")).await;
    assert_eq!(
        history["messages"][0]["attachments"][0]["id"],
        file.as_str()
    );
    let path = format!("/api/attachments/{file}");
    let (status, _, _) = w.cem.send_raw(Method::GET, &path, None).await;
    assert!(
        status.is_success() || status.is_redirection(),
        "Cem opens the file: {status}"
    );
}

#[sqlx::test]
async fn who_sees_and_writes_in_the_forum_does_in_its_posts(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let forum = format!("/api/channels/{}", w.forum);

    fine(
        patch(
            &mut w.ada,
            &forum,
            json!({"send_limited": true, "send_role_ids": []}),
        )
        .await,
    );
    let res = reply(&mut w.cem, &post, "darf ich?").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = open(&mut w.cem, &w.forum, json!({"title": "x", "content": "x"})).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);

    let only_cem = json!({"limited": true, "role_ids": [], "member_ids": [w.cem.user_id()]});
    fine(patch(&mut w.ada, &forum, only_cem).await);
    for path in [
        format!("/api/channels/{}/posts", w.forum),
        format!("/api/posts/{post}"),
        format!("/api/channels/{post}/messages"),
    ] {
        let hidden = call(&mut w.bob, Method::GET, &path, None).await;
        assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{path}");
        fine(call(&mut w.cem, Method::GET, &path, None).await);
    }
    assert!(
        unread_of(&mut w.bob, &post).await.is_none(),
        "Bob followed it"
    );
}

#[sqlx::test]
async fn title_tags_pin_and_close_have_their_own_rights(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let old = opened(&mut w.bob, &w.forum, "alt").await;
    opened(&mut w.cem, &w.forum, "neu").await;
    let path = format!("/api/posts/{old}");

    let renamed = fine(patch(&mut w.bob, &path, json!({"title": "umbenannt"})).await);
    assert_eq!(renamed["title"], "umbenannt");
    let refused = [
        ("Ada", json!({"title": "von Ada"})),
        ("Cem", json!({"title": "von Cem"})),
        ("Cem", json!({"tag_ids": [w.idea]})),
        ("Bob", json!({"pinned": true})),
        ("Bob", json!({"closed": true})),
    ];
    for (who, change) in refused {
        let client = match who {
            "Ada" => &mut w.ada,
            "Bob" => &mut w.bob,
            _ => &mut w.cem,
        };
        let res = patch(client, &path, change.clone()).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{who}: {change}");
    }
    let changed = json!({"tag_ids": [w.idea], "pinned": true, "closed": true});
    let changed = fine(patch(&mut w.ada, &path, changed).await);
    assert_eq!(changed["tag_ids"], json!([w.idea]));

    let page = listed(&mut w.bob, &w.forum, "").await;
    assert_eq!(titles(&page["pinned"]), ["umbenannt"]);
    assert_eq!(titles(&page["posts"]), ["neu"]);

    for who in [&mut w.bob, &mut w.ada] {
        let res = reply(who, &old, "noch was").await;
        assert_eq!(res.status, StatusCode::CONFLICT);
        assert_eq!(res.body["error"], "post_closed");
    }
    fine(patch(&mut w.ada, &path, json!({"closed": false})).await);
    fine(reply(&mut w.bob, &old, "noch was").await);
}

#[sqlx::test]
async fn a_forum_has_at_most_20_tags_each_name_once(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let tags = format!("/api/channels/{}/tags", w.forum);
    let body = json!({"name": "FRAGE"});
    let res = call(&mut w.ada, Method::POST, &tags, Some(body)).await;
    field_error(&res, "name", "taken");
    let body = json!({"name": "Bob"});
    let res = call(&mut w.bob, Method::POST, &tags, Some(body)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);

    let change = json!({"name": "Fragen", "emoji": "❓"});
    let path = format!("/api/forum-tags/{}", w.question);
    let changed = fine(patch(&mut w.ada, &path, change).await);
    assert_eq!(changed["emoji"], "❓");

    let body = json!({"title": "x", "content": "x", "tag_ids": [w.question, w.idea]});
    let post = id(&fine(open(&mut w.bob, &w.forum, body).await));
    fine(call(&mut w.ada, Method::DELETE, &path, None).await);
    let card = get(&mut w.bob, &format!("/api/posts/{post}")).await;
    assert_eq!(card["tag_ids"], json!([w.idea]));

    for n in 1..20 {
        tag(&mut w.ada, &w.forum, &format!("Tag {n}")).await;
    }
    let body = json!({"name": "zu viel"});
    let res = call(&mut w.ada, Method::POST, &tags, Some(body)).await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.body["error"], "forum_tags_full");
}

#[sqlx::test]
async fn the_replies_outlive_the_first_message_but_not_the_post(pool: PgPool) {
    let w = &mut world(&common::state(pool.clone())).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    fine(reply(&mut w.cem, &post, "Antwort").await);
    let path = format!("/api/posts/{post}");
    let first = get(&mut w.bob, &path).await;
    let first = first["first_message_id"].as_str().unwrap();
    let first = format!("/api/messages/{first}");
    fine(call(&mut w.bob, Method::DELETE, &first, None).await);
    let card = get(&mut w.ada, &path).await;
    assert_eq!(card["title"], "eins");
    assert_eq!(card["excerpt"], Value::Null);
    assert_eq!(card["reply_count"], 1);

    let res = call(&mut w.bob, Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "not even its author");
    fine(call(&mut w.ada, Method::DELETE, &path, None).await);
    let gone = call(&mut w.cem, Method::GET, &path, None).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE channel_id::text = $1")
        .bind(&post)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let log = get(&mut w.ada, &format!("/api/servers/{}/audit", w.server)).await;
    let entry = &log["entries"][0];
    assert_eq!(entry["action"], "channel.post_delete", "{log}");
}

#[sqlx::test]
async fn deleting_a_forum_deletes_its_posts(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let path = format!("/api/channels/{}", w.forum);
    fine(call(&mut w.ada, Method::DELETE, &path, None).await);
    let gone = call(&mut w.bob, Method::GET, &format!("/api/posts/{post}"), None).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

/// Its author and whoever replied follow a post: a reply is unread for them
/// as an answer to their own message, and for nobody else.
#[sqlx::test]
async fn a_reply_is_unread_for_those_who_follow(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    fine(reply(&mut w.cem, &post, "Antwort").await);

    let row = unread_of(&mut w.bob, &post).await.expect("Bob opened it");
    assert_eq!(row["unread_count"], 1);
    assert_eq!(row["mention_count"], 1);
    assert_eq!(row["forum_id"], w.forum.as_str());
    assert_eq!(row["title"], "eins");
    let row = unread_of(&mut w.cem, &post).await.expect("Cem replied");
    assert_eq!(row["unread_count"], 0, "what was there before is read");
    assert!(unread_of(&mut w.ada, &post).await.is_none());

    let follow = format!("/api/posts/{post}/follow");
    fine(call(&mut w.ada, Method::PUT, &follow, None).await);
    let row = unread_of(&mut w.ada, &post).await.expect("Ada follows");
    assert_eq!(row["unread_count"], 0);
    fine(reply(&mut w.cem, &post, "noch eine").await);
    let row = unread_of(&mut w.ada, &post).await.unwrap();
    assert_eq!(row["unread_count"], 1);

    let read = format!("/api/forums/{}/read", w.forum);
    let read = fine(call(&mut w.bob, Method::PUT, &read, None).await);
    assert_eq!(read[0]["channel_id"], post.as_str());
    let row = unread_of(&mut w.bob, &post).await.unwrap();
    assert_eq!(row["unread_count"], 0);

    // Who stopped does not start again with their next reply.
    fine(call(&mut w.cem, Method::DELETE, &follow, None).await);
    fine(reply(&mut w.cem, &post, "nur so").await);
    assert!(unread_of(&mut w.cem, &post).await.is_none());
    // Asking to is another matter, and what came meanwhile is not news.
    fine(reply(&mut w.bob, &post, "ohne Cem").await);
    fine(call(&mut w.cem, Method::PUT, &follow, None).await);
    let row = unread_of(&mut w.cem, &post).await.expect("Cem follows");
    assert_eq!(row["unread_count"], 0);
}

/// Who joins without the right to read what was written before sees no older
/// post in the list, and of one opened by its link not the text.
#[sqlx::test]
async fn without_read_history_a_forum_starts_at_the_join(pool: PgPool) {
    let state = common::state(pool);
    let w = &mut world(&state).await;
    let old = opened(&mut w.bob, &w.forum, "von früher").await;
    let server = format!("/api/servers/{}", w.server);
    let detail = get(&mut w.ada, &server).await;
    let kept: Vec<&Value> = detail["member_permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| **p != "read_history")
        .collect();
    fine(patch(&mut w.ada, &server, json!({"member_permissions": kept})).await);
    let mut dora = person(&state, "Dora").await;
    let invite = fine(
        w.ada
            .send(Method::POST, &format!("{server}/invites"), Some(json!({})))
            .await,
    );
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
    fine(dora.send(Method::POST, &join, None).await);
    opened(&mut w.bob, &w.forum, "von heute").await;

    let page = listed(&mut dora, &w.forum, "").await;
    assert_eq!(titles(&page["posts"]), ["von heute"]);
    let card = get(&mut dora, &format!("/api/posts/{old}")).await;
    assert_eq!(card["excerpt"], Value::Null);
    assert_eq!(card["first_message_id"], Value::Null);
}

/// The line under an ended poll moves the post up, and nobody is told it as
/// if someone had answered them.
#[sqlx::test]
async fn an_ended_poll_is_activity_but_no_answer(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let poll = json!({"poll": {"question": "Wann?", "answers": ["Sa", "So"],
                               "multiple": false, "duration_hours": 1}});
    let path = format!("/api/channels/{post}/messages");
    let poll = id(&fine(
        call(&mut w.cem, Method::POST, &path, Some(poll)).await,
    ));
    let read = format!("/api/channels/{post}/read");
    fine(call(&mut w.bob, Method::PUT, &read, Some(json!({}))).await);
    let card = format!("/api/posts/{post}");
    let before = get(&mut w.bob, &card).await;
    fine(
        call(
            &mut w.cem,
            Method::POST,
            &format!("/api/messages/{poll}/poll/end"),
            None,
        )
        .await,
    );
    let after = get(&mut w.bob, &card).await;
    assert_ne!(after["last_activity_at"], before["last_activity_at"]);
    assert_eq!(after["reply_count"], 2);
    let row = unread_of(&mut w.bob, &post).await.unwrap();
    assert_eq!(row["mention_count"], 0, "{row}");
}

/// A ban that deletes what someone wrote takes the posts they opened, but
/// not one someone else answered in.
#[sqlx::test]
async fn a_ban_with_messages_takes_the_posts_along(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    opened(&mut w.cem, &w.forum, "Spam").await;
    let answered = opened(&mut w.cem, &w.forum, "beantwortet").await;
    fine(reply(&mut w.bob, &answered, "lass das").await);
    let path = format!("/api/servers/{}/ban", w.server);
    let ban = json!({"user_id": w.cem.user_id(), "delete_messages_seconds": 86400});
    fine(call(&mut w.ada, Method::POST, &path, Some(ban)).await);
    let page = listed(&mut w.ada, &w.forum, "").await;
    assert_eq!(titles(&page["posts"]), ["beantwortet"]);
}

#[sqlx::test]
async fn a_post_takes_the_notification_settings_of_its_forum(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let settings = |channel: &str| format!("/api/channels/{channel}/notification-settings");
    let quiet = json!({"level": "none", "muted": true, "muted_until": null});
    let path = settings(&w.forum);
    fine(call(&mut w.bob, Method::PUT, &path, Some(quiet.clone())).await);
    let row = unread_of(&mut w.bob, &post).await.unwrap();
    assert_eq!(row["level"], "none");
    assert_eq!(row["muted"], true);
    let res = call(&mut w.bob, Method::PUT, &settings(&post), Some(quiet)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn the_search_finds_a_post_by_title_and_by_text(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "Rasenmäher springt nicht an").await;
    fine(reply(&mut w.cem, &post, "Zündkerze prüfen").await);
    for path in [
        format!("/api/channels/{}/messages/search", w.forum),
        format!("/api/servers/{}/messages/search", w.server),
    ] {
        let found = get(&mut w.ada, &format!("{path}?q=Rasenm%C3%A4her")).await;
        assert_eq!(titles(&found["posts"]), ["Rasenmäher springt nicht an"]);
        assert!(
            found["matched"]
                .as_array()
                .unwrap()
                .contains(&json!("rasenmäher"))
        );
        let found = get(&mut w.ada, &format!("{path}?q=Z%C3%BCndkerze")).await;
        assert_eq!(found["messages"][0]["channel_id"], post.as_str());
        assert_eq!(
            found["places"][&post],
            json!({"forum_id": w.forum, "title": "Rasenmäher springt nicht an"})
        );
        assert!(found.get("posts").is_none(), "{found}");
    }
}

#[sqlx::test]
async fn a_media_post_needs_a_file_but_no_title(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let gallery = make_gallery(w).await;
    let words = json!({"title": "Urlaub", "content": "Bilder folgen"});
    let res = open(&mut w.bob, &gallery, words).await;
    field_error(&res, "attachment_ids", "required");
    assert_eq!(listed(&mut w.bob, &gallery, "").await["posts"], json!([]));

    let file = upload_text(&mut w.bob, &gallery, "strand.txt").await;
    let made = fine(open(&mut w.bob, &gallery, json!({"attachment_ids": [file]})).await);
    assert_eq!(made["title"], "");
    assert_eq!(made["media"][0]["id"], file.as_str());

    // Its author names it later, and takes the name away again.
    let path = format!("/api/posts/{}", id(&made));
    for title in ["Strand", ""] {
        let named = fine(patch(&mut w.bob, &path, json!({"title": title})).await);
        assert_eq!(named["title"], title);
    }
    // A forum's post keeps one.
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let res = patch(
        &mut w.bob,
        &format!("/api/posts/{post}"),
        json!({"title": ""}),
    )
    .await;
    field_error(&res, "title", "required");
}

#[sqlx::test]
async fn a_media_channel_lists_the_posts_that_still_have_a_file(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let gallery = make_gallery(w).await;
    let sea = tag(&mut w.ada, &gallery, "Meer").await;
    let first = upload_text(&mut w.bob, &gallery, "eins.txt").await;
    let second = upload_text(&mut w.bob, &gallery, "zwei.txt").await;
    let body = json!({
        "title": "Strand", "content": "Sommer", "tag_ids": [sea],
        "attachment_ids": [first, second], "attachment_spoilers": {&first: true},
    });
    let post = id(&fine(open(&mut w.bob, &gallery, body).await));
    let query = format!("?tags={sea}&limit=50&sort=newest");
    let tile = &listed(&mut w.cem, &gallery, &query).await["posts"][0];
    assert_eq!(each(&tile["media"], "filename"), ["eins.txt", "zwei.txt"]);
    assert_eq!(tile["media"][0]["spoiler"], true);

    let message = format!(
        "/api/messages/{}",
        tile["first_message_id"].as_str().unwrap()
    );
    let without = |file: &str| json!({"remove_attachment_ids": [file]});
    fine(patch(&mut w.bob, &message, without(&first)).await);
    let tile = &listed(&mut w.cem, &gallery, "").await["posts"][0];
    assert_eq!(each(&tile["media"], "filename"), ["zwei.txt"]);
    fine(patch(&mut w.bob, &message, without(&second)).await);

    // Out of the grid, pinned or not, but not deleted.
    let path = format!("/api/posts/{post}");
    for pinned in [true, false] {
        fine(patch(&mut w.ada, &path, json!({"pinned": pinned})).await);
        let page = listed(&mut w.cem, &gallery, "").await;
        assert_eq!(page, json!({"pinned": [], "posts": []}));
    }
    assert!(get(&mut w.cem, &path).await.get("media").is_none());
    let search = format!("/api/channels/{gallery}/messages/search?q=Strand");
    assert_eq!(titles(&get(&mut w.cem, &search).await["posts"]), ["Strand"]);
}

/// A post is behind the notice of its channel (GEL-264).
#[sqlx::test]
async fn a_media_channels_content_warning_holds_for_its_posts(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let gallery = make_gallery(w).await;
    let file = upload_text(&mut w.bob, &gallery, "eins.txt").await;
    let post = id(&fine(
        open(&mut w.bob, &gallery, json!({"attachment_ids": [file]})).await,
    ));
    let warning = json!({"content_warning": "adult"});
    let path = format!("/api/channels/{gallery}");
    fine(patch(&mut w.ada, &path, warning.clone()).await);
    for (confirmed, hidden) in [(false, true), (true, false)] {
        if confirmed {
            let path = format!("{path}/acknowledge");
            fine(call(&mut w.bob, Method::POST, &path, Some(warning.clone())).await);
        }
        for channel in [&gallery, &post] {
            let row = unread_of(&mut w.bob, channel).await.expect("a row");
            assert_eq!(row["content_hidden"], hidden, "{row}");
        }
    }
}

/// A v0.31 desktop app fails to read a channel kind it does not know, and
/// with it the whole server. remove in v0.33
#[sqlx::test]
async fn a_client_that_does_not_know_forums_gets_none(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let gallery = make_gallery(w).await;
    let body = json!({"title": "eins", "content": format!("<@{}> rot", w.ada.user_id())});
    let post = id(&fine(open(&mut w.bob, &w.forum, body).await));
    let follow = format!("/api/posts/{post}/follow");
    fine(call(&mut w.ada, Method::PUT, &follow, None).await);
    fine(reply(&mut w.bob, &post, "rot").await);

    let server = format!("/api/servers/{}", w.server);
    let old = async |client: &mut Client, path: &str| {
        fine(call_as(OLD, client, Method::GET, path, None).await)
    };
    let detail = old(&mut w.ada, &server).await;
    assert!(detail.get("forums").is_none());
    let kinds = each(&detail["channels"], "kind");
    assert!(kinds.iter().all(|kind| !["forum", "media"].contains(kind)));
    let rows = old(&mut w.ada, "/api/messages/unread").await;
    for row in rows.as_array().unwrap() {
        assert!(row["channel_id"] != post.as_str() && row["channel_id"] != w.forum.as_str());
        assert!(row.get("forum_id").is_none());
    }
    let found = old(&mut w.ada, &format!("{server}/messages/search?q=rot")).await;
    assert_eq!(found["messages"], json!([]));
    let mentions = old(&mut w.ada, "/api/me/mentions").await;
    assert_eq!(mentions["mentions"], json!([]));
    let template = old(&mut w.ada, &format!("{server}/template")).await;
    let channels = template["layout"]["channels"].as_array().unwrap();
    assert!(
        channels
            .iter()
            .all(|c| c["kind"] != "forum" && c["kind"] != "media")
    );
    let messages = get(&mut w.ada, &format!("/api/channels/{post}/messages")).await;
    let flagged = messages["messages"][1]["id"].as_str().unwrap();
    let flag = format!("/api/messages/{flagged}/flags");
    let body = json!({"reason": "spam"});
    fine(call(&mut w.cem, Method::POST, &flag, Some(body)).await);
    let flags = old(&mut w.ada, &format!("{server}/flags")).await;
    assert_eq!(flags, json!({"total": 0, "flags": []}));
    // Not by their ids either, say from a link someone sent.
    for path in [
        format!("/api/channels/{}/posts", w.forum),
        format!("/api/channels/{gallery}/posts"),
        format!("/api/channels/{}/notification-settings", w.forum),
        format!("/api/channels/{post}/messages"),
        format!("/api/channels/{post}/pins"),
    ] {
        let res = call_as(OLD, &mut w.ada, Method::GET, &path, None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{path}");
    }

    // The same account's new client reads all of it.
    let mentions = get(&mut w.ada, "/api/me/mentions").await;
    let flags = get(&mut w.ada, &format!("{server}/flags")).await;
    assert_eq!(flags["total"], 1);
    let mention = &mentions["mentions"][0];
    assert_eq!(mention["forum_name"], "hilfe");
    assert_eq!(mention["forum_id"], w.forum.as_str());
    assert_eq!(mention["channel_name"], "eins");
}

#[sqlx::test]
async fn a_template_keeps_a_forum_without_its_posts(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let change = json!({"topic": "Eine Frage je Beitrag", "require_tag": true});
    fine(patch(&mut w.ada, &format!("/api/channels/{}", w.forum), change).await);
    opened_with(&mut w.bob, &w.forum, &w.idea).await;
    let path = format!("/api/servers/{}/template", w.server);
    let made = fine(call(&mut w.ada, Method::POST, &path, None).await);
    let body = json!({"name": "Kopie", "template": made["code"]});
    let copy = fine(call(&mut w.cem, Method::POST, "/api/servers", Some(body)).await);
    let channels = copy["channels"].as_array().unwrap();
    let forum = channels.iter().find(|c| c["kind"] == "forum").unwrap();
    assert_eq!(forum["name"], "hilfe");
    assert_eq!(forum["topic"], "Eine Frage je Beitrag");
    assert_eq!(forum["require_tag"], true);
    assert_eq!(each(&forum["tags"], "name"), ["Frage", "Idee"]);
    let page = listed(&mut w.cem, &id(forum), "").await;
    assert_eq!(page["posts"], json!([]));
}

async fn opened_with(client: &mut Client, forum: &str, tag: &str) {
    let body = json!({"title": "x", "content": "x", "tag_ids": [tag]});
    fine(open(client, forum, body).await);
}

/// `client`'s socket as a client that `knows` forums or does not, with its
/// first heartbeat behind it.
async fn socket(addr: std::net::SocketAddr, client: &Client, knows: &str) -> Ws {
    let session = client.jar.get("gelabber_session").map(String::as_str);
    let mut ws = ws::connect_to(addr, &format!("/ws?knows={knows}"), session, None).await;
    ws::registered(&mut ws).await;
    ws
}

async fn subscribe(ws: &mut Ws, server: &str, channel: &str) {
    ws::send(ws, json!({"op": "s", "s": server, "c": channel})).await;
    until(ws, |f| f["op"] == "ok" && f["c"] == channel).await;
}

#[sqlx::test]
async fn whoever_has_the_forum_open_hears_of_its_posts(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let w = &mut world(&state).await;
    let mut ada = socket(addr, &w.ada, NEW).await;
    subscribe(&mut ada, &w.server, &w.forum).await;
    let is_post = |post: String| {
        move |f: &Value| f["op"] == "po" && f["p"] == post.as_str() && f["x"] != true
    };

    let post = opened(&mut w.bob, &w.forum, "eins").await;
    until(&mut ada, is_post(post.clone())).await;
    fine(reply(&mut w.cem, &post, "Antwort").await);
    let frame = until(&mut ada, is_post(post.clone())).await;
    assert_eq!(frame["c"], w.forum.as_str());

    // Whoever has only the post open hears that it is gone, also when the
    // check of their topics came first.
    let mut cem = socket(addr, &w.cem, NEW).await;
    ws::send(&mut cem, json!({"op": "s", "s": w.server})).await;
    subscribe(&mut cem, &w.server, &post).await;
    let path = format!("/api/posts/{post}");
    fine(call(&mut w.ada, Method::DELETE, &path, None).await);
    let gone = |f: &Value| f["op"] == "po" && f["x"] == true;
    until(&mut ada, gone).await;
    until(&mut cem, gone).await;
    until(&mut cem, |f| f["op"] == "fp").await;
}

/// The grid shows a picture's thumbnail once it is there, without the post
/// open (GEL-276).
#[sqlx::test]
async fn a_media_channel_hears_of_a_finished_thumbnail(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let w = &mut world(&state).await;
    let gallery = make_gallery(w).await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(900, 600)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let file = upload(&mut w.bob, &gallery, "a.png", "image/png", png.get_ref()).await;
    let made = fine(open(&mut w.bob, &gallery, json!({"attachment_ids": [file]})).await);
    assert!(made["media"][0].get("thumbnail").is_none(), "{made}");

    let mut cem = socket(addr, &w.cem, NEW).await;
    subscribe(&mut cem, &w.server, &gallery).await;
    while gelabber_api::attachments::media::run_once(&state)
        .await
        .unwrap()
    {}
    let post = id(&made);
    until(&mut cem, |f| f["op"] == "po" && f["p"] == post.as_str()).await;
    let card = get(&mut w.cem, &format!("/api/posts/{post}")).await;
    assert_eq!(card["media"][0]["thumbnail"], true, "{card}");
}

/// A mention reaches someone who does not follow the post, whose clients do
/// not have its topic. A client that does not know forums hears of nothing.
#[sqlx::test]
async fn a_mention_in_a_post_reaches_whoever_does_not_follow_it(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let w = &mut world(&state).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let mut new = socket(addr, &w.cem, NEW).await;
    let mut old = socket(addr, &w.cem, OLD).await;
    for channel in [&w.forum, &post] {
        ws::send(&mut old, json!({"op": "s", "s": w.server, "c": channel})).await;
        let refused = until(&mut old, |f| f["c"] == channel.as_str()).await;
        assert_eq!(refused["e"], "not_found", "{refused}");
    }

    let text = format!("schau mal <@{}>", w.cem.user_id());
    fine(reply(&mut w.bob, &post, &text).await);
    let frame = until(&mut new, |f| f["op"] == "mp").await;
    assert_eq!(frame["c"], w.forum.as_str());
    assert_eq!(frame["t"], "eins");
    assert_eq!(frame["d"]["content"], text);
    assert_eq!(frame["d"]["channel_id"], post.as_str());
    assert_eq!(frame["p"], true);
    assert!(
        unread_of(&mut w.cem, &post).await.is_none(),
        "a mention makes nobody follow"
    );

    // Following and reading reach the new client's other sockets alone.
    let follow = format!("/api/posts/{post}/follow");
    fine(call(&mut w.cem, Method::PUT, &follow, None).await);
    until(&mut new, |f| f["op"] == "fp").await;
    fine(reply(&mut w.bob, &post, "noch was").await);
    let read = format!("/api/channels/{post}/read");
    fine(call(&mut w.cem, Method::PUT, &read, Some(json!({}))).await);
    until(&mut new, |f| f["op"] == "rd").await;
    // The account's next frame that every client knows comes after all that.
    let locale = json!({"locale": "en"});
    fine(call(&mut w.cem, Method::PUT, "/api/me/locale", Some(locale)).await);
    let (_, before) = until_skipping(&mut old, |f| f["op"] == "lc").await;
    assert_eq!(before, Vec::<Value>::new());
}

/// After 30 quiet days a post is in nobody's list, so no client has its
/// topic: the reply that wakes it reaches each follower by itself.
#[sqlx::test]
async fn a_reply_that_wakes_a_post_reaches_its_followers(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let w = &mut world(&state).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    sqlx::query("UPDATE posts SET last_activity_at = now() - interval '31 days'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(unread_of(&mut w.bob, &post).await.is_none());
    let mut bob = socket(addr, &w.bob, NEW).await;
    fine(reply(&mut w.cem, &post, "noch aktuell?").await);
    let (frame, before) = until_skipping(&mut bob, |f| f["op"] == "mp").await;
    assert_eq!(frame["d"]["content"], "noch aktuell?");
    if !before.iter().any(|f| f["op"] == "fp") {
        until(&mut bob, |f| f["op"] == "fp").await;
    }
    assert!(unread_of(&mut w.bob, &post).await.is_some());
}

/// `@here` in a woken post reaches a follower who may ignore it; `p` tells it
/// from a message that names them, which an answer to theirs only does
/// through what `mp` leaves out.
#[sqlx::test]
async fn a_woken_post_says_whether_the_reply_names_its_follower(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let w = &mut world(&state).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let messages = format!("/api/channels/{post}/messages");
    let first = id(&get(&mut w.bob, &messages).await["messages"][0]);
    let bob = w.bob.user_id().to_owned();
    let path = format!("/api/servers/{}/roles", w.server);
    let role = json!({"name": "Hilfe", "color": "blue", "mentionable": true});
    let role = id(&fine(
        call(&mut w.ada, Method::POST, &path, Some(role)).await,
    ));
    let path = format!("/api/servers/{}/members/{bob}/roles", w.server);
    let held = json!({"role_ids": [role]});
    fine(call(&mut w.ada, Method::PUT, &path, Some(held)).await);
    let mut socket = socket(addr, &w.bob, NEW).await;

    for (body, personal) in [
        (json!({"content": "@here noch aktuell?"}), false),
        (json!({"content": "@everyone noch aktuell?"}), false),
        (json!({"content": format!("<@{bob}> noch aktuell?")}), true),
        (
            json!({"content": format!("<@&{role}> noch aktuell?")}),
            true,
        ),
        (json!({"content": "noch aktuell?", "reply_to": first}), true),
        (json!({"content": "noch aktuell?"}), false),
    ] {
        sqlx::query("UPDATE posts SET last_activity_at = now() - interval '31 days'")
            .execute(&pool)
            .await
            .unwrap();
        fine(call(&mut w.ada, Method::POST, &messages, Some(body.clone())).await);
        let frame = until(&mut socket, |f| f["op"] == "mp").await;
        assert_eq!(frame["d"]["content"], body["content"]);
        assert_eq!(frame["p"], personal, "{frame}");
    }
}

/// A copy and a scheduled message name the post's forum with its id, whose
/// content notice (GEL-264) stands before the post's title.
#[sqlx::test]
async fn forwarded_and_scheduled_replies_say_which_forum_it_is(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    let original = id(&fine(reply(&mut w.cem, &post, "Antwort").await));
    let body = json!({"name": "treff", "kind": "text"});
    let path = format!("/api/servers/{}/channels", w.server);
    let target = id(&fine(
        call(&mut w.ada, Method::POST, &path, Some(body)).await,
    ));
    let path = format!("/api/channels/{target}/messages");
    let body = json!({"forward_of": original});
    let copy = fine(call(&mut w.cem, Method::POST, &path, Some(body)).await);
    let page = get(&mut w.bob, &path).await;
    for copy in [&copy, page["messages"].as_array().unwrap().last().unwrap()] {
        let origin = &copy["forward"]["origin"];
        assert_eq!(origin["channel_id"], post.as_str(), "{copy}");
        assert_eq!(origin["forum_name"], "hilfe", "{copy}");
        assert_eq!(origin["forum_id"], w.forum.as_str(), "{copy}");
    }

    let later = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    let body = json!({"channel_id": post, "content": "später", "send_at": later});
    fine(call(&mut w.cem, Method::POST, "/api/me/scheduled", Some(body)).await);
    let waiting = get(&mut w.cem, "/api/me/scheduled").await;
    let target = &waiting["messages"][0]["target"];
    assert_eq!(target["channel_name"], "eins", "{waiting}");
    assert_eq!(target["forum_id"], w.forum.as_str(), "{waiting}");
}

/// The owner's statistics (GEL-288) know a forum, not its posts.
#[sqlx::test]
async fn the_statistics_count_the_posts_messages_for_the_forum(pool: PgPool) {
    let w = &mut world(&common::state(pool)).await;
    let post = opened(&mut w.bob, &w.forum, "eins").await;
    fine(reply(&mut w.cem, &post, "Antwort").await);
    opened(&mut w.cem, &w.forum, "zwei").await;
    let path = format!("/api/servers/{}/stats", w.server);
    let stats = get(&mut w.ada, &path).await;
    let forum = json!([{"channel_id": w.forum, "count": 3}]);
    assert_eq!(stats["text_channels"], forum);
    let old = fine(call_as(OLD, &mut w.ada, Method::GET, &path, None).await);
    assert_eq!(old["text_channels"], json!([]));

    // What was written stays counted once its post is gone.
    fine(
        call(
            &mut w.ada,
            Method::DELETE,
            &format!("/api/posts/{post}"),
            None,
        )
        .await,
    );
    assert_eq!(get(&mut w.ada, &path).await["text_channels"], forum);
}

/// A report names the post and its forum; a picture's post without a title
/// (GEL-276) has its channel alone.
#[sqlx::test]
async fn a_report_names_the_post_and_its_forum(pool: PgPool) {
    let w = &mut world(&common::state(pool.clone())).await;
    let gallery = make_gallery(w).await;
    let picture = upload_text(&mut w.bob, &gallery, "a.txt").await;
    let untitled = json!({"title": "", "content": "", "attachment_ids": [picture]});
    let untitled = id(&fine(open(&mut w.bob, &gallery, untitled).await));
    let titled = opened(&mut w.bob, &w.forum, "eins").await;
    for (post, named) in [
        (
            &titled,
            json!({"id": titled, "name": "eins", "forum_name": "hilfe"}),
        ),
        (
            &untitled,
            json!({"id": untitled, "name": "", "forum_name": "fotos"}),
        ),
    ] {
        let messages = get(&mut w.cem, &format!("/api/channels/{post}/messages")).await;
        let path = format!("/api/messages/{}/reports", id(&messages["messages"][0]));
        let body = json!({"reason": "spam"});
        let filed = id(&fine(
            call(&mut w.cem, Method::POST, &path, Some(body)).await,
        ));
        let snapshot: Value = sqlx::query_scalar("SELECT snapshot FROM reports WHERE id = $1")
            .bind(uuid::Uuid::parse_str(&filed).unwrap())
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(snapshot["channel"], named);
    }
}
