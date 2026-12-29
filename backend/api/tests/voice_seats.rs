//! The seats of a voice channel's room view (GEL-205): everyone gets one on
//! joining, moves to a free one, and all see the same.

use crate::common;
use crate::voice_moderation::{Team, join, seated, team};

use std::collections::HashMap;
use std::time::Duration;

use gelabber_api::gateway::protocol::{Moderated, ServerFrame};
use gelabber_api::gateway::{ConnId, Gateway, ROOM_SEATS, SEAT_CHANGES, SeatChange};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::mpsc;
use uuid::Uuid;

use common::redis_url;
use common::ws::{connect, send, until};

fn gateway() -> Gateway {
    Gateway::new(
        redis::Client::open(redis_url()).unwrap(),
        8,
        Duration::from_secs(10),
        Duration::from_secs(2),
    )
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
    async fn take(&self, g: &Gateway, u: Uuid, seat: u8) -> SeatChange {
        g.take_room_seat(u, self.s, self.c, seat).await.unwrap()
    }
    async fn seats(&self, g: &Gateway) -> HashMap<Uuid, Option<u8>> {
        let rows = g.voice_snapshot(self.s).await.unwrap();
        rows.into_iter().map(|row| (row.u, row.seat)).collect()
    }
    async fn seat(&self, g: &Gateway, u: Uuid) -> Option<u8> {
        self.seats(g).await[&u]
    }
}

#[tokio::test]
async fn whoever_joins_gets_the_lowest_free_seat() {
    let (one, two) = (gateway(), gateway());
    let room = Room::new();
    let [ada, bob, cara] = [(); 3].map(|()| Uuid::new_v4());
    let a = room.sit(&one, ada).await;
    let b = room.sit(&two, bob).await;
    let c = room.sit(&one, cara).await;
    assert_eq!(
        room.seats(&two).await,
        HashMap::from([(ada, Some(0)), (bob, Some(1)), (cara, Some(2))])
    );

    // A seat is free with its person gone, on any API process.
    room.leave(&two, b, bob).await;
    assert_eq!(room.take(&one, cara, 1).await, SeatChange::Done);
    room.leave(&one, a, ada).await;
    let b = room.sit(&two, bob).await;
    assert_eq!(
        room.seats(&one).await,
        HashMap::from([(bob, Some(0)), (cara, Some(1))])
    );
    one.detach(c).await;
    two.detach(b).await;
}

#[tokio::test]
async fn the_first_of_two_gets_a_free_seat() {
    let (one, two) = (gateway(), gateway());
    let room = Room::new();
    let [ada, bob] = [(); 2].map(|()| Uuid::new_v4());
    let a = room.sit(&one, ada).await;
    let b = room.sit(&two, bob).await;
    let both = tokio::join!(room.take(&one, ada, 7), room.take(&two, bob, 7));
    let seats = match both {
        (SeatChange::Done, SeatChange::Taken) => [(ada, Some(7)), (bob, Some(1))],
        (SeatChange::Taken, SeatChange::Done) => [(ada, Some(0)), (bob, Some(7))],
        other => panic!("{other:?}"),
    };
    assert_eq!(room.seats(&one).await, HashMap::from(seats));
    one.detach(a).await;
    two.detach(b).await;
}

#[tokio::test]
async fn devices_share_a_seat_and_a_short_reconnect_keeps_it() {
    let g = gateway();
    let room = Room::new();
    let [ada, bob, cara] = [(); 3].map(|()| Uuid::new_v4());
    let desk = room.sit(&g, ada).await;
    assert_eq!(room.take(&g, ada, 5).await, SeatChange::Done);
    let phone = room.sit(&g, ada).await;
    assert_eq!(room.seat(&g, ada).await, Some(5));
    room.leave(&g, desk, ada).await;
    assert_eq!(room.seat(&g, ada).await, Some(5));

    // While her connection is away, the seat waits for her.
    let b = room.sit(&g, bob).await;
    g.detach(phone).await;
    assert_eq!(room.take(&g, bob, 5).await, SeatChange::Taken);
    let c = room.sit(&g, cara).await;
    let phone = room.sit(&g, ada).await;
    assert_eq!(
        room.seats(&g).await,
        HashMap::from([(ada, Some(5)), (bob, Some(0)), (cara, Some(1))])
    );

    // Whoever leaves and comes back gets the lowest free one.
    room.leave(&g, phone, ada).await;
    let phone = room.sit(&g, ada).await;
    assert_eq!(room.seat(&g, ada).await, Some(2));
    for id in [phone, b, c] {
        g.detach(id).await;
    }
}

