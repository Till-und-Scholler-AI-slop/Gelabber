//! Text-channel messages: write, own edit/delete, rights, and
//! channel-local cursor/time paging (issue #5).

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::gateway::{Event, Topic, delivery};
use gelabber_api::{AppState, EventKind, Workers};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

async fn two_users(pool: PgPool) -> (Client, Client) {
    two_users_of(common::state(pool)).await
}

/// [`two_users`] of an app without background work: what a write queued
/// stays, and nobody else asks the database.
async fn two_users_alone(pool: PgPool) -> (Client, Client) {
    let mut state = common::state(pool);
    state.workers = Workers::none();
    two_users_of(state).await
}

async fn two_users_of(state: AppState) -> (Client, Client) {
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut member = Client::with_state(state);
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    (owner, member)
}

async fn create_server(client: &mut Client, name: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn server_with_member(owner: &mut Client, member: &mut Client) -> Value {
    let server = create_server(owner, "Team").await;
    let id = server["id"].as_str().unwrap();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let res = member
        .send(
            Method::POST,
            &format!(
                "/api/invites/{}/join",
                invite.body["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    server
}

fn text_channel_id(server: &Value) -> String {
    server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["kind"] == "text")
        .expect("text channel")["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn post_message(client: &mut Client, channel_id: &str, content: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn message_routes_require_a_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let id = "00000000-0000-0000-0000-000000000001";

    let res = client
        .send(Method::GET, &format!("/api/channels/{id}/messages"), None)
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.body["error"], "unauthenticated");

    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{id}/messages"),
            Some(json!({ "content": "hi" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_can_post_read_edit_and_delete_own_message(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);

    let posted = post_message(&mut member, &channel_id, "  hallo  ").await;
    assert_eq!(posted["content"], "hallo");
    assert_eq!(posted["channel_id"], channel_id);
    assert_eq!(posted["author"]["name"], "Bob");
    assert!(posted["edited_at"].is_null());

    let page = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.body["messages"].as_array().unwrap().len(), 1);
    assert_eq!(page.body["messages"][0]["id"], posted["id"]);
    assert_eq!(page.body["has_more"], false);

    let edited = member
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            Some(json!({ "content": "hallo, edit" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    assert_eq!(edited.body["content"], "hallo, edit");
    assert!(edited.body["edited_at"].is_string());

    let deleted = member
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    let empty = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(empty.body["messages"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn content_is_validated(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);

    let empty = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "   " })),
        )
        .await;
    assert_eq!(empty.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(empty.body["error"], "validation_failed");
    assert_eq!(empty.body["fields"]["content"], "required");

    let too_long = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "x".repeat(2001) })),
        )
        .await;
    assert_eq!(too_long.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(too_long.body["fields"]["content"], "too_long");
}

/// The channel's events, once its outbox is delivered.
async fn delivered_events(pool: &PgPool, server: &Value, channel_id: &str) -> Vec<Event> {
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel: Uuid = channel_id.parse().unwrap();
    let state = common::state(pool.clone());
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            delivery::deliver_pending(&state, 32).await.unwrap();
            let queued: i64 =
                sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id = $1")
                    .bind(channel)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if queued == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("outbox delivered");
    state
        .gateway
        .load_log(Topic::of(server_id, Some(channel)))
        .await
        .unwrap()
}

/// #355: the sender's attempt id comes back on the response and the live
/// event, so the client swaps its pending row whichever arrives first.
/// History and later events do not carry it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_echoes_its_nonce_on_response_and_event(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let nonce = Uuid::new_v4().to_string();

    let sent = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "hallo", "nonce": nonce })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    assert_eq!(sent.body["nonce"], nonce);
    let plain = post_message(&mut owner, &channel_id, "ohne").await;
    assert!(plain.get("nonce").is_none(), "{plain}");

    let id: Uuid = sent.body["id"].as_str().unwrap().parse().unwrap();
    let created = delivered_events(&pool, &server, &channel_id)
        .await
        .into_iter()
        .find(|event| event.t == EventKind::C && event.i == Some(id))
        .expect("create event");
    assert_eq!(created.d.unwrap()["nonce"], nonce);

    let history = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(history.status, StatusCode::OK, "{}", history.body);
    assert!(
        history.body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row.get("nonce").is_none()),
        "{}",
        history.body
    );
}

async fn send_with_nonce(client: &mut Client, channel_id: &str, nonce: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "hallo", "nonce": nonce })),
        )
        .await
}

async fn history_len(client: &mut Client, channel_id: &str) -> usize {
    let page = client
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    page.body["messages"].as_array().unwrap().len()
}

/// GEL-306: a client that could not tell whether its send arrived sends it
/// again with the same nonce; the message is written once, and the repeat
/// answers with it as the first send did, without a second event.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_repeated_send_answers_with_the_first_message(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let nonce = Uuid::new_v4().to_string();

    let first = send_with_nonce(&mut owner, &channel_id, &nonce).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let again = send_with_nonce(&mut owner, &channel_id, &nonce).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body, first.body);
    assert_eq!(history_len(&mut owner, &channel_id).await, 1);
    let creates = delivered_events(&pool, &server, &channel_id)
        .await
        .into_iter()
        .filter(|event| event.t == EventKind::C)
        .count();
    assert_eq!(creates, 1);
}

/// GEL-306: a nonce is one author's; another's send with it is their own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_same_nonce_from_two_authors_is_two_messages(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let nonce = Uuid::new_v4().to_string();

    let mine = send_with_nonce(&mut owner, &channel_id, &nonce).await;
    assert_eq!(mine.status, StatusCode::CREATED, "{}", mine.body);
    let theirs = send_with_nonce(&mut member, &channel_id, &nonce).await;
    assert_eq!(theirs.status, StatusCode::CREATED, "{}", theirs.body);
    assert_ne!(theirs.body["id"], mine.body["id"]);
    assert_eq!(history_len(&mut owner, &channel_id).await, 2);
}

