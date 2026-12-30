//! Asks for a time, the same way for everything that waits for one: a menu
//! of suggestions, each with its day and time, whose last entry "Datum und
//! Uhrzeit wählen…" opens the calendar.

use chrono::{DateTime, Local, Utc};
use egui::{Rect, Sense, Ui};
use gelabber_i18n::chat as texts;

use super::super::markdown::TimeStyle;
use super::super::time;
use super::presets;
use super::when::{self, Outcome, Purpose, TimeDialog};
use crate::screens::shell::row_menu::{self, RowLook};
use crate::text::{self, Block};
use crate::widgets::Popover;

pub struct AskTime {
    purpose: Purpose,
    /// What the menu belongs to.
    pub anchor: Rect,
    /// Its right edge is the anchor's, else its left.
    pub at_end: bool,
    /// The time it has so far, where the calendar starts.
    at: Option<DateTime<Utc>>,
    /// Once the menu was not enough.
    dialog: Option<TimeDialog>,
}

enum Menu {
    Open,
    Close,
    At(DateTime<Utc>),
    Pick,
}

impl AskTime {
    pub fn new(purpose: Purpose, anchor: Rect, at: Option<DateTime<Utc>>) -> Self {
        Self {
            purpose,
            anchor,
            at_end: true,
            at,
            dialog: None,
        }
    }

    /// Whether it still shows the suggestions.
    pub fn in_menu(&self) -> bool {
        self.dialog.is_none()
    }

    /// `pending` while the chosen time is on its way, and `refused` is what
    /// the server said to the last one: the calendar says so and asks again.
    pub fn show(
        &mut self,
        ui: &Ui,
        now: DateTime<Utc>,
        pending: bool,
        refused: Option<&str>,
    ) -> Outcome {
        if self.dialog.is_none() && refused.is_some() {
            self.dialog = Some(TimeDialog::new(self.purpose, self.at, now));
        }
        if let Some(dialog) = &mut self.dialog {
            return when::show(ui.ctx(), dialog, now, pending, refused);
        }
        // The menu is gone with the choice.
        if pending {
            return Outcome::Open;
        }
        match menu(ui, self.purpose, (self.anchor, self.at_end), now) {
            Menu::Open => Outcome::Open,
            Menu::Close => Outcome::Close,
            Menu::At(at) => Outcome::Pick(at),
            Menu::Pick => {
                self.dialog = Some(TimeDialog::new(self.purpose, self.at, now));
                Outcome::Open
            }
        }
    }
}

/// Its entries' level: the menu it was asked from, which has the first two,
/// is still on its way out beside it.
const LEVEL: usize = 2;

fn menu(ui: &Ui, purpose: Purpose, (anchor, at_end): (Rect, bool), now: DateTime<Utc>) -> Menu {
    let shown = |at: DateTime<Utc>| time::format_moment(at.timestamp(), TimeStyle::Date, now);
    let offered = match purpose {
        Purpose::Remind => presets::reminders(now, &Local),
        Purpose::New | Purpose::Move => presets::presets(now, &Local)
            .into_iter()
            .map(|(preset, at)| (preset.label(&at), at.to_utc()))
            .collect(),
    };
    let offered: Vec<(String, String, DateTime<Utc>)> = offered
        .into_iter()
        .map(|(label, at)| (label, shown(at), at))
        .collect();
    let indices: Vec<usize> = (0..=offered.len()).collect();
    row_menu::walk(ui, LEVEL, &indices);
    let measure = |text: &str, style| Block::single(ui, text, style, egui::Color32::WHITE).width();
    let pick = texts::schedule_pick();
    let width = offered
        .iter()
        .map(|(label, shown, _)| measure(label, text::UI) + 24.0 + measure(shown, text::META))
        .fold(measure(pick, text::UI), f32::max)
        + 20.0;
    let mut chosen = Menu::Open;
    let popover = Popover::new("schedule", anchor);
    let popover = if at_end { popover.align_end() } else { popover };
    // "Senden" is at the window's lower edge.
    let popover = match purpose {
        Purpose::New => popover.above(),
        Purpose::Move | Purpose::Remind => popover,
    };
    let shown = popover.show(ui.ctx(), |ui| {
        let name = ui.interact(
            ui.max_rect().intersect(ui.clip_rect()),
            egui::Id::unique("schedule-menu"),
            Sense::hover(),
        );
        crate::widgets::announce(&name, egui::Role::Menu, purpose.title());
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, (label, shown, at)) in offered.iter().enumerate() {
            let look = RowLook {
                label,
                aside: Some(shown),
                ..RowLook::default()
            };
            if row_menu::row(ui, row_menu::item_id(LEVEL, i), look, width.ceil()).clicked() {
                chosen = Menu::At(*at);
            }
        }
        let look = RowLook {
            label: pick,
            ..RowLook::default()
        };
        let last = row_menu::item_id(LEVEL, offered.len());
        if row_menu::row(ui, last, look, width.ceil()).clicked() {
            chosen = Menu::Pick;
        }
    });
    if shown.is_none() { Menu::Close } else { chosen }
}
