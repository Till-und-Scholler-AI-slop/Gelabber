//! Locale-bound formatting in the interface's language, as
//! web/src/i18n/format.ts does it with `Intl` in `de-DE` and `en-GB`:
//! dates, times, relative times and numbers. Every date, time and number
//! people read goes through here instead of spelling out a language
//! itself. Names sort by `gelabber_client::store::collation_key`.
//!
//! The functions take the calendar fields, not a time type, so this crate
//! stays without dependencies; the caller converts to local time first.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::{Locale, get};

/// The clock the account reads times of day on (GEL-260).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimeFormat {
    /// As the language has it: 24 hours in both.
    #[default]
    Auto,
    H12,
    H23,
}

impl TimeFormat {
    pub const ALL: [TimeFormat; 3] = [TimeFormat::Auto, TimeFormat::H12, TimeFormat::H23];

    /// As `users.time_format` and the `tf` frame write it.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|format| format.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::H12 => "h12",
            Self::H23 => "h23",
        }
    }
}

static CLOCK: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static THREAD_CLOCK: Cell<Option<TimeFormat>> = const { Cell::new(None) };
}

/// The clock the interface writes times on right now.
pub fn time_format() -> TimeFormat {
    THREAD_CLOCK
        .with(Cell::get)
        .unwrap_or_else(|| TimeFormat::ALL[usize::from(CLOCK.load(Ordering::Relaxed))])
}

/// Writes times on another clock from the next frame on.
pub fn set_time_format(format: TimeFormat) {
    if THREAD_CLOCK.with(Cell::get).is_some() {
        THREAD_CLOCK.with(|t| t.set(Some(format)));
    } else {
        CLOCK.store(format as u8, Ordering::Relaxed);
    }
}

/// Gives the calling thread a clock of its own until the guard drops, as
/// [`crate::on_this_thread`] does with the language.
#[cfg(any(test, feature = "testing"))]
pub fn clock_on_this_thread(format: TimeFormat) -> ThreadClock {
    let previous = THREAD_CLOCK.with(|t| t.replace(Some(format)));
    ThreadClock { previous }
}

/// See [`clock_on_this_thread`].
#[cfg(any(test, feature = "testing"))]
#[must_use = "the thread's own clock ends when this drops"]
pub struct ThreadClock {
    previous: Option<TimeFormat>,
}

#[cfg(any(test, feature = "testing"))]
impl Drop for ThreadClock {
    fn drop(&mut self) {
        THREAD_CLOCK.with(|t| t.set(self.previous));
    }
}

/// A local date and time, as the caller's calendar has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DateTime {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    /// 0 for Monday to 6 for Sunday.
    pub weekday: u32,
    pub hour: u32,
    pub minute: u32,
}

/// The `Intl.DateTimeFormat` options the web uses for a date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateStyle {
    /// `formatDate`'s default (`day: numeric, month: long, year: numeric`):
    /// "5. November 2026" / "5 November 2026".
    Long,
    /// `dateStyle: "medium"`: "05.11.2026" / "5 Nov 2026".
    Medium,
    /// `dateStyle: "full"`: "Donnerstag, 5. November 2026" /
    /// "Thursday, 5 November 2026".
    Full,
    /// `day: "2-digit", month: "2-digit"`: "05.11." / "05/11".
    DayMonth,
}

const MONTHS_DE: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_SHORT_DE: [&str; 12] = [
    "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez.",
];
const MONTHS_SHORT_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
];
const WEEKDAYS_DE: [&str; 7] = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];
const WEEKDAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const WEEKDAYS_SHORT_DE: [&str; 7] = ["Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa.", "So."];
const WEEKDAYS_SHORT_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// `month: "long"` (`short`: `month: "short"`), 1 to 12.
pub fn month_name(month: u32, short: bool) -> &'static str {
    let i = (month.clamp(1, 12) - 1) as usize;
    match (get(), short) {
        (Locale::De, false) => MONTHS_DE[i],
        (Locale::De, true) => MONTHS_SHORT_DE[i],
        (Locale::En, false) => MONTHS_EN[i],
        (Locale::En, true) => MONTHS_SHORT_EN[i],
    }
}

