//! When to remind of a saved message (GEL-120), asked from the message's
//! menu and from the saved messages in the inbox.

use egui::Ui;
use gelabber_client::{ApiError, BookmarkChange, Client, OpState, Timestamp};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::chat::schedule::AskTime;
use crate::screens::chat::schedule::when::{Outcome, Purpose};
use crate::screens::chat::time;

pub struct Reminder {
    message: Uuid,
    asking: AskTime,
    /// The last time asked for.
    asked: Option<Timestamp>,
}

impl Reminder {
    /// At what was just clicked.
    pub fn new(ctx: &egui::Context, client: &Client, message: Uuid) -> Self {
        let at = client.with_state(|s| s.bookmark(message).and_then(|mark| mark.remind_at));
        let anchor = crate::widgets::opener::place(ctx);
        Self {
            message,
            asking: AskTime::new(Purpose::Remind, anchor, at),
            asked: None,
        }
    }
}

/// Stays open until the reminder is set, which a toast confirms.
pub fn show(ui: &Ui, app: &mut AppCtx, reminder: &mut Reminder) -> bool {
    let now = app.client.http().server_now();
    let op = reminder.asked.and_then(|at| {
        let key = BookmarkChange::Remind(at).op(reminder.message);
        app.client.with_state(|s| s.op(&key).cloned())
    });
    let (pending, refused) = match (op, reminder.asked) {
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
    match reminder.asking.show(ui, now, pending, refused.as_deref()) {
        Outcome::Open => true,
        Outcome::Close => false,
        Outcome::Pick(at) => {
            reminder.asked = Some(at);
            app.client
                .change_bookmark(reminder.message, BookmarkChange::Remind(at));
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
