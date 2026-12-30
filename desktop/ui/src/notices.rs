//! The one place where the app speaks up by itself (GEL-909): a column at
//! the top right under the header, for new messages, short words after an
//! action, errors, and what stands there until it is over (the operator's
//! word, a pause of the joins, a theme tried on). A small window shows one
//! card and "2 weitere" under it.
//!
//! Whoever has something to say calls [`card`] in every pass it shows. The
//! column knows the cards of the last whole pass and puts this one among
//! them, so the order of the calls does not matter: a card that comes or
//! goes moves the others along, and one that goes fades where it stood.

use std::collections::HashMap;

use egui::{Context, Id, Order, Pos2, Rect, Ui, Vec2, ViewportId, plugin::Plugin, pos2, vec2};
use gelabber_i18n::app as texts;

use crate::text::{self, Block};
use crate::theme::motion::{PANEL, PANEL_EXIT};
use crate::theme::{Theme, control, corner, on_page, space};
use crate::widgets::{Button, float, motion};

/// Under the shell's header, 52 high.
const TOP: f32 = 52.0 + space::S2;
/// To the window's right edge, and between two cards.
const RIGHT: f32 = space::S4;
const GAP: f32 = space::S2;
const WIDTH: f32 = 352.0;
/// The cards that show at once, and in a small window.
const MANY: usize = 3;
const NARROW: Vec2 = vec2(1000.0, 500.0);
/// How far below its place a card starts.
const RISE: f32 = 12.0;

/// What a card is, which says where it stands and which stays in sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// The connection: above the others, always there, not counted.
    Status,
    /// Stands until it is over.
    Stays,
    /// Goes by itself.
    Passing,
    /// Goes by itself, and comes before the others: an error, a call.
    Urgent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Entry {
    id: Id,
    rank: Rank,
    /// The how-manieth card it is: the order they came in.
    born: u64,
    height: f32,
}

/// Which of `entries` show in a column of `room` with at most `most` cards,
/// each with how far below the top it is, and how many are left out.
fn plan(entries: &[Entry], most: usize, room: f32) -> (Vec<(Id, f32)>, usize) {
    let mut sorted = entries.to_vec();
    // Those that go by themselves stand under those that stay.
    let place = |rank| match rank {
        Rank::Status => 0,
        Rank::Stays => 1,
        Rank::Passing | Rank::Urgent => 2,
    };
    sorted.sort_by_key(|e| (place(e.rank), e.born));
    let status = sorted.iter().filter(|e| e.rank == Rank::Status);
    let mut left = room - status.map(|e| e.height + GAP).sum::<f32>();
    // The most urgent first, of those the newest; what stays comes last.
    let mut wanted: Vec<&Entry> = sorted.iter().filter(|e| e.rank != Rank::Status).collect();
    let all = wanted.len();
    wanted.sort_by_key(|e| {
        let age = if e.rank == Rank::Stays {
            e.born
        } else {
            u64::MAX - e.born
        };
        (std::cmp::Reverse(e.rank), age)
    });
    let mut shown: Vec<Id> = Vec::new();
    for entry in wanted.iter().take(most) {
        if !shown.is_empty() && entry.height > left {
            break;
        }
        left -= entry.height + GAP;
        shown.push(entry.id);
    }
    let mut y = 0.0;
    let mut places = Vec::new();
    for entry in &sorted {
        if entry.rank == Rank::Status || shown.contains(&entry.id) {
            places.push((entry.id, y));
            y += entry.height + GAP;
        }
    }
    (places, all - shown.len())
}

/// One pass: its cards, and what hangs under the header there.
#[derive(Clone, Default, PartialEq)]
struct Pass {
    entries: Vec<Entry>,
    under: Option<f32>,
    /// How much of the bottom left corner the cards beside a dialog take.
    beside: f32,
}

