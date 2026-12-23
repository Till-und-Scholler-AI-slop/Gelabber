//! `ConfirmHost` (components/ConfirmHost.tsx, confirm.ts): one question at
//! a time over whatever is open, "Abbrechen" + the confirm button in the
//! footer. A destructive question starts on "Abbrechen", so a held Enter
//! cannot confirm it; a neutral one starts on its confirm button.

use egui::{Rect, Ui, Vec2, pos2};
use gelabber_client::{DeleteMessages, PauseJoins, Timeout};
use gelabber_i18n::{chat, common, members, server_settings, servers, shell};
use url::Url;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::links::Outside;
use crate::route::Route;
use crate::screens::settings::{controls, prefs};
use crate::text;
use crate::theme::{Theme, space};
use crate::widgets::{Button, Checkbox, Modal, TextField};

/// What a kick or ban question asks besides "yes": the reason, for the
/// audit log (GEL-140) and the ban list, and for a ban how far back the
/// member's messages are deleted (GEL-118).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moderation {
    pub reason: String,
    /// `None` on a kick, which deletes nothing.
    pub delete: Option<DeleteMessages>,
}

impl Moderation {
    pub fn kick() -> Self {
        Self::default()
    }

    /// Deletes no messages until another choice is made.
    pub fn ban() -> Self {
        Self {
            delete: Some(DeleteMessages::None),
            ..Self::default()
        }
    }
}

