//! Server-side rate limits and upload quotas (issue #16).

use crate::common::{self, text_channel_id};

use std::time::Duration;

use axum::http::header::RETRY_AFTER;
use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

/// A state without a Redis server to reach.
fn state_with(pool: PgPool, extra: &[(&str, &str)]) -> AppState {
    let redis = ("REDIS_URL", "redis://127.0.0.1:1");
    common::state_with(pool, &[&[redis], extra].concat())
}

async fn create_server(client: &mut Client) -> Value {
    common::create_server(client, "Team").await
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn auth_rate_limit_returns_429_with_code_and_retry_after(pool: PgPool) {
    let mut client = Client::from_state(state_with(pool, &[("API_RATE_AUTH_PER_MIN", "2")]));
    client.bootstrap().await;

    for i in 0..2 {
        let res = client
            .register(
                &format!("user{i}@example.com"),
                "test-pass-123",
                &format!("User{i}"),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }

    let denied = client
        .register("user2@example.com", "test-pass-123", "User2")
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "rate_limited");
    assert!(denied.body["retry_after"].as_u64().unwrap() >= 1);
    let retry = denied
        .headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .unwrap();
    assert!(retry.parse::<u64>().unwrap() >= 1);
}

/// Another site can make a visitor's browser post to the API, but the CSRF
/// check refuses it; it must not use up the visitor's sign-in window first.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn cross_site_posts_do_not_count_against_the_auth_window(pool: PgPool) {
    let state = state_with(pool, &[("API_RATE_AUTH_PER_MIN", "2")]);
    let mut stranger = Client::from_state(state.clone());
    for _ in 0..4 {
        let res = stranger
            .send_with(
                Method::POST,
                "/api/auth/login",
                Some(json!({ "email": "ada@example.com", "password": "test-pass-123" })),
                |builder| {
                    builder
                        .headers_mut()
                        .unwrap()
                        .insert("sec-fetch-site", "cross-site".parse().unwrap());
                },
            )
            .await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        assert_eq!(res.body["error"], "csrf_invalid");
    }

    let mut visitor = Client::from_state(state);
    visitor.bootstrap().await;
    let res = visitor
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn message_rate_limit_clears_without_a_hang(pool: PgPool) {
    let mut client = Client::from_state(state_with(pool, &[("API_RATE_MSG_PER_MIN", "1")]));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = create_server(&mut client).await;
    let channel = text_channel_id(&server);

    let ok = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": "one" })),
        )
        .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);

    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": "two" })),
        )
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "rate_limited");
    // Only the upload window names its scope.
    assert!(denied.body.get("scope").is_none(), "{}", denied.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn daily_upload_quota_is_server_side(pool: PgPool) {
    let mut client = Client::from_state(state_with(
        pool,
        &[("API_UPLOAD_QUOTA_BYTES_PER_DAY", "100")],
    ));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = create_server(&mut client).await;
    let channel = text_channel_id(&server);

    let ok = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({
                "filename": "a.txt",
                "content_type": "text/plain",
                "size": 80,
            })),
        )
        .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);

    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({
                "filename": "b.txt",
                "content_type": "text/plain",
                "size": 40,
            })),
        )
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "quota_exceeded");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn avatar_uploads_count_against_the_upload_rate(pool: PgPool) {
    let mut client = Client::from_state(state_with(pool, &[("API_RATE_UPLOAD_PER_HOUR", "2")]));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let png = gelabber_api::image_size::fixtures::png(64, 64);
    for _ in 0..2 {
        let (status, body) = client
            .send_bytes(Method::PUT, "/api/me/avatar", "image/png", png.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = client
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", png)
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"], "rate_limited");
    // The clients name the upload limit and when it frees up (GEL-227).
    assert_eq!(body["scope"], "uploads", "{body}");
    let wait = body["retry_after"].as_u64().expect("retry_after");
    assert!(wait > 60 && wait <= 3600, "{body}");
}

/// A member's picture and banner in a server (GEL-94) share the window of
/// the account's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_profile_uploads_count_against_the_upload_rate(pool: PgPool) {
    let mut client = Client::from_state(state_with(pool, &[("API_RATE_UPLOAD_PER_HOUR", "2")]));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = create_server(&mut client).await;
    let id = server["id"].as_str().unwrap();

    let png = gelabber_api::image_size::fixtures::png(64, 64);
    for (field, expected) in [
        ("avatar", StatusCode::OK),
        ("banner", StatusCode::OK),
        ("avatar", StatusCode::TOO_MANY_REQUESTS),
        ("banner", StatusCode::TOO_MANY_REQUESTS),
    ] {
        let path = format!("/api/servers/{id}/members/me/{field}");
        let (status, body) = client
            .send_bytes(Method::PUT, &path, "image/png", png.clone())
            .await;
        assert_eq!(status, expected, "{field}: {body}");
        if status == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(body["scope"], "uploads", "{body}");
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn attachment_uploads_name_the_upload_limit(pool: PgPool) {
    let mut client = Client::from_state(state_with(pool, &[("API_RATE_UPLOAD_PER_HOUR", "1")]));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = create_server(&mut client).await;
    let channel = text_channel_id(&server);
    let presign = json!({ "filename": "a.txt", "content_type": "text/plain", "size": 3 });

    let ok = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(presign.clone()),
        )
        .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);
    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(presign),
        )
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "rate_limited");
    assert_eq!(denied.body["scope"], "uploads");
    assert!(denied.body["retry_after"].as_u64().unwrap() > 60);
}

