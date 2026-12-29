//! The user panel at the bottom of the sidebar column
//! (components/UserPanel.tsx, index.css `.user-panel`): your avatar with
//! presence, name and status line, the saved messages and the settings
//! gear. A click on the name opens the account's menu (`row_menu`): you with
//! your status, written right there, then your presence, what is saved and
//! planned, the settings, the other accounts and help. With the channel list
//! folded only the avatar is left, at the rail's foot; the menu has the
//! rest. An update that waits for a restart has a row over the panel and an
//! entry in the menu, with a dot on the avatar while the list is folded.

use egui::{Color32, Id, Rect, Ui, Vec2, pos2};
use gelabber_client::{
    ModeDuration, ModeState, OpState, PresenceMode, PresenceStatus, ProfilePatch,
};
use gelabber_i18n::{chat as texts, common as words, shell};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use super::row_menu::{self, Entry, Fold, Item, Owner};
use super::status_editor::StatusDraft;
use crate::app::{AccountChange, AppCtx};
use crate::icons::{self, Icon};
use crate::platform::accounts::{self, Account, Accounts};
use crate::platform::update::{self, Notice, Offer, SetupAsk};
use crate::text;
use crate::theme::{Theme, control, motion as times, space};
use crate::widgets::{AvatarFrame, Presence, TextField, framed, hairline_h, motion, row_fill};

/// The status field in the account's menu.
const STATUS_FIELD: &str = "user-status-text";

/// How wide the account's menu is at least.
pub(super) const MENU_WIDTH: f32 = 246.0;

/// The account's menu while it is open.
#[derive(Clone, Default)]
struct Card {
    /// The status as it is being written.
    writing: Option<String>,
    /// The status field takes the focus.
    focus: bool,
    /// What was sent, until the server answered.
    saving: Option<String>,
    failed: bool,
    /// The instance's signed-in accounts, read when the menu opens.
    accounts: Accounts,
}

fn card_id() -> Id {
    Id::unique("gelabber-user-status")
}

fn card(ctx: &egui::Context) -> Card {
    ctx.data(|d| d.get_temp(card_id())).unwrap_or_default()
}

fn keep(ctx: &egui::Context, card: Card) {
    ctx.data_mut(|d| d.insert_temp(card_id(), card));
}

/// Another account signed in: what was being written goes.
pub(super) fn switch_account(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Card>(card_id()));
}

/// Who you are, as the panel and the menu's head show you.
struct You {
    id: Option<Uuid>,
    name: String,
    avatar: Option<String>,
    frame: Option<AvatarFrame>,
    status: Option<String>,
    presence: Presence,
    mode: ModeState,
}

impl You {
    /// `context` the server or conversation whose presence counts
    /// (`ownPresence`).
    fn of(ctx: &egui::Context, app: &AppCtx, context: Option<Uuid>) -> Self {
        let now = chrono::Utc::now();
        let (me, presence, mode) = app.client.with_state(|s| {
            let me = s.me().cloned();
            let presence = me.as_ref().map_or(PresenceStatus::Online, |me| {
                context
                    .and_then(|ctx| s.presence.get(&ctx).and_then(|m| m.get(&me.id)).copied())
                    .or_else(|| s.presence.values().find_map(|m| m.get(&me.id).copied()))
                    .unwrap_or(PresenceStatus::Online)
            });
            (me, presence, s.presence_mode)
        });
        // Before the client knows the account, the session's user stands in.
        let session = |key: &str| {
            let user = app.session.user()?;
            Some(user.get(key)?.as_str()?.to_owned())
        };
        // Your status leaves the line when it ends, before the server says so.
        let end = me.as_ref().and_then(|me| me.status_until);
        if let Some(left) = end.and_then(|end| (end - now).to_std().ok()) {
            ctx.request_repaint_after(left);
        }
        // The mode wins over what the servers report (`ownShown`).
        let mode = ModeState {
            mode: mode.at(now),
            ..mode
        };
        Self {
            id: me
                .as_ref()
                .map(|me| me.id)
                .or_else(|| session("id")?.parse().ok()),
            name: me
                .as_ref()
                .map(|me| me.name.clone())
                .or_else(|| session("name"))
                .unwrap_or_default(),
            avatar: me
                .as_ref()
                .and_then(|me| me.avatar_url.clone())
                .or_else(|| session("avatar_url")),
            frame: me.as_ref().and_then(|me| {
                AvatarFrame::of(me.avatar_decoration.as_deref(), me.accent_color.as_deref())
            }),
            status: me
                .and_then(|me| me.status_at(now))
                .filter(|status| !status.is_empty()),
            presence: common::own_presence(mode.mode, presence),
            mode,
        }
    }

    /// The line under your name: the mode while it has an end, so that it
    /// says when Do not disturb is over (GEL-199), else your status, else
    /// your presence.
    fn line(&self) -> String {
        if self.mode.until.is_some() && self.mode.mode != PresenceMode::Auto {
            return presence_line(self.presence, self.mode);
        }
        let status = self.status.clone();
        status.unwrap_or_else(|| presence_line(self.presence, self.mode))
    }

    /// Your picture with your presence, on `under`.
    fn paint(&self, ui: &Ui, app: &AppCtx, avatar: Rect, under: Color32) {
        framed(ui, avatar, self.frame, Theme::of(ui.ctx()).c.bg, || {
            let url = self.avatar.as_deref();
            common::avatar(
                ui, app.images, avatar, self.id, &self.name, url, 14.0, 1.0, under,
            );
        });
        presence_dot(ui, avatar, self.presence);
    }
}

/// Your presence at your picture; another one takes its place softly.
fn presence_dot(ui: &Ui, avatar: Rect, presence: Presence) {
    let theme = Theme::of(ui.ctx());
    let last_id = Id::unique("gelabber-own-presence");
    let last: Option<Presence> = ui.data(|d| d.get_temp(last_id));
    let id = ("own-presence", presence.label(), ui.layer_id());
    let share = if last.is_none_or(|last| last == presence) {
        1.0
    } else {
        motion::presence_in(ui.ctx(), id, true, times::FEEDBACK, 0.0)
    };
    if let Some(last) = last.filter(|_| share < 1.0) {
        common::presence_dot(ui.painter(), &theme, avatar, last);
    }
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(share);
    common::presence_dot(&painter, &theme, avatar, presence);
    if share >= 1.0 {
        ui.data_mut(|d| d.insert_temp(last_id, presence));
    }
}

/// `rect` is the 56px strip at the bottom of the sidebar column (taller
/// beside a call bar with a notice: the row stays in its first 56px);
/// `context` as in [`You::of`]. A rect as narrow as the rail is the folded
/// channel list's (GEL-34): the avatar alone; the shell paints the rail
/// behind it.
pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, context: Option<Uuid>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    let compact = rect.width() <= crate::screens::layout::RAIL_WIDTH;
    if !compact {
        // `.user-panel` sits inside `.channel-sidebar`: the column's right
        // border (the shell's) runs on past it down to the window's edge.
        let inner = Rect::from_min_max(rect.min, pos2(rect.right() - 1.0, rect.bottom()));
        painter.rect_filled(inner, 0.0, c.panel);
        hairline_h(&painter, &theme, inner.left()..=inner.right(), inner.top());
    }
    let you = You::of(ui.ctx(), app, context);

    let inner_top = rect.top() + 1.0;
    // Taller beside a call bar with a notice (GEL-515), its row stays in
    // the strip's first 56px, beside the bar's controls.
    let row_bottom = rect
        .bottom()
        .min(rect.top() + crate::theme::layout::DOCK_HEIGHT);
    let center_y = inner_top + (row_bottom - inner_top) / 2.0;
    let right = rect.right() - 1.0 - 8.0;
    // Messages saved for later (GEL-120): the reminders due.
    let saved_due = app
        .client
        .with_state(|s| s.bookmarks.is_some().then(|| s.reminders_due()));
    let gear = Rect::from_min_size(pos2(right - 32.0, center_y - 18.0), Vec2::new(32.0, 36.0));
    let saved = gear.translate(Vec2::new(-(32.0 + 2.0), 0.0));
    let profile = if compact {
        let mid = rect.left() + (rect.width() - 1.0) / 2.0;
        Rect::from_center_size(pos2(mid, rect.bottom() - 10.0 - 20.0), Vec2::splat(40.0))
    } else {
        let first = if saved_due.is_some() { saved } else { gear };
        Rect::from_min_max(
            pos2(rect.left() + 8.0, center_y - 21.75),
            pos2(first.left() - 4.0, center_y + 21.75),
        )
    };

    // What waits for you, named in the button's name and its tooltip: a
    // reply to your feedback (#542), an update, and a reminder where the
    // saved messages have no button of their own.
    let mut news: Vec<String> = Vec::new();
    if feedback_replies(ui.ctx(), app) {
        news.push(shell::user_panel_feedback_unread().to_owned());
    }
    if let Some(update) = update_waiting(ui.ctx()).filter(|_| compact) {
        news.extend(update.entry());
    }
    if let Some(due) = saved_due.filter(|due| compact && *due > 0) {
        news.push(texts::bookmarks_title_due(due as u64));
    }
    let open = row_menu::is_open_from(ui.ctx(), profile_id());
    let response = common::click(ui, profile, profile_id());
    let name = if you.name.is_empty() {
        gelabber_i18n::settings::group_account()
    } else {
        &you.name
    };
    let label = [&[name.to_owned()], news.as_slice()].concat().join(", ");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let response = if news.is_empty() || open {
        response
    } else {
        response.on_hover_text(news.join("\n"))
    };
    common::focus_visible(ui, &response, profile, theme.radius.sm);
    let fill = if open {
        c.hover
    } else {
        row_fill(&response, false)
    };
    common::fill(&painter, profile, theme.radius.sm, fill);
    let avatar = Rect::from_min_size(
        pos2(profile.left() + 2.0, profile.center().y - 18.0),
        Vec2::splat(36.0),
    );
    let under = if response.hovered() || open {
        c.hover
    } else if compact {
        c.rail
    } else {
        c.panel
    };
    you.paint(ui, app, avatar, under);
    if !news.is_empty() {
        // `.user-panel-avatar > .unread-dot`: top and right -1px, with a
        // 2px ring in the panel's colour.
        let center = pos2(avatar.right() + 1.0 - 4.0, avatar.top() - 1.0 + 4.0);
        painter.circle_filled(center, 6.0, under);
        crate::screens::feedback::dialog::dot(&painter, center, c.accent);
    }
    if !compact {
        let text_left = avatar.right() + 9.0;
        let text_max = profile.right() - 4.0 - text_left;
        let strong = line(ui, &you.name, text::BODY.weight(600.0), c.text, text_max);
        let small = line(ui, &you.line(), text::TIME, c.muted, text_max);
        let top = center_y - (strong.height() + small.height()) / 2.0;
        strong.paint(&painter, pos2(text_left, top));
        small.paint(&painter, pos2(text_left, top + strong.height()));
    }
    if response.clicked() {
        if !open {
            keep(
                ui.ctx(),
                Card {
                    accounts: accounts::load(&crate::app::origin(app.client)),
                    ..Card::default()
                },
            );
        }
        row_menu::toggle(ui.ctx(), Owner::Account, profile, profile_id());
    }
    if compact {
        return;
    }

    if let Some(due) = saved_due {
        saved_button(ui, app, saved, due as u64, c.panel);
    }
    if icon_button(ui, gear, Icon::Gear, shell::user_panel_settings()).clicked() {
        run(ui.ctx(), app, Act::Settings);
    }
}