/// GEL-306: a send attempt goes to one channel; the same nonce in another
/// is refused for good, and nothing is written there.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_nonce_sent_again_in_another_channel_is_taken(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let first = text_channel_id(&create_server(&mut owner, "Team").await);
    let other = text_channel_id(&create_server(&mut owner, "Zweit").await);
    let nonce = Uuid::new_v4().to_string();

    let sent = send_with_nonce(&mut owner, &first, &nonce).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let elsewhere = send_with_nonce(&mut owner, &other, &nonce).await;
    assert_eq!(
        elsewhere.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        elsewhere.body
    );
    assert_eq!(elsewhere.body["error"], "validation_failed");
    assert_eq!(elsewhere.body["fields"]["nonce"], "taken");
    assert_eq!(history_len(&mut owner, &other).await, 0);
}

/// GEL-306: two sends of one attempt that both found no message yet meet
/// at the insert; the second answers with the first one's message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn racing_repeats_of_a_send_write_one_message(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let mut device = Client::new(pool.clone());
    device.bootstrap().await;
    let res = device.login("owner@example.com", "test-pass-123").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let nonce = Uuid::new_v4().to_string();

    // Both pass the lookup, then wait for the server row before the insert.
    let held = hold_server_row(&pool, server_id).await;
    let sends = [owner, device].map(|mut client| {
        let (channel_id, nonce) = (channel_id.clone(), nonce.clone());
        tokio::spawn(async move { send_with_nonce(&mut client, &channel_id, &nonce).await })
    });
    common::lock_waiters(&pool, 2, || sends.iter().any(|send| send.is_finished())).await;
    held.rollback().await.unwrap();
    let mut answers = Vec::new();
    for send in sends {
        let answer = tokio::time::timeout(Duration::from_secs(5), send)
            .await
            .unwrap()
            .unwrap();
        answers.push(answer);
    }
    answers.sort_by_key(|answer| answer.status);
    assert_eq!(answers[0].status, StatusCode::OK, "{}", answers[0].body);
    assert_eq!(
        answers[1].status,
        StatusCode::CREATED,
        "{}",
        answers[1].body
    );
    assert_eq!(answers[0].body["id"], answers[1].body["id"]);
    assert_eq!(answers[0].body["nonce"], nonce);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE channel_id = $1")
        .bind(channel_id.parse::<Uuid>().unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_messages_is_required_to_post_and_edit(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);

    let posted = post_message(&mut member, &channel_id, "vor dem Entzug").await;

    let stripped = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_files", "join_voice", "go_live"] })),
        )
        .await;
    assert_eq!(stripped.status, StatusCode::OK, "{}", stripped.body);

    let denied = member
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": "nein" })),
        )
        .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN);
    assert_eq!(denied.body["error"], "forbidden");

    let edit = member
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            Some(json!({ "content": "auch nicht" })),
        )
        .await;
    assert_eq!(edit.status, StatusCode::FORBIDDEN);

    // Delete stays the author's, even without send_messages.
    let deleted = member
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    // History is still readable.
    let page = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(page.status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cannot_edit_or_delete_someone_elses_message(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let posted = post_message(&mut owner, &channel_id, "Ada only").await;

    let edit = member
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            Some(json!({ "content": "Bob steals" })),
        )
        .await;
    assert_eq!(edit.status, StatusCode::FORBIDDEN);

    let delete = member
        .send(
            Method::DELETE,
            &format!("/api/messages/{}", posted["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(delete.status, StatusCode::FORBIDDEN);

    let still = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(still.body["messages"].as_array().unwrap().len(), 1);
}

/// Posts a message with one text file per name; returns it as answered.
async fn post_files(client: &mut Client, channel_id: &str, content: &str, names: &[&str]) -> Value {
    let mut files = Vec::new();
    for name in names {
        let signed = client
            .send(
                Method::POST,
                &format!("/api/channels/{channel_id}/attachments"),
                Some(json!({ "filename": name, "content_type": "text/plain", "size": 4 })),
            )
            .await;
        assert_eq!(signed.status, StatusCode::CREATED, "{}", signed.body);
        let id = signed.body["id"].as_str().unwrap().to_owned();
        client
            .store
            .put(&format!("att/{id}"), "text/plain", b"text".to_vec())
            .await
            .unwrap();
        files.push(id);
    }
    let sent = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": content, "attachment_ids": files })),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    sent.body
}

async fn edit_message(client: &mut Client, message: &Value, body: Value) -> common::Response {
    let id = message["id"].as_str().unwrap();
    client
        .send(Method::PATCH, &format!("/api/messages/{id}"), Some(body))
        .await
}

/// The id of the message's attachment called `name`.
fn file_id(message: &Value, name: &str) -> String {
    message["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["filename"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn file_names(message: &Value) -> Vec<&str> {
    message["attachments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["filename"].as_str().unwrap())
        .collect()
}

/// GEL-108: the author takes one attachment off; everyone gets the message
/// without it, marked edited.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_author_removes_one_attachment(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let sent = post_files(&mut member, &channel_id, "Pläne", &["a.txt", "b.txt"]).await;
    let wrong = file_id(&sent, "a.txt");
    let remove = json!({ "remove_attachment_ids": [wrong] });

    // Nobody else may, not even the server's owner.
    let others = edit_message(&mut owner, &sent, remove.clone()).await;
    assert_eq!(others.status, StatusCode::FORBIDDEN, "{}", others.body);

    let edited = edit_message(&mut member, &sent, remove.clone()).await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["content"], "Pläne");
    assert_eq!(file_names(&edited.body), ["b.txt"]);
    assert!(edited.body["edited_at"].is_string(), "{}", edited.body);
    assert!(edited.body["revision"].as_i64() > sent["revision"].as_i64());
    let events = delivered_events(&pool, &server, &channel_id).await;
    let event = events.iter().rfind(|e| e.t == EventKind::E).unwrap();
    assert_eq!(file_names(event.d.as_ref().unwrap()), ["b.txt"]);
    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(file_names(&page.body["messages"][0]), ["b.txt"]);

    // A second device removing it too changes nothing more.
    let again = edit_message(&mut member, &sent, remove).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["revision"], edited.body["revision"]);

    // Text and attachments in one edit.
    let last = file_id(&sent, "b.txt");
    let both = edit_message(
        &mut member,
        &sent,
        json!({ "content": "Ohne Pläne", "remove_attachment_ids": [last] }),
    )
    .await;
    assert_eq!(both.status, StatusCode::OK, "{}", both.body);
    assert_eq!(both.body["content"], "Ohne Pläne");
    assert!(file_names(&both.body).is_empty(), "{}", both.body);
}

/// GEL-108: an edit that would leave neither text nor attachment is
/// refused whole.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_leaves_text_or_an_attachment(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let sent = post_files(&mut owner, &channel_id, "Pläne", &["a.txt", "b.txt"]).await;
    let (a, b) = (file_id(&sent, "a.txt"), file_id(&sent, "b.txt"));

    let nothing = edit_message(
        &mut owner,
        &sent,
        json!({ "content": " ", "remove_attachment_ids": [a, b] }),
    )
    .await;
    assert_eq!(
        nothing.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        nothing.body
    );
    assert_eq!(nothing.body["fields"]["content"], "required");

    let one_left = edit_message(
        &mut owner,
        &sent,
        json!({ "content": "", "remove_attachment_ids": [a] }),
    )
    .await;
    assert_eq!(one_left.status, StatusCode::OK, "{}", one_left.body);
    assert_eq!(file_names(&one_left.body), ["b.txt"]);
}

/// GEL-108: two devices each remove the attachment the other leaves. The
/// second to get the channel's lock is refused.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn racing_removals_leave_an_attachment(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let sent = post_files(&mut owner, &channel_id, "", &["a.txt", "b.txt"]).await;
    let mut second = Client::new(pool.clone());
    second.bootstrap().await;
    let login = second.login("owner@example.com", "test-pass-123").await;
    assert_eq!(login.status, StatusCode::OK, "{}", login.body);

    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel_id.parse().unwrap())
        .await
        .unwrap();
    let removes = |name| json!({ "remove_attachment_ids": [file_id(&sent, name)] });
    let (first_body, second_body) = (removes("a.txt"), removes("b.txt"));
    let one = tokio::spawn({
        let sent = sent.clone();
        async move { edit_message(&mut owner, &sent, first_body).await }
    });
    let other = tokio::spawn({
        let sent = sent.clone();
        async move { edit_message(&mut second, &sent, second_body).await }
    });
    common::advisory_waiters(&pool, 2, || one.is_finished() || other.is_finished()).await;
    blocker.commit().await.unwrap();
    let mut statuses = [one.await.unwrap().status, other.await.unwrap().status];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::UNPROCESSABLE_ENTITY]);
    let page = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(file_names(&page.body["messages"][0]).len(), 1);
}

