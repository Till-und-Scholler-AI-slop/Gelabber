//! Starter layouts and template links (GEL-142): what a server made from one
//! has, and what a link says to whom.

use crate::common::{self, join};
use crate::roles::{create_role, field, refused, user};
use crate::server_audit::entries;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

/// With the lines about who joined, which [`Client::send`] switches off.
async fn made(client: &mut Client, body: Value) -> Value {
    let (status, _, answer) = client
        .send_raw(Method::POST, "/api/servers", Some(body))
        .await;
    let answer = serde_json::from_slice(&answer).unwrap();
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    answer
}

fn id_of(value: &Value) -> Uuid {
    value["id"].as_str().unwrap().parse().unwrap()
}

async fn template(client: &mut Client, method: Method, server: Uuid) -> common::Response {
    let path = format!("/api/servers/{server}/template");
    client.send(method, &path, None).await
}

/// The code of a new template link of `server`.
async fn link(owner: &mut Client, server: Uuid) -> String {
    let res = template(owner, Method::POST, server).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["code"].as_str().unwrap().to_owned()
}

async fn opened(client: &mut Client, code: &str) -> common::Response {
    let path = format!("/api/templates/{code}");
    client.send(Method::GET, &path, None).await
}

/// A server detail without what differs from server to server: roles and
/// categories by name instead of id, no ids, times or people.
fn structure(detail: &Value) -> Value {
    let name_of = |list: &str, id: &Value| {
        let rows = detail[list].as_array().unwrap();
        rows.iter()
            .find(|row| row["id"] == *id)
            .map(|row| row["name"].clone())
    };
    let names = |ids: &Value| {
        let mut names: Vec<String> = ids
            .as_array()
            .unwrap()
            .iter()
            .map(|id| name_of("roles", id).unwrap().as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    let rows = |list: &str| -> Vec<Value> {
        let rows = detail[list].as_array().unwrap().iter();
        rows.map(|row| {
            let mut row = row.clone();
            for lists in ["role_ids", "send_role_ids"] {
                if row.get(lists).is_some() {
                    row[lists] = json!(names(&row[lists]));
                }
            }
            if row.get("category_id").is_some() {
                row["category_id"] = json!(name_of("categories", &row["category_id"]));
            }
            let row = row.as_object_mut().unwrap();
            row.retain(|key, _| !["id", "server_id", "created_at"].contains(&key.as_str()));
            json!(row)
        })
        .collect()
    };
    json!({
        "member_permissions": detail["member_permissions"],
        "roles": rows("roles"),
        "categories": rows("categories"),
        "channels": rows("channels"),
    })
}

/// A server with every kind of thing a template holds, and much it does not;
/// Bob is a member. Its detail as Ada, its owner, sees it.
async fn furnished(ada: &mut Client, bob: &mut Client) -> Value {
    let server = id_of(&made(ada, json!({ "name": "Geheimbund" })).await);
    join(ada, bob, server).await;
    let mut roles = Vec::new();
    for role in [
        json!({ "name": "Leitung", "color": "blue", "color2": "teal", "icon": "👑",
                "permissions": ["administrator"], "hoist": true }),
        json!({ "name": "Spiele", "color": "none", "description": "Für Spieleabende",
                "mentionable": true, "self_assignable": true }),
    ] {
        let res = create_role(ada, server, role).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        roles.push(res.body["id"].clone());
    }
    let mut write = async |method: Method, path: String, body: Value| {
        let res = ada.send(method, &path, Some(body)).await;
        assert!(res.status.is_success(), "{path}: {}", res.body);
        res.body["id"].as_str().unwrap_or_default().to_owned()
    };
    let at = |path: &str| format!("/api/servers/{server}/{path}");
    let inner = json!({ "name": "Intern", "role_ids": [roles[0]], "send_role_ids": [roles[0]] });
    let category = write(Method::POST, at("categories"), inner).await;
    for channel in [
        json!({ "name": "plan", "kind": "text", "category_id": category,
                "topic": "Was **ansteht**\nund wann", "content_warning": "adult" }),
        json!({ "name": "ansagen", "kind": "text", "send_role_ids": [roles[0], roles[1]] }),
        json!({ "name": "nur-bob", "kind": "text", "member_ids": [bob.user_id()] }),
    ] {
        write(Method::POST, at("channels"), channel).await;
    }
    let round = write(
        Method::POST,
        at("channels"),
        json!({ "name": "Runde", "kind": "voice" }),
    )
    .await;
    let limits = json!({ "user_limit": 5, "audio_quality": "music" });
    write(Method::PATCH, format!("/api/channels/{round}"), limits).await;
    let flags = json!({
        "member_permissions": ["view_channels", "send_messages"],
        "default_notify_level": "mentions",
        "afk_channel_id": round,
    });
    write(Method::PATCH, format!("/api/servers/{server}"), flags).await;
    let safety = json!({ "mention_limit": 10, "blocked_name_words": ["spam"] });
    write(Method::PUT, at("safety"), safety).await;
    let detail = ada
        .send(Method::GET, &format!("/api/servers/{server}"), None)
        .await
        .body;
    let first = detail["channels"][0]["id"].as_str().unwrap();
    let path = format!("/api/channels/{first}/messages");
    let words = json!({ "content": "streng geheim", "nonce": Uuid::new_v4() });
    let res = ada.send(Method::POST, &path, Some(words)).await;
    assert!(res.status.is_success(), "{}", res.body);
    detail
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_made_from_a_link_has_the_structure_and_nothing_else(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bobby").await;
    let mut cleo = user(&pool, "cleo@example.com", "Cleo").await;
    let source = furnished(&mut ada, &mut bob).await;
    let code = link(&mut ada, id_of(&source)).await;

    let body = json!({ "name": "Neu", "template": code.to_uppercase() });
    let copy = made(&mut cleo, body).await;
    let mut expected = structure(&source);
    // Open to Bob alone there; here to nobody, and still limited.
    for channel in expected["channels"].as_array_mut().unwrap() {
        channel["member_ids"] = json!([]);
    }
    assert_eq!(structure(&copy), expected);
    let mut channels = copy["channels"].as_array().unwrap().iter();
    let alone = channels.find(|channel| channel["name"] == "nur-bob");
    assert_eq!(alone.unwrap()["limited"], true);

    assert_eq!(copy["name"], "Neu");
    assert_eq!(copy["role"], "owner");
    assert_eq!(copy["role_choice"], false);
    assert_eq!(copy["default_notify_level"], "all");
    assert!(copy["afk_channel_id"].is_null());
    assert_eq!(copy["members"].as_array().unwrap().len(), 1);
    assert_eq!(copy["members"][0]["user_id"], cleo.user_id());
    assert_eq!(copy["members"][0]["role_ids"], json!([]));
    let id = id_of(&copy);
    for (what, rows) in [
        (
            "messages",
            "SELECT count(*) FROM messages m JOIN channels c ON c.id = m.channel_id \
             WHERE c.server_id = $1",
        ),
        (
            "invites",
            "SELECT count(*) FROM invites WHERE server_id = $1",
        ),
        (
            "audit",
            "SELECT count(*) FROM server_audit WHERE server_id = $1",
        ),
        (
            "templates",
            "SELECT count(*) FROM server_templates WHERE server_id = $1",
        ),
        (
            "safety",
            "SELECT count(*) FROM server_safety WHERE server_id = $1",
        ),
    ] {
        let count: i64 = sqlx::query_scalar(rows)
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0, "{what}");
    }
    // A line about who joined needs a channel everyone sees and writes in.
    assert_eq!(copy["system_channel_id"], copy["channels"][0]["id"]);
}

/// The link says what is in it, not whose it is or who is there.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_link_shows_the_structure_to_whoever_is_signed_in(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bobby").await;
    let mut cleo = user(&pool, "cleo@example.com", "Cleo").await;
    let source = furnished(&mut ada, &mut bob).await;
    let server = id_of(&source);
    let before = template(&mut ada, Method::GET, server).await.body;
    assert!(before["template"].is_null(), "{before}");
    let code = link(&mut ada, server).await;

    let res = opened(&mut cleo, &code).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["code"], json!(code));
    // What the owner was told before making the link.
    assert_eq!(res.body["layout"], before["layout"]);
    let layout = &res.body["layout"];
    assert_eq!(layout["roles"][0]["permissions"], json!(["administrator"]));
    assert_eq!(
        layout["channels"][2],
        json!({ "name": "plan", "kind": "text", "category": 2, "user_limit": null,
                "audio_quality": "standard", "topic": "Was **ansteht**\nund wann",
                "content_warning": "adult",
                "seen_by": [0], "talk_by": [0] })
    );
    assert_eq!(layout["channels"][4]["name"], "nur-bob");
    assert_eq!(layout["channels"][4]["seen_by"], json!([]));

    let text = res.body.to_string();
    for private in [
        "Geheimbund",
        "geheim",
        "Bobby",
        "spam",
        &server.to_string(),
        ada.user_id(),
        bob.user_id(),
    ] {
        assert!(!text.contains(private), "{private}: {text}");
    }

    let mut visitor = Client::new(pool);
    visitor.bootstrap().await;
    let res = opened(&mut visitor, &code).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_a_sync_changes_what_the_link_holds(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let server = id_of(&made(&mut ada, json!({ "name": "Team" })).await);
    let res = template(&mut ada, Method::PUT, server).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "nothing to sync");
    let code = link(&mut ada, server).await;
    let path = format!("/api/servers/{server}/channels");
    let body = json!({ "name": "neu", "kind": "text" });
    ada.send(Method::POST, &path, Some(body)).await;

    // Asked for again, it is the same link with the same content.
    let res = template(&mut ada, Method::POST, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["code"], json!(code));
    let channels = async |ada: &mut Client| {
        let body = opened(ada, &code).await.body;
        body["layout"]["channels"].as_array().unwrap().len()
    };
    assert_eq!(channels(&mut ada).await, 2);

    let res = template(&mut ada, Method::PUT, server).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["code"], json!(code));
    assert!(res.body["updated_at"].as_str() > res.body["created_at"].as_str());
    assert_eq!(channels(&mut ada).await, 3);
}

