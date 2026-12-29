//! The call in a voice channel (GEL-162): since when people sit there, and
//! the status line they set for it. Both live in Redis, for every API
//! process, and end with the last person.

use crate::common;
use crate::voice_moderation::{Team, join, seated, team};

use std::time::Duration;

use gelabber_api::gateway::protocol::{CallEntry, Moderated, ServerFrame};
use gelabber_api::gateway::{ConnId, Gateway, STATUS_CHANGES, StatusChange};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

use common::redis_url;
use common::ws::{Ws, connect, send, until};

fn gateway() -> Gateway {
    Gateway::new(
        redis::Client::open(redis_url()).unwrap(),
        8,
        Duration::from_secs(10),
        Duration::from_secs(2),
    )
}

async fn redis_conn() -> redis::aio::MultiplexedConnection {
    redis::Client::open(redis_url())
        .unwrap()
        .get_multiplexed_async_connection()
        .await
        .unwrap()
}

/// Once Redis' clock has passed `ms`, so that what begins now differs.
async fn after(ms: u64) {
    let mut redis = redis_conn().await;
    loop {
        let (s, us): (u64, u64) = redis::cmd("TIME").query_async(&mut redis).await.unwrap();
        if s * 1000 + us / 1000 > ms {
            return;
        }
        tokio::task::yield_now().await;
    }
}

/// A voice channel of a server without a database.
struct Room {
    s: Uuid,
    c: Uuid,
}