/// Holds the server row as a kick, ban or permission change does.
async fn hold_server_row(
    pool: &PgPool,
    server: Uuid,
) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM servers WHERE id=$1 FOR UPDATE")
        .bind(server)
        .fetch_one(&mut *writer)
        .await
        .unwrap();
    writer
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn in_flight_send_rechecks_membership_after_the_writer_lock(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let member_id: Uuid = member.user_id().parse().unwrap();

    let mut ban = hold_server_row(&pool, server_id).await;
    let path = format!("/api/channels/{channel_id}/messages");
    let send = tokio::spawn(async move {
        member
            .send(
                Method::POST,
                &path,
                Some(json!({ "content": "noch schnell" })),
            )
            .await
    });
    // A send that read its access before the ban must not slip past it.
    common::lock_waiters(&pool, 1, || send.is_finished()).await;
    assert!(!send.is_finished(), "the send waits for the server's row");
    sqlx::query("DELETE FROM server_members WHERE server_id=$1 AND user_id=$2")
        .bind(server_id)
        .bind(member_id)
        .execute(&mut *ban)
        .await
        .unwrap();
    ban.commit().await.unwrap();
    let response = tokio::time::timeout(Duration::from_secs(5), send)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status, StatusCode::NOT_FOUND, "{}", response.body);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE author_id=$1")
        .bind(member_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

/// Starts `client`'s message to `channel` and returns once it waits for the
/// channel's lock, which the caller holds.
async fn waiting_send(
    pool: &PgPool,
    mut client: Client,
    channel: Uuid,
) -> tokio::task::JoinHandle<(Client, common::Response)> {
    let send = tokio::spawn(async move {
        let path = format!("/api/channels/{channel}/messages");
        let body = json!({ "content": "wartet" });
        let res = client.send(Method::POST, &path, Some(body)).await;
        (client, res)
    });
    common::advisory_waiters(pool, 1, || send.is_finished()).await;
    send
}

/// A deleted account's memberships go without the server's row, so a send
/// that waited for the channel looks at its membership again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_send_that_waited_for_the_channel_rechecks_membership(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel: Uuid = text_channel_id(&server).parse().unwrap();
    let member_id: Uuid = member.user_id().parse().unwrap();

    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel).await.unwrap();
    let send = waiting_send(&pool, member, channel).await;
    sqlx::query("DELETE FROM server_members WHERE user_id=$1")
        .bind(member_id)
        .execute(&mut *blocker)
        .await
        .unwrap();
    blocker.commit().await.unwrap();
    let (_, response) = send.await.unwrap();
    assert_eq!(response.status, StatusCode::NOT_FOUND, "{}", response.body);
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE author_id=$1")
        .bind(member_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, 0);
}

