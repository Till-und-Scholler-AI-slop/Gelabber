//! `Modal` (components/Modal.tsx, `.gel-modal` in ui.css): a centred
//! elevated card over the backdrop, title, close button, scrolling body
//! and an optional footer.

use egui::{Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2};

use super::IconButton;
use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModalWidth {
    /// 448px.
    #[default]
    Default,
    /// 512px.
    Wide,
    /// 640px.
    Large,
    /// 1152px, and as tall as the window leaves: the body gets all of the
    /// height and scrolls in itself.
    Page,
}

impl ModalWidth {
    fn px(self) -> f32 {
        match self {
            Self::Default => 448.0,
            Self::Wide => 512.0,
            Self::Large => 640.0,
            Self::Page => 1152.0,
        }
    }
}

pub struct ModalOutput<R> {
    pub inner: R,
    /// Esc, "Schließen" or a backdrop click; with `dirty` input only Esc or
    /// "Schließen" once "Änderungen verwerfen?" was answered with yes.
    pub close_requested: bool,
}

#[must_use]
pub struct Modal<'a> {
    id: Id,
    title: &'a str,
    width: ModalWidth,
    dirty: bool,
    covered: bool,
}

impl<'a> Modal<'a> {
    pub fn new(id: impl std::hash::Hash + std::fmt::Debug, title: &'a str) -> Self {
        Self {
            id: Id::unique(("gelabber-modal", id)),
            title,
            width: ModalWidth::Default,
            dirty: false,
            covered: false,
        }
    }

    pub fn width(mut self, width: ModalWidth) -> Self {
        self.width = width;
        self
    }

