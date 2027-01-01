//! "New members need approval" (GEL-153): invite links lead to a request to
//! join, independent of the server directory.

use crate::common::{self, registered};
use crate::directory::{
    answer, ask, create_server, directory_state, get_listing, make_moderator, own_requests, patch,
    put_listing, queue, request_rows, withdraw,
};
use crate::roles::{Ranked, owner_role, ranked, roles_of, set_roles, user};
use crate::server_audit::entries;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

async fn link(client: &mut Client, server: Uuid, body: Value) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

fn code(link: &Value) -> &str {
    link["code"].as_str().unwrap()
}

async fn join(client: &mut Client, code: &str) -> common::Response {
    client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await
}

async fn request(client: &mut Client, code: &str, message: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/invites/{code}/request"),
            Some(json!({ "message": message })),
        )
        .await
}

async fn preview(client: &mut Client, code: &str) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

async fn needs_approval(anonymous: &mut Client, code: &str) -> bool {
    let res = anonymous
        .send(Method::GET, &format!("/api/invites/{code}/public"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body.get("approval").is_none(), "{}", res.body);
    res.body["needs_approval"].as_bool().unwrap()
}

async fn approval(owner: &mut Client, server: Uuid, on: bool) {
    let res = patch(owner, server, json!({ "join_approval": on })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["join_approval"], on);
}

fn assert_error(res: &common::Response, status: StatusCode, code: &str) {
    assert_eq!(res.status, status, "{}", res.body);
    assert_eq!(res.body["error"], code);
}

fn id_of(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

/// The code of a link of Cara's, who holds no role, on a server that asks
/// for approval.
async fn members_link(r: &mut Ranked, body: Value) -> String {
    approval(&mut r.owner, r.sid, true).await;
    code(&link(&mut r.cara, r.sid, body).await).to_owned()
}

/// `servers` runs with the directory off, so all of this does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_members_link_leads_to_a_request_with_the_directory_off(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let before = code(&link(&mut r.cara, sid, json!({})).await).to_owned();
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    let mut anonymous = Client::new(pool.clone());
    assert_eq!(preview(&mut dora, &before).await["approval"], Value::Null);
    assert!(!needs_approval(&mut anonymous, &before).await);

    let asked = json!({
        "join_approval": true,
        "join_request_prompt": " Woher kennst du uns? ",
        "join_message_required": true,
    });
    let res = patch(&mut r.owner, sid, asked).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["join_request_prompt"], "Woher kennst du uns?");
    // The link is older than the setting, which counts all the same.
    assert!(needs_approval(&mut anonymous, &before).await);
    assert_eq!(
        preview(&mut dora, &before).await["approval"],
        json!({
            "request_prompt": "Woher kennst du uns?",
            "message_required": true,
            "request": null,
            "retry_at": null,
        })
    );
    let refused = join(&mut dora, &before).await;
    assert_error(&refused, StatusCode::CONFLICT, "join_request_required");

    let res = request(&mut dora, &before, " ").await;
    assert_eq!(res.body["fields"], json!({ "message": "required" }));
    let res = request(&mut dora, &before, "Von Cara").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body, json!({ "request": "pending" }));
    let again = request(&mut dora, &before, "Noch mal").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(
        preview(&mut dora, &before).await["approval"]["request"],
        "pending"
    );
    assert_eq!(own_requests(&mut dora).await[0]["state"], "pending");

    let waiting = queue(&mut r.owner, sid).await.body;
    assert_eq!(waiting.as_array().unwrap().len(), 1, "{waiting}");
    assert_eq!(waiting[0]["message"], "Von Cara");
    assert_eq!(
        waiting[0]["invite"],
        json!({ "code": before, "by": { "id": r.cara.user_id(), "name": "Cara" } })
    );

    let res = withdraw(&mut dora, sid).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = request(&mut dora, &before, "Doch").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = answer(&mut r.owner, sid, id_of(&dora), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let seen = preview(&mut dora, &before).await;
    assert_eq!(seen["member"], true);
    assert_eq!(seen["approval"], Value::Null);
}

