//! Operator measures with a reason, an end date and a contact (GEL-176):
//! the people a block, delisting or disabling affects read why, until when
//! and whom to ask, in their client and in a mail, and a measure with an
//! end date ends on its own.

use crate::common;

use std::collections::HashSet;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use gelabber_api::config::OperatorContact;
use gelabber_api::mail::{Mailer, Sent};
use gelabber_api::operator::measure;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

const PASSWORD: &str = "correct horse";
const LENA: &str = "lena@example.test";
const TOM: &str = "tom@example.test";
const BEN: &str = "ben@example.test";
const MIA: &str = "mia@example.test";
const UNTIL: &str = "2099-01-31T23:00:00Z";
const ABUSE: &str = "abuse@example.org";

/// Lena is the operator; Redis is live for blocking, which ends seats.
fn measure_state(pool: PgPool) -> AppState {
    let mut state = common::ws_state(pool);
    state.operators = Arc::new(HashSet::from([LENA.to_owned()]));
    state.operator_contact = Some(OperatorContact::Mail(ABUSE.to_owned()));
    state
}

async fn registered(state: &AppState, email: &str, name: &str) -> Client {
    let mut client = Client::from_state(state.clone());
    client.bootstrap().await;
    let res = client.register(email, PASSWORD, name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// The same browser (cookies, CSRF token) against another state.
fn moved(client: &Client, state: &AppState) -> Client {
    let mut moved = Client::from_state(state.clone());
    moved.jar = client.jar.clone();
    moved.csrf = client.csrf.clone();
    moved.user_id = client.user_id.clone();
    moved
}

/// A server of `owner` and an invite code to it.
async fn server_of(owner: &mut Client, name: &str) -> (String, String) {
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
    (id, invite.body["code"].as_str().unwrap().to_owned())
}

async fn join(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// `POST /api/operator/servers/{id}/{action}` or `.../accounts/{id}/{action}`.
async fn act(op: &mut Client, target: &str, action: &str, body: Option<Value>) -> common::Response {
    let area = if matches!(action, "disable" | "enable") {
        "accounts"
    } else {
        "servers"
    };
    op.send(
        Method::POST,
        &format!("/api/operator/{area}/{target}/{action}"),
        body,
    )
    .await
}

/// The caller's entry for `server` in `GET /api/servers`.
async fn listed(client: &mut Client, server: &str) -> Value {
    let res = client.send(Method::GET, "/api/servers", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == server)
        .cloned()
        .unwrap_or_else(|| panic!("{server} not in {}", res.body))
}

async fn listing(client: &mut Client, server: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server}/listing"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

/// Rows of `operator_audit` as (operator_id, operator_email, action, detail).
async fn audit(pool: &PgPool) -> Vec<(Option<Uuid>, String, String, Value)> {
    sqlx::query_as(
        "SELECT operator_id, operator_email, action, detail FROM operator_audit ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn mails(mailer: &Mailer, count: usize) -> Vec<Sent> {
    let sent = common::settled_mails(mailer).await;
    assert_eq!(sent.len(), count, "{sent:#?}");
    sent
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_measure_needs_a_reason_and_an_end_after_now(pool: PgPool) {
    let state = measure_state(pool.clone());
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let (abend, _) = server_of(&mut tom, "Abend").await;
    let tom_id = tom.user_id().to_owned();

    for (target, action) in [
        (abend.as_str(), "block"),
        (abend.as_str(), "delist"),
        (tom_id.as_str(), "disable"),
    ] {
        for (body, field, code) in [
            (json!({}), "reason", "required"),
            (
                json!({ "reason": " ", "until": UNTIL }),
                "reason",
                "required",
            ),
            (json!({ "reason": "x".repeat(501) }), "reason", "too_long"),
            (
                json!({ "reason": "Spam", "until": "morgen" }),
                "until",
                "invalid",
            ),
            (
                json!({ "reason": "Spam", "until": 4_000_000_000_u64 }),
                "until",
                "invalid",
            ),
            (
                json!({ "reason": "Spam", "until": "2020-01-01T00:00:00Z" }),
                "until",
                "past",
            ),
        ] {
            let res = act(&mut lena, target, action, Some(body.clone())).await;
            assert_eq!(
                res.status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{action} {body}: {}",
                res.body
            );
            assert_eq!(
                res.body["fields"][field], code,
                "{action} {body}: {}",
                res.body
            );
        }
    }
    assert!(audit(&pool).await.is_empty());
    let changed: bool = sqlx::query_scalar(
        "SELECT blocked_at IS NOT NULL OR delisted_at IS NOT NULL \
             OR (SELECT disabled_at IS NOT NULL FROM users WHERE email = $2) \
         FROM servers WHERE id = $1",
    )
    .bind(Uuid::parse_str(&abend).unwrap())
    .bind(TOM)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!changed);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_measure_mails_whom_it_affects_and_replies_reach_the_operators(pool: PgPool) {
    let plain = measure_state(pool.clone());
    let lena = registered(&plain, LENA, "Lena").await;
    let mut tom = registered(&plain, TOM, "Tom").await;
    let ben = registered(&plain, BEN, "Ben").await;
    let (abend, _) = server_of(&mut tom, "Abend").await;
    let (kino, _) = server_of(&mut tom, "Kino").await;
    sqlx::query("UPDATE users SET locale = 'en' WHERE email = $1")
        .bind(BEN)
        .execute(&pool)
        .await
        .unwrap();
    // Mail on from here, so no confirmation mail is in the outbox. Lena's
    // address must be confirmed to stay an operator.
    sqlx::query("UPDATE users SET email_verified_at = now() WHERE email = $1")
        .bind(LENA)
        .execute(&pool)
        .await
        .unwrap();
    let mut state = plain;
    let mailer = Mailer::memory(&url::Url::parse("https://chat.example.org/").unwrap());
    state.mail = Some(mailer.clone());
    let mut lena = moved(&lena, &state);

    let res = act(
        &mut lena,
        &abend,
        "block",
        Some(json!({ "reason": " Betrug ", "until": UNTIL })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["blocked_reason"], "Betrug");
    assert_eq!(res.body["blocked_until"], UNTIL);
    let sent = mails(&mailer, 1).await;
    assert_eq!(sent[0].to, TOM);
    assert_eq!(sent[0].reply_to.as_deref(), Some(ABUSE));
    assert_eq!(sent[0].subject, "Dein Server „Abend“ wurde gesperrt");
    assert!(
        sent[0].body.contains(
            "\n\nGrund: Betrug\nEndet am: 31.01.2099, 23:00 UTC\n\n\
             Wende dich an den Betreiber: abuse@example.org\n\n\
             Um eine Überprüfung zu bitten, antworte auf diese E-Mail.\n"
        ),
        "{}",
        sent[0].body
    );

    let res = act(
        &mut lena,
        &kino,
        "delist",
        Some(json!({ "reason": "Werbung" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["delisted_reason"], "Werbung");
    assert!(res.body["delisted_until"].is_null(), "{}", res.body);
    // Mails leave in any order: with this one out, the third is Ben's.
    mails(&mailer, 2).await;
    let res = act(
        &mut lena,
        ben.user_id(),
        "disable",
        Some(json!({ "reason": "Spam" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["disabled_reason"], "Spam");
    assert!(res.body["disabled_until"].is_null(), "{}", res.body);
    let sent = mails(&mailer, 3).await;
    assert_eq!(sent[1].to, TOM);
    assert_eq!(
        sent[1].subject,
        "Dein Server „Kino“ ist nicht mehr im Verzeichnis"
    );
    assert!(
        sent[1].body.contains("\n\nGrund: Werbung\n\nWende dich"),
        "{}",
        sent[1].body
    );
    // In the account's language.
    assert_eq!(sent[2].to, BEN);
    assert_eq!(sent[2].reply_to.as_deref(), Some(ABUSE));
    assert_eq!(sent[2].subject, "Your Gelabber account has been blocked");
    assert!(
        sent[2].body.contains(
            "\n\nReason: Spam\n\nContact the operator: abuse@example.org\n\n\
             To ask for a review, reply to this email.\n"
        ),
        "{}",
        sent[2].body
    );

    // Acting again changes nothing and mails nobody.
    for (target, action) in [(&abend, "block"), (&kino, "delist")] {
        let res = act(
            &mut lena,
            target,
            action,
            Some(json!({ "reason": "Nochmal" })),
        )
        .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = act(
        &mut lena,
        ben.user_id(),
        "disable",
        Some(json!({ "reason": "Nochmal" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    mails(&mailer, 3).await;

    // Without a contact the mail names the imprint, and replies go to the
    // first operator address.
    let (spaet, _) = server_of(&mut tom, "Spät").await;
    state.operator_contact = None;
    state.operators = Arc::new(HashSet::from([
        LENA.to_owned(),
        "zoe@example.test".to_owned(),
    ]));
    let mut lena = moved(&lena, &state);
    let res = act(
        &mut lena,
        &spaet,
        "delist",
        Some(json!({ "reason": "Werbung" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let sent = mails(&mailer, 4).await;
    assert_eq!(sent[3].reply_to.as_deref(), Some(LENA));
    assert!(
        sent[3]
            .body
            .contains("Wende dich an den Betreiber: https://chat.example.org/de/impressum\n"),
        "{}",
        sent[3].body
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_end_date_lifts_the_measure_on_its_own(pool: PgPool) {
    let mut state = measure_state(pool.clone());
    state.workers.measure_expiry = None;
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let mut ben = registered(&state, BEN, "Ben").await;
    let (abend, code) = server_of(&mut tom, "Abend").await;
    let (kino, _) = server_of(&mut tom, "Kino").await;
    let (keller, _) = server_of(&mut tom, "Keller").await;
    join(&mut ben, &code).await;
    let until = json!({ "reason": "Spam", "until": UNTIL });
    for (target, action) in [(&abend, "block"), (&kino, "delist")] {
        let res = act(&mut lena, target, action, Some(until.clone())).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    // Without an end date a measure stays.
    let res = act(
        &mut lena,
        &keller,
        "block",
        Some(json!({ "reason": "Spam" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let ben_id = ben.user_id().to_owned();
    let res = act(&mut lena, &ben_id, "disable", Some(until)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["disabled_until"], UNTIL);
    let before = audit(&pool).await.len();

    // Not yet.
    measure::sweep(&state).await.unwrap();
    assert_eq!(audit(&pool).await.len(), before);

    // The end dates pass.
    sqlx::query(
        "UPDATE servers SET blocked_until = now() - interval '1 second' \
         WHERE blocked_until IS NOT NULL",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE servers SET delisted_until = now() WHERE delisted_until IS NOT NULL")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET disabled_until = now() WHERE disabled_until IS NOT NULL")
        .execute(&pool)
        .await
        .unwrap();
    measure::sweep(&state).await.unwrap();

    let rows = audit(&pool).await;
    let lifted: Vec<_> = rows[before..]
        .iter()
        .map(|(id, email, action, detail)| (*id, email.as_str(), action.as_str(), detail.clone()))
        .collect();
    let expired = json!({ "expired": true });
    assert_eq!(
        lifted,
        [
            (None, "system", "servers.unblock", expired.clone()),
            (None, "system", "servers.relist", expired.clone()),
            (None, "system", "accounts.enable", expired),
        ]
    );
    // Again: nothing is left to lift.
    measure::sweep(&state).await.unwrap();
    assert_eq!(audit(&pool).await.len(), rows.len());

    // As after unblock, relist and enable.
    let res = lena.send(Method::GET, "/api/operator/servers", None).await;
    let server = |id: &str| {
        res.body["servers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|server| server["id"] == id)
            .cloned()
            .unwrap()
    };
    let abend_row = server(&abend);
    assert!(abend_row["blocked_at"].is_null(), "{abend_row}");
    assert!(abend_row["blocked_reason"].is_null(), "{abend_row}");
    assert!(abend_row["blocked_until"].is_null(), "{abend_row}");
    let kino_row = server(&kino);
    assert_eq!(kino_row["directory"], "off", "{kino_row}");
    assert!(kino_row["delisted_reason"].is_null(), "{kino_row}");
    assert!(kino_row["delisted_until"].is_null(), "{kino_row}");
    assert!(server(&keller)["blocked_at"].is_string());
    let res = ben.login(BEN, PASSWORD).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = ben
        .send(Method::GET, &format!("/api/servers/{abend}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_read_the_block_and_managers_the_delisting(pool: PgPool) {
    let mut state = measure_state(pool.clone());
    state.directory = true;
    state.operator_contact = Some(OperatorContact::Web("https://example.org/kontakt".into()));
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let mut ben = registered(&state, BEN, "Ben").await;
    let mut mia = registered(&state, MIA, "Mia").await;
    let (abend, abend_code) = server_of(&mut tom, "Abend").await;
    let (kino, kino_code) = server_of(&mut tom, "Kino").await;
    for code in [&abend_code, &kino_code] {
        join(&mut ben, code).await;
        join(&mut mia, code).await;
    }
    // Mia may manage Kino through a role.
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, 'Leitung', 'blue', 1, 0) RETURNING id",
    )
    .bind(Uuid::parse_str(&kino).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(Uuid::parse_str(&kino).unwrap())
    .bind(Uuid::parse_str(mia.user_id()).unwrap())
    .bind(role)
    .execute(&pool)
    .await
    .unwrap();

    let res = act(
        &mut lena,
        &abend,
        "block",
        Some(json!({ "reason": "Betrug", "until": UNTIL })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let block =
        json!({ "reason": "Betrug", "until": UNTIL, "contact": "https://example.org/kontakt" });
    for client in [&mut ben, &mut tom] {
        let entry = listed(client, &abend).await;
        assert_eq!(entry["blocked"], true, "{entry}");
        assert_eq!(entry["block"], block, "{entry}");
        assert!(listed(client, &kino).await["block"].is_null());
    }

    let res = act(
        &mut lena,
        &kino,
        "delist",
        Some(json!({ "reason": "Werbung" })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let delisting =
        json!({ "reason": "Werbung", "until": null, "contact": "https://example.org/kontakt" });
    for client in [&mut tom, &mut mia] {
        let form = listing(client, &kino).await;
        assert_eq!(form["delisted"], true, "{form}");
        assert_eq!(form["delisting"], delisting, "{form}");
    }
    let form = listing(&mut ben, &kino).await;
    assert_eq!(form["delisted"], true, "{form}");
    assert!(form["delisting"].is_null(), "{form}");
    // The owner's save answers the same form.
    let res = tom
        .send(
            Method::PUT,
            &format!("/api/servers/{kino}/listing"),
            Some(json!({
                "listed": false, "description": "", "language": "de", "join_mode": "request",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["delisting"], delisting, "{}", res.body);

    // Lifted, nothing is left to show.
    let res = act(&mut lena, &abend, "unblock", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = act(&mut lena, &kino, "relist", None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let entry = listed(&mut ben, &abend).await;
    assert_eq!(entry["blocked"], false, "{entry}");
    assert!(entry["block"].is_null(), "{entry}");
    assert!(listing(&mut tom, &kino).await["delisting"].is_null());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_disabled_account_learns_why_only_with_its_password(pool: PgPool) {
    let state = measure_state(pool.clone());
    let mut lena = registered(&state, LENA, "Lena").await;
    let mut tom = registered(&state, TOM, "Tom").await;
    let mut ben = registered(&state, BEN, "Ben").await;
    let res = act(
        &mut lena,
        tom.user_id(),
        "disable",
        Some(json!({ "reason": "Spam", "until": UNTIL })),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = tom.login(TOM, PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "account_disabled");
    assert_eq!(res.body["reason"], "Spam");
    assert_eq!(res.body["until"], UNTIL);
    assert_eq!(res.body["contact"], "mailto:abuse@example.org");
    let res = tom.login(TOM, "wrong password").await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "error": "invalid_credentials", "message": res.body["message"] })
    );

    // A disabling from before v0.20 has neither reason nor end date.
    sqlx::query("UPDATE users SET disabled_at = now() WHERE email = $1")
        .bind(BEN)
        .execute(&pool)
        .await
        .unwrap();
    let res = ben.login(BEN, PASSWORD).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "error": "account_disabled",
            "message": res.body["message"],
            "contact": "mailto:abuse@example.org",
        })
    );
}
