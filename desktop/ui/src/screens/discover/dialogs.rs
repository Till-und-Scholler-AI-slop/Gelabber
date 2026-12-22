//! The directory's dialog "Beitritt anfragen" with a message, under the
//! server's question if it asks one (GEL-150; components/DirectoryDialogs.tsx). "Server melden" is the shell's
//! report dialog (`overlays::report`).

use gelabber_client::{Listing, RequestAnswer};
use gelabber_i18n::discovery as texts;
use uuid::Uuid;

use super::{Answer, State, patch};
use crate::app::AppCtx;
use crate::rules::{Failure, FormErrors, field_message};
use crate::screens::shell::overlays::report::{buttons, form_error, lead};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::{Modal, TextField};

/// `MESSAGE_MAX`.
const MESSAGE_MAX: usize = 300;

/// `validateMessage`: one line of at most 300 characters.
pub fn validate_message(raw: &str, required: bool) -> Option<&'static str> {
    let value = raw.trim();
    if required && value.is_empty() {
        Some("required")
    } else if value.chars().count() > MESSAGE_MAX {
        Some("too_long")
    } else if value.chars().any(char::is_control) {
        Some("invalid")
    } else {
        None
    }
}

pub struct RequestForm {
    server: Uuid,
    name: String,
    /// The server's question, and whether it wants a message.
    prompt: Option<String>,
    required: bool,
    message: String,
    errors: FormErrors,
    pending: Option<Answer<RequestAnswer>>,
}

pub(super) fn open_request(s: &mut State, listing: &Listing) {
    s.request = Some(RequestForm {
        server: listing.server_id,
        name: listing.name.clone(),
        prompt: listing.request_prompt.clone(),
        required: listing.message_required,
        message: String::new(),
        errors: FormErrors::default(),
        pending: None,
    });
}

/// The answers of a sent request.
pub(super) fn take_answers(s: &mut State) {
    let closed = s
        .request_sent
        .as_mut()
        .and_then(|(server, pending)| pending.take().map(|r| (*server, r)));
    if let Some((server, result)) = closed {
        s.request_sent = None;
        match result {
            Ok(answer) => patch(s, server, |l| {
                l.request = Some(answer.request);
                l.retry_at = None;
            }),
            Err(_) => s.outdated(),
        }
    }
    let answer = s.request.as_mut().and_then(|f| poll(&mut f.pending));
    if let Some(result) = answer {
        match result {
            Ok(answer) => {
                let server = s.request.take().map(|f| f.server).unwrap_or_default();
                patch(s, server, |l| {
                    l.request = Some(answer.request);
                    l.retry_at = None;
                });
            }
            Err(error) => {
                if let Some(form) = s.request.as_mut() {
                    form.errors
                        .from_failure(&Failure::from_api(&error), &["message"]);
                }
                // The row is out of date (a new mode, a ban, a delist).
                s.outdated();
            }
        }
    }
}

pub(super) fn show(ctx: &egui::Context, app: &AppCtx, s: &mut State) {
    if let Some(form) = s.request.as_mut()
        && !request(ctx, app, form)
    {
        close(s);
    }
}

/// Closed while sending, the answer still reaches the row, as the web's
/// hook-level `onSuccess`/`onError` outlive the dialog.
pub(super) fn close(s: &mut State) {
    if let Some(form) = s.request.take()
        && let Some(pending) = form.pending
    {
        s.request_sent = Some((form.server, pending));
    }
}

/// "Beitritt anfragen"; false once it closes.
fn request(ctx: &egui::Context, app: &AppCtx, form: &mut RequestForm) -> bool {
    let pending = form.pending.is_some();
    let mut done = false;
    let output = Modal::new(("discover-request", form.server), texts::request_title()).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = space::S5;
            lead(ui, &texts::request_lead(&form.name));
            // Remove in v0.31: an older server lets them do neither.
            let version = app.client.http().server_version();
            if gelabber_client::version::join_request_history(version.as_deref()) {
                lead(ui, texts::request_moderators());
            }
            let (label, hint) = match (form.prompt.as_deref(), form.required) {
                (Some(prompt), false) => (prompt, texts::request_answer_hint()),
                (Some(prompt), true) => (prompt, texts::request_message_hint()),
                (None, true) => (
                    texts::request_message_required(),
                    texts::request_message_hint(),
                ),
                (None, false) => (texts::request_message(), texts::request_message_hint()),
            };
            let field = TextField::new("discover-request-message", &mut form.message)
                .label(label)
                .hint(Some(hint))
                .autofocus(true)
                .char_limit(MESSAGE_MAX)
                .error(form.errors.field("message"))
                .show(ui);
            if field.response.changed() {
                form.errors.clear_field("message");
            }
            form_error(ui, &form.errors);
            let cooldown = form.errors.cooldown();
            let (cancel, sent) = buttons(
                ui,
                texts::request_submit(),
                texts::request_sending(),
                pending,
                cooldown,
            );
            done = cancel;
            if (sent || field.submitted) && !pending && cooldown == 0 {
                match validate_message(&form.message, form.required) {
                    Some(code) => form
                        .errors
                        .set_fields(vec![("message", field_message("message", code))]),
                    None => {
                        let http = app.client.http().clone();
                        let (server, message) = (form.server, form.message.trim().to_owned());
                        form.pending = Some(Pending::spawn(app.client, async move {
                            http.request_join(server, &message).await
                        }));
                    }
                }
            }
        },
        None,
    );
    !(output.close_requested || done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_like_the_web() {
        assert_eq!(validate_message("", false), None);
        assert_eq!(validate_message("  Hallo!  ", true), None);
        assert_eq!(validate_message("  ", true), Some("required"));
        assert_eq!(validate_message(&"a".repeat(301), false), Some("too_long"));
        assert_eq!(validate_message(" a\u{7}b ", false), Some("invalid"));
    }
}
