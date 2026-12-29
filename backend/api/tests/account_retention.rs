//! Deleting unused accounts (GEL-183): `API_ACCOUNT_RETENTION_DAYS`, the
//! warning mails, sign-in and session use keeping an account, and the
//! deletion with its servers handed on. Time passes by writing older days
//! into `users.last_seen_on` and `retention_delete_on`.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{Days, NaiveDate};
use gelabber_api::AppState;
use gelabber_api::account::retention;
use gelabber_api::mail::Mailer;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const PASSWORD: &str = "correct horse";
const LENA: &str = "lena@example.test";
const TOM: &str = "tom@example.test";

/// The rule on at 365 days, Lena an operator, and every worker that would
/// race the test off: it runs the passes itself, and a deleted account
/// stays marked instead of being purged.
fn state(pool: PgPool, mailer: Option<Mailer>) -> AppState {
    let mut state = common::state(pool);
    state.account_retention_days = Some(365);
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state.workers.account_retention = None;
    state.workers.account_purge = None;
    state.mail = mailer;
    state
}

fn memory() -> Mailer {
    Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap())
}

/// Registers while mail is off, then confirms the address and sets English,
/// so the account signs in and reads mail the same way once mail is on.
async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut plain = state.clone();
    plain.mail = None;
    let mut client = Client::from_state(plain);
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    sqlx::query("UPDATE users SET email_verified_at = now(), locale = 'en' WHERE email = $1")
        .bind(email)
        .execute(&state.db)
        .await
        .unwrap();
    let mut moved = Client::from_state(state.clone());
    moved.jar = client.jar.clone();
    moved.csrf = client.csrf.clone();
    moved.user_id = client.user_id.clone();
    moved
}

