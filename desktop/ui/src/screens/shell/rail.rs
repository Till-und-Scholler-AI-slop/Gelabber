//! The server rail: direct messages and the inbox on top, and under them
//! one list that scrolls as a whole (GEL-909): the people with an unread
//! direct message, a tile per server, "Server hinzufügen" and "Entdecken"
//! (GEL-74). A tile has the edge pill for unread, and at most one mark: a
//! Live, else its mentions, else the faces of who is in its call. The bands
//! at the list's edges lead to a mention or a Live out of view (GEL-173).
//! The servers can be ordered (`order`, GEL-189) and grouped in folders
//! (`folders`, GEL-192).

mod closed;
pub(super) mod folder_dialog;
mod folders;
pub(super) mod order;

use egui::{Color32, CornerRadius, Id, Rect, Ui, Vec2, pos2};
use gelabber_client::store::RailCallLine;
use gelabber_client::{Channel, ChannelKind};
use gelabber_i18n::shell;
use uuid::Uuid;

use self::folders::{Folder, Row};
use super::arranging;
use super::common;
use super::overlays::shortcut_sheet;
use super::row_menu::{self, Owner};
use super::state;
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::initials::{tile_initials, tile_tone};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, motion};
use crate::widgets::count_badge;
use crate::widgets::tooltip::{Lead, Side, Tooltip};

const TILE: f32 = 44.0;
/// So many people with an unread message at most; the DM button counts the
/// rest.
const RAIL_DMS_MAX: usize = 5;
/// So many whole servers a short rail still shows before people.
const SERVERS_MIN: usize = 2;
/// The padding above and below the servers, and the people.
const LIST_PAD: f32 = 8.0;
/// The 52px line of the DM button and the inbox button's row under it, 40px
/// and 4px below: the list starts this far down.
const HEADER: f32 = 52.0 + 44.0;
/// The icon of the DM, inbox, add and discover buttons.
const RAIL_ICON: f32 = 22.0;

/// The rail's rows: a tile, and the gap of "Abstände" (GEL-236) shared above
/// and below it.
#[derive(Clone, Copy, Debug)]
struct Grid {
    gap: f32,
}

impl Grid {
    fn of(ctx: &egui::Context) -> Self {
        Self {
            gap: crate::screens::settings::prefs::list_sizes(ctx).rail_gap,
        }
    }

    /// `rowPx`: one row.
    fn height(self) -> f32 {
        TILE + self.gap
    }

    /// How far under the top of the scrolled content the row `index` starts.
    fn top(self, index: usize) -> f32 {
        LIST_PAD + self.height() * index as f32
    }

    /// The same of its tile.
    fn tile_top(self, index: usize) -> f32 {
        self.top(index) + self.gap / 2.0
    }

    /// The tile of the row `index` in the list's content `area`.
    fn tile(self, area: Rect, index: usize) -> Rect {
        self.tile_at(self.tile_top(index))
            .translate(area.min.to_vec2())
    }

    /// The tile that starts at `top` of the content.
    fn tile_at(self, top: f32) -> Rect {
        Rect::from_min_size(pos2(10.0, top), Vec2::splat(TILE))
    }

    /// The scrolled content with `count` rows.
    fn content(self, count: usize) -> f32 {
        self.top(count) + LIST_PAD
    }

    /// How many people fit over [`SERVERS_MIN`] whole servers in a list
    /// `height` high.
    fn people(self, height: f32) -> usize {
        let servers = LIST_PAD + self.height() * SERVERS_MIN as f32;
        let left = height - servers - 2.0 * LIST_PAD - 1.0;
        ((left / self.height()).floor().max(0.0) as usize).min(RAIL_DMS_MAX)
    }
}

/// The one mark at a server's tile, the most urgent first.
#[derive(Clone, Debug, PartialEq)]
enum Mark {
    /// Someone there is live.
    Live,
    /// Unread mentions.
    Mentions(i64),
    /// Who is in one of its voice channels, three at most and none while
    /// their names are not known; `own` while this device is there too.
    Call { own: bool, faces: Vec<Face> },
}

/// Someone in a call, at the server's tile.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    user: Uuid,
    name: String,
    avatar: Option<String>,
}

/// So many faces fit at the edge of a tile.
const FACES_MAX: usize = 3;

/// What a screen reader hears of the DM button's count: what is unread,
/// then the requests that wait for an answer (GEL-242), each said apart
/// since the one number holds both.
fn dm_description(unread: gelabber_client::Badge, requests: i64) -> Option<String> {
    let requests = (requests > 0).then(|| gelabber_i18n::friends::pending_label(requests as u64));
    match (common::unread_label(unread), requests) {
        (Some(unread), Some(requests)) => Some(format!("{unread}, {requests}")),
        (unread, requests) => unread.or(requests),
    }
}

/// The mark of a server, or of a closed folder with several.
fn mark_of(servers: &[&Server]) -> Option<Mark> {
    if servers.iter().any(|server| server.live) {
        return Some(Mark::Live);
    }
    let mentions = servers.iter().map(|server| server.badge.count).sum();
    if mentions > 0 {
        return Some(Mark::Mentions(mentions));
    }
    let mut calls = servers.iter().filter(|server| server.called).peekable();
    calls.peek()?;
    let own = calls.clone().any(|server| server.own_call);
    let faces = calls.flat_map(|server| server.faces.iter().cloned());
    Some(Mark::Call {
        own,
        faces: faces.take(FACES_MAX).collect(),
    })
}

/// Where a server's tile leads (`RailTarget`, servers/lastChannel.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Overview,
    /// `name` is `None` until the server's channels are known.
    Channel {
        id: Uuid,
        name: Option<String>,
        kind: ChannelKind,
    },
}

/// `railTarget`: the overview on a first visit and while someone sits in
/// a voice channel; otherwise the channel last open. Once the server's
/// `channels` are known, a remembered channel that is gone leads to the
/// overview too.
fn rail_target(last: Option<Uuid>, in_voice: bool, channels: Option<&[Channel]>) -> Target {
    let Some(id) = last.filter(|_| !in_voice) else {
        return Target::Overview;
    };
    let Some(channels) = channels else {
        return Target::Channel {
            id,
            name: None,
            kind: ChannelKind::Text,
        };
    };
    match channels.iter().find(|c| c.id == id) {
        Some(channel) => Target::Channel {
            id,
            name: Some(channel.name().to_owned()),
            kind: channel.kind,
        },
        None => Target::Overview,
    }
}

/// Where a click on the tile leads, for a screen reader.
fn leads(target: &Target) -> Option<String> {
    Some(match target {
        Target::Overview => shell::rail_opens_overview().to_owned(),
        Target::Channel { name: None, .. } => return None,
        Target::Channel {
            name: Some(name),
            kind: ChannelKind::Voice,
            ..
        } => shell::rail_opens_voice(name),
        Target::Channel {
            name: Some(name),
            kind,
            ..
        } => shell::rail_opens_channel(&common::channel_tag(*kind, name)),
    })
}

/// What a screen reader hears of the calls while their lines are not known
/// (GEL-508), and that this device is there, which only this says.
fn calls_label(server: &Server) -> Option<&'static str> {
    if server.own_call {
        Some(shell::rail_own_label())
    } else if !server.calls.is_empty() {
        None
    } else if server.live {
        Some(shell::rail_live_label())
    } else {
        server.called.then(shell::rail_voice_label)
    }
}

/// What a mark showed last, and since when: a face or a Live that comes
/// while the rail is on screen, after the server's voice snapshot, slides in
/// once; one that is there at first, or comes with the snapshot, does not
/// (GEL-508).
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    /// The roster held the server's seats.
    loaded: bool,
    parts: Vec<(Uuid, Option<f64>)>,
}

/// A Live's part of [`Seen`].
const LIVE_PART: Uuid = Uuid::nil();

fn seen(previous: Option<&Seen>, loaded: bool, parts: &[Uuid], now: f64) -> Seen {
    let since = |part: &Uuid| {
        let was = previous?;
        match was.parts.iter().find(|(seen, _)| seen == part) {
            Some((_, since)) => *since,
            None => was.loaded.then_some(now),
        }
    };
    Seen {
        loaded,
        parts: parts.iter().map(|part| (*part, since(part))).collect(),
    }
}

/// How far a part of a mark has come in: 0 as it appears, then 1.
fn come_in(ctx: &egui::Context, seen: &Seen, part: Uuid, now: f64) -> f32 {
    let since = seen.parts.iter().find(|(id, _)| *id == part);
    let Some(since) = since.and_then(|(_, since)| *since) else {
        return 1.0;
    };
    let seconds = motion::time(ctx, motion::PANEL);
    let share = if seconds > 0.0 {
        ((now - since) as f32 / seconds).min(1.0)
    } else {
        1.0
    };
    if share < 1.0 {
        ctx.request_repaint();
    }
    crate::widgets::motion::ease_out(share)
}

/// One tooltip line of a call: "Lounge: Ada, Bo +2"; with a Live, who is
/// live first: "Jonas ist live in Sofa, mit Mira +2".
fn call_text(line: &RailCallLine) -> String {
    use crate::screens::voice::summary;
    let names = line.names.join(", ");
    let people = if line.names.is_empty() {
        (line.more > 0 || !line.live).then(|| shell::rail_call_count(line.more as u64))
    } else if line.more > 0 {
        Some(shell::rail_call_people_more(&names, line.more as u64))
    } else {
        Some(names)
    };
    if !line.live {
        return shell::rail_call(&line.channel, &people.unwrap_or_default());
    }
    if line.live_names.is_empty() && !line.you_live {
        return shell::rail_call_live(&line.channel, &people.unwrap_or_default());
    }
    let live: Vec<String> = line
        .you_live
        .then(summary::you_name)
        .into_iter()
        .chain(line.live_names.iter().cloned())
        .collect();
    let sentence =
        gelabber_i18n::voice::hint_in(&summary::live_sentence(&live, line.you_live), &line.channel);
    match people {
        Some(people) => shell::rail_call_live_with(&sentence, &people),
        None => sentence,
    }
}

/// A closed folder's tooltip line for what is unread.
fn unread_summary(badge: gelabber_client::Badge) -> Option<String> {
    match badge.count {
        1..=99 => Some(shell::rail_mentions(badge.count as u64)),
        100.. => Some(shell::rail_mentions_over99().to_owned()),
        _ => badge.dot.then(|| shell::rail_unread().to_owned()),
    }
}

/// `outOfView` (components/railEdges.ts): the tiles `flagged` above and
/// below the visible part of the list, as row indexes, the nearest first.
/// The servers start `start` down the list's content; `top` is how far it
/// is scrolled, `height` what it shows; a tile is
/// above once its middle has left at the top, below once its bottom edge is
/// cut: its count sits at the bottom corner (GEL-508).
fn out_of_view(
    grid: Grid,
    start: f32,
    count: usize,
    top: f32,
    height: f32,
    flagged: impl Fn(usize) -> bool,
) -> (Vec<usize>, Vec<usize>) {
    let (mut above, mut below) = (Vec::new(), Vec::new());
    if height <= 0.0 {
        return (above, below);
    }
    for index in (0..count).filter(|i| flagged(*i)) {
        let middle = start + grid.tile_top(index) + TILE / 2.0;
        let bottom = middle + TILE / 2.0;
        if middle < top {
            above.insert(0, index);
        } else if bottom > top + height {
            below.push(index);
        }
    }
    (above, below)
}

/// What one edge band holds: the rows of a Live's nearest server and of the
/// mentions' nearest server or closed folder with their summed count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Band {
    live: Option<usize>,
    mention: Option<(usize, i64)>,
}

impl Band {
    /// `.server-rail-edge`: 4px above and under, 4px between 18px buttons.
    fn height(self) -> f32 {
        match usize::from(self.live.is_some()) + usize::from(self.mention.is_some()) {
            0 => 0.0,
            n => 8.0 + 18.0 * n as f32 + 4.0 * (n - 1) as f32,
        }
    }
}

/// The bands drawn last frame, and the list's offset then; a button's
/// scroll under way, as its target row.
#[derive(Clone, Copy, Debug, Default)]
struct Bands {
    above: Band,
    below: Band,
    revealing: Option<usize>,
    top: f32,
    /// Frames the list has held still at `top`.
    still: u8,
    /// The server a button scrolled to, and how often it was asked again,
    /// until the list holds still with its tile in view.
    target: Option<(usize, u8)>,
}

