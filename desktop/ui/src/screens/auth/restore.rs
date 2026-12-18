//! The question a sign-in of a deactivated account asks (GEL-287):
//! "Konto wiederherstellen" sends the same sign-in again with `restore`,
//! "Abbrechen" sends nothing and the account stays deactivated. Each page
//! keeps the sign-in to send again while the question is open. An account
//! its owner deleted waits deactivated for its deletion (GEL-291): the
//! question names the day.

use egui::Vec2;
use gelabber_client::{ApiError, Timestamp};
use gelabber_i18n::auth;

use crate::theme::Theme;
use crate::widgets::{Button, Modal};

/// What the person answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Restore,
    Cancel,
}

/// A deactivated account's refusal of a sign-in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    /// When its deletion is due (GEL-291); `None` for a deactivation alone.
    pub deletion: Option<Timestamp>,
}

/// The refusal of a deactivated account's sign-in in `error`, if it is one.
pub fn refused(error: &ApiError) -> Option<Refused> {
    (error.code() == "account_deactivated").then(|| Refused {
        deletion: error.deletion_due(),
    })
}

/// The dialog, drawn while a page keeps a sign-in to send again; the
/// answer once given. Esc and the close button cancel.
pub fn dialog(ctx: &egui::Context, refused: Refused) -> Option<Answer> {
    let (title, lead) = match refused.deletion {
        Some(due) => (
            auth::restore_deletion_title(),
            auth::restore_deletion_lead(&crate::rules::format_day(due)),
        ),
        None => (auth::restore_title(), auth::restore_lead().to_owned()),
    };
    let output = Modal::new("restore-account", title).show(
        ctx,
        |ui| {
            let theme = Theme::of(ui.ctx());
            let width = ui.available_width();
            crate::screens::settings::controls::paragraph(
                ui,
                &lead,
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
