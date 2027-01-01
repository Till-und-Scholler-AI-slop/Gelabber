//! A server's own emoji (GEL-349): who may add, rename and delete them,
//! their limits, where they react and what goes with them.

use crate::common::{self, create_server, join, registered as signed_in};

use axum::http::{Method, StatusCode};

use gelabber_api::image_size::fixtures;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::{Client, Response};

/// A server of `owner`'s: its id and that of its text channel.
async fn server(owner: &mut Client) -> (String, String) {
    let res = create_server(owner, "Team").await;
    let channels = res["channels"].as_array().unwrap();
    let text = channels.iter().find(|c| c["kind"] == "text").unwrap();
    (id_of(&res), id_of(text))
}

fn id_of(value: &Value) -> String {
    value["id"].as_str().unwrap().to_owned()
}

async fn upload(
    client: &mut Client,
    server: &str,
    name: &str,
    bytes: Vec<u8>,
) -> (StatusCode, Value) {
    let path = format!("/api/servers/{server}/emoji?name={name}");
    client
        .send_bytes(Method::POST, &path, "image/png", bytes)
        .await
}

async fn add(client: &mut Client, server: &str, name: &str) -> Value {
    let (status, body) = upload(client, server, name, fixtures::png(128, 128)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn rename(client: &mut Client, server: &str, id: &str, name: &str) -> Response {
    let path = format!("/api/servers/{server}/emoji/{id}");
    client
        .send(Method::PATCH, &path, Some(json!({ "name": name })))
        .await
}

async fn delete(client: &mut Client, server: &str, id: &str) -> StatusCode {
    let path = format!("/api/servers/{server}/emoji/{id}");
    client.send(Method::DELETE, &path, None).await.status
}

/// The server's emoji as `client` reads them, in its detail.
async fn listed(client: &mut Client, server: &str) -> Value {
    let path = format!("/api/servers/{server}");
    let mut res = client.send(Method::GET, &path, None).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    res.body["emoji"].take()
}

async fn names(client: &mut Client, server: &str) -> Vec<String> {
    let listed = listed(client, server).await;
    let listed = listed.as_array().unwrap();
    listed
        .iter()
        .map(|emoji| emoji["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn say(client: &mut Client, channel: &str, content: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": content });
    let res = client.send(Method::POST, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    assert_eq!(res.body["content"], content);
    id_of(&res.body)
}

/// Puts or takes back a reaction, its emoji percent-encoded as the clients
/// send it.
async fn react(client: &mut Client, method: Method, message: &str, emoji: &str) -> Response {
    let encoded: String = emoji.bytes().map(|b| format!("%{b:02X}")).collect();
    let path = format!("/api/messages/{message}/reactions/{encoded}");
    client.send(method, &path, None).await
}

async fn reactions(client: &mut Client, channel: &str, message: &str) -> Value {
    let path = format!("/api/channels/{channel}/messages");
    let res = client.send(Method::GET, &path, None).await;
    let messages = res.body["messages"].as_array().unwrap();
    let found = messages.iter().find(|m| m["id"] == message).unwrap();
    found["reactions"].clone()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn added_renamed_and_deleted_by_who_manages_the_server(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let mut cleo = signed_in(&state, "cleo@example.com", "Cleo").await;
    let (id, _) = server(&mut ada).await;
    let sid = id.parse().unwrap();
    let picture = fixtures::png(128, 128);

    let (status, _) = upload(&mut bob, &id, "party", picture.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a stranger sees no server");
    join(&mut ada, &mut bob, &id).await;
    let (status, _) = upload(&mut bob, &id, "party", picture.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let mut ws = common::ws::connect(addr, &bob).await;
    common::ws::send(&mut ws, json!({ "op": "s", "s": id })).await;
    common::ws::until(&mut ws, |f| f["op"] == "ok").await;
    let changed = vec![json!({ "k": "a" })];

    let party = add(&mut ada, &id, "party").await;
    assert_eq!(party["name"], "party");
    assert_eq!(party["uploader_id"], ada.user_id());
    assert!(party["created_at"].is_string());
    assert_eq!(listed(&mut bob, &id).await, json!([party]));
    assert_eq!(
        common::ws::server_deltas(&state, &mut ws, sid).await,
        changed
    );

    // Any signed-in account loads the picture, as with server icons.
    let url = party["url"].as_str().unwrap();
    let (status, headers, bytes) = cleo.send_raw(Method::GET, url, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, picture);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let mut anonymous = Client::from_state(state.clone());
    let (status, _, _) = anonymous.send_raw(Method::GET, url, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let emoji = id_of(&party);
    let res = rename(&mut bob, &id, &emoji, "fest").await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    assert_eq!(delete(&mut bob, &id, &emoji).await, StatusCode::FORBIDDEN);
    // Another server's managers do not reach it.
    let (other, _) = server(&mut cleo).await;
    let res = rename(&mut cleo, &other, &emoji, "fest").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(
        delete(&mut cleo, &other, &emoji).await,
        StatusCode::NOT_FOUND
    );

    let res = rename(&mut ada, &id, &emoji, "fest").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(res.body["name"], "fest");
    assert_eq!(res.body["url"], url);
    assert_eq!(names(&mut bob, &id).await, ["fest"]);
    assert_eq!(
        common::ws::server_deltas(&state, &mut ws, sid).await,
        changed
    );
    assert_eq!(delete(&mut ada, &id, &emoji).await, StatusCode::NO_CONTENT);
    assert!(names(&mut bob, &id).await.is_empty());
    assert_eq!(
        common::ws::server_deltas(&state, &mut ws, sid).await,
        changed
    );
    let (status, _, _) = cleo.send_raw(Method::GET, url, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let log = crate::server_audit::entries(&mut ada, &id, "server").await;
    let log: Vec<Value> = log
        .iter()
        .map(|entry| json!([entry["action"], entry["target"]["name"], entry["changes"]]))
        .collect();
    assert_eq!(
        log,
        [
            json!(["server.emoji_delete", "fest", null]),
            json!(["server.emoji_rename", "fest", {"name": {"old": "party", "new": "fest"}}]),
            json!(["server.emoji_add", "party", null]),
        ]
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn takes_only_small_still_pictures_with_a_free_name(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let (id, _) = server(&mut ada).await;
    let picture = || fixtures::png(128, 128);

    let mut apng = picture();
    apng.extend_from_slice(b"\0\0\0\x08acTL\0\0\0\x02\0\0\0\0\0\0\0\0");
    apng.extend_from_slice(b"\0\0\0\0IEND\0\0\0\0");
    for (what, bytes) in [
        ("svg", b"<svg/>".to_vec()),
        ("gif", b"GIF89a\x01\0\x01\0\0\0\0".to_vec()),
        ("large", fixtures::png(129, 128)),
        ("animated", apng),
    ] {
        let (status, body) = upload(&mut ada, &id, "party", bytes).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{what}: {body}");
    }
    let heavy = [picture(), vec![0; 256 * 1024]].concat();
    let (status, _) = upload(&mut ada, &id, "party", heavy).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let long = "a".repeat(33);
    for name in ["", "a", &long, "gr%C3%BCn", "party-time", "par%20ty"] {
        let (status, body) = upload(&mut ada, &id, name, picture()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {body}");
        assert_eq!(body["fields"], json!({"name": "invalid"}), "{name}");
    }
    assert!(names(&mut ada, &id).await.is_empty());

    let party = id_of(&add(&mut ada, &id, "Party").await);
    let (status, body) = upload(&mut ada, &id, "pARTY", picture()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"], json!({"name": "taken"}));
    let ok = id_of(&add(&mut ada, &id, "ok").await);
    for (name, code) in [("PARTY", "taken"), ("x", "invalid")] {
        let res = rename(&mut ada, &id, &ok, name).await;
        assert_eq!(res.body["fields"], json!({"name": code}), "{name}");
    }
    let res = rename(&mut ada, &id, &party, "party").await;
    assert_eq!(res.status, StatusCode::OK, "its own name: {}", res.body);
    // Another server has the name to itself.
    let (other, _) = server(&mut ada).await;
    add(&mut ada, &other, "party").await;

    sqlx::query(
        "INSERT INTO server_emoji (id, server_id, name) \
         SELECT gen_random_uuid(), $1, 'fill_' || n FROM generate_series(3, 50) n",
    )
    .bind(id.parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = upload(&mut ada, &id, "one_more", picture()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"], json!({"emoji": "limit"}));
    assert_eq!(delete(&mut ada, &id, &ok).await, StatusCode::NO_CONTENT);
    add(&mut ada, &id, "one_more").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn reacts_only_on_its_server_and_takes_its_reactions_along(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let (id, text) = server(&mut ada).await;
    join(&mut ada, &mut bob, &id).await;
    let emoji = id_of(&add(&mut ada, &id, "party").await);
    let party = format!("<:party:{emoji}>");
    let first = say(&mut ada, &text, &format!("Fest {party}")).await;
    let second = say(&mut ada, &text, "Noch eins").await;

    // Under the server's name for it, whatever the client calls it.
    let res = react(
        &mut bob,
        Method::PUT,
        &first,
        &format!("<:quatsch:{emoji}>"),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let bobs = json!([{ "emoji": party, "user_ids": [bob.user_id()] }]);
    assert_eq!(res.body["reactions"], bobs);

    // A rename makes no second reaction out of it, and a new one has the
    // new name.
    rename(&mut ada, &id, &emoji, "fest").await;
    let fest = format!("<:fest:{emoji}>");
    let res = react(&mut ada, Method::PUT, &first, &fest).await;
    assert_eq!(res.body["reactions"].as_array().map(Vec::len), Some(1));
    assert_eq!(res.body["reactions"][0]["emoji"], party, "{}", res.body);
    let res = react(&mut ada, Method::DELETE, &first, &fest).await;
    assert_eq!(res.body["reactions"], bobs, "{}", res.body);
    let res = react(&mut ada, Method::PUT, &second, &party).await;
    assert_eq!(res.body["reactions"][0]["emoji"], fest, "{}", res.body);
    react(&mut ada, Method::PUT, &second, "👍").await;

    // Not in another server, not in a DM, and nothing made up.
    let (_, elsewhere) = server(&mut bob).await;
    let theirs = say(&mut bob, &elsewhere, "Hier nicht").await;
    ada.befriend(bob.user_id()).await;
    let dm = bob
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({ "user_id": ada.user_id() })),
        )
        .await;
    let direct = say(&mut bob, &id_of(&dm.body), "Hier auch nicht").await;
    let unknown = format!("<:party:{}>", Uuid::new_v4());
    for (message, emoji) in [(&theirs, &fest), (&direct, &fest), (&first, &unknown)] {
        let res = react(&mut bob, Method::PUT, message, emoji).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
        assert_eq!(res.body["fields"], json!({"emoji": "invalid"}));
    }

    assert_eq!(delete(&mut ada, &id, &emoji).await, StatusCode::NO_CONTENT);
    assert_eq!(reactions(&mut bob, &text, &first).await, json!([]));
    let left = reactions(&mut bob, &text, &second).await;
    assert_eq!(
        left,
        json!([{ "emoji": "👍", "user_ids": [ada.user_id()] }])
    );
    let res = react(&mut bob, Method::PUT, &first, &fest).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY);
    // Taking back what went with the emoji is no error.
    let res = react(&mut bob, Method::DELETE, &first, &party).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// A server's pictures go with it, and an emoji outlives its uploader's
/// membership.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn stays_without_its_uploader_and_goes_with_its_server(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let mut bob = signed_in(&state, "bob@example.com", "Bob").await;
    let (id, _) = server(&mut ada).await;
    join(&mut ada, &mut bob, &id).await;
    let res = ada
        .send(
            Method::PATCH,
            &format!("/api/servers/{id}"),
            Some(json!({ "member_permissions": ["view_channels", "manage_server"] })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let emoji = add(&mut bob, &id, "party").await;
    let res = bob
        .send(Method::POST, &format!("/api/servers/{id}/leave"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let listed = listed(&mut ada, &id).await;
    assert_eq!(listed[0]["id"], emoji["id"]);
    assert_eq!(listed[0]["uploader_id"], Value::Null);

    let res = ada
        .send(Method::DELETE, &format!("/api/servers/{id}"), None)
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let left: Vec<String> =
        sqlx::query_scalar("SELECT object_key FROM storage_cleanup WHERE next_attempt <= now()")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(left, [format!("server-emoji/{id}/{}", id_of(&emoji))]);
}

/// Once the cleanup worker has claimed an upload, its object may be gone:
/// the emoji or icon it is for is refused instead of showing nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_upload_the_cleanup_worker_claimed_is_refused(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = signed_in(&state, "ada@example.com", "Ada").await;
    let (team, _) = server(&mut ada).await;
    for (method, path) in [
        (
            Method::POST,
            format!("/api/servers/{team}/emoji?name=claimed"),
        ),
        (Method::PUT, format!("/api/servers/{team}/icon")),
    ] {
        // The upload is stored, then waits here for the server's row.
        let mut held = pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM servers FOR UPDATE")
            .execute(&mut *held)
            .await
            .unwrap();
        let claim = async {
            loop {
                let claimed = sqlx::query("UPDATE storage_cleanup SET attempts = 1")
                    .execute(&pool)
                    .await
                    .unwrap()
                    .rows_affected();
                if claimed > 0 {
                    break;
                }
                // A poll interval, not a deadline.
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            held.rollback().await.unwrap();
        };
        let upload = ada.send_bytes(method, &path, "image/png", fixtures::png(64, 64));
        let both = async { tokio::join!(upload, claim) };
        let ((status, body), ()) = tokio::time::timeout(std::time::Duration::from_secs(15), both)
            .await
            .expect("the upload is noted for the cleanup worker");
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}: {body}");
        sqlx::query("DELETE FROM storage_cleanup")
            .execute(&pool)
            .await
            .unwrap();
    }
    assert!(names(&mut ada, &team).await.is_empty());
    let mut res = ada
        .send(Method::GET, &format!("/api/servers/{team}"), None)
        .await;
    assert_eq!(res.body["icon_url"].take(), Value::Null);
}
