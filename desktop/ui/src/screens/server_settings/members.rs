//! Server settings › Mitglieder: the search, sort and filters over the
//! member list (GEL-166), and a row per member with its join date, for
//! moderators how it joined, its roles and the moderation menu, with the
//! member's messages (GEL-144).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use egui::{Color32, Id, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use gelabber_client::store::collation_key;
use gelabber_client::{
    ApiError, JoinedVia, Member, MemberJoin, NotificationLevel, OpState, Permission,
    PresenceStatus, Role, ServerDetail, ServerRole,
};
use gelabber_i18n::{members, notifications as levels, server_settings as texts};
use uuid::Uuid;

use super::bulk::{Bulk, Rights};
use super::pages::Page;
use super::rows::{list_top, more_menu, row_frame};
use super::{Load, State, roles, transfer};
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::screens::settings::controls;
use crate::screens::settings::me;
use crate::screens::shell::member_messages;
use crate::task::{Pending, poll};
use crate::text::{self, Block};
use crate::theme::{Theme, control, space};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{
    Avatar, Badge, BadgeTone, Button, Modal, Popover, Presence, TextField, float,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    /// The server's own order: who joined first, then by user id.
    #[default]
    Oldest,
    Newest,
    /// Name A–Z, ties by user id.
    Name,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RoleFilter {
    #[default]
    All,
    /// No custom role.
    NoRole,
    Role(Uuid),
}

/// What the moderator asked the list for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Query {
    search: String,
    sort: Sort,
    role: RoleFilter,
    /// Only who joined with this invite code.
    invite: Option<String>,
}

/// The section's state: the query, and how each member joined.
#[derive(Default)]
pub(super) struct Members {
    query: Query,
    joins: Option<Result<Vec<MemberJoin>, ApiError>>,
    joins_load: Load<Vec<MemberJoin>>,
    /// The members listed when the joins were last asked for. One listed
    /// beside them joined since (`k: "j"`), and the joins are asked again.
    seen: HashSet<Uuid>,
    /// The members selected and what is done with them (GEL-121).
    pub(super) bulk: Bulk,
    /// The narrow list's filters while they are open.
    filtering: bool,
    /// "Standard für neue Mitglieder" while it is open.
    level: Option<LevelDialog>,
}

/// The level picked, until the server answered.
#[derive(Default)]
struct LevelDialog {
    pick: Option<NotificationLevel>,
}

impl Query {
    /// How many of the choices leave someone out or change the order.
    fn chosen(&self) -> usize {
        [
            self.sort != Sort::default(),
            self.role != RoleFilter::default(),
            self.invite.is_some(),
        ]
        .into_iter()
        .filter(|on| *on)
        .count()
    }

    /// Back to everyone where a choice no longer exists: a role deleted
    /// meanwhile, or a code no current member joined with. The select
    /// would show its first entry while the list still filtered by it.
    fn settle(&mut self, roles: &[ServerRole], codes: &[String]) {
        if let RoleFilter::Role(id) = self.role
            && !roles.iter().any(|r| r.id == id)
        {
            self.role = RoleFilter::All;
        }
        if self.invite.as_ref().is_some_and(|c| !codes.contains(c)) {
            self.invite = None;
        }
    }
}

impl Members {
    /// Follows who is `listed` while the caller may read the joins
    /// (`enabled`); true: ask for them (again). Without the right (lost
    /// live, or a role preview) whatever was loaded is dropped, so the rows
    /// and the invite filter no longer show it.
    fn track(&mut self, listed: HashSet<Uuid>, enabled: bool) -> bool {
        if !enabled {
            self.joins = None;
            self.joins_load = None;
            self.seen.clear();
            return false;
        }
        // Who left and comes back joined anew.
        self.seen.retain(|id| listed.contains(id));
        if listed.is_subset(&self.seen) {
            return false;
        }
        self.seen = listed;
        true
    }

    /// How each member joined, once loaded.
    fn joined(&self) -> Option<HashMap<Uuid, JoinedVia>> {
        let joins = self.joins.as_ref()?.as_ref().ok()?;
        Some(joins.iter().map(|j| (j.user_id, j.via.clone())).collect())
    }
}

