use super::State;
use crate::models::ReactionNotice;

/// Notices kept for the consumers that have not seen them yet.
const ARRIVED_MAX: usize = 16;

/// A reaction notice the gateway brought (`rx`, GEL-231), numbered in the
/// order it came.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactionArrival {
    pub seq: u64,
    pub notice: ReactionNotice,
}

impl State {
    /// `rx`: the popup and the system notification take it from here, once
    /// each.
    pub fn reaction_arrive(&mut self, notice: ReactionNotice) {
        let seq = self.reactions_arrived.last().map_or(1, |a| a.seq + 1);
        self.reactions_arrived.push(ReactionArrival { seq, notice });
        let over = self.reactions_arrived.len().saturating_sub(ARRIVED_MAX);
        self.reactions_arrived.drain(..over);
    }

    /// The notices after `seen`, the last one a consumer handled, which
    /// moves on to the newest. A new account counts anew.
    pub fn reactions_since(&self, seen: &mut u64) -> Vec<ReactionNotice> {
        if self.reactions_arrived.last().is_none_or(|a| a.seq < *seen) {
            *seen = 0;
        }
        let new: Vec<_> = self
            .reactions_arrived
            .iter()
            .filter(|a| a.seq > *seen)
            .collect();
        if let Some(last) = new.last() {
            *seen = last.seq;
        }
        new.into_iter().map(|a| a.notice.clone()).collect()
    }
}
