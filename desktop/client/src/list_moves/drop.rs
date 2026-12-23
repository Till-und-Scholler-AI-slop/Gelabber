//! Where a dragged channel or category goes when it is let go at a height of
//! the channel list (the web's `components/channelDrop.ts`).

use uuid::Uuid;

use super::{ChannelPlace, ListMove, ListRow, place_in};
use crate::models::{Channel, ChannelKind, ServerDetail};
use crate::rank::Direction;

/// A row of the list with the heights it lies between.
#[derive(Clone, Copy, Debug)]
pub struct ListSlot {
    pub kind: SlotKind,
    pub start: f32,
    pub end: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    Row(ListRow),
    /// The heading of the voice channels without a category.
    Heading,
    /// Who sits in the voice channel above, and its status.
    People,
    /// An empty category's "Leer".
    Empty,
}

/// The height of the line that marks the drop, and its move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListDrop {
    pub top: f32,
    pub made: ListMove,
}

/// A place in the list; without a move it is the dragged row's own.
struct Place {
    from: f32,
    to: f32,
    made: Option<ListMove>,
}

impl ServerDetail {
    /// The nearest place to `y` for the dragged row; `None` where that is
    /// its own. `unseen` are the channels that `slots` lack or show elsewhere.
    pub fn drop_at(
        &self,
        slots: &[ListSlot],
        dragged: ListRow,
        y: f32,
        unseen: &[Uuid],
    ) -> Option<ListDrop> {
        let places = match dragged {
            ListRow::Category(id) => self.category_drops(slots, id),
            ListRow::Channel(id) => self.channel_drops(slots, id, unseen),
        };
        let distance = |place: &Place| (place.from - y).max(y - place.to).max(0.0);
        let nearest = places
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        nearest.made.map(|made| ListDrop {
            top: nearest.from,
            made,
        })
    }

    fn category_drops(&self, slots: &[ListSlot], id: Uuid) -> Vec<Place> {
        let ids: Vec<Uuid> = self.categories.iter().map(|c| c.id).collect();
        let Some(own) = ids.iter().position(|other| *other == id) else {
            return Vec::new();
        };
        let end = slots.last().map_or(0.0, |slot| slot.end);
        let start = |at: usize| match ids.get(at) {
            Some(id) => slot_of(slots, ListRow::Category(*id)).map(|slot| slots[slot].start),
            None => Some(end),
        };
        // The gaps above and below it are its own.
        (0..=ids.len())
            .filter(|at| *at != own + 1)
            .filter_map(|at| {
                let from = start(at)?;
                if at == own {
                    let to = start(own + 1)?;
                    return Some(Place {
                        from,
                        to,
                        made: None,
                    });
                }
                let after = at.checked_sub(1).map(|before| ids[before]);
                let made = Some(ListMove::Category { id, after });
                Some(Place {
                    from,
                    to: from,
                    made,
                })
            })
            .collect()
    }

    fn channel_drops(&self, slots: &[ListSlot], id: Uuid, unseen: &[Uuid]) -> Vec<Place> {
        let Some(moved) = self.channels.iter().find(|c| c.id == id) else {
            return Vec::new();
        };
        let gaps = self.gaps_for(moved, unseen);
        let own = self.own_gap(&gaps, moved);
        let place = |(index, gap): (usize, &Vec<ChannelPlace>)| {
            if Some(index) == own {
                let at = slot_of(slots, ListRow::Channel(id))?;
                return Some(Place {
                    from: slots[at].start,
                    to: block_end(slots, at),
                    made: None,
                });
            }
            let from = gap
                .iter()
                .find_map(|place| self.top_of(slots, moved, *place))?;
            let way = match own {
                Some(own) if index < own => Direction::Up,
                _ => Direction::Down,
            };
            let to = place_in(gap, moved.category_id, way)?;
            Some(Place {
                from,
                to: from,
                made: Some(ListMove::Channel { id, to }),
            })
        };
        gaps.iter().enumerate().filter_map(place).collect()
    }

