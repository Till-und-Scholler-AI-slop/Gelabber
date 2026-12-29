//! Issue #195: address confirmation and password reset through account mail,
//! with the same answer whether or not an address has an account.

use crate::common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::mail::{Mailer, Sent};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;

const ADA: &str = "ada@example.com";
const PASSWORD: &str = "correct horse";

fn mail_state(pool: PgPool) -> (AppState, Mailer) {
    let mut state = common::state(pool);
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    (state, mailer)
}

/// Mails go out in the background; wait until `count` have been taken.
async fn outbox(mailer: &Mailer, count: usize) -> Vec<Sent> {
    for _ in 0..200 {
        let sent = mailer.outbox();
        if sent.len() >= count {
            return sent;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("expected {count} mails, got {:?}", mailer.outbox());
}

/// The token of the link in `mail` (`…#token=<64 hex>`).
fn token(mail: &Sent) -> String {
    let (_, rest) = mail.body.split_once("#token=").expect("link in mail");
    rest.chars().take(64).collect()
}

async fn client(state: &AppState) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    client
}

async fn post(client: &mut Client, path: &str, body: Value) -> common::Response {
    client.send(Method::POST, path, Some(body)).await
}

/// Registers Ada and opens her confirmation link.
async fn confirmed_ada(state: &AppState, mailer: &Mailer) -> Client {
    let mut client = client(state).await;
    let res = client.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(mailer, 1).await;
    let res = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(sent.last().unwrap()), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    client
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn registration_waits_for_the_confirmation_link(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut client = client(&state).await;

    let res = client.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["verification_sent"], true);
    assert!(res.body["user"].is_null());
    assert!(res.body["csrf_token"].is_string());
    assert!(!client.jar.contains_key(common::SESSION));
    let session = client.bootstrap().await;
    assert!(session.body["user"].is_null());

    let sent = outbox(&mailer, 1).await;
    assert_eq!(sent[0].to, ADA);
    assert!(
        sent[0]
            .body
            .contains("https://chat.example.org/verify-email#token="),
        "{}",
        sent[0].body
    );
    // What the registrant typed never reaches the mail.
    assert!(!sent[0].body.contains("Ada"));

    // The right password alone does not sign in; a fresh link goes out.
    let res = client.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "email_unverified");
    assert!(res.set_cookie(common::SESSION).is_none());
    // The earlier link ends once the relay took the new one.
    let sent = common::settled_mails(&mailer).await;
    assert_eq!(sent.len(), 2);

    // Only the newest link works, and only once.
    let old = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[0]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(old.status, StatusCode::GONE, "{}", old.body);
    assert_eq!(old.body["error"], "token_invalid");
    let res = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[1]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA);
    assert!(res.set_cookie(common::SESSION).is_some());
    let again = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[1]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(again.status, StatusCode::GONE, "{}", again.body);

    client.send(Method::POST, "/api/auth/logout", None).await;
    let res = client.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// GEL-243: the "check your inbox" card asks whether the address is
