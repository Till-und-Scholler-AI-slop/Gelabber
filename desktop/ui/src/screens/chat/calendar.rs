//! Picking a day and a time of day (GEL-338, GEL-96): the month, and the
//! moment the two name.

use std::ops::RangeInclusive;

use chrono::{
    DateTime, Datelike, Days, Duration, Local, Months, NaiveDate, NaiveDateTime, TimeZone,
};
use egui::{EventFilter, Id, Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_i18n::{chat as texts, intl};

use crate::icons::Icon;
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::IconButton;

const DAY: f32 = 34.0;

/// The moment of `day` at `clock`, "20:00" or "8:00 pm"; `None` for no time
/// of day.
pub fn instant(day: NaiveDate, clock: &str) -> Option<DateTime<Local>> {
    let (hour, minute) = intl::parse_time(clock)?;
    on_the_clock(day.and_hms_opt(hour, minute, 0)?, &Local)
}

/// When the clock of `zone` shows `local`: the first of two when the clocks
/// go back, and an hour later when they skip it, as browsers read it.
pub fn on_the_clock<Tz: TimeZone>(local: NaiveDateTime, zone: &Tz) -> Option<DateTime<Tz>> {
    let skipped = || zone.from_local_datetime(&(local + Duration::hours(1)));
    zone.from_local_datetime(&local)
        .earliest()
        .or_else(|| skipped().earliest())
}

/// The days shown at once: a month, or the five weeks from the first one
/// that can be picked, which at the end of a month would else be nearly all
/// past.
#[derive(Clone, Copy, PartialEq)]
struct Page {
    from: NaiveDate,
    /// The first day after it.
    end: NaiveDate,
}

impl Page {
    fn first(open: &RangeInclusive<NaiveDate>) -> Option<Self> {
        let into = u64::from(open.start().weekday().num_days_from_monday());
        let from = open.start().checked_sub_days(Days::new(into))?;
        let end = from.checked_add_days(Days::new(35))?;
        Some(Self { from, end })
    }

    fn month(day: NaiveDate) -> Self {
        let from = day.with_day(1).unwrap_or(day);
        let end = from.checked_add_months(Months::new(1)).unwrap_or(day);
        Self { from, end }
    }

    fn holds(self, day: NaiveDate) -> bool {
        (self.from..self.end).contains(&day)
    }

    fn of(day: NaiveDate, open: &RangeInclusive<NaiveDate>) -> Self {
        let first = Self::first(open).filter(|first| first.holds(day));
        first.unwrap_or_else(|| Self::month(day))
    }

    /// "Januar 2027", or "Dezember – Januar 2027".
    fn title(self) -> String {
        let last = self.end.pred_opt().unwrap_or(self.from);
        let name = |day: NaiveDate| intl::month_name(day.month(), false);
        if self.from.month() == last.month() {
            return format!("{} {}", name(last), last.year());
        }
        format!("{} – {} {}", name(self.from), name(last), last.year())
    }
}

/// The days around `day`, which pick it, of those in `open`. The picked day
/// takes the focus: the arrow keys go to the days and weeks beside it.
/// Whether one was pressed.
pub fn show(ui: &mut Ui, day: &mut NaiveDate, open: RangeInclusive<NaiveDate>) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, 32.0), Sense::hover());
    // A press on a day leaves the page as it is.
    let remembered = ui.scope_id().with("calendar-page");
    let page = ui
        .data(|d| d.get_temp::<Page>(remembered))
        .filter(|page| page.holds(*day))
        .unwrap_or_else(|| Page::of(*day, &open));
    ui.data_mut(|d| d.insert_temp(remembered, page));
    let month = page.title();
    let title = Block::single(ui, &month, text::UI, c.text);
    let left = head.left() + (width - title.width()) / 2.0;
    let at = pos2(left, head.center().y - title.height() / 2.0);
    title.paint(ui.painter(), at);
    let named = ui.interact(head, ui.scope_id().with("month"), Sense::hover());
    crate::widgets::announce(&named, egui::Role::Label, &month);
    let first = page.from;
    let days: Vec<NaiveDate> = first.iter_days().take_while(|d| *d < page.end).collect();
    let button = |label, right: bool| {
        let x = if right {
            head.right() - 32.0
        } else {
            head.left()
        };
        let more = if right {
            days.last().is_some_and(|last| last < open.end())
        } else {
            first > *open.start()
        };
        IconButton::new(Icon::Chevron, label)
            .size(32.0)
            .disabled(!more)
            .turned(if right { 3 } else { 1 })
            .at(Rect::from_min_size(pos2(x, head.top()), Vec2::splat(32.0)))
    };
    let mut to = None;
    if ui
        .add(button(texts::time_previous_month(), false))
        .clicked()
    {
        to = day
            .checked_sub_months(Months::new(1))
            .map(|to| to.min(page.from.pred_opt().unwrap_or(to)));
    }
    if ui.add(button(texts::time_next_month(), true)).clicked() {
        to = day
            .checked_add_months(Months::new(1))
            .map(|to| to.max(page.end));
    }

    let lead = first.weekday().num_days_from_monday() as usize;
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
    let mut pressed = false;
    for (n, this) in days.iter().enumerate() {
        let (row, col) = ((lead + n) / 7, (lead + n) % 7);
        let center = pos2(
            grid.left() + (col as f32 + 0.5) * column,
            grid.top() + names + (row as f32 + 0.5) * DAY,
        );
        let cell = Rect::from_center_size(center, Vec2::splat(DAY - 2.0));
        let picked = this == day;
        let on = open.contains(this);
        let sense = match (picked, on) {
            (true, _) => Sense::click(),
            (false, true) => Sense::click() - Sense::FOCUSABLE,
            (false, false) => Sense::hover(),
        };
        // One id for the picked day, so the focus goes with it.
        let id = if picked {
            Id::unique("calendar-day")
        } else {
            ui.scope_id().with(("day", n))
        };
        let response = ui.interact(cell, id, sense);
        let name = format!(
            "{}, {}",
            intl::weekday_name(this.weekday().num_days_from_monday(), false),
            intl::format_date(&date_fields(*this), intl::DateStyle::Long)
        );
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, on, picked, &name));
        let hovered = on && response.hovered();
        if picked || hovered {
            let fill = if picked { c.selected } else { c.hover };
            ui.painter()
                .rect_filled(cell, corner(theme.radius.sm), fill);
        }
        let color = if on {
            c.text
        } else {
            c.subtle.gamma_multiply(0.55)
        };
        let number = Block::single(ui, &this.day().to_string(), text::UI, color);
        if *this == today {
            let under = pos2(cell.center().x, cell.bottom() - 5.0);
            ui.painter().circle_filled(under, 1.5, c.muted);
        }
        number.paint(ui.painter(), cell.center() - number.size() / 2.0);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            pressed = true;
            to = Some(*this);
        }
        if response.has_focus() {
            if crate::widgets::keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring(ui.painter(), cell, theme.radius.sm, &theme);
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
        *day = to.clamp(*open.start(), *open.end());
        ui.ctx().request_repaint();
    }
    pressed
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

pub fn date_fields(day: NaiveDate) -> intl::DateTime {
    intl::DateTime {
        year: day.year(),
        month: day.month(),
        day: day.day(),
        weekday: day.weekday().num_days_from_monday(),
        hour: 0,
        minute: 0,
    }
}