/// An administrator of the server holds every flag, and still not this.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_the_owner_has_the_link_and_the_log_does_not_name_it(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut bob = user(&pool, "bob@example.com", "Bobby").await;
    let server = id_of(&made(&mut ada, json!({ "name": "Team" })).await);
    join(&mut ada, &mut bob, server).await;
    let role = json!({ "name": "Leitung", "color": "blue", "permissions": ["administrator"] });
    let role = create_role(&mut ada, server, role).await.body["id"].clone();
    let path = format!("/api/servers/{server}/members/{}/roles", bob.user_id());
    let res = ada
        .send(Method::PUT, &path, Some(json!({ "role_ids": [role] })))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    for method in [Method::GET, Method::POST, Method::PUT, Method::DELETE] {
        refused(&template(&mut bob, method, server).await, "forbidden");
    }

    let code = link(&mut ada, server).await;
    template(&mut ada, Method::PUT, server).await;
    for _ in 0..2 {
        let res = template(&mut ada, Method::DELETE, server).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    let log = entries(&mut bob, &server.to_string(), "server").await;
    let actions: Vec<&str> = log.iter().map(|e| e["action"].as_str().unwrap()).collect();
    assert_eq!(
        actions,
        [
            "server.template_delete",
            "server.template_sync",
            "server.template_create"
        ]
    );
    assert!(!json!(log).to_string().contains(&code), "{log:?}");
}