/// The members `query` keeps, in its order. `joined` is how each member
/// joined, for the invite filter; a member it leaves out has no code.
fn visible<'a>(
    members: &'a [Member],
    joined: &HashMap<Uuid, JoinedVia>,
    query: &Query,
) -> Vec<&'a Member> {
    let mut out: Vec<&Member> = members
        .iter()
        .filter(|m| roles::matches(&m.name, &query.search))
        .filter(|m| match query.role {
            RoleFilter::All => true,
            RoleFilter::NoRole => m.role_ids.is_empty(),
            RoleFilter::Role(id) => m.role_ids.contains(&id),
        })
        .filter(|m| match &query.invite {
            None => true,
            Some(code) => matches!(
                joined.get(&m.user_id),
                Some(JoinedVia::Invite { invite_code, .. }) if invite_code == code
            ),
        })
        .collect();
    match query.sort {
        Sort::Oldest => out.sort_by_key(|m| (m.joined_at, m.user_id)),
        Sort::Newest => out.sort_by_key(|m| std::cmp::Reverse((m.joined_at, m.user_id))),
        Sort::Name => out.sort_by_cached_key(|m| (collation_key(&m.name), m.user_id)),
    }
    out
}

/// The invite codes current members joined with, each once, A–Z. The
/// joins can still hold someone kicked or gone since they were loaded.
fn invite_codes(members: &[Member], joined: &HashMap<Uuid, JoinedVia>) -> Vec<String> {
    let mut codes: Vec<String> = members
        .iter()
        .filter_map(|m| match joined.get(&m.user_id) {
            Some(JoinedVia::Invite { invite_code, .. }) => Some(invite_code.clone()),
            _ => None,
        })
        .collect();
    codes.sort();
    codes.dedup();
    codes
}

/// How a member joined, as the row says it; `None`: before v0.20.
fn source(via: Option<&JoinedVia>) -> String {
    match via {
        Some(JoinedVia::Invite {
            invite_code,
            invited_by,
        }) => texts::members_via_invite(invite_code, invited_by.as_ref().map(|i| i.name.as_str())),
        Some(JoinedVia::Directory) => texts::members_via_directory().into(),
        Some(JoinedVia::Request) => texts::members_via_request().into(),
        Some(JoinedVia::Created) => texts::members_via_created().into(),
        None => texts::members_via_unknown().into(),
    }
}

fn reload(app: &AppCtx, m: &mut Members, server: Uuid) {
    let http = app.client.http().clone();
    m.joins_load = Some(Pending::spawn(app.client, async move {
        http.member_joins(server).await
    }));
}

/// Loads how the members joined while `enabled` (moderators), and again
/// once someone joined.
pub(super) fn poll_joins(app: &AppCtx, m: &mut Members, detail: &ServerDetail, enabled: bool) {
    if enabled && let Some(r) = poll(&mut m.joins_load) {
        m.joins = Some(r);
    }
    let listed: HashSet<Uuid> = detail.members.iter().map(|x| x.user_id).collect();
    if m.track(listed, enabled) {
        reload(app, m, detail.server.id);
    }
}

/// A select with its label over it, in `at`.
fn labelled_select(
    ui: &mut Ui,
    at: Rect,
    id: &str,
    label: &str,
    options: &[(String, String)],
    value: &mut String,
) -> bool {
    let theme = Theme::of(ui.ctx());
    controls::place(
        ui,
        UiBuilder::new()
            .max_rect(at)
            .layout(egui::Layout::top_down(egui::Align::Min)),
        |ui| {
            let b = controls::paint(ui, ui.cursor().min, label, text::META, theme.c.muted);
            ui.add_space(b.height() + 4.0);
            let select = ui.next_auto_id();
            let changed = controls::select(ui, id, options, value);
            ui.ctx()
                .accesskit_node_builder(select, |node| node.set_label(label));
            changed
        },
    )
}

/// What the "…" beside the search does for the whole list.
#[derive(Clone, Copy)]
enum Task {
    Level,
    Prune,
}

/// Under this width the filters are behind a button.
const FILTERS_WIDTH: f32 = 520.0;

