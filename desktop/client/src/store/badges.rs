use super::{State, dm_recency_order};
use crate::models::{Badge, Conversation, ReadState, ReadSync, Timestamp};
use uuid::Uuid;

impl State {
    /// The sidebar badge of one conversation (`notifyLevel.ts` `badgeOf`);
    /// a forum has those of the posts the account follows.
    pub fn channel_badge(&self, channel: Uuid, now: Timestamp) -> Badge {
        let own = self.read.get(&channel);
        own.map(|r| r.badge(self.view.channel, now))
            .unwrap_or_default()
            + self.posts_badge(channel, now)
    }

    /// The server rail badge: the sum over its channels.
    pub fn server_badge(&self, server: Uuid, now: Timestamp) -> Badge {
        self.read
            .values()
            .filter(|r| r.server_id == Some(server))
            .fold(Badge::default(), |acc, r| {
                acc + r.badge(self.view.channel, now)
            })
    }

    /// The DM button badge: every DM's count but those in `except`, which
    /// the rail shows as avatars (GEL-65), and the official messages not
    /// read yet (GEL-191).
    pub fn dms_badge(&self, now: Timestamp, except: &[Uuid]) -> Badge {
        self.read
            .values()
            .filter(|r| r.server_id.is_none() && !except.contains(&r.channel_id))
            .fold(self.operator_badge(), |acc, r| {
                acc + r.badge(self.view.channel, now)
            })
    }

    /// What is unread outside the window's lists: the tray, the title and
    /// the launcher's count (the web's `unreadMark`), official messages
    /// (GEL-191) and the requests that wait for an answer (GEL-242)
    /// included. `reading` is the conversation in front, if the window is.
    pub fn outside_badge(&self, reading: Option<Uuid>, now: Timestamp) -> Badge {
        let requests = Badge {
            count: self.pending_requests(),
            dot: false,
        };
        self.read
            .values()
            .fold(self.operator_badge() + requests, |acc, r| {
                acc + r.outside_badge(reading, now)
            })
    }

    /// The DMs the rail shows as avatars above the servers (GEL-65, the
    /// web's `railDms`): listed DMs whose badge has a number, the newest
    /// message first, at most `max`, whatever is pinned (GEL-282). One set
    /// to "nothing", the one being read and a muted one without a mention
    /// have none; an incoming message request is not listed until
    /// accepted.
    pub fn rail_dms(&self, now: Timestamp, max: usize) -> Vec<(&Conversation, i64)> {
        let mut unread: Vec<(&Conversation, i64, Option<i64>)> = self
            .dms
            .iter()
            .filter_map(|dm| {
                let row = self.read.get(&dm.id()).filter(|r| r.server_id.is_none())?;
                let count = row.badge(self.view.channel, now).count;
                (count > 0).then_some((dm, count, row.latest_order))
            })
            .collect();
        // The newest message first; without one, the list's order without
        // its pins.
        unread.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| dm_recency_order(a.0, b.0)));
        unread
            .into_iter()
            .take(max)
            .map(|(dm, count, _)| (dm, count))
            .collect()
    }

    /// Read rows from REST, by position like `rd` (`apply_sync`): an answer
    /// read before a newer mark landed does not undo it.
    pub fn apply_read_states(&mut self, rows: Vec<ReadState>) {
        for row in rows {
            match self.read.get(&row.channel_id) {
                Some(current) if row.position() < current.position() => {}
                _ => self.put_read(row),
            }
        }
    }

    /// Read rows set back on purpose (`PUT /channels/{id}/unread`,
    /// `PUT /messages/read-restore`, GEL-225): taken as they are.
    pub fn take_read_states(&mut self, rows: Vec<ReadState>) {
        for row in rows {
            self.put_read(row);
        }
    }

    /// Of the posts only the followed ones have a row here; the answer for
    /// one marked read comes for any (GEL-272).
    fn put_read(&mut self, row: ReadState) {
        if row.forum_id.is_some() && !row.following {
            self.read.remove(&row.channel_id);
        } else {
            self.read.insert(row.channel_id, row);
        }
    }

    /// The whole `GET /messages/unread` list: conversations it lacks are
    /// gone, the others are taken as [`Self::apply_read_states`] does.
    pub fn replace_read_states(&mut self, rows: Vec<ReadState>) {
        self.read
            .retain(|id, _| rows.iter().any(|r| r.channel_id == *id));
        self.apply_read_states(rows);
    }

    /// `rd` from another device; true when the counts must be refetched.
    pub fn apply_read_sync(&mut self, rows: &[ReadSync]) -> bool {
        let mut recount = false;
        for row in rows {
            if let Some(current) = self.read.get_mut(&row.channel_id) {
                recount |= current.apply_sync(row) == Some(true);
            }
        }
        recount
    }

    // ----------------------------------------------------------- messages
}
