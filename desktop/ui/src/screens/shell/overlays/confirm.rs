//! `ConfirmHost` (components/ConfirmHost.tsx, confirm.ts): one question at
//! a time over whatever is open, "Abbrechen" + the confirm button in the
//! footer. A destructive question starts on "Abbrechen", so a held Enter
//! cannot confirm it; a neutral one starts on its confirm button.

use egui::{Rect, Ui, Vec2, pos2};
use gelabber_i18n::{chat, common, members, server_settings};
use url::Url;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::links::Outside;
use crate::route::Route;
use crate::screens::settings::prefs;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Checkbox, Modal, TextField};

/// What a "yes" does. A kick or ban carries the reason typed into the
/// question, for the audit log (GEL-140).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Kick {
        server: Uuid,
        user: Uuid,
        reason: String,
    },
    Ban {
        server: Uuid,
        user: Uuid,
        reason: String,
    },
    DeleteChannel {
        server: Uuid,
        channel: Uuid,
    },
    DeleteCategory {
        server: Uuid,
        category: Uuid,
    },
    LeaveServer {
        server: Uuid,
    },
    /// Signing out ends the call (components/logout.ts).
    Logout,
    /// Ends a friendship (#563); the conversation stays.
    RemoveFriend {
        user: Uuid,
    },
    /// A new friend code; the old one stops working.
    RegenerateFriendCode,
    /// Blocks someone (#565).
    Block {
        user: Uuid,
    },
    /// Opens a link to another site (GEL-161); with `trust` its domain
    /// opens without asking from then on.
    OpenLink {
        link: Outside,
        trust: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Question {
    pub title: String,
    pub message: Option<String>,
    pub label: String,
    /// `tone: "neutral"`: a primary button instead of danger.
    pub neutral: bool,
    pub action: ConfirmAction,
}

impl Question {
    pub fn danger(
        title: impl Into<String>,
        message: Option<&str>,
        label: &str,
        action: ConfirmAction,
    ) -> Self {
        Self {
            title: title.into(),
            message: message.map(str::to_owned),
            label: label.into(),
            neutral: false,
            action,
        }
    }

    /// `MemberActions` kick.
    pub fn kick(server: Uuid, user: Uuid, name: &str) -> Self {
        Self::danger(
            members::moderation_kick_title(name),
            Some(members::moderation_kick_message()),
            common::remove(),
            ConfirmAction::Kick {
                server,
                user,
                reason: String::new(),
            },
        )
    }

    /// `confirmBlock` (blocks/queries.ts, #565).
    pub fn block(user: Uuid, name: &str) -> Self {
        Self::danger(
            gelabber_i18n::blocks::confirm_title(name),
            Some(gelabber_i18n::blocks::confirm_message()),
            gelabber_i18n::blocks::action_block(),
            ConfirmAction::Block { user },
        )
    }

    /// `MemberActions` ban.
    pub fn ban(server: Uuid, user: Uuid, name: &str) -> Self {
        Self::danger(
            members::moderation_ban_title(name),
            Some(members::moderation_ban_message()),
            members::moderation_ban(),
            ConfirmAction::Ban {
                server,
                user,
                reason: String::new(),
            },
        )
    }

    /// "Gelabber verlassen?" before a link to another site opens.
    pub fn open_link(link: Outside) -> Self {
        Self {
            title: chat::leave_title().into(),
            message: Some(chat::leave_message().into()),
            label: chat::leave_open().into(),
            neutral: true,
            action: ConfirmAction::OpenLink { link, trust: false },
        }
    }

    /// `confirmAndLeave` (servers/leave.ts).
    pub fn leave(server: Uuid, name: &str) -> Self {
        Self::danger(
            server_settings::danger_leave_title(name),
            None,
            server_settings::danger_leave_confirm(),
            ConfirmAction::LeaveServer { server },
        )
    }
}

/// Opens `href` in the system browser; a link to another site than this
/// instance (`base`) asks first, unless its domain is trusted (GEL-161).
pub fn open_link(ctx: &egui::Context, base: &Url, href: &str) {
    match Outside::parse(base, href) {
        Some(link) if !link.trusted(&prefs::get(ctx).trusted_domains) => {
            super::ask(ctx, Question::open_link(link));
        }
        _ => crate::platform::open_link(ctx, href),
    }
}

/// Draws the question; true once it is answered. `escape` is the Esc the
/// host took away from the dialog underneath.
pub fn show(ui: &mut Ui, app: &mut AppCtx, q: &mut Question, escape: bool) -> bool {
    let ctx = ui.ctx().clone();
    let mut link_body;
    let mut reason_body;
    let body: Option<&mut dyn FnMut(&mut Ui)> = match &mut q.action {
        ConfirmAction::OpenLink { link, trust } => {
            link_body = |ui: &mut Ui| outside(ui, link, trust);
            Some(&mut link_body)
        }
        ConfirmAction::Kick { reason, .. } | ConfirmAction::Ban { reason, .. } => {
            let id = q.title.clone();
            reason_body = move |ui: &mut Ui| reason_field(ui, &id, reason);
            Some(&mut reason_body)
        }
        _ => None,
    };
    let answer = ask(
        &ctx,
        &q.title,
        q.message.as_deref(),
        body,
        &q.label,
        None,
        q.neutral,
        escape,
    );
    match answer {
        Some(Answer::Confirm) => {
            run(&ctx, app, &q.action);
            true
        }
        Some(_) => true,
        None => false,
    }
}

/// The link's address, its host set apart and breaking anywhere, and the
/// checkbox that trusts its domain.
fn outside(ui: &mut Ui, link: &Outside, trust: &mut bool) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let (before, host, after) = link.parts();
    let mut job = text::Rich::new(text::BODY)
        .push(before, text::BODY, c.muted)
        .push(host, text::BODY.weight(600.0), c.text)
        .push(after, text::BODY, c.muted)
        .wrap(width)
        .into_job();
    job.wrap.break_anywhere = true;
    ui.add_space(4.0);
    let address = text::show(ui, &text::Block::new(ui, job, text::BODY));
    crate::widgets::announce(&address, egui::Role::Label, link.href());
    ui.add_space(16.0);
    // A long domain wraps like the address, so all of it stays in view.
    let label = chat::leave_trust(link.domain());
    let mut job = text::job(&label, text::UI, c.text, Some(width - 28.0));
    job.wrap.break_anywhere = true;
    let block = text::Block::new(ui, job, text::UI);
    let height = block.height().max(21.0);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let check = Rect::from_min_size(pos2(row.left(), row.top() + 0.5), Vec2::splat(20.0));
    ui.put(check, Checkbox::new(trust).label(&label));
    block.paint(ui.painter(), pos2(row.left() + 28.0, row.top()));
    let hit = ui.interact(
        Rect::from_min_size(
            row.min + Vec2::new(28.0, 0.0),
            Vec2::new(block.width(), height),
        ),
        egui::Id::unique("leave-trust-label"),
        egui::Sense::click(),
    );
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hit.clicked() {
        *trust = !*trust;
    }
}

