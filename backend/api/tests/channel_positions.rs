//! The order of a server's channels and categories (GEL-174): one move at a
//! time by whoever manages channels, the same for every member.

use crate::common;
use crate::roles::{create_role, set_roles};
use crate::server_audit::{entries, join};
use crate::upgrade::up_to;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use common::Client;
use common::ws;

/// A server whose channels and categories have one-letter names.
struct Team {
    ada: Client,
    bob: Client,
    sid: String,
}

async fn user(state: &gelabber_api::AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let email = format!("{name}@example.test");
    let res = client.register(&email, "test-pass-123", name).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}

/// Ada's server with Bob in it: the text channels a, b and c in the category
/// X, d in Y, the text channels t and u and the voice channels v and w in
/// none.
async fn team(state: &gelabber_api::AppState) -> Team {
    let mut ada = user(state, "ada").await;
    let mut bob = user(state, "bob").await;
    let body = json!({ "name": "Team" });
    let res = ada.send(Method::POST, "/api/servers", Some(body)).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let sid = res.body["id"].as_str().unwrap().to_owned();
    join(&mut ada, &mut bob, &sid).await;
    for list in ["channels", "categories"] {
        for row in res.body[list].as_array().unwrap() {
            let path = format!("/api/{list}/{}", row["id"].as_str().unwrap());
            let res = ada.send(Method::DELETE, &path, None).await;
            assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
        }
    }
    let mut team = Team { ada, bob, sid };
    for name in ["X", "Y"] {
        team.create("categories", json!({ "name": name })).await;
    }
    for (name, kind, category) in [
        ("t", "text", None),
        ("a", "text", Some("X")),
        ("v", "voice", None),
        ("b", "text", Some("X")),
        ("d", "text", Some("Y")),
        ("u", "text", None),
        ("c", "text", Some("X")),
        ("w", "voice", None),
    ] {
        let category_id = match category {
            Some(name) => Some(team.id(name).await),
            None => None,
        };
        let body = json!({ "name": name, "kind": kind, "category_id": category_id });
        team.create("channels", body).await;
    }
    assert_eq!(team.order().await, "t v u w | X a b c | Y d");
    team
}

