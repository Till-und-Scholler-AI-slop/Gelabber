//! "Gesperrt": who may not join again, and the way out of it.

use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ApiError, Ban};
use gelabber_i18n::server_settings as texts;
use uuid::Uuid;

use super::Load;
use super::rows::{list_top, row_frame};
use crate::app::AppCtx;
use crate::rules::{Failure, failure_message};
use crate::screens::settings::controls::hint;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::{Avatar, Button, InlineStatus, Presence};

#[derive(Default)]
pub(super) struct Bans {
    list: Option<Result<Vec<Ban>, ApiError>>,
    load: Load<Vec<Ban>>,
    unban: Load<()>,
    /// "Alle Einladungslinks widerrufen" on its way (GEL-121): how many it
    /// revoked.
    revoke_all: Load<usize>,
    /// The links went: the invites read themselves again.
    revoked: bool,
    status: Status,
}

impl Bans {
    fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            http.bans(server).await
        }));
    }

    /// `banned`: someone was banned meanwhile.
    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, server: Uuid, banned: bool) {
        if banned || (self.list.is_none() && self.load.is_none()) {
            self.reload(app, server);
        }
        if let Some(r) = poll(&mut self.load) {
            self.list = Some(r);
        }
        if controls::answer(ui.ctx(), &revoke_key(server)) == Some(true) {
            let http = app.client.http().clone();
            self.status.clear();
            self.revoke_all = Some(Pending::spawn(app.client, async move {
                http.revoke_all_invites(server).await
            }));
        }
        if let Some(r) = poll(&mut self.revoke_all) {
            match r {
                Ok(0) => self.status.success(ui, texts::bans_revoke_all_none()),
                Ok(n) => self.status.success(ui, texts::bans_revoked_all(n)),
                Err(e) => self.status.error(
                    ui,
                    failure_message(&Failure::from_api(&e), chrono::Utc::now()),
                ),
            }
            self.revoked = true;
        }
        if let Some(r) = poll(&mut self.unban) {
            if let Err(e) = r {
                app.toasts
                    .failure(texts::error_member_not_unbanned(), None, &e);
            }
            self.reload(app, server);
        }
        let list = self.list.as_ref().and_then(|list| list.as_ref().ok());
        let confirmed = list.into_iter().flatten().find(|ban| {
            controls::answer(ui.ctx(), &format!("unban:{}", ban.user_id)) == Some(true)
        });
        if let Some(user) = confirmed.map(|ban| ban.user_id) {
            let http = app.client.http().clone();
            self.unban = Some(Pending::spawn(app.client, async move {
                http.unban(server, user).await
            }));
        }
    }

    /// True once after every invite link was revoked.
    pub(super) fn take_revoked(&mut self) -> bool {
        std::mem::take(&mut self.revoked)
    }

    /// The list; `manage` (`manage_server`) offers, while someone is banned,
    /// to revoke every invite link (GEL-121).
    pub(super) fn section(&mut self, ui: &mut Ui, app: &AppCtx, server: Uuid, manage: bool) {
        let list = match &self.list {
            None => return hint(ui, texts::bans_loading()),
            Some(Err(_)) => {
                let pending = self.load.is_some();
                if crate::widgets::load_error(ui, texts::bans_load_failed(), pending) {
                    self.reload(app, server);
                }
                return;
            }
            Some(Ok(list)) if list.is_empty() => return hint(ui, texts::bans_empty()),
            Some(Ok(list)) => list.clone(),
        };
        list_top(ui);
        for ban in &list {
            row(ui, app, ban);
        }
        ui.add_space(space::S4);
        hint(ui, texts::bans_hint());
        if !manage {
            return;
        }
        ui.add_space(space::S4);
        controls::row(ui, space::S3, control::MD, |ui| {
            let label = texts::bans_revoke_all();
            let revoke = Button::new(label)
                .small()
                .pending(self.revoke_all.is_some().then_some(label));
            if ui.add(revoke).clicked() {
                controls::ask(
                    ui.ctx(),
                    Confirm::danger(
                        &revoke_key(server),
                        texts::bans_revoke_all_title(),
                        Some(texts::bans_revoke_all_message()),
                        texts::invites_revoke(),
                    ),
                );
            }
            if let Some((m, t)) = self.status.current(ui) {
                ui.add(InlineStatus::new(Some(&m), t));
            }
        });
    }
}

fn revoke_key(server: Uuid) -> String {
    format!("revoke-all:{server}")
}

fn row(ui: &mut Ui, app: &AppCtx, ban: &Ban) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let rect = row_frame(ui);
    let av = Rect::from_min_size(pos2(rect.left(), rect.top() + 11.5), vec2(32.0, 32.0));
    Avatar::new(Some(ban.user_id), &ban.name)
        .image(ban.avatar_url.as_deref(), app.images)
        .presence(Some(Presence::Offline))
        .paint(ui, av);
    let button = Button::new(texts::bans_unban()).small();
    let bw = button.natural_width(ui);
    let left = av.right() + space::S3;
    let room = (rect.right() - bw - space::S3 - left).max(0.0);
    let line = crate::screens::shell::common::line;
    let name = line(ui, &ban.name, text::UI, c.text, room);
    let about = about(ban);
    let under: Block = line(ui, &about, controls::HINT, c.muted, room);
    let y = rect.top() + (55.0 - (name.height() + 2.0 + under.height())) / 2.0;
    name.paint(ui.painter(), pos2(left, y));
    let at = pos2(left, y + name.height() + 2.0);
    under.paint(ui.painter(), at);
    // Hovered, the line says who banned, when, and a long reason whole.
    let whole = details(ban);
    let shown = ui
        .interact(
            Rect::from_min_size(at, under.size()),
            Id::unique(("ban-line", ban.user_id)),
            Sense::hover(),
        )
        .on_hover_text(&whole);
    shown.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &whole));
    let br = Rect::from_min_size(
        pos2(rect.right() - bw, rect.center().y - 16.5),
        vec2(bw, control::SM),
    );
    controls::place(ui, UiBuilder::new().max_rect(br), |ui| {
        if ui.add(button).clicked() {
            controls::ask(
                ui.ctx(),
                Confirm {
                    key: format!("unban:{}", ban.user_id),
                    title: texts::bans_unban_title(&ban.name),
                    message: Some(texts::bans_unban_message().into()),
                    label: texts::bans_unban().into(),
                    neutral: true,
                    moderation: None,
                },
            );
        }
    });
}

fn banned_by(ban: &Ban) -> String {
    match &ban.banned_by_name {
        Some(name) => texts::bans_banned_by(name),
        None => texts::bans_deleted_account().to_owned(),
    }
}

/// Under a banned account's name: the reason, else who banned it (GEL-118).
fn about(ban: &Ban) -> String {
    ban.reason.clone().unwrap_or_else(|| banned_by(ban))
}

/// Everything about a ban, for the tooltip and a screen reader.
fn details(ban: &Ban) -> String {
    let reason = ban.reason.as_deref().map(texts::bans_reason);
    [crate::rules::format_day(ban.banned_at), banned_by(ban)]
        .into_iter()
        .chain(reason)
        .collect::<Vec<_>>()
        .join(", ")
}
