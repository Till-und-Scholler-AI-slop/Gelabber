//! A colour, picked or typed as `#rrggbb` (theme/ColorField.tsx): in the
//! theme editor and for a server's accent colour.

use egui::ecolor::Hsva;
use egui::{Color32, Id, Key, Mesh, Rect, Sense, Shape, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_i18n::themes as texts;

use super::themes::{editor_field, hex_of, parse_hex};
use crate::theme::{Theme, corner, space};
use crate::widgets::TextField;

pub const HEIGHT: f32 = 40.0;

/// What a field holds while it is used.
#[derive(Default)]
pub struct ColorEdit {
    /// The text as typed, until the field is left.
    typed: Option<String>,
    /// The picker is open.
    open: bool,
    picked: Picked,
}

/// The colour a [`picker`] stands on: grey and black keep the hue and the
/// saturation they were reached with.
#[derive(Clone, Copy, Default)]
pub struct Picked(Option<Hsva>);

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
        let popover = crate::widgets::Popover::new(("color-picker", id), swatch);
        let shown = popover.show(&ctx, |ui| picker(ui, &mut color, &mut edit.picked));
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

/// What a popover that picks a colour holds while it is open.
#[derive(Default)]
pub struct Panel {
    picked: Picked,
    /// The text of the hex field while it is typed in.
    typed: Option<String>,
}

impl Panel {
    /// The picker for the colour `label` and its hex field under it; `now`
    /// ("" for none) follows both, and starts at `unset`.
    pub fn show(&mut self, ui: &mut Ui, label: &str, now: &mut String, unset: Color32) {
        let mut color = parse_hex(now).unwrap_or(unset);
        if picker(ui, &mut color, &mut self.picked) {
            *now = hex_of(color);
            self.typed = None;
        }
        ui.add_space(space::S3);
        let mut text = self.typed.clone().unwrap_or_else(|| hex_of(color));
        let invalid = parse_hex(&text).is_none();
        let field = TextField::new(("color-panel", label), &mut text)
            .name(&texts::color_hex_label(label))
            .invalid(invalid)
            .char_limit(7)
            .show(ui);
        if field.response.changed() {
            if parse_hex(&text).is_some() {
                *now = text.to_lowercase();
            }
            self.typed = Some(text);
        }
        if field.response.lost_focus() {
            self.typed = None;
        }
    }
}

const AREA: egui::Vec2 = vec2(224.0, 144.0);
const HUE_HEIGHT: f32 = 16.0;
const KNOB: f32 = 7.0;
/// How far an arrow key moves a knob.
const STEP: f32 = 0.02;

/// A colour picked by eye: how strong and how light it is on an area, its
/// hue on a strip under it. True when `color` changed.
pub fn picker(ui: &mut Ui, color: &mut Color32, picked: &mut Picked) -> bool {
    let mut at = picked
        .0
        .filter(|hsva| Color32::from(*hsva) == *color)
        .unwrap_or_else(|| (*color).into());
    let before = at;

    let (area, response) = ui.allocate_exact_size(AREA, Sense::click_and_drag());
    let hue = Color32::from(Hsva::new(at.h, 1.0, 1.0, 1.0));
    gradient(
        ui,
        area,
        [Color32::WHITE, hue, Color32::BLACK, Color32::BLACK],
    );
    if let Some(p) = response.interact_pointer_pos() {
        at.s = ((p.x - area.left()) / area.width()).clamp(0.0, 1.0);
        at.v = 1.0 - ((p.y - area.top()) / area.height()).clamp(0.0, 1.0);
    }
    if let Some(step) = arrows(ui, &response) {
        at.s = (at.s + step.x).clamp(0.0, 1.0);
        at.v = (at.v - step.y).clamp(0.0, 1.0);
    }
    let shade = f64::from(at.v);
    response.widget_info(|| egui::WidgetInfo::slider(true, shade, texts::color_shade()));
    let knob = pos2(
        area.left() + at.s * area.width(),
        area.top() + (1.0 - at.v) * area.height(),
    );
    draw_knob(ui, knob, at.into(), &response);

    ui.add_space(space::S3);
    let (strip, response) =
        ui.allocate_exact_size(vec2(AREA.x, HUE_HEIGHT), Sense::click_and_drag());
    let mut mesh = Mesh::default();
    const PARTS: u32 = 12;
    for i in 0..=PARTS {
        let t = i as f32 / PARTS as f32;
        let x = strip.left() + t * strip.width();
        let color = Hsva::new(t, 1.0, 1.0, 1.0).into();
        mesh.colored_vertex(pos2(x, strip.top()), color);
        mesh.colored_vertex(pos2(x, strip.bottom()), color);
        if i < PARTS {
            mesh.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
            mesh.add_triangle(2 * i + 1, 2 * i + 2, 2 * i + 3);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    if let Some(p) = response.interact_pointer_pos() {
        at.h = ((p.x - strip.left()) / strip.width()).clamp(0.0, 1.0);
    }
    if let Some(step) = arrows(ui, &response) {
        at.h = (at.h + step.x).clamp(0.0, 1.0);
    }
    let degrees = f64::from(at.h * 360.0).round();
    response.widget_info(|| egui::WidgetInfo::slider(true, degrees, texts::color_hue()));
    let knob = pos2(strip.left() + at.h * strip.width(), strip.center().y);
    let hue = Hsva::new(at.h, 1.0, 1.0, 1.0).into();
    draw_knob(ui, knob, hue, &response);

    picked.0 = Some(at);
    if at == before {
        return false;
    }
    let next = Color32::from(at);
    let changed = next != *color;
    *color = next;
    changed
}

/// The way the arrow keys pressed on the focused knob move it; they do not
/// move the focus.
fn arrows(ui: &Ui, response: &egui::Response) -> Option<egui::Vec2> {
    if !response.has_focus() {
        return None;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
    let step = ui.input(|i| {
        let way = |back, on| STEP * (f32::from(i.key_pressed(on)) - f32::from(i.key_pressed(back)));
        vec2(
            way(Key::ArrowLeft, Key::ArrowRight),
            way(Key::ArrowUp, Key::ArrowDown),
        )
    });
    (step != egui::Vec2::ZERO).then_some(step)
}

/// `corners` (top left, top right, bottom left, bottom right) run into each
/// other over `rect`. In a grid: the middle of two triangles would show
/// their edge.
fn gradient(ui: &Ui, rect: Rect, corners: [Color32; 4]) {
    const N: u32 = 16;
    let mut mesh = Mesh::default();
    for row in 0..=N {
        for col in 0..=N {
            let (x, y) = (col as f32 / N as f32, row as f32 / N as f32);
            let top = crate::widgets::lerp(corners[0], corners[1], x);
            let bottom = crate::widgets::lerp(corners[2], corners[3], x);
            mesh.colored_vertex(
                rect.lerp_inside(vec2(x, y)),
                crate::widgets::lerp(top, bottom, y),
            );
            if row < N && col < N {
                let i = row * (N + 1) + col;
                mesh.add_triangle(i, i + 1, i + N + 1);
                mesh.add_triangle(i + 1, i + N + 1, i + N + 2);
            }
        }
    }
    ui.painter().add(Shape::mesh(mesh));
}

fn draw_knob(ui: &Ui, at: egui::Pos2, fill: Color32, response: &egui::Response) {
    let painter = ui.painter();
    let radius = if response.dragged() { KNOB + 1.0 } else { KNOB };
    painter.circle(at, radius, fill, Stroke::new(2.0, Color32::WHITE));
    painter.circle_stroke(
        at,
        radius + 1.5,
        Stroke::new(1.0, Color32::from_black_alpha(120)),
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        painter.circle_stroke(at, radius + 4.0, Stroke::new(2.0, theme.c.text));
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The knobs move with the arrow keys, and a colour gone grey on the
    /// way finds its hue again.
    #[test]
    fn the_picker_is_used_with_the_keyboard() {
        use egui_kittest::kittest::Queryable;
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(300.0, 300.0))
            .with_context_setup(|ctx| crate::theme::set(ctx, Theme::dark()))
            .build_ui_state(
                |ui, (color, picked): &mut (Color32, Picked)| {
                    picker(ui, color, picked);
                },
                (Color32::from_rgb(200, 40, 40), Picked::default()),
            );
        let first = h.state().0;
        let press = |h: &mut egui_kittest::Harness<'_, (Color32, Picked)>, key, times| {
            for _ in 0..times {
                h.key_press(key);
                h.run_steps(1);
            }
        };
        h.get_by_label(texts::color_hue()).focus();
        h.run_steps(2);
        press(&mut h, Key::ArrowRight, 10);
        let green = h.state().0;
        assert!(green.g() > green.r(), "{first:?} became {green:?}");
        h.get_by_label(texts::color_shade()).focus();
        h.run_steps(2);
        press(&mut h, Key::ArrowDown, 60);
        assert_eq!(h.state().0, Color32::BLACK);
        press(&mut h, Key::ArrowUp, 60);
        let back = h.state().0;
        assert!(back.g() > back.r() && back.g() == 255, "{back:?}");
    }
}
