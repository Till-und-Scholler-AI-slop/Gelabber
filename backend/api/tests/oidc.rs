//! Issue #518: sign-in through OpenID Connect. An account may have no
//! password; it signs in through a provider until its owner sets one.

use crate::common::{self, PASSWORD, mail_state, mail_token as token, mails as outbox};

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::auth::tokens::{self, Purpose};
use gelabber_api::auth::user;
use gelabber_api::error::ApiError;
use gelabber_api::i18n::Locale;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const ADA: &str = "ada@example.com";

/// Ada registered with a password and is signed in; `password_less` then
/// drops the password, as for an account a provider created.
async fn signed_up(state: AppState) -> Client {
    common::registered(&state, ADA, "Ada").await
}

async fn password_less(pool: &PgPool) {
    sqlx::query("UPDATE users SET password_hash = NULL WHERE email = $1")
        .bind(ADA)
        .execute(pool)
        .await
        .unwrap();
}

async fn stored_hash(pool: &PgPool) -> Option<String> {
    sqlx::query_scalar("SELECT password_hash FROM users WHERE email = $1")
        .bind(ADA)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn set_password(client: &mut Client, body: serde_json::Value) -> common::Response {
    client
        .send(Method::POST, "/api/auth/password", Some(body))
        .await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_without_a_password_cannot_log_in_with_one(pool: PgPool) {
    signed_up(common::state(pool.clone())).await;
    password_less(&pool).await;

    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    for typed in [PASSWORD, "anything at all"] {
        let res = client.login(ADA, typed).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
        assert_eq!(res.body["error"], "invalid_credentials");
        assert!(res.set_cookie(common::SESSION).is_none());
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_fresh_session_sets_the_first_password(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_up(state.clone()).await;
    let mut other = Client::from_state(state);
    other.bootstrap().await;
    assert_eq!(other.login(ADA, PASSWORD).await.status, StatusCode::OK);
    password_less(&pool).await;

    // No current password to give; the new one still follows the rules.
    let res = set_password(&mut ada, json!({ "password": "short" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "too_short");
    assert!(res.body["fields"].get("current_password").is_none());

    let res = set_password(&mut ada, json!({ "password": "a brand new one" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user"]["email"], ADA);
    assert!(res.set_cookie(common::SESSION).is_some());
    assert!(stored_hash(&pool).await.is_some());

    // Every other session ended; this browser has a fresh one.
    let session = other.bootstrap().await;
    assert!(session.body["user"].is_null(), "{}", session.body);
    let session = ada.bootstrap().await;
    assert_eq!(session.body["user"]["email"], ADA);

    let mut again = Client::new(pool.clone());
    again.bootstrap().await;
    assert_eq!(
        again.login(ADA, "a brand new one").await.status,
        StatusCode::OK
    );

    // From now on the current password is asked for, as for everyone.
    let res = set_password(&mut ada, json!({ "password": "yet another one" })).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["current_password"], "required");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_older_session_must_sign_in_again_before_the_first_password(pool: PgPool) {
    let mut ada = signed_up(common::state(pool.clone())).await;
    password_less(&pool).await;
    sqlx::query("UPDATE sessions SET created_at = now() - interval '11 minutes'")
        .execute(&pool)
        .await
        .unwrap();

    let res = set_password(&mut ada, json!({ "password": "a brand new one" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "reauth_required");
    assert!(stored_hash(&pool).await.is_none());
    // The session itself stays.
    let session = ada.bootstrap().await;
    assert_eq!(session.body["user"]["email"], ADA);
}

async fn oidc_account(pool: &PgPool) -> Uuid {
    let mut conn = pool.acquire().await.unwrap();
    user::insert_oidc(&mut conn, ADA, "Ada", "ada", Locale::En)
        .await
        .unwrap()
        .id
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn insert_oidc_creates_a_confirmed_account_without_a_password(pool: PgPool) {
    let id = oidc_account(&pool).await;
    let (hash, verified, pending, locale): (Option<String>, bool, bool, String) = sqlx::query_as(
        "SELECT password_hash, email_verified_at IS NOT NULL, registration_pending, locale \
         FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hash, None);
    assert!(verified);
    assert!(!pending);
    assert_eq!(locale, "en");
    assert_eq!(user::password_hash_by_id(&pool, id).await.unwrap(), None);

    let mut conn = pool.acquire().await.unwrap();
    let again = user::insert_oidc(&mut conn, "ADA@example.com", "Ada", "ada2", Locale::De).await;
    assert!(matches!(again, Err(ApiError::EmailTaken)), "{again:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_reset_link_sets_a_first_password(pool: PgPool) {
    let (state, mailer) = mail_state(pool.clone());
    oidc_account(&pool).await;

    let mut client = Client::from_state(state);
    client.bootstrap().await;
    let res = client
        .send(
            Method::POST,
            "/api/auth/password-reset",
            Some(json!({ "email": ADA })),
        )
        .await;
    assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
    let sent = outbox(&mailer, 1).await;
    let res = client
        .send(
            Method::POST,
            "/api/auth/password-reset/confirm",
            Some(json!({ "token": token(&sent[0]), "password": PASSWORD })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(stored_hash(&pool).await.is_some());

    let mut again = Client::new(pool.clone());
    again.bootstrap().await;
    assert_eq!(again.login(ADA, PASSWORD).await.status, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_confirmation_link_without_a_password_is_refused(pool: PgPool) {
    // Cannot arise through the API (a provider's takeover clears the
    // pending flag), but must not confirm or fail with an internal error.
    let (state, _mailer) = mail_state(pool.clone());
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (email, name, username, password_hash, registration_pending) \
         VALUES ($1, 'Ada', 'ada', NULL, true) RETURNING id",
    )
    .bind(ADA)
    .fetch_one(&pool)
    .await
    .unwrap();
    let raw = tokens::issue(&pool, id, Purpose::VerifyEmail)
        .await
        .unwrap();

    let mut client = Client::from_state(state);
    client.bootstrap().await;
    let res = client
        .send(
            Method::POST,
            "/api/auth/verify-email",
            Some(json!({ "token": raw, "password": PASSWORD })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["password"], "wrong");
    let verified: bool =
        sqlx::query_scalar("SELECT email_verified_at IS NOT NULL FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!verified);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_sign_in_tables_hold_their_rules(pool: PgPool) {
    let id = oidc_account(&pool).await;
    sqlx::query(
        "INSERT INTO user_identities (provider, subject, user_id, email) \
         VALUES ('google', 'sub-1', $1, $2)",
    )
    .bind(id)
    .bind(ADA)
    .execute(&pool)
    .await
    .unwrap();
    // One identity per provider and account, and one account per identity.
    for (subject, user_id) in [("sub-2", id), ("sub-1", Uuid::nil())] {
        let err = sqlx::query(
            "INSERT INTO user_identities (provider, subject, user_id, email) \
             VALUES ('google', $1, $2, 'x@example.com')",
        )
        .bind(subject)
        .bind(user_id)
        .execute(&pool)
        .await
        .unwrap_err();
        assert!(matches!(err, sqlx::Error::Database(_)), "{err}");
    }

    // A flow is bound to a browser or to the desktop app, never both or
    // neither; a link flow names its account.
    let flow = |binding: Option<&'static [u8]>,
                challenge: Option<&'static str>,
                port: Option<i32>,
                purpose: &'static str,
                link: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query(
                "INSERT INTO oidc_flows (state_hash, provider, purpose, link_user_id, nonce, \
                     pkce_verifier, binding_hash, desktop_port, desktop_challenge, invitation, \
                     expires_at) \
                 VALUES (uuid_send(gen_random_uuid()), 'google', $1, $2, 'n', 'v', $3, $4, $5, 'code', \
                     now() + interval '10 minutes')",
            )
            .bind(purpose)
            .bind(link)
            .bind(binding)
            .bind(port)
            .bind(challenge)
            .execute(&pool)
            .await
        }
    };
    flow(Some(b"b"), None, None, "sign_in", None).await.unwrap();
    flow(None, Some("c"), Some(49152), "link", Some(id))
        .await
        .unwrap();
    assert!(flow(None, None, None, "sign_in", None).await.is_err());
    assert!(
        flow(Some(b"b"), Some("c"), Some(49152), "sign_in", None)
            .await
            .is_err()
    );
    assert!(flow(None, Some("c"), None, "sign_in", None).await.is_err());
    assert!(
        flow(None, Some("c"), Some(80), "sign_in", None)
            .await
            .is_err()
    );
    assert!(flow(Some(b"b"), None, None, "link", None).await.is_err());

    // Deleting the account takes its identities along.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM user_identities")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// `auth::oidc` against the mock issuer: discovery, keys and the token
/// exchange, before any route uses them.
mod provider {
    use gelabber_api::auth::oidc::{Oidc, pkce};
    use gelabber_api::error::ApiError;
    use serde_json::json;

    use crate::common::mock_issuer::{Alg, MockIssuer, MockUser};

    const PUBLIC: &str = "https://chat.example.test";
    const NONCE: &str = "nonce-1";
    const CALLBACK: &str = "https://chat.example.test/api/auth/oidc/google/callback";

    fn lena() -> MockUser {
        MockUser::verified("sub-lena", "Lena@Example.TEST", "Lena Example")
    }

    async fn exchange(
        issuer: &MockIssuer,
        oidc: &Oidc,
        user: MockUser,
    ) -> Result<gelabber_api::auth::oidc::Claims, ApiError> {
        let verifier = pkce::verifier();
        let code = issuer.grant(&verifier, CALLBACK, NONCE, user);
        let google = oidc.provider("google").unwrap();
        oidc.exchange(google, &code, &verifier, NONCE).await
    }

    fn assert_unavailable(result: Result<impl std::fmt::Debug, ApiError>, reason: &str) {
        match result {
            Err(ApiError::OidcUnavailable(detail)) => {
                assert!(detail.contains(reason), "{detail}")
            }
            other => panic!("expected OidcUnavailable({reason}), got {other:?}"),
        }
    }

    #[tokio::test]
    async fn exchange_returns_verified_claims_for_es256_and_rs256() {
        for alg in [Alg::Es256, Alg::Rs256] {
            let issuer = MockIssuer::start_with(alg).await;
            let oidc = issuer.oidc(PUBLIC);
            let claims = exchange(&issuer, &oidc, lena()).await.unwrap();
            assert_eq!(claims.subject, "sub-lena");
            assert_eq!(claims.email.as_deref(), Some("lena@example.test"));
            assert!(claims.email_verified);
            assert_eq!(claims.name.as_deref(), Some("Lena Example"));
        }
    }

    #[tokio::test]
    async fn discovery_and_keys_are_fetched_once_and_cached() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        exchange(&issuer, &oidc, lena()).await.unwrap();
        exchange(&issuer, &oidc, lena()).await.unwrap();
        assert_eq!(issuer.discovery_hits(), 1);
        assert_eq!(issuer.jwks_hits(), 1);
        assert_eq!(issuer.token_hits(), 2);
        let google = oidc.provider("google").unwrap();
        let doc = oidc.discovery(google).await.unwrap();
        assert_eq!(doc.issuer, issuer.issuer());
        assert_eq!(
            doc.authorization_endpoint.as_str(),
            format!("{}/auth", issuer.issuer())
        );
    }

    #[tokio::test]
    async fn an_unknown_kid_refetches_at_most_once_a_minute() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        exchange(&issuer, &oidc, lena()).await.unwrap();
        issuer.rotate();
        // The key set was fetched moments ago: no second fetch yet.
        assert_unavailable(exchange(&issuer, &oidc, lena()).await, "kid");
        assert_eq!(issuer.jwks_hits(), 1);

        // A fresh cache picks the rotated key up.
        let fresh = issuer.oidc(PUBLIC);
        exchange(&issuer, &fresh, lena()).await.unwrap();
        assert_eq!(issuer.jwks_hits(), 2);
    }

    #[tokio::test]
    async fn a_discovery_document_for_another_issuer_is_refused_and_not_cached() {
        let issuer = MockIssuer::start().await;
        issuer.claim_issuer("http://127.0.0.1:1");
        let oidc = issuer.oidc(PUBLIC);
        let google = oidc.provider("google").unwrap();
        assert_unavailable(oidc.discovery(google).await, "issuer");
        issuer.claim_issuer(issuer.issuer());
        oidc.discovery(google).await.unwrap();
        assert_eq!(issuer.discovery_hits(), 2);
    }

    #[tokio::test]
    async fn an_answer_over_the_limit_is_refused() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        let google = oidc.provider("google").unwrap();
        let long = "x".repeat(300_000);
        issuer.claim_issuer(&long);
        assert_unavailable(oidc.discovery(google).await, "too large");
        issuer.claim_issuer(issuer.issuer());
        let user = MockUser::verified("sub-lena", "lena@example.test", &long);
        assert_unavailable(exchange(&issuer, &oidc, user).await, "too large");
    }

    #[tokio::test]
    async fn an_unreachable_issuer_is_unavailable() {
        let issuer = MockIssuer::start().await;
        let mut config = issuer.config(PUBLIC);
        config.providers[0].issuer = url::Url::parse("http://127.0.0.1:1").unwrap();
        let oidc = Oidc::new(&config).unwrap();
        let google = oidc.provider("google").unwrap();
        assert_unavailable(oidc.discovery(google).await, "google discovery");
    }

    #[tokio::test]
    async fn the_token_endpoint_refuses_a_wrong_verifier_or_a_reused_code() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        let google = oidc.provider("google").unwrap();
        let verifier = pkce::verifier();
        let code = issuer.grant(&verifier, CALLBACK, NONCE, lena());
        assert_unavailable(
            oidc.exchange(google, &code, &pkce::verifier(), NONCE).await,
            "invalid_grant",
        );
        let code = issuer.grant(&verifier, CALLBACK, NONCE, lena());
        oidc.exchange(google, &code, &verifier, NONCE)
            .await
            .unwrap();
        assert_unavailable(
            oidc.exchange(google, &code, &verifier, NONCE).await,
            "invalid_grant",
        );
    }

    #[tokio::test]
    async fn a_token_with_a_wrong_nonce_audience_or_issuer_is_refused() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        for (claim, value, reason) in [
            ("nonce", json!("other"), "nonce"),
            ("aud", json!("someone-else"), "aud"),
            ("iss", json!("http://127.0.0.1:1"), "iss"),
            ("exp", json!(1_000_000_000), "expired"),
        ] {
            let user = lena().with_claim(claim, value);
            assert_unavailable(exchange(&issuer, &oidc, user).await, reason);
        }
    }

    #[tokio::test]
    async fn the_detail_names_no_secret_code_or_address() {
        let issuer = MockIssuer::start().await;
        let oidc = issuer.oidc(PUBLIC);
        let user = lena().with_claim("nonce", json!("other"));
        let verifier = pkce::verifier();
        let code = issuer.grant(&verifier, CALLBACK, NONCE, user);
        let google = oidc.provider("google").unwrap();
        let Err(ApiError::OidcUnavailable(detail)) =
            oidc.exchange(google, &code, &verifier, NONCE).await
        else {
            panic!("expected a refusal");
        };
        for secret in [
            code.as_str(),
            verifier.as_str(),
            NONCE,
            "lena",
            "mock-secret",
        ] {
            assert!(!detail.contains(secret), "{detail} contains {secret}");
        }
    }
}

/// The routes of sign-in through a provider against the mock issuer: the
/// browser and the desktop app, account resolution and its attack cases.
mod flows {
    use axum::http::request::Builder;
    use axum::http::{Method, StatusCode};
    use gelabber_api::AppState;
    use gelabber_api::auth::oidc::pkce;
    use gelabber_api::auth::passkeys;
    use gelabber_api::config::RegistrationMode;
    use gelabber_api::mail::Mailer;
    use serde_json::{Value, json};
    use sqlx::PgPool;
    use url::Url;

    use super::{ADA, PASSWORD, outbox, token};
    use crate::common::authenticator::{self, Authenticator};
    use crate::common::mock_issuer::{MockIssuer, MockUser};
    use crate::common::{self, Client, Response};

    const PUBLIC: &str = "http://localhost:5180";
    const HOST: &str = "localhost:5180";
    const START: &str = "/api/auth/oidc/google/start";

    async fn setup(pool: PgPool) -> (MockIssuer, AppState) {
        let issuer = MockIssuer::start().await;
        let mut state = common::state(pool);
        state.oidc = Some(issuer.oidc(PUBLIC));
        // Every step is an auth request; the flood test sets its own.
        state.limits.auth_per_min = 1000;
        (issuer, state)
    }

    fn with_mail(state: &mut AppState) -> Mailer {
        let mailer = Mailer::memory(&Url::parse(PUBLIC).unwrap());
        state.mail = Some(mailer.clone());
        mailer
    }

    async fn browser(state: &AppState) -> Client {
        let mut client = Client::from_state(state.clone());
        client.bootstrap().await;
        client
    }

    fn at_public_url(builder: &mut Builder) {
        builder
            .headers_mut()
            .unwrap()
            .insert("host", HOST.parse().unwrap());
    }

    async fn start(client: &mut Client, body: Value) -> Response {
        client
            .send_with(Method::POST, START, Some(body), at_public_url)
            .await
    }

    /// The provider's redirect back, followed by this browser.
    async fn follow(client: &mut Client, callback: &str) -> Response {
        let url = Url::parse(callback).unwrap();
        let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
        client
            .send_with(Method::GET, &path, None, at_public_url)
            .await
    }

    fn location(res: &Response) -> String {
        res.headers
            .get("location")
            .unwrap_or_else(|| panic!("no location: {} {}", res.status, res.body))
            .to_str()
            .unwrap()
            .to_owned()
    }

    /// Starts a web sign-in, signs `user` in at the mock and follows the
    /// redirect back. Returns the callback's answer.
    async fn web_sign_in(
        issuer: &MockIssuer,
        client: &mut Client,
        body: Value,
        user: MockUser,
    ) -> Response {
        let res = start(client, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let callback = issuer.authorize(res.body["url"].as_str().unwrap(), user);
        let res = follow(client, &callback).await;
        assert_eq!(res.status, StatusCode::SEE_OTHER, "{}", res.body);
        res
    }

    fn sign_in() -> Value {
        json!({ "purpose": "sign_in" })
    }

    fn ada() -> MockUser {
        MockUser::verified("sub-ada", "Ada@Example.com", "Ada Lovelace")
    }

    fn token_of(location: &str) -> String {
        location
            .strip_prefix("/sign-in/name#token=")
            .unwrap_or_else(|| panic!("not the name step: {location}"))
            .to_owned()
    }

    async fn count(pool: &PgPool, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
    }

    /// Ada registered with a password while mail was off and is signed in.
    async fn registered(state: &AppState, confirmed: bool) -> Client {
        let mut client = browser(state).await;
        let res = client.register(ADA, PASSWORD, "Ada").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        if confirmed {
            sqlx::query("UPDATE users SET email_verified_at = now() WHERE email = $1")
                .bind(ADA)
                .execute(&state.db)
                .await
                .unwrap();
        }
        client
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn providers_are_listed_only_when_configured(pool: PgPool) {
        let mut off = Client::new(pool.clone());
        off.bootstrap().await;
        let res = off.send(Method::GET, "/api/auth/providers", None).await;
        assert_eq!(res.body, json!({ "providers": [], "passkeys": false }));
        let res = start(&mut off, sign_in()).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

        let (_issuer, state) = setup(pool).await;
        let mut on = browser(&state).await;
        let res = on.send(Method::GET, "/api/auth/providers", None).await;
        assert_eq!(
            res.body,
            json!({ "providers": [{ "id": "google", "name": "Google" }], "passkeys": false })
        );
        let res = on
            .send_with(
                Method::POST,
                "/api/auth/oidc/github/start",
                Some(sign_in()),
                at_public_url,
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn start_answers_the_authorization_url_and_binds_the_browser(pool: PgPool) {
        let (issuer, state) = setup(pool).await;
        let mut client = browser(&state).await;
        let res = start(
            &mut client,
            json!({ "purpose": "sign_in", "redirect": "//evil.example" }),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let url = Url::parse(res.body["url"].as_str().unwrap()).unwrap();
        assert!(
            url.as_str()
                .starts_with(&format!("{}/auth?", issuer.issuer()))
        );
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["response_type"], "code");
        assert_eq!(
            query["redirect_uri"],
            "http://localhost:5180/api/auth/oidc/google/callback"
        );
        assert_eq!(query["scope"], "openid email profile");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["prompt"], "select_account");
        assert_eq!(query["state"].len(), 64);
        assert!(!query.contains_key("response_mode"));
        let cookie = res.set_cookie("gelabber_oidc").expect("binding cookie");
        assert!(
            cookie.contains("; Path=/api/auth/oidc; Max-Age=1800; HttpOnly; SameSite=Lax"),
            "{cookie}"
        );

        // Not at the public address: the cookie would land on the wrong host.
        for host in [None, Some("127.0.0.1:5180"), Some("localhost:5181")] {
            let res = client
                .send_with(Method::POST, START, Some(sign_in()), |builder| {
                    if let Some(host) = host {
                        builder
                            .headers_mut()
                            .unwrap()
                            .insert("host", host.parse().unwrap());
                    }
                })
                .await;
            assert_eq!(res.status, StatusCode::CONFLICT, "{host:?} {}", res.body);
            assert_eq!(res.body["error"], "oidc_wrong_origin");
        }
        for body in [
            json!({}),
            json!({ "purpose": "other" }),
            json!({ "purpose": "sign_in", "invitation": "not a code" }),
        ] {
            let res = start(&mut client, body.clone()).await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        }
        // A link needs a session.
        let res = start(&mut client, json!({ "purpose": "link" })).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_verified_address_joins_a_confirmed_account(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        registered(&state, true).await;
        let mailer = with_mail(&mut state);

        let mut client = browser(&state).await;
        let res = web_sign_in(
            &issuer,
            &mut client,
            json!({ "purpose": "sign_in", "redirect": "/invite/abc123" }),
            ada(),
        )
        .await;
        assert_eq!(location(&res), "/invite/abc123");
        assert_eq!(res.headers["cache-control"], "no-store");
        assert_eq!(res.headers["referrer-policy"], "no-referrer");
        assert!(res.set_cookie(common::SESSION).is_some());
        assert!(res.set_cookie(common::CSRF).is_some());
        let cleared = res.set_cookie("gelabber_oidc").unwrap();
        assert!(
            cleared.contains("Path=/api/auth/oidc; Max-Age=0"),
            "{cleared}"
        );
        let session = client.bootstrap().await;
        assert_eq!(session.body["user"]["email"], ADA);

        let (subject, email): (String, String) =
            sqlx::query_as("SELECT subject, email FROM user_identities")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!((subject.as_str(), email.as_str()), ("sub-ada", ADA));
        let sent = outbox(&mailer, 1).await;
        assert_eq!(sent[0].to, ADA);
        assert!(sent[0].subject.contains("Google"), "{}", sent[0].subject);
        // The account keeps its password.
        let mut again = browser(&state).await;
        assert_eq!(again.login(ADA, PASSWORD).await.status, StatusCode::OK);

        // The identity signs in from now on, without another notice.
        let mut other = browser(&state).await;
        let res = web_sign_in(&issuer, &mut other, sign_in(), ada()).await;
        assert_eq!(location(&res), "/");
        assert_eq!(other.bootstrap().await.body["user"]["email"], ADA);
        assert_eq!(crate::common::settled_mails(&mailer).await.len(), 1);

        // From another device the owner hears of it (GEL-254).
        let mut firefox = browser(&state).await;
        let res = start(&mut firefox, sign_in()).await;
        let callback = Url::parse(&issuer.authorize(res.body["url"].as_str().unwrap(), ada()));
        let callback = callback.unwrap();
        let path = format!("{}?{}", callback.path(), callback.query().unwrap());
        let res = firefox
            .send_with(Method::GET, &path, None, |req| {
                at_public_url(req);
                let agent =
                    "Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0";
                req.headers_mut()
                    .unwrap()
                    .insert("user-agent", agent.parse().unwrap());
            })
            .await;
        assert_eq!(res.status, StatusCode::SEE_OTHER, "{}", res.body);
        let sent = crate::common::settled_mails(&mailer).await;
        assert_eq!(sent.len(), 2, "{sent:?}");
        assert!(
            sent[1].body.contains("Firefox unter Linux"),
            "{}",
            sent[1].body
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_state_works_once(pool: PgPool) {
        let (issuer, state) = setup(pool).await;
        registered(&state, true).await;
        let mut client = browser(&state).await;
        let res = start(&mut client, sign_in()).await;
        let binding = client.jar["gelabber_oidc"].clone();
        let callback = issuer.authorize(res.body["url"].as_str().unwrap(), ada());
        assert_eq!(location(&follow(&mut client, &callback).await), "/");
        // The callback cleared the binding; with it back, the used state
        // alone still fails.
        client.jar.insert("gelabber_oidc".to_owned(), binding);
        let res = follow(&mut client, &callback).await;
        assert_eq!(location(&res), "/login?oidc_error=expired");

        let res = follow(
            &mut client,
            "http://localhost:5180/api/auth/oidc/google/callback?code=x&state=unknown",
        )
        .await;
        assert_eq!(location(&res), "/login?oidc_error=expired");
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_callback_without_the_starting_browsers_cookie_expires(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        registered(&state, true).await;

        // Login CSRF: the attacker's own flow, completed in the victim's
        // browser, which has no binding or another one.
        let mut attacker = browser(&state).await;
        let res = start(&mut attacker, sign_in()).await;
        let callback = issuer.authorize(res.body["url"].as_str().unwrap(), ada());
        let mut victim = browser(&state).await;
        let res = follow(&mut victim, &callback).await;
        assert_eq!(location(&res), "/login?oidc_error=expired");
        assert!(res.set_cookie(common::SESSION).is_none());

        let res = start(&mut attacker, sign_in()).await;
        let callback = issuer.authorize(res.body["url"].as_str().unwrap(), ada());
        start(&mut victim, sign_in()).await;
        let res = follow(&mut victim, &callback).await;
        assert_eq!(location(&res), "/login?oidc_error=expired");
        assert!(res.set_cookie(common::SESSION).is_none());
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn cancelling_at_the_provider_is_reported(pool: PgPool) {
        let (issuer, state) = setup(pool).await;
        let mut client = browser(&state).await;
        let res = start(&mut client, sign_in()).await;
        let callback = issuer.deny(res.body["url"].as_str().unwrap());
        let res = follow(&mut client, &callback).await;
        assert_eq!(location(&res), "/login?oidc_error=cancelled");
        assert_eq!(issuer.token_hits(), 0);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_failed_sign_in_keeps_its_target(pool: PgPool) {
        let (issuer, state) = setup(pool).await;
        let mut client = browser(&state).await;
        let res = start(
            &mut client,
            json!({ "purpose": "sign_in", "redirect": "/invite/abc" }),
        )
        .await;
        let callback = issuer.deny(res.body["url"].as_str().unwrap());
        let res = follow(&mut client, &callback).await;
        assert_eq!(
            location(&res),
            "/login?oidc_error=cancelled&redirect=%2Finvite%2Fabc"
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn an_unverified_address_creates_and_joins_nothing(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let mut client = browser(&state).await;
        let user = MockUser::unverified("sub-x", "lena@example.com", "Lena");
        let res = web_sign_in(&issuer, &mut client, sign_in(), user).await;
        assert_eq!(location(&res), "/login?oidc_error=email_unverified");

        registered(&state, true).await;
        let user = MockUser::unverified("sub-x", ADA, "Ada");
        let res = web_sign_in(&issuer, &mut client, sign_in(), user).await;
        assert_eq!(location(&res), "/login?oidc_error=email_unverified");
        assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 1);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
        assert_eq!(count(&pool, "SELECT count(*) FROM oidc_results").await, 0);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn an_account_never_confirmed_is_refused(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        // Registered while mail was off: no confirmation, not pending.
        registered(&state, false).await;
        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        // The login page fills the provider's address into its confirmation
        // form (GEL-243).
        assert_eq!(
            location(&res),
            "/login?oidc_error=account_unverified&email=ada%40example.com"
        );
        assert!(res.set_cookie(common::SESSION).is_none());
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_disabled_account_is_refused(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        registered(&state, true).await;
        let mut client = browser(&state).await;
        web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        sqlx::query("UPDATE users SET disabled_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        // Through its identity and through its address alike.
        for user in [ada(), MockUser::verified("sub-other", ADA, "Ada")] {
            let mut client = browser(&state).await;
            let res = web_sign_in(&issuer, &mut client, sign_in(), user).await;
            assert_eq!(location(&res), "/login?oidc_error=account_disabled");
            assert!(res.set_cookie(common::SESSION).is_none());
        }
    }

    /// GEL-287: a deactivated account is refused, and nothing is joined or
    /// used up, until the sign-in starts again with `restore`.
    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_deactivated_account_is_restored_only_when_asked(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let deactivate = |mut client: Client| async move {
            let res = client
                .send(
                    Method::POST,
                    "/api/me/deactivate",
                    Some(json!({ "password": PASSWORD })),
                )
                .await;
            assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        };
        let deactivated = || async {
            count(
                &pool,
                "SELECT count(*) FROM users WHERE deactivated_at IS NOT NULL",
            )
            .await
        };
        let restore = json!({ "purpose": "sign_in", "restore": true });
        deactivate(registered(&state, true).await).await;

        // In the browser, through the address the account would join.
        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        assert_eq!(
            location(&res),
            "/login?oidc_error=account_deactivated&provider=google"
        );
        assert!(res.set_cookie(common::SESSION).is_none());
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
        assert_eq!(deactivated().await, 1);
        let res = web_sign_in(&issuer, &mut client, restore.clone(), ada()).await;
        assert_eq!(location(&res), "/");
        assert_eq!(client.bootstrap().await.body["user"]["email"], ADA);
        assert_eq!(deactivated().await, 0);
        deactivate(client).await;

        // In the desktop app, through the identity joined above.
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, ada()).await;
        let code = loopback_code(&url);
        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "account_deactivated");
        assert!(res.set_cookie(common::SESSION).is_none());
        assert_eq!(deactivated().await, 1);
        let url = desktop_flow(&issuer, &state, &mut app, restore, &verifier, ada()).await;
        let res = exchange(&mut app, &loopback_code(&url), &verifier).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["result"], "signed_in", "{}", res.body);
        assert_eq!(res.body["user"]["email"], ADA);
        assert_eq!(deactivated().await, 0);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_new_account_picks_its_name_and_has_no_password(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        sqlx::query(
            "INSERT INTO users (email, name, username, password_hash) \
             VALUES ('other@example.com', 'Ada', 'ada', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        let mut client = browser(&state).await;
        let lena = MockUser::verified("sub-lena", "Lena@Example.com", "  Lena Example ");
        let res = web_sign_in(
            &issuer,
            &mut client,
            json!({ "purpose": "sign_in", "redirect": "/invite/abc123" }),
            lena,
        )
        .await;
        let token = token_of(&location(&res));
        // The binding stays for the name step.
        assert!(res.set_cookie("gelabber_oidc").is_none());
        assert!(res.set_cookie(common::SESSION).is_none());

        let mut stranger = browser(&state).await;
        let res = stranger
            .send(
                Method::POST,
                "/api/auth/oidc/pending",
                Some(json!({ "token": token })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            res.body,
            json!({
                "provider": { "id": "google", "name": "Google" },
                "email": "lena@example.com",
                "name": "Lena Example",
            })
        );
        // Another browser cannot finish it.
        let res = stranger
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({ "token": token, "name": "Mallory" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
        assert_eq!(res.body["error"], "token_invalid");

        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({ "token": token, "name": " " })),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["name"], "required");

        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({ "token": token, "name": "Lena", "username": "ada" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["username"], "taken");

        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({
                    "token": token, "name": "Lena", "username": "lena", "locale": "en",
                })),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["user"]["email"], "lena@example.com");
        assert_eq!(res.body["user"]["name"], "Lena");
        assert_eq!(res.body["user"]["username"], "lena");
        assert_eq!(res.body["user"]["username_chosen"], true);
        assert_eq!(res.body["user"]["locale"], "en");
        assert_eq!(res.body["redirect"], "/invite/abc123");
        assert!(res.body["csrf_token"].is_string());
        assert!(res.set_cookie(common::SESSION).is_some());
        assert!(
            res.set_cookie("gelabber_oidc")
                .unwrap()
                .contains("Max-Age=0")
        );
        assert_eq!(
            client.bootstrap().await.body["user"]["email"],
            "lena@example.com"
        );

        let (hash, verified, pending): (Option<String>, bool, bool) = sqlx::query_as(
            "SELECT password_hash, email_verified_at IS NOT NULL, registration_pending \
             FROM users WHERE email = 'lena@example.com'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((hash, verified, pending), (None, true, false));
        let mut login = browser(&state).await;
        let res = login.login("lena@example.com", PASSWORD).await;
        assert_eq!(res.body["error"], "invalid_credentials");

        // The result is used up.
        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/pending",
                Some(json!({ "token": token })),
            )
            .await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);

        // The next sign-in finds the identity.
        let mut later = browser(&state).await;
        let lena = MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let res = web_sign_in(&issuer, &mut later, sign_in(), lena).await;
        assert_eq!(location(&res), "/");
    }

    /// GEL-251: the name step asks what registration asks, and the new
    /// account stores when it accepted the terms and confirmed its age.
    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_name_step_asks_for_the_minimum_age_and_records_consent(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        state.min_age = Some(16);
        let mut client = browser(&state).await;
        let lena = MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let res = web_sign_in(&issuer, &mut client, sign_in(), lena).await;
        let token = token_of(&location(&res));

        let mut complete =
            json!({ "token": token, "name": "Lena", "username": "lena", "accept_terms": true });
        complete["age_confirmed"] = json!(false);
        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(complete.clone()),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({ "age_confirmed": "required" }));

        complete["age_confirmed"] = json!(true);
        let res = client
            .send(Method::POST, "/api/auth/oidc/complete", Some(complete))
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let consent: (bool, bool) = sqlx::query_as(
            "SELECT terms_accepted_at IS NOT NULL, age_confirmed_at IS NOT NULL \
             FROM users WHERE email = 'lena@example.com'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(consent, (true, true));
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn complete_resolves_again_for_an_account_that_appeared_meanwhile(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        let token = token_of(&location(&res));
        let complete = json!({ "token": token, "name": "Someone", "username": "someone" });

        // Registered while mail was off, between callback and name step.
        registered(&state, false).await;
        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(complete.clone()),
            )
            .await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "oidc_account_unverified");

        // Once confirmed, the same result joins it instead of creating one.
        sqlx::query("UPDATE users SET email_verified_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        let res = client
            .send(Method::POST, "/api/auth/oidc/complete", Some(complete))
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["user"]["name"], "Ada");
        assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 1);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            1
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_pending_registration_is_taken_over(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        let mailer = with_mail(&mut state);
        // A stranger registered Ada's address and never confirmed it.
        let mut stranger = browser(&state).await;
        let res = stranger.register(ADA, PASSWORD, "Mallory").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
        let link_token = super::token(&outbox(&mailer, 1).await[0]);
        // No request gives a pending account a session. One that is there
        // must not outlive the takeover.
        sqlx::query(
            "INSERT INTO sessions (token_hash, user_id, expires_at) \
             SELECT '\\x01', id, now() + interval '1 hour' FROM users",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        let token = token_of(&location(&res));
        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({ "token": token, "name": "Ada", "username": "ada" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let old = "SELECT count(*) FROM sessions WHERE token_hash = '\\x01'";
        assert_eq!(count(&pool, old).await, 0);
        assert_eq!(res.body["user"]["name"], "Ada");
        assert_eq!(res.body["user"]["username"], "ada");

        let (hash, verified, pending): (Option<String>, bool, bool) = sqlx::query_as(
            "SELECT password_hash, email_verified_at IS NOT NULL, registration_pending \
             FROM users WHERE email = $1",
        )
        .bind(ADA)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!((hash, verified, pending), (None, true, false));
        assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 1);
        assert_eq!(count(&pool, "SELECT count(*) FROM account_tokens").await, 0);

        // The stranger's password and confirmation link are gone.
        let res = stranger.login(ADA, PASSWORD).await;
        assert_eq!(res.body["error"], "invalid_credentials");
        let res = stranger
            .send(
                Method::POST,
                "/api/auth/verify-email",
                Some(json!({ "token": link_token, "password": PASSWORD })),
            )
            .await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_new_account_passes_the_admission_gate_twice(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        state.registration = RegistrationMode::Invitation;
        let lena = || MockUser::verified("sub-lena", "lena@example.com", "Lena");

        let mut client = browser(&state).await;
        let res = web_sign_in(
            &issuer,
            &mut client,
            json!({ "purpose": "sign_in", "redirect": "/invite/abc123" }),
            lena(),
        )
        .await;
        // The redirect's server invite does not exist: it is a code, but
        // not a valid one.
        assert_eq!(
            location(&res),
            "/register?oidc_error=invitation_invalid&redirect=%2Finvite%2Fabc123"
        );
        let res = web_sign_in(&issuer, &mut client, sign_in(), lena()).await;
        assert_eq!(location(&res), "/register?oidc_error=invitation_required");
        let res = web_sign_in(
            &issuer,
            &mut client,
            json!({ "purpose": "sign_in", "invitation": "k7m2p9qrs4tx" }),
            lena(),
        )
        .await;
        assert_eq!(
            location(&res),
            "/register?oidc_error=invitation_invalid&invitation=k7m2p9qrs4tx"
        );
        assert_eq!(count(&pool, "SELECT count(*) FROM oidc_results").await, 0);

        sqlx::query("INSERT INTO beta_invitations (code) VALUES ('k7m2p9qrs4tx')")
            .execute(&pool)
            .await
            .unwrap();
        let res = web_sign_in(
            &issuer,
            &mut client,
            json!({ "purpose": "sign_in", "invitation": "K7M2P9QRS4TX" }),
            lena(),
        )
        .await;
        let token = token_of(&location(&res));

        // Revoked before the name step: refused again at complete, and the
        // result stays for another try.
        sqlx::query("UPDATE beta_invitations SET revoked_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        let complete = json!({ "token": token, "name": "Lena", "username": "lena" });
        let res = client
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(complete.clone()),
            )
            .await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
        assert_eq!(res.body["error"], "invitation_invalid");
        assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 0);

        sqlx::query("UPDATE beta_invitations SET revoked_at = NULL")
            .execute(&pool)
            .await
            .unwrap();
        let res = client
            .send(Method::POST, "/api/auth/oidc/complete", Some(complete))
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let used: bool =
            sqlx::query_scalar("SELECT used_by = (SELECT id FROM users) FROM beta_invitations")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(used);

        // Joining an existing account is never gated.
        let mut later = browser(&state).await;
        let res = web_sign_in(&issuer, &mut later, sign_in(), lena()).await;
        assert_eq!(location(&res), "/");
    }

    /// Wrong guesses share the count of a password change: a stolen session
    /// cannot try passwords here without end.
    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn wrong_passwords_while_linking_count_like_a_password_change(pool: PgPool) {
        let (_issuer, mut state) = setup(pool).await;
        state.limits.login_failures_per_account = 2;
        let mut ada = registered(&state, false).await;
        let link = |password: &str| json!({ "purpose": "link", "current_password": password });
        let res = start(&mut ada, link("wrong password")).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        let change = json!({ "current_password": "wrong password", "password": "battery staple" });
        let res = ada
            .send(Method::POST, "/api/auth/password", Some(change))
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        // Used up: even the right password waits now.
        let res = start(&mut ada, link(PASSWORD)).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{}", res.body);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn linking_needs_the_password_and_the_same_session(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        let mut ada_client = registered(&state, false).await;
        let mailer = with_mail(&mut state);
        let mut ada_client = {
            let mut moved = Client::from_state(state.clone());
            moved.jar = std::mem::take(&mut ada_client.jar);
            moved.csrf = ada_client.csrf.take();
            moved
        };
        let link = |password: Option<&str>| match password {
            Some(password) => json!({ "purpose": "link", "current_password": password }),
            None => json!({ "purpose": "link" }),
        };

        let res = start(&mut ada_client, link(None)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["current_password"], "required");
        let res = start(&mut ada_client, link(Some("wrong password"))).await;
        assert_eq!(res.body["fields"]["current_password"], "wrong");

        // The provider's address equals the account's: it counts as
        // confirmed now.
        let res = web_sign_in(&issuer, &mut ada_client, link(Some(PASSWORD)), ada()).await;
        assert_eq!(location(&res), "/settings/security?connected=google");
        assert!(res.set_cookie(common::SESSION).is_none());
        let verified: bool =
            sqlx::query_scalar("SELECT email_verified_at IS NOT NULL FROM users WHERE email = $1")
                .bind(ADA)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(verified);
        assert!(outbox(&mailer, 1).await[0].subject.contains("Google"));
        let res = start(&mut ada_client, link(Some(PASSWORD))).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "identity_taken");

        // Bob cannot attach Ada's Google account.
        let mut bob = browser(&state).await;
        let res = bob.register("bob@example.com", PASSWORD, "Bob").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
        sqlx::query("UPDATE users SET email_verified_at = now(), registration_pending = false")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            bob.login("bob@example.com", PASSWORD).await.status,
            StatusCode::OK
        );
        let res = web_sign_in(&issuer, &mut bob, link(Some(PASSWORD)), ada()).await;
        assert_eq!(
            location(&res),
            "/settings/security?oidc_error=identity_taken"
        );

        // The browser signed in as someone else before coming back.
        let res = start(&mut bob, link(Some(PASSWORD))).await;
        let callback = issuer.authorize(
            res.body["url"].as_str().unwrap(),
            MockUser::verified("sub-bob", "bob@example.com", "Bob"),
        );
        assert_eq!(bob.login(ADA, PASSWORD).await.status, StatusCode::OK);
        let res = follow(&mut bob, &callback).await;
        assert_eq!(
            location(&res),
            "/settings/security?oidc_error=session_changed"
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            1
        );
    }

    fn link_with_password() -> Value {
        json!({ "purpose": "link", "current_password": PASSWORD })
    }

    fn stranger() -> MockUser {
        MockUser::verified("sub-stranger", "stranger@example.com", "Stranger")
    }

    /// Ada's inbox gets a reset link and sets a new password with it. Returns
    /// how many provider sign-ins the reset says it removed.
    async fn reset_by_mail(state: &AppState, mailer: &Mailer) -> Value {
        let mut owner = browser(state).await;
        // Counted once earlier mails are out, so the last one is the reset.
        let before = crate::common::settled_mails(mailer).await.len();
        let res = owner
            .send(
                Method::POST,
                "/api/auth/password-reset",
                Some(json!({ "email": ADA })),
            )
            .await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
        let sent = outbox(mailer, before + 1).await;
        let res = owner
            .send(
                Method::POST,
                "/api/auth/password-reset/confirm",
                Some(
                    json!({ "token": token(sent.last().unwrap()), "password": "the owner's own" }),
                ),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        res.body["providers_removed"].clone()
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_password_reset_disconnects_what_the_inbox_does_not_vouch_for(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        // Registered by a stranger while mail was off, who then connects
        // their own Google account with the password they chose.
        let mut by_stranger = registered(&state, false).await;
        let res = web_sign_in(&issuer, &mut by_stranger, link_with_password(), stranger()).await;
        assert_eq!(location(&res), "/settings/security?connected=google");

        // Mail is on now; the owner of the address resets the password.
        let mailer = with_mail(&mut state);
        assert_eq!(reset_by_mail(&state, &mailer).await, 1);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
        // The stranger's Google account no longer opens Ada's account.
        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), stranger()).await;
        token_of(&location(&res));
        assert!(res.set_cookie(common::SESSION).is_none());
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_password_reset_keeps_the_provider_account_of_the_address(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        let mut ada_client = registered(&state, true).await;
        let res = web_sign_in(&issuer, &mut ada_client, link_with_password(), ada()).await;
        assert_eq!(location(&res), "/settings/security?connected=google");

        let mailer = with_mail(&mut state);
        assert_eq!(reset_by_mail(&state, &mailer).await, 0);
        let mut client = browser(&state).await;
        let res = web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        assert_eq!(location(&res), "/");
        assert_eq!(client.bootstrap().await.body["user"]["email"], ADA);

        // One connected under another address goes, even on a confirmed
        // account: whoever knew the old password may have connected it.
        sqlx::query("UPDATE user_identities SET subject = 'sub-stranger'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE user_identities SET email = 'stranger@example.com'")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(reset_by_mail(&state, &mailer).await, 1);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn an_older_account_with_a_unicode_domain_is_found(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        // Stored as typed, before addresses were stored with an ASCII domain.
        registered(&state, true).await;
        sqlx::query("UPDATE users SET email = 'ada@bücher.example'")
            .execute(&pool)
            .await
            .unwrap();
        for sent in ["ada@bücher.example", "ada@xn--bcher-kva.example"] {
            sqlx::query("DELETE FROM user_identities")
                .execute(&pool)
                .await
                .unwrap();
            let mut client = browser(&state).await;
            let user = MockUser::verified("sub-ada", sent, "Ada");
            let res = web_sign_in(&issuer, &mut client, sign_in(), user).await;
            assert_eq!(location(&res), "/", "{sent}");
            assert_eq!(count(&pool, "SELECT count(*) FROM users").await, 1);
        }

        // Never confirmed: refused, not a second account.
        sqlx::query("UPDATE users SET email_verified_at = NULL")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM user_identities")
            .execute(&pool)
            .await
            .unwrap();
        let mut client = browser(&state).await;
        let user = MockUser::verified("sub-ada", "ada@bücher.example", "Ada");
        let res = web_sign_in(&issuer, &mut client, sign_in(), user).await;
        assert_eq!(
            location(&res),
            "/login?oidc_error=account_unverified&email=ada%40xn--bcher-kva.example"
        );
    }

    fn desktop(verifier: &str) -> Value {
        json!({
            "port": 49152,
            "state": "app-state-0123456789-0123456789-0123456789~x",
            "challenge": pkce::challenge(verifier),
        })
    }

    /// Starts a desktop flow, signs `user` in at the mock and returns where
    /// the system browser is sent: the app's loopback receiver.
    async fn desktop_flow(
        issuer: &MockIssuer,
        state: &AppState,
        app: &mut Client,
        purpose: Value,
        verifier: &str,
        user: MockUser,
    ) -> Url {
        let mut body = purpose;
        body["desktop"] = desktop(verifier);
        // The app may talk to any address of the instance.
        let res = app.send(Method::POST, START, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert!(res.set_cookie("gelabber_oidc").is_none());
        let callback = match user.sub.as_str() {
            "deny" => issuer.deny(res.body["url"].as_str().unwrap()),
            _ => issuer.authorize(res.body["url"].as_str().unwrap(), user),
        };
        // The system browser has none of the app's cookies.
        let mut system_browser = Client::from_state(state.clone());
        let res = follow(&mut system_browser, &callback).await;
        assert_eq!(res.status, StatusCode::SEE_OTHER, "{}", res.body);
        assert!(res.set_cookie(common::SESSION).is_none());
        Url::parse(&location(&res)).unwrap()
    }

    /// The code the loopback receiver got, after checking the URL's shape.
    fn loopback_code(url: &Url) -> String {
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.port(), Some(49152));
        assert_eq!(url.path(), "/callback");
        let query: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        assert_eq!(query[0].0, "state");
        assert_eq!(query[0].1, "app-state-0123456789-0123456789-0123456789~x");
        assert_eq!(query[1].0, "code", "{url}");
        query[1].1.clone()
    }

    async fn exchange(app: &mut Client, code: &str, verifier: &str) -> Response {
        app.send(
            Method::POST,
            "/api/auth/oidc/desktop/exchange",
            Some(json!({ "code": code, "verifier": verifier })),
        )
        .await
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_desktop_app_names_a_new_account_then_signs_in(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let lena = || MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, lena()).await;
        let code = loopback_code(&url);

        let res = exchange(&mut app, &code, &pkce::verifier()).await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
        assert_eq!(res.body["error"], "token_invalid");

        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            res.body,
            json!({
                "result": "needs_name",
                "provider": { "id": "google", "name": "Google" },
                "email": "lena@example.com",
                "name": "Lena",
            })
        );
        assert!(res.set_cookie(common::SESSION).is_none());

        // complete with the same code; the verifier is the binding.
        let complete = |verifier: &str| json!({ "token": code, "name": "Lena", "username": "lena", "verifier": verifier });
        let res = app
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(complete(&pkce::verifier())),
            )
            .await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
        let res = app
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(complete(&verifier)),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert!(res.set_cookie(common::SESSION).is_some());
        assert_eq!(
            app.bootstrap().await.body["user"]["email"],
            "lena@example.com"
        );

        // The next desktop sign-in is one exchange.
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, lena()).await;
        let code = loopback_code(&url);
        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["result"], "signed_in");
        assert_eq!(res.body["user"]["email"], "lena@example.com");
        assert!(res.body["csrf_token"].is_string());
        assert!(res.set_cookie(common::SESSION).is_some());
        // Used up.
        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    }

    /// Two-factor sign-in (GEL-258): the provider is one factor like the
    /// password, and the code step comes before any session.
    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_provider_sign_in_asks_for_the_code_too(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        authenticator::available(&mut state);
        let mut client = registered(&state, true).await;
        let app = Authenticator::turn_on(&mut client, PASSWORD).await;
        // With a passkey the code step offers it (GEL-262).
        state.webauthn = passkeys::relying_party(&Url::parse(PUBLIC).unwrap());
        sqlx::query(
            "INSERT INTO user_passkeys (id, user_id, credential_id, name, credential) \
             SELECT gen_random_uuid(), id, '\\x01', 'MacBook', '{}' FROM users",
        )
        .execute(&pool)
        .await
        .unwrap();

        let mut client = browser(&state).await;
        let body = json!({ "purpose": "sign_in", "redirect": "/invite/a?b=1" });
        let res = web_sign_in(&issuer, &mut client, body, ada()).await;
        assert!(res.set_cookie(common::SESSION).is_none());
        let location = location(&res);
        let ticket = location
            .strip_prefix("/sign-in/code?redirect=%2Finvite%2Fa%3Fb%3D1#ticket=")
            .and_then(|fragment| fragment.strip_suffix("&passkey=1"))
            .unwrap_or_else(|| panic!("not the code step: {location}"));
        let code = app.unused_code(&pool).await;
        let res = send_code(&mut client, ticket, &code).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(client.bootstrap().await.body["user"]["email"], ADA);

        let mut desktop = browser(&state).await;
        let verifier = pkce::verifier();
        let url = desktop_flow(&issuer, &state, &mut desktop, sign_in(), &verifier, ada()).await;
        let body = json!({ "code": loopback_code(&url), "verifier": verifier, "mfa": true });
        let path = "/api/auth/oidc/desktop/exchange";
        let res = desktop.send(Method::POST, path, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["result"], "mfa_required");
        assert!(res.set_cookie(common::SESSION).is_none());
        let ticket = res.body["ticket"].as_str().unwrap();
        let res = send_code(&mut desktop, ticket, &app.recovery_codes[0]).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert!(res.set_cookie(common::SESSION).is_some());
    }

    async fn send_code(client: &mut Client, ticket: &str, code: &str) -> Response {
        let body = json!({ "ticket": ticket, "code": code });
        client
            .send(Method::POST, "/api/auth/login/mfa", Some(body))
            .await
    }

    /// The session goes to the app, so it records the app's device, not the
    /// system browser's that ran the callback (#519).
    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_desktop_app_records_its_own_device(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let lena = || MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let as_app = |os: &'static str| {
            move |req: &mut Builder| {
                let taken = std::mem::take(req);
                *req = taken.header(
                    "user-agent",
                    format!("Gelabber-Desktop/{} ({os})", env!("CARGO_PKG_VERSION")),
                );
            }
        };
        let device = |pool: PgPool, raw: String| async move {
            sqlx::query_as::<_, (String, String)>(
                "SELECT device_client, device_os FROM sessions WHERE token_hash = $1",
            )
            .bind(gelabber_api::token::hash(&raw))
            .fetch_one(&pool)
            .await
            .unwrap()
        };

        // A new account: complete issues the session.
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, lena()).await;
        let code = loopback_code(&url);
        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.body["result"], "needs_name", "{}", res.body);
        let body =
            json!({ "token": code, "name": "Lena", "username": "lena", "verifier": verifier });
        let res = app
            .send_with(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(body),
                as_app("linux"),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let raw = app.jar[common::SESSION].clone();
        assert_eq!(
            device(pool.clone(), raw).await,
            ("desktop".to_owned(), "linux".to_owned())
        );

        // An existing account: the exchange issues it.
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, lena()).await;
        let code = loopback_code(&url);
        let res = app
            .send_with(
                Method::POST,
                "/api/auth/oidc/desktop/exchange",
                Some(json!({ "code": code, "verifier": verifier })),
                as_app("windows"),
            )
            .await;
        assert_eq!(res.body["result"], "signed_in", "{}", res.body);
        let raw = app.jar[common::SESSION].clone();
        assert_eq!(
            device(pool.clone(), raw).await,
            ("desktop".to_owned(), "windows".to_owned())
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_desktop_app_gets_refusals_as_json_and_errors_at_its_port(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        let mut app = browser(&state).await;
        let verifier = pkce::verifier();
        let deny = MockUser::verified("deny", "x@example.com", "X");
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, deny).await;
        assert_eq!(
            url.as_str(),
            "http://127.0.0.1:49152/callback?state=app-state-0123456789-0123456789-0123456789%7Ex&error=cancelled"
        );

        let user = MockUser::unverified("sub-x", "x@example.com", "X");
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, user).await;
        let res = exchange(&mut app, &loopback_code(&url), &verifier).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "oidc_email_unverified");
        assert!(res.body.get("email").is_none(), "{}", res.body);

        registered(&state, false).await;
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, ada()).await;
        let res = exchange(&mut app, &loopback_code(&url), &verifier).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "oidc_account_unverified");
        assert_eq!(res.body["email"], ADA);

        state.registration = RegistrationMode::Invitation;
        let mut app = browser(&state).await;
        let lena = MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let url = desktop_flow(&issuer, &state, &mut app, sign_in(), &verifier, lena).await;
        let res = exchange(&mut app, &loopback_code(&url), &verifier).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "invitation_required");
        assert_eq!(
            count(&pool, "SELECT count(*) FROM user_identities").await,
            0
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_desktop_app_links_through_its_own_session(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let mut app = registered(&state, false).await;
        let verifier = pkce::verifier();
        let link = json!({ "purpose": "link", "current_password": PASSWORD });
        let url = desktop_flow(&issuer, &state, &mut app, link.clone(), &verifier, ada()).await;
        let code = loopback_code(&url);

        // Another session (or none) cannot take it.
        let mut other = browser(&state).await;
        let res = exchange(&mut other, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "session_changed");

        let res = exchange(&mut app, &code, &verifier).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        // The answer carries the methods body, as `GET /api/auth/methods`.
        assert_eq!(res.body["result"], "linked");
        assert_eq!(res.body["password"], true);
        assert_eq!(res.body["providers"][0]["connected"]["email"], ADA);
        let methods = app.send(Method::GET, "/api/auth/methods", None).await;
        let mut expected = res.body.clone();
        expected.as_object_mut().unwrap().remove("result");
        assert_eq!(methods.body, expected);
        let owner: String = sqlx::query_scalar(
            "SELECT u.email FROM user_identities i JOIN users u ON u.id = i.user_id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(owner, ADA);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn a_callback_flood_is_rate_limited(pool: PgPool) {
        let (_issuer, mut state) = setup(pool).await;
        state.limits.auth_per_min = 20;
        let mut client = browser(&state).await;
        let mut statuses = Vec::new();
        for _ in 0..25 {
            let res = follow(
                &mut client,
                "http://localhost:5180/api/auth/oidc/google/callback?code=x&state=y",
            )
            .await;
            statuses.push(res.status);
        }
        assert_eq!(statuses[0], StatusCode::SEE_OTHER);
        assert_eq!(statuses[24], StatusCode::TOO_MANY_REQUESTS, "{statuses:?}");
    }

    /// The account's identity rows, as `(provider, email)`.
    async fn identities(pool: &PgPool) -> Vec<(String, String)> {
        sqlx::query_as("SELECT provider, email FROM user_identities ORDER BY provider")
            .fetch_all(pool)
            .await
            .unwrap()
    }

    /// Two-factor on an instance without `API_TOTP_KEY`.
    fn no_two_factor() -> Value {
        json!({ "available": false, "since": null, "recovery_codes_left": 0 })
    }

    /// Passkeys on an instance whose state has no `APP_PUBLIC_URL`.
    fn no_passkeys() -> Value {
        json!({ "available": false, "registered": [] })
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn methods_list_the_password_and_every_provider(pool: PgPool) {
        // Signed out: nothing to show.
        let mut anonymous = Client::new(pool.clone());
        anonymous.bootstrap().await;
        let res = anonymous.send(Method::GET, "/api/auth/methods", None).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

        // Sign-in through a provider is off: only the password.
        let off = common::state(pool.clone());
        let mut ada_off = registered(&off, false).await;
        let res = ada_off.send(Method::GET, "/api/auth/methods", None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            res.body,
            json!({
                "password": true,
                "providers": [],
                "two_factor": no_two_factor(),
                "passkeys": no_passkeys(),
            })
        );

        let (issuer, state) = setup(pool.clone()).await;
        let mut ada_client = Client::from_state(state.clone());
        ada_client.jar = std::mem::take(&mut ada_off.jar);
        ada_client.csrf = ada_off.csrf.take();
        let res = ada_client
            .send(Method::GET, "/api/auth/methods", None)
            .await;
        assert_eq!(
            res.body,
            json!({
                "password": true,
                "providers": [
                    { "id": "google", "name": "Google", "configured": true, "connected": null },
                ],
                "two_factor": no_two_factor(),
                "passkeys": no_passkeys(),
            })
        );

        let link = json!({ "purpose": "link", "current_password": PASSWORD });
        let res = web_sign_in(&issuer, &mut ada_client, link, ada()).await;
        assert_eq!(location(&res), "/settings/security?connected=google");
        let since: chrono::DateTime<chrono::Utc> =
            sqlx::query_scalar("SELECT created_at FROM user_identities")
                .fetch_one(&pool)
                .await
                .unwrap();
        let res = ada_client
            .send(Method::GET, "/api/auth/methods", None)
            .await;
        assert_eq!(res.body["password"], true);
        let google = &res.body["providers"][0];
        assert_eq!(google["configured"], true);
        assert_eq!(google["connected"]["email"], ADA);
        let reported: chrono::DateTime<chrono::Utc> = google["connected"]["since"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(reported, since);

        // The operator turned it off: still listed, so it can be disconnected.
        let mut ada_off = Client::from_state(off);
        ada_off.jar = std::mem::take(&mut ada_client.jar);
        ada_off.csrf = ada_client.csrf.take();
        let res = ada_off.send(Method::GET, "/api/auth/methods", None).await;
        assert_eq!(res.body["providers"].as_array().unwrap().len(), 1);
        let google = &res.body["providers"][0];
        assert_eq!(google["id"], "google");
        assert_eq!(google["name"], "Google");
        assert_eq!(google["configured"], false);
        assert_eq!(google["connected"]["email"], ADA);

        // Another account's identity is not listed as connected here.
        let mut bob = browser(&state).await;
        let res = bob.register("bob@example.com", PASSWORD, "Bob").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let res = bob.send(Method::GET, "/api/auth/methods", None).await;
        assert!(
            res.body["providers"][0]["connected"].is_null(),
            "{}",
            res.body
        );

        // A provider-created account has no password.
        let mut lena = browser(&state).await;
        let lena_user = MockUser::verified("sub-lena", "lena@example.com", "Lena");
        let res = web_sign_in(&issuer, &mut lena, sign_in(), lena_user).await;
        let token = token_of(&location(&res));
        let res = lena
            .send(
                Method::POST,
                "/api/auth/oidc/complete",
                Some(json!({ "token": token, "name": "Lena", "username": "lena" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        let res = lena.send(Method::GET, "/api/auth/methods", None).await;
        assert_eq!(res.body["password"], false);
        assert_eq!(
            res.body["providers"][0]["connected"]["email"],
            "lena@example.com"
        );
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn disconnecting_needs_a_password_and_keeps_the_sessions(pool: PgPool) {
        let (issuer, state) = setup(pool.clone()).await;
        let mut ada_client = registered(&state, false).await;
        let disconnect = "/api/auth/oidc/google";

        // Not connected.
        let res = ada_client.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
        let res = ada_client
            .send(Method::DELETE, "/api/auth/oidc/github", None)
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

        let link = json!({ "purpose": "link", "current_password": PASSWORD });
        web_sign_in(&issuer, &mut ada_client, link, ada()).await;
        assert_eq!(identities(&pool).await.len(), 1);

        // Without a password the account could not sign in any more.
        sqlx::query("UPDATE users SET password_hash = NULL")
            .execute(&pool)
            .await
            .unwrap();
        let res = ada_client.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.body);
        assert_eq!(res.body["error"], "password_required");
        assert_eq!(identities(&pool).await.len(), 1);

        // Signed out, or without the CSRF token: refused.
        let mut anonymous = browser(&state).await;
        let res = anonymous.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
        let csrf = ada_client.csrf.take();
        let res = ada_client.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        ada_client.csrf = csrf;

        // With a password set again (a first password, say), it goes.
        let mut setter = browser(&state).await;
        setter.jar = ada_client.jar.clone();
        setter.csrf = ada_client.csrf.clone();
        let res = setter
            .send(
                Method::POST,
                "/api/auth/password",
                Some(json!({ "password": "a brand new one" })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let mut ada_client = setter;
        let mut other = browser(&state).await;
        assert_eq!(
            other.login(ADA, "a brand new one").await.status,
            StatusCode::OK
        );

        let res = ada_client.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            res.body,
            json!({
                "password": true,
                "providers": [
                    { "id": "google", "name": "Google", "configured": true, "connected": null },
                ],
                "two_factor": no_two_factor(),
                "passkeys": no_passkeys(),
            })
        );
        assert!(identities(&pool).await.is_empty());
        // Sessions stay, including the other device's.
        assert_eq!(ada_client.bootstrap().await.body["user"]["email"], ADA);
        assert_eq!(other.bootstrap().await.body["user"]["email"], ADA);
        let res = ada_client.send(Method::DELETE, disconnect, None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }

    #[sqlx::test(migrator = "crate::common::MIGRATOR")]
    async fn the_notice_mail_follows_the_account_language(pool: PgPool) {
        let (issuer, mut state) = setup(pool.clone()).await;
        registered(&state, true).await;
        let mailer = with_mail(&mut state);
        sqlx::query("UPDATE users SET locale = 'en' WHERE email = $1")
            .bind(ADA)
            .execute(&pool)
            .await
            .unwrap();

        // An automatic join tells the owner, in English.
        let mut client = browser(&state).await;
        web_sign_in(&issuer, &mut client, sign_in(), ada()).await;
        let sent = outbox(&mailer, 1).await;
        assert_eq!(sent[0].to, ADA);
        assert_eq!(
            sent[0].subject,
            "Google is now connected to your Gelabber account"
        );
        assert!(
            sent[0].body.contains("/settings/security"),
            "{}",
            sent[0].body
        );

        // A manual link, in German.
        let mut bob = browser(&state).await;
        let res = bob.register("bob@example.com", PASSWORD, "Bob").await;
        assert_eq!(res.status, StatusCode::ACCEPTED, "{}", res.body);
        sqlx::query(
            "UPDATE users SET email_verified_at = now(), registration_pending = false \
             WHERE email = 'bob@example.com'",
        )
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(
            bob.login("bob@example.com", PASSWORD).await.status,
            StatusCode::OK
        );
        let link = json!({ "purpose": "link", "current_password": PASSWORD });
        let bob_user = MockUser::verified("sub-bob", "bob@example.com", "Bob");
        let res = web_sign_in(&issuer, &mut bob, link, bob_user).await;
        assert_eq!(location(&res), "/settings/security?connected=google");
        let sent = outbox(&mailer, 3).await;
        let notice = sent
            .iter()
            .find(|mail| mail.to == "bob@example.com" && mail.subject.contains("Google"))
            .unwrap_or_else(|| panic!("{sent:?}"));
        assert_eq!(
            notice.subject,
            "Google ist mit deinem Gelabber-Konto verbunden"
        );
    }
}
