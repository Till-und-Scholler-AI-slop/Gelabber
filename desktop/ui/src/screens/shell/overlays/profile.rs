//! `MemberProfileDialog` and `UserProfileDialog` (components/*.tsx,
//! overview.css `.member-profile`): the profile card, a member's server
//! details with their roles and when the account was made, for managers
//! "Rollen bearbeiten" with the role picker of Server settings ›
//! Mitglieder (GEL-88), "Nachricht senden" or "Profil bearbeiten", and for
//! moderators the collapsed "Moderation" with kick and ban
//! (MemberActions.tsx, memberActions.css), both asked first.

use std::collections::HashSet;

use chrono::{Datelike, Timelike};
use egui::{Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::badges::BadgeFacts;
use gelabber_client::store::PersonCall;
use gelabber_client::{
    Member, NameStyle, OpState, Permission, PublicProfile, Role, RoleColor, ServerProfile,
    Timestamp, profile_op, status_line,
};
use gelabber_i18n::{intl, members};
use uuid::Uuid;

use super::confirm::Question;
use super::shared::{Picked, Shared};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::layout;
use crate::screens::server_settings::roles::{self, Roles};
use crate::screens::server_settings::transfer;
use crate::screens::settings::badges;
use crate::screens::settings::card::{CardPerson, lay_card};
use crate::screens::settings::profile::is_stored_avatar;
use crate::screens::shell::{common, member_messages};
use crate::screens::voice::entry::{self, Entry};
use crate::screens::voice::{hint, session, volume};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::{
    Button, ButtonSize, ButtonVariant, IconButton, Modal, Presence, eased, eased_fill, hairline_h,
    hairline_v,
};

pub struct MemberDialog {
    server: Uuid,
    member: Uuid,
    moderation: bool,
    /// The person picked "Nachricht senden"; the dialog waits for the DM.
    opening: bool,
    requested: bool,
    /// The role picker's writes, shown ahead of the server's answers as in
    /// Server settings › Mitglieder; the dialog's own, so the settings
    /// page's state is left alone.
    roles: Box<Roles>,
    /// The spoilers of the card's "About me" clicked open.
    revealed: HashSet<usize>,
    /// "Server übergeben" to the member (GEL-134), in place of the profile
    /// until it closes.
    transfer: Option<transfer::Dialog>,
}

impl MemberDialog {
    pub fn new(server: Uuid, member: Uuid) -> Self {
        Self {
            server,
            member,
            moderation: false,
            opening: false,
            requested: false,
            roles: Box::default(),
            revealed: HashSet::new(),
            transfer: None,
        }
    }

    pub fn server(&self) -> Uuid {
        self.server
    }
}

pub struct UserDialog {
    user: Uuid,
    requested: bool,
    /// As [`MemberDialog`]'s.
    revealed: HashSet<usize>,
}

impl UserDialog {
    pub fn new(user: Uuid) -> Self {
        Self {
            user,
            requested: false,
            revealed: HashSet::new(),
        }
    }
}

/// `withCard`: what the list knows (`known`), or the whole card from
/// `GET /api/users/{id}`, inside `server` the one read there, once it is
/// in. The account's values; [`in_server`] puts the server's over them.
/// `owner`: of the server the profile was opened from.
fn card_of(
    s: &gelabber_client::State,
    user: Uuid,
    server: Option<Uuid>,
    known: CardPerson,
    owner: bool,
    now: Timestamp,
) -> CardPerson {
    let me = s.me().filter(|m| m.id == user);
    let profile = s.profiles.get(&(user, server));
    let badges = BadgeFacts {
        created_at: me.map(|m| m.created_at).or(profile.map(|p| p.created_at)),
        operator: profile.is_some_and(|p| p.operator),
        owner,
        deactivated: profile.map_or(known.deactivated, |p| p.deactivated),
    }
    .badges(now);
    if let Some(me) = me {
        // Your own card comes from the session, which every save updates.
        return CardPerson {
            id: Some(user),
            name: me.name.clone(),
            username: Some(me.username.clone()),
            avatar_url: me.avatar_url.clone(),
            banner_url: me.banner_url.clone(),
            banner_color: me.banner_color.clone(),
            accent_color: me.accent_color.clone(),
            pronouns: me.pronouns.clone(),
            status: me.status_at(chrono::Utc::now()),
            bio: me.bio.clone(),
            avatar_decoration: me.avatar_decoration.clone(),
            style: me.card.clone(),
            deactivated: false,
            nickname: None,
            server_profile: false,
            name_style: NameStyle::personal(&s.my_style().unwrap_or_default()),
            badges,
            bot: false,
        };
    }
    // The viewer's nickname as the title (GEL-313).
    let nickname = s.nickname(user).map(str::to_owned);
    let Some(p) = profile else {
        return CardPerson {
            id: Some(user),
            nickname,
            badges,
            ..known
        };
    };
    CardPerson {
        id: Some(user),
        name: p.name.clone(),
        username: Some(p.username.clone()),
        avatar_url: p.avatar_url.clone(),
        banner_url: p.banner_url.clone(),
        banner_color: p.banner_color.clone(),
        accent_color: p.accent_color.clone(),
        pronouns: p.pronouns.clone(),
        status: status_line(p.status_emoji.as_deref(), p.status_text.as_deref()),
        bio: p.bio.clone(),
        avatar_decoration: p.avatar_decoration.clone(),
        style: p.card.clone(),
        deactivated: p.deactivated,
        nickname,
        server_profile: false,
        name_style: NameStyle::personal(&p.style),
        badges,
        bot: p.bot,
    }
}

/// `inServer` (GEL-94): what `member` set for their server over the
/// account's values. Their picture there is in the member list; the rest
/// comes with `profile`, as far as the viewer may see it.
fn in_server(person: &mut CardPerson, member: &Member, profile: Option<&ServerProfile>) {
    let avatar_url = member.server_avatar_url.clone();
    let mut set = member.nickname.is_some() || avatar_url.is_some();
    let mut over = |value: &mut Option<String>, own: Option<String>| {
        if own.is_some() {
            *value = own;
            set = true;
        }
    };
    over(&mut person.avatar_url, avatar_url);
    if let Some(profile) = profile {
        over(&mut person.banner_url, profile.banner_url.clone());
        over(&mut person.bio, profile.bio.clone());
        over(&mut person.pronouns, profile.pronouns.clone());
    }
    person.server_profile = set;
}

/// The card as a block in the dialog body; "Benutzernamen kopieren" sits
/// behind its username. `revealed`: the spoilers of its "About me" clicked
/// open.
fn card(
    ui: &mut Ui,
    app: &mut AppCtx,
    person: &CardPerson,
    presence: Presence,
    revealed: &mut HashSet<usize>,
) {
    let width = ui.available_width();
    let laid = lay_card(ui, width, person, Some(presence), revealed);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, laid.height), Sense::hover());
    let painted = laid.paint(ui, app.images, rect.min);
    if let Some(click) = painted.bio {
        click.apply(&ui.ctx().clone(), app, revealed);
    }
    if let Some(server) = painted.tag {
        super::open_listing(ui.ctx(), server);
    }
    enlarge_avatar(ui, painted.avatar, person);
    if let Some(line) = painted.deactivated {
        let read = ui.interact(line, ui.scope_id().with("card-deactivated"), Sense::hover());
        crate::widgets::announce(&read, egui::Role::Label, members::deactivated());
    }
    if let Some((line, username)) = painted.username.zip(person.username.as_deref()) {
        username_line(ui, app, line, username);
    }
    badges::row(ui, &person.badges, painted.badges);
}

/// "@lena" as painted in `line`, read out, and the copy button behind it.
fn username_line(ui: &mut Ui, app: &mut AppCtx, line: Rect, username: &str) {
    let read = ui.interact(line, ui.scope_id().with("card-username"), Sense::hover());
    crate::widgets::announce(&read, egui::Role::Label, &format!("@{username}"));
    let at = Rect::from_center_size(
        pos2(line.right() + 4.0 + COPY / 2.0, line.center().y),
        Vec2::splat(COPY),
    );
    let copy = IconButton::new(Icon::Copy, members::profile_copy_username())
        .size(COPY)
        .icon_size(14.0)
        .at(at);
    if ui.add(copy).clicked() {
        if crate::screens::chat::clipboard::copy(ui.ctx(), username) {
            app.toasts.notify(gelabber_i18n::common::copied());
        } else {
            app.toasts.error(gelabber_i18n::chat::row_copy_failed());
        }
    }
}

const COPY: f32 = 24.0;

/// An uploaded picture on the card opens large in the image viewer
/// (GEL-332), an animated one as its animation (GEL-330); initials and a
/// linked picture are not buttons.
fn enlarge_avatar(ui: &mut Ui, rect: Rect, person: &CardPerson) {
    let Some(url) = person
        .avatar_url
        .as_deref()
        .map(str::trim)
        .filter(|url| is_stored_avatar(url))
    else {
        return;
    };
    let open = ui.interact(rect, ui.scope_id().with("card-avatar"), Sense::click());
    crate::widgets::announce(
        &open,
        egui::Role::Button,
        members::profile_enlarge_picture(),
    );
    if open.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        let theme = Theme::of(ui.ctx());
        crate::widgets::focus_ring(ui.painter(), rect, rect.width() / 2.0, &theme);
    }
    if open.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ZoomIn);
    }
    if open.clicked() {
        super::open_avatar(ui.ctx(), url, &person.name);
    }
}

