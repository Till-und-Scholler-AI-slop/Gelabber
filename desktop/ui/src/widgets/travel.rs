//! Something that leaves one place and arrives at another, drawn by
//! different code: a server's picture on its way from a dialog to the rail.

use egui::{Context, Id, Rect};

use super::motion::moved_rect;
use crate::theme::motion;

#[derive(Clone, Copy)]
struct Journey {
    from: Rect,
    /// When it left.
    left: f64,
    /// The frame its new place first showed in.
    set_out: Option<u64>,
}

/// How long its new place may take to show.
const PATIENCE: f64 = 5.0;

/// `id` leaves `from`; it sets out once its new place shows.
pub fn leave(ctx: &Context, id: Id, from: Rect) {
    let journey = Journey {
        from,
        left: ctx.input(|i| i.time),
        set_out: None,
    };
    ctx.data_mut(|d| d.insert_temp(id, journey));
}

/// Where `id` is on its way to `to`; `None` when it is there.
pub fn on_the_way(ctx: &Context, id: Id, to: Rect) -> Option<Rect> {
    let journey: Journey = ctx.data(|d| d.get_temp(id))?;
    let frame = ctx.cumulative_frame_nr();
    let set_out = journey.set_out.unwrap_or(frame);
    let late = journey.set_out.is_none() && ctx.input(|i| i.time) - journey.left > PATIENCE;
    let target = if set_out == frame { journey.from } else { to };
    let at = moved_rect(ctx, id, target, motion::STAGE);
    if late || motion::reduced(ctx) || (set_out != frame && at == to) {
        ctx.data_mut(|d| d.remove::<Journey>(id));
        return None;
    }
    let journey = Journey {
        set_out: Some(set_out),
        ..journey
    };
    ctx.data_mut(|d| d.insert_temp(id, journey));
    ctx.request_repaint();
    Some(at)
}

#[cfg(test)]
mod tests {
    use egui::{Id, Rect, pos2, vec2};

    use super::{leave, on_the_way};

    fn places(reduced: bool) -> Vec<Option<f32>> {
        let ctx = egui::Context::default();
        crate::platform::motion::set_system(&ctx, Some(reduced));
        let id = Id::unique("travel");
        let at = |x: f32| Rect::from_min_size(pos2(x, 0.0), vec2(10.0, 10.0));
        let mut seen = Vec::new();
        for step in 0..12 {
            let input = egui::RawInput {
                time: Some(f64::from(step) * 0.05),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                if step == 0 {
                    leave(ui.ctx(), id, at(100.0));
                } else {
                    seen.push(on_the_way(ui.ctx(), id, at(0.0)).map(|r| r.left()));
                }
            });
            output.textures_delta.clear();
        }
        seen
    }

    #[test]
    fn it_moves_from_the_old_place_to_the_new_one() {
        let seen = places(false);
        assert_eq!(seen[0], Some(100.0));
        let middle = seen[2].expect("still on its way");
        assert!(0.0 < middle && middle < 100.0, "{middle}");
        assert_eq!(seen.last(), Some(&None));
    }

    #[test]
    fn under_reduced_motion_it_is_there_at_once() {
        assert_eq!(places(true)[0], None);
    }
}
