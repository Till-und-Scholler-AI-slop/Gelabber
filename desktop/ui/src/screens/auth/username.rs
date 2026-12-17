//! The field "Benutzername" under the name (GEL-269), on /register and in
//! the name step of a provider's first sign-in.

use egui::Ui;
use gelabber_i18n::auth;

use crate::rules::FormErrors;
use crate::username::{USERNAME_MAX, suggest};
use crate::widgets::TextField;
use crate::widgets::field::FieldOutput;

/// The username typed or suggested: it follows the name until the person
/// edits it, and follows again once they emptied it.
#[derive(Default)]
pub struct Username {
    pub text: String,
    edited: bool,
}

impl Username {
    /// The name changed: the suggestion follows it.
    pub fn follow(&mut self, name: &str, errors: &mut FormErrors) {
        if !self.edited {
            self.text = suggest(name);
            errors.clear_field("username");
        }
    }

    pub fn show(&mut self, ui: &mut Ui, errors: &mut FormErrors) -> FieldOutput {
        let field = TextField::new("username", &mut self.text)
            .label(auth::field_label_username())
            // And an "@" typed before it.
            .char_limit(USERNAME_MAX + 1)
            .error(errors.field("username"))
            .hint(Some(auth::register_username_hint()))
            .show(ui);
        if field.response.changed() {
            self.edited = !self.text.is_empty();
            errors.clear_field("username");
        }
        field
    }
}
