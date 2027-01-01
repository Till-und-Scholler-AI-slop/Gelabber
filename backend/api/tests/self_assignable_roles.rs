//! Roles that members pick for themselves (GEL-163): only roles without a
//! flag, and what holding one opens and does not give.

use crate::common::ws::before_marker;
use crate::common::{self, join};
use crate::moderation::{idle_for, prunable, time_out};
use crate::roles::{
    Ranked, access_changed, create_role, duplicate, field, limit, owner_role, patch_role, ranked,
    refused, reorder, role_row, roles_of, set_roles, user, watched,
};
use crate::server_audit::entries;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

/// A role members can pick, created by the owner; its id.
async fn pickable(owner: &mut Client, server: Uuid, name: &str) -> String {
    let res = create_role(
        owner,
        server,
        json!({ "name": name, "color": "green", "self_assignable": true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["self_assignable"], true, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn pick(client: &mut Client, server: Uuid, role: &str) -> common::Response {
    choose(client, Method::PUT, server, role).await
}

async fn drop_role(client: &mut Client, server: Uuid, role: &str) -> common::Response {
    choose(client, Method::DELETE, server, role).await
}

async fn choose(client: &mut Client, method: Method, server: Uuid, role: &str) -> common::Response {
    client
        .send(
            method,
            &format!("/api/servers/{server}/members/me/roles/{role}"),
            None,
        )
        .await
}

async fn detail(client: &mut Client, server: Uuid) -> Value {
    let res = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

fn id_of(client: &Client) -> Uuid {
    client.user_id().parse().unwrap()
}

/// The option and a flag exclude each other, whichever comes second.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_with_a_flag_cannot_be_picked_and_a_pickable_one_gets_none(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        sid,
        lead,
        admin,
        regulars,
        ..
    } = ranked(&pool).await;
    let both = json!({
        "name": "Ansagen", "color": "blue",
        "permissions": ["mention_everyone"], "self_assignable": true
    });
    let res = create_role(&mut owner, sid, both).await;
    assert_eq!(field(&res, "self_assignable"), "permissions");
    let res = patch_role(&mut owner, &admin, json!({ "self_assignable": true })).await;
    assert_eq!(field(&res, "self_assignable"), "permissions");

    // Bob ranks above "Stammgäste" and below "Leitung".
    let res = patch_role(&mut bob, &regulars, json!({ "self_assignable": true })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["self_assignable"], true);
    let bare = json!({ "permissions": [], "self_assignable": true });
    refused(&patch_role(&mut bob, &lead, bare).await, "role_hierarchy");

    // As a client that does not know the option adds a flag.
    let flag = json!({ "permissions": ["manage_messages"] });
    let res = patch_role(&mut owner, &regulars, flag).await;
    assert_eq!(field(&res, "permissions"), "self_assignable");
    assert_eq!(
        role_row(&mut owner, sid, &regulars).await["permissions"],
        json!([])
    );
    let off = json!({ "permissions": ["manage_messages"], "self_assignable": false });
    let res = patch_role(&mut owner, &regulars, off).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_description_is_one_line_of_a_hundred_characters(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let role = r.regulars.clone();
    let longest = "ä".repeat(100);
    for (raw, stored) in [
        ("  Neuigkeiten  ", json!("Neuigkeiten")),
        (longest.as_str(), json!(longest)),
        (" ", Value::Null),
    ] {
        let res = patch_role(&mut r.owner, &role, json!({ "description": raw })).await;
        assert_eq!(res.status, StatusCode::OK, "{raw}: {}", res.body);
        assert_eq!(res.body["description"], stored, "{raw}");
    }
    for (raw, code) in [("a".repeat(101), "too_long"), ("a\nb".into(), "invalid")] {
        let res = patch_role(&mut r.owner, &role, json!({ "description": raw })).await;
        assert_eq!(field(&res, "description"), code, "{raw}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn picking_and_dropping_a_role_opens_and_closes_its_channels(pool: PgPool) {
    let (state, mut owner, mut bob, sid, mut ws) = watched(pool.clone()).await;
    let games = pickable(&mut owner, sid, "Spiele").await;
    access_changed(&mut ws, sid).await;
    let channel: Uuid = detail(&mut owner, sid).await["channels"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    limit(&pool, sid, channel, &[games.parse().unwrap()]).await;
    let sees = |detail: &Value| {
        let channels = detail["channels"].as_array().unwrap();
        channels.iter().any(|c| c["id"] == channel.to_string())
    };
    assert!(!sees(&detail(&mut bob, sid).await));
    let bob_id = id_of(&bob);

    let res = pick(&mut bob, sid, &games).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!({ "user_id": bob_id, "role_ids": [games] }));
    access_changed(&mut ws, sid).await;
    assert!(sees(&detail(&mut bob, sid).await));

    // The same again changes nothing and sends nothing.
    let res = pick(&mut bob, sid, &games).await;
    assert_eq!(res.body["role_ids"], json!([games]), "{}", res.body);
    let before = before_marker(&state, &mut ws, sid).await;
    assert!(!before.iter().any(|f| f["d"]["k"] == "a"), "{before:?}");

    let res = drop_role(&mut bob, sid, &games).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["role_ids"], json!([]));
    access_changed(&mut ws, sid).await;
    assert!(!sees(&detail(&mut bob, sid).await));

    // A manager gives it and takes it, and Bob may pick it again after.
    for held in [json!([games]), json!([])] {
        let res = set_roles(&mut owner, sid, bob_id, held).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = pick(&mut bob, sid, &games).await;
    assert_eq!(res.body["role_ids"], json!([games]), "{}", res.body);
    let log = entries(&mut owner, &sid.to_string(), "role").await;
    let assigned = log.iter().filter(|e| e["action"] == "role.assign").count();
    assert_eq!(assigned, 1, "only the manager's: {log:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_servers_pickable_roles_can_be_picked(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let games = pickable(&mut r.owner, sid, "Spiele").await;
    for role in [&r.lead, &r.regulars] {
        refused(&pick(&mut r.cara, sid, role).await, "forbidden");
    }
    // Bob holds "Verwaltung", which only a manager gives and takes.
    refused(&drop_role(&mut r.bob, sid, &r.admin).await, "forbidden");
    refused(&pick(&mut r.owner, sid, &games).await, "forbidden");

    let mut dora = user(&pool, "dora@example.com", "Dora").await;
    let gone = Uuid::new_v4().to_string();
    let other = dora
        .send(Method::POST, "/api/servers", Some(json!({ "name": "B" })))
        .await;
    let other: Uuid = other.body["id"].as_str().unwrap().parse().unwrap();
    let foreign = pickable(&mut dora, other, "Fremd").await;
    let outside = pick(&mut dora, sid, &games).await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND, "{}", outside.body);
    for role in [&gone, &foreign] {
        let res = pick(&mut r.cara, sid, role).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }

    let res = time_out(
        &mut r.owner,
        &sid.to_string(),
        r.cara.user_id(),
        json!({ "seconds": 60 }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    refused(&pick(&mut r.cara, sid, &games).await, "timed_out");
    assert_eq!(
        roles_of(&mut r.owner, sid, r.cara.user_id()).await,
        json!([])
    );
}

/// "Spiele" stands above every other role; whoever picks it still ranks
/// where their other roles put them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picked_role_gives_no_rank(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let games = pickable(&mut r.owner, sid, "Spiele").await;
    let order = [&games, &r.lead, &r.admin, &r.regulars].map(String::as_str);
    let res = reorder(&mut r.owner, sid, json!({ "role_ids": order })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for client in [&mut r.bob, &mut r.cara] {
        let res = pick(client, sid, &games).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }

    // Bob, "Verwaltung", still ranks below "Leitung" and above "Stammgäste".
    let color = json!({ "color": "pink" });
    for above in [&games, &r.lead] {
        let res = patch_role(&mut r.bob, above, color.clone()).await;
        refused(&res, "role_hierarchy");
    }
    let res = patch_role(&mut r.bob, &r.regulars, color).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let guests = owner_role(&mut r.owner, sid, "Gäste", json!([])).await;
    let swapped = [&games, &r.lead, &r.admin, &guests, &r.regulars].map(String::as_str);
    let res = reorder(&mut r.bob, sid, json!({ "role_ids": swapped })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let own = [&games, &r.admin, &r.lead, &guests, &r.regulars].map(String::as_str);
    let res = reorder(&mut r.bob, sid, json!({ "role_ids": own })).await;
    refused(&res, "role_hierarchy");

    // A moderator ranked below "Spiele" removes Cara, who picked it.
    let mods = owner_role(&mut r.owner, sid, "Mods", json!(["moderate_members"])).await;
    let bob = id_of(&r.bob);
    let res = set_roles(&mut r.owner, sid, bob, json!([mods])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = r
        .bob
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/kick"),
            Some(json!({ "user_id": r.cara.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_picked_role_ends_no_waiting_period_and_keeps_nobody_from_pruning(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let server = sid.to_string();
    let games = pickable(&mut r.owner, sid, "Spiele").await;
    let res = r
        .owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/safety"),
            Some(json!({ "wait_minutes": 60 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Someone who waits may pick.
    assert!(detail(&mut r.cara, sid).await["waiting_until"].is_string());
    let res = pick(&mut r.cara, sid, &games).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(detail(&mut r.cara, sid).await["waiting_until"].is_string());

    idle_for(&pool, &server, r.cara.user_id(), 40).await;
    let res = prunable(&mut r.owner, &server, 30, false).await;
    assert_eq!(res.body["count"], 1, "{}", res.body);

    // Once only managers give the role, its holders are role holders.
    let res = patch_role(&mut r.owner, &games, json!({ "self_assignable": false })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(detail(&mut r.cara, sid).await["waiting_until"].is_null());
    let res = prunable(&mut r.owner, &server, 30, false).await;
    assert_eq!(res.body["count"], 0, "{}", res.body);
}

/// The step after joining: for who joins while there are roles to pick,
/// until they close it, once per membership.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn joining_offers_the_roles_once(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let sid = r.sid;
    let mut early = user(&pool, "dora@example.com", "Dora").await;
    join(&mut r.owner, &mut early, sid).await;
    pickable(&mut r.owner, sid, "Spiele").await;
    for client in [&mut early, &mut r.owner] {
        assert_eq!(detail(client, sid).await["role_choice"], false);
    }

    let mut emil = user(&pool, "emil@example.com", "Emil").await;
    join(&mut r.owner, &mut emil, sid).await;
    assert_eq!(detail(&mut emil, sid).await["role_choice"], true);
    let listed = emil.send(Method::GET, "/api/servers", None).await;
    assert_eq!(listed.body[0]["role_choice"], true, "{}", listed.body);
    let path = format!("/api/servers/{sid}/members/me/role-choice");
    for _ in 0..2 {
        let res = emil.send(Method::DELETE, &path, None).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    assert_eq!(detail(&mut emil, sid).await["role_choice"], false);

    let res = emil
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = emil.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    join(&mut r.owner, &mut emil, sid).await;
    assert_eq!(detail(&mut emil, sid).await["role_choice"], true);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_copy_takes_the_option_and_the_description_and_the_log_names_both(pool: PgPool) {
    let mut r = ranked(&pool).await;
    let change = json!({ "description": "Für Rundenspiele", "self_assignable": true });
    let res = patch_role(&mut r.owner, &r.regulars, change).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let log = entries(&mut r.owner, &r.sid.to_string(), "role").await;
    assert_eq!(log[0]["action"], "role.update");
    assert_eq!(
        log[0]["changes"],
        json!({
            "description": { "old": "", "new": "Für Rundenspiele" },
            "self_assignable": { "old": false, "new": true }
        })
    );

    let copy = duplicate(&mut r.owner, &r.regulars, "Kopie").await;
    assert_eq!(copy.status, StatusCode::CREATED, "{}", copy.body);
    assert_eq!(copy.body["description"], "Für Rundenspiele");
    assert_eq!(copy.body["self_assignable"], true);
}
