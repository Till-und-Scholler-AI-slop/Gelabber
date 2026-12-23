//! What a new member is asked right after joining, one step at a time in the
//! order of [`join_step`] (web servers/joinSteps.ts). The server remembers
//! which are open, so each shows once per membership, on whichever device
//! comes first.

use gelabber_client::ServerDetail;
use gelabber_client::rank::self_assignable;

use super::state::{self, Dialog};
use super::{role_choice, rules};
use crate::app::AppCtx;
use crate::route::Route;
use crate::widgets::modal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinStep {
    /// The rules of this version (GEL-160).
    Rules(i32),
    /// "Rollen wählen" (GEL-163).
    Roles,
}

/// The step to show now. "Rollen wählen" waits until the rules are
/// accepted, and for a server that has roles to choose.
pub fn join_step(server: &ServerDetail) -> Option<JoinStep> {
    if server.server.needs_rules {
        let rules = server.rules.as_ref()?;
        return Some(JoinStep::Rules(rules.version));
    }
    (server.server.role_choice && !self_assignable(server).is_empty()).then_some(JoinStep::Roles)
}

/// Opens the step on the server's pages, once the username question is
/// answered and no other dialog is open.
pub fn open(ctx: &egui::Context, app: &AppCtx, route: &Route) {
    let (Route::Server(server) | Route::Channel(server, _) | Route::Whiteboard(server)) = *route
    else {
        return;
    };
    if modal::any_open(ctx) {
        return;
    }
    let Some((step, joined_at)) = app.client.with_state(|s| {
        if s.previewing(server) {
            return None;
        }
        let me = s.me().filter(|me| me.username_to_pick().is_none())?.id;
        let detail = s.raw_detail(server)?;
        let step = join_step(detail)?;
        let member = detail.members.iter().find(|m| m.user_id == me)?;
        Some((step, member.joined_at))
    }) else {
        return;
    };
    let choice = role_choice::offered(app, server);
    state::with(ctx, |s| {
        if s.dialog.is_some() {
            return;
        }
        s.dialog = match step {
            JoinStep::Rules(version) => (!s.closed_rules.contains(&(server, joined_at, version)))
                .then(|| Dialog::Rules(rules::Reading::new(server))),
            JoinStep::Roles => (choice && !s.closed_join_steps.contains(&(server, joined_at)))
                .then(|| Dialog::RoleChoice(role_choice::Edit::joining(server))),
        };
    });
}
