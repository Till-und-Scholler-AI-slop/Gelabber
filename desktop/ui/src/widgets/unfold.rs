//! A part of a page or dialog that opens under what it belongs to:
//! [`unfold`] moves what is under it along, [`details`] puts it behind a
//! small button.

use egui::{Id, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

use super::motion::settle;
use super::{focus_ring, keyboard_focus};
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, motion};

/// How far open the part `id` is, from 0 to 1. A new one starts where it
/// stands; a change of mind turns around where it is.
pub fn openness(ctx: &egui::Context, id: Id, open: bool) -> f32 {
    settle(ctx, id, if open { 1.0 } else { 0.0 }, motion::SMALL)
}

/// Draws `content` as far as it is unfolded: nothing while closed, and on
/// the way it grows from its top edge as it fades in.
pub fn unfold(ui: &mut Ui, id: Id, open: bool, content: impl FnOnce(&mut Ui)) {
    let t = openness(ui.ctx(), id, open);
    if t <= 0.0 {
        return;
    }
    let height = id.with("height");
    let full: f32 = ui.data(|d| d.get_temp(height)).unwrap_or(0.0);
    let at = ui.available_rect_before_wrap();
    let shown = if t < 1.0 { full * t } else { f32::INFINITY };
    let place = Rect::from_min_size(at.min, vec2(at.width(), f32::INFINITY));
    let mut child = ui.new_child(UiBuilder::new().max_rect(place).id_salt(id));
    child.multiply_opacity(t);
    if t < 1.0 {
        let clip = Rect::from_min_size(at.min, vec2(at.width(), shown)).expand2(vec2(24.0, 0.0));
        child.set_clip_rect(clip.intersect(ui.clip_rect()));
    }
    content(&mut child);
    let measured = child.min_rect().height();
    if (measured - full).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(height, measured));
        ui.ctx().request_discard("unfolded height"); // i18n-ok
    }
    ui.allocate_exact_size(vec2(at.width(), measured.min(shown)), Sense::hover());
}

/// A small button that opens `add` under it and closes it again.
pub fn details(ui: &mut Ui, id: Id, label: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, text::META, c.muted);
    let size = Vec2::new(ICON + 4.0 + block.width() + 4.0, ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_expanded(open));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    let color = if response.hovered() { c.text } else { c.muted };
    let mid = rect.center().y;
    let mark = pos2(rect.left(), mid - ICON / 2.0);
    if open {
        icons::paint(ui.painter(), Icon::Chevron, mark, ICON, color);
    } else {
        icons::paint_turned(ui.painter(), Icon::Chevron, mark, ICON, color, 3);
    }
    let block = Block::single(ui, label, text::META, color);
    let at = pos2(rect.left() + ICON + 4.0, mid - block.height() / 2.0);
    block.paint(ui.painter(), at);
    unfold(ui, id.with("fold"), open, add);
    response
}

/// The least height a pointer needs.
const ROW: f32 = 24.0;
const ICON: f32 = 14.0;

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;

    use super::*;
    use crate::screens::settings::prefs::{self, Motion};

    /// Whether it is open, and where what lies under it starts.
    type Stand = (bool, f32);

    fn harness(motion: Motion, open: bool) -> Harness<'static, Stand> {
        let mut h = Harness::builder()
            .with_size(vec2(300.0, 300.0))
            .with_step_dt(1.0 / 60.0)
            .with_context_setup(move |ctx| prefs::update(ctx, |p| p.motion = motion))
            .build_ui_state(
                |ui, (open, under): &mut Stand| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let top = ui.cursor().top();
                    unfold(ui, Id::unique("part"), *open, |ui| {
                        ui.allocate_space(vec2(100.0, 80.0));
                    });
                    *under = ui.cursor().top() - top;
                },
                (open, 0.0),
            );
        h.run_steps(3);
        h
    }

    /// It grows and shrinks under way, and what is open from the start
    /// stands at once.
    #[test]
    fn it_opens_and_closes_under_way() {
        let mut h = harness(Motion::Full, false);
        assert_eq!(h.state().1, 0.0);
        for (open, end) in [(true, 80.0), (false, 0.0)] {
            h.state_mut().0 = open;
            h.run_steps(4);
            let under = h.state().1;
            assert!(under > 0.0 && under < 80.0, "{open}: {under}");
            h.run_steps(20);
            assert_eq!(h.state().1, end);
        }
        assert_eq!(harness(Motion::Full, true).state().1, 80.0);
    }

    #[test]
    fn under_reduced_motion_it_is_there_at_once() {
        let mut h = harness(Motion::Reduce, false);
        h.state_mut().0 = true;
        h.run_steps(1);
        assert_eq!(h.state().1, 80.0);
    }
}