/// The `ConfirmDialog` itself, for every confirm host: the answer once
/// given. Enter answers through the focused button, as in the browser.
pub fn dialog(
    ctx: &egui::Context,
    title: &str,
    message: Option<&str>,
    label: &str,
    neutral: bool,
    escape: bool,
) -> Option<bool> {
    ask(ctx, title, message, None, label, None, neutral, escape).map(|a| a == Answer::Confirm)
}

/// [`dialog`] for a kick or ban: a danger question with the optional
/// reason field (at most [`REASON_MAX`] characters) under its message.
pub fn moderation_dialog(
    ctx: &egui::Context,
    title: &str,
    message: Option<&str>,
    label: &str,
    reason: &mut String,
    escape: bool,
) -> Option<bool> {
    let mut body = |ui: &mut Ui| reason_field(ui, title, reason);
    ask(
        ctx,
        title,
        message,
        Some(&mut body),
        label,
        None,
        false,
        escape,
    )
    .map(|a| a == Answer::Confirm)
}

/// The longest reason the server takes (`REASON_MAX`, GEL-140).
pub const REASON_MAX: usize = 500;

/// The optional reason of a kick or ban, under the question's message.
fn reason_field(ui: &mut Ui, title: &str, reason: &mut String) {
    ui.add_space(16.0);
    let _ = TextField::new(("confirm-reason", title), reason)
        .label(members::moderation_reason_label())
        .char_limit(REASON_MAX)
        .show(ui);
}

/// The answer to a question with two ways to go on (`ConfirmAnswer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Confirm,
    Alternate,
    /// "Abbrechen", Esc or the backdrop.
    Cancel,
}

/// [`dialog`] with `alternate` as a second way to go on between
/// "Abbrechen" and the neutral confirm button (`chooseAction`).
pub fn choose(
    ctx: &egui::Context,
    title: &str,
    label: &str,
    alternate: &str,
    escape: bool,
) -> Option<Answer> {
    ask(ctx, title, None, None, label, Some(alternate), true, escape)
}