/// `GET /api/me/upload-quota` as the clients read it.
async fn upload_quota(client: &mut Client) -> Value {
    let res = client.send(Method::GET, "/api/me/upload-quota", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn upload_quota_counts_todays_bytes_until_utc_midnight(pool: PgPool) {
    let mut client = Client::from_state(state_with(
        pool,
        &[("API_UPLOAD_QUOTA_BYTES_PER_DAY", "100")],
    ));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let fresh = upload_quota(&mut client).await;
    assert_eq!(fresh["used"], 0, "{fresh}");
    assert_eq!(fresh["limit"], 100, "{fresh}");
    let resets_at: chrono::DateTime<chrono::Utc> =
        fresh["resets_at"].as_str().unwrap().parse().unwrap();
    let left = resets_at - chrono::Utc::now();
    assert!(
        left > chrono::TimeDelta::zero() && left <= chrono::TimeDelta::days(1),
        "{fresh}"
    );
    assert_eq!(resets_at.time(), chrono::NaiveTime::MIN, "{fresh}");

    // A signed upload counts at once, before its bytes arrive.
    let server = create_server(&mut client).await;
    let channel = text_channel_id(&server);
    let ok = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({ "filename": "a.txt", "content_type": "text/plain", "size": 80 })),
        )
        .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);
    let after = upload_quota(&mut client).await;
    assert_eq!(after["used"], 80, "{after}");
    assert_eq!(after["limit"], 100, "{after}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn upload_quota_without_a_daily_limit_has_none(pool: PgPool) {
    let mut client =
        Client::from_state(state_with(pool, &[("API_UPLOAD_QUOTA_BYTES_PER_DAY", "0")]));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let quota = upload_quota(&mut client).await;
    assert_eq!(quota["used"], 0, "{quota}");
    assert!(quota["limit"].is_null(), "{quota}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn avatar_and_banner_bytes_count_against_the_daily_quota(pool: PgPool) {
    let png = gelabber_api::image_size::fixtures::png(64, 64);
    let size = png.len() as i64;
    // Room for both images and ten bytes more.
    let quota = (2 * size + 10).to_string();
    let mut client = Client::from_state(state_with(
        pool.clone(),
        &[("API_UPLOAD_QUOTA_BYTES_PER_DAY", quota.as_str())],
    ));
    client.bootstrap().await;
    let res = client
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let uid: uuid::Uuid = client.user_id().parse().unwrap();

    for path in ["/api/me/avatar", "/api/me/banner"] {
        let (status, body) = client
            .send_bytes(Method::PUT, path, "image/png", png.clone())
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = client
        .send_bytes(Method::PUT, "/api/me/avatar", "image/png", png)
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"], "quota_exceeded");
    // Denied before its pending cleanup row or the PUT.
    let pending: i64 = sqlx::query_scalar("SELECT count(*) FROM storage_cleanup")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(pending, 0);

    // Attachments draw on the same day's bytes.
    let server = create_server(&mut client).await;
    let channel = text_channel_id(&server);
    let denied = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/attachments"),
            Some(json!({
                "filename": "a.txt",
                "content_type": "text/plain",
                "size": 11,
            })),
        )
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "quota_exceeded");

    let (reserved, consumed): (i64, i64) =
        sqlx::query_as("SELECT reserved, consumed FROM upload_daily_usage WHERE uploader_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((reserved, consumed), (0, 2 * size));
}

/// A cookie shaped like a session token that no session has.
fn made_up_session() -> String {
    gelabber_api::token::generate()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_shares_its_windows_across_sessions(pool: PgPool) {
    let state = state_with(pool, &[("API_RATE_MSG_PER_MIN", "1")]);
    let mut first = Client::from_state(state.clone());
    first.bootstrap().await;
    let res = first
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mut second = Client::from_state(state);
    second.bootstrap().await;
    let res = second.login("ada@example.com", "test-pass-123").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_ne!(
        first.jar.get(common::SESSION),
        second.jar.get(common::SESSION)
    );

    let server = create_server(&mut first).await;
    let channel = text_channel_id(&server);
    let path = format!("/api/channels/{channel}/messages");
    let ok = first
        .send(Method::POST, &path, Some(json!({ "content": "one" })))
        .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);

    // Another session of the same account is no fresh allowance.
    let denied = second
        .send(Method::POST, &path, Some(json!({ "content": "two" })))
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
    assert_eq!(denied.body["error"], "rate_limited");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn made_up_session_cookies_share_the_address_window(pool: PgPool) {
    let state = state_with(pool, &[("API_RATE_API_PER_MIN", "2")]);
    let mut anon = Client::from_state(state.clone());
    anon.bootstrap().await;
    for _ in 0..2 {
        anon.jar
            .insert(common::SESSION.to_owned(), made_up_session());
        let res = anon
            .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
            .await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    }
    // A new cookie per request no longer opens a new window.
    anon.jar
        .insert(common::SESSION.to_owned(), made_up_session());
    let denied = anon
        .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );

    // A signed-in user behind the same address keeps their own window.
    let mut ada = Client::from_state(state);
    ada.bootstrap().await;
    let res = ada
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    create_server(&mut ada).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_revoked_session_counts_against_the_address(pool: PgPool) {
    let state = state_with(pool, &[("API_RATE_API_PER_MIN", "2")]);
    let mut ada = Client::from_state(state.clone());
    ada.bootstrap().await;
    let res = ada
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let stale = ada.jar.get(common::SESSION).cloned().unwrap();
    let out = ada.send(Method::POST, "/api/auth/logout", None).await;
    assert!(out.status.is_success(), "{}", out.body);

    // Logout and the first request with the dead cookie still count for
    // the account: the gate keys by its lookup before logout. That request
    // looks the session up again and finds none, so from then on the
    // cookie counts against the address, whose window is still open.
    ada.jar.insert(common::SESSION.to_owned(), stale);
    for _ in 0..3 {
        let res = ada
            .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
            .await;
        assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    }
    let denied = ada
        .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_refused_request_costs_no_session_lookup(pool: PgPool) {
    let state = state_with(pool.clone(), &[("API_RATE_API_PER_MIN", "1")]);
    let mut ada = Client::from_state(state);
    ada.bootstrap().await;
    let res = ada
        .register("ada@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    create_server(&mut ada).await;

    // Gone from the table, so a lookup would find no session, key the
    // request by the (still open) address window and answer 401. The gate
    // goes by its recent lookup instead and refuses without a query.
    sqlx::query("DELETE FROM sessions")
        .execute(&pool)
        .await
        .unwrap();
    let denied = ada
        .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
        .await;
    assert_eq!(
        denied.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        denied.body
    );
}

/// New groups and bulk reads each have a limit of their own per account: the
/// last one allowed passes, the next is refused until the window ends, and
/// nobody else's allowance shrinks.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn group_changes_and_bulk_reads_are_limited_per_account(pool: PgPool) {
    let state = state_with(pool, &[]);
    let mut ada = Client::from_state(state.clone());
    let mut bob = Client::from_state(state.clone());
    for (client, email) in [(&mut ada, "ada@example.com"), (&mut bob, "bob@example.com")] {
        client.bootstrap().await;
        let res = client.register(email, "test-pass-123", "Someone").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let group = json!({ "user_ids": [Uuid::new_v4(), Uuid::new_v4()] });
    for (bucket, max, window, method, path, body) in [
        ("group", 20, 3600, Method::POST, "/api/dms/groups", group),
        (
            "read_bulk",
            20,
            60,
            Method::PUT,
            "/api/messages/read-all",
            json!({}),
        ),
    ] {
        for _ in 1..max {
            state
                .limiter
                .hit(bucket, ada.user_id(), max, Duration::from_secs(window))
                .unwrap();
        }
        let res = ada.send(method.clone(), path, Some(body.clone())).await;
        assert_ne!(res.status, StatusCode::TOO_MANY_REQUESTS, "{bucket}");
        let res = ada.send(method.clone(), path, Some(body.clone())).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS, "{bucket}");
        assert_eq!(res.body["error"], "rate_limited");
        let left = res.body["retry_after"].as_u64().unwrap();
        assert!((window - 30..=window).contains(&left), "{bucket}: {left}");
        let res = bob.send(method, path, Some(body)).await;
        assert_ne!(res.status, StatusCode::TOO_MANY_REQUESTS, "{bucket}");
        let counted = format!("gelabber_rate_limited_total{{bucket=\"{bucket}\"}} 1");
        assert!(state.metrics.render().contains(&counted), "{counted}");
    }
}
