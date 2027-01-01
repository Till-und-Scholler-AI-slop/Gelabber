//! The rows of the call's menus, and a menu's second level: "Qualität" and
//! "Moderieren" take the place of the menu they belong to, with the way
//! back on top, so that a menu fits every window.

use egui::{Id, Response, Role, Ui};

use crate::icons::Icon;
use crate::widgets::float::{self, Lead, Row};
use crate::widgets::{motion, popover};

/// The width of the call bar's menus.
pub const WIDTH: f32 = 280.0;

fn show(ui: &mut Ui, icon: Option<Icon>, row: Row<'_>, label: &str) -> Response {
    let row = row.lead(icon.map_or(Lead::Nothing, Lead::Icon));
    let response = row.show_as(ui, Id::unique(("gelabber-call-menu", label)));
    let fresh = Id::unique("gelabber-call-menu-fresh");
    if ui.data_mut(|d| d.remove_temp::<bool>(fresh)).is_some() {
        response.request_focus();
    }
    response
}

/// Something to do; true once pressed.
pub fn action(ui: &mut Ui, icon: Icon, label: &str, danger: bool) -> bool {
    show(ui, Some(icon), Row::new(label).danger(danger), label).clicked()
}

/// Something that is on or off; true once pressed.
pub fn switch(ui: &mut Ui, icon: Option<Icon>, label: &str, on: bool) -> bool {
    let row = Row::new(label).switch(on).role(Role::Switch);
    show(ui, icon, row, label).clicked()
}

/// The way to another level; true once pressed.
pub fn onwards(ui: &mut Ui, icon: Icon, label: &str) -> bool {
    show(ui, Some(icon), Row::new(label).submenu(false), label).clicked()
}

/// The way back, named after the level it leaves; true once pressed.
pub fn back(ui: &mut Ui, label: &str) -> bool {
    let pressed = show(ui, Some(Icon::Back), Row::new(label), label).clicked();
    float::rule(ui);
    pressed
}

/// Draws level `level` of the menu `id`. Another level takes the place of
/// the one before, and its first row takes the focus.
pub fn levels<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    level: usize,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let id = Id::unique(("gelabber-call-menu-level", id));
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let opening = popover::opening(ui.ctx());
    let before = ui.data_mut(|d| {
        let before = d.get_temp::<usize>(id);
        d.insert_temp(id, level);
        before
    });
    let fresh = Id::unique("gelabber-call-menu-fresh");
    if !opening && before.is_some_and(|before| before != level) {
        ui.data_mut(|d| d.insert_temp(fresh, true));
    }
    let out = motion::steps(ui, id, Some(level), content);
    ui.data_mut(|d| d.remove::<bool>(fresh));
    out
}
