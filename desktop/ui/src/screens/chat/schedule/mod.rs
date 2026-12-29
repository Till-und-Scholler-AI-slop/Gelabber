//! Scheduled messages (GEL-96) at the composer: the menu of times a right
//! click or a long press on "Senden" opens, as the paperclip's entry does,
//! the dialog for any other time, and the line
//! that counts those of the conversation. Their list is an overlay
//! (shell/overlays/scheduled.rs).

pub mod edit;
mod line;
mod presets;
pub mod when;

pub use line::{Line, Pressed};

use std::sync::Arc;

use chrono::{DateTime, Local, Utc};
use egui::{Rect, Response, Sense, Ui};
use gelabber_client::{Client, OpState, OutgoingFile, SendError, SendStatus};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::composer::{ComposerAction, ComposerState, Replying};
use super::markdown::TimeStyle;
use super::time;
use crate::screens::shell::row_menu::{self, RowLook};
use crate::text::{self, Block};
use crate::widgets::Popover;
use presets::presets;
use when::{Outcome, TimeDialog};

/// A composer's message on its way into the scheduled ones.
#[derive(Default)]
pub struct Schedule {
    menu: bool,
    /// Opens with the next frame.
    opens: bool,
    /// The press on "Senden" that opened the menu is still held: its
    /// release sends nothing.
    held: bool,
    dialog: Option<TimeDialog>,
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
    state.schedule.menu &= !off && state.gif.is_none();
    choose(ui, state, anchor, None, now)
}

/// The menu of times over `send` and the dialog behind it. `off`: there is
/// nothing to send. Returns the time that was chosen.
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
    if !on {
        schedule.menu = false;
    } else if send.secondary_clicked() || row_menu::menu_key(ui, send) {
        schedule.menu = true;
    } else if !schedule.held && long_press(ui, send) {
        schedule.menu = true;
        schedule.held = true;
    }
    choose(ui, state, send.rect, Some(send.id), now)
}

/// The menu over `anchor` and the dialog, as far as they are open; `opener`,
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
    if schedule.menu {
        match menu(ui, anchor, opener.is_some(), now) {
            Menu::Open => {}
            Menu::Close => schedule.menu = false,
            Menu::At(chosen) => {
                schedule.menu = false;
                at = Some(chosen);
            }
            Menu::Pick => {
                schedule.menu = false;
                schedule.dialog = Some(TimeDialog::new(now));
            }
        }
        if !schedule.menu && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            match opener {
                Some(id) => ui.memory_mut(|m| m.request_focus(id)),
                None => state.focus = true,
            }
        }
    }
    if std::mem::take(&mut schedule.opens) {
        schedule.menu = true;
        ui.ctx().request_repaint();
    }
    if let Some(dialog) = &mut schedule.dialog {
        match when::show(ui.ctx(), dialog, now, false, None) {
            Outcome::Open => {}
            Outcome::Close => {
                schedule.dialog = None;
                state.focus = true;
            }
            Outcome::Pick(chosen) => {
                schedule.dialog = None;
                at = Some(chosen);
            }
        }
    }
    at
}

enum Menu {
    Open,
    Close,
    At(DateTime<Utc>),
    Pick,
}

/// The times to choose from, each with its day and time, and "Datum und
/// Uhrzeit wählen…". `at_end`: its right edge is the anchor's.
fn menu(ui: &Ui, anchor: Rect, at_end: bool, now: DateTime<Utc>) -> Menu {
    let shown = |at| time::format_moment(at, TimeStyle::Date, now);
    let offered: Vec<(String, String, DateTime<Utc>)> = presets(now, &Local)
        .into_iter()
        .map(|(preset, at)| (preset.label(&at), shown(at.timestamp()), at.to_utc()))
        .collect();
    let indices: Vec<usize> = (0..=offered.len()).collect();
    row_menu::walk(ui, 0, &indices);
    let measure = |text: &str, style| Block::single(ui, text, style, egui::Color32::WHITE).width();
    let pick = texts::schedule_pick();
    let width = offered
        .iter()
        .map(|(label, shown, _)| measure(label, text::UI) + 24.0 + measure(shown, text::META))
        .fold(measure(pick, text::UI), f32::max)
        + 20.0;
    let mut chosen = Menu::Open;
    let mut popover = Popover::new("schedule", anchor).above();
    if at_end {
        popover = popover.align_end();
    }
    let shown = popover.show(ui.ctx(), |ui| {
        let name = ui.interact(
            ui.max_rect(),
            egui::Id::unique("schedule-menu"),
            Sense::hover(),
        );
        crate::widgets::announce(&name, egui::Role::Menu, texts::schedule_menu());
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (label, shown, at)) in offered.iter().enumerate() {
            let look = RowLook {
                label,
                aside: Some(shown),
                ..RowLook::default()
            };
            if row_menu::row(ui, row_menu::item_id(0, i), look, width.ceil()).clicked() {
                chosen = Menu::At(*at);
            }
        }
        let look = RowLook {
            label: pick,
            ..RowLook::default()
        };
        let last = row_menu::item_id(0, offered.len());
        if row_menu::row(ui, last, look, width.ceil()).clicked() {
            chosen = Menu::Pick;
        }
    });
    if shown.is_none() { Menu::Close } else { chosen }
}
