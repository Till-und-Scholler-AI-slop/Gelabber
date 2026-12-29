//! Usernames (GEL-269): who gets one, who keeps it, how often it changes,
//! where others see it and how a friend request goes by it.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::mail::Mailer;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{Client, Response};

const PASSWORD: &str = "test-pass-123";

/// Signed in to an account whose username the server generated, as for the
/// accounts from before usernames: its owner has not picked one.
async fn unasked(pool: &PgPool, state: &AppState) -> Client {
    let client = person(state, "lena4711").await;
    sqlx::query("UPDATE users SET username_chosen = false")
        .execute(pool)
        .await
        .unwrap();
    client
}

async fn visitor(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    client
}

async fn register(client: &mut Client, email: &str, name: &str, username: &str) -> Response {
    client
        .send(
            Method::POST,
            "/api/auth/register",
            Some(json!({
                "email": email, "password": PASSWORD, "name": name, "username": username,
            })),
        )
        .await
}

/// `{username}@example.com`, signed in.
async fn person(state: &AppState, username: &str) -> Client {
    let mut client = visitor(state).await;
    let email = format!("{username}@example.com");
    let res = register(&mut client, &email, "Lena", username).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The answer "keep it" to the question about a generated username.
async fn keep(client: &mut Client) -> Value {
    let body = json!({ "username_chosen": true });
    let res = client.send(Method::PATCH, "/api/me", Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn change(client: &mut Client, username: &str) -> Response {
    client
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "username": username })),
        )
        .await
}

async fn ask(client: &mut Client, body: Value) -> Response {
    client
        .send(Method::POST, "/api/friends/requests", Some(body))
        .await
}

async fn me(client: &mut Client) -> Value {
    client.send(Method::GET, "/api/me", None).await.body
}

#[track_caller]
fn refused(res: &Response, code: &str) {
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "username": code }));
}

/// Moves what the account did with its usernames `days` into the past.
async fn days_pass(pool: &PgPool, days: i32) {
    sqlx::query(
        "UPDATE users SET username_changed_at = ARRAY( \
             SELECT at - make_interval(days => $1) FROM unnest(username_changed_at) at)",
    )
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE released_usernames SET released_at = released_at - make_interval(days => $1)",
    )
    .bind(days)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_username_belongs_to_one_account_in_any_case(pool: PgPool) {
    let state = common::state(pool);
    let mut client = visitor(&state).await;
    let res = register(&mut client, "lena@example.com", "Lena", "Lena.M").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["user"]["username"], "lena.m");
    assert_eq!(res.body["user"]["username_chosen"], true);

    let mut other = visitor(&state).await;
    let res = register(&mut other, "other@example.com", "Lena", "LENA.m").await;
    refused(&res, "taken");
    let res = register(&mut other, "other@example.com", "Lena", "lena..m").await;
    refused(&res, "invalid");
    // A known address is still named as such.
    let res = register(&mut other, "lena@example.com", "Lena", "lena2").await;
    assert_eq!(res.body["error"], "email_taken", "{}", res.body);
    let res = register(&mut other, "other@example.com", "Lena", "lena2").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_generated_username_can_be_kept(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut client = unasked(&pool, &state).await;
    assert_eq!(me(&mut client).await["username_chosen"], false);

    let user = keep(&mut client).await;
    assert_eq!(user["username"], "lena4711");
    assert_eq!(user["username_chosen"], true);
    assert_eq!(me(&mut client).await["username_chosen"], true);
}

