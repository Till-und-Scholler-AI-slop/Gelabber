//! A forum's tags as chips (web forums/TagChips.tsx): those of a post, and
//! those to switch on and off.

use egui::{Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::ForumTag;
use uuid::Uuid;

use crate::screens::shell::dialogs;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::announce;

const TAG: TextStyle = TextStyle::new(12.0, 400.0, 1.5);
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

/// Every tag to switch on and off under the name `group`; the new choice
/// once one was pressed.
pub fn toggles(ui: &mut Ui, group: &str, tags: &[ForumTag], chosen: &[Uuid]) -> Option<Vec<Uuid>> {
    let mut pressed = None;
    let normal = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 32.0);
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        for tag in tags {
            let on = chosen.contains(&tag.id);
            if dialogs::chip(ui, &label(tag), on).clicked() {
                pressed = Some(tag.id);
            }
        }
    });
    ui.spacing_mut().interact_size.y = normal;
    let named = ui.interact(
        row.response.rect,
        row.response.id.with("group"),
        Sense::hover(),
    );
    announce(&named, egui::Role::Group, group);
    let pressed = pressed?;
    let on = |tag: &Uuid| chosen.contains(tag) != (*tag == pressed);
    Some(tags.iter().map(|tag| tag.id).filter(on).collect())
}