#[derive(Default)]
struct Column {
    last: Pass,
    now: Pass,
    born: HashMap<Id, u64>,
    count: u64,
    /// "2 weitere" was pressed.
    open: bool,
    /// The cards drawn in the last pass and in this one, and where.
    before: Vec<(Id, Pos2)>,
    drawn: Vec<(Id, Pos2)>,
}

impl Column {
    fn entry(&mut self, id: Id, rank: Rank, height: f32) -> Entry {
        let count = &mut self.count;
        let born = *self.born.entry(id).or_insert_with(|| {
            *count += 1;
            *count
        });
        Entry {
            id,
            rank,
            born,
            height,
        }
    }
}

/// Per window: its column.
#[derive(Default)]
struct Notices {
    viewports: HashMap<ViewportId, Column>,
}

impl Plugin for Notices {
    fn debug_name(&self) -> &'static str {
        "gelabber::notices"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let Some(column) = self.viewports.get_mut(&ui.ctx().viewport_id()) else {
            return;
        };
        if column.now != column.last {
            ui.ctx().request_repaint();
        }
        column.last = std::mem::take(&mut column.now);
        column.before = std::mem::take(&mut column.drawn);
        let entries = &column.last.entries;
        column
            .born
            .retain(|id, _| entries.iter().any(|e| e.id == *id));
    }
}

fn with<R>(ctx: &Context, f: impl FnOnce(&mut Column) -> R) -> R {
    let viewport = ctx.viewport_id();
    if ctx.with_plugin(|_: &mut Notices| ()).is_none() {
        ctx.add_plugin(Notices::default());
    }
    ctx.with_plugin(|p: &mut Notices| f(p.viewports.entry(viewport).or_default()))
        .expect("the column was just added")
}

/// How wide a card is.
pub fn width(ctx: &Context) -> f32 {
    WIDTH.min(ctx.content_rect().width() - 2.0 * RIGHT)
}

/// The column's left edge.
pub fn left(ctx: &Context) -> f32 {
    ctx.content_rect().right() - RIGHT - width(ctx)
}

/// Something of the page hangs under the header down to `bottom` in this
/// pass: the column starts below it (the strip that says who is live,
/// GEL-513).
pub fn start_under(ctx: &Context, bottom: f32) {
    with(ctx, |column| column.now.under = Some(bottom));
}

/// Where the column starts.
pub fn top(ctx: &Context) -> f32 {
    let top = ctx.content_rect().top() + TOP;
    let under = with(ctx, |column| column.last.under);
    under.map_or(top, |under| top.max(under + GAP))
}

fn room(ctx: &Context) -> f32 {
    ctx.content_rect().bottom() - RIGHT - control::FLOAT - GAP - top(ctx)
}

/// The most cards at once in this window.
fn most(ctx: &Context) -> usize {
    let window = ctx.content_rect().size();
    if window.x < NARROW.x || window.y < NARROW.y {
        1
    } else {
        MANY
    }
}

fn limit(ctx: &Context, open: bool) -> usize {
    if open { usize::MAX } else { most(ctx) }
}

/// The bottom of the lowest card of the last pass; `None` without one. What
/// lies in that corner of the page starts under it (GEL-147).
pub fn bottom(ctx: &Context) -> Option<f32> {
    let (top, room) = (top(ctx), room(ctx));
    let (entries, open) = with(ctx, |column| (column.last.entries.clone(), column.open));
    let (places, more) = plan(&entries, limit(ctx, open), room);
    let (id, y) = places.last()?;
    let height = entries.iter().find(|e| e.id == *id)?.height;
    let chip = if more > 0 { GAP + control::FLOAT } else { 0.0 };
    Some(top + y + height + chip)
}

