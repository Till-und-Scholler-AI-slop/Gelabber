//! A server's rules (GEL-160): writing them, accepting them, what a member
//! who has not cannot do, and who is never asked.

use crate::common::{self, create_server, invite, registered as user};
use crate::directory::answer;
use crate::moderation::{lift, time_out};
use crate::safety_raid::{
    assert_refused, channel, id, join, media_ticket, member_of, post, preview, put_safety, react,
    set_role, state, view,
};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;

use common::{Client, Response, ws};

const REFUSED: &str = "rules_not_accepted";

async fn patch(client: &mut Client, server_id: &str, body: Value) -> Response {
    client
        .send(
            Method::PATCH,
            &format!("/api/servers/{server_id}"),
            Some(body),
        )
        .await
}

/// The server has these rules, and new members must accept them.
async fn write_rules(owner: &mut Client, server_id: &str) {
    let res = patch(owner, server_id, json!({ "rules_text": "Seid nett." })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["rules"]["required"], true, "{}", res.body);
}

async fn accept(client: &mut Client, server_id: &str, version: i64) -> Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/rules/accept"),
            Some(json!({ "version": version })),
        )
        .await
}

async fn ask_again(client: &mut Client, server_id: &str) -> Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/rules/ask-again"),
            None,
        )
        .await
}

async fn needs_rules(client: &mut Client, server_id: &str) -> Value {
    view(client, server_id).await["needs_rules"].clone()
}

async fn assert_writes(client: &mut Client, text: &str, who: &str) {
    let res = post(client, text, "Hallo").await;
    assert_eq!(res.status, StatusCode::CREATED, "{who}: {}", res.body);
}

/// Written with `manage_server` by a message's rules but up to 4000
/// characters, read by every member and by nobody before joining, and logged
/// without the text. New rules must be accepted unless the edit says
/// otherwise, and without a text nothing must.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_rules_are_written_with_the_server_and_read_by_its_members(pool: PgPool) {
    let state = state(pool);
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut cara = user(&state, "cara@example.com", "Cara").await;
    let server_id = id(&create_server(&mut owner, "Team").await);
    member_of(&mut owner, &mut bob, &server_id).await;

    let seen = view(&mut bob, &server_id).await;
    assert_eq!(seen["rules"], Value::Null);
    assert_eq!(seen["needs_rules"], false);
    let res = patch(&mut bob, &server_id, json!({ "rules_text": "Meine" })).await;
    assert_refused(&res, "forbidden", "a plain member");
    for (body, field, code) in [
        (
            json!({ "rules_text": "ä".repeat(4001) }),
            "rules_text",
            "too_long",
        ),
        (json!({ "rules_text": "a\u{0}b" }), "rules_text", "invalid"),
        (
            json!({ "rules_required": true }),
            "rules_required",
            "invalid",
        ),
    ] {
        let res = patch(&mut owner, &server_id, body).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"][field], code, "{}", res.body);
    }

    let longest = "ä".repeat(4000);
    let res = patch(&mut owner, &server_id, json!({ "rules_text": longest })).await;
    assert_eq!(
        res.body["rules"],
        json!({ "text": longest, "required": true, "version": 0 }),
        "{}",
        res.body
    );
    let res = patch(&mut owner, &server_id, json!({ "rules_required": false })).await;
    assert_eq!(res.body["rules"]["required"], false, "{}", res.body);
    let res = patch(
        &mut owner,
        &server_id,
        json!({ "rules_text": " # Regeln\r\n**Seid nett.**\n" }),
    )
    .await;
    let rules = json!({ "text": "# Regeln\n**Seid nett.**", "required": false, "version": 0 });
    assert_eq!(res.body["rules"], rules, "a new text leaves the switch");
    assert_eq!(view(&mut bob, &server_id).await["rules"], rules);

    let code = invite(&mut owner, &server_id).await;
    let before = preview(&mut cara, &code).await;
    assert_eq!(before.status, StatusCode::OK, "{}", before.body);
    assert!(
        !before.body.to_string().contains("Seid nett"),
        "{}",
        before.body
    );

    let res = patch(&mut owner, &server_id, json!({ "rules_required": true })).await;
    assert_eq!(res.body["rules"]["required"], true, "{}", res.body);
    let res = patch(&mut owner, &server_id, json!({ "rules_text": "" })).await;
    assert_eq!(res.body["rules"], Value::Null, "{}", res.body);
    // Written anew, they have to be accepted again by who joins from now on.
    write_rules(&mut owner, &server_id).await;

    let log = crate::server_audit::entries(&mut owner, &server_id, "server").await;
    let changes: Vec<&Value> = log.iter().rev().map(|entry| &entry["changes"]).collect();
    let text = json!({ "old": null, "new": null });
    let switch = |on: bool| json!({ "old": !on, "new": on });
    assert_eq!(
        changes,
        [
            &json!({ "rules_text": text, "rules_required": switch(true) }),
            &json!({ "rules_required": switch(false) }),
            &json!({ "rules_text": text }),
            &json!({ "rules_required": switch(true) }),
            &json!({ "rules_text": text, "rules_required": switch(false) }),
            &json!({ "rules_text": text, "rules_required": switch(true) }),
        ],
        "{log:?}"
    );
}

