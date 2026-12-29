//! Servers, categories, channels, invites and the coarse permission model
//! (issue #4), end to end against a real Postgres.

use crate::common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, until};

/// Two browsers on one database: the owner and a second account.
async fn two_users(pool: PgPool) -> (Client, Client) {
    let mut owner = Client::new(pool.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mut member = Client::new(pool);
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    (owner, member)
}

async fn create_server(client: &mut Client, name: &str) -> Value {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

async fn create_invite(client: &mut Client, server_id: &str, body: Value) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server_id}/invites"),
            Some(body),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body
}

/// Owner creates, member joins through a link. Returns the server detail as
/// the owner sees it.
async fn server_with_member(owner: &mut Client, member: &mut Client) -> Value {
    let server = create_server(owner, "Team").await;
    join_member(owner, member, server["id"].as_str().unwrap()).await;
    server
}

async fn join_member(owner: &mut Client, member: &mut Client, id: &str) {
    let invite = create_invite(owner, id, json!({})).await;
    let res = member
        .send(
            Method::POST,
            &format!("/api/invites/{}/join", invite["code"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().expect("id").to_owned()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_routes_require_a_session(pool: PgPool) {
    let mut client = Client::new(pool);
    client.bootstrap().await;

    let res = client.send(Method::GET, "/api/servers", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    assert_eq!(res.body["error"], "unauthenticated");

    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": "X" })))
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let res = client
        .send(Method::GET, "/api/invites/abcdefghjkmn", None)
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn creating_a_server_makes_the_caller_owner_with_a_chat_and_a_voice_room(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;

    let empty = owner.send(Method::GET, "/api/servers", None).await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.body, json!([]));

    let server = create_server(&mut owner, "  Team Ada  ").await;
    assert_eq!(server["name"], "Team Ada");
    assert_eq!(server["role"], "owner");
    assert_eq!(server["owner_id"], owner_id(&mut owner).await);
    let permissions = server["permissions"].as_array().unwrap();
    assert_eq!(
        permissions.len(),
        19,
        "owner holds every flag: {permissions:?}"
    );
    assert_eq!(
        server["member_permissions"],
        json!([
            "view_channels",
            "create_invites",
            "send_messages",
            "send_files",
            "add_reactions",
            "embed_links",
            "read_history",
            "join_voice",
            "speak",
            "camera",
            "voice_activity",
            "go_live"
        ]),
        "default member mask"
    );
    assert_eq!(server["categories"].as_array().unwrap().len(), 2);
    assert_eq!(server["categories"][0]["name"], "Textkanäle");
    assert_eq!(server["categories"][1]["name"], "Sprachkanäle");
    let channels = server["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0]["name"], "allgemein");
    assert_eq!(channels[0]["kind"], "text");
    assert_eq!(channels[0]["category_id"], server["categories"][0]["id"]);
    assert_eq!(channels[1]["name"], "Wohnzimmer");
    assert_eq!(channels[1]["kind"], "voice");
    assert_eq!(channels[1]["category_id"], server["categories"][1]["id"]);
    let members = server["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["name"], "Ada");
    assert_eq!(members[0]["role"], "owner");

    let list = owner.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);
    assert_eq!(list.body[0]["id"], server["id"]);
    assert!(list.body[0].get("channels").is_none(), "list stays lean");

    let detail = owner
        .send(
            Method::GET,
            &format!("/api/servers/{}", id_of(&server)),
            None,
        )
        .await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body, server);
}

async fn owner_id(client: &mut Client) -> Value {
    client.send(Method::GET, "/api/me", None).await.body["id"].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_name_is_validated(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;

    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({ "name": "   " })))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["name"], "required");

    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "x".repeat(101) })),
        )
        .await;
    assert_eq!(res.body["fields"]["name"], "too_long");

    let res = owner
        .send(Method::POST, "/api/servers", Some(json!({})))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["name"], "required");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn foreign_servers_are_invisible(pool: PgPool) {
    let (mut owner, mut stranger) = two_users(pool).await;
    let server = create_server(&mut owner, "Private").await;
    let id = id_of(&server);

    let list = stranger.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body, json!([]));

    // Every read and write answers 404, never 403: the id is not confirmed.
    for (method, path, body) in [
        (Method::GET, format!("/api/servers/{id}"), None),
        (
            Method::PATCH,
            format!("/api/servers/{id}"),
            Some(json!({ "name": "Hijacked" })),
        ),
        (Method::DELETE, format!("/api/servers/{id}"), None),
        (
            Method::POST,
            format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "x" })),
        ),
        (
            Method::POST,
            format!("/api/servers/{id}/categories"),
            Some(json!({ "name": "x" })),
        ),
        (Method::GET, format!("/api/servers/{id}/invites"), None),
        (Method::GET, format!("/api/servers/{id}/invites/mine"), None),
        (
            Method::POST,
            format!("/api/servers/{id}/invites"),
            Some(json!({})),
        ),
        (Method::POST, format!("/api/servers/{id}/leave"), None),
    ] {
        let res = stranger.send(method.clone(), &path, body).await;
        assert_eq!(
            res.status,
            StatusCode::NOT_FOUND,
            "{method} {path}: {}",
            res.body
        );
        assert_eq!(res.body["error"], "not_found");
    }

    let channel_id = server["channels"][0]["id"].as_str().unwrap();
    let res = stranger
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel_id}"),
            Some(json!({ "name": "pwned" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = stranger
        .send(Method::DELETE, &format!("/api/channels/{channel_id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // Malformed ids are "not found" too, as JSON, never a plain-text 400.
    let res = stranger
        .send(Method::GET, "/api/servers/not-a-uuid", None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.body["error"], "not_found");

    // Nothing changed.
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(detail.body["name"], "Private");
    assert_eq!(detail.body["channels"][0]["name"], "allgemein");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn invite_link_brings_a_signed_in_user_into_the_server(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let id = id_of(&server);

    let invite = create_invite(&mut owner, &id, json!({})).await;
    let code = invite["code"].as_str().unwrap().to_owned();
    assert_eq!(code.len(), 12);
    assert_eq!(code, code.to_ascii_lowercase());
    assert_eq!(invite["server_id"], server["id"]);
    assert_eq!(invite["uses"], 0);
    assert_eq!(invite["max_uses"], Value::Null);
    assert_eq!(invite["expires_at"], Value::Null);

    // Preview: name and size only, plus "am I already in".
    let preview = member
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(preview.status, StatusCode::OK, "{}", preview.body);
    assert_eq!(preview.body["server"]["name"], "Team");
    assert_eq!(preview.body["server"]["member_count"], 1);
    assert_eq!(preview.body["member"], false);
    assert!(preview.body["server"].get("channels").is_none());

    let joined = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(joined.body["id"], server["id"]);
    assert_eq!(joined.body["role"], "member");
    assert_eq!(
        joined.body["permissions"],
        json!([
            "view_channels",
            "create_invites",
            "send_messages",
            "send_files",
            "add_reactions",
            "embed_links",
            "read_history",
            "join_voice",
            "speak",
            "camera",
            "voice_activity",
            "go_live"
        ])
    );

    let list = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body.as_array().unwrap().len(), 1);

    let detail = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["members"].as_array().unwrap().len(), 2);
    assert_eq!(detail.body["members"][1]["name"], "Bob");
    assert_eq!(detail.body["members"][1]["role"], "member");

    // Joining again is idempotent and does not burn a use — also when the
    // code was retyped in capitals.
    let again = member
        .send(
            Method::POST,
            &format!("/api/invites/{}/join", code.to_ascii_uppercase()),
            None,
        )
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    let preview = member
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(preview.body["member"], true);

    let invites = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert_eq!(invites.status, StatusCode::OK);
    assert_eq!(invites.body[0]["uses"], 1);
}

/// GEL-123: without a session an invite tells the server's name, picture
/// and size and when the link ends, and nothing else.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_invite_shows_its_server_without_a_session(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let invite = create_invite(
        &mut owner,
        &id_of(&server),
        json!({ "expires_in_hours": 1 }),
    )
    .await;
    let code = invite["code"].as_str().unwrap();

    let mut visitor = Client::new(pool);
    for typed in [code.to_owned(), code.to_ascii_uppercase()] {
        let res = visitor
            .send(Method::GET, &format!("/api/invites/{typed}/public"), None)
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            res.body,
            json!({
                "code": code,
                "server": {
                    "name": "Team", "icon_url": null, "banner_url": null,
                    "description": "", "member_count": 2,
                },
                "expires_at": invite["expires_at"],
                "needs_approval": false,
            })
        );
    }
    for image in ["picture", "banner"] {
        let res = visitor
            .send(
                Method::GET,
                &format!("/api/invites/{code}/public/{image}"),
                None,
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "it has no {image}");
    }
}

