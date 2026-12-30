//! Mentions in the unread rows (#241) and notification settings (#242).
use crate::common;

use axum::http::{Method, StatusCode};
use common::{Client, ws};
use serde_json::{Value, json};
use sqlx::PgPool;

struct World {
    a: Client,
    b: Client,
    server: String,
    channel: String,
}

async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    register(Client::new(pool.clone()), email, name).await
}

async fn register(mut client: Client, email: &str, name: &str) -> Client {
    client.bootstrap().await;
    let r = client.register(email, "test-pass-123", name).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    client
}

async fn setup(pool: &PgPool) -> World {
    let a = user(pool, "a@test.example", "Ada").await;
    let b = user(pool, "b@test.example", "Bob").await;
    setup_with(a, b).await
}

/// Ada's server with its text channel, and Bob a member of it.
async fn setup_with(mut a: Client, mut b: Client) -> World {
    let server = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Chat"})))
        .await;
    assert_eq!(server.status, StatusCode::CREATED, "{}", server.body);
    let sid = server.body["id"].as_str().unwrap().to_owned();
    let cid = server.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = b
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    World {
        a,
        b,
        server: sid,
        channel: cid,
    }
}

async fn post(client: &mut Client, channel: &str, text: &str) -> Value {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({"content":text})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body
}

async fn row(client: &mut Client, channel: &str) -> Value {
    let r = client.send(Method::GET, "/api/messages/unread", None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["channel_id"] == channel)
        .unwrap()
        .clone()
}

async fn set(client: &mut Client, path: &str, body: Value) -> (StatusCode, Value) {
    let r = client.send(Method::PUT, path, Some(body)).await;
    (r.status, r.body)
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_mention_counts_for_the_one_mentioned_until_read(pool: PgPool) {
    let World {
        mut a,
        mut b,
        channel,
        ..
    } = setup(&pool).await;
    let bob = b.user_id().to_owned();
    let ada = a.user_id().to_owned();
    post(&mut a, &channel, "plain").await;
    let mention = post(&mut a, &channel, &format!("hey <@{bob}>")).await;
    assert_eq!(mention["mentions"], json!([bob]));
    assert_eq!(mention["mention_everyone"], false);
    let state = row(&mut b, &channel).await;
    assert_eq!(state["unread_count"], 2);
    assert_eq!(state["mention_count"], 1);
    // Nobody mentioned Ada, and her own messages never count.
    assert_eq!(row(&mut a, &channel).await["mention_count"], 0);
    // The author is never kept, nor someone outside the conversation.
    let stranger = user(&pool, "c@test.example", "Cem").await;
    let own = post(
        &mut a,
        &channel,
        &format!("<@{ada}> <@{}>", stranger.user_id()),
    )
    .await;
    assert_eq!(own["mentions"], json!([]));
    // In code it is no mention.
    let code = post(&mut a, &channel, &format!("`<@{bob}>`")).await;
    assert_eq!(code["mentions"], json!([]));

    let read = b
        .send(
            Method::PUT,
            &format!("/api/channels/{channel}/read"),
            Some(json!({"message_id": code["id"]})),
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["mention_count"], 0);
    assert_eq!(read.body["unread_count"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn everyone_needs_the_right_and_stays_rare(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    // Without the right the message goes out as plain text.
    let plain = post(&mut b, &channel, "@everyone Essen!").await;
    assert_eq!(plain["mention_everyone"], false);
    assert_eq!(row(&mut a, &channel).await["mention_count"], 0);
    let granted = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"member_permissions":["view_channels", "send_messages","send_files","join_voice","go_live","mention_everyone"]})),
        )
        .await;
    assert_eq!(granted.status, StatusCode::OK, "{}", granted.body);
    let message = post(&mut b, &channel, "@everyone Essen!").await;
    assert_eq!(message["mention_everyone"], true);
    assert_eq!(row(&mut a, &channel).await["mention_count"], 1);
    // Not for the author.
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);
    // Escaped it is text.
    let escaped = post(&mut b, &channel, "\\@everyone").await;
    assert_eq!(escaped["mention_everyone"], false);
    // A few per window; beyond that the ping is dropped, not the message.
    post(&mut b, &channel, "@here eins").await;
    post(&mut b, &channel, "@everyone zwei").await;
    let limited = post(&mut b, &channel, "@everyone drei").await;
    assert_eq!(limited["mention_everyone"], false);
    assert_eq!(row(&mut a, &channel).await["mention_count"], 2);
    // With the limit spent, fixing a typo keeps a ping the message had,
    // and an edit cannot add one the limit dropped.
    let edit = |id: &str| format!("/api/messages/{id}");
    let kept = b
        .send(
            Method::PATCH,
            &edit(message["id"].as_str().unwrap()),
            Some(json!({"content": "@everyone Essen jetzt!"})),
        )
        .await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(kept.body["mention_everyone"], true);
    let still = b
        .send(
            Method::PATCH,
            &edit(limited["id"].as_str().unwrap()),
            Some(json!({"content": "@everyone drei!"})),
        )
        .await;
    assert_eq!(still.body["mention_everyone"], false);
    assert_eq!(row(&mut a, &channel).await["mention_count"], 2);
}

