//! What moves in the history list by itself: a new message pushes the
//! others up, a deleted one closes its gap, a jump to the end arrives there.
//! Only the drawing lags behind; the scroll position is always the final
//! one, and whoever reads further up sees nothing move.

use egui::Context;
use uuid::Uuid;

use crate::theme::motion;
use crate::widgets::motion::{ease_out, now};

/// More new rows than this at once are a page of history, not a message.
const ARRIVALS: usize = 3;

/// A distance on its way to 0.
#[derive(Clone, Copy, Debug, Default)]
struct Slide {
    from: f32,
    since: f64,
    seconds: f32,
}

impl Slide {
    fn new(ctx: &Context, from: f32, seconds: f32) -> Self {
        Self {
            from,
            since: ctx.input(|i| i.time),
            seconds: motion::time(ctx, seconds),
        }
    }

    fn progress(&self, at: f64) -> f32 {
        if self.seconds <= 0.0 {
            return 1.0;
        }
        (((at - self.since) as f32) / self.seconds).clamp(0.0, 1.0)
    }

    fn at(&self, at: f64) -> f32 {
        self.from * (1.0 - ease_out(self.progress(at)))
    }
}

/// How the rows differ from those of the last frame.
#[derive(Debug, PartialEq)]
enum Change {
    /// Rows below the last one, from this index on.
    Arrived(usize),
    /// The row that stood at this index is gone.
    Left(usize),
    /// This row alone has another height: a reaction, an edit.
    Resized(usize),
    /// Nothing, older pages, or another place altogether.
    Other,
}

fn change(before: &[(Uuid, f32)], after: &[(Uuid, f32)]) -> Change {
    if before.is_empty() || after.is_empty() {
        return Change::Other;
    }
    let same = |(a, b): (&(Uuid, f32), &(Uuid, f32))| a.0 == b.0;
    let common = before.iter().zip(after).take_while(|p| same(*p)).count();
    if after.len() > before.len() {
        // The last ones may have their ids from the server by now.
        let near_the_end = common > 0 && common + ARRIVALS >= before.len();
        return if near_the_end && after.len() - before.len() <= ARRIVALS {
            Change::Arrived(before.len())
        } else {
            Change::Other
        };
    }
    let rest = || before[common + 1..].iter().zip(&after[common..]).all(same);
    if after.len() + 1 == before.len() && rest() {
        return Change::Left(common);
    }
    if common == before.len() {
        let mut resized = (0..common).filter(|&i| (before[i].1 - after[i].1).abs() > 0.5);
        if let (Some(one), None) = (resized.next(), resized.next()) {
            return Change::Resized(one);
        }
    }
    Change::Other
}

/// The list as it is laid out in a frame.
pub struct Laid<'a> {
    /// The rows with their heights, and where each starts on the screen
    /// once everything stands.
    pub rows: Vec<(Uuid, f32)>,
    pub tops: &'a dyn Fn(usize) -> f32,
    /// Pinned to the end.
    pub stuck: bool,
    /// The first row in view.
    pub first: usize,
    /// The room under the last row.
    pub room: f32,
    pub viewport: f32,
    /// The reader asked for the end, from this far above it.
    pub jumped: Option<f32>,
    /// Another row was gone to, this far below what stood there; 0 for a
    /// move without a glide.
    pub moved: Option<f32>,
    /// A message is being edited: its field follows the typing at once.
    pub typed: bool,
}

#[derive(Default)]
pub struct Glide {
    rows: Vec<(Uuid, f32)>,
    stuck: bool,
    room: f32,
    /// Where the last row ended on the screen, as laid out.
    end: f32,
    frame: u64,
    /// The whole list, below its place.
    lag: Slide,
    /// As `lag`, on the way to a row the reader looks up.
    way: Slide,
    /// The gap of a deleted row: from this index on the rows are below their
    /// place, or in a list at its end, up to it above. Below 0 the row before
    /// the index grew.
    gap: Option<(usize, bool, Slide)>,
    /// New rows by their index, fading in.
    fresh: Vec<(usize, Slide)>,
}

impl Glide {
    /// How far below its place the list is still drawn, given up: whoever
    /// scrolls goes on from what they see.
    pub fn take(&mut self, ctx: &Context) -> f32 {
        let at = now(ctx);
        std::mem::take(&mut self.lag).at(at) + std::mem::take(&mut self.way).at(at)
    }

