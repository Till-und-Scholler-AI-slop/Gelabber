//! A forum's tags as marks: those of a post, and those to switch on and off.

use egui::{Pos2, Rect, Sense, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::ForumTag;
use uuid::Uuid;

use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{announce, float};

const TAG: TextStyle = crate::text::META;
pub const HEIGHT: f32 = 20.0;
pub const GAP: f32 = 4.0;

fn label(tag: &ForumTag) -> String {
    match &tag.emoji {
        Some(emoji) => format!("{emoji} {}", tag.name),
        None => tag.name.clone(),
    }
}

/// The tags among `ids`, in the forum's order, as their chips say them.
pub fn labels(tags: &[ForumTag], ids: &[Uuid]) -> Vec<String> {
    let of_post = tags.iter().filter(|tag| ids.contains(&tag.id));
    of_post.map(label).collect()
}

/// One tag of a post.
pub struct Chip(Block);

impl Chip {
    pub fn new(ui: &Ui, label: &str, widest: f32) -> Self {
        let color = Theme::of(ui.ctx()).c.text;
        Self(crate::text::line(ui, label, TAG, color, widest - 16.0))
    }

    pub fn size(&self) -> Vec2 {
        vec2(self.0.width() + 16.0, HEIGHT)
    }

    pub fn paint(&self, ui: &Ui, at: Pos2) {
        let theme = Theme::of(ui.ctx());
        let rect = Rect::from_min_size(at, self.size());
        ui.painter()
            .rect_filled(rect, corner(HEIGHT / 2.0), theme.c.surface);
        let text = at + vec2(8.0, (HEIGHT - self.0.height()) / 2.0);
        self.0.paint(ui.painter(), text);
    }
}

/// How wide [`line`] draws `labels`, with the gap before them.
pub fn width(ui: &Ui, labels: &[String]) -> f32 {
    let chips = labels
        .iter()
        .map(|label| Chip::new(ui, label, f32::INFINITY).size().x + GAP);
    let all: f32 = chips.sum();
    if all > 0.0 { all + space::S2 } else { 0.0 }
}

/// The chips on one line from `left` around `mid`, as many as end before
/// `right`.
pub fn line(ui: &Ui, labels: &[String], (left, right): (f32, f32), mid: f32, id: egui::Id) {
    let mut x = left;
    for (i, label) in labels.iter().enumerate() {
        let chip = Chip::new(ui, label, f32::INFINITY);
        if x + chip.size().x > right {
            return;
        }
        let rect = Rect::from_min_size(pos2(x, mid - HEIGHT / 2.0), chip.size());
        chip.paint(ui, rect.min);
        let named = ui.interact(rect, id.with(("tag", i)), Sense::hover());
        announce(&named, egui::Role::Label, label);
        x += rect.width() + GAP;
    }
}

/// One tag to switch on and off: the mark a post has, with a frame while it
/// is chosen.
fn toggle(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let color = if on { c.text } else { c.muted };
    let block = text::line(ui, label, text::UI, color, ui.available_width() - 24.0);
    let size = vec2(block.width() + 24.0, control::XS);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, label));
    let fill = if on {
        c.selected
    } else if response.hovered() {
        c.hover
    } else {
        c.surface
    };
    let line = if on {
        crate::widgets::line(ui.ctx(), c.text)
    } else {
        egui::Stroke::NONE
    };
    let round = corner(theme.radius.full);
    ui.painter()
        .rect(rect, round, fill, line, StrokeKind::Inside);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.full, &theme);
    }
    let at = rect.center() - block.size() / 2.0;
    block.paint(ui.painter(), at);
    response
}

/// Every tag to switch on and off under the name `group`; the new choice
/// once one was pressed.
pub fn toggles(ui: &mut Ui, group: &str, tags: &[ForumTag], chosen: &[Uuid]) -> Option<Vec<Uuid>> {
    let mut pressed = None;
    if Theme::of(ui.ctx()).floats {
        let labels: Vec<String> = tags.iter().map(label).collect();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let on = |i: usize| chosen.contains(&tags[i].id);
        let shown = ui.scope(|ui| float::several(ui, "tags", &labels, &on));
        pressed = shown.inner.map(|i| tags[i].id);
        return named(ui, &shown.response, group, tags, chosen, pressed);
    }
    let normal = std::mem::replace(&mut ui.spacing_mut().interact_size.y, control::XS);
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(space::S1_5);
        for tag in tags {
            let on = chosen.contains(&tag.id);
            if toggle(ui, &label(tag), on).clicked() {
                pressed = Some(tag.id);
            }
        }
    });
    ui.spacing_mut().interact_size.y = normal;
    named(ui, &row.response, group, tags, chosen, pressed)
}

/// Names the toggles, and turns the one pressed over.
fn named(
    ui: &Ui,
    row: &egui::Response,
    group: &str,
    tags: &[ForumTag],
    chosen: &[Uuid],
    pressed: Option<Uuid>,
) -> Option<Vec<Uuid>> {
    let named = ui.interact(row.rect, row.id.with("group"), Sense::hover());
    announce(&named, egui::Role::Group, group);
    let pressed = pressed?;
    let on = |tag: &Uuid| chosen.contains(tag) != (*tag == pressed);
    Some(tags.iter().map(|tag| tag.id).filter(on).collect())
}
