//! The server overview's "Geteilt" (GEL-69): the newest files of a
//! server's text channels and voice channel chats (GEL-512), as far as
//! each channel's history shows them; and what one channel or DM shares,
//! page by page (GEL-148).

use crate::common;

use axum::http::header::USER_AGENT;
use axum::http::{Method, StatusCode};
use common::Client;
use gelabber_api::limits::SHARED_PER_MIN;
use gelabber_api::{SERVER_VERSION, client_version::minor_of};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn member_pair(pool: PgPool) -> (Client, Client, String, String) {
    let mut ada = Client::new(pool.clone());
    ada.bootstrap().await;
    let res = ada
        .register("ada@test.example", "test-pass-123", "Ada")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let mut bob = Client::new(pool);
    bob.bootstrap().await;
    let res = bob
        .register("bob@test.example", "test-pass-123", "Bob")
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let (server, text) = new_server(&mut ada, "Team").await;
    let invite = ada
        .send(
            Method::POST,
            &format!("/api/servers/{server}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED, "{}", invite.body);
    let joined = bob
        .send(
            Method::POST,
            &format!(
                "/api/invites/{}/join",
                invite.body["code"].as_str().unwrap()
            ),
            None,
        )
        .await;
    assert_eq!(joined.status, StatusCode::OK, "{}", joined.body);
    (ada, bob, server, text)
}

async fn new_server(client: &mut Client, name: &str) -> (String, String) {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({ "name": name })))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let text = res.body["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (res.body["id"].as_str().unwrap().to_owned(), text)
}

async fn channel(client: &mut Client, server: &str, name: &str) -> String {
    channel_of(client, server, name, "text").await
}

async fn channel_of(client: &mut Client, server: &str, name: &str, kind: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/servers/{server}/channels"),
            Some(json!({ "name": name, "kind": kind })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

async fn post(client: &mut Client, channel: &str, text: &str) -> String {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{channel}/messages"),
            Some(json!({ "content": text })),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().to_owned()
}

/// A message with one file per name. The rows go straight into the table:
/// what the endpoint reads, without a store behind it.
async fn send_files(
    pool: &PgPool,
    client: &mut Client,
    channel: &str,
    text: &str,
    files: &[&str],
) -> String {
    let text = if text.is_empty() { "-" } else { text };
    let message: Uuid = post(client, channel, text).await.parse().unwrap();
    let channel: Uuid = channel.parse().unwrap();
    let uploader: Uuid = client.user_id().parse().unwrap();
    for name in files {
        let kind = match name.rsplit('.').next() {
            Some("png") => "image/png",
            Some("mp4") => "video/mp4",
            Some("heic") => "image/heic",
            _ => "application/pdf",
        };
        sqlx::query(
            "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, \
                 filename, content_type, size_bytes) \
             VALUES ($1, $2, $3, $4, $5, $6, 2048)",
        )
        .bind(message)
        .bind(channel)
        .bind(uploader)
        .bind(format!("att/{}", Uuid::new_v4()))
        .bind(name)
        .bind(kind)
        .execute(pool)
        .await
        .unwrap();
    }
    message.to_string()
}

async fn shared(client: &mut Client, server: &str, query: &str) -> (StatusCode, Value) {
    let res = client
        .send(
            Method::GET,
            &format!("/api/servers/{server}/attachments{query}"),
            None,
        )
        .await;
    (res.status, res.body)
}

fn names(body: &Value) -> Vec<&str> {
    body.as_array()
        .unwrap()
        .iter()
        .map(|f| f["filename"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn newest_message_first_with_sender_and_channel(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let homework = channel(&mut ada, &server, "hausaufgaben").await;
    let first = send_files(&pool, &mut ada, &text, "folien", &["a.pdf"]).await;
    let second = send_files(&pool, &mut bob, &homework, "", &["b.png", "c.pdf"]).await;

    let (status, body) = shared(&mut ada, &server, "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body), ["b.png", "c.pdf", "a.pdf"]);
    let b = &body[0];
    assert_eq!(b["message_id"], second.as_str());
    assert_eq!(b["channel_id"], homework.as_str());
    assert_eq!(b["author"]["name"], "Bob");
    assert_eq!(b["author"]["id"], bob.user_id());
    assert_eq!(b["content_type"], "image/png");
    assert_eq!(b["size"], 2048);
    assert!(b["created_at"].is_string());
    assert_eq!(body[2]["message_id"], first.as_str());

    let (status, body) = shared(&mut ada, &server, "?limit=1").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body), ["b.png"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_what_the_history_shows(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let secret = channel(&mut ada, &server, "geheim").await;
    send_files(&pool, &mut ada, &text, "", &["open.pdf"]).await;
    send_files(&pool, &mut ada, &secret, "", &["secret.pdf"]).await;
    // A role-limited channel without Bob's role: only its owner sees it.
    sqlx::query("UPDATE channels SET limited = true WHERE id = $1")
        .bind(secret.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();
    // Another server's files stay there.
    let (other, other_text) = new_server(&mut ada, "Elsewhere").await;
    send_files(&pool, &mut ada, &other_text, "", &["other.pdf"]).await;
    // Someone else's sender-only message is not in Bob's history.
    let hidden = send_files(&pool, &mut ada, &text, "", &["hidden.pdf"]).await;
    sqlx::query("UPDATE messages SET sender_only = true WHERE id = $1")
        .bind(hidden.parse::<Uuid>().unwrap())
        .execute(&pool)
        .await
        .unwrap();

    let (_, body) = shared(&mut bob, &server, "").await;
    assert_eq!(names(&body), ["open.pdf"]);
    let (_, body) = shared(&mut ada, &server, "").await;
    assert_eq!(names(&body), ["hidden.pdf", "secret.pdf", "open.pdf"]);
    let (status, _) = shared(&mut bob, &other, "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A file sent in a voice channel's chat is shared as one of a text
/// channel (GEL-512), to every client: a desktop app need not ask.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn files_of_voice_channel_chats_are_shared(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let lounge = channel_of(&mut ada, &server, "Lounge", "voice").await;
    send_files(&pool, &mut ada, &text, "", &["text.pdf"]).await;
    let message = send_files(&pool, &mut ada, &lounge, "", &["voice.png"]).await;

    let (status, body) = shared(&mut bob, &server, "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body), ["voice.png", "text.pdf"]);
    assert_eq!(body[0]["channel_id"], lounge.as_str());
    assert_eq!(body[0]["message_id"], message.as_str());

    // The oldest desktop app the server still serves: the previous minor.
    let (major, minor) = minor_of(SERVER_VERSION).unwrap();
    let agent = format!("Gelabber-Desktop/{major}.{}.0 (linux)", minor - 1);
    let desktop = |builder: &mut axum::http::request::Builder| {
        let taken = std::mem::take(builder);
        *builder = taken.header(USER_AGENT, agent.as_str());
    };
    let path = format!("/api/servers/{server}/attachments");
    let app = bob.send_with(Method::GET, &path, None, desktop).await;
    assert_eq!(app.status, StatusCode::OK, "{}", app.body);
    assert_eq!(names(&app.body), ["voice.png", "text.pdf"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn limit_is_checked(pool: PgPool) {
    let (mut ada, _, server, _) = member_pair(pool).await;
    for query in ["?limit=0", "?limit=51"] {
        let (status, body) = shared(&mut ada, &server, query).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}: {body}");
    }
    let (status, body) = shared(&mut ada, &server, "?limit=50").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// GEL-329: without `read_history` "Geteilt" lists only files sent since
/// the member joined.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_read_history_only_files_since_the_join(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    send_files(&pool, &mut ada, &text, "", &["alt.pdf"]).await;
    let since = send_files(&pool, &mut ada, &text, "", &["neu.pdf"]).await;
    sqlx::query(
        "UPDATE server_members SET joined_at = (SELECT created_at FROM messages WHERE id = $1::uuid) \
         WHERE server_id = $2::uuid AND user_id = $3::uuid",
    )
    .bind(&since)
    .bind(&server)
    .bind(bob.user_id())
    .execute(&pool)
    .await
    .unwrap();
    let mut base = async |flags: Value| {
        let res = ada
            .send(
                Method::PATCH,
                &format!("/api/servers/{server}"),
                Some(json!({ "member_permissions": flags })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };

    base(json!(["view_channels", "send_messages"])).await;
    let (status, body) = shared(&mut bob, &server, "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body), ["neu.pdf"]);
    base(json!(["view_channels", "send_messages", "read_history"])).await;
    let (_, body) = shared(&mut bob, &server, "").await;
    assert_eq!(names(&body), ["neu.pdf", "alt.pdf"]);
}

async fn get(client: &mut Client, path: &str) -> (StatusCode, Value) {
    let res = client.send(Method::GET, path, None).await;
    (res.status, res.body)
}

async fn media(client: &mut Client, channel: &str) -> (StatusCode, Value) {
    get(
        client,
        &format!("/api/channels/{channel}/attachments?kind=media"),
    )
    .await
}

async fn links(client: &mut Client, channel: &str) -> (StatusCode, Value) {
    get(client, &format!("/api/channels/{channel}/links")).await
}

fn urls(body: &Value) -> Vec<&str> {
    body["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| link["url"].as_str().unwrap())
        .collect()
}

async fn mark(pool: &PgPool, message: &str, change: &str) {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE messages SET {change} WHERE id = $1::uuid"
    )))
    .bind(message)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_lists_its_media_and_its_other_files(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let other = channel(&mut ada, &server, "anderswo").await;
    send_files(&pool, &mut ada, &other, "", &["other.png", "other.pdf"]).await;
    send_files(&pool, &mut ada, &text, "", &["a.png", "a.pdf"]).await;
    let newest = send_files(
        &pool,
        &mut bob,
        &text,
        "",
        &["b.mp4", "camera.heic", "c.png"],
    )
    .await;

    let (status, body) = media(&mut ada, &text).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body["files"]), ["b.mp4", "c.png", "a.png"]);
    assert_eq!(body["files"][0]["message_id"], newest.as_str());
    assert_eq!(body["files"][0]["author"]["name"], "Bob");
    assert!(body["files"][0]["created_at"].is_string());
    assert!(body.get("before").is_none(), "{body}");

    // No client shows a HEIC picture: it is a file.
    let path = format!("/api/channels/{text}/attachments");
    let (_, body) = get(&mut ada, &format!("{path}?kind=files")).await;
    assert_eq!(names(&body["files"]), ["camera.heic", "a.pdf"]);
    for query in ["", "?kind=gifs", "?kind=media&before=gestern"] {
        let (status, body) = get(&mut ada, &format!("{path}{query}")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query}: {body}");
    }
}

/// A file waits for its message: the list goes by when that was sent.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn pages_follow_the_messages_and_keep_each_one_whole(pool: PgPool) {
    let (mut ada, _, _, text) = member_pair(pool.clone()).await;
    let mut sent = Vec::new();
    for message in 0..8 {
        let files: Vec<String> = (0..9).map(|n| format!("{message}-{n}.png")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        sent.push(send_files(&pool, &mut ada, &text, "", &files).await);
    }
    sqlx::query(
        "UPDATE attachments SET created_at = created_at - interval '1 day' \
         WHERE message_id = $1::uuid",
    )
    .bind(&sent[7])
    .execute(&pool)
    .await
    .unwrap();

    let mut pages = Vec::new();
    let mut next = String::new();
    loop {
        let path = format!("/api/channels/{text}/attachments?kind=media{next}");
        let (status, body) = get(&mut ada, &path).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let page: Vec<String> = names(&body["files"]).into_iter().map(Into::into).collect();
        pages.push(page);
        match body["before"].as_str() {
            Some(before) => next = format!("&before={before}"),
            None => break,
        }
    }
    // 30 and the rest of the fourth message.
    assert_eq!(
        pages.iter().map(Vec::len).collect::<Vec<_>>(),
        [36, 36],
        "{pages:?}"
    );
    let all: Vec<String> = (0..8)
        .rev()
        .flat_map(|message| (0..9).map(move |n| format!("{message}-{n}.png")))
        .collect();
    assert_eq!(pages.concat(), all);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_lists_its_links_with_their_titles(pool: PgPool) {
    let (mut ada, mut bob, _, text) = member_pair(pool.clone()).await;
    let first = post(&mut ada, &text, "see https://a.example/x, and no more").await;
    post(&mut ada, &text, "no address here").await;
    post(
        &mut bob,
        &text,
        "||https://b.example/|| `https://c.example/` https://b.example/ ||https://d.example/||",
    )
    .await;
    sqlx::query(
        "WITH preview AS (INSERT INTO link_previews (url, url_hash, status, title) \
             VALUES ('https://a.example/x', sha256('https://a.example/x'), 'ok', 'Page A') \
             RETURNING id) \
         INSERT INTO message_previews (message_id, preview_id, position) \
         SELECT $1::uuid, id, 0 FROM preview",
    )
    .bind(&first)
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = links(&mut ada, &text).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        urls(&body),
        [
            "https://b.example/",
            "https://c.example/",
            "https://d.example/",
            "https://a.example/x"
        ]
    );
    let rows = &body["links"];
    assert!(rows[0].get("spoiler").is_none(), "open once: {body}");
    assert_eq!(rows[2]["spoiler"], true);
    assert_eq!(rows[2]["author"]["name"], "Bob");
    assert!(rows[2].get("title").is_none(), "{body}");
    assert_eq!(rows[3]["title"], "Page A");
    assert_eq!(rows[3]["message_id"], first.as_str());
    assert!(body.get("before").is_none(), "{body}");
}

/// Also past messages whose text has nothing to open, though the search
/// finds them.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn links_come_in_pages(pool: PgPool) {
    let (mut ada, _, _, text) = member_pair(pool.clone()).await;
    sqlx::query(
        "INSERT INTO messages (channel_id, author_id, content, created_at) \
         SELECT $1::uuid, $2::uuid, \
                CASE WHEN n > 40 THEN 'https://...' ELSE 'https://example.com/' || n END, \
                now() - interval '1 day' + n * interval '1 second' \
         FROM generate_series(1, 80) n",
    )
    .bind(&text)
    .bind(ada.user_id())
    .execute(&pool)
    .await
    .unwrap();

    let mut found = Vec::new();
    let mut next = String::new();
    for _ in 0..5 {
        let (status, body) = get(&mut ada, &format!("/api/channels/{text}/links{next}")).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        found.extend(urls(&body).into_iter().map(String::from));
        match body["before"].as_str() {
            Some(before) => next = format!("?before={before}"),
            None => break,
        }
    }
    let all: Vec<String> = (1..=40)
        .rev()
        .map(|n| format!("https://example.com/{n}"))
        .collect();
    assert_eq!(found, all);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_shares_only_what_its_history_shows(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let old = "https://old.example/";
    send_files(&pool, &mut ada, &text, old, &["old.png"]).await;
    let joined = send_files(
        &pool,
        &mut ada,
        &text,
        "https://open.example/",
        &["open.png"],
    )
    .await;
    // Someone else's sender-only message.
    let hidden = "https://hidden.example/";
    let hidden = send_files(&pool, &mut ada, &text, hidden, &["hidden.png"]).await;
    mark(&pool, &hidden, "sender_only = true").await;
    // One its author changed for themselves under a block (GEL-21).
    mark(
        &pool,
        &joined,
        "sender_only_content = 'https://mine.example/', sender_only_descriptions = \
         (SELECT jsonb_object_agg(id, 'my text') FROM attachments WHERE message_id = messages.id)",
    )
    .await;

    let (_, body) = media(&mut ada, &text).await;
    assert_eq!(names(&body["files"]), ["hidden.png", "open.png", "old.png"]);
    assert_eq!(body["files"][1]["description"], "my text");
    let (_, body) = links(&mut ada, &text).await;
    assert_eq!(
        urls(&body),
        [
            "https://hidden.example/",
            "https://mine.example/",
            "https://old.example/"
        ]
    );
    let (_, body) = media(&mut bob, &text).await;
    assert_eq!(names(&body["files"]), ["open.png", "old.png"]);
    assert!(body["files"][0].get("description").is_none(), "{body}");
    let (_, body) = links(&mut bob, &text).await;
    assert_eq!(
        urls(&body),
        ["https://open.example/", "https://old.example/"]
    );

    // Without `read_history` nothing from before the join (GEL-329).
    sqlx::query(
        "UPDATE server_members SET joined_at = (SELECT created_at FROM messages WHERE id = $1::uuid) \
         WHERE server_id = $2::uuid AND user_id = $3::uuid",
    )
    .bind(&joined)
    .bind(&server)
    .bind(bob.user_id())
    .execute(&pool)
    .await
    .unwrap();
    let flags = json!({ "member_permissions": ["view_channels", "send_messages"] });
    let path = format!("/api/servers/{server}");
    let set = ada.send(Method::PATCH, &path, Some(flags)).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let (_, body) = media(&mut bob, &text).await;
    assert_eq!(names(&body["files"]), ["open.png"]);
    let (_, body) = links(&mut bob, &text).await;
    assert_eq!(urls(&body), ["https://open.example/"]);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_out_of_sight_shares_nothing(pool: PgPool) {
    let (mut ada, mut bob, server, text) = member_pair(pool.clone()).await;
    let secret = channel(&mut ada, &server, "geheim").await;
    sqlx::query("UPDATE channels SET limited = true WHERE id = $1::uuid")
        .bind(&secret)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(media(&mut bob, &secret).await.0, StatusCode::NOT_FOUND);
    assert_eq!(links(&mut bob, &secret).await.0, StatusCode::NOT_FOUND);
    assert_eq!(media(&mut bob, &text).await.0, StatusCode::OK);

    let path = format!("/api/servers/{server}/leave");
    let left = bob.send(Method::POST, &path, None).await;
    assert!(left.status.is_success(), "{}", left.body);
    assert_eq!(media(&mut bob, &text).await.0, StatusCode::NOT_FOUND);
    assert_eq!(links(&mut bob, &text).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_dm_shares_with_its_two_people(pool: PgPool) {
    let (mut ada, mut bob, _, _) = member_pair(pool.clone()).await;
    let mut eve = Client::new(pool.clone());
    eve.bootstrap().await;
    eve.register("eve@test.example", "test-pass-123", "Eve")
        .await;
    ada.befriend(bob.user_id()).await;
    let body = json!({ "user_id": bob.user_id() });
    let dm = ada.send(Method::POST, "/api/dms", Some(body)).await;
    let dm = dm.body["id"].as_str().unwrap().to_owned();
    send_files(&pool, &mut ada, &dm, "https://a.example/", &["a.png"]).await;

    let (status, body) = media(&mut bob, &dm).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(names(&body["files"]), ["a.png"]);
    assert_eq!(urls(&links(&mut bob, &dm).await.1), ["https://a.example/"]);
    assert_eq!(media(&mut eve, &dm).await.0, StatusCode::NOT_FOUND);
    assert_eq!(links(&mut eve, &dm).await.0, StatusCode::NOT_FOUND);
}

/// Reading the lists has its own limit: it uses up no upload, and no upload
/// uses it up.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_lists_have_their_own_limit(pool: PgPool) {
    let (mut ada, _, _, text) = member_pair(pool).await;
    for n in 0..SHARED_PER_MIN {
        let (status, body) = media(&mut ada, &text).await;
        assert_eq!(status, StatusCode::OK, "{n}: {body}");
    }
    let (status, body) = links(&mut ada, &text).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"], "rate_limited");
    let path = format!("/api/channels/{text}/attachments");
    let file = json!({ "filename": "a.pdf", "content_type": "application/pdf", "size": 10 });
    let presigned = ada.send(Method::POST, &path, Some(file)).await;
    assert_eq!(presigned.status, StatusCode::CREATED, "{}", presigned.body);
}
