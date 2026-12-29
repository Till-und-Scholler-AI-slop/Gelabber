//! Scheduled messages (GEL-96). The worker is off: each test moves a
//! message's time into the past and runs a pass by hand.
use crate::common;

use axum::http::{Method, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{DateTime, TimeDelta, Utc};
use common::Client;
use gelabber_api::AppState;
use gelabber_api::attachments::cleanup;
use gelabber_api::messages::scheduled::{MAX, send_due};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PASSWORD: &str = "test-pass-123";

fn quiet(mut state: AppState) -> AppState {
    state.workers.scheduled_messages = None;
    state.workers.storage_cleanup = None;
    state.limits.api_per_min = 0;
    state
}

async fn person(state: &AppState, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), PASSWORD, name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada's server with its text channel, and Bob, who joined it.
struct World {
    state: AppState,
    ada: Client,
    bob: Client,
    server: String,
    channel: String,
}

async fn world(state: AppState) -> World {
    let state = quiet(state);
    let mut ada = person(&state, "ada").await;
    let mut bob = person(&state, "bob").await;
    let res = ada
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({"name": "Werkstatt"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();
    let channel = res.body["channels"]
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
    let code = invite.body["code"].as_str().unwrap();
    let res = bob
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    World {
        state,
        ada,
        bob,
        server,
        channel,
    }
}

fn in_an_hour() -> DateTime<Utc> {
    Utc::now() + TimeDelta::hours(1)
}

async fn post(client: &mut Client, body: Value) -> common::Response {
    client
        .send(Method::POST, "/api/me/scheduled", Some(body))
        .await
}

async fn schedule(client: &mut Client, channel: &str, content: &str) -> Value {
    let res = post(
        client,
        json!({"channel_id": channel, "content": content, "send_at": in_an_hour()}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn listed(client: &mut Client) -> Vec<Value> {
    let res = client.send(Method::GET, "/api/me/scheduled", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["max"], MAX);
    res.body["messages"].as_array().unwrap().clone()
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

/// The chosen time of every waiting message was `ago`.
async fn due_since(state: &AppState, ago: TimeDelta) {
    sqlx::query(
        "UPDATE scheduled_messages SET send_at = $1, next_attempt = $1 WHERE state = 'scheduled'",
    )
    .bind(Utc::now() - ago)
    .execute(&state.db)
    .await
    .unwrap();
}

/// Every waiting message is due, and the worker passes once.
async fn run_due(state: &AppState) {
    due_since(state, TimeDelta::seconds(1)).await;
    send_due(state).await.unwrap();
}

async fn uploaded(client: &mut Client, channel: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({"filename": "plan.txt", "content_type": "text/plain", "size": 4})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id = res.body["id"].as_str().unwrap().to_owned();
    client
        .store
        .put(&format!("att/{id}"), "text/plain", b"Plan".to_vec())
        .await
        .unwrap();
    id
}

async fn schedule_file(client: &mut Client, channel: &str, file: &str) -> Value {
    let res = post(
        client,
        json!({"channel_id": channel, "attachment_ids": [file], "send_at": in_an_hour()}),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_waits_for_its_time_and_then_goes_out_as_the_author(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let bob_id = w.bob.user_id().to_owned();
    let content = format!("Morgen <@{bob_id}>");
    let entry = schedule(&mut w.ada, &w.channel, &content).await;
    assert_eq!(entry["failure"], Value::Null);
    assert_eq!(
        entry["target"],
        json!({"kind": "channel", "server_id": w.server, "server_name": "Werkstatt",
               "channel_name": entry["target"]["channel_name"],
               "channel_starter_key": "general"})
    );

    send_due(&w.state).await.unwrap();
    assert!(history(&mut w.bob, &w.channel).await.is_empty());
    assert_eq!(listed(&mut w.ada).await, [entry]);
    assert!(listed(&mut w.bob).await.is_empty());

    let before = Utc::now();
    run_due(&w.state).await;
    let sent = history(&mut w.bob, &w.channel).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["content"], content);
    assert_eq!(sent[0]["author"]["id"], w.ada.user_id());
    assert_eq!(sent[0]["mentions"], json!([bob_id]));
    let created: DateTime<Utc> = sent[0]["created_at"].as_str().unwrap().parse().unwrap();
    assert!(created >= before - TimeDelta::seconds(5), "{created}");
    assert!(listed(&mut w.ada).await.is_empty());

    send_due(&w.state).await.unwrap();
    assert_eq!(history(&mut w.bob, &w.channel).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn messages_for_the_same_time_keep_their_order(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    for text in ["eins", "zwei", "drei"] {
        schedule(&mut w.ada, &w.channel, text).await;
    }
    run_due(&w.state).await;
    let sent = history(&mut w.ada, &w.channel).await;
    let texts: Vec<&str> = sent
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["eins", "zwei", "drei"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn send_now_and_the_worker_send_it_once(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let entry = schedule(&mut w.ada, &w.channel, "Jetzt doch").await;
    due_since(&w.state, TimeDelta::seconds(1)).await;
    let path = format!("/api/me/scheduled/{}/send", entry["id"].as_str().unwrap());
    let (sent, worker) = tokio::join!(w.ada.send(Method::POST, &path, None), send_due(&w.state),);
    worker.unwrap();
    assert!(
        [StatusCode::CREATED, StatusCode::NOT_FOUND].contains(&sent.status),
        "{}",
        sent.body
    );
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 1);
    assert!(listed(&mut w.ada).await.is_empty());
    let again = w.ada.send(Method::POST, &path, None).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn text_and_time_change_and_only_for_the_author(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let entry = schedule(&mut w.ada, &w.channel, "Alt").await;
    let path = format!("/api/me/scheduled/{}", entry["id"].as_str().unwrap());
    let later = Utc::now() + TimeDelta::days(2);

    let res = w
        .ada
        .send(Method::PATCH, &path, Some(json!({"content": " Neu "})))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["content"], "Neu");
    assert_eq!(res.body["send_at"], entry["send_at"]);
    let res = w
        .ada
        .send(Method::PATCH, &path, Some(json!({"send_at": later})))
        .await;
    let moved: DateTime<Utc> = res.body["send_at"].as_str().unwrap().parse().unwrap();
    assert!((moved - later).abs() < TimeDelta::milliseconds(1));
    assert_eq!(res.body["content"], "Neu");

    let empty = w
        .ada
        .send(Method::PATCH, &path, Some(json!({"content": "  "})))
        .await;
    assert_eq!(empty.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(empty.body["fields"]["content"], "required");
    let past = w
        .ada
        .send(Method::PATCH, &path, Some(json!({"send_at": Utc::now()})))
        .await;
    assert_eq!(past.body["fields"]["send_at"], "too_soon");

    for (method, path) in [
        (Method::PATCH, path.clone()),
        (Method::DELETE, path.clone()),
        (Method::POST, format!("{path}/send")),
    ] {
        let res = w
            .bob
            .send(method, &path, Some(json!({"content": "Fremd"})))
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert_eq!(listed(&mut w.ada).await[0]["content"], "Neu");

    let res = w.ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(listed(&mut w.ada).await.is_empty());
    let res = w.ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_time_and_the_number_of_messages_are_limited(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    for (send_at, code) in [
        (Utc::now(), "too_soon"),
        (Utc::now() + TimeDelta::days(31), "too_late"),
    ] {
        let res = post(
            &mut w.ada,
            json!({"channel_id": w.channel, "content": "x", "send_at": send_at}),
        )
        .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(res.body["fields"]["send_at"], code);
    }
    for n in 0..MAX {
        schedule(&mut w.ada, &w.channel, &format!("Nummer {n}")).await;
    }
    let body = json!({"channel_id": w.channel, "content": "x", "send_at": in_an_hour()});
    let res = post(&mut w.ada, body.clone()).await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.body["error"], "scheduled_full");
    // Each account has its own.
    assert_eq!(post(&mut w.bob, body).await.status, StatusCode::CREATED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn what_cannot_be_sent_now_is_not_scheduled(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let mut stranger = person(&w.state, "cleo").await;
    let body = |content: &str| json!({"channel_id": w.channel, "content": content, "send_at": in_an_hour()});
    let res = post(&mut stranger, body("Hallo")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = post(&mut w.ada, body("  ")).await;
    assert_eq!(res.body["fields"]["content"], "required");
    let foreign = uploaded(&mut w.bob, &w.channel).await;
    let res = post(
        &mut w.ada,
        json!({"channel_id": w.channel, "attachment_ids": [foreign], "send_at": in_an_hour()}),
    )
    .await;
    assert_eq!(res.body["fields"]["attachment_ids"], "invalid");
    assert!(listed(&mut w.ada).await.is_empty());
}

/// Kicked, the message stays in the author's list with the reason and the
/// names the channel had; back in the server, a new time sends it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_access_it_fails_with_the_reason_and_a_new_time_revives_it(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let entry = schedule(&mut w.bob, &w.channel, "Bin noch da?").await;
    let bob_id: Uuid = w.bob.user_id().parse().unwrap();
    let server: Uuid = w.server.parse().unwrap();
    let res = w
        .ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/kick"),
            Some(json!({"user_id": bob_id})),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let res = w
        .ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"name": "Geheim"})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    run_due(&w.state).await;
    assert!(history(&mut w.ada, &w.channel).await.is_empty());
    let failed = listed(&mut w.bob).await;
    assert_eq!(failed[0]["failure"], "no_access");
    assert_eq!(failed[0]["target"]["server_id"], Value::Null);
    assert_eq!(failed[0]["target"]["server_name"], "Werkstatt");

    // A failed one is not tried again by itself.
    sqlx::query("INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)")
        .bind(server)
        .bind(bob_id)
        .execute(&w.state.db)
        .await
        .unwrap();
    run_due(&w.state).await;
    assert!(history(&mut w.ada, &w.channel).await.is_empty());

    let res = w
        .bob
        .send(
            Method::PATCH,
            &format!("/api/me/scheduled/{}", entry["id"].as_str().unwrap()),
            Some(json!({"send_at": in_an_hour()})),
        )
        .await;
    assert_eq!(res.body["failure"], Value::Null, "{}", res.body);
    run_due(&w.state).await;
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 1);
}

/// Rules nobody accepted in time (GEL-160) fail it like a timeout does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn unaccepted_rules_fail_it_with_the_reason(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    schedule(&mut w.bob, &w.channel, "Guten Morgen").await;
    let path = format!("/api/servers/{}", w.server);
    for (method, path, body) in [
        (
            Method::PATCH,
            path.clone(),
            json!({"rules_text": "Seid nett."}),
        ),
        (Method::POST, format!("{path}/rules/ask-again"), json!({})),
    ] {
        let res = w.ada.send(method, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    run_due(&w.state).await;
    assert_eq!(listed(&mut w.bob).await[0]["failure"], "no_permission");
    assert!(history(&mut w.ada, &w.channel).await.is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_channel_leaves_the_text_to_its_author(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let entry = schedule(&mut w.bob, &w.channel, "Nicht verlieren").await;
    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(w.channel.parse::<Uuid>().unwrap())
        .execute(&w.state.db)
        .await
        .unwrap();
    run_due(&w.state).await;
    let failed = listed(&mut w.bob).await;
    assert_eq!(failed[0]["failure"], "no_access");
    assert_eq!(failed[0]["content"], "Nicht verlieren");
    assert_eq!(failed[0]["channel_id"], Value::Null);
    assert_eq!(
        failed[0]["target"]["channel_name"],
        entry["target"]["channel_name"]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn blocking_the_peer_or_leaving_the_account_fails_the_message(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let bob_id = w.bob.user_id().to_owned();
    w.ada.befriend(&bob_id).await;
    let dm = w
        .ada
        .send(Method::POST, "/api/dms", Some(json!({"user_id": bob_id})))
        .await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    let entry = schedule(&mut w.ada, &dm, "Guten Morgen").await;
    assert_eq!(entry["target"]["kind"], "dm");
    assert_eq!(entry["target"]["peer"]["name"], "bob");
    let res = w
        .ada
        .send(Method::PUT, &format!("/api/users/me/blocks/{bob_id}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    run_due(&w.state).await;
    assert_eq!(listed(&mut w.ada).await[0]["failure"], "blocked");

    schedule(&mut w.bob, &w.channel, "Abwesend").await;
    let bob: Uuid = bob_id.parse().unwrap();
    let set = |sql: &'static str| sqlx::query(sql).bind(bob).execute(&w.state.db);
    set("UPDATE users SET deactivated_at = now() WHERE id = $1")
        .await
        .unwrap();
    run_due(&w.state).await;
    set("UPDATE users SET deactivated_at = NULL WHERE id = $1")
        .await
        .unwrap();
    assert_eq!(listed(&mut w.bob).await[0]["failure"], "account_inactive");
    assert!(history(&mut w.ada, &w.channel).await.is_empty());
}

/// A server that was down sends what it missed for a day.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_missed_message_goes_out_late_for_a_day_and_fails_after(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    schedule(&mut w.ada, &w.channel, "Spät").await;
    due_since(&w.state, TimeDelta::hours(23)).await;
    send_due(&w.state).await.unwrap();
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 1);

    schedule(&mut w.ada, &w.channel, "Zu spät").await;
    due_since(&w.state, TimeDelta::hours(25)).await;
    send_due(&w.state).await.unwrap();
    assert_eq!(listed(&mut w.ada).await[0]["failure"], "too_late");
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn past_the_message_limit_it_waits_instead_of_failing(pool: PgPool) {
    let mut state = common::state(pool);
    state.limits.msg_per_min = 1;
    let mut w = world(state).await;
    schedule(&mut w.ada, &w.channel, "eins").await;
    schedule(&mut w.ada, &w.channel, "zwei").await;
    run_due(&w.state).await;
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 1);
    let waiting = listed(&mut w.ada).await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0]["failure"], Value::Null);

    // Not before the limit's window ends.
    send_due(&w.state).await.unwrap();
    w.state
        .limiter
        .clear("msg", &format!("u:{}", w.ada.user_id()));
    send_due(&w.state).await.unwrap();
    assert_eq!(listed(&mut w.ada).await.len(), 1);
    run_due(&w.state).await;
    assert_eq!(history(&mut w.ada, &w.channel).await.len(), 2);
}

async fn expire_uploads(state: &AppState) {
    sqlx::query("UPDATE attachments SET expires_at = now() - interval '1 day', expiry_retry_at = now() - interval '1 day'")
        .execute(&state.db)
        .await
        .unwrap();
    cleanup::expire_pending(state, 32).await.unwrap();
}

/// GEL-112: a file scheduled as a spoiler is listed and sent as one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_spoiler_waits_and_goes_out_as_one(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let file = uploaded(&mut w.ada, &w.channel).await;
    let entry = post(
        &mut w.ada,
        json!({
            "channel_id": w.channel,
            "attachment_ids": [file],
            "attachment_spoilers": { &file: true },
            "send_at": in_an_hour(),
        }),
    )
    .await;
    assert_eq!(entry.status, StatusCode::CREATED, "{}", entry.body);
    assert_eq!(entry.body["attachments"][0]["spoiler"], true);
    run_due(&w.state).await;
    let sent = history(&mut w.bob, &w.channel).await;
    assert_eq!(sent[0]["attachments"][0]["spoiler"], true, "{}", sent[0]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn files_wait_with_the_message_and_go_out_with_it(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let file = uploaded(&mut w.ada, &w.channel).await;
    let entry = schedule_file(&mut w.ada, &w.channel, &file).await;
    assert_eq!(entry["attachments"][0]["filename"], "plan.txt");

    // Nobody else sends it, and it is not sent twice.
    let res = w
        .ada
        .send(
            Method::POST,
            &format!("/api/channels/{}/messages", w.channel),
            Some(json!({"attachment_ids": [file]})),
        )
        .await;
    assert_eq!(res.body["fields"]["attachment_ids"], "invalid");

    expire_uploads(&w.state).await;
    let path = format!("/api/attachments/{file}");
    let (status, _, bytes) = w.ada.send_raw(Method::GET, &path, None).await;
    assert_eq!((status, bytes.as_slice()), (StatusCode::OK, &b"Plan"[..]));
    let (status, _, _) = w.bob.send_raw(Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    run_due(&w.state).await;
    let sent = history(&mut w.bob, &w.channel).await;
    assert_eq!(sent[0]["attachments"][0]["id"], file.as_str());
    let (status, _, _) = w.bob.send_raw(Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_or_long_failed_message_takes_its_files_along(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let deleted = uploaded(&mut w.ada, &w.channel).await;
    let entry = schedule_file(&mut w.ada, &w.channel, &deleted).await;
    let path = format!("/api/me/scheduled/{}", entry["id"].as_str().unwrap());
    let res = w.ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);

    let failed = uploaded(&mut w.ada, &w.channel).await;
    schedule_file(&mut w.ada, &w.channel, &failed).await;
    due_since(&w.state, TimeDelta::days(2)).await;
    send_due(&w.state).await.unwrap();
    assert_eq!(listed(&mut w.ada).await.len(), 1);
    for (days, left) in [(29, 1), (31, 0)] {
        sqlx::query("UPDATE scheduled_messages SET failed_at = now() - make_interval(days => $1)")
            .bind(days)
            .execute(&w.state.db)
            .await
            .unwrap();
        send_due(&w.state).await.unwrap();
        assert_eq!(listed(&mut w.ada).await.len(), left, "{days} days");
    }

    cleanup::delete_pending(&w.state, 32).await.unwrap();
    for id in [deleted, failed] {
        assert!(w.state.store.head(&format!("att/{id}")).await.is_err());
    }
}

/// Every device of the account hears of a change, also one the worker made.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_accounts_sockets_hear_of_changes(pool: PgPool) {
    use common::ws::{connect, registered, until};
    let state = quiet(common::ws_state(pool));
    let addr = common::serve_ws_state(state.clone()).await;
    let mut w = world(state).await;
    let mut socket = connect(addr, &w.ada).await;
    registered(&mut socket).await;
    schedule(&mut w.ada, &w.channel, "Bald").await;
    until(&mut socket, |f| f["op"] == "sc").await;
    run_due(&w.state).await;
    until(&mut socket, |f| f["op"] == "sc").await;
}

/// GEL-309: it waits with its length and waveform, takes no text while it
/// does, and goes out as the voice message it is.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_message_can_wait_and_still_takes_no_text(pool: PgPool) {
    let mut w = world(common::state(pool)).await;
    let voice = json!({"duration_ms": 42_000, "waveform": STANDARD.encode([128u8; 100])});
    let ogg = b"OggS\0\x02 and the rest of a recording".to_vec();
    let res = w
        .ada
        .send(
            Method::POST,
            &format!("/api/channels/{}/attachments", w.channel),
            Some(
                json!({"filename": "Sprachnachricht.ogg", "content_type": "audio/ogg",
                        "size": ogg.len(), "voice": voice}),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let file = res.body["id"].as_str().unwrap().to_owned();
    w.ada
        .store
        .put(&format!("att/{file}"), "audio/ogg", ogg)
        .await
        .unwrap();
    let with_text = json!({"channel_id": w.channel, "content": "Hör mal",
                           "attachment_ids": [file], "send_at": in_an_hour()});
    let refused = post(&mut w.ada, with_text).await;
    assert_eq!(refused.body["fields"]["attachment_ids"], "exclusive");

    let entry = schedule_file(&mut w.ada, &w.channel, &file).await;
    assert_eq!(entry["attachments"][0]["voice"], voice);
    let path = format!("/api/me/scheduled/{}", entry["id"].as_str().unwrap());
    let edit = json!({"content": "Hör mal"});
    let refused = w.ada.send(Method::PATCH, &path, Some(edit)).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused.body["fields"]["attachment_ids"], "exclusive");

    run_due(&w.state).await;
    let sent = history(&mut w.bob, &w.channel).await;
    assert_eq!(sent[0]["content"], "");
    assert_eq!(sent[0]["attachments"][0]["voice"], voice);
}
