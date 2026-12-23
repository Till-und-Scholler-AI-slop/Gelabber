//! The notes for the keyboard and screen readers, and the field one is
//! written in (web/src/whiteboard/Notes.tsx).

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::TextEditState;
use egui::{
    Event, EventFilter, Frame, Id, Key, Modifiers, Rect, Role, Sense, Shape, TextEdit, Ui,
    UiBuilder, Vec2, vec2,
};
use gelabber_client::{BOARD_NOTE_MAX, BoardColor, BoardElement, BoardShape, Client};
use gelabber_i18n::whiteboard as texts;
use uuid::Uuid;

use super::shapes::{self, NOTE_FONT, NOTE_RADIUS, NOTE_TEXT, NOTE_TEXT_WIDTH, NOTE_WIDTH};
use super::{Focus, Page, Rights, Shift, cursors};
use crate::theme::Theme;
use crate::widgets::{focus_ring, keyboard_focus};

/// An arrow key moves a note this far, in board units; `NUDGE_FAR` with
/// Shift.
const NUDGE: f32 = 10.0;
const NUDGE_FAR: f32 = 50.0;

/// The note being written.
#[derive(Clone, Debug)]
pub struct Writing {
    /// `None`: a new one.
    pub id: Option<Uuid>,
    color: BoardColor,
    at: [i32; 2],
    text: String,
    /// The field was there in a frame before.
    shown: bool,
}

pub(super) fn stop_id(note: Uuid) -> Id {
    Id::unique(("gelabber-whiteboard-note", note))
}

fn field_id() -> Id {
    Id::unique("gelabber-whiteboard-field")
}

/// A note's text as the server takes it.
fn note_text(typed: &str) -> String {
    let plain: String = typed
        .replace("\r\n", "\n")
        .chars()
        .map(|c| match c {
            '\r' => '\n',
            '\t' => ' ',
            c => c,
        })
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    let cut: String = plain.trim().chars().take(BOARD_NOTE_MAX).collect();
    cut.trim_end().to_owned()
}

impl Page {
    pub(super) fn write_note(&mut self, element: &BoardElement) {
        if let Some(BoardShape::Note { color, x, y, text }) = &element.shape {
            self.writing = Some(Writing {
                id: Some(element.id),
                color: *color,
                at: [*x, *y],
                text: text.clone(),
                shown: false,
            });
        }
    }

    pub(super) fn new_note(&mut self, at: [i32; 2]) {
        self.writing = Some(Writing {
            id: None,
            color: self.color,
            at,
            text: String::new(),
            shown: false,
        });
    }

    /// `keyboard`: ended with a key, so the focus has to go somewhere.
    pub(super) fn end_writing(&mut self, client: &Client, keyboard: bool) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let text = note_text(&writing.text);
        let empty = text.is_empty();
        let [x, y] = writing.at;
        let color = writing.color;
        let note = BoardShape::Note { color, x, y, text };
        let mut focus = Focus::NoteTool;
        match writing.id {
            None if empty => {}
            None => focus = Focus::Note(self.add(client, vec![note])[0]),
            Some(id) if empty => self.remove_note(client, id),
            Some(id) => {
                self.change(client, id, note);
                focus = Focus::Note(id);
            }
        }
        if keyboard {
            self.focus = Some(focus);
        }
    }

    fn remove_note(&mut self, client: &Client, id: Uuid) {
        if let Some(gone) = self.erase(client, id) {
            self.erased(gone.author_id, vec![gone]);
        }
    }
}