/// Nobody learns from the answer whether a code ever existed.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_code_that_does_not_work_says_no_more(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let mut cleo = user(&pool, "cleo@example.com", "Cleo").await;
    let mut codes = vec!["nope".to_owned(), "abcdefghjkmn".to_owned()];
    let mut servers = Vec::new();
    for name in ["Weg", "Gesperrt", "Veraltet", "Aufgelöst"] {
        let server = id_of(&made(&mut ada, json!({ "name": name })).await);
        codes.push(link(&mut ada, server).await);
        servers.push(server);
    }
    template(&mut ada, Method::DELETE, servers[0]).await;
    for (server, change) in [
        (
            servers[1],
            "UPDATE servers SET blocked_at = now() WHERE id = $1",
        ),
        (
            servers[2],
            "UPDATE server_templates SET snapshot = jsonb_set(snapshot, '{version}', '99') \
             WHERE server_id = $1",
        ),
    ] {
        sqlx::query(change)
            .bind(server)
            .execute(&pool)
            .await
            .unwrap();
    }
    let path = format!("/api/servers/{}", servers[3]);
    let res = ada.send(Method::DELETE, &path, None).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);

    let unknown = opened(&mut cleo, &codes[0]).await;
    assert_eq!(unknown.status, StatusCode::GONE);
    assert_eq!(unknown.body["error"], "template_invalid");
    for code in &codes {
        let res = opened(&mut cleo, code).await;
        assert_eq!((res.status, &res.body), (unknown.status, &unknown.body));
        let body = json!({ "name": "Neu", "template": code });
        let res = cleo.send(Method::POST, "/api/servers", Some(body)).await;
        assert_eq!((res.status, &res.body), (unknown.status, &unknown.body));
    }
    let res = cleo.send(Method::GET, "/api/servers", None).await;
    assert_eq!(res.body, json!([]), "none was made");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn looking_up_codes_is_limited_per_account(pool: PgPool) {
    let state = common::state(pool);
    let mut clients = Vec::new();
    for name in ["ada", "cleo"] {
        let mut client = Client::from_state(state.clone());
        client.bootstrap().await;
        let email = format!("{name}@example.com");
        let res = client.register(&email, "test-pass-123", name).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        clients.push(client);
    }
    let [ada, cleo] = &mut clients[..] else {
        unreachable!()
    };
    for _ in 0..30 {
        assert_eq!(opened(ada, "abcdefghjkmn").await.status, StatusCode::GONE);
    }
    let body = json!({ "name": "Neu", "template": "abcdefghjkmn" });
    for res in [
        opened(ada, "abcdefghjkmn").await,
        ada.send(Method::POST, "/api/servers", Some(body)).await,
    ] {
        assert_eq!(res.status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(res.body["error"], "rate_limited");
    }
    // A starter layout is no lookup.
    made(ada, json!({ "name": "Neu", "template": "friends" })).await;
    assert_eq!(opened(cleo, "abcdefghjkmn").await.status, StatusCode::GONE);
}

/// An old snapshot: a flag that is gone since is left out, the rest works.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_old_link_gives_no_flag_the_server_does_not_know(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let server = id_of(&made(&mut ada, json!({ "name": "Team" })).await);
    let code = link(&mut ada, server).await;
    sqlx::query(
        "UPDATE server_templates SET snapshot = \
         jsonb_set(snapshot, '{member_permissions}', '[\"fly\", \"send_messages\"]')",
    )
    .execute(&pool)
    .await
    .unwrap();
    let copy = made(&mut ada, json!({ "name": "Neu", "template": code })).await;
    assert_eq!(copy["member_permissions"], json!(["send_messages"]));
}