/// A send reads who may write in the channel before it waits for the
/// channel's lock: nobody changes that until the send is through.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_may_write_does_not_change_while_a_send_waits(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel: Uuid = text_channel_id(&server).parse().unwrap();

    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel).await.unwrap();
    let send = waiting_send(&pool, member, channel).await;
    let change = tokio::spawn(async move {
        let path = format!("/api/channels/{channel}");
        let body = json!({ "send_limited": true, "send_role_ids": [] });
        owner.send(Method::PATCH, &path, Some(body)).await
    });
    // The send for the channel, the change for the server's row.
    common::lock_waiters(&pool, 2, || change.is_finished() || send.is_finished()).await;
    blocker.commit().await.unwrap();
    let (mut member, sent) = send.await.unwrap();
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.body);
    let change = change.await.unwrap();
    assert_eq!(change.status, StatusCode::OK, "{}", change.body);

    let path = format!("/api/channels/{channel}/messages");
    let late = member
        .send(Method::POST, &path, Some(json!({ "content": "zu spät" })))
        .await;
    assert_eq!(late.status, StatusCode::FORBIDDEN, "{}", late.body);
}

/// Everyone who writes in a channel waits for its lock, and holds one of the
/// pool's connections meanwhile. A plain message therefore keeps it for few
/// round trips: the membership, the message, the channel's count, the event
/// and the commit.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_plain_message_holds_the_channel_lock_for_five_statements(pool: PgPool) {
    let (mut owner, mut member) = two_users_alone(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    // The first one of the week also counts the member as active.
    post_message(&mut member, &channel_id, "eins").await;

    let log = crate::http::LogBuffer::default();
    let logging = log.capture_level("sqlx::query=debug");
    post_message(&mut member, &channel_id, "zwei").await;
    drop(logging);
    let statements: Vec<String> = log
        .lines_with("sqlx::query")
        .iter()
        .map(|line| line["summary"].as_str().expect("a statement").to_owned())
        .collect();
    let locked = statements
        .iter()
        .position(|sql| sql.starts_with("SELECT pg_advisory_xact_lock"))
        .expect("the channel's lock");
    let commit = statements[locked..]
        .iter()
        .position(|sql| sql.starts_with("COMMIT"))
        .expect("the commit");
    let held = &statements[locked + 1..=locked + commit];
    assert!(held.len() <= 5, "{held:#?}");
}

/// Messages sent at once: the history, the clock, the revisions and the
/// events all have them in the order in which they got the channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn messages_sent_at_once_have_one_order(pool: PgPool) {
    let (mut owner, mut member) = two_users_alone(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    let channel: Uuid = channel_id.parse().unwrap();
    let five = async |client: &mut Client| {
        for n in 0..5 {
            post_message(client, &channel_id, &n.to_string()).await;
        }
    };
    tokio::join!(five(&mut owner), five(&mut member));

    let written: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, revision FROM messages WHERE channel_id=$1 ORDER BY created_order",
    )
    .bind(channel)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(written.len(), 10);
    assert!(written.is_sorted_by(|a, b| a.1 < b.1), "{written:?}");
    let by_clock: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, revision FROM messages WHERE channel_id=$1 ORDER BY created_at, id",
    )
    .bind(channel)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(by_clock, written);
    let events: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        "SELECT entity_id, id, (delta->>'revision')::bigint FROM gateway_outbox \
         WHERE channel_id=$1 ORDER BY id",
    )
    .bind(channel)
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected: Vec<_> = written.iter().map(|&(id, r)| (id, r, r)).collect();
    assert_eq!(events, expected);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn in_flight_moderator_delete_rechecks_manage_messages(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let granted = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "manage_messages"] })),
        )
        .await;
    assert_eq!(granted.status, StatusCode::OK, "{}", granted.body);
    let posted = post_message(&mut owner, &channel_id, "bleibt").await;
    let message: Uuid = posted["id"].as_str().unwrap().parse().unwrap();

    let mut revoke = hold_server_row(&pool, server_id).await;
    let path = format!("/api/messages/{message}");
    let delete = tokio::spawn(async move { member.send(Method::DELETE, &path, None).await });
    common::lock_waiters(&pool, 1, || delete.is_finished()).await;
    assert!(
        !delete.is_finished(),
        "the delete waits for the server's row"
    );
    // view_channels (131072) alone: the member still sees the channel.
    sqlx::query("UPDATE servers SET member_permissions=131072 WHERE id=$1")
        .bind(server_id)
        .execute(&mut *revoke)
        .await
        .unwrap();
    revoke.commit().await.unwrap();
    let response = tokio::time::timeout(Duration::from_secs(5), delete)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(response.status, StatusCode::FORBIDDEN, "{}", response.body);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM messages WHERE id=$1")
        .bind(message)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn preview_removal_publishes_an_edit_that_landed_before_its_lock(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let channel: Uuid = channel_id.parse().unwrap();
    let posted = post_message(&mut owner, &channel_id, "https://example.org/").await;
    let message: Uuid = posted["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "WITH p AS (INSERT INTO link_previews (url_hash, url, status, title) \
         VALUES (sha256('https://example.org/'), 'https://example.org/', 'ok', 'Beispiel') RETURNING id) \
         INSERT INTO message_previews (message_id, preview_id, position) SELECT $1, id, 0 FROM p",
    )
    .bind(message)
    .execute(&pool)
    .await
    .unwrap();

    // The channel's write lock, held as a writer holds it.
    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel).await.unwrap();
    let path = format!("/api/messages/{message}/previews");
    let removal = tokio::spawn(async move { owner.send(Method::DELETE, &path, None).await });
    // The removal waits on the channel lock.
    common::advisory_waiters(&pool, 1, || removal.is_finished()).await;
    // The author's edit from another device, made under the lock the
    // removal waits for: it commits with the lock's release, before the
    // removal runs.
    sqlx::query(
        "UPDATE messages SET content='https://example.org/ neu', edited_at=now() WHERE id=$1",
    )
    .bind(message)
    .execute(&mut *blocker)
    .await
    .unwrap();
    blocker.commit().await.unwrap();
    let removal = removal.await.unwrap();
    assert_eq!(removal.status, StatusCode::NO_CONTENT, "{}", removal.body);

    let state = common::state(pool.clone());
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            delivery::deliver_pending(&state, 32).await.unwrap();
            let queued: i64 =
                sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id = $1")
                    .bind(channel)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            if queued == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("outbox delivered");
    let edit = state
        .gateway
        .load_log(Topic::of(server_id, Some(channel)))
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.t == EventKind::E && event.i == Some(message))
        .max_by_key(|event| event.r)
        .expect("edit event");
    let delta = edit.d.expect("delta");
    assert_eq!(delta["content"], "https://example.org/ neu", "{delta}");
    assert!(!delta["edited_at"].is_null(), "{delta}");
    assert!(delta.get("previews").is_none(), "{delta}");
}

