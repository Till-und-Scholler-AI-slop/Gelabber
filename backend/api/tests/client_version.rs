//! Desktop apps outside the supported versions (GEL-419): the API answers
//! their requests and their `/ws` upgrade with `426 update_required`, read
//! from the `User-Agent`; everybody else is answered as before.

use crate::common;

use axum::http::{Method, StatusCode};
use common::Client;
use gelabber_api::{SERVER_VERSION, client_version::minor_of};
use sqlx::PgPool;

/// The oldest minor version this server supports, and the one before it.
fn edge_and_too_old() -> (String, String) {
    let (major, minor) = minor_of(SERVER_VERSION).unwrap();
    assert!(
        minor >= 2,
        "the tests need two minor versions below {SERVER_VERSION}"
    );
    (
        format!("Gelabber-Desktop/{major}.{}.0 (linux)", minor - 1),
        format!("Gelabber-Desktop/{major}.{}.9 (windows)", minor - 2),
    )
}

async fn get(
    client: &mut Client,
    path: &str,
    agent: Option<&str>,
    language: Option<&str>,
) -> common::Response {
    let agent = agent.map(str::to_owned);
    let language = language.map(str::to_owned);
    client
        .send_with(Method::GET, path, None, move |req| {
            let mut taken = std::mem::take(req);
            if let Some(agent) = agent {
                taken = taken.header("user-agent", agent);
            }
            if let Some(language) = language {
                taken = taken.header("accept-language", language);
            }
            *req = taken;
        })
        .await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_app_older_than_the_supported_versions_is_told_to_update(pool: PgPool) {
    let (_, too_old) = edge_and_too_old();
    let mut client = Client::new(pool);

    let res = get(
        &mut client,
        "/api/auth/session",
        Some(&too_old),
        Some("de-DE,de;q=0.9"),
    )
    .await;
    assert_eq!(res.status, StatusCode::UPGRADE_REQUIRED, "{}", res.body);
    assert_eq!(res.body["error"], "update_required");
    assert_eq!(
        res.body["message"],
        "Diese Version der Gelabber-App ist zu alt für diesen Server. Bitte lade die neue Version herunter."
    );
    // Nothing behind the layer ran: no session cookie, no CSRF token.
    assert!(res.set_cookie("gelabber_session").is_none());
    assert!(res.body.get("csrf_token").is_none());

    let res = get(
        &mut client,
        "/api/auth/session",
        Some(&too_old),
        Some("en-GB,en;q=0.9"),
    )
    .await;
    assert_eq!(res.status, StatusCode::UPGRADE_REQUIRED);
    assert_eq!(
        res.body["message"],
        "This version of the Gelabber app is too old for this server. Please download the new version."
    );

    // Writes too, before the CSRF check.
    let res = client
        .send_with(Method::POST, "/api/auth/login", None, {
            let too_old = too_old.clone();
            move |req| *req = std::mem::take(req).header("user-agent", too_old)
        })
        .await;
    assert_eq!(res.status, StatusCode::UPGRADE_REQUIRED, "{}", res.body);
    assert_eq!(res.body["error"], "update_required");

    // The gateway's upgrade.
    let res = get(&mut client, "/ws", Some(&too_old), None).await;
    assert_eq!(res.status, StatusCode::UPGRADE_REQUIRED, "{}", res.body);
    assert_eq!(res.body["error"], "update_required");

    // Health checks answer whoever asks.
    let res = client
        .send_raw_with(Method::GET, "/health", None, {
            let too_old = too_old.clone();
            move |req| *req = std::mem::take(req).header("user-agent", too_old)
        })
        .await;
    assert_eq!(res.0, StatusCode::OK);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_app_at_the_edge_of_the_supported_versions_is_answered_as_before(pool: PgPool) {
    let (edge, _) = edge_and_too_old();
    let mut client = Client::new(pool);

    let res = get(&mut client, "/api/auth/session", Some(&edge), Some("de-DE")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body.get("csrf_token").is_some(), "{}", res.body);

    // Past the layer, the gateway itself turns a socket without a session
    // down.
    let res = get(&mut client, "/ws", Some(&edge), None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);

    let this = format!("Gelabber-Desktop/{SERVER_VERSION} (macos)");
    let res = get(&mut client, "/api/auth/session", Some(&this), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn requests_without_the_apps_user_agent_are_answered_as_before(pool: PgPool) {
    let mut client = Client::new(pool);

    let res = get(&mut client, "/api/auth/session", None, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let firefox = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";
    let res = get(&mut client, "/api/auth/session", Some(firefox), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // A self-built app whose version cannot be read.
    let custom = "Gelabber-Desktop/my-build (linux)";
    let res = get(&mut client, "/api/auth/session", Some(custom), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}
