//! The member panel beside channels and the overview
//! (components/MemberPanel.tsx, index.css `.member-panel`): the roles
//! shown apart, then Online, Abwesend and Offline groups with counts, one
//! row per member with presence, name in their style (GEL-82), server tag
//! (GEL-98), the owner's crown, status line, voice line and voice state icons. In a limited
//! channel only who sees it, under "Zugriff: {summary}" (GEL-99).

use std::ops::Range;
use std::sync::Arc;

use egui::{Id, PointerButton, Rangef, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::models::Timestamp;
use gelabber_client::store::{MemberHeading, State};
use gelabber_client::{NameStyle, PresenceStatus, ServerDetail};
use gelabber_i18n::{members, roles};
use uuid::Uuid;

use super::access::List;
use super::common::{self, baseline_top, line, paint_mid};
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::screens::{layout, voice};
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block};
use crate::theme::Theme;
use crate::theme::layout::ListSizes;
use crate::widgets::{AvatarFrame, IconButton, edge_v, framed, hairline_h, row_fill_held};

struct Entry {
    id: Uuid,
    presence: PresenceStatus,
    /// How the name is drawn: their roles' colour and icon, their font
    /// (GEL-82).
    style: NameStyle,
    owner: bool,
    /// The account's name: the avatar's initials and the person menu.
    name: String,
    /// The name shown ([`gelabber_client::State::shown`]): the viewer's
    /// nickname for them (GEL-313), their nickname in the server (GEL-91),
    /// else `name`.
    shown: String,
    username: String,
    avatar: Option<String>,
    /// Around the avatar (GEL-335).
    frame: Option<AvatarFrame>,
    status: Option<String>,
    voice: Option<(String, bool, bool)>,
    live: bool,
    /// The end of the member's timeout (GEL-113): the clock after the name.
    timeout: Option<chrono::DateTime<chrono::Utc>>,
    /// Deactivated by its owner (GEL-287): "Deaktiviert" after the name.
    deactivated: bool,
    /// A bot (GEL-292): no presence, "Bot" after the name.
    bot: bool,
}

impl Entry {
    /// The row as the state has it; `None` when the member is gone.
    fn of(ui: &Ui, s: &State, server: Uuid, row: &Row, seat: Seat, now: Timestamp) -> Option<Self> {
        let detail = s.detail(server)?;
        let listed = &s.raw_detail(server)?.members;
        let m = listed
            .get(row.member)
            .filter(|m| m.user_id == row.user)
            .or_else(|| listed.iter().find(|m| m.user_id == row.user))?;
        let presence = row.presence;
        let own = s.me().filter(|u| u.id == m.user_id);
        let (voice, live) = in_voice(s, detail, m.user_id, own.is_some().then_some(seat));
        // My own row has my name and picture as I last set
        // them.
        let name = own.map_or_else(|| m.name.clone(), |u| u.name.clone());
        let avatar = own.map_or_else(|| m.avatar_url.clone(), |u| u.avatar_url.clone());
        let shown = match own {
            Some(_) => s.shown(Some(server), m.user_id, &name, avatar.as_deref()),
            None => s.shown_member(m),
        };
        let style = match own {
            Some(u) => NameStyle::member(
                &gelabber_client::Member {
                    // The tag comes with the member row.
                    style: gelabber_client::PersonStyle {
                        tag: m.style.tag.clone(),
                        ..u.style.clone()
                    },
                    ..m.clone()
                },
                detail,
            ),
            None => NameStyle::member(m, detail),
        };
        Some(Self {
            id: m.user_id,
            presence,
            style,
            owner: m.user_id == detail.server.owner_id || m.role == gelabber_client::Role::Owner,
            shown: shown.name.to_owned(),
            avatar: shown.avatar_url.map(str::to_owned),
            frame: match own {
                Some(u) => {
                    AvatarFrame::of(u.avatar_decoration.as_deref(), u.accent_color.as_deref())
                }
                None => AvatarFrame::of(m.avatar_decoration.as_deref(), m.accent_color.as_deref()),
            },
            name,
            username: own.map_or_else(|| m.username.clone(), |u| u.username.clone()),
            status: own.map_or_else(
                || {
                    gelabber_client::status_line(
                        m.status_emoji.as_deref(),
                        m.status_text.as_deref(),
                    )
                },
                |u| u.status_at(now),
            ),
            voice,
            live,
            timeout: crate::timeout::active(ui.ctx(), m.timeout_until, now),
            deactivated: m.deactivated,
            bot: m.bot,
        })
    }

    /// What a screen reader says of the row.
    fn label(&self) -> String {
        let mut label = if self.owner {
            members::row_owner_profile_label(&self.shown)
        } else {
            members::row_profile_label(&self.shown)
        };
        if self.bot {
            label = bot_label::spoken(&label, true).into_owned();
        }
        if let Some(tag) = &self.style.tag {
            label = format!("{label}, {}", members::tag_label(&tag.text));
        }
        if self.deactivated {
            label = format!("{label}, {}", members::deactivated());
        }
        label
    }
}

/// The line under the name and status: "Live in …" or the voice channel's
/// name (MemberPanel's `<small>`).
fn voice_line(channel: Option<&str>, live: bool) -> Option<String> {
    if live {
        return Some(match channel {
            Some(n) => members::row_live_in(if n.is_empty() {
                members::row_a_voice_channel()
            } else {
                n
            }),
            None => members::row_live().to_owned(),
        });
    }
    channel.map(|n| {
        if n.is_empty() {
            members::row_in_voice().to_owned()
        } else {
            n.to_owned()
        }
    })
}

/// The row's text column at its width: the voice line wraps there
/// (`.member-description > small`, `overflow-wrap: anywhere`) and the row
/// grows with it, as the web list measures its rows (GEL-63).
struct RowText {
    voice: Option<Block>,
    /// Name, status line and voice line together.
    lines_h: f32,
}

impl RowText {
    fn new(ui: &Ui, status: bool, voice: Option<String>, width: f32, color: egui::Color32) -> Self {
        let voice = voice.map(|line| Block::wrapped(ui, &line, text::META, color, width));
        let mut lines_h = text::BODY.line_px();
        if status {
            lines_h += 2.0 + text::META.line_px();
        }
        if let Some(voice) = &voice {
            lines_h += 2.0 + voice.height();
        }
        Self { voice, lines_h }
    }