    /// The height of `place`, `None` in a folded part of the list.
    fn top_of(&self, slots: &[ListSlot], moved: &Channel, place: ChannelPlace) -> Option<f32> {
        if let Some(after) = place.after {
            let at = slot_of(slots, ListRow::Channel(after))?;
            return Some(block_end(slots, at));
        }
        let text = moved.kind != ChannelKind::Voice;
        let Some(category) = self.category_showing(moved.kind, place) else {
            if text {
                return Some(slots.first().map_or(0.0, |slot| slot.start));
            }
            let heading = slots.iter().find(|slot| slot.kind == SlotKind::Heading);
            let first = || {
                let mut rows = slots.iter();
                rows.find(|slot| matches!(slot.kind, SlotKind::Row(ListRow::Category(_))))
            };
            let end = || slots.last().map_or(0.0, |slot| slot.end);
            return Some(match heading {
                Some(heading) => heading.end,
                None => first().map_or_else(end, |slot| slot.start),
            });
        };
        let at = slot_of(slots, ListRow::Category(category))?;
        let mut end = slots[at].end;
        if text {
            // Below the voice channels without a category, if it shows them.
            let loose = |slot: &ListSlot| match slot.kind {
                SlotKind::Row(ListRow::Channel(id)) => self
                    .channels
                    .iter()
                    .any(|c| c.id == id && c.category_id.is_none()),
                kind => kind == SlotKind::People,
            };
            let above = slots[at + 1..].iter().take_while(|slot| loose(slot));
            end = above.last().map_or(end, |slot| slot.end);
        }
        Some(end)
    }
}

fn slot_of(slots: &[ListSlot], row: ListRow) -> Option<usize> {
    slots
        .iter()
        .position(|slot| slot.kind == SlotKind::Row(row))
}

