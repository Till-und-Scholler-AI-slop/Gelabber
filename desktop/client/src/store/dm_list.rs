//! The DM list's newest messages (GEL-279) kept current from the message
//! events of the listed DMs, between reads of the list, and its order:
//! pinned ones first (GEL-282).

use std::cmp::Ordering;

use uuid::Uuid;

use super::State;
use crate::models::{Conversation, EventFrame, EventKind, LastMessage};

/// The list's order, as `GET /api/dms` sends it (GEL-282): pinned DMs
/// first, the most recently pinned first, then [`dm_recency_order`].
pub fn dm_list_order(a: &Conversation, b: &Conversation) -> Ordering {
    b.pinned_at()
        .cmp(&a.pinned_at())
        .then_with(|| dm_recency_order(a, b))
}

/// Pins aside: the newest message first (the DM's creation without one),
/// then by id. The rail's avatars (GEL-65) keep it, whatever is pinned.
pub fn dm_recency_order(a: &Conversation, b: &Conversation) -> Ordering {
    let active = |d: &Conversation| d.last_message().map_or(d.created_at(), |l| l.created_at);
    active(b).cmp(&active(a)).then_with(|| a.id().cmp(&b.id()))
}

impl State {
    /// Puts `dm` into the list where [`dm_list_order`] has it: a listed one
    /// is replaced, and moves only when its pin or newest message changed.
    pub fn put_dm(&mut self, dm: impl Into<Conversation>) {
        let dm = dm.into();
        let place = |d: &Conversation| {
            let last = d.last_message().map(|l| (l.created_at, l.id));
            (d.pinned_at(), last)
        };
        if let Some(at) = self.dms.iter().position(|d| d.id() == dm.id()) {
            if place(&self.dms[at]) == place(&dm) {
                self.dms[at] = dm;
                return;
            }
            self.dms.remove(at);
        }
        let at = self
            .dms
            .iter()
            .position(|d| dm_list_order(&dm, d).is_lt())
            .unwrap_or(self.dms.len());
        self.dms.insert(at, dm);
    }

    /// Takes the DM `id` off the list at once (closed, GEL-282); a read of
    /// the list still on its way does not bring it back.
    pub fn take_dm(&mut self, id: Uuid) -> Option<Conversation> {
        let at = self.dms.iter().position(|d| d.id() == id)?;
        self.dm_list_read_written = self.dm_list_reads_sent;
        Some(self.dms.remove(at))
    }

    /// The user is no longer in group `id` (GEL-311): it leaves the list,
    /// and its unread count the DM, tray and dock badges.
    pub fn drop_group(&mut self, id: Uuid) {
        self.take_dm(id);
        self.read.remove(&id);
    }

    /// A message event of a listed DM: a new message becomes the row's
    /// last one and moves the row to the top, under the pinned ones (a
    /// pinned row keeps its place among them), an edit of the last one
    /// changes its excerpt. True when the last message was deleted: only
    /// the server knows the one before it, so the list has to be read
    /// again. Any other event changes nothing.
    pub fn patch_dm_list(&mut self, event: &EventFrame) -> bool {
        let Some(channel) = event.c else {
            return false;
        };
        let Some(at) = self.dms.iter().position(|d| d.id() == channel) else {
            return false;
        };
        let last = self.dms[at].last_message();
        match event.t {
            EventKind::D => {
                let gone = event.i.is_some_and(|id| last.is_some_and(|l| l.id == id));
                if gone {
                    self.dm_list_news.remove(&channel);
                }
                gone
            }
            EventKind::C => {
                let Some(message) = event.message() else {
                    return false;
                };
                // A replayed event older than the row's message is no news.
                if last.is_some_and(|l| (l.created_at, l.id) > (message.created_at, message.id)) {
                    return false;
                }
                self.set_last_message(at, LastMessage::of(&message));
                false
            }
            EventKind::E => {
                if let Some(message) = event.message()
                    && last.is_some_and(|l| l.id == message.id)
                {
                    self.set_last_message(at, LastMessage::of(&message));
                }
                false
            }
            EventKind::Unknown => false,
        }
    }

    /// The last message of the DM at `at`, from an event.
    fn set_last_message(&mut self, at: usize, last: LastMessage) {
        let mut dm = self.dms[at].clone();
        self.dm_list_news
            .insert(dm.id(), (self.dm_list_reads_sent, last.clone()));
        *dm.last_message_mut() = Some(last);
        self.put_dm(dm);
    }

