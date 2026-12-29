//! Links: the text's own colour, weight 500, and a 1px underline
//! 2px under the baseline (`text-underline-offset: 2px`).

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Ui, Vec2, Widget};

use super::{focus_ring, keyboard_focus};
use crate::text::{self, Block, TextStyle};
use crate::theme::Theme;

/// A text link. Inside running text, lay the sentence out with
/// [`text::Rich`] and call [`underline`] and [`Link::interact`] on the
/// link's rects, or [`Link::in_text`] for all of it.
#[must_use]
pub struct Link<'a> {
    label: &'a str,
    style: TextStyle,
    color: Option<Color32>,
    external: bool,
}

impl<'a> Link<'a> {
    /// `.auth-link` at body size.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            style: text::BODY.weight(500.0),
            color: None,
            external: false,
        }
    }

    /// A link that opens the browser: the mark after the label.
    pub fn external(mut self) -> Self {
        self.external = true;
        self
    }

    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    /// Hover, cursor and focus ring for a link drawn as part of a paragraph.
    pub fn interact(ui: &mut Ui, rect: Rect, id: egui::Id, label: &str) -> Response {
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, label));
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.has_focus() && keyboard_focus(ui.ctx()) {
            let theme = Theme::of(ui.ctx());
            focus_ring(ui.painter(), rect, 0.0, &theme);
        }
        response
    }

    /// Section `index` of a paragraph painted at `top_left`, as a link: the
    /// underline and the click on each row it runs over, one response and
    /// one accessible node.
    pub fn in_text(
        ui: &mut Ui,
        block: &Block,
        top_left: Pos2,
        index: usize,
        style: TextStyle,
        id: egui::Id,
        label: &str,
    ) -> Option<Response> {
        let color = Theme::of(ui.ctx()).c.text;
        let mut link: Option<Response> = None;
        for (n, rect) in block.section_rects(top_left, index).into_iter().enumerate() {
            underline(
                ui.painter(),
                style,
                rect.top(),
                rect.left(),
                rect.right(),
                color,
            );
            link = Some(match link {
                None => Self::interact(ui, rect, id, label),
                Some(first) => {
                    let row = ui.interact(rect, id.with(n), Sense::CLICK);
                    if row.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    first | row
                }
            });
        }
        link
    }
}

/// The underline of a link run whose line box starts at `line_top`.
pub fn underline(
    painter: &Painter,
    style: TextStyle,
    line_top: f32,
    left: f32,
    right: f32,
    color: Color32,
) {
    let ppp = painter.ctx().pixels_per_point();
    let baseline = ((line_top + style.baseline()) * ppp).round() / ppp;
    let y = baseline + 2.0;
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(left, y), Pos2::new(right, y + 1.0 / ppp)),
        0.0,
        color,
    );
}

impl Widget for Link<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let color = self.color.unwrap_or(theme.c.text);
        let block = Block::single(ui, self.label, self.style, color);
        let mark_w = if self.external {
            super::external::ROOM
        } else {
            0.0
        };
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(block.width() + mark_w, block.height()),
            Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, self.label));
        if self.external {
            super::external::describe(&response);
        }
        if ui.is_rect_visible(rect) {
            block.paint(ui.painter(), rect.min);
            let text_right = rect.left() + block.width();
            underline(
                ui.painter(),
                self.style,
                rect.top(),
                rect.left(),
                text_right,
                color,
            );
            if self.external {
                let mid_y = rect.center().y;
                super::external::paint(ui.painter(), rect.right(), mid_y, theme.c.muted);
            }
            if response.has_focus() && keyboard_focus(ui.ctx()) {
                focus_ring(ui.painter(), rect, 0.0, &theme);
            }
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }
}
