//! The parts of one view in a row, with a line under the chosen one that
//! glides to the next.

use egui::{Id, Key, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::motion::moved_rect;
use super::{eased, focus_ring_inset, keyboard_focus, rule_h};
use crate::text::{self, Block};
use crate::theme::{Theme, control, motion, space};

const GAP: f32 = space::S4;
const LINE: f32 = 2.0;

/// Draws the tabs named `labels` with `current` chosen; the one a click or
/// an arrow key chooses. Where the row is too wide, it scrolls.
pub fn tabs(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    labels: &[&str],
    current: usize,
) -> Option<usize> {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let id = Id::unique(("gelabber-tabs", id));
    let row = Rect::from_min_size(
        ui.cursor().min,
        vec2(ui.available_width(), control::MD + 1.0),
    );
    let across = match theme.floats {
        true => super::float::span(ui, row),
        false => row,
    };
    rule_h(ui.painter(), c.border, across.x_range(), row.bottom() - 1.0);
    let mut chosen = None;
    let mut focused = None;
    let strong = |on: bool| text::UI.weight(if on { 600.0 } else { 400.0 });
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(row));
    egui::ScrollArea::horizontal()
        .id_salt(id.with("scroll"))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut child, |ui| {
            // As wide as the chosen one's heavier letters, so that nothing
            // moves with the choice.
            let widths: Vec<f32> = labels
                .iter()
                .map(|label| Block::single(ui, label, strong(true), c.text).width())
                .collect();
            let total = widths.iter().sum::<f32>() + GAP * labels.len().saturating_sub(1) as f32;
            let (area, _) = ui.allocate_exact_size(vec2(total, row.height()), Sense::hover());
            let mut x = area.left();
            let mut line = None;
            for (i, (label, width)) in labels.iter().zip(&widths).enumerate() {
                let on = i == current;
                let rect = Rect::from_min_size(pos2(x, area.top()), vec2(*width, control::MD));
                // One Tab stop for the row, the chosen tab; the arrows move
                // between them.
                let stop = on || ui.memory(|m| m.has_focus(id.with(i)));
                let sense = if stop { Sense::click() } else { Sense::CLICK };
                let hit = rect.expand2(vec2(GAP / 2.0 - 1.0, 0.0));
                let response = ui.interact(hit, id.with(i), sense);
                response
                    .widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *label));
                if response.clicked() {
                    // The arrows go on from here.
                    response.request_focus();
                    chosen = Some(i);
                }
                if response.has_focus() {
                    focused = Some(i);
                }
                let lit = on || response.hovered();
                let color = eased(ui.ctx(), id.with(("hover", i)), lit, c.muted, c.text);
                let block = Block::single(ui, label, strong(on), color);
                block.paint(
                    ui.painter(),
                    pos2(x, rect.center().y - block.height() / 2.0),
                );
                if response.has_focus() && keyboard_focus(ui.ctx()) {
                    focus_ring_inset(
                        ui.painter(),
                        rect.expand2(vec2(6.0, 0.0)),
                        theme.radius.sm,
                        &theme,
                    );
                }
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if on {
                    line = Some(rect);
                }
                x += width + GAP;
            }
            let Some(at) = line else { return };
            ui.scroll_to_rect(at, None);
            // From the row's start, so that a scrolled or moved row does not
            // set it going.
            let from = pos2(at.left() - area.left(), row.height() - LINE);
            let under = Rect::from_min_size(from, vec2(at.width(), LINE));
            let bar = moved_rect(ui.ctx(), id.with("line"), under, motion::SMALL);
            let bar = bar.translate(area.min.to_vec2());
            ui.painter().rect_filled(bar, 1.0, c.text);
        });
    if let Some(i) = focused {
        let n = labels.len();
        let next = ui.input(|input| {
            if input.key_pressed(Key::ArrowLeft) {
                Some((i + n - 1) % n)
            } else if input.key_pressed(Key::ArrowRight) {
                Some((i + 1) % n)
            } else {
                None
            }
        });
        if let Some(next) = next {
            ui.memory_mut(|m| m.request_focus(id.with(next)));
            chosen = Some(next);
        }
    }
    ui.allocate_exact_size(Vec2::new(row.width(), row.height()), Sense::hover());
    chosen.filter(|i| *i != current)
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::screens::settings::prefs::{self, Motion};

    const LABELS: [&str; 3] = ["Übersicht", "Zugriff", "Webhooks"];

    fn harness(motion: Motion, width: f32) -> Harness<'static, usize> {
        let mut h = Harness::builder()
            .with_size(vec2(width, 100.0))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(move |ctx| {
                crate::fonts::install(ctx);
                crate::theme::set(ctx, Theme::dark());
                prefs::update(ctx, |p| p.motion = motion);
            })
            .build_ui_state(
                |ui, current: &mut usize| {
                    if let Some(next) = tabs(ui, "test", &LABELS, *current) {
                        *current = next;
                    }
                },
                0,
            );
        h.run_steps(3);
        h
    }

    /// Where the line under the chosen tab starts: the only shape as high.
    fn line(h: &Harness<'_, usize>) -> f32 {
        h.output()
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if (rect.rect.height() - LINE).abs() < 0.01 => {
                    Some(rect.rect.left())
                }
                _ => None,
            })
            .expect("the line")
    }

    #[test]
    fn the_line_glides_to_the_chosen_tab() {
        let mut h = harness(Motion::Full, 400.0);
        let from = line(&h);
        *h.state_mut() = 2;
        h.run_steps(4);
        let under_way = line(&h);
        h.run_steps(20);
        let to = line(&h);
        assert!(
            from < under_way && under_way < to,
            "{from} {under_way} {to}"
        );

        let mut h = harness(Motion::Reduce, 400.0);
        *h.state_mut() = 2;
        h.run_steps(1);
        assert_eq!(line(&h), to);
    }

    /// The arrow keys reach every tab, also where the row is too wide.
    #[test]
    fn the_keyboard_reaches_a_tab_out_of_sight() {
        let mut h = harness(Motion::Reduce, 160.0);
        assert!(h.get_by_label("Webhooks").rect().right() > 160.0);
        h.get_by_label("Übersicht").focus();
        h.run_steps(2);
        for current in [1, 2] {
            h.key_press(Key::ArrowRight);
            h.run_steps(30);
            assert_eq!(*h.state(), current);
        }
        let last = h.get_by_label("Webhooks").rect();
        assert!(last.left() >= 0.0 && last.right() <= 170.0, "{last:?}");
    }
}
