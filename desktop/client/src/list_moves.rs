//! The order of a server's channels and categories (GEL-174; the web's
//! `servers/channelMoves.ts`), which who manages channels sets for everyone,
//! one move at a time. The channel list shows more groups than there are
//! categories, so a move is worked out from what the list shows.

use std::collections::VecDeque;

use serde_json::json;
use uuid::Uuid;

mod drop;

pub use drop::{ListDrop, ListSlot, SlotKind};

use crate::Client;
use crate::http::{ApiError, Http};
use crate::models::{Category, Channel, ChannelKind, ServerDetail};
use crate::rank::Direction;

/// Op key of [`Client::move_in_list`], before `:` and the server.
pub const MOVE_IN_LIST: &str = "move_in_list";

/// A row of the channel list that can be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRow {
    Channel(Uuid),
    Category(Uuid),
}

impl ListRow {
    pub fn id(self) -> Uuid {
        match self {
            Self::Channel(id) | Self::Category(id) => id,
        }
    }
}

/// Where a channel goes: into a category or none, after a channel there or
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelPlace {
    pub category: Option<Uuid>,
    pub after: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMove {
    Channel {
        id: Uuid,
        to: ChannelPlace,
    },
    /// After another category, or first.
    Category {
        id: Uuid,
        after: Option<Uuid>,
    },
}

/// The moves of one server that are still being written, each with the lists
/// from before it.
pub(crate) type PendingMoves = VecDeque<(ListMove, Vec<Category>, Vec<Channel>)>;

/// Whether `other` stands in `category` beside `moved`. Without a category,
/// voice channels are listed apart from the others.
fn beside(moved: &Channel, category: Option<Uuid>, other: &Channel) -> bool {
    other.id != moved.id
        && other.category_id == category
        && (category.is_some() || is_voice(other) == is_voice(moved))
}

fn is_voice(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Voice
}

fn insert_after<T>(rows: &mut Vec<T>, row: T, after: Option<usize>, first: Option<usize>) {
    let at = after.map(|at| at + 1).or(first).unwrap_or(rows.len());
    rows.insert(at, row);
}

impl ServerDetail {
    /// Whether the server keeps an order: a v0.30 server does not, and sends
    /// no `rail_folder`, which is as old as the order (remove in v0.32).
    pub fn keeps_order(&self) -> bool {
        self.server.rail_folder.is_some()
    }

    /// The category named like the voice heading: it shows the voice
    /// channels without a category at its top.
    pub fn voice_home(&self) -> Option<Uuid> {
        let headings = gelabber_i18n::servers::voice_headings();
        self.categories
            .iter()
            .find(|c| headings.contains(&c.name().trim().to_lowercase()))
            .map(|c| c.id)
    }

    /// The category whose rows show a channel of `kind` at `place`.
    pub fn category_showing(&self, kind: ChannelKind, place: ChannelPlace) -> Option<Uuid> {
        let home = || self.voice_home().filter(|_| kind == ChannelKind::Voice);
        place.category.or_else(home)
    }

    /// The gaps of the list that `moved` can go into, from top to bottom,
    /// without `moved` itself. A gap is one place, except where the list
    /// shows several as one: around the `unseen` channels, which the user
    /// pinned or hid (GEL-182), and where the voice channels without a
    /// category end in the category that shows them at its top. There it is
    /// the last of those and the first of the category's own.
    fn gaps_for(&self, moved: &Channel, unseen: &[Uuid]) -> Vec<Vec<ChannelPlace>> {
        let places = |category: Option<Uuid>| -> Vec<Vec<ChannelPlace>> {
            let first = ChannelPlace {
                category,
                after: None,
            };
            let mut gaps = vec![vec![first]];
            let inside = self.channels.iter();
            for other in inside.filter(|other| beside(moved, category, other)) {
                let place = ChannelPlace {
                    category,
                    after: Some(other.id),
                };
                match gaps.last_mut().filter(|_| unseen.contains(&other.id)) {
                    Some(gap) => gap.push(place),
                    None => gaps.push(vec![place]),
                }
            }
            gaps
        };
        let home = self
            .voice_home()
            .filter(|_| moved.kind == ChannelKind::Voice);
        let mut gaps = if home.is_none() {
            places(None)
        } else {
            Vec::new()
        };
        for category in &self.categories {
            let mut own = places(Some(category.id));
            if home == Some(category.id) {
                gaps.extend(places(None));
                if let Some(shared) = gaps.last_mut() {
                    shared.extend(own.remove(0));
                }
            }
            gaps.extend(own);
        }
        gaps
    }

    /// The index of the gap `moved` is in now.
    fn own_gap(&self, gaps: &[Vec<ChannelPlace>], moved: &Channel) -> Option<usize> {
        let before = self.channels.iter().take_while(|c| c.id != moved.id);
        let own = ChannelPlace {
            category: moved.category_id,
            after: before
                .filter(|other| beside(moved, moved.category_id, other))
                .last()
                .map(|other| other.id),
        };
        gaps.iter().position(|gap| gap.contains(&own))
    }

    /// One place up or down: past the end of its category a channel goes on
    /// into the next one. `None` at the end of the list. `unseen` are the
    /// channels that the list does not show in their place.
    pub fn stepped(&self, row: ListRow, direction: Direction, unseen: &[Uuid]) -> Option<ListMove> {
        let step = |at: usize| match direction {
            Direction::Up => at.checked_sub(1),
            Direction::Down => Some(at + 1),
        };
        match row {
            ListRow::Category(id) => {
                let ids: Vec<Uuid> = self.categories.iter().map(|c| c.id).collect();
                let to = step(ids.iter().position(|other| *other == id)?)?;
                if to >= ids.len() {
                    return None;
                }
                let rest: Vec<Uuid> = ids.into_iter().filter(|other| *other != id).collect();
                let after = to.checked_sub(1).map(|at| rest[at]);
                Some(ListMove::Category { id, after })
            }
            ListRow::Channel(id) => {
                let moved = self.channels.iter().find(|c| c.id == id)?;
                let gaps = self.gaps_for(moved, unseen);
                let gap = gaps.get(step(self.own_gap(&gaps, moved)?)?)?;
                let to = place_in(gap, moved.category_id, direction)?;
                Some(ListMove::Channel { id, to })
            }
        }
    }

    pub(crate) fn make_move(&mut self, made: &ListMove) {
        match *made {
            ListMove::Category { id, after } => {
                let rows = &mut self.categories;
                let Some(at) = rows.iter().position(|c| c.id == id) else {
                    return;
                };
                let row = rows.remove(at);
                let after = after.and_then(|after| rows.iter().position(|c| c.id == after));
                insert_after(rows, row, after, Some(0));
            }
            ListMove::Channel { id, to } => {
                let rows = &mut self.channels;
                let Some(at) = rows.iter().position(|c| c.id == id) else {
                    return;
                };
                let mut row = rows.remove(at);
                row.category_id = to.category;
                let after = to
                    .after
                    .and_then(|after| rows.iter().position(|c| c.id == after));
                let first = rows
                    .iter()
                    .position(|other| beside(&row, to.category, other));
                insert_after(rows, row, after, first);
            }
        }
    }
}

/// The place in `gap` for a channel of `category` that goes up or down the
/// list: in its own group, if that is one of them, and past as few of the
/// unseen channels as it can.
fn place_in(
    gap: &[ChannelPlace],
    category: Option<Uuid>,
    direction: Direction,
) -> Option<ChannelPlace> {
    let own = gap.iter().find(|place| place.category == category);
    let group = own.or(gap.last())?.category;
    let mut places = gap.iter().filter(|place| place.category == group);
    match direction {
        Direction::Up => places.next_back(),
        Direction::Down => places.next(),
    }
    .copied()
}

impl Http {
    async fn move_in_list(&self, made: &ListMove) -> Result<(), ApiError> {
        let (path, body) = match made {
            ListMove::Channel { id, to } => (
                format!("/channels/{id}/position"),
                json!({ "category_id": to.category, "after": to.after }),
            ),
            ListMove::Category { id, after } => (
                format!("/categories/{id}/position"),
                json!({ "after": after }),
            ),
        };
        self.send(reqwest::Method::PUT, &path, &body).await
    }
}

impl Client {
    /// Makes the move `next` picks from the server's present order, shown at
    /// once; the answer is the move and the server after it. Moves are
    /// written one after another, and the server is read again after the
    /// last: until then no read replaces the order shown. Op
    /// [`MOVE_IN_LIST`] says when one failed.
    pub fn move_in_list(
        &self,
        server: Uuid,
        next: impl FnOnce(&ServerDetail) -> Option<ListMove>,
    ) -> Option<(ListMove, ServerDetail)> {
        let (made, under_way, epoch) = self.write(|s| {
            let made = next(s.detail(server).filter(|d| d.keeps_order())?)?;
            let detail = s.server_details.get_mut(&server)?;
            let pending = s.list_moves.entry(server).or_default();
            let under_way = !pending.is_empty();
            pending.push_back((made, detail.categories.clone(), detail.channels.clone()));
            detail.make_move(&made);
            Some((made, under_way, s.epoch))
        })?;
        let after = self.with_state(|s| s.detail(server).cloned())?;
        if !under_way {
            let this = self.clone();
            self.spawn(async move {
                let op = format!("{MOVE_IN_LIST}:{server}");
                let work = this.write_moves(epoch, server, made);
                this.op_in(epoch, &op, work).await;
                if this.epoch() == epoch {
                    let _ = this.reload_server(server).await;
                }
            });
        }
        Some((made, after))
    }

    /// Writes `made` and the moves that came after it; the first failure is
    /// the answer.
    async fn write_moves(
        &self,
        epoch: u64,
        server: Uuid,
        mut made: ListMove,
    ) -> Result<(), ApiError> {
        let mut outcome = Ok(());
        loop {
            let answer = self.http().move_in_list(&made).await;
            let newer = self.write_in(epoch, |s| {
                let pending = s.list_moves.get_mut(&server)?;
                let written = pending.pop_front();
                if let Some((newer, ..)) = pending.front() {
                    return Some(*newer);
                }
                s.list_moves.remove(&server);
                // A read still on its way may hold the order from before.
                s.server_read_written.insert(server, s.server_reads_sent);
                if answer.is_err()
                    && let Some((_, categories, channels)) = written
                    && let Some(detail) = s.server_details.get_mut(&server)
                {
                    detail.categories = categories;
                    detail.channels = channels;
                }
                None
            });
            outcome = outcome.and(answer);
            match newer.flatten() {
                Some(newer) => made = newer,
                None => return outcome,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_moves::testing::{id, listed, server_of};

    /// Steps `row` until it stands still; the order after each step.
    fn walk(line: &str, name: &str, direction: Direction) -> Vec<String> {
        walk_past(line, name, direction, &[])
    }

    fn walk_past(line: &str, name: &str, direction: Direction, unseen: &[Uuid]) -> Vec<String> {
        let mut server = server_of(line);
        let row = match server.categories.iter().any(|c| c.id == id(name)) {
            true => ListRow::Category(id(name)),
            false => ListRow::Channel(id(name)),
        };
        let mut seen = Vec::new();
        while let Some(made) = server.stepped(row, direction, unseen) {
            server.make_move(&made);
            seen.push(listed(&server));
        }
        seen
    }

    /// The same as in the web's channelMoves.test.ts.
    #[test]
    fn a_text_channel_steps_through_every_place_and_back() {
        let down = [
            "u t v1* | X: a b | Y:",
            "u v1* | X: t a b | Y:",
            "u v1* | X: a t b | Y:",
            "u v1* | X: a b t | Y:",
            "u v1* | X: a b | Y: t",
        ];
        assert_eq!(walk("t u v1* | X: a b | Y:", "t", Direction::Down), down);
        let mut up: Vec<&str> = down[..4].iter().rev().copied().collect();
        up.push("t u v1* | X: a b | Y:");
        assert_eq!(walk(down[4], "t", Direction::Up), up);
    }

    #[test]
    fn a_voice_channel_stays_below_the_text_channels_without_a_category() {
        let line = "t v1* v2* | X: a";
        assert_eq!(walk(line, "v2", Direction::Up), ["t v2* v1* | X: a"]);
        assert_eq!(
            walk(line, "v2", Direction::Down),
            ["t v1* | X: v2* a", "t v1* | X: a v2*"]
        );
    }

    /// The category shows the rooms without one at its top: their end and
    /// its own start look the same, so they are one step.
    #[test]
    fn the_voice_headings_category_goes_on_in_one_step() {
        let line = "t v1* v2* | X: a | Sprachkanäle: w1* w2*";
        assert_eq!(
            walk(line, "w1", Direction::Up),
            [
                "t v1* w1* v2* | X: a | Sprachkanäle: w2*",
                "t w1* v1* v2* | X: a | Sprachkanäle: w2*",
                "t v1* v2* | X: a w1* | Sprachkanäle: w2*",
                "t v1* v2* | X: w1* a | Sprachkanäle: w2*",
            ]
        );
    }

    /// GEL-182: the user pinned or hid p and q. Every step shows, and passes
    /// no more of them than it has to.
    #[test]
    fn a_step_goes_past_the_channels_the_user_does_not_see_there() {
        let line = "t | X: p a q b | Y: c";
        let unseen = [id("p"), id("q")];
        assert_eq!(
            walk_past(line, "c", Direction::Up, &unseen),
            [
                "t | X: p a q b c | Y:",
                "t | X: p a q c b | Y:",
                "t | X: p c a q b | Y:",
                "t c | X: p a q b | Y:",
                "c t | X: p a q b | Y:",
            ]
        );
        assert_eq!(
            walk_past(line, "t", Direction::Down, &unseen),
            [
                " | X: t p a q b | Y: c",
                " | X: p a t q b | Y: c",
                " | X: p a q b t | Y: c",
                " | X: p a q b | Y: t c",
                " | X: p a q b | Y: c t",
            ]
        );
    }

    #[test]
    fn a_category_moves_with_its_channels() {
        let line = "t | X: a | Y: b | Z:";
        assert_eq!(
            walk(line, "Z", Direction::Up),
            ["t | X: a | Z: | Y: b", "t | Z: | X: a | Y: b"]
        );
        assert_eq!(
            walk(line, "X", Direction::Down),
            ["t | Y: b | X: a | Z:", "t | Y: b | Z: | X: a"]
        );
    }
}

/// A server's list as one line, as the web's channelMoves.testing.ts:
/// channels without a category first, then each category as "Name: channel
/// channel"; a voice channel has a "*".
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// The id of the channel or category `name`.
    pub fn id(name: &str) -> Uuid {
        let name = name.trim_end_matches('*').bytes();
        Uuid::from_u128(name.fold(1, |id, byte| (id << 8) | u128::from(byte)))
    }

    pub fn server_of(line: &str) -> ServerDetail {
        let created_at = "2026-12-22T00:00:00Z";
        let server = Uuid::from_u128(1);
        let mut categories = Vec::new();
        let mut channels = Vec::new();
        for (index, part) in line.split('|').map(str::trim).enumerate() {
            let (category, names) = match index {
                0 => (None, part),
                _ => part.split_once(':').map(|(n, c)| (Some(n), c)).unwrap(),
            };
            if let Some(name) = category {
                categories.push(json!({
                    "id": id(name), "server_id": server, "name": name, "created_at": created_at,
                }));
            }
            channels.extend(names.split_whitespace().map(|name| {
                json!({
                    "id": id(name), "server_id": server, "category_id": category.map(id),
                    "name": name.trim_end_matches('*'),
                    "kind": if name.ends_with('*') { "voice" } else { "text" },
                    "created_at": created_at, "limited": false, "role_ids": [],
                })
            }));
        }
        serde_json::from_value(json!({
            "id": server, "name": "S", "owner_id": Uuid::from_u128(9), "icon_url": null,
            "created_at": created_at, "role": "owner", "default_notify_level": "all",
            "afk_timeout_s": 900, "permissions": ["manage_channels"], "blocked": false,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "member_permissions": [], "rail_folder": null, "categories": categories,
            "channels": channels, "members": [], "roles": [], "emoji": [],
        }))
        .unwrap()
    }

    /// The line [`server_of`] reads, loose text channels before voice ones.
    pub fn listed(server: &ServerDetail) -> String {
        let names = |category: Option<Uuid>| {
            let mut inside: Vec<&Channel> = server
                .channels
                .iter()
                .filter(|c| c.category_id == category)
                .collect();
            if category.is_none() {
                inside.sort_by_key(|c| c.kind == ChannelKind::Voice);
            }
            let names = inside.iter().map(|c| match c.kind {
                ChannelKind::Voice => format!("{}*", c.stored_name),
                _ => c.stored_name.clone(),
            });
            names.collect::<Vec<_>>().join(" ")
        };
        let groups = server.categories.iter().map(|c| {
            let line = format!("{}: {}", c.stored_name, names(Some(c.id)));
            line.trim_end().to_owned()
        });
        std::iter::once(names(None))
            .chain(groups)
            .collect::<Vec<_>>()
            .join(" | ")
    }
}
