//! The user panel at the bottom of the sidebar column
//! (components/UserPanel.tsx, index.css `.user-panel`): your avatar with
//! presence, name and status line, and the settings gear. A click on the
//! name opens the account popover (#570): the status card, then the
//! presence modes (#590) and the account's entries as a menu. An update
//! put off with "Später" stays there, with a dot on the avatar (GEL-270).
//! The menu lists the instance's other signed-in accounts to switch to,
//! and "Konto hinzufügen" (GEL-281).

use egui::{Color32, Id, Rect, Ui, Vec2, pos2};
use gelabber_client::{
    ModeDuration, ModeState, OpState, PresenceMode, PresenceStatus, ProfilePatch,
};
use gelabber_i18n::{chat as texts, shell};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use crate::app::{AccountChange, AppCtx};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::platform::accounts::{self, Account, Accounts};
use crate::platform::update::{self, Notice, Offer, SetupAsk};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::widgets::{
    AvatarFrame, Button, InlineStatus, Popover, StatusTone, external, framed, hairline_h,
};

/// The status editor's text field.
const STATUS_FIELD: &str = "user-status-text";

/// The status card's draft while it is open.
#[derive(Clone, Default)]
struct StatusDraft {
    open: bool,
    status: super::status_editor::StatusDraft,
    /// The saved status as `status` last showed it.
    loaded: super::status_editor::StatusDraft,
    saved: Option<bool>,
    saving: bool,
    /// Focus the field on the next frame (the popover's initial focus).
    focus: bool,
    /// The mode whose durations show below its row (`asking`).
    asking: Option<PresenceMode>,
    /// The instance's signed-in accounts, read when the card opens.
    accounts: Option<Accounts>,
}

fn draft_id() -> Id {
    Id::unique("gelabber-user-status")
}

/// Another account signed in: the status card's draft goes.
pub(super) fn switch_account(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<StatusDraft>(draft_id()));
}

/// The folded panel's height at the rail's foot: one more button where the
/// server keeps bookmarks (GEL-120).
pub(super) fn rail_height(client: &gelabber_client::Client) -> f32 {
    let saved = client.with_state(|s| s.bookmarks.is_some());
    crate::screens::layout::RAIL_PANEL_HEIGHT + if saved { 6.0 + 36.0 } else { 0.0 }
}

/// `rect` is the 56px strip at the bottom of the sidebar column (taller
/// beside a call bar with a notice: the row stays in its first 56px); `context`
/// the server or DM whose presence counts (`ownPresence`). A rect as narrow
/// as the rail is the folded channel list's (GEL-34, `.is-nav-collapsed
/// .user-panel`): the avatar at the rail's foot, the gear above it, the
/// name only for screen readers; the shell paints the rail behind it.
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

    let now = chrono::Utc::now();
    let (id, name, avatar_url, frame, shown_status, status_end, presence, mode) =
        app.client.with_state(|s| {
            let me = s.me();
            let id = me.map(|m| m.id);
            let presence = id.map_or(PresenceStatus::Online, |id| {
                context
                    .and_then(|ctx| s.presence.get(&ctx).and_then(|m| m.get(&id)).copied())
                    .or_else(|| s.presence.values().find_map(|m| m.get(&id).copied()))
                    .unwrap_or(PresenceStatus::Online)
            });
            (
                id,
                me.map(|m| m.name.clone()),
                me.and_then(|m| m.avatar_url.clone()),
                me.and_then(|m| {
                    AvatarFrame::of(m.avatar_decoration.as_deref(), m.accent_color.as_deref())
                }),
                me.and_then(|m| m.status_at(now)),
                me.and_then(|m| m.status_until),
                presence,
                s.presence_mode,
            )
        });
    // Before the client knows the account, the session's user stands in.
    let session = app.session.user();
    let id = id.or_else(|| {
        session
            .and_then(|u| u.get("id"))
            .and_then(|v| v.as_str())
            .and_then(|v| v.parse().ok())
    });
    let name = name
        .or_else(|| {
            session
                .and_then(|u| u.get("name"))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_default();
    let avatar_url = avatar_url.or_else(|| {
        session
            .and_then(|u| u.get("avatar_url"))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    });
    // The mode wins over what the servers report (`ownShown`).
    let mode = ModeState {
        mode: mode.at(chrono::Utc::now()),
        ..mode
    };
    let presence = common::own_presence(mode.mode, presence);
    let subtitle = subtitle(presence, mode, shown_status.as_deref());
    // Your status leaves the line when it ends, before the server says so.
    if let Some(left) = status_end.and_then(|end| (end - now).to_std().ok()) {
        ui.ctx().request_repaint_after(left);
    }

    let inner_top = rect.top() + 1.0;
    // Taller beside a call bar with a notice (GEL-515), its row stays in
    // the strip's first 56px, beside the bar's controls.
    let row_bottom = if compact {
        rect.bottom()
    } else {
        rect.bottom()
            .min(rect.top() + crate::theme::layout::DOCK_HEIGHT)
    };
    let center_y = inner_top + (row_bottom - inner_top) / 2.0;
    let right = rect.right() - 1.0 - 8.0;
    // Messages saved for later (GEL-120): the reminders due.
    let saved_due = app
        .client
        .with_state(|s| s.bookmarks.is_some().then(|| s.reminders_due()));
    let (gear, saved, profile) = if compact {
        // Column, from the bottom: 10, the 40px avatar button, 6, the gear,
        // 6, the saved messages.
        let mid = rect.left() + (rect.width() - 1.0) / 2.0;
        let profile =
            Rect::from_center_size(pos2(mid, rect.bottom() - 10.0 - 20.0), Vec2::splat(40.0));
        let gear =
            Rect::from_center_size(pos2(mid, profile.top() - 6.0 - 18.0), Vec2::new(30.0, 36.0));
        (gear, gear.translate(Vec2::new(0.0, -42.0)), profile)
    } else {
        let gear = Rect::from_min_size(pos2(right - 30.0, center_y - 18.0), Vec2::new(30.0, 36.0));
        let saved = gear.translate(Vec2::new(-(30.0 + 4.0), 0.0));
        let first = if saved_due.is_some() { saved } else { gear };
        let profile = Rect::from_min_max(
            pos2(rect.left() + 8.0, center_y - 21.75),
            pos2(first.left() - 4.0, center_y + 21.75),
        );
        (gear, saved, profile)
    };
    // Feedback (#542): the entry while the instance takes it, and the dot
    // on the avatar and the entry while a reply is unread.
    let feedback = crate::screens::feedback::enabled(ui.ctx(), app) == Some(true);
    let unread = feedback && crate::screens::feedback::unread(ui.ctx(), app) > 0;
    // Operators (GEL-172): the same dot while reports or feedback wait.
    let open = super::operator::open(ui.ctx(), app);
    // An update that waits for a click: its entry, and the same dot.
    let waiting = update::setup_view(ui.ctx()).and_then(|v| v.waiting().cloned());

    let mut draft: StatusDraft = ui.data(|d| d.get_temp(draft_id())).unwrap_or_default();
    let response = common::click(ui, profile, profile_id());
    // What the dot stands for is part of the button's name (the web's sr-only).
    let mut profile_label = name.clone();
    if unread {
        profile_label = format!("{profile_label}, {}", shell::user_panel_feedback_unread());
    }
    if open > 0 {
        profile_label = format!("{profile_label}, {}", shell::user_panel_operator_open(open));
    }
    if waiting.is_some() {
        profile_label = format!("{profile_label}, {}", gelabber_i18n::app::update_ready());
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &profile_label));
    common::focus_visible(ui, &response, profile, theme.radius.md);
    if response.hovered() || draft.open {
        common::fill(&painter, profile, theme.radius.md, c.hover);
    }
    let avatar = Rect::from_min_size(
        pos2(profile.left() + 2.0, profile.center().y - 18.0),
        Vec2::splat(36.0),
    );
    let under = if response.hovered() || draft.open {
        c.hover
    } else if compact {
        c.rail
    } else {
        c.panel
    };
    framed(ui, avatar, frame, c.bg, || {
        common::avatar(
            ui,
            app.images,
            avatar,
            id,
            &name,
            avatar_url.as_deref(),
            14.0,
            1.0,
            under,
        );
    });
    common::presence_dot(&painter, &theme, avatar, presence);
    if unread || open > 0 || waiting.is_some() {
        // `.user-panel-avatar > .unread-dot`: top and right -1px, with a
        // 2px ring in the panel's colour.
        let center = pos2(avatar.right() + 1.0 - 4.0, avatar.top() - 1.0 + 4.0);
        painter.circle_filled(center, 6.0, under);
        crate::screens::feedback::dialog::dot(&painter, center, c.accent);
    }
    if !compact {
        let text_left = avatar.right() + 9.0;
        let text_max = profile.right() - 4.0 - text_left;
        let top = center_y - 19.75;
        let strong = line(ui, &name, text::BODY.weight(600.0), c.text, text_max);
        strong.paint(&painter, pos2(text_left, top));
        let small = line(
            ui,
            &subtitle,
            text::META.size(11.0).line_height(1.5),
            c.muted,
            text_max,
        );
        small.paint(&painter, pos2(text_left, top + 21.0 + 2.0));
    }
    if response.clicked() {
        draft.open = !draft.open;
        draft.status = app
            .client
            .with_state(|s| s.me().map(super::status_editor::StatusDraft::of))
            .unwrap_or_default();
        draft.loaded = draft.status.clone();
        draft.saved = None;
        draft.focus = draft.open;
        draft.asking = None;
        draft.accounts = None;
    }

    if let Some(due) = saved_due {
        saved_button(
            ui,
            app,
            saved,
            due as u64,
            if compact { c.rail } else { c.panel },
        );
    }

    // Always Settings, in a call too: the call's own settings are in the
    // voice room and in Settings → Audio (#570).
    let gear_response = icon_button(ui, gear, Icon::Gear, 21.0, shell::user_panel_settings());
    if gear_response.clicked() {
        app.nav.navigate("/settings/appearance");
    }

    if draft.open {
        let signed_in = draft
            .accounts
            .get_or_insert_with(|| accounts::load(&crate::app::origin(app.client)));
        let me = app.client.with_state(|s| s.me().map(|m| m.id));
        let others = signed_in.others(me).cloned().collect();
        let full = !signed_in.can_add();
        account_popover(
            ui,
            app,
            profile,
            id,
            &name,
            avatar_url.as_deref(),
            frame,
            presence,
            mode,
            &mut draft,
            Entries {
                feedback,
                unread,
                open,
                update: waiting,
                others,
                full,
            },
        );
    }
    ui.data_mut(|d| d.insert_temp(draft_id(), draft));
}

