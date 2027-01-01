//! Sockets that wait to write frames of the same server share one access
//! check. What a check of its own refuses, a shared one refuses too, for
//! that socket alone; what each check reads is tested in `gateway::checks`.

use std::time::Duration;

use axum::http::{Method, StatusCode};
use gelabber_api::{AppState, EventKind, publish_channel, publish_server};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::common::ws::{
    Ws, before_marker, closed, connect, send, subscribe, until, until_skipping, within,
};
use crate::common::{self, Client, World, create_server, join, person, world};

fn id(raw: &str) -> Uuid {
    raw.parse().unwrap()
}

/// No check but those of the frames: the heartbeats are far apart.
fn quiet(pool: PgPool) -> AppState {
    let settings = [
        ("API_WS_HEARTBEAT_MS", "40000".to_owned()),
        ("API_WS_DEAD_MS", "60000".to_owned()),
        ("API_WS_PRESENCE_TTL_MS", "90000".to_owned()),
    ];
    common::ws_state_with(pool, &settings)
}

/// Ada's server, and her and Bob's sockets in its channel. Bob has a server
/// of his own too, whose topic shows what reached his socket before.
struct Club {
    pool: PgPool,
    state: AppState,
    addr: std::net::SocketAddr,
    ada: Client,
    bob: Client,
    server: Uuid,
    channel: Uuid,
    own: Uuid,
    ada_ws: Ws,
    bob_ws: Ws,
}

impl Club {
    async fn new(pool: PgPool) -> Self {
        let state = quiet(pool.clone());
        let addr = common::serve_ws_state(state.clone()).await;
        let World {
            ada,
            mut bob,
            server,
            channel,
        } = world(&state).await;
        let own = create_server(&mut bob, "Eigener").await;
        let (server, channel, own) = (id(&server), id(&channel), id(own["id"].as_str().unwrap()));
        let ada_ws = listen(addr, &ada, server, channel).await;
        let mut bob_ws = listen(addr, &bob, server, channel).await;
        follow(&mut bob_ws, own).await;
        Self {
            pool,
            state,
            addr,
            ada,
            bob,
            server,
            channel,
            own,
            ada_ws,
            bob_ws,
        }
    }

    async fn write(&self, text: &str) {
        write(&self.state, self.server, self.channel, text).await;
    }

    /// Holds the server's row, as a change of its members does.
    async fn hold(&self) -> sqlx::Transaction<'static, sqlx::Postgres> {
        let mut held = self.pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
            .bind(self.server)
            .execute(&mut *held)
            .await
            .unwrap();
        held
    }
}

/// A socket of `client` in the channel, with all its subscribe brings read.
async fn listen(addr: std::net::SocketAddr, client: &Client, server: Uuid, channel: Uuid) -> Ws {
    let mut ws = connect(addr, client).await;
    subscribe(&mut ws, server, channel).await;
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    ws
}

async fn follow(ws: &mut Ws, server: Uuid) {
    send(ws, json!({ "op": "s", "s": server })).await;
    until(ws, |f| {
        f["op"] == "ok" && f["s"] == server.to_string() && f.get("c").is_none()
    })
    .await;
}

async fn write(state: &AppState, server: Uuid, channel: Uuid, text: &str) {
    let body = Some(json!({ "b": text }));
    publish_channel(
        state,
        server,
        channel,
        EventKind::C,
        Some(Uuid::new_v4()),
        body,
    )
    .await
    .unwrap();
}

fn says(text: &str) -> impl Fn(&Value) -> bool {
    move |f| f["op"] == "e" && f["d"]["b"] == text
}