const PRIMARY: TextStyle = TextStyle::new(14.0, 650.0, 1.5);

/// `.lr-primary`: padding 12/18, radius 9, 650 14px, an optional 19px icon.
fn lr_primary(ui: &mut Ui, icon: Option<Icon>, label: &str, disabled: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, PRIMARY, c.accent_ink);
    let icon_w = if icon.is_some() { 19.0 + 10.0 } else { 0.0 };
    let size = Vec2::new(
        2.0 + 36.0 + icon_w + block.width(),
        2.0 + 24.0 + PRIMARY.line_px(),
    );
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !disabled, label));
    let rect = crate::widgets::snap(ui.ctx(), rect);
    let painter = ui.painter();
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(painter, rect, 9.0, &theme);
    }
    let rest = theme.accent_fill();
    let fill = eased_fill(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() && !disabled,
        rest,
        rest.map(|c| crate::theme::brightness(c, 1.08)),
    );
    let alpha = if disabled { 0.55 } else { 1.0 };
    fill.map(|c| c.gamma_multiply(alpha))
        .paint(painter, rect, corner(9.0), egui::Stroke::NONE);
    let content = icon_w + block.width();
    let mut x = rect.center().x - content / 2.0;
    let ink = c.accent_ink.gamma_multiply(alpha);
    if let Some(icon) = icon {
        icons::paint(painter, icon, pos2(x, rect.center().y - 9.5), 19.0, ink);
        x += icon_w;
    }
    block.paint_tinted(
        painter,
        pos2(x, rect.center().y - PRIMARY.line_px() / 2.0),
        Some(ink),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(if disabled {
            egui::CursorIcon::Wait
        } else {
            egui::CursorIcon::PointingHand
        });
    }
    response
}

/// The actions row: gap 12, as tall as its tallest button.
fn actions(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    super::row(ui, height, 12.0, add);
}

/// The profile card's friend button (`FriendButton`, #563): add, the
/// request sent, accept theirs, or already friends; none while the user
/// blocks the person (GEL-316). "Befreundet" opens a menu with the
/// nickname's entries and "Freund entfernen" (asked first), "Anfrage
/// gesendet" one with "Anfrage zurückziehen" (GEL-313). No "Freund
/// hinzufügen" where the server would refuse it (GEL-320). `name` is the
/// account's.
fn friend_button(
    ui: &mut Ui,
    app: &mut AppCtx,
    (user, server): (Uuid, Option<Uuid>),
    name: &str,
    height: f32,
) {
    use gelabber_client::{FriendAction, FriendTarget, OpState, Relation};
    use gelabber_i18n::friends as t;
    let (relation, sending, accepting, withdrawing, nickname) = app.client.with_state(|s| {
        // Offered until the profile is read.
        let card = s.profiles.get(&(user, server));
        let can_add = card.is_none_or(|p| p.can_friend);
        (
            s.friends
                .as_ref()
                .filter(|_| !s.blocks_user(user))
                .map(|f| f.relation(user))
                .filter(|relation| can_add || *relation != Relation::None),
            matches!(s.op("friend_send"), Some(OpState::Pending)),
            matches!(s.op(&FriendAction::Accept.op(user)), Some(OpState::Pending)),
            matches!(
                s.op(&FriendAction::Withdraw.op(user)),
                Some(OpState::Pending)
            ),
            s.nickname(user).is_some(),
        )
    });
    let Some(relation) = relation else {
        return;
    };
    let (label, enabled) = match relation {
        Relation::None => (t::card_add(), !sending),
        Relation::Outgoing => (t::card_pending(), !withdrawing),
        Relation::Incoming => (t::card_incoming(), !accepting),
        Relation::Friend => (t::card_friends(), true),
    };
    let button = ui.add(Button::new(label).height(height).disabled(!enabled));
    let open_id = button.id.with("menu");
    let open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
    if button.clicked() {
        match relation {
            Relation::None => app.client.send_friend_request(FriendTarget::User(user)),
            Relation::Incoming => app.client.friend_action(FriendAction::Accept, user),
            Relation::Outgoing | Relation::Friend => {
                ui.ctx().data_mut(|d| d.insert_temp(open_id, !open));
            }
        }
    }
    if !open || !matches!(relation, Relation::Outgoing | Relation::Friend) {
        return;
    }
    use super::super::person_menu::Act;
    let picks: Vec<Act> = match relation {
        Relation::Outgoing => vec![Act::Withdraw],
        _ => [
            Some(Act::SetNickname),
            nickname.then_some(Act::RemoveNickname),
            Some(Act::Unfriend),
        ]
        .into_iter()
        .flatten()
        .collect(),
    };
    let shown = crate::widgets::Popover::new(("profile-friend-menu", user), button.rect)
        .min_width(218.0)
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut picked = None;
            for act in &picks {
                if member_menu_item(ui, act.label(), false).clicked() {
                    picked = Some(*act);
                }
            }
            picked
        });
    if shown.is_none_or(|picked| picked.is_some()) {
        ui.ctx().data_mut(|d| d.insert_temp(open_id, false));
    }
    match shown.flatten() {
        Some(Act::Withdraw) => app.client.friend_action(FriendAction::Withdraw, user),
        Some(Act::Unfriend) => super::ask(ui.ctx(), Question::remove_friend(user, name)),
        Some(Act::SetNickname) => super::open_nickname(ui.ctx(), app, user, name),
        Some(Act::RemoveNickname) => app.client.remove_nickname(user),
        _ => {}
    }
}

/// `BlockButton` (blocks/BlockButton.tsx, #565): "Blockieren", asked
/// first, or "Blockierung aufheben" at once.
fn block_button(ui: &mut Ui, app: &mut AppCtx, user: uuid::Uuid, name: &str, height: f32) {
    use gelabber_i18n::blocks as t;
    let (known, blocked, busy) = app.client.with_state(|s| {
        let busy = |key: String| matches!(s.op(&key), Some(OpState::Pending));
        (
            s.blocks.is_some(),
            s.blocks_user(user),
            busy(format!("block:{user}")) || busy(format!("unblock:{user}")),
        )
    });
    if !known {
        return;
    }
    let label = if blocked {
        t::action_unblock()
    } else {
        t::action_block()
    };
    let button = Button::new(label).ghost().height(height).disabled(busy);
    if ui.add(button).clicked() {
        if blocked {
            app.client.unblock_user(user);
        } else {
            super::ask(ui.ctx(), Question::block(user, name));
        }
    }
}

/// "Melden" (GEL-131): the person goes to the operator, in the report
/// dialog that takes the profile's place.
fn report_button(ui: &mut Ui, (user, server): (Uuid, Option<Uuid>), name: &str, height: f32) {
    let button = Button::new(members::profile_report())
        .ghost()
        .height(height);
    if ui.add(button).clicked() {
        super::open_report(
            ui.ctx(),
            super::report::Target::Account {
                id: user,
                name: name.to_owned(),
                server,
            },
        );
    }
}

/// `.lr-primary` height: one 21px line, padding 12, a 1px border.
const PRIMARY_H: f32 = 2.0 + 24.0 + 21.0;

/// The ghost "Schließen", stretched to the row's height (flex
/// `align-items: stretch`).
fn close_button(ui: &mut Ui, height: f32) -> egui::Response {
    ui.add(
        Button::new(gelabber_i18n::common::close())
            .ghost()
            .height(height),
    )
}

const DT: TextStyle = TextStyle::new(13.0, 400.0, 1.5);

/// A date as the details say it (`dateStyle: "medium"`), in local time.
fn medium_date(at: &chrono::DateTime<chrono::Utc>) -> String {
    let local = at.with_timezone(&chrono::Local);
    intl::format_date(
        &intl::DateTime {
            year: local.year(),
            month: local.month(),
            day: local.day(),
            weekday: local.weekday().num_days_from_monday(),
            hour: local.hour(),
            minute: local.minute(),
        },
        intl::DateStyle::Medium,
    )
}

/// The "Rollen" row: dt left, the chips right-aligned and wrapping, 8
/// apart both ways (`.role-chips`). Each chip reads out its role's name.
fn role_chips(ui: &mut Ui, chips: &[(String, RoleColor)]) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let left = Block::single(ui, members::profile_roles(), DT, c.muted);
    let room = (width - left.width() - 20.0).max(0.0);
    let lines = roles::chip_lines(ui, chips, room);
    let h = roles::chip_lines_height(lines.len());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let id = ui.scope_id();
    for (i, line) in lines.iter().enumerate() {
        let total: f32 = line.iter().map(|(_, w)| w).sum::<f32>() + 8.0 * (line.len() - 1) as f32;
        let min = pos2(rect.right() - total, rect.top() + i as f32 * 32.0);
        roles::chip_line(ui, id, min, line);
    }
    // The dt sits on the first line's middle.
    let dt = pos2(rect.left(), rect.top() + 12.0 - left.height() / 2.0);
    left.paint(ui.painter(), dt);
    let read = ui.interact(
        Rect::from_min_size(dt, left.size()),
        ui.scope_id().with("role-chips-dt"),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Label, members::profile_roles());
}

