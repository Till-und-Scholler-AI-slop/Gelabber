//! The operators' notice (GEL-308): operators publish and remove it,
//! everyone signed in reads it, and every socket hears of a change.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, connect};

const PASSWORD: &str = "correct horse";
const LENA: &str = "lena@example.test";

fn with_operator(mut state: AppState) -> AppState {
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn maintenance() -> Value {
    json!({
        "kind": "maintenance",
        "text_de": "Heute Abend ist Gelabber kurz weg.",
        "text_en": "Gelabber is down briefly tonight.",
        "starts_at": "2099-01-01T20:00:00Z",
        "ends_at": "2099-01-01T21:00:00Z",
    })
}

async fn current(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/notice", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// Rows of `operator_audit` as (action, detail), oldest first.
async fn audit_rows(pool: &PgPool) -> Vec<(String, Value)> {
    sqlx::query_as("SELECT action, detail FROM operator_audit ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_operators_publish_and_remove(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut anonymous = Client::from_state(state.clone());
    anonymous.bootstrap().await;
    for (method, body) in [(Method::PUT, Some(maintenance())), (Method::DELETE, None)] {
        let res = anonymous
            .send(method.clone(), "/api/operator/notice", body)
            .await;
        assert_eq!(
            res.status,
            StatusCode::UNAUTHORIZED,
            "{method}: {}",
            res.body
        );
    }
    let res = anonymous.send(Method::GET, "/api/notice", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    for (method, body) in [(Method::PUT, Some(maintenance())), (Method::DELETE, None)] {
        let res = tom.send(method.clone(), "/api/operator/notice", body).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{method}: {}", res.body);
        assert_eq!(res.body["error"], "not_found");
    }
    assert_eq!(current(&mut tom).await, json!({ "notice": null }));
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM operator_notices")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_bad_notice_is_refused_field_by_field(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut cases = Vec::new();
    let mut empty = maintenance();
    empty["text_de"] = json!("  ");
    cases.push((empty, json!({ "text_de": "required" })));
    let mut long = maintenance();
    long["text_en"] = json!("x".repeat(501));
    cases.push((long, json!({ "text_en": "too_long" })));
    let mut backwards = maintenance();
    backwards["ends_at"] = backwards["starts_at"].clone();
    cases.push((backwards, json!({ "ends_at": "invalid" })));
    let mut ended = maintenance();
    ended["starts_at"] = Value::Null;
    ended["ends_at"] = json!("2000-01-01T00:00:00Z");
    cases.push((ended, json!({ "ends_at": "invalid" })));
    let mut unknown = maintenance();
    unknown["kind"] = json!("party");
    cases.push((unknown, json!({ "kind": "invalid" })));

    for (body, fields) in cases {
        let res = lena
            .send(Method::PUT, "/api/operator/notice", Some(body.clone()))
            .await;
        assert_eq!(
            res.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{body}: {}",
            res.body
        );
        assert_eq!(res.body["error"], "validation_failed");
        assert_eq!(res.body["fields"], fields, "{body}");
    }
    // A refused notice is neither stored nor audited.
    assert_eq!(current(&mut lena).await, json!({ "notice": null }));
    assert!(audit_rows(&pool).await.is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_read_the_notice_until_it_is_replaced_or_removed(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;

    let res = lena
        .send(Method::PUT, "/api/operator/notice", Some(maintenance()))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let first = res.body;
    let keys: HashSet<&str> = first
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        HashSet::from([
            "id",
            "kind",
            "text_de",
            "text_en",
            "starts_at",
            "ends_at",
            "published_at"
        ])
    );
    assert_eq!(first["kind"], "maintenance");
    assert_eq!(first["text_de"], "Heute Abend ist Gelabber kurz weg.");
    assert_eq!(first["text_en"], "Gelabber is down briefly tonight.");
    assert_eq!(first["starts_at"], "2099-01-01T20:00:00Z");
    assert_eq!(first["ends_at"], "2099-01-01T21:00:00Z");
    assert!(first["published_at"].is_string(), "{first}");
    assert_eq!(current(&mut tom).await, json!({ "notice": first }));

    // Changing it publishes a new notice, with a new id.
    let res = lena
        .send(
            Method::PUT,
            "/api/operator/notice",
            Some(json!({
                "kind": "outage",
                "text_de": "Sprache ist gestört.",
                "text_en": "Voice is down.",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let second = res.body;
    assert_ne!(second["id"], first["id"]);
    assert_eq!(second["kind"], "outage");
    assert_eq!(second["starts_at"], Value::Null);
    assert_eq!(second["ends_at"], Value::Null);
    assert_eq!(current(&mut tom).await, json!({ "notice": second }));

    let res = lena
        .send(Method::DELETE, "/api/operator/notice", None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(current(&mut tom).await, json!({ "notice": null }));
    // Removing again changes nothing, and still answers 204.
    let res = lena
        .send(Method::DELETE, "/api/operator/notice", None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    assert_eq!(
        audit_rows(&pool).await,
        vec![
            (
                "notice.publish".to_owned(),
                json!({ "notice": first["id"], "kind": "maintenance" })
            ),
            (
                "notice.publish".to_owned(),
                json!({ "notice": second["id"], "kind": "outage" })
            ),
            (
                "notice.remove".to_owned(),
                json!({ "notice": second["id"] })
            ),
            ("notice.remove".to_owned(), json!({ "notice": null })),
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_ended_notice_is_not_shown_and_a_new_one_replaces_it(pool: PgPool) {
    let state = with_operator(common::state(pool.clone()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    // Published for an hour that is over now; nobody removed it.
    sqlx::query(
        "INSERT INTO operator_notices (kind, text_de, text_en, starts_at, ends_at) \
         VALUES ('maintenance', 'Wartung', 'Maintenance', now() - interval '2 hours', \
                 now() - interval '1 hour')",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(current(&mut tom).await, json!({ "notice": null }));

    let res = lena
        .send(Method::PUT, "/api/operator/notice", Some(maintenance()))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(current(&mut tom).await["notice"]["id"], res.body["id"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_socket_hears_that_the_notice_changed(pool: PgPool) {
    let state = with_operator(common::ws_state(pool));
    let addr = common::serve_ws_state(state.clone()).await;
    let mut lena = registered(&state, LENA, "Lena").await;
    // Two accounts that share no server, nor anything else.
    let tom = registered(&state, "tom@example.test", "Tom").await;
    let ana = registered(&state, "ana@example.test", "Ana").await;
    let mut tom_ws = connect(addr, &tom).await;
    let mut ana_ws = connect(addr, &ana).await;
    ws::registered(&mut tom_ws).await;
    ws::registered(&mut ana_ws).await;

    let res = lena
        .send(Method::PUT, "/api/operator/notice", Some(maintenance()))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for socket in [&mut tom_ws, &mut ana_ws] {
        let frame = ws::until(socket, |f| f["op"] == "nt").await;
        assert_eq!(frame, json!({ "op": "nt" }));
    }

    let res = lena
        .send(Method::DELETE, "/api/operator/notice", None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    for socket in [&mut tom_ws, &mut ana_ws] {
        ws::until(socket, |f| f["op"] == "nt").await;
    }
}