    /// The answer to read `read` is in the list: it may have been written
    /// before a message whose event came since that read was sent. That
    /// message stays, unless the answer has a newer one (GEL-746).
    pub(super) fn keep_dm_news(&mut self, read: u64) {
        self.dm_list_news.retain(|_, (sent, _)| *sent >= read);
        for (id, (_, news)) in self.dm_list_news.clone() {
            let Some(dm) = self.dms.iter().find(|d| d.id() == id) else {
                continue;
            };
            let newer = |l: &LastMessage| (l.created_at, l.id) > (news.created_at, news.id);
            if !dm.last_message().is_some_and(newer) {
                let mut dm = dm.clone();
                *dm.last_message_mut() = Some(news);
                self.put_dm(dm);
            }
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
            "id": id(channel), "kind": "dm", "callable": false, "created_at": "2026-10-01T00:00:00Z",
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
            dms: vec![
                dm(100, MARA, Some((10, 50))).into(),
                dm(101, KAI, Some((11, 40))).into(),
            ],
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
            personal: crate::Personal::No,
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
        s.dms.iter().map(Conversation::id).collect()
    }

    fn last(s: &State, channel: u128) -> LastMessage {
        let dm = s.dms.iter().find(|d| d.id() == id(channel)).unwrap();
        dm.last_message().cloned().unwrap()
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

    fn pinned(mut dm: DirectMessage, secs: i64) -> DirectMessage {
        dm.pinned_at = chrono::DateTime::from_timestamp(secs, 0);
        dm
    }

    /// GEL-282: pinned rows lead, the newest pin first; a new message
    /// brings its row to the top of the others, and a pinned row stays
    /// where its pin has it.
    #[test]
    fn pinned_rows_lead_and_new_messages_go_under_them() {
        const LEA: u128 = 4;
        let mut s = State {
            dms: vec![
                pinned(dm(102, LEA, Some((12, 10))), 900).into(),
                pinned(dm(101, KAI, Some((11, 40))), 800).into(),
                dm(100, MARA, Some((10, 50))).into(),
                dm(103, 5, None).into(),
            ],
            ..State::default()
        };
        s.patch_dm_list(&event(EventKind::C, 103, &written(13, 103, ME, 60, "neu")));
        assert_eq!(order(&s), [id(102), id(101), id(103), id(100)]);
        s.patch_dm_list(&event(EventKind::C, 101, &written(14, 101, KAI, 70, "neu")));
        assert_eq!(order(&s), [id(102), id(101), id(103), id(100)]);
        // Unpinned, Kai's row goes back among the others by its message,
        // here still the newest; Mara's new pin leads.
        let unpinned = dm(101, KAI, Some((14, 70)));
        s.put_dm(unpinned.clone());
        assert_eq!(order(&s), [id(102), id(101), id(103), id(100)]);
        s.put_dm(pinned(dm(100, MARA, Some((10, 50))), 1000));
        assert_eq!(order(&s), [id(100), id(102), id(101), id(103)]);
        // A DM the list did not have (opened again) lands at its place.
        s.dms.retain(|d| d.id() != id(101));
        s.put_dm(unpinned);
        assert_eq!(order(&s), [id(100), id(102), id(101), id(103)]);
    }

    /// GEL-282: a closed DM leaves at once, and an answer to a read of the
    /// list sent before the close does not bring it back.
    #[test]
    fn a_closed_dm_stays_off_the_list() {
        let mut s = listed();
        s.dm_list_reads_sent = 1;
        let closed = s.take_dm(id(100)).unwrap();
        assert!(closed.as_dm().is_some_and(|dm| dm.peer.id == id(MARA)));
        assert_eq!(order(&s), [id(101)]);
        s.show_dms(1, listed().dms);
        assert_eq!(order(&s), [id(101)]);
        assert!(s.take_dm(id(100)).is_none());
    }

    /// GEL-746: an answer the server wrote before a message or an edit whose
    /// event came first does not take it out of the list again; the answer
    /// to a read sent afterwards counts as it is.
    #[test]
    fn a_message_outlives_an_older_answer() {
        let mut s = listed();
        s.dm_list_reads_sent = 2;
        let new = written(12, 101, KAI, 60, "neu");
        s.patch_dm_list(&event(EventKind::C, 101, &new));
        let edited = written(12, 101, KAI, 60, "neuer");
        s.patch_dm_list(&event(EventKind::E, 101, &edited));
        for read in [1, 2] {
            s.show_dms(read, listed().dms);
            assert_eq!(order(&s), [id(101), id(100)], "read {read}");
            assert_eq!(last(&s, 101).excerpt, "neuer", "read {read}");
            assert_eq!(last(&s, 100).excerpt, "m10", "read {read}");
        }

        s.dm_list_reads_sent = 3;
        s.show_dms(3, listed().dms);
        assert_eq!(order(&s), [id(100), id(101)]);
        assert_eq!(last(&s, 101).excerpt, "m11");
    }

    /// GEL-746: what an older answer already has newer stays, and a deleted
    /// message does not come back with one.
    #[test]
    fn an_older_answer_keeps_what_it_has_newer() {
        let mut s = listed();
        s.dm_list_reads_sent = 1;
        let new = written(12, 101, KAI, 60, "neu");
        s.patch_dm_list(&event(EventKind::C, 101, &new));
        let mut newer = listed();
        newer.dms[1] = dm(101, KAI, Some((13, 70))).into();
        s.show_dms(1, newer.dms);
        assert_eq!(last(&s, 101).excerpt, "m13");

        let mut s = listed();
        s.dm_list_reads_sent = 1;
        s.patch_dm_list(&event(EventKind::C, 101, &new));
        assert!(s.patch_dm_list(&event(EventKind::D, 101, &new)));
        s.show_dms(1, listed().dms);
        assert_eq!(last(&s, 101).excerpt, "m11");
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