    /// The row: the padding above and below the lines, at least the button.
    fn row_h(&self, sizes: ListSizes) -> f32 {
        f32::max(self.lines_h + 2.0 * sizes.member_pad, sizes.member)
    }
}

/// What the list's order and heights follow from; the same means the same
/// [`Rows`]. Every write to the store changes `revision`.
#[derive(PartialEq)]
struct Seen {
    revision: u64,
    server: Uuid,
    channel: Option<Uuid>,
    seat: Seat,
    /// My status ends by the clock.
    status: Option<String>,
    width: f32,
    sizes: ListSizes,
    pixels_per_point: f32,
    locale: gelabber_i18n::Locale,
}

/// Where I am in the server's voice, muted, deafened.
type Seat = Option<(Uuid, bool, bool)>;

/// The groups and where each member's row stands. Kept between frames: only
/// the rows in view are built from it, so a frame costs the same in a server
/// of ten thousand as in one of ten.
struct Rows {
    seen: Seen,
    count: usize,
    /// "Zugriff: {summary}" of a limited channel.
    header: Option<String>,
    groups: Vec<GroupRows>,
    rows: Vec<Row>,
    /// Under the last row.
    end: f32,
}

struct GroupRows {
    label: String,
    y: f32,
    /// Its rows in [`Rows::rows`].
    rows: Range<usize>,
}

/// `y` counts from under the header.
struct Row {
    user: Uuid,
    /// Its place in the server's members.
    member: usize,
    presence: PresenceStatus,
    y: f32,
    h: f32,
}

impl Rows {
    /// The rows of the last frame, made anew when something they follow
    /// from changed.
    fn of(ui: &Ui, s: &State, seen: Seen) -> Option<Arc<Self>> {
        let id = Self::kept_id();
        let kept = ui.data(|d| d.get_temp::<Arc<Self>>(id));
        if let Some(rows) = kept.filter(|rows| rows.seen == seen) {
            return Some(rows);
        }
        let rows = Arc::new(Self::new(ui, s, seen)?);
        ui.data_mut(|d| d.insert_temp(id, rows.clone()));
        Some(rows)
    }

    fn kept_id() -> Id {
        Id::unique("member-rows")
    }

    /// The next frame makes them anew.
    fn forget(ctx: &egui::Context) {
        ctx.data_mut(|d| d.remove::<Arc<Self>>(Self::kept_id()));
        ctx.request_repaint();
    }

    fn new(ui: &Ui, s: &State, seen: Seen) -> Option<Self> {
        let server = seen.server;
        let detail = s.detail(server)?;
        let listed = &s.raw_detail(server)?.members;
        let me = s.me().map(|me| me.id);
        // On a channel only who sees it (GEL-103: not who lacks
        // `view_channels`), and a limited one says what it is limited to.
        let shown = (seen.channel).and_then(|id| detail.channels.iter().find(|c| c.id == id));
        let access = shown.and_then(|c| List::See.of(c));
        let header = access.as_ref().map(|_| {
            let summary =
                super::access::summary(List::See, &access, &detail.roles, &detail.members);
            gelabber_i18n::servers::channel_access_header(&summary)
        });
        let (mut groups, mut rows) = (Vec::new(), Vec::new());
        let mut y = 14.0;
        for mut group in s.member_groups(server) {
            if shown.is_some() {
                group
                    .members
                    .retain(|(m, _)| super::access::sees(detail, m, &access));
            }
            if group.members.is_empty() {
                continue;
            }
            y += if groups.is_empty() {
                8.0
            } else {
                seen.sizes.group_gap
            };
            let (top, first) = (y, rows.len());
            y += text::GROUP.line_px() + 6.0;
            for (m, presence) in group.members {
                let own = me == Some(m.user_id);
                let status = if own {
                    seen.status.is_some()
                } else {
                    gelabber_client::status_line(
                        m.status_emoji.as_deref(),
                        m.status_text.as_deref(),
                    )
                    .is_some()
                };
                let (voice, live) = in_voice(s, detail, m.user_id, own.then_some(seen.seat));
                let voice = voice_line(voice.as_ref().map(|(name, _, _)| name.as_str()), live);
                let color = egui::Color32::PLACEHOLDER;
                let h = RowText::new(ui, status, voice, text_width(seen.width), color)
                    .row_h(seen.sizes);
                rows.push(Row {
                    user: m.user_id,
                    member: listed.element_offset(m)?,
                    presence,
                    y,
                    h,
                });
                y += h + seen.sizes.row_gap;
            }
            groups.push(GroupRows {
                label: heading(group.heading),
                y: top,
                rows: first..rows.len(),
            });
        }
        let count = if access.is_some() {
            rows.len()
        } else {
            detail.members.len()
        };
        Some(Self {
            seen,
            count,
            header,
            groups,
            rows,
            end: y,
        })
    }

    /// The rows that touch `view`, top to bottom. While a screen reader
    /// follows the window it is all of them, and for the keyboard always the
    /// first, the last, and the focused one with its neighbours: Tab goes on
    /// from there and comes in at either end, wherever the list is scrolled.
    fn needed(&self, ctx: &egui::Context, view: Rangef) -> Vec<usize> {
        if ctx.has_accesskit_node(egui::accesskit_root_id()) {
            return (0..self.rows.len()).collect();
        }
        let first = self.rows.partition_point(|r| r.y + r.h < view.min);
        let end = self.rows.partition_point(|r| r.y <= view.max);
        let mut needed: Vec<usize> = (first..end).collect();
        needed.extend([0, self.rows.len().saturating_sub(1)]);
        if let Some(at) = self.focused(ctx) {
            needed.extend([at.saturating_sub(1), at, at + 1]);
        }
        needed.retain(|at| *at < self.rows.len());
        needed.sort_unstable();
        needed.dedup();
        needed
    }