/// `weekday: "long"` (`short`: `weekday: "short"`), 0 for Monday.
pub fn weekday_name(weekday: u32, short: bool) -> &'static str {
    let i = weekday.min(6) as usize;
    match (get(), short) {
        (Locale::De, false) => WEEKDAYS_DE[i],
        (Locale::De, true) => WEEKDAYS_SHORT_DE[i],
        (Locale::En, false) => WEEKDAYS_EN[i],
        (Locale::En, true) => WEEKDAYS_SHORT_EN[i],
    }
}

/// `formatDate`: a date without the time.
pub fn format_date(at: &DateTime, style: DateStyle) -> String {
    let (day, month, year) = (at.day, at.month, at.year);
    match (get(), style) {
        (Locale::De, DateStyle::Long) => format!("{day}. {} {year}", month_name(month, false)),
        (Locale::En, DateStyle::Long) => format!("{day} {} {year}", month_name(month, false)),
        (Locale::De, DateStyle::Medium) => format!("{day:02}.{month:02}.{year}"),
        (Locale::En, DateStyle::Medium) => format!("{day} {} {year}", month_name(month, true)),
        (Locale::De, DateStyle::DayMonth) => format!("{day:02}.{month:02}."),
        (Locale::En, DateStyle::DayMonth) => format!("{day:02}/{month:02}"),
        (Locale::De, DateStyle::Full) => format!(
            "{}, {day}. {} {year}",
            weekday_name(at.weekday, false),
            month_name(month, false)
        ),
        (Locale::En, DateStyle::Full) => format!(
            "{}, {day} {} {year}",
            weekday_name(at.weekday, false),
            month_name(month, false)
        ),
    }
}

/// `formatTime`'s default (`hour` and `minute` 2-digit): "14:30", on a
/// 12-hour clock "2:30 PM" / "2:30 pm".
pub fn format_time(at: &DateTime) -> String {
    if time_format() != TimeFormat::H12 {
        return format!("{:02}:{:02}", at.hour, at.minute);
    }
    let half = match (get(), at.hour < 12) {
        (Locale::De, true) => "AM",
        (Locale::De, false) => "PM",
        (Locale::En, true) => "am",
        (Locale::En, false) => "pm",
    };
    format!("{}:{:02} {half}", (at.hour + 11) % 12 + 1, at.minute)
}

/// `formatOClock`, a time of day within a sentence: "14:30 Uhr", on a
/// 12-hour clock "2:30 PM" ("14:30" and "2:30 pm" in English).
pub fn format_o_clock(at: &DateTime) -> String {
    let time = format_time(at);
    match (get(), time_format()) {
        (Locale::De, TimeFormat::Auto | TimeFormat::H23) => format!("{time} Uhr"),
        _ => time,
    }
}

/// The hour (0 to 23) and minute somebody typed: "20:00" or "8:00 pm". On a
/// 12-hour clock "8:00" alone may mean either half of the day, so it is no
/// time there.
pub fn parse_time(text: &str) -> Option<(u32, u32)> {
    let text = text.trim().to_ascii_lowercase();
    let (clock, half) = match (text.strip_suffix("am"), text.strip_suffix("pm")) {
        (Some(clock), _) => (clock.trim_end(), Some(0)),
        (_, Some(clock)) => (clock.trim_end(), Some(12)),
        _ => (text.as_str(), None),
    };
    let number = |digits: &str| {
        let plain = matches!(digits.len(), 1 | 2) && digits.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| digits.parse::<u32>().ok()).flatten()
    };
    let (hour, minute) = clock.split_once(':')?;
    let (hour, minute) = (number(hour)?, number(minute).filter(|m| *m < 60)?);
    let hour = match half {
        Some(half) => (1..=12).contains(&hour).then_some(hour % 12 + half)?,
        None if time_format() == TimeFormat::H12 && (1..=12).contains(&hour) => return None,
        None => Some(hour).filter(|h| *h < 24)?,
    };
    Some((hour, minute))
}

/// The units of `Intl.RelativeTimeFormat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Second,
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

