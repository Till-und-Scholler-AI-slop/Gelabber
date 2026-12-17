//! What holds a member back in a server as the interface shows it: a
//! timeout (GEL-113) or the waiting period of a new member (GEL-157), in
//! place of the composer and instead of a voice join; a timeout also as a
//! mark in the member list. Each frame compares the end with the clock and
//! asks for a frame when the sentence changes, so all of it ends there
//! without the server being asked again.

use chrono::{DateTime, Utc};
use gelabber_client::{Hold, Server};
use gelabber_i18n::intl::{self, Unit};
use gelabber_i18n::{members, servers};

use crate::screens::chat::time::format_when;

/// Whether a server of `version` gives timeouts (v0.20): a v0.19 server,
/// or one that has not named its version yet, answers their routes with
/// `404`, so the menus leave them out. Serves v0.19 servers;
/// remove in v0.21.
pub fn offered(version: Option<&str>) -> bool {
    version.is_some_and(|v| gelabber_client::version::at_least(v, 0, 20))
}

/// The end of `until` while it lasts at `now` (the server's clock), with a
/// frame asked for at that end.
pub fn active(
    ctx: &egui::Context,
    until: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    let end = gelabber_client::timeout_end(until, now)?;
    ctx.request_repaint_after((end - now).to_std().unwrap_or_default());
    Some(end)
}

/// What holds the caller back in `server` at `now` (the server's clock),
/// with a frame asked for when its sentence next changes.
pub fn hold(ctx: &egui::Context, server: &Server, now: DateTime<Utc>) -> Option<Hold> {
    let hold = server.hold(now)?;
    let next = match hold {
        Hold::Timeout(end) => end - now,
        Hold::Waiting(end) => end - now - left(end - now).changes_at,
    };
    ctx.request_repaint_after(next.to_std().unwrap_or_default());
    Some(hold)
}

/// The sentence of `hold` at `now`: "Du hast eine Auszeit bis 14:30.",
/// with the date when the end is not today, or "Du kannst in 4 Minuten
/// schreiben.".
pub fn sentence(hold: Hold, now: DateTime<Utc>) -> String {
    match hold {
        Hold::Timeout(end) => servers::timed_out_until(&format_when(end, Utc::now())),
        Hold::Waiting(end) => {
            let left = left(end - now);
            servers::waiting_until(&intl::format_relative(left.count, left.unit))
        }
    }
}

/// The time left as the waiting period says it.
struct Left {
    count: i64,
    unit: Unit,
    /// How much is left when the words change next.
    changes_at: chrono::Duration,
}

/// `left` as a count of whole minutes, hours or days, rounded up so the
/// time said is never too early: under an hour in minutes, under a day in
/// hours, else in days.
fn left(left: chrono::Duration) -> Left {
    // Each unit, and the count from which the next one takes over.
    let units = [
        (chrono::Duration::minutes(1), Unit::Minute, 60),
        (chrono::Duration::hours(1), Unit::Hour, 24),
        (chrono::Duration::days(1), Unit::Day, i64::MAX),
    ];
    let ms = left.num_milliseconds().max(1);
    let mut smaller = chrono::Duration::zero();
    for (size, unit, below) in units {
        let count = (ms + size.num_milliseconds() - 1) / size.num_milliseconds();
        if count < below {
            return Left {
                count,
                unit,
                // One unit less, or the smaller unit taking over.
                changes_at: (size * (count - 1) as i32).max(smaller),
            };
        }
        smaller = size * (below - 1) as i32;
    }
    unreachable!("days have no upper bound")
}

/// "Auszeit bis 14:30": the member list's mark.
pub fn mark(end: DateTime<Utc>) -> String {
    members::timeout_mark(&format_when(end, Utc::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The waiting period says how long is left, rounded up, and changes
    /// its words where the count does.
    #[test]
    fn the_wait_says_how_long_is_left() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let now = "2026-12-16T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let said = |left: chrono::Duration| sentence(Hold::Waiting(now + left), now);
        assert_eq!(
            said(chrono::Duration::seconds(10)),
            "Du kannst in 1 Minute schreiben."
        );
        assert_eq!(
            said(chrono::Duration::seconds(3 * 60 + 1)),
            "Du kannst in 4 Minuten schreiben."
        );
        assert_eq!(
            said(chrono::Duration::minutes(60)),
            "Du kannst in 1 Stunde schreiben."
        );
        assert_eq!(
            said(chrono::Duration::minutes(61)),
            "Du kannst in 2 Stunden schreiben."
        );
        assert_eq!(
            said(chrono::Duration::days(6) + chrono::Duration::minutes(1)),
            "Du kannst in 7 Tagen schreiben."
        );
        // The words change one unit down, and where minutes take over.
        let at = |left: chrono::Duration| super::left(left).changes_at;
        assert_eq!(
            at(chrono::Duration::seconds(3 * 60 + 1)),
            chrono::Duration::minutes(3)
        );
        assert_eq!(
            at(chrono::Duration::minutes(61)),
            chrono::Duration::minutes(60)
        );
        assert_eq!(
            at(chrono::Duration::minutes(60)),
            chrono::Duration::minutes(59)
        );
        assert_eq!(at(chrono::Duration::hours(25)), chrono::Duration::days(1));
        assert_eq!(at(chrono::Duration::hours(24)), chrono::Duration::hours(23));
        assert_eq!(at(chrono::Duration::seconds(10)), chrono::Duration::zero());
        let _en = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(
            said(chrono::Duration::minutes(4)),
            "You can write in 4 minutes."
        );
    }
}
