//! The menu of a text field the chat writes in (GEL-342), as a browser has
//! one: a right click, Umschalt+F10 or the context-menu key opens
//! "Ausschneiden", "Kopieren", "Einfügen" and "Alles auswählen". Cut, copy
//! and paste go the way of their keys: eframe answers the command with the
//! event that Strg+X, Strg+C or Strg+V sends.

use egui::text::CCursorRange;
use egui::text_edit::TextEditOutput;
use egui::{Pos2, Rect, Sense, Ui, ViewportCommand};
use gelabber_i18n::common;

use crate::screens::shell::row_menu::{self, RowLook};
use crate::theme::Theme;
use crate::widgets::Popover;

/// The row's width: the popover's least one inside its padding and border.
const ROW_WIDTH: f32 = 180.0 - 18.0;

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
}

/// Runs the menu of the field that `output` shows. Call it right after the
/// field, in every frame.
pub(super) fn show(ui: &Ui, output: &TextEditOutput) {
    let ctx = ui.ctx();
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
        if !response.has_focus() {
            paint_selection(ui, output, selection);
        }
        let text = output.galley.text();
        let mut picked = None;
        row_menu::walk(ui, 0, &[0, 1, 2, 3]);
        let shown = Popover::new(("field-menu", field_id), Rect::from_pos(at)).show(ctx, |ui| {
            let name = ui.interact(ui.max_rect(), data_id.with("name"), Sense::hover());
            crate::widgets::announce(&name, egui::Role::Menu, common::field_menu());
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, entry) in ENTRIES.into_iter().enumerate() {
                let look = RowLook {
                    label: entry.label(),
                    disabled: match entry {
                        Entry::Cut | Entry::Copy => selection.is_none(),
                        Entry::Paste => false,
                        Entry::SelectAll => text.is_empty(),
                    },
                    ..RowLook::default()
                };
                let disabled = look.disabled;
                let row = row_menu::row(ui, row_menu::item_id(0, i), look, ROW_WIDTH);
                if row.clicked() && !disabled {
                    picked = Some(entry);
                }
            }
        });
        let escaped = shown.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if shown.is_none() || picked.is_some() {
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

/// The selection as the field shows it with the focus: egui paints none
/// without, and a browser's stays in sight under its menu.
fn paint_selection(ui: &Ui, output: &TextEditOutput, selection: Option<CCursorRange>) {
    let Some(selection) = selection else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let mut galley = output.galley.clone();
    egui::text_selection::visuals::paint_text_selection(
        &mut galley,
        ui.visuals(),
        &selection,
        None,
    );
    let clip = output.response.interact_rect;
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(clip, 0.0, theme.field.bg);
    painter.galley(output.galley_pos, galley, theme.c.text);
}
