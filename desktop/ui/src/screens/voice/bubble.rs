//! A word about one control of the call bar, over it and pointing at it.
//! The bar itself does not move.

use egui::{Id, Order, Rect, Sense, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::motion::{self, Entrance};
use crate::widgets::{Button, IconButton};

const WIDTH: f32 = 300.0;
const POINT: f32 = 6.0;
const CLOSE: f32 = crate::theme::control::XS;

#[derive(Clone, Copy, Debug)]
pub struct Bubble<'a> {
    pub words: &'a str,
    /// What to do about it.
    pub action: Option<&'a str>,
    /// Good news, which go by themselves.
    pub good: bool,
    /// What "Schließen" is called.
    pub close: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Action,
    Close,
}

impl Bubble<'_> {
    /// Draws it over `control`, under dialogs and menus.
    pub fn show(self, ctx: &egui::Context, control: Rect) -> Option<Pressed> {
        crate::theme::on_page(ctx, || self.draw(ctx, control))
    }

    fn draw(self, ctx: &egui::Context, control: Rect) -> Option<Pressed> {
        let theme = Theme::of(ctx);
        let c = theme.c;
        let window = ctx.content_rect().shrink(space::S2);
        let tip = pos2(control.center().x, control.top() - space::S1);
        let mut pressed = None;
        let id = Id::unique("gelabber-call-bubble");
        egui::Area::new(id)
            .order(Order::Middle)
            .fixed_pos(window.min)
            .constrain(false)
            .fade_in(false)
            .sense(Sense::hover())
            .show(ctx, |ui| {
                let pad = space::S3;
                let close = if self.good { 0.0 } else { CLOSE };
                let icon = icons::MD + space::S2;
                let room = WIDTH.min(window.width()) - 2.0 * pad - icon - close;
                let style = text::UI.weight(600.0);
                let words = Block::wrapped(ui, self.words, style, c.text, room);
                let button = self.action.map(|label| Button::new(label).small());
                let button_w = button.as_ref().map_or(0.0, |b| b.natural_width(ui));
                let line = words
                    .height()
                    .max(if self.good { icons::MD } else { CLOSE });
                let under = if button.is_some() {
                    space::S2 + crate::theme::control::SM
                } else {
                    0.0
                };
                let inner = vec2(words.width().max(button_w), line + under);
                let size = inner + vec2(2.0 * pad + icon + close, 2.0 * pad);
                let left = (tip.x - size.x / 2.0)
                    .min(window.right() - size.x)
                    .max(window.left());
                let rect = Rect::from_min_size(pos2(left, tip.y - POINT - size.y), size);
                let shown = motion::shown(ctx, ui.layer_id(), Entrance::From(tip));
                let painter = ui.painter().clone();
                let radius = corner(theme.radius.lg);
                painter.add(motion::faded(
                    theme.shadow_1.as_shape(rect, radius).into(),
                    shown.surface,
                ));
                let fill = c.elevated.gamma_multiply(shown.surface);
                let edge = c.border.gamma_multiply(shown.surface);
                painter.rect(
                    rect,
                    radius,
                    fill,
                    crate::widgets::line(ctx, edge),
                    StrokeKind::Inside,
                );
                ui.multiply_opacity(shown.content);
                // The point covers the edge it grows from.
                let foot = rect.bottom() - 1.0;
                let sides = [
                    pos2(tip.x - POINT, foot),
                    pos2(tip.x, foot + POINT),
                    pos2(tip.x + POINT, foot),
                ];
                painter.add(Shape::convex_polygon(
                    sides.to_vec(),
                    c.elevated,
                    Stroke::NONE,
                ));
                painter.line(sides.to_vec(), crate::widgets::line(ctx, c.border));

                // A press on it is not one on the page below.
                ui.interact(rect, id.with("body"), Sense::click());
                let mid = rect.top() + pad + line / 2.0;
                let (icon, ink) = if self.good {
                    (Icon::Check, c.online_text)
                } else {
                    (Icon::Warning, c.warning)
                };
                let at = pos2(rect.left() + pad, mid - icons::MD / 2.0);
                icons::paint(ui.painter(), icon, at, icons::MD, ink);
                let x = rect.left() + pad + icons::MD + space::S2;
                let at = Rect::from_min_size(pos2(x, mid - words.height() / 2.0), words.size());
                words.paint(ui.painter(), at.min);
                let said = ui.interact(at, id.with("words"), Sense::hover());
                crate::widgets::announce(&said, egui::Role::Status, self.words);
                if let Some(button) = button {
                    let top = rect.top() + pad + line + space::S2;
                    let height = crate::theme::control::SM;
                    let at = Rect::from_min_size(pos2(x, top), vec2(button_w, height));
                    if ui.put(at, button).clicked() {
                        pressed = Some(Pressed::Action);
                    }
                }
                if !self.good {
                    let at = Rect::from_min_size(
                        pos2(rect.right() - space::S2 - CLOSE, mid - CLOSE / 2.0),
                        Vec2::splat(CLOSE),
                    );
                    let button = IconButton::new(Icon::Close, self.close)
                        .size(CLOSE)
                        .icon_size(icons::SM);
                    if ui.add(button.at(at)).clicked() {
                        pressed = Some(Pressed::Close);
                    }
                }
            });
        pressed
    }
}
