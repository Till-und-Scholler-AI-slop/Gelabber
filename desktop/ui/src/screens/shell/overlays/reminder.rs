//! When to remind of a saved message (GEL-120), asked from the message's
//! menu and from the list of saved messages.

use gelabber_client::{ApiError, BookmarkChange, Client, OpState, Timestamp};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::chat::schedule::when::{self, Outcome, TimeDialog};
use crate::screens::chat::time;

pub struct ReminderDialog {
    message: Uuid,
    dialog: TimeDialog,
    /// The last time asked for.
    asked: Option<Timestamp>,
}

impl ReminderDialog {
    pub fn new(client: &Client, message: Uuid) -> Self {
        let at = client.with_state(|s| s.bookmark(message).and_then(|mark| mark.remind_at));
        Self {
            message,
            dialog: TimeDialog::reminding(at, client.http().server_now()),
            asked: None,
        }
    }
}

/// Stays open until the reminder is set, which a toast confirms.
pub fn show(ctx: &egui::Context, app: &mut AppCtx, dialog: &mut ReminderDialog) -> bool {
    let now = app.client.http().server_now();
    let op = dialog.asked.and_then(|at| {
        let key = BookmarkChange::Remind(at).op(dialog.message);
        app.client.with_state(|s| s.op(&key).cloned())
    });
    let (pending, refused) = match (op, dialog.asked) {
        (Some(OpState::Done), Some(at)) => {
            let when = time::format_ahead(at, now);
            app.toasts
                .notify(gelabber_i18n::chat::bookmarks_reminder_set(&when));
            return false;
        }
        (Some(OpState::Pending), _) => (true, None),
        (Some(OpState::Failed(error)), _) => (false, refusal(&error)),
        _ => (false, None),
    };
    match when::show(ctx, &mut dialog.dialog, now, pending, refused.as_deref()) {
        Outcome::Open => true,
        Outcome::Close => false,
        Outcome::Pick(at) => {
            dialog.asked = Some(at);
            app.client
                .change_bookmark(dialog.message, BookmarkChange::Remind(at));
            true
        }
    }
}

fn refusal(error: &ApiError) -> Option<String> {
    match error.code() {
        "not_found" => Some(gelabber_i18n::chat::reactions_gone().to_owned()),
        _ => crate::toasts::error_text(error),
    }
}
