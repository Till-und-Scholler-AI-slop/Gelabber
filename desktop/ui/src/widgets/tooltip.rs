//! The custom tooltip (`.server-tile-tip`, index.css): elevated box,
//! padding 7px 10px, a 600 title line and meta lines under it, 2px apart:
//! muted, or a call in the text colour after the speaker or the LIVE tag,
//! or the quietest in `subtle`. First hover waits 200ms (tooltipTiming.ts).

use egui::{Align2, Id, Order, Pos2, Rect, Response, Stroke, StrokeKind, Vec2, pos2};

use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};

const DELAY: f64 = 0.2;

#[must_use]
pub struct Tooltip<'a> {
    title: &'a str,
    details: Vec<Line<'a>>,
}

/// What leads a call's line: the speaker of a voice channel, or the LIVE
/// tag of one with a Live (`.server-tile-tip-call`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    Speaker,
    Live,
}

#[derive(Clone, Copy)]
enum Line<'a> {
    /// `--lr-muted`.
    Meta(&'a str),
    /// In the text colour after its lead.
    Call(Lead, &'a str),
    /// `--lr-subtle`: the quietest line.
    Quiet(&'a str),
}

/// `.server-tile-tip-live`: the LIVE tag's 10px caps, 5px either side.
const LIVE_TAG: TextStyle = TextStyle::new(10.0, 700.0, 1.4).tracking(0.04);
/// The lead's room before a call's text: its width and the 6px gap.
const SPEAKER_W: f32 = 13.0;
const GAP: f32 = 6.0;

/// Where the tooltip sits relative to its anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// 12px right of the anchor, vertically centred (server rail).
    Right,
    /// 6px above, horizontally centred.
    Above,
    /// 6px below, horizontally centred.
    Below,
}

/// Whether the keyboard brought the focus to `response`: its tooltip shows
/// at once.
pub fn focused(response: &Response) -> bool {
    response.has_focus() && super::keyboard_focus(&response.ctx)
}

/// Whether the pointer rests on `response` long enough for its tooltip.
pub fn hovered(response: &Response) -> bool {
    let ctx = &response.ctx;
    let id = response.id.with("gelabber-tip");
    let now = ctx.input(|i| i.time);
    if !response.hovered() {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return false;
    }
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || now));
    let left = DELAY - (now - since);
    if left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left <= 0.0
}

