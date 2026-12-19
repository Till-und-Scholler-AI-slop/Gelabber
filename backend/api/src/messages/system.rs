//! Lines the server writes into a conversation (GEL-90), stored as a kind
//! with parameters (`messages.system`) instead of a finished sentence: each
//! client says them in its reader's language (`systemText` in
//! web/src/messages/system.ts, `screens/chat/system.rs` of the desktop app).
//! `content` holds the same facts without words around them, for search,
//! excerpts and clients that know no system line. A line is nobody's to
//! edit, mentions nobody and is not pushed; it counts as unread.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "params", rename_all = "snake_case")]
pub enum SystemMessage {
    /// The poll the line replies to ended. `winners`: the answers with the
    /// most votes, several on a tie, none without votes.
    PollEnded {
        question: String,
        winners: Vec<String>,
    },
}

impl SystemMessage {
    /// The line's `content`.
    pub fn plain(&self) -> String {
        match self {
            Self::PollEnded { question, winners } if winners.is_empty() => question.clone(),
            Self::PollEnded { question, winners } => format!("{question}\n{}", winners.join(", ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poll_ended_goes_out_as_kind_and_params() {
        let line = SystemMessage::PollEnded {
            question: "When?".into(),
            winners: vec!["Friday".into(), "Sunday".into()],
        };
        assert_eq!(
            serde_json::to_value(&line).unwrap(),
            serde_json::json!({
                "kind": "poll_ended",
                "params": { "question": "When?", "winners": ["Friday", "Sunday"] },
            })
        );
        assert_eq!(line.plain(), "When?\nFriday, Sunday");
        let none = SystemMessage::PollEnded {
            question: "When?".into(),
            winners: Vec::new(),
        };
        assert_eq!(none.plain(), "When?");
    }
}
