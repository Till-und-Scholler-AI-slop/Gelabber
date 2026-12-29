//! Polls (GEL-90): what a poll may hold, who votes and how often, how it ends
//! and what the others read of it.

use crate::common;

use axum::http::{Method, StatusCode};
use common::ws::{connect, send, until};
use common::{Client, Response};
use gelabber_api::AppState;
use gelabber_api::messages::polls;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// The app's own worker must not end a poll before the test does.
fn state(pool: PgPool) -> AppState {
    without_worker(common::state(pool))
}

fn without_worker(mut state: AppState) -> AppState {
    state.workers.polls = None;
    state
}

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
    bob: Client,
    server: String,
    channel: String,
}

async fn world(state: &AppState) -> World {
    let mut ada = person(state, "ada@example.com", "Ada").await;
    let mut bob = person(state, "bob@example.com", "Bob").await;
    let made = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Club" })),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let server = made.body["id"].as_str().unwrap().to_owned();
    let channel = made.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    join(&mut ada, &server, &mut bob).await;
    World {
        ada,
        bob,
        server,
        channel,
    }
}

async fn join(owner: &mut Client, server: &str, guest: &mut Client) {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = guest
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
}

async fn open_dm(from: &mut Client, to: &Client) -> String {
    let dm = from
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": to.user_id() })),
        )
        .await;
    dm.body["id"].as_str().expect("a DM").to_owned()
}

async fn post(client: &mut Client, channel: &str, body: Value) -> Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(body),
        )
        .await
}

fn poll(multiple: bool) -> Value {
    json!({ "poll": {
        "question": "When do we play?",
        "answers": ["Friday", "Saturday", "Sunday"],
        "multiple": multiple,
        "duration_hours": 24,
    }})
}

/// Posts [`poll`] and returns the message's id.
async fn start(client: &mut Client, channel: &str, multiple: bool) -> String {
    let sent = post(client, channel, poll(multiple)).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    sent.body["id"].as_str().unwrap().to_owned()
}

async fn vote(client: &mut Client, id: &str, idx: u8) -> Response {
    client
        .send(
            Method::PUT,
            &format!("/api/messages/{id}/poll/votes/{idx}"),
            None,
        )
        .await
}

async fn unvote(client: &mut Client, id: &str, idx: u8) -> Response {
    client
        .send(
            Method::DELETE,
            &format!("/api/messages/{id}/poll/votes/{idx}"),
            None,
        )
        .await
}

async fn voters(client: &mut Client, id: &str, idx: u8) -> Response {
    client
        .send(
            Method::GET,
            &format!("/api/messages/{id}/poll/votes/{idx}"),
            None,
        )
        .await
}

async fn end(client: &mut Client, id: &str) -> Response {
    client
        .send(Method::POST, &format!("/api/messages/{id}/poll/end"), None)
        .await
}

/// The conversation as `client` reads it, oldest first.
async fn history(client: &mut Client, channel: &str) -> Vec<Value> {
    let page = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    page.body["messages"].as_array().unwrap().clone()
}

fn counts(message: &Value) -> Vec<i64> {
    message["poll"]["answers"]
        .as_array()
        .expect("a poll")
        .iter()
        .map(|answer| answer["votes"].as_i64().unwrap())
        .collect()
}

