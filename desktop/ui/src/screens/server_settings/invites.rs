//! "Einladungen": the active links, then whether joining takes an approval.

use egui::{Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ApiError, Invite, Role, RoleColor, ServerDetail};
use gelabber_i18n::{common, server_settings as texts};
use uuid::Uuid;

use super::dates::{expiry, medium_date};
use super::rows::{list_top, more_menu, row_frame_of};
use super::{Load, State, roles};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::settings::controls::hint;
use crate::screens::settings::controls::{self, Confirm, Status};
use crate::screens::shell::dialogs::{self, InviteState};
use crate::task::{Pending, poll};
use crate::text;
use crate::theme::{Theme, control, space};
use crate::widgets::{Avatar, Badge, Button, IconButton, InlineStatus};

pub(super) mod approval;

/// How long the copy button says it copied.
const COPIED_SECS: f64 = 1.5;

#[derive(Default)]
pub(super) struct Invites {
    list: Option<Result<Vec<Invite>, ApiError>>,
    load: Load<Vec<Invite>>,
    status: Status,
    revoke: Load<()>,
    /// The link last copied, and when.
    copied: Option<(String, f64)>,
    /// "Link erstellen": the shell's invite dialog.
    inviting: Option<Box<InviteState>>,
    /// "Beitritt nur mit Freigabe" (GEL-153).
    pub(super) approval: approval::JoinApproval,
}

impl Invites {
    pub(super) fn reload(&mut self, app: &AppCtx, server: Uuid) {
        let http = app.client.http().clone();
        self.load = Some(Pending::spawn(app.client, async move {
            http.invites(server).await
        }));
    }

    pub(super) fn poll(&mut self, ui: &Ui, app: &mut AppCtx, detail: &ServerDetail) {
        let server = detail.server.id;
        self.approval.poll(app, &detail.server);
        if self.list.is_none() && self.load.is_none() {
            self.reload(app, server);
        }
        if let Some(r) = poll(&mut self.load) {
            self.list = Some(r);
        }
        if let Some(r) = poll(&mut self.revoke) {
            match r {
                Ok(()) => self.status.success(ui, texts::invites_revoked()),
                Err(e) => app
                    .toasts
                    .failure(texts::error_invite_not_revoked(), None, &e),
            }
            self.reload(app, server);
        }
        let list = self.list.as_ref().and_then(|list| list.as_ref().ok());
        let confirmed = list
            .into_iter()
            .flatten()
            .find(|invite| controls::answer(ui.ctx(), &revoke_key(&invite.code)) == Some(true));
        if let Some(code) = confirmed.map(|invite| invite.code.clone()) {
            let http = app.client.http().clone();
            self.revoke = Some(Pending::spawn(app.client, async move {
                http.revoke_invite(&code).await
            }));
        }
    }

    pub(super) fn dialog(&mut self, ui: &mut Ui, app: &mut AppCtx, server: Uuid) {
        if let Some(dialog) = &mut self.inviting
            && !dialogs::invite_dialog(ui, app, dialog)
        {
            dialogs::close_invite(app.client, dialog);
            self.inviting = None;
            self.reload(app, server);
        }
    }

    /// The visit ends, and a dialog left open with it.
    pub(super) fn leave(&mut self, app: &AppCtx) {
        if let Some(open) = self.inviting.take() {
            dialogs::close_invite(app.client, &open);
        }
    }
}

fn revoke_key(code: &str) -> String {
    format!("revoke:{code}")
}

/// Whether a copy can land anywhere: without a display server (Linux) there
/// is no clipboard, and egui would drop the text without a word.
fn clipboard_reachable() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some()
    } else {
        true
    }
}

/// "3-mal benutzt, läuft in 6 Tagen ab".
pub(crate) fn invite_line(invite: &Invite, now_ms: f64) -> String {
    let uses = match invite.max_uses {
        Some(max) => texts::invites_uses_of(invite.uses, max),
        None => texts::invites_uses(invite.uses),
    };
    format!("{uses}, {}", expiry(invite.expires_at.as_ref(), now_ms))
}

/// The roles a link gives (GEL-127) as chips, in list order.
fn link_role_chips(invite: &Invite, detail: &ServerDetail) -> Vec<(String, RoleColor)> {
    gelabber_client::rank::role_order(detail)
        .into_iter()
        .filter(|id| invite.role_ids.contains(id))
        .filter_map(|id| detail.role(id))
        .map(|role| (role.name.clone(), role.color))
        .collect()
}

/// The page; true once Enter in the question's field asks to save.
pub(super) fn section(
    ui: &mut Ui,
    app: &mut AppCtx,
    st: &mut State,
    detail: &ServerDetail,
) -> bool {
    let server = detail.server.id;
    let opened_at = st.opened_at;
    let s = &mut st.invites;
    let may_invite = app
        .client
        .with_state(|state| state.server(server).unwrap_or(&detail.server).may_invite());
    let status = s.status.current(ui);
    if may_invite || status.is_some() {
        controls::row(ui, space::S3, control::MD, |ui| {
            if may_invite
                && ui
                    .add(Button::new(texts::invites_create()).primary())
                    .clicked()
            {
                let name = &detail.server.name;
                s.inviting = Some(Box::new(InviteState::new(server, name)));
            }
            if let Some((m, t)) = status {
                ui.add(InlineStatus::new(Some(&m), t));
            }
        });
        ui.add_space(space::S4);
    }
    links(ui, app, s, detail, opened_at);
    if detail.server.role != Role::Owner {
        return false;
    }
    ui.add_space(space::S8);
    s.approval.section(ui, app, &detail.server)
}