/// One `dl` row: dt left, dd right, baselines aligned; both read out.
fn detail_row(ui: &mut Ui, dt: &str, dd: &str) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let left = Block::single(ui, dt, DT, c.muted);
    let right = Block::wrapped(ui, dd, text::BODY, c.text, width - left.width() - 20.0);
    let h = right.height().max(left.height());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let dd_at = pos2(rect.right() - right.width(), rect.top());
    right.paint(ui.painter(), dd_at);
    let top = common::baseline_top(text::BODY, rect.top(), DT);
    left.paint(ui.painter(), pos2(rect.left(), top));
    for (id, at, size, text) in [
        ("dt", pos2(rect.left(), top), left.size(), dt),
        ("dd", dd_at, right.size(), dd),
    ] {
        let read = ui.interact(
            Rect::from_min_size(at, size),
            ui.scope_id().with((id, dt)),
            Sense::hover(),
        );
        crate::widgets::announce(&read, egui::Role::Label, text);
    }
}

/// "In Sofa" or "Live in Sofa"; `named`: with the server's name, outside
/// the server.
pub(crate) fn place_text(place: &PersonCall, named: bool) -> String {
    let text = if place.live {
        members::profile_live_in(&place.channel_name)
    } else {
        members::profile_in_room(&place.channel_name)
    };
    if named {
        format!("{text} · {}", place.server_name)
    } else {
        text
    }
}

/// `.member-profile__place` (ProfilePlace.tsx): where the person is, as a
/// link to the channel, and after it with a gap of 16 "Zuschauen" (GEL-234)
/// or "Beitreten" (GEL-241). What was pressed.
fn place_row(
    ui: &mut Ui,
    app: &AppCtx,
    user: Uuid,
    place: &PersonCall,
    named: bool,
    first: bool,
) -> Option<Entry> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let label = place_text(place, named);
    let (server, channel) = (place.server, place.channel);
    let own = app
        .client
        .with_state(|s| s.me().is_some_and(|me| me.id == user));
    let offer = if place.live {
        hint::watch_offer(app, server, channel, user).map(|word| (Entry::Watch, word))
    } else {
        Some(entry::entry(app, server, channel, &[])).filter(|(way, _)| !own && *way == Entry::Join)
    };
    let button = offer.map(|(way, word)| {
        let button = Button::new(word).small();
        (way, button.natural_width(ui), button)
    });
    let room_for_link =
        ui.available_width() - 30.0 - button.as_ref().map_or(0.0, |(_, w, _)| w + 16.0);
    let block = common::line(ui, &label, text::BODY, c.accent_text, room_for_link);
    let height = if button.is_some() {
        32.0
    } else {
        text::BODY.line_px()
    };
    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let rect = Rect::from_min_size(
        pos2(row.left(), row.center().y - text::BODY.line_px() / 2.0),
        Vec2::new(20.0 + 10.0 + block.width(), text::BODY.line_px()),
    );
    let response = ui.interact(rect, ui.scope_id().with("profile-room"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &label));
    icons::paint(
        ui.painter(),
        if place.live {
            Icon::Live
        } else {
            Icon::Speaker
        },
        pos2(rect.left(), rect.center().y - 10.0),
        20.0,
        c.accent_text,
    );
    block.paint(ui.painter(), pos2(rect.left() + 30.0, rect.top()));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 3.0, &theme);
    }
    // The first focusable element takes the focus as it opens.
    if first {
        response.request_focus();
    }
    let mut pressed = response.clicked().then_some(Entry::Open);
    if let Some((way, w, button)) = button {
        let at = Rect::from_min_size(pos2(rect.right() + 16.0, row.top()), Vec2::new(w, 32.0));
        if ui.put(at, button).clicked() {
            pressed = Some(way);
        }
    }
    pressed
}

pub fn member_dialog(ui: &mut Ui, app: &mut AppCtx, d: &mut MemberDialog) -> bool {
    let ctx = ui.ctx().clone();
    let Some(detail) = app.client.with_state(|s| s.detail(d.server).cloned()) else {
        return false;
    };
    roles::poll(ui, app, &mut d.roles, &detail);
    if let Some(dialog) = &mut d.transfer {
        if dialog.show(&ctx, app, &detail) {
            return true;
        }
        d.transfer = None;
    }
    struct Data {
        server_name: String,
        role: Role,
        joined: String,
        /// The custom roles, ahead of the picker's writes.
        roles: Vec<(String, RoleColor)>,
        created: Option<String>,
        friends_since: Option<String>,
        shared: Option<Shared>,
        /// "Rollen bearbeiten": `manage_server`, and never for the owner.
        edit_roles: bool,
        person: CardPerson,
        presence: Presence,
        name: String,
        me: bool,
        place: Option<PersonCall>,
        /// Someone else in this device's call (web `room.channelId ===
        /// myRoom`): their volume under the place line.
        volume: bool,
        moderate: bool,
        /// The member's timeout runs (GEL-113): "Auszeit aufheben".
        timed_out: bool,
        /// The member has a nickname in the server (GEL-91): "Spitznamen
        /// zurücksetzen".
        nickname: bool,
        /// The owner may hand the server to the member (GEL-134).
        transfer: bool,
        busy: bool,
        dm: Option<Uuid>,
        /// "Nachricht senden": not where the server would refuse the DM
        /// (GEL-320).
        can_message: bool,
    }
    let now = app.client.http().server_now();
    let data = app.client.with_state(|s| {
        let m = detail.members.iter().find(|m| m.user_id == d.member)?;
        let me = s.me().map(|u| u.id);
        let own = me == Some(m.user_id);
        let occupant = if own {
            (s.voice_self.server == Some(d.server))
                .then_some(s.voice_self.channel)
                .flatten()
        } else {
            s.voice
                .get(&d.server)
                .and_then(|r| r.get(&m.user_id))
                .map(|o| o.channel_id)
        };
        let place = occupant
            .filter(|_| !s.blocks_user(m.user_id))
            .and_then(|ch| detail.channels.iter().find(|c| c.id == ch))
            .map(|c| PersonCall {
                server: d.server,
                server_name: detail.server.name.clone(),
                channel: c.id,
                channel_name: c.name().to_owned(),
                live: s.is_live(d.server, c.id, m.user_id),
            });
        // Your own account from the session, anyone else's from their
        // profile once it is in.
        let card = s.profiles.get(&(m.user_id, Some(d.server)));
        let profile = card.filter(|_| !own);
        let created = if own {
            s.me().map(|u| u.created_at)
        } else {
            profile.map(|p| p.created_at)
        };
        let mut person = card_of(
            s,
            m.user_id,
            Some(d.server),
            CardPerson {
                name: m.name.clone(),
                username: Some(m.username.clone()),
                avatar_url: m.avatar_url.clone(),
                accent_color: m.accent_color.clone(),
                status: status_line(m.status_emoji.as_deref(), m.status_text.as_deref()),
                avatar_decoration: m.avatar_decoration.clone(),
                deactivated: m.deactivated,
                bot: m.bot,
                ..CardPerson::default()
            },
            m.role == Role::Owner,
            now,
        );
        // Inside the server the card's title is the name shown there
        // (GEL-91), the account's beneath it.
        let shown = s.shown(Some(d.server), m.user_id, &person.name, None).name;
        person.nickname = (shown != person.name).then(|| shown.to_owned());
        in_server(&mut person, m, card.and_then(|p| p.server_profile.as_ref()));
        // Inside the server the member's roles colour it (GEL-82).
        person.name_style = NameStyle::member(m, &detail);
        Some(Data {
            server_name: detail.server.name.clone(),
            role: m.role,
            joined: medium_date(&m.joined_at),
            roles: roles::held(&d.roles, &detail, m),
            created: created.as_ref().map(medium_date),
            friends_since: friends_since(profile),
            shared: profile.map(|p| Shared::of(s, p)),
            edit_roles: m.role != Role::Owner && detail.server.can(Permission::ManageServer),
            person,
            presence: common::presence(s.presence_of(d.server, m.user_id)),
            name: m.name.clone(),
            me: own,
            volume: !own && occupant.is_some_and(|ch| session::in_own_call(app, d.server, ch)),
            place,
            // Only members ranked below oneself (GEL-317): never the
            // owner or oneself.
            moderate: detail.server.can(Permission::ModerateMembers)
                && me.is_some_and(|me| {
                    gelabber_client::rank::outranks_member(me, m.user_id, &detail)
                }),
            timed_out: crate::timeout::active(&ctx, m.timeout_until, now).is_some(),
            nickname: m.nickname.is_some(),
            transfer: detail.server.role == Role::Owner && transfer::can_receive(&detail, m),
            busy: ["kick", "ban", "timeout", "lift_timeout", "nickname_reset"]
                .iter()
                .any(|kind| {
                    matches!(
                        s.op(&format!("{kind}:{}", m.user_id)),
                        Some(OpState::Pending)
                    )
                }),
            dm: s.dm_with(m.user_id).map(|x| x.id),
            // Offered until the profile is read.
            can_message: !m.bot && card.is_none_or(|p| p.can_message),
        })
    });
    // Gone from the detail (kicked, left): the dialog closes.
    let Some(data) = data else {
        return false;
    };
    if !d.requested {
        d.requested = true;
        // One's own too: the session has neither what one shows here nor
        // whether an operator's badge shows.
        app.client.load_profile(d.member, Some(d.server));
    }
    if d.opening {
        if let Some(dm) = data.dm {
            app.nav.navigate(&format!("/d/{dm}"));
            return false;
        }
        if matches!(
            app.client.with_state(|s| s.op("dm").cloned()),
            Some(OpState::Failed(_))
        ) {
            d.opening = false;
        }
    }
    let title = if data.me {
        members::profile_own().to_owned()
    } else {
        members::profile_title(data.person.nickname.as_deref().unwrap_or(&data.name))
    };
    let mut done = false;
    let mut go: Option<String> = None;
    let mut taken = None;
    let mut ask: Option<Question> = None;
    let mut direct = None;
    let mut show_messages = false;
    let mut picked = None;
    let search_in = member_messages::channel(&ctx, app, &detail);
    let member = detail.members.iter().find(|m| m.user_id == d.member);
    let first = crate::widgets::field::mounted(&ctx, egui::Id::unique("gelabber-member-open"));
    let output = Modal::new("member-profile", &title).show(
        &ctx,
        |ui| {
            ui.spacing_mut().item_spacing.y = 22.0;
            card(ui, app, &data.person, data.presence, &mut d.revealed);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                detail_row(ui, members::profile_server(), &data.server_name);
                detail_row(
                    ui,
                    members::profile_membership(),
                    if data.role == Role::Owner {
                        members::profile_owner()
                    } else {
                        members::profile_member()
                    },
                );
                detail_row(ui, members::profile_since(), &data.joined);
                if !data.roles.is_empty() {
                    role_chips(ui, &data.roles);
                }
                if let Some(created) = &data.created {
                    detail_row(ui, members::profile_created(), created);
                }
                if let Some(since) = &data.friends_since {
                    detail_row(ui, members::profile_friends_since(), since);
                }
            });
            if data.edit_roles
                && let Some(member) = member
            {
                // Right-aligned under the details, the picker under it,
                // as on a member row.
                let label = members::profile_edit_roles();
                let button = Button::new(label).small().variant(ButtonVariant::Outline);
                let w = button.natural_width(ui);
                let (row, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
                let at = Rect::from_min_size(pos2(row.right() - w, row.top()), Vec2::new(w, 32.0));
                if ui.put(at, button).clicked() {
                    d.roles
                        .toggle_picker(roles::PickerAt::Profile, member.user_id);
                }
                if let roles::Picked::Manage = roles::picker_popover(
                    ui,
                    app,
                    &mut d.roles,
                    &detail,
                    (roles::PickerAt::Profile, member),
                    at,
                ) {
                    go = Some(format!("/s/{}/settings#server-settings-rollen", d.server));
                }
            }
            if let Some(place) = &data.place {
                taken = place_row(ui, app, d.member, place, false, first);
            }
            if data.volume {
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    volume::control(ui, app.call, d.member);
                });
            }
            picked = data
                .shared
                .as_ref()
                .and_then(|shared| shared.show(ui, app.images));
            actions(ui, PRIMARY_H, |ui| {
                let primary = if data.me {
                    Some(lr_primary(ui, None, members::profile_edit(), false))
                } else if d.opening {
                    Some(lr_primary(
                        ui,
                        Some(Icon::Chat),
                        members::profile_opening(),
                        true,
                    ))
                } else if data.can_message {
                    Some(lr_primary(
                        ui,
                        Some(Icon::Chat),
                        members::profile_message(),
                        false,
                    ))
                } else {
                    None
                };
                let height = primary.as_ref().map_or(PRIMARY_H, |p| p.rect.height());
                if let Some(primary) = &primary {
                    if first && data.place.is_none() {
                        primary.request_focus();
                    }
                    if primary.clicked() {
                        if data.me {
                            go = Some("/settings/profile".into());
                        } else if let Some(dm) = data.dm {
                            go = Some(format!("/d/{dm}"));
                        } else {
                            app.client.start_dm(d.member);
                            d.opening = true;
                        }
                    }
                }
                if search_in.is_some() {
                    let label = members::profile_messages(&data.name);
                    let button = Button::new(&label)
                        .height(height)
                        .max_width(ui.max_rect().width());
                    show_messages = ui.add(button).clicked();
                }
                if !data.me {
                    let of = (d.member, Some(d.server));
                    let bot = data.person.bot;
                    if !bot {
                        friend_button(ui, app, of, &data.name, height);
                    }
                    block_button(ui, app, d.member, &data.name, height);
                    if !bot {
                        report_button(ui, of, &data.name, height);
                    }
                }
                let close = close_button(ui, height);
                if first && data.place.is_none() && primary.is_none() {
                    close.request_focus();
                }
                if close.clicked() {
                    done = true;
                }
            });
            if data.moderate {
                let offers = Offers {
                    busy: data.busy,
                    timed_out: data.timed_out,
                    nickname: data.nickname,
                    transfer: data.transfer,
                    remove: !data.person.bot,
                };
                direct = moderation(ui, d, &data.name, offers, &mut ask);
            }
        },
        None,
    );
    if let Some(q) = ask {
        super::ask(&ctx, q);
    }
    match direct {
        Some(Direct::LiftTimeout) => app.client.lift_timeout(d.server, d.member),
        Some(Direct::ResetNickname) => app.client.reset_server_nickname(d.server, d.member),
        Some(Direct::Transfer) => d.transfer = Some(transfer::Dialog::to(d.member)),
        None => {}
    }
    if let Some((channel, member)) = search_in.zip(member)
        && show_messages
    {
        member_messages::open(&ctx, app, d.server, channel, member);
        return false;
    }
    if let Some(href) = go {
        app.nav.navigate(&href);
        return false;
    }
    if let Some((way, place)) = taken.zip(data.place.as_ref()) {
        entry::enter(&ctx, app, way, place.server, place.channel, &[d.member]);
        return false;
    }
    if let Some(picked) = picked {
        open_shared(&ctx, app, picked);
        return false;
    }
    !(output.close_requested || done)
}