impl Room {
    fn new() -> Self {
        Self {
            s: Uuid::new_v4(),
            c: Uuid::new_v4(),
        }
    }
    async fn sit(&self, g: &Gateway, u: Uuid) -> ConnId {
        let (tx, _rx) = mpsc::channel::<ServerFrame>(128);
        let (id, _) = g.attach_session(u, Uuid::new_v4().to_string(), tx).await;
        g.seat_voice(id, u, self.s, self.c, false, Moderated::default(), None)
            .await
            .unwrap();
        id
    }
    async fn leave(&self, g: &Gateway, id: ConnId, u: Uuid) {
        g.leave_voice(id, u, self.s, self.c).await.unwrap();
    }
    async fn call(&self, g: &Gateway) -> Option<CallEntry> {
        let calls = g.voice_roster(self.s).await.unwrap().calls;
        calls.into_iter().find(|call| call.c == self.c)
    }
    async fn since(&self, g: &Gateway) -> u64 {
        self.call(g).await.unwrap().since.unwrap()
    }
    async fn status(&self, g: &Gateway, u: Uuid, text: &str) -> StatusChange {
        g.set_voice_status(u, self.s, self.c, Some(text.into()), false)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_call_counts_from_the_first_person_until_the_channel_is_empty() {
    let (one, two) = (gateway(), gateway());
    let room = Room::new();
    let (ada, bob) = (Uuid::new_v4(), Uuid::new_v4());
    let a = room.sit(&one, ada).await;
    let since = room.since(&two).await;

    // It goes on as people change, on another API process too.
    after(since).await;
    let b = room.sit(&two, bob).await;
    assert_eq!(room.status(&two, bob, "Film").await, StatusChange::Done);
    room.leave(&one, a, ada).await;
    one.refresh_voice(a).await.unwrap();
    two.refresh_voice(b).await.unwrap();
    let call = room.call(&one).await.unwrap();
    assert_eq!(
        (call.since, call.status.as_deref()),
        (Some(since), Some("Film"))
    );

    room.leave(&two, b, bob).await;
    assert_eq!(room.call(&one).await, None);
    let a = room.sit(&one, ada).await;
    let call = room.call(&two).await.unwrap();
    assert!(call.since.unwrap() > since);
    assert_eq!(call.status, None, "the status went with the call");
    one.detach(a).await;
}

/// Alone in the call, a lost connection is no leave for the one it belongs
/// to. For someone else the channel was empty.
#[tokio::test]
async fn a_dropped_connection_comes_back_to_its_call() {
    let g = gateway();
    let room = Room::new();
    let (ada, bob) = (Uuid::new_v4(), Uuid::new_v4());
    let a = room.sit(&g, ada).await;
    room.status(&g, ada, "Film").await;
    let call = room.call(&g).await;
    g.detach(a).await;
    assert_eq!(room.call(&g).await, None, "nobody is there meanwhile");
    after(call.as_ref().unwrap().since.unwrap()).await;
    let a = room.sit(&g, ada).await;
    assert_eq!(room.call(&g).await, call);

    g.detach(a).await;
    let b = room.sit(&g, bob).await;
    let next = room.call(&g).await.unwrap();
    assert!(next.since > call.unwrap().since);
    assert_eq!(next.status, None);
    g.detach(b).await;
}

/// No duration rather than a wrong one.
#[tokio::test]
async fn a_start_time_redis_lost_stays_unknown_until_the_channel_is_empty() {
    let g = gateway();
    let room = Room::new();
    let (ada, bob) = (Uuid::new_v4(), Uuid::new_v4());
    let a = room.sit(&g, ada).await;
    let gone: i64 = redis::cmd("DEL")
        .arg(format!("gb:voice:call:{}", room.c))
        .query_async(&mut redis_conn().await)
        .await
        .unwrap();
    assert_eq!(gone, 1);
    g.refresh_voice(a).await.unwrap();
    let b = room.sit(&g, bob).await;
    assert_eq!(room.call(&g).await, None);
    // A status needs no start time.
    room.status(&g, bob, "Film").await;
    let call = room.call(&g).await.unwrap();
    assert_eq!((call.since, call.status.as_deref()), (None, Some("Film")));

    room.leave(&g, a, ada).await;
    room.leave(&g, b, bob).await;
    let a = room.sit(&g, ada).await;
    room.since(&g).await;
    g.detach(a).await;
}

fn status(sid: Uuid, room: Uuid, text: Option<&str>) -> Value {
    let mut frame = json!({"op": "vst", "s": sid, "c": room});
    if let Some(text) = text {
        frame["text"] = json!(text);
    }
    frame
}

/// Sends a `vst` and waits for what comes of it: the change or the refusal.
async fn set(ws: &mut Ws, frame: Value) -> Value {
    send(ws, frame).await;
    until(ws, |f| f["op"] == "vst" || f["op"] == "err").await
}

fn refused(code: &str, sid: Uuid, room: Uuid) -> Value {
    json!({"op": "err", "e": code, "r": "voice_status", "s": sid, "c": room})
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn people_in_the_channel_set_its_status_and_moderators_clear_it(pool: PgPool) {
    let Team {
        ada,
        bob,
        cara,
        sid,
        lounge,
        text,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool.clone()).await;
    // Ada, the owner, and Cara look on from the text channel, Cara at
    // another API process.
    let (other, _state) = common::serve_ws(pool).await;
    let mut ada_ws = connect(addr, &ada).await;
    let mut cara_ws = connect(other, &cara).await;
    for ws in [&mut ada_ws, &mut cara_ws] {
        send(ws, json!({"op": "s", "s": sid, "c": text})).await;
        until(ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    }
    let mut bob_ws = seated(addr, &bob, sid, lounge).await;

    let film = status(sid, lounge, Some("Film 🎬"));
    assert_eq!(
        set(&mut bob_ws, status(sid, lounge, Some("  Film 🎬 "))).await,
        film
    );
    assert_eq!(until(&mut ada_ws, |f| f["op"] == "vst").await, film);
    assert_eq!(until(&mut cara_ws, |f| f["op"] == "vst").await, film);
    // Whoever subscribes later reads it with the start of the call.
    let mut late = connect(other, &cara).await;
    send(&mut late, json!({"op": "s", "s": sid, "c": text})).await;
    let roster = until(&mut late, |f| f["op"] == "sig" && f["t"] == "r").await;
    let call = &roster["calls"][0];
    assert_eq!(
        (&call["c"], &call["status"]),
        (&json!(lounge), &json!("Film 🎬"))
    );
    assert!(call["since"].is_u64(), "{roster}");

    // From outside nobody sets one, and only moderators clear it.
    let forbidden = refused("forbidden", sid, lounge);
    for ws in [&mut ada_ws, &mut cara_ws] {
        assert_eq!(set(ws, status(sid, lounge, Some("Pause"))).await, forbidden);
    }
    let cleared = status(sid, lounge, None);
    assert_eq!(set(&mut cara_ws, cleared.clone()).await, forbidden);
    assert_eq!(set(&mut ada_ws, cleared.clone()).await, cleared);
    assert_eq!(until(&mut bob_ws, |f| f["op"] == "vst").await, cleared);

    // One line of at most 100 characters, in a voice channel.
    let longest = "ü".repeat(100);
    for bad in [format!("{longest}ü"), "zwei\nZeilen".into()] {
        assert_eq!(
            set(&mut bob_ws, status(sid, lounge, Some(&bad))).await,
            refused("bad_request", sid, lounge)
        );
    }
    assert_eq!(
        set(&mut bob_ws, status(sid, text, Some("Film"))).await,
        refused("bad_request", sid, text)
    );
    assert_eq!(
        set(&mut bob_ws, status(sid, lounge, Some(&longest))).await["text"],
        json!(longest)
    );

    // It goes with the last person, and the next call has none.
    send(
        &mut bob_ws,
        json!({"op": "sig", "t": "l", "s": sid, "c": lounge}),
    )
    .await;
    until(&mut ada_ws, |f| f["op"] == "sig" && f["t"] == "l").await;
    join(&mut bob_ws, &bob, sid, lounge).await;
    let mut late = connect(other, &cara).await;
    send(&mut late, json!({"op": "s", "s": sid, "c": text})).await;
    let roster = until(&mut late, |f| f["op"] == "sig" && f["t"] == "r").await;
    assert!(roster["calls"][0].get("status").is_none(), "{roster}");
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_channels_status_changes_five_times_a_minute(pool: PgPool) {
    let Team {
        ada,
        bob,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    let mut bob_ws = seated(addr, &bob, sid, lounge).await;
    for n in 0..STATUS_CHANGES {
        // The same again is no change.
        for _ in 0..2 {
            send(
                &mut ada_ws,
                status(sid, lounge, Some(&format!("Runde {n}"))),
            )
            .await;
        }
        until(&mut ada_ws, |f| f["op"] == "vst").await;
    }
    // The limit is the channel's, not a person's.
    assert_eq!(
        until_refused(&mut bob_ws, status(sid, lounge, Some("Noch eine"))).await,
        refused("rate_limited", sid, lounge)
    );
    // What stands there can still go.
    let cleared = status(sid, lounge, None);
    send(&mut bob_ws, cleared.clone()).await;
    until(&mut ada_ws, |f| *f == cleared).await;
}

/// The refusal of `frame`, past the changes the socket hears of meanwhile.
async fn until_refused(ws: &mut Ws, frame: Value) -> Value {
    send(ws, frame).await;
    until(ws, |f| f["op"] == "err").await
}
