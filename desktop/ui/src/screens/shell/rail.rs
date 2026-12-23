//! The server rail (components/ServerRail.tsx, index.css `.server-rail`):
//! the DM button, the inbox button under it (GEL-221), the avatars of unread direct messages, one tile per server
//! with its edge pill, unread count, call marker and tooltip, the bands at
//! the list's edges for a mention or a Live out of view (GEL-173), and
//! under the list a line and the "Server hinzufügen" and "Entdecken" tiles
//! (GEL-74). The servers can be ordered (`order`, GEL-189) and grouped in
//! folders (`folders`, GEL-192).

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
use super::row_menu::{self, Owner};
use super::state::{self, AddStep};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::initials::{tile_initials, tile_tone};
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner, motion};
use crate::widgets::count_badge;
use crate::widgets::tooltip::{Lead, Side, Tooltip};

const TILE: f32 = 44.0;
/// `RAIL_DMS_MAX` (dms/railDms.ts): the DM button counts the rest.
const RAIL_DMS_MAX: usize = 5;
/// The padding above and below the rows of `.server-rail-scroll` and
/// `.server-rail-dms`.
const LIST_PAD: f32 = 8.0;
/// The 52px line of the DM button and the inbox button's row under it
/// (`.server-inbox-tile`: 40px and 4px below): what comes under them
/// starts this far down.
const HEADER: f32 = 52.0 + 44.0;

/// The rail's rows: a tile, and the gap of "Dichte" (GEL-236) shared above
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
        Rect::from_min_size(
            pos2(area.left() + 10.0, area.top() + self.tile_top(index)),
            Vec2::splat(TILE),
        )
    }

    /// The scrolled content with `count` rows.
    fn content(self, count: usize) -> f32 {
        self.top(count) + LIST_PAD
    }

    /// `.server-rail-footer`'s gap.
    fn footer_gap(self) -> f32 {
        self.gap - 4.0
    }
}

/// A server tile's marker (`railMarker`, voice/railCalls.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    /// Someone is in one of its voice channels.
    Voice,
    /// This device sits in one of them.
    Own,
    /// Someone there is live.
    Live,
}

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

/// `railMarker`: a Live first, then the own call, then anyone's.
fn rail_marker(calls: &[gelabber_client::store::RailCall], own: bool) -> Option<Marker> {
    if calls.iter().any(|call| call.live) {
        Some(Marker::Live)
    } else if own {
        Some(Marker::Own)
    } else {
        (!calls.is_empty()).then_some(Marker::Voice)
    }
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
fn leads(target: &Target) -> String {
    match target {
        Target::Overview => shell::rail_opens_overview().to_owned(),
        Target::Channel { name: None, .. } => shell::rail_opens_last().to_owned(),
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
    }
}

/// The tooltip's last line: `leads`, short, as it shows on every hover
/// (GEL-508).
fn to(target: &Target) -> String {
    match target {
        Target::Overview => shell::rail_to_overview().to_owned(),
        Target::Channel { name: None, .. } => shell::rail_to_last().to_owned(),
        Target::Channel {
            name: Some(name),
            kind: ChannelKind::Voice,
            ..
        } => shell::rail_to_voice(name),
        Target::Channel {
            name: Some(name),
            kind,
            ..
        } => shell::rail_to_channel(&common::channel_tag(*kind, name)),
    }
}

/// What a screen reader hears of the marker: the call lines say who is in
/// voice and who is live, so its label stands in only while they are not
/// known (GEL-508). That this device sits there only the label says.
fn marker_label(marker: Option<Marker>, has_lines: bool) -> Option<&'static str> {
    match marker {
        Some(Marker::Own) => Some(shell::rail_own_label()),
        _ if has_lines => None,
        Some(Marker::Live) => Some(shell::rail_live_label()),
        Some(Marker::Voice) => Some(shell::rail_voice_label()),
        None => None,
    }
}

/// `badgeSeen` (messages/badgeEntrance.ts) for a tile's marker: one that
/// appears while the rail is on screen, after the server's voice snapshot,
/// grows in once; one that is there at first, or comes with the snapshot,
/// does not (GEL-508).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MarkerSeen {
    /// The roster held the server's seats.
    loaded: bool,
    shown: bool,
    /// When it appeared, while it grows in and is still there.
    since: Option<f64>,
}

fn marker_seen(previous: Option<MarkerSeen>, loaded: bool, shown: bool, now: f64) -> MarkerSeen {
    let since = match previous {
        None => None,
        Some(_) if !shown => None,
        Some(was) if was.loaded && !was.shown => Some(now),
        Some(was) => was.since,
    };
    MarkerSeen {
        loaded,
        shown,
        since,
    }
}