/// `.shell-icon-button` in the panel: 30×36, muted, hover fill.
/// "Gespeichert" (GEL-120), with a dot while a reminder is due.
fn saved_button(ui: &mut Ui, app: &AppCtx, rect: Rect, due: u64, under: Color32) {
    let label = match due {
        0 => texts::bookmarks_title().to_owned(),
        due => texts::bookmarks_title_due(due),
    };
    let response = icon_button(ui, rect, Icon::Bookmark, 21.0, &label);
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

fn icon_button(ui: &mut Ui, rect: Rect, icon: Icon, size: f32, label: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let response = common::click(ui, rect, icon_id(icon)).on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    common::focus_visible(ui, &response, rect, theme.radius.md);
    let color = if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.md, theme.c.hover);
        theme.c.text
    } else {
        theme.c.muted
    };
    let min = rect.center() - Vec2::splat(size / 2.0);
    icons::paint(ui.painter(), icon, min, size, color);
    response
}

/// The panel's icon buttons keep their id while their names change.
fn icon_id(icon: Icon) -> Id {
    Id::unique(("user-panel", icon))
}

/// The avatar and name: the account popover's button, and where the focus
/// goes back to.
fn profile_id() -> Id {
    Id::unique("user-panel-profile")
}

/// What an entry of the account menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MenuItem {
    Profile,
    Scheduled,
    /// While the instance takes feedback: the "Feedback geben" dialog.
    Feedback,
    Shortcuts,
    /// Where the instance publishes help pages: them, in the system browser.
    Help,
    /// Operators only: the operator area, in the system browser.
    Operator,
    /// An update the Windows setup installs: as the notice's button.
    InstallUpdate,
    /// An update from the release page, in the system browser.
    DownloadUpdate,
    /// Another signed-in account of this instance (GEL-281).
    Account(Uuid),
    AddAccount,
    SwitchServer,
    SignOut,
    /// While another account is signed in too.
    SignOutAll,
}

impl MenuItem {
    /// The entries that leave the app for the browser (GEL-270).
    fn opens_browser(self) -> bool {
        matches!(self, Self::Help | Self::Operator | Self::DownloadUpdate)
    }
}

/// The account menu's entries, in the web's order (`AccountMenu`):
/// "Profil bearbeiten", "Geplante Nachrichten" where the server has them
/// (GEL-96), "Feedback geben" while the instance takes feedback,
/// "Tastenkürzel", "Hilfe" where the instance has help pages (GEL-206),
/// "Betrieb" for operators (`Some` with what is open there), the app's own
/// update that waits, under "Konto wechseln" the `others` signed in on this
/// instance and "Konto hinzufügen", "Instanz wechseln …", and after a line
/// "Abmelden", with others "Von allen Konten abmelden". No
/// "Einstellungen": the gear is beside the avatar.
fn menu_items(
    scheduled: bool,
    operator: Option<i64>,
    feedback: bool,
    help: bool,
    update: Option<&Notice>,
    others: &[Account],
) -> Vec<(MenuItem, String)> {
    let mut items = vec![(
        MenuItem::Profile,
        shell::user_panel_edit_profile().to_owned(),
    )];
    if scheduled {
        let label = gelabber_i18n::chat::schedule_title().to_owned();
        items.push((MenuItem::Scheduled, label));
    }
    if feedback {
        items.push((MenuItem::Feedback, shell::user_panel_feedback().to_owned()));
    }
    items.push((MenuItem::Shortcuts, shell::shortcuts_title().to_owned()));
    if help {
        items.push((MenuItem::Help, shell::user_panel_help().to_owned()));
    }
    if let Some(open) = operator {
        let label = if open > 0 {
            shell::user_panel_operator_open(open)
        } else {
            shell::user_panel_operator().to_owned()
        };
        items.push((MenuItem::Operator, label));
    }
    // The update and "Instanz wechseln …" are the desktop app's own.
    if let Some(notice) = update
        && let Some(action) = notice.offer.action()
    {
        let item = if notice.offer == Offer::Restart {
            MenuItem::InstallUpdate
        } else {
            MenuItem::DownloadUpdate
        };
        let label = gelabber_i18n::app::update_entry(action, &notice.version);
        items.push((item, label));
    }
    for account in others {
        items.push((MenuItem::Account(account.id), account_label(account)));
    }
    items.push((MenuItem::AddAccount, shell::accounts_add().to_owned()));
    items.push((
        MenuItem::SwitchServer,
        shell::user_panel_switch_server().to_owned(),
    ));
    items.push((MenuItem::SignOut, shell::user_panel_sign_out().to_owned()));
    if !others.is_empty() {
        items.push((
            MenuItem::SignOutAll,
            shell::accounts_sign_out_all().to_owned(),
        ));
    }
    items
}

/// An account's entry as read out: "Jonas, @jonas".
fn account_label(account: &Account) -> String {
    match &account.username {
        Some(username) => format!("{}, @{username}", account.name),
        None => account.name.clone(),
    }
}

fn item_id(item: MenuItem) -> Id {
    Id::unique(("user-account-item", item))
}