/// The time of the poll runs out.
async fn run_out(pool: &PgPool, id: &str) {
    sqlx::query("UPDATE polls SET ends_at = now() - interval '1 second' WHERE message_id = $1")
        .bind(Uuid::parse_str(id).unwrap())
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_poll_is_a_message_of_its_own_with_plain_text(pool: PgPool) {
    let state = state(pool);
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state).await;
    let question = format!("**Who** comes, <@{}> @everyone?", bob.user_id());
    let body = json!({
        "question": format!("  {question}\n"),
        "answers": [" I do ", "Not me"],
        "multiple": true,
        "duration_hours": 1,
    });
    let sent = post(&mut ada, &channel, json!({ "poll": body })).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["content"], question);
    assert_eq!(sent.body["mentions"], json!([]));
    assert_eq!(sent.body["mention_everyone"], false);

    let read = history(&mut bob, &channel).await.pop().unwrap();
    let poll = &read["poll"];
    assert_eq!(
        poll["answers"],
        json!([{ "text": "I do", "votes": 0 }, { "text": "Not me", "votes": 0 }])
    );
    assert_eq!(poll["multiple"], true);
    assert_eq!(poll["voters"], 0);
    assert_eq!(poll["mine"], json!([]));
    assert_eq!(poll["ended_at"], Value::Null);
    let at = |value: &Value| {
        value
            .as_str()
            .unwrap()
            .parse::<chrono::DateTime<chrono::Utc>>()
            .unwrap()
    };
    assert_eq!(
        at(&poll["ends_at"]) - at(&read["created_at"]),
        chrono::Duration::hours(1)
    );

    // Not sent: too few answers, or a poll beside a text.
    let one = json!({ "question": "A?", "answers": ["a"], "duration_hours": 24 });
    let refused = post(&mut ada, &channel, json!({ "poll": one })).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused.body["fields"]["answers"], "count",
        "{}",
        refused.body
    );
    let refused = post(
        &mut ada,
        &channel,
        json!({ "poll": body, "content": "and a text" }),
    )
    .await;
    assert_eq!(
        refused.body["fields"]["poll"], "exclusive",
        "{}",
        refused.body
    );

    // Nor edited afterwards.
    let id = sent.body["id"].as_str().unwrap();
    let edited = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "Something else?" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(edited.body["fields"]["poll"], "not_editable");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_single_choice_moves_and_several_add_up(pool: PgPool) {
    let state = state(pool);
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state).await;
    let single = start(&mut ada, &channel, false).await;
    vote(&mut ada, &single, 0).await;
    let first = vote(&mut bob, &single, 0).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(counts(&first.body), [2, 0, 0]);
    let moved = vote(&mut bob, &single, 2).await;
    assert_eq!(counts(&moved.body), [1, 0, 1]);
    assert_eq!(moved.body["poll"]["mine"], json!([2]));
    // The same vote again changes nothing, not even the revision.
    let again = vote(&mut bob, &single, 2).await;
    assert_eq!(again.body["revision"], moved.body["revision"]);
    assert_eq!(counts(&again.body), [1, 0, 1]);
    let gone = unvote(&mut bob, &single, 2).await;
    assert_eq!(counts(&gone.body), [1, 0, 0]);
    assert_eq!(gone.body["poll"]["mine"], json!([]));

    let several = start(&mut ada, &channel, true).await;
    vote(&mut ada, &several, 1).await;
    vote(&mut bob, &several, 0).await;
    let both = vote(&mut bob, &several, 1).await;
    assert_eq!(counts(&both.body), [1, 2, 0]);
    assert_eq!(both.body["poll"]["voters"], 2);
    assert_eq!(both.body["poll"]["mine"], json!([0, 1]));

    let who = voters(&mut ada, &several, 1).await;
    let names: Vec<&str> = who.body["voters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|voter| voter["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Ada", "Bob"]);

    // An answer the poll does not have, and a message without a poll.
    assert_eq!(
        vote(&mut bob, &several, 3).await.status,
        StatusCode::NOT_FOUND
    );
    let plain = post(&mut ada, &channel, json!({ "content": "hi" })).await;
    let plain = plain.body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        vote(&mut bob, &plain, 0).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(end(&mut ada, &plain).await.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn its_author_or_a_moderator_ends_it_early(pool: PgPool) {
    let state = state(pool);
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state).await;
    // Ada owns the server and so manages its messages; Bob does not.
    let adas = start(&mut ada, &channel, false).await;
    vote(&mut bob, &adas, 1).await;
    assert_eq!(end(&mut bob, &adas).await.status, StatusCode::FORBIDDEN);
    let ended = end(&mut ada, &adas).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    assert!(ended.body["poll"]["ended_at"].is_string(), "{}", ended.body);

    for late in [
        vote(&mut bob, &adas, 0).await,
        unvote(&mut bob, &adas, 1).await,
    ] {
        assert_eq!(late.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(late.body["fields"]["poll"], "ended", "{}", late.body);
    }

    // A second end changes nothing: one line names the result.
    assert_eq!(end(&mut ada, &adas).await.status, StatusCode::OK);
    let read = history(&mut bob, &channel).await;
    assert_eq!(read.len(), 2, "{read:?}");
    assert_eq!(counts(&read[0]), [0, 1, 0]);
    let line = &read[1];
    assert_eq!(
        line["system"],
        json!({
            "kind": "poll_ended",
            "params": { "question": "When do we play?", "winners": ["Saturday"] },
        })
    );
    assert_eq!(line["content"], "When do we play?\nSaturday");
    assert_eq!(line["author"]["id"], ada.user_id());
    assert_eq!(line["mentions"], json!([]));
    assert_eq!(line["reply"]["id"], adas.as_str());
    assert_eq!(line["reply"]["has_poll"], true);
    assert_eq!(line["reply"]["excerpt"], "When do we play?");

    // It is unread for the others, and nobody edits it.
    let unread = bob.send(Method::GET, "/api/messages/unread", None).await;
    let row = unread.body["channels"]
        .as_array()
        .or(unread.body.as_array())
        .unwrap()
        .iter()
        .find(|row| row["channel_id"] == channel.as_str())
        .unwrap()
        .clone();
    assert_eq!(row["unread_count"], 2, "{row}");
    assert_eq!(row["mention_count"], 0, "{row}");
    let id = line["id"].as_str().unwrap();
    let edited = ada
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "I won" })),
        )
        .await;
    assert_eq!(edited.body["fields"]["system"], "not_editable");

    let bobs = start(&mut bob, &channel, false).await;
    assert_eq!(end(&mut ada, &bobs).await.status, StatusCode::OK);
    let line = history(&mut bob, &channel).await.pop().unwrap();
    assert_eq!(line["system"]["params"]["winners"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_poll_ends_when_its_time_is_up(pool: PgPool) {
    let state = state(pool.clone());
    let World {
        mut ada,
        mut bob,
        channel,
        ..
    } = world(&state).await;
    let running = start(&mut ada, &channel, false).await;
    let due = start(&mut ada, &channel, false).await;
    vote(&mut ada, &due, 0).await;
    vote(&mut bob, &due, 2).await;
    assert_eq!(polls::end_due(&state).await.unwrap(), 0);

    run_out(&pool, &due).await;
    // Refused already while the worker has yet to come by.
    let late = vote(&mut bob, &due, 1).await;
    assert_eq!(late.body["fields"]["poll"], "ended", "{}", late.body);
    assert_eq!(polls::end_due(&state).await.unwrap(), 1);
    assert_eq!(polls::end_due(&state).await.unwrap(), 0);

    let read = history(&mut bob, &channel).await;
    assert_eq!(read.len(), 3, "{read:?}");
    assert_eq!(read[0]["id"], running.as_str());
    assert_eq!(read[0]["poll"]["ended_at"], Value::Null);
    assert_eq!(read[1]["poll"]["ended_at"], read[1]["poll"]["ends_at"]);
    // A tie names every winner.
    assert_eq!(
        read[2]["system"]["params"]["winners"],
        json!(["Friday", "Sunday"])
    );

    // The poll takes its votes along; the line stays, as a reply to nothing.
    let deleted = ada
        .send(Method::DELETE, &format!("/api/messages/{due}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM poll_votes")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let line = history(&mut bob, &channel).await.pop().unwrap();
    assert_eq!(line["reply"]["deleted"], true);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn voting_takes_the_right_to_react(pool: PgPool) {
    let state = state(pool.clone());
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let mut eve = person(&state, "eve@example.com", "Eve").await;
    let id = start(&mut ada, &channel, false).await;
    vote(&mut bob, &id, 0).await;

    // Not in the server: the poll does not exist.
    assert_eq!(vote(&mut eve, &id, 0).await.status, StatusCode::NOT_FOUND);
    assert_eq!(voters(&mut eve, &id, 0).await.status, StatusCode::NOT_FOUND);
    assert_eq!(end(&mut eve, &id).await.status, StatusCode::NOT_FOUND);

    let detail = ada
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    let rights: Vec<Value> = detail.body["member_permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|right| *right != "add_reactions")
        .cloned()
        .collect();
    let set = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({ "member_permissions": rights })),
        )
        .await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    assert_eq!(vote(&mut bob, &id, 1).await.status, StatusCode::FORBIDDEN);
    // As a reaction, a vote may still be taken back.
    let back = unvote(&mut bob, &id, 0).await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.body);
    assert_eq!(counts(&back.body), [0, 0, 0]);
}

/// Bob, blocked by Ada, must not learn of it (#619): he votes as before, and
/// only he reads it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_vote_under_a_block_stays_the_voters(pool: PgPool) {
    let state = state(pool.clone());
    let World {
        mut ada, mut bob, ..
    } = world(&state).await;
    ada.befriend(bob.user_id()).await;
    let dm = open_dm(&mut ada, &bob).await;
    let adas = start(&mut ada, &dm, false).await;
    let bobs = start(&mut bob, &dm, false).await;
    let blocked = ada
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", bob.user_id()),
            None,
        )
        .await;
    assert_eq!(blocked.status, StatusCode::NO_CONTENT);

    let hidden = vote(&mut bob, &adas, 1).await;
    assert_eq!(hidden.status, StatusCode::OK, "{}", hidden.body);
    assert_eq!(counts(&hidden.body), [0, 1, 0]);
    let seen = &history(&mut ada, &dm).await[0];
    assert_eq!(counts(seen), [0, 0, 0]);
    assert_eq!(
        voters(&mut ada, &adas, 1).await.body["voters"],
        json!([]),
        "Ada must not hear of the vote"
    );
    // The one who blocks neither votes nor ends.
    for closed in [vote(&mut ada, &bobs, 0).await, end(&mut ada, &adas).await] {
        assert_eq!(closed.body["error"], "blocked", "{}", closed.body);
    }

    run_out(&pool, &adas).await;
    run_out(&pool, &bobs).await;
    assert_eq!(polls::end_due(&state).await.unwrap(), 2);
    let lines = |messages: Vec<Value>| -> Vec<Value> {
        messages
            .into_iter()
            .filter(|message| message.get("system").is_some())
            .map(|line| line["reply"]["id"].clone())
            .collect()
    };
    // Ada hears nothing new from Bob; his own poll's line is his alone.
    assert_eq!(lines(history(&mut ada, &dm).await), [json!(adas)]);
    let mut his = lines(history(&mut bob, &dm).await);
    his.sort_by_key(ToString::to_string);
    let mut both = vec![json!(adas), json!(bobs)];
    both.sort_by_key(ToString::to_string);
    assert_eq!(his, both);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_request_takes_no_poll(pool: PgPool) {
    let state = state(pool);
    let World {
        mut ada, mut bob, ..
    } = world(&state).await;
    let dm = open_dm(&mut bob, &ada).await;
    let refused = post(&mut bob, &dm, poll(false)).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused.body["fields"]["poll"], "request_text_only",
        "{}",
        refused.body
    );
    assert!(history(&mut ada, &dm).await.is_empty());
}