/// Shows a card `height` high in this pass; `draw` paints it in the place
/// it is handed. `None` while it is one of the "2 weitere".
pub fn card<R>(
    ctx: &Context,
    key: impl std::hash::Hash + std::fmt::Debug,
    rank: Rank,
    height: f32,
    draw: impl FnOnce(&mut Ui, Rect) -> R,
) -> Option<R> {
    let id = Id::unique(("gelabber-notice", key));
    // On whole pixels, so that its edges and those below it are sharp.
    let height = height.ceil();
    let (top, room) = (top(ctx), room(ctx));
    let y = with(ctx, |column| {
        let entry = column.entry(id, rank, height);
        column.now.entries.push(entry);
        let mut entries = column.last.entries.clone();
        entries.retain(|e| e.id != id);
        entries.push(entry);
        let (places, _) = plan(&entries, limit(ctx, column.open), room);
        places.iter().find(|(at, _)| *at == id).map(|(_, y)| *y)
    })?;
    let size = vec2(width(ctx), height);
    let place = Rect::from_min_size(pos2(left(ctx), top + y), size);
    // The connection has nothing to press: the page under it keeps its
    // clicks.
    Some(stand(ctx, id, place, rank != Rank::Status, draw))
}

/// Shows a card that cannot wait for the dialog that is open: at the bottom
/// left, the corner a dialog leaves free, above those that stand there.
pub fn beside<R>(
    ctx: &Context,
    key: impl std::hash::Hash + std::fmt::Debug,
    height: f32,
    draw: impl FnOnce(&mut Ui, Rect) -> R,
) -> R {
    // Not the card of the column: it fades there and comes in here.
    let id = Id::unique(("gelabber-notice-beside", key));
    let size = vec2(width(ctx), height.ceil());
    let taken = with(ctx, |column| {
        column.now.beside += size.y + GAP;
        column.now.beside - GAP
    });
    let screen = ctx.content_rect();
    let at = screen.left_bottom() + vec2(RIGHT, -RIGHT - taken);
    // In a small window it lies on the dialog, which comes to the front with
    // every click in it.
    ctx.move_to_top(area(id, at).layer());
    stand(ctx, id, Rect::from_min_size(at, size), true, draw)
}

/// Draws the card `id` on its way to `place`.
fn stand<R>(
    ctx: &Context,
    id: Id,
    place: Rect,
    pressable: bool,
    draw: impl FnOnce(&mut Ui, Rect) -> R,
) -> R {
    let at = motion::moved_rect(ctx, id, place, PANEL).min;
    let share = motion::presence_in(ctx, id, true, PANEL, PANEL_EXIT);
    let at = at + vec2(0.0, RISE * (1.0 - share));
    with(ctx, |column| column.drawn.push((id, at)));
    let rect = Rect::from_min_size(at, place.size());
    let layer = area(id, at).interactable(pressable);
    let out = layer.show(ctx, |ui| {
        ui.expand_to_include_rect(rect);
        ui.multiply_opacity(share);
        motion::pictured(ui, id, at, |ui| on_page(ctx, || draw(ui, rect)))
    });
    out.inner
}

fn area(id: Id, at: Pos2) -> egui::Area {
    egui::Area::new(id)
        .order(Order::Foreground)
        .fixed_pos(at)
        .constrain(false)
        .fade_in(false)
}

/// After every card of the pass: those that are gone fade where they
/// stood, and "2 weitere" shows the ones left out.
pub fn finish(ctx: &Context) {
    on_page(ctx, || others(ctx));
}