impl Unit {
    /// German one/other in the dative ("in 3 Tagen", "vor 1 Tag"), English
    /// one/other.
    fn words(self, locale: Locale) -> (&'static str, &'static str) {
        match (locale, self) {
            (Locale::De, Self::Second) => ("Sekunde", "Sekunden"),
            (Locale::De, Self::Minute) => ("Minute", "Minuten"),
            (Locale::De, Self::Hour) => ("Stunde", "Stunden"),
            (Locale::De, Self::Day) => ("Tag", "Tagen"),
            (Locale::De, Self::Week) => ("Woche", "Wochen"),
            (Locale::De, Self::Month) => ("Monat", "Monaten"),
            (Locale::De, Self::Year) => ("Jahr", "Jahren"),
            (Locale::En, Self::Second) => ("second", "seconds"),
            (Locale::En, Self::Minute) => ("minute", "minutes"),
            (Locale::En, Self::Hour) => ("hour", "hours"),
            (Locale::En, Self::Day) => ("day", "days"),
            (Locale::En, Self::Week) => ("week", "weeks"),
            (Locale::En, Self::Month) => ("month", "months"),
            (Locale::En, Self::Year) => ("year", "years"),
        }
    }
}

/// `formatRelative` with `numeric: "always"`: "in 3 Tagen" / "in 3 days",
/// "vor 1 Stunde" / "1 hour ago".
pub fn format_relative(value: i64, unit: Unit) -> String {
    let locale = get();
    let n = value.unsigned_abs();
    let (one, other) = unit.words(locale);
    let amount = format!(
        "{} {}",
        format_number(n as f64, 0, 0),
        crate::plural(n, one, other)
    );
    match (locale, value < 0) {
        (Locale::De, false) => format!("in {amount}"),
        (Locale::De, true) => format!("vor {amount}"),
        (Locale::En, false) => format!("in {amount}"),
        (Locale::En, true) => format!("{amount} ago"),
    }
}

/// A count in a text, grouped as the web's catalogs format a `{count}`:
/// "3.963" / "3,963".
pub fn count(count: u64) -> String {
    let group = match get() {
        Locale::De => '.',
        Locale::En => ',',
    };
    let digits = count.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(group);
        }
        out.push(digit);
    }
    out
}

/// Names joined as `Intl.ListFormat` joins a conjunction: "A, B und C" /
/// "A, B, and C"; two as "A und B" / "A and B".
pub fn and_list<S: AsRef<str>>(names: &[S]) -> String {
    let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
    let (and, serial) = match get() {
        Locale::De => (" und ", " und "),
        Locale::En => (" and ", ", and "),
    };
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a}{and}{b}"),
        [rest @ .., last] => format!("{}{serial}{last}", rest.join(", ")),
    }
}

/// `formatNumber` with `minimumFractionDigits` and
/// `maximumFractionDigits`: "1.234,5" / "1,234.5". Rounds half away from
/// zero, as `Intl` does.
pub fn format_number(value: f64, min_fraction: usize, max_fraction: usize) -> String {
    let max_fraction = max_fraction.max(min_fraction);
    let (group, decimal) = match get() {
        Locale::De => ('.', ','),
        Locale::En => (',', '.'),
    };
    if !value.is_finite() {
        return value.to_string();
    }
    let (whole, fraction) = round_decimal(&value.abs().to_string(), max_fraction);
    let whole = whole.as_str();
    let mut fraction = fraction.trim_end_matches('0').to_owned();
    while fraction.len() < min_fraction {
        fraction.push('0');
    }
    let mut out = String::new();
    // A negative number that rounds to zero stays "-0", as in `Intl`.
    if value < 0.0 {
        out.push('-');
    }
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(group);
        }
        out.push(digit);
    }
    if !fraction.is_empty() {
        out.push(decimal);
        out.push_str(&fraction);
    }
    out
}

