use uuid::Uuid;

use super::State;
use crate::models::{FriendPerson, RequestEvent};

/// Arrivals kept for the consumers that have not seen them yet.
const ARRIVED_MAX: usize = 16;

/// Which request a notice is about (GEL-242).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestKind {
    Friend,
    /// A message request, in the DM `channel`.
    Message {
        channel: Uuid,
    },
}

/// A friend or message request the gateway announced (GEL-242), numbered
/// in the order it came: someone asked the account, or accepted its
/// request.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestArrival {
    pub seq: u64,
    pub event: RequestEvent,
    pub kind: RequestKind,
    pub user: FriendPerson,
}

impl State {
    /// `fr`/`mr` with `n`: the popup and the system notification take it
    /// from here, once each. Someone the account blocks announces nothing.
    pub fn request_arrive(&mut self, event: RequestEvent, kind: RequestKind, user: FriendPerson) {
        if self.blocks_user(user.id) {
            return;
        }
        let seq = self.request_arrived.last().map_or(1, |a| a.seq + 1);
        self.request_arrived.push(RequestArrival {
            seq,
            event,
            kind,
            user,
        });
        let over = self.request_arrived.len().saturating_sub(ARRIVED_MAX);
        self.request_arrived.drain(..over);
    }

    /// The requests that wait for the account's answer: incoming friend
    /// requests and message requests, as "Freunde" and "Anfragen" count
    /// them.
    pub fn pending_requests(&self) -> i64 {
        let friends = self.friends.as_ref().map_or(0, |f| f.incoming.len());
        let messages = self.dm_requests.as_ref().map_or(0, Vec::len);
        (friends + messages) as i64
    }
}