/// `body` draws what the question shows under its message.
#[allow(clippy::too_many_arguments)]
fn ask(
    ctx: &egui::Context,
    title: &str,
    message: Option<&str>,
    body: Option<&mut dyn FnMut(&mut Ui)>,
    label: &str,
    alternate: Option<&str>,
    neutral: bool,
    escape: bool,
) -> Option<Answer> {
    let theme = Theme::of(ctx);
    let first = crate::widgets::field::mounted(ctx, egui::Id::unique(("gelabber-confirm", title)));
    let mut answer = None;
    let output = Modal::new(("confirm", title), title).show(
        ctx,
        |ui| {
            if let Some(m) = message {
                let w = ui.available_width();
                let block = text::Block::wrapped(ui, m, text::BODY, theme.c.muted, w);
                let shown = text::show(ui, &block);
                crate::widgets::announce(&shown, egui::Role::Label, m);
            }
            if let Some(body) = body {
                body(ui);
            }
        },
        Some(&mut |ui: &mut Ui| {
            // "Abbrechen" first in the Tab order, the pair at the right end.
            let width = |label: &str, style: text::TextStyle| {
                text::Block::single(ui, label, style, theme.c.text).width() + 34.0
            };
            let total = width(common::cancel(), text::UI)
                + alternate.map_or(0.0, |a| 8.0 + width(a, text::UI))
                + 8.0
                + width(label, text::UI.weight(600.0));
            let (no, other, yes) = ui
                .allocate_ui_with_layout(
                    egui::vec2(total, 36.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let no = ui.add(Button::new(common::cancel()).ghost());
                        let other = alternate.map(|a| ui.add(Button::new(a)));
                        let confirm = Button::new(label);
                        let confirm = if neutral {
                            confirm.primary()
                        } else {
                            confirm.danger()
                        };
                        (no, other, ui.add(confirm))
                    },
                )
                .inner;
            if first {
                if neutral {
                    yes.request_focus();
                } else {
                    no.request_focus();
                }
            }
            if yes.clicked() {
                answer = Some(Answer::Confirm);
            }
            if other.is_some_and(|o| o.clicked()) {
                answer = Some(Answer::Alternate);
            }
            if no.clicked() {
                answer = Some(Answer::Cancel);
            }
        }),
    );
    if output.close_requested || escape {
        answer.get_or_insert(Answer::Cancel);
    }
    answer
}

/// Whether leaving `server` must also leave the page.
fn in_server(route: &Route, server: Uuid) -> bool {
    matches!(
        route,
        Route::Server(id) | Route::Channel(id, _) | Route::ServerSettings(id) if *id == server
    )
}

fn run(ctx: &egui::Context, app: &mut AppCtx, action: &ConfirmAction) {
    match *action {
        ConfirmAction::Kick {
            server,
            user,
            ref reason,
        } => app.client.kick(server, user, reason.clone()),
        ConfirmAction::Ban {
            server,
            user,
            ref reason,
        } => app.client.ban(server, user, reason.clone()),
        ConfirmAction::DeleteChannel { server, channel } => {
            app.client.delete_channel(server, channel)
        }
        ConfirmAction::DeleteCategory { server, category } => {
            app.client.delete_category(server, category)
        }
        ConfirmAction::LeaveServer { server } => {
            crate::screens::shell::leave_server(ctx, app.client, server);
            app.client.leave_server(server);
            if in_server(app.nav.route(), server) {
                app.nav.replace("/");
            }
        }
        ConfirmAction::Logout => crate::screens::shell::user_panel::sign_out(app),
        ConfirmAction::RemoveFriend { user } => app
            .client
            .friend_action(gelabber_client::FriendAction::Remove, user),
        ConfirmAction::RegenerateFriendCode => app.client.regenerate_friend_code(),
        ConfirmAction::Block { user } => app.client.block_user(user),
        ConfirmAction::OpenLink { ref link, trust } => {
            if trust {
                prefs::update(ctx, |p| {
                    crate::links::trust(&mut p.trusted_domains, link.domain())
                });
            }
            crate::platform::open_link(ctx, link.href());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::in_server;
    use crate::route::Route;
    use uuid::Uuid;

    /// Leaving a server leaves its pages, and only its pages: from the
    /// rail, another server's page or the DMs stay open.
    #[test]
    fn leaving_another_server_keeps_the_route() {
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        assert!(in_server(&Route::Channel(a, c), a));
        assert!(in_server(&Route::Server(a), a));
        assert!(in_server(&Route::ServerSettings(a), a));
        assert!(!in_server(&Route::Channel(b, c), a));
        assert!(!in_server(&Route::Server(b), a));
        assert!(!in_server(&Route::Dms, a));
    }
}
