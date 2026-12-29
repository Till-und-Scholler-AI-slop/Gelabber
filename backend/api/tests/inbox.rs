//! The mentions inbox, `GET /api/me/mentions` (GEL-221): the last 30 days
//! of mentions across servers and DMs, as the caller reads them.
use crate::common;

use axum::http::{Method, StatusCode};
use common::Client;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Ada owns the servers Chat and Zwei with Bob in both, and has a DM with
/// him.
struct World {
    ada: Client,
    bob: Client,
    chat: Server,
    zwei: Server,
    dm: String,
}

struct Server {
    id: String,
    channel: String,
}

async fn user(pool: &PgPool, email: &str, name: &str) -> Client {
    let mut client = Client::new(pool.clone());
    client.bootstrap().await;
    let r = client.register(email, "test-pass-123", name).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    client
}

async fn server(owner: &mut Client, name: &str) -> Server {
    let r = owner
        .send(Method::POST, "/api/servers", Some(json!({"name": name})))
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let channel = r.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    Server {
        id: r.body["id"].as_str().unwrap().to_owned(),
        channel,
    }
}

async fn join(owner: &mut Client, member: &mut Client, server: &Server) {
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{}/invites", server.id),
            Some(json!({})),
        )
        .await;
    let code = invite.body["code"].as_str().unwrap();
    let joined = member
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
}

async fn setup(pool: &PgPool) -> World {
    let mut ada = user(pool, "a@test.example", "Ada").await;
    let mut bob = user(pool, "b@test.example", "Bob").await;
    let chat = server(&mut ada, "Chat").await;
    let zwei = server(&mut ada, "Zwei").await;
    join(&mut ada, &mut bob, &chat).await;
    join(&mut ada, &mut bob, &zwei).await;
    ada.befriend(bob.user_id()).await;
    let r = ada
        .send(
            Method::POST,
            "/api/dms",
            Some(json!({"user_id": bob.user_id()})),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    let dm = r.body["id"].as_str().unwrap().to_owned();
    World {
        ada,
        bob,
        chat,
        zwei,
        dm,
    }
}

async fn post(client: &mut Client, channel: &str, body: Value) -> Value {
    let r = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(body),
        )
        .await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.body);
    r.body
}

async fn say(client: &mut Client, channel: &str, text: &str) -> Value {
    post(client, channel, json!({"content": text})).await
}

async fn inbox(client: &mut Client, query: &str) -> Value {
    let r = client
        .send(Method::GET, &format!("/api/me/mentions{query}"), None)
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    r.body
}