/// The search field with the list's "…" beside it, then the filters.
fn controls_bar(
    ui: &mut Ui,
    m: &mut Members,
    detail: &ServerDetail,
    codes: &[String],
) -> Option<Task> {
    const FIELD: f32 = 37.0;
    let narrow = ui.available_width() < FILTERS_WIDTH;
    let mut tasks = Vec::new();
    if detail.server.can(Permission::ManageServer) {
        tasks.push((texts::members_default_level(), Task::Level));
    }
    if detail.server.can(Permission::ModerateMembers) {
        tasks.push((texts::prune_open(), Task::Prune));
    }
    let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), FIELD));
    let mut right = row.right();
    let mut task = None;
    if !tasks.is_empty() {
        let size = control::SM;
        let at = Rect::from_min_size(
            pos2(right - size, row.center().y - size / 2.0),
            egui::Vec2::splat(size),
        );
        let id = ("members", detail.server.id);
        task = more_menu(ui, id, at, texts::members_more(), &tasks, |task| {
            matches!(task, Task::Prune)
        });
        right = at.left() - space::S2;
    }
    if narrow {
        let chosen = m.query.chosen();
        let label = texts::members_filter(chosen);
        let button = Button::new(&label).small();
        let width = button.natural_width(ui);
        let at = Rect::from_min_size(
            pos2(right - width, row.center().y - control::SM / 2.0),
            vec2(width, control::SM),
        );
        let clicked = controls::place(ui, UiBuilder::new().max_rect(at), |ui| {
            ui.add(button).clicked()
        });
        if clicked {
            m.filtering = !m.filtering;
        }
        if m.filtering {
            let query = &mut m.query;
            let shown = Popover::new("server-members-filters", at)
                .padding(12.0)
                .align_end()
                .min_width(240.0)
                .show(ui.ctx(), |ui| {
                    ui.set_width(ui.available_width().max(224.0));
                    filters(ui, query, detail, codes, true);
                });
            m.filtering = shown.is_some();
        }
        right = at.left() - space::S2;
    }
    let search = texts::members_search();
    let field = Rect::from_min_max(row.min, pos2(right, f32::INFINITY));
    controls::place(ui, UiBuilder::new().max_rect(field), |ui| {
        TextField::new(
            ("server-members-search", detail.server.id),
            &mut m.query.search,
        )
        .name(search)
        .placeholder(search)
        .show(ui);
    });
    ui.advance_cursor_after_rect(row);
    ui.add_space(space::S3);
    if !narrow {
        filters(ui, &mut m.query, detail, codes, false);
        ui.add_space(space::S4);
    }
    task
}

/// Sortierung, Rolle and, for moderators who see invite codes, Einladung:
/// side by side, or one under the other when `stacked`.
fn filters(ui: &mut Ui, query: &mut Query, detail: &ServerDetail, codes: &[String], stacked: bool) {
    let sorts = [
        (Sort::Oldest, "oldest", texts::members_sort_oldest()),
        (Sort::Newest, "newest", texts::members_sort_newest()),
        (Sort::Name, "name", texts::members_sort_name()),
    ];
    let sort_options: Vec<(String, String)> = sorts
        .iter()
        .map(|(_, key, label)| ((*key).into(), (*label).into()))
        .collect();
    let mut sort = sorts
        .iter()
        .find(|(s, ..)| *s == query.sort)
        .map_or_else(String::new, |(_, key, _)| (*key).into());

    let role_options: Vec<(String, String)> = [
        (String::new(), texts::members_role_all().to_owned()),
        ("none".into(), texts::members_role_none().to_owned()),
    ]
    .into_iter()
    .chain(
        detail
            .roles
            .iter()
            .map(|r| (r.id.to_string(), r.name.clone())),
    )
    .collect();
    let mut role = match query.role {
        RoleFilter::All => String::new(),
        RoleFilter::NoRole => "none".into(),
        RoleFilter::Role(id) => id.to_string(),
    };

    let invite_options: Vec<(String, String)> =
        std::iter::once((String::new(), texts::members_invite_all().to_owned()))
            .chain(codes.iter().map(|c| (c.clone(), c.clone())))
            .collect();
    let mut invite = query.invite.clone().unwrap_or_default();

    let count = if codes.is_empty() { 2.0 } else { 3.0 };
    let gap = space::S3;
    let columns = if stacked { 1.0 } else { count };
    let width = (ui.available_width() - gap * (columns - 1.0)) / columns;
    let height = text::META.line_px() + 4.0 + 37.0;
    let top = ui.cursor().min;
    let column = |i: f32| {
        let offset = if stacked {
            vec2(0.0, i * (height + gap))
        } else {
            vec2(i * (width + gap), 0.0)
        };
        Rect::from_min_size(top + offset, vec2(width, height))
    };
    if labelled_select(
        ui,
        column(0.0),
        "server-members-sort",
        texts::members_sort(),
        &sort_options,
        &mut sort,
    ) {
        query.sort = sorts
            .iter()
            .find(|(_, key, _)| *key == sort)
            .map_or(Sort::Oldest, |(s, ..)| *s);
    }
    if labelled_select(
        ui,
        column(1.0),
        "server-members-role",
        texts::members_role(),
        &role_options,
        &mut role,
    ) {
        query.role = match role.as_str() {
            "" => RoleFilter::All,
            "none" => RoleFilter::NoRole,
            id => id.parse().map_or(RoleFilter::All, RoleFilter::Role),
        };
    }
    if !codes.is_empty()
        && labelled_select(
            ui,
            column(2.0),
            "server-members-invite",
            texts::members_invite(),
            &invite_options,
            &mut invite,
        )
    {
        query.invite = (!invite.is_empty()).then_some(invite);
    }
    let rows = if stacked { count } else { 1.0 };
    let used = rows * height + (rows - 1.0) * gap;
    ui.advance_cursor_after_rect(Rect::from_min_size(top, vec2(ui.available_width(), used)));
}

