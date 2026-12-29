use uuid::Uuid;

use super::{Declined, State};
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
    /// requests and message requests, as "Leute" counts them, without
    /// those just declined.
    pub fn pending_requests(&self) -> i64 {
        let open = |request| !self.declined.contains(&request);
        let friends = self.friends.iter().flat_map(|f| &f.incoming);
        let friends = friends.filter(|r| open(Declined::Friend(r.user.id)));
        let messages = self.dm_requests.iter().flatten();
        let messages = messages.filter(|dm| open(Declined::Message(dm.id)));
        (friends.count() + messages.count()) as i64
    }

    /// Takes a declined request off its list.
    pub(crate) fn drop_request(&mut self, declined: Declined) {
        match declined {
            Declined::Friend(user) => {
                if let Some(list) = &mut self.friends {
                    list.incoming.retain(|r| r.user.id != user);
                }
            }
            Declined::Message(channel) => {
                if let Some(list) = &mut self.dm_requests {
                    list.retain(|d| d.id != channel);
                }
                self.dms.retain(|d| d.id() != channel);
            }
        }
    }
}