/// How far a marker has grown in: 0 as it appears, 1 after `--lr-dur`, as
/// the web's `lr-badge-in`; at once under reduced motion.
fn marker_grown(seen: MarkerSeen, now: f64, reduced: bool) -> f32 {
    match seen.since {
        Some(since) if !reduced => (((now - since) as f32) / motion::STANDARD).clamp(0.0, 1.0),
        _ => 1.0,
    }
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

/// The tooltip's line for what is unread.
fn unread_summary(badge: gelabber_client::Badge) -> Option<String> {
    match badge.count {
        1..=99 => Some(shell::rail_mentions(badge.count as u64)),
        100.. => Some(shell::rail_mentions_over99().to_owned()),
        _ => badge.dot.then(|| shell::rail_unread().to_owned()),
    }
}

/// `outOfView` (components/railEdges.ts): the tiles `flagged` above and
/// below the visible part of the list, as row indexes, the nearest first.
/// `top` is how far the list is scrolled, `height` what it shows; a tile is
/// above once its middle has left at the top, below once its bottom edge is
/// cut: its count sits at the bottom corner (GEL-508).
fn out_of_view(
    grid: Grid,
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
        let middle = grid.tile_top(index) + TILE / 2.0;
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
    marker: Option<Marker>,
    /// The roster has the server's seats: a marker after that is news.
    roster_loaded: bool,
    /// The tooltip's lines about its calls, each after its lead.
    calls: Vec<(Lead, String)>,
    /// "+1 weiterer Sprachkanal".
    more_calls: Option<String>,
    /// Someone there is live (`marker` may say the own call instead).
    live: bool,
    /// The requests to join that wait for the account's answer (GEL-146).
    join_requests: u64,
    target: Target,
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, active: Option<Uuid>, dm_active: bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, c.rail);
    crate::widgets::hairline_v(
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
    // Unread DMs show as avatars under the button (GEL-65); it counts the
    // rest, and the requests that wait for an answer (GEL-242).
    let (unread_dms, dm_unread, requests, last_dm) = app.client.with_state(|s| {
        let unread: Vec<RailDm> = s
            .rail_dms(now, RAIL_DMS_MAX)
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
        common::fill(&painter, home, theme.radius.md, c.hover);
    }
    common::focus_visible(ui, &response, home, theme.radius.md);
    icons::paint_centered(
        &painter,
        Icon::Chat,
        home,
        27.0,
        if lit { c.accent_text } else { c.text },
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

    // Servers: 8px padding, 60px rows; the footer follows the list.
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
                let marker = rail_marker(&calls, own == Some(server.id));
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
                    marker,
                    roster_loaded: s.voice.contains_key(&server.id),
                    calls: texts,
                    more_calls: (more > 0).then(|| shell::rail_more_calls(more as u64)),
                    live: marker == Some(Marker::Live),
                    join_requests: s.open_join_requests(server.id),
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
    let grid = Grid::of(ui.ctx());
    // `.server-rail-footer`: 5px, the 1px line, its gaps, 16px under it.
    let foot = grid.footer_gap() + TILE;
    let footer_h = 5.0 + 1.0 + foot + 16.0 + if discover { foot } else { 0.0 };
    let can_order = app.client.with_state(|s| s.arranges_rail());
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
    let content_h = grid.content(count) + drop_room;

    // `.server-rail-dms`: 8px padding and rows as the servers', then a
    // 28px line; the server list starts under it. On a short rail the DMs
    // give way first and scroll, down to one row (`rail_heights`).
    let header = rect.top() + HEADER;
    let dm_content = if unread_dms.is_empty() {
        0.0
    } else {
        grid.content(unread_dms.len())
    };
    let line_h = if unread_dms.is_empty() { 0.0 } else { 1.0 };
    let (dm_h, list_h) = rail_heights(
        grid,
        rect.bottom() - header - footer_h - line_h,
        dm_content,
        content_h,
    );
    unread_dms_block(
        ui,
        app,
        &theme,
        rect,
        Rect::from_min_size(pos2(rect.left(), header), Vec2::new(rect.width(), dm_h)),
        dm_content,
        &unread_dms,
        home_id,
    );
    if !unread_dms.is_empty() {
        painter.rect_filled(
            Rect::from_center_size(
                pos2(rect.left() + 10.0 + TILE / 2.0, header + dm_h + 0.5),
                Vec2::new(28.0, 1.0),
            ),
            0.0,
            c.border_strong,
        );
    }
    let list_top = header + dm_h + line_h;
    let full = Rect::from_min_size(pos2(rect.left(), list_top), Vec2::new(rect.width(), list_h));
    // A mention or a Live on a server out of view (GEL-173): a band at that
    // edge, under the DM line or over the foot, takes its room from the
    // list, so it lies on no tile. Last frame's bands, as the list is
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
    let by_mouse = can_order && !arranging::by_finger(ui);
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
    common::list_hint(ui, list, Id::unique("rail-list"), common::list_hint_text());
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
    // The bar floats over the list: its gutter would cut the tiles' right
    // edge, their counts and call markers once the list scrolls.
    child.spacing_mut().scroll.floating_allocated_width = 0.0;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("rail-scroll")
        .max_height(list.height());
    if let Some(offset) = shift {
        area = area.vertical_scroll_offset(offset);
    }
    let scrolled = area
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(rect.width(), content_h), egui::Sense::hover());
            if !loaded {
                let still = failed || motion::reduced(ui.ctx());
                let alpha = if still {
                    1.0
                } else {
                    ui.ctx().request_repaint();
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
                return;
            }
            for (i, row) in rows.iter().enumerate() {
                if let Row::Folder {
                    look,
                    servers,
                    open: true,
                } = row
                {
                    let top = area.top() + grid.top(i);
                    let bottom = area.top() + grid.top(i + 1 + servers.len());
                    let margin = grid.gap / 4.0;
                    let y = egui::Rangef::new(top + margin, bottom - margin);
                    folders::panel(ui, &theme, look, area.x_range(), y);
                }
            }
            for (i, row) in rows.iter().enumerate() {
                let tile = grid.tile(area, i);
                let item = row.item();
                if reveal == Some(i) {
                    // With reduced motion the list is there at once (the
                    // web's `behavior: "auto"`); egui glides by default.
                    ui.scroll_to_rect(tile, Some(egui::Align::Center));
                    // The pill goes once this tile is in view, and the
                    // focus it had would go with it: it comes here.
                    ui.memory_mut(|m| m.request_focus(item));
                }
                let stop = roved.is_stop(i, 0) || ui.memory(|m| m.has_focus(item));
                let mut response = common::click_stop(ui, tile, item, stop);
                if by_mouse {
                    response = response.interact(egui::Sense::DRAG);
                    if let Some(drop) =
                        order::drag(ui, &response, row.id(), &rows, grid, list, area.top())
                    {
                        moved = Some((row.id(), order::Move::Drop(drop)));
                    }
                }
                if can_order
                    && response.has_focus()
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
                    folder.tile(ui, app, &theme, tile, &response, active, own, is_carried);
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
                    id,
                    name,
                    badge,
                    muted,
                    ..
                } = server;
                let is_active = active == Some(*id);
                // The names of channels and people: read for a server with
                // a call, else when the tile is pointed at or focused, as
                // the web's tile prefetches its server; pointed at, names
                // that have grown old are read again.
                let pointed = response.hovered() || response.has_focus();
                if server.marker.is_some() || pointed {
                    app.client.load_server_names(*id, pointed);
                }
                let summary = unread_summary(*badge)
                    .or_else(|| muted.then(|| shell::server_menu_muted().to_owned()));
                let requests = (server.join_requests > 0)
                    .then(|| shell::rail_join_requests(server.join_requests));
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
                let to = to(&server.target);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
                // What the marker and the tooltip show, for a screen reader
                // (the web's `aria-describedby`): the unread state, then the
                // calls and where the tile leads.
                let about = marker_label(server.marker, !server.calls.is_empty())
                    .into_iter()
                    .chain(server.calls.iter().map(|(_, text)| text.as_str()))
                    .chain(server.more_calls.as_deref())
                    .chain(requests.as_deref())
                    .chain(inside.as_deref())
                    .chain([leads.as_str()])
                    .collect::<Vec<_>>()
                    .join(". ");
                let description = match common::unread_label(*badge) {
                    Some(unread) => format!("{unread} {about}"),
                    None => about,
                };
                ui.ctx()
                    .accesskit_node_builder(response.id, |node| node.set_description(description));
                // Its menu: mark read, mute, notifications.
                if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
                    row_menu::open(ui.ctx(), Owner::Server(*id, name.clone()), tile, Some(item));
                }
                // The open menu takes the tooltip's place.
                if !is_carried && !row_menu::is_open_for(ui.ctx(), *id) {
                    // Who is in voice in the text colour, the unread line
                    // muted, where a click leads the quietest.
                    Tooltip::new(name)
                        .calls(
                            server
                                .calls
                                .iter()
                                .map(|(lead, text)| (*lead, text.as_str())),
                        )
                        .detail(server.more_calls.as_deref())
                        .detail(summary.as_deref())
                        .detail(requests.as_deref())
                        .quiet(Some(&to))
                        .on_hover_or_focus(&response, Side::Right);
                }
                let square = is_active || response.hovered();
                server_tile(ui, app, &theme, tile, server, square);
                // The focus ring goes under the marker and the count, whose
                // rail-coloured rings cut it, not them.
                let radius = if square { theme.radius.lg } else { TILE / 2.0 };
                common::focus_visible(ui, &response, tile, radius);
                let seen_id = Id::unique(("rail-marker-seen", *id));
                let now = ui.input(|i| i.time);
                let seen = marker_seen(
                    ui.data(|d| d.get_temp::<MarkerSeen>(seen_id)),
                    server.roster_loaded,
                    server.marker.is_some(),
                    now,
                );
                ui.data_mut(|d| d.insert_temp(seen_id, seen));
                if let Some(marker) = server.marker {
                    let reduced = motion::reduced(ui.ctx());
                    let grown = marker_grown(seen, now, reduced);
                    if grown < 1.0 {
                        ui.ctx().request_repaint();
                    }
                    call_marker(ui.painter(), &theme, tile, marker, *muted, grown);
                }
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
                if badge.count > 0 {
                    count_badge(
                        ui.painter(),
                        ui,
                        tile.max + Vec2::splat(5.0),
                        badge.count.min(u32::MAX as i64) as u32,
                        Some(c.rail),
                    );
                }
                if server.join_requests > 0 {
                    requests_badge(ui, &theme, tile, server.join_requests);
                }
                if response.clicked() {
                    let target = match server.target {
                        Target::Channel { id, .. } => Some(id),
                        Target::Overview => None,
                    };
                    clicked = Some((*id, target));
                }
                ui.set_opacity(opacity);
                if let Some(drag) = carried.filter(|_| is_carried)
                    && let Some((over, tile)) =
                        arranging::carried_ui(ui, drag.grab, Vec2::splat(TILE))
                {
                    server_tile(&over, app, &theme, tile, server, square);
                }
            }
            order::mark(ui, &theme, &layout, grid, list, area);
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
        let (live_above, live_below) = out_of_view(grid, rows.len(), top, height, |i| {
            server_of(rows[i].id()).is_some_and(|server| server.live)
        });
        let (mention_above, mention_below) =
            out_of_view(grid, rows.len(), top, height, |i| mentions[i] > 0);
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
            let tile_top = grid.tile_top(index);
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

    // `.server-rail-separator`, then "Server hinzufügen".
    painter.rect_filled(
        Rect::from_center_size(
            pos2(rect.left() + 10.0 + TILE / 2.0, full.bottom() + 5.5),
            Vec2::new(28.0, 1.0),
        ),
        0.0,
        c.border_strong,
    );
    let add = Rect::from_min_size(
        pos2(
            rect.left() + 10.0,
            full.bottom() + 5.0 + 1.0 + grid.footer_gap(),
        ),
        Vec2::splat(TILE),
    );
    let response =
        common::click(ui, add, Id::unique("rail-add")).on_hover_text(shell::rail_add_server());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, shell::rail_add_server())
    });
    let radius = action_tile(
        ui,
        &theme,
        add,
        Id::unique("rail-add-radius"),
        Icon::Plus,
        20.0,
        response.hovered(),
        false,
    );
    common::focus_visible(ui, &response, add, radius);
    if response.clicked() {
        super::dialogs::open_add(ui.ctx(), AddStep::Choose);
    }
    if discover {
        let tile = add.translate(Vec2::new(0.0, foot));
        discover_tile(ui, app, &theme, tile);
    }
}