/// Each vote reaches everyone as counts; only the voter's sockets hear what
/// they chose, also one that comes back after somebody else voted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn results_go_out_live_without_the_voters(pool: PgPool) {
    let (addr, state) = {
        let state = without_worker(common::ws_state(pool));
        (common::serve_ws_state(state.clone()).await, state)
    };
    let World {
        mut ada,
        mut bob,
        server,
        channel,
    } = world(&state).await;
    let id = start(&mut ada, &channel, true).await;
    let mut ada_ws = connect(addr, &ada).await;
    let mut bob_ws = connect(addr, &bob).await;
    let subscribe = json!({ "op": "s", "s": server, "c": channel });
    send(&mut ada_ws, subscribe.clone()).await;
    send(&mut bob_ws, subscribe).await;
    let before = until(&mut ada_ws, |f| f["op"] == "ok").await["n"].clone();
    until(&mut bob_ws, |f| f["op"] == "ok").await;

    vote(&mut bob, &id, 1).await;
    let edit = |f: &Value| f["op"] == "e" && f["i"] == id.as_str();
    let hers = until(&mut ada_ws, edit).await;
    assert_eq!(hers["t"], "e");
    assert_eq!(counts(&hers["d"]), [0, 1, 0]);
    assert_eq!(hers["d"]["poll"].get("mine"), None, "{hers}");
    assert!(
        !hers.to_string().contains(bob.user_id()),
        "a vote names no voter: {hers}"
    );
    let his = until(&mut bob_ws, edit).await;
    assert_eq!(his["d"]["poll"]["mine"], json!([1]));

    // Bob's other device was away while he voted and Ada after him.
    vote(&mut ada, &id, 0).await;
    until(&mut ada_ws, edit).await;
    let mut other = connect(addr, &bob).await;
    send(
        &mut other,
        json!({ "op": "s", "s": server, "c": channel, "n": before }),
    )
    .await;
    let replayed = until(&mut other, edit).await;
    assert_eq!(counts(&replayed["d"]), [1, 1, 0]);
    assert_eq!(replayed["d"]["poll"]["mine"], json!([1]));

    // The end goes out as an edit, then the line as a new message.
    end(&mut ada, &id).await;
    let ended = until(&mut bob_ws, |f| {
        edit(f) && f["d"]["poll"]["ended_at"].is_string()
    })
    .await;
    assert_eq!(ended["d"]["poll"].get("mine"), None);
    let line = until(&mut bob_ws, |f| f["op"] == "e" && f["t"] == "c").await;
    assert_eq!(line["d"]["system"]["kind"], "poll_ended");
}
