//! Group conversations among friends (GEL-311): created, named, added to
//! and left by their members, read by each from when they joined, and
//! invisible to a client that does not know groups.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{Client, Response};

/// What a client that knows groups sends on every request.
const KNOWS: &str = "x-gelabber-knows";

/// A request as a v0.28 client sends it.
async fn call(client: &mut Client, method: Method, path: &str, body: Option<Value>) -> Response {
    client
        .send_with(method, path, body, |builder| {
            builder
                .headers_mut()
                .unwrap()
                .insert(KNOWS, "groups".parse().unwrap());
        })
        .await
}

async fn person(state: &gelabber_api::AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let email = format!("{}@example.com", name.to_lowercase());
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada is friends with each of the others; they are not friends with each
/// other.
struct World {
    state: gelabber_api::AppState,
    ada: Client,
    bob: Client,
    cara: Client,
    dan: Client,
}

impl World {
    async fn new(state: gelabber_api::AppState) -> Self {
        let ada = person(&state, "Ada").await;
        let bob = person(&state, "Bob").await;
        let cara = person(&state, "Cara").await;
        let dan = person(&state, "Dan").await;
        for other in [&bob, &cara, &dan] {
            ada.befriend(other.user_id()).await;
        }
        Self {
            state,
            ada,
            bob,
            cara,
            dan,
        }
    }

    fn id(client: &Client) -> String {
        client.user_id().to_owned()
    }
}

async fn create(client: &mut Client, ids: &[&str], name: Option<&str>) -> Response {
    call(
        client,
        Method::POST,
        "/api/dms/groups",
        Some(json!({ "user_ids": ids, "name": name })),
    )
    .await
}

/// Ada's group with Bob and Cara, by its id.
async fn group_of_three(w: &mut World) -> String {
    let (bob, cara) = (World::id(&w.bob), World::id(&w.cara));
    let res = create(&mut w.ada, &[&bob, &cara], Some("Wandern")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn say(client: &mut Client, channel: &str, text: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": text })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// The texts `client` reads in `channel`, system lines by their kind.
async fn history(client: &mut Client, channel: &str) -> Vec<String> {
    let res = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut texts: Vec<String> = res.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| match m["system"]["kind"].as_str() {
            Some(kind) => format!("[{kind}]"),
            None => m["content"].as_str().unwrap().to_owned(),
        })
        .collect();
    texts.sort();
    texts
}

/// The system lines of `channel`, oldest first.
async fn lines(client: &mut Client, channel: &str) -> Vec<Value> {
    let res = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut lines: Vec<Value> = res.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| !m["system"].is_null())
        .cloned()
        .collect();
    lines.sort_by_key(|m| m["created_at"].as_str().unwrap().to_owned());
    lines
}

async fn list_ids(client: &mut Client, knows: bool) -> Vec<String> {
    let res = if knows {
        call(client, Method::GET, "/api/dms", None).await
    } else {
        client.send(Method::GET, "/api/dms", None).await
    };
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test]
async fn a_group_starts_with_friends_and_lists_everyone_in_it(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let (ada, bob, cara) = (World::id(&w.ada), World::id(&w.bob), World::id(&w.cara));

    let res = create(&mut w.ada, &[&bob, &cara], Some("  Wandern ")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let group = &res.body;
    assert_eq!(group["kind"], "group");
    assert_eq!(group["name"], "Wandern");
    let mut members: Vec<&str> = group["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    members.sort();
    let mut expected = vec![ada.as_str(), bob.as_str(), cara.as_str()];
    expected.sort();
    assert_eq!(members, expected);
    assert!(group["members"][0]["joined_at"].is_string(), "{group}");
    assert!(group.get("last_message").is_none(), "{group}");
    let id = group["id"].as_str().unwrap().to_owned();

    // Every member lists it and reads it by id; Dan, outside, does neither.
    for client in [&mut w.ada, &mut w.bob, &mut w.cara] {
        assert_eq!(list_ids(client, true).await, std::slice::from_ref(&id));
        let got = call(client, Method::GET, &format!("/api/dms/{id}"), None).await;
        assert_eq!(got.status, StatusCode::OK, "{}", got.body);
        assert_eq!(got.body["name"], "Wandern");
    }
    assert!(list_ids(&mut w.dan, true).await.is_empty());
    let got = call(&mut w.dan, Method::GET, &format!("/api/dms/{id}"), None).await;
    assert_eq!(got.status, StatusCode::NOT_FOUND);

    // Without a name it has none; the list orders by the newest message.
    let unnamed = create(&mut w.ada, &[&bob, &cara], Some("   ")).await;
    assert_eq!(unnamed.status, StatusCode::CREATED, "{}", unnamed.body);
    assert!(unnamed.body.get("name").is_none(), "{}", unnamed.body);
    let unnamed = unnamed.body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        list_ids(&mut w.bob, true).await,
        [unnamed.clone(), id.clone()]
    );
    say(&mut w.cara, &id, "Wann geht es los?").await;
    assert_eq!(list_ids(&mut w.bob, true).await, [id.clone(), unnamed]);
    let listed = call(&mut w.bob, Method::GET, "/api/dms", None).await;
    assert_eq!(
        listed.body[0]["last_message"]["excerpt"],
        "Wann geht es los?"
    );
}

#[sqlx::test]
async fn creating_checks_the_people_and_the_name(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let (ada, bob, cara) = (World::id(&w.ada), World::id(&w.bob), World::id(&w.cara));
    let unknown = uuid::Uuid::new_v4().to_string();
    let field = |res: &Response, name: &str| {
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert!(res.body["fields"][name].is_string(), "{}", res.body);
    };

    field(&create(&mut w.ada, &[&bob], None).await, "user_ids");
    field(&create(&mut w.ada, &[&bob, &ada], None).await, "user_ids");
    field(&create(&mut w.ada, &[&bob, &bob], None).await, "user_ids");
    field(
        &create(&mut w.ada, &[&bob, &unknown], None).await,
        "user_ids",
    );
    let ten: Vec<String> = (0..9).map(|_| uuid::Uuid::new_v4().to_string()).collect();
    let mut ten: Vec<&str> = ten.iter().map(String::as_str).collect();
    ten.push(&bob);
    field(&create(&mut w.ada, &ten, None).await, "user_ids");
    let long = "x".repeat(51);
    field(
        &create(&mut w.ada, &[&bob, &cara], Some(&long)).await,
        "name",
    );

    assert!(list_ids(&mut w.ada, true).await.is_empty());
}

#[sqlx::test]
async fn only_friends_of_the_one_who_adds_join_and_the_refusal_names_them(pool: PgPool) {
    let mut w = World::new(common::state(pool.clone())).await;
    let (bob, cara, dan) = (World::id(&w.bob), World::id(&w.cara), World::id(&w.dan));

    // Bob is no friend of Cara's: she cannot start a group with him.
    common::befriend(&pool, &cara, &dan).await;
    let res = create(&mut w.cara, &[&dan, &bob], None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "group_member_refused");
    assert_eq!(res.body["message"], "Bob kann nicht hinzugefügt werden.");
    assert!(list_ids(&mut w.cara, true).await.is_empty());
    assert!(list_ids(&mut w.dan, true).await.is_empty());

    // Nor add him to one: nothing is written.
    let res = create(&mut w.ada, &[&cara, &dan], None).await;
    let id = res.body["id"].as_str().unwrap().to_owned();
    let res = call(
        &mut w.cara,
        Method::POST,
        &format!("/api/dms/{id}/members"),
        Some(json!({ "user_ids": [bob] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["message"], "Bob kann nicht hinzugefügt werden.");
    assert!(lines(&mut w.ada, &id).await.is_empty());
    assert!(list_ids(&mut w.bob, true).await.is_empty());
}

async fn block(client: &mut Client, user: &str) {
    let res = client
        .send(Method::PUT, &format!("/api/users/me/blocks/{user}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
}

#[sqlx::test]
async fn a_block_either_way_keeps_people_apart(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let (bob, cara, dan) = (World::id(&w.bob), World::id(&w.cara), World::id(&w.dan));

    // Bob blocks Cara: a new group of both is refused, naming the first.
    block(&mut w.bob, &cara).await;
    let res = create(&mut w.ada, &[&bob, &cara], None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["message"], "Bob kann nicht hinzugefügt werden.");

    // Dan blocks Bob, who is in the group: Dan cannot be added to it.
    let res = create(&mut w.ada, &[&bob, &dan], None).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id = res.body["id"].as_str().unwrap().to_owned();
    let eve = person(&w.state, "Eve").await;
    let eve = World::id(&eve);
    w.ada.befriend(&eve).await;
    block(&mut w.dan, &eve).await;
    let res = call(
        &mut w.ada,
        Method::POST,
        &format!("/api/dms/{id}/members"),
        Some(json!({ "user_ids": [eve] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["message"], "Eve kann nicht hinzugefügt werden.");
    assert!(lines(&mut w.ada, &id).await.is_empty());
}

#[sqlx::test]
async fn renaming_writes_a_line_with_the_new_name(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let path = format!("/api/dms/{id}");

    let res = call(
        &mut w.bob,
        Method::PATCH,
        &path,
        Some(json!({ "name": " Gipfel " })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "Gipfel");
    // The same name again changes nothing and writes nothing.
    call(
        &mut w.bob,
        Method::PATCH,
        &path,
        Some(json!({ "name": "Gipfel" })),
    )
    .await;
    let res = call(
        &mut w.cara,
        Method::PATCH,
        &path,
        Some(json!({ "name": null })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body.get("name").is_none(), "{}", res.body);

    let lines = lines(&mut w.ada, &id).await;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["system"]["kind"], "group_renamed");
    assert_eq!(lines[0]["system"]["params"]["by"]["id"], World::id(&w.bob));
    assert_eq!(lines[0]["system"]["params"]["by"]["name"], "Bob");
    assert_eq!(lines[0]["system"]["params"]["name"], "Gipfel");
    assert_eq!(lines[0]["content"], "Bob\nGipfel");
    assert_eq!(lines[1]["system"]["params"]["by"]["name"], "Cara");
    assert!(
        lines[1]["system"]["params"]["name"].is_null(),
        "{}",
        lines[1]
    );

    // Not a member, a 1:1 DM, or a name too long.
    let res = call(
        &mut w.dan,
        Method::PATCH,
        &path,
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let dm = call(
        &mut w.ada,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": World::id(&w.dan) })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let res = call(
        &mut w.ada,
        Method::PATCH,
        &format!("/api/dms/{dm}"),
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let long = "x".repeat(51);
    let res = call(
        &mut w.ada,
        Method::PATCH,
        &path,
        Some(json!({ "name": long })),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
}

#[sqlx::test]
async fn adding_writes_one_line_and_a_group_holds_ten(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let path = format!("/api/dms/{id}/members");
    let dan = World::id(&w.dan);

    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": [dan] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["members"].as_array().unwrap().len(), 4);
    let lines = lines(&mut w.dan, &id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["system"]["kind"], "group_added");
    assert_eq!(lines[0]["system"]["params"]["by"]["name"], "Ada");
    assert_eq!(
        lines[0]["system"]["params"]["users"],
        json!([{ "id": dan, "name": "Dan" }])
    );
    assert_eq!(list_ids(&mut w.dan, true).await, std::slice::from_ref(&id));

    // Someone in it already, or nobody at all.
    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": [dan] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": [] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);

    // Six more make ten; the seventh is one too many.
    let mut more = Vec::new();
    for n in 0..7 {
        let friend = person(&w.state, &format!("Freund{n}")).await;
        w.ada.befriend(friend.user_id()).await;
        more.push(World::id(&friend));
    }
    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": more })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "group_full");
    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": more[..6] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["members"].as_array().unwrap().len(), 10);
    let res = call(
        &mut w.ada,
        Method::POST,
        &path,
        Some(json!({ "user_ids": [more[6]] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
}

#[sqlx::test]
async fn creating_and_adding_have_a_limit_per_account(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let (bob, cara) = (World::id(&w.bob), World::id(&w.cara));
    let mut last = StatusCode::CREATED;
    for _ in 0..25 {
        last = create(&mut w.ada, &[&bob, &cara], None).await.status;
        if last != StatusCode::CREATED {
            break;
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[sqlx::test]
async fn leaving_writes_a_line_and_the_last_one_out_deletes_the_group(pool: PgPool) {
    let mut w = World::new(common::state(pool.clone())).await;
    let id = group_of_three(&mut w).await;
    let leave = format!("/api/dms/{id}/members/me");
    say(&mut w.bob, &id, "Bis bald").await;

    let res = call(&mut w.bob, Method::DELETE, &leave, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let lines = lines(&mut w.ada, &id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["system"]["kind"], "group_left");
    assert_eq!(lines[0]["system"]["params"]["user"]["name"], "Bob");
    let got = call(&mut w.ada, Method::GET, &format!("/api/dms/{id}"), None).await;
    assert_eq!(got.body["members"].as_array().unwrap().len(), 2);
    let res = call(&mut w.bob, Method::DELETE, &leave, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    call(&mut w.ada, Method::DELETE, &leave, None).await;
    let res = call(&mut w.cara, Method::DELETE, &leave, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let (channels, messages): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM channels WHERE id = $1::uuid), \
                (SELECT count(*) FROM messages WHERE channel_id = $1::uuid)",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((channels, messages), (0, 0));
}

#[sqlx::test]
async fn someone_added_again_reads_only_from_then_on(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    say(&mut w.ada, &id, "vorher").await;
    call(
        &mut w.bob,
        Method::DELETE,
        &format!("/api/dms/{id}/members/me"),
        None,
    )
    .await;
    say(&mut w.ada, &id, "ohne Bob").await;
    let bob = World::id(&w.bob);
    let res = call(
        &mut w.ada,
        Method::POST,
        &format!("/api/dms/{id}/members"),
        Some(json!({ "user_ids": [bob] })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    say(&mut w.cara, &id, "nachher").await;

    assert_eq!(history(&mut w.bob, &id).await, ["[group_added]", "nachher"]);
    let found = call(
        &mut w.bob,
        Method::GET,
        "/api/dms/messages/search?q=vorher",
        None,
    )
    .await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert!(
        found.body["messages"].as_array().unwrap().is_empty(),
        "{}",
        found.body
    );
    let listed = call(&mut w.bob, Method::GET, &format!("/api/dms/{id}"), None).await;
    assert_eq!(listed.body["last_message"]["excerpt"], "nachher");
    let unread = call(&mut w.bob, Method::GET, "/api/messages/unread", None).await;
    let row = unread
        .body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["channel_id"] == id.as_str());
    assert_eq!(row.unwrap()["unread_count"], 2, "{}", unread.body);
}

#[sqlx::test]
async fn pinning_works_and_closing_is_refused(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let dm = call(
        &mut w.bob,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": World::id(&w.ada) })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    assert_eq!(list_ids(&mut w.bob, true).await, [dm.clone(), id.clone()]);

    let res = call(&mut w.bob, Method::PUT, &format!("/api/dms/{id}/pin"), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["kind"], "group");
    assert!(res.body["pinned_at"].is_string(), "{}", res.body);
    assert_eq!(list_ids(&mut w.bob, true).await, [id.clone(), dm]);

    let res = call(
        &mut w.bob,
        Method::POST,
        &format!("/api/dms/{id}/close"),
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "group_not_closable");
}

/// Whether `body`, a list answer, names `id` anywhere.
fn names(body: &Value, id: &str) -> bool {
    body.to_string().contains(id)
}

#[sqlx::test]
async fn who_left_reads_and_does_nothing_more_there(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let bob = World::id(&w.bob);
    let cara = World::id(&w.cara);
    let mention = say(&mut w.ada, &id, &format!("<@{bob}> Kuchen?")).await;
    let message = mention["id"].as_str().unwrap().to_owned();
    let res = call(
        &mut w.bob,
        Method::PUT,
        &format!("/api/me/bookmarks/{message}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Members see each other's card, also without being friends.
    let card = call(&mut w.cara, Method::GET, &format!("/api/users/{bob}"), None).await;
    assert_eq!(card.status, StatusCode::OK, "{}", card.body);
    let before = call(&mut w.bob, Method::GET, "/api/me/mentions", None).await;
    assert!(names(&before.body, &message), "{}", before.body);

    call(
        &mut w.bob,
        Method::DELETE,
        &format!("/api/dms/{id}/members/me"),
        None,
    )
    .await;
    say(&mut w.ada, &id, "Kuchen ist da").await;

    let gone = |res: Response| assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let messages = format!("/api/channels/{id}/messages");
    gone(call(&mut w.bob, Method::GET, &messages, None).await);
    gone(
        call(
            &mut w.bob,
            Method::POST,
            &messages,
            Some(json!({ "content": "hallo?" })),
        )
        .await,
    );
    gone(
        call(
            &mut w.bob,
            Method::GET,
            &format!("/api/channels/{id}/pins"),
            None,
        )
        .await,
    );
    gone(
        call(
            &mut w.bob,
            Method::PUT,
            &format!("/api/messages/{message}/reactions/%F0%9F%98%80"),
            None,
        )
        .await,
    );
    gone(
        call(
            &mut w.bob,
            Method::PUT,
            &format!("/api/channels/{id}/notification-settings"),
            Some(json!({ "level": "none" })),
        )
        .await,
    );
    gone(
        call(
            &mut w.bob,
            Method::PUT,
            &format!("/api/channels/{id}/read"),
            Some(json!({})),
        )
        .await,
    );
    gone(call(&mut w.cara, Method::GET, &format!("/api/users/{bob}"), None).await);
    gone(call(&mut w.bob, Method::GET, &format!("/api/users/{cara}"), None).await);

    for path in [
        "/api/dms",
        "/api/messages/unread",
        "/api/me/mentions",
        "/api/dms/messages/search?q=kuchen",
    ] {
        let res = call(&mut w.bob, Method::GET, path, None).await;
        assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
        assert!(!names(&res.body, &id), "{path}: {}", res.body);
    }
    // The bookmark stays, without the message.
    let saved = call(&mut w.bob, Method::GET, "/api/me/bookmarks", None).await;
    let saved = &saved.body["bookmarks"][0];
    assert!(
        saved["saved"].is_null() || saved["saved"]["message"].is_null(),
        "{saved}"
    );
}

/// Bob, a v0.27 client, is in a group and has a DM with Ada. Each answer
/// that lists conversations or what is in them leaves the group out for
/// him and has it for the same account once the client says it knows
/// groups.
#[sqlx::test]
async fn a_client_that_does_not_know_groups_never_gets_one(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let bob = World::id(&w.bob);
    let dm = call(
        &mut w.ada,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": bob })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    say(&mut w.ada, &dm, "Hallo Bob").await;
    let mention = say(&mut w.ada, &id, &format!("<@{bob}> Kuchen?")).await;
    let message = mention["id"].as_str().unwrap().to_owned();
    call(
        &mut w.bob,
        Method::PUT,
        &format!("/api/me/bookmarks/{message}"),
        Some(json!({})),
    )
    .await;
    let res = call(
        &mut w.bob,
        Method::PUT,
        &format!("/api/channels/{id}/notification-settings"),
        Some(json!({ "muted": true })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let send_at = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    let res = call(
        &mut w.bob,
        Method::POST,
        "/api/me/scheduled",
        Some(json!({ "channel_id": id, "content": "später", "send_at": send_at })),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["target"]["kind"], "group");

    for path in [
        "/api/dms",
        "/api/messages/unread",
        "/api/me/mentions",
        "/api/dms/messages/search?q=kuchen",
        "/api/me/bookmarks",
        "/api/me/bookmarks/marks",
        "/api/me/scheduled",
        "/api/notification-settings",
    ] {
        let old = w.bob.send(Method::GET, path, None).await;
        assert_eq!(old.status, StatusCode::OK, "{path}: {}", old.body);
        assert!(
            !names(&old.body, &id) && !names(&old.body, &message),
            "{path}: {}",
            old.body
        );
        let new = call(&mut w.bob, Method::GET, path, None).await;
        assert!(
            names(&new.body, &id) || names(&new.body, &message),
            "{path}: {}",
            new.body
        );
    }
    assert_eq!(list_ids(&mut w.bob, false).await, std::slice::from_ref(&dm));

    let gone = |res: Response| assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let ada = World::id(&w.ada);
    gone(
        w.bob
            .send(Method::GET, &format!("/api/dms/{id}"), None)
            .await,
    );
    gone(
        w.bob
            .send(
                Method::POST,
                "/api/dms/groups",
                Some(json!({ "user_ids": [ada, World::id(&w.cara)] })),
            )
            .await,
    );
    gone(
        w.bob
            .send(
                Method::PATCH,
                &format!("/api/dms/{id}"),
                Some(json!({ "name": "x" })),
            )
            .await,
    );
    gone(
        w.bob
            .send(
                Method::POST,
                &format!("/api/dms/{id}/members"),
                Some(json!({ "user_ids": [World::id(&w.dan)] })),
            )
            .await,
    );
    gone(
        w.bob
            .send(Method::PUT, &format!("/api/dms/{id}/pin"), None)
            .await,
    );
    gone(
        w.bob
            .send(Method::POST, &format!("/api/dms/{id}/close"), None)
            .await,
    );
    gone(
        w.bob
            .send(Method::DELETE, &format!("/api/dms/{id}/members/me"), None)
            .await,
    );

    // Reading everything there reads what it shows, and the group stays
    // unread for the client that shows it.
    let res = w
        .bob
        .send(Method::PUT, "/api/messages/read-all", Some(json!({})))
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let unread = call(&mut w.bob, Method::GET, "/api/messages/unread", None).await;
    let row = |channel: &str| {
        unread
            .body
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["channel_id"] == channel)
            .map(|r| r["unread_count"].clone())
    };
    assert_eq!(row(&id), Some(json!(1)), "{}", unread.body);
    assert_eq!(row(&dm), Some(json!(0)), "{}", unread.body);
}

/// A socket of `client` as a v0.28 client opens it.
async fn knowing_socket(addr: std::net::SocketAddr, client: &Client) -> common::ws::Ws {
    let mut ws = common::ws::connect_to(
        addr,
        "/ws?knows=groups",
        Some(&client.jar[common::SESSION]),
        None,
    )
    .await;
    common::ws::registered(&mut ws).await;
    ws
}

fn frame_about<'a>(op: &'a str, channel: &'a str) -> impl Fn(&Value) -> bool + 'a {
    move |frame| frame["op"] == op && frame["c"] == channel
}

#[sqlx::test]
async fn group_frames_reach_only_the_sockets_that_know_groups(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut w = World::new(state).await;
    let dan = World::id(&w.dan);
    let dm = call(
        &mut w.ada,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": dan })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let mut old = common::ws::connect(addr, &w.ada).await;
    common::ws::registered(&mut old).await;
    let mut new = knowing_socket(addr, &w.ada).await;
    let mut bob = knowing_socket(addr, &w.bob).await;

    let id = group_of_three(&mut w).await;
    common::ws::until(&mut new, frame_about("group", &id)).await;
    common::ws::until(&mut bob, frame_about("group", &id)).await;
    let res = call(
        &mut w.bob,
        Method::PATCH,
        &format!("/api/dms/{id}"),
        Some(json!({ "name": "Neu" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    common::ws::until(&mut new, frame_about("group", &id)).await;

    // The pin of the DM comes after both on the same way: what the old
    // socket got before it is all it got of them.
    call(&mut w.ada, Method::PUT, &format!("/api/dms/{dm}/pin"), None).await;
    let (_, before) = common::ws::until_skipping(&mut old, frame_about("dm", &dm)).await;
    assert!(
        before
            .iter()
            .all(|frame| frame["op"] != "group" && frame["op"] != "dm"),
        "{before:?}"
    );
}

#[sqlx::test]
async fn who_leaves_hears_nothing_more_of_the_group(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut w = World::new(state).await;
    let ada = World::id(&w.ada);
    let dm = call(
        &mut w.bob,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": ada })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let id = group_of_three(&mut w).await;
    let mut bob = knowing_socket(addr, &w.bob).await;
    let mut cara = knowing_socket(addr, &w.cara).await;
    for ws in [&mut bob, &mut cara] {
        common::ws::send(ws, json!({ "op": "s", "s": id, "c": id })).await;
        common::ws::until(ws, |f| f["op"] == "ok" && f["c"] == id.as_str()).await;
    }

    let res = call(
        &mut w.bob,
        Method::DELETE,
        &format!("/api/dms/{id}/members/me"),
        None,
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    common::ws::until(&mut bob, frame_about("group", &id)).await;
    common::ws::until(&mut cara, frame_about("group", &id)).await;
    let said = say(&mut w.ada, &id, "Schade").await;
    let event = common::ws::until(&mut cara, |f| f["op"] == "e" && f["i"] == said["id"]).await;
    assert_eq!(event["s"], id.as_str());

    call(&mut w.bob, Method::PUT, &format!("/api/dms/{dm}/pin"), None).await;
    let (_, before) = common::ws::until_skipping(&mut bob, frame_about("dm", &dm)).await;
    assert!(
        before.iter().all(|frame| frame["s"] != id.as_str()),
        "{before:?}"
    );
    common::ws::send(&mut bob, json!({ "op": "s", "s": id, "c": id })).await;
    let err = common::ws::until(&mut bob, |f| f["op"] == "err").await;
    assert_eq!(err["e"], "not_found");
}

#[sqlx::test]
async fn a_mention_reaches_only_members_and_everyone_reaches_nobody(pool: PgPool) {
    let mut w = World::new(common::state(pool)).await;
    let id = group_of_three(&mut w).await;
    let (bob, dan) = (World::id(&w.bob), World::id(&w.dan));

    let said = say(
        &mut w.ada,
        &id,
        &format!("@everyone <@{bob}> <@{dan}> Kuchen"),
    )
    .await;
    assert_eq!(said["mentions"], json!([bob]));
    assert_eq!(said["mention_everyone"], false);
    let cara = call(&mut w.cara, Method::GET, "/api/me/mentions", None).await;
    assert!(
        cara.body["mentions"].as_array().unwrap().is_empty(),
        "{}",
        cara.body
    );
    let dan = call(&mut w.dan, Method::GET, "/api/me/mentions", None).await;
    assert!(
        dan.body["mentions"].as_array().unwrap().is_empty(),
        "{}",
        dan.body
    );
    let bob = call(&mut w.bob, Method::GET, "/api/me/mentions", None).await;
    assert_eq!(
        bob.body["mentions"].as_array().unwrap().len(),
        1,
        "{}",
        bob.body
    );
}

/// A forward out of a group tells a v0.27 client only when the original
/// was written: given the group's id, it would open the group as a direct
/// message (GEL-710). Every answer that carries the forward, and its live
/// and replayed event, keep the group from it.
#[sqlx::test]
async fn a_forward_out_of_a_group_names_it_only_to_who_knows_groups(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut w = World::new(state).await;
    let id = group_of_three(&mut w).await;
    let bob = World::id(&w.bob);
    let dm = call(
        &mut w.ada,
        Method::POST,
        "/api/dms",
        Some(json!({ "user_id": bob })),
    )
    .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let original = say(&mut w.ada, &id, "Treffpunkt Bahnhof").await;
    let mut old = common::ws::connect(addr, &w.bob).await;
    common::ws::registered(&mut old).await;
    let mut new = knowing_socket(addr, &w.bob).await;
    let subscribe = json!({ "op": "s", "s": dm, "c": dm });
    common::ws::send(&mut old, subscribe.clone()).await;
    common::ws::send(&mut new, subscribe).await;
    let before = common::ws::until(&mut old, |f| f["op"] == "ok").await["n"].clone();
    common::ws::until(&mut new, |f| f["op"] == "ok").await;

    // Ada's client does not know groups either.
    let path = format!("/api/channels/{dm}/messages");
    let body = json!({ "forward_of": original["id"] });
    let sent = w.ada.send(Method::POST, &path, Some(body)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert!(!names(&sent.body, &id), "{}", sent.body);
    let forward = sent.body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        sent.body["forward"]["created_at"], original["created_at"],
        "{}",
        sent.body
    );

    let created = |f: &Value| f["op"] == "e" && f["i"] == forward.as_str();
    let event = common::ws::until(&mut old, created).await;
    assert!(!names(&event, &id), "{event}");
    let event = common::ws::until(&mut new, created).await;
    assert_eq!(event["d"]["forward"]["origin"]["channel_id"], id.as_str());
    let mut later = common::ws::connect(addr, &w.bob).await;
    common::ws::registered(&mut later).await;
    let resume = json!({ "op": "s", "s": dm, "c": dm, "n": before });
    common::ws::send(&mut later, resume).await;
    let replayed = common::ws::until(&mut later, created).await;
    assert!(!names(&replayed, &id), "{replayed}");

    w.bob
        .send(
            Method::PUT,
            &format!("/api/channels/{dm}/pins/{forward}"),
            None,
        )
        .await;
    w.bob
        .send(
            Method::PUT,
            &format!("/api/me/bookmarks/{forward}"),
            Some(json!({})),
        )
        .await;
    let reaction = format!("/api/messages/{forward}/reactions/%F0%9F%91%8D");
    let res = w.bob.send(Method::PUT, &reaction, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(!names(&res.body, &id), "{}", res.body);
    for path in [
        path.clone(),
        format!("/api/channels/{dm}/messages/{forward}/context"),
        format!("/api/channels/{dm}/pins"),
        "/api/me/bookmarks".to_owned(),
        "/api/dms/messages/search?q=treffpunkt".to_owned(),
    ] {
        let old = w.bob.send(Method::GET, &path, None).await;
        assert_eq!(old.status, StatusCode::OK, "{path}: {}", old.body);
        assert!(!names(&old.body, &id), "{path}: {}", old.body);
        let new = call(&mut w.bob, Method::GET, &path, None).await;
        assert!(names(&new.body, &id), "{path}: {}", new.body);
    }
}