/// GEL-123: whoever tries codes hears the same about one that never was,
/// ran out, was used up or belongs to a blocked server. Only a pause of
/// joins, which ends, says so, and only for a link that works.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn dead_invites_answer_alike_without_a_session(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let id = id_of(&create_server(&mut owner, "Team").await);
    let mut code = async |terms| {
        let invite = create_invite(&mut owner, &id, terms).await;
        invite["code"].as_str().unwrap().to_owned()
    };
    let (open, expired, spent) = (
        code(json!({})).await,
        code(json!({ "expires_in_hours": 1 })).await,
        code(json!({ "max_uses": 1 })).await,
    );
    for sql in [
        "UPDATE invites SET expires_at = now() - interval '1 minute' WHERE expires_at IS NOT NULL",
        "UPDATE invites SET uses = 1 WHERE max_uses = 1",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let mut visitor = Client::new(pool.clone());
    let mut look = async |code: &str| {
        let mut answers = Vec::new();
        for path in ["public", "public/picture", "public/banner"] {
            let res = visitor
                .send(Method::GET, &format!("/api/invites/{code}/{path}"), None)
                .await;
            answers.push((res.status, res.body));
        }
        assert_eq!(answers[0], answers[1], "the picture goes with the link");
        assert_eq!(answers[0], answers[2], "so does the banner");
        answers.remove(0)
    };

    let unknown = look("abcdefghjkmn").await;
    assert_eq!(unknown.0, StatusCode::GONE);
    assert_eq!(unknown.1["error"], "invite_invalid");
    for code in ["no-code", &expired, &spent] {
        assert_eq!(look(code).await, unknown, "{code}");
    }

    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{id}/joins-pause"),
            Some(json!({ "hours": 1, "dms": false })),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    let paused = look(&open).await;
    assert_eq!(paused.0, StatusCode::FORBIDDEN);
    assert_eq!(paused.1["error"], "joins_paused");
    assert!(!paused.1.to_string().contains("Team"), "{}", paused.1);
    assert_eq!(look(&expired).await, unknown);

    sqlx::query("UPDATE servers SET blocked_at = now()")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(look(&open).await, unknown);
}

