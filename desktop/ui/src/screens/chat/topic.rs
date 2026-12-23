//! A channel's topic (GEL-186; components/ChannelTopic.tsx, channelTopic.css)
//! where its conversation shows it: the first line in the header, which opens
//! the whole, and the whole in the details. It reads like a message, but it
//! notifies nobody.

use std::collections::HashSet;

use egui::{Id, Pos2, Rect, Sense, Ui, pos2, vec2};
use gelabber_i18n::{forums, servers as texts};
use uuid::Uuid;

use super::content::{self, ContentAction, Laid, Mentions};
use super::markdown;
use super::mentions::{self, Member};
use crate::text::{self, Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Popover, announce};

const LINE: TextStyle = TextStyle::new(13.0, 400.0, 1.5);
/// The rule before the line, with its gap.
const LEAD: f32 = 11.0;
/// Less than this of the line is left out.
const LINE_MIN: f32 = 40.0;
const CARD: f32 = 440.0;
const CARD_PAD: f32 = 14.0;

pub struct Topic<'a> {
    pub channel: Uuid,
    pub text: &'a str,
    /// A forum's guideline (GEL-272).
    pub guideline: bool,
    pub mentions: Mentions<'a>,
    /// Its spoilers that were opened, and its code block just copied.
    pub revealed: &'a HashSet<usize>,
    pub copied: Option<(usize, bool)>,
}

impl Topic<'_> {
    fn lay_out(&self, ui: &Ui, width: f32) -> Laid {
        content::layout(ui, self.text, width, &self.mentions, self.revealed, None)
    }

    fn label(&self) -> &'static str {
        if self.guideline {
            forums::guideline()
        } else {
            texts::channel_topic_label()
        }
    }

    fn open_label(&self) -> &'static str {
        if self.guideline {
            forums::guideline_open()
        } else {
            texts::channel_topic_open()
        }
    }

    /// The first line as plain text; what the topic starts with where it has
    /// no text of its own.
    fn first_line(&self) -> String {
        let lines = markdown::plain_lines(self.text);
        let first = lines.first().map_or(self.text, String::as_str);
        let own = self.mentions.own.iter().flat_map(|own| own.list);
        let emoji: Vec<Member> = own.map(Member::emoji).collect();
        let today = mentions::emoji_of_today(first, &emoji);
        mentions::readable(&today, self.mentions.names, self.mentions.channels)
    }
}

/// The first line from `left` to at most `right`, around `mid`; `open` is
/// its popover.
pub fn line(
    ui: &Ui,
    topic: &Topic,
    (left, right): (f32, f32),
    mid: f32,
    open: &mut bool,
) -> Option<ContentAction> {
    let room = right - left - LEAD;
    if room < LINE_MIN {
        *open = false;
        return None;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = topic.first_line();
    let block = text::line(ui, &label, LINE, c.muted, room);
    let rect = Rect::from_min_size(
        pos2(left, mid - LINE.line_px() / 2.0 - 2.0),
        vec2(LEAD + block.width().min(room), LINE.line_px() + 4.0),
    );
    let id = Id::unique(("gelabber-topic", topic.channel));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    announce(&response, egui::Role::Button, &label);
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_expanded(*open);
        node.set_description(topic.open_label());
    });
    ui.painter()
        .vline(left + 0.5, rect.y_range(), egui::Stroke::new(1.0, c.border));
    let tint = (response.hovered() || *open).then_some(c.text);
    let at = pos2(left + LEAD, mid - LINE.line_px() / 2.0);
    block.paint_tinted(ui.painter(), at, tint);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_inset(ui.painter(), rect, theme.radius.sm, &theme);
    }
    if !*open {
        Tooltip::new(topic.open_label()).on_hover(&response, Side::Below);
    }
    if response.clicked() {
        *open = !*open;
    }
    if !*open {
        return None;
    }
    let screen = ui.ctx().content_rect();
    let shown = Popover::new(("topic", topic.channel), rect)
        .padding(CARD_PAD)
        .max_width(CARD)
        .show(ui.ctx(), |ui| {
            let widest = CARD.min(screen.width() - 16.0) - 2.0 * (CARD_PAD + 1.0);
            let laid = topic.lay_out(ui, widest);
            let tallest = (0.6 * screen.height()).min(480.0);
            let width = laid.used_width();
            scrolled(ui, id, tallest, |ui| {
                let size = vec2(width, outer_height(&laid));
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                paint(ui, topic, &laid, rect.min, id)
            })
        });
    match shown {
        Some(action) => action,
        None => {
            *open = false;
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                response.request_focus();
            }
            None
        }
    }
}