#[tokio::test]
async fn the_person_without_a_seat_gets_the_next_free_one() {
    let g = gateway();
    let room = Room::new();
    let mut people = Vec::new();
    for _ in 0..ROOM_SEATS {
        let u = Uuid::new_v4();
        people.push((room.sit(&g, u).await, u));
    }
    let late = Uuid::new_v4();
    let id = room.sit(&g, late).await;
    assert_eq!(room.seat(&g, late).await, None);

    let (gone, u) = people.remove(3);
    room.leave(&g, gone, u).await;
    g.refresh_voice(id).await.unwrap();
    assert_eq!(room.seat(&g, late).await, Some(3));
    for id in people.iter().map(|(id, _)| *id).chain([id]) {
        g.detach(id).await;
    }
}

fn take(sid: Uuid, room: Uuid, seat: u8) -> Value {
    json!({"op": "sig", "t": "seat", "s": sid, "c": room, "seat": seat})
}

fn refused(code: &str, sid: Uuid, room: Uuid) -> Value {
    json!({"op": "err", "e": code, "r": "voice_seat", "s": sid, "c": room})
}

fn outcome(f: &Value) -> bool {
    f["op"] == "err" || f["t"] == "seat"
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn everyone_hears_who_sits_where(pool: PgPool) {
    let Team {
        ada,
        bob,
        cara,
        sid,
        lounge,
        text,
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool.clone()).await;
    let (other, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    // Bob hears of Ada's seat before his own.
    let mut bob_ws = connect(other, &bob).await;
    send(
        &mut bob_ws,
        json!({"op": "sig", "t": "j", "s": sid, "c": lounge}),
    )
    .await;
    let seen = until(&mut bob_ws, |f| f["t"] == "j" && f["u"] == ada.user_id()).await;
    assert_eq!((&seen["replay"], &seen["seat"]), (&json!(true), &json!(0)));
    let own = until(&mut ada_ws, |f| f["t"] == "j" && f["u"] == bob.user_id()).await;
    assert_eq!(own["seat"], 1);

    send(&mut bob_ws, take(sid, lounge, 4)).await;
    let mut moved = take(sid, lounge, 4);
    moved["u"] = json!(bob.user_id());
    for ws in [&mut ada_ws, &mut bob_ws] {
        assert_eq!(until(ws, outcome).await, moved);
    }

    // A taken seat stays taken, and there are only so many.
    send(&mut ada_ws, take(sid, lounge, 4)).await;
    assert_eq!(
        until(&mut ada_ws, outcome).await,
        refused("conflict", sid, lounge)
    );
    send(&mut ada_ws, take(sid, lounge, ROOM_SEATS)).await;
    assert_eq!(until(&mut ada_ws, outcome).await["e"], "bad_request");

    // Nobody sits down from outside the channel.
    let mut cara_ws = connect(addr, &cara).await;
    send(&mut cara_ws, take(sid, lounge, 2)).await;
    assert_eq!(until(&mut cara_ws, outcome).await["e"], "bad_request");
    send(&mut cara_ws, json!({"op": "s", "s": sid, "c": text})).await;
    let roster = until(&mut cara_ws, |f| f["op"] == "sig" && f["t"] == "r").await;
    let seat = |of: &common::Client| {
        let rows = roster["snap"].as_array().unwrap();
        rows.iter().find(|row| row["u"] == of.user_id()).unwrap()["seat"].clone()
    };
    assert_eq!((seat(&ada), seat(&bob)), (json!(0), json!(4)));
}

#[sqlx::test(migrator = "crate::common::MIGRATOR")]
async fn a_person_changes_seats_ten_times_a_minute(pool: PgPool) {
    let Team {
        ada,
        bob,
        sid,
        lounge,
        ..
    } = team(&pool).await;
    let (addr, _state) = common::serve_ws(pool).await;
    let mut ada_ws = seated(addr, &ada, sid, lounge).await;
    let mut bob_ws = connect(addr, &bob).await;
    join(&mut bob_ws, &bob, sid, lounge).await;
    for n in 0..SEAT_CHANGES {
        // The same again is no change.
        for _ in 0..2 {
            send(&mut ada_ws, take(sid, lounge, 2 + (n % 2) as u8)).await;
        }
        assert_eq!(until(&mut ada_ws, outcome).await["t"], "seat");
    }
    send(&mut ada_ws, take(sid, lounge, 9)).await;
    assert_eq!(
        until(&mut ada_ws, outcome).await,
        refused("rate_limited", sid, lounge)
    );
    // Bob has his own ten.
    send(&mut bob_ws, take(sid, lounge, 9)).await;
    let by_bob = |f: &Value| outcome(f) && f["u"] != ada.user_id();
    assert_eq!(until(&mut bob_ws, by_bob).await["seat"], 9);
}