/// How `.server-rail-dms` and the server list share the `avail` height
/// between the DM button and the footer (index.css): the DMs give way first,
/// down to one row (`min-height`), then the servers. Their contents are
/// `dms` (0 without any) and `servers` high.
fn rail_heights(grid: Grid, avail: f32, dms: f32, servers: f32) -> (f32, f32) {
    let dm_min = dms.min(grid.content(1));
    let dm_h = dms.min((avail - servers).max(dm_min));
    let list_h = servers.min(avail - dm_h).max(0.0);
    (dm_h, list_h)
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

/// The unread DMs in `block`, scrolling when it is shorter than `content`.
/// Read, an avatar leaves; when it held the focus (or its menu did), the
/// focus goes to the avatar now in its place, else to the DM button
/// `home`, as the web's `UnreadDms` does.
#[allow(clippy::too_many_arguments)]
fn unread_dms_block(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    rail: Rect,
    block: Rect,
    content: f32,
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
    if !dms.is_empty() {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(block));
        child.set_clip_rect(block);
        egui::ScrollArea::vertical()
            .id_salt("rail-dm-scroll")
            .max_height(block.height())
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(&mut child, |ui| {
                let (area, _) =
                    ui.allocate_exact_size(Vec2::new(rail.width(), content), egui::Sense::hover());
                for (i, dm) in dms.iter().enumerate() {
                    let tile = grid.tile(area, i);
                    if unread_dm_tile(ui, app, theme, rail.left(), tile, dm) {
                        holding = Some((dm.channel, i));
                    }
                }
            });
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
/// button like the DM button's, muted at rest; its tooltip names Strg+I.
fn inbox_button(ui: &mut Ui, theme: &Theme, rect: Rect) {
    let c = &theme.c;
    let id = Id::unique("rail-inbox");
    let response = common::click(ui, rect, id).on_hover_text(shell::rail_inbox_tip());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, shell::inbox_title()));
    if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.md, c.hover);
    }
    common::focus_visible(ui, &response, rect, theme.radius.md);
    let color = if response.hovered() {
        c.accent_text
    } else {
        c.muted
    };
    icons::paint_centered(ui.painter(), Icon::Inbox, rect, 22.0, color);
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
        22.0,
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
    size: f32,
    hovered: bool,
    active: bool,
) -> f32 {
    let c = &theme.c;
    let t = ui.ctx().animate_bool_with_time(
        id,
        active || hovered,
        motion::time(ui.ctx(), motion::FAST),
    );
    let round = theme.radius.lg * 2.2;
    let radius = round + (theme.radius.lg - round) * t;
    let (fill, fg) = if active {
        (c.selected, c.accent_text)
    } else if hovered {
        (c.hover, c.accent_text)
    } else {
        (c.surface, c.muted)
    };
    ui.painter().rect_filled(tile, corner(radius), fill);
    icons::paint_centered(ui.painter(), icon, tile, size, fg);
    radius
}

