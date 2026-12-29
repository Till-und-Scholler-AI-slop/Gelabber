//! Spoiler and 18+ channels and 18+ servers (GEL-264): who marks them, whom
//! the notice asks, and what a confirmation changes. The directory's side is
//! in `directory.rs`, the pushes' in `push.rs`.

use crate::common;

use axum::http::{Method, StatusCode};
use gelabber_api::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::Client;
use common::ws::{self, Ws, until};

async fn register(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let email = format!("{name}@example.test");
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada's server with Bob as a member, and its first text channel.
struct Team {
    state: AppState,
    addr: std::net::SocketAddr,
    ada: Client,
    bob: Client,
    server: String,
    channel: String,
}

async fn team(pool: PgPool) -> Team {
    let (addr, state) = common::serve_ws(pool).await;
    let mut ada = register(&state, "ada").await;
    let mut bob = register(&state, "bob").await;
    let created = ok(
        &mut ada,
        Method::POST,
        "/api/servers",
        json!({"name": "Team"}),
    )
    .await;
    let server = created["id"].as_str().unwrap().to_owned();
    let invites = format!("/api/servers/{server}/invites");
    let invite = ok(&mut ada, Method::POST, &invites, json!({})).await;
    let join = format!("/api/invites/{}/join", invite["code"].as_str().unwrap());
    ok(&mut bob, Method::POST, &join, Value::Null).await;
    let channel = created["channels"][0]["id"].as_str().unwrap().to_owned();
    Team {
        state,
        addr,
        ada,
        bob,
        server,
        channel,
    }
}

async fn send(client: &mut Client, method: Method, path: &str, body: Value) -> common::Response {
    client
        .send(method, path, (!body.is_null()).then_some(body))
        .await
}

async fn ok(client: &mut Client, method: Method, path: &str, body: Value) -> Value {
    let res = send(client, method, path, body).await;
    assert!(
        res.status.is_success(),
        "{path}: {} {}",
        res.status,
        res.body
    );
    res.body
}

async fn detail(client: &mut Client, server: &str) -> Value {
    ok(
        client,
        Method::GET,
        &format!("/api/servers/{server}"),
        Value::Null,
    )
    .await
}

/// Whether the person's previews leave out what is written in the channel.
async fn hidden(client: &mut Client, channel: &str) -> bool {
    let rows = ok(client, Method::GET, "/api/messages/unread", Value::Null).await;
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["channel_id"] == channel)
        .unwrap();
    row["content_hidden"].as_bool().unwrap()
}

async fn confirm_channel(client: &mut Client, channel: &str, warning: Value) -> common::Response {
    let path = format!("/api/channels/{channel}/acknowledge");
    send(
        client,
        Method::POST,
        &path,
        json!({ "content_warning": warning }),
    )
    .await
}

