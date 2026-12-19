//! Message search across a server and across all DMs (GEL-137). The search
//! in one conversation is in `chat_workflows.rs`, `blocks.rs` and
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

#[sqlx::test]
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
    // Ada owns the server and reads the limited channel too.
    let adas = found_by(&mut ada, &path, 25).await;
    assert_eq!(adas.len(), 5);
    assert!(adas.contains(&"Kuchen geheim".to_owned()));
    // A hit names its channel.
    let page = ok(&mut bob, Method::GET, &format!("{path}&limit=1"), None).await;
    assert_eq!(page["messages"][0]["channel_id"], second);
    // So does the bare id of a hit as the cursor, whatever its channel.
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

    // Once removed, Bob finds nothing there, and nobody else does.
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
#[sqlx::test]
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

#[sqlx::test]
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
    // Dora is no friend: what she writes first is a request.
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
#[sqlx::test]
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
#[sqlx::test]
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
