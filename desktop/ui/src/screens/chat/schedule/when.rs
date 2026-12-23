//! "Datum und Uhrzeit wählen…" (GEL-96): a month to pick the day from and
//! a field for the time, for a new scheduled message and to move one; and
//! when to remind of a message (GEL-120), with four times to pick from.

use chrono::{DateTime, Days, Duration, Local, NaiveDate, Timelike, Utc};
use egui::Ui;
use gelabber_i18n::{chat as texts, common};

use super::super::calendar;
use super::super::time::format_clock;
use super::presets;
use crate::theme::space;
use crate::widgets::{Button, Modal, TextField};

/// The server takes a time from a minute ahead.
const EARLIEST: Duration = Duration::minutes(1);

/// What the dialog sets the time for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    New,
    Move,
    Remind,
}

impl Purpose {
    /// How far ahead the server takes a time.
    fn latest_days(self) -> u64 {
        match self {
            Self::New | Self::Move => 30,
            Self::Remind => 366,
        }
    }
}

pub struct TimeDialog {
    purpose: Purpose,
    day: NaiveDate,
    time: String,
}

pub enum Outcome {
    Open,
    Close,
    Pick(DateTime<Utc>),
}

/// Why the picked time does not go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wrong {
    NoTime,
    TooSoon,
    TooLate,
}

impl Wrong {
    fn text(self, purpose: Purpose) -> &'static str {
        match self {
            Self::NoTime => texts::time_clock_invalid(),
            Self::TooSoon => texts::schedule_too_soon(),
            Self::TooLate if purpose == Purpose::Remind => texts::bookmarks_too_late(),
            Self::TooLate => texts::schedule_too_late(),
        }
    }
}

impl TimeDialog {
    pub fn new(now: DateTime<Utc>) -> Self {
        Self::at(Purpose::New, full_hour(now))
    }

    /// For a message that goes out at `at`, where it starts while that is
    /// still ahead.
    pub fn moving(at: DateTime<Utc>, now: DateTime<Utc>) -> Self {
        Self::at(Purpose::Move, or_full_hour(Some(at), now))
    }

