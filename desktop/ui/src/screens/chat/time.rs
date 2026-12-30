//! Timestamps of the message list in local time and the interface's
//! language, as web/src/components/messageTime.ts formats them with `Intl`
//! (de-DE / en-GB, through `gelabber_i18n::intl`).

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike, Utc};
use gelabber_i18n::{Locale, chat as texts, intl};

use super::markdown::TimeStyle;

fn local(at: DateTime<Utc>) -> DateTime<Local> {
    at.with_timezone(&Local)
}

fn day_key(at: DateTime<Local>) -> (i32, u32, u32) {
    (at.year(), at.month(), at.day())
}

pub fn fields<Tz: TimeZone>(at: DateTime<Tz>) -> intl::DateTime {
    intl::DateTime {
        year: at.year(),
        month: at.month(),
        day: at.day(),
        weekday: at.weekday().num_days_from_monday(),
        hour: at.hour(),
        minute: at.minute(),
    }
}

/// [`fields`] in this device's time zone.
pub fn local_fields(at: DateTime<Utc>) -> intl::DateTime {
    fields(local(at))
}

/// The calendar day before `now`, which a clock change makes 23 or 25 hours
/// long.
fn is_yesterday(at: DateTime<Local>, now: DateTime<Local>) -> bool {
    Some(at.date_naive()) == now.date_naive().pred_opt()
}

/// A new local calendar day starts between `previous` and `at`.
pub fn day_break(previous: Option<DateTime<Utc>>, at: DateTime<Utc>) -> bool {
    previous.is_none_or(|p| day_key(local(p)) != day_key(local(at)))
}

/// `weekday: long, day: numeric, month: long` (and `year` when asked).
fn long_date(at: DateTime<Local>, year: bool) -> String {
    if year {
        return intl::format_date(&fields(at), intl::DateStyle::Full);
    }
    let weekday = intl::weekday_name(at.weekday().num_days_from_monday(), false);
    let month = intl::month_name(at.month(), false);
    match gelabber_i18n::get() {
        Locale::De => format!("{weekday}, {}. {month}", at.day()),
        Locale::En => format!("{weekday} {} {month}", at.day()),
    }
}

/// "1. März 2026": the day of a page (`YYYY-MM-DD`), which has no time
/// zone and is the same for every reader.
pub fn page_day(day: &str) -> Option<String> {
    let day = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let fields = super::calendar::date_fields(day);
    Some(intl::format_date(&fields, intl::DateStyle::Long))
}

/// "Heute", "Gestern", "Mittwoch, 21. Oktober", "Dienstag, 4. März 2025".
pub fn day_label(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (at, now) = (local(at), local(now));
    if day_key(at) == day_key(now) {
        return texts::day_today().into();
    }
    if is_yesterday(at, now) {
        return texts::day_yesterday().into();
    }
    long_date(at, at.year() != now.year())
}

/// "14:02" today, "21.10., 14:02" on another day of this year and
/// "21.10.2025, 14:02" before it (in English "21/10, 14:02" and
/// "21/10/2025, 14:02"): the message list and search hits.
pub fn format_when(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (at, now) = (local(at), local(now));
    let clock = format_clock_local(at);
    if day_key(at) == day_key(now) {
        return clock;
    }
    let (day, month) = (at.day(), at.month());
    match (gelabber_i18n::get(), at.year() == now.year()) {
        (Locale::De, true) => format!("{day:02}.{month:02}., {clock}"),
        (Locale::De, false) => format!("{day:02}.{month:02}.{}, {clock}", at.year()),
        (Locale::En, true) => format!("{day:02}/{month:02}, {clock}"),
        (Locale::En, false) => format!("{day:02}/{month:02}/{}, {clock}", at.year()),
    }
}

/// A DM row's time of its last message (GEL-279): "14:32" today,
/// "Gestern", "12.11." earlier this year and "12.11.25" before it (in
/// English "Yesterday", "12/11" and "12/11/25").
pub fn format_list_time(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (at, now) = (local(at), local(now));
    if day_key(at) == day_key(now) {
        return format_clock_local(at);
    }
    if is_yesterday(at, now) {
        return texts::day_yesterday().into();
    }
    let (day, month, year) = (at.day(), at.month(), at.year() % 100);
    match (gelabber_i18n::get(), at.year() == now.year()) {
        (Locale::De, true) => format!("{day:02}.{month:02}."),
        (Locale::De, false) => format!("{day:02}.{month:02}.{year:02}"),
        (Locale::En, true) => format!("{day:02}/{month:02}"),
        (Locale::En, false) => format!("{day:02}/{month:02}/{year:02}"),
    }
}

fn format_clock_local(at: DateTime<Local>) -> String {
    intl::format_time(&fields(at))
}

