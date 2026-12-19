//! The field a message is written in, the composer's and the editor's
//! (GEL-336): it shows the draft's look and takes each of its units, a
//! mention, a channel or a time, as one.

use std::ops::Range;

use egui::text::{CCursor, CCursorRange, CharIndex};
use egui::text_edit::{TextEditOutput, TextEditState};
use egui::text_selection::{text_cursor_state::cursor_rect, visuals};
use egui::{Context, Event, Id, ImeEvent, Key, Shape, TextBuffer, TextEdit, Ui};

use super::draft_look::Names;
use crate::text::TextStyle;
use crate::theme::Theme;

pub struct DraftField<'a> {
    pub id: Id,
    pub style: TextStyle,
    pub names: Names<'a>,
}

/// The field as it was drawn.
pub struct Shown {
    pub output: TextEditOutput,
    /// What lies under its text.
    under: Shape,
}

impl DraftField<'_> {
    /// Shows `text` in a field that `shape` gives its size and its keys.
    pub fn show(
        self,
        ui: &mut Ui,
        text: &mut String,
        shape: impl FnOnce(TextEdit<'_>) -> TextEdit<'_>,
    ) -> Shown {
        let Self { id, style, names } = self;
        let ctx = ui.ctx().clone();
        let theme = Theme::of(&ctx);
        let before = TextEditState::load(&ctx, id)
            .and_then(|state| state.cursor.char_range())
            .map(|range| range.primary.index.0);
        let step = step(ui);
        let composition = composition(ui, id);
        let under = ui.painter().add(Shape::Noop);
        let mut units = Units {
            ctx: &ctx,
            names,
            text,
            composes: composition.seen,
            unedited: Some((before, step)),
            cut: None,
        };
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, wrap: f32| {
            let look = names.of(text.as_str()).look(ui.ctx());
            let job = look.job(&theme, style, wrap);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let edit = TextEdit::multiline(&mut units)
            .id(id)
            .layouter(&mut layouter);
        let mut output = shape(edit).show(ui);
        if let Some(cut) = units.cut {
            // One step back brings the unit, however fast the keys came.
            let mut undoer = output.state.undoer();
            undoer.add_undo(&cut);
            output.state.set_undoer(undoer);
        }

        let look = names.of(text).look(&ctx);
        let drawn = look.under(&theme, &output.galley, output.galley_pos);
        ui.painter().set(under, drawn.clone());
        let mut shown = Shown {
            output,
            under: drawn,
        };
        let range = shown.output.state.cursor.char_range();
        if let Some(range) = range.filter(|_| !composition.runs) {
            let ends = [range.primary, range.secondary].map(|cursor| cursor.index.0);
            let kept = outside(&look.units, ends, before, step);
            if kept != ends {
                shown.select(ui, placed(range, kept));
            }
        }
        shown
    }
}

impl Shown {
    /// Moves the selection the field just drew.
    fn select(&mut self, ui: &Ui, range: CCursorRange) {
        let output = &mut self.output;
        output.state.cursor.set_char_range(Some(range));
        output.state.clone().store(ui.ctx(), output.response.id);
        if output.response.has_focus() {
            output.cursor_range = Some(range);
            self.draw_again(ui, range, true);
            ui.ctx().request_repaint();
        }
    }

    /// Draws the text with `range` selected, and the caret if asked, over
    /// what the field drew.
    pub fn draw_again(&self, ui: &Ui, range: CCursorRange, caret: bool) {
        let output = &self.output;
        let theme = Theme::of(ui.ctx());
        // Not the field's own galley, which holds the selection it drew.
        let job = (*output.galley.job).clone();
        let mut galley = ui.fonts_mut(|f| f.layout_job(job));
        visuals::paint_text_selection(&mut galley, ui.visuals(), &range, None);
        let caret = caret.then(|| {
            let rect = cursor_rect(&galley, &range.primary, 0.0);
            rect.translate(output.galley_pos.to_vec2())
        });
        let clip = output.response.interact_rect;
        let painter = ui.painter().with_clip_rect(clip);
        painter.rect_filled(clip, 0.0, theme.field.bg);
        painter.add(self.under.clone());
        painter.galley(output.galley_pos, galley, theme.c.text);
        if let Some(caret) = caret {
            visuals::paint_text_cursor(ui, &painter, caret, 0.0);
            ui.scroll_to_rect(caret, None);
        }
    }
}

/// How the selection came to where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// ← or →, with any modifier, and typing, which moves on as well.
    Side,
    /// ↑ or ↓.
    Line,
    /// A click, a drag or anything else.
    Other,
}

/// The step of this frame's last key or click.
fn step(ui: &Ui) -> Step {
    ui.input(|i| {
        let last = i.events.iter().rev().find_map(|event| match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => match key {
                Key::ArrowLeft | Key::ArrowRight => Some(Step::Side),
                Key::ArrowUp | Key::ArrowDown => Some(Step::Line),
                // The same on macOS.
                Key::B | Key::F if modifiers.ctrl => Some(Step::Side),
                Key::P | Key::N if modifiers.ctrl => Some(Step::Line),
                _ => None,
            },
            Event::Text(_) => Some(Step::Side),
            Event::PointerButton { .. } => Some(Step::Other),
            _ => None,
        });
        last.unwrap_or(Step::Other)
    })
}

/// An input method's text in the field, which stays its own until it ends.
struct Composition {
    /// It goes on after this frame.
    runs: bool,
    /// Some of this frame's input is its.
    seen: bool,
}

