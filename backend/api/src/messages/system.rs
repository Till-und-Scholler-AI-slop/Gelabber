//! Lines the server writes into a conversation (GEL-90), stored as a kind
//! with parameters (`messages.system`) instead of a finished sentence: each
//! client says them in its reader's language (`systemText` in
//! web/src/messages/system.ts, `screens/chat/system.rs` of the desktop app).
//! `content` holds the same facts without words around them, for search,
//! excerpts and clients that know no system line. A line is nobody's to
//! edit, mentions nobody and is not pushed; it counts as unread, a call's
//! only for those who missed it.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "params", rename_all = "snake_case")]
pub enum SystemMessage {
    /// The poll the line replies to ended. `winners`: the answers with the
    /// most votes, several on a tie, none without votes.
    PollEnded {
        question: String,
        winners: Vec<String>,
    },
    /// A member gave the group a new name (GEL-311), or removed it
    /// (`name` null).
    GroupRenamed { by: Named, name: Option<String> },
    /// A member added `users` to the group.
    GroupAdded { by: Named, users: Vec<Named> },
    /// `user` left the group.
    GroupLeft { user: Named },
    /// A call in the conversation ended (GEL-322, [`crate::dms::calls`]).
    Call {
        /// Who started it.
        by: Named,
        /// How long it lasted; null when nobody took it.
        seconds: Option<i64>,
        /// Whom it rang who did not answer: the line is unread for them
        /// alone (`crate::messages::workflows`).
        missed: Vec<Uuid>,
        /// The line as a sentence in the caller's language, for `content`
        /// only, which the search and the data export read.
        #[serde(skip)]
        text: String,
    },
    /// The line's author joined the server (GEL-138,
    /// [`crate::servers::joins`]). The parameters hold no name: clients name
    /// them as the author of any message, so a new name shows at once.
    MemberJoined {
        /// Their name when they joined, for `content` only.
        #[serde(skip)]
        name: String,
    },
}

/// A person in a line, by the name they had when it was written: a client
/// shows the name it knows now, else this one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Named {
    pub id: Uuid,
    pub name: String,
}

impl SystemMessage {
    /// The line's `content`.
    pub fn plain(&self) -> String {
        match self {
            Self::PollEnded { question, winners } if winners.is_empty() => question.clone(),
            Self::PollEnded { question, winners } => format!("{question}\n{}", winners.join(", ")),
            Self::GroupRenamed { by, name: None } => by.name.clone(),
            Self::GroupRenamed {
                by,
                name: Some(name),
            } => format!("{}\n{name}", by.name),
            Self::GroupAdded { by, users } => {
                let users: Vec<&str> = users.iter().map(|user| user.name.as_str()).collect();
                format!("{}\n{}", by.name, users.join(", "))
            }
            Self::GroupLeft { user } => user.name.clone(),
            Self::Call { text, .. } => text.clone(),
            Self::MemberJoined { name } => name.clone(),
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

    #[test]
    fn a_group_line_names_who_as_they_were_called() {
        let anna = Named {
            id: Uuid::from_u128(1),
            name: "Anna".into(),
        };
        let ben = Named {
            id: Uuid::from_u128(2),
            name: "Ben".into(),
        };
        let renamed = SystemMessage::GroupRenamed {
            by: anna.clone(),
            name: Some("Wanderfreunde".into()),
        };
        assert_eq!(
            serde_json::to_value(&renamed).unwrap(),
            serde_json::json!({
                "kind": "group_renamed",
                "params": { "by": { "id": anna.id, "name": "Anna" }, "name": "Wanderfreunde" },
            })
        );
        assert_eq!(renamed.plain(), "Anna\nWanderfreunde");
        let unnamed = SystemMessage::GroupRenamed {
            by: anna.clone(),
            name: None,
        };
        assert_eq!(
            serde_json::to_value(&unnamed).unwrap()["params"]["name"],
            serde_json::Value::Null
        );
        let added = SystemMessage::GroupAdded {
            by: anna.clone(),
            users: vec![ben.clone()],
        };
        assert_eq!(
            serde_json::to_value(&added).unwrap(),
            serde_json::json!({
                "kind": "group_added",
                "params": { "by": { "id": anna.id, "name": "Anna" }, "users": [{ "id": ben.id, "name": "Ben" }] },
            })
        );
        assert_eq!(added.plain(), "Anna\nBen");
        let left = SystemMessage::GroupLeft { user: ben.clone() };
        assert_eq!(
            serde_json::to_value(&left).unwrap(),
            serde_json::json!({ "kind": "group_left", "params": { "user": { "id": ben.id, "name": "Ben" } } })
        );
        assert_eq!(left.plain(), "Ben");
    }

    #[test]
    fn a_call_goes_out_with_who_missed_it() {
        let anna = Uuid::from_u128(1);
        let line = SystemMessage::Call {
            by: Named {
                id: anna,
                name: "Anna".into(),
            },
            seconds: None,
            missed: vec![Uuid::from_u128(2)],
            text: "Verpasster Anruf von Anna".into(),
        };
        let json = serde_json::json!({
            "kind": "call",
            "params": {
                "by": { "id": anna, "name": "Anna" },
                "seconds": null,
                "missed": [Uuid::from_u128(2)],
            },
        });
        assert_eq!(serde_json::to_value(&line).unwrap(), json);
        assert_eq!(line.plain(), "Verpasster Anruf von Anna");
        serde_json::from_value::<SystemMessage>(json).unwrap();
    }

    /// GEL-138: `params` stays an object, which the clients ask for.
    #[test]
    fn a_member_joined_keeps_the_name_out_of_its_params() {
        let line = SystemMessage::MemberJoined { name: "Ben".into() };
        let json = serde_json::json!({ "kind": "member_joined", "params": {} });
        assert_eq!(serde_json::to_value(&line).unwrap(), json);
        assert_eq!(line.plain(), "Ben");
        serde_json::from_value::<SystemMessage>(json).unwrap();
    }
}
