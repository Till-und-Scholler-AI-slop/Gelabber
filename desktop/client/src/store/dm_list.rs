//! The DM list's newest messages (GEL-279) kept current from the message
//! events of the listed DMs, between reads of the list.

use super::State;
use crate::models::{EventFrame, EventKind, LastMessage};

impl State {
    /// A message event of a listed DM: a new message becomes the row's
    /// last one and moves the row to the top, an edit of the last one
    /// changes its excerpt. True when the last message was deleted: only
    /// the server knows the one before it, so the list has to be read
    /// again. Any other event changes nothing.
    pub fn patch_dm_list(&mut self, event: &EventFrame) -> bool {
        let Some(channel) = event.c else {
            return false;
        };
        let Some(at) = self.dms.iter().position(|d| d.id == channel) else {
            return false;
        };
        let last = self.dms[at].last_message.as_ref();
        match event.t {
            EventKind::D => event.i.is_some_and(|id| last.is_some_and(|l| l.id == id)),
            EventKind::C => {
                let Some(message) = event.message() else {
                    return false;
                };
                // A replayed event older than the row's message is no news.
                if last.is_some_and(|l| (l.created_at, l.id) > (message.created_at, message.id)) {
                    return false;
                }
                let mut dm = self.dms.remove(at);
                dm.last_message = Some(LastMessage::of(&message));
                self.dms.insert(0, dm);
                false
            }
            EventKind::E => {
                if let Some(message) = event.message()
                    && let Some(last) = self.dms[at].last_message.as_mut()
                    && last.id == message.id
                {
                    *last = LastMessage::of(&message);
                }
                false
            }
            EventKind::Unknown => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::{id, message};
    use crate::models::*;
    use crate::store::State;

    const ME: u128 = 1;
    const MARA: u128 = 2;
    const KAI: u128 = 3;

    fn dm(channel: u128, peer: u128, last: Option<(u128, i64)>) -> DirectMessage {
        serde_json::from_value(json!({
            "id": id(channel), "kind": "dm", "created_at": "2026-10-01T00:00:00Z",
            "peer": {"id": id(peer), "name": "peer", "avatar_url": null},
        }))
        .map(|mut dm: DirectMessage| {
            dm.last_message = last.map(|(n, secs)| LastMessage {
                id: id(n),
                author_id: id(peer),
                excerpt: format!("m{n}"),
                kind: LastMessageKind::Text,
                created_at: chrono::DateTime::from_timestamp(secs, 0).unwrap(),
            });
            dm
        })
        .unwrap()
    }

    /// The list with Mara's DM (100, last message 10) over Kai's (101,
    /// last message 11).
    fn listed() -> State {
        State {
            dms: vec![dm(100, MARA, Some((10, 50))), dm(101, KAI, Some((11, 40)))],
            ..State::default()
        }
    }

    fn event(t: EventKind, channel: u128, m: &Message) -> EventFrame {
        EventFrame {
            t,
            s: id(channel),
            c: Some(id(channel)),
            n: 1,
            ep: None,
            i: Some(m.id),
            d: (t != EventKind::D).then(|| serde_json::to_value(m).unwrap()),
            r: None,
        }
    }

    fn written(n: u128, channel: u128, author: u128, secs: i64, content: &str) -> Message {
        let mut m = message(n, secs, 1);
        m.channel_id = id(channel);
        m.author.id = id(author);
        m.content = content.into();
        m
    }

    fn order(s: &State) -> Vec<uuid::Uuid> {
        s.dms.iter().map(|d| d.id).collect()
    }

    fn last(s: &State, channel: u128) -> LastMessage {
        let dm = s.dms.iter().find(|d| d.id == id(channel)).unwrap();
        dm.last_message.clone().unwrap()
    }

    #[test]
    fn a_new_message_becomes_the_rows_last_and_moves_it_to_the_top() {
        let mut s = listed();
        let m = written(12, 101, ME, 60, "Bis **morgen** ||Kuchen||\nund dann");
        assert!(!s.patch_dm_list(&event(EventKind::C, 101, &m)));
        assert_eq!(order(&s), [id(101), id(100)]);
        let last = last(&s, 101);
        assert_eq!(last.id, id(12));
        assert_eq!(last.author_id, id(ME));
        assert_eq!(last.excerpt, "Bis **morgen** ▒▒▒ und dann");
        assert_eq!(last.kind, LastMessageKind::Text);
        assert_eq!(last.created_at.timestamp(), 60);
        // The same event again (a replay) leaves it as it is.
        let before = s.dms.clone();
        s.patch_dm_list(&event(EventKind::C, 101, &m));
        assert_eq!(s.dms, before);
    }

    #[test]
    fn an_older_message_than_the_rows_last_changes_nothing() {
        let mut s = listed();
        let before = s.dms.clone();
        let m = written(9, 101, KAI, 30, "früher");
        s.patch_dm_list(&event(EventKind::C, 101, &m));
        assert_eq!(s.dms, before);
    }

    /// The server's order: system > poll > voice > gif > image > file >
    /// forward > text; a poll's question and a server line are plain text.
    #[test]
    fn a_message_is_named_by_its_most_specific_kind() {
        let file = |content_type: &str| -> Attachment {
            serde_json::from_value(json!({
                "id": id(50), "filename": "f", "content_type": content_type, "size": 1
            }))
            .unwrap()
        };
        let mut voice = file("audio/ogg");
        voice.voice = Some(crate::Voice::new(1_000, &[1]));
        let mut m = written(12, 100, MARA, 60, "Wann ||jetzt||?");
        m.system = Some(SystemMessage {
            kind: "poll_ended".into(),
            params: json!({}),
        });
        m.poll = Some(Poll {
            answers: vec![],
            multiple: false,
            voters: 0,
            ends_at: m.created_at,
            ended_at: None,
            mine: None,
        });
        m.attachments = vec![file("text/plain"), file("image/png"), voice];
        m.gif = Some(Gif {
            provider: "klipy".into(),
            slug: "winken".into(),
            title: String::new(),
            width: 1,
            height: 1,
            url: "https://example.org/w.gif".into(),
            still: None,
        });
        m.forward = Some(Forward {
            created_at: m.created_at,
            origin: None,
        });
        let kind = |m: &Message| LastMessage::of(m).kind;
        assert_eq!(kind(&m), LastMessageKind::System);
        assert_eq!(LastMessage::of(&m).excerpt, "Wann ||jetzt||?");
        m.system = None;
        assert_eq!(kind(&m), LastMessageKind::Poll);
        assert_eq!(LastMessage::of(&m).excerpt, "Wann ||jetzt||?");
        m.poll = None;
        assert_eq!(kind(&m), LastMessageKind::Voice);
        assert_eq!(LastMessage::of(&m).excerpt, "Wann ▒▒▒?");
        m.attachments.pop();
        assert_eq!(kind(&m), LastMessageKind::Gif);
        m.gif = None;
        assert_eq!(kind(&m), LastMessageKind::Image);
        m.attachments.pop();
        assert_eq!(kind(&m), LastMessageKind::File);
        m.attachments.clear();
        assert_eq!(kind(&m), LastMessageKind::Forward);
        m.forward = None;
        assert_eq!(kind(&m), LastMessageKind::Text);
    }

    #[test]
    fn an_edit_of_the_last_message_changes_its_excerpt() {
        let mut s = listed();
        let m = written(10, 100, MARA, 50, "neu");
        s.patch_dm_list(&event(EventKind::E, 100, &m));
        assert_eq!(last(&s, 100).excerpt, "neu");
        assert_eq!(order(&s), [id(100), id(101)], "an edit moves nothing");
        // An edit of an older message changes nothing.
        let before = s.dms.clone();
        let older = written(5, 101, KAI, 10, "alt");
        s.patch_dm_list(&event(EventKind::E, 101, &older));
        assert_eq!(s.dms, before);
    }

    #[test]
    fn deleting_the_last_message_reads_the_list_again() {
        let mut s = listed();
        let before = s.dms.clone();
        let older = written(5, 100, MARA, 10, "");
        assert!(!s.patch_dm_list(&event(EventKind::D, 100, &older)));
        let newest = written(10, 100, MARA, 50, "");
        assert!(s.patch_dm_list(&event(EventKind::D, 100, &newest)));
        assert_eq!(s.dms, before, "the read brings the one before it");
    }

    #[test]
    fn events_of_other_conversations_change_nothing() {
        let mut s = listed();
        let before = s.dms.clone();
        let m = written(12, 300, ME, 60, "im Server");
        assert!(!s.patch_dm_list(&event(EventKind::C, 300, &m)));
        assert!(!s.patch_dm_list(&event(EventKind::D, 300, &m)));
        assert_eq!(s.dms, before);
    }
}
