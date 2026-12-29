//! Pinned messages (GEL-116): who pins where, how many, what each person
//! reads of the list and what goes out.

use crate::common;

use axum::http::{Method, StatusCode};
use common::ws::{connect, send, until};
use common::{Client, Response};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn person(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

struct World {
    /// Owns the server.
    ada: Client,
    /// An ordinary member.
    bob: Client,
    server: String,
    channel: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "ada@example.com", "Ada").await;
    let mut bob = person(state, "bob@example.com", "Bob").await;
    let made = call(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({ "name": "Club" }),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let server = text(&made.body["id"]);
    let channel = made.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .map(|c| text(&c["id"]))
        .unwrap();
    join(&mut ada, &server, &mut bob).await;
    World {
        ada,
        bob,
        server,
        channel,
    }
}

fn text(value: &Value) -> String {
    value.as_str().expect("a string").to_owned()
}

async fn call(client: &mut Client, method: Method, path: &str, body: Value) -> Response {
    client.send(method, path, Some(body)).await
}

async fn join(owner: &mut Client, server: &str, guest: &mut Client) {
    let invites = format!("/api/servers/{server}/invites");
    let invite = call(owner, Method::POST, &invites, json!({})).await;
    let code = text(&invite.body["code"]);
    let joined = guest
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
}

/// Gives `user` a new role with this permission alone.
async fn role(owner: &mut Client, server: &str, user: &str, permission: &str) {
    let made = call(
        owner,
        Method::POST,
        &format!("/api/servers/{server}/roles"),
        json!({ "name": permission, "color": "blue", "permissions": [permission] }),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let role = text(&made.body["id"]);
    give(owner, server, user, json!([role])).await;
}

async fn give(owner: &mut Client, server: &str, user: &str, roles: Value) {
    let path = format!("/api/servers/{server}/members/{user}/roles");
    let set = call(owner, Method::PUT, &path, json!({ "role_ids": roles })).await;
    assert!(set.status.is_success(), "{}", set.body);
}

async fn open_dm(from: &mut Client, to: &Client) -> String {
    from.befriend(to.user_id()).await;
    let body = json!({ "user_id": to.user_id() });
    text(&call(from, Method::POST, "/api/dms", body).await.body["id"])
}

async fn block(client: &mut Client, method: Method, user: &str) {
    let path = format!("/api/users/me/blocks/{user}");
    let done = client.send(method, &path, None).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.body);
}

async fn post(client: &mut Client, channel: &str, content: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    let sent = call(client, Method::POST, &path, json!({ "content": content })).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    text(&sent.body["id"])
}

async fn pin(client: &mut Client, channel: &str, message: &str) -> Response {
    let path = format!("/api/channels/{channel}/pins/{message}");
    client.send(Method::PUT, &path, None).await
}

async fn unpin(client: &mut Client, channel: &str, message: &str) -> Response {
    let path = format!("/api/channels/{channel}/pins/{message}");
    client.send(Method::DELETE, &path, None).await
}

async fn pins(client: &mut Client, channel: &str) -> Response {
    let path = format!("/api/channels/{channel}/pins");
    client.send(Method::GET, &path, None).await
}

/// The texts of the pin list, in its order.
async fn pinned(client: &mut Client, channel: &str) -> Vec<String> {
    let list = pins(client, channel).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    list.body["pins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pin| text(&pin["message"]["content"]))
        .collect()
}

/// Whether the pin icon shows its dot.
async fn unseen(client: &mut Client, channel: &str) -> bool {
    pins(client, channel).await.body["unseen"]
        .as_bool()
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pinning_takes_its_permission_or_managing_messages(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let id = post(&mut ada, &channel, "the rules").await;
    let bobs_id = bob.user_id().to_owned();

    assert_eq!(
        pin(&mut bob, &channel, &id).await.status,
        StatusCode::FORBIDDEN,
        "a member may not pin by default"
    );
    for permission in ["pin_messages", "manage_messages"] {
        role(&mut ada, &server, &bobs_id, permission).await;
        let done = pin(&mut bob, &channel, &id).await;
        assert_eq!(
            done.status,
            StatusCode::NO_CONTENT,
            "{permission}: {}",
            done.body
        );
        assert_eq!(pinned(&mut ada, &channel).await, ["the rules"]);
        let done = unpin(&mut bob, &channel, &id).await;
        assert_eq!(
            done.status,
            StatusCode::NO_CONTENT,
            "{permission}: {}",
            done.body
        );
        assert!(pinned(&mut ada, &channel).await.is_empty());
    }
    give(&mut ada, &server, &bobs_id, json!([])).await;
    assert_eq!(
        pin(&mut ada, &channel, &id).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        unpin(&mut bob, &channel, &id).await.status,
        StatusCode::FORBIDDEN
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_newest_pin_comes_first_and_goes_with_its_message(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let first = post(&mut ada, &channel, "first").await;
    let second = post(&mut ada, &channel, "second").await;
    pin(&mut ada, &channel, &second).await;
    pin(&mut ada, &channel, &first).await;
    // Pinned again, it keeps its place.
    assert_eq!(
        pin(&mut ada, &channel, &second).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(pinned(&mut bob, &channel).await, ["first", "second"]);

    // A message is pinned where it was written, not through another channel.
    let other = call(
        &mut ada,
        Method::POST,
        &format!("/api/servers/{server}/channels"),
        json!({ "name": "other", "kind": "text" }),
    )
    .await;
    let other = text(&other.body["id"]);
    assert_eq!(
        pin(&mut ada, &other, &first).await.status,
        StatusCode::NOT_FOUND
    );

    let deleted = ada
        .send(Method::DELETE, &format!("/api/messages/{first}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(pinned(&mut bob, &channel).await, ["second"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_fifty_first_pin_is_refused(pool: PgPool) {
    let state = common::state(pool.clone());
    let World {
        mut ada, channel, ..
    } = world(&state).await;
    let first = post(&mut ada, &channel, "first").await;
    pin(&mut ada, &channel, &first).await;
    sqlx::query(
        "WITH more AS (INSERT INTO messages (channel_id, author_id, content) \
                       SELECT $1, $2, 'more' FROM generate_series(1, 49) RETURNING id) \
         INSERT INTO message_pins (message_id, channel_id, pinned_by, pinned_at) \
         SELECT id, $1, $2, now() FROM more",
    )
    .bind(channel.parse::<Uuid>().unwrap())
    .bind(ada.user_id().parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let late = post(&mut ada, &channel, "late").await;

    let refused = pin(&mut ada, &channel, &late).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(refused.body["error"], "pins_full");
    assert_eq!(
        refused.body["message"],
        "This channel already has 50 pinned messages. Unpin one first."
    );
    assert_eq!(
        pin(&mut ada, &channel, &first).await.status,
        StatusCode::NO_CONTENT,
        "what is pinned already stays so"
    );
    unpin(&mut ada, &channel, &first).await;
    assert_eq!(
        pin(&mut ada, &channel, &late).await.status,
        StatusCode::NO_CONTENT
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_hidden_channel_hides_its_pins(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let mut eve = person(&state, "eve@example.com", "Eve").await;
    let id = post(&mut ada, &channel, "for the team").await;
    pin(&mut ada, &channel, &id).await;
    role(&mut ada, &server, bob.user_id(), "pin_messages").await;
    let limited = call(
        &mut ada,
        Method::PATCH,
        &format!("/api/channels/{channel}"),
        json!({ "limited": true, "role_ids": [] }),
    )
    .await;
    assert_eq!(limited.status, StatusCode::OK, "{}", limited.body);

    for outsider in [&mut bob, &mut eve] {
        for refused in [
            pins(outsider, &channel).await,
            pin(outsider, &channel, &id).await,
            unpin(outsider, &channel, &id).await,
        ] {
            assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
        }
    }
    assert_eq!(pinned(&mut ada, &channel).await, ["for the team"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_the_history_older_pins_are_left_out(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let old = post(&mut ada, &channel, "old").await;
    pin(&mut ada, &channel, &old).await;
    let rights = json!({ "member_permissions": ["view_channels", "pin_messages"] });
    let set = call(
        &mut ada,
        Method::PATCH,
        &format!("/api/servers/{server}"),
        rights,
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let mut eve = person(&state, "eve@example.com", "Eve").await;
    join(&mut ada, &server, &mut eve).await;
    let new = post(&mut ada, &channel, "new").await;
    pin(&mut bob, &channel, &new).await;

    assert_eq!(pinned(&mut eve, &channel).await, ["new"]);
    assert_eq!(
        unpin(&mut eve, &channel, &old).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(pinned(&mut ada, &channel).await, ["new", "old"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn both_people_of_a_dm_pin_until_a_block_closes_it(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada, mut bob, ..
    } = world(&state).await;
    let dm = open_dm(&mut ada, &bob).await;
    let adas = post(&mut ada, &dm, "from Ada").await;
    let bobs = post(&mut bob, &dm, "from Bob").await;
    assert_eq!(
        pin(&mut bob, &dm, &adas).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        pin(&mut ada, &dm, &bobs).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        unpin(&mut bob, &dm, &bobs).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(pinned(&mut ada, &dm).await, ["from Ada"]);

    let bobs_id = bob.user_id().to_owned();
    block(&mut ada, Method::PUT, &bobs_id).await;
    for (client, error) in [(&mut ada, "blocked"), (&mut bob, "dm_not_allowed")] {
        for refused in [
            pin(client, &dm, &bobs).await,
            unpin(client, &dm, &adas).await,
        ] {
            assert_eq!(refused.status, StatusCode::FORBIDDEN);
            assert_eq!(refused.body["error"], error, "{}", refused.body);
        }
        assert_eq!(pinned(client, &dm).await, ["from Ada"], "the list stays");
    }
}

/// What Bob wrote under Ada's block is his alone (GEL-21), pinned or not.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_only_its_sender_reads_stays_theirs(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada, mut bob, ..
    } = world(&state).await;
    let dm = open_dm(&mut ada, &bob).await;
    let bobs_id = bob.user_id().to_owned();
    block(&mut ada, Method::PUT, &bobs_id).await;
    let hidden = post(&mut bob, &dm, "can you hear me").await;
    block(&mut ada, Method::DELETE, &bobs_id).await;
    ada.befriend(&bobs_id).await;

    assert_eq!(
        pin(&mut ada, &dm, &hidden).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        pin(&mut bob, &dm, &hidden).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(pinned(&mut bob, &dm).await, ["can you hear me"]);
    assert!(pinned(&mut ada, &dm).await.is_empty());
    assert!(!unseen(&mut ada, &dm).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_pin_is_news_until_the_list_is_opened(pool: PgPool) {
    let state = common::state(pool);
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state).await;
    assert!(!unseen(&mut bob, &channel).await);
    let first = post(&mut ada, &channel, "first").await;
    let second = post(&mut ada, &channel, "second").await;

    pin(&mut ada, &channel, &first).await;
    assert!(unseen(&mut bob, &channel).await);
    assert!(
        !unseen(&mut ada, &channel).await,
        "one's own pin is no news"
    );
    let opened = bob
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/pins/seen"),
            None,
        )
        .await;
    assert_eq!(opened.status, StatusCode::NO_CONTENT, "{}", opened.body);
    assert!(!unseen(&mut bob, &channel).await);
    pin(&mut ada, &channel, &second).await;
    assert!(unseen(&mut bob, &channel).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pins_go_out_live_to_those_in_the_conversation(pool: PgPool) {
    let state = common::ws_state(pool);
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        mut ada,
        bob,
        server,
        channel,
    } = world(&state).await;
    let id = post(&mut ada, &channel, "the rules").await;
    let mut ws = connect(addr, &bob).await;
    send(&mut ws, json!({ "op": "s", "s": server, "c": channel })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    pin(&mut ada, &channel, &id).await;
    // Pinned already: nothing changes, so nothing goes out.
    pin(&mut ada, &channel, &id).await;
    unpin(&mut ada, &channel, &id).await;
    let is_pin = |f: &Value| f["op"] == "pin";
    assert_eq!(
        until(&mut ws, is_pin).await,
        json!({ "op": "pin", "s": server, "c": channel, "m": id, "on": true })
    );
    let second = until(&mut ws, is_pin).await;
    assert_eq!(second["on"], false, "{second}");
}