/// A reply to your feedback you have not read.
fn feedback_replies(ctx: &egui::Context, app: &AppCtx) -> bool {
    use crate::screens::feedback;
    feedback::enabled(ctx, app) == Some(true) && feedback::unread(ctx, app) > 0
}

/// The row over your own while an update waits.
const UPDATE_ROW: f32 = control::SM + 2.0 * space::S1;

/// How much room [`update_row`] takes: it unfolds.
pub fn update_height(ctx: &egui::Context) -> f32 {
    let height = update_waiting(ctx).map_or(0.0, |_| UPDATE_ROW);
    motion::list_shift_in(ctx, "update-row", height, times::PANEL)
}

/// "Neu starten für 0.9.1" at the account, once the update is loaded; or
/// the way to the new version. The tooltip says what is new (GEL-286).
pub fn update_row(ui: &mut Ui, app: &mut AppCtx, rect: Rect) {
    let Some(update) = update_waiting(ui.ctx()) else {
        return;
    };
    let Some(label) = update.entry() else { return };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    let row = Rect::from_min_size(
        rect.min + Vec2::new(space::S2, space::S1),
        Vec2::new(rect.width() - 1.0 - 2.0 * space::S2, control::SM),
    );
    let response = common::click(&mut ui, row, Id::unique("user-panel-update"));
    crate::widgets::announce(&response, egui::Role::Button, &label);
    common::fill(
        ui.painter(),
        row,
        theme.radius.sm,
        row_fill(&response, false),
    );
    common::focus_visible(&ui, &response, row, theme.radius.sm);
    let mid = row.center().y;
    let icon = pos2(row.left() + space::S2, mid - icons::MD / 2.0);
    icons::paint(ui.painter(), Icon::Download, icon, icons::MD, c.accent_text);
    let x = icon.x + icons::MD + space::S2;
    let words = line(
        &ui,
        &label,
        text::UI.weight(600.0),
        c.text,
        row.right() - space::S2 - x,
    );
    paint_mid(ui.painter(), &words, x, mid);
    let act = if update.offer == Offer::Restart {
        Act::InstallUpdate
    } else {
        Act::DownloadUpdate
    };
    if response.clicked() {
        run(ui.ctx(), app, act);
    }
    if let Some(new) = update.detail() {
        response.on_hover_text(new);
    }
}

/// An update that waits for a click.
fn update_waiting(ctx: &egui::Context) -> Option<Notice> {
    update::setup_view(ctx)?.waiting().cloned()
}

/// "Gespeichert" (GEL-120), with a dot while a reminder is due.
fn saved_button(ui: &mut Ui, app: &AppCtx, rect: Rect, due: u64, under: Color32) {
    let label = match due {
        0 => texts::bookmarks_title().to_owned(),
        due => texts::bookmarks_title_due(due),
    };
    let response = icon_button(ui, rect, Icon::Bookmark, &label);
    if due > 0 {
        let c = Theme::of(ui.ctx()).c;
        let center = pos2(rect.right() - 2.0 - 4.0, rect.top() + 5.0 + 4.0);
        let ring = if response.hovered() { c.hover } else { under };
        ui.painter().circle_filled(center, 6.0, ring);
        crate::screens::feedback::dialog::dot(ui.painter(), center, c.accent);
    }
    if response.clicked() {
        super::overlays::open_saved(ui.ctx(), app.client);
    }
}

fn icon_button(ui: &mut Ui, rect: Rect, icon: Icon, label: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    // The panel's buttons keep their id while their names change.
    let id = Id::unique(("user-panel", icon));
    let response = common::click(ui, rect, id).on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    let fill = row_fill(&response, false);
    common::fill(ui.painter(), rect, theme.radius.sm, fill);
    let color = if response.hovered() {
        theme.c.text
    } else {
        theme.c.muted
    };
    icons::paint_centered(ui.painter(), icon, rect, icons::LG, color);
    response
}

/// The avatar and name: the menu's button, and where the focus goes back
/// to.
fn profile_id() -> Id {
    Id::unique("user-panel-profile")
}

/// The first row of the account's menu, where your status is written.
fn you_id() -> Id {
    Id::unique("user-panel-you")
}

/// What an entry of the account's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// An update the Windows setup installs: the app restarts.
    InstallUpdate,
    /// An update from the release page, in the system browser.
    DownloadUpdate,
    Saved,
    Scheduled,
    Settings,
    /// Another signed-in account of this instance (GEL-281).
    Account(Uuid),
    AddAccount,
    SwitchServer,
    SignOut,
    /// While another account is signed in too.
    SignOutAll,
    Shortcuts,
    /// Where the instance publishes help pages: them, in the system browser.
    Help,
    /// While the instance takes feedback: the "Feedback geben" dialog.
    Feedback,
    /// Operators only: the operator area, in the system browser.
    Operator,
}

/// What the account's menu depends on.
#[derive(Default)]
struct Facts {
    mode: PresenceMode,
    until: Option<String>,
    /// The saved messages whose reminder is due, where the server keeps
    /// some.
    saved: Option<u64>,
    scheduled: bool,
    update: Option<Notice>,
    others: Vec<Account>,
    /// As many accounts as fit are signed in.
    full: bool,
    help: bool,
    /// The dialog for feedback, and whether a reply waits in it.
    feedback: Option<bool>,
    /// Operators: what is open there.
    operator: Option<i64>,
}

/// The account's menu under your own row.
pub(super) fn entries(ctx: &egui::Context, app: &AppCtx) -> Vec<Entry> {
    use crate::screens::feedback;
    let card = card(ctx);
    let feedback = feedback::enabled(ctx, app) == Some(true);
    let operator = app.session.operator();
    let now = chrono::Utc::now();
    let facts = app.client.with_state(|s| Facts {
        mode: s.presence_mode.at(now),
        until: s.presence_mode.until.filter(|end| *end > now).map(mode_end),
        saved: s.bookmarks.is_some().then(|| s.reminders_due() as u64),
        scheduled: s.scheduled.is_some(),
        others: card
            .accounts
            .others(s.me().map(|m| m.id))
            .cloned()
            .collect(),
        full: !card.accounts.can_add(),
        ..Facts::default()
    });
    menu(&Facts {
        update: update_waiting(ctx),
        help: help_path(app).is_some(),
        feedback: feedback.then(|| feedback_replies(ctx, app)),
        operator: operator.then(|| super::operator::open(ctx, app)),
        ..facts
    })
}

