//! The times the menu beside "Senden" offers.

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, TimeZone, Utc};
use gelabber_i18n::{chat as texts, intl};

use super::super::calendar::on_the_clock;
use super::super::time::fields;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    InHour,
    Tomorrow,
    Monday,
}

impl Preset {
    /// Names it with the time of day it is `at`, on the account's clock.
    pub fn label<Tz: TimeZone>(self, at: &DateTime<Tz>) -> String {
        let time = intl::format_time(&fields(at.clone()));
        match self {
            Self::InHour => texts::schedule_in_hour().to_owned(),
            Self::Tomorrow => texts::schedule_tomorrow(&time),
            Self::Monday => texts::schedule_monday(&time),
        }
    }
}

/// An hour from `now`, tomorrow and the next Monday after today at 9:00 on
/// the clock of `zone`; on a Sunday tomorrow is that Monday.
pub fn presets<Tz: TimeZone>(now: DateTime<Utc>, zone: &Tz) -> Vec<(Preset, DateTime<Tz>)> {
    let local = now.with_timezone(zone);
    let today = local.date_naive();
    let nine = |days: u32| at_nine(today.checked_add_days(Days::new(days.into()))?, zone);
    let in_an_hour = ahead(now, Duration::hours(1)).with_timezone(zone);
    let mut all = vec![(Preset::InHour, in_an_hour)];
    all.extend(nine(1).map(|at| (Preset::Tomorrow, at)));
    let to_monday = 7 - local.weekday().num_days_from_monday();
    if to_monday > 1 {
        all.extend(nine(to_monday).map(|at| (Preset::Monday, at)));
    }
    all
}

fn at_nine<Tz: TimeZone>(day: NaiveDate, zone: &Tz) -> Option<DateTime<Tz>> {
    on_the_clock(day.and_hms_opt(9, 0, 0)?, zone)
}

/// To the minute, as the menu shows it.
fn ahead(now: DateTime<Utc>, by: Duration) -> DateTime<Utc> {
    let whole = now.timestamp() - now.timestamp().rem_euclid(60);
    DateTime::from_timestamp(whole, 0).unwrap_or(now) + by
}

