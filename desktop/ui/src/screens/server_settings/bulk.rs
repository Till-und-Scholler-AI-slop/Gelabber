//! Mitglieder: several members at once (GEL-121). A checkbox on each row
//! the caller ranks above; with a selection, a bar that bans, removes or
//! gives one role to all of them, each in one call.

use std::collections::{BTreeSet, HashMap};

use egui::{Rect, Ui, Vec2};
use gelabber_client::{ApiError, BULK_MAX, Member, Permission, Role, ServerDetail, ServerRole};
use gelabber_i18n::{common, members as moderation, server_settings as texts};
use uuid::Uuid;

use super::hierarchy::add_lock;
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::overlays::confirm::Moderation;
use crate::task::Pending;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, ButtonVariant, Checkbox, InlineStatus, Modal};

/// The questions' keys.
const BAN: &str = "bulk-ban";
const KICK: &str = "bulk-kick";

/// What the caller may do with a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Rights {
    /// Sperren and Entfernen: `moderate_members`, on a server of v0.20 or
    /// newer, which takes them in one call.
    pub(super) remove: bool,
    /// Rollen zuweisen: `manage_server` (GEL-88, also on v0.19).
    pub(super) assign: bool,
}

impl Rights {
    pub(super) fn of(detail: &ServerDetail, version: Option<&str>) -> Self {
        // A v0.19 server bans and removes one member per call (remove in v0.21).
        let bulk = version.is_some_and(|v| gelabber_client::version::at_least(v, 0, 20));
        Self {
            remove: bulk && detail.server.can(Permission::ModerateMembers),
            assign: detail.server.can(Permission::ManageServer),
        }
    }

    /// Whether the rows take checkboxes at all.
    pub(super) fn any(self) -> bool {
        self.remove || self.assign
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Ban,
    Kick,
    Assign,
}

/// A call on its way, and the names of whom it is about, for a refusal.
struct Call {
    kind: Kind,
    names: HashMap<Uuid, String>,
    /// The ids the server refused.
    pending: Pending<Result<Vec<Uuid>, ApiError>>,
}

/// The selection and what is done with it.
#[derive(Default)]
pub(super) struct Bulk {
    /// The members chosen, at most [`BULK_MAX`].
    selected: BTreeSet<Uuid>,
    /// "Rollen zuweisen" while its dialog is open: the role chosen.
    assigning: Option<String>,
    call: Option<Call>,
    status: Status,
}

impl Bulk {
    /// Keeps only who can still be chosen: a member left, the caller's
    /// rank or rights changed.
    pub(super) fn settle(&mut self, detail: &ServerDetail, can: impl Fn(&Member) -> bool) {
        self.selected
            .retain(|id| detail.members.iter().any(|m| m.user_id == *id && can(m)));
    }

    /// The checkbox of `member`'s row, in `rect`. Once [`BULK_MAX`] are
    /// chosen, the others are off.
    pub(super) fn checkbox(&mut self, ui: &mut Ui, rect: Rect, member: &Member) {
        let mut on = self.selected.contains(&member.user_id);
        let off = self.call.is_some() || (self.selected.len() >= BULK_MAX && !on);
        let label = texts::members_select(&member.name);
        let response = ui.put(rect, Checkbox::new(&mut on).label(&label).disabled(off));
        if response.changed() {
            if on {
                self.selected.insert(member.user_id);
            } else {
                self.selected.remove(&member.user_id);
            }
            self.status.clear();
        }
    }

