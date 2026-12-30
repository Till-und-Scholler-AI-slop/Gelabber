//! A menu that opens under the button it belongs to.

use egui::{CursorIcon, Id, Response, Role, Sense, Ui, pos2, vec2};

use super::{Popover, announce, eased, focus_ring_inset, keyboard_focus};
use crate::icons::{self, Icon};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};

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
    toned_entry(ui, icon, label, false)
}

/// The line between two groups of entries.
pub fn divide(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 9.0), Sense::hover());
    super::hairline_h(ui.painter(), &theme, rect.x_range(), rect.center().y);
}

/// [`entry`], in red with `danger`.
pub fn toned_entry(ui: &mut Ui, icon: Option<Icon>, label: &str, danger: bool) -> Response {
    let entry = super::menu_item(ui, icon, label, danger);
    ui.ctx().accesskit_node_builder(entry.id, |node| {
        node.set_role(egui::accesskit::Role::MenuItem);
    });
    entry
}

const ARROW: f32 = 14.0;

fn small_label(ui: &Ui, label: &str) -> Block {
    let c = Theme::of(ui.ctx()).c;
    Block::single(ui, label, text::META.weight(500.0), c.muted)
}

/// How wide [`small_trigger`] draws `label`.
pub fn small_width(ui: &Ui, label: &str) -> f32 {
    small_label(ui, label).width() + 2.0 * space::S2 + 2.0 + ARROW
}

/// A quiet word with an arrow that opens a [`menu`]. `name` says what it is
/// for where the word alone does not.
pub fn small_trigger(ui: &mut Ui, id: Id, label: &str, name: Option<&str>) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = small_label(ui, label);
    let size = vec2(small_width(ui, label), control::XS);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    match name {
        Some(name) => announce(&response, Role::Button, &format!("{name}: {label}")),
        None => announce(&response, Role::Button, label),
    }
    let ink = eased(
        ui.ctx(),
        id.with("ink"),
        response.hovered(),
        c.muted,
        c.text,
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.xs), c.hover);
    }
    let mid = rect.center().y;
    let at = pos2(rect.left() + space::S2, mid - block.height() / 2.0);
    block.paint_tinted(ui.painter(), at, Some(ink));
    let arrow = pos2(rect.right() - space::S2 - ARROW + 2.0, mid - ARROW / 2.0);
    icons::paint(ui.painter(), Icon::Chevron, arrow, ARROW, ink);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring_inset(ui.painter(), rect, theme.radius.xs, &theme);
    }
    response
}

/// A choice in one word, which opens the others: `name` is what it is
/// about, for screen readers. The newly chosen one.
pub fn choice(ui: &mut Ui, id: Id, name: &str, options: &[&str], current: usize) -> Option<usize> {
    let trigger = small_trigger(ui, id, options[current], Some(name));
    menu(ui, &trigger, |ui| {
        let mut chosen = None;
        for (n, option) in options.iter().enumerate() {
            let on = n == current;
            let entry = super::menu_item(ui, None, option, false);
            if on {
                let color = Theme::of(ui.ctx()).c.text;
                let at = pos2(entry.rect.right() - 24.0, entry.rect.center().y - 8.0);
                icons::paint(ui.painter(), Icon::Check, at, icons::SM, color);
            }
            ui.ctx().accesskit_node_builder(entry.id, |node| {
                node.set_role(egui::accesskit::Role::MenuItemRadio);
                node.set_toggled(on.into());
            });
            if entry.clicked() {
                chosen = Some(n);
            }
        }
        chosen
    })
    .filter(|n| *n != current)
}