/// Rounds a plain decimal (`f64`'s shortest `Display`, never an exponent)
/// to `places` fraction digits, half away from zero on the digits as
/// written, as `Intl` does: 1.15 is 1.2, though the float is a hair below.
fn round_decimal(text: &str, places: usize) -> (String, String) {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let up = fraction.as_bytes().get(places).is_some_and(|d| *d >= b'5');
    let mut digits: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(places))
        .collect();
    if up {
        let mut carry = true;
        for d in digits.iter_mut().rev() {
            if *d == b'9' {
                *d = b'0';
            } else {
                *d += 1;
                carry = false;
                break;
            }
        }
        if carry {
            digits.insert(0, b'1');
        }
    }
    let split = digits.len() - places;
    let fraction = String::from_utf8(digits.split_off(split)).unwrap_or_default();
    (String::from_utf8(digits).unwrap_or_default(), fraction)
}

/// `formatRelative` with `numeric: "auto"`: "gestern", "letzten Monat",
/// "in dieser Minute" where `Intl` has a word, otherwise as
/// [`format_relative`].
pub fn format_relative_auto(value: i64, unit: Unit) -> String {
    let word = match (get(), unit, value) {
        (Locale::De, Unit::Minute, 0) => "in dieser Minute",
        (Locale::De, Unit::Hour, 0) => "in dieser Stunde",
        (Locale::De, Unit::Day, -2) => "vorgestern",
        (Locale::De, Unit::Day, -1) => "gestern",
        (Locale::De, Unit::Day, 0) => "heute",
        (Locale::De, Unit::Day, 1) => "morgen",
        (Locale::De, Unit::Day, 2) => "übermorgen",
        (Locale::De, Unit::Month, -1) => "letzten Monat",
        (Locale::De, Unit::Month, 0) => "diesen Monat",
        (Locale::De, Unit::Month, 1) => "nächsten Monat",
        (Locale::De, Unit::Year, -1) => "letztes Jahr",
        (Locale::De, Unit::Year, 0) => "dieses Jahr",
        (Locale::De, Unit::Year, 1) => "nächstes Jahr",
        (Locale::En, Unit::Minute, 0) => "this minute",
        (Locale::En, Unit::Hour, 0) => "this hour",
        (Locale::En, Unit::Day, -1) => "yesterday",
        (Locale::En, Unit::Day, 0) => "today",
        (Locale::En, Unit::Day, 1) => "tomorrow",
        (Locale::En, Unit::Month, -1) => "last month",
        (Locale::En, Unit::Month, 0) => "this month",
        (Locale::En, Unit::Month, 1) => "next month",
        (Locale::En, Unit::Year, -1) => "last year",
        (Locale::En, Unit::Year, 0) => "this year",
        (Locale::En, Unit::Year, 1) => "next year",
        _ => return format_relative(value, unit),
    };
    word.to_owned()
}