fn menu(facts: &Facts) -> Vec<Entry> {
    let entry = |label: &str, icon, act| Item::new(label, icon, row_menu::Act::Account(act));
    let count = |n: u64| (n > 0).then(|| n.to_string());
    let mut waits = Vec::new();
    if let Some(update) = &facts.update
        && let Some(label) = update.entry()
    {
        let act = if update.offer == Offer::Restart {
            Act::InstallUpdate
        } else {
            Act::DownloadUpdate
        };
        let item = entry(&label, Icon::Download, act);
        waits.push(if act == Act::DownloadUpdate {
            item.outside().entry()
        } else {
            item.entry()
        });
    }
    let presence = Item::new(
        shell::presence_mode_label(),
        None,
        row_menu::Act::Presence(facts.mode, ModeDuration::Forever),
    )
    .presence(mode_dot(facts.mode))
    .aside(Some(mode_name(facts.mode).to_owned()))
    .sub(modes(facts));
    let mut own = vec![presence];
    let saved = facts.saved.map(|due| {
        entry(texts::bookmarks_title(), Icon::Bookmark, Act::Saved)
            .aside(count(due))
            .entry()
    });
    let scheduled = facts
        .scheduled
        .then(|| entry(texts::schedule_title(), Icon::Clock, Act::Scheduled).entry());
    match (saved, scheduled) {
        (Some(saved), Some(scheduled)) => own.push(row_menu::sub(
            shell::user_panel_kept(),
            Icon::Bookmark,
            vec![saved, scheduled],
        )),
        (saved, scheduled) => own.extend(saved.or(scheduled)),
    }
    own.push(entry(shell::user_panel_settings(), Icon::Gear, Act::Settings).entry());

    let others = facts.others.iter().map(|account| {
        let act = Act::Account(account.id);
        entry(&account_label(account), Icon::User, act).entry()
    });
    let full = facts.full.then(|| shell::accounts_full().to_owned());
    let mut more = vec![
        entry(shell::accounts_add(), Icon::UserPlus, Act::AddAccount)
            .disabled(facts.full)
            .hint(full)
            .entry(),
    ];
    let instance = shell::user_panel_switch_server();
    more.push(entry(instance, Icon::Signal, Act::SwitchServer).entry());
    let mut leave =
        vec![entry(shell::user_panel_sign_out(), Icon::ArrowRight, Act::SignOut).entry()];
    if !facts.others.is_empty() {
        let label = shell::accounts_sign_out_all();
        leave.push(entry(label, Icon::ArrowRight, Act::SignOutAll).entry());
    }
    let accounts = row_menu::grouped([others.collect(), more, leave]);

    let mut help = vec![entry(shell::shortcuts_title(), Icon::Key, Act::Shortcuts).entry()];
    if facts.help {
        let pages = entry(shell::user_panel_help_pages(), Icon::External, Act::Help);
        help.push(pages.outside().entry());
    }
    if let Some(reply) = facts.feedback {
        let reply = reply.then(|| shell::user_panel_feedback_reply().to_owned());
        help.push(
            entry(shell::user_panel_feedback(), Icon::Chat, Act::Feedback)
                .hint(reply)
                .entry(),
        );
    }
    let mut end = vec![
        row_menu::sub(shell::accounts_switch(), Icon::Users, accounts),
        row_menu::sub(shell::user_panel_help(), Icon::Info, help),
    ];
    if let Some(open) = facts.operator {
        end.push(
            entry(shell::user_panel_operator(), Icon::External, Act::Operator)
                .outside()
                .aside(count(open.max(0) as u64))
                .entry(),
        );
    }
    row_menu::grouped([waits, own, end])
}

/// The presence modes, the one that holds ticked; one that hides you or
/// keeps things quiet asks for how long (the lengths a mute offers,
/// GEL-199).
fn modes(facts: &Facts) -> Vec<Entry> {
    let mode = |mode| {
        let forever = row_menu::Act::Presence(mode, ModeDuration::Forever);
        let hint = (mode == PresenceMode::Invisible).then(shell::presence_mode_hint_invisible);
        let holds = facts.mode == mode;
        let until = facts.until.as_deref().filter(|_| holds);
        let item = Item::new(mode_name(mode), None, forever)
            .presence(mode_dot(mode))
            .hint(match until {
                Some(until) => Some(shell::status_clear_kept(until)),
                None => hint.map(str::to_owned),
            });
        if mode == PresenceMode::Auto {
            return item.checked(holds);
        }
        let lengths = ModeDuration::ALL.into_iter().map(|length| {
            let name = super::overlays::notify::duration_name(length);
            Item::new(name, None, row_menu::Act::Presence(mode, length)).entry()
        });
        Entry::Fold {
            key: Fold::Presence(mode),
            item,
            checked: Some(holds),
            entries: lengths.collect(),
        }
    };
    PresenceMode::ALL.into_iter().map(mode).collect()
}

/// An account's entry as read out: "Jonas, @jonas".
fn account_label(account: &Account) -> String {
    match &account.username {
        Some(username) => format!("{}, @{username}", account.name),
        None => account.name.clone(),
    }
}

fn help_path<'a>(app: &'a AppCtx<'_>) -> Option<&'a str> {
    let help = app.public_pages.as_ref()?.help.as_ref()?;
    help.path(gelabber_i18n::get())
}

/// What a chosen entry does.
pub(super) fn run(ctx: &egui::Context, app: &mut AppCtx, act: Act) {
    // The avatar takes the focus back from the dialogs.
    let opened = || crate::widgets::opener::opened_from(ctx, profile_id());
    match act {
        Act::InstallUpdate => update::ask(ctx, SetupAsk::Install),
        Act::DownloadUpdate => {
            if let Some(notice) = update_waiting(ctx) {
                crate::platform::open_link(ctx, &update::release_page(&notice.version));
            }
        }
        Act::Saved => {
            opened();
            super::overlays::open_saved(ctx, app.client);
        }
        Act::Scheduled => {
            opened();
            super::overlays::open_scheduled(ctx);
        }
        Act::Settings => {
            let href = crate::screens::settings::entry(ctx, app);
            crate::screens::settings::go(ctx, app, &href);
        }
        Act::Shortcuts => {
            opened();
            super::overlays::open_shortcuts(ctx);
        }
        Act::Help => {
            if let Some(path) = help_path(app) {
                super::operator::open_in_browser(ctx, app, path);
            }
        }
        Act::Operator => {
            super::operator::open_in_browser(ctx, app, &super::operator::web_path(None))
        }
        Act::Account(id) => switch(ctx, app, AccountChange::Switch(id)),
        Act::AddAccount => switch(ctx, app, AccountChange::Add),
        Act::SwitchServer => crate::setup::switch_server(ctx),
        Act::SignOut => log_out(ctx, app),
        Act::SignOutAll => {
            let lost = losses(ctx, app, true);
            super::overlays::ask(ctx, super::overlays::Question::sign_out_all(&lost));
        }
        Act::Feedback => {
            opened();
            crate::screens::feedback::open_dialog(ctx, app);
        }
    }
}

/// Esc while the status is being written puts it back, and only that.
pub(super) fn takes_escape(ctx: &egui::Context) -> bool {
    let mut card = card(ctx);
    if card.writing.is_none()
        || !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        return false;
    }
    card.writing = None;
    card.failed = false;
    keep(ctx, card);
    ctx.memory_mut(|m| m.request_focus(you_id()));
    true
}

/// The head of the account's menu: you as the others see you. A press on it
/// and you write your status where it stands; Enter keeps it, an empty one
/// takes it away. Its emoji and its end are the settings' (GEL-111): a new
/// status goes at midnight. Returns what the arrows stop at.
pub(super) fn you(ui: &mut Ui, app: &AppCtx, width: f32) -> Vec<Id> {
    const HEIGHT: f32 = 48.0;
    let ctx = ui.ctx().clone();
    let c = Theme::of(&ctx).c;
    let radius = Theme::of(&ctx).radius.sm;
    let mut card = card(&ctx);
    let me = app.client.with_state(|s| s.me().cloned());
    if let Some(sent) = card.saving.clone() {
        let op = app
            .client
            .with_state(|s| s.op("profile").map(|op| matches!(op, OpState::Pending)));
        if op != Some(true) {
            let failed = app
                .client
                .with_state(|s| matches!(s.op("profile"), Some(OpState::Failed(_))));
            card.saving = None;
            card.failed = failed;
            if failed {
                card.writing = Some(sent);
                card.focus = true;
            }
        }
    }
    let you = You::of(&ctx, app, None);
    let avatar_at = |rect: Rect| {
        Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 6.0), Vec2::splat(36.0))
    };
    let text_x = 6.0 + 36.0 + 10.0;
    let ids = if let Some(mut text) = card.writing.take() {
        let top = ui.cursor().min;
        let field = Rect::from_min_max(
            pos2(top.x + text_x, top.y + 5.5),
            pos2(top.x + width, top.y + 300.0),
        );
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(field));
        let written = TextField::new(STATUS_FIELD, &mut text)
            .name(shell::user_panel_status())
            .placeholder(shell::user_panel_write_status())
            .char_limit(super::status_editor::TEXT_MAX)
            .error(card.failed.then(words::not_saved))
            .show(&mut inner);
        let field_id = written.response.id;
        if card.focus {
            written.response.request_focus();
            card.focus = !written.response.has_focus();
        }
        let height = (inner.min_rect().bottom() + 5.5 - top.y).max(HEIGHT);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
        you.paint(ui, app, avatar_at(rect), c.elevated);
        if written.response.changed() {
            card.failed = false;
        }
        if written.submitted {
            let status = text.trim().to_owned();
            if let Some(me) = &me {
                let now = chrono::Local::now();
                let mut draft = StatusDraft::of_at(me, now);
                draft.text.clone_from(&status);
                if status.is_empty() {
                    draft.emoji.clear();
                }
                if draft.changed(me, now) {
                    let mut patch = ProfilePatch::default();
                    draft.apply(me, now, &mut patch);
                    app.client.update_profile(patch);
                    card.saving = Some(status);
                }
            }
            card.failed = false;
            ctx.memory_mut(|m| m.request_focus(you_id()));
        } else {
            card.writing = Some(text);
        }
        vec![field_id]
    } else {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), egui::Sense::hover());
        let response = ui.interact(rect, you_id(), egui::Sense::click());
        let status = card.saving.clone().or_else(|| you.status.clone());
        let status = status.filter(|status| !status.is_empty());
        let shown = status
            .as_deref()
            .unwrap_or(shell::user_panel_write_status());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::MenuItem, true, format!("{}, {shown}", you.name))
        });
        crate::widgets::popover::focus_first(&response);
        let fill = row_fill(&response, false);
        common::fill(ui.painter(), rect, radius, fill);
        common::focus_visible(ui, &response, rect, radius);
        if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
        you.paint(ui, app, avatar_at(rect), c.elevated);
        let x = rect.left() + text_x;
        let room = rect.right() - 8.0 - x;
        let name = line(ui, &you.name, text::BODY.weight(600.0), c.text, room);
        let color = if status.is_some() { c.text } else { c.muted };
        let status = line(ui, shown, text::META, color, room);
        let top = rect.center().y - (name.height() + status.height()) / 2.0;
        name.paint(ui.painter(), pos2(x, top));
        status.paint(ui.painter(), pos2(x, top + name.height()));
        if response.clicked() {
            let saved = me.and_then(|me| me.status_text);
            card.writing = Some(saved.unwrap_or_default());
            card.focus = true;
        }
        vec![you_id()]
    };
    ui.add_space(2.0);
    keep(&ctx, card);
    ids
}