    /// The row that has the focus.
    fn focused(&self, ctx: &egui::Context) -> Option<usize> {
        let focus = ctx.memory(|m| m.focused())?;
        let kept = Id::unique("member-rows-focus");
        let user = match ctx.data(|d| d.get_temp::<(Id, Option<Uuid>)>(kept)) {
            Some((id, user)) if id == focus => user,
            _ => {
                let mut rows = self.rows.iter();
                let user = rows
                    .find(|r| row_id(self.seen.server, r.user) == focus)
                    .map(|r| r.user);
                ctx.data_mut(|d| d.insert_temp(kept, (focus, user)));
                user
            }
        }?;
        self.rows.iter().position(|r| r.user == user)
    }
}

fn row_id(server: Uuid, user: Uuid) -> Id {
    Id::unique(("member-row", server, user))
}

fn heading(heading: MemberHeading) -> String {
    match heading {
        MemberHeading::Role(role) => role.name.clone(),
        MemberHeading::Bots => members::bots().to_owned(),
        MemberHeading::Presence(PresenceStatus::Idle) => members::card_away().to_owned(),
        MemberHeading::Presence(PresenceStatus::Offline) => {
            gelabber_i18n::common::offline().to_owned()
        }
        // Do not disturb is grouped with Online (`presenceGroup`).
        MemberHeading::Presence(PresenceStatus::Online | PresenceStatus::Dnd) => {
            gelabber_i18n::common::online().to_owned()
        }
    }
}

/// The voice channel's name, muted and deafened of `user`, and whether they
/// are live. `own`: my seat, for my own row.
fn in_voice(
    s: &State,
    detail: &ServerDetail,
    user: Uuid,
    own: Option<Seat>,
) -> (Option<(String, bool, bool)>, bool) {
    let server = detail.server.id;
    let seat = own.unwrap_or_else(|| {
        s.voice
            .get(&server)
            .and_then(|r| r.get(&user))
            .map(|o| (o.channel_id, o.muted, o.deafened))
    });
    let voice = seat.map(|(channel, muted, deafened)| {
        let channel = detail.channels.iter().find(|c| c.id == channel);
        let name = channel.map(|c| c.name().to_owned()).unwrap_or_default();
        (name, muted, deafened)
    });
    let live = s
        .live
        .get(&server)
        .is_some_and(|l| l.values().any(|users| users.contains(&user)));
    (voice, live)
}

/// The voice state's column at a row's right end, with the room beside it.
const STATE: f32 = 10.0 + icons::MD + 6.0;

/// The text column's width in a list `list_w` wide: the list's 10px
/// padding, then avatar (6 + 32 + 10) on the left and the voice state on
/// the right.
fn text_width(list_w: f32) -> f32 {
    list_w - 2.0 * 10.0 - (6.0 + 32.0 + 10.0) - STATE
}