/// What one server's tile shows and says.
struct Server {
    id: Uuid,
    name: String,
    icon: Option<String>,
    badge: gelabber_client::Badge,
    muted: bool,
    /// Someone is in one of its voice channels.
    called: bool,
    /// This device is.
    own_call: bool,
    faces: Vec<Face>,
    /// The roster has the server's seats: a marker after that is news.
    roster_loaded: bool,
    /// The tooltip's lines about its calls, each after its lead.
    calls: Vec<(Lead, String)>,
    /// "+1 weiterer Sprachkanal".
    more_calls: Option<String>,
    /// Someone there is live.
    live: bool,
    target: Target,
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, active: Option<Uuid>, dm_active: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, c.rail);
    crate::widgets::edge_v(
        &painter,
        &theme,
        rect.right() - 1.0,
        rect.top()..=rect.bottom(),
    );
    let now = chrono::Utc::now();
    let user = app.client.with_state(|s| s.me().map(|m| m.id));
    let memory = state::memory(ui.ctx(), user);

    // Home / DM button: 44×40 in the 52px header line.
    let home = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.top() + 6.0),
        Vec2::new(TILE, 40.0),
    );
    let grid = Grid::of(ui.ctx());
    let header = rect.top() + HEADER;
    let people = grid.people(rect.bottom() - header);
    // Unread DMs show as avatars under the button (GEL-65); it counts the
    // rest, and the requests that wait for an answer (GEL-242).
    let (unread_dms, dm_unread, requests, last_dm) = app.client.with_state(|s| {
        let unread: Vec<RailDm> = s
            .rail_dms(now, people)
            .into_iter()
            .filter_map(|(dm, count)| {
                let (name, avatar) = s.conversation_face(dm.id())?;
                Some(RailDm {
                    channel: dm.id(),
                    person: dm.as_dm().map(|dm| dm.peer.id),
                    name,
                    avatar,
                    count,
                })
            })
            .collect();
        let on_rail: Vec<Uuid> = unread.iter().map(|dm| dm.channel).collect();
        let last = memory.dm.filter(|id| s.is_conversation(*id));
        (
            unread,
            s.dms_badge(now, &on_rail),
            s.pending_requests(),
            last,
        )
    });
    let dm_badge = dm_unread
        + gelabber_client::Badge {
            count: requests,
            dot: false,
        };
    let home_id = Id::unique("rail-home");
    let response = common::click(ui, home, home_id).on_hover_text(shell::rail_dms());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, shell::rail_dms()));
    if let Some(description) = dm_description(dm_unread, requests) {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(description));
    }
    // Its menu marks every conversation read.
    if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
        row_menu::open(ui.ctx(), Owner::AllDms, home, Some(home_id));
    }
    let lit = response.hovered() || dm_active;
    if lit {
        common::fill(&painter, home, theme.radius.sm, c.hover);
    }
    common::focus_visible(ui, &response, home, theme.radius.sm);
    icons::paint_centered(
        &painter,
        Icon::Chat,
        home,
        RAIL_ICON,
        if lit { c.text } else { c.muted },
    );
    pill(
        ui,
        &painter,
        &theme,
        Id::unique("rail-home-pill"),
        rect.left(),
        home.center().y,
        dm_active,
        response.hovered(),
        dm_badge.count > 0 || dm_badge.dot,
    );
    if dm_badge.count > 0 {
        count_badge(
            &painter,
            ui,
            home.max + Vec2::splat(5.0),
            dm_badge.count.min(u32::MAX as i64) as u32,
            Some(c.rail),
        );
    }
    if response.clicked() {
        match last_dm {
            Some(id) => app.nav.navigate(&format!("/d/{id}")),
            None => app.nav.navigate("/d"),
        }
    }
    inbox_button(
        ui,
        &theme,
        Rect::from_min_size(pos2(home.left(), rect.top() + 52.0), home.size()),
    );

    // Servers: 8px padding; the footer follows the list.
    let own: Option<Uuid> = app
        .client
        .with_state(|s| s.servers.iter().map(|x| x.id).collect::<Vec<_>>())
        .into_iter()
        .find(|id| crate::screens::voice::session::own_seat(app, *id).is_some());
    let (servers, layout) = app.client.with_state(|s| {
        let servers = s
            .servers
            .iter()
            .map(|server| {
                let badge = s.server_badge(server.id, now);
                let muted = s.notification_settings.iter().any(|n| {
                    n.scope == gelabber_client::SettingScope::Server
                        && n.id == server.id
                        && n.muted
                        && n.muted_until.is_none_or(|until| until > now)
                });
                let calls = s.rail_calls(server.id);
                let faces = match s.detail(server.id) {
                    Some(detail) => calls
                        .iter()
                        .flat_map(|call| call.users.iter())
                        .filter_map(|user| detail.members.iter().find(|m| m.user_id == *user))
                        .take(FACES_MAX)
                        .map(|member| {
                            let shown = s.shown_member(member);
                            Face {
                                user: member.user_id,
                                name: shown.name.to_owned(),
                                avatar: shown.avatar_url.map(str::to_owned),
                            }
                        })
                        .collect(),
                    None => Vec::new(),
                };
                let (lines, more) = s.rail_call_lines(server.id, &calls);
                let texts: Vec<(Lead, String)> = lines
                    .iter()
                    .map(|line| {
                        let lead = if line.live { Lead::Live } else { Lead::Speaker };
                        (lead, call_text(line))
                    })
                    .collect();
                Server {
                    id: server.id,
                    name: server.name.clone(),
                    icon: server.icon_url.clone(),
                    badge,
                    muted,
                    called: !calls.is_empty(),
                    own_call: own == Some(server.id),
                    faces,
                    roster_loaded: s.voice.contains_key(&server.id),
                    calls: texts,
                    more_calls: (more > 0).then(|| shell::rail_more_calls(more as u64)),
                    live: calls.iter().any(|call| call.live),
                    target: rail_target(
                        memory.channels.get(&server.id).copied(),
                        !calls.is_empty(),
                        s.detail(server.id).map(|d| d.channels.as_slice()),
                    ),
                }
            })
            .collect::<Vec<_>>();
        (servers, s.rail_layout())
    });
    let account = user.unwrap_or_default();
    let rows = folders::rows(layout.clone(), &closed::of(ui.ctx(), account));
    let server_of = |id: Uuid| servers.iter().find(|server| server.id == id);
    let loaded = app.client.with_state(|s| s.servers_loaded);
    // A failed load shows its error on the page: the placeholders rest.
    let failed = !loaded && super::home::bootstrap_failed(ui.ctx(), app.client, loaded);
    // "Entdecken" under "Server hinzufügen", while there is a directory.
    let discover = crate::screens::discover::enabled(ui.ctx(), app) == Some(true);
    let carried = order::carried(ui);
    let count = if loaded { rows.len() } else { 3 };
    // Under an open folder at the end there is room for a tile that is
    // dragged out of it.
    let drop_room = match rows.last() {
        Some(Row::Server {
            folder: Some(_), ..
        }) if carried.is_some() => grid.height() / 2.0,
        _ => 0.0,
    };
    // The list's content: the people and a line under them, the servers,
    // then the two buttons on the servers' rows.
    let servers_at = if unread_dms.is_empty() {
        0.0
    } else {
        grid.content(unread_dms.len()) + 1.0
    };
    let buttons_at = servers_at + grid.content(count) - LIST_PAD + drop_room;
    let buttons = if discover { 2.0 } else { 1.0 };
    let content_h = buttons_at + buttons * grid.height() + LIST_PAD;
    let full = Rect::from_min_max(
        pos2(rect.left(), header),
        pos2(rect.right(), rect.bottom().max(header)),
    );
    // A mention or a Live on a server out of view (GEL-173): a band at that
    // edge takes its room from the list, so it lies on no tile. Last frame's bands, as the list is
    // laid out before it is known what it shows.
    let bands_id = Id::unique("rail-bands");
    let mut bands: Bands = ui.ctx().data(|d| d.get_temp(bands_id)).unwrap_or_default();
    if !loaded {
        bands = Bands::default();
    }
    // On a rail too short for a row beside them, the bands stand aside and
    // the list keeps what room there is: they would squeeze it to nothing,
    // go with what it showed, and come back, frame after frame.
    let fits = |b: &Bands| full.height() >= b.above.height() + b.below.height() + grid.height();
    let shown = if fits(&bands) {
        bands
    } else {
        Bands::default()
    };
    let list = Rect::from_min_max(
        pos2(full.left(), full.top() + shown.above.height()),
        pos2(full.right(), full.bottom() - shown.below.height()),
    );
    // The offset the list had under last frame's upper band: a band that
    // came or went moves the list's top, and it scrolls by as much, so its
    // tiles stay where they were; not while a button's scroll is under way.
    let shift_id = Id::unique("rail-band-shift");
    let shift: Option<f32> = ui.ctx().data_mut(|d| d.remove_temp(shift_id));
    let mut clicked: Option<(Uuid, Option<Uuid>)> = None;
    let by_mouse = !arranging::by_finger(ui);
    let row_of = |id: Uuid| {
        rows.iter()
            .position(|row| row.id() == id || row.stands_for(id))
    };
    let follow = order::follow(ui).and_then(row_of);
    let mut moved: Option<(Uuid, order::Move)> = None;
    let mut toggled: Option<Uuid> = None;
    // The server list is one Tab stop; ↑ and ↓ move between its tiles.
    let nav: Vec<common::NavRow> = rows
        .iter()
        .map(|row| common::NavRow {
            key: row.item(),
            items: vec![row.item()],
        })
        .collect();
    let preferred = active.and_then(row_of);
    let roved = if loaded {
        common::rove(ui, Id::unique("rail-list"), &nav, preferred)
    } else {
        common::Roved::default()
    };
    common::list_hint(
        ui,
        list,
        Id::unique("rail-list"),
        shell::channels_key_hint(),
    );
    // A click on a "Neue Erwähnung" pill: the row to scroll to.
    let reveal_id = Id::unique("rail-reveal");
    let reveal: Option<usize> = ui.ctx().data_mut(|d| d.remove_temp(reveal_id));
    // The upper band, before the list in Tab order; a click scrolls there.
    let jumped_above = loaded
        .then(|| {
            let area = Rect::from_min_max(full.min, pos2(full.right(), list.top()));
            band_buttons(ui, &theme, shown.above, true, area)
        })
        .flatten();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list);
    let mut area = egui::ScrollArea::vertical()
        .id_salt("rail-scroll")
        .max_height(list.height());
    if let Some(offset) = shift {
        area = area.vertical_scroll_offset(offset);
    }
    // The bar floats over the list: its gutter would cut the tiles' right
    // edge and their marks.
    let area =
        area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    let scrolled = crate::widgets::scroll::soft(&mut child, area, c.rail, 0.0, |ui| {
        let (whole, _) =
            ui.allocate_exact_size(Vec2::new(rect.width(), content_h), egui::Sense::hover());
        unread_dms_block(ui, app, &theme, whole, &unread_dms, home_id);
        let area = Rect::from_min_max(pos2(whole.left(), whole.top() + servers_at), whole.max);
        if !unread_dms.is_empty() {
            let middle = area.left() + 10.0 + TILE / 2.0;
            let across = middle - 14.0..=middle + 14.0;
            crate::widgets::hairline_h(ui.painter(), &theme, across, area.top() - 1.0);
        }
        let buttons = grid
            .tile_at(buttons_at + grid.gap / 2.0)
            .translate(whole.min.to_vec2());
        if !loaded {
            let still = failed || motion::reduced(ui.ctx());
            let alpha = if still {
                1.0
            } else {
                crate::widgets::motion::keep_moving(ui.ctx());
                let t = ui.input(|i| i.time) as f32;
                // `lr-placeholder-pulse`: 1 → .45, 1.4s alternate.
                let phase = (t / 1.4) % 2.0;
                let k = if phase < 1.0 { phase } else { 2.0 - phase };
                1.0 - 0.55 * (0.5 - 0.5 * (k * std::f32::consts::PI).cos())
            };
            for i in 0..3 {
                let tile = grid.tile(area, i);
                ui.painter().circle_filled(
                    tile.center(),
                    TILE / 2.0,
                    c.surface.gamma_multiply(alpha),
                );
            }
            add_button(ui, &theme, buttons);
            return;
        }
        // Where each tile is drawn: at the pointer, or on the way to its
        // place.
        let places = order::Places::of(&rows, grid, carried);
        let glide = arranging::glide(ui.ctx(), order::LIST, carried.is_some());
        let at_pointer = |drag: order::Drag| {
            let at = ui.ctx().pointer_latest_pos()?;
            let corner = at + drag.grab - area.min.to_vec2();
            Some(Rect::from_min_size(corner, Vec2::splat(TILE)))
        };
        let tiles: Vec<Rect> = rows
            .iter()
            .zip(&places.tops)
            .map(|(row, top)| {
                let held = carried.filter(|drag| drag.id == row.id());
                let (target, seconds) = match held.and_then(at_pointer) {
                    Some(held) => (held, 0.0),
                    None => (grid.tile_at(LIST_PAD + top + grid.gap / 2.0), glide),
                };
                let id = ("rail-tile", row.id());
                crate::widgets::motion::moved_rect(ui.ctx(), id, target, seconds)
                    .translate(area.min.to_vec2())
            })
            .collect();
        let room = order::room_in(ui);
        for (i, row) in rows.iter().enumerate() {
            if let Row::Folder {
                look,
                servers,
                open: true,
            } = row
                && carried.is_none_or(|drag| drag.id != look.id)
            {
                let held = |i: &usize| places.block.contains(i);
                let inside = (i + 1..rows.len().min(i + 1 + servers.len()))
                    .filter(|i| !held(i))
                    .map(|i| tiles[i].bottom());
                let mut bottom = inside.fold(tiles[i].bottom(), f32::max);
                if room == Some(look.id) {
                    let place = places.tops[places.block.start];
                    let place = area.top() + LIST_PAD + place + grid.gap / 2.0;
                    bottom = bottom.max(place + TILE);
                }
                let margin = grid.gap / 4.0;
                let y = egui::Rangef::new(tiles[i].top() - margin, bottom + margin);
                folders::panel(ui, &theme, look, area.x_range(), y);
            }
        }
        for (i, row) in rows.iter().enumerate() {
            let tile = tiles[i];
            let item = row.item();
            if reveal == Some(i) {
                // With reduced motion the list is there at once (the
                // web's `behavior: "auto"`); egui glides by default.
                ui.scroll_to_rect(tile, Some(egui::Align::Center));
                // The pill goes once this tile is in view, and the
                // focus it had would go with it: it comes here.
                ui.memory_mut(|m| m.request_focus(item));
                crate::widgets::scroll::placed(ui.ctx(), item);
            }
            let stop = roved.is_stop(i, 0) || ui.memory(|m| m.has_focus(item));
            let mut response = common::click_stop(ui, tile, item, stop);
            if by_mouse {
                response = response.interact(egui::Sense::DRAG);
                if let Some(drop) = order::drag(
                    ui,
                    &response,
                    row.id(),
                    &rows,
                    &places,
                    list,
                    area.top() + LIST_PAD,
                ) {
                    moved = Some((row.id(), order::Move::Drop(drop)));
                }
            }
            if response.has_focus()
                && let Some(direction) = arranging::key(ui)
            {
                moved = Some((row.id(), order::Move::Step(direction)));
            }
            if follow == Some(i) {
                ui.scroll_to_rect(tile, None);
            }
            let is_carried = carried.is_some_and(|drag| drag.id == row.id());
            let opacity = ui.opacity();
            if is_carried {
                // Only the copy over everything shows it.
                ui.set_opacity(0.0);
            } else if places.block.contains(&i) {
                ui.set_opacity(opacity * 0.4);
            }
            if roved.has_focus_within(i)
                && ui.input(|i| {
                    i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                })
            {
                ui.scroll_to_rect(tile, None);
            }
            if let Some(folder) = Folder::of(row, &servers) {
                folder.tile(ui, app, &theme, tile, &response, active, is_carried);
                if response.clicked() {
                    toggled = Some(row.id());
                }
                ui.set_opacity(opacity);
                if let Some(drag) = carried.filter(|_| is_carried)
                    && let Some((over, tile)) =
                        arranging::carried_ui(ui, drag.grab, Vec2::splat(TILE))
                {
                    folder.face(&over, app, &theme, tile);
                }
                continue;
            }
            let Some(server) = server_of(row.id()) else {
                continue;
            };
            let Server {
                id, name, badge, ..
            } = server;
            let is_active = active == Some(*id);
            // The names of channels and people: read for a server with
            // a call, else when the tile is pointed at or focused, as
            // the web's tile prefetches its server; pointed at, names
            // that have grown old are read again.
            let pointed = response.hovered() || response.has_focus();
            if server.called || pointed {
                app.client.load_server_names(*id, pointed);
            }
            let inside = match row {
                Row::Server {
                    folder: Some(folder),
                    ..
                } => rows
                    .iter()
                    .find(|row| row.id() == *folder)
                    .and_then(|row| Folder::of(row, &servers))
                    .map(|folder| shell::rail_folder_inside(&folder.label())),
                _ => None,
            };
            let leads = leads(&server.target);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
            // What the mark and the tooltip show, for a screen reader:
            // the unread state, then the calls and where the tile leads.
            let about = calls_label(server)
                .into_iter()
                .chain(server.calls.iter().map(|(_, text)| text.as_str()))
                .chain(server.more_calls.as_deref())
                .chain(inside.as_deref())
                .chain(leads.as_deref())
                .collect::<Vec<_>>()
                .join(". ");
            let description = match common::unread_label(*badge) {
                Some(unread) => format!("{unread} {about}"),
                None => about,
            };
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_description(description));
            if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
                row_menu::open(ui.ctx(), Owner::Server(*id, name.clone()), tile, Some(item));
            }
            // The open menu takes the tooltip's place.
            if !is_carried && !row_menu::is_open_for(ui.ctx(), *id) {
                // Who is in voice, and nothing the tile shows already.
                Tooltip::new(name)
                    .calls(
                        server
                            .calls
                            .iter()
                            .map(|(lead, text)| (*lead, text.as_str())),
                    )
                    .detail(server.more_calls.as_deref())
                    .on_hover_or_focus(&response, Side::Right);
            }
            let square = is_active || response.hovered();
            server_tile(ui, app, &theme, tile, server, square);
            // The focus ring goes under the mark, whose rail-coloured ring
            // cuts it, not the mark.
            let radius = if square { theme.radius.lg } else { TILE / 2.0 };
            common::focus_visible(ui, &response, tile, radius);
            pill(
                ui,
                ui.painter(),
                &theme,
                Id::unique(("rail-pill", *id)),
                rect.left(),
                tile.center().y,
                is_active,
                response.hovered(),
                badge.count > 0 || badge.dot,
            );
            // The open server's other channels: the channel being read
            // counts for nothing (GEL-213).
            if is_active && (badge.count > 0 || badge.dot) {
                news_pill(ui.painter(), &theme, rect.left(), tile.center().y);
            }
            paint_mark(ui, app, &theme, tile, *id, &[server]);
            if response.clicked() {
                let target = match server.target {
                    Target::Channel { id, .. } => Some(id),
                    Target::Overview => None,
                };
                clicked = Some((*id, target));
            }
            ui.set_opacity(opacity);
            if let Some(drag) = carried.filter(|_| is_carried)
                && let Some((over, tile)) = arranging::carried_ui(ui, drag.grab, Vec2::splat(TILE))
            {
                server_tile(&over, app, &theme, tile, server, square);
            }
        }
        order::mark(ui, &theme, &layout, &tiles, list);
        add_button(ui, &theme, buttons);
        if discover {
            let tile = buttons.translate(Vec2::new(0.0, grid.height()));
            discover_tile(ui, app, &theme, tile);
        }
    });
    if let Some((id, to)) = moved {
        order::go(ui.ctx(), app.client, id, to);
    }
    if let Some(folder) = toggled {
        let existing = rows
            .iter()
            .filter(|row| matches!(row, Row::Folder { .. }))
            .map(Row::id);
        closed::toggle(ui.ctx(), account, folder, existing);
    }
    order::announce(ui, list);
    // The lower band, after the list in Tab order.
    let jumped_below = loaded
        .then(|| {
            let area = Rect::from_min_max(pos2(full.left(), list.bottom()), full.max);
            band_buttons(ui, &theme, shown.below, false, area)
        })
        .flatten();
    // What the bands show next frame, from what the list showed in this
    // one: a Live first, as everywhere the call comes first, then the
    // mentions; each leads to the nearest server.
    if loaded {
        let top = scrolled.state.clamped_offset().y;
        let height = scrolled.inner_rect.height();
        // A closed folder counts the mentions of its servers.
        let mentions: Vec<i64> = rows
            .iter()
            .map(|row| match Folder::of(row, &servers) {
                Some(folder) => folder.badge().count,
                None => server_of(row.id()).map_or(0, |server| server.badge.count),
            })
            .collect();
        let (live_above, live_below) =
            out_of_view(grid, servers_at, rows.len(), top, height, |i| {
                server_of(rows[i].id()).is_some_and(|server| server.live)
            });
        let (mention_above, mention_below) =
            out_of_view(grid, servers_at, rows.len(), top, height, |i| {
                mentions[i] > 0
            });
        let band = |lives: &[usize], mentioned: &[usize]| Band {
            live: lives.first().copied(),
            mention: mentioned
                .first()
                .map(|first| (*first, mentioned.iter().map(|i| mentions[*i]).sum())),
        };
        let next = Bands {
            above: band(&live_above, &mention_above),
            below: band(&live_below, &mention_below),
            revealing: bands.revealing,
            top,
            still: if reveal.is_none() && top == bands.top {
                bands.still.saturating_add(1)
            } else {
                0
            },
            target: bands.target,
        };
        let mut revealing = bands.revealing;
        let mut target = next.target;
        if let Some(index) = jumped_above.or(jumped_below) {
            ui.ctx().data_mut(|d| d.insert_temp(reveal_id, index));
            revealing = Some(index);
            target = Some((index, 0));
            ui.ctx().request_repaint();
        }
        let above_h = |b: &Bands| if fits(b) { b.above.height() } else { 0.0 };
        let change = above_h(&next) - above_h(&bands);
        if change != 0.0 {
            if revealing.is_some() {
                revealing = None;
            } else {
                ui.ctx().data_mut(|d| d.insert_temp(shift_id, top + change));
            }
        }
        // The scroll a button started is over once the list holds still.
        if reveal.is_none() && bands.revealing.is_some() && top == bands.top {
            revealing = None;
        }
        // Once the list holds still, the server a button scrolled to is in
        // view, whole: a band that came during the glide may have pushed it
        // out at the other edge. Then it scrolls there again, twice at most.
        if let Some((index, tries)) = target
            && next.still >= 3
        {
            let tile_top = servers_at + grid.tile_top(index);
            let whole = tile_top >= top && tile_top + TILE <= top + height;
            target = if whole || tries >= 2 || height < TILE {
                None
            } else {
                ui.ctx().data_mut(|d| d.insert_temp(reveal_id, index));
                revealing = Some(index);
                Some((index, tries + 1))
            };
        }
        if change != 0.0 || next.below != bands.below || target.is_some() {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                bands_id,
                Bands {
                    revealing,
                    target,
                    ..next
                },
            )
        });
    }
    if let Some((server, channel)) = clicked {
        let still = channel.filter(|c| {
            app.client.with_state(|s| {
                s.detail(server)
                    .is_none_or(|d| d.channels.iter().any(|x| x.id == *c))
            })
        });
        match still {
            Some(channel) => app.nav.navigate(&format!("/s/{server}/c/{channel}")),
            None => app.nav.navigate(&format!("/s/{server}")),
        }
    }
}