/// The times a reminder of a message offers (GEL-120): tomorrow is the
/// next day at 9:00 on the clock of `zone`.
pub fn reminders<Tz: TimeZone>(now: DateTime<Utc>, zone: &Tz) -> Vec<(String, DateTime<Utc>)> {
    let tomorrow = now.with_timezone(zone).date_naive().succ_opt();
    let nine = tomorrow.and_then(|day| at_nine(day, zone));
    [
        (texts::bookmarks_in_30_minutes(), Duration::minutes(30)),
        (texts::schedule_in_hour(), Duration::hours(1)),
        (texts::bookmarks_in_3_hours(), Duration::hours(3)),
    ]
    .map(|(label, by)| (label.to_owned(), ahead(now, by)))
    .into_iter()
    .chain(nine.map(|at| (Preset::Tomorrow.label(&at), at.to_utc())))
    .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use chrono::{FixedOffset, MappedLocalTime, NaiveDateTime, Weekday};
    use gelabber_i18n::{Locale, on_this_thread};

    /// Europe/Berlin since 1996: summer time from the last Sunday in March
    /// to the last in October, both at 01:00 UTC.
    #[derive(Clone, Copy, Debug)]
    pub struct Berlin;

    impl Berlin {
        fn change(year: i32, month: u32) -> NaiveDateTime {
            let last = NaiveDate::from_ymd_opt(year, month, 31).unwrap();
            let back = last.weekday().days_since(Weekday::Sun);
            (last - Days::new(back.into()))
                .and_hms_opt(1, 0, 0)
                .unwrap()
        }
    }

    impl TimeZone for Berlin {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Self
        }

        fn offset_from_local_date(&self, _: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            unimplemented!()
        }

        fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            let fits = |hours: i32| {
                let offset = FixedOffset::east_opt(hours * 3600).unwrap();
                let utc = *at - Duration::hours(hours.into());
                (self.offset_from_utc_datetime(&utc) == offset).then_some(offset)
            };
            match (fits(2), fits(1)) {
                (Some(summer), Some(winter)) => MappedLocalTime::Ambiguous(summer, winter),
                (Some(one), None) | (None, Some(one)) => MappedLocalTime::Single(one),
                (None, None) => MappedLocalTime::None,
            }
        }

        fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
            unimplemented!()
        }

        fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> FixedOffset {
            let summer = Self::change(at.year(), 3)..Self::change(at.year(), 10);
            let hours = if summer.contains(at) { 2 } else { 1 };
            FixedOffset::east_opt(hours * 3600).unwrap()
        }
    }

    /// Each entry's label, what the clock shows then and what is sent.
    fn menu(now: &str) -> Vec<(String, String, String)> {
        presets(now.parse().unwrap(), &Berlin)
            .into_iter()
            .map(|(preset, at)| {
                let sent = at.to_utc().format("%m-%dT%H:%MZ").to_string();
                (preset.label(&at), clock(&at), sent)
            })
            .collect()
    }

    fn clock(at: &DateTime<Berlin>) -> String {
        at.naive_local().format("%a %d.%m. %H:%M").to_string()
    }

    fn row(label: &str, shown: &str, sent: &str) -> (String, String, String) {
        (label.into(), shown.into(), sent.into())
    }

    /// Tomorrow at 9:00 stays 9:00 over the night the clocks change.
    #[test]
    fn a_reminder_offers_half_an_hour_one_three_and_tomorrow() {
        let sent = |now: &str| {
            reminders(now.parse().unwrap(), &Berlin)
                .into_iter()
                .map(|(label, at)| (label, at.format("%m-%dT%H:%MZ").to_string()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sent("2026-12-16T13:20:45Z"),
            [
                ("In 30 Minuten".into(), "12-16T13:50Z".into()),
                ("In 1 Stunde".into(), "12-16T14:20Z".into()),
                ("In 3 Stunden".into(), "12-16T16:20Z".into()),
                ("Morgen um 09:00".into(), "12-17T08:00Z".into()),
            ]
        );
        let summer = sent("2026-10-24T12:00:00Z");
        assert_eq!(summer[3].1, "10-25T08:00Z");
    }

    #[test]
    fn a_weekday_offers_an_hour_tomorrow_and_monday() {
        let now = "2026-12-16T13:20:45Z"; // a Wednesday
        assert_eq!(
            menu(now),
            [
                row("In 1 Stunde", "Wed 16.12. 15:20", "12-16T14:20Z"),
                row("Morgen um 09:00", "Thu 17.12. 09:00", "12-17T08:00Z"),
                row("Montag um 09:00", "Mon 21.12. 09:00", "12-21T08:00Z"),
            ]
        );
        let _english = on_this_thread(Locale::En);
        assert_eq!(
            menu(now),
            [
                row("In 1 hour", "Wed 16.12. 15:20", "12-16T14:20Z"),
                row("Tomorrow at 09:00", "Thu 17.12. 09:00", "12-17T08:00Z"),
                row("Monday at 09:00", "Mon 21.12. 09:00", "12-21T08:00Z"),
            ]
        );
    }

    /// GEL-260: both menus name the time on the account's clock.
    #[test]
    fn the_times_are_named_on_a_twelve_hour_clock() {
        let _clock = intl::clock_on_this_thread(intl::TimeFormat::H12);
        let now = "2026-12-16T13:20:45Z";
        let names = || {
            let menu = menu(now).into_iter().skip(1).map(|(label, ..)| label);
            let reminder = reminders(now.parse().unwrap(), &Berlin).pop().unwrap().0;
            menu.chain([reminder]).collect::<Vec<_>>()
        };
        assert_eq!(
            names(),
            [
                "Morgen um 9:00 AM",
                "Montag um 9:00 AM",
                "Morgen um 9:00 AM"
            ]
        );
        let _english = on_this_thread(Locale::En);
        assert_eq!(
            names(),
            [
                "Tomorrow at 9:00 am",
                "Monday at 9:00 am",
                "Tomorrow at 9:00 am"
            ]
        );
    }

    #[test]
    fn on_a_sunday_tomorrow_is_the_monday() {
        assert_eq!(
            menu("2026-12-20T10:00:00Z")[1..],
            [row("Morgen um 09:00", "Mon 21.12. 09:00", "12-21T08:00Z")]
        );
    }

    /// Sunday in UTC, Monday on the clock: the day is the zone's, and this
    /// Monday is not offered again.
    #[test]
    fn on_a_monday_it_is_the_next_one() {
        assert_eq!(
            menu("2026-12-20T23:30:00Z"),
            [
                row("In 1 Stunde", "Mon 21.12. 01:30", "12-21T00:30Z"),
                row("Morgen um 09:00", "Tue 22.12. 09:00", "12-22T08:00Z"),
                row("Montag um 09:00", "Mon 28.12. 09:00", "12-28T08:00Z"),
            ]
        );
    }

    #[test]
    fn the_last_day_of_the_year_goes_on_in_the_next() {
        assert_eq!(
            menu("2026-12-31T22:30:00Z"),
            [
                row("In 1 Stunde", "Fri 01.01. 00:30", "12-31T23:30Z"),
                row("Morgen um 09:00", "Fri 01.01. 09:00", "01-01T08:00Z"),
                row("Montag um 09:00", "Mon 04.01. 09:00", "01-04T08:00Z"),
            ]
        );
    }

    /// 9:00 stays 9:00 on the clock, whatever hours the day has.
    #[test]
    fn the_clock_change_moves_no_nine_oclock() {
        // The evening before summer time starts (29 March 2026).
        assert_eq!(
            menu("2026-03-28T19:00:00Z"),
            [
                row("In 1 Stunde", "Sat 28.03. 21:00", "03-28T20:00Z"),
                row("Morgen um 09:00", "Sun 29.03. 09:00", "03-29T07:00Z"),
                row("Montag um 09:00", "Mon 30.03. 09:00", "03-30T07:00Z"),
            ]
        );
        // In the hour the clock skips, and in the one it shows twice.
        assert_eq!(
            menu("2026-03-29T00:30:00Z")[0],
            row("In 1 Stunde", "Sun 29.03. 03:30", "03-29T01:30Z")
        );
        assert_eq!(
            menu("2026-10-25T00:30:00Z")[..2],
            [
                row("In 1 Stunde", "Sun 25.10. 02:30", "10-25T01:30Z"),
                row("Morgen um 09:00", "Mon 26.10. 09:00", "10-26T08:00Z"),
            ]
        );
        // A time the clock skips is the one an hour later.
        let skipped = NaiveDate::from_ymd_opt(2026, 3, 29)
            .and_then(|day| day.and_hms_opt(2, 30, 0))
            .unwrap();
        assert_eq!(
            clock(&on_the_clock(skipped, &Berlin).unwrap()),
            "Sun 29.03. 03:30"
        );
    }
}