fn links(ui: &mut Ui, app: &AppCtx, s: &mut Invites, detail: &ServerDetail, now_ms: f64) {
    match &s.list {
        None => hint(ui, texts::invites_loading()),
        Some(Err(_)) => {
            let pending = s.load.is_some();
            if crate::widgets::load_error(ui, texts::invites_load_failed(), pending) {
                s.reload(app, detail.server.id);
            }
        }
        Some(Ok(list)) if list.is_empty() => hint(ui, texts::invites_empty()),
        Some(Ok(list)) => {
            let list = list.clone();
            list_top(ui);
            for invite in &list {
                link(ui, app, s, detail, invite, now_ms);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Pick {
    Revoke,
}

fn link(
    ui: &mut Ui,
    app: &AppCtx,
    s: &mut Invites,
    detail: &ServerDetail,
    invite: &Invite,
    now_ms: f64,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let line = crate::screens::shell::common::line;
    let actions_w = 2.0 * control::SM + space::S1;
    let text_w = (ui.available_width() - 32.0 - 2.0 * space::S3 - actions_w).max(0.0);
    let given = link_role_chips(invite, detail);
    let chips = roles::chip_lines(ui, &given, text_w);
    let chips_h = match chips.len() {
        0 => 0.0,
        n => space::S2 + roles::chip_lines_height(n),
    };
    let rect = row_frame_of(ui, 56.0 + chips_h);
    let av = Rect::from_min_size(pos2(rect.left(), rect.center().y - 16.5), vec2(32.0, 32.0));
    Avatar::new(Some(invite.created_by), &invite.creator_name)
        .image(invite.creator_avatar_url.as_deref(), app.images)
        .paint(ui, av);
    let left = av.right() + space::S3;
    let title = texts::invites_link_of(&invite.creator_name);
    let direct = invite.admits_directly && detail.server.join_approval;
    let name = line(ui, &title, text::UI, c.text, text_w);
    let under = line(
        ui,
        &invite_line(invite, now_ms),
        controls::HINT,
        c.muted,
        text_w,
    );
    let total = name.height() + 2.0 + under.height();
    let y = rect.top() + (55.0 - total) / 2.0;
    name.paint(ui.painter(), pos2(left, y));
    under.paint(ui.painter(), pos2(left, y + name.height() + 2.0));
    // The code and the day it was made are for who looks closely.
    let date = medium_date(invite.created_at);
    let about = ui
        .interact(
            Rect::from_min_size(pos2(left, y), vec2(text_w, total)),
            Id::unique(("invite-line", &invite.code)),
            Sense::hover(),
        )
        .on_hover_text(texts::invites_created(&invite.code, &date));
    about.widget_info(|| {
        let said = format!("{title}, {}", invite_line(invite, now_ms));
        egui::WidgetInfo::labeled(egui::Role::Label, true, said)
    });
    if direct {
        let at = pos2(
            left + name.width() + space::S2,
            y + name.height() / 2.0 - 10.0,
        );
        let room = (left + text_w - at.x).max(0.0);
        let said = texts::approval_admits_directly();
        controls::place(
            ui,
            UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(room, 20.0))),
            |ui| {
                let badge = ui.add(Badge::new(said));
                crate::widgets::announce(&badge, egui::Role::Label, said);
            },
        );
    }
    for (i, line) in chips.iter().enumerate() {
        let top = y + total + space::S2 + i as f32 * 32.0;
        let id = Id::unique(("invite-role-chips", &invite.code));
        roles::chip_line(ui, id, pos2(left, top), line);
    }
    let now = ui.input(|i| i.time);
    let copied =
        matches!(&s.copied, Some((code, at)) if *code == invite.code && now - at < COPIED_SECS);
    let more = Rect::from_min_size(
        pos2(rect.right() - control::SM, rect.center().y - 16.5),
        vec2(control::SM, control::SM),
    );
    let copy = more.translate(vec2(-control::SM - space::S1, 0.0));
    let (icon, label) = if copied {
        (Icon::Check, common::copied().to_owned())
    } else {
        (Icon::Copy, texts::invites_copy(&invite.creator_name))
    };
    let pressed = controls::place(ui, UiBuilder::new().max_rect(copy), |ui| {
        ui.add(IconButton::new(icon, &label).at(copy)).clicked()
    });
    if pressed {
        if clipboard_reachable() {
            ui.ctx()
                .copy_text(app.client.http().invite_link(&invite.code));
            s.copied = Some((invite.code.clone(), now));
            s.status.clear();
        } else {
            s.status.error(ui, texts::invites_copy_failed(&invite.code));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(COPIED_SECS));
    }
    let label = texts::more_actions_for(&invite.creator_name);
    let picks = [(texts::invites_revoke(), Pick::Revoke)];
    if let Some(Pick::Revoke) =
        more_menu(ui, ("invite", &invite.code), more, &label, &picks, |_| true)
    {
        controls::ask(
            ui.ctx(),
            Confirm::danger(
                &revoke_key(&invite.code),
                texts::invites_revoke_title(),
                Some(texts::invites_revoke_message()),
                texts::invites_revoke(),
            ),
        );
    }
}