    /// When to remind of a message; `at` is the reminder it has.
    pub fn reminding(at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Self {
        Self::at(Purpose::Remind, or_full_hour(at, now))
    }

    fn at(purpose: Purpose, at: DateTime<Utc>) -> Self {
        Self {
            purpose,
            day: at.with_timezone(&Local).date_naive(),
            time: format_clock(at),
        }
    }

    fn picked(&self, now: DateTime<Utc>) -> Result<DateTime<Utc>, Wrong> {
        let at = calendar::instant(self.day, &self.time)
            .ok_or(Wrong::NoTime)?
            .to_utc();
        if at < now + EARLIEST {
            Err(Wrong::TooSoon)
        } else if at > now + Days::new(self.purpose.latest_days()) {
            Err(Wrong::TooLate)
        } else {
            Ok(at)
        }
    }
}

fn or_full_hour(at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> DateTime<Utc> {
    at.filter(|at| *at > now + EARLIEST)
        .unwrap_or_else(|| full_hour(now))
}

/// The next full hour at least an hour ahead, on the local clock: some
/// zones are half an hour off.
pub fn full_hour(now: DateTime<Utc>) -> DateTime<Utc> {
    let later = now + Duration::hours(1);
    let local = later.with_timezone(&Local);
    let past = i64::from(local.minute() * 60 + local.second());
    let whole = later.with_nanosecond(0).unwrap_or(later);
    whole + Duration::seconds((3600 - past) % 3600)
}

/// Draws the dialog. `pending` while the picked time is on its way, and
/// `refused` is what the server said to the last one.
pub fn show(
    ctx: &egui::Context,
    dialog: &mut TimeDialog,
    now: DateTime<Utc>,
    pending: bool,
    refused: Option<&str>,
) -> Outcome {
    let (title, confirm) = match dialog.purpose {
        Purpose::New => (texts::schedule_pick_title(), texts::schedule_confirm()),
        Purpose::Move => (texts::schedule_move_title(), texts::schedule_move_confirm()),
        Purpose::Remind => (texts::bookmarks_remind_title(), texts::bookmarks_remind()),
    };
    let mut preset = None;
    let (cancel, submit) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
    let output = Modal::new("schedule-time", title).show(
        ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = space::S3;
            if dialog.purpose == Purpose::Remind {
                preset = reminders(ui, now, pending);
            }
            let today = |at: DateTime<Utc>| at.with_timezone(&Local).date_naive();
            let open = today(now)..=today(now + Days::new(dialog.purpose.latest_days()));
            calendar::show(ui, &mut dialog.day, open);
            let error = match dialog.picked(now) {
                Err(wrong) => Some(wrong.text(dialog.purpose)),
                Ok(_) => refused.filter(|_| !pending),
            };
            let field = TextField::new("schedule-time", &mut dialog.time)
                .label(texts::time_clock())
                .error(error)
                .alert(true)
                .char_limit(8)
                .show(ui);
            if field.submitted {
                submit.set(true);
                field.response.request_focus();
            }
        },
        Some(&mut |ui| {
            // From the right.
            let button = Button::new(confirm)
                .primary()
                .pending(pending.then_some(confirm));
            if ui.add(button).clicked() {
                submit.set(true);
            }
            if ui.add(Button::new(common::cancel()).ghost()).clicked() {
                cancel.set(true);
            }
        }),
    );
    if output.close_requested || cancel.get() {
        return Outcome::Close;
    }
    if let Some(at) = preset {
        return Outcome::Pick(at);
    }
    match dialog.picked(now) {
        Ok(at) if submit.get() && !pending => Outcome::Pick(at),
        _ => Outcome::Open,
    }
}

/// The times to pick from, two in a row.
fn reminders(ui: &mut Ui, now: DateTime<Utc>, pending: bool) -> Option<DateTime<Utc>> {
    let width = (ui.available_width() - space::S2) / 2.0;
    let mut picked = None;
    for pair in presets::reminders(now, &Local).chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S2;
            for (label, at) in pair {
                let button = Button::new(label).width(width).disabled(pending);
                if ui.add(button).clicked() {
                    picked = Some(*at);
                }
            }
        });
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone};
    use gelabber_i18n::intl;

    fn local(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Local
            .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
            .unwrap()
            .to_utc()
    }

    #[test]
    fn it_starts_at_a_full_hour_or_at_the_message() {
        let start = |dialog: TimeDialog| (dialog.day.day(), dialog.time);
        let now = local(16, 14, 20);
        assert_eq!(start(TimeDialog::new(now)), (16, "16:00".into()));
        let full = local(16, 14, 0);
        assert_eq!(start(TimeDialog::new(full)), (16, "15:00".into()));
        assert_eq!(
            start(TimeDialog::moving(local(18, 7, 5), now)),
            (18, "07:05".into())
        );
        // A failed message's time has passed.
        assert_eq!(
            start(TimeDialog::moving(local(14, 7, 5), now)),
            (16, "16:00".into())
        );
    }

    /// GEL-260: the field starts and is read on the account's clock.
    #[test]
    fn a_twelve_hour_clock_is_read_and_written() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _clock = intl::clock_on_this_thread(intl::TimeFormat::H12);
        let now = local(16, 14, 20);
        let mut dialog = TimeDialog::new(now);
        assert_eq!(dialog.time, "4:00 pm");
        assert_eq!(dialog.picked(now), Ok(local(16, 16, 0)));
        dialog.time = "8:30".into();
        assert_eq!(dialog.picked(now), Err(Wrong::NoTime), "am or pm?");
        assert_eq!(
            Wrong::NoTime.text(Purpose::New),
            "Write the time like 8:00 pm."
        );
        dialog.time = "8:30PM".into();
        assert_eq!(dialog.picked(now), Ok(local(16, 20, 30)));
    }

    #[test]
    fn only_a_time_the_server_takes_is_picked() {
        let now = local(1, 12, 0);
        let mut dialog = TimeDialog::new(now);
        let mut pick = |day: u32, time: &str| {
            dialog.day = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
            dialog.time = time.into();
            dialog.picked(now)
        };
        assert_eq!(pick(1, "12:00"), Err(Wrong::TooSoon));
        assert_eq!(pick(1, "12:01"), Ok(local(1, 12, 1)));
        assert_eq!(pick(31, "12:00"), Ok(local(31, 12, 0)));
        assert_eq!(pick(31, "12:01"), Err(Wrong::TooLate));
        assert_eq!(pick(2, " 9:05 "), Ok(local(2, 9, 5)));
        // A reminder goes as far as a year.
        dialog = TimeDialog::reminding(None, now);
        dialog.day = NaiveDate::from_ymd_opt(2027, 12, 1).unwrap();
        assert!(dialog.picked(now).is_ok());
        dialog.day = NaiveDate::from_ymd_opt(2027, 12, 4).unwrap();
        assert_eq!(dialog.picked(now), Err(Wrong::TooLate));
        let mut pick = |day: u32, time: &str| {
            dialog.day = NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
            dialog.time = time.into();
            dialog.picked(now)
        };
        for none in ["", "9", "24:00", "12:60", "ab:cd"] {
            assert_eq!(pick(2, none), Err(Wrong::NoTime), "{none:?}");
        }
    }
}