/// "14:02", beside a grouped message.
pub fn format_clock(at: DateTime<Utc>) -> String {
    format_clock_local(local(at))
}

/// "14:02 Uhr", within a sentence.
pub fn format_o_clock(at: DateTime<Utc>) -> String {
    intl::format_o_clock(&fields(local(at)))
}

/// `formatSendAt`, when something to come happens: "Heute, 14:02",
/// "Morgen, 09:00", "Mo., 21. Dez., 09:00".
pub fn format_ahead(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let (day, today) = (local(at).date_naive(), local(now).date_naive());
    if day == today {
        format!("{}, {}", texts::day_today(), format_clock(at))
    } else if Some(day) == today.succ_opt() {
        format!("{}, {}", texts::day_tomorrow(), format_clock(at))
    } else {
        format_moment(at.timestamp(), TimeStyle::Date, now)
    }
}

/// "Mittwoch, 21. Oktober 2026 um 14:02", for tooltips.
pub fn format_full(at: DateTime<Utc>) -> String {
    let at = local(at);
    texts::time_full(&long_date(at, true), &format_clock_local(at))
}

/// `formatFromNow`: "vor 5 Minuten", "morgen", "in 3 Tagen".
pub fn format_from_now(at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let days = local(at).date_naive() - local(now).date_naive();
    intl::format_when((at - now).num_milliseconds(), days.num_days())
}

/// How long [`format_from_now`] stays as it is at `now`, leaving out its days,
/// which change at midnight.
fn from_now_holds(at: DateTime<Utc>, now: DateTime<Utc>) -> std::time::Duration {
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    let left = (at - now).num_milliseconds();
    // Halves round up, so a count goes down half a unit below itself.
    let unit = |unit: i64| (left + unit / 2).rem_euclid(unit) + 1;
    let hours_end = left - (HOUR - MINUTE / 2) + 1;
    let holds = if (left + MINUTE / 2).div_euclid(MINUTE).abs() < 60 {
        unit(MINUTE)
    } else if hours_end > 0 {
        unit(HOUR).min(hours_end)
    } else {
        unit(HOUR)
    };
    std::time::Duration::from_millis(holds.unsigned_abs())
}

/// [`format_from_now`] on screen: asks for the frame in which it changes.
pub fn show_from_now(ctx: &egui::Context, at: DateTime<Utc>, now: DateTime<Utc>) -> String {
    ctx.request_repaint_after(from_now_holds(at, now));
    format_from_now(at, now)
}

/// `formatMoment`: a time written into a message (GEL-338), `at` in Unix
/// seconds: "20:00", "Fr., 20. Nov., 20:00" (with the year outside this
/// one) or "in 2 Stunden".
pub fn format_moment(at: i64, style: TimeStyle, now: DateTime<Utc>) -> String {
    let Some(moment) = DateTime::from_timestamp(at, 0) else {
        return String::new();
    };
    let local = local(moment);
    match style {
        TimeStyle::Clock => format_clock_local(local),
        TimeStyle::Relative => format_from_now(moment, now),
        TimeStyle::Date => {
            let weekday = intl::weekday_name(local.weekday().num_days_from_monday(), true);
            let month = intl::month_name(local.month(), true);
            let (day, year) = (local.day(), local.year());
            let date = match (gelabber_i18n::get(), year == self::local(now).year()) {
                (Locale::De, true) => format!("{weekday}, {day}. {month}"),
                (Locale::De, false) => format!("{weekday}, {day}. {month} {year}"),
                (Locale::En, true) => format!("{weekday} {day} {month}"),
                (Locale::En, false) => format!("{weekday}, {day} {month} {year}"),
            };
            format!("{date}, {}", format_clock_local(local))
        }
    }
}