/// The entry to focus after `key` on entry `at` of `count` (`accountStep`,
/// components/accountKeys.ts): ↓ and ↑ round the ends, Home and End jump,
/// ↑ on the first entry goes back to the status field (`Some(None)`).
fn account_step(key: egui::Key, at: usize, count: usize) -> Option<Option<usize>> {
    match key {
        egui::Key::ArrowDown => Some(Some((at + 1) % count)),
        egui::Key::ArrowUp => Some(at.checked_sub(1)),
        egui::Key::Home => Some(Some(0)),
        egui::Key::End => Some(Some(count - 1)),
        _ => None,
    }
}

/// What the account popover shows besides the card.
struct Entries {
    feedback: bool,
    unread: bool,
    /// Open reports and feedback entries, for operators.
    open: i64,
    /// An update that waits for a click ([`update::SetupView::waiting`]).
    update: Option<Notice>,
    /// The other signed-in accounts of this instance, as listed.
    others: Vec<Account>,
    /// [`accounts::MAX`] signed in: "Konto hinzufügen" waits.
    full: bool,
}

/// `hr.shell-menu-separator`: 4px above and below a 1px line, 6px in.
const SEPARATOR_H: f32 = 4.0 + 1.0 + 4.0;
/// `.shell-menu-item`: `--lr-control-md` tall, 2px between the menu's rows.
const ITEM_H: f32 = 36.0;
const MENU_GAP: f32 = 2.0;

/// The account's entries under the status card; returns the one chosen.
fn account_menu(
    ui: &mut Ui,
    images: &Images,
    left: f32,
    top: f32,
    width: f32,
    items: &[(MenuItem, String)],
    entries: &Entries,
) -> Option<MenuItem> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    // The unread entry's name carries the web's sr-only suffix.
    let feedback_label = format!(
        "{}, {}",
        shell::user_panel_feedback(),
        shell::user_panel_feedback_unread()
    );
    let separator = |ui: &Ui, y: f32| {
        hairline_h(
            ui.painter(),
            &theme,
            left + 6.0..=left + width - 6.0,
            y + 4.0,
        );
    };
    let mut picked = None;
    let mut y = top;
    separator(ui, y);
    y += SEPARATOR_H + MENU_GAP;
    let mut headed = false;
    for (action, label) in items {
        if *action == MenuItem::SignOut {
            separator(ui, y);
            y += SEPARATOR_H + MENU_GAP;
        }
        if matches!(action, MenuItem::Account(_)) && !headed {
            headed = true;
            y = menu_heading(ui, left, y, width, shell::accounts_switch());
        }
        let item = Rect::from_min_size(pos2(left, y), Vec2::new(width, ITEM_H));
        if *action == MenuItem::AddAccount && entries.full {
            add_account_full(ui, item, label);
            y += ITEM_H + MENU_GAP;
            continue;
        }
        let response = common::click(ui, item, item_id(*action));
        let dotted = match action {
            MenuItem::Feedback => entries.unread,
            // Its name says the count already.
            MenuItem::Operator => entries.open > 0,
            _ => false,
        };
        let name = if dotted && *action == MenuItem::Feedback {
            feedback_label.as_str()
        } else {
            label.as_str()
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, name));
        let response = if *action == MenuItem::SwitchServer {
            response.on_hover_text(format!("{}+{}+S", shell::keys_ctrl(), shell::keys_shift()))
        } else {
            response
        };
        if response.hovered() {
            common::fill(ui.painter(), item, theme.radius.sm, c.hover);
        }
        common::focus_visible(ui, &response, item, theme.radius.sm);
        let color = if matches!(action, MenuItem::SignOut | MenuItem::SignOutAll) {
            c.danger
        } else {
            c.text
        };
        match action {
            MenuItem::Account(id) => {
                if let Some(account) = entries.others.iter().find(|a| a.id == *id) {
                    account_row(ui, images, item, account, response.hovered());
                }
            }
            _ => {
                let block = Block::single(ui, label, text::UI, color);
                paint_mid(ui.painter(), &block, item.left() + 10.0, item.center().y);
            }
        }
        if action.opens_browser() {
            let right = item.right() - 10.0;
            external::mark(ui.painter(), &response, right, item.center().y, c.muted);
        }
        if dotted {
            // `.unread-dot` with `margin-left: auto`: at the entry's right
            // padding, centred on the line, before the browser's mark.
            let mut right = item.right() - 10.0;
            if action.opens_browser() {
                right -= external::ROOM;
            }
            crate::screens::feedback::dialog::dot(
                ui.painter(),
                pos2(right - 4.0, item.center().y),
                c.accent,
            );
        }
        if response.clicked() {
            picked = Some(*action);
        }
        y += ITEM_H + MENU_GAP;
    }
    picked
}

/// A heading over rows of the menu in caps, like "Anwesenheit": a label
/// that is no entry. Returns where the rows under it start.
fn menu_heading(ui: &Ui, left: f32, top: f32, width: f32, label: &str) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let heading = Rect::from_min_size(pos2(left, top), Vec2::new(width, mode_heading_height()));
    let response = ui.interact(
        heading,
        Id::unique(("user-menu-heading", label)),
        egui::Sense::hover(),
    );
    crate::widgets::announce(&response, egui::Role::Label, label);
    Block::single(ui, &label.to_uppercase(), text::CAPS, c.muted)
        .paint(ui.painter(), pos2(left + 10.0, top + 6.0));
    heading.bottom()
}

/// Another account's entry: its avatar, its name and its @username, muted.
fn account_row(ui: &Ui, images: &Images, item: Rect, account: &Account, hovered: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let avatar = Rect::from_center_size(
        pos2(item.left() + 10.0 + 10.0, item.center().y),
        Vec2::splat(20.0),
    );
    let under = if hovered { c.hover } else { c.elevated };
    common::avatar(
        ui,
        images,
        avatar,
        Some(account.id),
        &account.name,
        account.avatar_url.as_deref(),
        8.0,
        1.0,
        under,
    );
    let x = item.left() + MODE_TEXT_X - 6.0;
    let max = item.right() - 10.0 - x;
    let name = line(ui, &account.name, text::UI, c.text, max);
    paint_mid(ui.painter(), &name, x, item.center().y);
    if let Some(username) = &account.username {
        let x = x + name.width() + 6.0;
        let handle = line(
            ui,
            &format!("@{username}"),
            text::UI,
            c.muted,
            item.right() - 10.0 - x,
        );
        paint_mid(ui.painter(), &handle, x, item.center().y);
    }
}

/// "Konto hinzufügen" with [`accounts::MAX`] signed in: no entry to take,
/// and why at its end.
fn add_account_full(ui: &Ui, item: Rect, label: &str) {
    let c = Theme::of(ui.ctx()).c;
    let hint = shell::accounts_full();
    let response = ui
        .interact(item, item_id(MenuItem::AddAccount), egui::Sense::hover())
        .on_hover_text(hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, false, label));
    let block = Block::single(ui, label, text::UI, c.muted);
    paint_mid(ui.painter(), &block, item.left() + 10.0, item.center().y);
    let hint = Block::single(ui, hint, text::META, c.muted);
    paint_mid(
        ui.painter(),
        &hint,
        item.right() - 10.0 - hint.width(),
        item.center().y,
    );
}

/// A row of the presence modes (`PresenceModeMenu`): a mode, or one of the
/// durations below the mode that asks.
fn mode_id(mode: PresenceMode) -> Id {
    Id::unique(("user-presence-mode", mode))
}

fn duration_id(duration: ModeDuration) -> Id {
    Id::unique(("user-presence-duration", duration))
}

/// The modes' rows in order, the durations under the one that asks.
fn mode_ids(asking: Option<PresenceMode>, durations: &[ModeDuration]) -> Vec<Id> {
    let mut ids = Vec::new();
    for mode in PresenceMode::ALL {
        ids.push(mode_id(mode));
        if asking == Some(mode) {
            ids.extend(durations.iter().copied().map(duration_id));
        }
    }
    ids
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

/// What the mode does, under its name while it asks.
fn mode_hint(mode: PresenceMode) -> Option<&'static str> {
    match mode {
        PresenceMode::Dnd => Some(shell::presence_mode_hint_dnd()),
        PresenceMode::Invisible => Some(shell::presence_mode_hint_invisible()),
        _ => None,
    }
}

