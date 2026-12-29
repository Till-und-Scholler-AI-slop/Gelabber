//! "Inaktive Mitglieder entfernen" (web PruneMembers.tsx, GEL-126): pick how
//! long, see how many that removes, confirm. Moderators only; the server
//! spares the owner, the caller and whoever ranks at or above them.

use egui::{Id, Rect, Ui, Vec2, pos2};
use gelabber_client::{Prune, PruneCount};
use gelabber_i18n::{common, server_settings as texts, servers};
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Confirm};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{Button, Checkbox, Modal};

/// The confirmation's key.
const CONFIRM: &str = "prune-members";

/// The open dialog.
pub(super) struct Dialog {
    prune: Prune,
    /// The count for `prune`: `None` while it loads, `Err` when it failed.
    count: Option<Result<u64, ()>>,
    counting: Load<PruneCount>,
    removing: Load<PruneCount>,
}

impl Default for Dialog {
    fn default() -> Self {
        Self {
            prune: Prune {
                days: 30,
                roles: false,
            },
            count: None,
            counting: None,
            removing: None,
        }
    }
}

impl Dialog {
    /// Draws the dialog; false once it closes.
    pub(super) fn show(&mut self, ctx: &egui::Context, app: &mut AppCtx, server: Uuid) -> bool {
        if self.count.is_none() && self.counting.is_none() {
            let (http, prune) = (app.client.http().clone(), self.prune);
            self.counting = Some(Pending::spawn(app.client, async move {
                http.prunable(server, prune).await
            }));
        }
        if let Some(r) = poll(&mut self.counting) {
            self.count = Some(r.map(|c| c.count).map_err(|_| ()));
        }
        if let Some(answer) = controls::answer(ctx, CONFIRM)
            && answer
        {
            let (http, prune) = (app.client.http().clone(), self.prune);
            self.removing = Some(Pending::spawn(app.client, async move {
                http.prune(server, prune).await
            }));
        }
        match poll(&mut self.removing) {
            Some(Ok(done)) => {
                app.toasts.notify(servers::members_pruned(done.count));
                app.client.refresh_server(server);
                return false;
            }
            Some(Err(e)) => {
                app.toasts
                    .failure(servers::error_members_not_pruned(), None, &e);
                self.recount();
            }
            None => {}
        }
        let pending = self.removing.is_some();
        let count = self.count.and_then(Result::ok).filter(|n| *n > 0);
        let output = Modal::new(("prune-members", server), texts::prune_title()).show(
            ctx,
            |ui| {
                let changed = self.choices(ui);
                ui.add_space(16.0);
                self.count_line(ui);
                ui.add_space(20.0);
                let mut out = (false, false);
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 36.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        out.1 = ui
                            .add(
                                Button::new(texts::prune_submit())
                                    .danger()
                                    .disabled(count.is_none())
                                    .pending(pending.then_some(texts::prune_pending())),
                            )
                            .clicked();
                        out.0 = ui.add(Button::new(common::cancel()).ghost()).clicked();
                    },
                );
                (out.0, out.1, changed)
            },
            None,
        );
        let (cancel, submit, changed) = output.inner;
        if changed {
            self.recount();
        }
        // The confirmation sits over the dialog: its Esc is the question's.
        if controls::asking(ctx) {
            return true;
        }
        // Closed now, the removal would go on and nothing would say how it
        // ended.
        if pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return true;
        }
        if cancel || output.close_requested {
            return false;
        }
        if submit && let Some(count) = count {
            controls::ask(
                ctx,
                Confirm::danger(
                    CONFIRM,
                    texts::prune_confirm_title(count),
                    Some(texts::prune_confirm_message()),
                    common::remove(),
                ),
            );
        }
        if self.counting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        true
    }

    /// The count is asked again for the current choice.
    fn recount(&mut self) {
        self.count = None;
        self.counting = None;
    }

    /// The hint, "Zeitraum ohne Aktivität" with its chips and "Mitglieder
    /// mit Rollen einbeziehen"; true when the choice changed.
    fn choices(&mut self, ui: &mut Ui) -> bool {
        let theme = Theme::of(ui.ctx());
        let c = &theme.c;
        controls::hint(ui, texts::prune_hint());
        ui.add_space(16.0);
        let at = ui.cursor().min;
        let label = controls::paint(ui, at, texts::prune_days(), text::UI, c.text);
        ui.advance_cursor_after_rect(Rect::from_min_size(
            at,
            Vec2::new(ui.available_width(), label.height()),
        ));
        ui.add_space(8.0);
        let labels: Vec<String> = Prune::DAYS
            .iter()
            .map(|d| texts::prune_day_option(*d))
            .collect();
        let options: Vec<&str> = labels.iter().map(String::as_str).collect();
        let selected = Prune::DAYS
            .iter()
            .position(|d| *d == self.prune.days)
            .unwrap_or(1);
        let mut changed = false;
        if let Some(i) = controls::chips(ui, "prune-days", &options, selected, 32.0, None) {
            self.prune.days = Prune::DAYS[i];
            changed = true;
        }
        ui.add_space(16.0);
        changed | self.roles_row(ui)
    }

    /// A checkbox with its label and, under it, who is never removed.
    fn roles_row(&mut self, ui: &mut Ui) -> bool {
        let c = Theme::of(ui.ctx()).c;
        let label = texts::prune_roles();
        let width = ui.available_width();
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, 21.0), egui::Sense::hover());
        let check = Rect::from_min_size(pos2(row.left(), row.center().y - 10.0), Vec2::splat(20.0));
        let before = self.prune.roles;
        ui.put(check, Checkbox::new(&mut self.prune.roles).label(label));
        let block = Block::single(ui, label, text::UI, c.text);
        block.paint(ui.painter(), pos2(row.left() + 28.0, row.top()));
        let hit = ui.interact(
            Rect::from_min_size(
                row.min + Vec2::new(28.0, 0.0),
                Vec2::new(block.width(), 21.0),
            ),
            Id::unique("prune-roles-label"),
            egui::Sense::click(),
        );
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit.clicked() {
            self.prune.roles = !self.prune.roles;
        }
        ui.horizontal(|ui| {
            ui.add_space(28.0);
            ui.vertical(|ui| {
                text::label(ui, texts::prune_roles_hint(), text::META, c.muted);
            });
        });
        self.prune.roles != before
    }

    /// "Das entfernt 3 Mitglieder.", read out as it changes (`aria-live`).
    fn count_line(&self, ui: &mut Ui) {
        let c = Theme::of(ui.ctx()).c;
        let line = match self.count {
            None => texts::prune_counting().to_owned(),
            Some(Err(())) => texts::prune_count_failed().to_owned(),
            Some(Ok(n)) => texts::prune_count(n),
        };
        let shown = text::label(ui, &line, text::UI, c.text);
        shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &line));
        ui.ctx().accesskit_node_builder(shown.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });
    }
}
