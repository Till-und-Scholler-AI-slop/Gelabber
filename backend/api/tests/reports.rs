//! Reporting a message or a person to the operator (GEL-131): who may, what
//! the report keeps, and how the operator sees it.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const LENA: &str = "lena@example.test";

fn operator_state(pool: PgPool) -> AppState {
    let mut state = common::state(pool);
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, "correct horse", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// A server of `owner`: its id, text channel (id, name) and an invite code.
struct Server {
    id: String,
    text: String,
    text_name: String,
    code: String,
}

async fn server_of(owner: &mut Client, name: &str) -> Server {
    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let text = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()
        .clone();
    let id = res.body["id"].as_str().unwrap().to_owned();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    Server {
        id,
        text: text["id"].as_str().unwrap().to_owned(),
        text_name: text["name"].as_str().unwrap().to_owned(),
        code: invite.body["code"].as_str().unwrap().to_owned(),
    }
}

async fn join(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Posts `content` and returns the created message.
async fn post(client: &mut Client, channel: &str, content: &str) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": content })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn report(client: &mut Client, path: &str, body: Value) -> common::Response {
    client.send(Method::POST, path, Some(body)).await
}

async fn snapshot(pool: &PgPool, id: &str) -> Value {
    sqlx::query_scalar("SELECT snapshot FROM reports WHERE id = $1")
        .bind(Uuid::parse_str(id).unwrap())
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The open reports the operator sees, by id.
async fn listed(op: &mut Client, id: &str) -> Value {
    let res = op.send(Method::GET, "/api/operator/reports", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["reports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("{id} not listed: {}", res.body))
        .clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_report_keeps_the_message_through_edit_and_deletion(pool: PgPool) {
    let state = operator_state(pool.clone());
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let abend = server_of(&mut tom, "Abend").await;
    join(&mut ben, &abend.code).await;
    // Mentions are kept as names: the operator may know neither id.
    let text = format!("Kauft billig bei mir, <@{}>", ben.user_id());
    let message = post(&mut tom, &abend.text, &text).await;
    let id = message["id"].as_str().unwrap().to_owned();
    sqlx::query(
        "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
             filename, content_type, size_bytes) \
         VALUES ($1, $2, $3, $4, 'angebot.png', 'image/png', 10)",
    )
    .bind(Uuid::parse_str(&id).unwrap())
    .bind(Uuid::parse_str(&abend.text).unwrap())
    .bind(Uuid::parse_str(tom.user_id()).unwrap())
    .bind(format!("att/{}", Uuid::new_v4()))
    .execute(&pool)
    .await
    .unwrap();
    let path = format!("/api/messages/{id}/reports");

    let res = report(&mut ben, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let report_id = res.body["id"].as_str().unwrap().to_owned();
    let filed = res.body.clone();
    let expected = json!({
        "message_id": id,
        "author": { "id": tom.user_id(), "name": "Tom", "avatar_url": null },
        "content": "Kauft billig bei mir, @Ben",
        "attachments": ["angebot.png"],
        "created_at": message["created_at"],
        "edited_at": null,
        "server": { "id": abend.id, "name": "Abend" },
        "channel": { "id": abend.text, "name": abend.text_name },
    });
    assert_eq!(snapshot(&pool, &report_id).await, expected);

    // Again while open: the same report.
    let res = report(&mut ben, &path, json!({ "reason": "harassment" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, filed);
    // Someone who cannot read it, or no such message: 404.
    let res = report(&mut kai, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let unknown = format!("/api/messages/{}/reports", Uuid::new_v4());
    let res = report(&mut ben, &unknown, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    // Nobody reports their own message.
    let res = report(&mut tom, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["target"], "self");

    // An edit and the deletion leave the snapshot as it was.
    let res = tom
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({ "content": "Nichts zu sehen" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = tom
        .send(Method::DELETE, &format!("/api/messages/{id}"), None)
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    assert_eq!(snapshot(&pool, &report_id).await, expected);

    let row = listed(&mut lena, &report_id).await;
    assert_eq!(row["kind"], "message");
    assert_eq!(row["target_id"], id.as_str());
    assert_eq!(row["server"], Value::Null);
    assert_eq!(row["snapshot"], expected);
    assert_eq!(
        row["reporter"],
        json!({ "id": ben.user_id(), "name": "Ben" })
    );

    // Deleting the server keeps the evidence; its server reports go along.
    let res = report(
        &mut ben,
        &format!("/api/servers/{}/reports", abend.id),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = tom
        .send(Method::DELETE, &format!("/api/servers/{}", abend.id), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let kinds: Vec<String> = sqlx::query_scalar("SELECT target_kind FROM reports")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(kinds, ["message"]);

    // Resolving names the report, no server.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/reports/{report_id}/resolve"),
            Some(json!({ "status": "dismissed" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["kind"], "message");
    assert_eq!(res.body["snapshot"], expected);
    let audit: (Option<Uuid>, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT target_report, target_server, target_user FROM operator_audit \
         WHERE action = 'reports.resolve'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        (Some(Uuid::parse_str(&report_id).unwrap()), None, None)
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_dm_message_report_has_no_server(pool: PgPool) {
    let state = operator_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut bob = registered(&state, "bob@example.test", "Bob").await;
    ada.befriend(bob.user_id()).await;
    let res = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let dm = res.body["id"].as_str().unwrap().to_owned();
    let message = post(&mut bob, &dm, "Na du").await;
    let id = message["id"].as_str().unwrap();

    let res = report(
        &mut ada,
        &format!("/api/messages/{id}/reports"),
        json!({ "reason": "harassment", "details": "  immer wieder  " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let report_id = res.body["id"].as_str().unwrap();
    assert_eq!(
        snapshot(&pool, report_id).await,
        json!({
            "message_id": id,
            "author": { "id": bob.user_id(), "name": "Bob", "avatar_url": null },
            "content": "Na du",
            "attachments": [],
            "created_at": message["created_at"],
            "edited_at": null,
            "server": null,
            "channel": { "id": dm, "name": null },
        })
    );
    let details: String = sqlx::query_scalar("SELECT details FROM reports WHERE id = $1")
        .bind(Uuid::parse_str(report_id).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(details, "immer wieder");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn people_who_see_a_profile_report_the_person(pool: PgPool) {
    let state = operator_state(pool.clone());
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let abend = server_of(&mut tom, "Abend").await;
    join(&mut ben, &abend.code).await;
    let res = tom
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({
                "bio": "Kauft Konten", "pronouns": "er", "status_text": "online",
                "status_emoji": "💰",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let path = format!("/api/users/{}/reports", tom.user_id());

    // Ben shares a server with Tom.
    let res = report(&mut ben, &path, json!({ "reason": "illegal" })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let report_id = res.body["id"].as_str().unwrap().to_owned();
    let expected = json!({
        "id": tom.user_id(), "name": "Tom", "avatar_url": null,
        "bio": "Kauft Konten", "pronouns": "er", "status_text": "online",
        "status_emoji": "💰",
    });
    assert_eq!(snapshot(&pool, &report_id).await, expected);
    let res = report(&mut ben, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], report_id.as_str());

    // Kai sees no card of Tom's; nobody reports an unknown account.
    let res = report(&mut kai, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let unknown = format!("/api/users/{}/reports", Uuid::new_v4());
    let res = report(&mut ben, &unknown, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    // Nor themselves.
    let res = report(&mut tom, &path, json!({ "reason": "spam" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["target"], "self");
    // The reason is checked like the server report's.
    let ben_path = format!("/api/users/{}/reports", ben.user_id());
    let res = report(&mut tom, &ben_path, json!({ "reason": "other" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["details"], "required");

    // A later profile edit leaves the snapshot alone.
    let res = tom
        .send(Method::PATCH, "/api/me", Some(json!({ "bio": "" })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = lena.send(Method::GET, "/api/operator", None).await;
    assert_eq!(res.body["open_reports"], 1);
    let row = listed(&mut lena, &report_id).await;
    assert_eq!(row["kind"], "account");
    assert_eq!(row["target_id"], tom.user_id());
    assert_eq!(row["server"], Value::Null);
    assert_eq!(row["snapshot"], expected);

    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/reports/{report_id}/resolve"),
            Some(json!({ "status": "actioned" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["status"], "actioned");
    let audit: (Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT target_server, target_user FROM operator_audit \
         WHERE action = 'reports.resolve'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit, (None, Some(Uuid::parse_str(tom.user_id()).unwrap())));
}

/// GEL-94: a report from a server's card also keeps what the person showed
/// there, as the reporter read it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_report_from_a_server_keeps_the_server_profile(pool: PgPool) {
    let state = operator_state(pool.clone());
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let mut kai = registered(&state, "kai@example.test", "Kai").await;
    let abend = server_of(&mut tom, "Abend").await;
    let still = server_of(&mut tom, "Still").await;
    for client in [&mut ben, &mut kai] {
        join(client, &abend.code).await;
        join(client, &still.code).await;
    }
    let own = format!("/api/servers/{}/members/me", abend.id);
    let res = tom
        .send(
            Method::PATCH,
            &own,
            Some(json!({ "nickname": "Dealer", "bio": "Kauft Konten" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let shown = res.body;
    let path = format!("/api/users/{}/reports", tom.user_id());

    let body = json!({ "reason": "spam", "server_id": abend.id });
    let res = report(&mut ben, &path, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let kept = snapshot(&pool, res.body["id"].as_str().unwrap()).await;
    let mut expected = shown;
    expected["server"] = json!({ "id": abend.id, "name": "Abend" });
    assert_eq!(kept["server_profile"], expected);
    assert_eq!(kept["bio"], Value::Null);

    // Nothing set in the server the report comes from: nothing to keep.
    let body = json!({ "reason": "spam", "server_id": still.id });
    let res = report(&mut kai, &path, body).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let kept = snapshot(&pool, res.body["id"].as_str().unwrap()).await;
    assert!(kept.get("server_profile").is_none(), "{kept}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_kind_counts_against_the_report_limit(pool: PgPool) {
    let state = operator_state(pool);
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let abend = server_of(&mut tom, "Abend").await;
    join(&mut ben, &abend.code).await;
    let message = post(&mut tom, &abend.text, "Hallo").await;
    let paths = [
        format!("/api/servers/{}/reports", abend.id),
        format!("/api/messages/{}/reports", message["id"].as_str().unwrap()),
        format!("/api/users/{}/reports", tom.user_id()),
    ];
    for n in 0..10 {
        let res = report(&mut ben, &paths[n % 3], json!({ "reason": "spam" })).await;
        assert!(res.status.is_success(), "{n}: {}", res.body);
    }
    for path in &paths {
        let res = report(&mut ben, path, json!({ "reason": "spam" })).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{path}");
    }
}

/// The frames `client`'s socket got before the `ns` it asks for now, which
/// reaches the account after anything published to it earlier.
async fn heard_before_now(client: &mut Client, ws: &mut common::ws::Ws) -> Vec<Value> {
    let res = client
        .send(
            Method::PUT,
            "/api/notification-privacy",
            Some(json!({ "hide_content": false })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    common::ws::until_skipping(ws, |f| f["op"] == "ns").await.1
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reporters_hear_that_the_operator_handled_their_report(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let abend = server_of(&mut tom, "Abend").await;
    join(&mut ben, &abend.code).await;
    let message = post(&mut tom, &abend.text, "Kauft bei mir").await;
    let id = message["id"].as_str().unwrap();
    // From here on account mail is on; every address is confirmed.
    sqlx::query("UPDATE users SET email_verified_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    let mailer =
        gelabber_api::mail::Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    for client in [&mut lena, &mut tom, &mut ben] {
        client.app = gelabber_api::app(state.clone());
    }
    let addr = common::serve_ws_state(state.clone()).await;
    let mut ben_ws = common::ws::connect(addr, &ben).await;
    common::ws::registered(&mut ben_ws).await;
    let mut tom_ws = common::ws::connect(addr, &tom).await;
    common::ws::registered(&mut tom_ws).await;

    let res = report(
        &mut ben,
        &format!("/api/messages/{id}/reports"),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let message_report = res.body["id"].as_str().unwrap().to_owned();
    let res = report(
        &mut ben,
        &format!("/api/servers/{}/reports", abend.id),
        json!({ "reason": "spam" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    // Closing the message report: Ben hears it, Tom, who wrote it, does not.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/reports/{message_report}/resolve"),
            Some(json!({ "status": "actioned", "note": "gelöscht" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let heard = common::ws::until(&mut ben_ws, |f| f["op"] == "rh").await;
    let about_message = heard["n"].clone();
    assert_eq!(about_message["target_kind"], "message");
    assert_eq!(about_message["target_name"], "Tom");
    // No outcome, no note.
    assert_eq!(
        about_message
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["created_at", "id", "target_kind", "target_name"]
    );

    // Delisting the server closes Ben's server report: a second notice.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/servers/{}/delist", abend.id),
            Some(json!({ "reason": "Spam" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let heard = common::ws::until(&mut ben_ws, |f| f["op"] == "rh").await;
    let about_server = heard["n"].clone();
    assert_eq!(about_server["target_kind"], "server");
    assert_eq!(about_server["target_name"], "Abend");

    let heard = heard_before_now(&mut tom, &mut tom_ws).await;
    assert!(!heard.iter().any(|f| f["op"] == "rh"), "{heard:?}");
    let res = tom.send(Method::GET, "/api/report-notices", None).await;
    assert_eq!(res.body, json!([]));
    let res = ben.send(Method::GET, "/api/report-notices", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!([about_server, about_message]));

    // Each closure mails Ben, in his language, and no other reporter. The
    // operator's mails about new reports (GEL-172, one or batched) come
    // from filing them, not from a closure; a closure's mail to her would
    // still say "bearbeitet". Tom, the owner, hears of the delisting itself
    // (GEL-176), never of the reports.
    let mut sent = common::settled_mails(&mailer).await;
    sent.retain(|mail| mail.to != "lena@example.test" || mail.subject.contains("bearbeitet"));
    let (owner, mut sent): (Vec<_>, Vec<_>) = sent
        .into_iter()
        .partition(|mail| mail.to == "tom@example.test");
    let owner: Vec<&str> = owner.iter().map(|mail| mail.subject.as_str()).collect();
    assert_eq!(owner, ["Dein Server „Abend“ ist nicht mehr im Verzeichnis"]);
    sent.sort_by(|a, b| a.body.cmp(&b.body));
    let mails: Vec<(&str, &str)> = sent
        .iter()
        .map(|mail| (mail.to.as_str(), mail.subject.as_str()))
        .collect();
    assert_eq!(
        mails,
        [
            ("ben@example.test", "Deine Meldung wurde bearbeitet"),
            ("ben@example.test", "Deine Meldung wurde bearbeitet"),
        ]
    );
    assert!(
        sent[0]
            .body
            .contains("Deine Meldung zu Abend wurde bearbeitet.")
    );
    assert!(
        sent[1]
            .body
            .contains("Deine Meldung zur Nachricht von Tom wurde bearbeitet.")
    );

    // Only Ben dismisses his notices, each once.
    let dismiss = |id: &Value| format!("/api/report-notices/{}", id.as_str().unwrap());
    let res = tom
        .send(Method::DELETE, &dismiss(&about_message["id"]), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = ben
        .send(Method::DELETE, &dismiss(&about_message["id"]), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = ben
        .send(Method::DELETE, &dismiss(&about_message["id"]), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = ben.send(Method::GET, "/api/report-notices", None).await;
    assert_eq!(res.body, json!([about_server]));
}
