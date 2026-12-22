//! What a request to join is asked (GEL-150, web pages/JoinQuestionFields.tsx):
//! the question and whether it needs a message, in the directory's form and
//! in that of "Neue Mitglieder brauchen eine Freigabe" (GEL-153).

use egui::Ui;
use gelabber_i18n::server_settings as texts;

use super::description;
use super::directory::switch;
use crate::theme::space;
use crate::widgets::TextField;

/// `PROMPT_MAX` of web/src/discover/rules.ts.
const MAX: usize = 200;

/// `validatePrompt`: one line of at most [`MAX`] characters, empty for no
/// question.
pub(super) fn validate(raw: &str) -> Option<&'static str> {
    description::line(raw.trim(), MAX)
}

/// `promptMessage`.
pub(super) fn message(code: &str) -> &'static str {
    match code {
        "too_long" => texts::directory_prompt_too_long(),
        _ => texts::directory_prompt_invalid(),
    }
}

/// What was edited in this frame.
#[derive(Clone, Copy, Default)]
pub(super) struct Edited {
    pub prompt: bool,
    pub required: bool,
}

/// The two fields; `id` parts them where both forms show.
pub(super) fn fields(
    ui: &mut Ui,
    id: &str,
    prompt: &mut String,
    required: &mut bool,
    error: Option<&str>,
) -> Edited {
    let field = TextField::new(format!("{id}-prompt"), prompt)
        .label(texts::directory_prompt())
        .hint(Some(texts::directory_prompt_hint()))
        .error(error)
        .show(ui);
    ui.add_space(space::S5);
    let label = texts::directory_message_required();
    Edited {
        prompt: field.response.changed(),
        required: switch(ui, &format!("{id}-message-required"), label, required),
    }
}