/// Who joins reads the server but neither writes, reacts, sends files nor
/// joins voice until they accept, whatever role they hold; their flags stay
/// granted. The owner and who was there before are not asked.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_newcomer_takes_part_only_after_accepting(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut cara = user(&state, "cara@example.com", "Cara").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text, voice) = (
        id(&server),
        channel(&server, "text"),
        channel(&server, "voice"),
    );
    member_of(&mut owner, &mut bob, &server_id).await;
    write_rules(&mut owner, &server_id).await;
    for (client, who) in [(&mut owner, "the owner"), (&mut bob, "a member of before")] {
        assert_eq!(needs_rules(client, &server_id).await, false, "{who}");
        assert_writes(client, &text, who).await;
    }

    let code = invite(&mut owner, &server_id).await;
    let joined = join(&mut cara, &code).await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(joined.body["needs_rules"], true, "{}", joined.body);
    let cara_id = cara.user_id().to_owned();
    set_role(
        &mut owner,
        &server_id,
        &cara_id,
        Some(json!(["administrator"])),
    )
    .await;

    let history = cara
        .send(Method::GET, &format!("/api/channels/{text}/messages"), None)
        .await;
    assert_eq!(history.status, StatusCode::OK, "they read");
    let message = history.body["messages"][0]["id"].as_str().unwrap();
    let res = post(&mut cara, &text, "Hallo").await;
    assert_refused(&res, REFUSED, "send");
    assert_eq!(
        res.body["message"],
        "Accept the rules of this server to take part."
    );
    assert_refused(&react(&mut cara, message).await, REFUSED, "react");
    assert_refused(&media_ticket(&mut cara, &voice).await, REFUSED, "ticket");
    let file = json!({ "filename": "a.txt", "content_type": "text/plain", "size": 1 });
    let res = cara
        .send(
            Method::POST,
            &format!("/api/channels/{text}/attachments"),
            Some(file),
        )
        .await;
    assert_refused(&res, REFUSED, "file");
    let mut tablet = ws::connect(addr, &cara).await;
    let sig_join = json!({ "op": "sig", "t": "j", "s": server_id, "c": voice });
    ws::send(&mut tablet, sig_join.clone()).await;
    let err = ws::until(&mut tablet, |f| f["op"] == "err").await;
    // A code that every client knows, or it waits for ever.
    assert_eq!(
        (&err["e"], &err["r"]),
        (&json!("forbidden"), &json!(REFUSED)),
        "{err}"
    );
    let seen = view(&mut cara, &server_id).await;
    assert!(
        seen["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("send_messages")),
        "the grant stays: {seen}"
    );
    let listed = cara.send(Method::GET, "/api/servers", None).await;
    assert_eq!(listed.body[0]["needs_rules"], true, "{}", listed.body);

    let res = accept(&mut cara, &server_id, 0).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let told = ws::until(&mut tablet, |f| f["op"] == "ra").await;
    assert_eq!(told["s"], server_id.as_str(), "the other devices hear");
    assert_eq!(needs_rules(&mut cara, &server_id).await, false);
    assert_writes(&mut cara, &text, "after accepting").await;
    assert_eq!(react(&mut cara, message).await.status, StatusCode::OK);
    let ticket = media_ticket(&mut cara, &voice).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    ws::send(&mut tablet, sig_join).await;
    ws::until(&mut tablet, |f| f["op"] == "sig" && f["t"] == "j").await;

    // A new membership is asked anew.
    let res = cara
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/leave"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let joined = join(&mut cara, &code).await;
    assert_eq!(joined.body["needs_rules"], true, "{}", joined.body);
}