/// Eight sockets that get the same message lock the server's row for the
/// first of them and for those who came while it was checked, not each.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn listeners_share_a_check(pool: PgPool) {
    let mut club = Club::new(pool).await;
    let mut others = Vec::new();
    for name in ["Cem", "Dora", "Emil", "Finn", "Gül", "Hans"] {
        let mut client = person(&club.state, name).await;
        join(&mut club.ada, &mut client, club.server).await;
        others.push(listen(club.addr, &client, club.server, club.channel).await);
    }
    let log = crate::http::LogBuffer::default();
    let held = club.hold().await;
    let logging = log.capture_level("sqlx::query=debug");
    club.write("hallo").await;
    common::lock_waiters(&club.pool, 1, || false).await;
    held.rollback().await.unwrap();
    for ws in [&mut club.ada_ws, &mut club.bob_ws]
        .into_iter()
        .chain(&mut others)
    {
        until(ws, says("hallo")).await;
    }
    drop(logging);
    let locks = log
        .lines_with("sqlx::query")
        .iter()
        .filter(|line| {
            let sql = line["summary"].as_str().unwrap_or_default();
            sql.starts_with("SELECT id FROM servers")
        })
        .count();
    assert!(locks <= 3, "{locks} locks of the server's row");
}

/// A change that commits while the check waits counts for the message that
/// waits with it, and for the next one. Made by SQL, so that no notice tells
/// the socket: only the check can know.
async fn change_while_a_check_waits(pool: PgPool, before: &str, change: &str) -> Club {
    let mut club = Club::new(pool).await;
    let run = |sql: &str| {
        let sql = sql
            .replace("$server", &format!("'{}'", club.server))
            .replace("$channel", &format!("'{}'", club.channel))
            .replace("$bob", &format!("'{}'", club.bob.user_id()));
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
    };
    run(before).execute(&club.pool).await.unwrap();
    club.write("vorher").await;
    until(&mut club.ada_ws, says("vorher")).await;
    until(&mut club.bob_ws, says("vorher")).await;

    let mut held = club.hold().await;
    club.write("eins").await;
    common::lock_waiters(&club.pool, 1, || false).await;
    run(change).execute(&mut *held).await.unwrap();
    held.commit().await.unwrap();
    club.write("zwei").await;
    club
}

fn leaked(frames: &[Value]) -> bool {
    frames.iter().any(|f| says("eins")(f) || says("zwei")(f))
}

