//! A card whose parts are the controls that change them: a text turns into
//! its field where it stands, a picture says what a click on it does. The
//! server's card and the account's own are such cards.

use egui::{
    Align2, Color32, Frame, Id, Margin, Rect, Response, Sense, Stroke, StrokeKind, TextBuffer,
    TextEdit, Ui, UiBuilder, pos2, text::LayoutJob, vec2,
};

use super::controls;
use crate::icons::{self, Icon};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, space};
use crate::widgets::{eased, keyboard_focus};

/// Fields stand this far in, so that their text lines up with the card's.
pub(crate) const FIELD_INSET: f32 = 8.0;

/// How a text goes on where its line ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lines {
    /// It does not.
    One,
    /// One line of text, however it wraps: Enter leaves it.
    Wrapped,
    /// Enter starts a new one.
    Many,
}

/// "Banner hinzufügen" in the empty place, where the picture leaves room.
pub(crate) fn label_over(ui: &Ui, rect: Rect, said: &str, color: Color32) {
    let block = Block::single(ui, said, text::UI.weight(600.0), color);
    let row = 16.0 + space::S2 + block.width();
    let min = pos2(rect.center().x - row / 2.0, rect.center().y);
    icons::paint(ui.painter(), Icon::Image, min - vec2(0.0, 8.0), 16.0, color);
    block.paint(
        ui.painter(),
        pos2(min.x + 16.0 + space::S2, min.y - block.height() / 2.0),
    );
}

/// The dark veil with `icon` over a picture that a click would change.
pub(crate) fn cover(
    ui: &Ui,
    rect: Rect,
    round: egui::CornerRadius,
    id: egui::Id,
    active: bool,
    icon: Icon,
) {
    let t = crate::widgets::motion::toggled(ui.ctx(), id.with("cover"), active);
    if t > 0.0 {
        let veil = Color32::from_black_alpha((110.0 * t) as u8);
        ui.painter().rect_filled(rect, round, veil);
        let color = Color32::from_white_alpha((255.0 * t) as u8);
        icons::paint_centered(ui.painter(), icon, rect, 22.0, color);
    }
}

/// The round button in the banner's corner, whose top right is `at`.
pub(crate) fn remove_button(ui: &mut Ui, at: egui::Pos2, label: &str) -> bool {
    let size = egui::Vec2::splat(crate::theme::control::XS);
    let rect = Align2::RIGHT_TOP.anchor_size(at, size);
    let response = ui.interact(
        rect,
        egui::Id::unique(("gelabber-picture-remove", label)),
        Sense::click(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let idle = Color32::from_black_alpha(140);
    let hover = Color32::from_black_alpha(200);
    let over = response.hovered();
    let fill = eased(ui.ctx(), response.id.with("hover"), over, idle, hover);
    let radius = size.x / 2.0;
    ui.painter().rect_filled(rect, corner(radius), fill);
    icons::paint_centered(ui.painter(), Icon::Trash, rect, 16.0, Color32::WHITE);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), rect, radius, &theme);
    }
    if over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(label).clicked()
}

/// A text of the card that turns into its field where it stands.
pub(crate) struct InPlace<'a> {
    pub id: Id,
    pub label: &'a str,
    pub placeholder: &'a str,
    pub style: TextStyle,
    pub color: Color32,
    pub limit: Option<usize>,
    pub lines: Lines,
}

impl InPlace<'_> {
    pub fn show(self, ui: &mut Ui, value: &mut String, error: Option<&str>) -> Response {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        let id = self.id;
        let (style, color) = (self.style, self.color);
        let lines = self.lines;
        let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, wrap: f32| {
            let mut job = LayoutJob::single_section(buf.as_str().to_owned(), style.format(color));
            job.wrap.max_width = match lines {
                Lines::One => f32::INFINITY,
                Lines::Wrapped | Lines::Many => wrap,
            };
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let row = ui.cursor().min;
        let width = ui.available_width();
        let outer = Rect::from_min_size(
            pos2(row.x - FIELD_INSET, row.y),
            vec2(width + 2.0 * FIELD_INSET, f32::INFINITY),
        );
        let frame = ui.painter().add(egui::Shape::Noop);
        let edit = match lines {
            Lines::One => TextEdit::singleline(value).clip_text(true),
            Lines::Wrapped => TextEdit::multiline(value).desired_rows(1).return_key(None),
            Lines::Many => TextEdit::multiline(value).desired_rows(1),
        };
        let mut edit = edit
            .id(id)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(FIELD_INSET as i8, 4)))
            .desired_width(outer.width())
            .hint_text(LayoutJob::single_section(
                self.placeholder.to_owned(),
                style.format(c.subtle),
            ))
            .layouter(&mut layouter);
        if let Some(limit) = self.limit {
            edit = edit.char_limit(limit);
        }
        // In place: it reaches over the column's edges, which stay.
        let response = controls::place(ui, UiBuilder::new().max_rect(outer), |ui| {
            // As high as its text: a control's least height would leave room
            // under a small one.
            ui.spacing_mut().interact_size.y = 0.0;
            ui.add(edit)
        })
        .accessible_name(self.label);
        let rect = Rect::from_min_max(outer.min, pos2(outer.right(), response.rect.bottom()));
        let focused = response.has_focus();
        let fill = eased(
            ui.ctx(),
            id.with("hover"),
            response.hovered() || focused,
            Color32::TRANSPARENT,
            c.hover,
        );
        let outline = eased(
            ui.ctx(),
            id.with("outline"),
            response.hovered(),
            Color32::TRANSPARENT,
            c.border_strong,
        );
        let border = if error.is_some() {
            c.danger
        } else if focused {
            theme.field.border_focus
        } else {
            outline
        };
        ui.painter().set(
            frame,
            egui::epaint::RectShape::new(
                crate::widgets::snap(ui.ctx(), rect),
                corner(theme.field.radius),
                fill,
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            ),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(row, pos2(row.x + width, rect.bottom())));
        if let Some(error) = error {
            ui.ctx()
                .accesskit_node_builder(id, |node| node.set_description(error));
            controls::paragraph(ui, error, text::META, c.danger, width);
        }
        response
    }
}
