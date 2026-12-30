use super::State;
use crate::models::Badge;

impl State {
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
