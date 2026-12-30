//! The menu of a text field the chat writes in (GEL-342), as a browser has
//! one: a right click, Umschalt+F10 or the context-menu key opens
//! "Ausschneiden", "Kopieren", "Einfügen" and "Alles auswählen". Cut, copy
//! and paste go the way of their keys: eframe answers the command with the
//! event that Strg+X, Strg+C or Strg+V sends.

use egui::text::CCursorRange;
use egui::{Pos2, Rect, Sense, Ui, ViewportCommand};
use gelabber_i18n::common;

use super::draft_field::Shown;
use crate::screens::shell::row_menu;
use crate::shortcuts::System;
use crate::widgets::Popover;
use crate::widgets::float::Row;

/// What the menu keeps of a field between the frames.
#[derive(Clone, Copy, Default)]
struct Field {
    /// The field's selection. egui drops it on a press of any button and
    /// while the field lacks the focus, which the open menu has.
    selection: Option<CCursorRange>,
    /// Where the menu is open, and the frame it was drawn in last: one left
    /// open with its page does not come back with it.
    open: Option<(Pos2, u64)>,
}

#[derive(Clone, Copy)]
enum Entry {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

const ENTRIES: [Entry; 4] = [Entry::Cut, Entry::Copy, Entry::Paste, Entry::SelectAll];

impl Entry {
    fn label(self) -> &'static str {
        match self {
            Self::Cut => common::cut(),
            Self::Copy => common::copy(),
            Self::Paste => common::paste(),
            Self::SelectAll => common::select_all(),
        }
    }

    /// Its keys, as the menu shows them: "Strg+X".
    fn keys(self) -> String {
        let key = match self {
            Self::Cut => "X",
            Self::Copy => "C",
            Self::Paste => "V",
            Self::SelectAll => "A",
        };
        let system = System::current();
        system.written(system.mods(egui::Modifiers::COMMAND), key)
    }
}

/// Runs the menu of the `shown` field. Call it right after the
/// field, in every frame.
pub(super) fn show(ui: &Ui, shown: &Shown) {
    let ctx = ui.ctx();
    let output = &shown.output;
    let response = &output.response;
    let field_id = response.id;
    let data_id = field_id.with("field-menu");
    let frame = ctx.cumulative_frame_nr();
    let mut field: Field = ctx.data(|d| d.get_temp(data_id)).unwrap_or_default();
    field.open = field.open.filter(|(_, drawn)| drawn + 1 >= frame);

    let select = |range: Option<CCursorRange>| {
        let mut state = output.state.clone();
        state.cursor.set_char_range(range);
        state.store(ctx, field_id);
    };
    let pressed = response.contains_pointer() && ui.input(|i| i.pointer.secondary_pressed());
    let now = output.state.cursor.char_range();
    if pressed {
        // A press inside the selection keeps it, one beside it moves the
        // caret there.
        let inside =
            |kept: &CCursorRange| !kept.is_empty() && now.is_some_and(|caret| kept.contains(caret));
        match field.selection.filter(inside) {
            Some(kept) => select(Some(kept)),
            None => field.selection = now,
        }
    } else if field.open.is_none() {
        field.selection = now;
    }

    if response.secondary_clicked() {
        field.open = response.interact_pointer_pos().map(|at| (at, frame));
    } else if row_menu::menu_key(ui, response) {
        let caret = field.selection.map(|s| s.primary).unwrap_or_default();
        let caret = output.galley.pos_from_cursor(caret).left_bottom();
        field.open = Some((output.galley_pos + caret.to_vec2(), frame));
    }

    if let Some((at, _)) = field.open {
        field.open = Some((at, frame));
        let selection = field.selection.filter(|s| !s.is_empty());
        // egui paints none without the focus, and a browser's stays in
        // sight under its menu.
        if let Some(selection) = selection.filter(|_| !response.has_focus()) {
            shown.draw_again(ui, selection, false);
        }
        let text = output.galley.text();
        let mut picked = None;
        row_menu::walk(ui, 0, &[0, 1, 2, 3]);
        let popover = Popover::new(("field-menu", field_id), Rect::from_pos(at)).show(ctx, |ui| {
            let panel = crate::widgets::float::panel(ui.ctx());
            let name = ui.interact(panel, data_id.with("name"), Sense::hover());
            crate::widgets::announce(&name, egui::Role::Menu, common::field_menu());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, entry) in ENTRIES.into_iter().enumerate() {
                let disabled = match entry {
                    Entry::Cut | Entry::Copy => selection.is_none(),
                    Entry::Paste => false,
                    Entry::SelectAll => text.is_empty(),
                };
                let row = Row::new(entry.label())
                    .note(Some(&entry.keys()))
                    .disabled(disabled)
                    .show_as(ui, row_menu::item_id(0, i));
                if row.clicked() && !disabled {
                    picked = Some(entry);
                }
            }
        });
        let escaped = popover.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if popover.is_none() || picked.is_some() {
            field.open = None;
        }
        if escaped || picked.is_some() {
            // The field goes on where it was; the events of the commands
            // reach it in the next frames.
            ctx.memory_mut(|m| m.request_focus(field_id));
            if matches!(picked, Some(Entry::SelectAll)) {
                field.selection = Some(CCursorRange::select_all(&output.galley));
            }
            select(field.selection);
        }
        match picked {
            Some(Entry::Cut) => ctx.send_viewport_cmd(ViewportCommand::RequestCut),
            Some(Entry::Copy) => ctx.send_viewport_cmd(ViewportCommand::RequestCopy),
            Some(Entry::Paste) => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Some(Entry::SelectAll) | None => {}
        }
    }
    ctx.data_mut(|d| d.insert_temp(data_id, field));
}