/// Over the details' lists, from the top of `rect`; returns its bottom.
pub fn details(ui: &mut Ui, rect: Rect, topic: &Topic) -> (f32, Option<ContentAction>) {
    let c = Theme::of(ui.ctx()).c;
    let id = Id::unique(("gelabber-topic-details", topic.channel));
    let heading = Block::single(ui, topic.label(), text::UI, c.text);
    let laid = topic.lay_out(ui, rect.width() - 40.0);
    let head = heading.height() + 4.0;
    let full = 12.0 + head + outer_height(&laid) + 12.0;
    let bottom = rect.top() + full.min(0.4 * rect.height());
    let area = rect.with_max_y(bottom);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    let action = scrolled(&mut child, id, area.height(), |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(area.width(), full), Sense::hover());
        let at = all.min + vec2(20.0, 12.0);
        let title = Rect::from_min_size(at, heading.size());
        let title = ui.interact(title, id.with("title"), Sense::hover());
        announce(&title, egui::Role::Heading, topic.label());
        heading.paint(ui.painter(), at);
        paint(ui, topic, &laid, at + vec2(0.0, head), id)
    });
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), bottom);
    (bottom + 1.0, action)
}

/// In a frame of its own at the cursor, at most `tallest` high.
pub fn framed(ui: &mut Ui, topic: &Topic, tallest: f32) -> Option<ContentAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // The page and the dialog over it can both show it.
    let id = ui.scope_id().with(("topic-framed", topic.channel));
    let pad = vec2(14.0, 12.0);
    let width = ui.available_width();
    let heading = Block::single(ui, topic.label(), text::UI, c.text);
    let head = heading.height() + 4.0;
    let laid = topic.lay_out(ui, width - 2.0 * pad.x);
    let full = pad.y + head + outer_height(&laid) + pad.y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, full.min(tallest)), Sense::hover());
    ui.painter().rect_stroke(
        rect,
        crate::theme::corner(theme.radius.md),
        egui::Stroke::new(1.0, c.border),
        egui::StrokeKind::Inside,
    );
    let area = rect.shrink(1.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    child.set_clip_rect(area.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing = egui::Vec2::ZERO;
    scrolled(&mut child, id, area.height(), |ui| {
        let (all, _) = ui.allocate_exact_size(vec2(area.width(), full - 2.0), Sense::hover());
        let at = all.min + pad - vec2(1.0, 1.0);
        let title = Rect::from_min_size(at, heading.size());
        let title = ui.interact(title, id.with("title"), Sense::hover());
        announce(&title, egui::Role::Heading, topic.label());
        heading.paint(ui.painter(), at);
        paint(ui, topic, &laid, at + vec2(0.0, head), id)
    })
}

fn scrolled<R>(ui: &mut Ui, id: Id, tallest: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .max_height(tallest)
        .min_scrolled_height(tallest)
        .show(ui, content)
        .inner
}

fn outer_height(laid: &Laid) -> f32 {
    laid.margin_top + laid.height + laid.margin_bottom
}

fn paint(ui: &mut Ui, topic: &Topic, laid: &Laid, at: Pos2, id: Id) -> Option<ContentAction> {
    let at = at + vec2(0.0, laid.margin_top);
    laid.paint(ui, at, id.with("text"), true, topic.copied)
        .action
}
