//! Message search across a server and across all DMs (GEL-137), and its word
//! forms, filters, count and order in every scope (GEL-141). More on the
//! search in one conversation is in `chat_workflows.rs`, `blocks.rs` and
//! `messages.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;

async fn register(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Sends what has to succeed and returns the answer.
async fn ok(client: &mut Client, method: Method, path: &str, body: Option<Value>) -> Value {
    let res = client.send(method.clone(), path, body).await;
    assert!(res.status.is_success(), "{method} {path}: {}", res.body);
    res.body
}

fn id(value: &Value) -> String {
    value["id"].as_str().expect("an id").to_owned()
}

async fn post(client: &mut Client, channel: &str, text: &str) -> String {
    let path = format!("/api/channels/{channel}/messages");
    id(&ok(client, Method::POST, &path, Some(json!({"content": text}))).await)
}

async fn channel(owner: &mut Client, server: &str, body: Value) -> String {
    let path = format!("/api/servers/{server}/channels");
    id(&ok(owner, Method::POST, &path, Some(body)).await)
}

/// Ada's server with Bob as a member: the server and its first text channel.
async fn server(ada: &mut Client, bob: &mut Client) -> (String, String) {
    let server = ok(
        ada,
        Method::POST,
        "/api/servers",
        Some(json!({"name": "Team"})),
    )
    .await;
    let text = server["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "text")
        .map(id)
        .unwrap();
    let server = id(&server);
    join(ada, bob, &server).await;
    (server, text)
}

async fn join(owner: &mut Client, guest: &mut Client, server: &str) {
    let path = format!("/api/servers/{server}/invites");
    let invite = ok(owner, Method::POST, &path, Some(json!({}))).await;
    let code = invite["code"].as_str().unwrap();
    ok(
        guest,
        Method::POST,
        &format!("/api/invites/{code}/join"),
        None,
    )
    .await;
}

async fn dm(client: &mut Client, with: &Client) -> String {
    let body = json!({"user_id": with.user_id()});
    id(&ok(client, Method::POST, "/api/dms", Some(body)).await)
}

/// The texts `path` finds, newest first, read in pages of `limit`.
async fn found_by(client: &mut Client, path: &str, limit: usize) -> Vec<String> {
    let mut texts = Vec::new();
    let mut before = String::new();
    loop {
        let page = ok(
            client,
            Method::GET,
            &format!("{path}&limit={limit}{before}"),
            None,
        )
        .await;
        let messages = page["messages"].as_array().unwrap();
        texts.extend(
            messages
                .iter()
                .rev()
                .map(|m| m["content"].as_str().unwrap().to_owned()),
        );
        if page["has_more"] == false {
            return texts;
        }
        assert_eq!(messages.len(), limit);
        before = format!(
            "&before={}|{}",
            messages[0]["created_at"].as_str().unwrap(),
            messages[0]["id"].as_str().unwrap()
        );
    }
}

fn in_server(server: &str, q: &str) -> String {
    format!("/api/servers/{server}/messages/search?q={q}")
}

const IN_DMS: &str = "/api/dms/messages/search?q=kuchen";

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_server_search_finds_every_channel_the_member_reads(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let (team, text) = server(&mut ada, &mut bob).await;
    let second = channel(&mut ada, &team, json!({"name": "zwei", "kind": "text"})).await;
    let voice = channel(&mut ada, &team, json!({"name": "Sofa", "kind": "voice"})).await;
    let hidden = channel(
        &mut ada,
        &team,
        json!({"name": "leitung", "kind": "text", "limited": true, "role_ids": []}),
    )
    .await;
    let (elsewhere, other) = server(&mut ada, &mut bob).await;
    for (channel, content) in [
        (&text, "Kuchen eins"),
        (&second, "Kuchen zwei"),
        (&text, "nur Kekse"),
        (&voice, "Kuchen drei"),
        (&hidden, "Kuchen geheim"),
        (&other, "Kuchen anderswo"),
        (&second, "Kuchen vier"),
    ] {
        post(&mut ada, channel, content).await;
    }

    let path = in_server(&team, "kuchen");
    let bobs = ["Kuchen vier", "Kuchen drei", "Kuchen zwei", "Kuchen eins"];
    for limit in [1, 3, 25] {
        assert_eq!(found_by(&mut bob, &path, limit).await, bobs);
    }
    let adas = found_by(&mut ada, &path, 25).await;
    assert_eq!(adas.len(), 5);
    assert!(adas.contains(&"Kuchen geheim".to_owned()));
    let page = ok(&mut bob, Method::GET, &format!("{path}&limit=1"), None).await;
    assert_eq!(page["messages"][0]["channel_id"], second);
    let newest = page["messages"][0]["id"].as_str().unwrap();
    let older = ok(
        &mut bob,
        Method::GET,
        &format!("{path}&limit=1&before={newest}"),
        None,
    )
    .await;
    assert_eq!(older["messages"][0]["content"], "Kuchen drei");

    for q in ["", "%20", "a%00b"] {
        for path in [
            in_server(&team, q),
            format!("/api/dms/messages/search?q={q}"),
        ] {
            let res = bob.send(Method::GET, &path, None).await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
        }
    }

    let kick = format!("/api/servers/{team}/kick");
    let whom = json!({"user_id": bob.user_id()});
    ok(&mut ada, Method::POST, &kick, Some(whom)).await;
    let mut stranger = register(&state, "cara").await;
    for client in [&mut bob, &mut stranger] {
        let res = client.send(Method::GET, &path, None).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    let still = in_server(&elsewhere, "kuchen");
    assert_eq!(found_by(&mut bob, &still, 25).await, ["Kuchen anderswo"]);
}

/// GEL-329: the search starts where the member's history does.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn without_read_history_the_search_starts_at_the_join(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let mut cara = register(&state, "cara").await;
    let (team, text) = server(&mut ada, &mut bob).await;
    ok(
        &mut ada,
        Method::PATCH,
        &format!("/api/servers/{team}"),
        Some(json!({"member_permissions": ["view_channels"]})),
    )
    .await;
    post(&mut ada, &text, "Kuchen vorher").await;
    join(&mut ada, &mut cara, &team).await;
    post(&mut ada, &text, "Kuchen danach").await;

    let path = in_server(&team, "kuchen");
    for limit in [1, 25] {
        assert_eq!(
            found_by(&mut cara, &path, limit).await,
            ["Kuchen danach"],
            "pages of {limit}"
        );
        assert_eq!(found_by(&mut bob, &path, limit).await.len(), 2);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_dm_search_covers_the_callers_dms_alone(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let mut cara = register(&state, "cara").await;
    let mut dora = register(&state, "dora").await;
    for other in [&bob, &cara] {
        ada.befriend(other.user_id()).await;
    }
    bob.befriend(cara.user_id()).await;
    let with_bob = dm(&mut ada, &bob).await;
    let with_cara = dm(&mut ada, &cara).await;
    let without_ada = dm(&mut bob, &cara).await;
    let (team, text) = server(&mut ada, &mut bob).await;
    join(&mut ada, &mut dora, &team).await;
    let request = dm(&mut dora, &ada).await;
    post(&mut bob, &with_bob, "Kuchen von Bob").await;
    post(&mut cara, &with_cara, "Kuchen von Cara").await;
    post(&mut bob, &without_ada, "Kuchen unter uns").await;
    post(&mut ada, &text, "Kuchen im Kanal").await;
    post(&mut dora, &request, "Kuchen als Anfrage").await;

    for limit in [1, 25] {
        assert_eq!(
            found_by(&mut ada, IN_DMS, limit).await,
            ["Kuchen von Cara", "Kuchen von Bob"]
        );
    }
    assert_eq!(
        found_by(&mut dora, IN_DMS, 25).await,
        ["Kuchen als Anfrage"]
    );
    let accept = format!("/api/dms/{request}/accept");
    ok(&mut ada, Method::POST, &accept, None).await;
    assert_eq!(found_by(&mut ada, IN_DMS, 25).await.len(), 3);
}

/// What the one blocked writes and edits from then on is theirs alone
/// (#619, GEL-21): so are the hits.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn sender_only_messages_and_edits_are_found_by_their_author_alone(pool: PgPool) {
    let state = common::state(pool);
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    ada.befriend(bob.user_id()).await;
    let both = dm(&mut ada, &bob).await;
    let seen = post(&mut bob, &both, "Kuchen gesehen").await;
    let block = format!("/api/users/me/blocks/{}", bob.user_id());
    ok(&mut ada, Method::PUT, &block, None).await;
    post(&mut bob, &both, "Kuchen ungesehen").await;
    let edit = json!({"content": "Kuchen und Torte"});
    let message = format!("/api/messages/{seen}");
    ok(&mut bob, Method::PATCH, &message, Some(edit)).await;

    let torte = "/api/dms/messages/search?q=torte";
    let gesehen = "/api/dms/messages/search?q=gesehen";
    for limit in [1, 25] {
        assert_eq!(
            found_by(&mut bob, IN_DMS, limit).await,
            ["Kuchen ungesehen", "Kuchen und Torte"]
        );
        assert_eq!(
            found_by(&mut ada, IN_DMS, limit).await,
            ["Kuchen gesehen"],
            "Ada keeps what she saw"
        );
    }
    assert_eq!(found_by(&mut bob, torte, 25).await, ["Kuchen und Torte"]);
    assert!(found_by(&mut ada, torte, 25).await.is_empty());
    assert_eq!(found_by(&mut ada, gesehen, 25).await, ["Kuchen gesehen"]);
    assert!(found_by(&mut bob, gesehen, 25).await.is_empty());
}

/// The newest messages are looked through first. Hits further back, and
/// pages that begin among the newest and end behind them, come as well.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn hits_behind_thousands_of_newer_messages_are_found(pool: PgPool) {
    let state = common::state(pool.clone());
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let (team, text) = server(&mut ada, &mut bob).await;
    let second = channel(&mut ada, &team, json!({"name": "zwei", "kind": "text"})).await;
    post(&mut ada, &text, "Kuchen alt").await;
    post(&mut ada, &second, "Kuchen auch alt").await;
    sqlx::query(
        "INSERT INTO messages (channel_id, author_id, content)
         SELECT $1, $2, 'Kekse ' || n FROM generate_series(1, 6000) n",
    )
    .bind(text.parse::<Uuid>().unwrap())
    .bind(ada.user_id().parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    post(&mut ada, &second, "Kuchen neu").await;
    post(&mut ada, &text, "Kuchen ganz neu").await;

    let all = [
        "Kuchen ganz neu",
        "Kuchen neu",
        "Kuchen auch alt",
        "Kuchen alt",
    ];
    for limit in [1, 3, 25] {
        assert_eq!(
            found_by(&mut bob, &in_server(&team, "kuchen"), limit).await,
            all
        );
    }
}

/// Ada and Bob share a server and a DM. The three searches that reach the
/// server's first channel or the DM, without a query.
struct Team {
    pool: PgPool,
    ada: Client,
    bob: Client,
    text: String,
    second: String,
    dm: String,
    everywhere: [String; 3],
}

async fn team(pool: PgPool) -> Team {
    let state = common::state(pool.clone());
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let (team, text) = server(&mut ada, &mut bob).await;
    let second = channel(&mut ada, &team, json!({"name": "zwei", "kind": "text"})).await;
    ada.befriend(bob.user_id()).await;
    let dm = dm(&mut ada, &bob).await;
    let everywhere = [
        format!("/api/channels/{text}/messages/search?"),
        format!("/api/servers/{team}/messages/search?"),
        "/api/dms/messages/search?".to_owned(),
    ];
    Team {
        pool,
        ada,
        bob,
        text,
        second,
        dm,
        everywhere,
    }
}

impl Team {
    /// Ada sends `content` to the server's first channel and to the DM.
    async fn both(&mut self, content: &str) {
        for channel in [self.text.clone(), self.dm.clone()] {
            post(&mut self.ada, &channel, content).await;
        }
    }

    async fn attach(&self, message: &str, content_type: &str) {
        sqlx::query(
            "INSERT INTO attachments (message_id, channel_id, uploader_id, object_key, filename, content_type, size_bytes)
             SELECT id, channel_id, author_id, gen_random_uuid(), 'datei', $2, 1 FROM messages WHERE id = $1",
        )
        .bind(message.parse::<Uuid>().unwrap())
        .bind(content_type)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn sent_at(&self, message: &str, at: &str) {
        sqlx::query("UPDATE messages SET created_at = $2::timestamptz WHERE id = $1")
            .bind(message.parse::<Uuid>().unwrap())
            .bind(at)
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

fn contents(page: &Value) -> Vec<&str> {
    let messages = page["messages"].as_array().unwrap();
    messages
        .iter()
        .map(|m| m["content"].as_str().unwrap())
        .collect()
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn words_match_their_german_and_english_forms_and_quotes_do_not(pool: PgPool) {
    let mut team = team(pool).await;
    let snacks = "Die Snacks stehen bereit";
    let games = "Alte Spiele und Häuser";
    let played = "She played two games in the cities";
    for content in [snacks, games, played] {
        team.both(content).await;
    }
    for (q, found, matched) in [
        ("Snack", vec![snacks], vec!["snacks"]),
        ("spiel", vec![games], vec!["spiele"]),
        ("Haus", vec![games], vec!["häuser"]),
        ("game", vec![played], vec!["games"]),
        ("playing", vec![played], vec!["played"]),
        ("city", vec![played], vec!["cities"]),
        // The last word typed finds what it begins, the others do not.
        ("ber", vec![snacks], vec!["bereit"]),
        ("ber snacks", vec![], vec![]),
        ("alte spi", vec![games], vec!["alte", "spiele"]),
        // Quotes: these words in this order, as they are written.
        ("\"snacks stehen\"", vec![snacks], vec!["snacks", "stehen"]),
        ("\"stehen snacks\"", vec![], vec![]),
        ("\"snack\"", vec![], vec![]),
        ("\"spiel\"", vec![], vec![]),
        ("\"bereit die\"", vec![], vec![]),
        (
            "snack or game",
            vec![snacks, played],
            vec!["games", "snacks"],
        ),
        // What is left out is so in all its forms.
        ("die -snack", vec![], vec![]),
        ("spiel -\"spiel\"", vec![games], vec!["spiele"]),
        ("!?", vec![], vec![]),
    ] {
        let q = q.replace(' ', "%20").replace('"', "%22");
        for place in team.everywhere.clone() {
            let page = ok(&mut team.bob, Method::GET, &format!("{place}q={q}"), None).await;
            assert_eq!(contents(&page), found, "{place}{q}");
            let mut words: Vec<&str> = page["matched"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w.as_str().unwrap())
                .collect();
            words.sort_unstable();
            assert_eq!(words, matched, "{place}{q}");
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn filters_narrow_a_search_alone_and_together(pool: PgPool) {
    let mut team = team(pool).await;
    let (ada, bob) = (team.ada.user_id().to_owned(), team.bob.user_id().to_owned());
    for channel in [team.text.clone(), team.dm.clone()] {
        let picture = post(&mut team.ada, &channel, "Kuchen im Bild").await;
        team.attach(&picture, "image/png").await;
        team.sent_at(&picture, "2026-03-01T10:00:00Z").await;
        let film = post(&mut team.bob, &channel, "Kuchen im Film").await;
        team.attach(&film, "video/mp4").await;
        team.sent_at(&film, "2026-03-02T10:00:00Z").await;
        let link = post(&mut team.bob, &channel, "Rezept: HTTPS://example.test/k").await;
        team.sent_at(&link, "2026-03-03T10:00:00Z").await;
        let paper = post(
            &mut team.bob,
            &channel,
            &format!("Liste für <@{ada}> http://"),
        )
        .await;
        team.attach(&paper, "application/pdf").await;
        team.sent_at(&paper, "2026-03-04T10:00:00Z").await;
    }
    let (picture, film, link, paper) = (
        "Kuchen im Bild",
        "Kuchen im Film",
        "Rezept: HTTPS://example.test/k",
        &*format!("Liste für <@{ada}> http://"),
    );
    let day = |n: u8| format!("2026-03-0{n}T10:00:00%2B00:00");
    for (filter, found) in [
        (format!("author={ada}"), vec![picture]),
        (format!("author={bob}"), vec![film, link, paper]),
        (format!("author={}", Uuid::nil()), vec![]),
        (format!("mentions={ada}"), vec![paper]),
        (format!("mentions={bob}"), vec![]),
        ("has=file".into(), vec![picture, film, paper]),
        ("has=image".into(), vec![picture]),
        ("has=video".into(), vec![film]),
        ("has=link".into(), vec![link]),
        ("has=image,link".into(), vec![]),
        ("has=file,video".into(), vec![film]),
        (format!("since={}", day(3)), vec![link, paper]),
        (format!("until={}", day(3)), vec![picture, film]),
        (
            format!("since={}&until={}", day(2), day(4)),
            vec![film, link],
        ),
        ("q=kuchen&has=file".into(), vec![picture, film]),
        (format!("q=kuchen&author={bob}&has=video"), vec![film]),
        (format!("q=kuchen&author={ada}&since={}", day(2)), vec![]),
        ("q=&has=image&author=".into(), vec![picture]),
    ] {
        for place in team.everywhere.clone() {
            let path = format!("{place}{filter}");
            let page = ok(&mut team.ada, Method::GET, &path, None).await;
            assert_eq!(contents(&page), found, "{path}");
            assert_eq!(page["total"], found.len(), "{path}");
        }
    }

    for (filter, field, code) in [
        ("", "q", "required"),
        ("has=", "q", "required"),
        ("author=bob", "author", "invalid"),
        ("mentions=1", "mentions", "invalid"),
        ("has=sound", "has", "invalid"),
        ("since=yesterday", "since", "invalid"),
        ("until=2026-03-01", "until", "invalid"),
        ("q=a&sort=best", "sort", "invalid"),
        ("q=a&after=2026-03-01T10:00:00Z", "after", "invalid"),
        (
            "q=a&sort=oldest&before=2026-03-01T10:00:00Z",
            "before",
            "invalid",
        ),
    ] {
        for place in team.everywhere.clone() {
            let path = format!("{place}{filter}");
            let res = team.ada.send(Method::GET, &path, None).await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(res.body["fields"], json!({ field: code }), "{path}");
        }
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn both_orders_page_through_every_hit_and_count_up_to_a_thousand(pool: PgPool) {
    let mut team = team(pool).await;
    for n in 1..=3 {
        let channel = if n % 2 == 0 { &team.second } else { &team.text };
        post(&mut team.ada, &channel.clone(), &format!("Kuchen {n}")).await;
    }
    let server = team.everywhere[1].clone();
    let oldest = format!("{server}q=kuchen&sort=oldest&limit=2");
    let page = ok(&mut team.bob, Method::GET, &oldest, None).await;
    assert_eq!(contents(&page), ["Kuchen 1", "Kuchen 2"]);
    assert_eq!(
        (&page["has_more"], &page["total"]),
        (&json!(true), &json!(3))
    );
    let last = &page["messages"][1];
    let after = format!(
        "{oldest}&after={}|{}",
        last["created_at"].as_str().unwrap(),
        last["id"].as_str().unwrap()
    );
    let page = ok(&mut team.bob, Method::GET, &after, None).await;
    assert_eq!(contents(&page), ["Kuchen 3"]);
    assert_eq!(page["has_more"], false);
    assert!(page.get("total").is_none(), "the first page counts");

    // Hits past the count, with thousands of other messages on both sides.
    let fill = |word: &'static str, many: i32| {
        sqlx::query(
            "INSERT INTO messages (channel_id, author_id, content)
             SELECT $1, $2, $3 || ' ' || n FROM generate_series(1, $4) n",
        )
        .bind(team.text.parse::<Uuid>().unwrap())
        .bind(team.ada.user_id().parse::<Uuid>().unwrap())
        .bind(word)
        .bind(many)
        .execute(&team.pool)
    };
    fill("Kekse", 5001).await.unwrap();
    fill("Torte", 1000).await.unwrap();
    let torte = format!("{server}q=torte&limit=2");
    let page = ok(&mut team.bob, Method::GET, &torte, None).await;
    assert_eq!(page["total"], 1000);
    fill("Torte", 1).await.unwrap();
    fill("Kekse", 5001).await.unwrap();
    for (sort, hits) in [
        ("newest", ["Torte 1000", "Torte 1"]),
        ("oldest", ["Torte 1", "Torte 2"]),
    ] {
        let path = format!("{torte}&sort={sort}");
        let page = ok(&mut team.bob, Method::GET, &path, None).await;
        assert_eq!(contents(&page), hits, "{sort}");
        assert_eq!(
            (&page["has_more"], &page["total"]),
            (&json!(true), &json!(1001))
        );
    }
}

/// The text a search reads is the one its reader sees (GEL-21), and so is a
/// mention (GEL-43).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn filters_keep_to_what_the_reader_sees(pool: PgPool) {
    let mut team = team(pool).await;
    let (ada, bob) = (team.ada.user_id().to_owned(), team.bob.user_id().to_owned());
    let dm = team.dm.clone();
    let seen = post(&mut team.bob, &dm, "Rezept").await;
    let block = format!("/api/users/me/blocks/{bob}");
    ok(&mut team.ada, Method::PUT, &block, None).await;
    let edit = json!({"content": "Rezept https://example.test/k"});
    let message = format!("/api/messages/{seen}");
    ok(&mut team.bob, Method::PATCH, &message, Some(edit)).await;
    let links = format!("{}has=link", team.everywhere[2]);
    let bobs = ok(&mut team.bob, Method::GET, &links, None).await;
    assert_eq!(contents(&bobs), ["Rezept https://example.test/k"]);
    let adas = ok(&mut team.ada, Method::GET, &links, None).await;
    assert!(contents(&adas).is_empty());

    let text = team.text.clone();
    let hidden = post(&mut team.ada, &text, &format!("Hallo <@{bob}>")).await;
    sqlx::query("UPDATE messages SET hidden_mentions = mentions WHERE id = $1")
        .bind(hidden.parse::<Uuid>().unwrap())
        .execute(&team.pool)
        .await
        .unwrap();
    let mentions = format!("{}mentions={bob}", team.everywhere[1]);
    let bobs = ok(&mut team.bob, Method::GET, &mentions, None).await;
    assert_eq!(bobs["total"], 1);
    let adas = ok(&mut team.ada, Method::GET, &mentions, None).await;
    assert_eq!(adas["total"], 0, "{ada} sees no mention of Bob");
}