/// `formatMomentFull`: "Freitag, 20. November 2026 um 20:00 GMT+1", a
/// moment with its time zone.
pub fn format_moment_full(at: i64) -> String {
    DateTime::from_timestamp(at, 0).map_or_else(String::new, |moment| {
        let offset = local(moment).offset().local_minus_utc() / 60;
        let mut zone = "GMT".to_owned();
        if offset != 0 {
            zone.push_str(&format!("{:+}", offset / 60));
            if offset % 60 != 0 {
                zone.push_str(&format!(":{:02}", (offset % 60).abs()));
            }
        }
        format!("{} {zone}", format_full(moment))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    /// GEL-338: a time reads as the web client writes it
    /// (messageTime.test.ts).
    #[test]
    fn a_time_in_a_message() {
        let at = |y, m, d, h| {
            Local
                .with_ymd_and_hms(y, m, d, h, 0, 0)
                .unwrap()
                .timestamp()
        };
        let now = DateTime::from_timestamp(at(2026, 11, 20, 18), 0).unwrap();
        let soon = at(2026, 11, 20, 20);
        let read = |at, style| format_moment(at, style, now);
        {
            let _german = gelabber_i18n::on_this_thread(Locale::De);
            assert_eq!(read(soon, TimeStyle::Clock), "20:00");
            assert_eq!(read(soon, TimeStyle::Date), "Fr., 20. Nov., 20:00");
            let last_year = at(2025, 11, 21, 20);
            assert_eq!(
                read(last_year, TimeStyle::Date),
                "Fr., 21. Nov. 2025, 20:00"
            );
            assert_eq!(read(soon, TimeStyle::Relative), "in 2 Stunden");
            let before = at(2026, 11, 17, 18);
            assert_eq!(read(before, TimeStyle::Relative), "vor 3 Tagen");
            let morning = DateTime::from_timestamp(at(2026, 11, 20, 5), 0).unwrap();
            let tomorrow = at(2026, 11, 21, 20);
            assert_eq!(
                format_moment(tomorrow, TimeStyle::Relative, morning),
                "morgen"
            );
            let full = format_moment_full(soon);
            assert!(
                full.starts_with("Freitag, 20. November 2026 um 20:00 GMT"),
                "{full}"
            );
        }
        let _english = gelabber_i18n::on_this_thread(Locale::En);
        assert_eq!(read(soon, TimeStyle::Date), "Fri 20 Nov, 20:00");
        assert_eq!(read(soon, TimeStyle::Relative), "in 2 hours");
    }

    /// A time counted from now is drawn again when it reads differently, and
    /// not before.
    #[test]
    fn a_time_from_now_holds_until_it_changes() {
        let now = Local
            .with_ymd_and_hms(2026, 10, 21, 12, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        // Eleven hours and a bit each way: the day stays the same.
        for step in -350..350 {
            let at = now + chrono::Duration::milliseconds(step * 117_001);
            let holds = chrono::Duration::from_std(from_now_holds(at, now)).unwrap();
            let last = now + holds - chrono::Duration::milliseconds(1);
            let read = format_from_now(at, now);
            assert_eq!(format_from_now(at, last), read, "{at}");
            assert_ne!(format_from_now(at, now + holds), read, "{at}");
        }
    }

    #[test]
    fn labels() {
        let now = Local
            .with_ymd_and_hms(2026, 10, 21, 18, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let at = |d, h, m| {
            Local
                .with_ymd_and_hms(2026, 10, d, h, m, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        assert_eq!(day_label(at(21, 9, 5), now), "Heute");
        assert_eq!(day_label(at(20, 9, 5), now), "Gestern");
        assert_eq!(day_label(at(14, 9, 5), now), "Mittwoch, 14. Oktober");
        assert_eq!(format_when(at(21, 9, 5), now), "09:05");
        assert_eq!(format_when(at(14, 9, 5), now), "14.10., 09:05");
        assert_eq!(
            format_full(at(21, 14, 2)),
            "Mittwoch, 21. Oktober 2026 um 14:02"
        );
        assert_eq!(format_ahead(at(21, 23, 59), now), "Heute, 23:59");
        assert_eq!(format_ahead(at(22, 0, 0), now), "Morgen, 00:00");
        assert_eq!(format_ahead(at(23, 9, 0), now), "Fr., 23. Okt., 09:00");
        let old = Local
            .with_ymd_and_hms(2025, 3, 4, 8, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(day_label(old, now), "Dienstag, 4. März 2025");
        assert_eq!(format_when(old, now), "04.03.2025, 08:00");
    }

    /// GEL-260: every form of a time of day is on the account's clock.
    #[test]
    fn times_on_a_twelve_hour_clock() {
        let _clock = intl::clock_on_this_thread(intl::TimeFormat::H12);
        let at = |d, h, m| {
            Local
                .with_ymd_and_hms(2026, 10, d, h, m, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let now = at(21, 18, 0);
        let (past, soon) = (at(14, 14, 2), at(22, 0, 5));
        let read = || {
            [
                format_when(past, now),
                format_list_time(at(21, 9, 5), now),
                format_ahead(soon, now),
                format_full(past),
                format_moment(past.timestamp(), TimeStyle::Clock, now),
                format_moment(past.timestamp(), TimeStyle::Date, now),
                format_o_clock(past),
            ]
        };
        {
            let _german = gelabber_i18n::on_this_thread(Locale::De);
            assert_eq!(
                read(),
                [
                    "14.10., 2:02 PM",
                    "9:05 AM",
                    "Morgen, 12:05 AM",
                    "Mittwoch, 14. Oktober 2026 um 2:02 PM",
                    "2:02 PM",
                    "Mi., 14. Okt., 2:02 PM",
                    "2:02 PM",
                ]
            );
        }
        let _english = gelabber_i18n::on_this_thread(Locale::En);
        assert_eq!(
            read(),
            [
                "14/10, 2:02 pm",
                "9:05 am",
                "Tomorrow, 12:05 am",
                "Wednesday, 14 October 2026 at 2:02 pm",
                "2:02 pm",
                "Wed 14 Oct, 2:02 pm",
                "2:02 pm",
            ]
        );
        let full = format_moment_full(past.timestamp());
        assert!(
            full.starts_with("Wednesday, 14 October 2026 at 2:02 pm GMT"),
            "{full}"
        );
    }

    /// GEL-279: a DM row's time is short: the clock today, "Gestern", the
    /// day this year, and with two digits of the year before it.
    #[test]
    fn a_dm_rows_time() {
        let at = |y, m, d, h, min| {
            Local
                .with_ymd_and_hms(y, m, d, h, min, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let now = at(2026, 1, 1, 9, 0);
        let time = |at| format_list_time(at, now);
        {
            let _german = gelabber_i18n::on_this_thread(Locale::De);
            assert_eq!(time(at(2026, 1, 1, 0, 5)), "00:05");
            // New Year's Eve is yesterday, though in the year before.
            assert_eq!(time(at(2025, 12, 31, 23, 59)), "Gestern");
            assert_eq!(time(at(2025, 12, 30, 14, 32)), "30.12.25");
            let now = at(2026, 11, 20, 18, 0);
            assert_eq!(format_list_time(at(2026, 11, 12, 8, 0), now), "12.11.");
        }
        let _english = gelabber_i18n::on_this_thread(Locale::En);
        assert_eq!(time(at(2025, 12, 31, 23, 59)), "Yesterday");
        assert_eq!(time(at(2025, 11, 12, 8, 0)), "12/11/25");
    }

    /// Runs itself again in a process with Berlin's clock, whatever the
    /// machine's is. Windows takes no time zone from the environment.
    #[cfg(unix)]
    #[test]
    fn yesterday_is_a_calendar_day_when_the_clock_changes() {
        const CHILD: &str = "GELABBER_TEST_CLOCK_CHANGE";
        if std::env::var_os(CHILD).is_none() {
            let name = "yesterday_is_a_calendar_day_when_the_clock_changes";
            let module = module_path!().split_once("::").unwrap().1;
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &format!("{module}::{name}"), "--nocapture"])
                .env(CHILD, "1")
                .env("TZ", "CET-1CEST,M3.5.0,M10.5.0/3")
                .output()
                .expect("the test binary runs again");
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                stdout.contains("test result: ok. 1 passed"),
                "{stdout}{}",
                String::from_utf8_lossy(&out.stderr)
            );
            return;
        }
        let at = |m, d, h, min| {
            Local
                .with_ymd_and_hms(2026, m, d, h, min, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        // Sunday, 29 March had 23 hours, Sunday, 25 October 25.
        assert_eq!((at(3, 30, 0, 30) - at(3, 29, 0, 30)).num_hours(), 23);
        assert_eq!((at(10, 26, 0, 30) - at(10, 25, 0, 30)).num_hours(), 25);
        for (now, yesterday, before) in [
            (at(3, 30, 0, 30), at(3, 29, 12, 0), at(3, 28, 23, 45)),
            (at(10, 25, 23, 30), at(10, 24, 12, 0), at(10, 23, 23, 45)),
        ] {
            assert_eq!(day_label(yesterday, now), "Gestern");
            assert_eq!(format_list_time(yesterday, now), "Gestern");
            assert_ne!(day_label(before, now), "Gestern");
            assert_ne!(format_list_time(before, now), "Gestern");
        }
    }

    #[test]
    fn labels_in_english() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let now = Local
            .with_ymd_and_hms(2026, 10, 21, 18, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        let at = |d, h, m| {
            Local
                .with_ymd_and_hms(2026, 10, d, h, m, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        assert_eq!(day_label(at(21, 9, 5), now), "Today");
        assert_eq!(day_label(at(20, 9, 5), now), "Yesterday");
        assert_eq!(day_label(at(14, 9, 5), now), "Wednesday 14 October");
        assert_eq!(format_when(at(14, 9, 5), now), "14/10, 09:05");
        assert_eq!(
            format_full(at(21, 14, 2)),
            "Wednesday, 21 October 2026 at 14:02"
        );
        assert_eq!(format_ahead(at(22, 9, 0), now), "Tomorrow, 09:00");
        let old = Local
            .with_ymd_and_hms(2025, 3, 4, 8, 0, 0)
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(day_label(old, now), "Tuesday, 4 March 2025");
        assert_eq!(format_when(old, now), "04/03/2025, 08:00");
    }
}