fn composition(ui: &Ui, id: Id) -> Composition {
    let key = id.with("composes");
    let before = ui.data(|d| d.get_temp(key)).unwrap_or(false) && ui.memory(|m| m.has_focus(id));
    let mut now = Composition {
        runs: before,
        seen: before,
    };
    ui.input(|i| {
        for event in &i.events {
            match event {
                Event::Ime(ImeEvent::Preedit { text, .. }) => now.runs = !text.is_empty(),
                Event::Ime(ImeEvent::Commit(_)) | Event::PointerButton { pressed: true, .. } => {
                    now.runs = false;
                }
                _ => continue,
            }
            now.seen |= now.runs;
        }
    });
    if now.runs != before {
        ui.data_mut(|d| d.insert_temp(key, now.runs));
    }
    now
}

/// The selection `[moving end, fixed end]` kept out of the inside of every
/// unit: a caret goes to an end of it, a selection covers it whole or not at
/// all. `before` is where the moving end was.
fn outside(
    units: &[Range<usize>],
    [head, tail]: [usize; 2],
    before: Option<usize>,
    step: Step,
) -> [usize; 2] {
    let around = |at: usize| units.iter().find(|unit| unit.start < at && at < unit.end);
    let moved = around(head).map_or(head, |unit| {
        let to_start = match head.cmp(&tail) {
            std::cmp::Ordering::Equal => head - unit.start < unit.end - head,
            order => order.is_lt(),
        };
        let (end, other) = if to_start {
            (unit.start, unit.end)
        } else {
            (unit.end, unit.start)
        };
        match (step, before) {
            (Step::Side, Some(before)) if before < head => unit.end,
            (Step::Side, Some(_)) => unit.start,
            // A unit that wraps would hold the caret where it is.
            (Step::Line, Some(before)) if before == end => other,
            _ => end,
        }
    });
    if head == tail {
        return [moved; 2];
    }
    let fixed = around(tail).map_or(tail, |unit| if tail < head { unit.start } else { unit.end });
    [moved, fixed]
}

/// `range` with its ends at `[moving end, fixed end]`.
fn placed(range: CCursorRange, [head, tail]: [usize; 2]) -> CCursorRange {
    // Where a line wraps, the caret before a unit stands in the unit's row
    // and the one behind it in the row it ends.
    let cursor = |old: CCursor, at: usize| match at.cmp(&old.index.0) {
        std::cmp::Ordering::Equal => old,
        order => CCursor {
            index: at.into(),
            prefer_next_row: order.is_lt(),
        },
    };
    CCursorRange {
        primary: cursor(range.primary, head),
        secondary: cursor(range.secondary, tail),
        h_pos: range.h_pos,
    }
}

/// `chars` and the rest of every unit they cut.
fn whole(units: &[Range<usize>], chars: Range<usize>) -> Range<usize> {
    units
        .iter()
        .filter(|unit| unit.start < chars.end && chars.start < unit.end)
        .fold(chars.clone(), |all, unit| {
            all.start.min(unit.start)..all.end.max(unit.end)
        })
}

/// The draft as the text field edits it. Every way the field has to delete
/// text comes through here, so none leaves a part of a unit.
struct Units<'a> {
    ctx: &'a Context,
    names: Names<'a>,
    text: &'a mut String,
    /// An input method deletes and writes its own text.
    composes: bool,
    /// Where the caret was and how it moved, until this frame's first edit.
    unedited: Option<(Option<usize>, Step)>,
    /// The caret and the draft before a unit went.
    cut: Option<(CCursorRange, String)>,
}

impl Units<'_> {
    fn units(&self) -> Vec<Range<usize>> {
        if self.composes {
            return Vec::new();
        }
        self.names.of(self.text).look(self.ctx).units.clone()
    }
}

impl TextBuffer for Units<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.text
    }

    fn insert_text(&mut self, text: &str, at: CharIndex) -> usize {
        self.text.insert_text(text, at)
    }

    fn delete_char_range(&mut self, chars: Range<CharIndex>) {
        self.text.delete_char_range(chars);
    }

    fn insert_text_at(&mut self, caret: &mut CCursor, text: &str, _limit: usize) {
        // An arrow key of this frame may have left the caret in a unit.
        if let Some((before, step)) = self.unedited.take() {
            let at = caret.index.0;
            [caret.index.0, _] = outside(&self.units(), [at, at], before, step);
        }
        caret.index += self.insert_text(text, caret.index);
    }

    fn delete_selected_ccursor_range(&mut self, [min, max]: [CCursor; 2]) -> CCursor {
        let chars = min.index.0..max.index.0;
        if chars.is_empty() {
            return min;
        }
        self.unedited = None;
        let all = whole(&self.units(), chars.clone());
        if all != chars && self.cut.is_none() {
            let caret = if all.start < chars.start { max } else { min };
            self.cut = Some((CCursorRange::one(caret), self.text.clone()));
        }
        self.delete_char_range(all.start.into()..all.end.into());
        CCursor {
            index: all.start.into(),
            prefer_next_row: true,
        }
    }

    fn replace_with(&mut self, text: &str) {
        self.text.replace_with(text);
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Units<'static>>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The caret after ↑ or ↓: at the nearer end of a unit, but not back
    /// where it was, which would hold it at a unit that wraps.
    #[test]
    fn up_and_down_pass_a_unit_that_wraps() {
        let units = [5..20, 30..34];
        let after = |before, at| outside(&units, [at, at], Some(before), Step::Line)[0];
        assert_eq!(after(2, 7), 5);
        assert_eq!(after(2, 18), 20);
        assert_eq!(after(5, 7), 20);
        assert_eq!(after(20, 18), 5);
    }
}
