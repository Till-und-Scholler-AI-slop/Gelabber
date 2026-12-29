//! A part of a page or dialog that opens under what it belongs to.

use egui::{Id, Rect, Sense, Ui, UiBuilder, vec2};

use super::motion::settle;
use crate::theme::motion;

/// Draws `content` as far as it is unfolded: nothing while closed, and on
/// the way it grows from its top edge as it fades in.
pub fn unfold(ui: &mut Ui, id: Id, open: bool, content: impl FnOnce(&mut Ui)) {
    let t = settle(ui.ctx(), id, if open { 1.0 } else { 0.0 }, motion::SMALL);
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
