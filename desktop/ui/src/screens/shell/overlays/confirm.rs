//! `ConfirmHost` (components/ConfirmHost.tsx, confirm.ts): one question at
//! a time over whatever is open, "Abbrechen" + the confirm button in the
//! footer. A destructive question starts on "Abbrechen", so a held Enter
//! cannot confirm it; a neutral one starts on its confirm button.

use egui::Ui;
use gelabber_i18n::{common, members, server_settings};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::text;
use crate::theme::Theme;
use crate::widgets::{Button, Modal};

/// What a "yes" does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Kick {
        server: Uuid,
        user: Uuid,
    },
    Ban {
        server: Uuid,
        user: Uuid,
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
            ConfirmAction::Kick { server, user },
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
            ConfirmAction::Ban { server, user },
        )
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

/// Draws the question; true once it is answered. `escape` is the Esc the
/// host took away from the dialog underneath.
pub fn show(ui: &mut Ui, app: &mut AppCtx, q: &Question, escape: bool) -> bool {
    let ctx = ui.ctx().clone();
    let answer = dialog(
        &ctx,
        &q.title,
        q.message.as_deref(),
        &q.label,
        q.neutral,
        escape,
    );
    match answer {
        Some(true) => {
            run(&ctx, app, q.action);
            true
        }
        Some(false) => true,
        None => false,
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
    ask(ctx, title, message, label, None, neutral, escape).map(|a| a == Answer::Confirm)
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
    ask(ctx, title, None, label, Some(alternate), true, escape)
}

fn ask(
    ctx: &egui::Context,
    title: &str,
    message: Option<&str>,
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

fn run(ctx: &egui::Context, app: &mut AppCtx, action: ConfirmAction) {
    match action {
        ConfirmAction::Kick { server, user } => app.client.kick(server, user),
        ConfirmAction::Ban { server, user } => app.client.ban(server, user),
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
