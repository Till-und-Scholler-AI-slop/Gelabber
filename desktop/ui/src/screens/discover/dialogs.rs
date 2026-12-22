//! The directory's dialog "Beitritt anfragen" with its message
//! (components/DirectoryDialogs.tsx). "Server melden" is the shell's report
//! dialog (`overlays::report`).

use gelabber_client::{Listing, RequestAnswer, RequestState};
use gelabber_i18n::discovery as texts;
use uuid::Uuid;

use super::request_message::RequestMessage;
use super::{Answer, State, patch};
use crate::app::AppCtx;
use crate::screens::shell::overlays::report::{buttons, form_error, lead};
use crate::task::{Pending, poll};
use crate::theme::space;
use crate::widgets::Modal;

pub struct RequestForm {
    server: Uuid,
    name: String,
    /// The server's question, and whether it wants a message.
    prompt: Option<String>,
    required: bool,
    message: RequestMessage,
    pending: Option<Answer<RequestAnswer>>,
}

pub(super) fn open_request(s: &mut State, listing: &Listing) {
    s.request = Some(RequestForm {
        server: listing.server_id,
        name: listing.name.clone(),
        prompt: listing.request_prompt.clone(),
        required: listing.message_required,
        message: RequestMessage::default(),
        pending: None,
    });
}

fn sent(s: &mut State, server: Uuid, request: RequestState) {
    patch(s, server, |l| {
        l.request = Some(request);
        l.retry_at = None;
    });
    s.requests_version += 1;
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
            Ok(answer) => sent(s, server, answer.request),
            Err(_) => s.outdated(),
        }
    }
    let answer = s.request.as_mut().and_then(|f| poll(&mut f.pending));
    if let Some(result) = answer {
        match result {
            Ok(answer) => {
                let server = s.request.take().map(|f| f.server).unwrap_or_default();
                sent(s, server, answer.request);
            }
            Err(error) => {
                if let Some(form) = s.request.as_mut() {
                    form.message.refused(&error);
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
            let prompt = form.prompt.as_deref();
            let entered = form.message.field(ui, prompt, form.required, true);
            form_error(ui, &form.message.errors);
            let cooldown = form.message.errors.cooldown();
            let (cancel, sent) = buttons(
                ui,
                texts::request_submit(),
                texts::request_sending(),
                pending,
                cooldown,
            );
            done = cancel;
            if (sent || entered)
                && !pending
                && cooldown == 0
                && let Some(message) = form.message.checked(form.required)
            {
                let http = app.client.http().clone();
                let server = form.server;
                form.pending = Some(Pending::spawn(app.client, async move {
                    http.request_join(server, &message).await
                }));
            }
        },
        None,
    );
    !(output.close_requested || done)
}
