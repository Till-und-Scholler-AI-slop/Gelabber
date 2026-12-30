//! What is longer than its place scrolls, and says so: its edge runs out
//! softly over 16 points while more follows, and a thin bar shows while the
//! pointer is over it.
//!
//! egui draws both for every `ScrollArea` (style.rs `scrollbars`), in the
//! colour of the surface it lies on. The page and the sidebars say theirs;
//! content on a surface of its own (a card, a menu) goes through [`soft`],
//! or through [`on_surface`] when it holds several areas.

use egui::scroll_area::ScrollAreaOutput;
use egui::{Color32, Frame, Id, ScrollArea, Ui, UiBuilder, UiKind, UiStackInfo};

use crate::gradient::Fill;

/// A `Ui` in the same place, on a surface in `color`. On a gradient no one
/// colour is right: pass `Color32::TRANSPARENT` and its edges stay hard.
pub fn surface_ui(ui: &mut Ui, color: Color32) -> Ui {
    let frame = Frame::NONE.fill(color);
    ui.new_child(
        UiBuilder::new()
            .max_rect(ui.available_rect_before_wrap())
            .ui_stack_info(UiStackInfo::new(UiKind::Frame).with_frame(frame)),
    )
}

/// The one colour of `fill`, else none.
pub fn surface_of(fill: Fill) -> Color32 {
    fill.flat().unwrap_or(Color32::TRANSPARENT)
}

/// Draws `content` on a surface in `color`.
pub fn on_surface<R>(ui: &mut Ui, color: Color32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let mut on = surface_ui(ui, color);
    let out = content(&mut on);
    ui.advance_cursor_after_rect(on.min_rect());
    out
}

/// Shows `area` on a surface in `color`. The content gets the whole width;
/// the bar floats in the `margin` right of it, which the surface keeps free.
pub fn soft<R>(
    ui: &mut Ui,
    area: ScrollArea,
    color: Color32,
    margin: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    let page = ui.spacing().scroll;
    on_surface(ui, color, |ui| {
        let scroll = &mut ui.spacing_mut().scroll;
        scroll.floating_allocated_width = 0.0;
        scroll.bar_outer_margin = page.bar_outer_margin - margin;
        area.show(ui, |ui| {
            ui.spacing_mut().scroll = page;
            // Not what is left of the area so far: a list that scrolls in
            // itself takes its own most, and nothing is laid out short.
            ui.set_max_height(f32::INFINITY);
            let out = content(ui);
            follow_focus(ui);
            out
        })
    })
}

/// The content scrolls to the widget `id` itself as it gives it the focus:
/// [`soft`] leaves that to it.
pub fn placed(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("scroll-placed"), Some(id)));
}

/// The keyboard moved the focus: what has it now scrolls into view. What
/// takes it as the area opens does not: the area finds its height first.
fn follow_focus(ui: &Ui) {
    let id = ui.scope_id().with("followed-focus");
    let focused = ui.memory(|m| m.focused());
    let last = ui.data(|d| d.get_temp::<Option<Id>>(id));
    if last == Some(focused) {
        return;
    }
    ui.data_mut(|d| d.insert_temp(id, focused));
    let placed: Option<Option<Id>> = ui.data_mut(|d| d.remove_temp(Id::unique("scroll-placed")));
    if focused.is_some() && placed == Some(focused) {
        return;
    }
    // Asking for the response of what has the focus takes the focus away in
    // the frame of a click elsewhere: a field that takes it as it opens.
    if last.is_none() || ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        return;
    }
    // A row of a menu is as wide as the menu, its content only as the words.
    let mut content = ui.min_rect();
    content.max.x = content.max.x.max(ui.clip_rect().right());
    if let Some(response) = focused.and_then(|id| ui.ctx().read_response(id))
        && response.layer_id == ui.layer_id()
        && content.contains_rect(response.rect)
    {
        ui.scroll_to_rect(response.rect.expand(8.0), None);
    }
}