async fn watching(team: &Team, client: &Client) -> Ws {
    let mut socket = ws::connect(team.addr, client).await;
    ws::send(&mut socket, json!({ "op": "s", "s": team.server })).await;
    until(&mut socket, |f| f["op"] == "ok").await;
    socket
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_marked_channel_asks_each_person_once(pool: PgPool) {
    let mut team = team(pool).await;
    let mut bob_ws = watching(&team, &team.bob).await;
    let mut ada_ws = watching(&team, &team.ada).await;
    let Team {
        ada,
        bob,
        server,
        channel,
        state,
        ..
    } = &mut team;
    let path = format!("/api/channels/{channel}");
    let mark = |warning: &str| json!({ "content_warning": warning });
    let of = |seen: &Value| {
        let channels = seen["channels"].as_array().unwrap();
        let found = channels.iter().find(|c| c["id"] == channel.as_str());
        found.unwrap()["content_warning"].clone()
    };

    let seen = detail(bob, server).await;
    assert_eq!(
        (of(&seen), &seen["channel_notices"]),
        (Value::Null, &json!([]))
    );
    assert!(!hidden(bob, channel).await);

    let res = send(bob, Method::PATCH, &path, mark("spoiler")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    let res = send(ada, Method::PATCH, &path, mark("gore")).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["content_warning"], "invalid");

    // Marked, it asks everybody, whoever marked it included.
    let marked = ok(ada, Method::PATCH, &path, mark("spoiler")).await;
    assert_eq!(marked["content_warning"], "spoiler");
    until(&mut bob_ws, |f| f["d"]["k"] == "a").await;
    for person in [&mut *ada, &mut *bob] {
        let seen = detail(person, server).await;
        assert_eq!(of(&seen), "spoiler");
        assert_eq!(seen["channel_notices"], json!([channel]));
        assert!(hidden(person, channel).await);
    }

    let res = confirm_channel(bob, channel, json!("spoiler")).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    let told = until(&mut bob_ws, |f| f["op"] == "ca").await;
    assert_eq!(told, json!({ "op": "ca", "s": server, "c": channel }));
    assert_eq!(detail(bob, server).await["channel_notices"], json!([]));
    assert!(!hidden(bob, channel).await);
    // Only for Bob, and only Bob's devices hear of it.
    assert_eq!(
        detail(ada, server).await["channel_notices"],
        json!([channel])
    );
    let heard = ws::server_deltas(state, &mut ada_ws, server.parse().unwrap()).await;
    assert_eq!(heard, [json!({ "k": "a" })]);

    // "18+" is another notice; a click on the old one does not confirm it.
    ok(ada, Method::PATCH, &path, mark("adult")).await;
    assert_eq!(
        detail(bob, server).await["channel_notices"],
        json!([channel])
    );
    let res = confirm_channel(bob, channel, json!("spoiler")).await;
    assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{}", res.body);
    assert_eq!(res.body["fields"]["content_warning"], "outdated");
    assert!(hidden(bob, channel).await);
    for _ in 0..2 {
        let res = confirm_channel(bob, channel, json!("adult")).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
    }
    // Who confirmed "18+" is asked neither for less nor again.
    for warning in ["spoiler", "", "adult"] {
        ok(ada, Method::PATCH, &path, mark(warning)).await;
        let seen = detail(bob, server).await;
        assert_eq!(seen["channel_notices"], json!([]), "{warning:?}");
    }

    // A change without the field, as an older client sends, keeps the mark.
    let renamed = ok(ada, Method::PATCH, &path, json!({ "name": "kino" })).await;
    assert_eq!(renamed["content_warning"], "adult");
    let log = crate::server_audit::entries(ada, server, "channel").await;
    let changes = json!({ "content_warning": { "old": null, "new": "spoiler" } });
    assert_eq!(log.last().unwrap()["changes"], changes, "{log:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_is_made_with_its_warning(pool: PgPool) {
    let mut team = team(pool).await;
    let channels = format!("/api/servers/{}/channels", team.server);
    let detail = detail(&mut team.ada, &team.server).await;
    for (kind, category) in [
        ("text", Value::Null),
        ("voice", detail["categories"][0]["id"].clone()),
    ] {
        let mut body = json!({ "name": "nacht", "kind": kind, "content_warning": "adult" });
        if !category.is_null() {
            body["category_id"] = category;
        }
        let made = ok(&mut team.ada, Method::POST, &channels, body).await;
        assert_eq!(made["content_warning"], "adult", "{made}");
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channel_one_cannot_see_is_not_confirmed(pool: PgPool) {
    let mut team = team(pool).await;
    let path = format!("/api/channels/{}", team.channel);
    let closed = json!({ "content_warning": "adult", "limited": true });
    ok(&mut team.ada, Method::PATCH, &path, closed).await;
    let res = confirm_channel(&mut team.bob, &team.channel, json!("adult")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    let seen = detail(&mut team.bob, &team.server).await;
    assert_eq!(
        seen["channel_notices"],
        json!([]),
        "names no hidden channel"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_adult_server_asks_each_person_once(pool: PgPool) {
    let mut team = team(pool).await;
    let mut bob_ws = watching(&team, &team.bob).await;
    let Team {
        ada,
        bob,
        server,
        channel,
        ..
    } = &mut team;
    let path = format!("/api/servers/{server}");
    let confirm = format!("{path}/acknowledge");
    let adult = |on: bool| json!({ "adult": on });

    let res = send(bob, Method::PATCH, &path, adult(true)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
    // Nothing to confirm yet, so nothing is kept for later.
    ok(bob, Method::POST, &confirm, Value::Null).await;

    let marked = ok(ada, Method::PATCH, &path, adult(true)).await;
    assert_eq!(marked["adult"], true);
    until(&mut bob_ws, |f| f["d"]["k"] == "a").await;
    for person in [&mut *ada, &mut *bob] {
        let listed = ok(person, Method::GET, "/api/servers", Value::Null).await;
        for seen in [&listed[0], &detail(person, server).await] {
            assert_eq!(seen["adult"], true, "{seen}");
            assert_eq!(seen["adult_notice"], true, "{seen}");
        }
        assert!(hidden(person, channel).await, "every channel of it");
    }

    ok(bob, Method::POST, &confirm, Value::Null).await;
    let told = until(&mut bob_ws, |f| f["op"] == "ca").await;
    assert_eq!(told, json!({ "op": "ca", "s": server }));
    assert_eq!(detail(bob, server).await["adult_notice"], false);
    assert_eq!(detail(ada, server).await["adult_notice"], true);
    assert!(!hidden(bob, channel).await);
    // Its marked channels still ask on their own.
    let channel_path = format!("/api/channels/{channel}");
    let warning = json!({ "content_warning": "adult" });
    ok(ada, Method::PATCH, &channel_path, warning).await;
    assert!(hidden(bob, channel).await);

    ok(ada, Method::PATCH, &path, adult(false)).await;
    assert_eq!(detail(ada, server).await["adult_notice"], false);
    ok(ada, Method::PATCH, &path, adult(true)).await;
    assert_eq!(detail(bob, server).await["adult_notice"], false, "once");
    let log = crate::server_audit::entries(ada, server, "server").await;
    let changes = json!({ "adult": { "old": false, "new": true } });
    assert_eq!(log.last().unwrap()["changes"], changes, "{log:?}");
}