/// Who may let people in does so by their link, as long as they may.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_admits_directly_while_its_creator_may_let_people_in(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let (sid, bob_id) = (r.sid, id_of(&r.bob));
    approval(&mut r.owner, sid, true).await;
    let owners = link(&mut r.owner, sid, json!({})).await;
    let bobs = link(&mut r.bob, sid, json!({})).await;
    assert_eq!(owners["admits_directly"], true);
    // `manage_server` alone lets nobody in.
    assert_eq!(bobs["admits_directly"], false);
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    assert_error(
        &join(&mut dora, code(&bobs)).await,
        StatusCode::CONFLICT,
        "join_request_required",
    );
    let res = join(&mut dora, code(&owners)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let lead = r.lead.clone();
    let res = set_roles(&mut r.owner, sid, bob_id, json!([lead])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let listed = async |client: &mut Client| -> Vec<(String, bool)> {
        let res = client
            .send(Method::GET, &format!("/api/servers/{sid}/invites"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        let rows = res.body.as_array().unwrap().clone();
        rows.iter()
            .map(|row| {
                (
                    code(row).to_owned(),
                    row["admits_directly"].as_bool().unwrap(),
                )
            })
            .collect()
    };
    let bobs = code(&bobs).to_owned();
    assert!(
        listed(&mut r.owner).await.contains(&(bobs.clone(), true)),
        "Bob moderates now"
    );
    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    assert_eq!(preview(&mut emil, &bobs).await["approval"], Value::Null);
    let res = join(&mut emil, &bobs).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Bob leaves; his roles go with him.
    let res = r
        .bob
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(listed(&mut r.owner).await.contains(&(bobs.clone(), false)));
    let mut finn = user(&pool, "finn@example.com", "Finn").await;
    assert_error(
        &join(&mut finn, &bobs).await,
        StatusCode::CONFLICT,
        "join_request_required",
    );
    let res = request(&mut finn, &bobs, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

/// Bob's link gives a role. Dora gets it, and the link counts as used, when
/// she is let in, not when she asks.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn acceptance_redeems_the_link(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let (sid, regulars) = (r.sid, r.regulars.clone());
    approval(&mut r.owner, sid, true).await;
    let made = link(
        &mut r.bob,
        sid,
        json!({ "role_ids": [regulars], "max_uses": 1 }),
    )
    .await;
    let code = code(&made).to_owned();
    let uses = async || -> i32 {
        sqlx::query_scalar("SELECT uses FROM invites WHERE code = $1")
            .bind(&code)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    for person in [&mut dora, &mut emil] {
        let res = request(person, &code, "").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    assert_eq!(uses().await, 0);

    let res = answer(&mut r.owner, sid, id_of(&dora), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(uses().await, 1);
    assert_eq!(
        roles_of(&mut r.owner, sid, dora.user_id()).await,
        json!([regulars])
    );
    let joins = r
        .owner
        .send(
            Method::GET,
            &format!("/api/servers/{sid}/members/joins"),
            None,
        )
        .await
        .body;
    let dora_id = dora.user_id().to_owned();
    let row = joins
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["user_id"] == dora_id)
        .unwrap();
    assert_eq!(
        *row,
        json!({
            "user_id": dora_id, "via": "invite", "invite_code": code,
            "invited_by": { "id": r.bob.user_id(), "name": "Bob" },
        })
    );

    // The link is used up by now; Emil's request stands all the same.
    let mut finn = user(&pool, "finn@example.com", "Finn").await;
    let late = request(&mut finn, &code, "").await;
    assert_eq!(late.body["error"], "invite_invalid", "{}", late.body);
    let res = answer(&mut r.owner, sid, id_of(&emil), "accept").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        roles_of(&mut r.owner, sid, emil.user_id()).await,
        json!([regulars])
    );
}

/// What the link gives is asked again on acceptance.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_revoked_or_outranked_meanwhile_gives_no_roles(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let (sid, regulars) = (r.sid, r.regulars.clone());
    approval(&mut r.owner, sid, true).await;
    let roles = json!({ "role_ids": [regulars] });
    let revoked = link(&mut r.bob, sid, roles.clone()).await;
    let kept = link(&mut r.bob, sid, roles).await;
    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    for (person, link) in [(&mut dora, &revoked), (&mut emil, &kept)] {
        let res = request(person, code(link), "").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let path = format!("/api/invites/{}", code(&revoked));
    let res = r.owner.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let bob_id = id_of(&r.bob);
    let res = set_roles(&mut r.owner, sid, bob_id, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    for person in [&dora, &emil] {
        let res = answer(&mut r.owner, sid, id_of(person), "accept").await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
        assert_eq!(
            roles_of(&mut r.owner, sid, person.user_id()).await,
            json!([])
        );
    }
}

/// A request through a link follows the rules of one from the directory.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn bans_blocked_names_pauses_and_declines_hold_for_links(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let link = members_link(&mut r, json!({})).await;
    let mut dora = user(&pool, "dora@example.com", "Dora").await;

    let safety = format!("/api/servers/{sid}/safety");
    let words = async |owner: &mut Client, words: Value| {
        let body = json!({ "blocked_name_words": words });
        let res = owner.send(Method::PUT, &safety, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };
    words(&mut r.owner, json!(["dora"])).await;
    let res = request(&mut dora, &link, "").await;
    assert_eq!(res.body["error"], "name_blocked", "{}", res.body);
    words(&mut r.owner, json!([])).await;

    let pause = format!("/api/servers/{sid}/joins-pause");
    let res = r
        .owner
        .send(Method::PUT, &pause, Some(json!({ "hours": 1 })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = request(&mut dora, &link, "").await;
    assert_eq!(res.body["error"], "joins_paused", "{}", res.body);
    let res = r.owner.send(Method::DELETE, &pause, None).await;
    assert!(res.status.is_success(), "{}", res.body);
    assert!(request_rows(&pool, sid).await.is_empty());

    let res = request(&mut dora, &link, "").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = answer(&mut r.owner, sid, id_of(&dora), "decline").await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let seen = preview(&mut dora, &link).await["approval"].clone();
    assert_eq!(seen["request"], "declined");
    assert!(seen["retry_at"].is_string(), "{seen}");
    let again = request(&mut dora, &link, "").await;
    assert_error(&again, StatusCode::CONFLICT, "join_request_declined");
    // Nothing of the link outlives the decision.
    let kept: (Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT invite_code, invited_by FROM server_join_requests WHERE server_id = $1",
    )
    .bind(sid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kept, (None, None));

    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    sqlx::query("INSERT INTO server_bans (server_id, user_id, banned_by) VALUES ($1, $2, $3)")
        .bind(sid)
        .bind(id_of(&emil))
        .bind(id_of(&r.owner))
        .execute(&pool)
        .await
        .unwrap();
    let res = request(&mut emil, &link, "").await;
    assert_error(&res, StatusCode::FORBIDDEN, "banned");
    let res = request(&mut r.cara, &link, "").await;
    assert_error(&res, StatusCode::CONFLICT, "already_member");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_sets_the_approval_and_it_is_logged(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let admins = owner_role(&mut r.owner, sid, "Admins", json!(["administrator"])).await;
    let bob_id = id_of(&r.bob);
    let res = set_roles(&mut r.owner, sid, bob_id, json!([admins])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for body in [
        json!({ "join_approval": true }),
        json!({ "join_request_prompt": "Wer?" }),
        json!({ "join_message_required": true }),
    ] {
        let res = patch(&mut r.bob, sid, body).await;
        assert_error(&res, StatusCode::FORBIDDEN, "forbidden");
    }
    let res = patch(
        &mut r.owner,
        sid,
        json!({ "join_request_prompt": "x".repeat(201) }),
    )
    .await;
    assert_eq!(res.body["fields"]["join_request_prompt"], "too_long");

    for _ in 0..2 {
        approval(&mut r.owner, sid, true).await;
    }
    let log = entries(&mut r.owner, &sid.to_string(), "server").await;
    let logged: Vec<&Value> = log
        .iter()
        .filter(|entry| entry["action"] == "server.update")
        .map(|entry| &entry["changes"])
        .collect();
    assert_eq!(
        logged,
        [&json!({ "join_approval": { "old": false, "new": true } })]
    );
}

/// With the approval on, an open listing takes requests only. Its own choice
/// stays stored and counts again afterwards.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_approval_overrides_an_open_listing(pool: PgPool) {
    let state = directory_state(pool.clone());
    let mut ada = registered(&state, "ada@example.test", "Ada").await;
    let mut mo = registered(&state, "mo@example.test", "Mo").await;
    let mut lena = registered(&state, "lena@example.test", "Lena").await;
    let mut tom = registered(&state, "tom@example.test", "Tom").await;
    let sid = create_server(&mut ada, "Filmclub").await;
    let open = json!({
        "listed": true, "description": "Kino.", "language": "de", "topic": "art",
        "join_mode": "open",
    });
    let res = put_listing(&mut ada, sid, open).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let from_mo = code(&link(&mut ada, sid, json!({})).await).to_owned();
    assert_eq!(join(&mut mo, &from_mo).await.status, StatusCode::OK);
    make_moderator(&pool, sid, id_of(&mo)).await;
    let shown = async |client: &mut Client| -> Value {
        let path = format!("/api/directory/listings/{sid}");
        client.send(Method::GET, &path, None).await.body
    };
    // What the server's members read about strangers (GEL-168).
    let told = async |client: &mut Client| -> Value {
        let path = format!("/api/servers/{sid}");
        client.send(Method::GET, &path, None).await.body["directory_join_mode"].clone()
    };
    assert_eq!(shown(&mut lena).await["join_mode"], "open");
    assert_eq!(told(&mut mo).await, "open");

    approval(&mut ada, sid, true).await;
    assert_eq!(shown(&mut lena).await["join_mode"], "request");
    assert_eq!(told(&mut mo).await, "request");
    assert_eq!(get_listing(&mut ada, sid).await.body["join_mode"], "open");
    let direct = format!("/api/directory/listings/{sid}/join");
    let res = lena.send(Method::POST, &direct, None).await;
    assert_error(&res, StatusCode::CONFLICT, "join_request_required");
    let res = ask(&mut lena, sid, "Hallo").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let waiting = queue(&mut mo, sid).await.body;
    assert_eq!(waiting[0]["invite"], Value::Null, "{waiting}");

    // Off again: the request waits on, and joining is open as before.
    approval(&mut ada, sid, false).await;
    assert_eq!(request_rows(&pool, sid).await.len(), 1);
    assert_eq!(shown(&mut lena).await["join_mode"], "open");
    assert_eq!(told(&mut mo).await, "open");
    let res = tom.send(Method::POST, &direct, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}