/// One server tile: tint and letters (or the icon), round at rest and the
/// theme's corner while `square`, hovered or active. The edge pill marks the
/// active one; an accent ring would read as the keyboard focus ring.
fn server_tile(ui: &Ui, app: &AppCtx, theme: &Theme, tile: Rect, server: &Server, square: bool) {
    let id = Id::unique(("rail-radius", server.id));
    let t = ui
        .ctx()
        .animate_bool_with_time(id, square, motion::time(ui.ctx(), motion::FAST));
    let round = theme.radius.lg * 2.2;
    let radius = round + (theme.radius.lg - round) * t;
    let style = TextStyle::new(15.0, 600.0, 1.0).tracking(0.01);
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

/// `.server-tile-call`: someone is in a voice channel of the server. On
/// the tile's upper corner (the count keeps the lower one), the count's
/// 18px and its ring in the rail's colour, a 13px glyph cut out in the
/// rail's colour: others' calls in `muted`, the own call in `online`, as
/// the channel list marks it; a Live in its own colour and the LIVE tag's
/// rounded rectangle, 22px wide. Faded with a muted server's tile. `grown`
/// scales it in from half its size and fades it in, as the count's
/// entrance on the web (GEL-508).
fn call_marker(
    painter: &egui::Painter,
    theme: &Theme,
    tile: Rect,
    marker: Marker,
    muted: bool,
    grown: f32,
) {
    let c = theme.c;
    let (fill, ink, icon) = match marker {
        Marker::Live => (c.live, c.on_live, Icon::Live),
        Marker::Own => (c.online, c.rail, Icon::Speaker),
        Marker::Voice => (c.muted, c.rail, Icon::Speaker),
    };
    let width = if marker == Marker::Live { 22.0 } else { 18.0 };
    let scale = 0.5 + 0.5 * grown;
    let face = Rect::from_center_size(
        pos2(tile.right() + 5.0 - width / 2.0, tile.top() + 4.0),
        Vec2::new(width, 18.0) * scale,
    );
    let radius = if marker == Marker::Live {
        theme.radius.sm
    } else {
        9.0
    } * scale;
    let fade = |x: Color32| crate::theme::mix(c.rail, x, if muted { 0.6 } else { 1.0 });
    let appear = |x: Color32| x.gamma_multiply(grown);
    painter.rect_filled(
        face.expand(2.0 * scale),
        corner(radius + 2.0 * scale),
        appear(c.rail),
    );
    painter.rect_filled(face, corner(radius), appear(fade(fill)));
    icons::paint_centered(painter, icon, face, 13.0 * scale, appear(fade(ink)));
}

/// `.server-tile-requests`: requests to join wait for an answer (GEL-146).
/// On the corner across from the unread count, in the text colour and with
/// its glyph, so the two never read as one number.
fn requests_badge(ui: &Ui, theme: &Theme, tile: Rect, count: u64) {
    let c = theme.c;
    let label = if count > 9 {
        "9+".to_owned()
    } else {
        count.to_string()
    };
    let block = Block::single(ui, &label, TextStyle::new(11.0, 700.0, 1.0), c.rail);
    let badge = Rect::from_min_size(
        tile.min - Vec2::splat(5.0),
        Vec2::new(4.0 + 11.0 + 2.0 + block.width() + 4.0, 18.0),
    );
    let painter = ui.painter();
    painter.rect_filled(badge.expand(2.0), corner(theme.radius.sm + 2.0), c.rail);
    painter.rect_filled(badge, corner(theme.radius.sm), c.text);
    let middle = badge.center().y;
    icons::paint(
        painter,
        Icon::UserPlus,
        pos2(badge.left() + 4.0, middle - 5.5),
        11.0,
        c.rail,
    );
    block.paint(
        painter,
        pos2(badge.left() + 17.0, middle - block.height() / 2.0),
    );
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
            motion::time(ui.ctx(), motion::STANDARD),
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
    let style = TextStyle::new(11.0, 700.0, 1.0);
    let (fill, ink) = match kind {
        Jump::Live => (c.live, c.on_live),
        Jump::Mentions(_) => (c.accent, c.accent_ink),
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
        let up = |x: u8| (f32::from(x) * 1.08).round().min(255.0) as u8;
        Color32::from_rgb(up(fill.r()), up(fill.g()), up(fill.b()))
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
    painter.rect_filled(rect, corner(radius), fade(fill));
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
    let shown = ui
        .ctx()
        .animate_value_with_time(id, height, motion::time(ui.ctx(), motion::FAST));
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

    /// The DMs give way first, down to one row; then the servers.
    #[test]
    fn a_short_rail_shrinks_the_dms_before_the_servers() {
        use super::rail_heights;
        // Room for all.
        assert_eq!(rail_heights(GRID, 600.0, 316.0, 196.0), (316.0, 196.0));
        // The DMs scroll; the servers keep their height.
        assert_eq!(rail_heights(GRID, 400.0, 316.0, 196.0), (204.0, 196.0));
        // The DMs keep one row; the servers get the rest.
        assert_eq!(rail_heights(GRID, 200.0, 316.0, 196.0), (76.0, 124.0));
        assert_eq!(rail_heights(GRID, 50.0, 316.0, 196.0), (76.0, 0.0));
        // Without DMs the list has it all, as before.
        assert_eq!(rail_heights(GRID, 100.0, 0.0, 196.0), (0.0, 100.0));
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
                "id": JONAS_DM, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas",
                         "avatar_url": null}
            }]))),
            ("GET", "/messages/unread") => Some(Reply::json(json!([{
                "channel_id": JONAS_DM, "server_id": null, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                "suppress_everyone": false,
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
                "id": JONAS_DM, "kind": "dm", "created_at": "2026-12-16T10:00:00Z",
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
        Marker, Target, call_text, leads, marker_grown, marker_label, marker_seen, out_of_view,
        rail_target, to,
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

    /// Where a tile leads, and what its tooltip says about it.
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
        assert_eq!(leads(&Target::Overview), "Öffnet die Übersicht");
        // The tooltip says it short (GEL-508).
        assert_eq!(to(&Target::Overview), "→ Übersicht");
        // The channel last open, by its name once the channels are known.
        let unnamed = rail_target(Some(general), false, None);
        assert_eq!(leads(&unnamed), "Öffnet den zuletzt geöffneten Kanal");
        assert_eq!(to(&unnamed), "→ Zuletzt geöffneter Kanal");
        assert!(matches!(unnamed, Target::Channel { id, .. } if id == general));
        assert_eq!(
            leads(&rail_target(Some(general), false, Some(&channels))),
            "Öffnet #allgemein"
        );
        assert_eq!(
            leads(&rail_target(Some(kino), false, Some(&channels))),
            "Öffnet den Sprachkanal Kino"
        );
        assert_eq!(
            to(&rail_target(Some(general), false, Some(&channels))),
            "→ #allgemein"
        );
        assert_eq!(
            to(&rail_target(Some(kino), false, Some(&channels))),
            "→ Sprachkanal Kino"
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
        assert_eq!(call_text(&line(&["Ada"], 0, true)), "Live · Lounge: Ada");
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
        assert_eq!(out_of_view(GRID, 20, 0.0, 300.0, at(&[])), none);
        // In view: nothing to point at.
        assert_eq!(out_of_view(GRID, 20, 0.0, 300.0, at(&[0, 4])), none);
        // Each side, the nearest first.
        assert_eq!(
            out_of_view(GRID, 20, 300.0, 120.0, at(&[0, 3, 5, 9, 12])),
            (vec![3, 0], vec![9, 12])
        );
        // Below, the bottom edge decides (GEL-508): row 10's count sits at
        // 660, so a tile cut under its middle is still below.
        assert_eq!(
            out_of_view(GRID, 20, 0.0, 639.0, at(&[10])),
            (vec![], vec![10])
        );
        assert_eq!(
            out_of_view(GRID, 20, 0.0, 659.0, at(&[10])),
            (vec![], vec![10])
        );
        assert_eq!(out_of_view(GRID, 20, 0.0, 660.0, at(&[10])), none);
        // Above, the middle: row 10's is at 638.
        assert_eq!(out_of_view(GRID, 20, 637.0, 100.0, at(&[10])), none);
        assert_eq!(
            out_of_view(GRID, 20, 639.0, 100.0, at(&[10])),
            (vec![10], vec![])
        );
        // A list not laid out yet shows none.
        assert_eq!(out_of_view(GRID, 20, 0.0, 0.0, at(&[10])), none);
    }

    /// The marker's label only while the call lines are not known; the own
    /// call's always (GEL-508).
    #[test]
    fn the_markers_label_stands_in_for_unknown_call_lines() {
        assert_eq!(
            marker_label(Some(Marker::Voice), false),
            Some("Im Sprachkanal")
        );
        assert_eq!(marker_label(Some(Marker::Voice), true), None);
        assert_eq!(
            marker_label(Some(Marker::Live), false),
            Some("Live im Sprachkanal")
        );
        assert_eq!(marker_label(Some(Marker::Live), true), None);
        assert_eq!(
            marker_label(Some(Marker::Own), true),
            Some("Du bist hier im Sprachkanal")
        );
        assert_eq!(marker_label(None, false), None);
    }

    /// A marker that comes after the server's snapshot grows in once over
    /// 180ms; one there from the start, or with the snapshot, does not
    /// (GEL-508).
    #[test]
    fn a_new_marker_grows_in_once() {
        let first = marker_seen(None, true, true, 0.0);
        assert_eq!(marker_grown(first, 0.0, false), 1.0);
        // The snapshot brings it: no entrance.
        let unknown = marker_seen(None, false, false, 0.0);
        let snapshot = marker_seen(Some(unknown), true, true, 1.0);
        assert_eq!(marker_grown(snapshot, 1.0, false), 1.0);
        // Quiet, then a call.
        let quiet = marker_seen(Some(snapshot), true, false, 2.0);
        let call = marker_seen(Some(quiet), true, true, 3.0);
        assert_eq!(marker_grown(call, 3.0, false), 0.0);
        assert!((marker_grown(call, 3.09, false) - 0.5).abs() < 0.01);
        let still = marker_seen(Some(call), true, true, 3.1);
        assert_eq!(still.since, Some(3.0));
        assert_eq!(marker_grown(still, 3.2, false), 1.0);
        // Under reduced motion it is there at once.
        assert_eq!(marker_grown(call, 3.0, true), 1.0);
        // Gone, then back: a new entrance.
        let gone = marker_seen(Some(still), true, false, 4.0);
        assert_eq!(gone.since, None);
        assert_eq!(marker_seen(Some(gone), true, true, 5.0).since, Some(5.0));
    }

    fn server(id: &str, name: &str) -> serde_json::Value {
        json!({
            "id": id, "name": name, "owner_id": JONAS, "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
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
                    json!({"user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false,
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
                "suppress_everyone": false,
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
    /// app follows every listed server's voice roster, marks the tile with a
    /// speaker, or with the on-air sign while someone is live, and says who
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
        // On the marker's 18px disc, under its 13px sign.
        let on_marker = egui::pos2(tile.right() - 4.5, tile.top() + 11.0);
        let theme = crate::theme::Theme::dark();
        let pixel = |h: &mut Harness<'_>| {
            let image = h.render().expect("render");
            let [r, g, b, _] = image.get_pixel(on_marker.x as u32, on_marker.y as u32).0;
            egui::Color32::from_rgb(r, g, b)
        };
        let quiet = pixel(&mut h);
        assert!(quiet != theme.c.muted && quiet != theme.c.live, "{quiet:?}");

        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "m": true}
        ])));
        wait_for(&mut h, "the call on the tile", |h| {
            about(h, "Spieleabend").as_deref() == Some("Kino: Jonas, Mira. Öffnet die Übersicht")
        });
        assert_eq!(pixel(&mut h), theme.c.muted, "others' call");

        // Jonas goes live, and Lena sits down in the workshop.
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "s": true, "ls": 1},
            {"u": crate::app::testkit::LENA, "c": WERKSTATT}
        ])));
        wait_for(&mut h, "the Live on the tile", |h| {
            about(h, "Spieleabend").as_deref()
                == Some("Jonas ist live in Kino, mit Mira. Werkstatt: Lena. Öffnet die Übersicht")
        });
        assert_eq!(pixel(&mut h), theme.c.live, "the on-air sign's tag");

        // Everyone left: the marker goes.
        api.gateway.push(roster(json!([])));
        wait_for(&mut h, "the tile to be quiet again", |h| {
            about(h, "Spieleabend").as_deref() == Some("Öffnet die Übersicht")
        });
        assert_eq!(pixel(&mut h), quiet);

        click_node(&mut h, "the tile", |h| {
            h.query_all_by_role_and_label(Role::Link, "Spieleabend")
                .find(|n| n.rect().left() < 64.0)
                .map(id_of)
        });
        wait_for_path(&mut h, &format!("/s/{EVENING}"));
    }

    /// The own call is marked apart from others' (GEL-173): in the green
    /// the channel list gives it, and named so.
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
        let on_marker = egui::pos2(tile.right() - 4.5, tile.top() + 11.0);
        let pixel = |h: &mut Harness<'_>| {
            let image = h.render().expect("render");
            let [r, g, b, _] = image.get_pixel(on_marker.x as u32, on_marker.y as u32).0;
            egui::Color32::from_rgb(r, g, b)
        };
        let theme = crate::theme::Theme::dark();
        assert_eq!(pixel(&mut h), theme.c.muted);

        let client = h.state_mut().app().expect("the app").client().clone();
        client.voice_join(EVENING.parse().expect("uuid"), KINO.parse().expect("uuid"));
        wait_for(&mut h, "the own call", |h| {
            about(h, "Spieleabend")
                .is_some_and(|a| a.starts_with("Du bist hier im Sprachkanal. Kino: "))
        });
        assert_eq!(pixel(&mut h), theme.c.online, "the own call's green");
    }

    /// A marker that comes while the rail is on screen grows in once, as a
    /// count does (GEL-508): faint as it appears, whole a moment later. One
    /// that came with the server's first snapshot stands at once (above).
    #[test]
    fn a_new_call_marker_grows_in() {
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
        let on_marker = egui::pos2(tile.right() - 4.5, tile.top() + 11.0);
        let pixel = |h: &mut Harness<'_>| {
            let image = h.render().expect("render");
            let [r, g, b, _] = image.get_pixel(on_marker.x as u32, on_marker.y as u32).0;
            egui::Color32::from_rgb(r, g, b)
        };
        let theme = crate::theme::Theme::dark();

        // The call is in the client before the next frame, as it may be.
        // The first frame that draws the marker is the one to look at: the
        // names for its call lines load from then on (GEL-536).
        api.gateway.push(roster(json!([{"u": MIRA, "c": KINO}])));
        crate::app::testkit::eventually("the call", || {
            client.with_state(|s| !s.rail_calls(evening).is_empty())
        });
        h.step();
        let appearing = pixel(&mut h);
        assert_ne!(appearing, theme.c.muted, "not grown yet");
        // `--lr-dur` is 180ms; a step is 1/60s.
        h.run_steps(15);
        assert_eq!(pixel(&mut h), theme.c.muted, "grown in");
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
                        "suppress_everyone": false,
                        "latest_order": 5, "unread_count": 1, "mention_count": 1
                    }))
                    .to_vec()
            ))),
            _ => workspace(method, path),
        }
    }

    /// A Live on a server out of view shows in the band at that edge in the
    /// Live colour, before the mention there (GEL-173): the band lies
    /// between the list and its foot, on no tile, and each button is
    /// centred on the tiles.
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
        // Over the foot, 4px above its line.
        let add = h
            .query_by_role_and_label(Role::Button, "Server hinzufügen")
            .expect("the foot")
            .rect();
        assert_eq!(mention.bottom() + 4.0 + 5.0 + 1.0 + 12.0, add.top());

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
        // The foot's height under the list, which ends 18px over "+".
        let add = |h: &Harness<'_>| {
            h.query_by_role_and_label(Role::Button, "Server hinzufügen")
                .expect("the foot")
                .rect()
        };
        let foot = 800.0 - (add(&h).top() - 18.0);
        // Room for 40px of list: less than a band and a row.
        h.set_size(egui::vec2(1280.0, HEADER + 40.0 + foot));
        h.run_steps(2);
        let shown: Vec<bool> = (0..12)
            .map(|_| {
                h.step();
                pill(&h, BELOW).is_some()
            })
            .collect();
        assert_eq!(shown, [false; 12], "{shown:?}");
        assert_eq!(
            add(&h).top() - 18.0 - HEADER,
            40.0,
            "the list keeps its room"
        );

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
        let add = h
            .query_by_role_and_label(Role::Button, "Server hinzufügen")
            .expect("the foot")
            .rect();
        let reached = tile_rect(&h, "Server 14").expect("the mentioned tile");
        assert!(reached.bottom() + 18.0 <= add.top(), "{reached:?} {add:?}");
        let last = tile_rect(&h, "Server 15").expect("the last tile");
        assert_eq!(last.bottom() + 16.0 + 18.0, add.top(), "{last:?} {add:?}");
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
        // The list scrolls to its end: that mention is in view, and the first
        // server's is now above.
        wait_for(&mut h, "the pill at the upper edge", |h| {
            pill(h, ABOVE).is_some() && pill(h, BELOW).is_none()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        // The upper band that came with it did not push the list's end out
        // of view: the last tile ends 16px over the list's lower edge, 18px
        // over "Server hinzufügen".
        let add = h
            .query_by_role_and_label(Role::Button, "Server hinzufügen")
            .expect("the foot")
            .rect();
        let last = tile_rect(&h, "Server 15").expect("the last tile");
        assert_eq!(last.bottom() + 16.0 + 18.0, add.top(), "{last:?} {add:?}");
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
        let (top, end) = (glide[0], glide[glide.len() - 1]);

        crate::screens::settings::prefs::update(&h.ctx, |p| {
            p.motion = crate::screens::settings::prefs::Motion::Reduce;
        });
        let jump = places_after_click(&mut h, ABOVE, BELOW);
        assert_eq!(jump, [end, top], "there in one step");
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
        // Into the gap over the last one.
        let gap = tile_rect(&h, "Server 03").expect("tile").top() - 8.0;
        let at = carry(&mut h, "Server 00", gap + 6.0);
        let image = h.render().expect("render");
        let line = image.get_pixel(at.x as u32 - 26, gap as u32).0;
        let accent = crate::theme::Theme::dark().c.accent;
        assert_eq!(line[..3], accent.to_array()[..3], "the line in the gap");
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

    /// A v0.30 server keeps no arrangement: no entries, no keys and no drag
    /// (remove in v0.32).
    #[test]
    fn a_server_without_an_order_offers_no_moves() {
        use crate::app::testkit::wait_until_idle;
        let _config = TempConfig::new("rail-order-none");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the servers", |h| {
            tile_rect(h, "Server 02").is_some()
        });
        wait_until_idle(&mut h);
        let before = numbers(&h);
        let third = tile_rect(&h, "Server 02").expect("tile").bottom();
        let at = carry(&mut h, "Server 00", third);
        hold(&mut h, at, false);
        h.get_by_role_and_label(Role::Link, "Server 00").focus();
        h.step();
        let keys = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        h.key_press_modifiers(keys, egui::Key::ArrowDown);
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        h.run_steps(3);
        assert!(
            h.query_by_role_and_label(Role::MenuItem, "Server verlassen")
                .is_some()
        );
        for entry in ["Nach unten", "Zu Ordner hinzufügen…"] {
            assert!(h.query_by_role_and_label(Role::MenuItem, entry).is_none());
        }
        wait_until_idle(&mut h);
        assert_eq!(numbers(&h), before);
        assert!(!api.saw("PUT /users/me/rail"));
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
