//! The question a sign-in of a deactivated account asks (GEL-287):
//! "Konto wiederherstellen" sends the same sign-in again with `restore`,
//! "Abbrechen" sends nothing and the account stays deactivated. Each page
//! keeps the sign-in to send again while the question is open.

use egui::Vec2;
use gelabber_client::ApiError;
use gelabber_i18n::auth;

use crate::theme::Theme;
use crate::widgets::{Button, Modal};

/// What the person answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Restore,
    Cancel,
}

/// Whether `error` refused a deactivated account's sign-in.
pub fn refused(error: &ApiError) -> bool {
    error.code() == "account_deactivated"
}

/// The dialog, drawn while a page keeps a sign-in to send again; the
/// answer once given. Esc and the close button cancel.
pub fn dialog(ctx: &egui::Context) -> Option<Answer> {
    let output = Modal::new("restore-account", auth::restore_title()).show(
        ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let width = ui.available_width();
            crate::screens::settings::controls::paragraph(
                ui,
                auth::restore_lead(),
                crate::screens::settings::controls::HINT,
                theme.c.muted,
                width,
            );
            ui.add_space(20.0);
            let mut answer = None;
            ui.allocate_ui_with_layout(
                Vec2::new(width, 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui
                        .add(Button::new(auth::restore_submit()).primary())
                        .clicked()
                    {
                        answer = Some(Answer::Restore);
                    }
                    if ui
                        .add(Button::new(auth::restore_cancel()).ghost())
                        .clicked()
                    {
                        answer = Some(Answer::Cancel);
                    }
                },
            );
            answer
        },
        None,
    );
    output
        .inner
        .or(output.close_requested.then_some(Answer::Cancel))
}