/// The channels without a category, then each category with its channels.
async fn order_for(client: &mut Client, sid: &str) -> String {
    let path = format!("/api/servers/{sid}");
    let detail = client.send(Method::GET, &path, None).await.body;
    let channels = detail["channels"].as_array().unwrap();
    let inside = |category: &Value| {
        channels
            .iter()
            .filter(|channel| channel["category_id"] == *category)
            .map(|channel| channel["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut lists = vec![inside(&Value::Null).join(" ")];
    for category in detail["categories"].as_array().unwrap() {
        let mut names = vec![category["name"].as_str().unwrap().to_owned()];
        names.extend(inside(&category["id"]));
        lists.push(names.join(" "));
    }
    lists.join(" | ")
}

impl Team {
    async fn create(&mut self, list: &str, body: Value) -> String {
        let path = format!("/api/servers/{}/{list}", self.sid);
        let res = self.ada.send(Method::POST, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        res.body["id"].as_str().unwrap().to_owned()
    }

    async fn order(&mut self) -> String {
        order_for(&mut self.ada, &self.sid).await
    }

    /// The id of the channel or category `name`, as Ada sees them.
    async fn id(&mut self, name: &str) -> String {
        let path = format!("/api/servers/{}", self.sid);
        let detail = self.ada.send(Method::GET, &path, None).await.body;
        ["channels", "categories"]
            .iter()
            .flat_map(|list| detail[list].as_array().unwrap())
            .find(|row| row["name"] == name)
            .and_then(|row| row["id"].as_str())
            .unwrap_or_else(|| panic!("no {name} in {detail}"))
            .to_owned()
    }

    async fn id_or_null(&mut self, name: &str) -> Value {
        match name {
            "" => Value::Null,
            name => json!(self.id(name).await),
        }
    }

    /// The request that puts the channel into `category` after `after`; `""`
    /// is no category, and first.
    async fn channel_move(&mut self, name: &str, category: &str, after: &str) -> (String, Value) {
        let body = json!({
            "category_id": self.id_or_null(category).await,
            "after": self.id_or_null(after).await,
        });
        (
            format!("/api/channels/{}/position", self.id(name).await),
            body,
        )
    }

    async fn category_move(&mut self, name: &str, after: &str) -> (String, Value) {
        let body = json!({ "after": self.id_or_null(after).await });
        (
            format!("/api/categories/{}/position", self.id(name).await),
            body,
        )
    }

    async fn moved(&mut self, (path, body): (String, Value)) -> String {
        let res = self.ada.send(Method::PUT, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.body);
        self.order().await
    }

    /// Hides the channel or category from everyone but the owner.
    async fn hide(&mut self, list: &str, name: &str) {
        let path = format!("/api/{list}/{}", self.id(name).await);
        let body = json!({ "limited": true, "role_ids": [] });
        let res = self.ada.send(Method::PATCH, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }

    /// Lets Bob manage channels.
    async fn promote_bob(&mut self) {
        let sid = self.sid.parse().unwrap();
        let body =
            json!({ "name": "Leitung", "color": "blue", "permissions": ["manage_channels"] });
        let role = create_role(&mut self.ada, sid, body).await;
        assert_eq!(role.status, StatusCode::CREATED, "{}", role.body);
        let bob = self.bob.user_id().parse().unwrap();
        let res = set_roles(&mut self.ada, sid, bob, json!([role.body["id"]])).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_move_puts_a_channel_anywhere_in_the_list(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    for (name, category, after, order) in [
        ("c", "X", "", "t v u w | X c a b | Y d"),
        ("c", "X", "a", "t v u w | X a c b | Y d"),
        ("a", "X", "b", "t v u w | X c b a | Y d"),
        ("c", "Y", "", "t v u w | X b a | Y c d"),
        ("a", "Y", "d", "t v u w | X b | Y c d a"),
        ("b", "Y", "c", "t v u w | X | Y c b d a"),
        // Into an empty category, and a voice channel among text channels.
        ("d", "X", "", "t v u w | X d | Y c b a"),
        ("w", "X", "d", "t v u | X d w | Y c b a"),
        // Out of every category, beside its own kind.
        ("d", "", "t", "t d v u | X w | Y c b a"),
        ("w", "", "", "t d w v u | X | Y c b a"),
        ("u", "", "", "u t d w v | X | Y c b a"),
    ] {
        let to = team.channel_move(name, category, after).await;
        assert_eq!(
            team.moved(to).await,
            order,
            "{name} to {category} after {after}"
        );
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_move_takes_a_category_with_its_channels(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    team.create("categories", json!({ "name": "Z" })).await;
    for (name, after, order) in [
        ("Z", "", "t v u w | Z | X a b c | Y d"),
        ("Z", "X", "t v u w | X a b c | Z | Y d"),
        ("X", "Y", "t v u w | Z | Y d | X a b c"),
    ] {
        let to = team.category_move(name, after).await;
        assert_eq!(team.moved(to).await, order, "{name} after {after}");
    }
}

/// Also after moves, and for a channel whose category is changed in its
/// dialog.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_new_channel_or_category_goes_last(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    let to = team.channel_move("c", "X", "").await;
    team.moved(to).await;
    let to = team.category_move("Y", "").await;
    team.moved(to).await;
    let category_id = team.id("X").await;
    team.create(
        "channels",
        json!({ "name": "n", "category_id": category_id }),
    )
    .await;
    team.create("channels", json!({ "name": "o" })).await;
    team.create("categories", json!({ "name": "Z" })).await;
    assert_eq!(team.order().await, "t v u w o | Y d | X c a b n | Z");

    let path = format!("/api/channels/{}", team.id("t").await);
    let body = json!({ "category_id": category_id });
    let res = team.ada.send(Method::PATCH, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(team.order().await, "v u w o | Y d | X c a b n t | Z");
    // The dialog sends the category it already has: no move.
    let path = format!("/api/channels/{}", team.id("a").await);
    let body = json!({ "category_id": category_id });
    let res = team.ada.send(Method::PATCH, &path, Some(body)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(team.order().await, "v u w o | Y d | X c a b n t | Z");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn members_see_a_move_at_once(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut team = team(&state).await;
    let sid = team.sid.parse().unwrap();
    let mut socket = ws::connect(addr, &team.bob).await;
    ws::send(&mut socket, json!({ "op": "s", "s": team.sid })).await;
    ws::until(&mut socket, |frame| frame["op"] == "ok").await;

    let to_channel = team.channel_move("c", "Y", "").await;
    let to_category = team.category_move("Y", "").await;
    for (to, order) in [
        (to_channel, "t v u w | X a b | Y c d"),
        (to_category, "t v u w | Y c d | X a b"),
    ] {
        team.moved(to.clone()).await;
        assert_eq!(
            ws::server_deltas(&state, &mut socket, sid).await,
            [json!({ "k": "a" })]
        );
        let seen = order_for(&mut team.bob, &team.sid).await;
        assert_eq!(seen, order);
        // It is there already: nobody hears of it.
        team.moved(to).await;
        assert_eq!(
            ws::server_deltas(&state, &mut socket, sid).await,
            Vec::<Value>::new()
        );
    }
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn only_who_manages_channels_moves_them(pool: PgPool) {
    let state = common::state(pool);
    let mut team = team(&state).await;
    let mut cem = user(&state, "cem").await;
    let channel = team.channel_move("c", "X", "").await;
    let category = team.category_move("Y", "").await;
    for (path, body) in [channel, category] {
        let res = team.bob.send(Method::PUT, &path, Some(body.clone())).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
        let res = cem.send(Method::PUT, &path, Some(body)).await;
        assert_eq!(res.status, StatusCode::NOT_FOUND, "{}", res.body);
    }
    assert_eq!(team.order().await, "t v u w | X a b c | Y d");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_place_that_is_not_there_is_refused(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    let body = json!({ "name": "Anderswo" });
    let other = team
        .ada
        .send(Method::POST, "/api/servers", Some(body))
        .await;
    let foreign = |list: &str| other.body[list][0]["id"].clone();
    let x = team.id("X").await;
    let (a, c, d, v) = (
        team.id("a").await,
        team.id("c").await,
        team.id("d").await,
        team.id("v").await,
    );
    let channel = format!("/api/channels/{c}/position");
    let category = format!("/api/categories/{x}/position");
    for (path, body, field) in [
        (
            &channel,
            json!({ "category_id": foreign("categories") }),
            "category_id",
        ),
        (&channel, json!({ "category_id": "nope" }), "category_id"),
        (
            &channel,
            json!({ "category_id": x, "after": foreign("channels") }),
            "after",
        ),
        // Another manager moved it out of there meanwhile.
        (&channel, json!({ "category_id": x, "after": d }), "after"),
        (&channel, json!({ "category_id": x, "after": c }), "after"),
        // A text channel among the voice channels without a category.
        (
            &channel,
            json!({ "category_id": null, "after": v }),
            "after",
        ),
        (
            &category,
            json!({ "after": foreign("categories") }),
            "after",
        ),
        (&category, json!({ "after": x }), "after"),
        (&category, json!({ "after": a }), "after"),
    ] {
        let res = team.ada.send(Method::PUT, path, Some(body.clone())).await;
        assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(res.body["fields"], json!({ field: "invalid" }), "{body}");
    }
    let gone = format!("/api/channels/{}/position", Uuid::new_v4());
    let res = team.ada.send(Method::PUT, &gone, Some(json!({}))).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(team.order().await, "t v u w | X a b c | Y d");
}

/// A manager who does not see everything moves what they see; the rest keeps
/// its place, and a refusal does not tell it from what does not exist.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn hidden_channels_keep_their_place(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    team.promote_bob().await;
    team.create("categories", json!({ "name": "Z" })).await;
    team.hide("channels", "b").await;
    team.hide("channels", "d").await;
    let seen = order_for(&mut team.bob, &team.sid).await;
    assert_eq!(seen, "t v u w | X a c | Z");

    for (to, status) in [
        (team.channel_move("a", "X", "b").await, 422),
        (team.channel_move("a", "Y", "").await, 422),
        (team.channel_move("b", "X", "").await, 404),
        (team.category_move("Z", "Y").await, 422),
        (team.category_move("Y", "").await, 404),
        (team.channel_move("t", "X", "a").await, 204),
        (team.category_move("Z", "X").await, 204),
    ] {
        let (path, body) = to;
        let res = team.bob.send(Method::PUT, &path, Some(body.clone())).await;
        assert_eq!(res.status, status, "{path} {body}: {}", res.body);
    }
    assert_eq!(team.order().await, "v u w | X a t b c | Z | Y d");
}

/// Two managers at once: neither move undoes the other.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn moves_at_once_both_stay(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    team.promote_bob().await;
    let (path, body) = team.channel_move("c", "X", "").await;
    let (other_path, other_body) = team.channel_move("t", "Y", "d").await;
    let (one, two) = tokio::join!(
        team.ada.send(Method::PUT, &path, Some(body)),
        team.bob.send(Method::PUT, &other_path, Some(other_body)),
    );
    assert_eq!(one.status, StatusCode::NO_CONTENT, "{}", one.body);
    assert_eq!(two.status, StatusCode::NO_CONTENT, "{}", two.body);
    assert_eq!(team.order().await, "v u w | X c a b | Y d t");
}

/// A move locks the server and then writes many channels. A rename that held
/// its channel while it waits for the server would end one of the two in a
/// deadlock.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_rename_waits_for_a_move_without_holding_its_channel(pool: PgPool) {
    let mut team = team(&common::state(pool.clone())).await;
    let path = format!("/api/channels/{}", team.id("a").await);
    let mut moving = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM servers WHERE id = $1::uuid FOR UPDATE")
        .bind(&team.sid)
        .execute(&mut *moving)
        .await
        .unwrap();
    let renaming = tokio::spawn(async move {
        let body = json!({ "name": "neu" });
        let res = team.ada.send(Method::PATCH, &path, Some(body)).await;
        (res.status, team)
    });
    common::lock_waiters(&pool, 1, || renaming.is_finished()).await;
    sqlx::query("UPDATE channels SET position = position + 1 WHERE server_id IS NOT NULL")
        .execute(&mut *moving)
        .await
        .unwrap();
    moving.commit().await.unwrap();
    let (status, mut team) = renaming.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(team.order().await, "t v u w | X neu b c | Y d");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_log_names_each_move_and_a_change_of_category(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    for to in [
        team.channel_move("c", "X", "").await,
        team.channel_move("c", "Y", "d").await,
        team.channel_move("c", "", "t").await,
        // Nothing to log: it is there already.
        team.channel_move("c", "", "t").await,
    ] {
        team.moved(to).await;
    }
    let to = team.category_move("Y", "").await;
    team.moved(to).await;

    let sid = team.sid.clone();
    let moves = |entries: Vec<Value>, action: &str| {
        entries
            .into_iter()
            .filter(|entry| entry["action"] == action)
            .map(|entry| json!([entry["target"]["name"], entry["changes"]]))
            .collect::<Vec<_>>()
    };
    let channels = entries(&mut team.ada, &sid, "channel").await;
    assert_eq!(
        moves(channels, "channel.move"),
        [
            json!(["c", { "category": { "old": "Y", "new": null } }]),
            json!(["c", { "category": { "old": "X", "new": "Y" } }]),
            json!(["c", null]),
        ]
    );
    let categories = entries(&mut team.ada, &sid, "category").await;
    assert_eq!(
        moves(categories, "category.move"),
        [json!(["Y", Value::Null])]
    );
}

/// A server made from a template link (GEL-142) has the order its original
/// was given.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_template_keeps_the_order(pool: PgPool) {
    let mut team = team(&common::state(pool)).await;
    let to = team.channel_move("c", "X", "").await;
    team.moved(to).await;
    let to = team.category_move("Y", "").await;
    let order = team.moved(to).await;
    let path = format!("/api/servers/{}/template", team.sid);
    let res = team.ada.send(Method::POST, &path, None).await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let body = json!({ "name": "Kopie", "template": res.body["code"] });
    let res = team
        .ada
        .send(Method::POST, "/api/servers", Some(body))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let copy = res.body["id"].as_str().unwrap();
    assert_eq!(order_for(&mut team.ada, copy).await, order);
}

/// Servers from before keep the order they had: by creation.
#[sqlx::test(migrations = false)]
async fn the_migration_numbers_what_is_there(pool: PgPool) {
    common::without_schema(&pool).await;
    up_to(146).run(&pool).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO users (id, email, name, username, password_hash)
           VALUES ('00000000-0000-4000-8000-00000000000a', 'a@test.example', 'A', 'a.test', 'unused');
         INSERT INTO servers (id, name, owner_id)
           SELECT ('00000000-0000-4000-8000-00000000010' || n)::uuid, 'S' || n,
                  '00000000-0000-4000-8000-00000000000a'
           FROM generate_series(1, 2) n;
         INSERT INTO categories (server_id, name, created_at)
           SELECT s.id, s.name || ' ' || n, now() - n * interval '1 minute'
           FROM servers s, generate_series(1, 3) n;
         INSERT INTO channels (server_id, name, kind, created_at)
           SELECT s.id, s.name || ' ' || n, 'text', now() - n * interval '1 minute'
           FROM servers s, generate_series(1, 3) n;",
    )
    .execute(&pool)
    .await
    .unwrap();
    up_to(147).run(&pool).await.unwrap();
    for table in ["channels", "categories"] {
        let rows: Vec<(String, i32)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT name, position FROM {table} ORDER BY server_id, position"
        )))
        .fetch_all(&pool)
        .await
        .unwrap();
        let expected = ["S1 3", "S1 2", "S1 1", "S2 3", "S2 2", "S2 1"];
        let expected: Vec<(String, i32)> = expected
            .iter()
            .zip([0, 1, 2, 0, 1, 2])
            .map(|(name, position)| ((*name).to_owned(), position))
            .collect();
        assert_eq!(rows, expected, "{table}");
    }
}