fn id(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

async fn today(pool: &PgPool) -> NaiveDate {
    sqlx::query_scalar("SELECT current_date")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The account was last used `days` ago.
async fn unused_for(pool: &PgPool, user: Uuid, days: i32) {
    sqlx::query("UPDATE users SET last_seen_on = current_date - $2 WHERE id = $1")
        .bind(user)
        .bind(days)
        .execute(pool)
        .await
        .unwrap();
}

/// The date the account is to be deleted on, and the mails sent for it.
async fn schedule(pool: &PgPool, user: Uuid) -> (Option<NaiveDate>, i16) {
    sqlx::query_as("SELECT retention_delete_on, retention_mails FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// As if the date set for the account were `days` from today.
async fn due_in(pool: &PgPool, user: Uuid, days: i32) {
    sqlx::query("UPDATE users SET retention_delete_on = current_date + $2 WHERE id = $1")
        .bind(user)
        .bind(days)
        .execute(pool)
        .await
        .unwrap();
}

async fn deleted(pool: &PgPool, user: Uuid) -> bool {
    sqlx::query_scalar("SELECT deleted_at IS NOT NULL FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn pass(state: &AppState) {
    retention::pass(state).await.unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn with_the_rule_off_nothing_happens(pool: PgPool) {
    let mailer = memory();
    let mut state = state(pool.clone(), Some(mailer.clone()));
    state.account_retention_days = None;
    let tom = id(&registered(&state, TOM, "Tom").await);
    unused_for(&pool, tom, 800).await;
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    assert!(!deleted(&pool, tom).await);
    assert!(mailer.outbox().is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unused_account_is_warned_once_and_reminded_once(pool: PgPool) {
    let mailer = memory();
    let state = state(pool.clone(), Some(mailer.clone()));
    let tom = id(&registered(&state, TOM, "Tom").await);
    let today = today(&pool).await;

    // 334 days: not yet; 340 days: 25 left, but the date is 30 days away.
    unused_for(&pool, tom, 334).await;
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    unused_for(&pool, tom, 340).await;
    pass(&state).await;
    pass(&state).await;
    let delete_on = today + Days::new(30);
    assert_eq!(schedule(&pool, tom).await, (Some(delete_on), 1));
    let sent = mailer.outbox();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].to, TOM);
    let date = delete_on.format("%d/%m/%Y").to_string();
    assert_eq!(
        sent[0].subject,
        format!("Your Gelabber account will be deleted on {date}")
    );
    assert!(
        sent[0].body.contains(&format!(
            "Your account will be deleted on {date}. Sign in to keep it.\n\nhttps://chat.example.org/login\n"
        )),
        "{}",
        sent[0].body
    );

    // A week before the date, the reminder, once. Time passes for both
    // days: the date stays the end of the period.
    unused_for(&pool, tom, 357).await;
    due_in(&pool, tom, 8).await;
    pass(&state).await;
    assert_eq!(mailer.outbox().len(), 1);
    unused_for(&pool, tom, 358).await;
    due_in(&pool, tom, 7).await;
    pass(&state).await;
    pass(&state).await;
    let delete_on = today + Days::new(7);
    assert_eq!(schedule(&pool, tom).await, (Some(delete_on), 2));
    let sent = mailer.outbox();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[1].body.contains(&format!(
        "Your account will be deleted on {}.",
        delete_on.format("%d/%m/%Y")
    )));
    assert!(!deleted(&pool, tom).await);

    // On the date, after the whole period, it goes.
    unused_for(&pool, tom, 365).await;
    due_in(&pool, tom, 0).await;
    pass(&state).await;
    assert!(deleted(&pool, tom).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_is_not_deleted_before_both_mails_went_out(pool: PgPool) {
    let mailer = memory();
    let state = state(pool.clone(), Some(mailer.clone()));
    let tom = id(&registered(&state, TOM, "Tom").await);
    let today = today(&pool).await;

    // Its date has come, but the reminder never went out: it goes out now,
    // a week ahead of a date moved to make room for it.
    unused_for(&pool, tom, 400).await;
    sqlx::query(
        "UPDATE users SET retention_delete_on = current_date, retention_mails = 1 WHERE id = $1",
    )
    .bind(tom)
    .execute(&pool)
    .await
    .unwrap();
    pass(&state).await;
    assert!(!deleted(&pool, tom).await);
    assert_eq!(schedule(&pool, tom).await, (Some(today + Days::new(7)), 2));
    assert_eq!(mailer.outbox().len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_mail_the_relay_refused_is_sent_on_a_later_pass(pool: PgPool) {
    let refusing = Mailer::refusing(&url::Url::parse("https://chat.example.org/").unwrap());
    let state = state(pool.clone(), Some(refusing));
    let tom = id(&registered(&state, TOM, "Tom").await);
    unused_for(&pool, tom, 340).await;
    pass(&state).await;
    let (delete_on, mails) = schedule(&pool, tom).await;
    assert!(delete_on.is_some());
    assert_eq!(mails, 0);

    let mailer = memory();
    let mut state = state;
    state.mail = Some(mailer.clone());
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await, (delete_on, 1));
    assert_eq!(mailer.outbox().len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn signing_in_keeps_the_account(pool: PgPool) {
    let mailer = memory();
    let state = state(pool.clone(), Some(mailer.clone()));
    let tom = id(&registered(&state, TOM, "Tom").await);
    unused_for(&pool, tom, 340).await;
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await.1, 1);

    let mut browser = Client::from_state(state.clone());
    browser.bootstrap().await;
    let res = browser.login(TOM, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    let seen: NaiveDate = sqlx::query_scalar("SELECT last_seen_on FROM users WHERE id = $1")
        .bind(tom)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(seen, today(&pool).await);
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    assert_eq!(mailer.outbox().len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn using_a_session_keeps_the_account(pool: PgPool) {
    let state = state(pool.clone(), Some(memory()));
    let mut tom = registered(&state, TOM, "Tom").await;
    let tom_id = id(&tom);
    unused_for(&pool, tom_id, 340).await;
    pass(&state).await;
    assert!(schedule(&pool, tom_id).await.0.is_some());

    // A session whose end is due to move: this request renews it.
    sqlx::query("UPDATE sessions SET expires_at = now() + interval '1 hour' WHERE user_id = $1")
        .bind(tom_id)
        .execute(&pool)
        .await
        .unwrap();
    let res = tom.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(schedule(&pool, tom_id).await, (None, 0));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn using_a_session_at_its_end_keeps_the_account(pool: PgPool) {
    let state = state(pool.clone(), Some(memory()));
    let mut tom = registered(&state, TOM, "Tom").await;
    let tom_id = id(&tom);
    unused_for(&pool, tom_id, 340).await;
    pass(&state).await;
    assert!(schedule(&pool, tom_id).await.0.is_some());

    // An end that cannot move, as at `API_SESSION_TTL_HOURS`: the request
    // renews nothing and still counts as a use.
    sqlx::query("UPDATE sessions SET expires_at = now() + interval '14 days' WHERE user_id = $1")
        .bind(tom_id)
        .execute(&pool)
        .await
        .unwrap();
    let res = tom.send(Method::GET, "/api/me", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(schedule(&pool, tom_id).await, (None, 0));
    let seen: NaiveDate = sqlx::query_scalar("SELECT last_seen_on FROM users WHERE id = $1")
        .bind(tom_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(seen, today(&pool).await);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn registering_a_pending_address_again_starts_afresh(pool: PgPool) {
    let state = state(pool.clone(), Some(memory()));
    let mut first = Client::from_state(state.clone());
    first.bootstrap().await;
    let res = first.register(TOM, PASSWORD, "Tom").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let tom: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind(TOM)
        .fetch_one(&pool)
        .await
        .unwrap();
    unused_for(&pool, tom, 400).await;
    pass(&state).await;
    assert!(schedule(&pool, tom).await.0.is_some());

    // Someone registers the address again: a new registration, not one
    // the next pass deletes before its link is used.
    let mut again = Client::from_state(state.clone());
    again.bootstrap().await;
    let res = again.register(TOM, PASSWORD, "Tom").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    pass(&state).await;
    assert_eq!(schedule(&pool, tom).await, (None, 0));
    assert!(!deleted(&pool, tom).await);
}

async fn server_of(owner: &mut Client, name: &str) -> (Uuid, String) {
    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let id = res.body["id"].as_str().unwrap().to_owned();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    (
        id.parse().unwrap(),
        invite.body["code"].as_str().unwrap().to_owned(),
    )
}

async fn join(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

async fn owner_of(pool: &PgPool, server: Uuid) -> Option<Uuid> {
    sqlx::query_scalar("SELECT owner_id FROM servers WHERE id = $1")
        .bind(server)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn servers_go_to_the_highest_role_then_the_longest_member(pool: PgPool) {
    let mailer = memory();
    let state = state(pool.clone(), Some(mailer.clone()));
    let mut tom = registered(&state, TOM, "Tom").await;
    let mut ben = registered(&state, "ben@example.test", "Ben").await;
    let mut pia = registered(&state, "pia@example.test", "Pia").await;
    let mut mia = registered(&state, "mia@example.test", "Mia").await;
    let (abend, code) = server_of(&mut tom, "Abend").await;
    join(&mut mia, &code).await;
    join(&mut ben, &code).await;
    join(&mut pia, &code).await;
    let (keller, code) = server_of(&mut tom, "Keller").await;
    join(&mut mia, &code).await;
    join(&mut ben, &code).await;
    let (solo, _) = server_of(&mut tom, "Solo").await;
    // In Abend Pia, who joined last, holds the higher of two roles. Mia
    // joined each server first but is disabled.
    let roles: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, 'Mods', 'blue', 0, 0), ($1, 'Stammgast', 'blue', 0, 1) RETURNING id",
    )
    .bind(abend)
    .fetch_all(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) \
         VALUES ($1, $2, $4), ($1, $3, $5), ($1, $6, $4)",
    )
    .bind(abend)
    .bind(id(&pia))
    .bind(id(&ben))
    .bind(roles[0])
    .bind(roles[1])
    .bind(id(&mia))
    .execute(&pool)
    .await
    .unwrap();
    // A role Ben picked himself does not count (GEL-163).
    sqlx::query(
        "WITH role AS (INSERT INTO server_roles \
             (server_id, name, color, permissions, position, self_assignable) \
             VALUES ($1, 'Spiele', 'blue', 0, -1, true) RETURNING id) \
         INSERT INTO server_member_roles (server_id, user_id, role_id) \
         SELECT $1, $2, id FROM role",
    )
    .bind(abend)
    .bind(id(&ben))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(id(&mia))
        .execute(&pool)
        .await
        .unwrap();

    let tom_id = id(&tom);
    unused_for(&pool, tom_id, 365).await;
    sqlx::query(
        "UPDATE users SET retention_delete_on = current_date, retention_mails = 2 WHERE id = $1",
    )
    .bind(tom_id)
    .execute(&pool)
    .await
    .unwrap();
    pass(&state).await;

    assert!(deleted(&pool, tom_id).await);
    assert_eq!(owner_of(&pool, abend).await, Some(id(&pia)));
    assert_eq!(owner_of(&pool, keller).await, Some(id(&ben)));
    assert_eq!(owner_of(&pool, solo).await, None);
    let mut to: Vec<(String, String)> = common::settled_mails(&mailer)
        .await
        .into_iter()
        .map(|mail| (mail.to, mail.subject))
        .collect();
    to.sort();
    assert_eq!(
        to,
        [
            (
                "ben@example.test".to_owned(),
                "The server \u{201c}Keller\u{201d} is now yours".to_owned()
            ),
            (
                "pia@example.test".to_owned(),
                "The server \u{201c}Abend\u{201d} is now yours".to_owned()
            ),
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn operators_exports_and_disabled_accounts_are_skipped(pool: PgPool) {
    let mailer = memory();
    let state = state(pool.clone(), Some(mailer.clone()));
    let lena = id(&registered(&state, LENA, "Lena").await);
    let tom = id(&registered(&state, TOM, "Tom").await);
    let mia = id(&registered(&state, "mia@example.test", "Mia").await);
    sqlx::query("INSERT INTO account_exports (user_id, state) VALUES ($1, 'pending')")
        .bind(tom)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(mia)
        .execute(&pool)
        .await
        .unwrap();
    // Each past its date with both mails sent.
    for user in [lena, tom, mia] {
        unused_for(&pool, user, 400).await;
        sqlx::query(
            "UPDATE users SET retention_delete_on = current_date, retention_mails = 2 \
             WHERE id = $1",
        )
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    }
    pass(&state).await;
    for user in [lena, tom, mia] {
        assert!(!deleted(&pool, user).await);
        assert_eq!(schedule(&pool, user).await, (None, 0));
    }
    pass(&state).await;
    assert!(mailer.outbox().is_empty());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_mail_betrieb_lists_the_accounts_due_and_they_go_on_the_date(pool: PgPool) {
    let state = state(pool.clone(), None);
    let mut lena = registered(&state, LENA, "Lena").await;
    let tom = id(&registered(&state, TOM, "Tom").await);
    unused_for(&pool, tom, 340).await;
    pass(&state).await;
    let delete_on = today(&pool).await + Days::new(30);
    assert_eq!(schedule(&pool, tom).await, (Some(delete_on), 0));

    let res = lena
        .send(Method::GET, "/api/operator/accounts?filter=due", None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["total"], 1, "{}", res.body);
    assert_eq!(res.body["accounts"][0]["id"], tom.to_string());
    assert_eq!(
        res.body["accounts"][0]["deletion_due_on"],
        delete_on.to_string()
    );
    let res = lena.send(Method::GET, "/api/operator/accounts", None).await;
    assert_eq!(res.body["total"], 2, "{}", res.body);
    let lena_row = res.body["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|account| account["email"] == LENA)
        .unwrap();
    assert_eq!(lena_row["deletion_due_on"], serde_json::Value::Null);

    // With the rule off, nothing is due.
    let mut off = state.clone();
    off.account_retention_days = None;
    let mut lena_off = Client::from_state(off);
    lena_off.jar = lena.jar.clone();
    lena_off.csrf = lena.csrf.clone();
    let res = lena_off
        .send(Method::GET, "/api/operator/accounts?filter=due", None)
        .await;
    assert_eq!(res.body["total"], 0, "{}", res.body);

    // A day early it stays; on the date it goes.
    due_in(&pool, tom, 1).await;
    unused_for(&pool, tom, 365).await;
    pass(&state).await;
    assert!(!deleted(&pool, tom).await);
    due_in(&pool, tom, 0).await;
    pass(&state).await;
    assert!(deleted(&pool, tom).await);
}
