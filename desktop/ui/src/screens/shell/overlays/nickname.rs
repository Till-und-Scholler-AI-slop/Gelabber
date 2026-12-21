//! "Spitzname festlegen" (GEL-313): a name for a friend only the account
//! sees, up to 32 characters, trimmed. "Speichern" stays off while the
//! field holds nothing the server would keep.

use egui::{Ui, vec2};
use gelabber_client::{NICKNAME_MAX, nickname_input};
use gelabber_i18n::{common, friends};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::widgets::{Button, Modal, TextField};

pub struct NicknameDialog {
    user: Uuid,
    /// The account's name, for the title.
    name: String,
    text: String,
}

impl NicknameDialog {
    /// Starts with the nickname the account gave them, if any.
    pub fn new(user: Uuid, name: &str, current: Option<&str>) -> Self {
        Self {
            user,
            name: name.to_owned(),
            text: current.unwrap_or_default().to_owned(),
        }
    }
}

/// The dialog; false once it closes.
pub fn show(ui: &mut Ui, app: &AppCtx, d: &mut NicknameDialog) -> bool {
    let ctx = ui.ctx().clone();
    let mut done = false;
    let title = friends::nickname_title(&d.name);
    let output = Modal::new(("nickname-dialog", d.user), &title).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 20.0;
            let field = TextField::new("nickname", &mut d.text)
                .label(friends::nickname_label())
                .hint(Some(friends::nickname_hint()))
                .autofocus(true)
                .char_limit(NICKNAME_MAX)
                .show(ui);
            let valid = nickname_input(&d.text).map(str::to_owned);
            let mut submit = field.submitted && valid.is_some();
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 36.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    submit |= ui
                        .add(
                            Button::new(common::save())
                                .primary()
                                .disabled(valid.is_none()),
                        )
                        .clicked();
                    done = ui.add(Button::new(common::cancel()).ghost()).clicked();
                },
            );
            if submit && let Some(nickname) = valid {
                app.client.set_nickname(d.user, &nickname);
                done = true;
            }
        },
        None,
    );
    !(output.close_requested || done)
}
