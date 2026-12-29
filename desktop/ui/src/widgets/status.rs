//! `FormError` (`.ui-form-error`) and `InlineStatus` (`.ui-inline-status`).

use egui::{Color32, Rect, Response, Sense, Ui, Vec2, Widget, pos2};

use super::{Button, ButtonVariant};
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, over, space};

/// The form-level error box: a 3px danger bar on the left, danger-bg 18%.
#[must_use]
pub struct FormError<'a> {
    message: &'a str,
    /// The surface it sits on, for the 18% tint (panel in auth cards,
    /// elevated in modals, bg on pages).
    on: Option<Color32>,
    /// A server fault's reference, which the message names: a button under
    /// it copies the reference (GEL-216).
    reference: Option<&'a str>,
}

/// How long the copy button says "Kopiert" (`useCopied`).
const COPIED_FOR: f64 = 2.0;

impl<'a> FormError<'a> {
    pub fn new(message: &'a str) -> Self {
        Self {
            message,
            on: None,
            reference: None,
        }
    }

    pub fn reference(mut self, reference: Option<&'a str>) -> Self {
        self.reference = reference;
        self
    }

    pub fn on(mut self, surface: Color32) -> Self {
        self.on = Some(surface);
        self
    }
}

impl Widget for FormError<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let width = ui.available_width();
        // padding 10px 12px, plus the 3px left border.
        let block = Block::wrapped(ui, self.message, text::BODY, c.danger, width - 3.0 - 24.0);
        let text_h = super::field::layout_unit(block.height());
        // `.ui-form-error__copy`: a small ghost button 8px under the text.
        let copy_h = if self.reference.is_some() {
            space::S2 + control::SM
        } else {
            0.0
        };
        let height = 20.0 + text_h + copy_h;
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        // role="alert": screen readers (and tests) read the message.
        super::announce(&response, egui::Role::Alert, self.message);
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let surface = self.on.unwrap_or(c.panel);
            let box_rect = super::snap(ui.ctx(), rect);
            painter.rect_filled(
                box_rect,
                corner(theme.radius.sm),
                over(surface, c.danger_bg, 0.18),
            );
            // The left border of a rounded box: its corners follow the radius.
            painter
                .with_clip_rect(Rect::from_min_max(
                    box_rect.min,
                    pos2(box_rect.left() + 3.0, box_rect.bottom()),
                ))
                .rect_filled(box_rect, corner(theme.radius.sm), c.danger);
            block.paint(painter, pos2(rect.left() + 15.0, rect.top() + 10.0));
        }
        if let Some(reference) = self.reference {
            copy_button_at(
                ui,
                gelabber_i18n::auth::error_copy_reference(),
                reference,
                ButtonVariant::Ghost,
                Some(pos2(
                    rect.left() + 15.0,
                    rect.top() + 10.0 + text_h + space::S2,
                )),
            );
        }
        response
    }
}

/// `<CopyButton size="sm">`: `label`, for a moment "Kopiert" once `text` is
/// on the clipboard; both take the same room. True when it just got there.
pub fn copy_button(ui: &mut Ui, label: &str, text: &str, variant: ButtonVariant) -> bool {
    copy_button_at(ui, label, text, variant, None)
}

fn copy_button_at(
    ui: &mut Ui,
    label: &str,
    text: &str,
    variant: ButtonVariant,
    at: Option<egui::Pos2>,
) -> bool {
    let id = egui::Id::unique(("gelabber-copied", text));
    let now = ui.input(|i| i.time);
    let until = ui.ctx().data(|d| d.get_temp::<f64>(id)).unwrap_or(0.0);
    let copied = now < until;
    let (shown, icon) = if copied {
        (gelabber_i18n::common::copied(), Icon::Check)
    } else {
        (label, Icon::Copy)
    };
    let button = |label| {
        let button = Button::new(label).variant(variant).icon(icon);
        if super::modal::in_footer(ui) {
            button
        } else {
            button.small()
        }
    };
    let w = button(label)
        .natural_width(ui)
        .max(button(gelabber_i18n::common::copied()).natural_width(ui));
    let button = button(shown).width(w);
    let response = match at {
        Some(at) => ui.put(Rect::from_min_size(at, Vec2::new(w, control::SM)), button),
        None => ui.add(button),
    };
    if response.clicked() && crate::screens::chat::clipboard::copy(ui.ctx(), text) {
        ui.ctx().data_mut(|d| d.insert_temp(id, now + COPIED_FOR));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(COPIED_FOR));
        return true;
    }
    if copied {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Success,
    Error,
}