/// "Server hinzufügen", under the servers.
fn add_button(ui: &Ui, theme: &Theme, tile: Rect) {
    let label = shell::rail_add_server();
    let id = Id::unique("rail-add");
    let response = common::click(ui, tile, id).on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let radius = action_tile(
        ui,
        theme,
        tile,
        Id::unique("rail-add-radius"),
        Icon::Plus,
        response.hovered(),
        false,
    );
    common::focus_visible(ui, &response, tile, radius);
    if response.clicked() {
        super::dialogs::open_add(ui.ctx());
    }
}

/// `focusAfterLeave` (dms/railDms.ts): where the focus goes when the rail
/// avatar at `index` that held it (or whose menu did) leaves, with `left`
/// still there: the one now in its place, the last one, or `None` for the
/// DM button.
fn focus_after_leave(index: usize, left: usize) -> Option<usize> {
    (left > 0).then(|| index.min(left - 1))
}

fn rail_dm_item(id: Uuid) -> Id {
    Id::unique(("rail-dm", id))
}

/// The unread DMs at the top of the list's content `area`. Read, an avatar
/// leaves; when it held the focus (or its menu did), the focus goes to the
/// avatar now in its place, else to the DM button `home`.
fn unread_dms_block(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    area: Rect,
    dms: &[RailDm],
    home: Id,
) {
    let ctx = ui.ctx().clone();
    let memory = Id::unique("rail-dm-focus");
    let was: Option<(Uuid, usize)> = ctx.data(|d| d.get_temp(memory)).flatten();
    let mut keep = None;
    if let Some((gone, index)) = was
        && !dms.iter().any(|dm| dm.channel == gone)
    {
        if row_menu::is_open_for_rail_dm(&ctx, gone) {
            // Its menu is still open: the focus is there until it closes.
            keep = was;
        } else if ctx
            .memory(|m| m.focused())
            .is_none_or(|f| f == rail_dm_item(gone))
        {
            let target =
                focus_after_leave(index, dms.len()).map_or(home, |i| rail_dm_item(dms[i].channel));
            ctx.memory_mut(|m| m.request_focus(target));
        }
    }
    let mut holding = None;
    let grid = Grid::of(ui.ctx());
    for (i, dm) in dms.iter().enumerate() {
        let tile = grid.tile(area, i);
        if unread_dm_tile(ui, app, theme, area.left(), tile, dm) {
            holding = Some((dm.channel, i));
        }
    }
    ctx.data_mut(|d| d.insert_temp(memory, holding.or(keep)));
}

/// An unread conversation on the rail (GEL-65).
struct RailDm {
    channel: Uuid,
    /// A DM's other person, whose tint the initials sit on; a group goes
    /// by its name.
    person: Option<Uuid>,
    name: String,
    avatar: Option<String>,
    count: i64,
}

/// One unread direct message (`UnreadDmTile`, `.server-dm-tile`): the
/// person's round avatar or initials, the unread pill at the edge and the
/// count on the corner. A click opens the conversation; read, it leaves.
/// Whether it, or its menu, holds the focus.
fn unread_dm_tile(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    rail_left: f32,
    tile: Rect,
    dm: &RailDm,
) -> bool {
    let RailDm {
        channel: id,
        person,
        ref name,
        ref avatar,
        count,
    } = *dm;
    let c = theme.c;
    let item = rail_dm_item(id);
    let response = common::click(ui, tile, item);
    // Who and how many in one name (GEL-173): an avatar says neither to a
    // screen reader.
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Link,
            true,
            if count > 99 {
                shell::rail_dm_over99_label(name)
            } else {
                shell::rail_dm_label(name, count.max(0) as u64)
            },
        )
    });
    // Its menu: mark read, mute, notifications, as on the DM's row; the
    // rail's own, so the row in the DM list does not light up with it.
    if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
        row_menu::open(
            ui.ctx(),
            Owner::RailDm(id, name.to_owned()),
            tile,
            Some(item),
        );
    }
    let menu_open = row_menu::is_open_for_rail_dm(ui.ctx(), id);
    // The open menu takes the tooltip's place.
    if !menu_open {
        Tooltip::new(name).on_hover_or_focus(&response, Side::Right);
    }
    let url = avatar.as_deref();
    common::avatar(ui, app.images, tile, person, name, url, 15.0, 1.0, c.rail);
    pill(
        ui,
        ui.painter(),
        theme,
        Id::unique(("rail-dm-pill", id)),
        rail_left,
        tile.center().y,
        false,
        response.hovered(),
        true,
    );
    // Under the count, whose ring cuts it.
    common::focus_visible(ui, &response, tile, TILE / 2.0);
    count_badge(
        ui.painter(),
        ui,
        tile.max + Vec2::splat(5.0),
        count.min(u32::MAX as i64) as u32,
        Some(c.rail),
    );
    if response.clicked() {
        app.nav.navigate(&format!("/d/{id}"));
    }
    response.has_focus() || menu_open
}

/// The inbox (`InboxTile`, `.server-inbox-button`, GEL-221): a quiet
/// button like the DM button's, muted at rest; its tooltip names its keys.
fn inbox_button(ui: &mut Ui, theme: &Theme, rect: Rect) {
    let c = &theme.c;
    let id = Id::unique("rail-inbox");
    let tip = shortcut_sheet::tip(shell::inbox_title(), shortcut_sheet::Row::Inbox);
    let response = common::click(ui, rect, id).on_hover_text(tip);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shell::inbox_title()));
    if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.sm, c.hover);
    }
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    let color = if response.hovered() { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), Icon::Inbox, rect, RAIL_ICON, color);
    if response.clicked() {
        super::overlays::open_inbox(ui.ctx(), super::overlays::InboxView::Mentions);
    }
}

/// "Entdecken" (`DiscoverTile`, `.server-discover-tile`): a tile like a
/// server's with the compass; while the directory is open selected, in the
/// accent, with the edge pill.
fn discover_tile(ui: &mut Ui, app: &mut AppCtx, theme: &Theme, tile: Rect) {
    let active = matches!(app.nav.route(), crate::route::Route::Discover(_));
    let id = Id::unique("rail-discover");
    let response = common::click(ui, tile, id).on_hover_text(shell::rail_discover());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, shell::rail_discover()));
    let radius = action_tile(
        ui,
        theme,
        tile,
        Id::unique("rail-discover-radius"),
        Icon::Compass,
        response.hovered(),
        active,
    );
    pill(
        ui,
        ui.painter(),
        theme,
        Id::unique("rail-discover-pill"),
        tile.left() - 10.0,
        tile.center().y,
        active,
        false,
        false,
    );
    common::focus_visible(ui, &response, tile, radius);
    // A link to `/discover` without a search, also from a search.
    let target = crate::route::Route::Discover(Default::default()).path();
    if response.clicked() && app.nav.location().href() != target {
        app.nav.navigate(&target);
    }
}

/// "Server hinzufügen" and "Entdecken" (`.server-create-button`,
/// `.server-discover-tile`): a server tile without a picture. Round on the
/// surface with a muted icon at rest; the theme's corner, hover and accent
/// while hovered; selected and accent while `active`. Returns the corner it
/// drew, for the focus ring.
#[allow(clippy::too_many_arguments)]
fn action_tile(
    ui: &Ui,
    theme: &Theme,
    tile: Rect,
    id: Id,
    icon: Icon,
    hovered: bool,
    active: bool,
) -> f32 {
    let c = &theme.c;
    let t = ui.ctx().animate_bool_with_time(
        id,
        active || hovered,
        motion::time(ui.ctx(), motion::FEEDBACK),
    );
    let round = theme.radius.lg * 2.2;
    let radius = round + (theme.radius.lg - round) * t;
    let (fill, fg) = if active {
        (c.selected, c.text)
    } else if hovered {
        (c.hover, c.text)
    } else {
        (c.surface, c.muted)
    };
    ui.painter().rect_filled(tile, corner(radius), fill);
    icons::paint_centered(ui.painter(), icon, tile, RAIL_ICON, fg);
    radius
}

