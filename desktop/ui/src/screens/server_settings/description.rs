//! The server's one description (GEL-130, web pages/ServerDescriptionField.tsx),
//! under Allgemein and in the directory's form.

use egui::Ui;
use gelabber_i18n::server_settings as texts;

use super::directory::label;
use crate::rules::{Failure, FormErrors};
use crate::screens::settings::controls;
use crate::text;
use crate::theme::{Theme, space};

/// `DESCRIPTION_MAX` of web/src/discover/rules.ts.
const MAX: usize = 300;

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
fn one_line(value: &str) -> String {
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

/// The label, the 88px field, the count, the hint and the error; true once
/// it was edited.
pub(super) fn field(
    ui: &mut Ui,
    id: &str,
    value: &mut String,
    hint: Option<&str>,
    error: Option<&str>,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    label(ui, texts::directory_description());
    let length = value.trim().chars().count();
    let over = length > MAX;
    let field = controls::textarea(
        ui,
        id,
        texts::directory_description(),
        value,
        88.0,
        error.is_some() || over,
    );
    let edited = field.changed();
    if edited {
        *value = one_line(value);
    }
    let count = texts::directory_description_count(length, MAX);
    let said: Vec<&str> = [error, hint, Some(&*count)].into_iter().flatten().collect();
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_description(said.join(" ")));
    let color = if over { c.danger } else { c.muted };
    for (line, color) in [(Some(&*count), color), (hint, c.muted), (error, c.danger)] {
        if let Some(line) = line {
            ui.add_space(space::S1_5);
            controls::paragraph(ui, line, text::META, color, width);
        }
    }
    edited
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
