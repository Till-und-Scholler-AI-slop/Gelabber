//! A member's timeout in a server (GEL-113) as the interface shows it: in
//! place of the composer, instead of a voice join, as a mark in the member
//! list. Each frame compares the end with the clock and asks for a frame at
//! the end, so all of it ends there without the server being asked again.

use chrono::{DateTime, Utc};
use gelabber_i18n::{members, servers};

use crate::screens::chat::time::format_when;

/// Whether a server of `version` gives timeouts (v0.20): a v0.19 server,
/// or one that has not named its version yet, answers their routes with
/// `404`, so the menus leave them out. Serves v0.19 servers; remove in
/// v0.21.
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

/// "Du hast eine Auszeit bis 14:30.", with the date when the end is not
/// today.
pub fn sentence(end: DateTime<Utc>) -> String {
    servers::timed_out_until(&format_when(end, Utc::now()))
}

/// "Auszeit bis 14:30": the member list's mark.
pub fn mark(end: DateTime<Utc>) -> String {
    members::timeout_mark(&format_when(end, Utc::now()))
}
