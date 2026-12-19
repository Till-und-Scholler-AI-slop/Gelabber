//! What a text selection copies, the browser's way. egui's
//! `LabelSelectionState` copies a whole paragraph for a selection that
//! is only a caret (a plain click), and copies every character it was
//! given. Here a click selects nothing to copy, neither for Ctrl+C nor
//! for Linux's middle-click buffer, hidden text (a covered spoiler,
//! `aria-hidden` on the web) stays out of both, and a picture in the text
//! is copied as what it reads as.

use std::sync::Arc;

use egui::{Context, Galley, OutputCommand, Plugin, Ui};

/// Stands in for each hidden character in the text a selection sees, so
/// cursors keep their places; [`Copying`] takes it out of what is copied.
pub const HIDDEN: char = '\u{FFFF}';

/// The first of the characters that stand in for pictures ([`stand_in`]),
/// from Unicode's last private plane.
const STAND_INS: u32 = 0x0010_0000;

/// A character for the text a selection sees, which is copied as `text`: a
/// picture in the text, like the `alt` of one on the web.
pub fn stand_in(ctx: &Context, text: &str) -> char {
    ctx.with_plugin(|c: &mut Copying| {
        let known = c.stood_for.iter().position(|t| t == text);
        let index = known.unwrap_or_else(|| {
            c.stood_for.push(text.to_owned());
            c.stood_for.len() - 1
        });
        char::from_u32(STAND_INS + u32::try_from(index).ok()?)
    })
    .flatten()
    .unwrap_or(HIDDEN)
}

/// Filters the label selection's copy commands at the end of each pass.
#[derive(Default)]
pub struct Copying {
    /// How many commands the pass had sent before `LabelSelectionState`
    /// ran: the ones after are its own.
    before: Option<usize>,
    /// Whether some text showed a selection of at least one character.
    selected: bool,
    /// What is selected now.
    text: Option<String>,
    /// [`at_press`].
    at_press: Option<String>,
    /// What each [`stand_in`] is copied as.
    stood_for: Vec<String>,
}

impl Copying {
    /// `text` as the clipboard gets it.
    fn readable(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars().filter(|c| *c != HIDDEN) {
            let index = u32::from(c).checked_sub(STAND_INS);
            match index.and_then(|index| self.stood_for.get(index as usize)) {
                Some(text) => out.push_str(text),
                None => out.push(c),
            }
        }
        out
    }
}

/// Registers [`Copying`] once per context.
pub fn install(ctx: &Context) {
    ctx.add_plugin(Copying::default());
}

/// The text that was selected when the pointer button of the current click
/// went down: egui collapses the selection on that press. `None` when
/// nothing but blanks was selected.
pub fn at_press(ctx: &Context) -> Option<String> {
    ctx.with_plugin(|c: &mut Copying| c.at_press.clone())
        .flatten()
        .filter(|text| !text.trim().is_empty())
}

/// Notes that `painted` (the galley handed to the selection, before it
/// painted) came out with selected characters: the selection keeps
/// `painted` itself when it has none to show.
pub fn note(ui: &Ui, painted: &Arc<Galley>) {
    let shown = ui.ctx().graphics(|g| {
        g.get(ui.layer_id())
            .and_then(|list| list.all_entries().last())
            .is_some_and(|last| match &last.shape {
                egui::Shape::Text(text) => {
                    Arc::ptr_eq(&text.galley.job, &painted.job)
                        && !Arc::ptr_eq(&text.galley, painted)
                }
                _ => false,
            })
    });
    if shown {
        ui.ctx().with_plugin(|c: &mut Copying| c.selected = true);
    }
}

impl Plugin for Copying {
    fn debug_name(&self) -> &'static str {
        "gelabber::selection::Copying"
    }

    fn setup(&mut self, ctx: &Context) {
        // End-of-pass callbacks run before the plugins added after them,
        // `LabelSelectionState` among them.
        ctx.on_end_pass(
            "gelabber::selection::before",
            Arc::new(|ui: &mut Ui| {
                let sent = ui.ctx().output(|o| o.commands.len());
                ui.ctx()
                    .with_plugin(|c: &mut Copying| c.before = Some(sent));
            }),
        );
    }

    fn on_begin_pass(&mut self, ui: &mut Ui) {
        self.before = None;
        self.selected = false;
        if ui.input(|i| i.pointer.any_pressed()) {
            self.at_press = self.text.clone();
        }
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let Some(before) = self.before.take() else {
            return;
        };
        let selected = std::mem::take(&mut self.selected);
        if !selected {
            self.text = None;
        }
        ui.ctx().output_mut(|o| {
            let mut index = 0;
            o.commands.retain_mut(|command| {
                let theirs = index >= before;
                index += 1;
                match command {
                    OutputCommand::CopyText(text) if theirs => {
                        *text = self.readable(text);
                        selected && !text.is_empty()
                    }
                    OutputCommand::TextSelectionSettled(text) if theirs => {
                        *text = self.readable(text);
                        let keep = selected && !text.is_empty();
                        if keep {
                            self.text = Some(text.clone());
                        }
                        keep
                    }
                    _ => true,
                }
            });
        });
    }
}
