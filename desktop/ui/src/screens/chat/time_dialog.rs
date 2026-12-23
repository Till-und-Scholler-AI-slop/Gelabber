//! "Zeit einfügen" (GEL-338; components/TimeDialog.tsx): a day, a time of
//! day and how the message writes them.

use std::cell::Cell;

use chrono::{Local, NaiveDate, Timelike};
use egui::{Align, Layout, Ui, vec2};
use gelabber_i18n::{chat as texts, common};

use super::calendar;
use super::markdown::TimeStyle;
use super::suggest::Typed;
use super::time::{format_clock, format_moment};
use crate::screens::shell::overlays;
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Button, TextField};

pub struct TimeDialog {
    /// What the time takes the place of.
    pub typed: Typed,
    day: NaiveDate,
    clock: String,
    style: TimeStyle,
}

pub enum TimeOutcome {
    Open,
    Close,
    /// The time as a message holds it, `<t:1795287600:f>`.
    Insert(String),
}

impl TimeDialog {
    /// Starts with the next full hour.
    pub fn new(typed: Typed) -> Self {
        let at = Local::now() + chrono::Duration::hours(1);
        let at = at.with_minute(0).unwrap_or(at);
        Self {
            typed,
            day: at.date_naive(),
            clock: format_clock(at.to_utc()),
            style: TimeStyle::Date,
        }
    }

    /// The moment in Unix seconds; `None` while the time of day is not one.
    fn at(&self) -> Option<i64> {
        Some(calendar::instant(self.day, &self.clock)?.timestamp())
    }
}

pub fn show(ctx: &egui::Context, dialog: &mut TimeDialog) -> TimeOutcome {
    let (cancel, insert) = (Cell::new(false), Cell::new(false));
    let valid = Cell::new(dialog.at().is_some());
    let output = crate::widgets::Modal::new("insert-time", texts::time_insert()).show(
        ctx,
        |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = space::S3;
            calendar::show(ui, &mut dialog.day, NaiveDate::MIN..=NaiveDate::MAX);
            let error = dialog.at().is_none().then_some(texts::time_clock_invalid());
            let clock = TextField::new("insert-time-clock", &mut dialog.clock)
                .label(texts::time_clock())
                .hint(Some(texts::time_hint()))
                .error(error)
                .char_limit(8)
                .autofocus(true)
                .show(ui);
            insert.set(clock.submitted);
            styles(ui, dialog);
            valid.set(dialog.at().is_some());
        },
        Some(&mut |ui: &mut Ui| {
            let no = Button::new(common::cancel()).ghost();
            let yes = Button::new(texts::time_insert_button())
                .primary()
                .disabled(!valid.get());
            // As wide as the two: the dialog sets it at the right end.
            let width = no.natural_width(ui) + space::S2 + yes.natural_width(ui);
            ui.allocate_ui_with_layout(
                vec2(width, 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = space::S2;
                    cancel.set(ui.add(no).clicked());
                    if ui.add(yes).clicked() {
                        insert.set(true);
                    }
                },
            );
        }),
    );
    match dialog.at() {
        Some(at) if insert.get() => {
            TimeOutcome::Insert(format!("<t:{at}:{}>", dialog.style.mark()))
        }
        _ if output.close_requested || cancel.get() => TimeOutcome::Close,
        _ => TimeOutcome::Open,
    }
}

