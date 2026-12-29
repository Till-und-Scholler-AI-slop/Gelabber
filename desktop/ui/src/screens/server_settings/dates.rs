//! How the settings write dates, and when an invite link ends.

use gelabber_i18n::{intl, server_settings as texts};

/// `"läuft in 6 Tagen ab"` (servers/inviteText.ts).
pub(super) fn expiry(at: Option<&chrono::DateTime<chrono::Utc>>, now_ms: f64) -> String {
    let Some(at) = at else {
        return texts::expiry_never().into();
    };
    let left = at.timestamp_millis() as f64 - now_ms;
    if left <= 0.0 {
        return texts::expiry_expired().into();
    }
    let minutes = (left / 60_000.0).ceil() as i64;
    if minutes < 60 {
        return texts::expiry_in_minutes(minutes);
    }
    let hours = (minutes as f64 / 60.0).round() as i64;
    if hours < 48 {
        return texts::expiry_in_hours(hours);
    }
    let days = (hours as f64 / 24.0).round() as i64;
    texts::expiry_in_days(days)
}

/// `dateStyle: "medium"` in local time: "01.12.2026" / "1 Dec 2026".
pub(crate) fn medium_date(at: chrono::DateTime<chrono::Utc>) -> String {
    intl::format_date(&local_time(at), intl::DateStyle::Medium)
}

/// [`medium_date`] with the time: "01.12.2026, 14:30".
pub(super) fn medium_date_time(at: chrono::DateTime<chrono::Utc>) -> String {
    format!(
        "{}, {}",
        medium_date(at),
        intl::format_time(&local_time(at))
    )
}

pub(super) fn local_time(at: chrono::DateTime<chrono::Utc>) -> intl::DateTime {
    use chrono::{Datelike, Timelike};
    let local = at.with_timezone(&chrono::Local);
    intl::DateTime {
        year: local.year(),
        month: local.month(),
        day: local.day(),
        weekday: local.weekday().num_days_from_monday(),
        hour: local.hour(),
        minute: local.minute(),
    }
}
