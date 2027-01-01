//! The rules of the server's one description (GEL-130, web
//! pages/ServerDescriptionField.tsx), which the card of "Auftritt" edits and
//! the directory shows.

use gelabber_i18n::server_settings as texts;

use crate::rules::{Failure, FormErrors};

/// `DESCRIPTION_MAX` of web/src/discover/rules.ts.
pub(super) const MAX: usize = 300;

/// `validateDescription`: required once listed, one line of at most
/// [`MAX`] characters.
pub(super) fn validate(raw: &str, listed: bool) -> Option<&'static str> {
    let value = raw.trim();
    if listed && value.is_empty() {
        return Some("required");
    }
    line(value, MAX)
}

/// One line of at most `max` characters.
pub(super) fn line(value: &str, max: usize) -> Option<&'static str> {
    if value.chars().count() > max {
        Some("too_long")
    } else if value.chars().any(char::is_control) {
        Some("invalid")
    } else {
        None
    }
}

/// `oneLine`: pasted line breaks become spaces.
pub(super) fn one_line(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut breaking = false;
    for ch in value.chars() {
        if ch == '\r' || ch == '\n' {
            if !breaking {
                out.push(' ');
            }
            breaking = true;
        } else {
            out.push(ch);
            breaking = false;
        }
    }
    out
}

/// `descriptionMessage`: only a server in the directory has to have one, so
/// `required` says that.
pub(super) fn message(code: &str) -> &'static str {
    match code {
        "required" => texts::directory_description_required(),
        "too_long" => texts::directory_description_too_long(),
        _ => texts::directory_description_invalid(),
    }
}

/// A refused save, with what [`message`] says about the description.
pub(super) fn refused(errors: &mut FormErrors, failure: &Failure, order: &[&str]) {
    errors.from_failure(failure, order);
    if let Some(code) = failure.fields.get("description") {
        errors
            .fields
            .insert("description".into(), message(code).into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of discover/rules.test.ts.
    #[test]
    fn the_rules_of_a_description() {
        assert_eq!(validate("  ", true), Some("required"));
        assert_eq!(validate("", false), None);
        assert_eq!(validate(&"a".repeat(300), true), None);
        assert_eq!(validate(&"a".repeat(301), false), Some("too_long"));
        assert_eq!(validate("a\u{7}b", true), Some("invalid"));
        assert_eq!(one_line("a\r\n\nb\nc"), "a b c");
    }
}