fn others(ctx: &Context) {
    let (gone, entries, open) = with(ctx, |column| {
        let drawn = &column.drawn;
        let gone = column.before.iter();
        let gone = gone.filter(|(id, _)| !drawn.iter().any(|(d, _)| d == id));
        let gone: Vec<(Id, Pos2)> = gone.copied().collect();
        (gone, column.now.entries.clone(), column.open)
    });
    for (id, at) in gone {
        let share = motion::presence_in(ctx, id, false, PANEL, PANEL_EXIT);
        let layer = area(id, at).interactable(false);
        layer.show(ctx, |ui| motion::left_over(ui, id, at, share));
        if share > 0.0 {
            with(ctx, |column| column.drawn.push((id, at)));
        }
    }
    let counted = entries.iter().filter(|e| e.rank != Rank::Status).count();
    if counted <= most(ctx) {
        with(ctx, |column| column.open = false);
    }
    let (places, more) = plan(&entries, limit(ctx, open), room(ctx));
    let last = places.last().and_then(|(id, y)| {
        let entry = entries.iter().find(|e| e.id == *id)?;
        Some(top(ctx) + y + entry.height)
    });
    let Some(last) = last.filter(|_| more > 0 || (open && counted > most(ctx))) else {
        return;
    };
    let label = if more > 0 {
        texts::notices_more(more as u64)
    } else {
        texts::notices_less().to_owned()
    };
    let id = Id::unique("gelabber-notices-more");
    let at = pos2(left(ctx), last + GAP);
    let pressed = area(id, at).show(ctx, |ui| {
        let button = Button::new(&label).small();
        let w = button.natural_width(ui);
        let right = at.x + width(ctx);
        let rect = Rect::from_min_size(pos2(right - w, at.y), vec2(w, control::FLOAT));
        let c = Theme::of(ctx).c;
        let round = corner(Theme::of(ctx).radius.sm);
        ui.painter().rect_filled(rect, round, c.elevated);
        ui.put(rect, button).clicked()
    });
    if pressed.inner {
        with(ctx, |column| column.open = more > 0);
        ctx.request_repaint();
    }
}

/// The card everything in the column is painted on.
pub fn ground(ui: &Ui, rect: Rect) {
    float::frame(ui.painter(), &Theme::of(ui.ctx()), rect, 1.0);
}

/// A button of [`said`].
pub struct NoticeButton<'a> {
    pub label: &'a str,
    /// Opens the browser: the mark after the label (GEL-270).
    pub external: bool,
}

/// The inner edge of a card.
pub const PAD: f32 = space::S3;

/// A sentence that stands until it is over, with what can be done about it
/// under it. Returns the button pressed.
pub fn said(
    ui: &Ui,
    key: &'static str,
    words: &str,
    buttons: &[NoticeButton],
    enabled: bool,
) -> Option<usize> {
    on_page(ui.ctx(), || say(ui, key, words, buttons, enabled))
}