/// One server tile: tint and letters (or the icon), round at rest and the
/// theme's corner while `square`, hovered or active. The edge pill marks the
/// active one; an accent ring would read as the keyboard focus ring.
fn server_tile(ui: &Ui, app: &AppCtx, theme: &Theme, tile: Rect, server: &Server, square: bool) {
    let journey = super::join::journey(server.id);
    if let Some(at) = crate::widgets::travel::on_the_way(ui.ctx(), journey, tile) {
        // Over everything, on its way here from the dialog.
        let layer = egui::LayerId::new(egui::Order::Foreground, journey);
        let over = egui::UiBuilder::new().layer_id(layer).max_rect(at);
        let over = Ui::new(ui.ctx().clone(), journey, over);
        let style = text::glyph(15.0);
        let letters = tile_initials(&server.name);
        let letters = (letters.as_str(), style);
        server_face(&over, app, theme, at, theme.radius.lg, server, letters, 1.0);
        return;
    }
    let id = Id::unique(("rail-radius", server.id));
    let t = ui
        .ctx()
        .animate_bool_with_time(id, square, motion::time(ui.ctx(), motion::FEEDBACK));
    let round = theme.radius.lg * 2.2;
    let radius = round + (theme.radius.lg - round) * t;
    let style = text::glyph(15.0);
    let letters = tile_initials(&server.name);
    let opacity = if server.muted { 0.6 } else { 1.0 };
    server_face(
        ui,
        app,
        theme,
        tile,
        radius,
        server,
        (&letters, style),
        opacity,
    );
}

/// A server's picture, or `letters` on its tint, in `rect` (`ServerIconFace`).
#[allow(clippy::too_many_arguments)]
fn server_face(
    ui: &Ui,
    app: &AppCtx,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    server: &Server,
    letters: (&str, TextStyle),
    opacity: f32,
) {
    let c = theme.c;
    let painter = ui.painter();
    let icon = server.icon.as_deref();
    let texture = icon.and_then(|url| match app.images.get(ui.ctx(), url) {
        ImageState::Ready(texture) => Some(texture),
        _ => None,
    });
    if let Some(texture) = texture {
        let uv = crate::images::cover_uv(texture.resolution_vec2(), rect.size());
        painter.add(
            egui::epaint::RectShape::filled(
                rect,
                corner(radius),
                Color32::WHITE.gamma_multiply(opacity),
            )
            .with_texture(texture.id(), uv),
        );
        return;
    }
    let tint = theme.tile(tile_tone(&server.id.to_string()));
    let fade = |x: Color32| crate::theme::mix(c.rail, x, f64::from(opacity));
    painter.rect_filled(rect, corner(radius), fade(tint));
    let (letters, style) = letters;
    let block = Block::single(ui, letters, style, fade(c.text));
    block.paint(painter, rect.center() - block.size() / 2.0);
}

/// Draws the mark of `servers` on the `tile` with the id `key`, a server's
/// or a closed folder's, at its lower corner: a Live's sign, the count of
/// the mentions, or the faces of who is in the call. Faded with a muted
/// server.
fn paint_mark(
    ui: &mut Ui,
    app: &AppCtx,
    theme: &Theme,
    tile: Rect,
    key: Uuid,
    servers: &[&Server],
) {
    let c = theme.c;
    let mark = mark_of(servers);
    let parts: Vec<Uuid> = match &mark {
        Some(Mark::Live) => vec![LIVE_PART],
        Some(Mark::Call { faces, .. }) => faces.iter().map(|face| face.user).collect(),
        _ => Vec::new(),
    };
    let ctx = &ui.ctx().clone();
    let seen_id = Id::unique(("rail-mark-seen", key));
    let now = ctx.input(|i| i.time);
    let loaded = servers.iter().all(|server| server.roster_loaded);
    let before = ctx.data(|d| d.get_temp::<Seen>(seen_id));
    let seen = seen(before.as_ref(), loaded, &parts, now);
    ctx.data_mut(|d| d.insert_temp(seen_id, seen.clone()));

    let opacity = if servers.iter().all(|server| server.muted) {
        0.6
    } else {
        1.0
    };
    let corner = tile.max + Vec2::new(5.0, 5.0);
    match mark {
        None => {}
        Some(Mark::Live) => {
            let grown = come_in(ctx, &seen, LIVE_PART, now);
            let size = Vec2::new(22.0, DISC);
            sign(
                ui,
                Rect::from_min_max(corner - size, corner),
                theme.radius.sm,
                (c.live, c.on_live, Icon::Live),
                opacity,
                grown,
            );
        }
        Some(Mark::Mentions(count)) => {
            let count = count.min(i64::from(u32::MAX)) as u32;
            count_badge(ui.painter(), ui, corner, count, Some(c.rail));
        }
        Some(Mark::Call { own, faces }) if faces.is_empty() => {
            let fill = if own { c.text } else { c.muted };
            let rect = Rect::from_min_max(corner - Vec2::splat(DISC), corner);
            sign(
                ui,
                rect,
                DISC / 2.0,
                (fill, c.rail, Icon::Speaker),
                opacity,
                1.0,
            );
        }
        Some(Mark::Call { own, faces }) => {
            // The last lies on top, at the corner.
            for (i, face) in faces.iter().enumerate() {
                let place = (faces.len() - 1 - i) as f32 * FACE_STEP;
                let grown = come_in(ctx, &seen, face.user, now);
                let place = ctx.animate_value_with_time(
                    Id::unique(("rail-face", key, face.user)),
                    place,
                    motion::time(ctx, motion::PANEL),
                );
                let right = corner.x - place + (1.0 - grown) * 10.0;
                let disc =
                    Rect::from_min_size(pos2(right - FACE, corner.y - FACE), Vec2::splat(FACE));
                let painter = ui.painter().clone();
                // Green is for a voice alone: the own call's faces stand out.
                let ring = if own { c.text } else { c.rail };
                let radius = FACE / 2.0;
                painter.circle_filled(disc.center(), radius + 2.0, c.rail.gamma_multiply(grown));
                painter.circle_filled(
                    disc.center(),
                    radius + if own { 1.0 } else { 0.0 },
                    ring.gamma_multiply(grown),
                );
                let mut over = ui.new_child(egui::UiBuilder::new().max_rect(disc));
                over.set_opacity(ui.opacity() * grown);
                let url = face.avatar.as_deref();
                common::avatar(
                    &over,
                    app.images,
                    disc.shrink(1.0),
                    Some(face.user),
                    &face.name,
                    url,
                    9.0,
                    opacity,
                    c.rail,
                );
            }
        }
    }
}

/// A mark's height, as the count's.
const DISC: f32 = 18.0;
const FACE: f32 = 20.0;
/// From one face to the next: they overlap, and three are as wide as the
/// tile.
const FACE_STEP: f32 = 14.0;

/// A sign in a rounded box, with a ring in the rail's colour that sets it
/// off from the tile. `grown` scales it in from half its size and fades it
/// in.
fn sign(
    ui: &Ui,
    rect: Rect,
    radius: f32,
    (fill, ink, icon): (Color32, Color32, Icon),
    opacity: f32,
    grown: f32,
) {
    let rail = Theme::of(ui.ctx()).c.rail;
    let painter = ui.painter();
    let scale = 0.5 + 0.5 * grown;
    let face = Rect::from_center_size(rect.center(), rect.size() * scale);
    let radius = radius * scale;
    let fade = |x: Color32| crate::theme::mix(rail, x, f64::from(opacity)).gamma_multiply(grown);
    let ring = face.expand(2.0 * scale);
    painter.rect_filled(
        ring,
        corner(radius + 2.0 * scale),
        rail.gamma_multiply(grown),
    );
    painter.rect_filled(face, corner(radius), fade(fill));
    icons::paint_centered(painter, icon, face, 13.0 * scale, fade(ink));
}

/// One edge band's buttons in `area`, a Live's first: the row of the one
/// clicked.
fn band_buttons(ui: &Ui, theme: &Theme, band: Band, up: bool, area: Rect) -> Option<usize> {
    let mut y = area.top() + 4.0;
    let mut clicked = None;
    let slots = [
        (Jump::Live, band.live),
        (
            Jump::Mentions(band.mention.map_or(0, |(_, count)| count)),
            band.mention.map(|(index, _)| index),
        ),
    ];
    for (kind, index) in slots {
        // `@starting-style`: it rises in as it comes.
        let shown = ui.ctx().animate_bool_with_time(
            Id::unique(("rail-jump-shown", up, kind == Jump::Live)),
            index.is_some(),
            motion::time(ui.ctx(), motion::PANEL),
        );
        let Some(index) = index else { continue };
        let face = Rect::from_min_size(pos2(area.left(), y), Vec2::new(area.width(), 18.0));
        if edge_button(ui, theme, face, kind, up, shown) {
            clicked = Some(index);
        }
        y += 22.0;
    }
    clicked
}

/// What an edge band's button leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    Live,
    /// The mentions on that side, summed.
    Mentions(i64),
}

/// `.server-rail-jump`: an arrow to where the server lies, then "@" in the
/// count's colours and type or the on-air sign in the Live colour, 18px
/// high and no wider than a tile, centred on the tiles' line in `row`. It
/// rises into its band as it comes. Its name says what and where. Whether
/// it was clicked.
fn edge_button(ui: &Ui, theme: &Theme, row: Rect, kind: Jump, up: bool, shown: f32) -> bool {
    let c = theme.c;
    let id = Id::unique(("rail-jump", up, kind == Jump::Live));
    let style = text::glyph(11.0);
    let (fill, ink) = match kind {
        Jump::Live => (c.live.into(), c.on_live),
        Jump::Mentions(_) => (theme.accent_fill(), c.accent_ink),
    };
    let at = Block::single(ui, "@", style, ink);
    let glyph_w = match kind {
        Jump::Live => 13.0,
        Jump::Mentions(_) => at.width(),
    };
    let width = (6.0 + 12.0 + 1.0 + glyph_w + 6.0).clamp(32.0, TILE);
    let x = row.left() + 10.0 + TILE / 2.0;
    // From 4px towards its edge and transparent.
    let rise = (1.0 - shown) * if up { -4.0 } else { 4.0 };
    let rect = Rect::from_center_size(pos2(x, row.center().y + rise), Vec2::new(width, 18.0));
    let response = common::click(
        ui,
        Rect::from_center_size(pos2(x, row.center().y), rect.size()),
        id,
    );
    let label = match (kind, up) {
        (Jump::Live, true) => shell::rail_live_above().to_owned(),
        (Jump::Live, false) => shell::rail_live_below().to_owned(),
        (Jump::Mentions(n), true) if n > 99 => shell::rail_mentions_above_over99().to_owned(),
        (Jump::Mentions(n), false) if n > 99 => shell::rail_mentions_below_over99().to_owned(),
        (Jump::Mentions(n), true) => shell::rail_mentions_above(n.max(0) as u64),
        (Jump::Mentions(n), false) => shell::rail_mentions_below(n.max(0) as u64),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    // `filter: brightness(1.08)` while hovered.
    let fill = if response.hovered() {
        fill.map(|c| crate::theme::brightness(c, 1.08))
    } else {
        fill
    };
    let painter = ui.painter();
    let fade = |x: Color32| x.gamma_multiply(shown);
    let radius = 9.0;
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        // The ring keeps the rail-coloured gap around the fill.
        painter.rect_filled(rect.expand(4.0), corner(radius + 4.0), c.focus);
        painter.rect_filled(rect.expand(2.0), corner(radius + 2.0), c.rail);
    } else {
        painter.add(theme.shadow_1.as_shape(rect, corner(radius)));
    }
    fill.map(fade)
        .paint(painter, rect, corner(radius), egui::Stroke::NONE);
    let content_w = 12.0 + 1.0 + glyph_w;
    let left = rect.center().x - content_w / 2.0;
    let arrow = pos2(left, rect.center().y - 6.0);
    if up {
        icons::paint_rotated(painter, Icon::ArrowDown, arrow, 12.0, fade(ink));
    } else {
        icons::paint(painter, Icon::ArrowDown, arrow, 12.0, fade(ink));
    }
    let glyph = Rect::from_min_size(
        pos2(left + 13.0, rect.center().y - 9.0),
        Vec2::new(glyph_w, 18.0),
    );
    match kind {
        Jump::Live => icons::paint_centered(painter, Icon::Live, glyph, 13.0, fade(ink)),
        Jump::Mentions(_) => Block::single(ui, "@", style, fade(ink)).paint(
            painter,
            pos2(glyph.left(), glyph.center().y - at.height() / 2.0),
        ),
    }
    if shown < 1.0 {
        ui.ctx().request_repaint();
    }
    response.clicked()
}

/// The edge pill: 8px accent for unread, 16px on hover, 28px in the text
/// colour where you are; grows and shrinks over 120ms.
#[allow(clippy::too_many_arguments)]
fn pill(
    ui: &Ui,
    painter: &egui::Painter,
    theme: &Theme,
    id: Id,
    left: f32,
    center_y: f32,
    active: bool,
    hovered: bool,
    unread: bool,
) {
    let c = theme.c;
    let (height, color) = if active {
        (28.0, c.text)
    } else if hovered {
        (16.0, if unread { c.accent } else { c.muted })
    } else if unread {
        (8.0, c.accent)
    } else {
        (0.0, c.muted)
    };
    let shown =
        ui.ctx()
            .animate_value_with_time(id, height, motion::time(ui.ctx(), motion::FEEDBACK));
    if shown < 0.5 {
        return;
    }
    let rect = Rect::from_center_size(pos2(left + 2.0, center_y), Vec2::new(4.0, shown));
    painter.rect_filled(
        rect,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 4,
            se: 4,
        },
        color,
    );
}

/// `.server-tile-news`: something unread on the open server, the short
/// accent pill 4px under the tall one that says where you are.
fn news_pill(painter: &egui::Painter, theme: &Theme, left: f32, center_y: f32) {
    let rect = Rect::from_min_size(pos2(left, center_y + 14.0 + 4.0), Vec2::new(4.0, 8.0));
    let radius = CornerRadius {
        nw: 0,
        sw: 0,
        ne: 4,
        se: 4,
    };
    painter.rect_filled(rect, radius, theme.c.accent);
}

#[cfg(test)]
mod tests {
    mod tests_folders;