/// Ada, who owns the server, gets the messages that Bob no longer does.
async fn change_takes_bobs_messages(pool: PgPool, before: &str, change: &str, ends: bool) {
    let mut club = change_while_a_check_waits(pool, before, change).await;
    until(&mut club.ada_ws, says("eins")).await;
    until(&mut club.ada_ws, says("zwei")).await;
    let frames = if ends {
        closed(&mut club.bob_ws).await
    } else {
        before_marker(&club.state, &mut club.bob_ws, club.own).await
    };
    assert!(!leaked(&frames), "{change}: {frames:?}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_deleted_channel_counts(pool: PgPool) {
    let change = "DELETE FROM channels WHERE id = $channel";
    let mut club = change_while_a_check_waits(pool, "SELECT 1", change).await;
    follow(&mut club.ada_ws, club.server).await;
    let frames = before_marker(&club.state, &mut club.ada_ws, club.server).await;
    assert!(!leaked(&frames), "{frames:?}");
    let frames = before_marker(&club.state, &mut club.bob_ws, club.own).await;
    assert!(!leaked(&frames), "{frames:?}");
}

macro_rules! changes {
    ($($name:ident: $ends:expr, $before:expr, $change:expr;)*) => {$(
        #[sqlx::test(migrator = "crate::common::MIGRATOR")]
        async fn $name(pool: PgPool) {
            change_takes_bobs_messages(pool, $before, $change, $ends).await;
        }
    )*};
}

/// The channel limited to a role that Bob holds.
const LIMITED: &str = "\
    INSERT INTO server_roles (server_id, name, color, position) VALUES ($server, 'Crew', 'red', 0); \
    INSERT INTO server_member_roles (server_id, user_id, role_id) \
        SELECT $server, $bob, id FROM server_roles WHERE name = 'Crew'; \
    INSERT INTO channel_roles (server_id, channel_id, role_id) \
        SELECT $server, $channel, id FROM server_roles WHERE name = 'Crew'; \
    UPDATE channels SET limited = true WHERE id = $channel";

changes! {
    a_logout_counts: true, "SELECT 1", "DELETE FROM sessions WHERE user_id = $bob";
    an_expired_session_counts: true, "SELECT 1",
        "UPDATE sessions SET expires_at = now() WHERE user_id = $bob";
    a_disabled_account_counts: true, "SELECT 1",
        "UPDATE users SET disabled_at = now() WHERE id = $bob";
    a_kick_counts: false, "SELECT 1",
        "DELETE FROM server_members WHERE server_id = $server AND user_id = $bob";
    a_new_membership_counts: false, "SELECT 1",
        "UPDATE server_members SET joined_at = joined_at + interval '1 second' \
         WHERE server_id = $server AND user_id = $bob";
    a_channel_made_private_counts: false, "SELECT 1",
        "UPDATE channels SET limited = true WHERE id = $channel";
    a_lost_role_counts: false, LIMITED, "DELETE FROM server_member_roles WHERE user_id = $bob";
    no_more_view_channels_counts: false, "SELECT 1",
        "UPDATE servers SET member_permissions = member_permissions & ~131072 WHERE id = $server";
}

/// Who may no longer read the history gets no event of a message from before
/// they joined, from the first message after the change on.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_lost_right_to_read_the_history_counts(pool: PgPool) {
    let mut club = Club::new(pool).await;
    let old = async |club: &Club, text: &str| {
        let body = json!({ "b": text, "created_at": "2020-01-01T00:00:00Z" });
        let (server, channel) = (club.server, club.channel);
        publish_channel(
            &club.state,
            server,
            channel,
            EventKind::C,
            Some(Uuid::new_v4()),
            Some(body),
        )
        .await
        .unwrap();
    };
    old(&club, "vorher").await;
    until(&mut club.bob_ws, says("vorher")).await;

    let read_history = gelabber_api::servers::permissions::Permission::ReadHistory as i32;
    sqlx::query("UPDATE servers SET member_permissions = member_permissions & ~$2 WHERE id = $1")
        .bind(club.server)
        .bind(read_history)
        .execute(&club.pool)
        .await
        .unwrap();
    // His own check finds the change; from then on a shared one passes him,
    // and the cut is the socket's.
    for text in ["danach", "später"] {
        old(&club, text).await;
        until(&mut club.ada_ws, says(text)).await;
        club.write("neu").await;
        let (_, before) = until_skipping(&mut club.bob_ws, says("neu")).await;
        assert!(!before.iter().any(says(text)), "{before:?}");
    }
}

/// The kicked socket is told and the others stay, whichever asks first.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_kick_by_the_api_ends_nobody_elses_messages(pool: PgPool) {
    let mut club = Club::new(pool).await;
    club.write("eins").await;
    let path = format!("/api/servers/{}/kick", club.server);
    let body = json!({ "user_id": club.bob.user_id() });
    let kicked = club.ada.send(Method::POST, &path, Some(body)).await;
    assert_eq!(kicked.status, StatusCode::NO_CONTENT, "{}", kicked.body);
    club.write("zwei").await;
    until(&mut club.ada_ws, says("zwei")).await;
    let frames = before_marker(&club.state, &mut club.bob_ws, club.own).await;
    assert!(!frames.iter().any(says("zwei")), "{frames:?}");
}

/// The database connection of a shared check dies: nobody's socket ends and
/// nobody misses the message.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_failed_check_ends_no_socket(pool: PgPool) {
    let mut club = Club::new(pool).await;
    let held = club.hold().await;
    club.write("hallo").await;
    common::lock_waiters(&club.pool, 1, || false).await;
    sqlx::query(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity \
         WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .execute(&club.pool)
    .await
    .unwrap();
    // Now each checks alone.
    common::lock_waiters(&club.pool, 2, || false).await;
    held.rollback().await.unwrap();
    until(&mut club.ada_ws, says("hallo")).await;
    until(&mut club.bob_ws, says("hallo")).await;
}