/// GEL-807: a reaction and a preview removal that waited while the author
/// took a file off send the message out without it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn changes_that_waited_for_a_file_removal_do_not_bring_the_file_back(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let channel: Uuid = channel_id.parse().unwrap();
    let files = ["a.txt", "b.txt"];
    let sent = post_files(&mut owner, &channel_id, "https://example.org/", &files).await;
    let message: Uuid = sent["id"].as_str().unwrap().parse().unwrap();
    sqlx::query(
        "WITH p AS (INSERT INTO link_previews (url_hash, url, status, title) \
         VALUES (sha256('https://example.org/'), 'https://example.org/', 'ok', 'Beispiel') RETURNING id) \
         INSERT INTO message_previews (message_id, preview_id, position) SELECT $1, id, 0 FROM p",
    )
    .bind(message)
    .execute(&pool)
    .await
    .unwrap();

    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel).await.unwrap();
    let path = format!("/api/messages/{message}/reactions/%F0%9F%98%80");
    let reaction = tokio::spawn(async move { member.send(Method::PUT, &path, None).await });
    let path = format!("/api/messages/{message}/previews");
    let previews = tokio::spawn(async move { owner.send(Method::DELETE, &path, None).await });
    common::advisory_waiters(&pool, 2, || {
        reaction.is_finished() || previews.is_finished()
    })
    .await;
    // The author's removal from another device, made under the lock both
    // wait for.
    sqlx::query("DELETE FROM attachments WHERE id = $1")
        .bind(file_id(&sent, "a.txt").parse::<Uuid>().unwrap())
        .execute(&mut *blocker)
        .await
        .unwrap();
    blocker.commit().await.unwrap();
    let reaction = reaction.await.unwrap();
    assert_eq!(reaction.status, StatusCode::OK, "{}", reaction.body);
    assert_eq!(file_names(&reaction.body), ["b.txt"]);
    let previews = previews.await.unwrap();
    assert_eq!(previews.status, StatusCode::NO_CONTENT, "{}", previews.body);

    let state = common::state(pool.clone());
    drain_outbox(&state, &pool, channel).await;
    let edits: Vec<_> = state
        .gateway
        .load_log(Topic::of(server_id, Some(channel)))
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.t == EventKind::E && event.i == Some(message))
        .map(|event| event.d.expect("delta"))
        .collect();
    assert_eq!(edits.len(), 2, "{edits:?}");
    for edit in &edits {
        assert_eq!(file_names(edit), ["b.txt"], "{edit}");
    }
}

/// Delivers what waits for `channel`.
async fn drain_outbox(state: &gelabber_api::AppState, pool: &PgPool, channel: Uuid) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            delivery::deliver_pending(state, 32).await.unwrap();
            let queued: i64 =
                sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id = $1")
                    .bind(channel)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if queued == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("outbox delivered");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn foreign_channel_is_not_found(pool: PgPool) {
    let (mut owner, mut stranger) = two_users(pool).await;
    let server = create_server(&mut owner, "Secret").await;
    let text_id = text_channel_id(&server);

    let res = stranger
        .send(
            Method::GET,
            &format!("/api/channels/{text_id}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.body["error"], "not_found");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn history_pages_by_id_cursor_and_time(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);

    let a = post_message(&mut owner, &channel_id, "eins").await;
    let b = post_message(&mut owner, &channel_id, "zwei").await;
    let c = post_message(&mut owner, &channel_id, "drei").await;
    let ids = [
        a["id"].as_str().unwrap(),
        b["id"].as_str().unwrap(),
        c["id"].as_str().unwrap(),
    ];

    let latest = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?limit=2"),
            None,
        )
        .await;
    assert_eq!(latest.status, StatusCode::OK);
    let latest_ids: Vec<&str> = latest.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        latest_ids,
        vec![ids[1], ids[2]],
        "oldest → newest, last two"
    );
    assert_eq!(latest.body["has_more"], true);

    let older = owner
        .send(
            Method::GET,
            &format!(
                "/api/channels/{channel_id}/messages?before={}&limit=2",
                ids[1]
            ),
            None,
        )
        .await;
    assert_eq!(older.status, StatusCode::OK);
    let older_ids: Vec<&str> = older.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(older_ids, vec![ids[0]]);
    assert_eq!(older.body["has_more"], false);

    let after = owner
        .send(
            Method::GET,
            &format!(
                "/api/channels/{channel_id}/messages?after={}&limit=2",
                ids[0]
            ),
            None,
        )
        .await;
    let after_ids: Vec<&str> = after.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(after_ids, vec![ids[1], ids[2]]);
    assert_eq!(after.body["has_more"], false);

    let after_epoch = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?after=1970-01-01T00:00:00Z&limit=10"),
            None,
        )
        .await;
    assert_eq!(after_epoch.status, StatusCode::OK);
    assert_eq!(
        after_epoch.body["messages"].as_array().unwrap().len(),
        3,
        "RFC3339 after-cursor includes everything newer than the instant"
    );
    let before_future = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?before=2099-01-01T00:00:00Z&limit=10"),
            None,
        )
        .await;
    assert_eq!(before_future.body["messages"].as_array().unwrap().len(), 3);

    let both = owner
        .send(
            Method::GET,
            &format!(
                "/api/channels/{channel_id}/messages?before={}&after={}",
                ids[2], ids[0]
            ),
            None,
        )
        .await;
    assert_eq!(both.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(both.body["fields"]["before"], "invalid");
}