/// `logOut` (components/logout.tsx): asks first, with what would be lost.
/// "Auf diesem Gerät nicht mehr fragen" skips only a question about nothing.
pub fn log_out(ctx: &egui::Context, app: &mut AppCtx) {
    let lost = losses(ctx, app, true);
    if lost.is_empty() && crate::screens::settings::prefs::get(ctx).sign_out_unasked {
        sign_out(app);
    } else {
        super::overlays::ask(ctx, super::overlays::Question::sign_out(&lost));
    }
}

/// Another account, or the sign-in of one more (GEL-281): asks first only
/// when that ends a call or an open edit. Drafts and unsent messages stay
/// with their account for its next turn (platform/state.rs).
fn switch(ctx: &egui::Context, app: &mut AppCtx, change: AccountChange) {
    let lost = losses(ctx, app, false);
    if lost.is_empty() {
        crate::app::change_account(ctx, change);
    } else {
        super::overlays::ask(
            ctx,
            super::overlays::Question::switch_account(change, &lost),
        );
    }
}

/// What signing out now would end or lose, with `unsent` the messages not
/// sent yet. A text still in a composer is not among it, unlike on the
/// web: this app keeps it for the account's next sign-in here
/// (platform/state.rs).
fn losses(ctx: &egui::Context, app: &AppCtx, unsent: bool) -> Vec<&'static str> {
    use gelabber_call::CallStatus;
    let in_call = matches!(
        app.call.state().status,
        CallStatus::Connected | CallStatus::Reconnecting
    );
    [
        (in_call, shell::logout_ends_call()),
        (
            unsent && app.client.with_state(|s| s.has_unsent()),
            shell::logout_loses_unsent(),
        ),
        (
            crate::screens::chat::editing(ctx),
            shell::logout_loses_edit(),
        ),
        (app.nav.unsaved(), shell::logout_loses_settings()),
    ]
    .into_iter()
    .filter_map(|(lost, text)| lost.then_some(text))
    .collect()
}

/// Signed out at once like the web, then the server is told. Other
/// accounts of the instance stay signed in, listed on the sign-in page.
/// The files fetched to open or play go (GEL-271).
pub fn sign_out(app: &mut AppCtx) {
    app.call.leave();
    app.client.media().clear();
    app.client.logout();
    app.session.adopt(&serde_json::Value::Null);
    app.nav.navigate("/login");
}

/// "Von allen Konten abmelden" (GEL-281): the waiting accounts' sessions
/// end on the server too, then this one's as [`sign_out`] does.
pub fn sign_out_all(app: &mut AppCtx) {
    let origin = crate::app::origin(app.client);
    let current = app.client.with_state(|s| s.me().map(|m| m.id));
    let others: Vec<Uuid> = accounts::load(&origin)
        .others(current)
        .map(|a| a.id)
        .collect();
    let cookies = others
        .iter()
        .filter_map(|id| accounts::unpark(&origin, *id))
        .collect();
    app.client.sign_out_sessions(cookies);
    accounts::update(&origin, |a| a.keep_only(current));
    sign_out(app);
}

fn mode_name(mode: PresenceMode) -> &'static str {
    match mode {
        PresenceMode::Auto => shell::presence_mode_auto(),
        PresenceMode::Idle => shell::presence_mode_idle(),
        PresenceMode::Dnd => shell::presence_mode_dnd(),
        PresenceMode::Invisible => shell::presence_mode_invisible(),
    }
}

/// What the mode shows on your avatar (`DOT`).
fn mode_dot(mode: PresenceMode) -> crate::widgets::Presence {
    use crate::widgets::Presence;
    match mode {
        PresenceMode::Auto => Presence::Online,
        PresenceMode::Idle => Presence::Away,
        PresenceMode::Dnd => Presence::Dnd,
        PresenceMode::Invisible => Presence::Invisible,
    }
}

/// Your presence, or "Nicht stören bis 18:30" while the mode in effect has
/// an end (`timedModeLabel`).
fn presence_line(presence: crate::widgets::Presence, mode: ModeState) -> String {
    match mode.until {
        Some(until) if mode.mode != PresenceMode::Auto => {
            shell::presence_mode_until(presence.label(), &mode_end(until))
        }
        _ => presence.label().to_owned(),
    }
}

