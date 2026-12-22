//! "Rollen wählen" (GEL-163, web RoleChoice.tsx): the roles a server lets
//! its members pick for themselves, each with its description and a switch
//! that saves at once. It opens from the server menu, and once right after
//! joining.

use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::rank::self_assignable;
use gelabber_client::{Hold, Role, ServerDetail, ServerRole, version};
use gelabber_i18n::{common, servers as texts};
use uuid::Uuid;

use super::state::{self, Dialog};
use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::server_settings::roles::dot;
use crate::screens::settings::controls;
use crate::text::{self, Block};
use crate::theme::{Theme, role_color};
use crate::timeout;
use crate::widgets::{Button, Modal, Switch, modal};

/// What a new member is asked right after joining, one step at a time in
/// the order of [`join_step`]. The server remembers which are open, so each
/// shows once per membership, on whichever device comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JoinStep {
    Roles,
}

/// The step to show now. "Rollen wählen" waits for a server that has roles
/// to choose.
fn join_step(server: &ServerDetail) -> Option<JoinStep> {
    (server.server.role_choice && !self_assignable(server).is_empty()).then_some(JoinStep::Roles)
}

#[derive(Clone, Copy)]
pub struct Edit {
    pub server: Uuid,
    /// The step after joining, not the server menu's dialog.
    joining: bool,
}

/// Whether the server menu has "Rollen wählen": there are such roles, for
/// anyone but the owner. A v0.29 server has none (remove in v0.31).
pub fn offered(app: &AppCtx, server: Uuid) -> bool {
    version::self_assignable_roles(app.client.http().server_version().as_deref())
        && app.client.with_state(|s| {
            !s.previewing(server)
                && s.raw_detail(server).is_some_and(|detail| {
                    detail.server.role != Role::Owner && !self_assignable(detail).is_empty()
                })
        })
}

pub fn open(ctx: &egui::Context, server: Uuid) {
    state::with(ctx, |s| {
        s.dialog = Some(Dialog::RoleChoice(Edit {
            server,
            joining: false,
        }));
    });
}

/// Opens the step after joining on the server's pages, once the username
/// question is answered and no other dialog is open.
pub fn open_join_step(ctx: &egui::Context, app: &AppCtx, route: &Route) {
    let (Route::Server(server) | Route::Channel(server, _)) = *route else {
        return;
    };
    if modal::any_open(ctx) || !offered(app, server) {
        return;
    }
    let Some(membership) = app.client.with_state(|s| {
        let me = s.me().filter(|me| me.username_to_pick().is_none())?.id;
        let detail = s.raw_detail(server)?;
        join_step(detail)?;
        let member = detail.members.iter().find(|m| m.user_id == me)?;
        Some((server, member.joined_at))
    }) else {
        return;
    };
    state::with(ctx, |s| {
        if s.dialog.is_none() && !s.closed_join_steps.contains(&membership) {
            s.dialog = Some(Dialog::RoleChoice(Edit {
                server,
                joining: true,
            }));
        }
    });
}

/// The dialog; false once it closes.
pub fn dialog(ui: &mut Ui, app: &AppCtx, edit: Edit) -> bool {
    let Edit { server, joining } = edit;
    let ctx = ui.ctx().clone();
    let Some((detail, membership, choices)) = app.client.with_state(|s| {
        let me = s.me()?.id;
        let detail = s.raw_detail(server)?.clone();
        let member = detail.members.iter().find(|m| m.user_id == me)?.clone();
        Some((detail, member, s.role_choices.clone()))
    }) else {
        return false;
    };
    // Answered on another device, or no role is left to choose.
    if joining && join_step(&detail).is_none() {
        return false;
    }
    let roles = self_assignable(&detail);
    let holds = |role: Uuid| {
        choices
            .get(&role)
            .copied()
            .unwrap_or_else(|| membership.role_ids.contains(&role))
    };
    let now = app.client.http().server_now();
    let timed_out = timeout::active(&ctx, detail.server.timeout_until, now);
    let skips = joining && !roles.iter().any(|role| holds(role.id));
    let mut done = false;
    let mut footer = |ui: &mut Ui| {
        let button = if skips {
            Button::new(texts::role_choice_skip())
        } else {
            Button::new(common::done()).primary()
        };
        done = ui.add(button).clicked();
    };
    let mut flipped = None;
    let output = Modal::new(("role-choice", server), texts::role_choice_title()).show(
        &ctx,
        |ui| {
            let muted = Theme::of(ui.ctx()).c.muted;
            ui.spacing_mut().item_spacing.y = 0.0;
            let note = match timed_out {
                _ if roles.is_empty() => texts::role_choice_none().to_owned(),
                Some(end) => timeout::sentence(Hold::Timeout(end), now),
                None => texts::role_choice_text().to_owned(),
            };
            let shown = text::label(ui, &note, text::BODY, muted);
            crate::widgets::announce(&shown, egui::Role::Label, &note);
            ui.add_space(12.0);
            for role in &roles {
                let on = holds(role.id);
                if role_row(ui, role, on, timed_out.is_some()) {
                    flipped = Some((role.id, !on));
                }
            }
        },
        Some(&mut footer),
    );
    if let Some((role, on)) = flipped {
        app.client.choose_role(server, role, on);
    }
    if !done && !output.close_requested {
        return true;
    }
    if joining {
        // A read that crossed the close must not bring the step back.
        state::with(&ctx, |s| {
            s.closed_join_steps.insert((server, membership.joined_at));
        });
        app.client.close_role_choice(server);
    }
    false
}

/// A role with its description and its switch; the whole row toggles.
fn role_row(ui: &mut Ui, role: &ServerRole, on: bool, disabled: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let fill = role_color(role.color);
    let indent = if fill.is_some() { 20.0 } else { 0.0 };
    let text_w = width - 38.0 - 12.0;
    let name = Block::wrapped(ui, &role.name, text::UI, c.text, text_w - indent);
    let description = role
        .description
        .as_deref()
        .map(|d| Block::wrapped(ui, d, text::META, c.muted, text_w));
    let content_h = name.height() + description.as_ref().map_or(0.0, |d| 2.0 + d.height());
    let height = (content_h + 16.0).max(44.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let id = Id::unique(("gelabber-role-choice", role.id));
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let response = ui.interact(rect, id, sense);
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, !disabled, on, &role.name));
    if let Some(said) = &role.description {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(said.as_str()));
    }
    let painter = ui.painter();
    let top = rect.center().y - content_h / 2.0;
    let middle = pos2(rect.left() + 5.0, top + name.height() / 2.0);
    dot(painter, middle, fill, &theme);
    name.paint(painter, pos2(rect.left() + indent, top));
    if let Some(d) = &description {
        d.paint(painter, pos2(rect.left(), top + name.height() + 2.0));
    }
    crate::widgets::rule_h(painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, theme.radius.sm, &theme);
    }
    let switch = Rect::from_min_size(
        pos2(rect.right() - 38.0, rect.center().y - 11.0),
        vec2(38.0, 22.0),
    );
    let mut shown = on;
    controls::place(ui, UiBuilder::new().max_rect(switch).id_salt(id), |ui| {
        ui.add(Switch::new(&mut shown).decorative().disabled(disabled))
    });
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}