/// The clock of the database's host steps back, as a time service does it
/// (GEL-676): what is written next is still the newest.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_clock_that_steps_back_keeps_the_order(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);
    let poll = json!({ "poll": {
        "question": "When?", "answers": ["Now", "Later"], "multiple": false, "duration_hours": 1,
    }});
    let poll = owner
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(poll),
        )
        .await;
    assert_eq!(poll.status, StatusCode::CREATED, "{}", poll.body);
    let poll = poll.body["id"].as_str().unwrap().to_owned();
    // As written a minute ahead of the clock.
    sqlx::query("UPDATE messages SET created_at = created_at + interval '1 minute'")
        .execute(&pool)
        .await
        .unwrap();

    let next = post_message(&mut owner, &channel_id, "next").await;
    let ended = owner
        .send(
            Method::POST,
            &format!("/api/messages/{poll}/poll/end"),
            None,
        )
        .await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    let last = post_message(&mut owner, &channel_id, "last").await;

    let history = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    let history = history.body["messages"].as_array().unwrap().clone();
    let order: Vec<&Value> = history.iter().map(|message| &message["id"]).collect();
    assert_eq!(order.len(), 4, "{history:?}");
    assert_eq!([order[0], order[1]], [&json!(poll), &next["id"]]);
    assert_eq!(history[2]["system"]["kind"], "poll_ended");
    assert_eq!(order[3], &last["id"]);
    // Who had read the poll catches up on all that followed.
    let missed = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?after={poll}"),
            None,
        )
        .await;
    assert_eq!(missed.body["messages"].as_array().unwrap().len(), 3);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dead_id_cursor_still_pages_with_time_bound(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let channel_id = text_channel_id(&server);

    let a = post_message(&mut owner, &channel_id, "eins").await;
    let b = post_message(&mut owner, &channel_id, "zwei").await;
    let c = post_message(&mut owner, &channel_id, "drei").await;
    let b_id = b["id"].as_str().unwrap();
    let b_at = b["created_at"].as_str().unwrap();

    let deleted = owner
        .send(Method::DELETE, &format!("/api/messages/{b_id}"), None)
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);

    // Bare deleted id must not pretend the channel ends.
    let dead = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?before={b_id}&limit=10"),
            None,
        )
        .await;
    assert_eq!(dead.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(dead.body["fields"]["before"], "invalid");

    // `{created_at}|{id}` still walks older than the deleted row.
    let older = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?before={b_at}%7C{b_id}&limit=10"),
            None,
        )
        .await;
    assert_eq!(older.status, StatusCode::OK, "{}", older.body);
    let older_ids: Vec<&str> = older.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(older_ids, vec![a["id"].as_str().unwrap()]);
    assert_eq!(older.body["has_more"], false);

    let newer = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages?after={b_at}%7C{b_id}&limit=10"),
            None,
        )
        .await;
    let newer_ids: Vec<&str> = newer.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect();
    assert_eq!(newer_ids, vec![c["id"].as_str().unwrap()]);
}

/// Two deletes of one message (author and moderator) both find it, then
/// queue on the channel lock held here. The one that runs second deletes
/// nothing: it answers 204 like the first and publishes no second event.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_deletes_publish_one_delete_event(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id: Uuid = server["id"].as_str().unwrap().parse().unwrap();
    let channel_id = text_channel_id(&server);
    let channel: Uuid = channel_id.parse().unwrap();
    let posted = post_message(&mut member, &channel_id, "einmal weg").await;
    let message: Uuid = posted["id"].as_str().unwrap().parse().unwrap();

    // The channel's write lock, held as a writer holds it.
    let mut blocker = pool.begin().await.unwrap();
    delivery::lock_channel(&mut blocker, channel).await.unwrap();
    let path = format!("/api/messages/{message}");
    let by_author = tokio::spawn({
        let path = path.clone();
        async move { member.send(Method::DELETE, &path, None).await }
    });
    let by_owner = tokio::spawn(async move { owner.send(Method::DELETE, &path, None).await });
    // Both have passed `message_for` once they wait on the lock.
    common::advisory_waiters(&pool, 2, || {
        by_author.is_finished() || by_owner.is_finished()
    })
    .await;
    blocker.commit().await.unwrap();
    let by_author = by_author.await.unwrap();
    let by_owner = by_owner.await.unwrap();
    assert_eq!(
        by_author.status,
        StatusCode::NO_CONTENT,
        "{}",
        by_author.body
    );
    assert_eq!(by_owner.status, StatusCode::NO_CONTENT, "{}", by_owner.body);

    // The winner's own delivery attempt can find the channel still locked
    // by the loser; drain the outbox before reading the replay log.
    let state = common::state(pool.clone());
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            delivery::deliver_pending(&state, 32).await.unwrap();
            let queued: i64 =
                sqlx::query_scalar("SELECT count(*) FROM gateway_outbox WHERE channel_id = $1")
                    .bind(channel)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            if queued == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("outbox delivered");
    let deletes = state
        .gateway
        .load_log(Topic::of(server_id, Some(channel)))
        .await
        .unwrap()
        .into_iter()
        .filter(|event| event.t == EventKind::D && event.i == Some(message))
        // The delete also rewrites the message's earlier entries into copies
        // of itself; one delete means one revision.
        .map(|event| event.r)
        .collect::<std::collections::HashSet<_>>()
        .len();
    assert_eq!(deletes, 1);
}

