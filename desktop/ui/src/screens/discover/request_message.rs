//! The message of a request to join, under the server's question if it asks
//! one (GEL-150; components/RequestJoinForm.tsx): in the directory's dialog
//! and on the page of an invite link that leads to a request (GEL-153).

use egui::Ui;
use gelabber_client::ApiError;
use gelabber_i18n::discovery as texts;

use crate::rules::{Failure, FormErrors, field_message};
use crate::widgets::TextField;
use crate::widgets::field::field_id;

/// `MESSAGE_MAX`.
const MAX: usize = 300;
const FIELD: &str = "discover-request-message";

/// `validateMessage`: one line of at most 300 characters.
fn validate(raw: &str, required: bool) -> Option<&'static str> {
    let value = raw.trim();
    if required && value.is_empty() {
        Some("required")
    } else if value.chars().count() > MAX {
        Some("too_long")
    } else if value.chars().any(char::is_control) {
        Some("invalid")
    } else {
        None
    }
}

#[derive(Default)]
pub struct RequestMessage {
    text: String,
    pub errors: FormErrors,
}

impl RequestMessage {
    /// The field; true when Enter sends it.
    pub fn field(
        &mut self,
        ui: &mut Ui,
        prompt: Option<&str>,
        required: bool,
        autofocus: bool,
    ) -> bool {
        let label = prompt.unwrap_or(if required {
            texts::request_message_required()
        } else {
            texts::request_message()
        });
        if self.errors.focus.take().is_some() {
            ui.memory_mut(|m| m.request_focus(field_id(FIELD)));
        }
        let field = TextField::new(FIELD, &mut self.text)
            .label(label)
            .autofocus(autofocus)
            .char_limit(MAX)
            .error(self.errors.field("message"))
            .show(ui);
        if field.response.changed() {
            self.errors.clear_field("message");
        }
        field.submitted
    }

    /// Whether something was written.
    pub fn started(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Whether what the server asks for is written.
    pub fn there(&self, required: bool) -> bool {
        !required || self.started()
    }

    /// The message to send, or `None` with the reason at the field.
    pub fn checked(&mut self, required: bool) -> Option<String> {
        if let Some(code) = validate(&self.text, required) {
            self.errors
                .set_fields(vec![("message", field_message("message", code))]);
            return None;
        }
        Some(self.text.trim().to_owned())
    }

    pub fn refused(&mut self, error: &ApiError) {
        self.errors
            .from_failure(&Failure::from_api(error), &["message"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_like_the_web() {
        assert_eq!(validate("", false), None);
        assert_eq!(validate("  Hallo!  ", true), None);
        assert_eq!(validate("  ", true), Some("required"));
        assert_eq!(validate(&"a".repeat(301), false), Some("too_long"));
        assert_eq!(validate(" a\u{7}b ", false), Some("invalid"));
    }
}
