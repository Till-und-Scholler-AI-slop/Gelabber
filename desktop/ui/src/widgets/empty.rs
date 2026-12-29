//! An empty page: a short sentence and what to do about it, in the middle.

use egui::{Align, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::Button;
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};

/// The widest a sentence runs.
const MEASURE: f32 = 420.0;

/// Draws `sentence` with `actions` under it in the middle of `rect`; the
/// first action is the page's main one. Returns the one pressed.
pub fn empty(ui: &mut Ui, rect: Rect, sentence: &str, actions: Vec<Button<'_>>) -> Option<usize> {
    let c = Theme::of(ui.ctx()).c;
    let room = (rect.width() - 2.0 * space::S6).min(MEASURE);
    let style = text::TITLE_SM;
    let mut job = text::job(sentence, style, c.text, Some(room));
    job.halign = Align::Center;
    let block = Block::new(ui, job, style);
    let widths: Vec<f32> = actions.iter().map(|b| b.natural_width(ui)).collect();
    let gaps = space::S2 * widths.len().saturating_sub(1) as f32;
    let row = widths.iter().sum::<f32>() + gaps;
    let beside = row <= rect.width() - 2.0 * space::S6;
    let rows = match actions.len() {
        0 => 0.0,
        _ if beside => 1.0,
        n => n as f32,
    };
    let buttons = rows * (control::MD + space::S2);
    let total = block.height() + space::S2 + buttons;
    let mut y = (rect.center().y - total / 2.0).max(rect.top() + space::S4);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("empty"));
    let line = Rect::from_center_size(
        pos2(rect.center().x, y + block.height() / 2.0),
        vec2(block.width(), block.height()),
    );
    let read = child.interact(line, child.scope_id().with("sentence"), Sense::hover());
    super::announce(&read, egui::Role::Label, sentence);
    // Laid out centred: painted from its middle.
    block.paint(child.painter(), pos2(rect.center().x, y));
    y += block.height() + space::S4;
    let mut x = rect.center().x - row / 2.0;
    let mut pressed = None;
    for (i, (button, width)) in actions.into_iter().zip(widths).enumerate() {
        let min = if beside {
            pos2(x, y)
        } else {
            pos2(rect.center().x - width / 2.0, y)
        };
        let at = Rect::from_min_size(min, vec2(width, control::MD));
        if child.put(at, button).clicked() {
            pressed = Some(i);
        }
        if beside {
            x += width + space::S2;
        } else {
            y += control::MD + space::S2;
        }
    }
    pressed
}