/// Decision: an edit names its mentions anew. Adding one to an unread
/// message counts it, removing it takes the count back.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_changes_what_a_message_mentions(pool: PgPool) {
    let World {
        mut a,
        mut b,
        channel,
        ..
    } = setup(&pool).await;
    let bob = b.user_id().to_owned();
    let message = post(&mut a, &channel, "hallo").await;
    let id = message["id"].as_str().unwrap();
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);
    let edited = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({"content": format!("hallo <@{bob}>")})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([bob]));
    assert_eq!(row(&mut b, &channel).await["mention_count"], 1);
    let back = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({"content": "hallo"})),
        )
        .await;
    assert_eq!(back.body["mentions"], json!([]));
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);
}

/// GEL-107: a member of `world`'s server, not holding any role.
async fn joined(pool: &PgPool, world: &mut World, email: &str, name: &str) -> Client {
    let mut client = user(pool, email, name).await;
    let invite = world
        .a
        .send(
            Method::POST,
            &format!("/api/servers/{}/invites", world.server),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    client
}

/// A role of `world`'s server, created by its owner and given to `holders`.
async fn role(world: &mut World, name: &str, mentionable: bool, holders: &[&str]) -> String {
    let res = world
        .a
        .send(
            Method::POST,
            &format!("/api/servers/{}/roles", world.server),
            Some(json!({"name": name, "color": "green", "mentionable": mentionable})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let role = res.body["id"].as_str().unwrap().to_owned();
    let res = world
        .a
        .send(
            Method::POST,
            &format!("/api/roles/{role}/members"),
            Some(json!({"add": holders})),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.body);
    role
}

/// User ids in the order mentions are stored.
fn sorted(ids: &[&str]) -> Value {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    json!(ids)
}

/// GEL-107: `<@&role>` mentions the role's holders who see the channel,
/// never the author, and counts as a mention for each of them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_mention_reaches_its_holders_who_see_the_channel(pool: PgPool) {
    let mut world = setup(&pool).await;
    let mut cara = joined(&pool, &mut world, "c@test.example", "Cara").await;
    let mut dan = joined(&pool, &mut world, "d@test.example", "Dan").await;
    let mut eve = joined(&pool, &mut world, "e@test.example", "Eve").await;
    let bob = world.b.user_id().to_owned();
    let (c, d) = (cara.user_id().to_owned(), dan.user_id().to_owned());
    let moderation = role(&mut world, "Moderation", true, &[&bob, &c, &d]).await;
    let till = role(&mut world, "Kasse", false, &[&d]).await;
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = world;

    // Bob holds the role himself; Eve does not.
    let sent = post(&mut b, &channel, &format!("<@&{moderation}> bitte")).await;
    assert_eq!(sent["mentions"], sorted(&[&c, &d]), "{sent}");
    assert_eq!(sent["mention_roles"], json!([moderation]), "{sent}");
    assert_eq!(sent["content"], format!("<@&{moderation}> bitte"));
    assert_eq!(row(&mut cara, &channel).await["mention_count"], 1);
    assert_eq!(row(&mut dan, &channel).await["mention_count"], 1);
    assert_eq!(row(&mut eve, &channel).await["mention_count"], 0);
    assert_eq!(row(&mut a, &channel).await["mention_count"], 0);
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);

    // A channel only "Kasse" sees: Bob and Cara hold "Moderation", not it.
    let res = a
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({"name": "kasse", "kind": "text", "role_ids": [till]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let limited = res.body["id"].as_str().unwrap().to_owned();
    let sent = post(&mut a, &limited, &format!("<@&{moderation}> bitte")).await;
    assert_eq!(sent["mentions"], json!([d]), "{sent}");
    assert_eq!(sent["mention_roles"], json!([moderation]), "{sent}");
    assert_eq!(row(&mut dan, &limited).await["mention_count"], 1);
}

/// GEL-107: without `mention_everyone` only a mentionable role of the
/// server reaches anyone; otherwise the token is text.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_role_mention_needs_a_mentionable_role_or_the_right(pool: PgPool) {
    let mut world = setup(&pool).await;
    let mut cara = joined(&pool, &mut world, "c@test.example", "Cara").await;
    let c = cara.user_id().to_owned();
    let moderation = role(&mut world, "Moderation", false, &[&c]).await;
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = world;
    let text = format!("<@&{moderation}> hilfe");

    let plain = post(&mut b, &channel, &text).await;
    assert_eq!(plain["mentions"], json!([]), "{plain}");
    assert_eq!(plain["mention_roles"], json!([]), "{plain}");
    assert_eq!(plain["content"], text);
    assert_eq!(row(&mut cara, &channel).await["mention_count"], 0);

    let res = a
        .send(
            Method::PATCH,
            &format!("/api/roles/{moderation}"),
            Some(json!({"mentionable": true})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let sent = post(&mut b, &channel, &text).await;
    assert_eq!(sent["mentions"], json!([c]), "{sent}");
    assert_eq!(sent["mention_roles"], json!([moderation]), "{sent}");
    assert_eq!(row(&mut cara, &channel).await["mention_count"], 1);

    let res = a
        .send(
            Method::PATCH,
            &format!("/api/roles/{moderation}"),
            Some(json!({"mentionable": false})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let granted = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(
                json!({"member_permissions":["view_channels", "send_messages","mention_everyone"]}),
            ),
        )
        .await;
    assert_eq!(granted.status, StatusCode::OK, "{}", granted.body);
    let sent = post(&mut b, &channel, &text).await;
    assert_eq!(sent["mention_roles"], json!([moderation]), "{sent}");
    assert_eq!(row(&mut cara, &channel).await["mention_count"], 2);

    // A role of another server is text here, the right or not.
    let elsewhere = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Anders"})))
        .await;
    assert_eq!(elsewhere.status, StatusCode::CREATED, "{}", elsewhere.body);
    let foreign = a
        .send(
            Method::POST,
            &format!(
                "/api/servers/{}/roles",
                elsewhere.body["id"].as_str().unwrap()
            ),
            Some(json!({"name": "Fremd", "color": "green", "mentionable": true})),
        )
        .await;
    assert_eq!(foreign.status, StatusCode::CREATED, "{}", foreign.body);
    let foreign = foreign.body["id"].as_str().unwrap();
    let sent = post(&mut b, &channel, &format!("<@&{foreign}>")).await;
    assert_eq!(sent["mention_roles"], json!([]), "{sent}");
}

/// GEL-107: an edit names its roles anew, like its users.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_edit_removing_a_role_drops_its_mention(pool: PgPool) {
    let mut world = setup(&pool).await;
    let bob = world.b.user_id().to_owned();
    let moderation = role(&mut world, "Moderation", false, &[&bob]).await;
    let World {
        mut a,
        mut b,
        channel,
        ..
    } = world;
    let message = post(&mut a, &channel, &format!("hallo <@&{moderation}>")).await;
    let id = message["id"].as_str().unwrap();
    assert_eq!(row(&mut b, &channel).await["mention_count"], 1);
    let edited = a
        .send(
            Method::PATCH,
            &format!("/api/messages/{id}"),
            Some(json!({"content": "hallo"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["mentions"], json!([]));
    assert_eq!(edited.body["mention_roles"], json!([]));
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_dm_mentions_the_other_participant(pool: PgPool) {
    let World { mut a, mut b, .. } = setup(&pool).await;
    a.befriend(b.user_id()).await;
    let dm = a
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id": b.user_id()})),
        )
        .await;
    assert!(dm.status.is_success(), "{}", dm.body);
    let channel = dm.body["id"].as_str().unwrap().to_owned();
    let message = post(&mut a, &channel, "@here kurz?").await;
    assert_eq!(message["mention_everyone"], true);
    let state = row(&mut b, &channel).await;
    assert_eq!(state["mention_count"], 1);
    assert_eq!(state["level"], "all");
    // DM settings are channel settings.
    let (status, body) = set(
        &mut b,
        &format!("/api/channels/{channel}/notification-settings"),
        json!({"level": "none"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(row(&mut b, &channel).await["level"], "none");
    // Not for the other participant.
    assert_eq!(row(&mut a, &channel).await["level"], "all");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_setting_overrides_its_server_and_inherit_falls_back(pool: PgPool) {
    let World {
        mut b,
        server,
        channel,
        ..
    } = setup(&pool).await;
    let state = row(&mut b, &channel).await;
    assert_eq!(state["level"], "all");
    assert_eq!(state["muted"], false);
    assert_eq!(state["muted_until"], Value::Null);

    let server_path = format!("/api/servers/{server}/notification-settings");
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (status, body) = set(&mut b, &server_path, json!({"level": "mentions"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({"scope":"server","id":server,"level":"mentions","muted":false,"muted_until":null,"voice":false,"live":null,"suppress_everyone":false})
    );
    assert_eq!(row(&mut b, &channel).await["level"], "mentions");
    set(&mut b, &channel_path, json!({"level": "all"})).await;
    assert_eq!(row(&mut b, &channel).await["level"], "all");
    // Inherit again: back to the server's.
    let (_, body) = set(&mut b, &channel_path, json!({"level": null})).await;
    assert_eq!(body["level"], Value::Null);
    assert_eq!(row(&mut b, &channel).await["level"], "mentions");

    let listed = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    // The inheriting, unmuted channel row is gone.
    assert_eq!(listed.body.as_array().unwrap().len(), 1, "{}", listed.body);
}

/// Without a setting of their own a member has the server's default level
/// (GEL-203); "all" on the server is a setting like any other and wins
/// over a default of "mentions", and a channel's own wins over both.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_server_default_ends_the_chain_of_levels(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let r = a
        .send(
            Method::PATCH,
            &format!("/api/servers/{server}"),
            Some(json!({"default_notify_level": "mentions"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    assert_eq!(row(&mut b, &channel).await["level"], "mentions");

    let server_path = format!("/api/servers/{server}/notification-settings");
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (status, body) = set(&mut b, &server_path, json!({"level": "all"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["level"], "all");
    assert_eq!(row(&mut b, &channel).await["level"], "all");
    set(&mut b, &channel_path, json!({"level": "none"})).await;
    assert_eq!(row(&mut b, &channel).await["level"], "none");
    set(&mut b, &channel_path, json!({"level": null})).await;
    set(&mut b, &server_path, json!({"level": null})).await;
    assert_eq!(row(&mut b, &channel).await["level"], "mentions");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_mute_ends_on_the_server_clock(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (status, body) = set(
        &mut b,
        &channel_path,
        json!({"muted": true, "mute_minutes": 60}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let until = chrono::DateTime::parse_from_rfc3339(body["muted_until"].as_str().unwrap())
        .unwrap()
        .with_timezone(&chrono::Utc);
    let left = until - common::db_now(&pool).await;
    assert!(
        left > chrono::Duration::minutes(59) && left <= chrono::Duration::minutes(60),
        "{left}"
    );
    let state = row(&mut b, &channel).await;
    assert_eq!(state["muted"], true);
    assert_eq!(state["muted_until"], body["muted_until"]);
    // Only for Bob.
    assert_eq!(row(&mut a, &channel).await["muted"], false);

    // The hour has passed.
    sqlx::query("UPDATE notification_settings SET muted_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    let state = row(&mut b, &channel).await;
    assert_eq!(state["muted"], false);
    assert_eq!(state["muted_until"], Value::Null);

    // A server muted until turned back on mutes its channels, without an end.
    let server_path = format!("/api/servers/{server}/notification-settings");
    let (_, body) = set(&mut b, &server_path, json!({"muted": true})).await;
    assert_eq!(body["muted_until"], Value::Null);
    let state = row(&mut b, &channel).await;
    assert_eq!(state["muted"], true);
    assert_eq!(state["muted_until"], Value::Null);
    set(&mut b, &server_path, json!({"muted": false})).await;
    assert_eq!(row(&mut b, &channel).await["muted"], false);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn settings_are_validated_and_scoped_to_members(pool: PgPool) {
    let World {
        mut b,
        server,
        channel,
        ..
    } = setup(&pool).await;
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    for body in [
        json!({"muted": true, "mute_minutes": 0}),
        json!({"muted": true, "mute_minutes": 600_000}),
        json!({"muted": false, "mute_minutes": 15}),
    ] {
        let (status, _) = set(&mut b, &channel_path, body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, _) = set(&mut b, &channel_path, json!({"level": "loud"})).await;
    assert!(status.is_client_error());

    let mut stranger = user(&pool, "c@test.example", "Cem").await;
    for path in [
        format!("/api/servers/{server}/notification-settings"),
        channel_path.clone(),
    ] {
        let (status, _) = set(&mut stranger, &path, json!({"level": "none"})).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
}

/// A category of `server`; the channels are moved into it.
async fn category(owner: &mut Client, server: &str, body: Value, channels: &[&str]) -> String {
    let r = owner
        .send(
            Method::POST,
            &format!("/api/servers/{server}/categories"),
            Some(body),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_owned();
    for channel in channels {
        move_to(owner, channel, &id).await;
    }
    id
}

/// Moves a channel into a category; `""` out of it.
async fn move_to(owner: &mut Client, channel: &str, category: &str) {
    let r = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{channel}"),
            Some(json!({ "category_id": category })),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
}

/// GEL-171: a category's level goes before its server's and behind the
/// channel's own, and ends for a channel moved out of it.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_category_level_lies_between_channel_and_server(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let category = category(&mut a, &server, json!({"name": "Orga"}), &[&channel]).await;
    let server_path = format!("/api/servers/{server}/notification-settings");
    let category_path = format!("/api/categories/{category}/notification-settings");
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    set(&mut b, &server_path, json!({"level": "mentions"})).await;
    let (status, body) = set(&mut b, &category_path, json!({"level": "none"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({"scope":"category","id":category,"level":"none","muted":false,"muted_until":null,"voice":false,"live":null,"suppress_everyone":false})
    );
    assert_eq!(row(&mut b, &channel).await["level"], "none");
    // Only for Bob.
    assert_eq!(row(&mut a, &channel).await["level"], "all");
    set(&mut b, &channel_path, json!({"level": "all"})).await;
    assert_eq!(row(&mut b, &channel).await["level"], "all");
    set(&mut b, &channel_path, json!({"level": null})).await;
    assert_eq!(row(&mut b, &channel).await["level"], "none");

    move_to(&mut a, &channel, "").await;
    assert_eq!(row(&mut b, &channel).await["level"], "mentions");
}

/// GEL-171: a category's mute holds for its channels without a level of
/// their own, and shows the later end when a channel is muted too.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_category_mute_spares_channels_with_their_own_level(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let category = category(&mut a, &server, json!({"name": "Orga"}), &[&channel]).await;
    let category_path = format!("/api/categories/{category}/notification-settings");
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (_, muted) = set(
        &mut b,
        &category_path,
        json!({"muted": true, "mute_minutes": 60}),
    )
    .await;
    let state = row(&mut b, &channel).await;
    assert_eq!(state["muted"], true);
    assert_eq!(state["muted_until"], muted["muted_until"]);
    set(
        &mut b,
        &channel_path,
        json!({"muted": true, "mute_minutes": 15}),
    )
    .await;
    assert_eq!(
        row(&mut b, &channel).await["muted_until"],
        muted["muted_until"]
    );

    set(&mut b, &channel_path, json!({"level": "mentions"})).await;
    let state = row(&mut b, &channel).await;
    assert_eq!(state["muted"], false);
    assert_eq!(state["muted_until"], Value::Null);
    set(&mut b, &channel_path, json!({"level": null})).await;

    sqlx::query("UPDATE notification_settings SET muted_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(row(&mut b, &channel).await["muted"], false);
}

/// GEL-171: categories are listed apart. The server's own switches are no
/// category's, and one the member does not see is not found.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn category_settings_are_listed_apart_and_need_sight(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let open = category(&mut a, &server, json!({"name": "Orga"}), &[&channel]).await;
    let hidden = category(
        &mut a,
        &server,
        json!({"name": "Leitung", "limited": true, "role_ids": []}),
        &[],
    )
    .await;
    let path = |id: &str| format!("/api/categories/{id}/notification-settings");
    set(
        &mut b,
        &format!("/api/channels/{channel}/notification-settings"),
        json!({"muted": true}),
    )
    .await;
    set(&mut b, &path(&open), json!({"level": "mentions"})).await;
    let listed = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    assert_eq!(listed.body.as_array().unwrap().len(), 1, "{}", listed.body);
    assert_eq!(listed.body[0]["scope"], "channel");
    let listed = b
        .send(Method::GET, "/api/category-notification-settings", None)
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.body.as_array().unwrap().len(), 1, "{}", listed.body);
    assert_eq!(listed.body[0]["id"], open.as_str());

    for body in [
        json!({"voice": true}),
        json!({"live": true}),
        json!({"suppress_everyone": true}),
    ] {
        let (status, _) = set(&mut b, &path(&open), body.clone()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
    let (status, _) = set(&mut b, &path(&hidden), json!({"level": "none"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut stranger = user(&pool, "c@test.example", "Cem").await;
    let (status, _) = set(&mut stranger, &path(&open), json!({"level": "none"})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// GEL-171: a deleted category takes its settings along, alone or with its
/// server, and its channels follow the server again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_a_category_forgets_its_settings(pool: PgPool) {
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let first = category(&mut a, &server, json!({"name": "Orga"}), &[&channel]).await;
    let second = category(&mut a, &server, json!({"name": "Spiele"}), &[]).await;
    for id in [&first, &second] {
        let (status, body) = set(
            &mut b,
            &format!("/api/categories/{id}/notification-settings"),
            json!({"level": "none", "muted": true}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let gone = a
        .send(Method::DELETE, &format!("/api/categories/{first}"), None)
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    assert_eq!(stored(&pool, &[&first]).await, 0);
    let state = row(&mut b, &channel).await;
    assert_eq!(state["level"], "all");
    assert_eq!(state["muted"], false);
    assert_eq!(stored(&pool, &[&second]).await, 1);
    let gone = a
        .send(Method::DELETE, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    assert_eq!(stored(&pool, &[&second]).await, 0);
}

/// How many settings name one of `ids`, for anybody.
async fn stored(pool: &PgPool, ids: &[&str]) -> i64 {
    let ids: Vec<uuid::Uuid> = ids.iter().map(|id| id.parse().unwrap()).collect();
    sqlx::query_scalar("SELECT count(*) FROM notification_settings WHERE scope_id = ANY($1)")
        .bind(ids)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A deleted server or channel takes its settings along. The triggers doing
/// that find the rows by scope alone, which has its own index (#294).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_a_server_or_channel_forgets_its_settings(pool: PgPool) {
    let indexed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_indexes \
         WHERE tablename = 'notification_settings' \
           AND indexname = 'notification_settings_scope_idx')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(indexed);

    let World {
        mut a,
        mut b,
        server,
        channel,
    } = setup(&pool).await;
    let mut channels = vec![channel];
    for name in ["zwei", "drei"] {
        let r = a
            .send(
                Method::POST,
                &format!("/api/servers/{server}/channels"),
                Some(json!({ "name": name })),
            )
            .await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
        channels.push(r.body["id"].as_str().unwrap().to_owned());
    }
    for client in [&mut a, &mut b] {
        let (status, body) = set(
            client,
            &format!("/api/servers/{server}/notification-settings"),
            json!({"level": "mentions"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        for channel in &channels {
            let (status, body) = set(
                client,
                &format!("/api/channels/{channel}/notification-settings"),
                json!({"muted": true}),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    }
    // Another server of Ada's keeps its settings throughout.
    let other = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Andere"})))
        .await;
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);
    let other_server = other.body["id"].as_str().unwrap().to_owned();
    let other_channel = other.body["channels"][0]["id"].as_str().unwrap().to_owned();
    for path in [
        format!("/api/servers/{other_server}/notification-settings"),
        format!("/api/channels/{other_channel}/notification-settings"),
    ] {
        let (status, body) = set(&mut a, &path, json!({"level": "none"})).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let mut scopes: Vec<&str> = channels.iter().map(String::as_str).collect();
    scopes.push(&server);
    assert_eq!(stored(&pool, &scopes).await, 8);

    let gone = a
        .send(
            Method::DELETE,
            &format!("/api/channels/{}", channels[2]),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    assert_eq!(stored(&pool, &[channels[2].as_str()]).await, 0);
    assert_eq!(stored(&pool, &scopes).await, 6);

    // The server's own rows and, by the channel cascade, its channels'.
    let gone = a
        .send(Method::DELETE, &format!("/api/servers/{server}"), None)
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    assert_eq!(stored(&pool, &scopes).await, 0);
    assert_eq!(
        stored(&pool, &[other_server.as_str(), other_channel.as_str()]).await,
        2
    );
    let listed = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    assert_eq!(listed.body, json!([]));
}

/// The voice push of a server (#616) is asked for on its setting, kept by a
/// change that does not name it, and never set on a channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_setting_holds_the_voice_push(pool: PgPool) {
    let World {
        mut b,
        server,
        channel,
        ..
    } = setup(&pool).await;
    let server_path = format!("/api/servers/{server}/notification-settings");
    let (status, body) = set(&mut b, &server_path, json!({"voice": true})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({"scope":"server","id":server,"level":null,"muted":false,"muted_until":null,"voice":true,"live":null,"suppress_everyone":false})
    );
    // The row stays although it inherits and is not muted.
    assert_eq!(stored(&pool, &[&server]).await, 1);
    let list = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    assert_eq!(list.body[0]["voice"], true, "{}", list.body);

    // A client that does not know the switch changes the level: it stays.
    let (_, body) = set(&mut b, &server_path, json!({"level": "mentions"})).await;
    assert_eq!(body["voice"], true);
    let (_, body) = set(&mut b, &server_path, json!({"level": null})).await;
    assert_eq!(body["voice"], true);
    assert_eq!(stored(&pool, &[&server]).await, 1);

    // Turned off with nothing else set, the row goes.
    let (_, body) = set(&mut b, &server_path, json!({"voice": false})).await;
    assert_eq!(body["voice"], false);
    assert_eq!(stored(&pool, &[&server]).await, 0);

    // A channel has none.
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (status, body) = set(&mut b, &channel_path, json!({"voice": true})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["voice"], "invalid", "{body}");
    let (status, body) = set(
        &mut b,
        &channel_path,
        json!({"level": "none", "voice": false}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["voice"], false);
}

/// Live notices of a server (GEL-235) are a choice of their own beside the
/// level: kept by a change that does not name them, enough to keep the row,
/// and never set on a channel.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_setting_holds_the_live_choice(pool: PgPool) {
    let World {
        mut b,
        server,
        channel,
        ..
    } = setup(&pool).await;
    let server_path = format!("/api/servers/{server}/notification-settings");
    let (status, body) = set(&mut b, &server_path, json!({"live": false})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({"scope":"server","id":server,"level":null,"muted":false,"muted_until":null,"voice":false,"live":false,"suppress_everyone":false})
    );
    // The row stays although it inherits, is not muted and asks for no call.
    assert_eq!(stored(&pool, &[&server]).await, 1);
    let list = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    assert_eq!(list.body[0]["live"], false, "{}", list.body);

    // A client that does not know the switch changes the level: it stays,
    // and a null leaves it as well.
    let (_, body) = set(&mut b, &server_path, json!({"level": "mentions"})).await;
    assert_eq!(body["live"], false);
    let (_, body) = set(&mut b, &server_path, json!({"level": null, "live": null})).await;
    assert_eq!(body["live"], false);
    let (_, body) = set(&mut b, &server_path, json!({"live": true})).await;
    assert_eq!(body["live"], true);
    assert_eq!(stored(&pool, &[&server]).await, 1);

    // A channel has none, and lists none.
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    for live in [true, false] {
        let (status, body) = set(&mut b, &channel_path, json!({"live": live})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["fields"]["live"], "invalid", "{body}");
    }
    let (status, body) = set(&mut b, &channel_path, json!({"level": "none"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["live"], Value::Null);
}

/// A server of Ada's own with its text channel, Bob a member of it.
async fn second_server(a: &mut Client, b: &mut Client) -> (String, String) {
    let server = a
        .send(Method::POST, "/api/servers", Some(json!({"name":"Zwei"})))
        .await;
    assert_eq!(server.status, StatusCode::CREATED, "{}", server.body);
    let sid = server.body["id"].as_str().unwrap().to_owned();
    let cid = server.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invite = a
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = b
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    (sid, cid)
}

/// GEL-207: a member who ignores `@everyone` and `@here` in a server is no
/// longer counted as mentioned by them there; `<@id>` and a role they hold
/// still count, other members and other servers count as before.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ignoring_crowds_keeps_personal_mentions(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let a = register(Client::from_state(state.clone()), "a@test.example", "Ada").await;
    let b = register(Client::from_state(state.clone()), "b@test.example", "Bob").await;
    let mut world = setup_with(a, b).await;
    let mut cara = joined(&pool, &mut world, "c@test.example", "Cara").await;
    let bob = world.b.user_id().to_owned();
    let moderation = role(&mut world, "Moderation", true, &[&bob]).await;
    let World {
        mut a,
        mut b,
        server,
        channel,
    } = world;
    let (_, elsewhere) = second_server(&mut a, &mut b).await;
    // Bob's own message, which Ada answers below, and Cara's.
    let mine = post(&mut b, &channel, "Wer kocht?").await;
    let caras = post(&mut cara, &channel, "Ich nicht").await;
    let (status, body) = set(
        &mut b,
        &format!("/api/servers/{server}/notification-settings"),
        json!({"suppress_everyone": true}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(row(&mut b, &channel).await["suppress_everyone"], true);
    assert_eq!(row(&mut b, &elsewhere).await["suppress_everyone"], false);

    post(&mut a, &channel, "@everyone Essen").await;
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);
    // Cara did not ask for it.
    assert_eq!(row(&mut cara, &channel).await["mention_count"], 1);

    // `@here` while Bob is online reaches him, and counts no more.
    let mut watch = ws::connect(addr, &a).await;
    ws::send(&mut watch, json!({"op": "s", "s": server})).await;
    ws::until(&mut watch, |f| f["op"] == "ok").await;
    let mut online = ws::connect(addr, &b).await;
    ws::send(&mut online, json!({"op": "s", "s": server})).await;
    ws::until(&mut online, |f| f["op"] == "ok").await;
    // Bob stays online through the HTTP requests below, which on a slow
    // machine take longer than the presence TTL (GEL-717).
    ws::answer_heartbeats(online);
    ws::until(&mut watch, |f| {
        f["op"] == "p" && f["u"] == bob.as_str() && f["st"] == "o"
    })
    .await;
    let here = post(&mut a, &channel, "@here Kuchen").await;
    assert_eq!(here["mentions"], json!([bob]), "{here}");
    assert_eq!(row(&mut b, &channel).await["mention_count"], 0);

    post(&mut a, &channel, &format!("<@{bob}> schau")).await;
    assert_eq!(row(&mut b, &channel).await["mention_count"], 1);
    post(&mut a, &channel, &format!("<@&{moderation}> bitte")).await;
    assert_eq!(row(&mut b, &channel).await["mention_count"], 2);

    // A reply to Bob's message mentions him (GEL-228): personal. One to
    // Cara's with `@here` reaches him only as the crowd (the third crowd
    // ping of the window, the last one allowed).
    let reply = |text: &str, to: &Value| json!({"content": text, "reply_to": to["id"]});
    let messages = format!("/api/channels/{channel}/messages");
    let r = a
        .send(Method::POST, &messages, Some(reply("stimmt", &mine)))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    assert_eq!(
        row(&mut b, &channel).await["mention_count"],
        3,
        "{}",
        r.body
    );
    let r = a
        .send(Method::POST, &messages, Some(reply("@here ja", &caras)))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    assert!(
        r.body["mentions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == bob.as_str()),
        "{}",
        r.body
    );
    assert_eq!(row(&mut b, &channel).await["mention_count"], 3);

    // The switch is the server's: another server's crowd still counts.
    post(&mut a, &elsewhere, "@everyone Essen").await;
    assert_eq!(row(&mut b, &elsewhere).await["mention_count"], 1);
}

/// GEL-207: the switch is a server's alone, kept by a client that does not
/// send it, and holds a row on its own, as `voice` does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_crowd_switch_is_a_servers_and_stays(pool: PgPool) {
    let World {
        mut b,
        server,
        channel,
        ..
    } = setup(&pool).await;
    let server_path = format!("/api/servers/{server}/notification-settings");
    let (status, body) = set(&mut b, &server_path, json!({"suppress_everyone": true})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["suppress_everyone"], true, "{body}");
    assert_eq!(body["level"], Value::Null, "{body}");
    // Nothing else set, the row stays.
    assert_eq!(stored(&pool, &[&server]).await, 1);
    let list = b
        .send(Method::GET, "/api/notification-settings", None)
        .await;
    assert_eq!(list.body[0]["suppress_everyone"], true, "{}", list.body);

    // A client that does not know the switch changes the level: it stays.
    let (_, body) = set(&mut b, &server_path, json!({"level": "mentions"})).await;
    assert_eq!(body["suppress_everyone"], true);
    let (_, body) = set(&mut b, &server_path, json!({"level": null})).await;
    assert_eq!(body["suppress_everyone"], true);
    assert_eq!(stored(&pool, &[&server]).await, 1);

    let (_, body) = set(&mut b, &server_path, json!({"suppress_everyone": false})).await;
    assert_eq!(body["suppress_everyone"], false);
    assert_eq!(stored(&pool, &[&server]).await, 0);

    // A channel has none.
    let channel_path = format!("/api/channels/{channel}/notification-settings");
    let (status, body) = set(&mut b, &channel_path, json!({"suppress_everyone": true})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["fields"]["suppress_everyone"], "invalid", "{body}");
    let (status, body) = set(&mut b, &channel_path, json!({"level": "none"})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["suppress_everyone"], false);
}