/// A server itself has no limit for channels; one request that makes them
/// all has.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_with_too_many_channels_gets_no_link(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    let server = id_of(&made(&mut ada, json!({ "name": "Team" })).await);
    // With the two channels and two categories it starts with: 501.
    sqlx::query(
        "INSERT INTO channels (server_id, name, kind) \
         SELECT $1, 'raum-' || n, 'text' FROM generate_series(1, 497) n",
    )
    .bind(server)
    .execute(&pool)
    .await
    .unwrap();
    let res = template(&mut ada, Method::POST, server).await;
    assert_eq!(field(&res, "template"), "too_many");
    sqlx::query("DELETE FROM channels WHERE server_id = $1 AND name = 'raum-1'")
        .bind(server)
        .execute(&pool)
        .await
        .unwrap();
    let code = link(&mut ada, server).await;
    let copy = made(&mut ada, json!({ "name": "Neu", "template": code })).await;
    assert_eq!(copy["channels"].as_array().unwrap().len(), 498);
}

/// The dialog shows each starter layout as the server makes it, in the
/// creator's language, and starts on the one every server had before.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_starter_layout_makes_what_it_shows(pool: PgPool) {
    let mut ada = user(&pool, "ada@example.com", "Ada").await;
    for (locale, names) in [
        ("de", ["Leer", "Freunde", "Spielegruppe", "Lerngruppe"]),
        ("en", ["Empty", "Friends", "Gaming group", "Study group"]),
    ] {
        let body = Some(json!({ "locale": locale }));
        ada.send(Method::PUT, "/api/me/locale", body).await;
        let starters = ada.send(Method::GET, "/api/templates", None).await.body;
        let starters = starters.as_array().unwrap();
        let shown: Vec<&str> = starters
            .iter()
            .map(|starter| starter["name"].as_str().unwrap())
            .collect();
        assert_eq!(shown, names);
        for starter in starters {
            let layout = &starter["layout"];
            assert!(
                layout["channels"].as_array().unwrap().len() <= 8,
                "{layout}"
            );
            assert!(layout["roles"].as_array().unwrap().len() <= 2, "{layout}");
            let roles = layout["roles"].as_array().unwrap().iter();
            for role in roles {
                assert_eq!(role["permissions"], json!([]), "{role}");
            }
            let body = json!({ "name": "Neu", "template": starter["id"] });
            let server = made(&mut ada, body).await;
            let own = template(&mut ada, Method::GET, id_of(&server)).await.body;
            assert_eq!(own["layout"], *layout);
            // Nobody added these channels (GEL-115).
            let time = |row: &Value| -> chrono::DateTime<chrono::Utc> {
                row["created_at"].as_str().unwrap().parse().unwrap()
            };
            for channel in server["channels"].as_array().unwrap() {
                let after = time(channel) - time(&server);
                assert!(after.num_milliseconds() < 1, "{channel}");
            }
        }
        let plain = made(&mut ada, json!({ "name": "Neu" })).await;
        let empty = made(&mut ada, json!({ "name": "Neu", "template": "empty" })).await;
        assert_eq!(structure(&plain), structure(&empty));
    }
}
