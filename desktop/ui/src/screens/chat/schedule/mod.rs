//! Scheduled messages (GEL-96) at the composer: the arrow beside "Senden"
//! with its menu of times, the dialog for any other time, and the line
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
use crate::icons::{self, Icon};
use crate::screens::shell::row_menu::{self, RowLook};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::Popover;
use crate::widgets::tooltip::{Side, Tooltip};
use presets::presets;
use when::{Outcome, TimeDialog};

/// A composer's message on its way into the scheduled ones.
#[derive(Default)]
pub struct Schedule {
    menu: bool,
    dialog: Option<TimeDialog>,
    /// What was given to the client, until it says how that went.
    sent: Option<Given>,
}

struct Given {
    draft: String,
    files: Vec<OutgoingFile>,
    reply: Option<Replying>,
}

impl Schedule {
    /// The composer neither sends nor schedules meanwhile.
    pub fn running(&self) -> bool {
        self.sent.is_some()
    }

    /// Opens the menu of times.
    pub fn open_menu(&mut self) {
        self.menu = true;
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

/// "Planen…" of the "+" menu in a narrow composer, which has no arrow: the
/// menu over `anchor` and the dialog it opens. Returns the time that was
/// chosen.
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

/// The arrow at `rect` right of the send button, and the menu and dialog
/// it opens; a right click on `send` opens the menu too. `off`: there is
/// nothing to send. Returns the time that was chosen.
pub fn controls(
    ui: &mut Ui,
    state: &mut ComposerState,
    rect: Rect,
    send: &Response,
    off: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let gif = state.gif.is_some();
    let on = !off && !gif;
    let schedule = &mut state.schedule;
    let arrow = arrow(ui, rect, send.id.with("schedule"), on, gif, schedule.menu);
    if !on {
        schedule.menu = false;
    } else if arrow.clicked() {
        schedule.menu = !schedule.menu;
    } else if send.secondary_clicked() || row_menu::menu_key(ui, send) {
        schedule.menu = true;
    }
    choose(ui, state, rect.union(send.rect), Some(arrow.id), now)
}

/// The menu over `anchor` and the dialog, as far as they are open; `opener`
/// takes the focus back when the menu is left.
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
        match menu(ui, anchor, now) {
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

fn arrow(ui: &mut Ui, rect: Rect, id: egui::Id, on: bool, gif: bool, open: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // With a GIF it stays in the focus order, so the reason can be read.
    let sense = match (on, gif) {
        (true, _) => Sense::click(),
        (false, true) => Sense::focusable_noninteractive(),
        (false, false) => Sense::hover(),
    };
    let resp = ui.interact(rect, id, sense);
    let label = texts::schedule_open();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, label));
    let lit = on && resp.hovered();
    if lit {
        ui.painter()
            .rect_filled(rect, corner(theme.radius.sm), c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let color = match (on, lit) {
        (false, _) => c.muted.gamma_multiply(0.55),
        (true, true) => c.text,
        (true, false) => c.muted,
    };
    icons::paint_centered(ui.painter(), Icon::Chevron, rect, 14.0, color);
    if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), rect, 7.0, &theme);
    }
    if gif {
        let reason = texts::schedule_no_gif();
        resp.ctx
            .accesskit_node_builder(resp.id, |node| node.set_description(reason));
        Tooltip::new(reason).on_hover_or_focus(&resp, Side::Above);
    } else if !open {
        Tooltip::new(label).on_hover(&resp, Side::Above);
    }
    resp
}

enum Menu {
    Open,
    Close,
    At(DateTime<Utc>),
    Pick,
}

/// The times to choose from, each with its day and time, and "Datum und
/// Uhrzeit wählen…".
fn menu(ui: &Ui, anchor: Rect, now: DateTime<Utc>) -> Menu {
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
    let shown = Popover::new("schedule", anchor)
        .above()
        .align_end()
        .show(ui.ctx(), |ui| {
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