    /// With unsaved input a backdrop click does not close it, and Esc or
    /// "Schließen" ask first (modalClose.ts `requestClose`).
    pub fn dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }

    /// Another dialog is open over this one: Esc is that one's, and this one
    /// neither closes nor asks.
    pub fn covered(mut self, covered: bool) -> Self {
        self.covered = covered;
        self
    }

    /// `body` fills the 8/24/24 padded body (column, gap 20 is up to the
    /// caller); `footer`, when given, the right-aligned footer row.
    pub fn show<R>(
        self,
        ctx: &egui::Context,
        body: impl FnOnce(&mut Ui) -> R,
        footer: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ModalOutput<R> {
        crate::theme::on_page(ctx, || self.draw(ctx, body, footer))
    }

    fn draw<R>(
        self,
        ctx: &egui::Context,
        body: impl FnOnce(&mut Ui) -> R,
        footer: Option<&mut dyn FnMut(&mut Ui)>,
    ) -> ModalOutput<R> {
        let theme = Theme::of(ctx);
        let c = theme.c;
        let screen = ctx.content_rect();
        let mut inner = None;
        let height_id = self.id.with("height");
        let last_height: f32 = ctx.data(|d| d.get_temp(height_id)).unwrap_or(200.0);
        // Focus starts on the first focusable element, the close button,
        // unless the body asks for its own (`autoFocus`, `initialFocus`).
        let first = super::field::mounted(ctx, self.id.with("mounted"));
        // "Änderungen verwerfen?" is open over it: the Esc is the question's.
        let asking_id = self.id.with("discard");
        let mut asking =
            !first && !self.covered && ctx.data(|d| d.get_temp::<bool>(asking_id)).unwrap_or(false);
        let mut close = !asking && !self.covered && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let area = egui::Area::new(self.id)
            .order(Order::Foreground)
            .fixed_pos(screen.min);
        // Like a modal <dialog>: what is under it takes no clicks or Tab.
        ctx.memory_mut(|m| m.set_modal_layer(area.layer()));
        super::opener::dialog_shown(ctx, area.layer());
        area.show(ctx, |ui| {
            // Backdrop.
            let backdrop = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, c.backdrop);
            let width = self.width.px().min(screen.width() - 32.0);
            let max_h = screen.height() - 32.0;
            let page = self.width == ModalWidth::Page;
            let height = if page { max_h } else { last_height.min(max_h) };
            let card = Rect::from_center_size(screen.center(), Vec2::new(width, height));
            let card = super::snap(ctx, card);
            if backdrop.clicked()
                && !self.dirty
                && !ui.input(|i| i.pointer.interact_pos().is_some_and(|p| card.contains(p)))
            {
                close = true;
            }
            let painter = ui.painter().clone();
            painter.add(theme.shadow_2.as_shape(card, corner(theme.radius.xl)));
            painter.rect(
                card,
                corner(theme.radius.xl),
                c.elevated,
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            // Header: padding 20 64 12 24.
            let title = Block::wrapped(ui, self.title, text::TITLE_SM, c.text, width - 2.0 - 88.0);
            title.paint(&painter, pos2(card.left() + 25.0, card.top() + 21.0));
            let heading = ui.interact(
                Rect::from_min_size(pos2(card.left() + 25.0, card.top() + 21.0), title.size()),
                ui.scope_id().with("modal-title"),
                Sense::hover(),
            );
            super::announce(&heading, egui::Role::Heading, self.title);
            let close_rect = Rect::from_min_size(
                pos2(card.right() - 12.0 - 36.0, card.top() + 12.0),
                Vec2::splat(36.0),
            );
            let focus_before = ctx.memory(|m| m.focused());
            let body_top = card.top() + 1.0 + 20.0 + title.height() + 12.0 + 8.0;
            // The scroll box takes the padding too: focus rings and the
            // picker's bleeding rows show in it, as in the browser.
            let body_rect = Rect::from_min_max(
                pos2(card.left() + 1.0, body_top - 8.0),
                pos2(card.right() - 1.0, card.top() + max_h),
            );
            let mut used_bottom = body_top;
            // `.gel-modal__body` scrolls once the card reaches its max-height.
            let footer_h = if footer.is_some() {
                1.0 + 12.0 + 36.0 + 16.0
            } else {
                0.0
            };
            // The bottom padding scrolls with the body, so a scrolled body shows
            // its content down to the footer, as `.gel-modal__body` does.
            let body_max = (card.top() + max_h - body_top - footer_h - 1.0).max(0.0) + 8.0;
            if page {
                used_bottom = card.bottom() - 1.0 - footer_h;
                let room = Rect::from_min_max(
                    pos2(card.left() + 25.0, body_top),
                    pos2(card.right() - 25.0, used_bottom - 24.0),
                );
                ui.scope_builder(UiBuilder::new().max_rect(room), |ui| {
                    inner = Some(body(ui));
                });
            } else {
                ui.scope_builder(UiBuilder::new().max_rect(body_rect), |ui| {
                    // The bar floats in the padding: a body that scrolls is
                    // as wide as one that does not, and as the footer.
                    let gutter = ui.spacing().scroll.floating_allocated_width;
                    ui.spacing_mut().scroll.floating_allocated_width = 0.0;
                    egui::ScrollArea::vertical()
                        .id_salt(self.id.with("body"))
                        .max_height(body_max)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().scroll.floating_allocated_width = gutter;
                            egui::Frame::NONE
                                .inner_margin(egui::Margin {
                                    left: 24,
                                    right: 24,
                                    top: 8,
                                    bottom: 24,
                                })
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    inner = Some(body(ui));
                                });
                        });
                    used_bottom = ui.min_rect().bottom().max(body_top + 24.0);
                });
            }
            let mut bottom = used_bottom;
            if let Some(footer) = footer {
                crate::widgets::rule_h(
                    &painter,
                    c.border,
                    card.left() + 1.0..=card.right() - 1.0,
                    bottom,
                );
                let footer_rect = Rect::from_min_max(
                    pos2(card.left() + 25.0, bottom + 1.0 + 12.0),
                    pos2(card.right() - 25.0, bottom + 1.0 + 12.0 + 36.0),
                );
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(footer_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        footer(ui);
                    },
                );
                bottom = footer_rect.bottom() + 16.0;
            }
            // Last in the Tab order, as it is last in the DOM; focused
            // first only when the dialog asked for nothing else.
            let close_button = ui.add(
                IconButton::new(Icon::Close, gelabber_i18n::common::close())
                    .icon_size(18.0)
                    .at(close_rect),
            );
            if first && ctx.memory(|m| m.focused()) == focus_before {
                close_button.request_focus();
            }
            if close_button.clicked() {
                close = true;
            }
            let measured = bottom + 1.0 - card.top();
            if (measured - last_height).abs() > 0.5 {
                ctx.data_mut(|d| d.insert_temp(height_id, measured));
                ctx.request_discard("modal height"); // i18n-ok
            }
        });
        // Esc or "Schließen" with unsaved input (a backdrop click does not
        // close then): asked first, with the web's DISCARD_CHANGES.
        if close && self.dirty {
            close = false;
            asking = true;
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if asking
            && let Some(discard) = crate::screens::shell::overlays::confirm::dialog(
                ctx,
                gelabber_i18n::chat::discard_title(),
                Some(gelabber_i18n::chat::discard_message()),
                gelabber_i18n::chat::discard_confirm(),
                false,
                false,
            )
        {
            asking = false;
            close = discard;
        }
        ctx.data_mut(|d| d.insert_temp(asking_id, asking));
        ModalOutput {
            inner: inner.expect("modal body ran"),
            close_requested: close,
        }
    }
}

/// A dialog was open in the last frame. Like a modal `<dialog>`, it covers
/// the page: a file dropped on the window is the dialog's, never the
/// chat's or the settings page's under it.
pub fn any_open(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.top_modal_layer().is_some())
}

/// The top-left of a centred box of `size` inside `screen`.
pub fn centered(screen: Rect, size: Vec2) -> Pos2 {
    screen.center() - size / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that scrolls is as wide as one that does not: its fields end
    /// where the footer's buttons do.
    #[test]
    fn a_body_that_scrolls_keeps_its_width() {
        let widths = [100.0, 2000.0].map(|height| {
            let mut harness = egui_kittest::Harness::builder()
                .with_size(Vec2::new(1280.0, 800.0))
                .with_context_setup(|ctx| {
                    crate::fonts::install(ctx);
                    crate::theme::set(ctx, Theme::dark());
                })
                .build_ui_state(
                    |ui, width: &mut f32| {
                        let modal = Modal::new("modal-width", "Titel");
                        let body = |ui: &mut Ui| {
                            let width = ui.available_width();
                            ui.allocate_space(Vec2::new(width, height));
                            width
                        };
                        *width = modal.show(ui.ctx(), body, None).inner;
                    },
                    0.0,
                );
            harness.run_steps(4);
            *harness.state()
        });
        assert!(widths[0] > 0.0);
        assert_eq!(widths[0], widths[1]);
    }
}