fn presence(p: PresenceStatus) -> Presence {
    match p {
        PresenceStatus::Online => Presence::Online,
        PresenceStatus::Idle => Presence::Away,
        PresenceStatus::Dnd => Presence::Dnd,
        PresenceStatus::Offline => Presence::Offline,
    }
}

/// Whether `actor` may moderate `member`: only members ranked below
/// oneself (GEL-317), never the owner or oneself. The row's menu and its
/// checkbox (GEL-121) follow it.
fn ranked_below(actor: Option<Uuid>, member: &Member, detail: &ServerDetail) -> bool {
    actor.is_some_and(|me| gelabber_client::rank::outranks_member(me, member.user_id, detail))
}

pub(super) fn section(ui: &mut Ui, app: &mut AppCtx, s: &mut State, detail: &ServerDetail) {
    let rights = Rights::of(detail);
    let actor = me(app).map(|u| u.id);
    s.members.bulk.settle(detail, |m| {
        rights.any() && !m.bot && ranked_below(actor, m, detail)
    });
    let joined = s.members.joined();
    let codes = joined
        .as_ref()
        .map(|j| invite_codes(&detail.members, j))
        .unwrap_or_default();
    s.members.query.settle(&detail.roles, &codes);
    match controls_bar(ui, &mut s.members, detail, &codes) {
        Some(Task::Level) => s.members.level = Some(LevelDialog::default()),
        Some(Task::Prune) => s.prune = Some(super::prune::Dialog::default()),
        None => {}
    }
    s.members.bulk.bar(ui, app, detail, rights);
    let shown = visible(
        &detail.members,
        joined.as_ref().unwrap_or(&HashMap::new()),
        &s.members.query,
    );
    if shown.is_empty() {
        controls::hint(ui, texts::members_none_match());
        return;
    }
    list_top(ui);
    for m in shown {
        row(ui, app, s, detail, m, joined.as_ref(), rights);
    }
}

/// How wide [`Badge`] draws `label`.
fn badge_width(ui: &Ui, label: &str) -> f32 {
    Block::single(ui, label, text::TIME.weight(500.0), Color32::WHITE).width() + 12.0
}

/// "Beigetreten am 03.05.2026", focusable for its exact time and, when
/// `joined` is loaded, how the member joined; painted at `at` and no wider
/// than `width`.
fn join_line(
    ui: &mut Ui,
    m: &Member,
    joined: Option<&HashMap<Uuid, JoinedVia>>,
    at: egui::Pos2,
    width: f32,
) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let date = texts::members_joined(&super::medium_date(m.joined_at));
    let db = crate::screens::shell::common::line(ui, &date, controls::HINT, c.muted, width);
    db.paint(ui.painter(), at);
    let rect = Rect::from_min_size(at, db.size());
    let id = Id::unique(("gelabber-member-joined", m.user_id));
    let response = ui.interact(rect, id, Sense::focusable_noninteractive());
    let mut more = crate::screens::chat::time::format_full(m.joined_at);
    if let Some(joined) = joined {
        more = format!("{more}\n{}", source(joined.get(&m.user_id)));
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &date));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_description(more.clone()));
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect.expand(2.0), 4.0, &theme);
    }
    Tooltip::new(&more).on_hover_or_focus(&response, Side::Above);
}

/// The room a name keeps before the roles beside it.
const NAME_ROOM: f32 = 132.0;

/// The chips of `held` that fit into `width`, and how many are left out
/// behind a "+2".
fn fitting(ui: &Ui, held: &[(String, gelabber_client::RoleColor)], width: f32) -> (usize, f32) {
    let widths: Vec<f32> = held
        .iter()
        .map(|(name, color)| roles::chip_width(ui, name, *color))
        .collect();
    let used = |n: usize| {
        let chips: f32 = widths[..n].iter().map(|w| w + space::S2).sum();
        let rest = held.len() - n;
        let more = if rest > 0 {
            roles::chip_width(ui, &format!("+{rest}"), gelabber_client::RoleColor::NoColor)
        } else {
            -space::S2
        };
        chips + more
    };
    (0..=held.len())
        .rev()
        .map(|n| (n, used(n)))
        .find(|(_, used)| *used <= width)
        .unwrap_or((0, used(0)))
}

