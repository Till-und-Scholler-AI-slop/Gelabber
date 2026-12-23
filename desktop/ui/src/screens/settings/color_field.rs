//! A colour, picked or typed as `#rrggbb` (theme/ColorField.tsx): in the
//! theme editor and for a server's accent colour.

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::themes as texts;

use super::themes::{editor_field, hex_of, parse_hex};
use crate::theme::{Theme, corner};

pub const HEIGHT: f32 = 40.0;

/// What a field holds while it is used.
#[derive(Default)]
pub struct ColorEdit {
    /// The text as typed, until the field is left.
    typed: Option<String>,
    /// The picker is open.
    open: bool,
}

/// Draws the field named `label` at the cursor, as wide as `ui`; whether
/// `value` changed. What is typed counts once it is a colour. The caller
/// draws the label.
pub fn show(ui: &mut Ui, id: &str, label: &str, value: &mut String, edit: &mut ColorEdit) -> bool {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let before = value.clone();
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HEIGHT));
    // `.ui-color` (#561): a field box the swatch fills, 3px in.
    let swatch = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(36.0, 36.0));
    let resp = ui.interact(
        swatch,
        Id::unique(("gelabber-color-swatch", id)),
        Sense::click(),
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, texts::color_pick_label(label))
    });
    let keyboard = resp.has_focus() && crate::widgets::keyboard_focus(&ctx);
    crate::widgets::field_box(ui.painter(), swatch, &theme, keyboard, false);
    let current = parse_hex(value).unwrap_or(Color32::BLACK);
    ui.painter().rect_filled(
        swatch.shrink(4.0),
        corner((theme.field.radius - 3.0).max(0.0)),
        current,
    );
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        edit.open = !edit.open;
    }
    let field = Rect::from_min_max(
        pos2(swatch.right() + 5.0, swatch.top() - 2.0),
        pos2(rect.right(), swatch.bottom() + 2.0),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(field));
    let mut text = edit.typed.clone().unwrap_or_else(|| value.clone());
    let r = editor_field(&mut child, &format!("{id}-hex"), &mut text, true, 7);
    ctx.accesskit_node_builder(r.id, |node| node.set_label(texts::color_hex_label(label)));
    if r.changed() {
        if parse_hex(&text).is_some() {
            *value = text.to_lowercase();
        }
        edit.typed = Some(text);
    }
    if r.lost_focus() {
        edit.typed = None;
    }
    if edit.open {
        let mut color = current;
        let shown = crate::widgets::Popover::new(("color-picker", id), swatch).show(&ctx, |ui| {
            egui::widgets::color_picker::color_picker_color32(
                ui,
                &mut color,
                egui::widgets::color_picker::Alpha::Opaque,
            )
        });
        match shown {
            Some(true) => {
                *value = hex_of(color);
                edit.typed = None;
            }
            Some(false) => {}
            None => edit.open = false,
        }
    }
    ui.advance_cursor_after_rect(rect);
    *value != before
}
