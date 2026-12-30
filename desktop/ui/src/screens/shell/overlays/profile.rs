//! Someone's whole profile beside the page, and what it and the card at the
//! click ([`super::person_card`]) know of them.

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{Datelike, Timelike};
use egui::{Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::badges::BadgeFacts;
use gelabber_client::store::PersonCall;
use gelabber_client::{
    Member, NameStyle, OpState, PublicProfile, Role, RoleColor, ServerDetail, ServerProfile,
    Timestamp, profile_op, status_line,
};
use gelabber_i18n::{intl, members};
use parking_lot::Mutex;
use uuid::Uuid;

use super::person_card::{self, Who};
use super::shared::{Picked, Shared};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::layout;
use crate::screens::server_settings::roles::{self, Roles};
use crate::screens::settings::badges;
use crate::screens::settings::card::{CardPerson, lay_card};
use crate::screens::settings::profile::is_stored_avatar;
use crate::screens::shell::common;
use crate::screens::voice::summary::name_list_dative;
use crate::screens::voice::{session, volume};
use crate::text::{self, Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::{Button, IconButton, Presence, edge_v, hairline_h};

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

/// What the card and the whole profile say of someone.
pub struct Facts {
    pub person: CardPerson,
    pub presence: Presence,
    pub place: Option<PersonCall>,
    /// Who sits there with them.
    pub company: Vec<String>,
    pub own: bool,
    /// Offered until the profile is read, and then not where the server
    /// would refuse it (GEL-320).
    pub can_message: bool,
    pub can_friend: bool,
    created: Option<String>,
    friends_since: Option<String>,
    joined: Option<String>,
    /// The custom roles, ahead of the picker's writes.
    roles: Vec<(String, RoleColor)>,
    shared: Option<Shared>,
    /// Someone else in this device's call: their volume.
    volume: bool,
    /// The profile did not load: what is known stands there.
    failed: bool,
}

impl Facts {
    /// `None` while nothing is known of them.
    pub(super) fn of(app: &AppCtx, who: Who, roles: &Roles) -> Option<Self> {
        let now = app.client.http().server_now();
        let mut facts = app.client.with_state(|s| {
            let detail = who.server.and_then(|server| s.detail(server));
            let member = detail.and_then(|d| {
                let member = d.members.iter().find(|m| m.user_id == who.user)?;
                Some((d, member))
            });
            match member {
                Some((detail, member)) => Some(Self::member(s, detail, member, roles, now)),
                None => Self::account(s, who.user, now),
            }
        })?;
        facts.volume = !facts.own
            && facts
                .place
                .as_ref()
                .is_some_and(|p| session::in_own_call(app, p.server, p.channel));
        Some(facts)
    }

    /// The name of the server they sit in when it is not the one of `who`.
    pub fn elsewhere(&self, who: Who) -> Option<&str> {
        let place = self.place.as_ref()?;
        (Some(place.server) != who.server).then_some(&place.server_name)
    }

    /// "mit Mira und Tom".
    pub fn company_text(&self) -> Option<String> {
        (!self.company.is_empty()).then(|| members::profile_with(&name_list_dative(&self.company)))
    }

    fn member(
        s: &gelabber_client::State,
        detail: &ServerDetail,
        m: &Member,
        roles: &Roles,
        now: Timestamp,
    ) -> Self {
        let server = detail.server.id;
        let own = s.me().is_some_and(|me| me.id == m.user_id);
        let seat = if own {
            (s.voice_self.server == Some(server))
                .then_some(s.voice_self.channel)
                .flatten()
        } else {
            let seat = s.voice.get(&server).and_then(|r| r.get(&m.user_id));
            seat.map(|o| o.channel_id)
        };
        let place = seat
            .filter(|_| !s.blocks_user(m.user_id))
            .and_then(|ch| detail.channels.iter().find(|c| c.id == ch))
            .map(|c| PersonCall {
                server,
                server_name: detail.server.name.clone(),
                channel: c.id,
                channel_name: c.name().to_owned(),
                live: s.is_live(server, c.id, m.user_id),
            })
            .or_else(|| s.person_call(m.user_id).filter(|_| !own));
        // Your own account from the session, anyone else's from their
        // profile once it is in.
        let card = s.profiles.get(&(m.user_id, Some(server)));
        let profile = card.filter(|_| !own);
        let created = if own {
            s.me().map(|u| u.created_at)
        } else {
            profile.map(|p| p.created_at)
        };
        let mut person = card_of(
            s,
            m.user_id,
            Some(server),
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
        let shown = s.shown(Some(server), m.user_id, &person.name, None).name;
        person.nickname = (shown != person.name).then(|| shown.to_owned());
        in_server(&mut person, m, card.and_then(|p| p.server_profile.as_ref()));
        // Inside the server the member's roles colour it (GEL-82).
        person.name_style = NameStyle::member(m, detail);
        Self {
            company: place
                .as_ref()
                .map_or(Vec::new(), |p| company(s, p, m.user_id)),
            person,
            presence: common::presence(s.presence_of(server, m.user_id)),
            place,
            own,
            can_message: !m.bot && card.is_none_or(|p| p.can_message),
            can_friend: card.is_none_or(|p| p.can_friend),
            created: created.as_ref().map(medium_date),
            friends_since: friends_since(profile),
            joined: Some(medium_date(&m.joined_at)),
            roles: roles::held(roles, detail, m),
            shared: profile.map(|p| Shared::of(s, p)),
            volume: false,
            failed: false,
        }
    }

    fn account(s: &gelabber_client::State, user: Uuid, now: Timestamp) -> Option<Self> {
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
        let place = s.person_call(user);
        Some(Self {
            company: place.as_ref().map_or(Vec::new(), |p| company(s, p, user)),
            person: card_of(s, user, None, known, false, now),
            presence: common::presence(status),
            place,
            own: s.me().is_some_and(|me| me.id == user),
            can_message: profile.is_none_or(|p| p.can_message),
            can_friend: profile.is_none_or(|p| p.can_friend),
            created: profile.map(|p| medium_date(&p.created_at)),
            friends_since: friends_since(profile),
            joined: None,
            roles: Vec::new(),
            shared: profile.map(|p| Shared::of(s, p)),
            volume: false,
            failed: profile.is_none()
                && matches!(s.op(&profile_op(user, None)), Some(OpState::Failed(_))),
        })
    }
}

/// The names of those who sit in `place` besides `user`.
fn company(s: &gelabber_client::State, place: &PersonCall, user: Uuid) -> Vec<String> {
    let (Some(seats), Some(detail)) = (s.voice.get(&place.server), s.detail(place.server)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = seats
        .iter()
        .filter(|(id, seat)| **id != user && seat.channel_id == place.channel)
        .filter_map(|(id, _)| {
            let member = detail.members.iter().find(|m| m.user_id == *id)?;
            let shown = s.shown(Some(place.server), *id, &member.name, None).name;
            Some(shown.to_owned())
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Whether the profile of `who`, of whom nothing is known, still loads.
pub fn loading(app: &AppCtx, who: Who) -> bool {
    let op = profile_op(who.user, who.server);
    let state = app.client.with_state(|s| s.op(&op).cloned());
    matches!(state, Some(OpState::Pending))
}

fn friends_since(profile: Option<&PublicProfile>) -> Option<String> {
    profile?.friends_since.as_ref().map(medium_date)
}

fn column_focus_id() -> egui::Id {
    egui::Id::unique("gelabber-profile-column-focus")
}

/// The DM's avatar with the column open: the focus goes into the column
/// instead of a dialog opening.
pub fn focus_column(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(column_focus_id(), true));
}

/// What the open whole profile keeps.
#[derive(Default)]
struct Whole {
    bar: person_card::Bar,
    /// The spoilers of "Über mich" clicked open.
    revealed: HashSet<usize>,
}

/// The whole profile beside the page, or in its place in a small window:
/// what the card says, and what is only worth a look now and then (their
/// roles, since when, what both share). `server`: the one they were met in.
/// The profile is asked for each time the column shows.
pub fn column(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Option<Uuid>, user: Uuid) {
    let who = Who { user, server };
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    let full = layout::right_full(ui.ctx());
    crate::gradient::paint_sidebar(&painter, rect);
    if !full {
        edge_v(&painter, &theme, rect.left(), rect.top()..=rect.bottom());
    }
    let heading = gelabber_i18n::dms::profile_heading();
    let title = Block::single(ui, heading, text::BODY.weight(600.0), c.text);
    // In the page's place the way back stands before it.
    let lead = if full {
        layout::HEADER_LEAD + 20.0
    } else {
        INSET
    };
    let mid = rect.top() + (layout::HEADER_HEIGHT - 1.0) / 2.0;
    let at = pos2(rect.left() + lead, mid - title.height() / 2.0);
    title.paint(&painter, at);
    let read = ui.interact(
        Rect::from_min_size(at, title.size()),
        egui::Id::unique(("gelabber-profile-column-heading", user)),
        Sense::hover(),
    );
    crate::widgets::announce(&read, egui::Role::Heading, heading);
    // Beside a DM its header's button closes it.
    if !full && layout::asked(ui.ctx()).is_some() {
        let size = crate::theme::control::SM;
        let at = pos2(rect.right() - INSET - size + 6.0, mid - size / 2.0);
        let close = IconButton::new(Icon::Close, gelabber_i18n::common::close())
            .id(egui::Id::unique("gelabber-profile-column-close"))
            .at(Rect::from_min_size(at, Vec2::splat(size)));
        if ui.add(close).clicked() {
            layout::close_right(ui.ctx());
        }
    }
    let line = rect.top() + layout::HEADER_HEIGHT - 1.0;
    hairline_h(&painter, &theme, rect.x_range(), line);

    // Asked again once the column was away for a frame or shows another
    // person.
    let frame = ui.ctx().cumulative_frame_nr();
    let shown_id = egui::Id::unique("gelabber-profile-column-shown");
    let last = ui.ctx().data(|d| d.get_temp::<(Who, u64)>(shown_id));
    let whole_id = egui::Id::unique("gelabber-profile-column-kept");
    if last.is_none_or(|(w, f)| w != who || f + 1 < frame) {
        app.client.load_profile(user, server);
        ui.ctx()
            .data_mut(|d| d.insert_temp(whole_id, Arc::<Mutex<Whole>>::default()));
    }
    ui.ctx().data_mut(|d| d.insert_temp(shown_id, (who, frame)));
    if server.is_none() {
        app.client.load_calls(Some(user));
    }
    let whole = ui.ctx().data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<Whole>>>(whole_id)
            .clone()
    });
    let mut whole = whole.lock();
    whole.bar.hands_over(&ui.ctx().clone(), app, who);
    let Some(facts) = Facts::of(app, who, &whole.bar.roles) else {
        return;
    };

    let top = rect.top() + layout::HEADER_HEIGHT;
    let list = Rect::from_min_max(pos2(rect.left() + 1.0, top), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let take = ui
        .ctx()
        .data_mut(|d| d.remove_temp::<bool>(column_focus_id()))
        .unwrap_or(false);
    crate::app::focus_anchor(&child, column_focus_id().with("anchor"), list.min, take);
    egui::ScrollArea::vertical()
        .id_salt(("profile-column", user))
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            // As a view of its own it does not run the window's width.
            let side = ((ui.available_width() - WIDEST) / 2.0).max(INSET);
            let margin = egui::Margin::symmetric(side as i8, INSET as i8);
            egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                body(ui, app, who, &facts, &mut whole);
            });
        });
}

const INSET: f32 = 16.0;
const WIDEST: f32 = 440.0;

fn body(ui: &mut Ui, app: &mut AppCtx, who: Who, facts: &Facts, whole: &mut Whole) {
    ui.spacing_mut().item_spacing.y = 20.0;
    card(ui, app, &facts.person, facts.presence, &mut whole.revealed);
    person_card::doing(ui, app, who, facts);
    person_card::bar(
        ui,
        app,
        &mut whole.bar,
        who,
        facts,
        person_card::Place::Whole,
    );
    if facts.failed
        && ui
            .add(Button::new(gelabber_i18n::common::try_again()).small())
            .clicked()
    {
        app.client.load_profile(who.user, who.server);
    }
    if facts.volume {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            volume::control(ui, app.call, who.user);
        });
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let rows = [
            (members::profile_since(), &facts.joined),
            (members::profile_created(), &facts.created),
            (members::profile_friends_since(), &facts.friends_since),
        ];
        if !facts.roles.is_empty() {
            role_chips(ui, &facts.roles);
        }
        for (name, value) in rows {
            if let Some(value) = value {
                detail_row(ui, name, value);
            }
        }
    });
    let picked = facts
        .shared
        .as_ref()
        .and_then(|shared| shared.show(ui, app.images));
    match picked {
        Some(Picked::Server(server)) => super::switcher::open_server(ui.ctx(), app, server),
        Some(Picked::Friend(friend)) => super::open_user(ui.ctx(), friend),
        None => {}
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
    /// account's alone.
    #[test]
    fn the_card_shows_what_the_member_set_for_the_server() {
        use crate::app::testkit::{query, wait_for_label};
        const FILE: &str = "0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        let _config = TempConfig::new("member-profile-server");
        let there = format!("/api/server-avatars/{HOME}/{JONAS}/{FILE}");
        let banner = format!("/api/server-banners/{HOME}/{JONAS}/{FILE}");
        let account = format!("/api/avatars/{JONAS}/{FILE}");
        let (avatar, own) = (there.clone(), account.clone());
        let tag = json!({"server_id": MIA, "text": "KINO", "emoji": null});
        let base = jonas_route(false, Log::default());
        let api = FakeApi::start(true, move |method, path, body| {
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

    /// Lena opens Jonas, who is no friend and not blocked: five actions, in
    /// German wider than the dialog. None reaches past the body's 24px
    /// padding (GEL-39), and the main one stands in the footer.
    #[test]
    fn the_actions_stay_inside_the_dialog() {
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
        // What ends the dialog and its main action stay under the rest.
        assert!(
            first.min.y > actions[1..4].iter().fold(0.0, |y, a| a.max.y.max(y)),
            "the footer lies under the other actions: {actions:?}"
        );
    }
}