fn row(
    ui: &mut Ui,
    app: &mut AppCtx,
    s: &mut State,
    detail: &ServerDetail,
    m: &Member,
    joined: Option<&HashMap<Uuid, JoinedVia>>,
    rights: Rights,
) {
    let manage = detail.server.can(Permission::ManageServer);
    let moderate = detail.server.can(Permission::ModerateMembers);
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let me_id = me(app).map(|u| u.id);
    let rect = row_frame(ui);
    let status = app
        .client
        .with_state(|st| st.presence_of(detail.server.id, m.user_id));
    let ranked_below = ranked_below(me_id, m, detail);
    // The checkbox column (GEL-121) stays on rows without one, so the
    // avatars line up.
    let mut left = rect.left();
    if rights.any() {
        if ranked_below && !m.bot {
            let check = Rect::from_min_size(pos2(left, rect.top() + 17.5), vec2(20.0, 20.0));
            s.members.bulk.checkbox(ui, check, m);
        }
        left += 20.0 + 12.0;
    }
    let av = Rect::from_min_size(pos2(left, rect.top() + 11.5), vec2(32.0, 32.0));
    Avatar::new(Some(m.user_id), &m.name)
        .image(m.server_avatar(), app.images)
        .presence((!m.bot).then(|| presence(status)))
        .paint(ui, av);
    let owner = m.role == Role::Owner;
    let search_in = member_messages::channel(ui.ctx(), app, detail);
    let mut picks = Vec::new();
    if search_in.is_some() {
        picks.push(Pick::Messages);
    }
    if moderate && ranked_below {
        picks.push(Pick::Timeout);
        let now = app.client.http().server_now();
        if crate::timeout::active(ui.ctx(), m.timeout_until, now).is_some() {
            picks.push(Pick::Lift);
        }
        if m.nickname.is_some() {
            picks.push(Pick::ResetNickname);
        }
        if detail.server.role == Role::Owner && transfer::can_receive(detail, m) {
            picks.push(Pick::Transfer);
        }
        // A bot (GEL-292) is deleted under Bots.
        if !m.bot {
            picks.extend([Pick::Kick, Pick::Ban]);
        }
    }
    // Without a "…" its column stays for a moderator, so the badge and the
    // chips line up.
    let menu_w = if moderate || !picks.is_empty() {
        32.0 + 12.0
    } else {
        0.0
    };
    let mid = rect.top() + 27.5;
    let mut right = rect.right() - menu_w;
    // A blocked word in the name (GEL-154), right of the name.
    if s.safety.flagged().contains(&m.user_id) {
        let label = texts::safety_flagged();
        let badge_w = badge_width(ui, label);
        let badge = Rect::from_min_size(pos2(right - badge_w, mid - 10.0), vec2(badge_w, 20.0));
        let shown = controls::place(ui, UiBuilder::new().max_rect(badge), |ui| {
            ui.add(Badge::new(label).tone(BadgeTone::Warning))
        });
        crate::widgets::announce(&shown, egui::Role::Label, label);
        right = badge.left() - 12.0;
    }
    if owner {
        let label = texts::members_owner();
        let badge_w = badge_width(ui, label);
        let badge = Rect::from_min_size(pos2(right - badge_w, mid - 10.0), vec2(badge_w, 20.0));
        controls::place(ui, UiBuilder::new().max_rect(badge), |ui| {
            ui.add(Badge::new(label))
        });
        right = badge.left() - 12.0;
    } else {
        // The chips, then the "+" for managers (`.role-chips`, gap 8).
        if manage {
            let pr = Rect::from_min_size(pos2(right - 24.0, mid - 12.0), vec2(24.0, 24.0));
            if let roles::Picked::Manage = roles::picker(
                ui,
                app,
                &mut s.roles,
                detail,
                (roles::PickerAt::Members, m),
                pr,
            ) {
                s.go = Some(Page::Roles);
            }
            right = pr.left() - 12.0;
        }
        let held = roles::held(&s.roles, detail, m);
        if !held.is_empty() {
            let room = right - av.right() - space::S3 - NAME_ROOM;
            let (n, total) = fitting(ui, &held, room);
            let mut x = right - total;
            for (name, color) in &held[..n] {
                let w = roles::chip_width(ui, name, *color);
                let chip = Rect::from_min_size(pos2(x, mid - 12.0), vec2(w, 24.0));
                roles::chip(ui, chip, name, *color);
                x += w + space::S2;
            }
            if n < held.len() {
                let label = format!("+{}", held.len() - n);
                let chip = Rect::from_min_max(pos2(x, mid - 12.0), pos2(right, mid + 12.0));
                roles::chip(ui, chip, &label, gelabber_client::RoleColor::NoColor);
                let id = Id::unique(("gelabber-member-more-roles", m.user_id));
                let response = ui.interact(chip, id, Sense::focusable_noninteractive());
                let names: Vec<&str> = held[n..].iter().map(|(name, _)| name.as_str()).collect();
                let names = names.join(", ");
                crate::widgets::announce(&response, egui::Role::Label, &names);
                Tooltip::new(&names).on_hover_or_focus(&response, Side::Above);
            }
            right -= total + 12.0;
        }
    }
    // The name over the join line, as the invite rows' code over theirs.
    let nb = Block::single(ui, &m.name, text::UI, c.text);
    let name_left = av.right() + 12.0;
    let width = (right - name_left).max(0.0);
    let line_h = controls::HINT.line_px();
    let y = rect.top() + (55.0 - (nb.height() + 2.0 + line_h)) / 2.0;
    let bot = BotLabel::of(ui, m.bot);
    let name_w = (width - bot_label::width(bot.as_ref())).max(0.0);
    let clip = Rect::from_min_max(
        pos2(name_left, rect.top()),
        pos2(name_left + name_w, rect.bottom()),
    );
    nb.paint(
        &ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())),
        pos2(name_left, y),
    );
    if let Some(bot) = &bot {
        let end = name_left + nb.width().min(name_w);
        bot.paint(ui, pos2(end, y + nb.height() / 2.0));
    }
    join_line(ui, m, joined, pos2(name_left, y + nb.height() + 2.0), width);
    if picks.is_empty() {
        return;
    }
    let server = detail.server.id;
    let labels: Vec<Cow<'static, str>> = picks.iter().map(|pick| pick.label(&m.name)).collect();
    let items: Vec<(&str, Pick)> = labels.iter().map(AsRef::as_ref).zip(picks).collect();
    let at = Rect::from_min_size(
        pos2(rect.right() - control::SM, mid - control::SM / 2.0),
        egui::Vec2::splat(control::SM),
    );
    let label = texts::moderation_menu_label(&m.name);
    match more_menu(ui, ("member", m.user_id), at, &label, &items, |pick| {
        matches!(pick, Pick::Kick | Pick::Ban)
    }) {
        Some(Pick::Messages) => {
            if let Some(channel) = search_in {
                member_messages::open(ui.ctx(), app, server, channel, m);
            }
        }
        Some(Pick::Lift) => app.client.lift_timeout(server, m.user_id),
        Some(Pick::ResetNickname) => app.client.reset_server_nickname(server, m.user_id),
        Some(Pick::Transfer) => {
            s.handover.transfer = Some(transfer::Dialog::to(m.user_id));
        }
        Some(Pick::Timeout) => crate::screens::shell::overlays::ask(
            ui.ctx(),
            crate::screens::shell::overlays::Question::timeout(server, m.user_id, &m.name),
        ),
        Some(Pick::Kick) => s.moderation.ask_kick(ui.ctx(), m),
        Some(Pick::Ban) => s.moderation.ask_ban(ui.ctx(), m),
        None => {}
    }
}