/// What the moderation offers.
struct Offers {
    /// A moderation of the member is on its way: every button waits.
    busy: bool,
    /// Their timeout runs: "Auszeit aufheben".
    timed_out: bool,
    /// They have a nickname in the server (GEL-91): "Spitznamen
    /// zurücksetzen".
    nickname: bool,
    /// The server can go to them (GEL-134): "Besitz übertragen".
    transfer: bool,
    /// Kick and ban; a bot (GEL-292) is deleted in the server settings.
    remove: bool,
}

/// What the moderation leaves to [`member_dialog`]: done at once, or with
/// a dialog of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direct {
    LiftTimeout,
    ResetNickname,
    Transfer,
}

/// `.member-moderation`: a hairline, the caps summary with its chevron,
/// then the small buttons when open: "Auszeit …" (GEL-113), while one runs
/// "Auszeit aufheben", "Spitznamen zurücksetzen" for a nickname (GEL-91),
/// "Besitz übertragen" for the owner (GEL-134), kick and ban. The one
/// clicked that asks nothing here.
fn moderation(
    ui: &mut Ui,
    d: &mut MemberDialog,
    name: &str,
    offers: Offers,
    ask: &mut Option<Question>,
) -> Option<Direct> {
    let Offers {
        busy,
        timed_out,
        nickname,
        transfer,
        remove,
    } = offers;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0 + 12.0 + 32.0), Sense::hover());
    hairline_h(ui.painter(), &theme, rect.left()..=rect.right(), rect.top());
    let summary = Rect::from_min_max(pos2(rect.left(), rect.top() + 13.0), rect.max);
    let response = ui.interact(summary, ui.scope_id().with("moderation"), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, members::moderation_title())
    });
    let color = if response.hovered() { c.text } else { c.muted };
    let block = Block::single(
        ui,
        &members::moderation_title().to_uppercase(),
        text::CAPS,
        color,
    );
    block.paint(
        ui.painter(),
        pos2(summary.left(), summary.center().y - block.height() / 2.0),
    );
    let chevron = pos2(
        summary.left() + block.width() + 4.0,
        summary.center().y - 7.0,
    );
    if d.moderation {
        icons::paint_rotated(ui.painter(), Icon::Chevron, chevron, 14.0, color);
    } else {
        icons::paint(ui.painter(), Icon::Chevron, chevron, 14.0, color);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), summary, theme.radius.sm, &theme);
    }
    if response.clicked() {
        d.moderation = !d.moderation;
    }
    if !d.moderation {
        return None;
    }
    ui.add_space(8.0 - 22.0);
    super::row(ui, 32.0, 8.0, |ui| {
        let small = |label| Button::new(label).size(ButtonSize::Sm).disabled(busy);
        let give = ui.add(small(members::moderation_timeout()));
        let lift = timed_out.then(|| ui.add(small(members::moderation_timeout_lift())));
        let reset = nickname.then(|| ui.add(small(members::moderation_nickname_reset())));
        let hand_on = transfer.then(|| ui.add(small(members::moderation_transfer())));
        if remove {
            let kick = ui.add(
                Button::new(members::moderation_kick())
                    .variant(ButtonVariant::DangerOutline)
                    .size(ButtonSize::Sm)
                    .disabled(busy),
            );
            let ban = ui.add(
                Button::new(members::moderation_ban())
                    .danger()
                    .size(ButtonSize::Sm)
                    .disabled(busy),
            );
            if kick.clicked() {
                *ask = Some(Question::kick(d.server, d.member, name));
            }
            if ban.clicked() {
                *ask = Some(Question::ban(d.server, d.member, name));
            }
        }
        if give.clicked() {
            *ask = Some(Question::timeout(d.server, d.member, name));
        }
        if lift.is_some_and(|b| b.clicked()) {
            Some(Direct::LiftTimeout)
        } else if reset.is_some_and(|b| b.clicked()) {
            Some(Direct::ResetNickname)
        } else if hand_on.is_some_and(|b| b.clicked()) {
            Some(Direct::Transfer)
        } else {
            None
        }
    })
}