    pub fn step(&mut self, ctx: &Context, laid: Laid) {
        let (at, frame) = (now(ctx), ctx.cumulative_frame_nr());
        let count = laid.rows.len();
        let end = count
            .checked_sub(1)
            .map_or(0.0, |last| (laid.tops)(last) + laid.rows[last].1);
        let went_on = self.frame + 1 >= frame && !motion::reduced(ctx);
        if !went_on {
            self.lag = Slide::default();
            self.way = Slide::default();
            self.gap = None;
            self.fresh.clear();
        } else {
            let pinned = self.stuck && laid.stuck;
            match change(&self.rows, &laid.rows) {
                Change::Arrived(from) if pinned => {
                    let drawn = self.end + self.lag.at(at);
                    let lag = (drawn - (laid.tops)(from)).clamp(0.0, laid.viewport);
                    self.lag = Slide::new(ctx, lag, motion::SMALL);
                    let new = Slide::new(ctx, 1.0, motion::SMALL);
                    self.fresh.extend((from..count).map(|i| (i, new)));
                }
                Change::Left(index) if pinned || index >= laid.first => {
                    let height = self.rows[index].1;
                    let slide = Slide::new(ctx, height.min(laid.viewport), motion::SMALL);
                    self.gap = Some((index, pinned, slide));
                    self.fresh.clear();
                }
                Change::Resized(index) if pinned && !laid.typed => {
                    let less = self.rows[index].1 - laid.rows[index].1;
                    let slide = Slide::new(
                        ctx,
                        less.clamp(-laid.viewport, laid.viewport),
                        motion::SMALL,
                    );
                    self.gap = Some((index + 1, true, slide));
                }
                Change::Other
                    if self.rows.first().map(|r| r.0) != laid.rows.first().map(|r| r.0) =>
                {
                    self.lag = Slide::default();
                    self.gap = None;
                    self.fresh.clear();
                }
                // The room for the pills goes once they are gone.
                _ if pinned && self.room != laid.room => {
                    self.lag =
                        Slide::new(ctx, self.lag.at(at) + self.room - laid.room, motion::SMALL);
                }
                _ => {}
            }
            if let Some(from) = laid.jumped {
                self.lag = Slide::new(ctx, from.clamp(0.0, laid.viewport), motion::STAGE);
            }
            if !laid.stuck {
                self.lag = Slide::default();
            }
            if let Some(by) = laid.moved {
                let from = by + if by == 0.0 { 0.0 } else { self.way.at(at) };
                let from = from.clamp(-laid.viewport, laid.viewport);
                self.way = Slide::new(ctx, from, motion::PANEL);
            }
        }
        self.fresh.retain(|(_, s)| s.progress(at) < 1.0);
        self.gap = self.gap.filter(|(_, _, s)| s.progress(at) < 1.0);
        if self.lag.at(at) != 0.0
            || self.way.at(at) != 0.0
            || self.gap.is_some()
            || !self.fresh.is_empty()
        {
            ctx.request_repaint();
        }
        self.rows = laid.rows;
        (self.stuck, self.room, self.end, self.frame) = (laid.stuck, laid.room, end, frame);
    }

    /// How far below its place row `i` is drawn.
    pub fn shift(&self, ctx: &Context, i: usize) -> f32 {
        let at = now(ctx);
        let gap = match &self.gap {
            Some((index, true, slide)) if i < *index => -slide.at(at),
            Some((index, false, slide)) if i >= *index => slide.at(at),
            _ => 0.0,
        };
        self.lag.at(at) + self.way.at(at) + gap
    }

    /// The row that is growing: until it has, the next one covers its end.
    pub fn growing(&self, ctx: &Context) -> Option<usize> {
        let (index, _, slide) = self.gap.as_ref()?;
        (slide.at(now(ctx)) < 0.0).then(|| index - 1)
    }

    /// How opaque row `i` is.
    pub fn opacity(&self, ctx: &Context, i: usize) -> f32 {
        let slide = self.fresh.iter().rev().find(|(index, _)| *index == i);
        slide.map_or(1.0, |(_, slide)| 1.0 - slide.at(now(ctx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(ids: &[u128]) -> Vec<(Uuid, f32)> {
        ids.iter().map(|id| (Uuid::from_u128(*id), 20.0)).collect()
    }

    #[test]
    fn what_changed() {
        let is = |a: &[u128], b: &[u128]| change(&rows(a), &rows(b));
        assert_eq!(is(&[1, 2], &[1, 2, 3]), Change::Arrived(2));
        // The row that was being sent got its id, and another one came.
        assert_eq!(is(&[1, 2, 90], &[1, 2, 3, 4]), Change::Arrived(3));
        assert_eq!(is(&[1, 2, 90], &[1, 2, 3]), Change::Other);
        assert_eq!(is(&[1, 2, 3], &[1, 3]), Change::Left(1));
        assert_eq!(is(&[1, 2, 3], &[1, 2]), Change::Left(2));
        // Older pages, and the first messages of a channel.
        assert_eq!(is(&[5, 6], &[3, 4, 5, 6]), Change::Other);
        assert_eq!(is(&[], &[1]), Change::Other);
        assert_eq!(is(&[1, 2], &[1, 2, 3, 4, 5, 6]), Change::Other);
        assert_eq!(is(&[1, 2, 3], &[4, 5]), Change::Other);
        let mut taller = rows(&[1, 2, 3]);
        taller[1].1 += 32.0;
        assert_eq!(change(&rows(&[1, 2, 3]), &taller), Change::Resized(1));
        // All of them: the window took another width.
        taller[0].1 += 18.0;
        assert_eq!(change(&rows(&[1, 2, 3]), &taller), Change::Other);
    }
}