fn say(
    ui: &Ui,
    key: &'static str,
    words: &str,
    buttons: &[NoticeButton],
    enabled: bool,
) -> Option<usize> {
    let ctx = ui.ctx();
    let c = Theme::of(ctx).c;
    let inner = width(ctx) - 2.0 * PAD;
    let block = Block::wrapped(ui, words, text::BODY, c.text, inner);
    let row = if buttons.is_empty() {
        0.0
    } else {
        space::S2 + control::FLOAT
    };
    let height = 2.0 * PAD + block.height() + row;
    card(ctx, key, Rank::Stays, height, |ui, rect| {
        ground(ui, rect);
        let at = rect.min + Vec2::splat(PAD);
        block.paint(ui.painter(), at);
        let read = Rect::from_min_size(at, block.size());
        let read = ui.interact(read, Id::unique((key, "words")), egui::Sense::hover());
        crate::widgets::announce(&read, egui::Role::Status, words);
        let mut x = at.x;
        let y = rect.bottom() - PAD - control::FLOAT;
        let mut pressed = None;
        for (i, button) in buttons.iter().enumerate() {
            let mut look = Button::new(button.label).small().disabled(!enabled);
            if button.external {
                look = look.external();
            }
            let w = look.natural_width(ui);
            let slot = Rect::from_min_size(pos2(x, y), vec2(w, control::FLOAT));
            if ui.put(slot, look).clicked() {
                pressed = Some(i);
            }
            x += w + space::S2;
        }
        pressed
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use egui_kittest::kittest::Queryable;

    fn entry(n: u64, rank: Rank) -> Entry {
        Entry {
            id: Id::unique(("test", n)),
            rank,
            born: n,
            height: 100.0,
        }
    }

    fn shown(entries: &[Entry], most: usize, room: f32) -> (Vec<(u64, f32)>, usize) {
        let (places, more) = plan(entries, most, room);
        let born = |id: Id| entries.iter().find(|e| e.id == id).unwrap().born;
        (places.iter().map(|(id, y)| (born(*id), *y)).collect(), more)
    }

    #[test]
    fn a_small_window_keeps_the_most_urgent_and_then_the_newest() {
        use Rank::{Passing, Status, Stays, Urgent};
        let all = [
            entry(1, Passing),
            entry(2, Stays),
            entry(3, Urgent),
            entry(4, Passing),
        ];
        assert_eq!(shown(&all, 1, 400.0), (vec![(3, 0.0)], 3));
        assert_eq!(
            shown(&all[..2], 1, 400.0),
            (vec![(1, 0.0)], 1),
            "what stays waits under what passes"
        );
        // With room for more, what stays stands on top, and the newest at
        // the bottom, whatever the order of the calls.
        assert_eq!(
            shown(&all, 9, 1000.0),
            (vec![(2, 0.0), (1, 108.0), (3, 216.0), (4, 324.0)], 0)
        );
        assert_eq!(shown(&all, 9, 220.0).1, 2, "no card leaves the window");
        // The connection always shows, and counts for none.
        let with = [entry(5, Status), all[0], all[3]];
        assert_eq!(shown(&with, 1, 400.0), (vec![(5, 0.0), (4, 108.0)], 1));
    }

    type Shown = Rc<RefCell<Vec<&'static str>>>;

    fn app(size: (f32, f32), shown: &Shown) -> egui_kittest::Harness<'static> {
        let shown = shown.clone();
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(size.0, size.1))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(crate::fonts::install)
            .build_ui(move |ui| {
                for words in shown.borrow().iter() {
                    said(ui, words, words, &[], true);
                }
                finish(ui.ctx());
            })
    }

    fn top_of(h: &egui_kittest::Harness<'_>, words: &str) -> f32 {
        h.get_by_label(words).rect().top()
    }

    #[test]
    fn the_others_glide_when_a_card_goes() {
        let shown: Shown = Rc::new(RefCell::new(vec!["eins", "zwei"]));
        let mut h = app((1280.0, 720.0), &shown);
        h.run_steps(30);
        let (first, second) = (top_of(&h, "eins"), top_of(&h, "zwei"));
        assert!(first < second);
        shown.borrow_mut().remove(0);
        h.run_steps(5);
        let way = top_of(&h, "zwei");
        assert!(first < way && way < second, "{first} {way} {second}");
        h.run_steps(30);
        assert_eq!(top_of(&h, "zwei"), first);
        // A new one comes from below its place.
        shown.borrow_mut().push("drei");
        h.run_steps(3);
        let coming = top_of(&h, "drei");
        h.run_steps(30);
        assert!(coming > top_of(&h, "drei"));
    }

    #[test]
    fn a_small_window_shows_one_card_and_opens_the_others() {
        let shown: Shown = Rc::new(RefCell::new(vec!["eins", "zwei", "drei"]));
        let mut h = app((480.0, 360.0), &shown);
        h.run_steps(30);
        let there = |h: &egui_kittest::Harness<'_>, words: &str| h.query_by_label(words).is_some();
        assert!(there(&h, "eins") && !there(&h, "zwei") && !there(&h, "drei"));
        let label = texts::notices_more(2);
        let more = h.get_by_label(&label);
        let window = Rect::from_min_size(Pos2::ZERO, vec2(480.0, 360.0));
        assert!(window.contains_rect(more.rect()));
        more.click();
        h.run_steps(30);
        for words in ["eins", "zwei", "drei"] {
            assert!(
                window.contains_rect(h.get_by_label(words).rect()),
                "{words}"
            );
        }
        h.get_by_label(texts::notices_less()).click();
        h.run_steps(30);
        assert!(!there(&h, "drei"));
    }
}