/// `.member-menu__item` of `MemberActionsMenu`: 36 high, padding 0 12,
/// hover fill, danger text for "Sperren".
pub fn member_menu_item(ui: &mut Ui, label: &str, danger: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let color = if danger { c.danger } else { c.text };
    // A label with a name in it widens the menu, up to the popover's 360.
    let block = common::line(ui, label, text::UI, color, 342.0 - 2.0 * 12.0);
    let width = ui
        .available_width()
        .max(200.0)
        .max(block.width() + 2.0 * 12.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        egui::Color32::TRANSPARENT,
        c.hover,
    );
    common::fill(ui.painter(), rect, theme.radius.sm, fill);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    common::paint_mid(ui.painter(), &block, rect.left() + 12.0, rect.center().y);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// What the body of `UserProfileDialog` shows of `user`: the card, the
/// presence, the voice place and whether it is the viewer's own.
struct UserBody {
    person: CardPerson,
    presence: Presence,
    place: Option<PersonCall>,
    created: Option<String>,
    friends_since: Option<String>,
    shared: Option<Shared>,
    own: bool,
    /// The profile did not load: the card has what is known.
    failed: bool,
}

impl UserBody {
    fn of(s: &gelabber_client::State, user: Uuid, now: Timestamp) -> Option<Self> {
        // A DM peer, also of a message request, a friend without a DM (the
        // friend list's avatar, GEL-285), or someone of a server they left
        // once their profile is in (GEL-313).
        let friend = || {
            s.friends
                .as_ref()?
                .friends
                .iter()
                .find(|f| f.user.id == user)
        };
        let dm = s
            .dm_with(user)
            .or_else(|| s.dm_requests.as_ref()?.iter().find(|d| d.peer.id == user));
        let (known, status) = match dm {
            Some(dm) => (
                CardPerson {
                    name: dm.peer.name.clone(),
                    avatar_url: dm.peer.avatar_url.clone(),
                    name_style: NameStyle::personal(&dm.peer.style),
                    ..CardPerson::default()
                },
                s.presence_of(dm.id, user),
            ),
            None => match friend() {
                Some(friend) => (
                    CardPerson {
                        name: friend.user.name.clone(),
                        avatar_url: friend.user.avatar_url.clone(),
                        name_style: NameStyle::personal(&friend.user.style),
                        ..CardPerson::default()
                    },
                    friend
                        .status
                        .unwrap_or(gelabber_client::PresenceStatus::Offline),
                ),
                None => (
                    CardPerson {
                        name: s.profiles.get(&(user, None))?.name.clone(),
                        ..CardPerson::default()
                    },
                    s.presence
                        .values()
                        .find_map(|people| people.get(&user).copied())
                        .unwrap_or(gelabber_client::PresenceStatus::Offline),
                ),
            },
        };
        let profile = s.profiles.get(&(user, None));
        Some(Self {
            person: card_of(s, user, None, known, false, now),
            created: profile.map(|p| medium_date(&p.created_at)),
            friends_since: friends_since(profile),
            shared: profile.map(|p| Shared::of(s, p)),
            presence: common::presence(status),
            place: s.person_call(user),
            own: s.me().is_some_and(|me| me.id == user),
            failed: profile.is_none()
                && matches!(s.op(&profile_op(user, None)), Some(OpState::Failed(_))),
        })
    }
}

fn friends_since(profile: Option<&PublicProfile>) -> Option<String> {
    profile?.friends_since.as_ref().map(medium_date)
}

fn open_shared(ctx: &egui::Context, app: &mut AppCtx, picked: Picked) {
    match picked {
        Picked::Server(server) => super::switcher::open_server(ctx, app, server),
        Picked::Friend(friend) => super::open_user(ctx, friend),
    }
}

/// What was pressed in the body.
#[derive(Default)]
struct Pressed {
    close: bool,
    taken: Option<Entry>,
    picked: Option<Picked>,
}

/// The card, "Erneut versuchen" once the profile failed, the dates, the
/// voice place, what both share and the actions; `close`: with the dialog's
/// "Schließen". `first`: the frame the dialog opened in. `revealed`: the
/// card's.
fn user_body(
    ui: &mut Ui,
    app: &mut AppCtx,
    user: Uuid,
    body: &UserBody,
    (first, close): (bool, bool),
    revealed: &mut HashSet<usize>,
) -> Pressed {
    let mut pressed = Pressed::default();
    ui.spacing_mut().item_spacing.y = 22.0;
    card(ui, app, &body.person, body.presence, revealed);
    if body.failed
        && ui
            .add(Button::new(gelabber_i18n::common::try_again()).small())
            .clicked()
    {
        app.client.load_profile(user, None);
    }
    if let Some(created) = &body.created {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            detail_row(ui, members::profile_created(), created);
            if let Some(since) = &body.friends_since {
                detail_row(ui, members::profile_friends_since(), since);
            }
        });
    }
    if let Some(place) = &body.place {
        pressed.taken = place_row(ui, app, user, place, true, first);
    }
    pressed.picked = body
        .shared
        .as_ref()
        .and_then(|shared| shared.show(ui, app.images));
    actions(ui, 36.0, |ui| {
        // My own card has nothing to do to myself.
        if !body.own {
            let bot = body.person.bot;
            if !bot {
                friend_button(ui, app, (user, None), &body.person.name, 36.0);
            }
            block_button(ui, app, user, &body.person.name, 36.0);
            if !bot {
                report_button(ui, (user, None), &body.person.name, 36.0);
            }
        }
        if close {
            let button = close_button(ui, 36.0);
            if first && body.place.is_none() {
                button.request_focus();
            }
            pressed.close = button.clicked();
        }
    });
    pressed
}

/// The DM peer's card (`UserProfileDialog`).
pub fn user_dialog(ui: &mut Ui, app: &mut AppCtx, d: &mut UserDialog) -> bool {
    let ctx = ui.ctx().clone();
    if !d.requested {
        d.requested = true;
        app.client.load_profile(d.user, None);
    }
    app.client.load_calls(Some(d.user));
    let now = app.client.http().server_now();
    let Some(body) = app.client.with_state(|s| UserBody::of(s, d.user, now)) else {
        // Kept open while the profile loads.
        return matches!(
            app.client
                .with_state(|s| s.op(&profile_op(d.user, None)).cloned()),
            Some(OpState::Pending)
        );
    };
    let title =
        members::profile_title(body.person.nickname.as_deref().unwrap_or(&body.person.name));
    let first = crate::widgets::field::mounted(&ctx, egui::Id::unique("gelabber-user-open"));
    let mut pressed = Pressed::default();
    let output = Modal::new("user-profile", &title).show(
        &ctx,
        |ui| pressed = user_body(ui, app, d.user, &body, (first, true), &mut d.revealed),
        None,
    );
    if let Some((way, place)) = pressed.taken.zip(body.place.as_ref()) {
        entry::enter(&ctx, app, way, place.server, place.channel, &[d.user]);
        return false;
    }
    if let Some(picked) = pressed.picked {
        open_shared(&ctx, app, picked);
        return false;
    }
    !(output.close_requested || pressed.close)
}

fn column_focus_id() -> egui::Id {
    egui::Id::unique("gelabber-profile-column-focus")
}

/// The DM's avatar with the column open: the focus goes into the column
/// instead of a dialog opening.
pub fn focus_column(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(column_focus_id(), true));
}