/// How the message writes it, each with what that reads like.
fn styles(ui: &mut Ui, dialog: &mut TimeDialog) {
    let color = Theme::of(ui.ctx()).c.text;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        text::label(ui, texts::time_style(), text::UI, color);
        for (style, label) in [
            (TimeStyle::Clock, texts::time_clock()),
            (TimeStyle::Date, texts::time_style_date()),
            (TimeStyle::Relative, texts::time_style_relative()),
        ] {
            let example = dialog
                .at()
                .map(|at| format_moment(at, style, chrono::Utc::now()));
            let checked = dialog.style == style;
            if overlays::notify::radio_card(ui, label, example.as_deref(), checked, false) {
                dialog.style = style;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use gelabber_i18n::Locale;

    use super::*;

    struct State {
        dialog: TimeDialog,
        inserted: Option<String>,
    }

    fn harness() -> Harness<'static, State> {
        let mut dialog = TimeDialog::new((0, "zeit".into()));
        dialog.day = NaiveDate::from_ymd_opt(2030, 11, 22).expect("a date");
        dialog.clock = "20:00".into();
        let state = State {
            dialog,
            inserted: None,
        };
        let mut harness = Harness::builder()
            .with_size(vec2(700.0, 800.0))
            .build_ui_state(
                |ui, state: &mut State| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::ensure(ui.ctx());
                    if let TimeOutcome::Insert(token) = show(ui.ctx(), &mut state.dialog) {
                        state.inserted = Some(token);
                    }
                },
                state,
            );
        harness.run_steps(4);
        harness
    }

    fn unix(month: u32, day: u32, hour: u32) -> i64 {
        Local
            .with_ymd_and_hms(2030, month, day, hour, 0, 0)
            .unwrap()
            .timestamp()
    }

    /// A day of the next month, a time of day and a style make the token.
    #[test]
    fn inserts_the_picked_time() {
        let _german = gelabber_i18n::on_this_thread(Locale::De);
        let mut harness = harness();
        harness.get_by_label("Nächster Monat").click();
        harness.run_steps(3);
        harness.get_by_label("Donnerstag, 5. Dezember 2030").click();
        harness.run_steps(3);
        harness
            .get_by_role_and_label(Role::RadioButton, "Abstand zu jetzt")
            .click();
        harness.run_steps(3);
        harness.get_by_label("Einfügen").click();
        harness.run_steps(3);
        assert_eq!(
            harness.state().inserted,
            Some(format!("<t:{}:R>", unix(12, 5, 20)))
        );
    }

    /// Date and time is the style to start with, the arrow keys move the
    /// picked day, and Enter in the time field inserts.
    #[test]
    fn the_keyboard_alone_inserts_a_time() {
        let _german = gelabber_i18n::on_this_thread(Locale::De);
        let mut harness = harness();
        harness.get_by_label("Freitag, 22. November 2030").focus();
        harness.run_steps(3);
        for key in [Key::ArrowDown, Key::ArrowRight, Key::ArrowRight] {
            harness.key_press(key);
            harness.run_steps(2);
        }
        harness
            .get_by_role_and_label(Role::TextInput, "Uhrzeit")
            .focus();
        harness.run_steps(2);
        harness.key_press(Key::Enter);
        harness.run_steps(2);
        assert_eq!(
            harness.state().inserted,
            Some(format!("<t:{}:f>", unix(12, 1, 20)))
        );
    }

    /// GEL-260: on a 12-hour clock the field starts with a time it takes,
    /// and asks for the half of the day when it is missing.
    #[test]
    fn a_twelve_hour_clock_needs_am_or_pm() {
        use gelabber_i18n::intl;
        let _german = gelabber_i18n::on_this_thread(Locale::De);
        let _clock = intl::clock_on_this_thread(intl::TimeFormat::H12);
        let started = TimeDialog::new((0, "zeit".into()));
        assert!(started.clock.ends_with('M'), "{}", started.clock);
        assert!(started.at().is_some());
        let mut harness = harness();
        harness.state_mut().dialog.clock = "8:00".into();
        harness.run_steps(2);
        let clock = harness.get_by_role_and_label(Role::TextInput, "Uhrzeit");
        assert_eq!(
            clock.accesskit_node().description().as_deref(),
            Some("Schreib die Uhrzeit wie 8:00 PM.")
        );
        harness.state_mut().dialog.clock = "8:00 PM".into();
        harness.run_steps(2);
        harness.get_by_label("Einfügen").click();
        harness.run_steps(2);
        assert_eq!(
            harness.state().inserted,
            Some(format!("<t:{}:f>", unix(11, 22, 20)))
        );
    }

    /// What is no time of day is not inserted.
    #[test]
    fn a_time_of_day_that_is_none_is_refused() {
        let _german = gelabber_i18n::on_this_thread(Locale::De);
        let mut harness = harness();
        harness.state_mut().dialog.clock = "25:00".into();
        harness.run_steps(2);
        let clock = harness.get_by_role_and_label(Role::TextInput, "Uhrzeit");
        assert_eq!(
            clock.accesskit_node().description().as_deref(),
            Some("Schreib die Uhrzeit wie 20:00.")
        );
        harness.get_by_label("Einfügen").click();
        harness.run_steps(2);
        assert_eq!(harness.state().inserted, None);
    }
}