/// The texts of the listed messages, in the order given.
fn texts(page: &Value) -> Vec<String> {
    page["mentions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["message"]["content"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn lists_mentions_across_servers_and_dms_newest_first(pool: PgPool) {
    let World {
        mut ada,
        mut bob,
        chat,
        zwei,
        dm,
    } = setup(&pool).await;
    let b = bob.user_id().to_owned();
    let asked = say(&mut bob, &chat.channel, "Wer kocht?").await;
    say(&mut ada, &chat.channel, &format!("<@{b}> eins")).await;
    say(&mut ada, &chat.channel, "niemand gemeint").await;
    say(&mut ada, &zwei.channel, &format!("<@{b}> zwei")).await;
    // A reply to Bob mentions him (GEL-228) and carries its quote.
    let reply = post(
        &mut ada,
        &chat.channel,
        json!({"content": "ich", "reply_to": asked["id"]}),
    )
    .await;
    say(&mut ada, &dm, &format!("<@{b}> drei")).await;

    let page = inbox(&mut bob, "").await;
    assert_eq!(
        texts(&page),
        [
            format!("<@{b}> drei"),
            "ich".into(),
            format!("<@{b}> zwei"),
            format!("<@{b}> eins"),
        ],
        "{page}"
    );
    assert_eq!(page["has_more"], false);
    let entries = page["mentions"].as_array().unwrap();
    assert_eq!(
        entries[0],
        json!({
            "message": entries[0]["message"],
            "server_id": null,
            "server_name": null,
            "channel_name": null,
            "channel_kind": "dm",
        })
    );
    assert_eq!(entries[2]["server_id"], zwei.id.as_str());
    assert_eq!(entries[2]["server_name"], "Zwei");
    assert_eq!(entries[2]["channel_kind"], "text");
    assert_eq!(entries[3]["server_name"], "Chat");
    assert!(entries[3]["channel_name"].is_string(), "{}", entries[3]);

    // Each message reads as the channel's history shows it to Bob.
    let history = bob
        .send(
            Method::GET,
            &format!("/api/channels/{}/messages", chat.channel),
            None,
        )
        .await;
    assert_eq!(history.status, StatusCode::OK, "{}", history.body);
    let listed = history.body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == reply["id"])
        .unwrap();
    assert_eq!(&entries[1]["message"], listed);
    assert_eq!(entries[1]["message"]["reply"]["excerpt"], "Wer kocht?");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaves_out_what_bob_cannot_read_or_wrote(pool: PgPool) {
    let World {
        mut ada,
        mut bob,
        chat,
        zwei,
        ..
    } = setup(&pool).await;
    let b = bob.user_id().to_owned();
    let mut cara = user(&pool, "c@test.example", "Cara").await;
    join(&mut ada, &mut cara, &chat).await;
    say(&mut ada, &chat.channel, &format!("<@{b}> bleibt")).await;

    // A channel closed to a role Bob lacks after the mention.
    let hidden = ada
        .send(
            Method::POST,
            &format!("/api/servers/{}/channels", chat.id),
            Some(json!({"name": "geheim", "kind": "text"})),
        )
        .await;
    assert_eq!(hidden.status, StatusCode::CREATED, "{}", hidden.body);
    let hidden = hidden.body["id"].as_str().unwrap().to_owned();
    say(&mut ada, &hidden, &format!("<@{b}> verborgen")).await;
    let role = ada
        .send(
            Method::POST,
            &format!("/api/servers/{}/roles", chat.id),
            Some(json!({"name": "Team", "color": "green"})),
        )
        .await;
    assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
    let closed = ada
        .send(
            Method::PATCH,
            &format!("/api/channels/{hidden}"),
            Some(json!({"role_ids": [role.body["id"]]})),
        )
        .await;
    assert_eq!(closed.status, StatusCode::OK, "{}", closed.body);

    // A server Bob left.
    say(&mut ada, &zwei.channel, &format!("<@{b}> verlassen")).await;
    let left = bob
        .send(
            Method::POST,
            &format!("/api/servers/{}/leave", zwei.id),
            None,
        )
        .await;
    assert!(left.status.is_success(), "{}", left.body);

    // An author Bob blocks.
    say(&mut cara, &chat.channel, &format!("<@{b}> blockiert")).await;
    let blocked = bob
        .send(
            Method::PUT,
            &format!("/api/users/me/blocks/{}", cara.user_id()),
            None,
        )
        .await;
    assert!(blocked.status.is_success(), "{}", blocked.body);

    // A message only its author reads (#619), one by Bob himself that
    // names him, and one older than 30 days although Bob was a member then.
    let only = say(&mut ada, &chat.channel, &format!("<@{b}> nur Ada")).await;
    let own = say(&mut bob, &chat.channel, "selbst").await;
    let old = say(&mut ada, &chat.channel, &format!("<@{b}> alt")).await;
    for (sql, id) in [
        (
            "UPDATE messages SET sender_only = true WHERE id = $1::uuid",
            &only["id"],
        ),
        (
            "UPDATE messages SET mentions = ARRAY[author_id] WHERE id = $1::uuid",
            &own["id"],
        ),
        (
            "UPDATE messages SET created_at = now() - interval '31 days' WHERE id = $1::uuid",
            &old["id"],
        ),
    ] {
        sqlx::query(sql)
            .bind(id.as_str().unwrap())
            .execute(&pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "UPDATE server_members SET joined_at = now() - interval '60 days' \
         WHERE server_id = $1::uuid AND user_id = $2::uuid",
    )
    .bind(&chat.id)
    .bind(&b)
    .execute(&pool)
    .await
    .unwrap();

    let page = inbox(&mut bob, "").await;
    assert_eq!(texts(&page), [format!("<@{b}> bleibt")], "{page}");
}

/// `@everyone` reaches whoever was a member when it was written, unless
/// they ignore crowds in that server (GEL-207), as does `@here`; a personal
/// mention still counts there.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn crowds_count_from_joining_until_ignored(pool: PgPool) {
    let World {
        mut ada,
        mut bob,
        chat,
        zwei,
        ..
    } = setup(&pool).await;
    let b = bob.user_id().to_owned();
    say(&mut ada, &chat.channel, "@everyone früh").await;
    let mut cara = user(&pool, "c@test.example", "Cara").await;
    join(&mut ada, &mut cara, &chat).await;
    let r = bob
        .send(
            Method::PUT,
            &format!("/api/servers/{}/notification-settings", chat.id),
            Some(json!({"suppress_everyone": true})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    say(&mut ada, &chat.channel, "@everyone Essen").await;
    say(&mut ada, &chat.channel, &format!("<@{b}> schau")).await;
    say(&mut ada, &zwei.channel, "@everyone drüben").await;
    // `@here` that reached Bob while online stores him among the mentions,
    // as the send does; it names him no more than `@everyone` does.
    let here = say(&mut ada, &chat.channel, "@here Kuchen").await;
    sqlx::query(
        "UPDATE messages SET mentions = ARRAY[$2::uuid], here_users = ARRAY[$2::uuid] \
         WHERE id = $1::uuid",
    )
    .bind(here["id"].as_str().unwrap())
    .bind(&b)
    .execute(&pool)
    .await
    .unwrap();

    let page = inbox(&mut cara, "").await;
    assert_eq!(texts(&page), ["@everyone Essen"], "{page}");
    let page = inbox(&mut bob, "").await;
    assert_eq!(
        texts(&page),
        ["@everyone drüben".to_owned(), format!("<@{b}> schau")],
        "{page}"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pages_walk_every_mention_once(pool: PgPool) {
    let World {
        mut ada,
        mut bob,
        chat,
        zwei,
        dm,
    } = setup(&pool).await;
    let b = bob.user_id().to_owned();
    say(&mut ada, &chat.channel, &format!("<@{b}> 1")).await;
    say(&mut ada, &dm, "@everyone 2").await;
    say(&mut ada, &zwei.channel, &format!("<@{b}> 3")).await;
    say(&mut ada, &chat.channel, "@everyone 4").await;

    let all = texts(&inbox(&mut bob, "").await);
    assert_eq!(all.len(), 4, "{all:?}");
    let mut walked = Vec::new();
    let mut query = "?limit=1".to_owned();
    loop {
        let page = inbox(&mut bob, &query).await;
        walked.extend(texts(&page));
        assert!(walked.len() <= all.len(), "{walked:?}");
        let last = &page["mentions"][0]["message"]["created_order"];
        if page["has_more"] == false {
            break;
        }
        query = format!("?limit=1&before={last}");
    }
    assert_eq!(walked, all);

    for (query, field) in [
        ("?before=abc", "before"),
        ("?before=-1", "before"),
        ("?limit=0", "limit"),
        ("?limit=51", "limit"),
        ("?limit=x", "limit"),
    ] {
        let r = bob
            .send(Method::GET, &format!("/api/me/mentions{query}"), None)
            .await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{query}");
        assert_eq!(r.body["fields"][field], "invalid", "{query}: {}", r.body);
    }
}
