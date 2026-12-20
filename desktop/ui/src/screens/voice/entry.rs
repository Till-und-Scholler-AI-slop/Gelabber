//! The way into a call from outside its server (GEL-241,
//! web/src/voice/useCallEntry.ts): the button of a row in "Gerade aktiv"
//! and of a profile.

use gelabber_i18n::{friends, servers, voice as texts};
use uuid::Uuid;

use super::{hint, session};
use crate::app::AppCtx;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    /// The call this device is in.
    Own,
    /// Without the right to join, only the page.
    Open,
    Watch,
    Join,
}

/// The way into `channel` and its word; `watch` are the people whose Lives
/// to watch.
pub(crate) fn entry(
    app: &AppCtx,
    server: Uuid,
    channel: Uuid,
    watch: &[Uuid],
) -> (Entry, &'static str) {
    let joined = app.call.with_state(session::joined);
    if joined == Some((server, channel)) {
        (Entry::Own, friends::active_to_call())
    } else if !session::can_join(app, server) {
        (Entry::Open, servers::overview_open())
    } else if !watch.is_empty() {
        (Entry::Watch, hint::watch_label(joined, server, channel))
    } else if joined.is_some() {
        (Entry::Join, texts::room_switch_here())
    } else {
        (Entry::Join, servers::overview_join())
    }
}

/// Opens the channel's page, and joins for `Watch` and `Join`.
pub(crate) fn enter(
    ctx: &egui::Context,
    app: &mut AppCtx,
    entry: Entry,
    server: Uuid,
    channel: Uuid,
    watch: &[Uuid],
) {
    if entry == Entry::Watch {
        hint::join_to_watch(ctx, app, server, channel, watch);
        return;
    }
    app.nav.navigate(&format!("/s/{server}/c/{channel}"));
    if entry == Entry::Join {
        session::join(ctx, app, server, channel);
    }
}