/// What a "yes" does. A kick or ban carries what was filled into the
/// question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Kick {
        server: Uuid,
        user: Uuid,
        moderation: Moderation,
    },
    Ban {
        server: Uuid,
        user: Uuid,
        moderation: Moderation,
    },
    /// A timeout of one of [`Timeout::SECONDS`] (GEL-113), with the reason
    /// for the audit log.
    Timeout {
        server: Uuid,
        user: Uuid,
        seconds: u32,
        reason: String,
    },
    /// A pause of every way into the server (GEL-157), for one of
    /// [`PauseJoins::HOURS`].
    PauseJoins {
        server: Uuid,
        pause: PauseJoins,
    },
    DeleteChannel {
        server: Uuid,
        channel: Uuid,
    },
    DeleteCategory {
        server: Uuid,
        category: Uuid,
    },
    /// A post with every reply (GEL-272).
    DeletePost {
        forum: Uuid,
        post: Uuid,
    },
    LeaveServer {
        server: Uuid,
    },
    /// Leaves a group of friends (GEL-311).
    LeaveGroup {
        group: Uuid,
    },
    /// Signing out (components/logout.tsx). With nothing to lose,
    /// `dont_ask` is the checkbox that ends the question on this device.
    Logout {
        dont_ask: Option<bool>,
    },
    /// Another account of this instance, or the sign-in of one more
    /// (GEL-281), where that ends a call or an edit.
    SwitchAccount {
        change: crate::app::AccountChange,
    },
    /// Every account of this instance signed out (GEL-281).
    SignOutAll,
    /// Ends a friendship (#563); the conversation stays.
    RemoveFriend {
        user: Uuid,
    },
    /// A new friend code; the old one stops working.
    RegenerateFriendCode,
    /// Blocks someone (#565); `name` for the toast.
    Block {
        user: Uuid,
        name: String,
    },
    /// Deletes a scheduled message (GEL-96).
    DeleteScheduled {
        id: Uuid,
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
                moderation: Moderation::kick(),
            },
        )
    }

    /// "Auszeit …" (GEL-113): the length to choose, then the reason. Starts
    /// on 10 minutes, like the web.
    pub fn timeout(server: Uuid, user: Uuid, name: &str) -> Self {
        Self::danger(
            members::moderation_timeout_title(name),
            None,
            members::moderation_timeout_give(),
            ConfirmAction::Timeout {
                server,
                user,
                seconds: 600,
                reason: String::new(),
            },
        )
    }

    /// "Beitritte pausieren…" (GEL-157): how long, and whether new direct
    /// messages pause too. Starts on an hour, without them.
    pub fn pause_joins(server: Uuid) -> Self {
        Self {
            title: servers::pause_joins_title().into(),
            message: Some(servers::pause_joins_message().into()),
            label: servers::pause_joins_confirm().into(),
            neutral: true,
            action: ConfirmAction::PauseJoins {
                server,
                pause: PauseJoins {
                    hours: Some(1),
                    dms: false,
                },
            },
        }
    }

    /// Ends a friendship (#563): the friend list's question, which the
    /// person menu and the profile ask too (GEL-313).
    pub fn remove_friend(user: Uuid, name: &str) -> Self {
        use gelabber_i18n::friends as t;
        Self::danger(
            t::action_remove_confirm(name),
            Some(t::action_remove_hint()),
            t::action_remove(),
            ConfirmAction::RemoveFriend { user },
        )
    }

    /// `confirmBlock` (blocks/queries.ts, #565).
    pub fn block(user: Uuid, name: &str) -> Self {
        Self::danger(
            gelabber_i18n::blocks::confirm_title(name),
            Some(gelabber_i18n::blocks::confirm_message()),
            gelabber_i18n::blocks::action_block(),
            ConfirmAction::Block {
                user,
                name: name.to_owned(),
            },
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
                moderation: Moderation::ban(),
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

    /// "Von Gelabber abmelden?" (components/logout.tsx) with what would be
    /// lost, one sentence each, or else with the checkbox.
    pub fn sign_out(lost: &[&str]) -> Self {
        let message = (!lost.is_empty()).then(|| lost.join(" "));
        Self::danger(
            shell::logout_title(),
            message.as_deref(),
            shell::logout_confirm(),
            ConfirmAction::Logout {
                dont_ask: lost.is_empty().then_some(false),
            },
        )
    }

    /// "Konto wechseln?" with what the switch ends, one sentence each.
    pub fn switch_account(change: crate::app::AccountChange, lost: &[&str]) -> Self {
        Self {
            title: shell::accounts_switch_title().into(),
            message: Some(lost.join(" ")),
            label: shell::accounts_switch_confirm().into(),
            neutral: true,
            action: ConfirmAction::SwitchAccount { change },
        }
    }

    /// "Von allen Konten abmelden?" with what would be lost.
    pub fn sign_out_all(lost: &[&str]) -> Self {
        let message = (!lost.is_empty()).then(|| lost.join(" "));
        Self::danger(
            shell::accounts_sign_out_all_title(),
            message.as_deref(),
            shell::accounts_sign_out_all_confirm(),
            ConfirmAction::SignOutAll,
        )
    }

    /// "„{name}“ verlassen?" for a group (GEL-311): one's own messages
    /// stay.
    pub fn leave_group(group: Uuid, name: &str) -> Self {
        Self::danger(
            gelabber_i18n::dms::group_leave_title(name),
            Some(gelabber_i18n::dms::group_leave_note()),
            gelabber_i18n::dms::group_leave(),
            ConfirmAction::LeaveGroup { group },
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
    let mut escape = escape;
    let mut link_body;
    let mut moderation_body;
    let mut timeout_body;
    let mut pause_body;
    let mut logout_body;
    let body: Option<&mut dyn FnMut(&mut Ui)> = match &mut q.action {
        ConfirmAction::OpenLink { link, trust } => {
            link_body = |ui: &mut Ui| outside(ui, link, trust);
            Some(&mut link_body)
        }
        ConfirmAction::Kick { moderation, .. } | ConfirmAction::Ban { moderation, .. } => {
            escape = escape_past_select(&ctx, moderation, escape);
            let id = q.title.clone();
            moderation_body = move |ui: &mut Ui| moderation_fields(ui, &id, moderation);
            Some(&mut moderation_body)
        }
        ConfirmAction::Timeout {
            seconds, reason, ..
        } => {
            let id = q.title.clone();
            timeout_body = move |ui: &mut Ui| {
                durations(ui, seconds);
                ui.add_space(16.0);
                let _ = TextField::new(("confirm-reason", id.as_str()), reason)
                    .label(members::moderation_reason_label())
                    .char_limit(REASON_MAX)
                    .show(ui);
            };
            Some(&mut timeout_body)
        }
        ConfirmAction::PauseJoins { pause, .. } => {
            pause_body = |ui: &mut Ui| pause_fields(ui, pause);
            Some(&mut pause_body)
        }
        ConfirmAction::Logout {
            dont_ask: Some(dont_ask),
        } => {
            logout_body = |ui: &mut Ui| {
                check_row(
                    ui,
                    "logout-dont-ask",
                    shell::logout_dont_ask(),
                    dont_ask,
                    false,
                )
            };
            Some(&mut logout_body)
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
    check_row(ui, "leave-trust-label", &label, trust, true);
}

/// A checkbox before its `label`, which wraps (anywhere with
/// `break_anywhere`) and toggles it too.
pub(crate) fn check_row(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut bool,
    break_anywhere: bool,
) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let mut job = text::job(label, text::UI, c.text, Some(width - 28.0));
    job.wrap.break_anywhere = break_anywhere;
    let block = text::Block::new(ui, job, text::UI);
    let height = block.height().max(21.0);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let check = Rect::from_min_size(pos2(row.left(), row.top() + 0.5), Vec2::splat(20.0));
    ui.put(check, Checkbox::new(value).label(label));
    block.paint(ui.painter(), pos2(row.left() + 28.0, row.top()));
    let hit = ui.interact(
        Rect::from_min_size(
            row.min + Vec2::new(28.0, 0.0),
            Vec2::new(block.width(), height),
        ),
        egui::Id::unique(id),
        egui::Sense::click(),
    );
    if hit.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hit.clicked() {
        *value = !*value;
    }
}

/// The pause's lengths, one radio card each, and whether new direct
/// messages pause too (GEL-157).
fn pause_fields(ui: &mut Ui, pause: &mut PauseJoins) {
    let theme = Theme::of(ui.ctx());
    ui.add_space(16.0);
    let label = text::Block::single(
        ui,
        servers::pause_joins_duration(),
        text::UI.weight(600.0),
        theme.c.text,
    );
    let shown = text::show(ui, &label);
    crate::widgets::announce(&shown, egui::Role::Label, servers::pause_joins_duration());
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 8.0;
    for choice in PauseJoins::HOURS {
        let name = match choice {
            Some(1) => servers::pause_joins_1h(),
            Some(6) => servers::pause_joins_6h(),
            Some(_) => servers::pause_joins_24h(),
            None => servers::pause_joins_until_resumed(),
        };
        if super::notify::radio_card(ui, name, None, pause.hours == choice, false) {
            pause.hours = choice;
        }
    }
    ui.add_space(8.0);
    check_row(
        ui,
        "pause-joins-dms",
        servers::pause_joins_dms(),
        &mut pause.dms,
        false,
    );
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

/// [`dialog`] for a kick or ban: a danger question with, under its
/// message, a ban's "Nachrichten löschen" and the optional reason field (at
/// most [`REASON_MAX`] characters).
pub fn moderation_dialog(
    ctx: &egui::Context,
    title: &str,
    message: Option<&str>,
    label: &str,
    moderation: &mut Moderation,
    escape: bool,
) -> Option<bool> {
    let escape = escape_past_select(ctx, moderation, escape);
    let mut body = |ui: &mut Ui| moderation_fields(ui, title, moderation);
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

/// The timeout's lengths, one radio card each.
fn durations(ui: &mut Ui, seconds: &mut u32) {
    let theme = Theme::of(ui.ctx());
    let label = text::Block::single(
        ui,
        members::moderation_timeout_duration(),
        text::UI.weight(600.0),
        theme.c.text,
    );
    let shown = text::show(ui, &label);
    crate::widgets::announce(
        &shown,
        egui::Role::Label,
        members::moderation_timeout_duration(),
    );
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 8.0;
    for choice in Timeout::SECONDS {
        if super::notify::radio_card(ui, duration_label(choice), None, *seconds == choice, false) {
            *seconds = choice;
        }
    }
}

fn duration_label(seconds: u32) -> &'static str {
    match seconds {
        60 => members::moderation_timeout_60s(),
        300 => members::moderation_timeout_5m(),
        600 => members::moderation_timeout_10m(),
        3600 => members::moderation_timeout_1h(),
        86_400 => members::moderation_timeout_1d(),
        _ => members::moderation_timeout_1w(),
    }
}

/// The longest reason the server takes (`REASON_MAX`, GEL-140).
pub const REASON_MAX: usize = 500;

/// The `Select` of how far back a ban deletes messages.
const DELETE_SELECT: &str = "ban-delete-messages";

/// Under the question's message: a ban's "Nachrichten löschen", then the
/// optional reason.
fn moderation_fields(ui: &mut Ui, title: &str, moderation: &mut Moderation) {
    if let Some(delete) = &mut moderation.delete {
        delete_field(ui, delete);
    }
    ui.add_space(16.0);
    let _ = TextField::new(("confirm-reason", title), &mut moderation.reason)
        .label(members::moderation_reason_label())
        .char_limit(REASON_MAX)
        .show(ui);
}

/// "Nachrichten löschen" over its `Select` (GEL-118).
fn delete_field(ui: &mut Ui, delete: &mut DeleteMessages) {
    let c = Theme::of(ui.ctx()).c;
    let label = members::moderation_delete_messages();
    ui.add_space(16.0);
    text::label(ui, label, text::UI, c.text);
    ui.add_space(space::S1_5);
    let options: Vec<(String, String)> = DeleteMessages::ALL
        .into_iter()
        .map(|d| (d.seconds().to_string(), delete_label(d).to_owned()))
        .collect();
    let mut value = delete.seconds().to_string();
    // The select's own response is not handed out; its id is the next
    // automatic one.
    let select_id = ui.next_auto_id();
    if controls::select(ui, DELETE_SELECT, &options, &mut value)
        && let Some(chosen) = DeleteMessages::ALL
            .into_iter()
            .find(|d| d.seconds().to_string() == value)
    {
        *delete = chosen;
    }
    ui.ctx()
        .accesskit_node_builder(select_id, |node| node.set_label(label));
}

fn delete_label(delete: DeleteMessages) -> &'static str {
    match delete {
        DeleteMessages::None => members::moderation_delete_none(),
        DeleteMessages::LastHour => members::moderation_delete_hour(),
        DeleteMessages::LastDay => members::moderation_delete_day(),
        DeleteMessages::LastWeek => members::moderation_delete_week(),
    }
}

/// An open "Nachrichten löschen" list takes Esc before the question, like
/// the web's native select; whether Esc still closes the question.
/// `escape` is an Esc the host already took.
fn escape_past_select(ctx: &egui::Context, moderation: &Moderation, escape: bool) -> bool {
    if moderation.delete.is_none() {
        return escape;
    }
    if controls::select_takes_escape(ctx, DELETE_SELECT) {
        return false;
    }
    if escape && controls::select_open(ctx, DELETE_SELECT) {
        controls::close_select(ctx, DELETE_SELECT);
        return false;
    }
    escape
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
            ref moderation,
        } => app.client.kick(server, user, moderation.reason.clone()),
        ConfirmAction::Ban {
            server,
            user,
            ref moderation,
        } => app.client.ban(
            server,
            user,
            moderation.reason.clone(),
            moderation.delete.unwrap_or_default(),
        ),
        ConfirmAction::Timeout {
            server,
            user,
            seconds,
            ref reason,
        } => app
            .client
            .timeout_member(server, user, seconds, reason.clone()),
        ConfirmAction::PauseJoins { server, pause } => app.client.pause_joins(server, pause),
        ConfirmAction::DeleteChannel { server, channel } => {
            app.client.delete_channel(server, channel)
        }
        ConfirmAction::DeleteCategory { server, category } => {
            app.client.delete_category(server, category)
        }
        ConfirmAction::DeletePost { forum, post } => app.client.delete_post(forum, post),
        ConfirmAction::LeaveServer { server } => {
            crate::screens::shell::leave_server(ctx, app.client, server);
            app.client.leave_server(server);
            if in_server(app.nav.route(), server) {
                app.nav.replace("/");
            }
        }
        ConfirmAction::LeaveGroup { group } => {
            app.client.leave_group(group);
            if *app.nav.route() == Route::Dm(group) {
                app.nav.replace("/d");
            }
        }
        ConfirmAction::Logout { dont_ask } => {
            if dont_ask == Some(true) {
                prefs::update(ctx, |p| p.sign_out_unasked = true);
            }
            crate::screens::shell::user_panel::sign_out(app);
        }
        ConfirmAction::SwitchAccount { change } => crate::app::change_account(ctx, change),
        ConfirmAction::SignOutAll => crate::screens::shell::user_panel::sign_out_all(app),
        ConfirmAction::RemoveFriend { user } => app
            .client
            .friend_action(gelabber_client::FriendAction::Remove, user),
        ConfirmAction::RegenerateFriendCode => app.client.regenerate_friend_code(),
        ConfirmAction::Block { user, ref name } => app.client.block_user(user, name),
        ConfirmAction::DeleteScheduled { id } => app
            .client
            .change_scheduled(id, gelabber_client::ScheduledChange::Delete),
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