/// GEL-107: `mention_roles` is on every message, as the response, the live
/// events and the history show it, and follows an edit. A DM has no roles.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn mention_roles_travel_with_the_message(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let sid = server["id"].as_str().unwrap();
    let channel_id = text_channel_id(&server);
    let role = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({ "name": "Moderation", "color": "green" })),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let role = role.body["id"].as_str().unwrap().to_owned();
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/members/{}/roles", member.user_id()),
            Some(json!({ "role_ids": [role] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let plain = post_message(&mut owner, &channel_id, "ohne").await;
    assert_eq!(plain["mention_roles"], json!([]), "{plain}");
    let sent = post_message(&mut owner, &channel_id, &format!("<@&{role}> hallo")).await;
    assert_eq!(sent["mention_roles"], json!([role]), "{sent}");
    assert_eq!(sent["mentions"], json!([member.user_id()]), "{sent}");
    let id: Uuid = sent["id"].as_str().unwrap().parse().unwrap();
    let event = |events: Vec<Event>, kind: EventKind| {
        events
            .into_iter()
            .find(|event| event.t == kind && event.i == Some(id))
            .and_then(|event| event.d)
            .expect("event")
    };
    let created = event(
        delivered_events(&pool, &server, &channel_id).await,
        EventKind::C,
    );
    assert_eq!(created["mention_roles"], json!([role]), "{created}");
    let history = member
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert_eq!(history.status, StatusCode::OK, "{}", history.body);
    let roles: Vec<&Value> = history.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["mention_roles"])
        .collect();
    assert_eq!(roles, [&json!([]), &json!([role])], "{}", history.body);

    let edited = owner
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "hallo" })),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mention_roles"], json!([]), "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([]), "{}", edited.body);
    let edit = event(
        delivered_events(&pool, &server, &channel_id).await,
        EventKind::E,
    );
    assert_eq!(edit["mention_roles"], json!([]), "{edit}");

    owner.befriend(member.user_id()).await;
    let dm = owner
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": member.user_id() })),
        )
        .await;
    assert!(dm.status.is_success(), "{}", dm.body);
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let in_dm = post_message(&mut owner, &dm, &format!("<@&{role}>")).await;
    assert_eq!(in_dm["mention_roles"], json!([]), "{in_dm}");
    assert_eq!(in_dm["mentions"], json!([]), "{in_dm}");
}

