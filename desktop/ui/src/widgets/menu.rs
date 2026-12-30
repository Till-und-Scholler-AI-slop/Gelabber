//! A menu that opens under the button it belongs to.

use egui::{Response, Ui};

use super::Popover;
use crate::icons::Icon;

/// Opens and closes the menu of `trigger` with its clicks and draws it.
/// `entries` returns what was picked, which closes the menu; the focus
/// then goes back to the button.
pub fn menu<R>(
    ui: &Ui,
    trigger: &Response,
    entries: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let id = trigger.id.with("menu");
    let was_open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let open = was_open != trigger.clicked();
    ui.ctx()
        .accesskit_node_builder(trigger.id, |node| node.set_expanded(open));
    let mut picked = None;
    let mut stays = open;
    if open {
        let answer = Popover::new(id, trigger.rect).show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            entries(ui)
        });
        stays = matches!(answer, Some(None));
        picked = answer.flatten();
    }
    if was_open && !stays {
        ui.memory_mut(|m| m.request_focus(trigger.id));
    }
    if was_open != stays {
        ui.data_mut(|d| d.insert_temp(id, stays));
        ui.ctx().request_repaint();
    }
    picked
}

/// An entry of a [`menu`].
pub fn entry(ui: &mut Ui, icon: Option<Icon>, label: &str) -> Response {
    let entry = super::menu_item(ui, icon, label, false);
    ui.ctx().accesskit_node_builder(entry.id, |node| {
        node.set_role(egui::accesskit::Role::MenuItem);
    });
    entry
}