/// The question was still open on a second device.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn keeping_takes_back_no_username_picked_elsewhere(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut client = unasked(&pool, &state).await;
    assert_eq!(change(&mut client, "lena").await.status, StatusCode::OK);
    assert_eq!(keep(&mut client).await["username"], "lena");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn two_changes_in_seven_days_after_the_first_pick(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut client = unasked(&pool, &state).await;

    // The pick in place of the generated one does not count.
    for username in ["lena", "lena_2", "lena_3"] {
        let res = change(&mut client, username).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["username"], username);
    }
    let res = client
        .send(
            Method::PATCH,
            "/api/me",
            Some(json!({ "username": "lena_4", "name": "Magdalena" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "username_change_limit");
    let wait = res.body["retry_after"].as_u64().unwrap();
    assert!((7 * 86_400 - 60..=7 * 86_400).contains(&wait), "{wait}");
    let user = me(&mut client).await;
    assert_eq!(user["username"], "lena_3");
    assert_eq!(user["name"], "Lena", "nothing of the refused patch lands");

    days_pass(&pool, 7).await;
    let res = change(&mut client, "lena_4").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_username_given_up_is_free_again_after_thirty_days(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut lena = person(&state, "lena").await;
    let mut eve = person(&state, "eve").await;
    assert_eq!(change(&mut lena, "magda").await.status, StatusCode::OK);

    refused(&change(&mut eve, "lena").await, "taken");
    let mut new = visitor(&state).await;
    let res = register(&mut new, "new@example.com", "Lena", "lena").await;
    refused(&res, "taken");
    // Its last owner may take it back, which reserves the other one.
    assert_eq!(change(&mut lena, "lena").await.status, StatusCode::OK);
    refused(&change(&mut eve, "magda").await, "taken");

    days_pass(&pool, 29).await;
    refused(&change(&mut eve, "magda").await, "taken");
    days_pass(&pool, 1).await;
    let res = change(&mut eve, "magda").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Whether a username is free must not tell which addresses have an
/// account, and a mistyped address must not block the name.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unconfirmed_registration_does_not_hold_its_username(pool: PgPool) {
    let mut state = common::state(pool.clone());
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());

    let mut client = visitor(&state).await;
    for email in ["typo@example.com", "lena@example.com"] {
        let res = register(&mut client, email, "Lena", "lena").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    let holders: Vec<(String, String, bool)> =
        sqlx::query_as("SELECT email, username, username_chosen FROM users ORDER BY created_at")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_ne!(holders[0].1, "lena");
    assert!(!holders[0].2, "asked for another one after confirming");
    assert_eq!(holders[1], ("lena@example.com".into(), "lena".into(), true));

    // Confirmed, it holds the name, and the answer is the same for a known
    // and an unknown address.
    sqlx::query(
        "UPDATE users SET email_verified_at = now(), registration_pending = false \
         WHERE email = 'lena@example.com'",
    )
    .execute(&pool)
    .await
    .unwrap();
    for email in ["lena@example.com", "someone@example.com"] {
        let res = register(&mut client, email, "Lena", "lena").await;
        refused(&res, "taken");
        let res = register(&mut client, email, "Lena", "free").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    let lena: String =
        sqlx::query_scalar("SELECT username FROM users WHERE email = 'lena@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(lena, "lena", "a confirmed account keeps its own");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_friend_request_goes_by_username(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut lena = person(&state, "lena").await;
    let mut tom = person(&state, "tom").await;

    let res = ask(&mut tom, json!({ "username": " @Lena " })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["peer"]["id"], lena.user_id());
    assert_eq!(res.body["peer"]["username"], "lena");
    let list = lena.send(Method::GET, "/api/friends", None).await;
    assert_eq!(list.body["incoming"][0]["user"]["username"], "tom");

    refused(
        &ask(&mut tom, json!({ "username": "nobody" })).await,
        "unknown",
    );
    refused(&ask(&mut tom, json!({ "username": "tom" })).await, "self");
    refused(
        &ask(&mut tom, json!({ "username": "t!m" })).await,
        "invalid",
    );
    let both = json!({ "username": "lena", "code": "K7QX-M2PD" });
    refused(&ask(&mut tom, both).await, "exclusive");

    // Someone who blocks the caller is as unknown as a name nobody has.
    let mut eve = person(&state, "eve").await;
    let path = format!("/api/users/me/blocks/{}", tom.user_id());
    let res = eve.send(Method::PUT, &path, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    refused(
        &ask(&mut tom, json!({ "username": "eve" })).await,
        "unknown",
    );
}

/// A code typed without its dash reads like a username, and goes to whom
/// the code belongs even if someone took it as their username.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_friend_code_without_its_dash_works_as_a_username(pool: PgPool) {
    let state = common::state(pool);
    let mut lena = person(&state, "lena").await;
    let res = lena.send(Method::GET, "/api/me/friend-code", None).await;
    let typed = res.body["code"].as_str().unwrap().replace('-', "");
    person(&state, &typed.to_lowercase()).await;
    let mut tom = person(&state, "tom").await;
    let res = ask(&mut tom, json!({ "username": typed })).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["peer"]["id"], lena.user_id());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn username_lookups_share_the_limit_of_friend_codes(pool: PgPool) {
    let state = common::state(pool);
    let mut tom = person(&state, "tom").await;
    for n in 0..10 {
        ask(&mut tom, json!({ "username": format!("nobody{n}") })).await;
        ask(&mut tom, json!({ "code": "ZZZZ-ZZZZ" })).await;
    }
    let res = ask(&mut tom, json!({ "username": "lena" })).await;
    assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn others_see_it_in_the_member_list_and_on_the_card(pool: PgPool) {
    let state = common::state(pool);
    let mut lena = person(&state, "lena").await;
    let mut tom = person(&state, "tom").await;
    let server = lena
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Club" })),
        )
        .await;
    let server = server.body["id"].as_str().unwrap().to_owned();
    let path = format!("/api/servers/{server}/invites");
    let invite = lena.send(Method::POST, &path, Some(json!({}))).await;
    let path = format!(
        "/api/invites/{}/join",
        invite.body["code"].as_str().unwrap()
    );
    tom.send(Method::POST, &path, None).await;

    let detail = tom
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    let names: Vec<&str> = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["username"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["lena", "tom"]);
    let path = format!("/api/users/{}", lena.user_id());
    let card = tom.send(Method::GET, &path, None).await;
    assert_eq!(card.body["username"], "lena", "{}", card.body);
    assert!(card.body.get("username_chosen").is_none(), "{}", card.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn generated_names_start_with_the_display_name(pool: PgPool) {
    for (name, base) in [
        ("Lena", "lena"),
        ("Lena Müller", "lena.mueller"),
        ("JOSÉ-María", "jose.maria"),
        ("  Groß  Straße ", "gross.strasse"),
        (".. A . B ..", "a.b"),
        ("Max 2005", "max"),
        ("李雷", "user"),
        ("🦊", "user"),
        ("abcdefghijklmnopqrstuvwxyz", "abcdefghijklmnopqrstuvwx"),
    ] {
        let got: String = sqlx::query_scalar("SELECT username_base($1)")
            .bind(name)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(got, base, "{name:?}");
    }
}
