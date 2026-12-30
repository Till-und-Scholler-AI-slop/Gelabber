//! A scheduled message's text as a field in its row (GEL-96), with the
//! names, emoji codes and suggestions a message's editor has.

use egui::{Sense, Ui, vec2};
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::super::draft_look;
use super::super::emoji_codes::draft_to_wire;
use super::super::mentions::{self, Member};
use super::super::row::{self, EditKey, EditUi, Editing, Enter};
use super::super::{composer, suggest, time_dialog, time_dialog::TimeOutcome};
use crate::images::Images;
use crate::screens::shell::overlays;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, announce};

/// Whom the names in a conversation's messages mean, and whom its `@…`
/// suggestions offer.
#[derive(Clone, Default)]
pub struct Names {
    pub members: Vec<Member>,
    pub mentionable: Vec<Member>,
    /// `@everyone` and `@here` work there.
    pub keywords: bool,
    pub me: Uuid,
}

pub struct Edit {
    pub id: Uuid,
    pub saving: bool,
    /// It has files, so the text may be empty.
    files: bool,
    before: String,
    draft: String,
    ui: EditUi,
    focus: bool,
}

pub enum Asked {
    /// The text for the server.
    Save(String),
    Cancel,
}

impl Edit {
    pub fn new(id: Uuid, content: &str, files: bool, names: &Names) -> Self {
        let draft = mentions::from_wire(content, &names.members);
        Self {
            id,
            saving: false,
            files,
            before: draft.clone(),
            draft,
            ui: EditUi::default(),
            focus: true,
        }
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.before
    }

    /// The dialog for a time to insert is open.
    pub fn asks_time(&self) -> bool {
        self.ui.time.is_some()
    }

    /// The dialog for a time to insert (GEL-338), over the list; false
    /// without one.
    pub fn ask_time(&mut self, ctx: &egui::Context) -> bool {
        let Some(dialog) = &mut self.ui.time else {
            return false;
        };
        match time_dialog::show(ctx, dialog) {
            TimeOutcome::Open => {}
            TimeOutcome::Close => {
                self.ui.time = None;
                self.focus = true;
            }
            TimeOutcome::Insert(token) => {
                self.ui.insert_time(&mut self.draft, &token);
                self.focus = true;
            }
        }
        true
    }

    /// The text for the server, or why it cannot be saved.
    fn checked(&self, ctx: &egui::Context, names: &Names) -> Result<String, String> {
        let wire = draft_to_wire(ctx, &self.draft, &names.members, &self.ui.picked);
        if self.files && wire.trim().is_empty() {
            return Ok(String::new());
        }
        match composer::validate_content(&wire) {
            Some(code) => Err(crate::rules::field_message("content", code)),
            None => Ok(wire),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, images: &Images, names: &Names) -> Option<Asked> {
        let error = self.checked(ui.ctx(), names).err();
        let source = suggest::Source {
            mentionable: &names.mentionable,
            me: names.me,
            keywords: names.keywords,
            commands: None,
        };
        let list = self.ui.suggestions(ui.ctx(), &self.draft, &source);
        let width = ui.available_width();
        let above = row::list_space(ui.ctx(), list.len());
        let picked = self.ui.picked.clone();
        let drawn = draft_look::Names {
            members: &names.members,
            picked: &picked,
            keywords: names.keywords,
        };
        let height = row::edit_field_height(ui, drawn.of(&self.draft), width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, above + height), Sense::hover());
        let id = egui::Id::unique(("scheduled-edit", self.id));
        // Apart from the row, which it would widen by its padding.
        let mut field = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let key = row::edit_field(
            &mut field,
            images,
            id,
            rect.with_min_y(rect.top() + above),
            &list,
            error.is_some(),
            names.me,
            Editing {
                draft: &mut self.draft,
                autofocus: std::mem::take(&mut self.focus),
                ui: &mut self.ui,
                enter: Enter::Saves,
                bare: None,
            },
            drawn,
        );
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_label(texts::row_edit_label()));
        if let Some(error) = &error {
            ui.add_space(space::S1);
            let color = Theme::of(ui.ctx()).c.danger;
            let block = Block::wrapped(ui, error, text::META, color, width);
            let (at, response) = ui.allocate_exact_size(block.size(), Sense::hover());
            block.paint(ui.painter(), at.min);
            announce(&response, egui::Role::Alert, error);
        }
        ui.add_space(space::S2);
        let mut save = matches!(key, Some(EditKey::Save));
        let mut cancel = matches!(key, Some(EditKey::Cancel));
        overlays::row(ui, 32.0, 8.0, |ui| {
            let button = Button::new(common::save())
                .primary()
                .small()
                .disabled(error.is_some())
                .pending(self.saving.then_some(common::save()));
            save |= ui.add(button).clicked();
            cancel |= ui
                .add(Button::new(common::cancel()).ghost().small())
                .clicked();
        });
        if cancel {
            return Some(Asked::Cancel);
        }
        if !save || self.saving {
            return None;
        }
        // The text with what was typed in this frame.
        let text = self.checked(ui.ctx(), names).ok()?;
        self.saving = true;
        Some(Asked::Save(text))
    }
}