/// The panel of `server`, on `channel`'s page or (`None`) the overview.
pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid, channel: Option<Uuid>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    crate::gradient::paint_sidebar(&painter, rect);
    edge_v(&painter, &theme, rect.left(), rect.top()..=rect.bottom());
    let list = Rect::from_min_max(pos2(rect.left() + 1.0, rect.top() + 52.0), rect.max);
    let sizes = crate::screens::settings::prefs::list_sizes(ui.ctx());
    let seat = crate::screens::voice::session::own_seat(app, server);
    let now = app.client.http().server_now();
    let data = app.client.with_state(|s| {
        let me = s.me();
        let seen = Seen {
            revision: s.revision(),
            server,
            channel,
            seat,
            status: me.and_then(|me| me.status_at(now)),
            width: list.width(),
            sizes,
            pixels_per_point: ui.pixels_per_point(),
            locale: gelabber_i18n::get(),
        };
        Some((Rows::of(ui, s, seen)?, me.map(|me| me.id)))
    });
    let Some((rows, me)) = data else {
        return;
    };

    // Heading: "Mitglieder" and the count.
    let title = Block::single(ui, members::panel_title(), text::TITLE_SM, c.text);
    // In the page's place the way back stands before it.
    let lead = if layout::right_full(ui.ctx()) {
        layout::HEADER_LEAD + 20.0
    } else {
        1.0 + 16.0
    };
    paint_mid(&painter, &title, rect.left() + lead, rect.top() + 25.5);
    let n = Block::single(ui, &rows.count.to_string(), text::META, c.muted);
    // Beside the call one is in, more people come in from here.
    let call = channel.map(|channel| (server, channel));
    let inside = call.is_some() && app.call.with_state(voice::session::joined) == call;
    let mut end = rect.right() - 16.0;
    if let Some((server, channel)) = call.filter(|_| inside) {
        let at = Rect::from_center_size(pos2(end - 12.0, rect.top() + 25.5), Vec2::splat(32.0));
        let label = gelabber_i18n::voice::ring_open();
        if ui.add(IconButton::new(Icon::Plus, label).at(at)).clicked() {
            voice::ring::open(ui.ctx(), app, server, channel);
        }
        end = at.left() - 4.0;
    }
    paint_mid(&painter, &n, end - n.width(), rect.top() + 25.5);
    hairline_h(
        &painter,
        &theme,
        rect.left() + 1.0..=rect.right(),
        rect.top() + 51.0,
    );

    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    // "Zugriff: {summary}" with the lock, wrapped, 14 above the groups.
    let header = rows.header.as_ref().map(|h| {
        let w = list.width() - 2.0 * 10.0 - 6.0 - 14.0 - 6.0;
        let block = Block::wrapped(&child, h, text::META, c.muted, w);
        (h, block)
    });
    let header_h = header.as_ref().map_or(0.0, |(_, b)| 14.0 + b.height());
    let content_h = header_h + rows.end + 10.0 * rows.groups.len().saturating_sub(1) as f32 + 16.0;
    egui::ScrollArea::vertical()
        .id_salt(("members-scroll", server))
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(list.width(), content_h), egui::Sense::hover());
            let left = area.left() + 10.0;
            let right = area.right() - 10.0;
            if let Some((h, block)) = &header {
                let y = area.top() + 14.0;
                let at = Rect::from_min_size(
                    pos2(left + 6.0, y),
                    Vec2::new(right - left - 6.0, block.height()),
                );
                let lock_top = y + (text::META.line_px() - 14.0) / 2.0;
                icons::paint(
                    ui.painter(),
                    Icon::Lock,
                    pos2(at.left(), lock_top),
                    14.0,
                    c.muted,
                );
                block.paint(ui.painter(), pos2(at.left() + 14.0 + 6.0, y));
                let mark = ui.interact(
                    at,
                    Id::unique(("member-access", server)),
                    egui::Sense::hover(),
                );
                crate::widgets::announce(&mark, egui::Role::Label, h);
            }
            let top = area.top() + header_h;
            let view = ui.clip_rect().y_range();
            let needed = rows.needed(ui.ctx(), Rangef::new(view.min - top, view.max - top));
            let entries = app.client.with_state(|s| {
                let entry = |at: &usize| Entry::of(ui, s, server, &rows.rows[*at], seat, now);
                needed.iter().map(entry).collect::<Vec<_>>()
            });
            let mut needed = needed.into_iter().zip(entries).peekable();
            for (gi, group) in rows.groups.iter().enumerate() {
                let y = top + group.y;
                let n = group.rows.len().to_string();
                let n = Block::single(ui, &n, text::META, c.muted);
                let room = right - left - 6.0 - 6.0 - n.width() - 6.0;
                let heading = line(ui, &group.label, text::GROUP, c.muted, room);
                heading.paint(ui.painter(), pos2(left + 6.0, y));
                n.paint(ui.painter(), pos2(left + 6.0 + heading.width() + 6.0, y));
                let at = Rect::from_min_size(
                    pos2(left + 6.0, y),
                    Vec2::new(heading.width() + 6.0 + n.width(), text::GROUP.line_px()),
                );
                let mark =
                    ui.interact(at, Id::unique(("member-group", server, gi)), Sense::hover());
                let said = format!("{}, {}", group.label, group.rows.len());
                crate::widgets::announce(&mark, egui::Role::Label, &said);
                while let Some((at, e)) = needed.next_if(|(at, _)| *at < group.rows.end) {
                    // Gone since the rows were made: the next frame has none.
                    let Some(e) = e else {
                        continue;
                    };
                    let place = &rows.rows[at];
                    let offline = e.presence == PresenceStatus::Offline && !e.bot;
                    let row = Rect::from_min_size(
                        pos2(left, top + place.y),
                        Vec2::new(right - left, place.h),
                    );
                    let response = common::click(ui, row, row_id(server, e.id));
                    // Tab and a screen reader bring their row into view; a
                    // press is where the pointer is.
                    if response.gained_focus() && !ui.input(|i| i.pointer.any_pressed()) {
                        ui.scroll_to_rect(row, None);
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, e.label())
                    });
                    if response.clicked() {
                        super::overlays::open_member(ui.ctx(), server, e.id);
                    }
                    // The person menu (GEL-313).
                    if response.secondary_clicked() || super::row_menu::menu_key(ui, &response) {
                        let person = super::person_menu::Person::new(
                            e.id,
                            e.name.clone(),
                            super::person_menu::Surface::MemberList,
                        )
                        .in_server(Some(server));
                        let owner = super::row_menu::Owner::Person(Box::new(person));
                        super::row_menu::open(ui.ctx(), owner, row, Some(response.id));
                    }
                    // A row out of view, there for the keyboard or a screen
                    // reader, is neither laid out nor painted.
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let voice = e.voice.as_ref().map(|(name, _, _)| name.as_str());
                    let text = RowText::new(
                        ui,
                        e.status.is_some(),
                        voice_line(voice, e.live),
                        text_width(list.width()),
                        c.muted,
                    );
                    // Text that is as tall as another font makes it.
                    if text.row_h(sizes) != place.h {
                        Rows::forget(ui.ctx());
                    }
                    let response = response.on_hover_text(format!("{}, @{}", e.shown, e.username));
                    let fill = row_fill_held(
                        &response,
                        false,
                        super::row_menu::is_open_for(ui.ctx(), e.id),
                    );
                    common::fill(ui.painter(), row, theme.radius.sm, fill);
                    let under = c.panel.blend(fill);
                    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                        crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
                    }
                    let avatar = Rect::from_min_size(
                        pos2(row.left() + 6.0, row.center().y - 16.0),
                        Vec2::splat(32.0),
                    );
                    let opacity = if offline { 0.55 } else { 1.0 };
                    let frame = e.frame.map(|f| f.faded(opacity));
                    framed(ui, avatar, frame, c.bg, || {
                        common::avatar(
                            ui,
                            app.images,
                            avatar,
                            Some(e.id),
                            &e.name,
                            e.avatar.as_deref(),
                            13.0,
                            opacity,
                            under,
                        );
                    });
                    if !e.bot {
                        common::presence_dot(
                            ui.painter(),
                            &theme,
                            avatar,
                            common::presence(e.presence),
                        );
                    }
                    let text_left = avatar.right() + 10.0;
                    let text_right = row.right() - STATE;
                    let mut ty = row.center().y - text.lines_h / 2.0;
                    // Offline names keep the font, not the colour (GEL-82).
                    let styled = crate::name::Name::new(
                        ui,
                        &if offline {
                            e.style.clone().offline()
                        } else {
                            e.style.clone()
                        },
                        text::BODY.weight(600.0),
                    );
                    let own = me == Some(e.id);
                    // "Du" or "Deaktiviert" in the name's line.
                    let mark = own
                        .then(members::row_you)
                        .or_else(|| e.deactivated.then(members::deactivated));
                    let du = mark.map(|mark| Block::single(ui, mark, text::META, c.muted));
                    let du_w = du.as_ref().map_or(0.0, |du| 6.0 + du.width());
                    // `.member-owner`: 4px gap, 14px.
                    let marks_w = styled.marks_width();
                    let bot = BotLabel::of(ui, e.bot);
                    let bot_w = bot_label::width(bot.as_ref());
                    let tag = e.style.tag.as_ref().map(|t| Chip::new(ui, t, chip::LINE));
                    let tag_w = tag.as_ref().map_or(0.0, |t| 6.0 + t.width());
                    let crown_w = if e.owner { 4.0 + 14.0 } else { 0.0 };
                    let clock_w = if e.timeout.is_some() { 4.0 + 14.0 } else { 0.0 };
                    let name = styled.line(
                        ui,
                        &e.shown,
                        if offline { c.muted } else { c.text },
                        text_right - text_left - du_w - marks_w - bot_w - tag_w - crown_w - clock_w,
                    );
                    name.paint(ui.painter(), pos2(text_left, ty));
                    let mut nx = text_left + name.width();
                    let mid = ty + text::BODY.line_px() / 2.0;
                    nx += styled.paint_marks(ui, Id::unique(("member-name", e.id)), nx, mid);
                    if let Some(bot) = &bot {
                        bot.paint(ui, pos2(nx, mid));
                        nx += bot_w;
                    }
                    if let Some(tag) = tag {
                        // Hover only: a click there is the row's, whose
                        // label names the tag, and opens the listing in
                        // place of the profile.
                        let id = Id::unique(("member-tag", server, e.id));
                        let chip = tag.show(ui, id, pos2(nx + 6.0, mid), Sense::hover());
                        if chip.contains_pointer() && response.clicked_by(PointerButton::Primary) {
                            super::overlays::open_listing(ui.ctx(), tag.server());
                        }
                        nx += tag_w;
                    }
                    if e.owner {
                        let crown =
                            Rect::from_min_size(pos2(nx + 4.0, mid - 7.0), Vec2::splat(14.0));
                        icons::paint(ui.painter(), Icon::Crown, crown.min, icons::SM, c.warning);
                        let _ = ui
                            .interact(
                                crown,
                                Id::unique(("member-owner", e.id)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(roles::owner());
                        nx += crown_w;
                    }
                    if let Some(end) = e.timeout {
                        let clock =
                            Rect::from_min_size(pos2(nx + 4.0, mid - 7.0), Vec2::splat(14.0));
                        icons::paint(ui.painter(), Icon::Clock, clock.min, icons::SM, c.danger);
                        let mark = crate::timeout::mark(end);
                        let hover = ui
                            .interact(
                                clock,
                                Id::unique(("member-timeout", e.id)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(&mark);
                        crate::widgets::announce(&hover, egui::Role::Image, &mark);
                        nx += clock_w;
                    }
                    if let Some(du) = du {
                        let top = baseline_top(text::BODY, ty, text::META);
                        du.paint(ui.painter(), pos2(nx + 6.0, top));
                    }
                    ty += text::BODY.line_px();
                    if let Some(status) = &e.status {
                        ty += 2.0;
                        let block = line(ui, status, text::META, c.muted, text_right - text_left);
                        block.paint(ui.painter(), pos2(text_left, ty));
                        ty += text::META.line_px();
                    }
                    if let Some(voice) = &text.voice {
                        ty += 2.0;
                        voice.paint(ui.painter(), pos2(text_left, ty));
                    }
                    // One mark, the one that matters most: who does not hear,
                    // who does not speak, who is in the room. That someone is
                    // live says the line under the name.
                    if let Some((channel, muted, deafened)) = &e.voice {
                        let at = Rect::from_center_size(
                            pos2(row.right() - 6.0 - icons::MD / 2.0, row.center().y),
                            Vec2::splat(icons::MD),
                        );
                        let (icon, hint) = if *deafened {
                            let hint = members::row_deafened_in(channel);
                            (Icon::HeadsetOff, hint)
                        } else if *muted {
                            (Icon::MicOff, members::row_muted_in(channel))
                        } else {
                            (Icon::Speaker, members::row_in_channel(channel))
                        };
                        icons::paint(ui.painter(), icon, at.min, icons::MD, c.muted);
                        let mark =
                            ui.interact(at, Id::unique(("member-voice", e.id)), Sense::hover());
                        crate::widgets::announce(&mark, egui::Role::Image, &hint);
                        let _ = mark.on_hover_text(hint);
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{RowText, text, text_width, voice_line};
    use crate::theme::layout::COMFORTABLE;

    /// GEL-269: pointing at a row shows the member's username.
    #[test]
    fn a_rows_tooltip_says_the_username() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-username");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Lena, Inhaber");
        harness.get_by_label("Profil von Lena, Inhaber").hover();
        wait_for(&mut harness, "the tooltip", |h| {
            h.query_by_label_contains("@lena").is_some()
        });
    }

    /// GEL-287: a deactivated member's row says so after the name, and
    /// its accessible name too; the others' do not.
    #[test]
    fn a_deactivated_member_is_marked() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::screens::auth::tests::painted;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-deactivated");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-00000000007d", "name": "Kai", "username": "kai",
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "role": "member", "role_ids": [], "deactivated": true, "bot": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai, Deaktiviert");
        assert!(painted(&harness, "Deaktiviert"));
        harness.get_by_label("Profil von Lena, Inhaber");
        assert_eq!(
            harness.query_all_by_label_contains("Deaktiviert").count(),
            1
        );
    }

    /// GEL-292: a bot has no presence. It stands in its own group, and its
    /// row says what it is.
    #[test]
    fn a_bot_is_listed_apart() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        let _config = crate::platform::paths::testing::TempConfig::new("members-bot");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-0000000000b9", "name": "Wetter",
                    "username": "bot", "bot": true,
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "role": "member", "role_ids": [], "deactivated": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Wetter, Bot");
        use egui_kittest::kittest::Queryable;
        harness.get_by_label("Bots, 1");
    }

    /// GEL-111: a member's status line has its emoji in front.
    #[test]
    fn a_members_status_shows_its_emoji() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label, workspace};
        use crate::screens::auth::tests::painted;
        let _config = crate::platform::paths::testing::TempConfig::new("members-emoji");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-00000000007d", "name": "Kai", "username": "kai",
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": "Urlaub", "status_emoji": "🌴", "accent_color": null,
                    "avatar_decoration": null, "role": "member", "role_ids": [], "deactivated": false, "bot": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        wait_for(&mut harness, "the status line", |h| painted(h, "🌴 Urlaub"));
    }

    /// GEL-82: a member's highest role with an icon puts it after the
    /// name, read as the role's name; a member without one has none.
    #[test]
    fn a_role_icon_reads_as_its_role() {
        use crate::app::testkit::{
            EPOCH, FakeApi, HOME, LENA, MODERATION, STAMMGAESTE, launcher, wait_for_label,
            workspace,
        };
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-role-icon");
        let api = FakeApi::with_gateway(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                reply.body["roles"][0]["icon"] = "🛡️".into();
                reply.body["roles"][1]["icon"] = "⭐".into();
                reply.body["roles"][1]["color2"] = "teal".into();
                let members = reply.body["members"].as_array_mut()?;
                members[0]["role_ids"] = serde_json::json!([STAMMGAESTE, MODERATION]);
                // Offline: a plain name, no icon.
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-000000000038", "name": "Jonas",
                    "username": "jonas", "deactivated": false, "bot": false, "avatar_url": null,
                    "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": [MODERATION], "name_font": "italic"
                }));
            }
            Some(reply)
        });
        api.gateway.push(serde_json::json!({
            "op": "p", "s": HOME, "ep": EPOCH, "snap": [{"u": LENA, "st": "o"}]
        }));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Jonas");
        // Lena is online: Moderation ranks above Stammgäste, so its icon,
        // not both. Jonas is offline: none.
        wait_for_label(&mut harness, "Moderation");
        assert!(harness.query_by_label("Stammgäste").is_none());
        assert_eq!(harness.query_all_by_label("Moderation").count(), 1);
    }

    /// GEL-113: a member whose timeout runs carries the clock, named by
    /// its end; one whose timeout ended does not.
    #[test]
    fn a_timeout_is_marked() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-timeout");
        let now = chrono::Utc::now();
        let (running, ended) = (
            now + chrono::Duration::hours(1),
            now - chrono::Duration::hours(1),
        );
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let member = |id: &str, name: &str, until: chrono::DateTime<chrono::Utc>| {
                    serde_json::json!({
                        "user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": [], "timeout_until": until
                    })
                };
                let members = reply.body["members"].as_array_mut()?;
                members.push(member(
                    "00000000-0000-4000-8000-00000000007c",
                    "Jonas",
                    running,
                ));
                members.push(member("00000000-0000-4000-8000-00000000007d", "Kai", ended));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        let mark = |end| {
            format!(
                "Auszeit bis {}",
                crate::screens::chat::time::format_when(end, chrono::Utc::now())
            )
        };
        wait_for_label(&mut harness, &mark(running));
        assert_eq!(
            harness.query_all_by_label_contains("Auszeit bis").count(),
            1
        );
    }

    /// GEL-99: a limited channel lists only who sees it, under what it is
    /// limited to; an open channel and the overview list everyone.
    #[test]
    fn a_limited_channel_lists_who_sees_it() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, MODERATION, SPIELE, launcher, wait_for_label, workspace,
        };
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-limited");
        let api = FakeApi::start(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut().expect("members");
                for (user, name, roles) in [
                    (
                        "00000000-0000-4000-8000-000000000038",
                        "Jonas",
                        serde_json::json!([MODERATION]),
                    ),
                    (
                        "00000000-0000-4000-8000-000000000039",
                        "Ada",
                        serde_json::json!([]),
                    ),
                ] {
                    members.push(serde_json::json!({
                        "user_id": user, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": roles
                    }));
                }
            }
            Some(reply)
        });
        let header = "Zugriff: Moderation, Stammgäste";
        let mut limited = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        wait_for_label(&mut limited, "Profil von Jonas");
        limited.get_by_label(header);
        limited.get_by_label("Profil von Lena, Inhaber");
        assert!(limited.query_by_label("Profil von Ada").is_none());
        drop(limited);
        for page in [format!("/s/{HOME}/c/{ALLGEMEIN}"), format!("/s/{HOME}")] {
            let mut open = launcher(&api, &page);
            wait_for_label(&mut open, "Profil von Ada");
            assert!(open.query_by_label(header).is_none(), "{page}");
        }
    }

    /// GEL-111: each row's dot shows the member's own presence, also where
    /// the group says otherwise: do not disturb is listed under Online. A
    /// frame around the avatar leaves the dot in sight (GEL-335).
    #[test]
    fn a_rows_dot_shows_the_members_own_presence() {
        use crate::app::testkit::{
            EPOCH, FakeApi, HOME, LENA, drawn_dots, launcher, wait_for_label, wait_until, workspace,
        };
        use crate::widgets::Presence;
        use egui_kittest::kittest::Queryable;
        const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
        const MIA: &str = "00000000-0000-4000-8000-00000000007d";
        const KAI: &str = "00000000-0000-4000-8000-00000000007e";
        let _config = crate::platform::paths::testing::TempConfig::new("members-dots");
        let api = FakeApi::with_gateway(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut()?;
                for (user, name, frame) in [
                    (JONAS, "Jonas", "ring"),
                    (MIA, "Mia", "stars"),
                    (KAI, "Kai", "rainbow"),
                ] {
                    members.push(serde_json::json!({
                        "user_id": user, "name": name, "username": name.to_lowercase(),
                        "deactivated": false, "bot": false, "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": "#ff5500", "avatar_decoration": frame, "role": "member",
                        "role_ids": []
                    }));
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        api.gateway.push(serde_json::json!({
            "op": "p", "s": HOME, "ep": EPOCH, "snap": [
                {"u": LENA, "st": "o"}, {"u": JONAS, "st": "d"}, {"u": MIA, "st": "i"}
            ]
        }));
        wait_until(&mut harness, "the presence", |h| {
            let home = HOME.parse().expect("an id");
            let app = h.state_mut().app().expect("the app");
            app.client()
                .with_state(|s| s.presence.get(&home).is_some_and(|m| m.len() == 3))
        });
        let rows = [
            "Profil von Lena, Inhaber",
            "Profil von Jonas",
            "Profil von Mia",
            "Profil von Kai",
        ];
        let dots = drawn_dots(&mut harness, |h| {
            rows.iter()
                .map(|label| {
                    let row = h.get_by_label(label).rect();
                    egui::Rect::from_min_size(
                        egui::pos2(row.left() + 6.0, row.center().y - 16.0),
                        egui::Vec2::splat(32.0),
                    )
                })
                .collect()
        });
        assert_eq!(
            dots,
            [
                Some(Presence::Online),
                Some(Presence::Dnd),
                Some(Presence::Away),
                Some(Presence::Offline),
            ]
        );
    }

    /// The app on the server's overview with 80 more members, drawn frame by
    /// frame without a screen reader, which the test harness always is.
    struct Long {
        api: crate::app::testkit::FakeApi,
        ctx: egui::Context,
        app: crate::app::GelabberApp,
        time: f64,
    }

    impl Long {
        const MORE: u32 = 80;

        fn open() -> Self {
            use crate::app::testkit::{FakeApi, HOME, add_members, workspace};
            let api = FakeApi::with_gateway(true, |method, path, _| {
                let mut reply = workspace(method, path)?;
                if path == format!("/servers/{HOME}") {
                    let names: Vec<_> = (0..Self::MORE).map(|n| format!("Person {n:02}")).collect();
                    let people = (0..)
                        .map(Self::person)
                        .zip(names.iter().map(String::as_str));
                    add_members(&mut reply.body, people);
                }
                Some(reply)
            });
            Self::on(api)
        }

        fn on(api: crate::app::testkit::FakeApi) -> Self {
            use crate::app::testkit::{HOME, eventually};
            let ctx = egui::Context::default();
            let client = gelabber_client::Client::new(&api.origin).unwrap();
            let route = Some(format!("/s/{HOME}"));
            let app = crate::app::GelabberApp::with_context(&ctx, client.clone(), route);
            client.restore_session();
            let mut long = Self {
                api,
                ctx,
                app,
                time: 0.0,
            };
            eventually("the member list", || {
                long.frame(vec![]);
                !long.built().is_empty()
            });
            long.settle();
            long
        }

        fn person(n: u32) -> uuid::Uuid {
            uuid::Uuid::from_u128(0x5000 + u128::from(n))
        }

        fn row(n: u32) -> egui::Id {
            super::row_id(crate::app::testkit::HOME.parse().unwrap(), Self::person(n))
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
            self.time += 1.0 / 60.0;
            let size = egui::vec2(1280.0, 800.0);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(self.time),
                focused: true,
                events,
                ..Default::default()
            };
            let mut window = eframe::Frame::_new_kittest();
            let app = &mut self.app;
            let mut out = (self.ctx).run_ui(input, |ui| eframe::App::ui(app, ui, &mut window));
            out.textures_delta.clear();
            out.shapes
        }

        /// Whether `n`'s row lies in the list's view.
        fn in_view(&self, n: u32) -> bool {
            let row = self.ctx.read_response(Self::row(n)).map(|r| r.rect);
            row.is_some_and(|row| row.top() >= 52.0 && row.bottom() <= 800.0)
        }

        fn settle(&mut self) {
            for _ in 0..40 {
                self.frame(vec![]);
            }
        }

        fn tab(&mut self, back: bool) {
            let modifiers = if back {
                egui::Modifiers::SHIFT
            } else {
                egui::Modifiers::NONE
            };
            self.frame(vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            self.frame(vec![]);
        }

        fn scroll(&mut self, by: f32) {
            self.frame(vec![
                egui::Event::PointerMoved(egui::pos2(1180.0, 400.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, by),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                    source: egui::MouseWheelSource::Unknown,
                },
            ]);
            self.settle();
        }

        fn focused(&self) -> Option<egui::Id> {
            self.ctx.memory(|m| m.focused())
        }

        /// Who has a row in the last frame.
        fn built(&self) -> Vec<u32> {
            (0..Self::MORE)
                .filter(|n| self.ctx.read_response(Self::row(*n)).is_some())
                .collect()
        }
    }

    /// A frame builds the rows in view, not one for everyone on the server:
    /// that took most of the time of a redraw on a big one (GEL-1046).
    #[test]
    fn a_frame_builds_only_the_rows_in_view() {
        let _config = crate::platform::paths::testing::TempConfig::new("members-in-view");
        let mut long = Long::open();
        let built = long.built();
        assert!(built.contains(&0), "{built:?}");
        assert!(built.len() < 30, "{built:?}");
        // A screen reader still gets everyone.
        long.ctx.enable_accesskit();
        long.settle();
        assert_eq!(long.built().len(), Long::MORE as usize);
    }

    /// Tab walks the whole list, also through what is not in view, and comes
    /// back in at its end.
    #[test]
    fn tab_reaches_every_member() {
        let _config = crate::platform::paths::testing::TempConfig::new("members-tab");
        let mut long = Long::open();
        long.ctx.memory_mut(|m| m.request_focus(Long::row(0)));
        long.settle();
        for n in 1..Long::MORE {
            long.tab(false);
            assert_eq!(long.focused(), Some(Long::row(n)), "Person {n}");
        }
        long.settle();
        assert!(long.in_view(Long::MORE - 1), "Tab scrolls the list");
        long.tab(false);
        assert_ne!(long.focused(), Some(Long::row(Long::MORE - 1)));
        long.tab(true);
        assert_eq!(long.focused(), Some(Long::row(Long::MORE - 1)));
        // Scrolled out of view, its row keeps the focus.
        long.settle();
        long.scroll(1e5);
        assert!(long.in_view(0) && !long.in_view(Long::MORE - 1));
        assert_eq!(long.focused(), Some(Long::row(Long::MORE - 1)));
        long.tab(true);
        assert_eq!(long.focused(), Some(Long::row(Long::MORE - 2)));
    }

    /// The kept order follows the store: someone who comes online moves
    /// up.
    #[test]
    fn a_change_reaches_the_kept_list() {
        use crate::app::testkit::{EPOCH, HOME, LENA, eventually};
        let _config = crate::platform::paths::testing::TempConfig::new("members-change");
        let mut long = Long::open();
        assert!(!long.built().contains(&60));
        let y = |long: &Long, n| long.ctx.read_response(Long::row(n)).map(|r| r.rect.top());
        let first = y(&long, 0).expect("in view");
        long.api.gateway.push(serde_json::json!({
            "op": "p", "s": HOME, "ep": EPOCH, "snap": [
                {"u": LENA, "st": "o"}, {"u": Long::person(60), "st": "o"}
            ]
        }));
        eventually("the one online on top", || {
            long.frame(vec![]);
            y(&long, 60).is_some_and(|y| y < first + 1.0)
        });
        // egui answers with a widget's place in the frame before.
        long.frame(vec![]);
        assert!(y(&long, 0).expect("in view") > first);
    }

    /// Whatever changes in whatever order, the kept rows draw what rows made
    /// anew would: people who come, go, move between roles and voice
    /// channels while the list is scrolled, other row sizes and fonts.
    #[test]
    fn the_kept_list_draws_what_a_new_one_would() {
        use crate::app::testkit::{EPOCH, FakeApi, HOME, add_members, roles, workspace};
        use crate::screens::settings::prefs::{self, Density};
        use crate::theme::Theme;
        use serde_json::json;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};
        // Any fixed order will do (xorshift).
        fn next(seed: &mut u64) -> u32 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            (*seed >> 32) as u32
        }
        const ROOM: &str = "00000000-0000-4000-8000-0000000000c2";
        let _config = crate::platform::paths::testing::TempConfig::new("members-kept");
        let detail = Arc::new(AtomicU64::new(1));
        let served = detail.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let mut seed = served.load(Ordering::SeqCst);
                let all: Vec<_> = roles()
                    .as_array()?
                    .iter()
                    .map(|r| r["id"].clone())
                    .collect();
                let here: Vec<_> = (0..Long::MORE)
                    .filter(|_| !next(&mut seed).is_multiple_of(8))
                    .collect();
                let names: Vec<_> = (here.iter())
                    .map(|n| format!("Person {}", next(&mut seed) % 100 + n))
                    .collect();
                let people = here.iter().map(|n| Long::person(*n));
                add_members(
                    &mut reply.body,
                    people.zip(names.iter().map(String::as_str)),
                );
                for role in reply.body["roles"].as_array_mut()? {
                    role["hoist"] = json!(next(&mut seed).is_multiple_of(2));
                }
                reply.body["channels"][1]["name"] = json!(
                    ["Kino", "Lernen in der grossen Bibliothek hinten"]
                        [next(&mut seed) as usize % 2]
                );
                for member in reply.body["members"].as_array_mut()? {
                    let role = next(&mut seed) as usize % 4;
                    member["role_ids"] = all.get(role).map_or(json!([]), |role| json!([role]));
                    if next(&mut seed).is_multiple_of(4) {
                        member["status_text"] = json!("Gerade beim Kochen");
                    }
                }
            }
            Some(reply)
        });
        let mut long = Long::on(api);
        let mut seed = 0x9E37_79B9_7F4A_7C15;
        for step in 0..60 {
            let n = next(&mut seed);
            let some = |seed: &mut u64| -> Vec<_> {
                let here = (0..Long::MORE).filter(|_| next(seed).is_multiple_of(4));
                here.map(Long::person).collect()
            };
            match n % 8 {
                0 | 1 => {
                    let here = some(&mut seed);
                    let state = |i: usize| ["o", "i", "d"][i % 3];
                    let here = here.iter().enumerate();
                    let snap: Vec<_> = here.map(|(i, u)| json!({"u": u, "st": state(i)})).collect();
                    let frame = json!({"op": "p", "s": HOME, "ep": EPOCH, "snap": snap});
                    long.api.gateway.push(frame);
                }
                2 => {
                    let snap = some(&mut seed);
                    let snap: Vec<_> = snap.iter().map(|u| json!({"u": u, "c": ROOM})).collect();
                    let frame = json!({"op": "sig", "t": "r", "s": HOME, "snap": snap});
                    long.api.gateway.push(frame);
                }
                3 => {
                    detail.store(u64::from(n) + 1, Ordering::SeqCst);
                    long.api.gateway.push(json!({"op": "gap", "s": HOME}));
                }
                4 | 5 => long.scroll([-700.0, -90.0, 250.0, 1e5][n as usize / 8 % 4]),
                6 => {
                    let density = Density::ALL[n as usize / 8 % 3];
                    prefs::update(&long.ctx, |p| p.density = density);
                }
                _ => {
                    let mut theme = Theme::dark();
                    if (n / 8).is_multiple_of(2) {
                        theme.definition.style = crate::theme::Style::Terminal;
                    }
                    crate::theme::set(&long.ctx, theme);
                }
            }
            // The answers come from other threads.
            for _ in 0..10 {
                long.frame(vec![]);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            loop {
                long.settle();
                let revision = |long: &Long| long.app.client().with_state(|s| s.revision());
                let before = revision(&long);
                let kept = long.frame(vec![]);
                // Rows given up again and again would keep the window awake.
                let rows = |d: &egui::util::IdTypeMap| {
                    d.get_temp::<Arc<super::Rows>>(super::Rows::kept_id())
                };
                let still = long.ctx.data(|d| rows(d)).is_some();
                super::Rows::forget(&long.ctx);
                let new = long.frame(vec![]);
                if revision(&long) == before {
                    assert!(still, "step {step}, change {}: made anew for ever", n % 8);
                    assert!(kept == new, "step {step}, change {}", n % 8);
                    break;
                }
            }
        }
    }

    /// GEL-63: in a narrow member list a long voice line wraps, and its
    /// row grows with it instead of running into the next one.
    #[test]
    fn a_wrapped_voice_line_makes_its_row_taller() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let out = Rc::clone(&seen);
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            let mut out = out.borrow_mut();
            out.clear();
            for live in [false, true] {
                for list_w in [200.0, 360.0] {
                    let text = RowText::new(
                        ui,
                        true,
                        voice_line(Some("Lernen 1 a bubensahne"), live),
                        text_width(list_w),
                        ui.visuals().text_color(),
                    );
                    let rows = text.voice.as_ref().map_or(0, |v| v.rows());
                    let voice_h = text.voice.as_ref().map_or(0.0, |v| v.height());
                    out.push((live, list_w, rows, voice_h, text.row_h(COMFORTABLE)));
                }
            }
        });
        harness.run_steps(2);
        let seen = seen.borrow();
        let narrow_live = seen.iter().find(|s| s.0 && s.1 == 200.0).expect("narrow");
        let wide_live = seen.iter().find(|s| s.0 && s.1 == 360.0).expect("wide");
        assert!(
            narrow_live.2 > 1,
            "the voice line wraps when narrow: {seen:?}"
        );
        assert!(
            narrow_live.4 > wide_live.4,
            "the narrow row grows with its wrapped line: {seen:?}"
        );
        for &(_, _, _, voice_h, row_h) in seen.iter() {
            // Name, status and voice line fit between the row's 4px edges.
            assert!(
                4.0 + 21.0 + 2.0 + text::META.line_px() + 2.0 + voice_h + 4.0 <= row_h + 0.01,
                "a row holds its lines: {seen:?}"
            );
        }
    }
}
