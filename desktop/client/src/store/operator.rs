use super::State;
use crate::models::{Badge, OperatorMessageArrived};

/// Arrivals kept for the consumers that have not seen them yet.
const ARRIVED_MAX: usize = 16;

/// An official message the gateway announced (GEL-191), numbered in the
/// order it came.
#[derive(Clone, Debug, PartialEq)]
pub struct OperatorArrival {
    pub seq: u64,
    pub message: OperatorMessageArrived,
}

impl State {
    /// `om` with `m`: the popup and the system notification take it from
    /// here, once each.
    pub fn operator_arrive(&mut self, message: OperatorMessageArrived) {
        let seq = self.operator_arrived.last().map_or(1, |a| a.seq + 1);
        self.operator_arrived.push(OperatorArrival { seq, message });
        let over = self.operator_arrived.len().saturating_sub(ARRIVED_MAX);
        self.operator_arrived.drain(..over);
    }

    /// The official messages nobody read yet, as a count badge (GEL-191).
    pub fn operator_badge(&self) -> Badge {
        Badge {
            count: self
                .operator_messages
                .as_ref()
                .map_or(0, |m| m.unread.max(0)),
            dot: false,
        }
    }

    /// "{instance} (Operator)": the conversation's name, from the
    /// server's answer; before one, the instance's host as the client
    /// knows it.
    pub fn operator_instance<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.operator_messages
            .as_ref()
            .map_or(fallback, |m| m.instance.as_str())
    }
}