/// confirmed by now. The check never mails and uses none of the address's
/// mails; only a sign-in asks for a new link.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn checking_for_the_confirmation_sends_no_link(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut card = client(&state).await;
    let res = card.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    outbox(&mailer, 1).await;

    let check = json!({ "email": ADA, "password": PASSWORD, "resend_confirmation": false });
    // More checks than the five registration mails an hour.
    for _ in 0..6 {
        let res = post(&mut card, "/api/auth/login", check.clone()).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "email_unverified");
        assert!(res.set_cookie(common::SESSION).is_none());
    }
    assert_eq!(common::settled_mails(&mailer).await.len(), 1);

    // A sign-in without the field still sends a link.
    let res = card.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let sent = outbox(&mailer, 2).await;

    // Confirmed in another tab: the next check signs the card in.
    let mut inbox = client(&state).await;
    let res = post(
        &mut inbox,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[1]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = post(&mut card, "/api/auth/login", check).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA);
    assert!(res.set_cookie(common::SESSION).is_some());
    assert_eq!(common::settled_mails(&mailer).await.len(), 2);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_known_address_gets_the_same_answer_and_keeps_its_account(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    confirmed_ada(&state, &mailer).await;

    let mut stranger = client(&state).await;
    let res = stranger.register(ADA, "another password", "Mallory").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["verification_sent"], true);
    assert!(res.body["user"].is_null());

    let sent = outbox(&mailer, 2).await;
    assert_eq!(sent[1].to, ADA);
    assert!(!sent[1].body.contains("#token="), "{}", sent[1].body);
    assert!(
        sent[1]
            .body
            .contains("https://chat.example.org/forgot-password")
    );

    let res = stranger.login(ADA, "another password").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = stranger.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn whoever_confirms_a_pending_address_gets_the_password_they_typed(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    // A stranger registers the address first; its owner ignores that mail.
    let mut stranger = client(&state).await;
    let res = stranger.register(ADA, "stranger password", "Mallory").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 1).await;
    let stranger_link = token(&sent[0]);

    // Clicking the stranger's link takes the stranger's password.
    let mut owner = client(&state).await;
    let res = post(
        &mut owner,
        "/api/auth/verify-email",
        json!({ "token": stranger_link, "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "wrong");
    assert!(res.set_cookie(common::SESSION).is_none());
    let res = post(
        &mut owner,
        "/api/auth/verify-email",
        json!({ "token": stranger_link }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "required");

    let mut ada = client(&state).await;
    let res = ada.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = common::settled_mails(&mailer).await;
    assert_eq!(sent.len(), 2);
    assert!(
        sent[1].body.contains("/verify-email#token="),
        "{}",
        sent[1].body
    );

    // The first link died with the takeover.
    let res = post(
        &mut ada,
        "/api/auth/verify-email",
        json!({ "token": stranger_link }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    let res = post(
        &mut ada,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[1]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");

    let res = stranger.login(ADA, "stranger password").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = stranger.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Confirmed now: registering again changes nothing.
    let mut late = client(&state).await;
    late.register(ADA, "late password", "Late").await;
    let res = late.login(ADA, "late password").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn past_the_mail_limit_a_registration_changes_nothing(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut stranger = client(&state).await;
    for _ in 0..4 {
        stranger.register(ADA, "stranger password", "Mallory").await;
    }
    // Mails leave in any order: with these four out, the fifth is Ada's.
    outbox(&mailer, 4).await;
    let mut ada = client(&state).await;
    ada.register(ADA, PASSWORD, "Ada").await;
    let sent = outbox(&mailer, 5).await;

    // The address had its five mails: no new link, so no takeover either.
    let res = stranger.register(ADA, "another password", "Mallory").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body["verification_sent"], true);
    assert_eq!(common::settled_mails(&mailer).await.len(), 5);

    let res = post(
        &mut ada,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[4]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reset_link_sets_the_password_once_and_ends_every_session(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = confirmed_ada(&state, &mailer).await;
    let mut other = client(&state).await;

    // Unknown address: same answer, no mail.
    let res = post(
        &mut other,
        "/api/auth/password-reset",
        json!({ "email": "nobody@example.com" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let res = post(
        &mut other,
        "/api/auth/password-reset",
        json!({ "email": " Ada@Example.com " }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 2).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(sent[1].to, ADA);
    assert!(
        sent[1]
            .body
            .contains("https://chat.example.org/reset-password#token=")
    );
    let link = token(&sent[1]);

    let res = post(
        &mut other,
        "/api/auth/password-reset/confirm",
        json!({ "token": link, "password": "short" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "too_short");

    // One of the most common passwords (GEL-251) leaves the link usable.
    let res = post(
        &mut other,
        "/api/auth/password-reset/confirm",
        json!({ "token": link, "password": "Football1" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "too_common");

    let res = post(
        &mut other,
        "/api/auth/password-reset/confirm",
        json!({ "token": link, "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA);
    assert_eq!(res.body["providers_removed"], 0);
    assert!(res.set_cookie(common::SESSION).is_some());

    // Ada's earlier session is gone, the old password too.
    let session = ada.bootstrap().await;
    assert!(session.body["user"].is_null(), "{}", session.body);
    let res = ada.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = ada.login(ADA, "a brand new one").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = post(
        &mut other,
        "/api/auth/password-reset/confirm",
        json!({ "token": link, "password": "yet another one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    assert_eq!(res.body["error"], "token_invalid");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reset_confirms_an_unconfirmed_address(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut client = client(&state).await;
    let res = client.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    outbox(&mailer, 1).await;

    post(
        &mut client,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    let sent = outbox(&mailer, 2).await;
    let res = post(
        &mut client,
        "/api/auth/password-reset/confirm",
        json!({ "token": token(&sent[1]), "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    client.send(Method::POST, "/api/auth/logout", None).await;
    let res = client.login(ADA, "a brand new one").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn changing_the_password_kills_open_reset_links(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = confirmed_ada(&state, &mailer).await;
    post(
        &mut ada,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    let sent = outbox(&mailer, 2).await;

    let res = post(
        &mut ada,
        "/api/auth/password",
        json!({ "current_password": PASSWORD, "password": "changed meanwhile" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = post(
        &mut ada,
        "/api/auth/password-reset/confirm",
        json!({ "token": token(&sent[1]), "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
}

/// Registration mails and reset mails have five an hour each, so an inbox
/// gets at most ten, however many requests name it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_inbox_gets_at_most_five_mails_an_hour_per_budget(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    confirmed_ada(&state, &mailer).await;
    let mut other = client(&state).await;
    for _ in 0..8 {
        let res = other.register(ADA, "stranger password", "Mallory").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    for _ in 0..8 {
        let res = post(
            &mut other,
            "/api/auth/password-reset",
            json!({ "email": ADA }),
        )
        .await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    let sent = outbox(&mailer, 10).await;
    assert_eq!(common::settled_mails(&mailer).await.len(), 10);
    let resets = sent
        .iter()
        .filter(|mail| mail.body.contains("/reset-password#token="))
        .count();
    assert_eq!(resets, 5, "{sent:?}");
}

/// A reset asked for with the Unicode spelling of the domain reaches the
/// account stored with its ASCII form.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reset_finds_the_account_by_either_spelling(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut client = client(&state).await;
    let res = client.register("ada@bücher.de", PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 1).await;
    assert_eq!(sent[0].to, "ada@xn--bcher-kva.de");
    let res = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[0]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = post(
        &mut client,
        "/api/auth/password-reset",
        json!({ "email": "ada@bücher.de" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 2).await;
    assert_eq!(sent[1].to, "ada@xn--bcher-kva.de");
    assert!(sent[1].body.contains("/reset-password#token="));
}

/// Registrations by strangers spend the address's registration mails, not
/// the ones its owner needs for a reset.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn strangers_registering_an_address_leave_its_reset_mails(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    confirmed_ada(&state, &mailer).await;
    let mut stranger = client(&state).await;
    for _ in 0..6 {
        let res = stranger.register(ADA, "stranger password", "Mallory").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    outbox(&mailer, 5).await;
    assert_eq!(common::settled_mails(&mailer).await.len(), 5);

    let res = post(
        &mut stranger,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 6).await;
    assert!(
        sent[5].body.contains("/reset-password#token="),
        "{}",
        sent[5].body
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn accounts_from_before_mail_must_confirm_once_mail_is_on(pool: PgPool) {
    // Registered while the instance had no mail: signed in at once.
    let mut before = Client::new(pool.clone());
    before.bootstrap().await;
    let res = before.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mail = before.send(Method::GET, "/api/auth/mail", None).await;
    assert_eq!(mail.body["enabled"], false);
    let res = post(
        &mut before,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let (state, mailer) = mail_state(pool);
    let mut after = client(&state).await;
    let mail = after.send(Method::GET, "/api/auth/mail", None).await;
    assert_eq!(mail.body["enabled"], true);
    // That account may be in use: registering its address again does not
    // replace its password, it only mails its owner a confirmation link.
    let res = after.register(ADA, "stranger password", "Mallory").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    outbox(&mailer, 1).await;
    let res = after.login(ADA, "stranger password").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    let res = after.login(ADA, PASSWORD).await;
    assert_eq!(res.body["error"], "email_unverified", "{}", res.body);
    let sent = outbox(&mailer, 2).await;
    let res = post(
        &mut after,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[1]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn malformed_links_are_refused_without_touching_accounts(pool: PgPool) {
    let (state, _mailer) = mail_state(pool);
    let mut client = client(&state).await;
    for token in ["", "not-a-token", &"f".repeat(64)] {
        let res = post(
            &mut client,
            "/api/auth/verify-email",
            json!({ "token": token }),
        )
        .await;
        assert_eq!(res.status, StatusCode::GONE, "{token:?}: {}", res.body);
    }
    let res = post(
        &mut client,
        "/api/auth/password-reset/confirm",
        json!({ "token": "f".repeat(64), "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
}

/// Issue #515: every account mail is in the account's language, whatever
/// language the request that caused it carried.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn mails_follow_the_account_language(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = client(&state).await;
    let register = |locale: &'static str, password: &'static str| json!({ "email": ADA, "password": password, "name": "Ada", "username": common::unused_username("Ada"), "locale": locale });

    let res = post(&mut ada, "/api/auth/register", register("en", PASSWORD)).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 1).await;
    assert_eq!(sent[0].subject, "Confirm your email address for Gelabber");
    assert!(sent[0].body.starts_with("Hi,\n\n"), "{}", sent[0].body);

    // Taking over the pending registration takes its language too.
    let res = post(&mut ada, "/api/auth/register", register("de", PASSWORD)).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 2).await;
    assert_eq!(
        sent[1].subject,
        "Bestätige deine E-Mail-Adresse für Gelabber"
    );
    let res = post(&mut ada, "/api/auth/register", register("en", PASSWORD)).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 3).await;
    assert_eq!(sent[2].subject, "Confirm your email address for Gelabber");
    let res = post(
        &mut ada,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[2]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["locale"], "en");

    // A German registration with her address: the notice is in her language,
    // and her account keeps it.
    let mut stranger = client(&state).await;
    let res = post(
        &mut stranger,
        "/api/auth/register",
        register("de", "another password"),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 4).await;
    assert_eq!(sent[3].subject, "Your Gelabber account");
    assert!(
        sent[3]
            .body
            .contains("Forgot password: https://chat.example.org/forgot-password"),
        "{}",
        sent[3].body
    );

    let res = post(
        &mut stranger,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 5).await;
    assert_eq!(sent[4].subject, "New password for Gelabber");
    assert!(
        sent[4]
            .body
            .contains("https://chat.example.org/reset-password#token="),
        "{}",
        sent[4].body
    );
    // GEL-243: the mail says which provider sign-ins the reset keeps.
    assert!(
        sent[4].body.contains(
            "A sign-in through a provider such as Google stays only if it belongs to your confirmed email address."
        ),
        "{}",
        sent[4].body
    );

    // A switch to German applies to the next mail.
    let res = ada
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": "de" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = post(
        &mut stranger,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 6).await;
    assert_eq!(sent[5].subject, "Neues Passwort für Gelabber");
    assert!(
        sent[5].body.contains(
            "Eine Anmeldung über einen Anbieter wie Google bleibt nur, wenn sie zu deiner bestätigten E-Mail-Adresse gehört."
        ),
        "{}",
        sent[5].body
    );
}

/// Registration with mail on, on an invitation-only instance (#517): the
/// answer stays `202` either way, and only a new or pending account uses
/// up the invitation.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn with_mail_only_a_new_or_pending_account_uses_an_invitation(pool: PgPool) {
    let (open, mailer) = mail_state(pool.clone());
    confirmed_ada(&open, &mailer).await;
    let mut state = open.clone();
    state.registration = gelabber_api::config::RegistrationMode::Invitation;
    let invitation = |code: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, uuid::Uuid>(
                "INSERT INTO beta_invitations (code) VALUES ($1) RETURNING id",
            )
            .bind(code)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let used_by = |id: uuid::Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Option<uuid::Uuid>>(
                "SELECT used_by FROM beta_invitations WHERE id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let register = |email: &'static str, code: Option<&'static str>| {
        let state = state.clone();
        async move {
            let mut client = client(&state).await;
            let mut body = json!({ "email": email, "password": PASSWORD, "name": "Neu", "username": common::unused_username("Neu") });
            if let Some(code) = code {
                body["invitation"] = json!(code);
            }
            post(&mut client, "/api/auth/register", body).await
        }
    };

    let res = register("bob@example.com", None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "invitation_required");

    // A confirmed address keeps its account and the invitation stays open.
    let first = invitation("aaaaaaaaaaaa").await;
    let res = register(ADA, Some("aaaaaaaaaaaa")).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(used_by(first).await, None);
    let sent = outbox(&mailer, 2).await;
    assert_eq!(sent[1].to, ADA);

    // A new address uses it up.
    let res = register("bob@example.com", Some("aaaaaaaaaaaa")).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let bob: uuid::Uuid =
        sqlx::query_scalar("SELECT id FROM users WHERE email = 'bob@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(used_by(first).await, Some(bob));
    outbox(&mailer, 3).await;

    // Taking over the pending row uses the next one.
    let second = invitation("bbbbbbbbbbbb").await;
    let res = register("bob@example.com", Some("aaaaaaaaaaaa")).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    let res = register("bob@example.com", Some("bbbbbbbbbbbb")).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(used_by(second).await, Some(bob));
}

/// GEL-40: an account registered while mail was off, so it never got a
/// confirmation link.
async fn legacy_ada(pool: &PgPool) {
    let mut before = Client::new(pool.clone());
    before.bootstrap().await;
    let res = before.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

async fn resend(client: &mut Client, email: &str) -> common::Response {
    post(
        client,
        "/api/auth/verify-email/resend",
        json!({ "email": email }),
    )
    .await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_unconfirmed_account_gets_a_new_link_on_request(pool: PgPool) {
    legacy_ada(&pool).await;
    let (state, mailer) = mail_state(pool);
    let mut client = client(&state).await;

    // Asked for without a password: nothing else needs to be known.
    let res = resend(&mut client, "  Ada@Example.com ").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body, json!({}));
    assert!(res.set_cookie(common::SESSION).is_none());
    let sent = outbox(&mailer, 1).await;
    assert_eq!(sent[0].to, ADA);
    assert!(
        sent[0].body.contains("/verify-email#token="),
        "{}",
        sent[0].body
    );

    // The link still asks for the password, as every confirmation link.
    let res = post(
        &mut client,
        "/api/auth/verify-email",
        json!({ "token": token(&sent[0]), "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["name"], "Ada");

    // Confirmed now: a further request answers alike and sends nothing.
    let res = resend(&mut client, ADA).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(common::settled_mails(&mailer).await.len(), 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn asking_for_a_link_tells_nothing_about_an_address(pool: PgPool) {
    let (state, mailer) = mail_state(pool.clone());
    confirmed_ada(&state, &mailer).await;
    let mut bob = client(&state).await;
    let res = bob.register("bob@example.com", PASSWORD, "Bob").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    outbox(&mailer, 2).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE email = 'bob@example.com'")
        .execute(&pool)
        .await
        .unwrap();

    // Unknown, confirmed and disabled addresses: the same answer, no mail.
    let mut stranger = client(&state).await;
    for email in ["nobody@example.com", ADA, "bob@example.com"] {
        let res = resend(&mut stranger, email).await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{email}: {}", res.body);
        assert_eq!(res.body, json!({}), "{email}");
    }
    assert_eq!(common::settled_mails(&mailer).await.len(), 2);

    let res = resend(&mut stranger, "not an address").await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["email"], "invalid");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_mail_there_is_no_link_to_ask_for(pool: PgPool) {
    legacy_ada(&pool).await;
    let mut client = Client::new(pool);
    client.bootstrap().await;
    let res = resend(&mut client, ADA).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// Asked-for links share the address's registration mails: five an hour,
/// whoever asks.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn asked_for_links_count_against_the_registration_mails(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut stranger = client(&state).await;
    let res = stranger.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    for _ in 0..8 {
        let res = resend(&mut stranger, ADA).await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    outbox(&mailer, 5).await;
    assert_eq!(common::settled_mails(&mailer).await.len(), 5);

    // The reset mails are a budget of their own and stay available.
    let res = post(
        &mut stranger,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 6).await;
    assert!(sent[5].body.contains("/reset-password#token="));
}

/// GEL-689: a new link ends the earlier ones only once the relay took its
/// mail. While the relay refuses mail, the link already in the inbox works.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refused_mail_leaves_the_link_in_the_inbox_working(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = client(&state).await;
    let res = ada.register(ADA, PASSWORD, "Ada").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let confirm = token(&outbox(&mailer, 1).await[0]);

    // The relay goes down. Signing in asks for a new link, and so does a
    // reset; the relay refuses both mails.
    let mut down = state.clone();
    let refusing = Mailer::refusing(&url::Url::parse("https://chat.example.org/").unwrap());
    down.mail = Some(refusing.clone());
    let mut during = client(&down).await;
    let res = during.login(ADA, PASSWORD).await;
    assert_eq!(res.body["error"], "email_unverified", "{}", res.body);
    common::settled_mails(&refusing).await;
    assert!(refusing.last_failed());

    let res = post(
        &mut ada,
        "/api/auth/verify-email",
        json!({ "token": confirm, "password": PASSWORD }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // The same for a reset link.
    let res = post(
        &mut ada,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let reset = token(&outbox(&mailer, 2).await[1]);
    let res = post(
        &mut during,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    common::settled_mails(&refusing).await;
    let res = post(
        &mut ada,
        "/api/auth/password-reset/confirm",
        json!({ "token": reset, "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// A relay that refuses every mail shows up in `/metrics`, not only in the
/// log.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn failed_mails_are_counted(pool: PgPool) {
    legacy_ada(&pool).await;
    let mut state = common::state(pool);
    let mailer = Mailer::refusing(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    let mut client = client(&state).await;
    assert!(!mailer.last_failed());

    let res = resend(&mut client, ADA).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let line = "gelabber_mail_failed_total{kind=\"confirm_email\"} 1\n";
    let mut text = String::new();
    for _ in 0..200 {
        let (status, _, bytes) = client.send_raw(Method::GET, "/metrics", None).await;
        assert_eq!(status, StatusCode::OK);
        text = String::from_utf8(bytes).unwrap();
        if text.contains(line) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(text.contains(line), "{text}");
    assert!(text.contains("# TYPE gelabber_mail_failed_total counter"));
    assert!(mailer.last_failed());
}

// GEL-273: moving an account to another address.

const NOVA: &str = "nova@example.org";

/// The mails `to` got so far, once every mail task has ended.
async fn mails_to(mailer: &Mailer, to: &str) -> Vec<Sent> {
    common::settled_mails(mailer)
        .await
        .into_iter()
        .filter(|mail| mail.to == to)
        .collect()
}

async fn change_email(client: &mut Client, email: &str, password: &str) -> common::Response {
    let body = json!({ "email": email, "current_password": password });
    post(client, "/api/auth/email", body).await
}

async fn confirm_change(client: &mut Client, token: &str) -> common::Response {
    post(client, "/api/auth/email/confirm", json!({ "token": token })).await
}

/// The newest mail `to` got that says `needle`. Mail tasks end in any
/// order, so the outbox's order is not the order they were asked for.
async fn mail_saying(mailer: &Mailer, to: &str, needle: &str) -> Sent {
    let mails = mails_to(mailer, to).await;
    mails
        .iter()
        .rev()
        .find(|mail| mail.body.contains(needle))
        .cloned()
        .unwrap_or_else(|| panic!("no mail to {to} with {needle:?}: {mails:?}"))
}

/// The token of the newest change link `to` got.
async fn change_link(mailer: &Mailer, to: &str) -> String {
    token(&mail_saying(mailer, to, "/confirm-email#token=").await)
}

async fn session_email(client: &mut Client) -> Value {
    client.bootstrap().await.body["user"]["email"].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_address_takes_over_once_its_link_is_opened(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = confirmed_ada(&state, &mailer).await;
    let mut laptop = client(&state).await;
    let res = laptop.login(ADA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // A borrowed session alone moves nothing and mails nothing.
    let res = change_email(&mut ada, NOVA, "wrong password").await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"], json!({ "current_password": "wrong" }));
    assert!(mails_to(&mailer, NOVA).await.is_empty());

    // A reset link mailed to the old address before the change.
    let res = post(
        &mut laptop,
        "/api/auth/password-reset",
        json!({ "email": ADA }),
    )
    .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let old_reset = token(&mail_saying(&mailer, ADA, "/reset-password#token=").await);

    let res = change_email(&mut ada, NOVA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    assert_eq!(res.body, json!({ "confirmation_sent": true }));
    let link = change_link(&mailer, NOVA).await;
    // Nothing changes before the link is opened.
    assert_eq!(session_email(&mut ada).await, ADA);

    let mut inbox = client(&state).await;
    let res = confirm_change(&mut inbox, &link).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "email": NOVA }));
    assert!(res.set_cookie(common::SESSION).is_none());

    // The old address hears of it, without the new one in full.
    let notice = mail_saying(&mailer, ADA, "n•••@example.org").await;
    assert!(!notice.body.contains(NOVA), "{}", notice.body);
    assert!(!notice.body.contains("#token="), "{}", notice.body);

    // Every device stays signed in, under the new address.
    assert_eq!(session_email(&mut ada).await, NOVA);
    assert_eq!(session_email(&mut laptop).await, NOVA);

    // The link works once, and the reset link to the old address is dead.
    let res = confirm_change(&mut inbox, &link).await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    let res = post(
        &mut inbox,
        "/api/auth/password-reset/confirm",
        json!({ "token": old_reset, "password": "a brand new one" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    assert_eq!(res.body["error"], "token_invalid");

    // Resets go to the new address now, and the old one opens nothing.
    let before = mails_to(&mailer, ADA).await.len();
    for email in [ADA, NOVA] {
        let res = post(
            &mut inbox,
            "/api/auth/password-reset",
            json!({ "email": email }),
        )
        .await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    }
    assert_eq!(mails_to(&mailer, ADA).await.len(), before);
    mail_saying(&mailer, NOVA, "/reset-password#token=").await;
    let res = inbox.login(NOVA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_taken_address_gets_the_same_answer_and_its_owner_a_notice(pool: PgPool) {
    let (state, mailer) = mail_state(pool.clone());
    let mut ada = confirmed_ada(&state, &mailer).await;
    let mut bea = client(&state).await;
    let res = bea.register(NOVA, "bea's password", "Bea").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let registered = mails_to(&mailer, NOVA).await.len();

    let free = change_email(&mut ada, "free@example.org", PASSWORD).await;
    let taken = change_email(&mut ada, NOVA, PASSWORD).await;
    assert_eq!(free.status, StatusCode::ACCEPTED, "{}", free.body);
    assert_eq!((taken.status, &taken.body), (free.status, &free.body));

    // Bea's inbox gets a notice, no link.
    let mails = mails_to(&mailer, NOVA).await;
    assert_eq!(mails.len(), registered + 1, "{mails:?}");
    let notice = mails.iter().find(|mail| !mail.body.contains("#token="));
    let notice = notice.unwrap_or_else(|| panic!("no notice: {mails:?}"));
    assert!(
        notice
            .body
            .contains("https://chat.example.org/forgot-password"),
        "{}",
        notice.body
    );
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM account_tokens WHERE new_email = $1")
        .bind(NOVA)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(links, 0);
    assert_eq!(session_email(&mut ada).await, ADA);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_change_link_works_for_a_day(pool: PgPool) {
    let (state, mailer) = mail_state(pool.clone());
    let mut ada = confirmed_ada(&state, &mailer).await;
    let res = change_email(&mut ada, NOVA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let link = change_link(&mailer, NOVA).await;

    let expires_in: f64 = sqlx::query_scalar(
        "SELECT extract(epoch FROM expires_at - now())::float8 FROM account_tokens \
         WHERE purpose = 'change_email'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        (23.9 * 3600.0..=24.0 * 3600.0).contains(&expires_in),
        "{expires_in}"
    );
    sqlx::query("UPDATE account_tokens SET expires_at = now() WHERE purpose = 'change_email'")
        .execute(&pool)
        .await
        .unwrap();

    for token in [link.as_str(), "not a token"] {
        let res = confirm_change(&mut ada, token).await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
        assert_eq!(res.body["error"], "token_invalid");
    }
    assert_eq!(session_email(&mut ada).await, ADA);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_address_taken_before_the_link_is_opened_stays_with_its_account(pool: PgPool) {
    let (state, mailer) = mail_state(pool);
    let mut ada = confirmed_ada(&state, &mailer).await;
    let res = change_email(&mut ada, NOVA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let link = change_link(&mailer, NOVA).await;

    let mut bea = client(&state).await;
    let res = bea.register(NOVA, "bea's password", "Bea").await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);

    let res = confirm_change(&mut ada, &link).await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
    assert_eq!(res.body["error"], "email_taken");
    assert_eq!(session_email(&mut ada).await, ADA);
}

/// An account its owner deactivated (GEL-287) keeps its address: the link
/// answers `403 account_deactivated` and works once the account is back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deactivated_account_keeps_its_address_and_its_link(pool: PgPool) {
    let (state, mailer) = mail_state(pool.clone());
    let mut ada = confirmed_ada(&state, &mailer).await;
    let res = change_email(&mut ada, NOVA, PASSWORD).await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let link = change_link(&mailer, NOVA).await;

    sqlx::query("UPDATE users SET deactivated_at = now() WHERE email = $1")
        .bind(ADA)
        .execute(&pool)
        .await
        .unwrap();
    let mut browser = client(&state).await;
    let res = confirm_change(&mut browser, &link).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_deactivated");
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE email = $1")
        .bind(ADA)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(email, ADA);

    sqlx::query("UPDATE users SET deactivated_at = NULL WHERE email = $1")
        .bind(ADA)
        .execute(&pool)
        .await
        .unwrap();
    let res = confirm_change(&mut browser, &link).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["email"], NOVA);
}