/// The label column of a mode's row: after the 10px dot with 4px either
/// side, the item's 10px padding and its 8px gap.
const MODE_TEXT_X: f32 = 10.0 + 18.0 + 8.0;

/// The hint under the asking mode's name, wrapped to the row.
fn hint_block(ui: &Ui, width: f32, mode: PresenceMode) -> Option<Block> {
    let theme = Theme::of(ui.ctx());
    mode_hint(mode).map(|hint| {
        Block::wrapped(
            ui,
            hint,
            text::META,
            theme.c.muted,
            width - MODE_TEXT_X - 10.0,
        )
    })
}

/// A mode's row: one line, or two with the hint while it asks.
fn mode_row_height(ui: &Ui, width: f32, mode: PresenceMode, asking: bool) -> f32 {
    match asking.then(|| hint_block(ui, width, mode)).flatten() {
        Some(hint) => (8.0 + text::UI.line_px() + hint.height() + 8.0).max(ITEM_H),
        None => ITEM_H,
    }
}

/// The modes' heading (`.presence-mode__heading`, GEL-250): "Anwesenheit"
/// in caps, padding 6 10 2.
fn mode_heading_height() -> f32 {
    6.0 + text::CAPS.line_px() + 2.0
}

/// The height of [`mode_menu`].
fn modes_height(
    ui: &Ui,
    width: f32,
    asking: Option<PresenceMode>,
    durations: &[ModeDuration],
) -> f32 {
    mode_heading_height()
        + PresenceMode::ALL
            .into_iter()
            .map(|mode| {
                let open = asking == Some(mode);
                let durations = if open {
                    durations.len() as f32 * (ITEM_H + MENU_GAP)
                } else {
                    0.0
                };
                mode_row_height(ui, width, mode, open) + MENU_GAP + durations
            })
            .sum::<f32>()
}

/// A choice in the modes: open or close a mode's durations, or set one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModeChoice {
    Ask(Option<PresenceMode>),
    Set(PresenceMode, ModeDuration),
}

/// The presence modes at the top of the account menu (#590) under their
/// heading (GEL-250): Automatic takes at once, the others ask for how long
/// first, right below their row.
fn mode_menu(
    ui: &mut Ui,
    left: f32,
    top: f32,
    width: f32,
    current: PresenceMode,
    asking: Option<PresenceMode>,
    durations: &[ModeDuration],
) -> Option<ModeChoice> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut chosen = None;
    // The heading names the modes and is no entry: no focus, no arrow stop.
    let mut y = menu_heading(ui, left, top, width, shell::presence_mode_label());
    for mode in PresenceMode::ALL {
        let open = asking == Some(mode);
        let height = mode_row_height(ui, width, mode, open);
        let row = Rect::from_min_size(pos2(left, y), Vec2::new(width, height));
        let response = common::click(ui, row, mode_id(mode));
        let name = mode_name(mode);
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::MenuItemRadio, true, current == mode, name)
        });
        if response.hovered() {
            common::fill(ui.painter(), row, theme.radius.sm, c.hover);
        }
        common::focus_visible(ui, &response, row, theme.radius.sm);
        let hint = open.then(|| hint_block(ui, width, mode)).flatten();
        let block = Block::single(ui, name, text::UI, c.text);
        let line_y = if hint.is_some() {
            row.top() + 8.0 + text::UI.line_px() / 2.0
        } else {
            row.center().y
        };
        // The cut-outs take the menu's surface.
        mode_dot(mode).paint(
            ui.painter(),
            &theme,
            pos2(row.left() + 10.0 + 4.0 + 5.0, line_y),
            10.0,
            c.elevated,
        );
        paint_mid(ui.painter(), &block, row.left() + MODE_TEXT_X, line_y);
        if let Some(hint) = &hint {
            hint.paint(
                ui.painter(),
                pos2(
                    row.left() + MODE_TEXT_X,
                    row.top() + 8.0 + text::UI.line_px(),
                ),
            );
        }
        if response.clicked() {
            chosen = Some(match mode {
                PresenceMode::Auto => ModeChoice::Set(mode, ModeDuration::Forever),
                _ if open => ModeChoice::Ask(None),
                _ => ModeChoice::Ask(Some(mode)),
            });
        }
        y += height + MENU_GAP;
        if !open {
            continue;
        }
        for &duration in durations {
            let item = Rect::from_min_size(pos2(left, y), Vec2::new(width, ITEM_H));
            let response = common::click(ui, item, duration_id(duration));
            let label = super::overlays::notify::duration_name(duration);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, true, label));
            if response.hovered() {
                common::fill(ui.painter(), item, theme.radius.sm, c.hover);
            }
            common::focus_visible(ui, &response, item, theme.radius.sm);
            let block = Block::single(ui, label, text::UI, c.text);
            // `.presence-mode__durations`: indented to the modes' names.
            paint_mid(
                ui.painter(),
                &block,
                item.left() + MODE_TEXT_X,
                item.center().y,
            );
            if response.clicked() {
                chosen = Some(ModeChoice::Set(mode, duration));
            }
            y += ITEM_H + MENU_GAP;
        }
    }
    chosen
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

/// The line under your name (`panelSubtitle`): [`presence_line`], so it
/// says when Do not disturb ends (GEL-199), then the status if there is
/// one, its emoji in front (GEL-111).
fn subtitle(presence: crate::widgets::Presence, mode: ModeState, status: Option<&str>) -> String {
    let line = presence_line(presence, mode);
    match status.filter(|t| !t.is_empty()) {
        Some(text) => format!("{line} · {text}"),
        None => line,
    }
}

/// When a mode or a status ends (`modeLabel`): "18:30" today, else
/// "Mo., 09:00".
pub(super) fn mode_end(until: chrono::DateTime<chrono::Utc>) -> String {
    use chrono::{Datelike, Local, Timelike};
    let local = until.with_timezone(&Local);
    let time = format!("{:02}:{:02}", local.hour(), local.minute());
    if local.date_naive() == Local::now().date_naive() {
        time
    } else {
        let weekday =
            gelabber_i18n::intl::weekday_name(local.weekday().num_days_from_monday(), true);
        format!("{weekday}, {time}")
    }
}

/// The height of [`account_menu`] for `items`.
fn menu_height(items: &[(MenuItem, String)]) -> f32 {
    let count = items.len();
    let heading = if items.iter().any(|(i, _)| matches!(i, MenuItem::Account(_))) {
        mode_heading_height()
    } else {
        0.0
    };
    2.0 * SEPARATOR_H + count as f32 * ITEM_H + (count + 1) as f32 * MENU_GAP + heading
}

/// The popover's keys (`moveInAccount`): ↓ from the status field to the
/// first entry, the arrows, Home and End within the menu (the modes, their
/// durations while open, then the account's entries).
fn account_keys(ui: &Ui, ids: &[Id], field: Id) {
    let focused = ui.memory(|m| m.focused());
    let at = focused.and_then(|f| ids.iter().position(|id| *id == f));
    if let Some(at) = at {
        // The arrows move between the entries instead of egui's focus.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                ids[at],
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
        let keys = [
            egui::Key::ArrowDown,
            egui::Key::ArrowUp,
            egui::Key::Home,
            egui::Key::End,
        ];
        let pressed = ui.input_mut(|i| {
            keys.into_iter()
                .find(|k| i.consume_key(egui::Modifiers::NONE, *k))
        });
        if let Some(step) = pressed.and_then(|k| account_step(k, at, ids.len())) {
            let next = step.map_or(field, |n| ids[n]);
            ui.memory_mut(|m| m.request_focus(next));
            crate::widgets::set_keyboard_focus(ui.ctx(), true);
        }
    } else if focused == Some(field)
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
    {
        ui.memory_mut(|m| m.request_focus(ids[0]));
        crate::widgets::set_keyboard_focus(ui.ctx(), true);
    }
}

