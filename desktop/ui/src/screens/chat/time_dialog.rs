//! "Zeit einfügen" (GEL-338; components/TimeDialog.tsx): a day, a time of
//! day and how the message writes them.

use std::cell::Cell;

use chrono::{DateTime, Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone, Timelike};
use egui::{Align, EventFilter, Id, Key, Layout, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::{chat as texts, common, intl};

use super::markdown::TimeStyle;
use super::suggest::Typed;
use super::time::format_moment;
use crate::icons::Icon;
use crate::screens::shell::overlays;
use crate::text::{self, Block};
use crate::theme::{Theme, corner, space};
use crate::widgets::{Button, IconButton, TextField};

/// A day in the calendar.
const DAY: f32 = 34.0;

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
        Self {
            typed,
            day: at.date_naive(),
            clock: format!("{:02}:00", at.hour()),
            style: TimeStyle::Date,
        }
    }

    /// The moment in Unix seconds; `None` while the time of day is not one.
    fn at(&self) -> Option<i64> {
        let clock = NaiveTime::parse_from_str(self.clock.trim(), "%H:%M").ok()?;
        Some(instant(self.day.and_time(clock))?.timestamp())
    }
}

/// The moment a clock here shows `local`: the first of two when the clocks
/// go back, and an hour later when they skip it, as browsers read it.
fn instant(local: chrono::NaiveDateTime) -> Option<DateTime<Local>> {
    let skipped = || Local.from_local_datetime(&(local + chrono::Duration::hours(1)));
    Local
        .from_local_datetime(&local)
        .earliest()
        .or_else(|| skipped().earliest())
}

pub fn show(ctx: &egui::Context, dialog: &mut TimeDialog) -> TimeOutcome {
    let (cancel, insert) = (Cell::new(false), Cell::new(false));
    let valid = Cell::new(dialog.at().is_some());
    let output = crate::widgets::Modal::new("insert-time", texts::time_insert()).show(
        ctx,
        |ui: &mut Ui| {
            ui.spacing_mut().item_spacing.y = space::S3;
            calendar(ui, &mut dialog.day);
            let error = dialog.at().is_none().then_some(texts::time_clock_invalid());
            let clock = TextField::new("insert-time-clock", &mut dialog.clock)
                .label(texts::time_clock())
                .hint(Some(texts::time_hint()))
                .error(error)
                .char_limit(5)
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

/// The month around `day`, whose days pick it. The picked day takes the
/// focus: the arrow keys go to the days and weeks beside it.
fn calendar(ui: &mut Ui, day: &mut NaiveDate) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    let month = format!("{} {}", intl::month_name(day.month(), false), day.year());
    let title = Block::single(ui, &month, text::UI, c.text);
    let left = head.left() + (width - title.width()) / 2.0;
    let at = pos2(left, head.center().y - title.height() / 2.0);
    title.paint(ui.painter(), at);
    let named = ui.interact(head, ui.scope_id().with("month"), Sense::hover());
    crate::widgets::announce(&named, egui::Role::Label, &month);
    let button = |label, right: bool| {
        let x = if right {
            head.right() - 32.0
        } else {
            head.left()
        };
        IconButton::new(Icon::Chevron, label)
            .size(32.0)
            .turned(if right { 3 } else { 1 })
            .at(Rect::from_min_size(pos2(x, head.top()), Vec2::splat(32.0)))
    };
    let mut to = None;
    if ui
        .add(button(texts::time_previous_month(), false))
        .clicked()
    {
        to = day.checked_sub_months(Months::new(1));
    }
    if ui.add(button(texts::time_next_month(), true)).clicked() {
        to = day.checked_add_months(Months::new(1));
    }

    let first = day.with_day(1).unwrap_or(*day);
    let lead = first.weekday().num_days_from_monday() as usize;
    let days: Vec<NaiveDate> = first
        .iter_days()
        .take_while(|d| d.month() == first.month())
        .collect();
    let weeks = (lead + days.len()).div_ceil(7);
    let names = 20.0;
    let (grid, _) = ui.allocate_exact_size(vec2(width, names + weeks as f32 * DAY), Sense::hover());
    let column = width / 7.0;
    for n in 0..7 {
        let name = Block::single(ui, intl::weekday_name(n, true), text::META, c.muted);
        let center = grid.left() + (n as f32 + 0.5) * column;
        name.paint(ui.painter(), pos2(center - name.width() / 2.0, grid.top()));
    }
    let today = Local::now().date_naive();
    for (n, this) in days.iter().enumerate() {
        let (row, col) = ((lead + n) / 7, (lead + n) % 7);
        let center = pos2(
            grid.left() + (col as f32 + 0.5) * column,
            grid.top() + names + (row as f32 + 0.5) * DAY,
        );
        let cell = Rect::from_center_size(center, Vec2::splat(DAY - 2.0));
        let picked = this == day;
        let sense = if picked {
            Sense::click()
        } else {
            Sense::click() - Sense::FOCUSABLE
        };
        // One id for the picked day, so the focus goes with it.
        let id = if picked {
            Id::unique("insert-time-day")
        } else {
            ui.scope_id().with(("day", n))
        };
        let response = ui.interact(cell, id, sense);
        let name = format!(
            "{}, {}",
            intl::weekday_name(this.weekday().num_days_from_monday(), false),
            intl::format_date(&date_fields(*this), intl::DateStyle::Long)
        );
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, &name));
        let hovered = response.hovered();
        if picked || hovered {
            let fill = if picked { c.accent } else { c.hover };
            ui.painter()
                .rect_filled(cell, corner(theme.radius.md), fill);
        }
        let color = match (picked, *this == today) {
            (true, _) => c.accent_ink,
            (false, true) => c.accent_text,
            (false, false) => c.text,
        };
        let number = Block::single(ui, &this.day().to_string(), text::UI, color);
        number.paint(ui.painter(), cell.center() - number.size() / 2.0);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            to = Some(*this);
        }
        if response.has_focus() {
            if crate::widgets::keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring(ui.painter(), cell, theme.radius.md, &theme);
            }
            let arrows = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
            to = to.or_else(|| arrow_key(ui, *this));
        }
    }
    if let Some(to) = to {
        *day = to;
        ui.ctx().request_repaint();
    }
}

/// The day an arrow key goes to from `day`.
fn arrow_key(ui: &Ui, day: NaiveDate) -> Option<NaiveDate> {
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    if pressed(Key::ArrowLeft) {
        day.checked_sub_days(Days::new(1))
    } else if pressed(Key::ArrowRight) {
        day.checked_add_days(Days::new(1))
    } else if pressed(Key::ArrowUp) {
        day.checked_sub_days(Days::new(7))
    } else if pressed(Key::ArrowDown) {
        day.checked_add_days(Days::new(7))
    } else {
        None
    }
}

fn date_fields(day: NaiveDate) -> intl::DateTime {
    intl::DateTime {
        year: day.year(),
        month: day.month(),
        day: day.day(),
        weekday: day.weekday().num_days_from_monday(),
        hour: 0,
        minute: 0,
    }
}

#[cfg(test)]
mod tests {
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