/// `formatFromNow` (i18n/format.ts): how long ago or until when, `diff_ms`
/// from now and `days` midnights away, in the first unit whose rounded count
/// stays below the next: "vor 5 Minuten", "gestern", "in 3 Tagen".
pub fn format_when(diff_ms: i64, days: i64) -> String {
    const MINUTE: f64 = 60_000.0;
    const HOUR: f64 = 60.0 * MINUTE;
    const DAY: f64 = 24.0 * HOUR;
    // `Math.round`: halves go up.
    let round = |x: f64| (x + 0.5).floor() as i64;
    let diff = diff_ms as f64;
    let steps = [
        (round(diff / MINUTE), 60, Unit::Minute),
        (round(diff / HOUR), 24, Unit::Hour),
        (days, 31, Unit::Day),
        (round(diff / (30.0 * DAY)), 12, Unit::Month),
    ];
    for (count, below, unit) in steps {
        if count.abs() < below {
            return format_relative_auto(count, unit);
        }
    }
    format_relative_auto(round(diff / (365.0 * DAY)), Unit::Year)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_this_thread;

    const THURSDAY: DateTime = DateTime {
        year: 2026,
        month: 11,
        day: 5,
        weekday: 3,
        hour: 9,
        minute: 7,
    };

    /// GEL-92: role names in a sentence, as `Intl.ListFormat` joins them.
    #[test]
    fn names_join_as_a_list() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(and_list::<&str>(&[]), "");
        assert_eq!(and_list(&["A"]), "A");
        assert_eq!(and_list(&["A", "B"]), "A und B");
        assert_eq!(and_list(&["A", "B", "C"]), "A, B und C");
        drop(_de);
        let _en = on_this_thread(Locale::En);
        assert_eq!(and_list(&["A", "B"]), "A and B");
        assert_eq!(and_list(&["A", "B", "C"]), "A, B, and C");
    }

    #[test]
    fn dates_as_de_de_and_en_gb_write_them() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(format_date(&THURSDAY, DateStyle::Long), "5. November 2026");
        assert_eq!(format_date(&THURSDAY, DateStyle::Medium), "05.11.2026");
        assert_eq!(
            format_date(&THURSDAY, DateStyle::Full),
            "Donnerstag, 5. November 2026"
        );
        assert_eq!(format_time(&THURSDAY), "09:07");
        assert_eq!(month_name(3, true), "März");
        assert_eq!(weekday_name(2, true), "Mi.");
        let _en = on_this_thread(Locale::En);
        assert_eq!(format_date(&THURSDAY, DateStyle::Long), "5 November 2026");
        assert_eq!(format_date(&THURSDAY, DateStyle::Medium), "5 Nov 2026");
        assert_eq!(
            format_date(&THURSDAY, DateStyle::Full),
            "Thursday, 5 November 2026"
        );
        assert_eq!(format_time(&THURSDAY), "09:07");
        assert_eq!(month_name(9, true), "Sept");
    }

    /// GEL-260: the cases of i18n/format.test.ts.
    #[test]
    fn times_are_written_on_the_account_s_clock() {
        let at = |hour, minute| DateTime {
            hour,
            minute,
            ..THURSDAY
        };
        let _clock = clock_on_this_thread(TimeFormat::Auto);
        for (locale, format, times) in [
            (
                Locale::De,
                TimeFormat::Auto,
                ["14:30", "00:05", "14:30 Uhr"],
            ),
            (Locale::De, TimeFormat::H23, ["14:30", "00:05", "14:30 Uhr"]),
            (
                Locale::De,
                TimeFormat::H12,
                ["2:30 PM", "12:05 AM", "2:30 PM"],
            ),
            (Locale::En, TimeFormat::Auto, ["14:30", "00:05", "14:30"]),
            (Locale::En, TimeFormat::H23, ["14:30", "00:05", "14:30"]),
            (
                Locale::En,
                TimeFormat::H12,
                ["2:30 pm", "12:05 am", "2:30 pm"],
            ),
        ] {
            let _locale = on_this_thread(locale);
            set_time_format(format);
            let (afternoon, night) = (at(14, 30), at(0, 5));
            assert_eq!(
                [
                    format_time(&afternoon),
                    format_time(&night),
                    format_o_clock(&afternoon)
                ],
                times,
                "{locale:?} {format:?}"
            );
            assert_eq!(TimeFormat::parse(format.as_str()), Some(format));
        }
        assert_eq!(TimeFormat::parse("24"), None);
    }

    /// Whatever [`format_time`] writes can be typed back.
    #[test]
    fn a_typed_time_is_read_on_either_clock() {
        let _clock = clock_on_this_thread(TimeFormat::Auto);
        for format in TimeFormat::ALL {
            set_time_format(format);
            for minutes in 0..24 * 60 {
                let (hour, minute) = (minutes / 60, minutes % 60);
                let at = DateTime {
                    hour,
                    minute,
                    ..THURSDAY
                };
                assert_eq!(parse_time(&format_time(&at)), Some((hour, minute)));
            }
            for (typed, read) in [
                (" 8:05 PM ", Some((20, 5))),
                ("12:00am", Some((0, 0))),
                ("20:00", Some((20, 0))),
                ("13:00 pm", None),
                ("0:30 am", None),
                ("24:00", None),
                ("12:60", None),
                ("8", None),
                ("pm", None),
                ("+8:00", None),
                ("", None),
            ] {
                assert_eq!(parse_time(typed), read, "{typed:?} {format:?}");
            }
        }
        set_time_format(TimeFormat::H12);
        assert_eq!(parse_time("8:00"), None);
        set_time_format(TimeFormat::H23);
        assert_eq!(parse_time("8:00"), Some((8, 0)));
    }

    #[test]
    fn relative_times_count_both_ways() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(format_relative(3, Unit::Day), "in 3 Tagen");
        assert_eq!(format_relative(1, Unit::Day), "in 1 Tag");
        assert_eq!(format_relative(-1, Unit::Hour), "vor 1 Stunde");
        assert_eq!(format_relative(2, Unit::Month), "in 2 Monaten");
        let _en = on_this_thread(Locale::En);
        assert_eq!(format_relative(3, Unit::Day), "in 3 days");
        assert_eq!(format_relative(1, Unit::Week), "in 1 week");
        assert_eq!(format_relative(-2, Unit::Minute), "2 minutes ago");
    }

    #[test]
    fn numbers_group_and_round_by_language() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(format_number(1234.5, 0, 1), "1.234,5");
        assert_eq!(format_number(1234567.0, 0, 0), "1.234.567");
        assert_eq!(format_number(0.25, 0, 1), "0,3");
        assert_eq!(format_number(2.0, 1, 1), "2,0");
        assert_eq!(format_number(-3.04, 0, 1), "-3");
        assert_eq!(format_number(-0.01, 0, 1), "-0");
        let _en = on_this_thread(Locale::En);
        assert_eq!(format_number(1234.5, 0, 1), "1,234.5");
        assert_eq!(format_number(999.0, 0, 2), "999");
        assert_eq!(format_number(12.346, 2, 2), "12.35");
        // Halves round on the decimal digits, not on the float's.
        assert_eq!(format_number(1.15, 0, 1), "1.2");
        assert_eq!(format_number(0.35, 0, 1), "0.4");
        assert_eq!(format_number(0.145, 0, 2), "0.15");
        assert_eq!(format_number(1.005, 0, 2), "1.01");
        assert_eq!(format_number(2.675, 0, 2), "2.68");
        assert_eq!(format_number(999.96, 0, 1), "1,000");
        assert_eq!(format_number(1_150_000.0, 0, 0), "1,150,000");
    }

    /// Counts are grouped by thousands, as `Intl.NumberFormat` does for
    /// the web's `{count}`.
    #[test]
    fn counts_group_by_thousands() {
        let _de = on_this_thread(Locale::De);
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(3963), "3.963");
        assert_eq!(count(1_234_567), "1.234.567");
        assert_eq!(crate::emoji::picker_found(3963), "3.963 Emojis gefunden");
        assert_eq!(crate::emoji::picker_found(12), "12 Emojis gefunden");
        assert_eq!(
            crate::chat::composer_chars_left(1200),
            "1.200 Zeichen übrig"
        );
        assert_eq!(crate::servers::overview_more(1500), "1.500 weitere");
        assert_eq!(
            crate::server_settings::members_title(1500),
            "Mitglieder (1.500)"
        );
        let _en = on_this_thread(Locale::En);
        assert_eq!(count(3963), "3,963");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(crate::emoji::picker_found(3963), "3,963 emoji found");
        assert_eq!(
            crate::chat::composer_chars_over(1200),
            "1,200 characters too many"
        );
        assert_eq!(crate::auth::invite_members(1), "1 member");
    }

    /// The cases of operator/format.test.ts `formatFromNow`.
    #[test]
    fn when_in_words() {
        const MIN: i64 = 60_000;
        const DAY: i64 = 24 * 60 * MIN;
        assert_eq!(format_when(-10_000, 0), "in dieser Minute");
        assert_eq!(format_when(-5 * MIN, 0), "vor 5 Minuten");
        assert_eq!(format_when(-2 * 60 * MIN, 0), "vor 2 Stunden");
        assert_eq!(format_when(-DAY, -1), "gestern");
        assert_eq!(format_when(-2 * DAY, -2), "vorgestern");
        assert_eq!(format_when(7 * DAY, 7), "in 7 Tagen");
        assert_eq!(format_when(-40 * DAY, -40), "letzten Monat");
        assert_eq!(format_when(-400 * DAY, -400), "letztes Jahr");
        let _english = on_this_thread(Locale::En);
        assert_eq!(format_when(-10_000, 0), "this minute");
        assert_eq!(format_when(-5 * MIN, 0), "5 minutes ago");
        assert_eq!(format_when(-DAY, -1), "yesterday");
        assert_eq!(format_when(-2 * DAY, -2), "2 days ago");
    }
}