impl<'a> Tooltip<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            details: Vec::new(),
        }
    }

    /// One more muted line under the title, if there is one.
    pub fn detail(mut self, detail: Option<&'a str>) -> Self {
        self.details.extend(detail.map(Line::Meta));
        self
    }

    /// More muted lines under the title, each on its own.
    pub fn details(mut self, lines: impl IntoIterator<Item = &'a str>) -> Self {
        self.details.extend(lines.into_iter().map(Line::Meta));
        self
    }

    /// Calls, each a line in the text colour after its lead.
    pub fn calls(mut self, lines: impl IntoIterator<Item = (Lead, &'a str)>) -> Self {
        self.details
            .extend(lines.into_iter().map(|(lead, text)| Line::Call(lead, text)));
        self
    }

    /// The quietest line, if there is one: where a click leads.
    pub fn quiet(mut self, line: Option<&'a str>) -> Self {
        self.details.extend(line.map(Line::Quiet));
        self
    }

    /// Like [`Self::on_hover`], and at once while it has keyboard focus
    /// (the rail's `onFocus` with `:focus-visible`).
    pub fn on_hover_or_focus(self, response: &Response, side: Side) {
        if focused(response) || hovered(response) {
            self.show(&response.ctx, response.rect, side);
        }
    }

    /// Forgets since when the widget `id` was hovered, for a widget that
    /// is only there while the pointer is on it and so never reports that
    /// the pointer left.
    pub fn forget(ctx: &egui::Context, id: egui::Id) {
        ctx.data_mut(|d| d.remove::<f64>(id.with("gelabber-tip")));
    }

    /// Shows the tooltip for `response` once it has been hovered for 200ms.
    pub fn on_hover(self, response: &Response, side: Side) {
        if hovered(response) {
            self.show(&response.ctx, response.rect, side);
        }
    }

    /// Paints the tooltip next to `anchor` on the tooltip layer.
    pub fn show(self, ctx: &egui::Context, anchor: Rect, side: Side) {
        crate::theme::on_page(ctx, || self.draw(ctx, anchor, side));
    }

    fn draw(self, ctx: &egui::Context, anchor: Rect, side: Side) {
        let theme = Theme::of(ctx);
        let c = &theme.c;
        let (pos, align) = match side {
            Side::Right => (
                pos2(anchor.right() + 12.0, anchor.center().y),
                Align2::LEFT_CENTER,
            ),
            Side::Above => (
                pos2(anchor.center().x, anchor.top() - 6.0),
                Align2::CENTER_BOTTOM,
            ),
            Side::Below => (
                pos2(anchor.center().x, anchor.bottom() + 6.0),
                Align2::CENTER_TOP,
            ),
        };
        egui::Area::new(Id::unique((
            "gelabber-tooltip",
            anchor.min.x as i32,
            anchor.min.y as i32,
        )))
        .order(Order::Tooltip)
        .fixed_pos(pos)
        .pivot(align)
        .interactable(false)
        .show(ctx, |ui| {
            let max = 260.0 - 20.0 - 2.0;
            let title = Block::wrapped(ui, self.title, text::UI.weight(600.0), c.text, max);
            // Each line: its lead (the LIVE tag's text or the speaker's
            // width) and its text.
            let details: Vec<(Option<Lead>, Option<Block>, Block)> = self
                .details
                .iter()
                .map(|line| match *line {
                    Line::Meta(d) => (None, None, Block::wrapped(ui, d, text::META, c.muted, max)),
                    Line::Quiet(d) => {
                        (None, None, Block::wrapped(ui, d, text::META, c.subtle, max))
                    }
                    Line::Call(lead, d) => {
                        let tag = (lead == Lead::Live)
                            .then(|| Block::single(ui, "LIVE", LIVE_TAG, c.on_live));
                        let lead_w = tag.as_ref().map_or(SPEAKER_W, |t| t.width() + 10.0);
                        let block = Block::wrapped(ui, d, text::META, c.text, max - lead_w - GAP);
                        (Some(lead), tag, block)
                    }
                })
                .collect();
            let lead_w = |lead: Option<Lead>, tag: &Option<Block>| match (lead, tag) {
                (None, _) => 0.0,
                (Some(_), Some(tag)) => tag.width() + 10.0 + GAP,
                (Some(_), None) => SPEAKER_W + GAP,
            };
            let line_h = |tag: &Option<Block>, block: &Block| {
                block
                    .height()
                    .max(tag.as_ref().map_or(0.0, |t| t.height() + 2.0))
            };
            let inner_w = details
                .iter()
                .map(|(lead, tag, block)| lead_w(*lead, tag) + block.width())
                .fold(title.width(), f32::max);
            let inner_h = details.iter().fold(title.height(), |h, (_, tag, block)| {
                h + 2.0 + line_h(tag, block)
            });
            let size = Vec2::new(inner_w + 22.0, inner_h + 16.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            painter.add(theme.shadow_1.as_shape(rect, corner(theme.radius.sm)));
            painter.rect(
                rect,
                corner(theme.radius.sm),
                c.elevated,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            let left = rect.left() + 11.0;
            let mut y = rect.top() + 8.0;
            title.paint(painter, Pos2::new(left, y));
            y += title.height() + 2.0;
            for (lead, tag, block) in details {
                let h = line_h(&tag, &block);
                // The lead sits on the first line of its text.
                let first = y + (h - block.height()) / 2.0;
                let mid = first + text::META.size * text::META.line_height / 2.0;
                match (lead, &tag) {
                    (Some(_), Some(tag)) => {
                        let chip = Rect::from_min_size(
                            pos2(left, mid - (tag.height() + 2.0) / 2.0),
                            Vec2::new(tag.width() + 10.0, tag.height() + 2.0),
                        );
                        painter.rect_filled(chip, corner(theme.radius.sm), c.live);
                        tag.paint(painter, pos2(chip.left() + 5.0, chip.top() + 1.0));
                    }
                    (Some(_), None) => icons::paint_centered(
                        painter,
                        Icon::Speaker,
                        Rect::from_center_size(
                            pos2(left + SPEAKER_W / 2.0, mid),
                            Vec2::splat(SPEAKER_W),
                        ),
                        SPEAKER_W,
                        c.muted,
                    ),
                    (None, _) => {}
                }
                block.paint(painter, Pos2::new(left + lead_w(lead, &tag), first));
                y += h + 2.0;
            }
        });
    }
}
