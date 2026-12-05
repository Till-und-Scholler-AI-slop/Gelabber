//! The notices under the top bar (components/topNotices.css): the
//! connection pill ([`super::connection`]), the version notice
//! ([`super::version_notice`]) and the update notice. Each says where it
//! is in the frame it draws; a new message's toast starts under one it
//! would cover (GEL-513), as a phone's pop-up starts under
//! `--lr-top-notices` on the web.

use std::collections::HashMap;

use egui::{Context, Id, Rangef, Rect};

/// Each notice's place and the pass it was drawn in.
#[derive(Clone, Default)]
struct Seen(HashMap<&'static str, (u64, Rect)>);

fn seen_id() -> Id {
    Id::unique("gelabber-top-notices")
}

/// The notice `key` is at `rect` in this pass. A new place draws the next
/// frame, so what keeps clear of it moves at once.
pub fn report(ctx: &Context, key: &'static str, rect: Rect) {
    let pass = ctx.cumulative_pass_nr();
    let moved = ctx.data_mut(|d| {
        let seen = d.get_temp_mut_or_default::<Seen>(seen_id());
        seen.0
            .insert(key, (pass, rect))
            .is_none_or(|(_, was)| was != rect)
    });
    if moved {
        ctx.request_repaint();
    }
}

/// The bottom of the lowest notice drawn in this pass or the last one
/// whose width meets `x`; `None` without one.
pub fn bottom_over(ctx: &Context, x: Rangef) -> Option<f32> {
    let pass = ctx.cumulative_pass_nr();
    let seen = ctx.data(|d| d.get_temp::<Seen>(seen_id()))?;
    let mut last_pass = false;
    let bottom = seen
        .0
        .values()
        .filter(|(at, rect)| {
            pass.saturating_sub(*at) <= 1 && rect.max.x > x.min && rect.min.x < x.max
        })
        .inspect(|(at, _)| last_pass |= *at < pass)
        .map(|(_, rect)| rect.bottom())
        .reduce(f32::max);
    // One from the last pass may be gone in this one: look again.
    if last_pass {
        ctx.request_repaint();
    }
    bottom
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// One pass of `ctx` running `draw`; no painter takes its uploads.
    fn pass(ctx: &Context, draw: impl FnMut(&mut egui::Ui)) {
        let mut output = ctx.run_ui(Default::default(), draw);
        output.textures_delta.clear();
    }

    #[test]
    fn only_a_notice_over_the_range_and_still_drawn_counts() {
        let ctx = Context::default();
        let pill = Rect::from_min_max(pos2(100.0, 60.0), pos2(300.0, 94.0));
        let card = Rect::from_min_max(pos2(80.0, 60.0), pos2(400.0, 140.0));
        let over = |ctx: &Context, from: f32| bottom_over(ctx, Rangef::new(from, 460.0));
        pass(&ctx, |ui| {
            report(ui.ctx(), "pill", pill);
            report(ui.ctx(), "card", card);
            assert_eq!(over(ui.ctx(), 350.0), Some(140.0));
            assert_eq!(over(ui.ctx(), 250.0), Some(140.0));
            // Touching an edge is not covering it.
            assert_eq!(over(ui.ctx(), 400.0), None);
        });
        // Not drawn again: it counts for one more pass, then not.
        pass(&ctx, |ui| {
            report(ui.ctx(), "pill", pill);
            assert_eq!(over(ui.ctx(), 250.0), Some(140.0));
        });
        pass(&ctx, |ui| {
            report(ui.ctx(), "pill", pill);
            assert_eq!(over(ui.ctx(), 250.0), Some(94.0));
        });
    }
}
