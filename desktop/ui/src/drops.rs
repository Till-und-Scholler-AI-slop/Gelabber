//! Files dragged over the window and dropped on it (GEL-307). The window
//! system names no place while they are dragged, so whoever takes them
//! takes a drop anywhere in the window and says so while it is drawn. The
//! end of the frame shows where to drop them, and says when nobody took
//! them (DropHint.tsx).

use egui::{Align2, Context, Id, LayerId, Order, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use gelabber_i18n::chat as texts;

use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::toasts::Toasts;

const HINT: TextStyle = TextStyle::new(14.0, 600.0, 1.4);
const PAD: egui::Vec2 = vec2(16.0, 12.0);
/// Around the hint, and the least its text needs beside the chat.
const MARGIN: f32 = 16.0;
const TEXT_MIN: f32 = 96.0;
const TEXT_MAX: f32 = 320.0;

/// Who takes files in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Taker {
    /// The open conversation, with its pane.
    Chat(Rect),
    /// A page or dialog that asks for a file itself.
    Form,
}

/// The conversation in `pane` takes the files.
pub fn chat_takes(ctx: &Context, pane: Rect) {
    set(ctx, Taker::Chat(pane));
}

/// A page or dialog with a file of its own takes them.
pub fn form_takes(ctx: &Context) {
    set(ctx, Taker::Form);
}

fn id() -> Id {
    Id::unique("gelabber-drop-taker")
}

fn set(ctx: &Context, taker: Taker) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(id(), (taker, frame)));
}

fn taker(ctx: &Context) -> Option<Taker> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(Taker, u64)>(id()))
        .filter(|(_, at)| *at == frame)
        .map(|(taker, _)| taker)
}

pub fn hovering(ctx: &Context) -> bool {
    ctx.input(|i| !i.raw.hovered_files.is_empty())
}

/// At the end of a signed-in frame, once every page and dialog drew.
pub fn show(ui: &Ui, toasts: &mut Toasts) {
    let ctx = ui.ctx();
    let taker = taker(ctx);
    if taker.is_none() && ctx.input(|i| !i.raw.dropped_files.is_empty()) {
        toasts.notify(texts::drop_not_attached());
    }
    if !hovering(ctx) {
        return;
    }
    let screen = ctx.content_rect();
    match taker {
        Some(Taker::Form) => {}
        Some(Taker::Chat(pane)) => {
            let strips = beside(screen, pane);
            let painter = ctx.layer_painter(layer());
            for strip in strips {
                painter.rect_filled(strip, 0.0, Theme::of(ctx).c.backdrop.gamma_multiply(0.6));
            }
            let widest = strips.into_iter().max_by(|a, b| {
                a.width()
                    .min(a.height())
                    .total_cmp(&b.width().min(b.height()))
            });
            if let Some(strip) = widest {
                hint(ui, strip);
            }
        }
        None => hint(ui, screen),
    }
}

/// The window around `pane`: left, right, above and below it.
fn beside(screen: Rect, pane: Rect) -> [Rect; 4] {
    [
        screen.with_max_x(pane.left()),
        screen.with_min_x(pane.right()),
        Rect::from_x_y_ranges(pane.x_range(), screen.top()..=pane.top()),
        Rect::from_x_y_ranges(pane.x_range(), pane.bottom()..=screen.bottom()),
    ]
}

/// Over dialogs and toasts.
fn layer() -> LayerId {
    LayerId::new(Order::Tooltip, Id::unique("gelabber-drop-hint"))
}

/// "Zieh Dateien auf den Chat, …" in the middle of `space`, if it fits.
fn hint(ui: &Ui, space: Rect) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let wrap = (space.width() - 2.0 * (MARGIN + PAD.x)).min(TEXT_MAX);
    if wrap < TEXT_MIN {
        return;
    }
    let text = Block::wrapped(ui, texts::drop_hint(), HINT, c.text, wrap);
    let card = Align2::CENTER_CENTER.anchor_size(space.center(), text.size() + 2.0 * PAD);
    let card = crate::widgets::snap(ui.ctx(), card);
    if card.height() + 2.0 * MARGIN > space.height() {
        return;
    }
    let painter = ui.ctx().layer_painter(layer());
    painter.add(theme.shadow_2.as_shape(card, corner(theme.radius.md)));
    painter.rect(
        card,
        corner(theme.radius.md),
        c.elevated,
        Stroke::new(2.0, c.accent),
        StrokeKind::Inside,
    );
    text.paint(&painter, card.min + PAD);
    let response = ui.interact(card, id().with("hint"), Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, texts::drop_hint());
}
