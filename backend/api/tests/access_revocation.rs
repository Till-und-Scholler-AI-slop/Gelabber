//! Adversarial authorization transitions with sockets deliberately left open.
use crate::common;

use axum::http::{Method, StatusCode};
use common::ws::{self, Ws, connect, send, until};
use common::{Client, SESSION, Wait};
use futures_util::{SinkExt, StreamExt};
use gelabber_api::auth::{device::Device, session};
use gelabber_api::{AppState, EventKind, publish_channel};
use gelabber_shared::ticket::{
    channel_authority_key, media_demand_key, member_authority_key, session_authority_key,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

async fn register(state: &AppState, name: &str) -> Client {
    let mut client = Client::with_state(state.clone());
    client.bootstrap().await;
    let res = client
        .register(&format!("{name}@example.test"), "test-pass-123", name)
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    client
}
fn duplicate(client: &Client) -> Client {
    Client {
        app: client.app.clone(),
        store: client.store.clone(),
        jar: client.jar.clone(),
        csrf: client.csrf.clone(),
        user_id: client.user_id.clone(),
        db: client.db.clone(),
    }
}
async fn server(client: &mut Client, name: &str) -> (Uuid, Uuid, Uuid, String) {
    let res = client
        .send(Method::POST, "/api/servers", Some(json!({"name":name})))
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    let sid: Uuid = res.body["id"].as_str().unwrap().parse().unwrap();
    let text = res.body["channels"][0]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let voice = client
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/channels"),
            Some(json!({"name":"Voice", "kind":"voice"})),
        )
        .await;
    assert_eq!(voice.status, StatusCode::CREATED, "{}", voice.body);
    let invite = client
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({})),
        )
        .await;
    assert_eq!(invite.status, StatusCode::CREATED);
    (
        sid,
        text,
        voice.body["id"].as_str().unwrap().parse().unwrap(),
        invite.body["code"].as_str().unwrap().to_owned(),
    )
}
async fn join(client: &mut Client, code: &str) {
    let res = client
        .send(Method::POST, &format!("/api/invites/{code}/join"), None)
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}
async fn subscribe(ws: &mut Ws, sid: Uuid, cid: Uuid) {
    send(ws, json!({"op":"s", "s":sid, "c":cid})).await;
    until(ws, |f| f["op"] == "ok" && f["c"] == cid.to_string()).await;
}
async fn voice_join(ws: &mut Ws, sid: Uuid, cid: Uuid) {
    send(ws, json!({"op":"sig", "t":"j", "s":sid, "c":cid})).await;
    until(ws, |f| f["op"] == "sig" && f["t"] == "j").await;
}
async fn closed_without_events(ws: &mut Ws) {
    let before = ws::closed(ws).await;
    assert!(
        before.iter().all(|frame| frame["op"] != "e"),
        "data after revoke: {before:?}"
    );
}
async fn claim(client: &mut Client, cid: Uuid) -> Value {
    let res = client
        .send(
            Method::POST,
            &format!("/api/channels/{cid}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut redis = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let raw: String = redis::cmd("GET")
        .arg(format!("gb:mt:{}", res.body["ticket"].as_str().unwrap()))
        .query_async(&mut redis)
        .await
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}
async fn redis_get(key: String) -> Option<String> {
    let mut redis = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    redis::cmd("GET")
        .arg(key)
        .query_async(&mut redis)
        .await
        .unwrap()
}
async fn publish(state: &AppState, sid: Uuid, cid: Uuid) {
    publish_channel(state, sid, cid, EventKind::C, Some(Uuid::new_v4()), None)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn logout_closes_only_exact_session_across_api_instances(pool: PgPool) {
    let (addr, socket_state) = common::serve_ws(pool.clone()).await;
    let state = common::ws_state(pool);
    let mut owner = register(&state, "owner").await;
    let (sid, text, _, _) = server(&mut owner, "Sessions").await;
    let mut other_session = Client::with_state(state.clone());
    other_session.bootstrap().await;
    assert_eq!(
        other_session
            .login("owner@example.test", "test-pass-123")
            .await
            .status,
        StatusCode::OK
    );
    let mut first = connect(addr, &owner).await;
    let mut second = connect(addr, &other_session).await;
    subscribe(&mut first, sid, text).await;
    subscribe(&mut second, sid, text).await;
    assert_eq!(
        owner
            .send(Method::POST, "/api/auth/logout", None)
            .await
            .status,
        StatusCode::OK
    );
    publish(&socket_state, sid, text).await;
    closed_without_events(&mut first).await;
    until(&mut second, |f| f["op"] == "e").await;
    assert_eq!(
        other_session.bootstrap().await.body["user"]["name"],
        "owner"
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn session_expiry_closes_open_socket_without_client_action(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let (sid, text, _, _) = server(&mut owner, "Expiry").await;
    let mut ws = connect(addr, &owner).await;
    subscribe(&mut ws, sid, text).await;
    // Past its absolute end (TTL 2 h in the test config), which nothing the
    // socket does can slide (#195).
    sqlx::query("UPDATE sessions SET created_at = now() - interval '2 hours 1 second', expires_at = now() - interval '1 second' WHERE token_hash = $1")
        .bind(gelabber_api::token::hash(&owner.jar[SESSION])).execute(&pool).await.unwrap();
    publish(&state, sid, text).await;
    closed_without_events(&mut ws).await;
}

async fn removal(pool: PgPool, mode: &str) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mutation_state = common::ws_state(pool);
    let mut owner = register(&mutation_state, "owner").await;
    let mut member = register(&mutation_state, "member").await;
    let (sid, text, voice, code) = server(&mut owner, "Revoked").await;
    let (control, control_text, _, control_code) = server(&mut owner, "Control").await;
    join(&mut member, &code).await;
    join(&mut member, &control_code).await;
    let old = claim(&mut member, voice).await;
    let uid: Uuid = member.user_id().parse().unwrap();
    let mut ws = connect(addr, &member).await;
    subscribe(&mut ws, sid, text).await;
    subscribe(&mut ws, control, control_text).await;
    voice_join(&mut ws, sid, voice).await;
    let response = if mode == "leave" {
        member
            .send(Method::POST, &format!("/api/servers/{sid}/leave"), None)
            .await
    } else {
        owner
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/{mode}"),
                Some(json!({"user_id":uid})),
            )
            .await
    };
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.body);
    assert_ne!(
        redis_get(member_authority_key(sid, uid)).await.as_deref(),
        old["auth"]["member"].as_str()
    );
    publish(&state, sid, text).await;
    publish(&state, control, control_text).await;
    let received = until(&mut ws, |f| {
        assert!(
            !(f["op"] == "e" && f["s"] == sid.to_string()),
            "revoked event leaked: {f}"
        );
        f["op"] == "e" && f["s"] == control.to_string()
    })
    .await;
    assert_eq!(received["c"], control_text.to_string());
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    send(
        &mut ws,
        json!({"op":"sig", "t":"m", "s":sid, "c":voice, "on":true}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "err" && f["e"] == "not_found").await;
    let denied = member
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
    if mode != "ban" {
        join(&mut member, &code).await;
        let fresh = claim(&mut member, voice).await;
        assert_ne!(old["auth"]["member"], fresh["auth"]["member"]);
        send(
            &mut ws,
            json!({"op":"sig", "t":"m", "s":sid, "c":voice, "on":true}),
        )
        .await;
        until(&mut ws, |f| f["op"] == "err" && f["e"] == "bad_request").await;
    }
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leave_revokes_existing_subscriptions_and_old_tickets(pool: PgPool) {
    removal(pool, "leave").await;
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_revokes_existing_subscriptions_and_old_tickets(pool: PgPool) {
    removal(pool, "kick").await;
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ban_revokes_existing_subscriptions_and_old_tickets(pool: PgPool) {
    removal(pool, "ban").await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn voice_followups_cannot_forge_server_channel_pair(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = register(&state, "owner").await;
    let (sid, _, voice, _) = server(&mut owner, "Actual").await;
    let (wrong, _, _, _) = server(&mut owner, "Forged").await;
    let mut ws = connect(addr, &owner).await;
    voice_join(&mut ws, sid, voice).await;
    for frame in [
        json!({"t":"p", "k":"s"}),
        json!({"t":"u", "k":"v"}),
        json!({"t":"m", "on":true}),
        json!({"t":"d", "on":true}),
        json!({"t":"l"}),
    ] {
        let mut frame = frame;
        frame["op"] = json!("sig");
        frame["s"] = json!(wrong);
        frame["c"] = json!(voice);
        send(&mut ws, frame).await;
        until(&mut ws, |f| f["op"] == "err" && f["s"] == wrong.to_string()).await;
        let actual = state.gateway.voice_snapshot(sid).await.unwrap();
        assert_eq!(actual.len(), 1);
        assert!(!actual[0].m && !actual[0].d && !actual[0].s);
        assert!(
            state
                .gateway
                .voice_snapshot(wrong)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

async fn deletion(pool: PgPool, whole_server: bool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&common::ws_state(pool), "owner").await;
    let (sid, text, voice, _) = server(&mut owner, "Deleted").await;
    let (control, control_text, _, _) = server(&mut owner, "Control").await;
    let old = claim(&mut owner, voice).await;
    let mut ws = connect(addr, &owner).await;
    subscribe(&mut ws, sid, text).await;
    subscribe(&mut ws, control, control_text).await;
    voice_join(&mut ws, sid, voice).await;
    let path = if whole_server {
        format!("/api/servers/{sid}")
    } else {
        format!("/api/channels/{voice}")
    };
    assert_eq!(
        owner.send(Method::DELETE, &path, None).await.status,
        StatusCode::NO_CONTENT
    );
    publish(&state, control, control_text).await;
    until(&mut ws, |f| f["op"] == "e" && f["s"] == control.to_string()).await;
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    let key = if whole_server {
        member_authority_key(sid, owner.user_id().parse().unwrap())
    } else {
        channel_authority_key(voice)
    };
    let old_revision = if whole_server {
        &old["auth"]["member"]
    } else {
        &old["auth"]["channel"]
    };
    assert_ne!(redis_get(key).await.as_deref(), old_revision.as_str());
    send(
        &mut ws,
        json!({"op":"sig", "t":"p", "s":sid, "c":voice, "k":"s"}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "err" && f["e"] == "not_found").await;
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_channel_cleans_open_voice_and_ticket_authority(pool: PgPool) {
    deletion(pool, false).await;
}
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn deleting_server_cleans_open_voice_and_ticket_authority(pool: PgPool) {
    deletion(pool, true).await;
}

/// A channel row that disappears without a push (another API process, a
/// manual delete) is dropped by the once-a-second recheck, and only that one.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn silently_deleted_channel_rows_are_dropped_and_only_those(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let (sid, first, voice, _) = server(&mut owner, "Recheck").await;
    let mut texts = vec![first];
    for name in ["zwei", "drei"] {
        let res = owner
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/channels"),
                Some(json!({"name":name, "kind":"text"})),
            )
            .await;
        assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
        texts.push(res.body["id"].as_str().unwrap().parse().unwrap());
    }
    let mut ws = connect(addr, &owner).await;
    for cid in &texts {
        subscribe(&mut ws, sid, *cid).await;
    }
    voice_join(&mut ws, sid, voice).await;
    let gone = texts[1];
    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(gone)
        .execute(&pool)
        .await
        .unwrap();
    // Two security ticks, with no frame from the client in between.
    tokio::time::sleep(Duration::from_secs(2)).await;
    for cid in &texts {
        publish(&state, sid, *cid).await;
    }
    let seen = std::cell::RefCell::new(std::collections::HashSet::new());
    until(&mut ws, |f| {
        if f["op"] == "e" {
            assert_ne!(f["c"], gone.to_string(), "event of a deleted channel: {f}");
            seen.borrow_mut()
                .insert(f["c"].as_str().unwrap().to_owned());
        }
        seen.borrow().len() == 2
    })
    .await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);

    sqlx::query("DELETE FROM channels WHERE id = $1")
        .bind(voice)
        .execute(&pool)
        .await
        .unwrap();
    // Below the 5 s seat lease: only the recheck can clear it this fast.
    tokio::time::timeout(Duration::from_secs(3), async {
        while !state.gateway.voice_snapshot(sid).await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the seat in a deleted voice channel is dropped");
}

/// A server delete revokes every member, not only the owner, while it reads
/// the server's channels once for all of them, and tells the server once per
/// member that they went offline, however many sockets they had (#294).
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn server_delete_revokes_every_member(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool).await;
    let mut owner = register(&state, "owner").await;
    let (sid, text, voice, code) = server(&mut owner, "Doomed").await;
    let mut members = Vec::new();
    for name in ["ada", "bob", "cem"] {
        let mut member = register(&state, name).await;
        join(&mut member, &code).await;
        members.push(member);
    }
    let mut generations = Vec::new();
    for client in std::iter::once(&mut owner).chain(members.iter_mut()) {
        let uid: Uuid = client.user_id().parse().unwrap();
        let generation = claim(client, voice).await["auth"]["member"].clone();
        assert!(generation.is_string(), "{generation}");
        generations.push((uid, generation));
    }
    let mut redis = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    let presence = format!("gb:p:s:{sid}");
    let mut sockets = Vec::new();
    for member in &members[..2] {
        let uid: Uuid = member.user_id().parse().unwrap();
        let mut ws = connect(addr, member).await;
        subscribe(&mut ws, sid, text).await;
        until(&mut ws, |f| f["op"] == "p" && f.get("snap").is_some()).await;
        voice_join(&mut ws, sid, voice).await;
        let present: bool = redis::cmd("SISMEMBER")
            .arg(&presence)
            .arg(uid.to_string())
            .query_async(&mut redis)
            .await
            .unwrap();
        assert!(present, "{uid}");
        sockets.push((uid, ws));
    }
    // A second socket for the first member: still one offline frame for them.
    let mut second = connect(addr, &members[0]).await;
    subscribe(&mut second, sid, text).await;
    until(&mut second, |f| f["op"] == "p" && f.get("snap").is_some()).await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 2);
    let mut presence_feed = redis::Client::open(common::redis_url())
        .unwrap()
        .get_async_pubsub()
        .await
        .unwrap();
    presence_feed
        .subscribe(format!("gb:p:{sid}"))
        .await
        .unwrap();

    let response = owner
        .send(Method::DELETE, &format!("/api/servers/{sid}"), None)
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.body);
    for (uid, generation) in &generations {
        assert_ne!(
            redis_get(member_authority_key(sid, *uid)).await.as_deref(),
            generation.as_str(),
            "{uid}"
        );
    }
    let mut offline = std::collections::HashMap::<String, usize>::new();
    while let Ok(Some(msg)) = tokio::time::timeout(
        Duration::from_millis(300),
        presence_feed.on_message().next(),
    )
    .await
    {
        let frame: Value = serde_json::from_str(&msg.get_payload::<String>().unwrap()).unwrap();
        if frame["st"] == "x" {
            *offline
                .entry(frame["u"].as_str().unwrap().to_owned())
                .or_default() += 1;
        }
    }
    let expected: std::collections::HashMap<String, usize> = generations
        .iter()
        .map(|(uid, _)| (uid.to_string(), 1))
        .collect();
    assert_eq!(offline, expected);
    until(&mut second, |f| {
        f["op"] == "err" && f["e"] == "not_found" && f["s"] == sid.to_string()
    })
    .await;
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    for (uid, ws) in &mut sockets {
        until(ws, |f| {
            f["op"] == "err" && f["e"] == "not_found" && f["s"] == sid.to_string()
        })
        .await;
        for (key, member) in [
            (presence.clone(), uid.to_string()),
            (format!("gb:p:u:{uid}:s"), sid.to_string()),
        ] {
            let present: bool = redis::cmd("SISMEMBER")
                .arg(&key)
                .arg(&member)
                .query_async(&mut redis)
                .await
                .unwrap();
            assert!(!present, "{member} still in {key}");
        }
    }
    let denied = members[2]
        .send(
            Method::POST,
            &format!("/api/channels/{voice}/media-ticket"),
            None,
        )
        .await;
    assert_eq!(denied.status, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn concurrent_invites_for_same_user_consume_one_use(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let mut owner = register(&state, "owner").await;
    let member = register(&state, "member").await;
    let (sid, _, _, code) = server(&mut owner, "Race").await;
    let invite = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/invites"),
            Some(json!({"max_uses":1})),
        )
        .await;
    let code2 = invite.body["code"].as_str().unwrap();
    let mut a = duplicate(&member);
    let mut b = duplicate(&member);
    let path_a = format!("/api/invites/{code}/join");
    let path_b = format!("/api/invites/{code2}/join");
    let (a, b) = tokio::join!(
        a.send(Method::POST, &path_a, None),
        b.send(Method::POST, &path_b, None)
    );
    assert_eq!(a.status, StatusCode::OK, "{}", a.body);
    assert_eq!(b.status, StatusCode::OK, "{}", b.body);
    let uses: i64 =
        sqlx::query_scalar("SELECT sum(uses)::bigint FROM invites WHERE server_id = $1")
            .bind(sid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(uses, 1);
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn ban_serializes_with_join_after_ban_check_before_insert(pool: PgPool) {
    let mut state = common::ws_state(pool.clone());
    // The ban waits for the server row as long as the join holds it, not
    // `SERVER_LOCK_WAIT`, which a loaded host can use up (GEL-488).
    state.server_lock_wait = Duration::from_secs(3600);
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let uid: Uuid = member.user_id().parse().unwrap();
    let (sid, _, _, code) = server(&mut owner, "Race").await;
    // Force the exact old TOCTOU window: insert has passed the ban check but
    // waits on a BEFORE INSERT trigger. This uses test-local DB objects only.
    let lock = (Uuid::new_v4().as_u128() & 0x7fff_ffff) as i64;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE FUNCTION pause_join() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock({lock}); RETURN NEW; END $$; CREATE TRIGGER pause_join BEFORE INSERT ON server_members FOR EACH ROW EXECUTE FUNCTION pause_join();"))).execute(&pool).await.unwrap();
    let mut blocker = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(lock)
        .execute(&mut *blocker)
        .await
        .unwrap();
    let join_task = tokio::spawn(async move {
        member
            .send(Method::POST, &format!("/api/invites/{code}/join"), None)
            .await
    });
    // However long a loaded host takes to get there (GEL-488).
    if !common::waiters_or(&pool, Wait::Advisory, 1, || join_task.is_finished()).await {
        let joined = join_task.await.unwrap();
        panic!(
            "join ended before its insert barrier: {} {}",
            joined.status, joined.body
        );
    }
    let ban_task = tokio::spawn(async move {
        owner
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/ban"),
                Some(json!({"user_id":uid})),
            )
            .await
    });
    // The join at its barrier and the ban behind the join's locks, unless
    // the ban ends without waiting for them. Once the count is reached the
    // ban must still run: while the join is held, a ban that waits for it
    // cannot have ended, and the count alone may have caught it waiting
    // for something else.
    let ban_waited_for_join = common::waiters_or(&pool, Wait::Lock, 2, || ban_task.is_finished())
        .await
        && !ban_task.is_finished();
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock)
        .execute(&mut *blocker)
        .await
        .unwrap();
    drop(blocker);
    let joined = join_task.await.unwrap();
    // The insert is serialized before Ban, but join() rechecks membership after
    // COMMIT. Ban may remove it before that final read; 404 is then intentional.
    match joined.status {
        StatusCode::OK => assert_eq!(joined.body["id"], sid.to_string()),
        StatusCode::NOT_FOUND => assert_eq!(joined.body["error"], "not_found"),
        status => panic!("unexpected join response {status}: {}", joined.body),
    }
    let banned = ban_task.await.unwrap();
    assert_eq!(banned.status, StatusCode::NO_CONTENT);
    assert!(
        ban_waited_for_join,
        "Ban must wait for the held Join transaction"
    );
    let uses: i32 = sqlx::query_scalar("SELECT uses FROM invites WHERE server_id=$1")
        .bind(sid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(uses, 1, "Join must have committed exactly once before Ban");
    let inconsistent: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM server_members m JOIN server_bans b USING(server_id,user_id) WHERE m.server_id = $1 AND m.user_id = $2)").bind(sid).bind(uid).fetch_one(&pool).await.unwrap();
    assert!(!inconsistent, "ban and membership cannot coexist");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn logout_stays_revoked_when_redis_cleanup_fails(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let owner = register(&state, "owner").await;
    let raw = owner.jar[SESSION].clone();
    let mut unavailable = state;
    unavailable.redis = redis::Client::open("redis://127.0.0.1:1").unwrap();
    session::revoke_current(&unavailable, Some(&raw))
        .await
        .unwrap();
    assert!(session::resolve(&pool, &raw).await.unwrap().is_none());
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn media_session_lease_dies_when_renewal_stops(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let mut owner = register(&state, "owner").await;
    let (_, _, voice, _) = server(&mut owner, "Lease").await;
    let ticket = claim(&mut owner, voice).await;
    let key = session_authority_key(ticket["auth"]["session"].as_str().unwrap());
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        Some(owner.user_id())
    );
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(gelabber_api::token::hash(&owner.jar[SESSION]))
        .execute(&pool)
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(4), async {
        while redis_get(key.clone()).await.is_some() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("lease expires without logout notification");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn one_connection_pool_supports_concurrent_auth_join_ticket_and_cleanup(pool: PgPool) {
    use sqlx::postgres::PgPoolOptions;
    let small = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(2))
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let state = common::ws_state(small.clone());
    let mut owner = register(&state, "owner").await;
    let member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Small pool").await;
    let mut tasks = Vec::new();
    for _ in 0..5 {
        let mut member = duplicate(&member);
        let code = code.clone();
        tasks.push(tokio::spawn(async move {
            join(&mut member, &code).await;
            claim(&mut member, voice).await;
            assert_eq!(member.bootstrap().await.body["user"]["name"], "member");
        }));
    }
    tokio::time::timeout(Duration::from_secs(6), async {
        for task in tasks {
            task.await.unwrap();
        }
    })
    .await
    .expect("no pool starvation");
    assert_eq!(
        owner
            .send(
                Method::POST,
                &format!("/api/servers/{sid}/ban"),
                Some(json!({"user_id":member.user_id()}))
            )
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        owner
            .send(Method::DELETE, &format!("/api/channels/{voice}"), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        owner
            .send(Method::DELETE, &format!("/api/servers/{sid}"), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        owner
            .send(Method::POST, "/api/auth/logout", None)
            .await
            .status,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn idle_media_authority_stops_and_a_new_mint_restarts_it(pool: PgPool) {
    let mut state = common::ws_state(pool);
    // A ticket keeps the authority renewed for 1 s instead of 35 s.
    state.media_demand = Duration::from_secs(1);
    let mut owner = register(&state, "owner").await;
    let (_, _, voice, _) = server(&mut owner, "Idle").await;
    let old = claim(&mut owner, voice).await;
    let key = session_authority_key(old["auth"]["session"].as_str().unwrap());
    tokio::time::timeout(Duration::from_secs(15), async {
        while redis_get(key.clone()).await.is_some() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("one ticket does not renew authority for a 30-day session");
    let fresh = claim(&mut owner, voice).await;
    assert_eq!(old["auth"]["session"], fresh["auth"]["session"]);
    assert_eq!(redis_get(key).await.as_deref(), Some(owner.user_id()));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn permission_extension_keeps_voice_but_reduction_revokes_it(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Permissions").await;
    join(&mut member, &code).await;
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;
    assert_eq!(owner.send(Method::PATCH, &format!("/api/servers/{sid}"), Some(json!({"member_permissions":["view_channels", "send_messages","send_files","join_voice","speak","camera","go_live","manage_channels"]}))).await.status, StatusCode::OK);
    send(
        &mut ws,
        json!({"op":"sig","t":"m","s":sid,"c":voice,"on":true}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "m").await;
    assert_eq!(
        redis_get(member_authority_key(sid, member.user_id().parse().unwrap()))
            .await
            .as_deref(),
        old["auth"]["member"].as_str()
    );
    assert_eq!(
        owner
            .send(
                Method::PATCH,
                &format!("/api/servers/{sid}"),
                Some(json!({"member_permissions":["view_channels", "send_messages"]}))
            )
            .await
            .status,
        StatusCode::OK
    );
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        redis_get(member_authority_key(sid, member.user_id().parse().unwrap()))
            .await
            .as_deref(),
        old["auth"]["member"].as_str()
    );
}

/// A custom role's flags, a member's roles.
async fn role(owner: &mut Client, sid: Uuid, name: &str, permissions: Value) -> Uuid {
    let res = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/roles"),
            Some(json!({"name": name, "color": "blue", "permissions": permissions})),
        )
        .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.body);
    res.body["id"].as_str().unwrap().parse().unwrap()
}
async fn set_roles(owner: &mut Client, sid: Uuid, user: &str, roles: Value) {
    let res = owner
        .send(
            Method::PUT,
            &format!("/api/servers/{sid}/members/{user}/roles"),
            Some(json!({"role_ids": roles})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// v0.10: the same as above when the voice flags come from a custom role.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn role_permission_extension_keeps_voice_but_reduction_revokes_it(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Roles").await;
    join(&mut member, &code).await;
    assert_eq!(
        owner
            .send(
                Method::PATCH,
                &format!("/api/servers/{sid}"),
                Some(json!({"member_permissions":["view_channels", "send_messages"]}))
            )
            .await
            .status,
        StatusCode::OK
    );
    let rid = role(&mut owner, sid, "Voice", json!(["join_voice", "go_live"])).await;
    set_roles(&mut owner, sid, member.user_id(), json!([rid])).await;
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;
    let key = member_authority_key(sid, member.user_id().parse().unwrap());

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({"permissions":["join_voice","go_live","manage_channels"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    send(
        &mut ws,
        json!({"op":"sig","t":"m","s":sid,"c":voice,"on":true}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "m").await;
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        old["auth"]["member"].as_str()
    );

    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{rid}"),
            Some(json!({"permissions":["join_voice"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        redis_get(key).await.as_deref(),
        old["auth"]["member"].as_str()
    );
}

/// GEL-84: losing `speak` or `camera` cuts the seat like losing `go_live`,
/// so no ticket keeps the old grant; losing `voice_activity` cuts nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_speak_or_camera_revokes_voice_but_voice_activity_does_not(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Speakers").await;
    join(&mut member, &code).await;
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions":["view_channels", "send_messages"]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rid = role(
        &mut owner,
        sid,
        "Voice",
        json!(["join_voice", "speak", "camera", "voice_activity"]),
    )
    .await;
    set_roles(&mut owner, sid, member.user_id(), json!([rid])).await;
    let key = member_authority_key(sid, member.user_id().parse().unwrap());
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;

    let mut set = async |flags: Value| {
        let res = owner
            .send(
                Method::PATCH,
                &format!("/api/roles/{rid}"),
                Some(json!({ "permissions": flags })),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    };
    set(json!(["join_voice", "speak", "camera"])).await;
    send(
        &mut ws,
        json!({"op":"sig","t":"m","s":sid,"c":voice,"on":true}),
    )
    .await;
    until(&mut ws, |f| f["op"] == "sig" && f["t"] == "m").await;
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        old["auth"]["member"].as_str(),
        "voice activity is the clients' alone"
    );

    let mut old = old;
    for kept in [json!(["join_voice", "camera"]), json!(["join_voice"])] {
        set(kept.clone()).await;
        assert!(
            state.gateway.voice_snapshot(sid).await.unwrap().is_empty(),
            "{kept}"
        );
        assert_ne!(
            redis_get(key.clone()).await.as_deref(),
            old["auth"]["member"].as_str(),
            "{kept}"
        );
        // Joining voice is still allowed: back in with a fresh ticket.
        voice_join(&mut ws, sid, voice).await;
        old = claim(&mut member, voice).await;
    }
}

/// v0.10: losing the role a voice room is limited to leaves the seat at once,
/// although the voice flags stay.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_sight_of_a_voice_room_leaves_it(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let mut other = register(&state, "other").await;
    let (sid, _, voice, code) = server(&mut owner, "Hidden").await;
    join(&mut member, &code).await;
    join(&mut other, &code).await;
    let rid = role(&mut owner, sid, "Stammgäste", json!([])).await;
    sqlx::query("UPDATE channels SET limited = true WHERE id = $1")
        .bind(voice)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO channel_roles (server_id, channel_id, role_id) VALUES ($1, $2, $3)")
        .bind(sid)
        .bind(voice)
        .bind(rid)
        .execute(&pool)
        .await
        .unwrap();
    set_roles(&mut owner, sid, member.user_id(), json!([rid])).await;
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;
    let key = member_authority_key(sid, member.user_id().parse().unwrap());

    // Someone else's change leaves the seat alone.
    set_roles(&mut owner, sid, other.user_id(), json!([rid])).await;
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        old["auth"]["member"].as_str()
    );

    set_roles(&mut owner, sid, member.user_id(), json!([])).await;
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        redis_get(key).await.as_deref(),
        old["auth"]["member"].as_str()
    );
}

/// GEL-88: the same when the role loses several members in one call.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn leaving_a_role_in_bulk_leaves_its_voice_room(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let mut other = register(&state, "other").await;
    let (sid, _, voice, code) = server(&mut owner, "Hidden").await;
    join(&mut member, &code).await;
    join(&mut other, &code).await;
    let rid = role(&mut owner, sid, "Stammgäste", json!([])).await;
    sqlx::query("UPDATE channels SET limited = true WHERE id = $1")
        .bind(voice)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO channel_roles (server_id, channel_id, role_id) VALUES ($1, $2, $3)")
        .bind(sid)
        .bind(voice)
        .bind(rid)
        .execute(&pool)
        .await
        .unwrap();
    let (member_id, other_id) = (member.user_id().to_owned(), other.user_id().to_owned());
    let path = format!("/api/roles/{rid}/members");
    let res = owner
        .send(
            Method::POST,
            &path,
            Some(json!({"add": [member_id, other_id]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;
    let key = member_authority_key(sid, member_id.parse().unwrap());

    // Someone else leaving it leaves the seat alone.
    let res = owner
        .send(Method::POST, &path, Some(json!({"remove": [other_id]})))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert_eq!(state.gateway.voice_snapshot(sid).await.unwrap().len(), 1);
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        old["auth"]["member"].as_str()
    );

    let res = owner
        .send(
            Method::POST,
            &path,
            Some(json!({"add": [other_id], "remove": [member_id]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        redis_get(key).await.as_deref(),
        old["auth"]["member"].as_str()
    );
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn go_live_with_one_pool_connection_keeps_bootstrap_responsive(pool: PgPool) {
    let small = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(500))
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let state = common::ws_state(small);
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    let mut owner = register(&state, "owner").await;
    let (sid, _, voice, _) = server(&mut owner, "Live").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = gelabber_api::app(state);
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let mut ws = connect(addr, &owner).await;
    voice_join(&mut ws, sid, voice).await;
    send(
        &mut ws,
        json!({"op":"sig", "t":"p", "s":sid, "c":voice, "k":"s"}),
    )
    .await;
    until(&mut ws, |f| {
        f["op"] == "sig" && f["t"] == "p" && f["k"] == "s"
    })
    .await;
    // A nested acquire on the one connection would wait out the pool's
    // 500 ms acquire timeout and fail the request.
    let bootstrap = tokio::time::timeout(ws::WAIT, owner.bootstrap())
        .await
        .expect("bootstrap answers");
    assert_eq!(bootstrap.status, StatusCode::OK, "{}", bootstrap.body);
}

/// A socket process whose own periodic checks are far apart: a 40 s
/// heartbeat and no voice seat, so only the 10 s backstop would check it.
async fn serve_slow_checks(pool: PgPool) -> (std::net::SocketAddr, AppState) {
    let redis = common::redis_url();
    let config = gelabber_api::Config::from_source(|key| match key {
        "API_ALLOW_MEMORY_STORE" => Some("true".to_owned()),
        "API_LINK_PREVIEWS" => Some("false".to_owned()),
        "DATABASE_URL" => Some("postgres://unused:unused@127.0.0.1:1/unused".to_owned()),
        "REDIS_URL" => Some(redis.clone()),
        "API_WS_HEARTBEAT_MS" => Some("40000".to_owned()),
        "API_WS_DEAD_MS" => Some("60000".to_owned()),
        _ => None,
    })
    .unwrap();
    let state = AppState::with_pool(&config, pool).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = gelabber_api::app(state.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    state
        .gateway
        .wait_ready(Duration::from_secs(2))
        .await
        .unwrap();
    (addr, state)
}

/// A kick on another API process reaches an idle socket without a seat at
/// once, through the `gb:rv` notice, not at its next periodic check.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn kick_on_another_process_reaches_an_idle_socket_without_waiting(pool: PgPool) {
    let (addr, _) = serve_slow_checks(pool.clone()).await;
    let state = common::ws_state(pool);
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, text, _, code) = server(&mut owner, "Notice").await;
    join(&mut member, &code).await;
    let uid: Uuid = member.user_id().parse().unwrap();
    let mut ws = connect(addr, &member).await;
    subscribe(&mut ws, sid, text).await;
    let response = owner
        .send(
            Method::POST,
            &format!("/api/servers/{sid}/kick"),
            Some(json!({"user_id":uid})),
        )
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{}", response.body);
    // No frame from either side in between: `until` waits at most `ws::WAIT`.
    until(&mut ws, |f| {
        f["op"] == "err" && f["e"] == "not_found" && f["s"] == sid.to_string()
    })
    .await;
}

/// Logout on another API process closes an idle socket of that session at
/// once, with nothing published on its topics.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn logout_on_another_process_closes_an_idle_socket_without_waiting(pool: PgPool) {
    let (addr, _) = serve_slow_checks(pool.clone()).await;
    let state = common::ws_state(pool);
    let mut owner = register(&state, "owner").await;
    let (sid, text, _, _) = server(&mut owner, "Logout").await;
    let mut ws = connect(addr, &owner).await;
    subscribe(&mut ws, sid, text).await;
    assert_eq!(
        owner
            .send(Method::POST, "/api/auth/logout", None)
            .await
            .status,
        StatusCode::OK
    );
    closed_without_events(&mut ws).await;
}

/// A WebSocket Ping and its Pong: the socket is up, and its check passed.
async fn ping(ws: &mut Ws) {
    ws.send(Message::Ping(Default::default())).await.unwrap();
    tokio::time::timeout(ws::WAIT, async {
        while !ws.next().await.expect("ws open").unwrap().is_pong() {}
    })
    .await
    .expect("pong");
}

/// An idle client's heartbeat asks the database nothing: with its session
/// row locked, a frame that is checked ends the socket after a second.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_heartbeat_does_not_wait_for_the_session_row(pool: PgPool) {
    let (addr, state) = serve_slow_checks(pool.clone()).await;
    // In no server: a delivered event, such as its own presence, would be
    // checked too.
    let client = register(&state, "idle").await;
    let mut ws = connect(addr, &client).await;
    ping(&mut ws).await;

    let mut lock = pool.begin().await.unwrap();
    let locked = sqlx::query("SELECT 1 FROM sessions WHERE user_id = $1::uuid FOR UPDATE")
        .bind(client.user_id())
        .fetch_all(&mut *lock)
        .await
        .unwrap();
    assert_eq!(locked.len(), 1);
    send(&mut ws, json!({"op":"h"})).await;
    let ended = tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(Ok(message)) = ws.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await;
    assert!(ended.is_err(), "the heartbeat waited for the session row");
    lock.rollback().await.unwrap();
    ping(&mut ws).await;
}

/// The guard behind the test above: heartbeats must not put off the 10 s
/// backstop, or a session whose revocation notice was lost would live for as
/// long as its client sends them. Deleting the row by SQL sends no notice.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn heartbeats_do_not_keep_a_session_whose_revocation_notice_was_lost(pool: PgPool) {
    let (addr, state) = serve_slow_checks(pool.clone()).await;
    let owner = register(&state, "owner").await;
    let (mut sink, mut stream) = connect(addr, &owner).await.split();
    let deleted = sqlx::query("DELETE FROM sessions WHERE user_id = $1::uuid")
        .bind(owner.user_id())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(deleted.rows_affected(), 1);

    let mut beat = tokio::time::interval(Duration::from_secs(1));
    // Well before the server's own beat at 40 s, which checks too.
    let code = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            tokio::select! {
                // The socket may be closing already; then the next read ends.
                _ = beat.tick() => drop(sink.send(Message::text(r#"{"op":"h"}"#)).await),
                message = stream.next() => match message {
                    Some(Ok(Message::Close(frame))) => return frame.map(|f| u16::from(f.code)),
                    Some(Ok(_)) => {}
                    Some(Err(_)) | None => return None,
                },
            }
        }
    })
    .await
    .expect("the backstop ends the socket although heartbeats keep coming");
    assert_eq!(code, Some(4401));
}

/// Disabled as if the operator's session cleanup never ran (#694): the rows
/// stay, so only the account's `disabled_at` ends what they hold open.
async fn disable_leaving_sessions(pool: &PgPool, client: &Client) {
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1::uuid")
        .bind(client.user_id())
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_disabled_accounts_socket_closes_on_its_next_frame(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let (sid, text, _, _) = server(&mut owner, "Disabled").await;
    let mut ws = connect(addr, &owner).await;
    subscribe(&mut ws, sid, text).await;
    disable_leaving_sessions(&pool, &owner).await;
    send(&mut ws, json!({"op":"s", "s":sid, "c":text})).await;
    publish(&state, sid, text).await;
    closed_without_events(&mut ws).await;
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_disabled_accounts_media_lease_is_not_renewed(pool: PgPool) {
    let state = common::ws_state(pool.clone());
    let mut owner = register(&state, "owner").await;
    let (_, _, voice, _) = server(&mut owner, "Disabled lease").await;
    let ticket = claim(&mut owner, voice).await;
    let key = session_authority_key(ticket["auth"]["session"].as_str().unwrap());
    assert_eq!(
        redis_get(key.clone()).await.as_deref(),
        Some(owner.user_id())
    );
    disable_leaving_sessions(&pool, &owner).await;
    tokio::time::timeout(Duration::from_secs(4), async {
        while redis_get(key.clone()).await.is_some() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("lease expires once the account is disabled");
}

async fn talk_in(owner: &mut Client, room: Uuid, roles: Value) {
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/channels/{room}"),
            Some(json!({ "send_role_ids": roles })),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
}

/// GEL-92: a change of a voice room's "who speaks" list that takes speaking
/// away cuts the seat and voids the ticket, as losing `speak` does; a grant,
/// or a change that leaves the member speaking, cuts nothing.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_speaking_in_a_voice_room_revokes_voice(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Stage").await;
    join(&mut member, &code).await;
    let speakers = role(&mut owner, sid, "Sprecher", json!([])).await;
    let hosts = role(&mut owner, sid, "Moderation", json!([])).await;
    set_roles(&mut owner, sid, member.user_id(), json!([speakers])).await;
    talk_in(&mut owner, voice, json!([speakers])).await;
    let key = member_authority_key(sid, member.user_id().parse().unwrap());
    let mut ws = connect(addr, &member).await;
    voice_join(&mut ws, sid, voice).await;
    let old = claim(&mut member, voice).await;
    assert_eq!(old["a"], true);

    for kept in [json!([speakers, hosts]), json!([])] {
        talk_in(&mut owner, voice, kept.clone()).await;
        assert_eq!(
            state.gateway.voice_snapshot(sid).await.unwrap().len(),
            1,
            "{kept}"
        );
        assert_eq!(
            redis_get(key.clone()).await.as_deref(),
            old["auth"]["member"].as_str(),
            "{kept}"
        );
    }

    talk_in(&mut owner, voice, json!([hosts])).await;
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
    assert_ne!(
        redis_get(key).await.as_deref(),
        old["auth"]["member"].as_str()
    );
    // Back in, as a listener.
    voice_join(&mut ws, sid, voice).await;
    assert_eq!(claim(&mut member, voice).await["a"], false);
}

/// GEL-92: a seat on another API process that sends the microphone leaves
/// when the room's list takes speaking away; the recheck notice reaches it,
/// and the media connection of the old ticket was voided by the authority.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_speaking_on_another_process_leaves_a_speaking_seat(pool: PgPool) {
    let (addr, _) = serve_slow_checks(pool.clone()).await;
    let state = common::ws_state(pool);
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, text, voice, code) = server(&mut owner, "Stage").await;
    join(&mut member, &code).await;
    let speakers = role(&mut owner, sid, "Sprecher", json!([])).await;
    let nobody = role(&mut owner, sid, "Niemand", json!([])).await;
    set_roles(&mut owner, sid, member.user_id(), json!([speakers])).await;
    talk_in(&mut owner, voice, json!([speakers])).await;
    let mut ws = connect(addr, &member).await;
    subscribe(&mut ws, sid, text).await;
    voice_join(&mut ws, sid, voice).await;
    send(
        &mut ws,
        json!({"op":"sig","t":"p","s":sid,"c":voice,"k":"a"}),
    )
    .await;
    until(&mut ws, |f| {
        f["op"] == "sig" && f["t"] == "p" && f["k"] == "a"
    })
    .await;

    talk_in(&mut owner, voice, json!([nobody])).await;
    let left = until(&mut ws, |f| f["op"] == "sig" && f["t"] == "l").await;
    assert_eq!(left["u"], member.user_id(), "{left}");
    assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
}

/// GEL-103: taking `view_channels` away, from "Alle Mitglieder" or from the
/// role that gave it, leaves the voice seat, voids the ticket's authority
/// and stops the text channel's events at once, though every voice flag
/// stays.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn losing_view_channels_leaves_voice_and_the_channels(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, text, voice, code) = server(&mut owner, "Blind").await;
    join(&mut member, &code).await;
    let key = member_authority_key(sid, member.user_id().parse().unwrap());
    let sight = role(&mut owner, sid, "Sicht", json!(["view_channels"])).await;
    let mut ws = connect(addr, &member).await;

    let seated = async |ws: &mut Ws, member: &mut Client| {
        subscribe(ws, sid, text).await;
        voice_join(ws, sid, voice).await;
        claim(member, voice).await["auth"]["member"].clone()
    };
    let cut = async |ws: &mut Ws, old: &Value| {
        assert!(state.gateway.voice_snapshot(sid).await.unwrap().is_empty());
        assert_ne!(redis_get(key.clone()).await.as_deref(), old.as_str());
        publish(&state, sid, text).await;
        let leaked = ws::within(ws, Duration::from_secs(1), |f| {
            f["op"] == "e" && f["c"] == text.to_string()
        })
        .await;
        assert_eq!(leaked, None, "event in a channel out of sight");
    };

    let old = seated(&mut ws, &mut member).await;
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/servers/{sid}"),
            Some(json!({"member_permissions": [
                "create_invites", "send_messages", "send_files", "add_reactions",
                "embed_links", "read_history", "join_voice", "speak", "camera",
                "voice_activity", "go_live",
            ]})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    cut(&mut ws, &old).await;

    set_roles(&mut owner, sid, member.user_id(), json!([sight])).await;
    let old = seated(&mut ws, &mut member).await;
    let res = owner
        .send(
            Method::PATCH,
            &format!("/api/roles/{sight}"),
            Some(json!({"permissions": []})),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    cut(&mut ws, &old).await;
}

async fn redis_set(key: String, value: &str) {
    let mut redis = redis::Client::open(common::redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap();
    redis::cmd("SET")
        .arg(key)
        .arg(value)
        .arg("EX")
        .arg(600)
        .query_async(&mut redis)
        .await
        .unwrap()
}

/// Writes down whose speaking the server checks, for [`checked`].
async fn log_checks(pool: &PgPool) {
    sqlx::raw_sql(
        "CREATE TABLE checked (user_id UUID); \
         ALTER FUNCTION channel_talks_to(UUID, UUID) RENAME TO channel_talks_to_unlogged; \
         CREATE FUNCTION channel_talks_to(p_channel UUID, p_user UUID) RETURNS BOOLEAN \
         LANGUAGE sql VOLATILE AS $$ \
             INSERT INTO checked VALUES (p_user); \
             SELECT channel_talks_to_unlogged(p_channel, p_user) $$;",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Everyone checked since [`log_checks`] but `owner`, by ID.
async fn checked(pool: &PgPool, owner: &Client) -> Vec<Uuid> {
    let mut users: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT user_id FROM checked WHERE user_id <> $1")
            .bind(owner.user_id().parse::<Uuid>().unwrap())
            .fetch_all(pool)
            .await
            .unwrap();
    users.sort_unstable();
    users
}

/// GEL-846: on a server with many members an access change checks the voice
/// rooms of those in voice alone, while it holds the server's lock. Someone
/// who was in voice once does not count, and their authority is gone.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_access_change_checks_only_who_is_in_voice(pool: PgPool) {
    let (addr, state) = common::serve_ws(pool.clone()).await;
    let mut owner = register(&state, "owner").await;
    let (sid, _, voice, code) = server(&mut owner, "Big").await;
    let mut seated = register(&state, "seated").await;
    let mut ticket = register(&state, "ticket").await;
    let mut once = register(&state, "once").await;
    for member in [&mut seated, &mut ticket, &mut once] {
        join(member, &code).await;
    }
    sqlx::query(
        "WITH new AS (INSERT INTO users (email, name, username, password_hash) \
             SELECT 'idle' || n || '@example.test', 'idle' || n, 'idle' || n, 'unused' \
             FROM generate_series(1, 40) n RETURNING id) \
         INSERT INTO server_members (server_id, user_id) SELECT $1, id FROM new",
    )
    .bind(sid)
    .execute(&pool)
    .await
    .unwrap();
    let mut ws = connect(addr, &seated).await;
    voice_join(&mut ws, sid, voice).await;
    claim(&mut ticket, voice).await;
    let key = |member: &Client| member_authority_key(sid, member.user_id().parse().unwrap());
    redis_set(key(&once), &Uuid::new_v4().to_string()).await;

    log_checks(&pool).await;
    let mute = json!({"member_permissions": ["view_channels", "send_messages", "join_voice"]});
    let res = owner
        .send(Method::PATCH, &format!("/api/servers/{sid}"), Some(mute))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let checked = checked(&pool, &owner).await;
    let mut in_voice: Vec<Uuid> = [&seated, &ticket]
        .map(|member| member.user_id().parse().unwrap())
        .to_vec();
    in_voice.sort_unstable();
    assert_eq!(checked, in_voice);
    assert_eq!(redis_get(key(&once)).await, None);
}

/// GEL-846: a Redis that answers slower than an access change waits for it
/// does not hold up the server. The change stops asking who is in voice,
/// checks everyone and goes through; whoever is in voice keeps their call.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn an_access_change_does_not_wait_for_a_slow_redis(pool: PgPool) {
    let redis = common::slow_redis::SlowRedis::start().await;
    let state = common::ws_state(pool.clone());
    let slow = common::ws_state_with(pool.clone(), &[("REDIS_URL", redis.url.clone())]);
    let mut owner = register(&state, "owner").await;
    let mut talker = register(&state, "talker").await;
    let mut idle = register(&state, "idle").await;
    let (sid, _, voice, code) = server(&mut owner, "Slow").await;
    join(&mut talker, &code).await;
    join(&mut idle, &code).await;
    let old = claim(&mut talker, voice).await;
    let mut slow_owner = Client::with_state(slow.clone());
    slow_owner.jar = owner.jar.clone();
    slow_owner.csrf = owner.csrf.clone();
    log_checks(&pool).await;

    // Slower than the change waits, but no failure: Redis does answer.
    redis.delay(slow.voice_lookup_wait * 2);
    let more = json!({"member_permissions": [
        "view_channels", "send_messages", "send_files", "join_voice", "speak", "camera",
        "voice_activity", "go_live", "manage_channels",
    ]});
    let res = slow_owner
        .send(Method::PATCH, &format!("/api/servers/{sid}"), Some(more))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);

    let mut everyone: Vec<Uuid> = [&talker, &idle]
        .map(|member| member.user_id().parse().unwrap())
        .to_vec();
    everyone.sort_unstable();
    assert_eq!(checked(&pool, &owner).await, everyone);
    let key = member_authority_key(sid, talker.user_id().parse().unwrap());
    assert_eq!(
        redis_get(key).await.as_deref(),
        old["auth"]["member"].as_str()
    );
}

/// A ticket asked for while an access change runs is refused or void after
/// it, whichever comes first: the change does not know of a ticket that is
/// not given out yet, so the server's lock has to keep the two apart.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_ticket_asked_for_during_an_access_change_does_not_outlive_it(pool: PgPool) {
    let state = common::ws_state(pool);
    let mut owner = register(&state, "owner").await;
    let mut member = register(&state, "member").await;
    let (sid, _, voice, code) = server(&mut owner, "Race").await;
    join(&mut member, &code).await;
    let base = json!({"member_permissions": ["view_channels"]});
    let res = owner
        .send(Method::PATCH, &format!("/api/servers/{sid}"), Some(base))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let rid = role(&mut owner, sid, "Voice", json!(["join_voice"])).await;
    let ticket = format!("/api/channels/{voice}/media-ticket");
    let key = member_authority_key(sid, member.user_id().parse().unwrap());
    for round in 0..20 {
        set_roles(&mut owner, sid, member.user_id(), json!([rid])).await;
        let id = member.user_id().to_owned();
        let asked = async {
            tokio::time::sleep(Duration::from_millis(round / 2)).await;
            member.send(Method::POST, &ticket, None).await
        };
        let ((), res) = tokio::join!(set_roles(&mut owner, sid, &id, json!([])), asked);
        if res.status != StatusCode::OK {
            assert_eq!(res.status, StatusCode::FORBIDDEN, "{}", res.body);
            continue;
        }
        let code = res.body["ticket"].as_str().unwrap();
        let raw = redis_get(gelabber_shared::ticket::redis_key(code)).await;
        let ticket: Value = serde_json::from_str(&raw.unwrap()).unwrap();
        assert_ne!(
            redis_get(key.clone()).await.as_deref(),
            ticket["auth"]["member"].as_str(),
            "round {round}"
        );
    }
}

/// What every member but the owner may do in voice: flags, rooms they see,
/// rooms they may speak in.
type VoiceAccess = Vec<(Uuid, i32, Vec<Uuid>, Vec<Uuid>)>;

async fn voice_access(pool: &PgPool, sid: Uuid) -> VoiceAccess {
    sqlx::query_as(
        "SELECT m.user_id, server_member_call_bits(m.server_id, m.user_id), \
             ARRAY(SELECT c.id FROM channels c WHERE c.server_id = $1 AND c.kind = 'voice' \
                      AND channel_visible_to(c.id, m.user_id)), \
             ARRAY(SELECT c.id FROM channels c WHERE c.server_id = $1 AND c.kind = 'voice' \
                      AND channel_talks_to(c.id, m.user_id)) \
         FROM server_members m JOIN servers s ON s.id = m.server_id \
         WHERE m.server_id = $1 AND m.user_id <> s.owner_id ORDER BY m.user_id",
    )
    .bind(sid)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Who lost a flag voice needs, sight of a voice room, or with `speak` the
/// right to speak in one.
fn lost_voice(before: &VoiceAccess, after: &VoiceAccess) -> Vec<Uuid> {
    const SPEAK: i32 = 16384;
    const VOICE: i32 = 16 | 32 | SPEAK | 32768;
    let gone = |was: &[Uuid], now: &[Uuid]| was.iter().any(|room| !now.contains(room));
    std::iter::zip(before, after)
        .filter(
            |((_, bits, sees, talks), (_, bits_now, sees_now, talks_now))| {
                bits & !bits_now & VOICE != 0
                    || gone(sees, sees_now)
                    || (bits & SPEAK != 0 && gone(talks, talks_now))
            },
        )
        .map(|((user, ..), _)| *user)
        .collect()
}

/// GEL-846: on random servers, random access changes cut exactly those whom
/// a check of every member against every voice room says lost something, be
/// they seated or only connected to media. Nothing given out before works
/// for anyone else who lost access.
#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn random_access_changes_cut_whom_a_check_of_everyone_finds(pool: PgPool) {
    use rand::{RngExt, SeedableRng};
    // Every kind of change below twice.
    const ROUNDS: u64 = 16;
    const FLAGS: [&str; 7] = [
        "administrator",
        "view_channels",
        "join_voice",
        "speak",
        "camera",
        "go_live",
        "send_messages",
    ];
    let state = common::ws_state_with(pool.clone(), &[("API_RATE_API_PER_MIN", "0".into())]);
    let mut owner = register(&state, "owner").await;
    let owner_id: Uuid = owner.user_id().parse().unwrap();
    let mut cuts = 0;
    let mut kept = 0;
    for round in 0..ROUNDS {
        let mut rng = rand::rngs::StdRng::seed_from_u64(round);
        let (sid, ..) = server(&mut owner, "Random").await;
        let mut rooms: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO channels (server_id, name, kind, position) \
             SELECT $1, 'raum' || n, 'voice', 100 + n FROM generate_series(1, 3) n RETURNING id",
        )
        .bind(sid)
        .fetch_all(&pool)
        .await
        .unwrap();
        rooms.sort_unstable();
        // Thirds: seated, connected to media alone, once in voice.
        let members: Vec<Uuid> = sqlx::query_scalar(
            "WITH new AS (INSERT INTO users (email, name, username, password_hash) \
                 SELECT $2 || n || '@example.test', $2 || n, $2 || n, 'unused' \
                 FROM generate_series(1, 12) n RETURNING id), \
             joined AS (INSERT INTO server_members (server_id, user_id, joined_at) \
                 SELECT $1, id, now() - random() * interval '20 minutes' FROM new) \
             SELECT id FROM new",
        )
        .bind(sid)
        .bind(format!("m{round}x"))
        .fetch_all(&pool)
        .await
        .unwrap();
        let mut roles = Vec::new();
        for n in 0..4 {
            let flags: Vec<&str> = FLAGS
                .into_iter()
                .filter(|flag| rng.random_bool(if *flag == "administrator" { 0.1 } else { 0.4 }))
                .collect();
            roles.push(role(&mut owner, sid, &format!("Rolle {n}"), json!(flags)).await);
        }
        let flags: i32 = [16, 32, 16384, 32768, 131072]
            .into_iter()
            .filter(|_| rng.random_bool(0.7))
            .sum();
        sqlx::query(
            "UPDATE servers SET member_permissions = $2, afk_channel_id = $3 WHERE id = $1",
        )
        .bind(sid)
        .bind(flags)
        .bind(rng.random_bool(0.3).then_some(rooms[0]))
        .execute(&pool)
        .await
        .unwrap();
        for member in &members {
            for role in roles.iter().filter(|_| rng.random_bool(0.35)) {
                sqlx::query("INSERT INTO server_member_roles (server_id, user_id, role_id) VALUES ($1, $2, $3)")
                    .bind(sid).bind(member).bind(role).execute(&pool).await.unwrap();
            }
            if rng.random_bool(0.15) {
                sqlx::query("INSERT INTO server_timeouts (server_id, user_id, until) VALUES ($1, $2, now() + interval '1 hour')")
                    .bind(sid).bind(member).execute(&pool).await.unwrap();
            }
        }
        if rng.random_bool(0.3) {
            sqlx::query("INSERT INTO server_safety (server_id, wait_minutes) VALUES ($1, 10)")
                .bind(sid)
                .execute(&pool)
                .await
                .unwrap();
        }
        for room in &rooms {
            for (table, flag) in [
                ("channel_roles", "limited"),
                ("channel_send_roles", "send_limited"),
            ] {
                if rng.random_bool(0.5) {
                    continue;
                }
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE channels SET {flag} = true WHERE id = $1"
                )))
                .bind(room)
                .execute(&pool)
                .await
                .unwrap();
                for role in roles.iter().filter(|_| rng.random_bool(0.5)) {
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "INSERT INTO {table} (server_id, channel_id, role_id) VALUES ($1, $2, $3)"
                    )))
                    .bind(sid)
                    .bind(room)
                    .bind(role)
                    .execute(&pool)
                    .await
                    .unwrap();
                }
            }
            for member in members.iter().filter(|_| rng.random_bool(0.2)) {
                sqlx::query("INSERT INTO channel_access_members (server_id, channel_id, user_id) SELECT $1, $2, $3 FROM channels WHERE id = $2 AND limited")
                    .bind(sid).bind(room).bind(member).execute(&pool).await.unwrap();
            }
        }

        let nonce = Uuid::new_v4().to_string();
        let mut receivers = Vec::new();
        for (n, user) in members.iter().chain([&owner_id]).enumerate() {
            redis_set(member_authority_key(sid, *user), &nonce).await;
            if n % 3 == 0 {
                let (tx, rx) = tokio::sync::mpsc::channel(64);
                receivers.push(rx);
                let conn = state.gateway.attach(*user, tx).await;
                let room = rooms[rng.random_range(0..rooms.len())];
                (state.gateway.join_voice(conn, *user, sid, room))
                    .await
                    .unwrap();
            } else if n % 3 == 1 {
                let raw = session::create(&pool, *user, Duration::from_secs(3600), Device::UNKNOWN)
                    .await
                    .unwrap();
                let key = session::fingerprint(&gelabber_api::token::hash(&raw));
                redis_set(media_demand_key(&key), "1").await;
            }
        }

        let mut some = |ids: &[Uuid]| -> Vec<Uuid> {
            let mut ids = ids.to_vec();
            ids.retain(|_| rng.random_bool(0.4));
            ids
        };
        let (some_roles, more_roles, some_members) = (some(&roles), some(&roles), some(&members));
        let pick = |n: usize| (round as usize / 8) % n;
        let (method, path, body) = match round % 8 {
            0 => (
                Method::PATCH,
                format!("/api/roles/{}", roles[pick(4)]),
                json!({"permissions": ["send_messages"]}),
            ),
            1 => (
                Method::DELETE,
                format!("/api/roles/{}", roles[pick(4)]),
                json!({}),
            ),
            2 => (
                Method::PUT,
                format!("/api/servers/{sid}/members/{}/roles", members[pick(12)]),
                json!({"role_ids": some_roles}),
            ),
            3 => (
                Method::PATCH,
                format!("/api/channels/{}", rooms[pick(3)]),
                json!({"role_ids": some_roles, "member_ids": some_members}),
            ),
            4 => (
                Method::PATCH,
                format!("/api/channels/{}", rooms[pick(3)]),
                json!({"send_role_ids": more_roles}),
            ),
            5 => (
                Method::PATCH,
                format!("/api/servers/{sid}"),
                json!({"member_permissions": ["view_channels", "join_voice"]}),
            ),
            6 => (
                Method::PUT,
                format!("/api/servers/{sid}/members/{}/timeout", members[pick(12)]),
                json!({"seconds": 3600}),
            ),
            _ => (
                Method::PUT,
                format!("/api/servers/{sid}/safety"),
                json!({"mention_limit": null, "blocked_name_words": [], "wait_minutes": 10, "min_account_age_days": null}),
            ),
        };
        let before = voice_access(&pool, sid).await;
        let res = owner.send(method, &path, Some(body)).await;
        assert!(
            res.status.is_success(),
            "round {round} {path}: {}",
            res.body
        );
        let lost = lost_voice(&before, &voice_access(&pool, sid).await);

        for (n, user) in members.iter().chain([&owner_id]).enumerate() {
            let cut = lost.contains(user);
            let valid =
                redis_get(member_authority_key(sid, *user)).await.as_deref() == Some(&*nonce);
            let place = format!("round {round}, member {n}, {path}");
            if n % 3 == 0 {
                let seats = state.gateway.voice_channels_of(sid, *user).await.unwrap();
                assert_eq!(seats.is_empty(), cut, "{place}: seat");
            }
            if n % 3 == 2 {
                assert!(!(cut && valid), "{place}: old authority");
            } else {
                assert_eq!(valid, !cut, "{place}: authority");
                *if cut { &mut cuts } else { &mut kept } += 1;
            }
        }
    }
    assert!(cuts > 10 && kept > 10, "{cuts} cut, {kept} kept");
}
