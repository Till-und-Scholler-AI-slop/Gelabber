//! What hangs under the top bar (components/topNotices.css): the
//! connection pill ([`super::connection`]), the version notice
//! ([`super::version_notice`]), the update notice, the operator's notice
//! ([`super::operator_notice`], under the others), the theme tried on (under
//! them all) and, in a narrow window,
//! the strip that says who is live (`voice::hint::strip`). Each reports
//! where it is in the pass it draws; a new message's toast starts under
//! one it would cover in a narrow window (GEL-513), as a phone's pop-up
//! starts under the header, the Live strip and `--lr-top-notices` on the
//! web.
//!
//! The toasts draw before some of these, so they read the places of the
//! last whole pass. A pass whose places differ from the last one's asks
//! for another, so a notice that comes or goes moves the toasts at once,
//! and nothing repaints while the places stay.

use std::collections::HashMap;

use egui::{Context, Rangef, Rect, Ui, ViewportId, plugin::Plugin};

/// The theme tried on (`settings::themes::preview_bar`) hangs under all the
/// others, so none of them makes room for it.
pub const THEME_BAR: &str = "gelabber-theme-bar";

type Places = HashMap<&'static str, Rect>;

/// Per window: the places reported in this pass and in the last one.
#[derive(Default)]
struct TopNotices {
    viewports: HashMap<ViewportId, (Places, Places)>,
}

impl Plugin for TopNotices {
    fn debug_name(&self) -> &'static str {
        "gelabber::top_notices"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let Some((current, last)) = self.viewports.get_mut(&ui.ctx().viewport_id()) else {
            return;
        };
        if current != last {
            ui.ctx().request_repaint();
        }
        *last = std::mem::take(current);
    }
}

/// Registers the places once per context (`style::apply`).
pub fn install(ctx: &Context) {
    ctx.add_plugin(TopNotices::default());
}

/// `key` is at `rect` in this pass.
pub fn report(ctx: &Context, key: &'static str, rect: Rect) {
    let viewport = ctx.viewport_id();
    ctx.with_plugin(|p: &mut TopNotices| {
        p.viewports.entry(viewport).or_default().0.insert(key, rect);
    });
}

/// The bottom of the lowest notice of the last pass whose width meets `x`;
/// `None` without one.
pub fn bottom_over(ctx: &Context, x: Rangef) -> Option<f32> {
    lowest(ctx, x, |_| true)
}

/// [`bottom_over`] without `own`'s place and [`THEME_BAR`]'s: where a notice
/// that stacks under the others starts, wherever it was in the last pass.
pub fn bottom_over_others(ctx: &Context, x: Rangef, own: &str) -> Option<f32> {
    lowest(ctx, x, |key| key != own && key != THEME_BAR)
}

fn lowest(ctx: &Context, x: Rangef, counts: impl Fn(&str) -> bool) -> Option<f32> {
    let viewport = ctx.viewport_id();
    ctx.with_plugin(|p: &mut TopNotices| {
        p.viewports.get(&viewport).and_then(|(_, last)| {
            last.iter()
                .filter(|(key, _)| counts(key))
                .map(|(_, rect)| rect)
                .filter(|rect| rect.max.x > x.min && rect.min.x < x.max)
                .map(|rect| rect.bottom())
                .reduce(f32::max)
        })
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// One pass of `ctx` running `draw`; whether it asked for another.
    fn pass(ctx: &Context, draw: impl FnMut(&mut Ui)) -> bool {
        let mut output = ctx.run_ui(Default::default(), draw);
        // No painter takes the uploads here.
        output.textures_delta.clear();
        output.viewport_output[&ViewportId::ROOT]
            .repaint_delay
            .is_zero()
    }

    #[test]
    fn the_last_pass_counts_and_only_a_change_repaints() {
        let ctx = Context::default();
        install(&ctx);
        let pill = Rect::from_min_max(pos2(100.0, 60.0), pos2(300.0, 94.0));
        let card = Rect::from_min_max(pos2(80.0, 60.0), pos2(400.0, 140.0));
        let over = |ctx: &Context, from: f32| bottom_over(ctx, Rangef::new(from, 460.0));
        assert!(pass(&ctx, |ui| {
            assert_eq!(over(ui.ctx(), 250.0), None);
            report(ui.ctx(), "pill", pill);
            report(ui.ctx(), "card", card);
        }));
        pass(&ctx, |ui| {
            assert_eq!(over(ui.ctx(), 350.0), Some(140.0));
            assert_eq!(over(ui.ctx(), 250.0), Some(140.0));
            // Touching an edge is not covering it.
            assert_eq!(over(ui.ctx(), 400.0), None);
            report(ui.ctx(), "pill", pill);
        });
        // The card was not drawn again: gone from the next pass on. The
        // same places, pass after pass, ask for no other one (egui's own
        // first passes may).
        let steady = (0..4)
            .map(|_| {
                pass(&ctx, |ui| {
                    assert_eq!(over(ui.ctx(), 250.0), Some(94.0));
                    report(ui.ctx(), "pill", pill);
                })
            })
            .collect::<Vec<_>>();
        assert!(
            !steady[3],
            "the same places ask for no other pass: {steady:?}"
        );
        // The pill goes too: the pass says so, and the next has nothing.
        assert!(pass(&ctx, |_| {}));
        pass(&ctx, |ui| assert_eq!(over(ui.ctx(), 250.0), None));
    }
}