/// What a chosen entry does.
/// The instance's help pages in the interface language, if its
/// `/public-pages.json` names any: a server before v0.31 has none, and a
/// web container that could not write them publishes none.
fn help_path<'a>(app: &'a AppCtx<'_>) -> Option<&'a str> {
    let help = app.public_pages.as_ref()?.help.as_ref()?;
    help.path(gelabber_i18n::get())
}

fn pick(ui: &Ui, app: &mut AppCtx, item: MenuItem, update: Option<&Notice>) {
    match item {
        // As the notice's button, which comes back to show how far it is.
        MenuItem::InstallUpdate => update::ask(ui.ctx(), SetupAsk::Install),
        MenuItem::DownloadUpdate => {
            if let Some(notice) = update {
                let page = update::release_page(&notice.version);
                crate::platform::open_link(ui.ctx(), &page);
            }
        }
        MenuItem::Profile => app.nav.navigate("/settings/profile"),
        MenuItem::Scheduled => {
            // The avatar takes the focus back, as after the feedback.
            crate::widgets::opener::opened_from(ui.ctx(), profile_id());
            super::overlays::open_scheduled(ui.ctx());
        }
        MenuItem::Shortcuts => {
            crate::widgets::opener::opened_from(ui.ctx(), profile_id());
            super::overlays::open_shortcuts(ui.ctx());
        }
        MenuItem::Help => {
            if let Some(path) = help_path(app) {
                super::operator::open_in_browser(ui.ctx(), app, path);
            }
        }
        MenuItem::Operator => {
            super::operator::open_in_browser(ui.ctx(), app, &super::operator::web_path(None))
        }
        MenuItem::Account(id) => switch(ui.ctx(), app, AccountChange::Switch(id)),
        MenuItem::AddAccount => switch(ui.ctx(), app, AccountChange::Add),
        MenuItem::SwitchServer => crate::setup::switch_server(ui.ctx()),
        MenuItem::SignOut => log_out(ui.ctx(), app),
        MenuItem::SignOutAll => {
            let lost = losses(ui.ctx(), app, true);
            super::overlays::ask(ui.ctx(), super::overlays::Question::sign_out_all(&lost));
        }
        MenuItem::Feedback => {
            // The popover closes, and the avatar takes the focus back from
            // the dialog (UserPanel.tsx).
            crate::widgets::opener::opened_from(ui.ctx(), profile_id());
            crate::screens::feedback::open_dialog(ui.ctx(), app);
        }
    }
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

/// The account popover, 320px above the name: who you are and the status
/// line with "Speichern" (`StatusCard`), then the account's entries
/// (`AccountMenu`).
#[allow(clippy::too_many_arguments)]
fn account_popover(
    ui: &mut Ui,
    app: &mut AppCtx,
    anchor: Rect,
    id: Option<Uuid>,
    name: &str,
    avatar_url: Option<&str>,
    frame: Option<AvatarFrame>,
    presence: crate::widgets::Presence,
    mode: ModeState,
    draft: &mut StatusDraft,
    entries: Entries,
) {
    use super::status_editor::{self, StatusEditor};
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (saved_user, saving) = app.client.with_state(|s| {
        (
            s.me().cloned(),
            matches!(s.op("profile"), Some(OpState::Pending)),
        )
    });
    if draft.saving && !saving {
        draft.saving = false;
        draft.saved = Some(
            app.client
                .with_state(|s| matches!(s.op("profile"), Some(OpState::Done))),
        );
        if draft.saved == Some(true)
            && let Some(user) = &saved_user
        {
            draft.status = status_editor::StatusDraft::of(user);
        }
    }
    // An end while the card is open is no edit (GEL-111).
    if let Some(user) = &saved_user {
        let now = chrono::Local::now();
        let shown = status_editor::StatusDraft::of_at(user, now);
        draft.status.follow(&draft.loaded, &shown, now);
        draft.loaded = shown;
    }
    let field_id = crate::widgets::field::field_id(STATUS_FIELD);
    // Asked again until the field holds it: the click that opened the
    // card settles focus in the same frame.
    if draft.focus {
        if ui.memory(|m| m.has_focus(field_id)) {
            draft.focus = false;
        } else {
            ui.memory_mut(|m| m.request_focus(field_id));
        }
    }
    let changed = saved_user
        .as_ref()
        .is_some_and(|u| draft.status.changed(u, chrono::Local::now()));
    let items = menu_items(
        app.client.with_state(|s| s.scheduled.is_some()),
        app.session.operator().then_some(entries.open),
        entries.feedback,
        help_path(app).is_some(),
        entries.update.as_ref(),
        &entries.others,
    );
    // How long a mode can last: the lengths a mute offers (GEL-199).
    let durations: &[ModeDuration] = &ModeDuration::ALL;
    let mut ids = mode_ids(draft.asking, durations);
    ids.extend(
        items
            .iter()
            .filter(|(item, _)| !(entries.full && *item == MenuItem::AddAccount))
            .map(|(item, _)| item_id(*item)),
    );
    account_keys(ui, &ids, field_id);
    // The editor's picker and list of ends take Esc and presses first.
    let editor_escape = status_editor::takes_escape(ui.ctx(), STATUS_FIELD);
    let editor_busy = editor_escape || status_editor::busy(ui.ctx(), STATUS_FIELD);
    let out = Popover::new("user-status", anchor)
        .min_width(320.0)
        .also_inside(editor_busy.then(|| ui.ctx().content_rect()))
        .show(ui.ctx(), |ui| {
            // The card: padding 4, a column with 12px gaps.
            let width = 320.0 - 18.0;
            // The InlineStatus keeps its 6px gap even while empty.
            let status_h = if draft.saved.is_some() {
                6.0 + 20.0
            } else {
                6.0
            };
            let card_h = 4.0 + 44.8 + 12.0 + StatusEditor::height() + status_h + 4.0;
            // `.user-account`: 4px between the card and the menu.
            let modes_h = modes_height(ui, width, draft.asking, durations);
            let height = card_h + 4.0 + modes_h + menu_height(&items);
            let (card, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
            let left = card.left() + 4.0;
            let inner_w = width - 8.0;
            let top = card.top() + 4.0;
            // Who: avatar 36 and the name over the presence label.
            let avatar = Rect::from_min_size(pos2(left, top + 22.4 - 18.0), Vec2::splat(36.0));
            framed(ui, avatar, frame, c.bg, || {
                common::avatar(
                    ui, app.images, avatar, id, name, avatar_url, 14.0, 1.0, c.elevated,
                );
            });
            common::presence_dot(ui.painter(), &theme, avatar, presence);
            let x = avatar.right() + 10.0;
            let strong = line(ui, name, text::TITLE_SM, c.text, left + inner_w - x);
            strong.paint(ui.painter(), pos2(x, top));
            let presence_label = presence_line(presence, mode);
            let small = Block::single(ui, &presence_label, text::META, c.muted);
            // The label sits on the 16px/1.5 line of its inline parent.
            let strut = text::TextStyle::new(16.0, 400.0, 1.5);
            small.paint(
                ui.painter(),
                pos2(x, common::baseline_top(strut, top + 20.8, text::META)),
            );
            // The form: the status editor with "Speichern" right of its
            // text field.
            let mut y = top + 44.8 + 12.0;
            let button_label = if saving {
                shell::user_panel_saving()
            } else {
                gelabber_i18n::common::save()
            };
            let button_w = Block::single(ui, button_label, text::UI, c.text).width() + 26.0;
            let editor_h = StatusEditor::height();
            let mut editor_ui = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
                pos2(left, y),
                Vec2::new(inner_w, editor_h),
            )));
            let me = saved_user.as_ref().map_or_else(Uuid::nil, |u| u.id);
            let edited = StatusEditor::new(STATUS_FIELD, shell::user_panel_status())
                .reserve_right(button_w + 8.0)
                .show(&mut editor_ui, me, app.images, &mut draft.status);
            let mut save = edited.submitted;
            if edited.changed {
                draft.saved = None;
            }
            let button_rect = Rect::from_min_size(
                pos2(edited.row.right() - button_w, edited.row.top() + 2.5),
                Vec2::new(button_w, 32.0),
            );
            let mut button_ui = ui.new_child(egui::UiBuilder::new().max_rect(button_rect));
            save |= button_ui
                .add(
                    Button::new(gelabber_i18n::common::save())
                        .small()
                        .width(button_w)
                        .disabled(!changed && !saving)
                        .pending(saving.then_some(shell::user_panel_saving())),
                )
                .clicked();
            y += editor_h + 6.0;
            if let Some(ok) = draft.saved {
                let (msg, tone) = if ok {
                    (gelabber_i18n::common::saved(), StatusTone::Success)
                } else {
                    (gelabber_i18n::common::not_saved(), StatusTone::Error)
                };
                let mut status_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(pos2(left, y), Vec2::new(inner_w, 20.0))),
                );
                status_ui.add(InlineStatus::new(Some(msg), tone));
            }
            let menu_top = card.top() + card_h + 4.0;
            let chosen = mode_menu(
                ui,
                card.left(),
                menu_top,
                width,
                mode.mode,
                draft.asking,
                durations,
            );
            let picked = account_menu(
                ui,
                app.images,
                card.left(),
                menu_top + modes_h,
                width,
                &items,
                &entries,
            );
            (save, chosen, picked)
        });
    match out {
        None => {
            draft.open = false;
            // Esc hands the focus back to the avatar (Popover.tsx).
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                ui.memory_mut(|m| m.request_focus(profile_id()));
            }
        }
        Some((save, chosen, picked)) => {
            match chosen {
                Some(ModeChoice::Ask(asking)) => {
                    draft.asking = asking;
                    // The focus stays on the mode's row.
                }
                Some(ModeChoice::Set(mode, duration)) => {
                    draft.asking = None;
                    draft.open = false;
                    ui.memory_mut(|m| m.request_focus(profile_id()));
                    app.client.set_presence_mode(mode, duration);
                }
                None => {}
            }
            if save
                && changed
                && !saving
                && let Some(user) = &saved_user
            {
                draft.saving = true;
                draft.saved = None;
                let mut patch = ProfilePatch::default();
                draft.status.apply(user, chrono::Local::now(), &mut patch);
                app.client.update_profile(patch);
            }
            if let Some(item) = picked {
                draft.open = false;
                pick(ui, app, item, entries.update.as_ref());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{click_last, click_node, click_role, id_of};
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    use crate::app::testkit::{
        FakeApi, Reply, account_button, launcher, open_account, wait_for, wait_for_label,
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
        click_role(harness, Role::MenuItem, "Abmelden");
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
        click_role(&mut harness, Role::MenuItem, "Abmelden");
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
        click_role(&mut harness, Role::MenuItem, "Abmelden");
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

    /// GEL-111: the status card takes an emoji from the picker and sends
    /// the status as one unit; "Löschen nach" starts on "Heute", which ends
    /// it at midnight here.
    #[test]
    fn the_status_card_saves_text_emoji_and_end() {
        use crate::screens::auth::tests::type_into;
        let _config = TempConfig::new("status-card-emoji");
        let (api, patches) = status_api(serde_json::json!({"status_until": null}));
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        let clear = harness.get_by_role_and_label(Role::ComboBox, "Löschen nach");
        assert_eq!(clear.accesskit_node().value().as_deref(), Some("Heute"));
        type_into(&mut harness, "Statustext", "Im Zug");
        click_role(&mut harness, Role::Button, "Status-Emoji wählen");
        click_role(&mut harness, Role::Button, "grinsendes Gesicht");
        wait_for(&mut harness, "the chosen emoji", |h| {
            h.query_by_role_and_label(Role::Button, "Status-Emoji ändern")
                .is_some()
        });
        assert!(
            harness.query_by_label("Abmelden").is_some(),
            "the menu stays open"
        );
        click_role(&mut harness, Role::Button, "Speichern");
        wait_for(&mut harness, "the save", |_| !patches.lock().is_empty());
        let sent = patches.lock()[0].clone();
        assert_eq!(sent["status_text"], "Im Zug");
        assert_eq!(sent["status_emoji"], "😀");
        let until: chrono::DateTime<chrono::Utc> =
            serde_json::from_value(sent["status_until"].clone()).expect("an end");
        assert_eq!(until, next_midnight());
    }

    /// GEL-111: the saved status ends while the card is open: the field
    /// empties and there is nothing to save.
    #[test]
    fn a_status_that_ends_leaves_the_status_card_nothing_to_save() {
        let _config = TempConfig::new("status-card-ends");
        let mut user = crate::app::testkit::lena();
        user["status_text"] = "Im Zug".into();
        user["status_until"] = serde_json::json!(chrono::Utc::now() + chrono::Duration::hours(30));
        let id = user["id"].clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            crate::app::testkit::account(&user, method, path)
        });
        let text = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.get_by_label("Statustext").accesskit_node().value()
        };
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        assert_eq!(text(&harness).as_deref(), Some("Im Zug"));
        api.gateway
            .push(serde_json::json!({"op": "pf", "u": null, "p": {
                "user_id": id, "name": "Lena", "username": "lena", "avatar_url": null,
                "status_text": null, "status_emoji": null, "accent_color": null,
                "avatar_decoration": null
            }}));
        wait_for(&mut harness, "the ended status to go", |h| {
            text(h).as_deref().unwrap_or_default().is_empty()
        });
        let save = harness.get_by_role_and_label(Role::Button, "Speichern");
        assert!(save.accesskit_node().is_disabled());
    }

    /// `focusInside`: the status field is the card's first control, so it
    /// holds the focus from the frame the card opens, with no button first.
    #[test]
    fn the_status_card_opens_with_its_field_focused() {
        let _config = TempConfig::new("status-focus");
        let api = FakeApi::start(true, |_, _, _| None);
        let mut harness = launcher(&api, "/");
        click_node(&mut harness, "the avatar", |h| {
            account_button(h, "Lena").map(id_of)
        });
        let field = crate::widgets::field::field_id("user-status-text");
        let mut seen = Vec::new();
        for _ in 0..6 {
            harness.step();
            seen.push(harness.ctx.memory(|m| m.focused()));
        }
        assert!(harness.query_by_label("Speichern").is_some());
        // The click's own frame may still settle; after it, only the field.
        assert!(seen.iter().all(|f| *f == Some(field)), "{field:?} {seen:?}");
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
        let text =
            "Die Abmeldung auf dem Server konnte nicht bestätigt werden. Bitte versuche es erneut.";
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
                harness.query_by_label("Abmelden").is_none(),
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

    /// The other account with its @username under "Konto wechseln", then
    /// "Konto hinzufügen"; with two "Von allen Konten abmelden" too.
    #[test]
    fn the_menu_lists_the_other_accounts_and_add_account() {
        let _config = TempConfig::new("accounts-menu");
        let api = accounts_api();
        let mut harness = jonas_waiting(&api, "jonas");
        open_menu(&mut harness);
        assert_eq!(
            entries(&harness),
            [
                "Profil bearbeiten",
                "Tastenkürzel",
                "Jonas, @jonas",
                "Konto hinzufügen",
                "Instanz wechseln …",
                "Abmelden",
                "Von allen Konten abmelden"
            ]
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Label, "Konto wechseln")
                .is_some()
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
        click_role(&mut harness, Role::MenuItem, "Jonas, @jonas");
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
        click_role(&mut harness, Role::MenuItem, "Jonas, @jonas");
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
        assert!(harness.query_by_label("Lena, @lena").is_some());
    }

    /// A waiting account whose session the server ended: the sign-in page
    /// says so and it leaves the list; Lena is a click away.
    #[test]
    fn a_switch_to_an_ended_session_says_so() {
        let _config = TempConfig::new("accounts-gone");
        let api = accounts_api();
        let mut harness = jonas_waiting(&api, "gone");
        open_menu(&mut harness);
        click_role(&mut harness, Role::MenuItem, "Jonas, @jonas");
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
        click_role(&mut harness, Role::MenuItem, "Konto hinzufügen");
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
        click_role(&mut harness, Role::MenuItem, "Von allen Konten abmelden");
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

    /// The entries in the web's order (`AccountMenu`): "Profil bearbeiten",
    /// "Feedback geben" while the instance takes feedback, "Tastenkürzel"
    /// and "Hilfe" (GEL-206), "Betrieb" for operators, the other accounts
    /// and "Konto hinzufügen" (GEL-281), the app's own "Instanz wechseln …",
    /// then "Abmelden", with other accounts "Von allen Konten abmelden". No
    /// "Einstellungen": the gear is beside the avatar.
    #[test]
    fn the_menu_keeps_the_web_order() {
        use super::MenuItem::*;
        let order = |operator: bool, feedback, others: &[super::Account]| {
            super::menu_items(false, operator.then_some(0), feedback, true, None, others)
                .into_iter()
                .map(|(item, _)| item)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            order(false, false, &[]),
            [Profile, Shortcuts, Help, AddAccount, SwitchServer, SignOut]
        );
        assert_eq!(
            order(false, true, &[]),
            [
                Profile,
                Feedback,
                Shortcuts,
                Help,
                AddAccount,
                SwitchServer,
                SignOut
            ]
        );
        assert_eq!(
            order(true, false, &[]),
            [
                Profile,
                Shortcuts,
                Help,
                Operator,
                AddAccount,
                SwitchServer,
                SignOut
            ]
        );
        assert_eq!(
            order(true, true, &[]),
            [
                Profile,
                Feedback,
                Shortcuts,
                Help,
                Operator,
                AddAccount,
                SwitchServer,
                SignOut
            ]
        );
        let jonas = jonas_account();
        assert_eq!(
            order(false, false, std::slice::from_ref(&jonas)),
            [
                Profile,
                Shortcuts,
                Help,
                Account(jonas.id),
                AddAccount,
                SwitchServer,
                SignOut,
                SignOutAll
            ]
        );
    }

    /// GEL-206: "Tastenkürzel" opens the sheet Strg+/ opens, and closing it
    /// gives the focus back to the avatar.
    #[test]
    fn the_shortcuts_open_from_the_menu() {
        let _config = TempConfig::new("menu-shortcuts");
        let api = operator_api(false);
        let mut harness = launcher(&api, "/");
        open_menu(&mut harness);
        click_role(&mut harness, Role::MenuItem, "Tastenkürzel");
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
    /// browser, in the interface language; a server without them (before
    /// v0.31) has no such entry.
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
            wait_for_label(&mut harness, "Tastenkürzel");
            if !help {
                assert!(!entries(&harness).contains(&"Hilfe".to_owned()));
                continue;
            }
            click_role(&mut harness, Role::MenuItem, "Hilfe");
            wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
            assert!(opened.opened()[0].ends_with("/de/hilfe"));
        }
    }

    /// "Betrieb" says how many reports and feedback entries are open
    /// (GEL-172), and nothing while none are.
    #[test]
    fn betrieb_counts_what_is_open() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let label = |open| {
            super::menu_items(false, Some(open), false, false, None, &[])
                .into_iter()
                .find(|(item, _)| *item == super::MenuItem::Operator)
                .map(|(_, label)| label)
        };
        assert_eq!(label(0).as_deref(), Some("Betrieb"));
        assert_eq!(label(3).as_deref(), Some("Betrieb (3 offen)"));
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(label(1).as_deref(), Some("Operations (1 open)"));
    }

    /// An operator sees what waits in Betrieb (GEL-172): the dot on the
    /// avatar and the entry, the count in both names; `oc` reads the
    /// counts again at once, and with none open the dot goes. The overview's other
    /// fields are not read.
    #[test]
    fn open_reports_and_feedback_show_for_operators() {
        use std::sync::Arc;

        use crate::app::testkit::HOME;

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
        wait_for_label(&mut harness, "Lena, Betrieb (3 offen)");
        open_menu(&mut harness);
        assert_eq!(
            entries(&harness),
            [
                "Profil bearbeiten",
                "Tastenkürzel",
                "Betrieb (3 offen)",
                "Konto hinzufügen",
                "Instanz wechseln …",
                "Abmelden"
            ]
        );

        wait_for(&mut harness, "the gateway", |_| {
            api.gateway.subscribed(HOME, None)
        });
        *open.lock() = (0, 0);
        api.gateway.push(serde_json::json!({"op": "oc"}));
        wait_for_label(&mut harness, "Betrieb");
        // Brought by `oc`: every read so far came after `started`, so the
        // minute's read could not have.
        assert!(started.elapsed() < super::super::operator::STALE);
        assert!(harness.query_by_label_contains("offen").is_none());
        let name = account_button(&harness, "Lena").and_then(|n| n.accesskit_node().label());
        assert_eq!(name.as_deref(), Some("Lena"));
    }

    /// Everyone else never asks for the operator's counts.
    #[test]
    fn others_never_read_the_operator_counts() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-operator-none");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        wait_for_label(&mut harness, "Abmelden");
        assert!(!api.saw("GET /operator"));
        let name = account_button(&harness, "Lena").and_then(|n| n.accesskit_node().label());
        assert_eq!(name.as_deref(), Some("Lena"));
    }

    /// `accountStep`: round the ends, ↑ on the first back to the field.
    #[test]
    fn the_arrows_step_round_the_menu() {
        use egui::Key;
        let step = super::account_step;
        assert_eq!(step(Key::ArrowDown, 0, 3), Some(Some(1)));
        assert_eq!(step(Key::ArrowDown, 2, 3), Some(Some(0)));
        assert_eq!(step(Key::ArrowUp, 2, 3), Some(Some(1)));
        assert_eq!(step(Key::ArrowUp, 0, 3), Some(None));
        assert_eq!(step(Key::Home, 2, 3), Some(Some(0)));
        assert_eq!(step(Key::End, 0, 3), Some(Some(2)));
        assert_eq!(step(Key::Enter, 0, 3), None);
    }

    /// Drawn: the status card on top, then the entries as menu items, with
    /// "Feedback geben" after the profile; no "Einstellungen" among them.
    #[test]
    fn feedback_follows_the_profile() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-feedback");
        let api = feedback_api(true, true);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for(&mut harness, "the status", |_| {
            api.saw("GET /feedback/status")
        });
        harness.run_steps(5);
        open_menu(&mut harness);
        wait_for_label(&mut harness, "Feedback geben");
        assert_eq!(
            entries(&harness),
            [
                "Profil bearbeiten",
                "Feedback geben",
                "Tastenkürzel",
                "Betrieb",
                "Konto hinzufügen",
                "Instanz wechseln …",
                "Abmelden"
            ]
        );
        assert!(harness.query_by_label("Speichern").is_some());
    }

    /// GEL-250: the modes stand under "Anwesenheit" as on the web, a label
    /// that is no entry (`the_arrows_move_through_the_menu` steps over it).
    #[test]
    fn the_modes_stand_under_their_heading() {
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-heading");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        wait_for_label(&mut harness, "Automatisch");
        let place = |role: Role, label: &str| {
            harness
                .get_by_role_and_label(role, label)
                .accesskit_node()
                .bounding_box()
                .expect("drawn")
        };
        let heading = place(Role::Label, "Anwesenheit");
        let auto = place(Role::MenuItemRadio, "Automatisch");
        assert!(heading.y1 <= auto.y0, "{heading:?} above {auto:?}");
        assert!(heading.x0 >= auto.x0 && heading.x1 <= auto.x1);
    }

    /// The keys (#570): ↓ from the status field to the first entry, the
    /// arrows round the ends, Home and End, ↑ back into the field; Enter
    /// takes the entry.
    #[test]
    fn the_arrows_move_through_the_menu() {
        use super::MenuItem::*;
        use crate::app::testkit::HOME;

        let _config = TempConfig::new("menu-keys");
        let api = operator_api(false);
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        open_menu(&mut harness);
        harness.run_steps(4);
        let field = crate::widgets::field::field_id("user-status-text");
        let focused = |h: &App<'_>| h.ctx.memory(|m| m.focused());
        assert_eq!(focused(&harness), Some(field));
        let auto = super::mode_id(gelabber_client::PresenceMode::Auto);
        let invisible = super::mode_id(gelabber_client::PresenceMode::Invisible);
        for (key, want) in [
            // The modes come first (#590).
            (egui::Key::ArrowDown, auto),
            (egui::Key::End, super::item_id(SignOut)),
            (egui::Key::ArrowDown, auto),
            (egui::Key::ArrowUp, field),
            (egui::Key::ArrowDown, auto),
            (
                egui::Key::ArrowDown,
                super::mode_id(gelabber_client::PresenceMode::Idle),
            ),
            (
                egui::Key::ArrowDown,
                super::mode_id(gelabber_client::PresenceMode::Dnd),
            ),
            (egui::Key::ArrowDown, invisible),
            (egui::Key::ArrowDown, super::item_id(Profile)),
            (egui::Key::ArrowDown, super::item_id(Shortcuts)),
        ] {
            harness.key_press(key);
            harness.run_steps(3);
            assert_eq!(focused(&harness), Some(want), "{key:?}");
        }
        harness.key_press(egui::Key::ArrowUp);
        harness.run_steps(3);
        assert_eq!(focused(&harness), Some(super::item_id(Profile)));
        harness.key_press(egui::Key::Enter);
        wait_for_path(&mut harness, "/settings/profile");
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
        harness.run_steps(3);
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
        click_role(&mut harness, Role::MenuItemRadio, "Nicht stören");
        harness.run_steps(3);
        // The lengths and words of a mute (GEL-199).
        assert_eq!(
            entries(&harness)[..7],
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
            harness.query_by_label("Abmelden").is_none(),
            "the menu closed"
        );
        let client = harness.state_mut().app().unwrap().client().clone();
        wait_for(&mut harness, "the mode shown", |_| {
            client.with_state(|s| s.presence_mode.mode == gelabber_client::PresenceMode::Dnd)
        });
        open_menu(&mut harness);
        harness.run_steps(3);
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
            super::subtitle(Presence::Dnd, dnd, Some("Zocke")),
            format!("Nicht stören bis {} · Zocke", super::mode_end(until))
        );
        let forever = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        assert_eq!(
            super::subtitle(Presence::Dnd, forever, None),
            "Nicht stören"
        );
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
        harness.run_steps(3);
        click_role(&mut harness, Role::MenuItemRadio, "Abwesend");
        harness.run_steps(3);
        click_role(&mut harness, Role::MenuItem, "Bis ich es wieder einschalte");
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

    /// The gear is Settings, in a call too (#570), and the call goes on.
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
        wait_for_path(&mut harness, "/settings/appearance");
        assert_eq!(call.state().status, gelabber_call::CallStatus::Connected);
    }

    /// "Betrieb" is in the menu for operators only, after the profile, and
    /// opens the servers page in the browser (see `operator::web_path`);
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
        assert_eq!(
            entries(&harness),
            [
                "Profil bearbeiten",
                "Tastenkürzel",
                "Betrieb",
                "Konto hinzufügen",
                "Instanz wechseln …",
                "Abmelden"
            ]
        );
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
        assert_eq!(description(&harness, "Profil bearbeiten"), None);
        click_role(&mut harness, Role::MenuItem, "Betrieb");
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(
            opened.opened(),
            [format!("{}/operator/servers", api.origin)]
        );
        harness.run_steps(3);
        assert!(harness.query_by_label("Abmelden").is_none());
        let route = harness.state_mut().app().unwrap().nav().route().clone();
        assert_eq!(route, crate::route::Route::Server(HOME.parse().unwrap()));
    }

    /// An update put off with "Später" stays in reach (GEL-270): a dot on
    /// the avatar that its name explains, and an entry above "Instanz
    /// wechseln …" that installs as the notice's button does, or opens
    /// the release page in the browser.
    #[test]
    fn a_waiting_update_has_its_entry_and_dot() {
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
        show_setup(&harness.ctx, Some(waiting(Offer::Restart, Phase::Offer)));
        wait_for(&mut harness, "the dot's name", |h| {
            named(h).as_deref() == Some("Lena, Update bereit")
        });
        open_menu(&mut harness);
        assert_eq!(
            entries(&harness),
            [
                "Profil bearbeiten",
                "Tastenkürzel",
                "Update installieren (0.99.0)",
                "Konto hinzufügen",
                "Instanz wechseln …",
                "Abmelden"
            ]
        );
        click_role(&mut harness, Role::MenuItem, "Update installieren (0.99.0)");
        harness.run_steps(3);
        assert_eq!(take_ask(&harness.ctx), Some(SetupAsk::Install));

        // From the release page: in the browser, and it says so.
        show_setup(&harness.ctx, Some(waiting(Offer::Download, Phase::Offer)));
        let opened = crate::platform::open_testing::Recording::start();
        open_menu(&mut harness);
        let entry = "Update herunterladen (0.99.0)";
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
            assert_eq!(
                entries(&harness),
                [
                    "Profil bearbeiten",
                    "Tastenkürzel",
                    "Konto hinzufügen",
                    "Instanz wechseln …",
                    "Abmelden"
                ]
            );
            harness.key_press(egui::Key::Escape);
            harness.run_steps(3);
        }
    }

    /// `/operator/{page}`: operators get the hand-off card, which opens the
    /// same page in the browser; anyone else meets "not found".
    #[test]
    fn betrieb_in_the_app_hands_off_to_the_browser() {
        let _config = TempConfig::new("route-operator");
        let api = operator_api(true);
        let mut harness = launcher(&api, "/operator/reports");
        let opened = crate::platform::open_testing::Recording::start();
        wait_for_label(&mut harness, "Im Browser öffnen");
        click_role(&mut harness, Role::Button, "Im Browser öffnen");
        wait_for(&mut harness, "the browser", |_| !opened.opened().is_empty());
        assert_eq!(
            opened.opened(),
            [format!("{}/operator/reports", api.origin)]
        );

        let api = operator_api(false);
        let mut harness = launcher(&api, "/operator");
        wait_for_label(&mut harness, "Zur Startseite");
        assert!(harness.query_by_label("Im Browser öffnen").is_none());
    }

    /// The area's old address (GEL-257), from an operator mail already
    /// sent, becomes the new one in place, keeping its query and fragment;
    /// anyone but an operator meets "not found" there, as before.
    #[test]
    fn an_old_operator_address_forwards() {
        let _config = TempConfig::new("route-operator-old");
        let api = operator_api(true);
        let mut harness = launcher(&api, "/betrieb/konten?q=lena#x");
        wait_for_label(&mut harness, "Im Browser öffnen");
        crate::app::testkit::wait_until(&mut harness, "the new address", |h| {
            h.state_mut()
                .app()
                .is_some_and(|app| app.nav().location().path == "/operator/accounts")
        });
        let app = harness.state_mut().app().unwrap();
        let location = app.nav().location();
        assert_eq!(location.href(), "/operator/accounts?q=lena");
        assert_eq!(location.fragment, "x");
        assert!(!app.nav().can_go_back());

        let api = operator_api(false);
        let mut harness = launcher(&api, "/betrieb/meldungen");
        wait_for_label(&mut harness, "Zur Startseite");
        assert!(harness.query_by_label("Im Browser öffnen").is_none());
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