    /// The bar over the list: "{n} ausgewählt" and what `rights` allow,
    /// then how the last call went.
    pub(super) fn bar(&mut self, ui: &mut Ui, app: &AppCtx, detail: &ServerDetail, rights: Rights) {
        let status = self.status.current(ui);
        if self.selected.is_empty() && status.is_none() {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let busy = self.call.is_some();
        let assignable = !assignable(app, detail).is_empty();
        controls::row(ui, 8.0, 36.0, |ui| {
            if !self.selected.is_empty() {
                let count = texts::members_selected(self.selected.len());
                let block = text::Block::single(ui, &count, text::UI.weight(600.0), theme.c.text);
                let (rect, shown) = ui.allocate_exact_size(block.size(), egui::Sense::hover());
                block.paint(ui.painter(), rect.min);
                crate::widgets::announce(&shown, egui::Role::Label, &count);
                let button = |label| {
                    Button::new(label)
                        .small()
                        .variant(ButtonVariant::DangerOutline)
                        .disabled(busy)
                };
                if rights.remove && ui.add(button(moderation::moderation_ban())).clicked() {
                    self.ask(ui.ctx(), detail, true);
                }
                if rights.remove && ui.add(button(common::remove())).clicked() {
                    self.ask(ui.ctx(), detail, false);
                }
                let assign = Button::new(texts::members_bulk_assign())
                    .small()
                    .disabled(busy || !assignable);
                if rights.assign && ui.add(assign).clicked() {
                    self.assigning = Some(String::new());
                }
                let clear = Button::new(texts::members_bulk_clear()).small().ghost();
                if ui.add(clear).clicked() {
                    self.selected.clear();
                    self.status.clear();
                }
            }
            if let Some((message, tone)) = &status {
                ui.add(InlineStatus::new(Some(message), *tone));
            }
        });
        ui.add_space(12.0);
    }

    /// The selected members' names, in the list's order.
    fn names(&self, detail: &ServerDetail) -> Vec<(Uuid, String)> {
        detail
            .members
            .iter()
            .filter(|m| self.selected.contains(&m.user_id))
            .map(|m| (m.user_id, m.name.clone()))
            .collect()
    }

    /// The ban (`ban`) or kick question over the selection, as a single
    /// one's with the names in place of its message.
    fn ask(&self, ctx: &egui::Context, detail: &ServerDetail, ban: bool) {
        let n = self.selected.len();
        let names = self
            .names(detail)
            .into_iter()
            .map(|(_, name)| name)
            .collect::<Vec<_>>()
            .join(", ");
        let confirm = if ban {
            Confirm::moderation(
                BAN,
                texts::members_bulk_ban_title(n),
                Some(&names),
                moderation::moderation_ban(),
                Moderation::ban(),
            )
        } else {
            Confirm::moderation(
                KICK,
                texts::members_bulk_kick_title(n),
                Some(&names),
                common::remove(),
                Moderation::kick(),
            )
        };
        controls::ask(ctx, confirm);
    }

    /// Sends what a question or the role dialog decided, and takes the
    /// answer; true once a ban went through, so the ban list reloads.
    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, detail: &ServerDetail) -> bool {
        let ctx = ui.ctx();
        let server = detail.server.id;
        for (key, kind) in [(BAN, Kind::Ban), (KICK, Kind::Kick)] {
            if let Some((true, m)) = controls::answer_moderation(ctx, key) {
                let users: Vec<Uuid> = self.selected.iter().copied().collect();
                let http = app.client.http().clone();
                self.start(app, detail, kind, async move {
                    let reason = Some(m.reason.as_str());
                    match kind {
                        Kind::Ban => http
                            .ban_many(server, &users, reason, m.delete.unwrap_or_default())
                            .await
                            .map(|done| done.refused),
                        _ => http
                            .kick_many(server, &users, reason)
                            .await
                            .map(|done| done.refused),
                    }
                });
            }
        }
        let Some(call) = &self.call else {
            return false;
        };
        let Some(result) = call.pending.take() else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return false;
        };
        let Call { kind, names, .. } = self.call.take().expect("the call");
        match result {
            Ok(refused) => {
                self.selected.clear();
                app.client.refresh_server(server);
                let refused: Vec<&str> = refused
                    .iter()
                    .filter_map(|id| names.get(id).map(String::as_str))
                    .collect();
                if refused.is_empty() {
                    self.status.clear();
                } else {
                    self.status
                        .error(ui, texts::members_bulk_refused(&refused.join(", ")));
                }
                kind == Kind::Ban
            }
            Err(e) => {
                self.status.error(
                    ui,
                    failure_message(&Failure::from_api(&e), chrono::Utc::now()),
                );
                false
            }
        }
    }

    fn start(
        &mut self,
        app: &AppCtx,
        detail: &ServerDetail,
        kind: Kind,
        work: impl Future<Output = Result<Vec<Uuid>, ApiError>> + Send + 'static,
    ) {
        self.status.clear();
        self.call = Some(Call {
            kind,
            names: self.names(detail).into_iter().collect(),
            pending: Pending::spawn(app.client, work),
        });
    }

    /// "Rollen zuweisen" while it is open: one of the roles the caller may
    /// give, then "Zuweisen" gives it to the selection, the owner left out.
    pub(super) fn dialog(&mut self, ctx: &egui::Context, app: &mut AppCtx, detail: &ServerDetail) {
        let Some(chosen) = &mut self.assigning else {
            return;
        };
        let roles = assignable(app, detail);
        let options: Vec<(String, String)> = roles
            .iter()
            .map(|r| (r.id.to_string(), r.name.clone()))
            .collect();
        if !options.iter().any(|(id, _)| id == chosen) {
            match options.first() {
                Some((id, _)) => *chosen = id.clone(),
                None => {
                    self.assigning = None;
                    return;
                }
            }
        }
        let title = texts::members_bulk_assign();
        let output = Modal::new(("bulk-assign", detail.server.id), title).show(
            ctx,
            |ui| {
                let c = Theme::of(ui.ctx()).c;
                let label = texts::members_role();
                let at = ui.cursor().min;
                let block = controls::paint(ui, at, label, text::UI, c.text);
                ui.advance_cursor_after_rect(Rect::from_min_size(
                    at,
                    Vec2::new(ui.available_width(), block.height()),
                ));
                ui.add_space(8.0);
                let select = ui.next_auto_id();
                controls::select(ui, "bulk-assign-role", &options, chosen);
                ui.ctx()
                    .accesskit_node_builder(select, |node| node.set_label(label));
                ui.add_space(20.0);
                let mut out = (false, false);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let submit = Button::new(texts::members_bulk_assign_submit()).primary();
                        out.1 = ui.add(submit).clicked();
                        out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    },
                );
                out
            },
            None,
        );
        let (cancel, submit) = output.inner;
        if submit && let Ok(role) = chosen.parse::<Uuid>() {
            let add: Vec<Uuid> = detail
                .members
                .iter()
                .filter(|m| self.selected.contains(&m.user_id) && m.role != Role::Owner)
                .map(|m| m.user_id)
                .collect();
            let http = app.client.http().clone();
            self.assigning = None;
            self.start(app, detail, Kind::Assign, async move {
                http.set_role_members(role, &add, &[])
                    .await
                    .map(|_| Vec::new())
            });
        } else if cancel || output.close_requested {
            self.assigning = None;
        }
    }
}

/// The custom roles the caller may give, as the role picker decides
/// (GEL-317): ranked below their own and with no flag they lack.
fn assignable<'a>(app: &AppCtx, detail: &'a ServerDetail) -> Vec<&'a ServerRole> {
    let Some(me) = crate::screens::settings::me(app).map(|u| u.id) else {
        return Vec::new();
    };
    detail
        .roles
        .iter()
        .filter(|r| add_lock(me, r, detail).is_none())
        .collect()
}