/// A choice of the row's menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// What the member wrote on the server (GEL-144).
    Messages,
    Timeout,
    /// While a timeout runs.
    Lift,
    /// While the member has a nickname in the server (GEL-91).
    ResetNickname,
    /// "Server übergeben", the owner's (GEL-134).
    Transfer,
    Kick,
    Ban,
}

impl Pick {
    fn label(self, name: &str) -> Cow<'static, str> {
        match self {
            Self::Messages => members::profile_messages(name).into(),
            Self::Timeout => members::moderation_timeout().into(),
            Self::Lift => members::moderation_timeout_lift().into(),
            Self::ResetNickname => members::moderation_nickname_reset().into(),
            Self::Transfer => members::moderation_transfer().into(),
            Self::Kick => texts::moderation_kick().into(),
            Self::Ban => texts::moderation_ban().into(),
        }
    }
}

impl Members {
    /// The dialogs over the list.
    pub(super) fn dialogs(&mut self, ctx: &egui::Context, app: &mut AppCtx, detail: &ServerDetail) {
        self.bulk.dialog(ctx, app, detail);
        if let Some(dialog) = &mut self.level
            && !dialog.show(ctx, app, detail)
        {
            self.level = None;
        }
    }
}

impl LevelDialog {
    /// What members without a choice of their own are told of (GEL-203),
    /// saved as it is picked; false once it closes.
    fn show(&mut self, ctx: &egui::Context, app: &mut AppCtx, detail: &ServerDetail) -> bool {
        let server = &detail.server;
        let op = format!("default_notify_level:{}", server.id);
        let saving = app
            .client
            .with_state(|st| matches!(st.op(&op), Some(OpState::Pending)));
        if !saving {
            self.pick = None;
        }
        let shown = self.pick.unwrap_or(server.default_notify_level);
        let title = texts::members_default_level();
        let output = Modal::new(("members-default-level", server.id), title).show(
            ctx,
            |ui| {
                controls::hint(ui, texts::general_notify_hint());
                ui.add_space(space::S3);
                for (level, label) in [
                    (NotificationLevel::All, levels::level_all()),
                    (NotificationLevel::Mentions, levels::level_mentions()),
                ] {
                    if float::choice(ui, label, None, shown == level, saving) {
                        self.pick = Some(level);
                        app.client.set_default_notify_level(server.id, level);
                    }
                }
            },
            None,
        );
        !output.close_requested
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_client::Inviter;

    const STAMMGAESTE: Uuid = Uuid::from_u128(0x51);
    const MODERATION: Uuid = Uuid::from_u128(0x52);

    fn member(n: u128, name: &str, joined: &str, roles: &[Uuid]) -> Member {
        serde_json::from_value(serde_json::json!({
            "user_id": Uuid::from_u128(n), "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
            "avatar_url": null,
            "joined_at": joined, "status_text": null, "accent_color": null,
            "avatar_decoration": null, "role": if n == 1 { "owner" } else { "member" },
            "role_ids": roles
        }))
        .unwrap()
    }

    /// Lena made the server; Jonas and Kai came with abc123, Mia with
    /// xyz789, Örjan from the directory, Ben on the same day as Kai.
    fn members() -> Vec<Member> {
        vec![
            member(1, "Lena", "2026-01-01T00:00:00Z", &[]),
            member(2, "Jonas", "2026-02-01T00:00:00Z", &[MODERATION]),
            member(4, "Kai", "2026-03-01T00:00:00Z", &[STAMMGAESTE]),
            member(3, "Ben", "2026-03-01T00:00:00Z", &[]),
            member(5, "Mia", "2026-04-01T00:00:00Z", &[STAMMGAESTE, MODERATION]),
            member(6, "Örjan", "2026-05-01T00:00:00Z", &[]),
        ]
    }

    fn invite(code: &str) -> JoinedVia {
        JoinedVia::Invite {
            invite_code: code.into(),
            invited_by: Some(Inviter {
                id: Uuid::from_u128(1),
                name: "Lena".into(),
            }),
        }
    }

    fn joined() -> HashMap<Uuid, JoinedVia> {
        HashMap::from([
            (Uuid::from_u128(1), JoinedVia::Created),
            (Uuid::from_u128(2), invite("abc123")),
            (Uuid::from_u128(4), invite("abc123")),
            (Uuid::from_u128(5), invite("xyz789")),
            (Uuid::from_u128(6), JoinedVia::Directory),
        ])
    }

    fn names(query: Query) -> Vec<String> {
        let members = members();
        visible(&members, &joined(), &query)
            .into_iter()
            .map(|m| m.name.clone())
            .collect()
    }

    #[test]
    fn the_default_lists_the_oldest_first() {
        // Kai and Ben joined at the same moment: by user id.
        assert_eq!(
            names(Query::default()),
            ["Lena", "Jonas", "Ben", "Kai", "Mia", "Örjan"]
        );
    }

    #[test]
    fn newest_first_and_by_name() {
        let newest = Query {
            sort: Sort::Newest,
            ..Query::default()
        };
        assert_eq!(
            names(newest),
            ["Örjan", "Mia", "Kai", "Ben", "Jonas", "Lena"]
        );
        // Örjan sorts as Orjan, as the web's `localeCompare` has it.
        let by_name = Query {
            sort: Sort::Name,
            ..Query::default()
        };
        assert_eq!(
            names(by_name),
            ["Ben", "Jonas", "Kai", "Lena", "Mia", "Örjan"]
        );
    }

    #[test]
    fn the_search_finds_part_of_a_name_in_any_case_and_without_accents() {
        let search = |s: &str| {
            names(Query {
                search: s.into(),
                ..Query::default()
            })
        };
        assert_eq!(search("  NA "), ["Lena", "Jonas"]);
        assert_eq!(search("örj"), ["Örjan"]);
        assert_eq!(search("orj"), ["Örjan"]);
        assert_eq!(search(""), names(Query::default()));
        assert!(search("zz").is_empty());
    }

    #[test]
    fn the_role_filter_keeps_holders_or_those_without_a_role() {
        let role = |role| {
            names(Query {
                role,
                ..Query::default()
            })
        };
        assert_eq!(role(RoleFilter::Role(STAMMGAESTE)), ["Kai", "Mia"]);
        assert_eq!(role(RoleFilter::Role(MODERATION)), ["Jonas", "Mia"]);
        // The owner without a custom role counts as one without a role.
        assert_eq!(role(RoleFilter::NoRole), ["Lena", "Ben", "Örjan"]);
    }

    #[test]
    fn the_invite_filter_keeps_who_joined_with_the_code() {
        let invite = |code: &str| {
            names(Query {
                invite: Some(code.into()),
                ..Query::default()
            })
        };
        assert_eq!(invite("abc123"), ["Jonas", "Kai"]);
        assert_eq!(invite("xyz789"), ["Mia"]);
        assert_eq!(invite_codes(&members(), &joined()), ["abc123", "xyz789"]);
        assert!(invite_codes(&members(), &HashMap::new()).is_empty());
    }

    /// Mia, the only one who came with xyz789, was kicked: her code is no
    /// choice any more, and a filter set to it lets everyone through.
    #[test]
    fn a_code_only_a_departed_member_joined_with_is_dropped() {
        let without_mia: Vec<Member> = members()
            .into_iter()
            .filter(|m| m.user_id != Uuid::from_u128(5))
            .collect();
        let codes = invite_codes(&without_mia, &joined());
        assert_eq!(codes, ["abc123"]);
        let mut query = Query {
            invite: Some("xyz789".into()),
            ..Query::default()
        };
        query.settle(&[], &codes);
        assert_eq!(query.invite, None);
        let mut kept = Query {
            invite: Some("abc123".into()),
            ..Query::default()
        };
        kept.settle(&[], &codes);
        assert_eq!(kept.invite.as_deref(), Some("abc123"));
    }

    /// A role deleted while the filter names it: the list shows everyone,
    /// as the select (which falls back to its first entry) says.
    #[test]
    fn a_deleted_role_no_longer_filters() {
        let role: ServerRole = serde_json::from_value(serde_json::json!({
            "id": MODERATION, "server_id": Uuid::from_u128(0x50), "name": "Moderation",
            "color": "none", "permissions": [], "position": 0,
            "created_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        let mut query = Query {
            role: RoleFilter::Role(STAMMGAESTE),
            ..Query::default()
        };
        query.settle(std::slice::from_ref(&role), &[]);
        assert_eq!(query.role, RoleFilter::All);
        let mut kept = Query {
            role: RoleFilter::Role(MODERATION),
            ..Query::default()
        };
        kept.settle(&[role], &[]);
        assert_eq!(kept.role, RoleFilter::Role(MODERATION));
    }

    /// Without the right to read them (lost live, or a role preview), the
    /// loaded joins are gone, and come back once it returns.
    #[test]
    fn joins_go_with_the_right_to_read_them() {
        let listed: HashSet<Uuid> = members().iter().map(|m| m.user_id).collect();
        let mut m = Members::default();
        assert!(m.track(listed.clone(), true), "the first visit asks");
        m.joins = Some(Ok(vec![MemberJoin {
            user_id: Uuid::from_u128(2),
            via: invite("abc123"),
        }]));
        assert!(!m.track(listed.clone(), true), "nobody new: no second ask");
        assert!(m.joined().is_some());
        assert!(!m.track(listed.clone(), false));
        assert!(m.joined().is_none());
        assert!(m.track(listed, true), "the right is back: ask again");
    }

    #[test]
    fn the_filters_combine() {
        let query = Query {
            search: "a".into(),
            sort: Sort::Name,
            role: RoleFilter::Role(STAMMGAESTE),
            invite: Some("abc123".into()),
        };
        assert_eq!(names(query), ["Kai"]);
        let none = Query {
            search: "Mia".into(),
            invite: Some("abc123".into()),
            ..Query::default()
        };
        assert!(names(none).is_empty());
    }

    #[test]
    fn a_row_says_how_the_member_joined() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        assert_eq!(source(Some(&invite("abc123"))), "Invite abc123 by Lena");
        let gone = JoinedVia::Invite {
            invite_code: "abc123".into(),
            invited_by: None,
        };
        assert_eq!(source(Some(&gone)), "Invite abc123");
        assert_eq!(source(Some(&JoinedVia::Directory)), "Directory");
        assert_eq!(source(Some(&JoinedVia::Request)), "Join request");
        assert_eq!(source(Some(&JoinedVia::Created)), "Created the server");
        assert_eq!(source(None), "Unknown");
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        assert_eq!(source(Some(&invite("abc123"))), "Einladung abc123 von Lena");
        assert_eq!(
            texts::members_joined("03.05.2026"),
            "Beigetreten am 03.05.2026"
        );
    }
}
