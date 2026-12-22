//! The server's name, typed before the server is deleted or handed on
//! (GEL-134, web servers/ServerNameField.tsx), and "Server löschen" with it
//! (web servers/DeleteServerDialog.tsx): the danger zone's, a blocked
//! server's and the account deletion's.

use egui::{Color32, Sense, Ui, Vec2};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use crate::screens::settings::controls;
use crate::text::TextStyle;
use crate::theme::Theme;
use crate::widgets::{Button, Modal, TextField};

/// The field's id; one such dialog is open at a time.
pub(super) const FIELD: &str = "confirm-server-name";

/// Whether `typed` is the server's `name`: as it is, capitals included, but
/// for spaces at both ends (web `namesServer`).
pub(super) fn matches(typed: &str, name: &str) -> bool {
    typed.trim() == name.trim()
}

/// The field, with the name to type in its hint. True when Enter was
/// pressed in it.
pub(super) fn field(ui: &mut Ui, typed: &mut String, name: &str, autofocus: bool) -> bool {
    TextField::new(FIELD, typed)
        .label(texts::confirm_name_label())
        .hint(Some(&texts::confirm_name_hint(name)))
        .autofocus(autofocus)
        .show(ui)
        .submitted
}

/// A line of the dialogs, read out too, as the web's `<p>`.
pub(super) fn line(ui: &mut Ui, said: &str, style: TextStyle, color: Color32) {
    let width = ui.available_width();
    let rect = controls::paragraph(ui, said, style, color, width);
    let read = ui.interact(rect, ui.scope_id().with(said), Sense::hover());
    crate::widgets::announce(&read, egui::Role::Label, said);
}

/// The open "Server „…“ endgültig löschen?".
#[derive(Clone, Default)]
pub(crate) struct DeleteDialog {
    typed: String,
}

/// What became of a [`DeleteDialog`] in this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeleteAnswer {
    /// Still open.
    Asking,
    Cancelled,
    /// The name was typed and the button pressed.
    Confirmed,
}

impl DeleteDialog {
    /// Draws the dialog for `server`; `pending` labels the button while the
    /// deletion is on its way.
    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        server: Uuid,
        name: &str,
        pending: Option<&str>,
    ) -> DeleteAnswer {
        let title = texts::danger_delete_title(name);
        let output = Modal::new(("delete-server", server), &title)
            .dirty(!self.typed.is_empty())
            .show(
                ctx,
                |ui| {
                    let muted = Theme::of(ui.ctx()).c.muted;
                    line(ui, texts::danger_delete_message(), controls::HINT, muted);
                    ui.add_space(20.0);
                    let submitted = field(ui, &mut self.typed, name, true);
                    let named = matches(&self.typed, name);
                    ui.add_space(20.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 36.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let delete = ui
                                .add(
                                    Button::new(texts::danger_delete())
                                        .danger()
                                        .disabled(!named)
                                        .pending(pending),
                                )
                                .clicked();
                            let cancel = ui.add(Button::new(common::cancel()).ghost()).clicked();
                            (cancel, named && (delete || submitted))
                        },
                    )
                    .inner
                },
                None,
            );
        let (cancel, delete) = output.inner;
        if pending.is_some() {
            DeleteAnswer::Asking
        } else if cancel || output.close_requested {
            DeleteAnswer::Cancelled
        } else if delete {
            DeleteAnswer::Confirmed
        } else {
            DeleteAnswer::Asking
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn the_name_counts_exactly_but_for_spaces_at_both_ends() {
        assert!(matches(" Film Club ", "Film Club"));
        assert!(!matches("film club", "Film Club"));
        assert!(!matches("FilmClub", "Film Club"));
        assert!(!matches("", "Film Club"));
    }
}