/// Frames that share a check and frames that do not, of two servers, arrive
/// in the order they were sent.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_order_stays(pool: PgPool) {
    let mut club = Club::new(pool).await;
    follow(&mut club.bob_ws, club.server).await;
    let bob = club.bob.user_id().to_owned();
    for n in 0..40 {
        let text = n.to_string();
        // A member row shows its card, which each reader's own check reads.
        let card = json!({ "b": text, "member": { "user_id": bob } });
        match n % 4 {
            0 | 1 => club.write(&text).await,
            2 => publish_server(&club.state, club.server, EventKind::C, None, Some(card))
                .await
                .map(drop)
                .unwrap(),
            _ => publish_server(&club.state, club.own, EventKind::C, None, Some(card))
                .await
                .map(drop)
                .unwrap(),
        }
    }
    let (_, mut frames) = until_skipping(&mut club.bob_ws, says("39")).await;
    frames.retain(|f| f["op"] == "e" && f["d"]["b"].is_string());
    let got: Vec<usize> = frames
        .iter()
        .map(|f| f["d"]["b"].as_str().unwrap().parse().unwrap())
        .collect();
    assert_eq!(got, (0..39).collect::<Vec<_>>());
}

/// A check that Bob shares looks at one server only, so it must not put off
/// the one of everything he follows: a removal elsewhere whose notice was
/// lost reaches him within the backstop, however much is written here.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn steady_messages_do_not_put_off_the_whole_check(pool: PgPool) {
    let mut club = Club::new(pool).await;
    let made = create_server(&mut club.ada, "Zweiter").await;
    let other = id(made["id"].as_str().unwrap());
    join(&mut club.ada, &mut club.bob, other).await;
    follow(&mut club.bob_ws, other).await;
    // What a join and a new topic bring, the first voice roster too, runs
    // whole checks of its own. All of it came before the marker.
    club.state.gateway.refresh_rosters().await;
    before_marker(&club.state, &mut club.bob_ws, other).await;
    sqlx::query("DELETE FROM server_members WHERE server_id = $1 AND user_id = $2::uuid")
        .bind(other)
        .bind(club.bob.user_id())
        .execute(&club.pool)
        .await
        .unwrap();
    let told = async {
        let other = other.to_string();
        // The server's own beat, which checks everything too, is at 40 s.
        let wait = Duration::from_secs(20);
        within(&mut club.bob_ws, wait, |f| {
            f["op"] == "err" && f["s"] == other
        })
        .await
    };
    let writing = async {
        let mut beat = tokio::time::interval(Duration::from_millis(500));
        loop {
            beat.tick().await;
            write(&club.state, club.server, club.channel, "weiter").await;
        }
    };
    tokio::select! {
        told = told => assert_eq!(told.expect("the whole check ran")["e"], "not_found"),
        () = writing => unreachable!(),
    }
}

/// `API_WS_SHARED_CHECKS=false`: every socket checks alone again.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn the_setting_gives_each_socket_its_own_check(pool: PgPool) {
    let mut state = quiet(pool.clone());
    state.ws_shared_checks = false;
    let addr = common::serve_ws_state(state.clone()).await;
    let World {
        ada,
        bob,
        server,
        channel,
    } = world(&state).await;
    let (server, channel) = (id(&server), id(&channel));
    let mut sockets = [
        listen(addr, &ada, server, channel).await,
        listen(addr, &bob, server, channel).await,
    ];
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM servers WHERE id = $1 FOR UPDATE")
        .bind(server)
        .execute(&mut *held)
        .await
        .unwrap();
    write(&state, server, channel, "hallo").await;
    common::lock_waiters(&pool, 2, || false).await;
    held.rollback().await.unwrap();
    for ws in &mut sockets {
        until(ws, says("hallo")).await;
    }
}
