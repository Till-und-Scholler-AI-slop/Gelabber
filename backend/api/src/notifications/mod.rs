//! Notification settings of an account (issue #242): per server and per
//! channel (a DM is a channel) a level and a mute. The unread rows carry the
//! effective result (`messages/workflows.rs`), so a client filters badges and
//! notifications without asking again. Apart from those, switches for the
//! whole account: one hides the message from its notifications (issue #268),
//! one announces Lives where a server's setting does not decide (GEL-235).

pub mod privacy;
pub mod settings;

use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    settings::router().merge(privacy::router())
}