/// Moves `user`'s join in the server of `message` to the moment the
/// message was written: what came before it is their older history.
async fn joined_at_message(pool: &PgPool, user: &str, message: &Value) {
    sqlx::query(
        "UPDATE server_members sm SET joined_at = m.created_at \
         FROM messages m JOIN channels c ON c.id = m.channel_id \
         WHERE m.id = $1::uuid AND sm.server_id = c.server_id AND sm.user_id = $2::uuid",
    )
    .bind(message["id"].as_str().unwrap())
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

fn ids(page: &Value) -> Vec<&str> {
    page["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect()
}

/// GEL-329: without `read_history` a member reads only what was written
/// since they joined, in the history, around a jump, in search and when
/// reacting. With it they read everything.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_read_history_a_member_reads_from_their_join(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let server_id = server["id"].as_str().unwrap();
    let channel = text_channel_id(&server);
    let old = post_message(&mut owner, &channel, "Kuchen von gestern").await;
    let new = post_message(&mut owner, &channel, "Kuchen von heute").await;
    let (old_id, new_id) = (old["id"].as_str().unwrap(), new["id"].as_str().unwrap());
    joined_at_message(&pool, member.user_id(), &new).await;
    let mut base = async |flags: Value| {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/servers/{server_id}"),
                Some(json!({ "member_permissions": flags })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };
    base(json!(["view_channels", "send_messages", "add_reactions"])).await;

    let get = async |client: &mut Client, path: String| {
        let res = client.send(Method::GET, &path, None).await;
        (res.status, res.body)
    };
    let history = format!("/api/channels/{channel}/messages");
    let (status, page) = get(&mut member, history.clone()).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(ids(&page), [new_id]);
    assert_eq!(page["has_more"], false, "nothing older to load");
    let (_, page) = get(&mut member, format!("{history}?before={new_id}")).await;
    assert_eq!(ids(&page), Vec::<&str>::new());
    assert_eq!(page["has_more"], false);
    let (_, page) = get(&mut member, format!("{history}?after={old_id}")).await;
    assert_eq!(ids(&page), [new_id]);

    let context = |id: &str| format!("/api/channels/{channel}/messages/{id}/context");
    let (status, _) = get(&mut member, context(old_id)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no jump before the join");
    let (status, around) = get(&mut member, context(new_id)).await;
    assert_eq!(status, StatusCode::OK, "{around}");
    assert_eq!(ids(&around), [new_id]);

    let search = format!("/api/channels/{channel}/messages/search?q=Kuchen");
    let (status, found) = get(&mut member, search.clone()).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(ids(&found), [new_id]);

    let react = |id: &str| format!("/api/messages/{id}/reactions/%F0%9F%91%8D");
    let res = member.send(Method::PUT, &react(old_id), None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = member.send(Method::PUT, &react(new_id), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    base(json!([
        "view_channels",
        "send_messages",
        "add_reactions",
        "read_history"
    ]))
    .await;
    let (_, page) = get(&mut member, history).await;
    assert_eq!(ids(&page), [old_id, new_id]);
    let (status, around) = get(&mut member, context(old_id)).await;
    assert_eq!(status, StatusCode::OK, "{around}");
    assert_eq!(ids(&around), [old_id, new_id]);
    let (_, found) = get(&mut member, search).await;
    assert_eq!(ids(&found), [old_id, new_id]);
}

/// `count` distinct user tokens, of nobody in particular.
fn user_tokens(count: usize) -> String {
    (0..count)
        .map(|_| format!("<@{}> ", Uuid::new_v4()))
        .collect()
}

async fn set_mention_limit(owner: &mut Client, server: &Value, limit: Value) {
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{}/safety", server["id"].as_str().unwrap()),
            Some(json!({ "mention_limit": limit, "blocked_name_words": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn send_text(client: &mut Client, channel_id: &str, content: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/channels/{channel_id}/messages"),
            Some(json!({ "content": content })),
        )
        .await
}

async fn grant_mention_everyone(owner: &mut Client, server: &Value) {
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{}", server["id"].as_str().unwrap()),
            Some(json!({"member_permissions": ["view_channels", "send_messages", "mention_everyone"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// GEL-154: above the server's limit of distinct users and roles a send
/// and an edit are refused; who manages the server or moderates members
/// is exempt, and without a limit nothing changes.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_mention_limit_refuses_more_mentions(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);

    let res = send_text(&mut member, &channel_id, &user_tokens(40)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert!(res.body.get("dropped_mentions").is_none(), "{}", res.body);

    set_mention_limit(&mut owner, &server, json!(5)).await;
    let posted = post_message(&mut member, &channel_id, &user_tokens(5)).await;
    for content in [
        user_tokens(6),
        format!("{}{}", user_tokens(3), user_tokens(3).replace("<@", "<@&")),
    ] {
        let res = send_text(&mut member, &channel_id, &content).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["error"], "too_many_mentions");
        assert_eq!(res.body["limit"], 5);
        assert_eq!(
            res.body["message"],
            "This server allows at most 5 mentions per message."
        );
    }
    let edit = format!("/api/messages/{}", posted["id"].as_str().unwrap());
    let res = member
        .send(
            Method::PATCH,
            &edit,
            Some(json!({ "content": user_tokens(6) })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["error"], "too_many_mentions");

    // The owner holds every flag.
    let res = send_text(&mut owner, &channel_id, &user_tokens(6)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    // So does a member whose only role moderates members or manages the
    // server.
    let server_id = Uuid::parse_str(server["id"].as_str().unwrap()).unwrap();
    let member_id = Uuid::parse_str(member.user_id()).unwrap();
    for (name, flag) in [("Moderation", 256), ("Verwaltung", 1)] {
        sqlx::query("DELETE FROM server_member_roles WHERE user_id = $1")
            .bind(member_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "WITH role AS (INSERT INTO server_roles (server_id, name, color, permissions, position) \
                           VALUES ($1, $3, 'blue', $4, 0) RETURNING id) \
             INSERT INTO server_member_roles (server_id, user_id, role_id) \
             SELECT $1, $2, id FROM role",
        )
        .bind(server_id)
        .bind(member_id)
        .bind(name)
        .bind(flag)
        .execute(&pool)
        .await
        .unwrap();
        let res = send_text(&mut member, &channel_id, &user_tokens(6)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{name}: {}", res.body);
    }
}

/// GEL-154: a send the limit refuses spends no `@everyone` of the window.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refused_send_spends_no_everyone(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    grant_mention_everyone(&mut owner, &server).await;
    set_mention_limit(&mut owner, &server, json!(5)).await;

    for _ in 0..3 {
        let content = format!("@everyone {}", user_tokens(6));
        let res = send_text(&mut member, &channel_id, &content).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    }
    let message = post_message(&mut member, &channel_id, "@everyone Essen!").await;
    assert_eq!(message["mention_everyone"], true);
}

/// GEL-154: a ping the `@everyone` window dropped is named in the answer
/// to the send and the edit, not in the message others read.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_answer_names_an_everyone_the_window_dropped(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel_id = text_channel_id(&server);
    grant_mention_everyone(&mut owner, &server).await;

    for _ in 0..3 {
        let message = post_message(&mut member, &channel_id, "@everyone").await;
        assert_eq!(message["mention_everyone"], true);
        assert!(message.get("dropped_mentions").is_none(), "{message}");
    }
    let dropped = post_message(&mut member, &channel_id, "@here jetzt").await;
    assert_eq!(dropped["dropped_mentions"], json!(["everyone"]));
    let plain = post_message(&mut member, &channel_id, "ohne").await;
    assert!(plain.get("dropped_mentions").is_none(), "{plain}");
    let res = member
        .send(
            Method::PATCH,
            &format!("/api/messages/{}", plain["id"].as_str().unwrap()),
            Some(json!({ "content": "@everyone doch" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["dropped_mentions"], json!(["everyone"]));
    let page = owner
        .send(
            Method::GET,
            &format!("/api/channels/{channel_id}/messages"),
            None,
        )
        .await;
    assert!(
        !page.body.to_string().contains("dropped_mentions"),
        "{}",
        page.body
    );
}
