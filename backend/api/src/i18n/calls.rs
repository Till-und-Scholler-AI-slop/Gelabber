//! Calls in conversations (GEL-322): the ring's push, and the words of the
//! line a call leaves for clients that do not know it.

use super::Locale;

/// Someone calls in a DM, or in a group ("Anna ruft an" over the group's
/// name), as the pages say it (`call.incoming` in
/// web/src/i18n/catalogs/voice.ts).
pub fn calls_you(locale: Locale, who: &str) -> String {
    match locale {
        Locale::De => format!("{who} ruft an"),
        Locale::En => format!("{who} is calling"),
    }
}

/// The line of a call that lasted `seconds`, or that nobody took.
pub fn call_line(locale: Locale, who: &str, seconds: Option<i64>) -> String {
    match (locale, seconds) {
        (Locale::De, None) => format!("Verpasster Anruf von {who}"),
        (Locale::En, None) => format!("Missed call from {who}"),
        (Locale::De, Some(s)) => {
            format!("Anruf von {who}, {}", length(s, ["Std.", "Min.", "Sek."]))
        }
        (Locale::En, Some(s)) => format!("Call from {who}, {}", length(s, ["h", "min", "s"])),
    }
}

/// Hours and minutes; seconds only for a call shorter than a minute.
fn length(seconds: i64, [h, min, s]: [&str; 3]) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => format!("{seconds} {s}"),
        (0, minutes) => format!("{minutes} {min}"),
        (hours, 0) => format!("{hours} {h}"),
        (hours, minutes) => format!("{hours} {h} {minutes} {min}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_line_reads_as_a_sentence() {
        let de = |seconds| call_line(Locale::De, "Anna", seconds);
        assert_eq!(de(None), "Verpasster Anruf von Anna");
        assert_eq!(de(Some(0)), "Anruf von Anna, 0 Sek.");
        assert_eq!(de(Some(59)), "Anruf von Anna, 59 Sek.");
        assert_eq!(de(Some(12 * 60 + 5)), "Anruf von Anna, 12 Min.");
        assert_eq!(de(Some(3600)), "Anruf von Anna, 1 Std.");
        let en = call_line(Locale::En, "Anna", Some(3600 + 5 * 60));
        assert_eq!(en, "Call from Anna, 1 h 5 min");
    }
}
