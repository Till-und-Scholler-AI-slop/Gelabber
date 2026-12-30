//! Scheduled messages (GEL-96) at the composer: a right click or a long
//! press on "Senden" asks when, as the paperclip's entry does, and a line
//! counts those of the conversation. Their list is in the inbox
//! (shell/overlays/scheduled.rs).

mod ask;
pub mod edit;
mod line;
mod presets;
pub mod when;

pub use ask::AskTime;
pub use line::{Line, Pressed};

use std::sync::Arc;

use chrono::{DateTime, Local, Utc};
use egui::{Rect, Response, Ui};
use gelabber_client::{Client, OpState, OutgoingFile, SendError, SendStatus};
use uuid::Uuid;

use super::composer::{ComposerAction, ComposerState, Replying};
use crate::screens::shell::row_menu;
use when::{Outcome, Purpose};

/// A composer's message on its way into the scheduled ones.
#[derive(Default)]
pub struct Schedule {
    /// Asks when it goes out.
    asking: Option<AskTime>,
    /// Asks from the next frame on.
    opens: bool,
    /// The press on "Senden" that opened the menu is still held: its
    /// release sends nothing.
    held: bool,
    /// What was given to the client, until it says how that went.
    sent: Option<Given>,
}

struct Given {
    draft: String,
    files: Vec<OutgoingFile>,
    reply: Option<Replying>,
}

/// The two times a reminder is asked for most: in an hour and tomorrow at
/// nine, by name, in a word, and when.
pub(super) fn soon(now: DateTime<Utc>) -> Vec<(String, &'static str, DateTime<Utc>)> {
    let short = [
        None,
        Some(gelabber_i18n::chat::menu_in_an_hour()),
        None,
        Some(gelabber_i18n::chat::menu_tomorrow()),
    ];
    let times = presets::reminders(now, &Local).into_iter().zip(short);
    times
        .filter_map(|((name, at), short)| Some((name, short?, at)))
        .collect()
}

impl Schedule {
    /// The composer neither sends nor schedules meanwhile.
    pub fn running(&self) -> bool {
        self.sent.is_some()
    }

    /// Opens the menu of times, once the menu that asks for it is gone.
    pub fn open(&mut self) {
        self.opens = true;
    }

    pub fn held(&self) -> bool {
        self.held
    }
}

/// Hands the composer's message over, its draft as `text`.
pub fn start(state: &mut ComposerState, text: String, at: DateTime<Utc>) -> ComposerAction {
    state.schedule.sent = Some(Given {
        draft: state.draft.clone(),
        files: state.files.clone(),
        reply: state.reply.clone(),
    });
    state.set_file_error(None);
    state.focus = true;
    ComposerAction::Schedule {
        text,
        reply: state.reply.clone().map(Replying::sent),
        files: state.files.clone(),
        at,
    }
}

/// Scheduled, the message leaves the composer, all but what was changed
/// in it meanwhile. Otherwise it stays and the composer says why.
pub fn settle(state: &mut ComposerState, client: &Client, channel: Uuid) {
    if state.schedule.sent.is_none() {
        return;
    }
    let (row, done) = client.with_state(|s| {
        let done = matches!(s.op(&format!("schedule:{channel}")), Some(OpState::Done));
        (s.scheduling.get(&channel).cloned(), done)
    });
    let status = row.as_ref().map(|row| &row.status);
    if matches!(status, Some(SendStatus::Sending)) {
        return;
    }
    let Some(sent) = state.schedule.sent.take() else {
        return;
    };
    match row.map(|row| (row.stage, row.status)) {
        Some((stage, SendStatus::Failed(SendError::Request { error, at }))) => {
            let failure = crate::rules::send_failure(stage, &error, false, at);
            state.set_file_error(Some(failure.text));
        }
        None if done => {
            if state.draft == sent.draft {
                state.draft.clear();
                state.picked.clear();
            }
            let went =
                |file: &OutgoingFile| sent.files.iter().any(|s| Arc::ptr_eq(&s.data, &file.data));
            state.files.retain(|file| !went(file));
            if state.reply == sent.reply {
                state.reply = None;
            }
        }
        // Stopped by the user, or another account signed in.
        _ => {}
    }
}

/// A press this long opens the menu.
const LONG_PRESS: f64 = 0.45;

/// Whether "Senden" is held down long enough.
fn long_press(ui: &Ui, send: &Response) -> bool {
    if !send.is_pointer_button_down_on() || !ui.input(|i| i.pointer.primary_down()) {
        return false;
    }
    let held = ui.input(|i| {
        let since = i.pointer.press_start_time()?;
        Some(i.time - since)
    });
    let left = LONG_PRESS - held.unwrap_or(0.0);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
    left <= 0.0
}

/// The menu of times over the "+" (`anchor`) of a narrow composer, which has
/// no "Senden" of its own. `off`: there is nothing to send. Returns the time
/// that was chosen.
pub fn from_menu(
    ui: &mut Ui,
    state: &mut ComposerState,
    anchor: Rect,
    off: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if off || state.gif.is_some() {
        state.schedule.asking.take_if(|asking| asking.in_menu());
    }
    choose(ui, state, anchor, None, now)
}

/// Asks at `send` when the message goes out. `off`: there is nothing to
/// send. Returns the time that was chosen.
pub fn controls(
    ui: &mut Ui,
    state: &mut ComposerState,
    send: &Response,
    off: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let on = !off && state.gif.is_none();
    let schedule = &mut state.schedule;
    schedule.held &= !ui.input(|i| i.pointer.primary_pressed());
    let ask = || AskTime::new(Purpose::New, send.rect, None);
    if !on {
        // The calendar stays: what it is for may come back.
        schedule.asking.take_if(|asking| asking.in_menu());
    } else if send.secondary_clicked() || row_menu::menu_key(ui, send) {
        schedule.asking = Some(ask());
    } else if !schedule.held && long_press(ui, send) {
        schedule.asking = Some(ask());
        schedule.held = true;
    }
    choose(ui, state, send.rect, Some(send.id), now)
}

/// The question for the time at `anchor`, as far as it is open; `opener`,
/// at the row's end, takes the focus back when the menu is left.
fn choose(
    ui: &mut Ui,
    state: &mut ComposerState,
    anchor: Rect,
    opener: Option<egui::Id>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let schedule = &mut state.schedule;
    let mut at = None;
    if let Some(asking) = &mut schedule.asking {
        let in_menu = asking.in_menu();
        (asking.anchor, asking.at_end) = (anchor, opener.is_some());
        match asking.show(ui, now, false, None) {
            Outcome::Open => {}
            Outcome::Close => {
                schedule.asking = None;
                if !in_menu {
                    state.focus = true;
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    match opener {
                        Some(id) => ui.memory_mut(|m| m.request_focus(id)),
                        None => state.focus = true,
                    }
                }
            }
            Outcome::Pick(chosen) => {
                schedule.asking = None;
                at = Some(chosen);
            }
        }
    }
    if std::mem::take(&mut schedule.opens) {
        schedule.asking = Some(AskTime::new(Purpose::New, anchor, None));
        ui.ctx().request_repaint();
    }
    at
}
