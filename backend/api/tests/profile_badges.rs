//! The operator badge of a profile card (GEL-106): who shows it, and to
//! whom. The clients work out the other badges from what a profile already
//! carries.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws;

const PREFERENCES: &str = "/api/operator/preferences";

fn with_operators(mut state: AppState, emails: &[&str]) -> AppState {
    state.operators = Arc::new(emails.iter().map(|&e| e.to_owned()).collect::<HashSet<_>>());
    state
}

/// Ada, an operator, and Bob, both in Ada's server.
async fn ada_and_bob(state: &AppState) -> (Client, Client, String) {
    let mut ada = Client::from_state(state.clone());
    let mut bob = Client::from_state(state.clone());
    for (client, name) in [(&mut ada, "Ada"), (&mut bob, "Bob")] {
        client.bootstrap().await;
        let email = format!("{}@example.com", name.to_lowercase());
        let res = client.register(&email, "test-pass-123", name).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let server = sent(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({ "name": "Club" }),
    )
    .await;
    let server = server["id"].as_str().unwrap().to_owned();
    let invites = format!("/api/servers/{server}/invites");
    let invite = sent(&mut ada, Method::POST, &invites, json!({})).await;
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
    sent(&mut bob, Method::POST, &join, json!({})).await;
    (ada, bob, server)
}

async fn sent(client: &mut Client, method: Method, path: &str, body: Value) -> Value {
    let res = client.send(method, path, Some(body)).await;
    assert!(res.status.is_success(), "{path}: {}", res.body);
    res.body
}

async fn badge(client: &mut Client, user: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/users/{user}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["operator"].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_operator_shows_the_badge_only_once_they_choose_to(pool: PgPool) {
    let state = with_operators(common::state(pool), &["ada@example.com"]);
    let (mut ada, mut bob, _) = ada_and_bob(&state).await;
    let ada_id = ada.user_id().to_owned();
    assert_eq!(badge(&mut bob, &ada_id).await, false);
    assert_eq!(badge(&mut ada, &ada_id).await, false);

    let on = json!({ "profile_badge": true });
    let saved = sent(&mut ada, Method::PATCH, PREFERENCES, on.clone()).await;
    assert_eq!(saved, json!({ "report_mail": true, "profile_badge": true }));
    assert_eq!(badge(&mut bob, &ada_id).await, true);
    assert_eq!(badge(&mut ada, &ada_id).await, true);
    let overview = ada.send(Method::GET, "/api/operator", None).await;
    assert_eq!(overview.body["profile_badge"], true, "{}", overview.body);

    // Each switch leaves the other as it is.
    let off = json!({ "report_mail": false });
    let saved = sent(&mut ada, Method::PATCH, PREFERENCES, off).await;
    assert_eq!(
        saved,
        json!({ "report_mail": false, "profile_badge": true })
    );
    let saved = sent(
        &mut ada,
        Method::PATCH,
        PREFERENCES,
        json!({ "profile_badge": false }),
    )
    .await;
    assert_eq!(
        saved,
        json!({ "report_mail": false, "profile_badge": false })
    );
    assert_eq!(badge(&mut bob, &ada_id).await, false);

    for wrong in [json!("yes"), Value::Null] {
        let body = json!({ "report_mail": true, "profile_badge": wrong });
        let res = ada.send(Method::PATCH, PREFERENCES, Some(body)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({ "profile_badge": "invalid" }));
    }
    let overview = ada.send(Method::GET, "/api/operator", None).await;
    assert_eq!(overview.body["report_mail"], false, "{}", overview.body);

    let res = bob.send(Method::PATCH, PREFERENCES, Some(on)).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_badge_goes_with_the_operators_right_and_the_account(pool: PgPool) {
    let state = with_operators(common::state(pool), &["ada@example.com"]);
    let (mut ada, bob, _) = ada_and_bob(&state).await;
    let ada_id = ada.user_id().to_owned();
    let on = json!({ "profile_badge": true });
    sent(&mut ada, Method::PATCH, PREFERENCES, on).await;

    let seen_with = |state: AppState| {
        let mut viewer = Client::from_state(state);
        viewer.jar = bob.jar.clone();
        viewer.csrf = bob.csrf.clone();
        let ada_id = ada_id.clone();
        async move { badge(&mut viewer, &ada_id).await }
    };
    assert_eq!(seen_with(state.clone()).await, true);
    let nobody = with_operators(state.clone(), &[]);
    assert_eq!(seen_with(nobody).await, false);
    let others = with_operators(state.clone(), &["cara@example.com"]);
    assert_eq!(seen_with(others).await, false);
    // With account mail on, an address counts once it is confirmed.
    let mut mailing = state.clone();
    mailing.mail = Some(Mailer::memory(
        &url::Url::parse("https://chat.example.org/").unwrap(),
    ));
    assert_eq!(seen_with(mailing.clone()).await, false);
    sqlx::query("UPDATE users SET email_verified_at = now()")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(seen_with(mailing).await, true);

    for column in ["deactivated_at", "disabled_at"] {
        for (value, shown) in [("now()", false), ("NULL", true)] {
            let set = format!("UPDATE users SET {column} = {value} WHERE id = $1::uuid");
            sqlx::query(sqlx::AssertSqlSafe(set))
                .bind(&ada_id)
                .execute(&state.db)
                .await
                .unwrap();
            assert_eq!(seen_with(state.clone()).await, shown, "{column} = {value}");
        }
    }
}

/// A reduced card (GEL-102, GEL-316) keeps the badge back, and no list
/// carries it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_a_whole_profile_carries_the_badge(pool: PgPool) {
    let state = with_operators(common::state(pool), &["ada@example.com"]);
    let (mut ada, mut bob, server) = ada_and_bob(&state).await;
    let (ada_id, bob_id) = (ada.user_id().to_owned(), bob.user_id().to_owned());
    let on = json!({ "profile_badge": true });
    sent(&mut ada, Method::PATCH, PREFERENCES, on).await;

    let res = bob
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    for member in res.body["members"].as_array().unwrap() {
        assert!(member.get("operator").is_none(), "{member}");
    }

    let limited = json!({ "card_friends_only": true });
    sent(&mut ada, Method::PUT, "/api/privacy", limited).await;
    assert_eq!(badge(&mut bob, &ada_id).await, false);
    assert_eq!(badge(&mut ada, &ada_id).await, true);
    bob.befriend(&ada_id).await;
    assert_eq!(badge(&mut bob, &ada_id).await, true);

    let block = format!("/api/users/me/blocks/{bob_id}");
    let res = ada.send(Method::PUT, &block, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(badge(&mut bob, &ada_id).await, false);
}

/// Open profiles are read again on the member event and `pf`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn switching_the_badge_announces_the_profile(pool: PgPool) {
    let state = with_operators(common::ws_state(pool), &["ada@example.com"]);
    let addr = common::serve_ws_state(state.clone()).await;
    let (mut ada, bob, server) = ada_and_bob(&state).await;
    let ada_id = ada.user_id().to_owned();
    let mut bob_ws = ws::connect(addr, &bob).await;
    ws::send(&mut bob_ws, json!({ "op": "s", "s": server })).await;
    ws::until(&mut bob_ws, |f| f["op"] == "ok").await;
    let mut ada_ws = ws::connect(addr, &ada).await;

    let on = json!({ "profile_badge": true });
    sent(&mut ada, Method::PATCH, PREFERENCES, on).await;
    ws::until(&mut bob_ws, |f| {
        f["d"]["k"] == "m" && f["d"]["profile"]["user_id"] == ada_id.as_str()
    })
    .await;
    ws::until(&mut ada_ws, |f| {
        f["op"] == "pf" && f["p"]["user_id"] == ada_id.as_str()
    })
    .await;
}
