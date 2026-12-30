//! Official operator messages (GEL-191): operators write to one account,
//! which reads them in a conversation of their own, hears of them on its
//! sockets, and finds measures there when the operator asked for it.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::config::OperatorContact;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, connect};

const PASSWORD: &str = "correct horse";
const LENA: &str = "lena@example.test";
const TOM: &str = "tom@example.test";

fn with_operator(mut state: AppState) -> AppState {
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state.public_url = Some("https://chat.example.org".parse().unwrap());
    state.operator_contact = Some(OperatorContact::Mail("abuse@example.org".to_owned()));
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

async fn write(op: &mut Client, to: &str, content: Value) -> common::Response {
    op.send(
        Method::POST,
        &format!("/api/operator/accounts/{to}/messages"),
        Some(json!({ "content": content })),
    )
    .await
}

async fn inbox(client: &mut Client) -> Value {
    let res = client
        .send(Method::GET, "/api/me/operator-messages", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn sent(op: &mut Client, to: &str) -> Value {
    let res = op
        .send(
            Method::GET,
            &format!("/api/operator/accounts/{to}/messages"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// `messages_sent` of `email`'s row in the operators' list of accounts.
async fn messages_sent(op: &mut Client, email: &str) -> Value {
    let res = op
        .send(
            Method::GET,
            &format!("/api/operator/accounts?q={email}"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["accounts"][0]["messages_sent"].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_operators_write_and_read_what_was_sent(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut tom = registered(&state, TOM, "Tom").await;
    let ana = registered(&state, "ana@example.test", "Ana").await;
    let mut anonymous = Client::from_state(state.clone());
    anonymous.bootstrap().await;

    let res = write(&mut anonymous, ana.user_id(), json!("Hallo")).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = write(&mut tom, ana.user_id(), json!("Hallo")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let path = format!("/api/operator/accounts/{}/messages", ana.user_id());
    let res = tom.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = anonymous
        .send(Method::GET, "/api/me/operator-messages", None)
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM operator_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_message_is_checked_before_it_is_stored(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let tom = registered(&state, TOM, "Tom").await;

    for (content, code) in [
        (json!("   "), "required"),
        (Value::Null, "required"),
        (json!("x".repeat(2001)), "too_long"),
        (json!("a\u{0}b"), "invalid"),
    ] {
        let res = write(&mut lena, tom.user_id(), content.clone()).await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{content}: {}",
            res.body
        );
        assert_eq!(res.body["fields"], json!({ "content": code }), "{content}");
    }
    let res = write(&mut lena, &uuid::Uuid::new_v4().to_string(), json!("Hallo")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    // Nothing refused was stored or audited.
    assert_eq!(sent(&mut lena, tom.user_id()).await["messages"], json!([]));
    let audited: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM operator_audit WHERE action = 'accounts.message'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audited, 0);

    // 2000 characters, not bytes, are fine.
    let long = "ä".repeat(2000);
    let res = write(&mut lena, tom.user_id(), json!(long)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_recipient_reads_the_message_until_it_is_read(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let mut ana = registered(&state, "ana@example.test", "Ana").await;

    let res = write(
        &mut lena,
        tom.user_id(),
        json!("  **Wartung** heute\nab 22 Uhr "),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let message = res.body;
    assert_eq!(message["content"], "**Wartung** heute\nab 22 Uhr");
    assert_eq!(message["sent_by"], LENA);
    assert!(message["created_at"].is_string(), "{message}");

    let read = inbox(&mut tom).await;
    assert_eq!(
        read,
        json!({
            "instance": "chat.example.org",
            "contact": "mailto:abuse@example.org",
            "unread": 1,
            "messages": [{
                "id": message["id"],
                "content": "**Wartung** heute\nab 22 Uhr",
                "created_at": message["created_at"],
                "read": false,
            }],
        })
    );
    // Not who sent it.
    assert!(!read.to_string().contains(LENA), "{read}");
    let others = inbox(&mut ana).await;
    assert_eq!(others["unread"], 0);
    assert_eq!(others["messages"], json!([]));

    let res = write(&mut lena, tom.user_id(), json!("Zweite")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let second = res.body;
    let read = inbox(&mut tom).await;
    assert_eq!(read["unread"], 2);
    let order: Vec<&Value> = read["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| &m["id"])
        .collect();
    assert_eq!(order, vec![&message["id"], &second["id"]]);

    let res = tom
        .send(Method::PUT, "/api/me/operator-messages/read", None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let read = inbox(&mut tom).await;
    assert_eq!(read["unread"], 0);
    assert!(
        read["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["read"] == true),
        "{read}"
    );

    // The operators see what they sent, newest first, and how many.
    let list = sent(&mut lena, tom.user_id()).await;
    assert_eq!(list["messages"][0]["id"], second["id"]);
    assert_eq!(list["messages"][1], message);
    assert_eq!(messages_sent(&mut lena, TOM).await, 2);
    assert_eq!(messages_sent(&mut lena, "ana@example.test").await, 0);

    let audit: Vec<(String, Value)> = sqlx::query_as(
        "SELECT action, detail FROM operator_audit \
         WHERE action LIKE 'accounts.message%' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        vec![
            (
                "accounts.message".to_owned(),
                json!({ "message_id": message["id"] })
            ),
            (
                "accounts.message".to_owned(),
                json!({ "message_id": second["id"] })
            ),
            ("accounts.messages".to_owned(), json!({})),
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_recipients_sockets_hear_of_new_and_read_messages(pool: PgPool) {
    let state = with_operator(common::ws_state(pool));
    let addr = common::serve_ws_state(state.clone()).await;
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let ana = registered(&state, "ana@example.test", "Ana").await;
    let mut tom_ws = connect(addr, &tom).await;
    let mut ana_ws = connect(addr, &ana).await;
    ws::registered(&mut tom_ws).await;
    ws::registered(&mut ana_ws).await;

    let res = write(&mut lena, tom.user_id(), json!("Hallo Tom")).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let frame = ws::until(&mut tom_ws, |f| f["op"] == "om").await;
    assert_eq!(
        frame,
        json!({
            "op": "om",
            "m": {
                "id": res.body["id"],
                "content": "Hallo Tom",
                "created_at": res.body["created_at"],
            },
        })
    );

    let res = tom
        .send(Method::PUT, "/api/me/operator-messages/read", None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let frame = ws::until(&mut tom_ws, |f| f["op"] == "om").await;
    assert_eq!(frame, json!({ "op": "om" }));

    // Ana heard of neither.
    let leaked = ws::within(&mut ana_ws, std::time::Duration::from_millis(300), |f| {
        f["op"] == "om"
    })
    .await;
    assert_eq!(leaked, None);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_measure_posts_its_notice_when_asked_to(pool: PgPool) {
    let state = with_operator(common::ws_state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let ben = registered(&state, "ben@example.test", "Ben").await;
    let res = tom
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Keller" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body["id"].as_str().unwrap().to_owned();

    // Without "message" the measure posts nothing.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/servers/{server}/delist"),
            Some(json!({ "reason": "Spam im Verzeichnis" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(inbox(&mut tom).await["messages"], json!([]));

    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/servers/{server}/block"),
            Some(json!({
                "reason": "Spam im Verzeichnis",
                "until": "2099-01-31T23:00:00Z",
                "message": true,
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let read = inbox(&mut tom).await;
    assert_eq!(read["unread"], 1, "{read}");
    let text = read["messages"][0]["content"].as_str().unwrap();
    assert!(
        text.starts_with(
            "Die Betreiber von chat.example.org haben deinen Server „Keller“ gesperrt."
        ),
        "{text}"
    );
    assert!(
        text.ends_with(
            "Grund: Spam im Verzeichnis\nEndet am: 31.01.2099, 23:00 UTC\n\n\
             Wende dich an den Betreiber: abuse@example.org"
        ),
        "{text}"
    );
    // Blocking again changes nothing and posts nothing.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/servers/{server}/block"),
            Some(json!({ "reason": "Noch einmal", "message": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(inbox(&mut tom).await["unread"], 1);

    // A disabled account finds its notice once it is enabled.
    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/accounts/{}/disable", ben.user_id()),
            Some(json!({ "reason": "Belästigung", "message": true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["messages_sent"], 1);
    let list = sent(&mut lena, ben.user_id()).await;
    assert_eq!(list["messages"][0]["sent_by"], LENA);
    let text = list["messages"][0]["content"].as_str().unwrap();
    assert!(text.contains("Grund: Belästigung"), "{text}");

    let res = lena
        .send(
            Method::POST,
            &format!("/api/operator/servers/{server}/delist"),
            Some(json!({ "reason": "x", "message": "yes" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "message": "invalid" }));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_can_take_the_operators_name(pool: PgPool) {
    let state = common::state(pool);
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(TOM, PASSWORD, "chat.example.org (Operator)")
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "name": "reserved" }));

    let mut tom = registered(&state, TOM, "Tom").await;
    let res = tom
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "name": "Tom (operator)" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "name": "reserved" }));
}