/// Being let in after a request to join (GEL-153) does not stand in for
/// accepting the rules.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_accepted_request_still_leads_to_the_rules(pool: PgPool) {
    let state = state(pool);
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut cara = user(&state, "cara@example.com", "Cara").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    member_of(&mut owner, &mut bob, &server_id).await;
    write_rules(&mut owner, &server_id).await;
    let res = patch(&mut owner, &server_id, json!({ "join_approval": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Bob may not let people in, so their link leads to a request.
    let code = invite(&mut bob, &server_id).await;
    let res = cara
        .send(
            Method::POST,
            &format!("/api/invites/{code}/request"),
            Some(json!({ "message": "" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let cara_id = cara.user_id().parse().unwrap();
    let res = answer(&mut owner, server_id.parse().unwrap(), cara_id, "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    assert_eq!(needs_rules(&mut cara, &server_id).await, true);
    assert_refused(&post(&mut cara, &text, "Hallo").await, REFUSED, "send");
    let res = accept(&mut cara, &server_id, 0).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_writes(&mut cara, &text, "after accepting").await;
}

/// "Ask everyone again" is the owner's alone and reaches everybody else. An
/// answer to the rules of before does not count. The log names it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_asks_everyone_again(pool: PgPool) {
    let state = state(pool.clone());
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    member_of(&mut owner, &mut bob, &server_id).await;
    let bob_id = bob.user_id().to_owned();
    set_role(
        &mut owner,
        &server_id,
        &bob_id,
        Some(json!(["manage_server"])),
    )
    .await;
    let res = ask_again(&mut owner, &server_id).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "no rules to accept");

    write_rules(&mut owner, &server_id).await;
    let res = ask_again(&mut bob, &server_id).await;
    assert_refused(&res, "forbidden", "manage_server is not enough");
    let res = patch(&mut bob, &server_id, json!({ "rules_text": "Neu" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        needs_rules(&mut bob, &server_id).await,
        false,
        "a new text asks nobody"
    );

    let res = ask_again(&mut owner, &server_id).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "text": "Neu", "required": true, "version": 1 })
    );
    assert_eq!(needs_rules(&mut owner, &server_id).await, false);
    assert_writes(&mut owner, &text, "the owner").await;
    assert_refused(&post(&mut bob, &text, "x").await, REFUSED, "Bob");
    let res = accept(&mut bob, &server_id, 0).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["version"], "outdated", "{}", res.body);
    assert_eq!(needs_rules(&mut bob, &server_id).await, true);
    for _ in 0..2 {
        let res = accept(&mut bob, &server_id, 1).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    assert_writes(&mut bob, &text, "Bob after accepting").await;

    let log = crate::server_audit::entries(&mut owner, &server_id, "server").await;
    assert_eq!(log[0]["action"], "server.rules_ask_again", "{log:?}");
    assert_eq!(log[0]["actor"]["id"], owner.user_id(), "{log:?}");
}

/// Switching the requirement off lets everybody take part at once. Switched
/// on again it asks nobody who joined meanwhile, but still who had not
/// accepted before.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn switching_the_requirement_off_lifts_the_restriction(pool: PgPool) {
    let state = state(pool);
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let mut cara = user(&state, "cara@example.com", "Cara").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    write_rules(&mut owner, &server_id).await;
    member_of(&mut owner, &mut bob, &server_id).await;
    assert_refused(&post(&mut bob, &text, "x").await, REFUSED, "Bob");

    let res = patch(&mut owner, &server_id, json!({ "rules_required": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_writes(&mut bob, &text, "without the requirement").await;
    member_of(&mut owner, &mut cara, &server_id).await;

    let res = patch(&mut owner, &server_id, json!({ "rules_required": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_writes(&mut cara, &text, "joined while nothing was required").await;
    assert_refused(&post(&mut bob, &text, "x").await, REFUSED, "Bob again");
}

/// A timeout answers first, then the rules, then the waiting period.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_rules_answer_between_a_timeout_and_the_waiting_period(pool: PgPool) {
    let state = state(pool);
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    write_rules(&mut owner, &server_id).await;
    let res = put_safety(&mut owner, &server_id, json!({ "wait_minutes": 10 })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    member_of(&mut owner, &mut bob, &server_id).await;
    let hour = json!({ "seconds": 3600 });
    let res = time_out(&mut owner, &server_id, bob.user_id(), hour).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    assert_refused(&post(&mut bob, &text, "x").await, "timed_out", "timeout");
    let res = lift(&mut owner, &server_id, bob.user_id()).await;
    assert!(res.status.is_success(), "{}", res.body);
    assert_refused(&post(&mut bob, &text, "x").await, REFUSED, "rules");
    let res = accept(&mut bob, &server_id, 0).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_refused(&post(&mut bob, &text, "x").await, "waiting_period", "wait");
}

/// Asking again leaves a running call alone: the seat stays through the
/// server's rechecks, its microphone and its next media ticket work, and a
/// permission taken away still ends it. Another channel is a new join.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn asking_again_does_not_cut_a_running_call(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut owner, "Team").await;
    let (server_id, voice) = (id(&server), channel(&server, "voice"));
    let sid: uuid::Uuid = server_id.parse().unwrap();
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/channels"),
            Some(json!({ "name": "Küche", "kind": "voice" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let kitchen = id(&res.body);
    member_of(&mut owner, &mut bob, &server_id).await;
    write_rules(&mut owner, &server_id).await;

    let mut socket = ws::connect(addr, &bob).await;
    let sig = |t: &str, c: &str| json!({ "op": "sig", "t": t, "s": server_id, "c": c });
    ws::send(&mut socket, sig("j", &voice)).await;
    ws::until(&mut socket, |f| f["op"] == "sig" && f["t"] == "j").await;
    let res = ask_again(&mut owner, &server_id).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Every socket of the server checks its access again.
    state
        .gateway
        .announce_recheck(gelabber_api::gateway::Recheck::Server(sid))
        .await;

    let mut publish = sig("p", &voice);
    publish["k"] = json!("a");
    ws::send(&mut socket, publish).await;
    ws::until(&mut socket, |f| f["op"] == "sig" && f["t"] == "p").await;
    let ticket = media_ticket(&mut bob, &voice).await;
    assert_eq!(ticket.status, StatusCode::OK, "{}", ticket.body);
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
    let res = media_ticket(&mut bob, &kitchen).await;
    assert_refused(&res, REFUSED, "another channel");
    ws::send(&mut socket, sig("j", &kitchen)).await;
    let err = ws::until(&mut socket, |f| f["op"] == "err").await;
    assert_eq!(err["r"], REFUSED, "{err}");
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);

    let res = patch(
        &mut owner,
        &server_id,
        json!({ "member_permissions": ["view_channels", "send_messages"] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
}

/// Neither side of a handover is locked out: the former owner never had to
/// accept, and an owner never has to.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_handover_asks_neither_owner(pool: PgPool) {
    let state = state(pool);
    let mut ada = user(&state, "ada@example.com", "Ada").await;
    let mut bob = user(&state, "bob@example.com", "Bob").await;
    let server = create_server(&mut ada, "Team").await;
    let (server_id, text) = (id(&server), channel(&server, "text"));
    write_rules(&mut ada, &server_id).await;
    let res = ask_again(&mut ada, &server_id).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    member_of(&mut ada, &mut bob, &server_id).await;
    assert_eq!(needs_rules(&mut bob, &server_id).await, true);

    let res = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/transfer"),
            Some(json!({ "user_id": bob.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_writes(&mut ada, &text, "the former owner").await;
    assert_writes(&mut bob, &text, "the new owner").await;
}
