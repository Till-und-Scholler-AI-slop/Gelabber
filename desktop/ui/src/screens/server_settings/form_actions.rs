//! The row under a server settings form with its own "Speichern"
//! (GEL-134, web pages/FormActions.tsx). A form that has it also tells
//! [`super::State::unsaved`] whether it holds something unsaved, so that
//! leaving the settings asks first.

use egui::{Ui, pos2};
use gelabber_i18n::{common, server_settings as texts};

use crate::screens::settings::controls::{self, Status};
use crate::theme::Theme;
use crate::widgets::{Button, InlineStatus};

/// The buttons pressed in this frame.
pub(super) struct Pressed {
    pub save: bool,
    /// Back to the saved values, without a question.
    pub reset: bool,
}

/// "Speichern", "Zurücksetzen" while something is changed, and how the save
/// went, or why Speichern waits.
pub(super) fn show(ui: &mut Ui, dirty: bool, saving: bool, status: &mut Status) -> Pressed {
    controls::row(ui, 12.0, 36.0, |ui| {
        let save = ui
            .add(
                Button::new(common::save())
                    .primary()
                    .disabled(!dirty)
                    .pending(saving.then_some(texts::general_saving())),
            )
            .clicked();
        let reset = dirty
            && ui
                .add(Button::new(texts::general_reset()).ghost().disabled(saving))
                .clicked();
        let status = status.current(ui);
        // As on Profil: why Speichern waits, next to it.
        if !dirty && !saving && status.is_none() {
            controls::paint(
                ui,
                pos2(ui.cursor().min.x, ui.max_rect().center().y - 9.0),
                texts::general_unchanged(),
                controls::HINT,
                Theme::of(ui.ctx()).c.muted,
            );
        }
        if let Some((message, tone)) = status {
            ui.add(InlineStatus::new(Some(&message), tone));
        }
        Pressed { save, reset }
    })
}