/// The peer's profile beside a DM, or over its end in a narrower window
/// (GEL-324): the member list's panel with the heading "Profil" and the
/// dialog's body without "Schließen". The profile is asked for each time
/// the column shows.
pub fn column(ui: &mut Ui, app: &mut AppCtx, rect: Rect, user: Uuid) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    crate::gradient::paint_sidebar(&painter, rect);
    hairline_v(&painter, &theme, rect.left(), rect.top()..=rect.bottom());
    // The heading row of the member list (`member-panel-heading`).
    let heading = gelabber_i18n::dms::profile_heading();
    let title = Block::single(
        ui,
        heading,
        TextStyle::new(15.0, 650.0, 1.5).tracking(-0.2 / 15.0),
        c.text,
    );
    let at = pos2(
        rect.left() + 1.0 + 16.0,
        rect.top() + 25.5 - title.height() / 2.0,
    );
    title.paint(&painter, at);
    let read = ui.interact(
        Rect::from_min_size(at, title.size()),
        egui::Id::unique(("gelabber-profile-column-heading", user)),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Heading, heading);
    hairline_h(
        &painter,
        &theme,
        rect.left() + 1.0..=rect.right(),
        rect.top() + layout::HEADER_HEIGHT - 1.0,
    );

    // Asked again once the column was away for a frame or shows another
    // person.
    let frame = ui.ctx().cumulative_frame_nr();
    let shown_id = egui::Id::unique("gelabber-profile-column-shown");
    let last = ui.ctx().data(|d| d.get_temp::<(Uuid, u64)>(shown_id));
    if last.is_none_or(|(u, f)| u != user || f + 1 < frame) {
        app.client.load_profile(user, None);
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(shown_id, (user, frame)));
    app.client.load_calls(Some(user));
    let now = app.client.http().server_now();
    let Some(body) = app.client.with_state(|s| UserBody::of(s, user, now)) else {
        return;
    };

    let list = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.top() + layout::HEADER_HEIGHT),
        rect.max,
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let take = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(column_focus_id()))
        .unwrap_or(false);
    crate::app::focus_anchor(&child, column_focus_id().with("anchor"), list.min, take);
    // The card's spoilers clicked open, kept while the column shows the person.
    let revealed_id = egui::Id::unique(("gelabber-profile-column-bio", user));
    let mut revealed: HashSet<usize> = ui
        .ctx()
        .data_mut(|d| d.get_temp(revealed_id))
        .unwrap_or_default();
    let pressed = egui::ScrollArea::vertical()
        .id_salt(("profile-column", user))
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    user_body(ui, app, user, &body, (false, false), &mut revealed)
                })
                .inner
        })
        .inner;
    ui.ctx().data_mut(|d| d.insert_temp(revealed_id, revealed));
    if let Some((way, place)) = pressed.taken.zip(body.place.as_ref()) {
        entry::enter(ui.ctx(), app, way, place.server, place.channel, &[user]);
    }
    if let Some(picked) = pressed.picked {
        open_shared(ui.ctx(), app, picked);
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    use crate::app::testkit::{
        FakeApi, HOME, LENA, Reply, launcher, wait_for, wait_until_idle, workspace,
    };
    use crate::platform::paths::testing::TempConfig;

    const JONAS: &str = "00000000-0000-4000-8000-000000000038";
    const MIA: &str = "00000000-0000-4000-8000-000000000039";

    type Log = std::sync::Arc<parking_lot::Mutex<Vec<(String, String)>>>;

    /// Wohnzimmer with Jonas, who holds Moderation, made his account on 4
    /// March 2025 and is no friend; Lena owns it, or with `member` is a
    /// member without rights. His roles' writes are logged: path, body.
    fn jonas_route(
        member: bool,
        log: Log,
    ) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
        use crate::app::testkit::{MODERATION, member_workspace};
        move |method, path, body| {
            let base = if member { member_workspace } else { workspace };
            match (method, path) {
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    let mut detail = base(method, path)?.body;
                    detail["members"].as_array_mut()?.push(json!({
                        "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": [MODERATION]
                    }));
                    Some(Reply::json(detail))
                }
                ("GET", p) if p == format!("/users/{JONAS}") => Some(Reply::json(json!({
                    "id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false,
                    "avatar_url": null,
                    "created_at": "2025-03-04T12:00:00Z", "bio": null, "pronouns": null,
                    "status_text": null, "accent_color": null, "banner_color": null,
                    "banner_url": null, "avatar_decoration": null,
                    "can_message": true, "can_friend": true, "operator": false,
                    "mutual_servers": {"items": [], "more": 0},
                    "mutual_friends": {"items": [], "more": 0}
                }))),
                ("PUT", p) if p == format!("/servers/{HOME}/members/{JONAS}/roles") => {
                    log.lock().push((path.into(), body.into()));
                    let sent: serde_json::Value = serde_json::from_str(body).ok()?;
                    Some(Reply::json(
                        json!({"user_id": JONAS, "role_ids": sent["role_ids"]}),
                    ))
                }
                ("GET", "/friends") => Some(Reply::json(
                    json!({"friends": [], "incoming": [], "outgoing": []}),
                )),
                ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
                _ => base(method, path),
            }
        }
    }

    /// The text of the dd beside the dt `dt`.
    fn dd_of(h: &egui_kittest::Harness<'_, crate::setup::Launcher>, dt: &str) -> Option<String> {
        let row = h.query_by_role_and_label(Role::Label, dt)?.rect();
        h.query_all_by_role(Role::Label)
            .find(|n| {
                let r = n.rect();
                r.min.x > row.max.x && (r.min.y - row.min.y).abs() < 4.0
            })
            .and_then(|n| n.accesskit_node().value())
    }

    fn date(text: &str) -> String {
        super::medium_date(&text.parse().unwrap())
    }

    /// Lena owns Wohnzimmer and opens Jonas: his roles as chips, when his
    /// account was made, and "Rollen bearbeiten", whose picker saves at
    /// once and shows the new chip. Her own profile, the owner's, has the
    /// account's date from the session and no "Rollen bearbeiten"
    /// (GEL-88).
    #[test]
    fn a_manager_edits_a_members_roles_from_the_profile() {
        use crate::app::testkit::{MODERATION, STAMMGAESTE, click_role, wait_for_label};
        let _config = TempConfig::new("member-profile-roles");
        let log = Log::default();
        let api = FakeApi::start(true, jonas_route(false, log.clone()));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "his account's date", |h| {
            dd_of(h, "Konto erstellt").is_some()
        });
        assert_eq!(
            dd_of(&harness, "Konto erstellt"),
            Some(date("2025-03-04T12:00:00Z"))
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Label, "Rollen")
                .is_some()
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Label, "Moderation")
                .is_some()
        );
        click_role(&mut harness, Role::Button, "Rollen bearbeiten");
        wait_for_label(&mut harness, "Rollen verwalten");
        click_role(&mut harness, Role::CheckBox, "Stammgäste");
        wait_for(&mut harness, "the roles saved", |_| !log.lock().is_empty());
        let sent: serde_json::Value = serde_json::from_str(&log.lock()[0].1).unwrap();
        assert_eq!(sent, json!({"role_ids": [MODERATION, STAMMGAESTE]}));
        wait_for(&mut harness, "the new chip", |h| {
            h.query_by_role_and_label(Role::Label, "Stammgäste")
                .is_some()
        });

        // Her own profile: the owner holds no roles, and nobody edits them.
        harness.key_press(egui::Key::Escape);
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the dialog closed", |h| {
            h.query_by_label("Rollen bearbeiten").is_none()
        });
        super::super::open_member(&ctx, HOME.parse().unwrap(), LENA.parse().unwrap());
        wait_for_label(&mut harness, "Dein Profil");
        // Nobody reports themselves (GEL-131).
        assert!(harness.query_by_label("Melden").is_none());
        assert_eq!(
            dd_of(&harness, "Konto erstellt"),
            Some(date("2026-01-01T00:00:00Z"))
        );
        assert!(harness.query_by_label("Rollen bearbeiten").is_none());
        assert!(
            harness
                .query_by_role_and_label(Role::Label, "Rollen")
                .is_none()
        );
    }

    /// GEL-134: the owner hands the server on from the member's profile:
    /// the dialog names them, and closed it gives way to the profile again.
    #[test]
    fn the_owner_starts_a_transfer_from_a_members_profile() {
        use crate::app::testkit::{click_role, wait_for_label};
        let _config = TempConfig::new("member-profile-transfer");
        let base = jonas_route(false, Log::default());
        let api = FakeApi::start(true, move |method, path, body| {
            let mut reply = base(method, path, body)?;
            if path == format!("/servers/{HOME}") {
                reply.body["role"] = json!("owner");
                reply.body["permissions"]
                    .as_array_mut()?
                    .push(json!("moderate_members"));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        // The moderation lies at the end of the card: all of it in the window.
        harness.set_size(egui::vec2(1280.0, 1400.0));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        click_role(&mut harness, Role::Button, "Moderation");
        click_role(&mut harness, Role::Button, "Besitz übertragen");
        wait_for_label(&mut harness, "Jonas @jonas");
        assert!(
            harness
                .get_by_role_and_label(Role::Button, "Übergeben")
                .accesskit_node()
                .is_disabled()
        );
        click_role(&mut harness, Role::Button, "Abbrechen");
        wait_for_label(&mut harness, "Besitz übertragen");
        assert!(!api.saw(&format!("POST /servers/{HOME}/transfer")));
    }

    thread_local! {
        static COPIED: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }

    /// GEL-269: the card shows the username and copies it without the "@".
    #[test]
    fn the_profile_shows_and_copies_the_username() {
        use crate::app::testkit::{click_role, wait_for_label};
        let _config = TempConfig::new("member-profile-username");
        let api = FakeApi::start(true, jonas_route(false, Log::default()));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "his account's date", |h| {
            dd_of(h, "Konto erstellt").is_some()
        });
        harness.get_by_role_and_label(Role::Label, "@jonas");
        crate::screens::chat::clipboard::set_copier(&ctx, |_, text| {
            COPIED.with(|c| text.clone_into(&mut c.borrow_mut()));
            true
        });
        click_role(&mut harness, Role::Button, "Benutzernamen kopieren");
        wait_for_label(&mut harness, "Kopiert");
        assert_eq!(COPIED.with(std::cell::RefCell::take), "jonas");
    }

    /// GEL-287: the card of a deactivated account says "Deaktiviert" in
    /// place of the presence; an active one's does not.
    #[test]
    fn a_deactivated_account_reads_so_on_its_card() {
        for deactivated in [true, false] {
            let _config = TempConfig::new("member-profile-deactivated");
            let base = jonas_route(false, Log::default());
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = base(method, path, body)?;
                if path == format!("/users/{JONAS}") {
                    reply.body["deactivated"] = deactivated.into();
                }
                Some(reply)
            });
            let mut harness = launcher(&api, &format!("/s/{HOME}"));
            let ctx = harness.ctx.clone();
            wait_until_idle(&mut harness);
            super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
            wait_for(&mut harness, "his account's date", |h| {
                dd_of(h, "Konto erstellt").is_some()
            });
            harness.run_steps(2);
            assert_eq!(
                harness
                    .query_by_role_and_label(Role::Label, "Deaktiviert")
                    .is_some(),
                deactivated
            );
        }
    }

    /// The names of the badges on the card, left to right.
    fn badges(h: &egui_kittest::Harness<'_, crate::setup::Launcher>) -> Vec<String> {
        let mut shown: Vec<_> = h
            .query_all_by_role(Role::Image)
            .filter_map(|n| Some((n.rect().min.x, n.accesskit_node().label()?)))
            .filter_map(|(x, label)| Some((x, label.split_once(": ")?.0.to_owned())))
            .collect();
        shown.sort_by(|a, b| a.0.total_cmp(&b.0));
        shown.into_iter().map(|(_, name)| name).collect()
    }

    /// GEL-106: the operator, the server's owner and the account's age, in
    /// this order; the owner only in the profile opened from the server.
    #[test]
    fn the_card_shows_the_badges_of_its_person() {
        for operator in [true, false] {
            let _config = TempConfig::new("member-profile-badges");
            let base = jonas_route(false, Log::default());
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = base(method, path, body)?;
                if path == format!("/users/{JONAS}") {
                    reply.body["created_at"] = "2020-03-04T12:00:00Z".into();
                    reply.body["operator"] = operator.into();
                }
                if path == format!("/servers/{HOME}") {
                    for member in reply.body["members"].as_array_mut()? {
                        let owner = member["user_id"] == JONAS;
                        member["role"] = if owner { "owner" } else { "member" }.into();
                    }
                }
                Some(reply)
            });
            let mut harness = launcher(&api, &format!("/s/{HOME}"));
            let ctx = harness.ctx.clone();
            wait_until_idle(&mut harness);
            super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
            let shown = |rest: &[&str]| -> Vec<String> {
                let operator = operator.then_some("Betreiber");
                let all = operator.into_iter().chain(rest.iter().copied());
                all.map(str::to_owned).collect()
            };
            wait_for(&mut harness, "the badges in the server", |h| {
                badges(h) == shown(&["Server-Inhaber", "5 Jahre dabei"])
            });
            super::super::open_user(&ctx, JONAS.parse().unwrap());
            wait_for(&mut harness, "the badges outside it", |h| {
                badges(h) == shown(&["5 Jahre dabei"])
            });
        }
    }

    /// GEL-94: in the server Jonas's card has what he set there and says
    /// so, the rest is his account's; opened outside it (a DM) it is the
    /// account's alone. Reported from the server, the report names it.
    #[test]
    fn the_card_shows_what_the_member_set_for_the_server() {
        use crate::app::testkit::{click_role, query, wait_for_label};
        const FILE: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        let _config = TempConfig::new("member-profile-server");
        let there = format!("/api/server-avatars/{HOME}/{JONAS}/{FILE}");
        let banner = format!("/api/server-banners/{HOME}/{JONAS}/{FILE}");
        let account = format!("/api/avatars/{JONAS}/{FILE}");
        let (avatar, own) = (there.clone(), account.clone());
        let tag = json!({"server_id": MIA, "text": "KINO", "emoji": null});
        let reports = Log::default();
        let sent = reports.clone();
        let base = jonas_route(false, Log::default());
        let api = FakeApi::start(true, move |method, path, body| {
            if method == "POST" && path == format!("/users/{JONAS}/reports") {
                sent.lock().push((path.into(), body.into()));
                return Some(Reply::status(
                    201,
                    json!({"id": MIA, "created_at": "2026-12-21T10:00:00Z"}),
                ));
            }
            let mut reply = base(method, path, body)?;
            if path == format!("/users/{JONAS}") {
                reply.body["avatar_url"] = own.clone().into();
                reply.body["bio"] = "Überall.".into();
                reply.body["pronouns"] = "er/ihm".into();
                reply.body["tag"] = tag.clone();
                if query() == format!("server={HOME}") {
                    reply.body["server_profile"] = json!({"nickname": null,
                        "avatar_url": avatar, "banner_url": banner, "bio": "Nur hier.",
                        "pronouns": null});
                }
            } else if path == format!("/servers/{HOME}") {
                let jonas = reply.body["members"].as_array_mut()?.last_mut()?;
                jonas["avatar_url"] = own.clone().into();
                jonas["server_avatar_url"] = avatar.clone().into();
                jonas["tag"] = tag.clone();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_user(&ctx, JONAS.parse().unwrap());
        wait_for_label(&mut harness, "Überall.");
        assert!(harness.query_by_label("Serverprofil").is_none());
        let loaded = |api: &FakeApi, url: &str| api.asked_starting(&format!("GET {url}"));
        wait_for(&mut harness, "the account's picture", |_| {
            loaded(&api, &account)
        });
        harness.key_press(egui::Key::Escape);
        wait_for(&mut harness, "the card closed", |h| {
            h.query_by_label("Überall.").is_none()
        });

        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for_label(&mut harness, "Nur hier.");
        wait_for_label(&mut harness, "Serverprofil");
        // The tag is the account's everywhere (GEL-98).
        wait_for_label(&mut harness, "Server-Tag KINO: Server ansehen");
        assert!(harness.query_by_label("Überall.").is_none());
        let banner = format!("/api/server-banners/{HOME}/{JONAS}/{FILE}");
        wait_for(&mut harness, "the server's pictures", |_| {
            loaded(&api, &there) && loaded(&api, &banner)
        });
        click_role(&mut harness, Role::Button, "Melden");
        wait_for_label(&mut harness, "Spam");
        click_role(&mut harness, Role::RadioButton, "Spam");
        crate::app::testkit::click_last(&mut harness, Role::Button, "Melden");
        wait_for(&mut harness, "the report", |_| !reports.lock().is_empty());
        let report: serde_json::Value = serde_json::from_str(&reports.lock()[0].1).unwrap();
        assert_eq!(report, json!({"reason": "spam", "server_id": HOME}));
    }

    /// GEL-332: an uploaded picture on the card opens large in the image
    /// viewer, and Esc closes only the viewer. Initials and a linked
    /// picture are no button.
    #[test]
    fn an_uploaded_picture_opens_large_and_others_do_not() {
        use crate::app::testkit::{click_role, wait_for_label};
        let uploaded = format!("/api/avatars/{JONAS}/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d");
        for (avatar, opens) in [
            (Some(uploaded.as_str()), true),
            (Some("https://cdn.example/jonas.png"), false),
            (None, false),
        ] {
            let _config = TempConfig::new("member-profile-avatar");
            let base = jonas_route(false, Log::default());
            let served = avatar.map(str::to_owned);
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = base(method, path, body)?;
                if path == format!("/users/{JONAS}") {
                    reply.body["avatar_url"] = served.clone().into();
                }
                Some(reply)
            });
            let mut harness = launcher(&api, &format!("/s/{HOME}"));
            let ctx = harness.ctx.clone();
            wait_until_idle(&mut harness);
            super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
            wait_for(&mut harness, "his account's date", |h| {
                dd_of(h, "Konto erstellt").is_some()
            });
            wait_until_idle(&mut harness);
            let button = harness.query_by_role_and_label(Role::Button, "Profilbild vergrößern");
            assert_eq!(button.is_some(), opens, "{avatar:?}");
            if !opens {
                continue;
            }
            click_role(&mut harness, Role::Button, "Profilbild vergrößern");
            wait_for_label(&mut harness, "Bild kopieren");
            harness.key_press(egui::Key::Escape);
            wait_for(&mut harness, "the viewer closed", |h| {
                h.query_by_label("Bild kopieren").is_none()
            });
            wait_until_idle(&mut harness);
            assert!(
                dd_of(&harness, "Konto erstellt").is_some(),
                "the profile stays open"
            );
        }
    }

    /// GEL-316: Lena blocks her friend Jonas from his profile. A toast says
    /// so, and while the block stands the profile offers "Blockierung
    /// aufheben" and no friendship. Lifting it brings back "Blockieren" and
    /// "Freund hinzufügen", not the friendship, which the block ended.
    #[test]
    fn blocking_from_the_profile_says_so_and_offers_no_friendship() {
        use crate::app::testkit::{click_last, click_role, wait_for_label};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let _config = TempConfig::new("member-profile-block");
        let blocked = Arc::new(AtomicBool::new(false));
        let friends = Arc::new(AtomicBool::new(true));
        let (b, f) = (blocked.clone(), friends.clone());
        let base = jonas_route(false, Log::default());
        let block = format!("/users/me/blocks/{JONAS}");
        let api = FakeApi::start(true, move |method, path, body| {
            let jonas =
                json!({"id": JONAS, "name": "Jonas", "username": "jonas", "avatar_url": null});
            match (method, path) {
                ("GET", "/friends") => {
                    let list = if f.load(Ordering::SeqCst) {
                        json!([{"user": jonas, "since": "2026-01-01T00:00:00Z"}])
                    } else {
                        json!([])
                    };
                    Some(Reply::json(
                        json!({"friends": list, "incoming": [], "outgoing": []}),
                    ))
                }
                ("GET", "/users/me/blocks") => Some(Reply::json(if b.load(Ordering::SeqCst) {
                    json!([{"id": JONAS, "name": "Jonas", "avatar_url": null,
                            "created_at": "2026-12-21T10:00:00Z"}])
                } else {
                    json!([])
                })),
                ("PUT", p) if p == block => {
                    b.store(true, Ordering::SeqCst);
                    f.store(false, Ordering::SeqCst);
                    Some(Reply::status(204, serde_json::Value::Null))
                }
                ("DELETE", p) if p == block => {
                    b.store(false, Ordering::SeqCst);
                    Some(Reply::status(204, serde_json::Value::Null))
                }
                _ => base(method, path, body),
            }
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        let button = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
            h.query_by_role_and_label(Role::Button, label).is_some()
        };
        wait_for(&mut harness, "his profile", |h| {
            button(h, "Befreundet") && button(h, "Blockieren")
        });

        click_role(&mut harness, Role::Button, "Blockieren");
        wait_for_label(&mut harness, "Jonas blockieren?");
        click_last(&mut harness, Role::Button, "Blockieren");
        wait_for_label(&mut harness, "Jonas blockiert.");
        wait_for(&mut harness, "the block", |h| {
            button(h, "Blockierung aufheben")
        });
        wait_until_idle(&mut harness);
        assert!(blocked.load(Ordering::SeqCst));
        for friendship in ["Befreundet", "Freund hinzufügen"] {
            assert!(!button(&harness, friendship), "{friendship}");
        }

        click_role(&mut harness, Role::Button, "Blockierung aufheben");
        wait_for(&mut harness, "the block lifted", |h| {
            button(h, "Blockieren") && button(h, "Freund hinzufügen")
        });
        assert!(!button(&harness, "Befreundet"));
    }

    /// GEL-320: Jonas's profile offers "Nachricht senden" and "Freund
    /// hinzufügen" unless the server says it would refuse them.
    #[test]
    fn the_profile_offers_only_what_the_server_allows() {
        for (can_message, can_friend) in [(true, true), (false, true), (true, false)] {
            let _config = TempConfig::new("member-profile-can");
            let base = jonas_route(false, Log::default());
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = base(method, path, body)?;
                if path == format!("/users/{JONAS}") {
                    reply.body["can_message"] = can_message.into();
                    reply.body["can_friend"] = can_friend.into();
                }
                Some(reply)
            });
            let mut harness = launcher(&api, &format!("/s/{HOME}"));
            let ctx = harness.ctx.clone();
            wait_until_idle(&mut harness);
            super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
            let button = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str| {
                h.query_by_role_and_label(Role::Button, label).is_some()
            };
            wait_for(&mut harness, "his profile", |h| {
                dd_of(h, "Konto erstellt").is_some() && button(h, "Blockieren")
            });
            wait_until_idle(&mut harness);
            let case = format!("{can_message:?} {can_friend:?}");
            assert_eq!(button(&harness, "Nachricht senden"), can_message, "{case}");
            assert_eq!(button(&harness, "Freund hinzufügen"), can_friend, "{case}");
        }
    }

    /// GEL-102: since when they are friends, and the servers and friends
    /// both have; nothing of it without any.
    #[test]
    fn a_members_profile_shows_what_both_share() {
        for shares in [true, false] {
            let _config = TempConfig::new("member-profile-shared");
            let base = jonas_route(false, Log::default());
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = base(method, path, body)?;
                if shares && path == format!("/users/{JONAS}") {
                    reply.body["friends_since"] = "2026-11-05T12:00:00Z".into();
                    reply.body["mutual_servers"] = json!({"items": [{"id": HOME, "name": "Unsere WG", "icon_url": null}], "more": 0});
                    reply.body["mutual_friends"] = json!({"items": [
                        {"id": MIA, "name": "Mia", "username": "mia", "avatar_url": null,
                         "name_font": null, "name_color": null}
                    ], "more": 3});
                }
                Some(reply)
            });
            let mut harness = launcher(&api, &format!("/s/{HOME}"));
            let ctx = harness.ctx.clone();
            wait_until_idle(&mut harness);
            super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
            wait_for(&mut harness, "his account's date", |h| {
                dd_of(h, "Konto erstellt").is_some()
            });
            wait_until_idle(&mut harness);
            assert_eq!(
                dd_of(&harness, "Befreundet seit"),
                shares.then(|| date("2026-11-05T12:00:00Z"))
            );
            for (role, label) in [
                (Role::Heading, "Gemeinsame Server"),
                (Role::Link, "Unsere WG"),
                (Role::Heading, "Gemeinsame Freunde"),
                (Role::Button, "Mia"),
                (Role::Label, "und 3 weitere"),
            ] {
                let shown = harness.query_by_role_and_label(role, label).is_some();
                assert_eq!(shown, shares, "{label}");
            }
        }
    }

    /// GEL-87: Jonas's "About me" holds a spoiler and a link. The spoiler
    /// shows on a click, and the link asks before it leaves Gelabber, as
    /// one in a message does.
    #[test]
    fn the_links_and_spoilers_of_about_me_work_in_the_profile() {
        use crate::app::testkit::{click_role, wait_for_label};
        let _config = TempConfig::new("member-profile-bio");
        let base = jonas_route(false, Log::default());
        let api = FakeApi::start(true, move |method, path, body| {
            let mut reply = base(method, path, body)?;
            if path == format!("/users/{JONAS}") {
                reply.body["bio"] = "Koche ||Spinat||. Mehr: [Blog](https://jonas.example)".into();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "his bio", |h| {
            h.query_by_role_and_label(Role::Link, "Blog").is_some()
        });
        assert!(harness.query_by_label_contains("Spinat").is_none());
        click_role(&mut harness, Role::Button, "Spoiler anzeigen");
        wait_for(&mut harness, "the spoiler shown", |h| {
            h.query_by_label_contains("Koche Spinat.").is_some()
        });
        click_role(&mut harness, Role::Link, "Blog");
        wait_for_label(&mut harness, "Gelabber verlassen?");
    }

    /// A member without "Server verwalten" sees Jonas's roles but cannot
    /// edit them (GEL-88).
    #[test]
    fn without_manage_server_the_roles_are_only_shown() {
        let _config = TempConfig::new("member-profile-roles-shown");
        let api = FakeApi::start(true, jonas_route(true, Log::default()));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "his roles", |h| {
            h.query_by_role_and_label(Role::Label, "Moderation")
                .is_some()
                && dd_of(h, "Konto erstellt").is_some()
        });
        wait_until_idle(&mut harness);
        assert!(harness.query_by_label("Rollen bearbeiten").is_none());
    }

    /// Lena opens Jonas, who is no friend and not blocked: in German the
    /// five actions are wider than the dialog. They wrap onto a second
    /// row 12 below (`.member-profile__actions`), keep their height, and
    /// none reaches past the body's 24px padding (GEL-39).
    #[test]
    fn the_actions_wrap_inside_the_dialog() {
        let _config = TempConfig::new("member-profile-wrap");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": env!("CARGO_PKG_VERSION")
            }))),
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut detail = workspace(method, path)?.body;
                detail["members"].as_array_mut()?.push(json!({
                    "user_id": JONAS, "name": "Jonas", "username": "jonas", "deactivated": false, "bot": false,
                    "avatar_url": null,
                    "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": []
                }));
                Some(Reply::json(detail))
            }
            ("GET", "/friends") => Some(Reply::json(
                json!({"friends": [], "incoming": [], "outgoing": []}),
            )),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([]))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        let ctx = harness.ctx.clone();
        fn shown(h: &egui_kittest::Harness<'_, crate::setup::Launcher>, label: &str) -> bool {
            h.query_all_by_label(label).next().is_some()
        }
        // Opened once the server's members are in: the dialog closes
        // without them, and no member is on screen to open before then.
        wait_until_idle(&mut harness);
        super::super::open_member(&ctx, HOME.parse().unwrap(), JONAS.parse().unwrap());
        wait_for(&mut harness, "the dialog", |h| {
            shown(h, "Freund hinzufügen") && shown(h, "Blockieren")
        });
        wait_until_idle(&mut harness);
        let button = |label: &str| {
            harness
                .query_all_by_label(label)
                .filter(|n| n.accesskit_node().role() == Role::Button)
                .map(|n| n.rect())
                .collect::<Vec<_>>()
        };
        // The header's ✕ is the square "Schließen", 12 in from the card.
        let closes = button("Schließen");
        let x = closes
            .iter()
            .find(|r| (r.width() - r.height()).abs() < 0.5)
            .expect("the header's close");
        let content_right = x.max.x + 12.0 - 1.0 - 24.0;
        let footer = closes
            .iter()
            .find(|r| (r.width() - r.height()).abs() >= 0.5)
            .expect("the footer's close");
        let actions = [
            button("Nachricht senden")[0],
            button("Freund hinzufügen")[0],
            button("Blockieren")[0],
            button("Melden")[0],
            *footer,
        ];
        let first = actions[0];
        for a in &actions {
            assert!(
                f64::from(a.max.x) <= f64::from(content_right) + 0.5,
                "{a:?} past {content_right}"
            );
            assert!((a.height() - first.height()).abs() < 0.5, "{a:?}");
        }
        let last = actions[3];
        assert!(
            last.min.y > first.max.y,
            "the last action wraps: {actions:?}"
        );
        let row_above = actions
            .iter()
            .filter(|a| a.min.y < last.min.y)
            .map(|a| a.max.y)
            .fold(f64::MIN, |m, y| m.max(f64::from(y)));
        assert!(
            (f64::from(last.min.y) - row_above - 12.0).abs() < 0.5,
            "a 12px row gap: {actions:?}"
        );
    }
}
