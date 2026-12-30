//! "Bild beschreiben" (#575; components/AltTextDialog.tsx): the alt text of
//! one sent picture, saved by its author as an edit of the message. And
//! "Anhang bearbeiten" (GEL-307; components/AttachmentDialog.tsx): a
//! composer file's name, whether it is a spoiler (GEL-112) and, for a
//! picture, its alt text.

use egui::{Ui, vec2};
use gelabber_client::OutgoingFile;
use gelabber_i18n::{chat as texts, common};
use uuid::Uuid;

use super::files;
use crate::screens::shell::overlays::confirm::check_row;
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::field::{TextField, field_id, mounted};

/// The server's limit, in characters.
pub const ALT_TEXT_MAX: usize = 1000;

#[derive(Clone, Debug, PartialEq)]
pub enum AltTarget {
    /// The composer's file at this index.
    Composer(usize),
    /// A picture of my sent message.
    Sent { message: Uuid, attachment: Uuid },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AltDialog {
    pub target: AltTarget,
    name: String,
    /// The name being typed, for a file that is not sent yet.
    typed: Option<String>,
    /// The alt text; none for a file that is no picture.
    text: Option<String>,
    initial: Option<String>,
    /// Whether the file is a spoiler, as it was and as chosen; none where
    /// that cannot be chosen.
    spoiler: Option<(bool, bool)>,
    /// Sent to the server, answer not there yet.
    pub saving: bool,
}

impl AltDialog {
    pub fn composer(index: usize, file: &OutgoingFile) -> Self {
        let text = super::attachments::is_image(&file.content_type)
            .then(|| file.description.clone().unwrap_or_default());
        Self {
            target: AltTarget::Composer(index),
            name: file.filename.clone(),
            typed: Some(file.filename.clone()),
            initial: text.clone(),
            text,
            spoiler: Some((file.spoiler, file.spoiler)),
            saving: false,
        }
    }

    pub fn sent(message: Uuid, attachment: Uuid, name: &str, text: Option<&str>) -> Self {
        let text = Some(text.unwrap_or_default().to_owned());
        Self {
            target: AltTarget::Sent {
                message,
                attachment,
            },
            name: name.to_owned(),
            typed: None,
            initial: text.clone(),
            text,
            spoiler: None,
            saving: false,
        }
    }

    /// The name the file gets, or why it cannot have the typed one.
    fn new_name(&self) -> Result<String, &'static str> {
        match &self.typed {
            Some(typed) => files::typed_name(&self.name, typed),
            None => Ok(self.name.clone()),
        }
    }

    fn dirty(&self) -> bool {
        let trimmed = |text: &Option<String>| text.as_deref().map(|t| t.trim().to_owned());
        self.typed.as_ref().is_some_and(|typed| *typed != self.name)
            || trimmed(&self.text) != trimmed(&self.initial)
            || self.spoiler.is_some_and(|(was, is)| was != is)
    }
}

pub enum AltOutcome {
    Open,
    Close,
    /// Save this name, this alt text (a blank one clears it) and whether the
    /// file is a spoiler.
    Save {
        name: String,
        text: String,
        spoiler: bool,
    },
}

/// The text as the server keeps it: trimmed, `None` when blank.
pub fn normalised(text: &str) -> Option<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn show(ctx: &egui::Context, dialog: &mut AltDialog) -> AltOutcome {
    let (cancel, save) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
    let dirty = dialog.dirty();
    let title = match dialog.target {
        AltTarget::Composer(_) => texts::composer_edit_file(),
        AltTarget::Sent { .. } => texts::alt_title(),
    };
    let named = dialog
        .typed
        .as_deref()
        .is_none_or(|name| crate::widgets::filled(&[name]));
    let output = crate::widgets::Modal::new("alt-text", title)
        .dirty(dirty)
        .show(
            ctx,
            |ui: &mut Ui| {
                let renames = dialog.typed.is_some();
                if renames && name_field(ui, dialog) {
                    save.set(true);
                }
                if let Some(text) = &mut dialog.text {
                    let label = if renames {
                        ui.add_space(16.0);
                        texts::composer_alt_text().to_owned()
                    } else {
                        texts::alt_label(&dialog.name)
                    };
                    if alt_field(ui, &label, text, !renames) {
                        save.set(true);
                    }
                }
                if let Some((_, spoiler)) = &mut dialog.spoiler {
                    ui.add_space(16.0);
                    let label = texts::attachment_mark_spoiler();
                    check_row(ui, "file-spoiler-label", label, spoiler, false);
                }
            },
            Some(&mut |ui: &mut Ui| {
                crate::screens::shell::overlays::row(ui, 36.0, 8.0, |ui| {
                    if ui
                        .add(crate::widgets::Button::new(common::cancel()).ghost())
                        .clicked()
                    {
                        cancel.set(true);
                    }
                    if ui
                        .add(
                            crate::widgets::Button::new(common::save())
                                .primary()
                                .needs(named),
                        )
                        .clicked()
                    {
                        save.set(true);
                    }
                });
            }),
        );
    if save.get()
        && let Ok(name) = dialog.new_name()
    {
        AltOutcome::Save {
            name,
            text: dialog.text.clone().unwrap_or_default(),
            spoiler: dialog.spoiler.is_some_and(|(_, spoiler)| spoiler),
        }
    } else if output.close_requested || cancel.get() {
        AltOutcome::Close
    } else {
        AltOutcome::Open
    }
}

