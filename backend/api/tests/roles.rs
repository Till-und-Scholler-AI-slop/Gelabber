//! Server roles (v0.10, issue #516): the schema, the union of the base role
//! and custom roles, channels limited to roles, and the role routes.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::servers::access;
use gelabber_api::servers::permissions::{Permission, Permissions};
use gelabber_api::{AppState, EventKind, publish_server};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws::{self, Ws, connect, send, until};

pub async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let res = client.register(email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

fn uuid(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

/// Ada owns a server, Bob joined it through an invite.
async fn owner_and_member(pool: &PgPool) -> (Client, Client, Value) {
    let mut owner = user(pool, "owner@example.com", "Ada").await;
    let mut member = user(pool, "member@example.com", "Bob").await;
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let server = res.body;
    let id = server["id"].as_str().unwrap();
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{id}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    (owner, member, server)
}

/// A role row put in directly, for the schema tests and bulk set-ups.
async fn insert_role(
    pool: &PgPool,
    server: Uuid,
    name: &str,
    permissions: i32,
    position: i32,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO server_roles (server_id, name, color, permissions, position) \
         VALUES ($1, $2, 'blue', $3, $4) RETURNING id",
    )
    .bind(server)
    .bind(name)
    .bind(permissions)
    .bind(position)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assign(pool: &PgPool, server: Uuid, user: Uuid, role: Uuid) {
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

pub async fn limit(pool: &PgPool, server: Uuid, channel: Uuid, roles: &[Uuid]) {
    sqlx::query("UPDATE channels SET limited = true WHERE id = $1")
        .bind(channel)
        .execute(pool)
        .await
        .unwrap();
    for role in roles {
        sqlx::query(
            "INSERT INTO channel_roles (server_id, channel_id, role_id) VALUES ($1, $2, $3)",
        )
        .bind(server)
        .bind(channel)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn visible(pool: &PgPool, channel: Uuid, user: Uuid) -> bool {
    sqlx::query_scalar("SELECT channel_visible_to($1, $2)")
        .bind(channel)
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn member_bits(pool: &PgPool, server: Uuid, user: Uuid) -> i32 {
    sqlx::query_scalar("SELECT server_member_bits($1, $2)")
        .bind(server)
        .bind(user)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_holds_the_union_of_the_base_role_and_their_roles(pool: PgPool) {
    let (_owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob: Uuid = member.user_id().parse().unwrap();

    let mine = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(
        mine.body[0]["permissions"],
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

    // Bit 256 is moderate_members, 64 manage_messages,
    // 262144 pin_messages.
    let moderation = insert_role(&pool, sid, "Moderation", 256 | 64 | 262144, 1).await;
    let regulars = insert_role(&pool, sid, "Stammgäste", 0, 0).await;
    assign(&pool, sid, bob, moderation).await;
    assign(&pool, sid, bob, regulars).await;
    assert_eq!(
        member_bits(&pool, sid, bob).await,
        261180 | 64 | 256 | 262144
    );

    let union = json!([
        "view_channels",
        "moderate_members",
        "create_invites",
        "manage_messages",
        "pin_messages",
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
    ]);
    let mine = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(mine.status, StatusCode::OK, "{}", mine.body);
    assert_eq!(mine.body[0]["permissions"], union);
    assert_eq!(
        mine.body[0]["member_permissions"],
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
        "the base role is unchanged"
    );
    assert_eq!(mine.body[0]["role"], "member");

    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(detail.body["permissions"], union);

    // Deleting a role takes its rights with it.
    sqlx::query("DELETE FROM server_roles WHERE id = $1")
        .bind(moderation)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(member_bits(&pool, sid, bob).await, 261180);
    let mine = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(
        mine.body[0]["permissions"],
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
}

/// GEL-103: `channel_visible_to` keeps the rule of `Membership::sees`.
/// Without `view_channels` from the base role or a role a member sees no
/// channel, not an open one and not one opened to them alone; the owner and
/// administrators see every channel all the same.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn channel_visible_to_needs_view_channels(pool: PgPool) {
    let (owner, member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let bob: Uuid = member.user_id().parse().unwrap();
    let channel = |kind: &str| {
        let found = server["channels"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kind"] == kind)
            .unwrap();
        uuid(&found["id"])
    };
    let (open, his) = (channel("text"), channel("voice"));
    limit(&pool, sid, his, &[]).await;
    sqlx::query(
        "INSERT INTO channel_access_members (server_id, channel_id, user_id) VALUES ($1, $2, $3)",
    )
    .bind(sid)
    .bind(his)
    .bind(bob)
    .execute(&pool)
    .await
    .unwrap();
    assert!(visible(&pool, his, bob).await, "opened to him alone");
    let view_channels = Permission::ViewChannels as i32;
    sqlx::query("UPDATE servers SET member_permissions = member_permissions & ~$2 WHERE id = $1")
        .bind(sid)
        .bind(view_channels)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!visible(&pool, open, bob).await, "not even an open one");
    assert!(!visible(&pool, his, bob).await, "nor his own");
    assert!(visible(&pool, open, ada).await, "the owner");
    assert!(visible(&pool, his, ada).await, "the owner");

    let sight = insert_role(&pool, sid, "Sicht", view_channels, 1).await;
    assign(&pool, sid, bob, sight).await;
    assert!(visible(&pool, open, bob).await, "from a role");
    assert!(visible(&pool, his, bob).await, "from a role");

    sqlx::query("DELETE FROM server_member_roles WHERE role_id = $1")
        .bind(sight)
        .execute(&pool)
        .await
        .unwrap();
    let admins = insert_role(&pool, sid, "Admins", Permission::Administrator as i32, 0).await;
    assign(&pool, sid, bob, admins).await;
    assert!(visible(&pool, open, bob).await, "an administrator");
    assert!(visible(&pool, his, bob).await, "an administrator");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn channels_carry_their_access_and_the_visibility_rule_holds(pool: PgPool) {
    let (mut owner, member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let bob: Uuid = member.user_id().parse().unwrap();
    let channel = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap();
    assert_eq!(channel["limited"], false);
    assert_eq!(channel["role_ids"], json!([]));
    let cid = uuid(&channel["id"]);

    assert!(visible(&pool, cid, bob).await, "not limited: everyone");
    let role = insert_role(&pool, sid, "Stammgäste", 0, 0).await;
    limit(&pool, sid, cid, &[role]).await;
    assert!(visible(&pool, cid, ada).await, "the owner sees everything");
    assert!(!visible(&pool, cid, bob).await);
    assert_eq!(
        member_bits(&pool, sid, bob).await,
        261180,
        "visibility is no permission"
    );

    let detail = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let limited = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == channel["id"])
        .unwrap()
        .clone();
    assert_eq!(limited["limited"], true);
    assert_eq!(limited["role_ids"], json!([role]));

    assign(&pool, sid, bob, role).await;
    assert!(visible(&pool, cid, bob).await, "holds one of its roles");

    // The last role goes: the channel stays limited, the owner's alone.
    sqlx::query("DELETE FROM server_roles WHERE id = $1")
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    assert!(!visible(&pool, cid, bob).await);
    assert!(visible(&pool, cid, ada).await);
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let limited = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == channel["id"])
        .unwrap()
        .clone();
    assert_eq!(limited["limited"], true);
    assert_eq!(limited["role_ids"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_drops_the_role_assignments(pool: PgPool) {
    let (_owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob: Uuid = member.user_id().parse().unwrap();
    let role = insert_role(&pool, sid, "Stammgäste", 0, 0).await;
    assign(&pool, sid, bob, role).await;

    let res = member
        .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
        .await;
    assert!(res.status.is_success(), "{} {}", res.status, res.body);
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM server_member_roles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

pub async fn create_role(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/roles"),
            Some(body),
        )
        .await
}

pub async fn set_roles(
    client: &mut Client,
    server: Uuid,
    user: Uuid,
    roles: Value,
) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/members/{user}/roles"),
            Some(json!({ "role_ids": roles })),
        )
        .await
}

pub fn field(res: &common::Response, name: &str) -> Value {
    assert_eq!(
        res.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{name}: {}",
        res.body
    );
    assert_eq!(res.body["error"], "validation_failed");
    res.body["fields"][name].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn roles_are_created_edited_and_deleted(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    assert_eq!(server["roles"], json!([]), "a new server has no roles");

    let res = create_role(
        &mut owner,
        sid,
        json!({
            "name": "  Moderation ",
            "color": "blue",
            "permissions": ["mention_everyone", "moderate_members", "manage_messages"]
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let moderation = res.body.clone();
    assert_eq!(moderation["name"], "Moderation");
    assert_eq!(moderation["server_id"], server["id"]);
    assert_eq!(moderation["color"], "blue");
    assert_eq!(
        moderation["permissions"],
        json!(["moderate_members", "manage_messages", "mention_everyone"]),
        "canonical order"
    );
    assert_eq!(moderation["position"], 0);
    assert!(moderation["created_at"].is_string());

    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Stammgäste", "color": "green" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let regulars = res.body.clone();
    assert_eq!(
        regulars["permissions"],
        json!([]),
        "permissions default to none"
    );
    assert_eq!(regulars["position"], 1);

    // Every member sees the roles, by position.
    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(detail.status, StatusCode::OK, "{}", detail.body);
    assert_eq!(detail.body["roles"], json!([moderation, regulars]));

    // Rename, recolour, replace the flags.
    let mid = moderation["id"].as_str().unwrap();
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{mid}"),
            Some(json!({ "name": "Mods", "color": "violet", "permissions": ["manage_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "Mods");
    assert_eq!(res.body["color"], "violet");
    assert_eq!(res.body["permissions"], json!(["manage_messages"]));
    assert_eq!(res.body["position"], 0);

    // A role may change the case of its own name; an empty body changes nothing.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{mid}"),
            Some(json!({ "name": "MODS" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "MODS");
    let unchanged = owner
        .send(Method::PATCH, &format!("/api/roles/{mid}"), Some(json!({})))
        .await;
    assert_eq!(unchanged.status, StatusCode::OK);
    assert_eq!(unchanged.body, res.body);

    let res = owner
        .send(Method::DELETE, &format!("/api/roles/{mid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = owner
        .send(Method::DELETE, &format!("/api/roles/{mid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{mid}"),
            Some(json!({ "name": "Zurück" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    let detail = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(detail.body["roles"], json!([regulars]));

    // A new role goes after the last one.
    let res = create_role(&mut owner, sid, json!({ "name": "Neu", "color": "amber" })).await;
    assert_eq!(res.body["position"], 2);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_bodies_are_validated(pool: PgPool) {
    let (mut owner, _member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let rid = res.body["id"].as_str().unwrap().to_owned();
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Stammgäste", "color": "green" }),
    )
    .await;
    let other = res.body["id"].as_str().unwrap().to_owned();

    for (body, name, code) in [
        (json!({ "color": "blue" }), "name", "required"),
        (json!({ "name": "  ", "color": "blue" }), "name", "required"),
        (
            json!({ "name": "x".repeat(33), "color": "blue" }),
            "name",
            "too_long",
        ),
        (
            json!({ "name": "a\u{1}b", "color": "blue" }),
            "name",
            "invalid",
        ),
        (
            json!({ "name": "moderation", "color": "blue" }),
            "name",
            "taken",
        ),
        (
            json!({ "name": "Alle Mitglieder", "color": "blue" }),
            "name",
            "taken",
        ),
        (
            json!({ "name": "all members", "color": "blue" }),
            "name",
            "taken",
        ),
        (
            json!({ "name": "Inhaber", "color": "blue" }),
            "name",
            "taken",
        ),
        (json!({ "name": "OWNER", "color": "blue" }), "name", "taken"),
        (json!({ "name": "Neu" }), "color", "invalid"),
        (
            json!({ "name": "Neu", "color": "orange" }),
            "color",
            "invalid",
        ),
        (
            json!({ "name": "Neu", "color": "blue", "permissions": ["admin"] }),
            "permissions",
            "invalid",
        ),
    ] {
        let res = create_role(&mut owner, sid, body.clone()).await;
        assert_eq!(field(&res, name), code, "{body}");
    }
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "x".repeat(32), "color": "coral" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "32 characters fit");

    for (body, name, code) in [
        (json!({ "name": "" }), "name", "required"),
        (json!({ "name": "STAMMGÄSTE" }), "name", "taken"),
        (json!({ "name": "Owner" }), "name", "taken"),
        (json!({ "color": "black" }), "color", "invalid"),
        (
            json!({ "permissions": ["send_messages", "nuke"] }),
            "permissions",
            "invalid",
        ),
    ] {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/roles/{rid}"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(field(&res, name), code, "{body}");
    }
    let res = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(
        res.body["roles"][0]["name"], "Moderation",
        "nothing changed"
    );
    assert_eq!(res.body["roles"][1]["id"], other.as_str());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_holds_at_most_fifty_roles(pool: PgPool) {
    let (mut owner, _member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    for n in 0..49 {
        insert_role(&pool, sid, &format!("Rolle {n}"), 0, n).await;
    }
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Fünfzig", "color": "pink" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["position"], 49);
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Zu viel", "color": "pink" }),
    )
    .await;
    assert_eq!(field(&res, "roles"), "too_many");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_routes_need_manage_server_and_membership(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let bob: Uuid = member.user_id().parse().unwrap();
    let mut outsider = user(&pool, "outsider@example.com", "Cara").await;
    let cara: Uuid = outsider.user_id().parse().unwrap();
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue" }),
    )
    .await;
    let rid = res.body["id"].as_str().unwrap().to_owned();

    // A member without manage_server: 403 everywhere.
    let res = create_role(
        &mut member,
        sid,
        json!({ "name": "Meins", "color": "blue" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = member
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "permissions": ["manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = member
        .send(Method::DELETE, &format!("/api/roles/{rid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = set_roles(&mut member, sid, bob, json!([rid])).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    // Someone outside the server: 404, as for a missing id.
    let res = create_role(
        &mut outsider,
        sid,
        json!({ "name": "Fremd", "color": "blue" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = outsider
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "name": "X" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = outsider
        .send(Method::DELETE, &format!("/api/roles/{rid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = set_roles(&mut outsider, sid, bob, json!([])).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    let res = outsider
        .send(
            Method::PATCH,
            &format!("/api/roles/{}", Uuid::new_v4()),
            Some(json!({})),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // The owner gets no roles; a non-member target is a 404.
    let res = set_roles(&mut owner, sid, ada, json!([rid])).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    assert_eq!(
        res.body["message"],
        "The owner always has every permission."
    );
    let res = set_roles(&mut owner, sid, cara, json!([rid])).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    // manage_server through a role is enough.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "permissions": ["manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = set_roles(&mut owner, sid, bob, json!([rid])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = create_role(
        &mut member,
        sid,
        json!({ "name": "Meins", "color": "green" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn member_roles_are_replaced_and_checked(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob: Uuid = member.user_id().parse().unwrap();
    let first = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue", "permissions": ["moderate_members"] }),
    )
    .await
    .body;
    let second = create_role(
        &mut owner,
        sid,
        json!({ "name": "Stammgäste", "color": "green" }),
    )
    .await
    .body;
    let (first, second) = (first["id"].clone(), second["id"].clone());

    // Another server's role is no role of this one.
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Anderer" })),
        )
        .await;
    let foreign_server = uuid(&res.body["id"]);
    let foreign = create_role(
        &mut owner,
        foreign_server,
        json!({ "name": "Fremd", "color": "pink" }),
    )
    .await
    .body;

    for roles in [
        json!([foreign["id"]]),
        json!([Uuid::new_v4()]),
        json!(["nope"]),
        json!([first, Uuid::new_v4()]),
    ] {
        let res = set_roles(&mut owner, sid, bob, roles.clone()).await;
        assert_eq!(field(&res, "role_ids"), "invalid", "{roles}");
    }
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/members/{bob}/roles"),
            Some(json!({})),
        )
        .await;
    assert_eq!(field(&res, "role_ids"), "invalid");

    // Duplicates collapse; the answer is in position order.
    let res = set_roles(&mut owner, sid, bob, json!([second, first, second])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "user_id": bob, "role_ids": [first, second] })
    );

    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let members = detail.body["members"].as_array().unwrap();
    let row = |id: &str| members.iter().find(|m| m["user_id"] == id).unwrap().clone();
    assert_eq!(row(member.user_id())["role_ids"], json!([first, second]));
    assert_eq!(row(member.user_id())["role"], "member");
    assert_eq!(row(owner.user_id())["role_ids"], json!([]));
    assert_eq!(row(owner.user_id())["role"], "owner");
    assert_eq!(
        detail.body["permissions"],
        json!([
            "view_channels",
            "moderate_members",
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

    // moderate_members through a role may kick (a third member).
    let mut cara = user(&pool, "cara@example.com", "Cara").await;
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = cara
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = member
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/kick"),
            Some(json!({ "user_id": cara.user_id() })),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    // An empty list takes every role away.
    let res = set_roles(&mut owner, sid, bob, json!([])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["role_ids"], json!([]));
    let mine = member.send(Method::GET, "/api/servers", None).await;
    assert_eq!(
        mine.body[0]["permissions"],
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
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn holders_are_the_owner_and_members_granted_the_flag(pool: PgPool) {
    let (mut owner, member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let bob: Uuid = member.user_id().parse().unwrap();

    let held = access::holders(&pool, sid, Permission::ModerateMembers)
        .await
        .unwrap();
    assert_eq!(held, vec![ada], "the owner holds everything");
    let held = access::holders(&pool, sid, Permission::SendMessages)
        .await
        .unwrap();
    assert_eq!(held, vec![ada, bob], "through the base role");

    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue", "permissions": ["moderate_members"] }),
    )
    .await;
    let rid = res.body["id"].clone();
    let res = set_roles(&mut owner, sid, bob, json!([rid])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let held = access::holders(&pool, sid, Permission::ModerateMembers)
        .await
        .unwrap();
    assert_eq!(held, vec![ada, bob], "through a custom role");
    let held = access::holders(&pool, sid, Permission::ManageServer)
        .await
        .unwrap();
    assert_eq!(held, vec![ada]);
}

/// Whom [`access::holders`] must name, decided member by member.
async fn holders_one_by_one(pool: &PgPool, server: Uuid, any: Permissions) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT m.user_id FROM server_members m JOIN servers s ON s.id = m.server_id \
         JOIN users u ON u.id = m.user_id AND u.kind = 'person' \
         WHERE m.server_id = $1 AND s.blocked_at IS NULL \
           AND (m.user_id = s.owner_id OR server_member_bits(m.server_id, m.user_id) & $2 <> 0) \
         ORDER BY m.joined_at, m.user_id",
    )
    .bind(server)
    .bind(any.bits())
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn run(pool: &PgPool, sql: &'static str, server: Uuid, member: Uuid) {
    sqlx::query(sql)
        .bind(server)
        .bind(member)
        .execute(pool)
        .await
        .unwrap();
}

/// Every way to be granted a flag and every way to have it taken away: what
/// `holders` narrows its question to must never leave a holder out.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn holders_leave_out_nobody_whom_the_base_role_or_a_role_grants_the_flag(pool: PgPool) {
    let (owner, member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let plain: Uuid = member.user_id().parse().unwrap();
    let join = "INSERT INTO server_members (server_id, user_id) VALUES ($1, $2)";
    let mut others = Vec::new();
    for name in ["Cara", "Dora", "Emil", "Finn", "Gina", "Hugo"] {
        let client = user(&pool, &format!("{name}@example.com"), name).await;
        let id: Uuid = client.user_id().parse().unwrap();
        run(&pool, join, sid, id).await;
        others.push(id);
    }
    let [granted, admin, timed_out, to_accept, two_roles, newcomer] = others[..] else {
        unreachable!()
    };
    let bot: Uuid = sqlx::query_scalar(
        "INSERT INTO users (kind, bot_server_id, email, name, username) \
         VALUES ('bot', $1, 'bot@bot.invalid', 'Uhr', 'uhr4711') RETURNING id",
    )
    .bind(sid)
    .fetch_one(&pool)
    .await
    .unwrap();
    run(&pool, join, sid, bot).await;

    let role = insert_role(&pool, sid, "Rolle", 0, 0).await;
    let admins = insert_role(&pool, sid, "Admins", Permission::Administrator as i32, 1).await;
    let empty = insert_role(&pool, sid, "Leer", 0, 2).await;
    for holder in [granted, timed_out, to_accept, two_roles, bot] {
        assign(&pool, sid, holder, role).await;
    }
    assign(&pool, sid, two_roles, empty).await;
    assign(&pool, sid, admin, admins).await;
    run(
        &pool,
        "INSERT INTO server_timeouts (server_id, user_id, until) \
         VALUES ($1, $2, now() + interval '1 hour')",
        sid,
        timed_out,
    )
    .await;
    // Everyone but `to_accept` has accepted the rules.
    run(
        &pool,
        "WITH asked AS (UPDATE servers SET rules_text = 'Regeln', rules_required = true, \
                               rules_version = 1 WHERE id = $1) \
         UPDATE server_members SET rules_accepted_version = 1 \
         WHERE server_id = $1 AND user_id <> $2",
        sid,
        to_accept,
    )
    .await;
    // Whoever holds no role waits for a day after joining.
    run(
        &pool,
        "WITH waits AS (INSERT INTO server_safety (server_id, wait_minutes) VALUES ($1, 1440) \
                        ON CONFLICT (server_id) DO UPDATE SET wait_minutes = 1440) \
         UPDATE server_members SET joined_at = now() - interval '2 days' \
         WHERE server_id = $1 AND user_id <> $2",
        sid,
        newcomer,
    )
    .await;

    let mut asked: Vec<Permissions> = Permission::ALL.map(Permissions::from).to_vec();
    asked.push(Permissions::FLAG_MODERATION);
    for any in asked {
        let flags: Vec<Permission> = any.iter().collect();
        // Nobody by a role, then by a role with one of the flags asked for.
        for by_role in [None, flags.last()] {
            let bits = by_role.map_or(0, |flag| *flag as i32);
            run_bits(
                &pool,
                "UPDATE server_roles SET permissions = $2 WHERE id = $1",
                role,
                bits,
            )
            .await;
            for by_base in [None, flags.first()] {
                // The base role never holds it.
                if by_base == Some(&Permission::Administrator) {
                    continue;
                }
                let bits = by_base.map_or(0, |flag| *flag as i32);
                run_bits(
                    &pool,
                    "UPDATE servers SET member_permissions = $2 WHERE id = $1",
                    sid,
                    bits,
                )
                .await;
                let case = format!("{any}, role {by_role:?}, base role {by_base:?}");
                let held = access::holders(&pool, sid, any).await.unwrap();
                assert_eq!(held, holders_one_by_one(&pool, sid, any).await, "{case}");
                assert!(held.contains(&ada) && held.contains(&admin), "{case}");
                assert!(!held.contains(&bot), "{case}");
                assert_eq!(held.contains(&plain), by_base.is_some(), "{case}");
                let either = by_base.is_some() || by_role.is_some();
                assert_eq!(held.contains(&granted), either, "{case}");
                assert_eq!(held.contains(&two_roles), either, "{case}");
                // Suspended members lose what the timeout mask covers.
                let suspended = any.intersects(Permissions::TIMEOUT);
                assert_eq!(held.contains(&timed_out), either && !suspended, "{case}");
                assert_eq!(held.contains(&to_accept), either && !suspended, "{case}");
                let waits = by_base.is_some() && !suspended;
                assert_eq!(held.contains(&newcomer), waits, "{case}");
            }
        }
    }

    sqlx::query("UPDATE servers SET blocked_at = now() WHERE id = $1")
        .bind(sid)
        .execute(&pool)
        .await
        .unwrap();
    let held = access::holders(&pool, sid, Permission::ViewChannels).await;
    assert_eq!(held.unwrap(), Vec::<Uuid>::new(), "a blocked server");
}

async fn run_bits(pool: &PgPool, sql: &'static str, id: Uuid, bits: i32) {
    sqlx::query(sql)
        .bind(id)
        .bind(bits)
        .execute(pool)
        .await
        .unwrap();
}

/// Working out one member's flags is the expensive part, and a large server
/// has thousands: it is done only for members someone granted the flag, and
/// not at all for a member without invite links.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn holders_work_out_the_flags_of_nobody_without_a_grant(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let ada: Uuid = owner.user_id().parse().unwrap();
    let bob: Uuid = member.user_id().parse().unwrap();
    sqlx::raw_sql(
        "CREATE SEQUENCE asked; \
         ALTER FUNCTION server_member_bits(UUID, UUID) RENAME TO counted_member_bits; \
         CREATE FUNCTION server_member_bits(p_server UUID, p_user UUID) RETURNS INTEGER \
         LANGUAGE plpgsql STABLE AS $$ BEGIN \
             PERFORM nextval('asked'); \
             RETURN counted_member_bits(p_server, p_user); \
         END $$; \
         INSERT INTO users (email, name, username, password_hash) \
         SELECT 'm' || n || '@example.com', 'M' || n, 'm' || n, 'x' FROM generate_series(1, 200) n;",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO server_members (server_id, user_id) \
         SELECT $1, id FROM users WHERE password_hash = 'x'",
    )
    .bind(sid)
    .execute(&pool)
    .await
    .unwrap();
    let asked = async || -> i64 {
        let count = "SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM asked";
        let count = sqlx::query_scalar(count).fetch_one(&pool).await.unwrap();
        sqlx::query("SELECT setval('asked', 1, false)")
            .execute(&pool)
            .await
            .unwrap();
        count
    };
    let mods = insert_role(&pool, sid, "Moderation", 256, 0).await;
    assign(&pool, sid, bob, mods).await;
    // With statistics Postgres plans as it does for a large server.
    sqlx::query("ANALYZE").execute(&pool).await.unwrap();

    asked().await;
    let held = access::holders(&pool, sid, Permission::ModerateMembers).await;
    assert_eq!(held.unwrap(), vec![ada, bob]);
    let count = asked().await;
    assert!(
        (1..=2).contains(&count),
        "asked about {count} of 202 members"
    );

    let own = format!("/api/servers/{sid}/invites/mine");
    let res = member.send(Method::GET, &own, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body, json!([]));
    let without = asked().await;
    let path = format!("/api/servers/{sid}/invites");
    let res = member.send(Method::POST, &path, Some(json!({}))).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    asked().await;
    let res = member.send(Method::GET, &own, None).await;
    assert_eq!(res.body[0]["admits_directly"], true, "{}", res.body);
    assert!(without < asked().await, "no links, no question who admits");

    let res = owner.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body.as_array().unwrap().len(), 2);
}

/// The next `{"k": "a"}` server event, answering heartbeats on the way.
pub async fn access_changed(ws: &mut Ws, server: Uuid) -> Value {
    let frame = until(ws, |f| f["op"] == "e" && f["d"]["k"] == "a").await;
    assert_eq!(frame["t"], "e", "{frame}");
    assert_eq!(frame["s"], server.to_string(), "{frame}");
    assert!(frame.get("c").is_none_or(Value::is_null), "{frame}");
    frame
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_and_assignment_changes_announce_an_access_change(pool: PgPool) {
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
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    let sid = uuid(&res.body["id"]);
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let bob: Uuid = member.user_id().parse().unwrap();

    let mut ws = connect(addr, &member).await;
    send(&mut ws, json!({ "op": "s", "s": sid })).await;
    until(&mut ws, |f| f["op"] == "ok").await;

    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED);
    access_changed(&mut ws, sid).await;
    let rid = res.body["id"].as_str().unwrap().to_owned();

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "color": "pink" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    access_changed(&mut ws, sid).await;

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "permissions": ["manage_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    access_changed(&mut ws, sid).await;

    let res = set_roles(&mut owner, sid, bob, json!([rid])).await;
    assert_eq!(res.status, StatusCode::OK);
    access_changed(&mut ws, sid).await;

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    access_changed(&mut ws, sid).await;

    let res = create_role(&mut owner, sid, json!({ "name": "Neu", "color": "green" })).await;
    assert_eq!(res.status, StatusCode::CREATED);
    access_changed(&mut ws, sid).await;
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/roles/order"),
            Some(json!({ "role_ids": [res.body["id"], rid] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    access_changed(&mut ws, sid).await;

    let res = duplicate(&mut owner, &rid, "Moderation (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    access_changed(&mut ws, sid).await;

    let res = owner
        .send(Method::DELETE, &format!("/api/roles/{rid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    access_changed(&mut ws, sid).await;
}

// The role hierarchy (GEL-317).

/// Joins `client` to the server through a fresh invite of the owner's.
pub async fn join(owner: &mut Client, client: &mut Client, server: Uuid) {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let code = invite.body["code"].as_str().unwrap();
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// A role the owner creates through the API; its id.
pub async fn owner_role(
    owner: &mut Client,
    server: Uuid,
    name: &str,
    permissions: Value,
) -> String {
    let res = create_role(
        owner,
        server,
        json!({ "name": name, "color": "blue", "permissions": permissions }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

pub fn refused(res: &common::Response, code: &str) {
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{code}: {}", res.body);
    assert_eq!(res.body["error"], code, "{}", res.body);
}

pub async fn role_row(client: &mut Client, server: Uuid, role: &str) -> Value {
    let detail = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    detail.body["roles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == role)
        .cloned()
        .unwrap_or(Value::Null)
}

pub async fn roles_of(client: &mut Client, server: Uuid, user: &str) -> Value {
    let detail = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    detail.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user_id"] == user)
        .unwrap()["role_ids"]
        .clone()
}

/// Ada owns the server; Bob manages it through "Verwaltung", ranked second
/// of three; Cara holds no role.
pub struct Ranked {
    pub owner: Client,
    pub bob: Client,
    pub cara: Client,
    pub sid: Uuid,
    pub lead: String,
    pub admin: String,
    pub regulars: String,
}

pub async fn ranked(pool: &PgPool) -> Ranked {
    let (mut owner, bob, server) = owner_and_member(pool).await;
    let sid = uuid(&server["id"]);
    let mut cara = user(pool, "cara@example.com", "Cara").await;
    join(&mut owner, &mut cara, sid).await;
    let lead = owner_role(
        &mut owner,
        sid,
        "Leitung",
        json!(["manage_server", "moderate_members"]),
    )
    .await;
    let admin = owner_role(&mut owner, sid, "Verwaltung", json!(["manage_server"])).await;
    let regulars = owner_role(&mut owner, sid, "Stammgäste", json!([])).await;
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    let res = set_roles(&mut owner, sid, bob_id, json!([admin])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    Ranked {
        owner,
        bob,
        cara,
        sid,
        lead,
        admin,
        regulars,
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_grants_only_flags_they_hold(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        sid,
        regulars,
        ..
    } = ranked(&pool).await;

    let res = create_role(
        &mut bob,
        sid,
        json!({ "name": "Mods", "color": "blue", "permissions": ["moderate_members"] }),
    )
    .await;
    refused(&res, "permission_not_held");
    let res = create_role(
        &mut bob,
        sid,
        json!({ "name": "Helfer", "color": "blue", "permissions": ["manage_server", "send_files"] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);

    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["send_files", "manage_messages"] })),
        )
        .await;
    refused(&res, "permission_not_held");
    assert_eq!(
        role_row(&mut bob, sid, &regulars).await["permissions"],
        json!([])
    );
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["send_files"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // Taking away a flag one lacks is no grant.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["send_files", "moderate_members"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "the owner grants anything");
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["moderate_members"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["permissions"], json!(["moderate_members"]));

    // "Alle Mitglieder" likewise.
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "mention_everyone"] })),
        )
        .await;
    refused(&res, "permission_not_held");
    let res = bob
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(
        res.body["member_permissions"],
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
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "join_voice"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages", "mention_everyone"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_edits_and_deletes_only_roles_below_their_own(pool: PgPool) {
    let Ranked {
        mut bob,
        sid,
        lead,
        admin,
        regulars,
        ..
    } = ranked(&pool).await;

    for role in [&lead, &admin] {
        let res = bob
            .send(
                Method::PATCH,
                &format!("/api/roles/{role}"),
                Some(json!({ "name": "Neu" })),
            )
            .await;
        refused(&res, "role_hierarchy");
        // The rank comes before the flags.
        let res = bob
            .send(
                Method::PATCH,
                &format!("/api/roles/{role}"),
                Some(json!({ "permissions": ["manage_server", "go_live", "manage_channels"] })),
            )
            .await;
        refused(&res, "role_hierarchy");
        let res = bob
            .send(Method::DELETE, &format!("/api/roles/{role}"), None)
            .await;
        refused(&res, "role_hierarchy");
    }
    // The body comes before the rank.
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{lead}"),
            Some(json!({ "color": "black" })),
        )
        .await;
    assert_eq!(field(&res, "color"), "invalid");
    assert_eq!(role_row(&mut bob, sid, &lead).await["name"], "Leitung");
    assert_eq!(role_row(&mut bob, sid, &admin).await["name"], "Verwaltung");

    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "name": "Gäste", "color": "green" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(Method::DELETE, &format!("/api/roles/{regulars}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_assigns_and_removes_only_roles_below_their_own(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        cara,
        sid,
        lead,
        admin,
        regulars,
    } = ranked(&pool).await;
    let cara_id: Uuid = cara.user_id().parse().unwrap();
    let bob_id: Uuid = bob.user_id().parse().unwrap();

    for roles in [json!([lead]), json!([admin]), json!([regulars, admin])] {
        let res = set_roles(&mut bob, sid, cara_id, roles.clone()).await;
        refused(&res, "role_hierarchy");
    }
    assert_eq!(roles_of(&mut bob, sid, cara.user_id()).await, json!([]));
    let res = set_roles(&mut bob, sid, cara_id, json!([regulars])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // A role below whose flags Bob lacks: he may take it away, not give it.
    let mods = owner_role(&mut owner, sid, "Moderation", json!(["moderate_members"])).await;
    let res = set_roles(&mut bob, sid, cara_id, json!([regulars, mods])).await;
    refused(&res, "permission_not_held");
    let res = set_roles(&mut owner, sid, cara_id, json!([lead, mods])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    // Removing "Leitung", above him, is refused; "Moderation" below goes.
    let res = set_roles(&mut bob, sid, cara_id, json!([])).await;
    refused(&res, "role_hierarchy");
    let res = set_roles(&mut bob, sid, cara_id, json!([lead])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(roles_of(&mut bob, sid, cara.user_id()).await, json!([lead]));

    // Bob may add a lower role to himself, keeping his own.
    let res = set_roles(&mut bob, sid, bob_id, json!([admin, regulars])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["role_ids"], json!([admin, regulars]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_takes_manage_server_from_themselves(pool: PgPool) {
    let (mut owner, mut bob, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob_id: Uuid = bob.user_id().parse().unwrap();
    // Bob ranks by "Team"; manage_server comes from "Rechte", below it.
    let team = owner_role(&mut owner, sid, "Team", json!([])).await;
    let rights = owner_role(&mut owner, sid, "Rechte", json!(["manage_server"])).await;
    let res = set_roles(&mut owner, sid, bob_id, json!([team, rights])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{rights}"),
            Some(json!({ "permissions": ["send_messages"] })),
        )
        .await;
    refused(&res, "own_manage_server");
    assert_eq!(
        role_row(&mut bob, sid, &rights).await["permissions"],
        json!(["manage_server"]),
        "rolled back"
    );
    let res = bob
        .send(Method::DELETE, &format!("/api/roles/{rights}"), None)
        .await;
    refused(&res, "own_manage_server");
    assert_eq!(role_row(&mut bob, sid, &rights).await["name"], "Rechte");
    let res = set_roles(&mut bob, sid, bob_id, json!([team])).await;
    refused(&res, "own_manage_server");
    assert_eq!(
        roles_of(&mut bob, sid, &bob_id.to_string()).await,
        json!([team, rights])
    );

    // With manage_server from "Alle Mitglieder" too, "Rechte" may go; then
    // the base role carries it and keeps it.
    let base = json!(["view_channels", "manage_server", "send_messages"]);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": base })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(Method::DELETE, &format!("/api/roles/{rights}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages"] })),
        )
        .await;
    refused(&res, "own_manage_server");
    let res = bob
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(res.body["member_permissions"], base, "rolled back");

    // The owner always holds it, so may take it from everyone else.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "send_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

pub async fn reorder(client: &mut Client, server: Uuid, body: Value) -> common::Response {
    client
        .send(
            Method::PUT,
            &format!("/api/servers/{server}/roles/order"),
            Some(body),
        )
        .await
}

fn order_of(res: &common::Response) -> Vec<(String, i64)> {
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["id"].as_str().unwrap().to_owned(),
                r["position"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_owner_orders_every_role(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let mut outsider = user(&pool, "outsider@example.com", "Dora").await;
    let a = owner_role(&mut owner, sid, "A", json!([])).await;
    let b = owner_role(&mut owner, sid, "B", json!([])).await;
    let c = owner_role(&mut owner, sid, "C", json!([])).await;
    let res = owner
        .send(Method::DELETE, &format!("/api/roles/{b}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);

    let res = reorder(&mut owner, sid, json!({ "role_ids": [c, a] })).await;
    assert_eq!(order_of(&res), vec![(c.clone(), 0), (a.clone(), 1)]);
    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(detail.body["roles"], res.body, "renumbered densely");
    // The current order again changes nothing.
    let again = reorder(&mut owner, sid, json!({ "role_ids": [c, a] })).await;
    assert_eq!(again.body, res.body);

    let other = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Anderer" })),
        )
        .await;
    let foreign = owner_role(&mut owner, uuid(&other.body["id"]), "Fremd", json!([])).await;
    for body in [
        json!({}),
        json!({ "role_ids": null }),
        json!({ "role_ids": "x" }),
        json!({ "role_ids": [c] }),
        json!({ "role_ids": [c, a, a] }),
        json!({ "role_ids": [c, c] }),
        json!({ "role_ids": [c, a, b] }),
        json!({ "role_ids": [c, a, foreign] }),
        json!({ "role_ids": [c, foreign] }),
        json!({ "role_ids": [c, "nope"] }),
        json!({ "role_ids": [c, 1] }),
    ] {
        let res = reorder(&mut owner, sid, body.clone()).await;
        assert_eq!(field(&res, "role_ids"), "invalid", "{body}");
    }

    let res = reorder(&mut member, sid, json!({ "role_ids": [a, c] })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    assert_eq!(res.body["error"], "forbidden");
    let res = reorder(&mut outsider, sid, json!({ "role_ids": [a, c] })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(detail.body["roles"][0]["id"], c.as_str(), "unchanged");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_orders_only_roles_below_their_own(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        mut cara,
        sid,
        lead,
        admin,
        regulars,
    } = ranked(&pool).await;
    let mods = owner_role(&mut owner, sid, "Moderation", json!([])).await;

    for order in [
        json!([admin, lead, regulars, mods]),
        json!([lead, regulars, admin, mods]),
        json!([regulars, lead, admin, mods]),
    ] {
        let res = reorder(&mut bob, sid, json!({ "role_ids": order })).await;
        refused(&res, "role_hierarchy");
    }
    let res = reorder(
        &mut bob,
        sid,
        json!({ "role_ids": [lead, admin, mods, regulars] }),
    )
    .await;
    assert_eq!(
        order_of(&res),
        vec![
            (lead.clone(), 0),
            (admin.clone(), 1),
            (mods.clone(), 2),
            (regulars.clone(), 3)
        ]
    );

    // A manager without a role of their own outranks no role.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({ "member_permissions": ["view_channels", "manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = reorder(
        &mut cara,
        sid,
        json!({ "role_ids": [lead, admin, regulars, mods] }),
    )
    .await;
    refused(&res, "role_hierarchy");
    let res = reorder(
        &mut cara,
        sid,
        json!({ "role_ids": [lead, admin, mods, regulars] }),
    )
    .await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "the current order: {}",
        res.body
    );
}

// Several members of one role at once (GEL-88).

async fn change_members(client: &mut Client, role: &str, body: Value) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/roles/{role}/members"),
            Some(body),
        )
        .await
}

/// User ids in the answer's order, by id.
fn by_id(ids: &[&str]) -> Value {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    json!(ids)
}

/// `n` ids of nobody.
fn strangers(n: usize) -> Vec<String> {
    (0..n).map(|_| Uuid::new_v4().to_string()).collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_gains_and_loses_several_members_at_once(pool: PgPool) {
    let Ranked {
        mut owner,
        bob,
        cara,
        sid,
        admin,
        regulars,
        ..
    } = ranked(&pool).await;
    let mut dave = user(&pool, "dave@example.com", "Dave").await;
    join(&mut owner, &mut dave, sid).await;
    let ada = owner.user_id().to_owned();
    let (bob, cara, dave) = (bob.user_id(), cara.user_id(), dave.user_id());

    let res = change_members(&mut owner, &regulars, json!({ "add": [bob, cara, bob] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body,
        json!({ "role_id": regulars, "user_ids": by_id(&[bob, cara]) })
    );

    // One call adds and removes; adding a holder changes nothing for them.
    let res = change_members(
        &mut owner,
        &regulars,
        json!({ "add": [dave, cara], "remove": [bob] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], by_id(&[cara, dave]));
    assert_eq!(roles_of(&mut owner, sid, bob).await, json!([admin]));
    assert_eq!(roles_of(&mut owner, sid, dave).await, json!([regulars]));

    // The owner and strangers hold nothing to remove; no list is no change.
    for body in [
        json!({ "remove": [ada, Uuid::new_v4()] }),
        json!({}),
        json!({ "add": null, "remove": [] }),
    ] {
        let res = change_members(&mut owner, &regulars, body.clone()).await;
        assert_eq!(res.status, StatusCode::OK, "{body}: {}", res.body);
        assert_eq!(res.body["user_ids"], by_id(&[cara, dave]), "{body}");
    }
}

/// Ada owns a server; Bob joined it and follows it on a socket.
pub async fn watched(pool: PgPool) -> (AppState, Client, Client, Uuid, Ws) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = Client::with_state(state.clone());
    owner.bootstrap().await;
    let res = owner
        .register("owner@example.com", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mut member = Client::with_state(state.clone());
    member.bootstrap().await;
    let res = member
        .register("member@example.com", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = owner
        .send(
            Method::POST,
            "/api/servers",
            Some(json!({ "name": "Team" })),
        )
        .await;
    let sid = uuid(&res.body["id"]);
    join(&mut owner, &mut member, sid).await;
    let mut ws = connect(addr, &member).await;
    send(&mut ws, json!({ "op": "s", "s": sid })).await;
    until(&mut ws, |f| f["op"] == "ok").await;
    (state, owner, member, sid, ws)
}

/// Publishes a marker on the server topic and returns the frames that
/// reached `ws` before it. Events go out in the order they were published.
pub async fn before_marker(state: &AppState, ws: &mut Ws, server: Uuid) -> Vec<Value> {
    publish_server(
        state,
        server,
        EventKind::C,
        None,
        Some(json!({ "marker": true })),
    )
    .await
    .unwrap();
    ws::until_skipping(ws, |f| f["op"] == "e" && f["d"]["marker"] == true)
        .await
        .1
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn changing_a_roles_members_announces_only_a_change(pool: PgPool) {
    let (state, mut owner, member, sid, mut ws) = watched(pool).await;
    let ada = owner.user_id().to_owned();
    let bob = member.user_id();
    let rid = owner_role(&mut owner, sid, "Stammgäste", json!([])).await;
    access_changed(&mut ws, sid).await;

    let res = change_members(&mut owner, &rid, json!({ "add": [bob] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    access_changed(&mut ws, sid).await;

    // The same again, and removing someone who never held it: nothing
    // changes and nothing is sent.
    for body in [json!({ "add": [bob] }), json!({ "remove": [ada] })] {
        let res = change_members(&mut owner, &rid, body.clone()).await;
        assert_eq!(res.status, StatusCode::OK, "{body}: {}", res.body);
        assert_eq!(res.body["user_ids"], json!([bob]), "{body}");
    }
    let before = before_marker(&state, &mut ws, sid).await;
    assert!(
        !before.iter().any(|f| f["op"] == "e" && f["d"]["k"] == "a"),
        "{before:?}"
    );

    let res = change_members(&mut owner, &rid, json!({ "remove": [bob] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], json!([]));
    access_changed(&mut ws, sid).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_member_bodies_are_validated(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        cara,
        sid,
        lead,
        regulars,
        ..
    } = ranked(&pool).await;
    let eve = user(&pool, "eve@example.com", "Eve").await;
    let ada = owner.user_id().to_owned();
    let (cara, eve) = (cara.user_id(), eve.user_id());

    for (body, name, error) in [
        (json!({ "add": cara }), "add", "invalid"),
        (json!({ "add": [1] }), "add", "invalid"),
        (json!({ "add": ["nope"] }), "add", "invalid"),
        (json!({ "remove": { "id": cara } }), "remove", "invalid"),
        (
            json!({ "add": [cara], "remove": [cara] }),
            "remove",
            "invalid",
        ),
        // Not a member, nobody at all, the owner.
        (json!({ "add": [eve] }), "add", "invalid"),
        (json!({ "add": [Uuid::new_v4()] }), "add", "invalid"),
        (json!({ "add": [cara, ada] }), "add", "invalid"),
        (json!({ "remove": strangers(51) }), "members", "too_many"),
        (
            json!({ "add": [cara], "remove": strangers(50) }),
            "members",
            "too_many",
        ),
    ] {
        let res = change_members(&mut owner, &regulars, body.clone()).await;
        assert_eq!(field(&res, name), error, "{body}");
    }
    assert_eq!(roles_of(&mut owner, sid, cara).await, json!([]));

    // Fifty distinct ids are fine; a repeated id counts once.
    let res = change_members(
        &mut owner,
        &regulars,
        json!({ "add": [cara], "remove": strangers(49) }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], json!([cara]));
    let res = change_members(&mut owner, &regulars, json!({ "remove": vec![eve; 51] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // The body comes before the rank.
    let res = change_members(&mut bob, &lead, json!({ "add": ["nope"] })).await;
    assert_eq!(field(&res, "add"), "invalid");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_members_need_manage_server_and_membership(pool: PgPool) {
    let Ranked {
        mut cara,
        sid,
        regulars,
        ..
    } = ranked(&pool).await;
    let cara_id = cara.user_id().to_owned();

    // Forbidden comes before the body.
    for body in [json!({ "add": [cara_id] }), json!({ "add": "nope" })] {
        let res = change_members(&mut cara, &regulars, body).await;
        refused(&res, "forbidden");
    }
    assert_eq!(roles_of(&mut cara, sid, &cara_id).await, json!([]));

    // An unknown role, or one of a server the caller is not in: 404.
    let mut eve = user(&pool, "eve@example.com", "Eve").await;
    let res = change_members(&mut eve, &regulars, json!({ "add": [cara_id] })).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let res = change_members(&mut cara, &Uuid::new_v4().to_string(), json!({})).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_changes_the_members_of_roles_below_their_own_only(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        cara,
        sid,
        lead,
        admin,
        regulars,
    } = ranked(&pool).await;
    let (bob_id, cara) = (bob.user_id().to_owned(), cara.user_id());
    let res = set_roles(&mut owner, sid, cara.parse().unwrap(), json!([lead])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // "Leitung" above him and "Verwaltung", his own; the rank comes before
    // the flags "Leitung" carries and he lacks.
    for (role, body) in [
        (&lead, json!({ "add": [bob_id] })),
        (&lead, json!({ "remove": [cara] })),
        (&admin, json!({ "add": [cara] })),
        (&admin, json!({ "remove": [bob_id] })),
    ] {
        let res = change_members(&mut bob, role, body.clone()).await;
        refused(&res, "role_hierarchy");
    }
    assert_eq!(roles_of(&mut bob, sid, cara).await, json!([lead]));
    assert_eq!(roles_of(&mut bob, sid, &bob_id).await, json!([admin]));
    // A call that changes nothing checks no rank.
    let res = change_members(&mut bob, &lead, json!({ "remove": [bob_id] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], json!([cara]));

    let res = change_members(&mut bob, &regulars, json!({ "add": [cara, bob_id] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], by_id(&[cara, &bob_id]));

    // A role below whose flags he lacks: he may take it away, not give it.
    let mods = owner_role(&mut owner, sid, "Moderation", json!(["moderate_members"])).await;
    let res = change_members(&mut owner, &mods, json!({ "add": [cara] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = change_members(
        &mut bob,
        &mods,
        json!({ "add": [bob_id], "remove": [cara] }),
    )
    .await;
    refused(&res, "permission_not_held");
    assert_eq!(
        roles_of(&mut bob, sid, cara).await,
        json!([lead, regulars, mods])
    );
    let res = change_members(&mut bob, &mods, json!({ "remove": [cara] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["user_ids"], json!([]));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn nobody_leaves_the_role_that_gives_them_manage_server(pool: PgPool) {
    let (mut owner, mut bob, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let mut cara = user(&pool, "cara@example.com", "Cara").await;
    join(&mut owner, &mut cara, sid).await;
    let (bob_id, cara) = (bob.user_id().to_owned(), cara.user_id());
    // Bob ranks by "Team"; manage_server comes from "Rechte", below it.
    let team = owner_role(&mut owner, sid, "Team", json!([])).await;
    let rights = owner_role(&mut owner, sid, "Rechte", json!(["manage_server"])).await;
    let res = set_roles(
        &mut owner,
        sid,
        bob_id.parse().unwrap(),
        json!([team, rights]),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = change_members(
        &mut bob,
        &rights,
        json!({ "add": [cara], "remove": [bob_id] }),
    )
    .await;
    refused(&res, "own_manage_server");
    assert_eq!(
        roles_of(&mut bob, sid, &bob_id).await,
        json!([team, rights]),
        "rolled back"
    );
    assert_eq!(
        roles_of(&mut bob, sid, cara).await,
        json!([]),
        "rolled back"
    );
}

/// GEL-321: "In der Mitgliederliste getrennt anzeigen" is the role's
/// `hoist`, off for a new role, set on create and edit like the name, and
/// seen by every member in the server's detail.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn hoist_round_trips_and_follows_the_rank(pool: PgPool) {
    a_switch_round_trips_and_follows_the_rank(&pool, "hoist").await;
}

/// GEL-107: "Jeder darf diese Rolle erwähnen" is the role's `mentionable`,
/// under the same rules as `hoist`.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn mentionable_round_trips_and_follows_the_rank(pool: PgPool) {
    a_switch_round_trips_and_follows_the_rank(&pool, "mentionable").await;
}

/// The role's boolean `switch`: off for a new role, set on create and edit
/// like the name, and seen by every member in the server's detail.
async fn a_switch_round_trips_and_follows_the_rank(pool: &PgPool, switch: &str) {
    let Ranked {
        mut owner,
        mut bob,
        mut cara,
        sid,
        lead,
        regulars,
        ..
    } = ranked(pool).await;
    assert_eq!(role_row(&mut cara, sid, &regulars).await[switch], false);

    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Gäste", "color": "green", switch: true }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body[switch], true);
    let guests = res.body["id"].as_str().unwrap().to_owned();
    assert_eq!(role_row(&mut cara, sid, &guests).await[switch], true);

    // Bob manages the server below "Leitung": he turns it on for
    // "Stammgäste", not for "Leitung". Only the switch changes.
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ switch: true })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body[switch], true);
    assert_eq!(res.body["name"], "Stammgäste");
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{lead}"),
            Some(json!({ switch: true })),
        )
        .await;
    refused(&res, "role_hierarchy");
    assert_eq!(role_row(&mut cara, sid, &lead).await[switch], false);

    // Another edit keeps it; `false` takes it back.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "color": "pink" })),
        )
        .await;
    assert_eq!(res.body[switch], true, "{}", res.body);
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ switch: false })),
        )
        .await;
    assert_eq!(res.body[switch], false, "{}", res.body);
    assert_eq!(role_row(&mut cara, sid, &regulars).await[switch], false);

    // Not a boolean: the body does not match.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ switch: "yes" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.body);
}

/// GEL-323: twelve colours and `none`, in swatch order.
const COLORS: [&str; 13] = [
    "amber", "blue", "green", "pink", "violet", "coral", "red", "yellow", "lime", "teal", "indigo",
    "fuchsia", "none",
];

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_takes_any_of_twelve_colours_or_none(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    for color in COLORS {
        let res = create_role(&mut owner, sid, json!({ "name": color, "color": color })).await;
        assert_eq!(res.status, StatusCode::CREATED, "{color}: {}", res.body);
        assert_eq!(res.body["color"], color);
    }
    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let seen: Vec<&str> = detail.body["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|role| role["color"].as_str().unwrap())
        .collect();
    assert_eq!(seen, COLORS, "every member sees them, `none` as a string");

    let amber = detail.body["roles"][0]["id"].as_str().unwrap().to_owned();
    for color in ["none", "fuchsia"] {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/roles/{amber}"),
                Some(json!({ "color": color })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{color}: {}", res.body);
        assert_eq!(res.body["color"], color);
    }

    for color in ["orange", "None", "#e0a04a"] {
        let res = create_role(&mut owner, sid, json!({ "name": "Neu", "color": color })).await;
        assert_eq!(field(&res, "color"), "invalid", "{color}");
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/roles/{amber}"),
                Some(json!({ "color": color })),
            )
            .await;
        assert_eq!(field(&res, "color"), "invalid", "{color}");
    }
}

pub async fn patch_role(client: &mut Client, role: &str, body: Value) -> common::Response {
    client
        .send(Method::PATCH, &format!("/api/roles/{role}"), Some(body))
        .await
}

/// GEL-82: a second palette colour draws the role's names as a gradient.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_draws_a_gradient_of_two_different_palette_colours(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Mods", "color": "blue", "color2": "violet" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["color2"], "violet");
    let mods = res.body["id"].as_str().unwrap().to_owned();
    assert_eq!(role_row(&mut member, sid, &mods).await["color2"], "violet");
    for body in [
        json!({ "name": "Einfarbig", "color": "blue" }),
        json!({ "name": "Leer", "color": "blue", "color2": "" }),
    ] {
        let res = create_role(&mut owner, sid, body).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["color2"], Value::Null, "{}", res.body);
    }
    for (color, color2) in [
        ("blue", "blue"),
        ("none", "violet"),
        ("blue", "none"),
        ("blue", "orange"),
        ("blue", "Violet"),
    ] {
        let res = create_role(
            &mut owner,
            sid,
            json!({ "name": "Neu", "color": color, "color2": color2 }),
        )
        .await;
        assert_eq!(field(&res, "color2"), "invalid", "{color} {color2}");
    }

    // Absent keeps it, `""` clears it, a value sets it.
    let res = patch_role(&mut owner, &mods, json!({ "name": "Moderation" })).await;
    assert_eq!(res.body["color2"], "violet", "{}", res.body);
    let res = patch_role(&mut owner, &mods, json!({ "color2": "" })).await;
    assert_eq!(res.body["color2"], Value::Null, "{}", res.body);
    let res = patch_role(&mut owner, &mods, json!({ "color2": "teal" })).await;
    assert_eq!(res.body["color2"], "teal", "{}", res.body);
    let res = patch_role(
        &mut owner,
        &mods,
        json!({ "color": "red", "color2": "lime" }),
    )
    .await;
    assert_eq!(
        (&res.body["color"], &res.body["color2"]),
        (&json!("red"), &json!("lime"))
    );
    for body in [
        json!({ "color2": "red" }),
        json!({ "color2": "pink", "color": "pink" }),
        json!({ "color2": "pink", "color": "none" }),
        json!({ "color2": "none" }),
    ] {
        let res = patch_role(&mut owner, &mods, body.clone()).await;
        assert_eq!(field(&res, "color2"), "invalid", "{body}");
    }
    let row = role_row(&mut member, sid, &mods).await;
    assert_eq!(
        (&row["color"], &row["color2"]),
        (&json!("red"), &json!("lime"))
    );

    // With `color` alone a gradient that still fits stays, one the new
    // colour breaks goes instead of failing the edit.
    let res = patch_role(&mut owner, &mods, json!({ "color": "amber" })).await;
    assert_eq!(
        (&res.body["color"], &res.body["color2"]),
        (&json!("amber"), &json!("lime"))
    );
    let res = patch_role(&mut owner, &mods, json!({ "color": "lime" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["color"], &res.body["color2"]),
        (&json!("lime"), &Value::Null)
    );
    let res = patch_role(&mut owner, &mods, json!({ "color2": "teal" })).await;
    assert_eq!(res.body["color2"], "teal", "{}", res.body);
    let res = patch_role(&mut owner, &mods, json!({ "color": "none" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["color"], &res.body["color2"]),
        (&json!("none"), &Value::Null)
    );
    let row = role_row(&mut member, sid, &mods).await;
    assert_eq!(
        (&row["color"], &row["color2"]),
        (&json!("none"), &Value::Null)
    );
}

/// GEL-82: a role's icon is one standard emoji, stored as a reaction is.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_has_one_standard_emoji_as_its_icon(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Herz", "color": "red", "icon": "❤" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["icon"], "❤️", "the fully-qualified form");
    let heart = res.body["id"].as_str().unwrap().to_owned();
    for body in [
        json!({ "name": "Ohne", "color": "red" }),
        json!({ "name": "Leer", "color": "red", "icon": "" }),
    ] {
        let res = create_role(&mut owner, sid, body).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        assert_eq!(res.body["icon"], Value::Null, "{}", res.body);
    }

    let res = patch_role(&mut owner, &heart, json!({ "icon": "👩‍💻" })).await;
    assert_eq!(res.body["icon"], "👩‍💻", "{}", res.body);
    let res = patch_role(&mut owner, &heart, json!({ "color": "blue" })).await;
    assert_eq!(res.body["icon"], "👩‍💻", "absent keeps it: {}", res.body);
    assert_eq!(role_row(&mut member, sid, &heart).await["icon"], "👩‍💻");

    let server_emoji = format!("<:party:{}>", Uuid::new_v4());
    for raw in ["x", "🛡️🛡️", ":shield:", server_emoji.as_str(), "🛡️ x"] {
        let res = create_role(
            &mut owner,
            sid,
            json!({ "name": "Neu", "color": "red", "icon": raw }),
        )
        .await;
        assert_eq!(field(&res, "icon"), "invalid", "{raw}");
        let res = patch_role(&mut owner, &heart, json!({ "icon": raw })).await;
        assert_eq!(field(&res, "icon"), "invalid", "{raw}");
    }

    let res = patch_role(&mut owner, &heart, json!({ "icon": "" })).await;
    assert_eq!(res.body["icon"], Value::Null, "{}", res.body);
    assert_eq!(
        role_row(&mut member, sid, &heart).await["icon"],
        Value::Null
    );
}

/// Whoever may edit a role may set its gradient and icon (GEL-82); a role
/// above their own stays as it is.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn gradient_and_icon_follow_the_rank(pool: PgPool) {
    let Ranked {
        mut bob,
        mut cara,
        sid,
        lead,
        regulars,
        ..
    } = ranked(&pool).await;
    let style = json!({ "color2": "violet", "icon": "🛡️" });
    let res = patch_role(&mut bob, &regulars, style.clone()).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        (&res.body["color2"], &res.body["icon"]),
        (&json!("violet"), &json!("🛡️"))
    );
    let res = patch_role(&mut bob, &lead, style).await;
    refused(&res, "role_hierarchy");
    let row = role_row(&mut cara, sid, &lead).await;
    assert_eq!((&row["color2"], &row["icon"]), (&Value::Null, &Value::Null));
}

/// `role.update` records the second colour and the icon (GEL-82), also when
/// a new first colour drops the gradient.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn gradient_and_icon_changes_reach_the_audit_log(pool: PgPool) {
    let (mut owner, _member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Mods", "color": "blue", "color2": "violet", "icon": "🛡️" }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mods = res.body["id"].as_str().unwrap().to_owned();
    let res = patch_role(&mut owner, &mods, json!({ "color2": "teal", "icon": "" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = patch_role(&mut owner, &mods, json!({ "icon": "❤" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = patch_role(&mut owner, &mods, json!({ "color": "none" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let log = crate::server_audit::entries(&mut owner, &sid.to_string(), "role").await;
    let changes: Vec<&Value> = log.iter().map(|entry| &entry["changes"]).collect();
    assert_eq!(
        changes[..3],
        [
            &json!({
                "color": { "old": "blue", "new": null },
                "color2": { "old": "teal", "new": null },
            }),
            &json!({ "icon": { "old": "", "new": "❤️" } }),
            &json!({
                "color2": { "old": "violet", "new": "teal" },
                "icon": { "old": "🛡️", "new": "" },
            }),
        ]
    );
}

pub async fn duplicate(client: &mut Client, role: &str, name: &str) -> common::Response {
    client
        .send(
            Method::POST,
            &format!("/api/roles/{role}/duplicate"),
            Some(json!({ "name": name })),
        )
        .await
}

/// The server's roles as `(name, position)`, highest first.
async fn ranking(client: &mut Client, server: Uuid) -> Vec<(String, i64)> {
    let detail = client
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await;
    detail.body["roles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|role| {
            (
                role["name"].as_str().unwrap().to_owned(),
                role["position"].as_i64().unwrap(),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_copy_takes_colour_flags_hoist_mentionable_and_channel_access_but_no_members(
    pool: PgPool,
) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob: Uuid = member.user_id().parse().unwrap();
    let res = create_role(
        &mut owner,
        sid,
        json!({
            "name": "Moderation",
            "color": "teal",
            "color2": "indigo",
            "icon": "🛡️",
            "permissions": ["moderate_members", "manage_messages"],
            "hoist": true,
            "mentionable": true
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let source = res.body;
    let rid = source["id"].as_str().unwrap().to_owned();
    let res = set_roles(&mut owner, sid, bob, json!([rid])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let channel = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .clone();
    limit(&pool, sid, uuid(&channel), &[uuid(&source["id"])]).await;
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{}", channel.as_str().unwrap()),
            Some(json!({ "send_role_ids": [rid] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/categories"),
            Some(json!({ "name": "Intern", "role_ids": [rid], "send_role_ids": [rid] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let category = res.body["id"].clone();

    let res = duplicate(&mut owner, &rid, "  Moderation (Kopie) ").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let copy = res.body;
    assert_ne!(copy["id"], source["id"]);
    assert_eq!(copy["server_id"], source["server_id"]);
    assert_eq!(copy["name"], "Moderation (Kopie)");
    assert_eq!(copy["color"], "teal");
    assert_eq!(copy["color2"], "indigo");
    assert_eq!(copy["icon"], "🛡️");
    assert_eq!(
        copy["permissions"],
        json!(["moderate_members", "manage_messages"])
    );
    assert_eq!(copy["hoist"], true);
    assert_eq!(copy["mentionable"], true);
    assert_eq!(copy["position"], 1);
    assert_eq!(role_row(&mut member, sid, &rid).await, source, "unchanged");

    let detail = member
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let limited = detail.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == channel)
        .unwrap();
    let mut access: Vec<Value> = limited["role_ids"].as_array().unwrap().clone();
    access.sort_by_key(|id| id.as_str().unwrap().to_owned());
    let mut expected = vec![source["id"].clone(), copy["id"].clone()];
    expected.sort_by_key(|id| id.as_str().unwrap().to_owned());
    assert_eq!(access, expected, "the copy reaches the same channels");
    let mut talks: Vec<Value> = limited["send_role_ids"].as_array().unwrap().clone();
    talks.sort_by_key(|id| id.as_str().unwrap().to_owned());
    assert_eq!(talks, expected, "and writes where the original writes");
    let detail = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    let limited = detail.body["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == category)
        .unwrap();
    for field in ["role_ids", "send_role_ids"] {
        let mut ids: Vec<Value> = limited[field].as_array().unwrap().clone();
        ids.sort_by_key(|id| id.as_str().unwrap().to_owned());
        assert_eq!(ids, expected, "the copy is in the category's {field}");
    }
    assert_eq!(
        roles_of(&mut member, sid, &bob.to_string()).await,
        json!([rid]),
        "Bob holds the original only"
    );

    // A colourless role stays colourless.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({ "color": "none" })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = duplicate(&mut owner, &rid, "Moderation 2").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["color"], "none");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_copy_ranks_directly_below_its_original(pool: PgPool) {
    let (mut owner, _member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let lead = owner_role(&mut owner, sid, "Leitung", json!([])).await;
    owner_role(&mut owner, sid, "Verwaltung", json!([])).await;
    let regulars = owner_role(&mut owner, sid, "Stammgäste", json!([])).await;

    let res = duplicate(&mut owner, &lead, "Leitung (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let res = duplicate(&mut owner, &regulars, "Stammgäste (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let expected: Vec<(String, i64)> = [
        "Leitung",
        "Leitung (Kopie)",
        "Verwaltung",
        "Stammgäste",
        "Stammgäste (Kopie)",
    ]
    .into_iter()
    .zip(0..)
    .map(|(name, position)| (name.to_owned(), position))
    .collect();
    assert_eq!(ranking(&mut owner, sid).await, expected);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_copies_are_validated(pool: PgPool) {
    let (mut owner, _member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let rid = owner_role(&mut owner, sid, "Moderation", json!([])).await;
    owner_role(&mut owner, sid, "Stammgäste", json!([])).await;

    for (name, code) in [
        ("", "required"),
        ("moderation", "taken"),
        ("STAMMGÄSTE", "taken"),
        ("Inhaber", "taken"),
        ("a\u{1}b", "invalid"),
    ] {
        let res = duplicate(&mut owner, &rid, name).await;
        assert_eq!(field(&res, "name"), code, "{name:?}");
    }
    let res = duplicate(&mut owner, &rid, &"x".repeat(33)).await;
    assert_eq!(field(&res, "name"), "too_long");
    let res = owner
        .send(
            Method::POST,
            &format!("/api/roles/{rid}/duplicate"),
            Some(json!({})),
        )
        .await;
    assert_eq!(field(&res, "name"), "required");

    let res = duplicate(&mut owner, &Uuid::new_v4().to_string(), "Neu").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let mut outsider = user(&pool, "outsider@example.com", "Cara").await;
    let res = duplicate(&mut outsider, &rid, "Neu").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    assert_eq!(ranking(&mut owner, sid).await.len(), 2, "nothing was made");

    for n in 2..50 {
        insert_role(&pool, sid, &format!("Rolle {n}"), 0, n).await;
    }
    let res = duplicate(&mut owner, &rid, "Einundfünfzig").await;
    assert_eq!(field(&res, "roles"), "too_many");
    assert_eq!(ranking(&mut owner, sid).await.len(), 50);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_member_copies_only_roles_below_their_own_with_flags_they_hold(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        mut cara,
        sid,
        lead,
        admin,
        regulars,
    } = ranked(&pool).await;

    // Without manage_server, before the body.
    for name in ["Kopie", ""] {
        let res = duplicate(&mut cara, &regulars, name).await;
        refused(&res, "forbidden");
    }
    // The body comes before the rank, the rank before the flags: "Leitung"
    // carries moderate_members, which Bob lacks.
    let res = duplicate(&mut bob, &lead, "Verwaltung").await;
    assert_eq!(field(&res, "name"), "taken");
    for role in [&lead, &admin] {
        let res = duplicate(&mut bob, role, "Kopie").await;
        refused(&res, "role_hierarchy");
    }
    let mods = owner_role(&mut owner, sid, "Moderation", json!(["moderate_members"])).await;
    let res = duplicate(&mut bob, &mods, "Kopie").await;
    refused(&res, "permission_not_held");
    assert_eq!(ranking(&mut owner, sid).await.len(), 4, "nothing was made");

    let res = duplicate(&mut bob, &regulars, "Stammgäste (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["position"], 3);
    let res = duplicate(&mut owner, &lead, "Leitung (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "the owner copies any role");
}

// The administrator permission (GEL-319).

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_administrator_holds_every_flag_and_sees_every_channel(pool: PgPool) {
    let (_owner, member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob: Uuid = member.user_id().parse().unwrap();
    let text = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap();
    let cid = uuid(&text["id"]);
    let regulars = insert_role(&pool, sid, "Stammgäste", 0, 1).await;
    limit(&pool, sid, cid, &[regulars]).await;
    let admins = insert_role(&pool, sid, "Admins", Permission::Administrator as i32, 0).await;
    assert!(!visible(&pool, cid, bob).await);
    assert_eq!(member_bits(&pool, sid, bob).await, 261180);

    assign(&pool, sid, bob, admins).await;
    assert!(visible(&pool, cid, bob).await, "limited to another role");
    assert_eq!(member_bits(&pool, sid, bob).await, -1, "every flag");
    for permission in [Permission::ModerateMembers, Permission::JoinVoice] {
        let holders = access::holders(&pool, sid, permission).await.unwrap();
        assert!(holders.contains(&bob), "{permission:?}");
    }

    // The base role cannot hold it, not even written directly.
    let res = sqlx::query("UPDATE servers SET member_permissions = 512 | 60 WHERE id = $1")
        .bind(sid)
        .execute(&pool)
        .await;
    assert!(res.is_err(), "the check constraint refuses it");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_switches_administrator(pool: PgPool) {
    let Ranked {
        mut owner,
        mut bob,
        sid,
        lead,
        admin,
        regulars,
        ..
    } = ranked(&pool).await;

    // A manager without it cannot grant it.
    let res = create_role(
        &mut bob,
        sid,
        json!({ "name": "Admins", "color": "blue", "permissions": ["administrator"] }),
    )
    .await;
    refused(&res, "administrator_owner_only");

    // The owner makes Bob's role an administrator role.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{admin}"),
            Some(json!({ "permissions": ["administrator", "manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(
        res.body["permissions"],
        json!(["administrator", "manage_server"])
    );
    let res = bob
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(res.body["role"], "member");
    let every: Vec<&str> = Permission::ALL.iter().map(|p| p.name()).collect();
    assert_eq!(res.body["permissions"], json!(every));

    // Bob now grants every other flag, but never administrator itself.
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["moderate_members", "manage_messages"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["administrator"] })),
        )
        .await;
    refused(&res, "administrator_owner_only");
    let res = create_role(
        &mut bob,
        sid,
        json!({ "name": "Admins", "color": "blue", "permissions": ["administrator"] }),
    )
    .await;
    refused(&res, "administrator_owner_only");

    // Nor takes it away; keeping it while editing the rest is fine.
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["administrator"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["send_files"] })),
        )
        .await;
    refused(&res, "administrator_owner_only");
    // Nor copies an administrator role into a new one.
    let res = duplicate(&mut bob, &regulars, "Stammgäste (Kopie)").await;
    refused(&res, "administrator_owner_only");
    let res = bob
        .send(
            Method::PATCH,
            &format!("/api/roles/{regulars}"),
            Some(json!({ "permissions": ["administrator", "send_files"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    // The hierarchy still applies: not their own role, not one above.
    for role in [&admin, &lead] {
        let res = bob
            .send(
                Method::PATCH,
                &format!("/api/roles/{role}"),
                Some(json!({ "name": "Neu" })),
            )
            .await;
        refused(&res, "role_hierarchy");
    }

    // "Alle Mitglieder" never holds it, whoever asks.
    for client in [&mut owner, &mut bob] {
        let res = client
            .send(
                Method::PATCH,
                &format!("/api/servers/{sid}"),
                Some(json!({ "member_permissions": ["administrator", "send_messages"] })),
            )
            .await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(field(&res, "member_permissions"), "invalid");
    }

    // Ownership stays with the owner.
    let owner_id = owner.user_id().to_owned();
    let res = bob
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/transfer"),
            Some(json!({ "user_id": owner_id })),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = bob
        .send(Method::DELETE, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = owner
        .send(Method::GET, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["owner_id"], owner_id.as_str());
}

/// The entry's action, target name and `user` name, for a compact compare.
fn logged(entry: &Value) -> (String, Value, Value) {
    (
        entry["action"].as_str().unwrap().to_owned(),
        entry["target"]["name"].clone(),
        entry["user"]["name"].clone(),
    )
}

/// Every role route writes its entry to the server's audit log (GEL-140),
/// with the names at the time; a refused or no-op request writes none.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_routes_write_the_audit_log(pool: PgPool) {
    let (mut owner, mut member, server) = owner_and_member(&pool).await;
    let sid = uuid(&server["id"]);
    let bob = uuid(&json!(member.user_id()));

    let res = create_role(&mut member, sid, json!({ "name": "Heimlich" })).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = create_role(&mut owner, sid, json!({ "name": " " })).await;
    assert_eq!(field(&res, "name"), "required");

    let res = create_role(
        &mut owner,
        sid,
        json!({ "name": "Moderation", "color": "blue", "permissions": ["manage_messages"] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mods = res.body["id"].as_str().unwrap().to_owned();
    let patch = json!({
        "name": "Mods",
        "color": "none",
        "permissions": ["manage_messages", "mention_everyone"],
        "hoist": true,
    });
    for _ in 0..2 {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/roles/{mods}"),
                Some(patch.clone()),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let res = duplicate(&mut owner, &mods, "Mods (Kopie)").await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let copy = res.body["id"].as_str().unwrap().to_owned();
    let res = set_roles(&mut owner, sid, bob, json!([mods, copy])).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = change_members(&mut owner, &copy, json!({ "remove": [bob] })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/roles/order"),
            Some(json!({ "role_ids": [copy, mods] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let res = owner
        .send(Method::DELETE, &format!("/api/roles/{copy}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let log = crate::server_audit::entries(&mut owner, &sid.to_string(), "role").await;
    let copy_name = json!("Mods (Kopie)");
    assert_eq!(
        log.iter().map(logged).collect::<Vec<_>>(),
        [
            ("role.delete".into(), copy_name.clone(), Value::Null),
            ("role.reorder".into(), Value::Null, Value::Null),
            ("role.unassign".into(), copy_name.clone(), json!("Bob")),
            ("role.assign".into(), copy_name.clone(), json!("Bob")),
            ("role.assign".into(), json!("Mods"), json!("Bob")),
            ("role.create".into(), copy_name.clone(), Value::Null),
            ("role.update".into(), json!("Mods"), Value::Null),
            ("role.create".into(), json!("Moderation"), Value::Null),
        ]
    );
    assert_eq!(
        log[1]["changes"],
        json!({ "order": { "old": ["Mods", "Mods (Kopie)"], "new": ["Mods (Kopie)", "Mods"] } })
    );
    assert_eq!(
        log[6]["changes"],
        json!({
            "name": { "old": "Moderation", "new": "Mods" },
            "color": { "old": "blue", "new": null },
            "permissions": {
                "old": ["manage_messages"],
                "new": ["manage_messages", "mention_everyone"],
            },
            "hoist": { "old": false, "new": true },
        })
    );
    assert_eq!(log[7]["target"]["id"], json!(mods), "the role's id stays");
    assert!(log.iter().all(|e| e["actor"]["name"] == "Ada"));
}