/// GEL-123: an address gets 30 previews a minute, whatever it asks for, and
/// the pictures count on their own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn public_previews_are_limited_per_address(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let id = id_of(&create_server(&mut owner, "Team").await);
    let invite = create_invite(&mut owner, &id, json!({})).await;
    let preview = format!("/api/invites/{}/public", invite["code"].as_str().unwrap());
    let picture = format!("{preview}/picture");

    let mut visitor = Client::new(pool);
    let mut look = async |path: &str, ip: &str| {
        visitor
            .send_with(Method::GET, path, None, |request| {
                request
                    .headers_mut()
                    .unwrap()
                    .insert("x-forwarded-for", ip.parse().unwrap());
            })
            .await
    };
    let (one, other) = ("198.51.100.7", "198.51.100.8");
    for (path, status) in [
        (&preview, StatusCode::OK),
        (&picture, StatusCode::NOT_FOUND),
    ] {
        for _ in 0..30 {
            assert_eq!(look(path, one).await.status, status);
        }
        let res = look(path, one).await;
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(res.body["error"], "rate_limited");
        assert_eq!(look(path, other).await.status, status);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn invites_expire_and_run_out(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = create_server(&mut owner, "Team").await;
    let id = id_of(&server);

    // Limited to one use: the owner is already in, the member takes it, a
    // third account is turned away.
    let single = create_invite(&mut owner, &id, json!({ "max_uses": 1 })).await;
    assert_eq!(single["max_uses"], 1);
    let code = single["code"].as_str().unwrap().to_owned();
    let listed =
        |body: &Value, code: &str| body.as_array().unwrap().iter().any(|i| i["code"] == code);
    let invites = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert!(listed(&invites.body, &code), "unused link is active");

    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Used up: no longer among the active links a manager could hand out.
    let invites = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert!(
        !listed(&invites.body, &code),
        "exhausted links drop out of the list: {}",
        invites.body
    );

    let mut third = Client::new(pool.clone());
    third.bootstrap().await;
    third
        .register("third@example.com", "test-pass-123", "Cy")
        .await;
    let res = third
        .send(Method::GET, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::GONE, "{}", res.body);
    assert_eq!(res.body["error"], "invite_invalid");
    let res = third
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::GONE);
    let list = third.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body, json!([]));

    // Expiry: create with a TTL, then age it in the database.
    let timed = create_invite(&mut owner, &id, json!({ "expires_in_hours": 1 })).await;
    assert!(timed["expires_at"].is_string());
    let code = timed["code"].as_str().unwrap().to_owned();
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 minute' WHERE code = $1")
        .bind(&code)
        .execute(&pool)
        .await
        .unwrap();
    let res = third
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::GONE);
    assert_eq!(res.body["error"], "invite_invalid");
    let invites = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert!(
        !listed(&invites.body, &code),
        "expired links drop out of the list"
    );

    // Unknown or malformed codes are 404.
    for code in ["abcdefghjkmn", "nope", "000000000000"] {
        let res = third
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{code}");
        assert_eq!(res.body["error"], "not_found");
    }

    // Validation of the limits.
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({ "max_uses": 0, "expires_in_hours": 0 })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["max_uses"], "invalid");
    assert_eq!(res.body["fields"]["expires_in_hours"], "invalid");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_can_create_invites_but_only_managers_list_or_revoke_others(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);

    let own = create_invite(&mut member, &id, json!({})).await;
    let owners = create_invite(&mut owner, &id, json!({})).await;

    let res = member
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");

    let res = member
        .send(
            Method::DELETE,
            &format!("/api/invites/{}", owners["code"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    let res = member
        .send(
            Method::DELETE,
            &format!("/api/invites/{}", own["code"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "creator revokes own");

    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/invites/{}", owners["code"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let invites = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    let remaining: Vec<&Value> = invites
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["code"])
        .collect();
    assert!(
        !remaining.contains(&&own["code"]) && !remaining.contains(&&owners["code"]),
        "revoked links are gone: {remaining:?}"
    );
    assert_eq!(remaining.len(), 1, "the link the member joined with stays");
}

/// GEL-327: without `create_invites` a member makes no new link, and the
/// links they made before still bring people in.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_create_invites_no_new_link_but_old_links_still_work(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let earlier = create_invite(&mut member, &id, json!({})).await;

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    create_invite(&mut owner, &id, json!({})).await;

    let mut cara = Client::new(pool);
    cara.bootstrap().await;
    let res = cara
        .register("cara@example.com", "test-pass-123", "Cara")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = cara
        .send(
            Method::POST,
            &format!("/api/invites/{}/join", earlier["code"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

fn codes(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("list")
        .iter()
        .map(|i| i["code"].as_str().expect("code").to_owned())
        .collect()
}

async fn own_invites(client: &mut Client, server_id: &str) -> Value {
    let res = client
        .send(
            Method::GET,
            &format!("/api/servers/{server_id}/invites/mine"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn own_invites_list_only_the_callers_valid_links(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let member_id = member.send(Method::GET, "/api/me", None).await.body["id"].clone();

    let a = create_invite(&mut member, &id, json!({})).await["code"].clone();
    let b = create_invite(&mut member, &id, json!({ "max_uses": 1 })).await["code"].clone();
    let c = create_invite(&mut member, &id, json!({ "expires_in_hours": 1 })).await["code"].clone();
    let owners = create_invite(&mut owner, &id, json!({})).await["code"].clone();
    sqlx::query("UPDATE invites SET created_at = now() - interval '1 hour' WHERE code = $1")
        .bind(a.as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();

    // Newest first: `a` is an hour older than the other two.
    let mine = own_invites(&mut member, &id).await;
    let listed = codes(&mine);
    assert_eq!(listed.len(), 3, "{mine}");
    assert_eq!(listed[2], a.as_str().unwrap(), "{mine}");
    for code in [&a, &b, &c] {
        assert!(
            listed.contains(&code.as_str().unwrap().to_owned()),
            "{mine}"
        );
    }
    for row in mine.as_array().unwrap() {
        assert_eq!(row["created_by"], member_id, "{row}");
    }

    // A used-up and an expired link are no longer the member's to hand out.
    sqlx::query("UPDATE invites SET uses = 1 WHERE code = $1")
        .bind(b.as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE invites SET expires_at = now() - interval '1 minute' WHERE code = $1")
        .bind(c.as_str().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    let mine = own_invites(&mut member, &id).await;
    assert_eq!(codes(&mine), [a.as_str().unwrap()], "{mine}");

    // The owner sees their own two links, the one the member joined with
    // and the new one, and none of the member's.
    let theirs = codes(&own_invites(&mut owner, &id).await);
    assert_eq!(theirs.len(), 2, "{theirs:?}");
    assert!(theirs.contains(&owners.as_str().unwrap().to_owned()));
    for code in [&a, &b, &c] {
        assert!(!theirs.contains(&code.as_str().unwrap().to_owned()));
    }

    // The whole list stays with the managers.
    let res = member
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn own_invites_are_those_of_the_server_asked_for(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let here = create_invite(&mut member, &id, json!({})).await["code"].clone();
    // The member's link to a server of their own is not one of this server.
    let other = id_of(&create_server(&mut member, "Privat").await);
    let there = create_invite(&mut member, &other, json!({})).await["code"].clone();

    assert_eq!(
        codes(&own_invites(&mut member, &id).await),
        [here.as_str().unwrap()]
    );
    assert_eq!(
        codes(&own_invites(&mut member, &other).await),
        [there.as_str().unwrap()]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn invites_name_their_creator_even_after_they_left(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let member_id = member.send(Method::GET, "/api/me", None).await.body["id"].clone();

    let made = create_invite(&mut member, &id, json!({})).await;
    assert_eq!(made["creator_name"], "Bob", "{made}");
    assert_eq!(made["creator_avatar_url"], Value::Null, "{made}");
    let code = made["code"].clone();

    let list = |body: &Value| -> Vec<Value> { body.as_array().expect("list").clone() };
    let res = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rows = list(&res.body);
    let bobs = rows.iter().find(|i| i["code"] == code).expect("Bob's link");
    assert_eq!(bobs["creator_name"], "Bob", "{bobs}");
    assert_eq!(bobs["created_by"], member_id, "{bobs}");
    let adas = rows.iter().find(|i| i["code"] != code).expect("Ada's link");
    assert_eq!(adas["creator_name"], "Ada", "{adas}");

    // Leaving keeps the member's links; the list still names them.
    let res = member
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = owner
        .send(Method::GET, &format!("/api/servers/{id}/invites"), None)
        .await;
    let rows = list(&res.body);
    let bobs = rows.iter().find(|i| i["code"] == code).expect("Bob's link");
    assert_eq!(bobs["creator_name"], "Bob", "{bobs}");

    let res = member
        .send(
            Method::GET,
            &format!("/api/servers/{id}/invites/mine"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

/// The topic (GEL-186): written with `manage_channels` by a message's rules
/// when a channel is made or changed, read by every member with the detail,
/// announced to open clients, and logged without its content.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_topic_reaches_every_member(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let channels = format!("/api/servers/{id}/channels");
    let topic = |text: &str| Some(json!({ "topic": text }));

    // The first channels have none, and neither has one made without it.
    assert_eq!(server["channels"][0]["topic"], Value::Null, "{server}");
    for body in [
        json!({ "name": "ohne" }),
        json!({ "name": "leer", "topic": " \n" }),
    ] {
        let res = owner.send(Method::POST, &channels, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["topic"], Value::Null, "{}", res.body);
    }
    for kind in ["text", "voice"] {
        let body = json!({ "name": "Plan", "kind": kind, "topic": " Was *ansteht*\r\nund wann\n" });
        let res = owner.send(Method::POST, &channels, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["topic"], "Was *ansteht*\nund wann");
    }
    // Also where the channel is made with its category's lists.
    let res = owner
        .send(
            Method::POST,
            &channels,
            Some(json!({
                "name": "Technik",
                "category_id": server["categories"][0]["id"],
                "topic": "Alt",
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["topic"], "Alt");
    let path = format!("/api/channels/{}", res.body["id"].as_str().unwrap());

    let res = member.send(Method::PATCH, &path, topic("Neu")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    for (text, code) in [
        ("ä".repeat(1025), "too_long"),
        ("a\u{0}b".into(), "invalid"),
    ] {
        let with_name = Some(json!({ "name": "x", "topic": text }));
        for (method, path, body) in [
            (Method::PATCH, &path, topic(&text)),
            (Method::POST, &channels, with_name),
        ] {
            let res = owner.send(method, path, body).await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
            assert_eq!(res.body["fields"]["topic"], code, "{}", res.body);
        }
    }
    let longest = "ä".repeat(1024);
    let res = owner.send(Method::PATCH, &path, topic(&longest)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["topic"], json!(longest));

    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "s", "s": id })).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    let res = owner.send(Method::PATCH, &path, topic("Neu")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    until(&mut ws, |f| f["d"]["k"] == "a").await;
    let detail = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    let seen = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| path.ends_with(channel["id"].as_str().unwrap()))
        .unwrap();
    assert_eq!(seen["topic"], "Neu", "{seen}");

    // A change without it keeps it.
    let res = owner
        .send(Method::PATCH, &path, Some(json!({ "name": "werkzeug" })))
        .await;
    assert_eq!(res.body["topic"], "Neu", "{}", res.body);
    let res = owner.send(Method::PATCH, &path, topic("  ")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["topic"], Value::Null);

    let log = crate::server_audit::entries(&mut owner, &id, "channel").await;
    let changes: Vec<&Value> = log
        .iter()
        .filter(|entry| entry["action"] == "channel.update")
        .map(|entry| &entry["changes"])
        .collect();
    let topic = json!({ "channel_topic": { "old": null, "new": null } });
    let name = json!({ "name": { "old": "technik", "new": "werkzeug" } });
    assert_eq!(changes, [&topic, &name, &topic, &topic], "{log:?}");
}

/// The accent colour a server suggests (GEL-232): set and taken away with
/// `manage_server`, read by every member, announced to open clients.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_servers_accent_reaches_every_member(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    let mut member = Client::with_state(state.clone());
    for (client, email) in [
        (&mut owner, "owner@example.com"),
        (&mut member, "member@example.com"),
    ] {
        client.bootstrap().await;
        let res = client.register(email, "test-pass-123", "Ada").await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    }
    let server = server_with_member(&mut owner, &mut member).await;
    assert_eq!(server["accent"], Value::Null, "{server}");
    let path = format!("/api/servers/{}", id_of(&server));
    let accent = |color: &str| Some(json!({ "accent": color }));

    let res = member.send(Method::PATCH, &path, accent("#3aa89f")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    for bad in ["3aa89f", "#3aa", "#3aa89g", "red", " ", "#3aa89f;}"] {
        let res = owner.send(Method::PATCH, &path, accent(bad)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(res.body["fields"]["accent"], "invalid", "{}", res.body);
    }

    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "s", "s": server["id"] })).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    let res = owner.send(Method::PATCH, &path, accent("#3AA89F")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["accent"], "#3aa89f");
    until(&mut ws, |f| f["d"]["k"] == "a").await;
    let seen = member.send(Method::GET, &path, None).await.body;
    assert_eq!(seen["accent"], "#3aa89f", "{seen}");
    let list = member.send(Method::GET, "/api/servers", None).await.body;
    assert_eq!(list[0]["accent"], "#3aa89f", "{list}");

    // Another setting leaves it; an empty one takes it away.
    let rename = Some(json!({ "name": "Renamed" }));
    let res = owner.send(Method::PATCH, &path, rename).await;
    assert_eq!(res.body["accent"], "#3aa89f", "{}", res.body);
    let res = owner.send(Method::PATCH, &path, accent("")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["accent"], Value::Null);

    let log = crate::server_audit::entries(&mut owner, &id_of(&server), "server").await;
    assert_eq!(
        log[2]["changes"],
        json!({ "accent": { "old": null, "new": "#3aa89f" } }),
        "{log:?}"
    );
}

/// GEL-158: the user limit and audio quality of a voice channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_voice_channel_takes_a_user_limit_and_an_audio_quality(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let text = server["channels"][0]["id"].as_str().unwrap().to_owned();
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "Lounge", "kind": "voice" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["user_limit"], Value::Null);
    assert_eq!(res.body["audio_quality"], "standard");
    let path = format!("/api/channels/{}", res.body["id"].as_str().unwrap());

    let change = json!({ "user_limit": 5, "audio_quality": "music" });
    let res = member
        .send(Method::PATCH, &path, Some(change.clone()))
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = owner.send(Method::PATCH, &path, Some(change)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_limit"], 5);
    assert_eq!(res.body["audio_quality"], "music");
    // A field left out stays, and 0 lifts the limit.
    let res = owner
        .send(Method::PATCH, &path, Some(json!({ "name": "Studio" })))
        .await;
    assert_eq!(res.body["user_limit"], 5, "{}", res.body);
    let res = owner
        .send(Method::PATCH, &path, Some(json!({ "user_limit": 0 })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_limit"], Value::Null);
    assert_eq!(res.body["audio_quality"], "music");

    for (path, body, field) in [
        (&path, json!({ "user_limit": 100 }), "user_limit"),
        (&path, json!({ "user_limit": -1 }), "user_limit"),
        (&path, json!({ "audio_quality": "best" }), "audio_quality"),
        (
            &format!("/api/channels/{text}"),
            json!({ "user_limit": 5 }),
            "user_limit",
        ),
        (
            &format!("/api/channels/{text}"),
            json!({ "audio_quality": "high" }),
            "audio_quality",
        ),
    ] {
        let res = owner.send(Method::PATCH, path, Some(body)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"][field], "invalid");
    }

    let res = owner
        .send(Method::GET, &format!("/api/servers/{id}/audit"), None)
        .await;
    let changes: Vec<&Value> = res.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["action"] == "channel.update")
        .map(|entry| &entry["changes"])
        .collect();
    assert_eq!(
        changes,
        [
            &json!({ "user_limit": { "old": 5, "new": null } }),
            &json!({ "name": { "old": "Lounge", "new": "Studio" } }),
            &json!({
                "user_limit": { "old": null, "new": 5 },
                "audio_quality": { "old": "standard", "new": "music" },
            }),
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn categories_and_channels_crud_with_manage_channels(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);

    // Members cannot manage channels by default.
    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "sneaky" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{id}/categories"),
            Some(json!({ "name": "Sneaky" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    // Owner: category, text channel (slugified), voice channel (as typed).
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/categories"),
            Some(json!({ "name": " Sprachkanäle " })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let voice_category = res.body;
    assert_eq!(voice_category["name"], "Sprachkanäle");

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": " Off Topic ", "category_id": server["categories"][0]["id"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let text = res.body;
    assert_eq!(text["name"], "off-topic");
    assert_eq!(text["kind"], "text");
    assert_eq!(text["category_id"], server["categories"][0]["id"]);

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "Lounge Eins", "kind": "voice", "category_id": voice_category["id"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let voice = res.body;
    assert_eq!(voice["name"], "Lounge Eins");
    assert_eq!(voice["kind"], "voice");

    // Uncategorised channel and validation.
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "loose" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    assert_eq!(res.body["category_id"], Value::Null);
    let loose = res.body;

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "###", "kind": "stage" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["kind"], "invalid");

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "secret", "kind": "dm" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["kind"], "invalid");

    // A category from another server is an invalid field, not a hint.
    let other = create_server(&mut member, "Elsewhere").await;
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "x", "category_id": other["categories"][0]["id"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["category_id"], "invalid");

    // Rename + move, then rename the category.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{}", id_of(&loose)),
            Some(json!({ "name": "Neu Hier", "category_id": voice_category["id"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "neu-hier");
    assert_eq!(res.body["category_id"], voice_category["id"]);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{}", id_of(&loose)),
            Some(json!({ "category_id": "" })),
        )
        .await;
    assert_eq!(
        res.body["category_id"],
        Value::Null,
        "empty string detaches"
    );
    assert_eq!(res.body["name"], "neu-hier");

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/categories/{}", id_of(&voice_category)),
            Some(json!({ "name": "Voice" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body["name"], "Voice");

    // Members see everything, in creation order.
    let detail = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    let names: Vec<&str> = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "allgemein",
            "Wohnzimmer",
            "off-topic",
            "Lounge Eins",
            "neu-hier"
        ]
    );
    assert_eq!(detail.body["categories"][2]["name"], "Voice");

    // Deleting a category keeps its channels, uncategorised.
    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/categories/{}", id_of(&voice_category)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(detail.body["categories"].as_array().unwrap().len(), 2);
    let lounge = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Lounge Eins")
        .unwrap();
    assert_eq!(lounge["category_id"], Value::Null);

    // Delete a channel; a second delete is 404.
    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/channels/{}", id_of(&text)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let res = owner
        .send(
            Method::DELETE,
            &format!("/api/channels/{}", id_of(&text)),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_permission_flags_are_enforced_and_editable(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);

    // Member may not touch server settings.
    let res = member
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "name": "Mine now" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");

    // Owner grants manage_channels to members; the member's next call works.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "manage_channels"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body["member_permissions"],
        json!(["view_channels", "manage_channels", "send_messages"]),
        "canonical order, independent of input order"
    );
    assert_eq!(res.body["role"], "owner");
    assert_eq!(res.body["permissions"].as_array().unwrap().len(), 19);

    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "member-made" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let mine = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(
        mine.body[0]["permissions"],
        json!(["view_channels", "manage_channels", "send_messages"])
    );
    assert_eq!(mine.body[0]["role"], "member");

    // Still no manage_server: settings stay closed, invites list too.
    let res = member
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    // Unknown flag names are a field error.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["send_messages", "administrator"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(res.body["fields"]["member_permissions"], "invalid");

    // The v0.10 flag is a member flag like the others.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "moderate_members"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body["member_permissions"],
        json!(["view_channels", "moderate_members", "send_messages"])
    );

    // Empty set is allowed (members who see no channel); rename in the same patch.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "name": "Team Ada", "member_permissions": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body["name"], "Team Ada");
    assert_eq!(res.body["member_permissions"], json!([]));
    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{id}/channels"),
            Some(json!({ "name": "no-longer" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    // A patch without recognised fields is a no-op that echoes the server.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body["name"], "Team Ada");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_and_deleting(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);

    // Owner cannot leave; member cannot delete.
    let res = owner
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = member
        .send(Method::DELETE, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    // Member leaves and loses access.
    let res = member
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let res = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let list = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body, json!([]));

    // Owner deletes; everything under it is gone.
    create_invite(&mut owner, &id, json!({})).await;
    let res = owner
        .send(Method::DELETE, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    let res = owner
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM servers), (SELECT count(*) FROM server_members), \
                (SELECT count(*) FROM categories), (SELECT count(*) FROM channels), \
                (SELECT count(*) FROM invites)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0, 0, 0), "cascade left rows behind");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn servers_are_listed_in_join_order(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let first = create_server(&mut owner, "First").await;
    let second = create_server(&mut owner, "Second").await;
    let theirs = create_server(&mut member, "Theirs").await;

    let invite = create_invite(&mut member, &id_of(&theirs), json!({})).await;
    owner
        .send(
            Method::POST,
            &format!("/api/invites/{}/join", invite["code"].as_str().unwrap()),
            None,
        )
        .await;

    let list = owner.send(Method::GET, "/api/servers", None).await;
    let ids: Vec<&Value> = list
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["id"])
        .collect();
    assert_eq!(ids, [&first["id"], &second["id"], &theirs["id"]]);
    assert_eq!(list.body[2]["role"], "member");
}

async fn listed(client: &mut Client) -> Vec<String> {
    let list = client.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    list.body.as_array().unwrap().iter().map(id_of).collect()
}

async fn put_rail(client: &mut Client, items: Value) -> common::Response {
    client
        .send(
            Method::PUT,
            "/api/users/me/rail",
            Some(json!({ "items": items })),
        )
        .await
}

async fn put_order<const N: usize>(client: &mut Client, servers: [&str; N]) {
    let items = servers.map(|id| json!({ "server": id }));
    let res = put_rail(client, json!(items.as_slice())).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

/// GEL-189: the list follows the account's own order, and nobody else's
/// does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_account_orders_its_servers_and_a_new_one_goes_to_the_end(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let team = server_with_member(&mut owner, &mut member).await;
    let team = id_of(&team);
    let own = id_of(&create_server(&mut member, "Own").await);
    let extra = id_of(&create_server(&mut member, "Extra").await);
    let garden = id_of(&create_server(&mut owner, "Garden").await);
    assert_eq!(listed(&mut member).await, [&*team, &own, &extra]);

    put_order(&mut member, [&extra, &team, &own]).await;
    assert_eq!(listed(&mut member).await, [&*extra, &team, &own]);
    assert_eq!(listed(&mut owner).await, [&*team, &garden]);

    let new = id_of(&create_server(&mut member, "New").await);
    assert_eq!(listed(&mut member).await, [&*extra, &team, &own, &new]);

    // Leaving forgets the place: back in, the server is the last one.
    let left = member
        .send(Method::POST, &format!("/api/servers/{team}/leave"), None)
        .await;
    assert_eq!(left.status, StatusCode::NO_CONTENT, "{}", left.body);
    let invite = create_invite(&mut owner, &team, json!({})).await;
    let code = invite["code"].as_str().unwrap();
    let joined = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    assert_eq!(listed(&mut member).await, [&*extra, &own, &new, &team]);
}

/// A device that has not heard of every server yet orders those it shows.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn servers_left_out_of_an_order_follow_in_the_order_they_had(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let mut ids = Vec::new();
    for name in ["A", "B", "C", "D"] {
        ids.push(id_of(&create_server(&mut owner, name).await));
    }
    let [a, b, c, d] = &ids[..] else {
        unreachable!()
    };
    put_order(&mut owner, [d, c, b, a]).await;
    put_order(&mut owner, [b]).await;
    assert_eq!(listed(&mut owner).await, [b, d, c, a].map(String::as_str));
}

const GAMES: &str = "00000000-0000-4000-8000-00000000f001";
const FAMILY: &str = "00000000-0000-4000-8000-00000000f002";

fn folder(id: &str, servers: &[&str]) -> Value {
    json!({ "folder": { "id": id, "name": null, "color": null, "servers": servers } })
}

/// The caller's rail as the server list tells it: each server's name and the
/// id of its folder.
async fn rail(client: &mut Client) -> Vec<(String, Option<String>)> {
    let list = client.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    let servers = list.body.as_array().unwrap();
    servers
        .iter()
        .map(|server| {
            // The clients need the key, also without a folder.
            let folder = server.get("rail_folder").expect("rail_folder");
            let name = server["name"].as_str().unwrap().to_owned();
            (name, folder["id"].as_str().map(str::to_owned))
        })
        .collect()
}

fn in_folder(name: &str, folder: &str) -> (String, Option<String>) {
    (name.to_owned(), Some(folder.to_owned()))
}

fn alone(name: &str) -> (String, Option<String>) {
    (name.to_owned(), None)
}

/// Servers named "A", "B" and on of `client`, by id.
async fn servers_of<const N: usize>(client: &mut Client) -> [String; N] {
    let mut ids = Vec::new();
    for letter in ('A'..).take(N) {
        ids.push(id_of(&create_server(client, &letter.to_string()).await));
    }
    ids.try_into().unwrap()
}

async fn folder_rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM rail_folders")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// GEL-192: a folder's servers stand together where the folder does, each
/// naming it, in the list and on their own.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_layout_groups_servers_into_folders(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let [a, b, c, d] = servers_of(&mut owner).await;
    let games = json!({ "folder": {
        "id": GAMES, "name": "  Spiele ", "color": "teal", "servers": [d, b],
    }});
    let res = put_rail(&mut owner, json!([{ "server": c }, games, { "server": a }])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let shown = [
        alone("C"),
        in_folder("D", GAMES),
        in_folder("B", GAMES),
        alone("A"),
    ];
    assert_eq!(rail(&mut owner).await, shown);
    let one = owner
        .send(Method::GET, &format!("/api/servers/{d}"), None)
        .await;
    assert_eq!(
        one.body["rail_folder"],
        json!({ "id": GAMES, "name": "Spiele", "color": "teal" })
    );

    // Renamed to nothing, and one more server in it.
    let res = put_rail(
        &mut owner,
        json!([folder(GAMES, &[&d, &b, &c]), { "server": a }]),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let shown = ["D", "B", "C"].map(|name| in_folder(name, GAMES));
    assert_eq!(rail(&mut owner).await[..3], shown);
    let list = owner.send(Method::GET, "/api/servers", None).await;
    assert_eq!(
        list.body[0]["rail_folder"],
        json!({ "id": GAMES, "name": null, "color": null })
    );
    assert_eq!(folder_rows(&pool).await, 1);

    // Ungrouped, nothing of the folder stays.
    put_order(&mut owner, [&d, &b, &c, &a]).await;
    assert_eq!(rail(&mut owner).await, ["D", "B", "C", "A"].map(alone));
    assert_eq!(folder_rows(&pool).await, 0);
}

/// Folders are the account's own: two accounts may even use one id.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_folder_belongs_to_its_account(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let team = id_of(&server_with_member(&mut owner, &mut member).await);
    let garden = id_of(&create_server(&mut owner, "Garden").await);
    let own = id_of(&create_server(&mut member, "Own").await);
    let res = put_rail(&mut owner, json!([folder(GAMES, &[&garden, &team])])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert!(rail(&mut member).await.iter().all(|(_, f)| f.is_none()));
    let res = put_rail(&mut member, json!([folder(GAMES, &[&own, &team])])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    put_order(&mut owner, [&garden, &team]).await;
    assert_eq!(rail(&mut member).await[0], in_folder("Own", GAMES));
}

/// A folder with fewer than two servers is not kept.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_layout_drops_folders_of_one_server_or_none(pool: PgPool) {
    let (mut owner, _) = two_users(pool.clone()).await;
    let [a, b] = servers_of(&mut owner).await;
    let res = put_rail(
        &mut owner,
        json!([folder(GAMES, &[&b]), folder(FAMILY, &[]), { "server": a }]),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(rail(&mut owner).await, ["B", "A"].map(alone));
    assert_eq!(folder_rows(&pool).await, 0);
}

/// However a membership ends, a folder it leaves with one server goes, and
/// that server stands in its place.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_folder_left_with_one_server_dissolves(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let mut ids = Vec::new();
    for name in ["Left", "Kicked", "Banned", "Deleted"] {
        let id = id_of(&create_server(&mut owner, name).await);
        join_member(&mut owner, &mut member, &id).await;
        ids.push(id);
    }
    let own = id_of(&create_server(&mut member, "Own").await);
    let last = id_of(&create_server(&mut member, "Last").await);
    let member_id = member.user_id().to_owned();
    let [left, kicked, banned, deleted] = &ids[..] else {
        unreachable!()
    };
    let ends = [
        (
            Method::POST,
            format!("/api/servers/{kicked}/kick"),
            Some(json!({ "user_id": member_id })),
        ),
        (
            Method::POST,
            format!("/api/servers/{banned}/ban"),
            Some(json!({ "user_id": member_id })),
        ),
        (Method::DELETE, format!("/api/servers/{deleted}"), None),
    ];
    // Three in the folder: it holds on to two.
    let res = put_rail(
        &mut member,
        json!([folder(GAMES, &[left, kicked, &own]), { "server": last }]),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let leave = format!("/api/servers/{left}/leave");
    let res = member.send(Method::POST, &leave, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    assert_eq!(
        rail(&mut member).await[..2],
        [in_folder("Kicked", GAMES), in_folder("Own", GAMES)]
    );
    for ((method, path, body), server) in ends.into_iter().zip([kicked, banned, deleted]) {
        let res = put_rail(
            &mut member,
            json!([folder(GAMES, &[server, &own]), { "server": last }]),
        )
        .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
        assert_eq!(folder_rows(&pool).await, 1, "{path}");
        let res = owner.send(method, &path, body).await;
        assert!(res.status.is_success(), "{path}: {}", res.body);
        assert_eq!(folder_rows(&pool).await, 0, "{path}");
        assert_eq!(rail(&mut member).await[..2], ["Own", "Last"].map(alone));
    }
}

/// Two servers of a folder of three left at the same moment: the folder does
/// not stay behind with the third, and neither leave fails.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn servers_left_at_once_dissolve_their_folder(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let a = id_of(&server_with_member(&mut owner, &mut member).await);
    let b = id_of(&create_server(&mut owner, "B").await);
    join_member(&mut owner, &mut member, &b).await;
    let own = id_of(&create_server(&mut member, "Own").await);
    let res = put_rail(&mut member, json!([folder(GAMES, &[&own, &a, &b])])).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let id: Uuid = member.user_id().parse().unwrap();
    let leave = |server: &str| {
        sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2")
            .bind(server.parse::<Uuid>().unwrap())
            .bind(id)
    };
    let mut first = pool.begin().await.unwrap();
    leave(&a).execute(&mut *first).await.unwrap();
    let mut second = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *second)
        .await
        .unwrap();
    let both = async {
        leave(&b).execute(&mut *second).await.unwrap();
        second.commit().await.unwrap();
    };
    let release = async {
        // The second one waits for the first at the folder.
        while !sqlx::query_scalar::<_, bool>("SELECT cardinality(pg_blocking_pids($1)) > 0")
            .bind(pid)
            .fetch_one(&pool)
            .await
            .unwrap()
        {
            tokio::task::yield_now().await;
        }
        first.commit().await.unwrap();
    };
    tokio::join!(both, release);
    assert_eq!(folder_rows(&pool).await, 0);
    assert_eq!(rail(&mut member).await, [alone("Own")]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_layout_takes_only_the_accounts_own_servers_once_each(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let first = id_of(&create_server(&mut owner, "First").await);
    let second = id_of(&create_server(&mut owner, "Second").await);
    let foreign = id_of(&create_server(&mut member, "Foreign").await);
    let item = |id: &str| json!({ "server": id });
    for refused in [
        json!([item(&second), item(&first), item(&foreign)]),
        json!([folder(GAMES, &[&second, &first, &foreign])]),
        json!([item("00000000-0000-4000-8000-000000000001")]),
        json!([item(&second), item(&second), item(&first)]),
        json!([item(&second), folder(GAMES, &[&second, &first])]),
        json!([folder(GAMES, &[&second]), folder(GAMES, &[&first])]),
        json!([item("first")]),
        json!([folder("games", &[&second, &first])]),
        json!([second, first]),
        json!(null),
    ] {
        let res = put_rail(&mut owner, refused.clone()).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(res.body["fields"]["items"], "invalid", "{refused}");
    }
    let long = "x".repeat(33);
    for (field, value, code) in [
        ("name", long.as_str(), "too_long"),
        ("name", "a\nb", "invalid"),
        ("color", "none", "invalid"),
        ("color", "#ff0000", "invalid"),
    ] {
        let mut games = folder(GAMES, &[&second, &first]);
        games["folder"][field] = json!(value);
        let res = put_rail(&mut owner, json!([games])).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
        assert_eq!(res.body["fields"][field], code, "{value}");
    }
    assert_eq!(rail(&mut owner).await, ["First", "Second"].map(alone));
}

async fn speak(client: &mut Client, locale: &str) {
    let res = client
        .send(
            Method::PUT,
            "/api/me/locale",
            Some(json!({ "locale": locale })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// The name and the key of each row, in order.
fn starters(rows: &Value) -> Vec<(&str, Option<&str>)> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| (row["name"].as_str().unwrap(), row["starter_key"].as_str()))
        .collect()
}

/// Issue #515, GEL-115: a new server's first channels are stored in its
/// creator's language, with the key each client names them by in its
/// reader's.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_servers_first_channels_say_which_they_are(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    speak(&mut owner, "en").await;
    let server = server_with_member(&mut owner, &mut member).await;
    let detail = member
        .send(
            Method::GET,
            &format!("/api/servers/{}", id_of(&server)),
            None,
        )
        .await
        .body;
    for seen in [&server, &detail] {
        assert_eq!(
            starters(&seen["categories"]),
            [
                ("Text channels", Some("text_channels")),
                ("Voice channels", Some("voice_channels"))
            ]
        );
        assert_eq!(
            starters(&seen["channels"]),
            [
                ("general", Some("general")),
                ("Living room", Some("living_room"))
            ]
        );
        // The clients tell by the time that nobody added these.
        for channel in seen["channels"].as_array().unwrap() {
            assert_eq!(channel["created_at"], seen["created_at"]);
        }
    }
    assert!(server["members"][0].get("locale").is_none());

    let made = owner
        .send(
            Method::POST,
            &format!("/api/servers/{}/channels", id_of(&server)),
            Some(json!({ "name": "general", "kind": "text" })),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert!(made.body.get("starter_key").is_none(), "{}", made.body);
}

/// GEL-115: only a rename makes a starter name the server's own. The stored
/// name sent along with another change is none; a client that shows the
/// translated name says when the stored one was chosen.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn renaming_a_starter_channel_or_category_clears_its_key(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let rows = [
        ("categories", 0, "Textkanäle", "text_channels"),
        ("channels", 0, "allgemein", "general"),
        ("channels", 1, "Wohnzimmer", "living_room"),
    ];
    for (kind, at, name, key) in rows {
        let path = format!("/api/{kind}/{}", id_of(&server[kind][at]));
        let mut patch = async |body: Value| {
            let res = owner.send(Method::PATCH, &path, Some(body)).await;
            assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
            (res.body["name"].clone(), res.body["starter_key"].clone())
        };
        let kept = (json!(name), json!(key));
        assert_eq!(patch(json!({ "name": name })).await, kept);
        assert_eq!(patch(json!({ "send_role_ids": [] })).await, kept);
        let own = json!({ "name": name, "starter_key": "" });
        assert_eq!(patch(own).await, (json!(name), Value::Null));
        // Once cleared it does not come back with the name.
        assert_eq!(patch(json!({ "name": "neu" })).await.0, "neu");
        assert_eq!(
            patch(json!({ "name": name })).await,
            (json!(name), Value::Null)
        );
    }

    let other = create_server(&mut owner, "Zwei").await;
    let path = format!("/api/channels/{}", id_of(&other["channels"][0]));
    let res = owner
        .send(Method::PATCH, &path, Some(json!({ "name": "plauderei" })))
        .await;
    assert_eq!(res.body["name"], "plauderei", "{}", res.body);
    assert!(res.body.get("starter_key").is_none(), "{}", res.body);
    let res = owner
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "starter_key": "general" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["starter_key"], "invalid");
}

/// GEL-115: the lists that name a channel outside its server carry the key
/// too, until it is renamed.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_list_that_names_a_channel_says_its_starter_key(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let channel = id_of(&server["channels"][0]);
    let messages = format!("/api/channels/{channel}/messages");
    let me = member.user_id().to_owned();
    let post = async |client: &mut Client, path: &str, body: Value| {
        let res = client.send(Method::POST, path, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{path}: {}", res.body);
        res.body
    };
    let text = format!("<@{me}> hallo");
    let said = post(&mut owner, &messages, json!({ "content": text })).await;
    let id = id_of(&said);
    post(&mut member, &messages, json!({ "forward_of": id })).await;
    let later = chrono::Utc::now() + chrono::TimeDelta::hours(1);
    let planned = json!({ "channel_id": channel, "content": "bald", "send_at": later });
    post(&mut member, "/api/me/scheduled", planned).await;
    let res = member
        .send(
            Method::PUT,
            &format!("/api/me/bookmarks/{id}"),
            Some(json!({})),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);

    let mut named = async || {
        let mut get = async |path: &str| {
            let res = member.send(Method::GET, path, None).await;
            assert_eq!(res.status, StatusCode::OK, "{path}: {}", res.body);
            res.body
        };
        let history = get(&messages).await;
        [
            get("/api/me/mentions").await["mentions"][0].clone(),
            get("/api/me/bookmarks").await["bookmarks"][0]["saved"].clone(),
            get("/api/me/scheduled").await["messages"][0]["target"].clone(),
            history["messages"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|m| m["forward"].get("origin"))
                .expect("a forward")
                .clone(),
        ]
        .map(|place| {
            (
                place["channel_name"].clone(),
                place["channel_starter_key"].clone(),
            )
        })
    };
    let starter = (json!("allgemein"), json!("general"));
    assert_eq!(named().await, std::array::from_fn(|_| starter.clone()));

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({ "name": "treff" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let own = (json!("treff"), Value::Null);
    assert_eq!(named().await, std::array::from_fn(|_| own.clone()));
}

fn transfer_path(id: &str) -> String {
    format!("/api/servers/{id}/transfer")
}

/// #519 §4.1: the owner hands the server to a member, who can then delete
/// it, and the former owner, now a member, can leave.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_transfers_the_server_to_a_member(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let ada = owner.user_id().to_owned();
    let bob = member.user_id().to_owned();

    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["id"], id.as_str());
    assert_eq!(res.body["owner_id"], bob.as_str());
    assert_eq!(res.body["role"], "member");
    assert!(
        !res.body["permissions"]
            .as_array()
            .unwrap()
            .contains(&json!("manage_server")),
        "{}",
        res.body
    );

    let detail = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(detail.body["role"], "owner");
    let roles: Vec<_> = detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["user_id"].as_str().unwrap(), m["role"].as_str().unwrap()))
        .collect();
    assert_eq!(roles, [(ada.as_str(), "member"), (bob.as_str(), "owner")]);

    // The new owner cannot leave; the former owner can.
    let res = member
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = owner
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = member
        .send(Method::DELETE, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn transfer_is_owner_only_and_to_another_member(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let ada = owner.user_id().to_owned();
    let bob = member.user_id().to_owned();
    let mut outsider = Client::new(pool.clone());
    outsider.bootstrap().await;
    let res = outsider
        .register("outsider@example.com", "test-pass-123", "Cy")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let cy = outsider.user_id().to_owned();

    // A member is not the owner; an outsider does not see the server.
    let res = member
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = outsider
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": cy })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    for (body, code) in [
        (json!({}), "required"),
        (json!({ "user_id": "  " }), "required"),
        (json!({ "user_id": "not-a-uuid" }), "invalid"),
        (json!({ "user_id": ada }), "invalid"),
    ] {
        let res = owner
            .send(Method::POST, &transfer_path(&id), Some(body.clone()))
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(res.body["error"], "validation_failed");
        assert_eq!(res.body["fields"]["user_id"], code, "{body}");
    }

    // Not a member: an outsider, an unknown id, a banned former member.
    for target in [cy.clone(), uuid::Uuid::new_v4().to_string()] {
        let res = owner
            .send(
                Method::POST,
                &transfer_path(&id),
                Some(json!({ "user_id": target })),
            )
            .await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/ban"),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let still: String =
        sqlx::query_scalar("SELECT owner_id::text FROM servers WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still, ada);
}

/// Amendment: a blocked server cannot be transferred, but it can still be
/// deleted.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_server_cannot_be_transferred(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let bob = member.user_id().to_owned();
    sqlx::query("UPDATE servers SET blocked_at = now() WHERE id = $1::uuid")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "server_blocked");
    let res = owner
        .send(Method::DELETE, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

/// A member an operator disabled cannot sign in to manage the server, so
/// it cannot be handed to them; they are answered like a non-member.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_disabled_member_cannot_take_over_the_server(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let ada = owner.user_id().to_owned();
    let bob = member.user_id().to_owned();
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1::uuid")
        .bind(&bob)
        .execute(&pool)
        .await
        .unwrap();

    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let still: String =
        sqlx::query_scalar("SELECT owner_id::text FROM servers WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still, ada);
}

/// A transfer while an operator is disabling the member waits for the
/// disable and then refuses, rather than hand the server to an account that
/// ends up disabled.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_transfer_waits_for_a_running_disable(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let ada = owner.user_id().to_owned();
    let bob = member.user_id().to_owned();

    // The operator's disable, with its locks, not committed yet.
    let mut disabling = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM users WHERE id = $1::uuid FOR NO KEY UPDATE")
        .bind(&bob)
        .execute(&mut *disabling)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1::uuid")
        .bind(&bob)
        .execute(&mut *disabling)
        .await
        .unwrap();
    let path = transfer_path(&id);
    let target = bob.clone();
    let mut transfer = tokio::spawn(async move {
        owner
            .send(Method::POST, &path, Some(json!({ "user_id": target })))
            .await
    });
    // The transfer waits for the lock or has finished.
    common::waiters_or(&pool, common::Wait::Lock, 1, || transfer.is_finished()).await;
    disabling.commit().await.unwrap();

    let res = (&mut transfer).await.unwrap();
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let still: String =
        sqlx::query_scalar("SELECT owner_id::text FROM servers WHERE id = $1::uuid")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still, ada);
}

/// Members subscribed to the server get `{"k": "o", "owner_id": …}`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_transfer_publishes_the_ownership_event(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let mut member = Client::with_state(state);
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let bob = member.user_id().to_owned();

    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "s", "s": id })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let frame = until(&mut ws, |f| f["op"] == "e" && f["d"]["k"] == "o").await;
    assert_eq!(frame["t"], "e", "{frame}");
    assert_eq!(frame["s"], id.as_str(), "{frame}");
    assert_eq!(frame["d"]["owner_id"], bob.as_str(), "{frame}");
}

/// The former owner holds only the base role and their own roles after a
/// transfer; without voice rights there, their voice access is cut.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_former_owner_without_voice_rights_is_detected(pool: PgPool) {
    use gelabber_api::servers::access;

    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let sid: uuid::Uuid = id.parse().unwrap();
    let ada: uuid::Uuid = owner.user_id().parse().unwrap();
    let bob = member.user_id().to_owned();

    let mut conn = pool.acquire().await.unwrap();
    assert!(
        !access::former_owner_lost_voice(&mut conn, sid, ada)
            .await
            .unwrap(),
        "the default base role allows voice"
    );
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(
        access::former_owner_lost_voice(&mut conn, sid, ada)
            .await
            .unwrap()
    );
}

/// GEL-92: the same for a voice room whose "who speaks" list leaves the
/// former owner out; as owner they spoke everywhere.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_former_owner_who_may_no_longer_speak_in_a_room_is_detected(pool: PgPool) {
    use gelabber_api::servers::access;

    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let sid: uuid::Uuid = id.parse().unwrap();
    let ada: uuid::Uuid = owner.user_id().parse().unwrap();
    let bob = member.user_id().to_owned();
    let voice = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["kind"] == "voice")
        .expect("a voice channel")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/roles"),
            Some(json!({ "name": "Bühne", "color": "blue" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{voice}"),
            Some(json!({ "send_role_ids": [res.body["id"]] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let mut conn = pool.acquire().await.unwrap();
    assert!(
        !access::former_owner_lost_voice(&mut conn, sid, ada)
            .await
            .unwrap(),
        "the owner speaks in every room"
    );
    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(
        access::former_owner_lost_voice(&mut conn, sid, ada)
            .await
            .unwrap()
    );
}

/// A rename reaches a member's socket as one `{"k": "a"}` (GEL-278); with
/// a change of the member flags it is still one event.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_rename_reaches_members_once(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let sid = id.parse().unwrap();
    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "s", "s": id })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    for body in [
        json!({ "name": "Keller" }),
        json!({ "name": "Dachboden", "member_permissions": ["view_channels", "send_messages"] }),
    ] {
        let res = owner
            .send(Method::PATCH, &format!("/api/servers/{id}"), Some(body))
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(
            ws::server_deltas(&state, &mut ws, sid).await,
            vec![json!({ "k": "a" })]
        );
    }
}

fn safety_path(server_id: &str) -> String {
    format!("/api/servers/{server_id}/safety")
}

/// A custom role holding `permissions`, given to `user`.
async fn give_role(pool: &PgPool, server_id: &str, user: &str, permissions: i32) {
    let server: uuid::Uuid = server_id.parse().unwrap();
    let user: uuid::Uuid = user.parse().unwrap();
    let role: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, $3, 'blue', $2, 0) RETURNING id",
    )
    .bind(server)
    .bind(permissions)
    .bind(format!("Rolle {permissions}"))
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)",
    )
    .bind(server)
    .bind(user)
    .bind(role)
    .execute(pool)
    .await
    .unwrap();
}

/// GEL-154: moderators read the limits, those who manage the server set
/// them; the words come back cleaned up, with the members they match.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn safety_is_read_by_moderators_and_set_by_managers(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);

    let mut stranger = Client::new(pool.clone());
    stranger.bootstrap().await;
    stranger
        .register("stranger@example.com", "test-pass-123", "Cleo")
        .await;
    let res = stranger.send(Method::GET, &safety_path(&id), None).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let res = member.send(Method::GET, &safety_path(&id), None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");

    let res = owner.send(Method::GET, &safety_path(&id), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "mention_limit": null,
            "blocked_name_words": [],
            "flagged_members": [],
            "wait_minutes": null,
            "min_account_age_days": null,
            "joins_pause": null,
        })
    );

    let res = owner
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({
                "mention_limit": 20,
                "blocked_name_words": ["  BO ", "", "xy", "bo", "Ä"],
            })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({
            "mention_limit": 20,
            "blocked_name_words": ["bo", "xy", "ä"],
            "flagged_members": [member.user_id()],
            "wait_minutes": null,
            "min_account_age_days": null,
            "joins_pause": null,
        })
    );

    // A moderator reads, and the owner can be flagged too.
    give_role(&pool, &id, member.user_id(), 256).await;
    let res = member.send(Method::GET, &safety_path(&id), None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["mention_limit"], 20);
    let body = json!({ "mention_limit": null, "blocked_name_words": ["a"] });
    let res = member
        .send(Method::PUT, &safety_path(&id), Some(body.clone()))
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = owner.send(Method::PUT, &safety_path(&id), Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let owner_id = owner.user_id().to_owned();
    assert_eq!(res.body["flagged_members"], json!([owner_id]));
    assert_eq!(res.body["mention_limit"], Value::Null);

    // Whoever manages the server sets them.
    give_role(&pool, &id, member.user_id(), 1).await;
    let res = member
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({ "mention_limit": 5, "blocked_name_words": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["mention_limit"], 5);
}

/// A change of the spam limits writes a `server.safety` entry with the
/// fields it changed (GEL-140); a refused or unchanged save writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_safety_change_is_logged(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool.clone()).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let limits = json!({ "mention_limit": 20, "blocked_name_words": ["spam"] });
    for _ in 0..2 {
        let res = owner
            .send(Method::PUT, &safety_path(&id), Some(limits.clone()))
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = member
        .send(Method::PUT, &safety_path(&id), Some(limits))
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = owner
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({ "mention_limit": 2, "blocked_name_words": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let res = owner
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({ "mention_limit": null, "blocked_name_words": ["spam"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let log = crate::server_audit::entries(&mut owner, &id, "server").await;
    let changes: Vec<&Value> = log.iter().map(|e| &e["changes"]).collect();
    assert_eq!(
        changes,
        [
            &json!({ "mention_limit": { "old": 20, "new": null } }),
            &json!({
                "mention_limit": { "old": null, "new": 20 },
                "blocked_name_words": { "old": [], "new": ["spam"] },
            }),
        ]
    );
    assert!(log.iter().all(|e| e["action"] == "server.safety"));
    assert!(log.iter().all(|e| e["actor"]["id"] == owner.user_id()));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn safety_is_validated(pool: PgPool) {
    let (mut owner, _) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let id = id_of(&server);
    let many: Vec<String> = (0..101).map(|n| format!("w{n}")).collect();
    for (body, field, code) in [
        (json!({ "mention_limit": 4 }), "mention_limit", "invalid"),
        (json!({ "mention_limit": 101 }), "mention_limit", "invalid"),
        (
            json!({ "blocked_name_words": many }),
            "blocked_name_words",
            "too_many",
        ),
        (
            json!({ "blocked_name_words": ["x".repeat(33)] }),
            "blocked_name_words",
            "too_long",
        ),
        (
            json!({ "blocked_name_words": ["a\u{0}b"] }),
            "blocked_name_words",
            "invalid",
        ),
    ] {
        let res = owner
            .send(Method::PUT, &safety_path(&id), Some(body.clone()))
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(res.body["error"], "validation_failed");
        assert_eq!(res.body["fields"][field], code, "{body}");
    }
    let res = owner.send(Method::GET, &safety_path(&id), None).await;
    assert_eq!(res.body["mention_limit"], Value::Null);
}

/// GEL-154: an invite does not bring in a name with a blocked word, and
/// spends no use on it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_blocked_name_cannot_join_by_invite(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = create_server(&mut owner, "Team").await;
    let id = id_of(&server);
    let res = owner
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({ "blocked_name_words": ["OB"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let invite = create_invite(&mut owner, &id, json!({ "max_uses": 1 })).await;
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());

    let res = member.send(Method::POST, &join, None).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "name_blocked");
    assert_eq!(
        res.body["message"],
        "Your name is not allowed on this server."
    );
    let res = member
        .send(Method::GET, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);

    let res = owner
        .send(
            Method::PUT,
            &safety_path(&id),
            Some(json!({ "blocked_name_words": [] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = member.send(Method::POST, &join, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// Invites, server edits and the transfer write their entries to the
/// server's audit log (GEL-140); a refused request writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn invite_and_server_routes_write_the_audit_log(pool: PgPool) {
    let (mut owner, mut member) = two_users(pool).await;
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let bob = member.user_id().to_owned();

    let link = create_invite(&mut member, &id, json!({})).await;
    let code = link["code"].as_str().unwrap().to_owned();
    let server_path = format!("/api/servers/{id}");
    let res = owner
        .send(Method::PATCH, &server_path, Some(json!({ "name": " " })))
        .await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    let res = member
        .send(
            Method::PATCH,
            &server_path,
            Some(json!({ "name": "Meins" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = member
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = member
        .send(Method::DELETE, &format!("/api/invites/{code}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(
                json!({ "name": "Crew", "member_permissions": ["view_channels", "send_messages"] }),
            ),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = owner
        .send(
            Method::POST,
            &transfer_path(&id),
            Some(json!({ "user_id": bob })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let invites = crate::server_audit::entries(&mut member, &id, "invite").await;
    let actions: Vec<(&str, &str)> = invites
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap(),
                e["actor"]["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            ("invite.revoke", "Bob"),
            ("invite.create", "Bob"),
            ("invite.create", "Ada"),
        ],
        "the link Bob joined with is the first"
    );
    for entry in &invites[..2] {
        assert_eq!(entry["target"], json!({ "id": null, "name": code }));
    }

    let log = crate::server_audit::entries(&mut member, &id, "server").await;
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!(log[0]["action"], "server.transfer");
    assert_eq!(log[0]["actor"]["name"], "Ada");
    assert_eq!(log[0]["user"]["name"], "Bob");
    assert_eq!(log[1]["action"], "server.update");
    assert_eq!(
        log[1]["changes"],
        json!({
            "name": { "old": "Team", "new": "Crew" },
            "permissions": {
                "old": server["member_permissions"],
                "new": ["view_channels", "send_messages"],
            },
        })
    );
}

/// The owner chooses the level of members without a setting of their own
/// (GEL-203): "all" to begin with, shown in the list and the detail, set
/// with `manage_server`, logged, and announced to every member's sockets,
/// whose unread rows follow it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_chooses_the_default_notification_level(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let server = server_with_member(&mut owner, &mut member).await;
    assert_eq!(server["default_notify_level"], "all");
    let id = id_of(&server);
    let path = format!("/api/servers/{id}");

    let res = member
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "default_notify_level": "mentions" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    for bad in [json!("none"), json!("loud")] {
        let res = owner
            .send(
                Method::PATCH,
                &path,
                Some(json!({ "default_notify_level": bad })),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(
            res.body["fields"]["default_notify_level"], "invalid",
            "{}",
            res.body
        );
    }

    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "h" })).await;
    until(&mut ws, |f| f["op"] == "h").await;
    let res = owner
        .send(
            Method::PATCH,
            &path,
            Some(json!({ "default_notify_level": "mentions" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["default_notify_level"], "mentions");
    until(&mut ws, |f| f["op"] == "ns").await;

    let detail = member.send(Method::GET, &path, None).await;
    assert_eq!(detail.body["default_notify_level"], "mentions");
    let list = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(list.body[0]["default_notify_level"], "mentions");
    let unread = member.send(Method::GET, "/api/messages/unread", None).await;
    let rows = unread.body.as_array().unwrap();
    assert!(!rows.is_empty());
    assert!(
        rows.iter().all(|row| row["level"] == "mentions"),
        "{}",
        unread.body
    );

    let log = crate::server_audit::entries(&mut owner, &id, "server").await;
    assert_eq!(log[0]["action"], "server.update");
    assert_eq!(
        log[0]["changes"],
        json!({ "default_notify_level": { "old": "all", "new": "mentions" } })
    );
}

/// The welcome text (GEL-156): written with `manage_server` by a message's
/// rules, read by every member with the detail, announced to open clients,
/// and logged without its content. Its time moves only with the text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_welcome_text_reaches_every_member(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED);
    let server = server_with_member(&mut owner, &mut member).await;
    let id = id_of(&server);
    let path = format!("/api/servers/{id}");
    let write = |text: &str| Some(json!({ "welcome_text": text }));

    let detail = member.send(Method::GET, &path, None).await;
    assert_eq!(detail.body["welcome"], Value::Null, "{}", detail.body);
    let res = member.send(Method::PATCH, &path, write("Hallo")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    for (text, code) in [
        ("ä".repeat(2001), "too_long"),
        ("a\u{0}b".into(), "invalid"),
    ] {
        let res = owner.send(Method::PATCH, &path, write(&text)).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"]["welcome_text"], code, "{}", res.body);
    }
    let longest = "ä".repeat(2000);
    let res = owner.send(Method::PATCH, &path, write(&longest)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["welcome"]["text"], json!(longest));

    let mut ws = ws::connect(addr, &member).await;
    ws::send(&mut ws, json!({ "op": "s", "s": id })).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    let res = owner
        .send(Method::PATCH, &path, write("  # Hallo\r\n**alle**\n"))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let first = res.body["welcome"].clone();
    assert_eq!(first["text"], "# Hallo\n**alle**");
    assert!(first["updated_at"].is_string(), "{first}");
    until(&mut ws, |f| f["d"]["k"] == "a").await;
    let detail = member.send(Method::GET, &path, None).await;
    assert_eq!(detail.body["welcome"], first);

    // The same text again, and another setting, leave its time alone.
    for patch in [
        json!({ "welcome_text": "# Hallo\n**alle**" }),
        json!({ "name": "Crew" }),
        json!({}),
    ] {
        let res = owner.send(Method::PATCH, &path, Some(patch)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
        assert_eq!(res.body["welcome"], first);
    }
    let res = owner.send(Method::PATCH, &path, write("Neu")).await;
    assert_ne!(res.body["welcome"]["updated_at"], first["updated_at"]);
    let res = owner.send(Method::PATCH, &path, write("  \n")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["welcome"], Value::Null);

    let log = crate::server_audit::entries(&mut owner, &id, "server").await;
    let changes: Vec<&Value> = log.iter().map(|entry| &entry["changes"]).collect();
    let text = json!({ "welcome_text": { "old": null, "new": null } });
    let name = json!({ "name": { "old": "Team", "new": "Crew" } });
    assert_eq!(changes, [&text, &text, &name, &text, &text], "{log:?}");
}

/// The migration that brings the default level (GEL-203) keeps what push did
/// before: a server with more than 50 members starts at "mentions", any
/// other at "all".
#[sqlx::test(migrations = false)]
async fn a_large_server_starts_at_mentions(pool: PgPool) {
    let mut before = sqlx::migrate!("./migrations");
    before.migrations = std::borrow::Cow::Owned(
        before
            .migrations
            .iter()
            .filter(|migration| migration.version < 80)
            .cloned()
            .collect(),
    );
    before.run(&pool).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO users (email, name, password_hash)
           SELECT 'u' || n || '@test.example', 'U' || n, 'unused'
           FROM generate_series(1, 51) AS n;
         INSERT INTO servers (id, name, owner_id)
           SELECT ('00000000-0000-4000-8000-00000000005' || k)::uuid, 'S' || k,
                  (SELECT id FROM users WHERE email='u1@test.example')
           FROM generate_series(0, 1) AS k;
         INSERT INTO server_members (server_id, user_id)
           SELECT '00000000-0000-4000-8000-000000000050', id FROM users
           WHERE email <> 'u51@test.example';
         INSERT INTO server_members (server_id, user_id)
           SELECT '00000000-0000-4000-8000-000000000051', id FROM users;",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    let levels: Vec<(String, String)> =
        sqlx::query_as("SELECT name, default_notify_level FROM servers ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        levels,
        [
            ("S0".to_owned(), "all".to_owned()),
            ("S1".to_owned(), "mentions".to_owned())
        ]
    );
}