/// A short status line after an action ("Neuer Link gesendet.").
#[must_use]
pub struct InlineStatus<'a> {
    message: Option<&'a str>,
    tone: StatusTone,
}

impl<'a> InlineStatus<'a> {
    pub fn new(message: Option<&'a str>, tone: StatusTone) -> Self {
        Self { message, tone }
    }
}

impl Widget for InlineStatus<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let Some(message) = self.message.filter(|m| !m.is_empty()) else {
            return ui
                .allocate_exact_size(Vec2::new(ui.available_width(), 0.0), Sense::hover())
                .1;
        };
        let (color, icon) = match self.tone {
            StatusTone::Neutral => (c.muted, None),
            StatusTone::Success => (c.online_text, Some(Icon::Check)),
            StatusTone::Error => (c.danger, Some(Icon::Warning)),
        };
        let icon_w = if icon.is_some() { 14.0 + 6.0 } else { 0.0 };
        let block = Block::wrapped(
            ui,
            message,
            text::META,
            color,
            ui.available_width() - icon_w,
        );
        let height = block.height().max(20.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        super::announce(&response, egui::Role::Status, message);
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            if let Some(icon) = icon {
                icons::paint(
                    painter,
                    icon,
                    pos2(rect.left(), rect.center().y - 7.0),
                    14.0,
                    color,
                );
            }
            block.paint(
                painter,
                pos2(rect.left() + icon_w, rect.center().y - block.height() / 2.0),
            );
        }
        response
    }
}

/// `LoadError` (`.ui-load-error`): the message and "Erneut versuchen"
/// under it, in the danger box. True when the button was pressed.
pub fn load_error(ui: &mut Ui, message: &str, pending: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    // padding 10px 12px after the 3px bar; the button 12px under the text.
    let block = Block::wrapped(ui, message, text::BODY, c.text, width - 3.0 - 24.0);
    let text_h = super::field::layout_unit(block.height());
    let height = 10.0 + text_h + 12.0 + 32.0 + 10.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    super::announce(&response, egui::Role::Alert, message);
    let painter = ui.painter().clone();
    let box_rect = super::snap(ui.ctx(), rect);
    painter.rect_filled(
        box_rect,
        corner(theme.radius.sm),
        over(c.bg, c.danger_bg, 0.18),
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            box_rect.min,
            pos2(box_rect.left() + 3.0, box_rect.bottom()),
        ))
        .rect_filled(box_rect, corner(theme.radius.sm), c.danger);
    block.paint(&painter, pos2(rect.left() + 15.0, rect.top() + 10.0));
    let button = super::Button::new(gelabber_i18n::common::try_again())
        .small()
        .pending(pending.then_some(gelabber_i18n::common::loading()));
    let at = pos2(rect.left() + 15.0, rect.top() + 10.0 + text_h + 12.0);
    let clicked = ui
        .put(
            Rect::from_min_size(
                at,
                Vec2::new(button_width(ui, gelabber_i18n::common::try_again()), 32.0),
            ),
            button,
        )
        .clicked();
    clicked && !pending
}

/// A small button's width for `label` (padding 12px, a 1px border).
fn button_width(ui: &Ui, label: &str) -> f32 {
    Block::single(ui, label, text::UI, Color32::WHITE).width() + 26.0
}

#[cfg(test)]
mod tests {
    use egui_kittest::kittest::Queryable as _;

    use super::*;

    thread_local! {
        static COPIED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// FormError.browser.test.tsx (GEL-216): a server fault's reference
    /// can be copied from the form line; the alert reads only the message;
    /// without a reference there is no button.
    #[test]
    fn a_form_line_copies_its_reference() {
        let message = "Auf dem Server ist etwas schiefgelaufen. Referenz: 9f2c41d07ab3e815";
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(480.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::screens::chat::clipboard::set_copier(ui.ctx(), |_, text| {
                    COPIED.with(|c| c.borrow_mut().push(text.to_owned()));
                    true
                });
                ui.add(FormError::new(message).reference(Some("9f2c41d07ab3e815")));
                ui.add(FormError::new("Name: zu lang.").reference(None));
            });
        harness.run_steps(2);
        assert_eq!(harness.query_all_by_label("Referenz kopieren").count(), 1);
        assert!(harness.query_by_label(message).is_some());
        assert!(harness.query_by_label("Name: zu lang.").is_some());
        harness.get_by_label("Referenz kopieren").click();
        harness.run_steps(2);
        assert_eq!(COPIED.with(|c| c.borrow().clone()), ["9f2c41d07ab3e815"]);
        assert!(harness.query_by_label("Kopiert").is_some());
    }
}