/// When a mode or a status ends (`modeLabel`): "18:30" today, else
/// "Mo., 09:00".
pub(super) fn mode_end(until: chrono::DateTime<chrono::Utc>) -> String {
    use chrono::{Datelike, Local};
    let local = until.with_timezone(&Local);
    let time = crate::screens::chat::time::format_clock(until);
    if local.date_naive() == Local::now().date_naive() {
        time
    } else {
        let weekday =
            gelabber_i18n::intl::weekday_name(local.weekday().num_days_from_monday(), true);
        format!("{weekday}, {time}")
    }
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{click_last, click_node, click_role, id_of};
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    use crate::app::testkit::{
        FakeApi, Reply, account_button, choose, launcher, open_account, wait_for, wait_for_label,
        wait_for_path, wait_for_text,
    };
    use crate::platform::paths::testing::TempConfig;

    type App<'a> = egui_kittest::Harness<'a, crate::Launcher>;

    fn open_menu(harness: &mut App<'_>) {
        open_account(harness, "Lena");
    }

    /// The account menu's entries, in order.
    fn entries(harness: &App<'_>) -> Vec<String> {
        harness
            .query_all_by_role(Role::MenuItem)
            .filter_map(|n| n.accesskit_node().label())
            .collect()
    }

    const ASKS: &str = "Von Gelabber abmelden?";
    const DONT_ASK: &str = "Auf diesem Gerät nicht mehr fragen";

    /// "Abmelden" in the account menu, up to the question.
    fn choose_sign_out(harness: &mut App<'_>) {
        open_menu(harness);
        choose(harness, &["Konto wechseln", "Abmelden"]);
        wait_for_label(harness, ASKS);
    }

    fn call_off(harness: &mut App<'_>) {
        // An open edit under the question has an "Abbrechen" of its own.
        click_last(harness, Role::Button, "Abbrechen");
        wait_for(harness, "the question to go", |h| {
            h.query_by_label(ASKS).is_none()
        });
    }

    /// logOut: in a call it says so first; "Abbrechen" stays signed in.
    #[test]
    fn signing_out_in_a_call_asks_first() {
        let _config = TempConfig::new("logout-call");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        let call = harness.state_mut().app().unwrap().call().clone();
        call.set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(uuid::Uuid::from_u128(1)),
            channel: Some(uuid::Uuid::from_u128(2)),
            ..Default::default()
        });
        choose(&mut harness, &["Konto wechseln", "Abmelden"]);
        wait_for_label(&mut harness, ASKS);
        assert!(
            harness
                .query_by_label("Du verlässt dabei den Sprachkanal.")
                .is_some()
        );
        assert!(harness.query_by_label(DONT_ASK).is_none());
        call_off(&mut harness);
        assert!(!api.saw("POST /auth/logout"));
        // Confirmed: signed out, on the login page.
        choose_sign_out(&mut harness);
        click_last(&mut harness, Role::Button, "Abmelden");
        wait_for(&mut harness, "the logout", |_| api.saw("POST /auth/logout"));
        wait_for_label(&mut harness, "Anmelden");
    }

    /// Signing out empties the folder of files fetched to open or play
    /// (GEL-271): the next account finds none of them.
    #[test]
    fn signing_out_empties_the_media_cache() {
        let _config = TempConfig::new("logout-media");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        let media = harness.state_mut().app().unwrap().client().media().clone();
        let cached = media.folder().unwrap().join("clip").join("Urlaub.mp4");
        std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::fs::write(&cached, b"video").unwrap();
        choose_sign_out(&mut harness);
        click_last(&mut harness, Role::Button, "Abmelden");
        wait_for(&mut harness, "the logout", |_| api.saw("POST /auth/logout"));
        assert!(!cached.exists());
    }

    /// With nothing to lose it asks too (GEL-277), until told not to on
    /// this device; the checkbox counts only with "Abmelden".
    #[test]
    fn signing_out_asks_until_told_not_to_on_this_device() {
        use crate::screens::settings::prefs;
        let _config = TempConfig::new("logout-unasked");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        choose_sign_out(&mut harness);
        click_role(&mut harness, Role::CheckBox, DONT_ASK);
        call_off(&mut harness);
        assert!(!prefs::get(&harness.ctx).sign_out_unasked);

        choose_sign_out(&mut harness);
        click_role(&mut harness, Role::CheckBox, DONT_ASK);
        assert!(!api.saw("POST /auth/logout"));
        click_last(&mut harness, Role::Button, "Abmelden");
        wait_for(&mut harness, "the logout", |_| api.saw("POST /auth/logout"));
        assert!(prefs::get(&harness.ctx).sign_out_unasked);

        // The next time the app starts it signs out at once. Before it ends
        // it finishes writing its settings (platform/mod.rs `exit`).
        while !crate::platform::paths::flush(std::time::Duration::from_secs(1)) {}
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln", "Abmelden"]);
        wait_for(&mut harness, "the logout", |_| api.saw("POST /auth/logout"));
        assert!(harness.query_by_label(ASKS).is_none());
    }

    /// A message the server refused and an open edit would be lost: the
    /// question names them, also where it was told not to ask. An edit left
    /// open in a conversation that is no longer shown is gone already.
    #[test]
    fn signing_out_names_the_unsent_message_and_the_open_edit() {
        use crate::app::testkit::{ALLGEMEIN, HOME, LENA, click, workspace};
        use crate::screens::settings::prefs;
        use serde_json::json;
        let _config = TempConfig::new("logout-unsent");
        let api = FakeApi::start(true, |method, path, _| {
            if path == format!("/channels/{ALLGEMEIN}/messages") {
                return Some(match method {
                    "GET" => Reply::json(json!({"has_more": false, "messages": [{
                        "id": "00000000-0000-4000-8000-0000000000e1",
                        "channel_id": ALLGEMEIN, "content": "Moin",
                        "author": {"id": LENA, "name": "Lena", "avatar_url": null},
                        "created_at": "2026-11-10T10:00:00Z", "edited_at": null,
                        "revision": 0, "created_order": 1
                    }]})),
                    _ => Reply::error(500, "internal"),
                });
            }
            let mut reply = workspace(method, path)?;
            if let Some(list) = reply
                .body
                .get_mut("permissions")
                .and_then(|p| p.as_array_mut())
            {
                list.push(json!("send_messages"));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Moin");
        wait_for_label(&mut harness, "Nachricht an #allgemein");
        prefs::update(&harness.ctx, |p| p.sign_out_unasked = true);
        let client = harness.state_mut().app().unwrap().client().clone();
        client.send_message(ALLGEMEIN.parse().unwrap(), "Hallo", None);
        wait_for(&mut harness, "the refused message", |_| {
            client.with_state(|s| s.has_unsent())
        });
        choose_sign_out(&mut harness);
        let unsent = "Noch nicht gesendete Nachrichten gehen verloren.";
        assert!(harness.query_by_label(unsent).is_some());
        assert!(harness.query_by_label(DONT_ASK).is_none());
        call_off(&mut harness);

        // ↑ in the empty composer edits my last message.
        click(&mut harness, "Nachricht an #allgemein");
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowUp);
        wait_for_label(&mut harness, "Speichern");
        choose_sign_out(&mut harness);
        let both = format!("{unsent} Deine offene Bearbeitung geht verloren.");
        assert!(harness.query_by_label(&both).is_some());
        call_off(&mut harness);

        harness
            .state_mut()
            .app()
            .unwrap()
            .navigate("/settings/security");
        wait_for_path(&mut harness, "/settings/security");
        harness.run_steps(3);
        assert!(!crate::screens::chat::editing(&harness.ctx));
        assert!(!api.saw("POST /auth/logout"));
    }

    /// Lena on a server whose `GET /api/me` has `extra`; every `PATCH /me`
    /// body lands in the list.
    fn status_api(
        extra: serde_json::Value,
    ) -> (
        FakeApi,
        std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>>,
    ) {
        let patches: std::sync::Arc<parking_lot::Mutex<Vec<serde_json::Value>>> =
            Default::default();
        let mut user = crate::app::testkit::lena();
        user.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let kept = patches.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("PATCH", "/me") => {
                let patch: serde_json::Value = serde_json::from_str(body).expect("json");
                kept.lock().push(patch);
                Some(Reply::json(user.clone()))
            }
            _ => crate::app::testkit::account(&user, method, path),
        });
        (api, patches)
    }

    /// The next midnight on this device, as the status's default end.
    fn next_midnight() -> chrono::DateTime<chrono::Utc> {
        use chrono::TimeZone;
        let day = chrono::Local::now().date_naive().succ_opt().unwrap();
        chrono::Local
            .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    /// GEL-909: the status is written in the menu's first row. Enter keeps
    /// it until midnight here, the menu stays open, and an empty one takes
    /// the status away. Esc puts back what was there, and only that.
    #[test]
    fn the_status_is_written_in_the_menus_first_row() {
        let _config = TempConfig::new("status-inline");
        let (api, patches) = status_api(serde_json::json!({"status_until": null}));
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        let write = |harness: &mut App<'_>, text: &str| {
            click_node(harness, "your row", |h| {
                h.query_all_by_role(Role::MenuItem)
                    .find(|n| {
                        let label = n.accesskit_node().label().unwrap_or_default();
                        label.starts_with("Lena")
                    })
                    .map(id_of)
            });
            wait_for_label(harness, "Statustext");
            harness.run_steps(3);
            let at = harness.get_by_label("Statustext");
            at.type_text(text);
            harness.run_steps(2);
        };
        write(&mut harness, "Im Zug");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(3);
        assert!(harness.query_by_label("Statustext").is_none());
        assert!(harness.query_by_label("Anwesenheit").is_some());
        assert!(patches.lock().is_empty());

        write(&mut harness, "Im Zug");
        harness.key_press(egui::Key::Enter);
        wait_for(&mut harness, "the save", |_| !patches.lock().is_empty());
        assert!(harness.query_by_label("Anwesenheit").is_some());
        let sent = patches.lock()[0].clone();
        assert_eq!(sent["status_text"], "Im Zug");
        let until: chrono::DateTime<chrono::Utc> =
            serde_json::from_value(sent["status_until"].clone()).expect("an end");
        assert_eq!(until, next_midnight());
    }

    /// A failed server logout shows the strip with "Erneut abmelden" (SessionRecoveryNotice LogoutFailed).
    #[test]
    fn a_failed_logout_offers_to_try_again() {
        let _config = TempConfig::new("logout-failed");
        let fail = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let failing = fail.clone();
        let api = FakeApi::start(true, move |method, path, _| {
            (method == "POST"
                && path == "/auth/logout"
                && failing.load(std::sync::atomic::Ordering::SeqCst))
            .then(|| Reply::error(500, "internal"))
        });
        let mut harness = launcher(&api, "/");
        choose_sign_out(&mut harness);
        click_last(&mut harness, Role::Button, "Abmelden");
        let text = "Abmelden nicht bestätigt. Versuche es noch einmal.";
        wait_for_label(&mut harness, text);
        fail.store(false, std::sync::atomic::Ordering::SeqCst);
        click_role(&mut harness, Role::Button, "Erneut abmelden");
        wait_for(&mut harness, "the strip to go", |h| {
            h.query_by_label(text).is_none()
        });
    }

    /// Esc closes the open menu and is used up there: the conversation
    /// under it is not marked read too, nor with Shift the whole server.
    #[test]
    fn esc_closes_the_menu_and_marks_nothing_read() {
        use crate::app::testkit::{ALLGEMEIN, HOME, wait_until_idle, workspace};

        let _config = TempConfig::new("menu-esc");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        let reads = || {
            api.seen
                .lock()
                .iter()
                .filter(|r| r.starts_with("PUT ") && r.ends_with("/read"))
                .count()
        };
        // With nothing open, Esc marks #allgemein read once it is shown.
        wait_until_idle(&mut harness);
        harness.key_press(egui::Key::Escape);
        wait_until_idle(&mut harness);
        assert_eq!(reads(), 1, "the Esc mark-read");
        let before = reads();
        for shift in [false, true] {
            open_menu(&mut harness);
            if shift {
                harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Escape);
            } else {
                harness.key_press(egui::Key::Escape);
            }
            wait_until_idle(&mut harness);
            assert!(
                harness.query_by_label("Anwesenheit").is_none(),
                "closed (shift: {shift})"
            );
            assert_eq!(reads(), before, "nothing marked read (shift: {shift})");
            // The focus is back on the avatar (Popover.tsx).
            assert_eq!(
                harness.ctx.memory(|m| m.focused()),
                Some(super::profile_id()),
                "focus (shift: {shift})"
            );
        }
    }

    // ------------------------------------------------ accounts (GEL-281)

    const JONAS: &str = "00000000-0000-4000-8000-000000000042";

    fn jonas() -> serde_json::Value {
        let mut user = crate::app::testkit::lena();
        user["id"] = JONAS.into();
        user["name"] = "Jonas".into();
        user["email"] = "jonas@example.test".into();
        user["username"] = "jonas".into();
        user
    }

    fn jonas_account() -> super::Account {
        super::Account::of(&jonas()).unwrap()
    }

    /// The stand-in API for several accounts: the session cookie says who
    /// asks, "jonas" for Jonas, "gone" for a session the server ended,
    /// Lena's otherwise. A sign-in makes Jonas's session.
    fn accounts_api() -> FakeApi {
        use crate::app::testkit::{account, sent_session};
        FakeApi::start(true, |method, path, _| {
            match (method, path, sent_session().as_deref()) {
                ("POST", "/auth/login", None) => Some(
                    Reply::json(serde_json::json!({
                        "user": jonas(), "csrf_token": "csrf", "operator": false
                    }))
                    .header("set-cookie", "gelabber_session=jonas; Path=/"),
                ),
                (_, _, Some("jonas")) => account(&jonas(), method, path),
                ("GET", "/auth/session", Some("gone")) => Some(Reply::json(
                    serde_json::json!({"user": null, "csrf_token": "csrf"}),
                )),
                _ => None,
            }
        })
    }

    /// Lena signed in, Jonas waiting with the session `cookie`.
    fn jonas_waiting(api: &FakeApi, cookie: &str) -> App<'static> {
        use crate::platform::accounts;
        accounts::update(&api.origin, |a| a.signed_in(jonas_account()));
        accounts::park(&api.origin, jonas_account().id, cookie);
        let client = gelabber_client::Client::new(&api.origin).unwrap();
        client.http().restore_session_cookie("lena");
        crate::app::testkit::launcher_with(api, client, "/")
    }

    const SWITCH_ASKS: &str = "Konto wechseln?";

    /// "Konto wechseln" holds the other account with its @username, adding
    /// one, and signing out, with two accounts of both.
    #[test]
    fn the_menu_lists_the_other_accounts_and_add_account() {
        let _config = TempConfig::new("accounts-menu");
        let api = accounts_api();
        let mut harness = jonas_waiting(&api, "jonas");
        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln"]);
        wait_for_label(&mut harness, "Jonas, @jonas");
        let entries = entries(&harness);
        let from = entries.iter().position(|e| e == "Jonas, @jonas");
        assert_eq!(
            entries[from.expect("the account")..],
            [
                "Jonas, @jonas",
                "Konto hinzufügen",
                "Adresse wechseln …",
                "Abmelden",
                "Von allen Konten abmelden"
            ]
        );
    }

    /// In a call, switching says so first; "Abbrechen" stays. Confirmed,
    /// Jonas is in use without a password, and Lena waits in his menu.
    #[test]
    fn switching_in_a_call_asks_first() {
        use crate::platform::{accounts, session};
        let _config = TempConfig::new("accounts-switch-call");
        let api = accounts_api();
        let mut harness = jonas_waiting(&api, "jonas");
        open_menu(&mut harness);
        let call = harness.state_mut().app().unwrap().call().clone();
        call.set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(uuid::Uuid::from_u128(1)),
            channel: Some(uuid::Uuid::from_u128(2)),
            ..Default::default()
        });
        choose(&mut harness, &["Konto wechseln", "Jonas, @jonas"]);
        wait_for_label(&mut harness, SWITCH_ASKS);
        assert!(
            harness
                .query_by_label("Du verlässt dabei den Sprachkanal.")
                .is_some()
        );
        click_last(&mut harness, Role::Button, "Abbrechen");
        wait_for(&mut harness, "the question to go", |h| {
            h.query_by_label(SWITCH_ASKS).is_none()
        });
        let client = harness.state_mut().app().unwrap().client().clone();
        assert_eq!(client.http().session_cookie().as_deref(), Some("lena"));

        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln", "Jonas, @jonas"]);
        wait_for_label(&mut harness, SWITCH_ASKS);
        click_last(&mut harness, Role::Button, "Wechseln");
        wait_for(&mut harness, "Jonas in the user panel", |h| {
            account_button(h, "Jonas").is_some()
        });
        assert!(!api.saw("POST /auth/logout"), "Lena stays signed in");
        assert!(!api.saw("POST /auth/login"), "no password");
        // Jonas's cookie is the instance's now, Lena's waits.
        assert_eq!(session::stored(&api.origin).as_deref(), Some("jonas"));
        let lena = crate::app::testkit::LENA.parse().unwrap();
        assert_eq!(
            session::stored(&accounts::parked_key(&api.origin, lena)).as_deref(),
            Some("lena")
        );
        open_account(&mut harness, "Jonas");
        choose(&mut harness, &["Konto wechseln"]);
        wait_for_label(&mut harness, "Lena, @lena");
    }

    /// A waiting account whose session the server ended: the sign-in page
    /// says so and it leaves the list; Lena is a click away.
    #[test]
    fn a_switch_to_an_ended_session_says_so() {
        let _config = TempConfig::new("accounts-gone");
        let api = accounts_api();
        let mut harness = jonas_waiting(&api, "gone");
        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln", "Jonas, @jonas"]);
        wait_for_label(&mut harness, "Das Konto ist nicht mehr angemeldet.");
        assert!(
            crate::platform::accounts::load(&api.origin)
                .get(jonas_account().id)
                .is_none()
        );
        click_role(&mut harness, Role::Button, "Weiter als Lena");
        wait_for(&mut harness, "Lena in the user panel", |h| {
            account_button(h, "Lena").is_some()
        });
    }

    /// "Konto hinzufügen" opens the sign-in with Lena waiting; the sign-in
    /// sends no cookie, so her session stays, and Jonas joins the list.
    /// "Von allen Konten abmelden" then ends both sessions.
    #[test]
    fn adding_an_account_keeps_the_one_in_use() {
        use crate::screens::auth::tests::type_into;
        let _config = TempConfig::new("accounts-add");
        let api = accounts_api();
        let client = gelabber_client::Client::new(&api.origin).unwrap();
        client.http().restore_session_cookie("lena");
        let mut harness = crate::app::testkit::launcher_with(&api, client, "/");
        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln", "Konto hinzufügen"]);
        wait_for_label(&mut harness, "Angemeldete Konten");
        assert!(harness.query_by_label("Weiter als Lena").is_some());
        type_into(&mut harness, "E-Mail-Adresse", "jonas@example.test");
        type_into(&mut harness, "Passwort", "parity-pass-123");
        click_last(&mut harness, Role::Button, "Anmelden");
        wait_for(&mut harness, "Jonas in the user panel", |h| {
            account_button(h, "Jonas").is_some()
        });
        assert!(!api.saw("POST /auth/logout"));
        open_account(&mut harness, "Jonas");
        choose(
            &mut harness,
            &["Konto wechseln", "Von allen Konten abmelden"],
        );
        wait_for_label(&mut harness, "Von allen Konten abmelden?");
        click_last(&mut harness, Role::Button, "Alle abmelden");
        wait_for(&mut harness, "both sign-outs", |_| {
            api.seen
                .lock()
                .iter()
                .filter(|r| *r == "POST /auth/logout")
                .count()
                == 2
        });
        wait_for_label(&mut harness, "Anmelden");
        assert!(harness.query_by_label("Angemeldete Konten").is_none());
    }

    /// Five signed in: "Konto hinzufügen" says why it waits.
    #[test]
    fn five_accounts_leave_no_room() {
        use crate::platform::accounts;
        let _config = TempConfig::new("accounts-full");
        let api = accounts_api();
        for n in 1..=4u128 {
            accounts::update(&api.origin, |a| {
                a.signed_in(super::Account {
                    id: uuid::Uuid::from_u128(n),
                    name: format!("Konto {n}"),
                    username: None,
                    avatar_url: None,
                })
            });
        }
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        choose(&mut harness, &["Konto wechseln"]);
        wait_for_label(&mut harness, "Konto hinzufügen");
        let add = harness.get_by_role_and_label(Role::MenuItem, "Konto hinzufügen");
        assert!(add.accesskit_node().is_disabled());
        assert!(crate::screens::auth::tests::painted(
            &harness,
            "Höchstens 5 Konten"
        ));
    }

    /// The stand-in API with Lena's workspace, Lena an operator or not.
    fn operator_api(operator: bool) -> FakeApi {
        feedback_api(operator, false)
    }

    /// As [`operator_api`], on an instance that takes feedback or not.
    fn feedback_api(operator: bool, feedback: bool) -> FakeApi {
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf", "operator": operator
            }))),
            ("GET", "/feedback/status") if feedback => Some(Reply::json(
                serde_json::json!({"enabled": true, "unread": 0}),
            )),
            _ => crate::app::testkit::workspace(method, path),
        })
    }

    fn menu(facts: &super::Facts) -> Vec<String> {
        super::super::row_menu::tests::outline(&super::menu(facts))
    }

    /// GEL-909: six rows for everyone, one more for operators and while an
    /// update waits. What is needed less often is one level down.
    #[test]
    fn the_menu_has_about_six_rows() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let everyone = menu(&super::Facts {
            saved: Some(0),
            scheduled: true,
            help: true,
            feedback: Some(false),
            ..Default::default()
        });
        let rows: Vec<&str> = everyone
            .iter()
            .filter_map(|row| row.split(" ▸ ").next())
            .collect();
        assert_eq!(
            rows,
            [
                "Anwesenheit",
                "Gespeichert und geplant",
                "Einstellungen",
                "—",
                "Konto wechseln",
                "Hilfe"
            ]
        );
        assert_eq!(
            everyone[4],
            "Konto wechseln ▸ Konto hinzufügen | Adresse wechseln … | — | Abmelden"
        );
        assert_eq!(
            everyone[5],
            "Hilfe ▸ Tastenkürzel | Hilfeseiten | Feedback geben"
        );
        let operator = menu(&super::Facts {
            operator: Some(3),
            ..Default::default()
        });
        assert_eq!(operator.last().map(String::as_str), Some("Betrieb"));
    }

    /// GEL-206: "Tastenkürzel" opens the sheet Strg+/ opens, and closing it
    /// gives the focus back to the avatar.
    #[test]
    fn the_shortcuts_open_from_the_menu() {
        let _config = TempConfig::new("menu-shortcuts");
        let api = operator_api(false);
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        choose(&mut harness, &["Hilfe", "Tastenkürzel"]);
        wait_for_label(&mut harness, "In Menüs und Listen");
        harness.run_steps(3);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the sheet to close", |h| {
            h.query_by_label("In Menüs und Listen").is_none()
        });
        harness.run_steps(3);
        let focused = harness.ctx.memory(|m| m.focused());
        assert_eq!(focused, Some(super::profile_id()));
    }

    /// GEL-206: "Hilfe" opens the instance's help pages in the system
    /// browser, in the interface language; an instance without them has no
    /// such entry.
    #[test]
    fn help_opens_the_browser_where_there_are_pages() {
        use crate::platform::open_testing::Recording;

        let _config = TempConfig::new("menu-help");
        for help in [false, true] {
            let api = FakeApi::start(true, move |method, path, _| match (method, path) {
                ("GET", "/public-pages.json") => {
                    let mut pages = serde_json::json!({"version": 1, "landing": false});
                    if help {
                        pages["help"] = serde_json::json!({"de": "/de/hilfe", "en": "/en/help"});
                    }
                    Some(Reply::json(pages))
                }
                _ => crate::app::testkit::workspace(method, path),
            });
            let opened = Recording::start();
            let mut harness = launcher(&api, "/");
            let client = harness.state_mut().app().unwrap().client().clone();
            wait_for(&mut harness, "the public pages", |_| {
                client.with_state(|s| s.public_pages.is_some())
            });
            open_menu(&mut harness);
            choose(&mut harness, &["Hilfe"]);
            wait_for_label(&mut harness, "Tastenkürzel");
            if !help {
                assert!(!entries(&harness).contains(&"Hilfeseiten".to_owned()));
                continue;
            }
            choose(&mut harness, &["Hilfeseiten"]);
            wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
            assert!(opened.opened()[0].ends_with("/de/hilfe"));
        }
    }

    /// An operator sees what waits in Betrieb at its entry (GEL-172), not
    /// at the avatar: that is for what is your own. `oc` reads the counts
    /// again at once. The overview's other fields are not read.
    #[test]
    fn open_reports_and_feedback_show_for_operators() {
        use std::sync::Arc;

        use crate::app::testkit::HOME;
        use crate::screens::auth::tests::painted;

        let _config = TempConfig::new("menu-operator-open");
        let open = Arc::new(parking_lot::Mutex::new((2, 1)));
        let answer = open.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf", "operator": true
            }))),
            ("GET", "/operator") => Some(Reply::json(serde_json::json!({
                "registration": "open", "mail": true, "mail_failing": false,
                "open_reports": answer.lock().0, "open_feedback": answer.lock().1,
                "report_mail": true, "warnings": [{"text": "MinIO", "docs": "deploy/README.md"}]
            }))),
            _ => crate::app::testkit::workspace(method, path),
        });
        let started = std::time::Instant::now();
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        wait_for(&mut harness, "the count", |h| painted(h, "3"));
        let name = account_button(&harness, "Lena").and_then(|n| n.accesskit_node().label());
        assert_eq!(name.as_deref(), Some("Lena"));

        wait_for(&mut harness, "the gateway", |_| {
            api.gateway.subscribed(HOME, None)
        });
        *open.lock() = (0, 0);
        api.gateway.push(serde_json::json!({"op": "oc"}));
        wait_for(&mut harness, "the count to go", |h| !painted(h, "3"));
        // Brought by `oc`: every read so far came after `started`, so the
        // minute's read could not have.
        assert!(started.elapsed() < super::super::operator::STALE);
    }

    /// Everyone else never asks for the operator's counts.
    #[test]
    fn others_never_read_the_operator_counts() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-operator-none");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        wait_for_label(&mut harness, "Anwesenheit");
        assert!(!api.saw("GET /operator"));
        let name = account_button(&harness, "Lena").and_then(|n| n.accesskit_node().label());
        assert_eq!(name.as_deref(), Some("Lena"));
    }

    /// The keys (#570): the menu opens on your row; the arrows go round the
    /// ends, Home and End, → into a submenu and ← out of it; Enter takes
    /// the entry.
    #[test]
    fn the_arrows_move_through_the_menu() {
        use crate::app::testkit::{HOME, focused_label};
        use egui::Key;

        let _config = TempConfig::new("menu-keys");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        harness.run_steps(4);
        for (key, want) in [
            (Key::Home, "Lena, Status schreiben"),
            (Key::ArrowDown, "Anwesenheit"),
            (Key::ArrowRight, "Automatisch"),
            (Key::ArrowDown, "Abwesend"),
            (Key::ArrowLeft, "Anwesenheit"),
            (Key::End, "Hilfe"),
            (Key::ArrowDown, "Lena, Status schreiben"),
            (Key::ArrowUp, "Hilfe"),
            (Key::ArrowUp, "Konto wechseln"),
            (Key::ArrowUp, "Einstellungen"),
        ] {
            harness.key_press(key);
            harness.run_steps(3);
            assert_eq!(focused_label(&harness).as_deref(), Some(want), "{key:?}");
        }
        harness.key_press(Key::Enter);
        wait_for_path(&mut harness, "/settings/appearance");
    }

    /// The modes (#590): Automatic is checked; another mode asks for how
    /// long first, right below its row, and the choice goes to the server
    /// and onto your avatar.
    #[test]
    fn a_mode_asks_for_how_long_and_is_saved() {
        let _config = TempConfig::new("presence-mode");
        let until = (chrono::Utc::now() + chrono::Duration::hours(8)).to_rfc3339();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf", "operator": false,
                "server_version": env!("CARGO_PKG_VERSION")
            }))),
            ("PUT", "/me/presence") => Some(Reply::json(
                serde_json::json!({"mode": "dnd", "until": until}),
            )),
            _ => crate::app::testkit::workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{}", crate::app::testkit::HOME));
        open_menu(&mut harness);
        choose(&mut harness, &["Anwesenheit"]);
        wait_for_label(&mut harness, "Automatisch");
        let radios: Vec<(String, bool)> = harness
            .query_all_by_role(Role::MenuItemRadio)
            .map(|n| {
                let node = n.accesskit_node();
                (
                    node.label().unwrap_or_default(),
                    node.toggled() == Some(egui::accesskit::Toggled::True),
                )
            })
            .collect();
        assert_eq!(
            radios,
            [
                ("Automatisch".to_owned(), true),
                ("Abwesend".to_owned(), false),
                ("Nicht stören".to_owned(), false),
                ("Unsichtbar".to_owned(), false),
            ]
        );
        assert!(!entries(&harness).iter().any(|e| e == "8 Stunden"));
        choose(&mut harness, &["Nicht stören"]);
        // The lengths and words of a mute (GEL-199), right below it.
        wait_for_label(&mut harness, "Bis ich es wieder einschalte");
        let shown = entries(&harness);
        let from = shown.iter().position(|e| e == "15 Minuten");
        assert_eq!(
            shown[from.expect("the lengths")..],
            [
                "15 Minuten",
                "1 Stunde",
                "3 Stunden",
                "8 Stunden",
                "24 Stunden",
                "3 Tage",
                "Bis ich es wieder einschalte"
            ]
        );
        click_role(&mut harness, Role::MenuItem, "8 Stunden");
        wait_for(&mut harness, "the mode saved", |_| {
            api.saw("PUT /me/presence")
        });
        harness.run_steps(3);
        assert!(
            harness.query_by_label("Anwesenheit").is_none(),
            "the menu closed"
        );
        let client = harness.state_mut().app().unwrap().client().clone();
        wait_for(&mut harness, "the mode shown", |_| {
            client.with_state(|s| s.presence_mode.mode == gelabber_client::PresenceMode::Dnd)
        });
        open_menu(&mut harness);
        choose(&mut harness, &["Anwesenheit"]);
        wait_for_label(&mut harness, "Nicht stören");
        assert!(client.with_state(|s| s.presence_mode.until.is_some()));
        let checked = harness
            .get_by_role_and_label(Role::MenuItemRadio, "Nicht stören")
            .accesskit_node()
            .toggled();
        assert_eq!(checked, Some(egui::accesskit::Toggled::True));
    }

    /// GEL-199: a mode offers what a mute does, in its words.
    #[test]
    fn a_mode_lasts_as_long_as_a_mute() {
        let names: Vec<&str> = gelabber_client::ModeDuration::ALL
            .iter()
            .map(|d| super::super::overlays::notify::duration_name(*d))
            .collect();
        let mutes: Vec<&str> = super::super::overlays::notify::MUTES
            .iter()
            .map(|(name, ..)| name())
            .collect();
        assert_eq!(names, mutes);
        let minutes: Vec<Option<i64>> = gelabber_client::ModeDuration::ALL
            .iter()
            .map(|d| d.minutes())
            .collect();
        let mute_minutes: Vec<Option<i64>> = super::super::overlays::notify::MUTES
            .iter()
            .map(|(.., m)| *m)
            .collect();
        assert_eq!(minutes, mute_minutes);
    }

    /// GEL-199: the bar says until when a mode lasts.
    #[test]
    fn the_bar_names_the_end_of_a_mode() {
        use crate::widgets::Presence;
        let until = chrono::Utc::now() + chrono::Duration::minutes(30);
        let dnd = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: Some(until),
        };
        assert_eq!(
            super::presence_line(Presence::Dnd, dnd),
            format!("Nicht stören bis {}", super::mode_end(until))
        );
        let forever = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        assert_eq!(super::presence_line(Presence::Dnd, forever), "Nicht stören");
    }

    /// `modeLabel`'s end: the time today, the weekday before it otherwise.
    #[test]
    fn a_mode_end_names_its_day_when_not_today() {
        use chrono::{Local, TimeZone};
        let today = Local::now()
            .date_naive()
            .and_hms_opt(18, 30, 0)
            .and_then(|t| Local.from_local_datetime(&t).single())
            .expect("today 18:30");
        assert_eq!(super::mode_end(today.to_utc()), "18:30");
        let later = super::mode_end((today + chrono::Duration::days(1)).to_utc());
        assert!(later.ends_with(", 18:30"), "{later}");
    }

    /// A mode the server turns down comes back as it was, with a toast.
    #[test]
    fn a_refused_mode_goes_back() {
        let _config = TempConfig::new("presence-mode-refused");
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(serde_json::json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf", "operator": false
            }))),
            ("PUT", "/me/presence") => Some(Reply::error(500, "internal")),
            _ => crate::app::testkit::workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{}", crate::app::testkit::HOME));
        open_menu(&mut harness);
        choose(
            &mut harness,
            &["Anwesenheit", "Abwesend", "Bis ich es wieder einschalte"],
        );
        let client = harness.state_mut().app().unwrap().client().clone();
        wait_for(&mut harness, "the refusal", |_| {
            client.with_state(|s| {
                matches!(
                    s.op("presence_mode"),
                    Some(gelabber_client::OpState::Failed(_))
                )
            })
        });
        wait_for_text(&mut harness, "Anwesenheit nicht geändert.");
        let mode = harness
            .state_mut()
            .app()
            .unwrap()
            .client()
            .with_state(|s| s.presence_mode.mode);
        assert_eq!(mode, gelabber_client::PresenceMode::Auto);
    }

    /// The gear leads to Audio during a call, which goes on (GEL-210).
    #[test]
    fn the_gear_opens_the_settings_in_a_call() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("gear-call");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Einstellungen");
        let call = harness.state_mut().app().unwrap().call().clone();
        call.set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: Some(uuid::Uuid::from_u128(1)),
            channel: Some(uuid::Uuid::from_u128(2)),
            ..Default::default()
        });
        harness.run_steps(4);
        // The panel's gear keeps its name (the overview's room card has
        // the call's own gear).
        click_role(&mut harness, Role::Button, "Einstellungen");
        wait_for_path(&mut harness, "/settings/media");
        assert_eq!(call.state().status, gelabber_call::CallStatus::Connected);
    }

    /// "Betrieb" is in the menu for operators only and opens the servers page in the browser (see `operator::web_path`);
    /// the app stays where it was.
    #[test]
    fn betrieb_shows_for_operators_and_opens_the_browser() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-operator");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        assert!(harness.query_by_label("Betrieb").is_none());

        let api = operator_api(true);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let opened = crate::platform::open_testing::Recording::start();
        open_menu(&mut harness);
        // It says that it leaves the app (GEL-270); the others stay in it.
        let description = |h: &App<'_>, label: &str| {
            h.get_by_role_and_label(Role::MenuItem, label)
                .accesskit_node()
                .description()
        };
        assert_eq!(
            description(&harness, "Betrieb").as_deref(),
            Some("Öffnet im Browser")
        );
        assert_eq!(description(&harness, "Einstellungen"), None);
        click_role(&mut harness, Role::MenuItem, "Betrieb");
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(
            opened.opened(),
            [format!("{}/operator/servers", api.origin)]
        );
        harness.run_steps(3);
        assert!(harness.query_by_label("Anwesenheit").is_none());
        let route = harness.state_mut().app().unwrap().nav().route().clone();
        assert_eq!(route, crate::route::Route::Server(HOME.parse().unwrap()));
    }

    /// GEL-909: a loaded update has a row over the panel and an entry in
    /// the menu; with the list folded a dot on the avatar (GEL-270).
    #[test]
    fn a_waiting_update_has_its_row_and_entry() {
        use crate::app::testkit::HOME;
        use crate::platform::update::{
            Manager, Notice, Offer, Phase, SetupAsk, SetupView, release_page, show_setup, take_ask,
        };

        let _config = TempConfig::new("menu-update");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let waiting = |offer, phase| SetupView {
            current: "0.98.0".into(),
            available: Some("0.99.0".into()),
            notice: Some(Notice {
                phase,
                ..Notice::new("0.99.0", offer)
            }),
            ..SetupView::default()
        };
        let named =
            |h: &App<'_>| account_button(h, "Lena").and_then(|n| n.accesskit_node().label());
        let entry = "Neu starten für 0.99.0";
        let top = |h: &App<'_>| account_button(h, "Lena").expect("the account").rect().top();
        show_setup(&harness.ctx, Some(waiting(Offer::Restart, Phase::Offer)));
        wait_for(&mut harness, "the account", |h| named(h).is_some());
        assert!(harness.query_by_label(entry).is_none(), "still loading");
        show_setup(&harness.ctx, Some(waiting(Offer::Restart, Phase::Ready)));
        wait_for_label(&mut harness, entry);
        crate::app::testkit::wait_until_idle(&mut harness);
        let row = harness.get_by_role_and_label(Role::Button, entry).rect();
        assert!(row.bottom() <= top(&harness), "{row:?}");
        assert_eq!(named(&harness).as_deref(), Some("Lena"));
        click_role(&mut harness, Role::Button, entry);
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::Install));
        open_menu(&mut harness);
        assert_eq!(entries(&harness)[1], entry);
        click_role(&mut harness, Role::MenuItem, entry);
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::Install));
        // With the list folded the dot says it, by the avatar's name.
        harness.set_size(egui::vec2(480.0, 360.0));
        wait_for(&mut harness, "the dot's name", |h| {
            named(h).as_deref() == Some("Lena, Neu starten für 0.99.0")
        });
        harness.set_size(egui::vec2(1280.0, 720.0));
        crate::app::testkit::wait_until_idle(&mut harness);

        // From the release page: in the browser, and it says so.
        show_setup(&harness.ctx, Some(waiting(Offer::Download, Phase::Offer)));
        let opened = crate::platform::open_testing::Recording::start();
        open_menu(&mut harness);
        let entry = "Version 0.99.0 laden";
        let description = harness
            .get_by_role_and_label(Role::MenuItem, entry)
            .accesskit_node()
            .description();
        assert_eq!(description.as_deref(), Some("Öffnet im Browser"));
        click_role(&mut harness, Role::MenuItem, entry);
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(opened.opened(), [release_page("0.99.0")]);

        // Nothing to click: pacman's update, or an install at work.
        let downloading = Phase::Downloading {
            downloaded: 1,
            total: Some(2),
        };
        for view in [
            waiting(Offer::PackageManager(Manager::Pacman), Phase::Offer),
            waiting(Offer::Restart, downloading),
        ] {
            show_setup(&harness.ctx, Some(view));
            wait_for(&mut harness, "the plain name", |h| {
                named(h).as_deref() == Some("Lena")
            });
            open_menu(&mut harness);
            assert_eq!(entries(&harness)[1], "Anwesenheit");
            harness.key_press(egui::Key::Escape);
            harness.run_steps(3);
        }
    }

    /// `/operator/{page}`: for operators the same page opens in the browser
    /// at once, and the app shows its start; anyone else meets "not found".
    #[test]
    fn betrieb_in_the_app_hands_off_to_the_browser() {
        let _config = TempConfig::new("route-operator");
        let api = operator_api(true);
        let opened = crate::platform::open_testing::Recording::start();
        let mut harness = launcher(&api, "/operator/reports");
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(
            opened.opened(),
            [format!("{}/operator/reports", api.origin)]
        );
        crate::app::testkit::wait_until(&mut harness, "a page of the app", |h| {
            let app = h.state_mut().app().expect("the app");
            !app.nav().location().path.starts_with("/operator")
        });

        let api = operator_api(false);
        let mut harness = launcher(&api, "/operator");
        wait_for_label(&mut harness, "Zur Startseite");
        assert_eq!(opened.opened().len(), 1);
    }

    /// The area's old address (GEL-257), from an operator mail already
    /// sent, opens the new one in the browser; anyone but an operator meets
    /// "not found" there, as before.
    #[test]
    fn an_old_operator_address_forwards() {
        let _config = TempConfig::new("route-operator-old");
        let api = operator_api(true);
        let opened = crate::platform::open_testing::Recording::start();
        let mut harness = launcher(&api, "/betrieb/konten");
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(
            opened.opened(),
            [format!("{}/operator/accounts", api.origin)]
        );
        crate::app::testkit::wait_until(&mut harness, "a page of the app", |h| {
            let app = h.state_mut().app().expect("the app");
            !app.nav().location().path.starts_with("/operator")
        });
        assert!(!harness.state_mut().app().unwrap().nav().can_go_back());

        let api = operator_api(false);
        let mut harness = launcher(&api, "/betrieb/meldungen");
        wait_for_label(&mut harness, "Zur Startseite");
        assert_eq!(opened.opened().len(), 1);
        let path = harness
            .state_mut()
            .app()
            .unwrap()
            .nav()
            .location()
            .path
            .clone();
        assert_eq!(path, "/betrieb/meldungen");
    }
}