    use super::{Grid, HEADER};
    use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for, workspace};
    use crate::platform::paths::testing::TempConfig;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const GRID: Grid = Grid { gap: 16.0 };
    const JONAS_DM: &str = "00000000-0000-4000-8000-0000000000e1";

    /// GEL-909: people with an unread message take the room that two whole
    /// servers leave, five of them at most.
    #[test]
    fn two_servers_come_before_the_people() {
        assert_eq!(GRID.people(600.0), 5);
        assert_eq!(GRID.people(300.0), 2);
        // 480x360 with the account at the rail's foot.
        assert_eq!(GRID.people(360.0 - HEADER - 60.0), 0);
        assert_eq!(Grid { gap: 8.0 }.people(360.0 - HEADER - 60.0), 1);
        assert_eq!(GRID.people(0.0), 0);
    }

    #[test]
    fn the_focus_goes_to_the_next_avatar_or_the_dm_button() {
        use super::focus_after_leave;
        assert_eq!(focus_after_leave(1, 3), Some(1));
        assert_eq!(focus_after_leave(2, 2), Some(1));
        assert_eq!(focus_after_leave(0, 0), None);
    }

    /// An unread DM sits under the DM button as the web's `.server-rail-dms`
    /// draws it: a 44px avatar 16px under the DM and inbox buttons, then the
    /// line, and the servers 16px under it. Its name says who and how many
    /// (GEL-173). A click opens it, and read, it leaves the rail (GEL-65).
    #[test]
    fn an_unread_dm_sits_above_the_servers_until_read() {
        let _config = TempConfig::new("rail-unread-dm");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([{
                "id": JONAS_DM, "kind": "dm", "callable": false, "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas",
                         "avatar_url": null}
            }]))),
            ("GET", "/messages/unread") => Some(Reply::json(json!([{
                "channel_id": JONAS_DM, "server_id": null, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 2, "mention_count": 0
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        let at_rail = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_label("Jonas, 2 ungelesene Nachrichten")
                .find(|n| n.rect().left() < 64.0)
                .map(|n| n.rect())
        };
        wait_for(&mut h, "the avatar on the rail", |h| at_rail(h).is_some());
        wait_for(&mut h, "the server", |h| {
            h.query_all_by_label("Wohnzimmer")
                .any(|n| n.rect().left() < 64.0)
        });
        h.run_steps(4);
        let avatar = at_rail(&h).expect("avatar");
        assert_eq!((avatar.left(), avatar.top()), (10.0, HEADER + 16.0));
        assert_eq!(avatar.size(), egui::vec2(44.0, 44.0));
        let server = h
            .query_all_by_label("Wohnzimmer")
            .find(|n| n.rect().left() < 64.0)
            .expect("server tile")
            .rect();
        // The row's 8px, the 1px line, then the list's 16px.
        assert_eq!(server.top() - avatar.bottom(), 16.0 + 1.0 + 16.0);

        crate::app::testkit::click_node(&mut h, "the avatar", |h| {
            h.query_all_by_label("Jonas, 2 ungelesene Nachrichten")
                .find(|n| n.rect().left() < 64.0)
                .map(crate::app::testkit::id_of)
        });
        wait_for(&mut h, "the avatar to leave", |h| at_rail(h).is_none());
        let server = h
            .query_all_by_label("Wohnzimmer")
            .find(|n| n.rect().left() < 64.0)
            .expect("server tile")
            .rect();
        assert_eq!(server.top(), HEADER + 16.0, "the servers move up");
    }

    /// GEL-242: the requests that wait for an answer (incoming friend and
    /// message requests) count on the DM button, and a screen reader hears
    /// them apart from what is unread.
    #[test]
    fn the_dm_button_counts_the_requests_that_wait() {
        let _config = TempConfig::new("rail-requests");
        let person = |n: u32| {
            json!({"id": format!("00000000-0000-4000-8000-0000000000{n:02x}"),
                   "name": "Jonas", "username": "jonas", "avatar_url": null})
        };
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/friends") => Some(Reply::json(json!({
                "friends": [],
                "incoming": [{"user": person(0x7c), "created_at": "2026-12-16T10:00:00Z"}],
                "outgoing": [{"user": person(0x7d), "created_at": "2026-12-16T10:00:00Z"}],
            }))),
            ("GET", "/dms/requests") => Some(Reply::json(json!([{
                "id": JONAS_DM, "kind": "dm", "callable": false, "created_at": "2026-12-16T10:00:00Z",
                "peer": person(0x7e), "request": {"incoming": true, "remaining": 0},
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        let description = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_by_role_and_label(Role::Link, "Direktnachrichten")
                .and_then(|n| n.accesskit_node().description())
        };
        wait_for(&mut h, "the requests on the DM button", |h| {
            description(h).as_deref() == Some("2 offene Anfragen")
        });
    }

    #[test]
    fn the_dm_button_says_unread_and_requests_apart() {
        use super::dm_description;
        use gelabber_client::Badge;
        let unread = |count| Badge { count, dot: false };
        assert_eq!(dm_description(unread(0), 0), None);
        assert_eq!(
            dm_description(unread(3), 0).as_deref(),
            Some("3 ungelesene Benachrichtigungen")
        );
        assert_eq!(
            dm_description(unread(0), 1).as_deref(),
            Some("1 offene Anfrage")
        );
        assert_eq!(
            dm_description(unread(3), 2).as_deref(),
            Some("3 ungelesene Benachrichtigungen, 2 offene Anfragen")
        );
    }

    use super::{
        Mark, Seen, Server, Target, call_text, calls_label, leads, mark_of, out_of_view,
        rail_target, seen,
    };
    use crate::app::testkit::{click_node, id_of, wait_for_path};
    use egui::accesskit::Role;
    use gelabber_client::store::RailCallLine;

    const EVENING: &str = "00000000-0000-4000-8000-0000000000a1";
    const KINO: &str = "00000000-0000-4000-8000-0000000000f1";
    const WERKSTATT: &str = "00000000-0000-4000-8000-0000000000f2";
    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
    const MIRA: &str = "00000000-0000-4000-8000-00000000007d";

    fn channel(id: &str, name: &str, voice: bool) -> gelabber_client::Channel {
        serde_json::from_value(json!({
            "id": id, "server_id": HOME, "category_id": null, "name": name,
            "kind": if voice { "voice" } else { "text" },
            "created_at": "2026-01-01T00:00:00Z", "limited": false, "role_ids": []
        }))
        .expect("channel")
    }

    /// Where a tile leads.
    #[test]
    fn a_tile_leads_to_the_overview_or_the_channel_last_open() {
        let general: uuid::Uuid = ALLGEMEIN.parse().expect("uuid");
        let kino: uuid::Uuid = KINO.parse().expect("uuid");
        let channels = [
            channel(ALLGEMEIN, "allgemein", false),
            channel(KINO, "Kino", true),
        ];
        // A first visit, and while someone sits in a voice channel.
        assert_eq!(rail_target(None, false, Some(&channels)), Target::Overview);
        assert_eq!(
            rail_target(Some(general), true, Some(&channels)),
            Target::Overview
        );
        assert_eq!(
            leads(&Target::Overview).as_deref(),
            Some("Öffnet die Übersicht")
        );
        // The channel last open, by its name once the channels are known.
        let unnamed = rail_target(Some(general), false, None);
        assert_eq!(leads(&unnamed), None);
        assert!(matches!(unnamed, Target::Channel { id, .. } if id == general));
        assert_eq!(
            leads(&rail_target(Some(general), false, Some(&channels))).as_deref(),
            Some("Öffnet #allgemein")
        );
        assert_eq!(
            leads(&rail_target(Some(kino), false, Some(&channels))).as_deref(),
            Some("Öffnet den Sprachkanal Kino")
        );
        // A remembered channel that is gone.
        assert_eq!(
            rail_target(Some(uuid::Uuid::from_u128(7)), false, Some(&channels)),
            Target::Overview
        );
    }

    #[test]
    fn a_calls_line_names_the_channel_and_who_is_in_it() {
        let line = |names: &[&str], more: usize, live: bool| RailCallLine {
            channel: "Lounge".into(),
            live_names: vec![],
            you_live: false,
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            more,
            live,
        };
        assert_eq!(
            call_text(&line(&["Ada", "Bo"], 0, false)),
            "Lounge: Ada, Bo"
        );
        assert_eq!(
            call_text(&line(&["Ada", "Bo", "Cy"], 2, false)),
            "Lounge: Ada, Bo, Cy +2"
        );
        assert_eq!(call_text(&line(&["Ada"], 0, true)), "Live in Lounge: Ada");
        // Nobody the server's detail names: only how many.
        assert_eq!(call_text(&line(&[], 1, false)), "Lounge: 1 Person");
        assert_eq!(call_text(&line(&[], 3, false)), "Lounge: 3 Personen");
    }

    /// With a Live, who is live comes first, then the others (GEL-173).
    #[test]
    fn a_calls_line_says_who_is_live_first() {
        let line = |live: &[&str], you: bool, names: &[&str], more: usize| RailCallLine {
            channel: "Sofa".into(),
            live_names: live.iter().map(|n| (*n).to_owned()).collect(),
            you_live: you,
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            more,
            live: true,
        };
        assert_eq!(
            call_text(&line(&["Jonas"], false, &["Mira"], 2)),
            "Jonas ist live in Sofa, mit Mira +2"
        );
        assert_eq!(
            call_text(&line(&["Jonas", "Mira"], false, &[], 0)),
            "Jonas und Mira sind live in Sofa"
        );
        assert_eq!(
            call_text(&line(&[], true, &["Ada"], 0)),
            "Du bist live in Sofa, mit Ada"
        );
        assert_eq!(
            call_text(&line(&["Jonas"], false, &[], 3)),
            "Jonas ist live in Sofa, mit 3 Personen"
        );
    }

    /// Rows are 60px with the first tile 16px down: the middle of row 0 is at
    /// 38, of row 10 at 638, its bottom edge at 660. Each side lists the
    /// nearest first.
    #[test]
    fn a_server_is_out_of_view_once_its_tiles_middle_or_bottom_is() {
        let at = |rows: &'static [usize]| move |i: usize| rows.contains(&i);
        let none = (vec![], vec![]);
        assert_eq!(out_of_view(GRID, 0.0, 20, 0.0, 300.0, at(&[])), none);
        // In view: nothing to point at.
        assert_eq!(out_of_view(GRID, 0.0, 20, 0.0, 300.0, at(&[0, 4])), none);
        // Each side, the nearest first.
        assert_eq!(
            out_of_view(GRID, 0.0, 20, 300.0, 120.0, at(&[0, 3, 5, 9, 12])),
            (vec![3, 0], vec![9, 12])
        );
        // Below, the bottom edge decides (GEL-508): row 10's count sits at
        // 660, so a tile cut under its middle is still below.
        assert_eq!(
            out_of_view(GRID, 0.0, 20, 0.0, 639.0, at(&[10])),
            (vec![], vec![10])
        );
        assert_eq!(
            out_of_view(GRID, 0.0, 20, 0.0, 659.0, at(&[10])),
            (vec![], vec![10])
        );
        assert_eq!(out_of_view(GRID, 0.0, 20, 0.0, 660.0, at(&[10])), none);
        // Above, the middle: row 10's is at 638.
        assert_eq!(out_of_view(GRID, 0.0, 20, 637.0, 100.0, at(&[10])), none);
        assert_eq!(
            out_of_view(GRID, 0.0, 20, 639.0, 100.0, at(&[10])),
            (vec![10], vec![])
        );
        // A list not laid out yet shows none.
        assert_eq!(out_of_view(GRID, 0.0, 20, 0.0, 0.0, at(&[10])), none);
    }

    /// GEL-909: one mark at a server's tile, the most urgent: a Live, else
    /// its mentions, else who is in its call. A closed folder has that of
    /// all its servers.
    #[test]
    fn a_server_has_one_mark() {
        let face = |n: u128| super::Face {
            user: uuid::Uuid::from_u128(n),
            name: "Ada".into(),
            avatar: None,
        };
        let server = |live: bool, mentions: i64, faces: &[u128]| Server {
            id: uuid::Uuid::nil(),
            name: "Wohnzimmer".into(),
            icon: None,
            badge: gelabber_client::Badge {
                count: mentions,
                dot: true,
            },
            muted: false,
            called: live || !faces.is_empty(),
            own_call: false,
            faces: faces.iter().map(|n| face(*n)).collect(),
            roster_loaded: true,
            calls: vec![],
            more_calls: None,
            live,
            target: Target::Overview,
        };
        let live = server(true, 2, &[1]);
        let mentioned = server(false, 2, &[1]);
        let called = server(false, 0, &[1, 2, 3]);
        let quiet = server(false, 0, &[]);
        assert_eq!(mark_of(&[&live]), Some(Mark::Live));
        assert_eq!(mark_of(&[&mentioned]), Some(Mark::Mentions(2)));
        let faces = |n: &[u128]| Mark::Call {
            own: false,
            faces: n.iter().map(|n| face(*n)).collect(),
        };
        assert_eq!(mark_of(&[&called]), Some(faces(&[1, 2, 3])));
        assert_eq!(mark_of(&[&quiet]), None);
        assert_eq!(
            mark_of(&[&quiet, &mentioned, &mentioned]),
            Some(Mark::Mentions(4))
        );
        assert_eq!(
            mark_of(&[&called, &server(false, 0, &[4])]),
            Some(faces(&[1, 2, 3]))
        );
        assert_eq!(mark_of(&[&called, &live]), Some(Mark::Live));

        // The label only while the call lines are not known; the own call's
        // always (GEL-508).
        assert_eq!(calls_label(&quiet), None);
        assert_eq!(calls_label(&called), Some("Im Sprachkanal"));
        assert_eq!(calls_label(&live), Some("Live im Sprachkanal"));
        let known = Server {
            calls: vec![(super::Lead::Speaker, "Sofa: Ada".into())],
            ..server(false, 0, &[1])
        };
        assert_eq!(calls_label(&known), None);
        let own = Server {
            own_call: true,
            ..known
        };
        assert_eq!(calls_label(&own), Some("Du bist hier im Sprachkanal"));
    }

    /// A face or a Live that comes after the server's snapshot slides in
    /// once; one there from the start, or with the snapshot, does not
    /// (GEL-508).
    #[test]
    fn a_new_part_of_a_mark_comes_in_once() {
        let (ada, bo) = (uuid::Uuid::from_u128(1), uuid::Uuid::from_u128(2));
        let since = |seen: &Seen, part| {
            let part = seen.parts.iter().find(|(id, _)| *id == part);
            part.expect("a part").1
        };
        let first = seen(None, true, &[ada], 0.0);
        assert_eq!(since(&first, ada), None);
        let snapshot = seen(Some(&seen(None, false, &[], 0.0)), true, &[ada], 1.0);
        assert_eq!(since(&snapshot, ada), None);
        let joined = seen(Some(&snapshot), true, &[ada, bo], 3.0);
        assert_eq!((since(&joined, ada), since(&joined, bo)), (None, Some(3.0)));
        let still = seen(Some(&joined), true, &[ada, bo], 3.1);
        assert_eq!(since(&still, bo), Some(3.0));
        // Gone, then back.
        let gone = seen(Some(&still), true, &[ada], 4.0);
        assert_eq!(
            since(&seen(Some(&gone), true, &[ada, bo], 5.0), bo),
            Some(5.0)
        );
    }

    fn server(id: &str, name: &str) -> serde_json::Value {
        json!({
            "id": id, "name": name, "owner_id": JONAS, "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": ["join_voice"], "blocked": false, "member_permissions": []
        })
    }

    /// `workspace` with a second server "Spieleabend": two voice channels,
    /// and Jonas and Mira beside Lena.
    fn two_servers(method: &str, path: &str) -> Option<Reply> {
        let evening = server(EVENING, "Spieleabend");
        match (method, path) {
            ("GET", "/servers") => {
                let Reply { body, .. } = workspace(method, path)?;
                let mut servers: Vec<serde_json::Value> =
                    serde_json::from_value(body).expect("servers");
                servers.push(evening);
                Some(Reply::json(json!(servers)))
            }
            ("GET", p) if p == format!("/servers/{EVENING}") => {
                let mut detail = evening;
                let voice = |id: &str, name: &str| {
                    json!({"id": id, "server_id": EVENING, "category_id": null, "name": name,
                           "kind": "voice", "created_at": "2026-01-01T00:00:00Z",
                           "limited": false, "role_ids": []})
                };
                let member = |id: &str, name: &str| {
                    json!({"user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
                        "avatar_url": null,
                           "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                           "accent_color": null, "avatar_decoration": null, "role": "member",
                           "role_ids": []})
                };
                detail["categories"] = json!([]);
                detail["channels"] = json!([voice(KINO, "Kino"), voice(WERKSTATT, "Werkstatt")]);
                detail["members"] = json!([
                    member(crate::app::testkit::LENA, "Lena"),
                    member(JONAS, "Jonas"),
                    member(MIRA, "Mira")
                ]);
                detail["roles"] = json!([]);
                detail["emoji"] = json!([]);
                Some(Reply::json(detail))
            }
            _ => workspace(method, path),
        }
    }

    type Harness<'a> = egui_kittest::Harness<'a, crate::Launcher>;

    /// The rail's tile of the server `name`.
    fn tile_rect(h: &Harness<'_>, name: &str) -> Option<egui::Rect> {
        h.query_all_by_role_and_label(Role::Link, name)
            .find(|n| n.rect().left() < 64.0)
            .map(|n| n.rect())
    }

    /// What a screen reader hears after the tile's name.
    /// On the last face at a server's `tile`, and on the edge of a Live's sign.
    fn on_face(tile: egui::Rect) -> egui::Pos2 {
        tile.max + egui::vec2(2.0, -5.0)
    }

    fn on_live(tile: egui::Rect) -> egui::Pos2 {
        tile.max + egui::vec2(-14.5, -4.0)
    }

    fn pixel(h: &mut Harness<'_>, at: egui::Pos2) -> egui::Color32 {
        let image = h.render().expect("render");
        let [r, g, b, _] = image.get_pixel(at.x as u32, at.y as u32).0;
        egui::Color32::from_rgb(r, g, b)
    }

    fn about(h: &Harness<'_>, name: &str) -> Option<String> {
        h.query_all_by_role_and_label(Role::Link, name)
            .find(|n| n.rect().left() < 64.0)
            .map(|n| n.accesskit_node().description().unwrap_or_default())
    }

    /// The edge band's button with `label`, if it shows.
    fn pill(h: &Harness<'_>, label: &str) -> Option<egui::Rect> {
        h.query_by_role_and_label(Role::Button, label)
            .map(|n| n.rect())
    }

    /// How high the tooltip `tip` was when it last showed.
    fn tip_height(h: &Harness<'_>, tip: egui::Id) -> Option<f32> {
        h.ctx.memory(|m| m.area_rect(tip)).map(|r| r.height())
    }

    fn roster(snap: serde_json::Value) -> serde_json::Value {
        json!({"op": "sig", "t": "r", "s": EVENING, "snap": snap})
    }

    /// GEL-213: the open server's tile says that another of its channels
    /// is unread, with the short pill under the tall one.
    #[test]
    fn the_open_server_shows_unread_in_its_other_channels() {
        use crate::app::testkit::{SPIELE, wait_until_idle};
        let _config = TempConfig::new("rail-open-unread");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(json!([{
                "channel_id": SPIELE, "server_id": HOME, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 2, "mention_count": 0
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the tile", |h| tile_rect(h, "Wohnzimmer").is_some());
        wait_until_idle(&mut h);
        let tile = tile_rect(&h, "Wohnzimmer").expect("tile");
        let image = h.render().expect("render");
        let accent = crate::theme::Theme::dark().c.accent.to_array();
        let at = image.get_pixel(1, tile.center().y as u32 + 22).0;
        assert_eq!(at[..3], accent[..3], "the short pill under the tall one");
    }

    /// A call on a server that is not open shows on its tile (GEL-173): the
    /// app follows every listed server's voice roster, puts the faces of who
    /// is there on it, or the on-air sign while someone is live, and says who
    /// is where and where a click leads. The names come from the server's
    /// detail, read once there is a call.
    #[test]
    fn a_call_on_another_server_marks_its_tile_and_says_who_is_there() {
        let _config = TempConfig::new("rail-call");
        let api = FakeApi::with_gateway(true, |method, path, _| two_servers(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the other server's topic", |_| {
            api.gateway.subscribed(EVENING, None)
        });
        // Quiet: no marker; a first click leads to the overview. The open
        // server's leads to the channel in front.
        wait_for(&mut h, "the quiet tile", |h| {
            about(h, "Spieleabend").as_deref() == Some("Öffnet die Übersicht")
        });
        wait_for(&mut h, "the open server's target", |h| {
            about(h, "Wohnzimmer").as_deref() == Some("Öffnet #allgemein")
        });
        crate::app::testkit::wait_until_idle(&mut h);
        assert!(
            !api.saw(&format!("GET /servers/{EVENING}")),
            "a quiet server's names are not read"
        );
        let tile = tile_rect(&h, "Spieleabend").expect("tile");
        let (face, sign) = (on_face(tile), on_live(tile));
        let theme = crate::theme::Theme::dark();
        let quiet = pixel(&mut h, face);
        assert_eq!(quiet, theme.c.rail, "nothing beside the tile");

        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "m": true}
        ])));
        wait_for(&mut h, "the call on the tile", |h| {
            about(h, "Spieleabend").as_deref() == Some("Kino: Jonas, Mira. Öffnet die Übersicht")
        });
        crate::app::testkit::wait_until_idle(&mut h);
        assert_ne!(pixel(&mut h, face), quiet, "the face of someone there");

        // Jonas goes live, and Lena sits down in the workshop.
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "s": true, "ls": 1},
            {"u": crate::app::testkit::LENA, "c": WERKSTATT}
        ])));
        wait_for(&mut h, "the Live on the tile", |h| {
            about(h, "Spieleabend").as_deref()
                == Some("Jonas ist live in Kino, mit Mira. Werkstatt: Lena. Öffnet die Übersicht")
        });
        h.run_steps(15);
        assert_eq!(pixel(&mut h, sign), theme.c.live, "the on-air sign");

        // Everyone left: the marker goes.
        api.gateway.push(roster(json!([])));
        wait_for(&mut h, "the tile to be quiet again", |h| {
            about(h, "Spieleabend").as_deref() == Some("Öffnet die Übersicht")
        });
        assert_eq!(pixel(&mut h, face), quiet);

        click_node(&mut h, "the tile", |h| {
            h.query_all_by_role_and_label(Role::Link, "Spieleabend")
                .find(|n| n.rect().left() < 64.0)
                .map(id_of)
        });
        wait_for_path(&mut h, &format!("/s/{EVENING}"));
    }

    /// The own call is marked apart from others' (GEL-173): in the
    /// text's colour, and named so.
    #[test]
    fn the_own_call_is_marked_apart_from_others() {
        let _config = TempConfig::new("rail-own-call");
        let api = FakeApi::with_gateway(true, |method, path, _| two_servers(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the other server's topic", |_| {
            api.gateway.subscribed(EVENING, None)
        });
        api.gateway.push(roster(json!([{"u": MIRA, "c": KINO}])));
        wait_for(&mut h, "others' call", |h| {
            about(h, "Spieleabend").is_some_and(|a| a.starts_with("Kino: Mira. "))
        });
        let tile = tile_rect(&h, "Spieleabend").expect("tile");
        // The ring around the last face.
        let ring = tile.max + egui::vec2(-5.0, -15.0);
        let theme = crate::theme::Theme::dark();
        crate::app::testkit::wait_until_idle(&mut h);
        assert_ne!(pixel(&mut h, ring), theme.c.text);

        let client = h.state_mut().app().expect("the app").client().clone();
        client.voice_join(EVENING.parse().expect("uuid"), KINO.parse().expect("uuid"));
        wait_for(&mut h, "the own call", |h| {
            about(h, "Spieleabend")
                .is_some_and(|a| a.starts_with("Du bist hier im Sprachkanal. Kino: "))
        });
        h.run_steps(15);
        assert_eq!(pixel(&mut h, ring), theme.c.text, "the own call's ring");
    }

    /// Someone live while the rail is on screen: the sign grows in once, as a
    /// count does (GEL-508): faint as it appears, whole a moment later, and
    /// whole at once with reduced motion.
    #[test]
    fn a_new_mark_grows_in() {
        let _config = TempConfig::new("rail-marker-grows");
        let api = FakeApi::with_gateway(true, |method, path, _| two_servers(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the other server's topic", |_| {
            api.gateway.subscribed(EVENING, None)
        });
        // The rail draws the server quiet: a frame after the roster is in
        // the client. Without it the call below would come with the
        // snapshot, and stand at once (GEL-536).
        let evening: uuid::Uuid = EVENING.parse().expect("uuid");
        let client = h.state_mut().app().expect("the app").client().clone();
        api.gateway.push(roster(json!([])));
        crate::app::testkit::eventually("the quiet roster", || {
            client.with_state(|s| s.voice.contains_key(&evening))
        });
        h.step();
        let tile = tile_rect(&h, "Spieleabend").expect("tile");
        let sign = on_live(tile);
        let theme = crate::theme::Theme::dark();

        // The Live is in the client before the next frame, as it may be.
        // The first frame that draws the sign is the one to look at: the
        // names for its call lines load from then on (GEL-536).
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO, "s": true, "ls": 1}
        ])));
        crate::app::testkit::eventually("the Live", || {
            client.with_state(|s| !s.rail_calls(evening).is_empty())
        });
        h.step();
        let appearing = pixel(&mut h, sign);
        assert_ne!(appearing, theme.c.live, "not grown yet");
        // `motion::PANEL` is 180 ms; a step is 1/60 s.
        h.run_steps(15);
        assert_eq!(pixel(&mut h, sign), theme.c.live, "grown in");

        crate::screens::settings::prefs::update(&h.ctx, |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        let live = |client: &gelabber_client::Client, wanted: bool| {
            client.with_state(|s| s.rail_calls(evening).is_empty() != wanted)
        };
        api.gateway.push(roster(json!([])));
        crate::app::testkit::eventually("nobody", || live(&client, false));
        h.step();
        assert_ne!(pixel(&mut h, sign), theme.c.live);
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO, "s": true, "ls": 2}
        ])));
        crate::app::testkit::eventually("the next Live", || live(&client, true));
        h.step();
        assert_eq!(pixel(&mut h, sign), theme.c.live, "whole at once");
    }

    /// A focused tile's ring goes under its count, whose rail-coloured ring
    /// cuts it, as on the web (GEL-173).
    #[test]
    fn the_focus_ring_goes_under_the_count() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-focus-count");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::Link, "Server 00").focus();
        crate::widgets::set_keyboard_focus(&h.ctx, true);
        wait_for(&mut h, "the focus on the tile", |h| {
            crate::app::testkit::focused_label(h).as_deref() == Some("Server 00")
        });
        h.run_steps(2);
        let tile = tile_rect(&h, "Server 00").expect("tile");
        // On the ring's page-coloured gap, 22.6px from the tile's middle,
        // in the count's upper part beside its digit.
        let image = h.render().expect("render");
        let [r, g, b, _] = image
            .get_pixel(tile.right() as u32 - 3, tile.bottom() as u32 - 11)
            .0;
        let c = crate::theme::Theme::dark().c;
        let near = |x: egui::Color32, y: egui::Color32| {
            [(x.r(), y.r()), (x.g(), y.g()), (x.b(), y.b())]
                .iter()
                .all(|(a, b)| a.abs_diff(*b) <= 3)
        };
        assert!(!near(c.accent, c.bg), "the ring's gap and the count differ");
        let seen = egui::Color32::from_rgb(r, g, b);
        assert!(near(seen, c.accent), "the count, not the ring: {seen:?}");
    }

    /// The app hears every listed server's Lives, for the marker. A notice
    /// stays where it was before the rail followed them all: a Live on a
    /// server that is neither open nor the call's marks its tile and raises
    /// no toast; the open server's still does. (The system notification and
    /// the cue come from the same queue: the client's test
    /// `a_live_is_queued_only_on_the_open_or_last_server_and_the_calls`.)
    #[test]
    fn a_live_on_another_server_marks_its_tile_and_is_not_announced() {
        use egui_kittest::kittest::By;
        const HOME_VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
        let _config = TempConfig::new("rail-live-quiet");
        let api = FakeApi::with_gateway(true, |method, path, _| two_servers(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the other server's topic", |_| {
            api.gateway.subscribed(EVENING, None)
        });
        // A call there: the app reads the server's names, and so knows all
        // a notice of it would need.
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO}
        ])));
        wait_for(&mut h, "the call on the tile", |h| {
            about(h, "Spieleabend").as_deref() == Some("Kino: Jonas, Mira. Öffnet die Übersicht")
        });
        let goes_live = |server: &str, channel: &str| json!({"op": "sig", "t": "p", "s": server, "c": channel, "u": JONAS, "k": "s"});
        // A toast says which server it is from: "Öffnen: Spieleabend, …".
        let toast = |h: &Harness<'_>, server: &str| {
            let from = format!("Öffnen: {server}, ");
            h.query_all(
                By::new()
                    .predicate(move |n| n.label().is_some_and(|label| label.starts_with(&from))),
            )
            .next()
            .map(|n| n.accesskit_node().label().unwrap_or_default())
        };

        api.gateway.push(goes_live(EVENING, KINO));
        wait_for(&mut h, "the Live on the tile", |h| {
            about(h, "Spieleabend").as_deref()
                == Some("Jonas ist live in Kino, mit Mira. Öffnet die Übersicht")
        });
        crate::app::testkit::wait_until_idle(&mut h);
        assert_eq!(toast(&h, "Spieleabend"), None);

        // The open server's Live is announced as before.
        api.gateway.push(goes_live(HOME, HOME_VOICE));
        wait_for(&mut h, "the open server's toast", |h| {
            toast(h, "Wohnzimmer").is_some()
        });
        assert_eq!(
            toast(&h, "Wohnzimmer").as_deref(),
            Some("Öffnen: Wohnzimmer, Jemand ist live in Wohnzimmer.")
        );
        assert_eq!(toast(&h, "Spieleabend"), None);
    }

    /// The tooltip has one line per call above the line that says where the
    /// tile leads: it grows by one line with each occupied channel.
    #[test]
    fn the_tooltip_has_a_line_for_each_call() {
        let _config = TempConfig::new("rail-call-tooltip");
        let api = FakeApi::with_gateway(true, |method, path, _| two_servers(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the other server's topic", |_| {
            api.gateway.subscribed(EVENING, None)
        });
        wait_for(&mut h, "the tile", |h| {
            tile_rect(h, "Spieleabend").is_some()
        });
        let tile = tile_rect(&h, "Spieleabend").expect("tile");
        let tip = egui::Id::unique(("gelabber-tooltip", tile.left() as i32, tile.top() as i32));
        let height = move |h: &Harness<'_>| tip_height(h, tip);
        h.hover_at(tile.center());
        // Pointing at the tile reads the names; then it says the two lines.
        wait_for(&mut h, "the server's names", |_| {
            api.saw(&format!("GET /servers/{EVENING}"))
        });
        crate::app::testkit::wait_until_idle(&mut h);
        wait_for(&mut h, "the tooltip", |h| height(h).is_some());
        h.run_steps(2);
        let quiet = height(&h).expect("tooltip");

        api.gateway.push(roster(json!([{"u": MIRA, "c": KINO}])));
        wait_for(&mut h, "a line for the call", |h| height(h) != Some(quiet));
        h.run_steps(2);
        let one = height(&h).expect("tooltip");
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": WERKSTATT}
        ])));
        wait_for(&mut h, "a line for the second call", |h| {
            height(h) != Some(one)
        });
        h.run_steps(2);
        let two = height(&h).expect("tooltip");
        // Each line adds the same height (to the rounding of a pixel).
        assert!(one - quiet > 10.0, "{quiet} {one}");
        assert!(
            ((two - one) - (one - quiet)).abs() < 0.5,
            "{quiet} {one} {two}"
        );
    }

    const BELOW: &str = "1 Erwähnung weiter unten";
    const ABOVE: &str = "1 Erwähnung weiter oben";

    /// The id of "Server `n`" in [`sixteen_servers`].
    fn sixteen_id(n: usize) -> String {
        format!("00000000-0000-4000-8000-0000000001{n:02}")
    }

    /// "Server 00" to "Server 15", more than the rail shows at once, with a
    /// mention on the first and on the last but one.
    fn sixteen_servers() -> FakeApi {
        FakeApi::start(true, sixteen_routes)
    }

    fn sixteen_routes(method: &str, path: &str, _: &str) -> Option<Reply> {
        let id = sixteen_id;
        match (method, path) {
            ("GET", "/servers") => Some(Reply::json(json!(
                (0..16)
                    .map(|n| server(&id(n), &format!("Server {n:02}")))
                    .collect::<Vec<_>>()
            ))),
            // What a tile under the pointer reads.
            ("GET", p) if p.starts_with("/servers/") => {
                let n = (0..16).find(|n| p == format!("/servers/{}", id(*n)))?;
                let mut detail = server(&id(n), &format!("Server {n:02}"));
                for list in ["categories", "channels", "members", "roles", "emoji"] {
                    detail[list] = json!([]);
                }
                Some(Reply::json(detail))
            }
            // A mention on the first server and on the last but one.
            ("GET", "/messages/unread") => Some(Reply::json(json!(
                [0usize, 14]
                    .map(|n| json!({
                        "channel_id": format!("00000000-0000-4000-8000-0000000002{n:02}"),
                        "server_id": id(n), "read_message_id": null, "read_at": null,
                        "read_order": null, "membership_at": "2026-01-01T00:00:00Z",
                        "suppress_everyone": false, "content_hidden": false,
                        "latest_order": 5, "unread_count": 1, "mention_count": 1
                    }))
                    .to_vec()
            ))),
            _ => workspace(method, path),
        }
    }

    /// A Live on a server out of view shows in the band at that edge in the
    /// Live colour, before the mention there (GEL-173): the band lies under
    /// the list, on no tile, and each button is centred on the tiles.
    #[test]
    fn a_live_out_of_view_shows_in_the_band_before_the_mention() {
        const LIVE_BELOW: &str = "Live weiter unten";
        let _config = TempConfig::new("rail-live-band");
        let api = FakeApi::with_gateway(true, sixteen_routes);
        let mut h = launcher(&api, "/d");
        let server = sixteen_id(13);
        wait_for(&mut h, "the server's topic", |_| {
            api.gateway.subscribed(&server, None)
        });
        wait_for(&mut h, "the mention's button", |h| pill(h, BELOW).is_some());
        assert_eq!(pill(&h, LIVE_BELOW), None);
        api.gateway
            .push(json!({"op": "sig", "t": "r", "s": server, "snap": [
                {"u": JONAS, "c": KINO, "s": true, "ls": 1}
            ]}));
        wait_for(&mut h, "the Live's button", |h| {
            pill(h, LIVE_BELOW).is_some()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        let live = pill(&h, LIVE_BELOW).expect("live");
        let mention = pill(&h, BELOW).expect("mention");
        assert_eq!(
            live.bottom() + 4.0,
            mention.top(),
            "the Live first, 4px apart"
        );
        let first = tile_rect(&h, "Server 00").expect("first tile");
        assert_eq!(live.center().x, first.center().x);
        assert_eq!(mention.center().x, first.center().x);
        assert_eq!((live.height(), mention.height()), (18.0, 18.0));
        assert!((32.0..=44.0).contains(&mention.width()), "{mention:?}");
        assert_eq!(mention.bottom() + 4.0, 800.0, "at the rail's end");

        click_node(&mut h, "the Live's button", |h| {
            h.query_by_role_and_label(Role::Button, LIVE_BELOW)
                .map(id_of)
        });
        wait_for(&mut h, "the Live in view", |h| {
            pill(h, LIVE_BELOW).is_none()
        });
    }

    /// On a rail too short for a row beside a band, the band stands aside
    /// and the list keeps the room: steady, frame after frame, and back once
    /// the window grows.
    #[test]
    fn a_band_stands_aside_on_a_rail_too_short_for_it() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-band-short");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        wait_until_idle(&mut h);
        // Room for 70px of list: a row, but no band beside it.
        h.set_size(egui::vec2(1280.0, HEADER + 70.0));
        h.run_steps(2);
        let shown: Vec<bool> = (0..12)
            .map(|_| {
                h.step();
                pill(&h, BELOW).is_some()
            })
            .collect();
        assert_eq!(shown, [false; 12], "{shown:?}");
        let first = tile_rect(&h, "Server 00").expect("the first tile");
        assert_eq!(first.top(), HEADER + 16.0, "the list keeps its room");

        h.set_size(egui::vec2(1280.0, 800.0));
        wait_for(&mut h, "the pill again", |h| pill(h, BELOW).is_some());
    }

    /// A button's scroll ends with its server whole in view, also when the
    /// upper band comes with two buttons during the glide and takes their
    /// room from the list's top.
    #[test]
    fn a_band_coming_during_the_glide_leaves_the_server_in_view() {
        use crate::app::testkit::wait_until_idle;
        const LIVE_ABOVE: &str = "Live weiter oben";
        let _config = TempConfig::new("rail-band-glide");
        let api = FakeApi::with_gateway(true, sixteen_routes);
        let mut h = launcher(&api, "/d");
        h.ctx
            .all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::default());
        let server = sixteen_id(1);
        wait_for(&mut h, "the server's topic", |_| {
            api.gateway.subscribed(&server, None)
        });
        api.gateway
            .push(json!({"op": "sig", "t": "r", "s": server, "snap": [
                {"u": JONAS, "c": KINO, "s": true, "ls": 1}
            ]}));
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        wait_until_idle(&mut h);
        click_node(&mut h, "the lower pill", |h| {
            h.query_by_role_and_label(Role::Button, BELOW).map(id_of)
        });
        wait_for(&mut h, "both buttons at the upper edge", |h| {
            pill(h, ABOVE).is_some() && pill(h, LIVE_ABOVE).is_some()
        });
        wait_until_idle(&mut h);
        let reached = tile_rect(&h, "Server 14").expect("the mentioned tile");
        let upper = pill(&h, ABOVE).expect("the upper band").bottom();
        assert!(
            reached.top() > upper && reached.bottom() <= 800.0,
            "{reached:?} {upper}"
        );
    }

    /// The upper band takes its room from the list's top: when it comes as
    /// a server with a mention scrolls out of view, the list scrolls by as
    /// much, so the tiles stay where the scroll left them.
    #[test]
    fn the_tiles_keep_their_place_when_the_upper_band_comes() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-band-shift");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        wait_until_idle(&mut h);
        let place = |h: &Harness<'_>| tile_rect(h, "Server 05").expect("tile").top();
        let start = place(&h);
        h.event(egui::Event::PointerMoved(
            tile_rect(&h, "Server 03").expect("tile").center(),
        ));
        // Server 00's middle (38px down) passes the list's upper edge.
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -60.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        wait_for(&mut h, "the pill at the upper edge", |h| {
            pill(h, ABOVE).is_some()
        });
        wait_until_idle(&mut h);
        assert_eq!(place(&h), start - 60.0, "where the wheel left it");
        assert_eq!(pill(&h, ABOVE).expect("pill").top(), HEADER + 4.0);
    }

    /// A mention on a server that scrolled out of view shows as "Neue
    /// Erwähnung" at that edge of the list, and a click scrolls there
    /// (GEL-173).
    #[test]
    fn a_mention_out_of_view_shows_a_pill_that_scrolls_there() {
        let _config = TempConfig::new("rail-mention-pill");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        // The app's scroll glides; egui_kittest switches that off.
        h.ctx
            .all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::default());
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        // The first server's mention is in view: nothing at the upper edge.
        assert_eq!(pill(&h, ABOVE), None);
        let first = tile_rect(&h, "Server 00").expect("first tile");
        let below = pill(&h, BELOW).expect("pill");
        assert_eq!(below.center().x, first.center().x, "centred on the tiles");
        // No wider than a tile.
        assert!((32.0..=44.0).contains(&below.width()), "{below:?}");

        click_node(&mut h, "the lower pill", |h| {
            h.query_by_role_and_label(Role::Button, BELOW).map(id_of)
        });
        // The list scrolls down: that mention is in view, and the first
        // server's is now above.
        wait_for(&mut h, "the pill at the upper edge", |h| {
            pill(h, ABOVE).is_some() && pill(h, BELOW).is_none()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        let above = pill(&h, ABOVE).expect("pill");
        assert_eq!(above.top(), HEADER + 4.0, "4px under the list's upper edge");
        let reached = tile_rect(&h, "Server 14").expect("the mentioned tile");
        assert!(
            reached.top() > above.bottom(),
            "{reached:?} under {above:?}"
        );
        assert!(
            reached.bottom() < below.bottom() + 4.0,
            "{reached:?} in the list"
        );
        // The list scrolls, and its bar's gutter does not cut the tile's
        // count: its right end is drawn, 2px inside its 59px.
        let image = h.render().expect("render");
        let [r, g, b, _] = image
            .get_pixel(reached.right() as u32 + 3, reached.bottom() as u32 - 4)
            .0;
        assert_eq!(
            egui::Color32::from_rgb(r, g, b),
            crate::theme::Theme::dark().c.accent,
            "the count's right end"
        );

        click_node(&mut h, "the upper pill", |h| {
            h.query_by_role_and_label(Role::Button, ABOVE).map(id_of)
        });
        wait_for(&mut h, "the pill at the lower edge again", |h| {
            pill(h, BELOW).is_some() && pill(h, ABOVE).is_none()
        });
    }

    /// A pill used with the keyboard hands its focus to the server it
    /// scrolls to: the pill goes once that tile is in view, and the focus
    /// would go with it.
    #[test]
    fn the_focus_goes_from_the_pill_to_the_server_it_reveals() {
        use crate::app::testkit::{focused_label, wait_until_idle};
        let _config = TempConfig::new("rail-pill-focus");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::Button, BELOW).focus();
        wait_for(&mut h, "the focus on the pill", |h| {
            focused_label(h).as_deref() == Some(BELOW)
        });
        h.key_press(egui::Key::Enter);
        wait_for(&mut h, "the pill at the upper edge", |h| {
            pill(h, ABOVE).is_some() && pill(h, BELOW).is_none()
        });
        wait_until_idle(&mut h);
        assert_eq!(focused_label(&h).as_deref(), Some("Server 14"));
        // The upper band comes before the list in Tab order.
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Tab);
        wait_for(&mut h, "the focus on the upper band", |h| {
            focused_label(h).as_deref() == Some(ABOVE)
        });
    }

    /// Clicks the pill `label` and says each place the list was at from
    /// then until the pill at the other edge (`other`) shows and the app is
    /// still: the top of a tile that is in the list before and after.
    fn places_after_click(
        h: &mut Harness<'static>,
        label: &'static str,
        other: &'static str,
    ) -> Vec<f32> {
        use crate::app::testkit::{click_now, wait_until, wait_until_idle};
        fn place(h: &Harness<'_>) -> f32 {
            tile_rect(h, "Server 08").expect("tile").top()
        }
        wait_until_idle(h);
        let mut seen = vec![place(h)];
        click_now(h, "the pill", |h| {
            h.query_by_role_and_label(Role::Button, label).map(id_of)
        });
        wait_until(h, "the pill at the other edge", |h| {
            let at = place(h);
            if seen.last() != Some(&at) {
                seen.push(at);
            }
            pill(h, other).is_some() && pill(h, label).is_none()
        });
        wait_until_idle(h);
        let at = place(h);
        if seen.last() != Some(&at) {
            seen.push(at);
        }
        seen
    }

    /// The pill's scroll glides; with reduced motion the list is at its
    /// place in one step. The harness moves the app's clock a 60th of a
    /// second per frame, so a glide (0.1 to 0.3 s) shows as places in
    /// between.
    #[test]
    fn the_pills_scroll_is_one_jump_under_reduced_motion() {
        let _config = TempConfig::new("rail-pill-reduced-motion");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        // egui_kittest switches the scroll animation off for every harness;
        // the app runs with egui's own, which it does not change.
        h.ctx
            .all_styles_mut(|s| s.scroll_animation = egui::style::ScrollAnimation::default());
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        let glide = places_after_click(&mut h, BELOW, ABOVE);
        assert!(glide.len() > 2, "a glide passes places between: {glide:?}");
        crate::screens::settings::prefs::update(&h.ctx, |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        let jump = places_after_click(&mut h, ABOVE, BELOW);
        assert_eq!(jump.len(), 2, "there in one step: {jump:?}");
    }

    /// The rail as the stand-in keeps it: servers by their number, and
    /// folders.
    type Rail = Arc<Mutex<serde_json::Value>>;

    /// "Server 00" and on, `count` of them, which keep the arrangement they
    /// are given (GEL-189, GEL-192); the second value is that arrangement,
    /// `PUT /users/me/rail`'s `items`.
    fn arranged_servers(count: usize) -> (FakeApi, Rail) {
        let items: Vec<_> = (0..count)
            .map(|n| json!({"server": sixteen_id(n)}))
            .collect();
        let rail: Rail = Arc::new(Mutex::new(json!(items)));
        let kept = rail.clone();
        let api = FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/servers") => {
                let placed = placed(&kept.lock().expect("rail"));
                let list = placed.into_iter().map(|(id, folder)| {
                    let mut entry = server(&id, &format!("Server {}", &id[id.len() - 2..]));
                    entry["rail_folder"] = folder;
                    entry
                });
                Some(Reply::json(json!(list.collect::<Vec<_>>())))
            }
            ("PUT", "/users/me/rail") => {
                let sent: serde_json::Value = serde_json::from_str(body).expect("json");
                *kept.lock().expect("rail") = sent["items"].clone();
                Some(Reply::status(204, json!(null)))
            }
            _ => {
                let mut reply = sixteen_routes(method, path, body)?;
                if let ("GET", Some(asked)) = (method, path.strip_prefix("/servers/")) {
                    let placed = placed(&kept.lock().expect("rail"));
                    let own = placed.into_iter().find(|(id, _)| id == asked);
                    reply.body["rail_folder"] = own.map_or(json!(null), |(_, folder)| folder);
                }
                Some(reply)
            }
        });
        (api, rail)
    }

    /// The servers of `items`, top to bottom, each with its folder.
    fn placed(items: &serde_json::Value) -> Vec<(String, serde_json::Value)> {
        let id = |id: &serde_json::Value| id.as_str().expect("an id").to_owned();
        let mut servers = Vec::new();
        for item in items.as_array().expect("items") {
            let folder = &item["folder"];
            let look =
                json!({"id": folder["id"], "name": folder["name"], "color": folder["color"]});
            match folder["servers"].as_array() {
                Some(inside) => servers.extend(inside.iter().map(|one| (id(one), look.clone()))),
                None => servers.push((id(&item["server"]), json!(null))),
            }
        }
        servers
    }

    /// What is kept, "0 (1 2) 3" for a folder of the servers 1 and 2.
    fn kept(rail: &Rail) -> String {
        let number = |id: &serde_json::Value| {
            let id = id.as_str().expect("an id");
            let number: usize = id[id.len() - 2..].parse().expect("a number");
            number.to_string()
        };
        let rail = rail.lock().expect("rail");
        let words = rail.as_array().expect("items").iter().map(|item| {
            match item["folder"]["servers"].as_array() {
                Some(inside) => {
                    let inside: Vec<String> = inside.iter().map(number).collect();
                    format!("({})", inside.join(" "))
                }
                None => number(&item["server"]),
            }
        });
        words.collect::<Vec<_>>().join(" ")
    }

    /// The servers' numbers as the rail shows them, top to bottom.
    fn numbers(h: &Harness<'_>) -> Vec<usize> {
        let mut tiles: Vec<(f32, usize)> = (0..16)
            .filter_map(|n| {
                let tile = tile_rect(h, &format!("Server {n:02}"))?;
                Some((tile.top(), n))
            })
            .collect();
        tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
        tiles.into_iter().map(|(_, n)| n).collect()
    }

    fn hold(h: &mut Harness<'_>, pos: egui::Pos2, pressed: bool) {
        hold_by(h, egui::PointerButton::Primary, pos, pressed);
    }

    fn hold_by(h: &mut Harness<'_>, button: egui::PointerButton, pos: egui::Pos2, pressed: bool) {
        h.event(egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }

    /// Presses on `name`'s tile and carries it to the height `y`.
    fn carry(h: &mut Harness<'_>, name: &str, y: f32) -> egui::Pos2 {
        carry_by(h, egui::PointerButton::Primary, name, y)
    }

    fn carry_by(
        h: &mut Harness<'_>,
        button: egui::PointerButton,
        name: &str,
        y: f32,
    ) -> egui::Pos2 {
        let from = tile_rect(h, name).expect("tile").center();
        h.hover_at(from);
        h.step();
        hold_by(h, button, from, true);
        let to = egui::pos2(from.x, y);
        for at in [from.lerp(to, 0.5), to, to] {
            h.hover_at(at);
            h.step();
        }
        to
    }

    /// GEL-189: a tile dropped between two others goes there, is written,
    /// and stays once the list is read again; the page does not change.
    #[test]
    fn a_dragged_tile_goes_where_it_is_dropped() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-drag");
        let (api, rail) = arranged_servers(4);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2, 3]);
        wait_until_idle(&mut h);
        // Into the gap over the last one: those between make room.
        let top = |h: &Harness<'_>, n: usize| {
            tile_rect(h, &format!("Server {n:02}")).expect("tile").top()
        };
        let (from, gap) = (top(&h, 1), top(&h, 3) - 8.0);
        let at = carry(&mut h, "Server 00", gap + 6.0);
        let moving = top(&h, 1);
        assert!(
            moving < from && moving > from - 60.0,
            "on its way: {moving}"
        );
        h.run_steps(15);
        assert_eq!(top(&h, 1), from - 60.0, "it made room");
        assert_eq!(top(&h, 3), gap + 8.0, "the one behind stays");
        // In the middle of that room, where a tile lay before.
        let at = egui::pos2(at.x, gap - 30.0);
        h.hover_at(at);
        h.step();
        hold(&mut h, at, false);
        wait_for(&mut h, "the new order", |h| numbers(h) == [1, 2, 0, 3]);
        assert!(
            h.query_by_role_and_label(Role::Status, "Position 3 von 4")
                .is_some()
        );
        wait_until_idle(&mut h);
        assert_eq!(numbers(&h), [1, 2, 0, 3]);
        assert_eq!(kept(&rail), "1 2 0 3");
        assert_eq!(h.state_mut().app().expect("app").nav().route().path(), "/d");
    }

    /// With reduced motion the others stand in their new places at once.
    #[test]
    fn the_tiles_make_room_at_once_with_reduced_motion() {
        let _config = TempConfig::new("rail-drag-reduced");
        let (api, _) = arranged_servers(4);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2, 3]);
        crate::app::testkit::wait_until_idle(&mut h);
        crate::screens::settings::prefs::update(&h.ctx, |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        let from = tile_rect(&h, "Server 01").expect("tile").top();
        let last = tile_rect(&h, "Server 03").expect("tile").top();
        carry(&mut h, "Server 00", last - 2.0);
        assert_eq!(tile_rect(&h, "Server 01").expect("tile").top(), from - 60.0);
    }

    /// In the smallest window two servers stand whole on the rail, over the
    /// account, also under people who wrote, and a click opens them.
    #[test]
    fn two_servers_stay_in_reach_in_the_smallest_window() {
        let _config = TempConfig::new("rail-smallest");
        let api = FakeApi::start(true, |method, path, body| match (method, path) {
            ("GET", "/dms") => {
                let mut dm = json!({
                    "id": JONAS_DM, "blocked": false,
                    "last_message_at": "2026-09-01T10:00:00Z",
                    "peer": {"id": JONAS, "username": "jonas", "display_name": "Jonas"}
                });
                dm["unread_count"] = json!(2);
                Some(Reply::json(json!([dm])))
            }
            _ => sixteen_routes(method, path, body),
        });
        let mut h = launcher(&api, "/d");
        h.set_size(egui::vec2(480.0, 360.0));
        wait_for(&mut h, "the servers", |h| {
            tile_rect(h, "Server 01").is_some()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        let account = h
            .query_all_by_role(Role::Button)
            .map(|n| n.rect())
            .filter(|r| r.left() < 64.0 && r.bottom() > 300.0 && r.width() < 64.0)
            .map(|r| r.top())
            .fold(360.0, f32::min);
        for name in ["Server 00", "Server 01"] {
            let tile = tile_rect(&h, name).expect("tile");
            assert!(
                tile.top() >= HEADER && tile.bottom() <= account,
                "{name}: {tile:?}"
            );
        }
        click_node(&mut h, "the second tile", |h| {
            h.query_all_by_role_and_label(Role::Link, "Server 01")
                .find(|n| n.rect().left() < 64.0)
                .map(id_of)
        });
        wait_for_path(&mut h, &format!("/s/{}", sixteen_id(1)));
    }

    /// Esc puts a carried tile back, and so does the gap beside its place.
    #[test]
    fn a_tile_stays_after_esc_or_beside_its_place() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-drag-esc");
        let (api, _) = arranged_servers(4);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2, 3]);
        wait_until_idle(&mut h);
        let last = tile_rect(&h, "Server 03").expect("tile").bottom();
        let at = carry(&mut h, "Server 00", last);
        h.key_press(egui::Key::Escape);
        h.step();
        hold(&mut h, at, false);
        let second = tile_rect(&h, "Server 01").expect("tile").top();
        let at = carry(&mut h, "Server 00", second);
        hold(&mut h, at, false);
        wait_until_idle(&mut h);
        assert_eq!(numbers(&h), [0, 1, 2, 3]);
        assert!(!api.saw("PUT /users/me/rail"));
    }

    /// Only the left button moves a tile: the right one opens its menu.
    #[test]
    fn the_other_buttons_move_no_tile() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-drag-buttons");
        let (api, _) = arranged_servers(4);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2, 3]);
        wait_until_idle(&mut h);
        let last = tile_rect(&h, "Server 03").expect("tile").bottom();
        for button in [egui::PointerButton::Secondary, egui::PointerButton::Middle] {
            let at = carry_by(&mut h, button, "Server 00", last);
            hold_by(&mut h, button, at, false);
            wait_until_idle(&mut h);
            assert_eq!(numbers(&h), [0, 1, 2, 3], "{button:?}");
        }
        assert!(!api.saw("PUT /users/me/rail"));
    }

    /// Strg/⌘+Umschalt+↑/↓ moves the focused tile, which keeps the focus and
    /// stays in view; at the end nothing happens.
    #[test]
    fn the_keys_move_the_focused_tile() {
        use crate::app::testkit::{focused_label, wait_until_idle};
        use crate::screens::shell::overlays::shortcut_sheet::{Row, press};
        let _config = TempConfig::new("rail-order-keys");
        let (api, rail) = arranged_servers(3);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2]);
        wait_until_idle(&mut h);
        h.get_by_role_and_label(Role::Link, "Server 00").focus();
        h.step();
        let (up, down) = (0, 1);
        for (key, shown) in [
            (down, [1, 0, 2]),
            (down, [1, 2, 0]),
            (down, [1, 2, 0]),
            (up, [1, 0, 2]),
        ] {
            press(&mut h, Row::MoveServer, key);
            h.run_steps(3);
            assert_eq!(numbers(&h), shown);
            assert_eq!(focused_label(&h).as_deref(), Some("Server 00"));
        }
        assert!(
            h.query_by_role_and_label(Role::Status, "Position 2 von 3")
                .is_some()
        );
        wait_until_idle(&mut h);
        assert_eq!(kept(&rail), "1 0 2");
    }

    /// The tile's menu moves it, greyed out at the end.
    #[test]
    fn the_menu_moves_a_tile() {
        use crate::app::testkit::{click_role, focused_label, wait_until_idle};
        let _config = TempConfig::new("rail-order-menu");
        let (api, rail) = arranged_servers(3);
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| numbers(h) == [0, 1, 2]);
        wait_until_idle(&mut h);
        // The list's one Tab stop, then down.
        h.get_by_role_and_label(Role::Link, "Server 00").focus();
        h.run_steps(2);
        for _ in 0..2 {
            h.key_press(egui::Key::ArrowDown);
            h.run_steps(2);
        }
        wait_for(&mut h, "the focus on the tile", |h| {
            focused_label(h).as_deref() == Some("Server 02")
        });
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        crate::app::testkit::choose(&mut h, &["Mehr"]);
        wait_for(&mut h, "the menu", |h| {
            h.query_by_role_and_label(Role::MenuItem, "Nach unten")
                .is_some()
        });
        assert!(
            h.get_by_role_and_label(Role::MenuItem, "Nach unten")
                .accesskit_node()
                .is_disabled()
        );
        click_role(&mut h, Role::MenuItem, "Nach oben");
        wait_for(&mut h, "the new order", |h| numbers(h) == [0, 2, 1]);
        wait_until_idle(&mut h);
        assert_eq!(kept(&rail), "0 2 1");
    }

    /// Tabs to Wohnzimmer's tile on the rail and opens its menu with
    /// Umschalt+F10 (`row_menu::menu_key`). The page can be up before the
    /// server list is: until it arrives the rail has no tile to Tab to.
    fn open_tile_menu(h: &mut egui_kittest::Harness<'_, crate::Launcher>) {
        use egui_kittest::kittest::{By, NodeT};
        crate::app::testkit::wait_until_idle(h);
        let on_tile = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all(By::new().predicate(|n| n.is_focused()))
                .next()
                .is_some_and(|n| {
                    n.rect().left() < 64.0
                        && n.accesskit_node().label().as_deref() == Some("Wohnzimmer")
                })
        };
        for _ in 0..8 {
            if on_tile(h) {
                break;
            }
            h.key_press(egui::Key::Tab);
            h.run_steps(2);
        }
        assert!(on_tile(h), "the tile has focus");
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        h.run_steps(3);
    }

    /// The tile's menu invites to its server: the shared dialog opens and
    /// looks up the caller's links (GEL-193).
    #[test]
    fn the_server_tile_s_menu_invites() {
        use egui::accesskit::Role;
        let _config = TempConfig::new("rail-tile-invite");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", p) if p == format!("/servers/{HOME}/invites/mine") => {
                Some(Reply::json(json!([])))
            }
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        crate::app::testkit::wait_for_label(&mut h, "allgemein");
        open_tile_menu(&mut h);
        crate::app::testkit::click_role(&mut h, Role::MenuItem, "Leute einladen");
        let mine = format!("GET /servers/{HOME}/invites/mine");
        wait_for(&mut h, "the lookup of own links", |_| api.saw(&mine));
    }

    /// A member leaves a server from its tile while elsewhere: it asks
    /// first, and the page stays where it was (GEL-193).
    #[test]
    fn the_server_tile_s_menu_leaves_and_keeps_the_page() {
        use crate::app::testkit::{click, member_workspace, wait_for_label};
        use egui::accesskit::Role;
        let _config = TempConfig::new("rail-tile-leave");
        let api = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let mut h = launcher(&api, "/d");
        open_tile_menu(&mut h);
        crate::app::testkit::click_role(&mut h, Role::MenuItem, "Server verlassen");
        wait_for_label(&mut h, "Server „Wohnzimmer“ verlassen?");
        click(&mut h, "Verlassen");
        let leave = format!("POST /servers/{HOME}/leave");
        wait_for(&mut h, "the leave", |_| api.saw(&leave));
        crate::app::testkit::wait_until_idle(&mut h);
        assert_eq!(h.state_mut().app().expect("app").nav().route().path(), "/d");
    }
}