/// "Dateiname", opened with the part before the extension selected; true
/// when Enter saves.
fn name_field(ui: &mut Ui, dialog: &mut AltDialog) -> bool {
    const ID: &str = "file-name";
    if mounted(ui.ctx(), egui::Id::unique("file-name-open")) {
        let mut state =
            egui::text_edit::TextEditState::load(ui.ctx(), field_id(ID)).unwrap_or_default();
        let stem = egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(files::stem_chars(&dialog.name)),
        );
        state.cursor.set_char_range(Some(stem));
        state.store(ui.ctx(), field_id(ID));
    }
    let error = dialog.new_name().err().map(|code| match code {
        "required" => texts::composer_file_name_required().to_owned(),
        code => crate::rules::field_message("filename", code),
    });
    let Some(typed) = &mut dialog.typed else {
        return false;
    };
    let field = TextField::new(ID, typed)
        .label(texts::composer_file_name())
        .error(error.as_deref())
        .alert(true)
        .autofocus(true)
        .show(ui);
    if field.submitted && error.is_some() {
        field.response.request_focus();
    }
    field.submitted
}

/// The alt text with its label, hint and count; true when Ctrl+Enter saves.
fn alt_field(ui: &mut Ui, label: &str, text: &mut String, autofocus: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width();
    let (style, color) = crate::widgets::field::label_look(&theme);
    let title = Block::wrapped(ui, label, style, color, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, title.height()), egui::Sense::hover());
    title.paint(ui.painter(), rect.min);
    let hint = Block::wrapped(ui, texts::alt_hint(), text::META, theme.c.muted, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, hint.height()), egui::Sense::hover());
    hint.paint(ui.painter(), rect.min);
    ui.add_space(6.0);
    let response = crate::screens::settings::controls::textarea_with(
        ui,
        "alt-text-field",
        label,
        text,
        110.0,
        false,
        crate::screens::settings::controls::TextareaExtras {
            char_limit: Some(ALT_TEXT_MAX),
            ..Default::default()
        },
    );
    if autofocus && mounted(ui.ctx(), egui::Id::unique("alt-text-open")) {
        response.request_focus();
    }
    let count = Block::single(
        ui,
        &texts::alt_count(text.trim().chars().count(), ALT_TEXT_MAX),
        text::META,
        theme.c.muted,
    );
    let (rect, _) = ui.allocate_exact_size(vec2(width, count.height()), egui::Sense::hover());
    count.paint(
        ui.painter(),
        egui::pos2(rect.right() - count.width(), rect.top()),
    );
    // Ctrl+Enter saves; Enter alone is a line break.
    response.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_is_none_and_line_breaks_are_kept() {
        assert_eq!(normalised("  \n "), None);
        assert_eq!(
            normalised(" Ein Hund\r\nam Strand "),
            Some("Ein Hund\nam Strand".into())
        );
    }

    #[test]
    fn a_send_names_alt_texts_only_when_there_are_some() {
        let id = Uuid::from_u128(5);
        let plain = gelabber_client::NewMessage {
            content: "x".into(),
            attachment_ids: Some(vec![id]),
            ..Default::default()
        };
        let json = serde_json::to_value(&plain).expect("json");
        assert!(json.get("attachment_descriptions").is_none());
        let described = gelabber_client::NewMessage {
            attachment_descriptions: [(id, "Ein Hund".to_owned())].into(),
            ..plain
        };
        let json = serde_json::to_value(&described).expect("json");
        assert_eq!(json["attachment_descriptions"][id.to_string()], "Ein Hund");
    }
}
