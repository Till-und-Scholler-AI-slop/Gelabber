//! GEL-1109: the server lost its Redis, and every seat with it. A call's join
//! sent meanwhile got lost; it goes again once the server has Redis back.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use uuid::Uuid;

use super::tests::{signed_in, wait};
use crate::Client;
use crate::gateway::GatewayEvent;
use crate::models::{ClientFrame, ServerFrame, SigFrame, SigKind, TrackKind};

const HOME: Uuid = Uuid::from_u128(1);
const SOFA: Uuid = Uuid::from_u128(2);
const DESK: Uuid = Uuid::from_u128(3);

struct Outage {
    client: Client,
    sent: Arc<Mutex<Vec<(SigKind, Uuid)>>>,
    /// What the call hears.
    heard: Arc<Mutex<Vec<GatewayEvent>>>,
}

impl Outage {
    /// A call in `SOFA` whose gateway came back while Redis was away: the
    /// join it sent is answered `internal`, without a channel.
    fn start() -> Self {
        let client = Client::new("http://127.0.0.1:1").unwrap();
        signed_in(&client, Uuid::from_u128(9));
        let (sent, heard) = (Arc::new(Mutex::new(Vec::new())), Arc::default());
        let (tap, hook): (_, Arc<Mutex<Vec<GatewayEvent>>>) = (sent.clone(), Arc::clone(&heard));
        client.set_frame_tap(Some(Arc::new(move |frame: &ClientFrame| {
            if let ClientFrame::Sig { t, c, .. } = frame {
                tap.lock().push((*t, *c));
            }
        })));
        client.set_voice_hook(Some(Arc::new(move |event| hook.lock().push(event.clone()))));
        client.voice_join(HOME, SOFA);
        let outage = Self {
            client,
            sent,
            heard,
        };
        outage.wait_for(1);
        outage.seat(SigKind::J, SOFA);
        outage.client.on_gateway(GatewayEvent::Ready);
        outage.fails();
        assert_eq!(outage.take(), [(SigKind::J, SOFA), (SigKind::J, SOFA)]);
        outage
    }

    fn fails(&self) {
        self.client
            .on_gateway(GatewayEvent::Frame(ServerFrame::Err {
                e: "internal".into(),
                r: None,
                s: None,
                c: None,
            }));
    }

    /// The server says that the account sits down in `channel`, or leaves.
    fn seat(&self, t: SigKind, channel: Uuid) {
        let me = self.client.with_state(|s| s.me().unwrap().id);
        self.client
            .on_gateway(GatewayEvent::Frame(ServerFrame::Sig(SigFrame {
                c: Some(channel),
                u: Some(me),
                ..SigFrame::new(t, HOME)
            })));
    }

    fn wait_for(&self, count: usize) {
        wait("the frames", || self.sent.lock().len() >= count);
    }

    fn take(&self) -> Vec<(SigKind, Uuid)> {
        std::mem::take(&mut self.sent.lock())
    }

    /// `resync`, and the time until the join went again if it does.
    fn resync(&self) {
        self.client.on_gateway(GatewayEvent::Resync);
        self.settle();
    }

    fn settle(&self) {
        wait("the repeat's turn", || self.client.scheduled() == 0);
        // Behind it in the queue.
        let (done, ran) = std::sync::mpsc::channel();
        self.client.voice_queue(move |_| done.send(()).unwrap());
        ran.recv_timeout(Duration::from_secs(5)).unwrap();
    }
}

#[test]
fn a_lost_join_goes_again_once_the_server_is_back() {
    let outage = Outage::start();
    outage.resync();
    assert_eq!(outage.take(), [(SigKind::J, SOFA)]);
    // Confirmed: nothing is repeated at another outage's `resync`.
    outage.seat(SigKind::J, SOFA);
    outage.resync();
    assert_eq!(outage.take(), []);
}

/// A frame from the seat without the join ahead of it would be refused, which
/// ends the call.
#[test]
fn a_lost_join_goes_ahead_of_the_first_frame_from_the_seat() {
    let outage = Outage::start();
    outage.client.voice_publish(TrackKind::A, true);
    outage.wait_for(2);
    assert_eq!(outage.take(), [(SigKind::J, SOFA), (SigKind::P, SOFA)]);
    // And not once more, unless that one is lost too.
    outage.client.voice_publish(TrackKind::A, false);
    outage.wait_for(1);
    assert_eq!(outage.take(), [(SigKind::U, SOFA)]);
    outage.fails();
    outage.client.set_voice_muted(true);
    outage.wait_for(3);
    assert_eq!(outage.take()[0], (SigKind::J, SOFA));
}

#[test]
fn a_call_left_meanwhile_is_not_joined_again() {
    let outage = Outage::start();
    outage.client.voice_leave();
    outage.resync();
    assert_eq!(outage.take(), [(SigKind::L, SOFA)]);
}

/// Moved by a moderator, or taken out.
#[test]
fn a_seat_taken_away_meanwhile_is_not_joined_again() {
    let outage = Outage::start();
    outage
        .client
        .on_gateway(GatewayEvent::Frame(ServerFrame::VoiceRemoved {
            s: HOME,
            c: SOFA,
            to: None,
            r: None,
        }));
    outage.resync();
    assert_eq!(outage.take(), []);
}

#[test]
fn another_call_joined_meanwhile_is_joined_once() {
    let outage = Outage::start();
    outage.client.on_gateway(GatewayEvent::Resync);
    outage.client.voice_join(HOME, DESK);
    outage.settle();
    let joins = |sent: Vec<(SigKind, Uuid)>| -> Vec<Uuid> {
        let joins = sent.into_iter().filter(|(t, _)| *t == SigKind::J);
        joins.map(|(_, channel)| channel).collect()
    };
    let joins = joins(outage.take());
    assert!(!joins.contains(&SOFA), "{joins:?}");
    assert!(joins.contains(&DESK), "{joins:?}");
}

/// The account joined on another device while this one waited: that call
/// stays, and this one ends as when the server says so.
#[test]
fn a_call_taken_to_another_device_meanwhile_ends_here() {
    let outage = Outage::start();
    outage.client.on_gateway(GatewayEvent::Resync);
    outage.seat(SigKind::J, DESK);
    outage.settle();
    wait("the seat's end", || {
        outage.client.with_state(|s| s.voice_self.channel.is_none())
    });
    assert_eq!(outage.take(), []);
    let told = |e: &GatewayEvent| matches!(e, GatewayEvent::Frame(ServerFrame::VoiceMoved { s, c }) if (*s, *c) == (HOME, SOFA));
    assert!(outage.heard.lock().iter().any(told), "the call hears of it");
}
