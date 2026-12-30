//! `MainSkeleton` (components/ui/Skeleton.tsx, `.ui-main-skeleton`): the
//! main column while a page loads. The shapes fade in only after 150ms, so
//! a fast answer never flashes them; screen readers hear "Wird geladen …".

use egui::{Color32, Id, Rect, Sense, Ui, Vec2, pos2};

use crate::theme::{Theme, corner, motion, space};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Eight lines of varying width (`kind="list"`).
    List,
    /// A title bar and two cards (`kind="overview"`).
    Overview,
}

const LINE_WIDTHS: [f32; 6] = [0.38, 0.86, 0.62, 0.74, 0.48, 0.92];
const DELAY: f64 = 0.150;

/// Tailwind's `animate-pulse`: how opaque a placeholder is now, 1 → .5 → 1
/// over 2s; 1 throughout under reduced motion.
pub fn pulse(ui: &Ui) -> f32 {
    if motion::reduced(ui.ctx()) {
        return 1.0;
    }
    super::motion::keep_moving(ui.ctx());
    let t = ui.input(|i| i.time) as f32;
    0.75 + 0.25 * (t * std::f32::consts::PI).cos()
}

/// How much of the placeholders in `rect` shows, 0 to 1: nothing for the
/// first 150 ms after `key` began to load, then they fade in. Ask every
/// frame while it loads.
pub fn appear(ui: &Ui, rect: Rect, key: Id) -> f32 {
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let frame = ctx.cumulative_frame_nr();
    // Shown since: reset when the skeleton was not on the last frame.
    let id = key.with("gelabber-skeleton");
    let (since, _) = ctx
        .data(|d| d.get_temp::<(f64, u64)>(id))
        .filter(|(_, last)| last + 1 >= frame)
        .unwrap_or((now, frame));
    ctx.data_mut(|d| d.insert_temp(id, (since, frame)));
    let response = ui.interact(rect, id.with("region"), Sense::hover());
    super::announce(
        &response,
        egui::Role::Status,
        gelabber_i18n::common::loading(),
    );
    let shown = now - since - DELAY;
    if shown <= 0.0 {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(-shown));
        return 0.0;
    }
    let alpha = if motion::reduced(ctx) {
        1.0
    } else {
        ((shown as f32) / motion::PANEL).clamp(0.0, 1.0)
    };
    if alpha < 1.0 {
        ctx.request_repaint();
    }
    alpha
}

/// Paints the skeleton into `rect` (padding 24, gap 24).
pub fn main(ui: &Ui, rect: Rect, kind: Kind, key: Id) {
    let alpha = appear(ui, rect, key);
    if alpha <= 0.0 {
        return;
    }
    let ctx = ui.ctx();
    let theme = Theme::of(ctx);
    let fill = theme.c.surface.gamma_multiply(alpha);
    let inner = rect.shrink(space::S6);
    let painter = ui.painter();
    let block = |r: Rect, color: Color32| painter.rect_filled(r, corner(theme.radius.sm), color);
    match kind {
        Kind::List => {
            let mut y = inner.top();
            for i in 0..8 {
                let w = inner.width() * LINE_WIDTHS[i % 6];
                block(
                    Rect::from_min_size(pos2(inner.left(), y), Vec2::new(w, 10.0)),
                    fill,
                );
                y += 10.0 + space::S4;
            }
        }
        Kind::Overview => {
            let title_w = (inner.width() * 0.7).min(420.0);
            block(
                Rect::from_min_size(inner.min, Vec2::new(title_w, 32.0)),
                fill,
            );
            let top = inner.top() + 32.0 + space::S6;
            let columns = ((inner.width() + space::S4) / (240.0 + space::S4))
                .floor()
                .max(1.0);
            let card_w = (inner.width() - space::S4 * (columns - 1.0)) / columns;
            for i in 0..2 {
                let row = (i as f32 / columns).floor();
                let col = i as f32 % columns;
                let card = Rect::from_min_size(
                    pos2(
                        inner.left() + col * (card_w + space::S4),
                        top + row * (106.0 + space::S4),
                    ),
                    Vec2::new(card_w, 106.0),
                );
                painter.rect(
                    card,
                    corner(theme.radius.lg),
                    theme.c.panel.gamma_multiply(alpha),
                    super::line(ctx, theme.c.border.gamma_multiply(alpha)),
                    egui::StrokeKind::Inside,
                );
                let c = card.shrink(space::S5 + 1.0);
                let mut y = c.top();
                for (w, h) in [(0.45, 14.0), (0.9, 10.0), (0.7, 10.0)] {
                    block(
                        Rect::from_min_size(pos2(c.left(), y), Vec2::new(c.width() * w, h)),
                        fill,
                    );
                    y += h + space::S3;
                }
            }
        }
    }
}

/// `SkeletonRows`: `count` rows of two lines (40% and 70% wide), 10px
/// tall and 8px apart, 16px between the rows; announced as loading.
pub fn rows(ui: &mut Ui, count: usize) {
    let response = shapes(ui, count);
    crate::widgets::announce(
        &response,
        egui::Role::Status,
        gelabber_i18n::common::loading(),
    );
}

/// [`rows`] without a word for screen readers: [`appear`] says it.
pub fn shapes(ui: &mut Ui, count: usize) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let height = count as f32 * (10.0 + 8.0 + 10.0) + count.saturating_sub(1) as f32 * 16.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut y = rect.top();
    for _ in 0..count {
        for share in [0.4, 0.7] {
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(rect.left(), y), Vec2::new(width * share, 10.0)),
                corner(theme.radius.sm),
                theme.c.surface,
            );
            y += 10.0 + 8.0;
        }
        y += 16.0 - 8.0;
    }
    response
}