/// A stop for the keyboard on each note, in the order they lie: on those in
/// view, and on the others only where Tab goes next, because thousands of
/// stops cost too much each frame.
pub fn stops(
    ui: &Ui,
    client: &Client,
    theme: &Theme,
    area: Rect,
    rights: &Rights,
    page: &mut Page,
) {
    let Some(view) = page.view else { return };
    let mut focused = None;
    let (server, writing) = (page.server, page.writing.as_ref().and_then(|w| w.id));
    let mut last = None;
    let notes = page.scene.elements.iter().filter(|drawn| {
        let id = Some(drawn.element.id);
        drawn.is_note() && id != writing
    });
    let notes: Vec<_> = notes.collect();
    let is = |note: Option<Uuid>| notes.iter().position(|d| Some(d.element.id) == note);
    let wanted = match page.focus {
        Some(Focus::Note(id)) => is(Some(id)),
        _ => None,
    };
    let (at, end) = (is(page.at_note), notes.len().saturating_sub(1));
    let seen = view.seen(area);
    for (n, drawn) in notes.iter().enumerate() {
        let next = n == 0 || n == end || at.is_some_and(|at| at.abs_diff(n) <= 1);
        if !next && wanted != Some(n) && !drawn.bounds.intersects(seen) {
            continue;
        }
        let element = &drawn.element;
        let by = match page.shift {
            Some(shift) if shift.id == element.id => shift.by,
            _ => Vec2::ZERO,
        };
        let bounds = drawn.bounds.translate(by);
        let rect = view.rect_to_screen(area, bounds);
        let stop = ui.interact(rect, stop_id(element.id), Sense::focusable_noninteractive());
        stop.widget_info(|| {
            let name = client.with_state(|s| cursors::name_of(s, server, element.author_id));
            let text = match &element.shape {
                Some(BoardShape::Note { text, .. }) => text.as_str(),
                _ => "",
            };
            let label = texts::note_of(name.as_deref(), text);
            egui::WidgetInfo::labeled(Role::Note, true, label)
        });
        if page.focus == Some(Focus::Note(element.id)) {
            page.focus = None;
            stop.request_focus();
        }
        if stop.has_focus() {
            let gained = stop.gained_focus();
            focused = Some((element.clone(), bounds, gained, last));
            if keyboard_focus(ui.ctx()) {
                focus_ring(ui.painter(), rect, NOTE_RADIUS * view.scale, theme);
            }
        }
        last = Some(element.id);
    }
    page.at_note = focused.as_ref().map(|(note, ..)| note.id);
    let Some((note, bounds, gained, before)) = focused else {
        if page.shift.is_some_and(|shift| shift.keys) {
            page.end_shift(client);
        }
        return;
    };
    let free = page.free(area);
    if gained
        && keyboard_focus(ui.ctx())
        && let Some(view) = &mut page.view
    {
        view.reveal(bounds, free);
    }
    if !rights.may_change(&note) || page.gesture.is_some() {
        return;
    }
    let arrows = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(stop_id(note.id), arrows));
    for (key, far) in pressed(ui) {
        let way = match key {
            Key::ArrowLeft => vec2(-1.0, 0.0),
            Key::ArrowRight => vec2(1.0, 0.0),
            Key::ArrowUp => vec2(0.0, -1.0),
            Key::ArrowDown => vec2(0.0, 1.0),
            Key::Enter => {
                page.end_shift(client);
                // Not for the field that opens.
                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                let now = page.there(client, note.id);
                page.write_note(now.as_ref().unwrap_or(&note));
                return;
            }
            // A Mac's "delete" is Backspace.
            Key::Delete | Key::Backspace => {
                page.shift = None;
                page.remove_note(client, note.id);
                let notes = page.scene.elements.iter().filter(|d| d.is_note());
                let after = notes.skip_while(|d| d.element.id != note.id).nth(1);
                let beside = after.map(|d| d.element.id).or(before);
                page.focus = Some(beside.map_or(Focus::NoteTool, Focus::Note));
                return;
            }
            _ => continue,
        };
        let shift = page.shift.get_or_insert(Shift {
            id: note.id,
            by: Vec2::ZERO,
            keys: true,
        });
        shift.by += way * if far { NUDGE_FAR } else { NUDGE };
        if let (Some(view), Some(drawn)) = (&mut page.view, page.scene.find(note.id)) {
            view.reveal(drawn.bounds.translate(shift.by), free);
        }
    }
    let held = ui.input(|i| {
        let arrows = [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ];
        arrows.into_iter().any(|key| i.key_down(key))
    });
    if page.shift.is_some_and(|shift| shift.keys) && !held {
        page.end_shift(client);
    }
}

/// The keys pressed in this frame, and whether with Shift; without those of
/// a shortcut.
fn pressed(ui: &Ui) -> Vec<(Key, bool)> {
    ui.input(|i| {
        let keys = i.events.iter().filter_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !(modifiers.ctrl || modifiers.command || modifiers.alt) => {
                Some((*key, modifiers.shift))
            }
            _ => None,
        });
        keys.collect()
    })
}

/// The field, until the writing ends.
pub fn field(ui: &mut Ui, client: &Client, theme: &Theme, area: Rect, page: &mut Page) {
    let (Some(view), Some(writing)) = (page.view, &mut page.writing) else {
        return;
    };
    let id = field_id();
    if !writing.shown {
        writing.shown = true;
        let all = CCursorRange::two(CCursor::new(0), CCursor::new(writing.text.chars().count()));
        let mut state = TextEditState::default();
        state.cursor.set_char_range(Some(all));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
    let done = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let escape = ui.input(|i| i.key_pressed(Key::Escape));

    let scale = view.scale;
    let [x, y] = writing.at.map(|v| v as f32);
    let min = view.to_screen(area, egui::pos2(x, y));
    let under = ui.painter().add(Shape::Noop);
    let ink = theme.c.text;
    let width = NOTE_TEXT_WIDTH * scale;
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
        let job = shapes::note_job(text.as_str(), scale, ink, wrap);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let place = Rect::from_min_size(min + NOTE_TEXT * scale, vec2(width, 0.0));
    let edit = TextEdit::multiline(&mut writing.text)
        .id(id)
        .frame(Frame::NONE)
        .desired_width(width)
        .desired_rows(1)
        .char_limit(BOARD_NOTE_MAX)
        .layouter(&mut layouter);
    let response = ui
        .scope_builder(UiBuilder::new().max_rect(place), |ui| ui.add(edit))
        .inner
        .accessible_name(texts::note_text());
    let height = response.rect.height().max(NOTE_FONT.line_px() * scale);
    let size = vec2(NOTE_WIDTH * scale, height + 2.0 * NOTE_TEXT.y * scale);
    let rect = Rect::from_min_size(min, size);
    let ink = shapes::color(theme, writing.color);
    ui.painter()
        .set(under, shapes::note_box(ui.ctx(), theme, rect, scale, ink));
    focus_ring(ui.painter(), rect, NOTE_RADIUS * scale, theme);

    let elsewhere = ui.input(|i| {
        let at = i.pointer.interact_pos();
        i.pointer.any_pressed() && at.is_some_and(|at| !rect.contains(at))
    });
    if done || elsewhere || response.lost_focus() {
        ui.memory_mut(|m| m.surrender_focus(id));
        page.end_writing(client, done || escape);
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notes_text_is_what_the_server_takes() {
        assert_eq!(note_text(" a\tb\r\nc\u{7}\n\n"), "a b\nc");
        assert_eq!(note_text(" \n\t"), "");
        assert_eq!(note_text(&"ä".repeat(600)).chars().count(), BOARD_NOTE_MAX);
    }
}
