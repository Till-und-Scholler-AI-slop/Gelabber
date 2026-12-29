//! A kick or a ban from a member's row: the question and what it sends.

use egui::Ui;
use gelabber_client::Member;
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::Load;
use crate::app::AppCtx;
use crate::screens::settings::controls::{self, Confirm};
use crate::screens::shell::overlays::confirm::Moderation as Asked;
use crate::task::{Pending, poll};

#[derive(Default)]
pub(super) struct Moderation {
    /// Who a question is about.
    target: Option<Uuid>,
    /// A ban on its way; the ban list reloads once it is in.
    ban: Load<()>,
}

impl Moderation {
    pub(super) fn ask_kick(&mut self, ctx: &egui::Context, member: &Member) {
        self.target = Some(member.user_id);
        controls::ask(
            ctx,
            Confirm::moderation(
                &format!("kick:{}", member.user_id),
                texts::moderation_kick_title(&member.name),
                Some(texts::moderation_kick_message()),
                common::remove(),
                Asked::kick(),
            ),
        );
    }

    pub(super) fn ask_ban(&mut self, ctx: &egui::Context, member: &Member) {
        self.target = Some(member.user_id);
        controls::ask(
            ctx,
            Confirm::moderation(
                &format!("ban:{}", member.user_id),
                texts::moderation_ban_title(&member.name),
                Some(&gelabber_i18n::members::moderation_ban_message(
                    &member.name,
                )),
                texts::moderation_ban(),
                Asked::ban(),
            ),
        );
    }

    /// Sends what was confirmed; true once a ban was answered.
    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, server: Uuid) -> bool {
        if let Some(user) = self.target {
            if let Some((true, moderation)) =
                controls::answer_moderation(ui.ctx(), &format!("kick:{user}"))
            {
                app.client.kick(server, user, moderation.reason);
                self.target = None;
            } else if let Some((true, moderation)) =
                controls::answer_moderation(ui.ctx(), &format!("ban:{user}"))
            {
                // Not the client's op: a list fetched beside it raced the ban.
                let http = app.client.http().clone();
                let announce =
                    app.client
                        .removal_notice(server, user, gelabber_i18n::servers::member_banned);
                self.ban = Some(Pending::spawn(app.client, async move {
                    let delete = moderation.delete.unwrap_or_default();
                    http.ban(server, user, Some(&moderation.reason), delete)
                        .await
                        .map(|()| announce())
                }));
                self.target = None;
            }
        }
        match poll(&mut self.ban) {
            None => return false,
            Some(Ok(())) => app.client.refresh_server(server),
            Some(Err(e)) => app
                .toasts
                .failure(texts::error_member_not_banned(), None, &e),
        }
        true
    }
}