/// The end of the channel at `at` with the people below its name.
fn block_end(slots: &[ListSlot], at: usize) -> f32 {
    let people = slots[at + 1..]
        .iter()
        .take_while(|slot| slot.kind == SlotKind::People);
    people.last().unwrap_or(&slots[at]).end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_moves::testing::{id, listed, server_of};

    /// The list `line` in rows of ten each, given by their names: "=" is the
    /// voice heading, "-" is "Leer" and "+" is a person.
    fn drops(line: &str, rows: &str, name: &str, at: &[f32]) -> Vec<Option<(f32, String)>> {
        drops_past(line, rows, name, at, &[])
    }

    /// `drops` where the user pinned `unseen`; "." is a row of those.
    fn drops_past(
        line: &str,
        rows: &str,
        name: &str,
        at: &[f32],
        unseen: &[Uuid],
    ) -> Vec<Option<(f32, String)>> {
        let server = server_of(line);
        let row = |name: &str| match server.categories.iter().any(|c| c.id == id(name)) {
            true => ListRow::Category(id(name)),
            false => ListRow::Channel(id(name)),
        };
        let slots: Vec<ListSlot> = rows
            .split_whitespace()
            .enumerate()
            .filter(|(_, name)| *name != ".")
            .map(|(n, name)| ListSlot {
                kind: match name {
                    "=" => SlotKind::Heading,
                    "-" => SlotKind::Empty,
                    "+" => SlotKind::People,
                    name => SlotKind::Row(row(name)),
                },
                start: n as f32 * 10.0,
                end: n as f32 * 10.0 + 10.0,
            })
            .collect();
        at.iter()
            .map(|y| {
                let drop = server.drop_at(&slots, row(name), *y, unseen)?;
                let mut server = server.clone();
                server.make_move(&drop.made);
                Some((drop.top, listed(&server)))
            })
            .collect()
    }

    fn some(top: f32, line: &str) -> Option<(f32, String)> {
        Some((top, line.to_owned()))
    }

    /// The same as in the web's channelDrop.test.ts, as are the others.
    #[test]
    fn a_channel_goes_to_the_nearest_gap() {
        assert_eq!(
            drops(
                "t u | X: a b | Y:",
                "t u X a b Y -",
                "b",
                &[2.0, 12.0, 31.0, 38.0, 47.0, 58.0, 90.0]
            ),
            [
                some(0.0, "b t u | X: a | Y:"),
                some(10.0, "t b u | X: a | Y:"),
                some(30.0, "t u | X: b a | Y:"),
                None,
                None,
                some(60.0, "t u | X: a | Y: b"),
                some(60.0, "t u | X: a | Y: b"),
            ]
        );
    }

    #[test]
    fn text_channels_stay_above_the_voice_heading() {
        let (line, rows) = ("t u v* w* | X: a", "t u = v w X a");
        assert_eq!(
            drops(line, rows, "a", &[32.0, 44.0]),
            [some(20.0, "t u a v* w* | X:"), None]
        );
        assert_eq!(
            drops(line, rows, "w", &[5.0]),
            [some(30.0, "t u w* v* | X: a")]
        );
        assert_eq!(
            drops("t | X: v*", "t X v", "v", &[3.0]),
            [some(10.0, "t v* | X:")]
        );
    }

    #[test]
    fn a_voice_category_takes_a_channel_among_the_rooms_at_its_top() {
        let line = "t v* | Sprachkanäle: w* | X: x*";
        let rows = "t Sprachkanäle v w X x";
        assert_eq!(
            drops(line, rows, "x", &[18.0, 31.0, 41.0]),
            [
                some(20.0, "t x* v* | Sprachkanäle: w* | X:"),
                some(30.0, "t v* | Sprachkanäle: x* w* | X:"),
                some(40.0, "t v* | Sprachkanäle: w* x* | X:"),
            ]
        );
        assert_eq!(
            drops(line, rows, "t", &[22.0]),
            [some(30.0, "v* | Sprachkanäle: t w* | X: x*")]
        );
    }

    /// Below the people in a voice channel, and first in a folded category.
    #[test]
    fn a_channel_goes_past_people_and_into_a_folded_category() {
        assert_eq!(
            drops("t | X: v* w*", "t X v + + w", "w", &[38.0, 24.0]),
            [None, some(20.0, "t | X: w* v*")]
        );
        assert_eq!(
            drops("t | X: a b | Y: c", "t X Y c", "c", &[19.0]),
            [some(20.0, "t | X: c a b | Y:")]
        );
    }

    #[test]
    fn a_channel_goes_past_what_the_user_pinned() {
        let (line, rows) = ("t p | X: a q b", ". . . . t X a b");
        let unseen = [id("p"), id("q")];
        assert_eq!(
            drops_past(line, rows, "b", &[41.0, 61.0, 75.0], &unseen),
            [
                some(40.0, "b t p | X: a q"),
                some(60.0, "t p | X: b a q"),
                None,
            ]
        );
        assert_eq!(
            drops_past(line, rows, "t", &[69.0, 79.0], &unseen),
            [some(70.0, "p | X: a t q b"), some(80.0, "p | X: a q b t"),]
        );
    }

    #[test]
    fn a_category_goes_between_others_below_the_channels_without_one() {
        let (line, rows) = ("t | X: a | Y: b | Z:", "t X a Y b Z -");
        assert_eq!(
            drops(line, rows, "Z", &[0.0, 28.0, 49.0, 90.0]),
            [
                some(10.0, "t | Z: | X: a | Y: b"),
                some(30.0, "t | X: a | Z: | Y: b"),
                None,
                None,
            ]
        );
        assert_eq!(
            drops(line, rows, "X", &[15.0, 45.0, 69.0]),
            [
                None,
                some(50.0, "t | Y: b | X: a | Z:"),
                some(70.0, "t | Y: b | Z: | X: a"),
            ]
        );
    }
}
