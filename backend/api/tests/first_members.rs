//! `GET /api/servers/{id}?people_of=<channel>` (GEL-1013): a very large server
//! answers with the people the channel names, so a client can show the channel
//! before the whole member list; every other answer keeps all members.

use crate::common::{
    self, World, create_server, expect, give_role, join, new_channel, ok, person, post_message,
    world, ws,
};

use axum::http::{Method, StatusCode};
use gelabber_api::servers::first_members::WHOLE_LIST_MAX;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// `count` more members of `server`, without a word written.
async fn crowd(pool: &PgPool, server: &str, count: i64) -> Vec<Uuid> {
    sqlx::query_scalar(
        "WITH new AS (INSERT INTO users (email, name, username, password_hash) \
             SELECT 'c' || n || '@example.test', 'Crowd ' || n, 'crowd' || n, 'unused' \
             FROM generate_series(1, $2) n RETURNING id), \
         joined AS (INSERT INTO server_members (server_id, user_id) SELECT $1, id FROM new) \
         SELECT id FROM new",
    )
    .bind(server.parse::<Uuid>().unwrap())
    .bind(count)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn listed(detail: &Value) -> Vec<&str> {
    let mut ids: Vec<&str> = detail["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["user_id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    ids
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_very_large_server_first_lists_whom_the_channel_names(pool: PgPool) {
    let state = common::state(pool.clone());
    let World {
        mut ada,
        mut bob,
        server,
        channel,
        ..
    } = world(&state).await;
    let strangers = crowd(&pool, &server, WHOLE_LIST_MAX).await;
    let named = strangers[7].to_string();
    post_message(&mut ada, &channel, &format!("frag <@{named}>")).await;

    let plain = format!("/api/servers/{server}");
    let whole = ok(&mut bob, Method::GET, &plain, None).await;
    assert_eq!(listed(&whole).len() as i64, WHOLE_LIST_MAX + 2);
    // Clients up to v0.33 get what they always got.
    assert_eq!(whole.get("members_left_out"), None);

    let path = format!("{plain}?people_of={channel}");
    let first = ok(&mut bob, Method::GET, &path, None).await;
    assert_eq!(first["members_left_out"], true);
    let mut people = [ada.user_id(), bob.user_id(), &named];
    people.sort_unstable();
    assert_eq!(listed(&first), people);
    // The rows and everything beside the list are those of the whole answer.
    for row in first["members"].as_array().unwrap() {
        assert!(whole["members"].as_array().unwrap().contains(row), "{row}");
    }
    let without_list = |detail: &Value| {
        let mut rest = detail.as_object().unwrap().clone();
        rest.remove("members");
        rest.remove("members_left_out");
        rest
    };
    assert_eq!(without_list(&first), without_list(&whole));

    let mut stranger = person(&state, "Fremd").await;
    expect(
        &mut stranger,
        StatusCode::NOT_FOUND,
        Method::GET,
        &path,
        None,
    )
    .await;
}

/// The voice roster hides who sits in a room the caller does not see
/// (`channel_access::the_voice_roster_leaves_out_hidden_rooms`): so does this.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn who_sits_in_a_hidden_voice_room_is_not_listed(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let World {
        mut ada,
        mut bob,
        server,
        channel,
        ..
    } = world(&state).await;
    let mut cara = person(&state, "Cara").await;
    join(&mut ada, &mut cara, &server).await;
    let mut dora = person(&state, "Dora").await;
    join(&mut ada, &mut dora, &server).await;
    crowd(&pool, &server, WHOLE_LIST_MAX).await;
    let guest = give_role(&mut ada, &server, cara.user_id(), "Stammgast", json!([])).await;
    let lobby = new_channel(&mut ada, &server, "Lobby", "voice").await;
    let hidden = new_channel(&mut ada, &server, "Hinterzimmer", "voice").await;
    let limit = json!({ "limited": true, "role_ids": [guest], "member_ids": [] });
    let path = format!("/api/channels/{hidden}");
    ok(&mut ada, Method::PATCH, path, limit).await;
    let mut seats = Vec::new();
    for (client, room) in [(&cara, &hidden), (&dora, &lobby)] {
        let mut seat = ws::connect(addr, client).await;
        let join = json!({ "op": "sig", "t": "j", "s": server, "c": room });
        ws::send(&mut seat, join).await;
        ws::until(&mut seat, |f| {
            f["op"] == "sig" && f["t"] == "j" && f["u"] == client.user_id()
        })
        .await;
        seats.push(seat);
    }

    let path = format!("/api/servers/{server}?people_of={channel}");
    let first = ok(&mut bob, Method::GET, &path, None).await;
    assert_eq!(first["members_left_out"], true);
    let mut people = vec![ada.user_id(), bob.user_id(), dora.user_id()];
    people.sort_unstable();
    assert_eq!(listed(&first), people);

    common::set_roles(&mut ada, &server, bob.user_id(), json!([guest])).await;
    let first = ok(&mut bob, Method::GET, &path, None).await;
    people = vec![ada.user_id(), bob.user_id(), cara.user_id(), dora.user_id()];
    people.sort_unstable();
    assert_eq!(listed(&first), people);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn every_other_answer_keeps_all_members(pool: PgPool) {
    let state = common::state(pool.clone());
    let World {
        mut ada,
        mut bob,
        server,
        channel,
        ..
    } = world(&state).await;
    let path = |channel: &str| format!("/api/servers/{server}?people_of={channel}");
    crowd(&pool, &server, WHOLE_LIST_MAX - 2).await;
    let small = ok(&mut bob, Method::GET, path(&channel), None).await;
    assert_eq!(listed(&small).len() as i64, WHOLE_LIST_MAX);
    assert_eq!(small.get("members_left_out"), None);

    sqlx::query(
        "WITH new AS (INSERT INTO users (email, name, username, password_hash) \
             VALUES ('last@example.test', 'Last', 'last', 'unused') RETURNING id) \
         INSERT INTO server_members (server_id, user_id) SELECT $1, id FROM new",
    )
    .bind(server.parse::<Uuid>().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let voice = new_channel(&mut ada, &server, "Runde", "voice").await;
    let secret = new_channel(&mut ada, &server, "intern", "text").await;
    let limit = json!({ "limited": true, "role_ids": [], "member_ids": [] });
    ok(
        &mut ada,
        Method::PATCH,
        format!("/api/channels/{secret}"),
        limit,
    )
    .await;
    let elsewhere = create_server(&mut bob, "Keller").await;
    let foreign = common::text_channel_id(&elsewhere);
    for asked in [&voice, &secret, &foreign, &Uuid::new_v4().to_string()] {
        let detail = ok(&mut bob, Method::GET, path(asked), None).await;
        assert_eq!(listed(&detail).len() as i64, WHOLE_LIST_MAX + 1, "{asked}");
        assert_eq!(detail.get("members_left_out"), None, "{asked}");
    }
}
