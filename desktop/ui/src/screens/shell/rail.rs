//! The server rail (components/ServerRail.tsx, index.css `.server-rail`):
//! the DM button, the avatars of unread direct messages, one tile per server
//! with its edge pill, unread count, call marker and tooltip, the "Neue
//! Erwähnung" pills over the list's edges (GEL-173), and under the list a
//! line and the "Server hinzufügen" and "Entdecken" tiles (GEL-74).

use egui::{Color32, CornerRadius, Id, Rect, Ui, Vec2, pos2};
use gelabber_client::store::RailCallLine;
use gelabber_client::{Channel, ChannelKind};
use gelabber_i18n::shell;
use uuid::Uuid;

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
use crate::widgets::tooltip::{Side, Tooltip};

/// `TILE_PX`: one server row.
const ROW: f32 = 60.0;
const TILE: f32 = 44.0;
/// `RAIL_DMS_MAX` (dms/railDms.ts): the DM button counts the rest.
const RAIL_DMS_MAX: usize = 5;
/// The list's padding and half of what a row leaves around its tile: the
/// first tile starts this far under the top of the scrolled content.
const LIST_PAD: f32 = 16.0;

/// A server tile's marker (`railMarker`, voice/railCalls.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    /// Someone is in one of its voice channels.
    Voice,
    /// And someone there is live.
    Live,
}

/// Where a server's tile leads (`RailTarget`, servers/lastChannel.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Overview,
    /// `name` is `None` until the server's channels are known.
    Channel {
        id: Uuid,
        name: Option<String>,
        voice: bool,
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
            voice: false,
        };
    };
    match channels.iter().find(|c| c.id == id) {
        Some(channel) => Target::Channel {
            id,
            name: Some(channel.name.clone()),
            voice: channel.kind == ChannelKind::Voice,
        },
        None => Target::Overview,
    }
}

/// The tooltip's last line: where a click on the tile leads.
fn leads(target: &Target) -> String {
    match target {
        Target::Overview => shell::rail_opens_overview().to_owned(),
        Target::Channel { name: None, .. } => shell::rail_opens_last().to_owned(),
        Target::Channel {
            name: Some(name),
            voice: true,
            ..
        } => shell::rail_opens_voice(name),
        Target::Channel {
            name: Some(name), ..
        } => shell::rail_opens_channel(name),
    }
}

/// One tooltip line of a call: "Lounge: Ada, Bo +2".
fn call_text(line: &RailCallLine) -> String {
    let names = line.names.join(", ");
    let people = if line.names.is_empty() {
        shell::rail_call_count(line.more as u64)
    } else if line.more > 0 {
        shell::rail_call_people_more(&names, line.more as u64)
    } else {
        names
    };
    if line.live {
        shell::rail_call_live(&line.channel, &people)
    } else {
        shell::rail_call(&line.channel, &people)
    }
}

/// `mentionsOutOfView` (components/railEdges.ts): the nearest server with a
/// mention above and below the visible part of the list, as row indexes.
/// `top` is how far the list is scrolled, `height` what it shows; a tile is
/// out of view once its middle is.
fn mentions_out_of_view(
    count: usize,
    top: f32,
    height: f32,
    mentioned: impl Fn(usize) -> bool,
) -> (Option<usize>, Option<usize>) {
    let (mut above, mut below) = (None, None);
    if height <= 0.0 {
        return (above, below);
    }
    for index in (0..count).filter(|i| mentioned(*i)) {
        let middle = LIST_PAD + ROW * index as f32 + TILE / 2.0;
        // The last one above is the nearest; so is the first one below.
        if middle < top {
            above = Some(index);
        } else if middle > top + height && below.is_none() {
            below = Some(index);
        }
    }
    (above, below)
}

/// What one server's tile shows and says.
struct Server {
    id: Uuid,
    name: String,
    icon: Option<String>,
    badge: gelabber_client::Badge,
    muted: bool,
    marker: Option<Marker>,
    /// The tooltip's lines about its calls.
    calls: Vec<String>,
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
    // rest.
    let (unread_dms, dm_badge, last_dm) = app.client.with_state(|s| {
        let unread: Vec<(Uuid, String, Option<String>, i64)> = s
            .rail_dms(now, RAIL_DMS_MAX)
            .into_iter()
            .map(|(dm, count)| {
                (
                    dm.id,
                    dm.peer.name.clone(),
                    dm.peer.avatar_url.clone(),
                    count,
                )
            })
            .collect();
        let on_rail: Vec<Uuid> = unread.iter().map(|(id, ..)| *id).collect();
        let last = memory.dm.filter(|id| s.dm(*id).is_some());
        (unread, s.dms_badge(now, &on_rail), last)
    });
    let home_id = Id::unique("rail-home");
    let response = common::click(ui, home, home_id).on_hover_text(shell::rail_dms());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, shell::rail_dms()));
    common::describe_unread(ui, &response, dm_badge);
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

    // Servers: 8px padding, 60px rows; the footer follows the list.
    let servers = app.client.with_state(|s| {
        s.servers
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
                let marker = match calls.iter().any(|call| call.live) {
                    _ if calls.is_empty() => None,
                    true => Some(Marker::Live),
                    false => Some(Marker::Voice),
                };
                let (lines, more) = s.rail_call_lines(server.id, &calls);
                let mut texts: Vec<String> = lines.iter().map(call_text).collect();
                if more > 0 {
                    texts.push(shell::rail_more_calls(more as u64));
                }
                Server {
                    id: server.id,
                    name: server.name.clone(),
                    icon: server.icon_url.clone(),
                    badge,
                    muted,
                    marker,
                    calls: texts,
                    target: rail_target(
                        memory.channels.get(&server.id).copied(),
                        !calls.is_empty(),
                        s.detail(server.id).map(|d| d.channels.as_slice()),
                    ),
                }
            })
            .collect::<Vec<_>>()
    });
    let loaded = app.client.with_state(|s| s.servers_loaded);
    // A failed load shows its error on the page: the placeholders rest.
    let failed = !loaded && super::home::bootstrap_failed(ui.ctx(), app.client, loaded);
    // "Entdecken" under "Server hinzufügen", while there is a directory.
    let discover = crate::screens::discover::enabled(ui.ctx(), app) == Some(true);
    // `.server-rail-footer`: 5px, the 1px line, 12px gaps, 16px under it.
    let footer_h = 5.0 + 1.0 + 12.0 + TILE + 16.0 + if discover { 12.0 + TILE } else { 0.0 };
    let count = if loaded { servers.len() } else { 3 };
    let content_h = LIST_PAD + ROW * count as f32;

    // `.server-rail-dms`: 8px padding and 60px rows as the servers', then a
    // 28px line; the server list starts under it. On a short rail the DMs
    // give way first and scroll, down to one row (`rail_heights`).
    let header = rect.top() + 52.0;
    let dm_content = if unread_dms.is_empty() {
        0.0
    } else {
        16.0 + ROW * unread_dms.len() as f32
    };
    let line_h = if unread_dms.is_empty() { 0.0 } else { 1.0 };
    let (dm_h, list_h) = rail_heights(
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
    let list = Rect::from_min_size(pos2(rect.left(), list_top), Vec2::new(rect.width(), list_h));
    let mut clicked: Option<(Uuid, Option<Uuid>)> = None;
    // The server list is one Tab stop; ↑ and ↓ move between servers.
    let nav: Vec<common::NavRow> = servers
        .iter()
        .map(|server| {
            let item = Id::unique(("rail-server", server.id));
            common::NavRow {
                key: item,
                items: vec![item],
            }
        })
        .collect();
    let preferred = servers.iter().position(|s| active == Some(s.id));
    let roved = if loaded {
        common::rove(ui, Id::unique("rail-list"), &nav, preferred)
    } else {
        common::Roved::default()
    };
    common::list_hint(ui, list, Id::unique("rail-list"), common::list_hint_text());
    // A click on a "Neue Erwähnung" pill: the row to scroll to.
    let reveal_id = Id::unique("rail-reveal");
    let reveal: Option<usize> = ui.ctx().data_mut(|d| d.remove_temp(reveal_id));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list);
    // The bar floats over the list: its gutter would cut the tiles' right
    // edge, their counts and call markers once the list scrolls.
    child.spacing_mut().scroll.floating_allocated_width = 0.0;
    let scrolled = egui::ScrollArea::vertical()
        .id_salt("rail-scroll")
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(rect.width(), content_h), egui::Sense::hover());
            if !loaded {
                let t = ui.input(|i| i.time) as f32;
                // `lr-placeholder-pulse`: 1 → .45, 1.4s alternate.
                let phase = (t / 1.4) % 2.0;
                let k = if phase < 1.0 { phase } else { 2.0 - phase };
                let alpha = if failed {
                    1.0
                } else {
                    1.0 - 0.55 * (0.5 - 0.5 * (k * std::f32::consts::PI).cos())
                };
                for i in 0..3 {
                    let tile = Rect::from_min_size(
                        pos2(area.left() + 10.0, area.top() + LIST_PAD + ROW * i as f32),
                        Vec2::splat(TILE),
                    );
                    ui.painter().circle_filled(
                        tile.center(),
                        TILE / 2.0,
                        c.surface.gamma_multiply(alpha),
                    );
                }
                if !failed {
                    ui.ctx().request_repaint();
                }
                return;
            }
            for (i, server) in servers.iter().enumerate() {
                let Server {
                    id,
                    name,
                    badge,
                    muted,
                    ..
                } = server;
                let tile = Rect::from_min_size(
                    pos2(area.left() + 10.0, area.top() + LIST_PAD + ROW * i as f32),
                    Vec2::splat(TILE),
                );
                let item = Id::unique(("rail-server", *id));
                if reveal == Some(i) {
                    // With reduced motion the list is there at once (the
                    // web's `behavior: "auto"`); egui glides by default.
                    let glide = if crate::screens::settings::prefs::get(ui.ctx()).reduced_motion {
                        egui::style::ScrollAnimation::none()
                    } else {
                        ui.style().scroll_animation
                    };
                    ui.scroll_to_rect_animation(tile, Some(egui::Align::Center), glide);
                    // The pill goes once this tile is in view, and the
                    // focus it had would go with it: it comes here.
                    ui.memory_mut(|m| m.request_focus(item));
                }
                let is_active = active == Some(*id);
                let stop = roved.is_stop(i, 0) || ui.memory(|m| m.has_focus(item));
                let response = common::click_stop(ui, tile, item, stop);
                if roved.has_focus_within(i)
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                    })
                {
                    ui.scroll_to_rect(tile, None);
                }
                // The names of channels and people: read for a server with
                // a call, else when the tile is pointed at or focused, as
                // the web's tile prefetches its server; pointed at, names
                // that have grown old are read again.
                let pointed = response.hovered() || response.has_focus();
                if server.marker.is_some() || pointed {
                    app.client.load_server_names(*id, pointed);
                }
                let summary = if badge.count > 0 {
                    Some(if badge.count > 99 {
                        shell::rail_mentions_over99().to_owned()
                    } else {
                        shell::rail_mentions(badge.count as u64)
                    })
                } else if badge.dot {
                    Some(shell::rail_unread().to_owned())
                } else if *muted {
                    Some(shell::server_menu_muted().to_owned())
                } else {
                    None
                };
                let leads = leads(&server.target);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
                // What the marker and the tooltip show, for a screen reader
                // (the web's `aria-describedby`): the unread state, then the
                // calls and where the tile leads.
                let about = match server.marker {
                    Some(Marker::Live) => Some(shell::rail_live_label()),
                    Some(Marker::Voice) => Some(shell::rail_voice_label()),
                    None => None,
                }
                .into_iter()
                .chain(server.calls.iter().map(String::as_str))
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
                if !row_menu::is_open_for(ui.ctx(), *id) {
                    Tooltip::new(name)
                        .details(server.calls.iter().map(String::as_str))
                        .detail(summary.as_deref())
                        .detail(Some(&leads))
                        .on_hover_or_focus(&response, Side::Right);
                }
                server_tile(
                    ui,
                    app,
                    &theme,
                    tile,
                    *id,
                    name,
                    server.icon.as_deref(),
                    is_active,
                    response.hovered(),
                    *muted,
                );
                if let Some(marker) = server.marker {
                    call_marker(ui.painter(), &theme, tile, marker, *muted);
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
                if badge.count > 0 {
                    count_badge(
                        ui.painter(),
                        ui,
                        tile.max + Vec2::splat(5.0),
                        badge.count.min(u32::MAX as i64) as u32,
                        Some(c.rail),
                    );
                }
                let radius = if is_active || response.hovered() {
                    theme.radius.lg
                } else {
                    TILE / 2.0
                };
                common::focus_visible(ui, &response, tile, radius);
                if response.clicked() {
                    let target = match server.target {
                        Target::Channel { id, .. } => Some(id),
                        Target::Overview => None,
                    };
                    clicked = Some((*id, target));
                }
            }
        });
    // A mention on a server that scrolled out of view (GEL-173): a pill at
    // that edge of the list, and a click scrolls there.
    if loaded {
        let (above, below) = mentions_out_of_view(
            servers.len(),
            scrolled.state.clamped_offset().y,
            scrolled.inner_rect.height(),
            |i| servers[i].badge.count > 0,
        );
        for (index, up) in [(above, true), (below, false)] {
            if let Some(index) = index
                && mention_pill(ui, &theme, list, up)
            {
                ui.ctx().data_mut(|d| d.insert_temp(reveal_id, index));
                ui.ctx().request_repaint();
            }
        }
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
            pos2(rect.left() + 10.0 + TILE / 2.0, list.bottom() + 5.5),
            Vec2::new(28.0, 1.0),
        ),
        0.0,
        c.border_strong,
    );
    let add = Rect::from_min_size(
        pos2(rect.left() + 10.0, list.bottom() + 5.0 + 1.0 + 12.0),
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
        let tile = Rect::from_min_size(pos2(add.left(), add.bottom() + 12.0), Vec2::splat(TILE));
        discover_tile(ui, app, &theme, tile);
    }
}

/// How `.server-rail-dms` and the server list share the `avail` height
/// between the DM button and the footer (index.css): the DMs give way first,
/// down to one row (`min-height: 76px`), then the servers. Their contents are
/// `dms` (0 without any) and `servers` high.
fn rail_heights(avail: f32, dms: f32, servers: f32) -> (f32, f32) {
    let dm_min = dms.min(16.0 + ROW);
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
    dms: &[(Uuid, String, Option<String>, i64)],
    home: Id,
) {
    let ctx = ui.ctx().clone();
    let memory = Id::unique("rail-dm-focus");
    let was: Option<(Uuid, usize)> = ctx.data(|d| d.get_temp(memory)).flatten();
    let mut keep = None;
    if let Some((gone, index)) = was
        && !dms.iter().any(|(id, ..)| *id == gone)
    {
        if row_menu::is_open_for_rail_dm(&ctx, gone) {
            // Its menu is still open: the focus is there until it closes.
            keep = was;
        } else if ctx
            .memory(|m| m.focused())
            .is_none_or(|f| f == rail_dm_item(gone))
        {
            let target =
                focus_after_leave(index, dms.len()).map_or(home, |i| rail_dm_item(dms[i].0));
            ctx.memory_mut(|m| m.request_focus(target));
        }
    }
    let mut holding = None;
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
                for (i, (id, name, url, count)) in dms.iter().enumerate() {
                    let tile = Rect::from_min_size(
                        pos2(area.left() + 10.0, area.top() + LIST_PAD + ROW * i as f32),
                        Vec2::splat(TILE),
                    );
                    if unread_dm_tile(
                        ui,
                        app,
                        theme,
                        rail.left(),
                        tile,
                        *id,
                        name,
                        url.as_deref(),
                        *count,
                    ) {
                        holding = Some((*id, i));
                    }
                }
            });
    }
    ctx.data_mut(|d| d.insert_temp(memory, holding.or(keep)));
}

/// One unread direct message (`UnreadDmTile`, `.server-dm-tile`): the
/// person's round avatar or initials, the unread pill at the edge and the
/// count on the corner. A click opens the conversation; read, it leaves.
/// Whether it, or its menu, holds the focus.
#[allow(clippy::too_many_arguments)]
fn unread_dm_tile(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    rail_left: f32,
    tile: Rect,
    id: Uuid,
    name: &str,
    url: Option<&str>,
    count: i64,
) -> bool {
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
    common::avatar(ui, app.images, tile, name, url, 15.0, 1.0, c.rail);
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
    count_badge(
        ui.painter(),
        ui,
        tile.max + Vec2::splat(5.0),
        count.min(u32::MAX as i64) as u32,
        Some(c.rail),
    );
    common::focus_visible(ui, &response, tile, TILE / 2.0);
    if response.clicked() {
        app.nav.navigate(&format!("/d/{id}"));
    }
    response.has_focus() || menu_open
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
    let t = ui
        .ctx()
        .animate_bool_with_time(id, active || hovered, motion::FAST);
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
/// theme's corner while hovered or active. The edge pill marks the active
/// one; an accent ring would read as the keyboard focus ring.
#[allow(clippy::too_many_arguments)]
fn server_tile(
    ui: &Ui,
    app: &AppCtx,
    theme: &Theme,
    tile: Rect,
    id: Uuid,
    name: &str,
    icon: Option<&str>,
    active: bool,
    hovered: bool,
    muted: bool,
) {
    let c = theme.c;
    let painter = ui.painter();
    let t = ui.ctx().animate_bool_with_time(
        Id::unique(("rail-radius", id)),
        active || hovered,
        motion::FAST,
    );
    let round = theme.radius.lg * 2.2;
    let radius = round + (theme.radius.lg - round) * t;
    let opacity = if muted { 0.6 } else { 1.0 };
    let texture = icon.and_then(|url| match app.images.get(ui.ctx(), url) {
        ImageState::Ready(texture) => Some(texture),
        _ => None,
    });
    if let Some(texture) = texture {
        let uv = crate::images::cover_uv(texture.size_vec2(), tile.size());
        painter.add(
            egui::epaint::RectShape::filled(
                tile,
                corner(radius),
                Color32::WHITE.gamma_multiply(opacity),
            )
            .with_texture(texture.id(), uv),
        );
        return;
    }
    let tint = theme.tile(tile_tone(&id.to_string()));
    let fade = |x: Color32| crate::theme::mix(c.rail, x, f64::from(opacity));
    painter.rect_filled(tile, corner(radius), fade(tint));
    let style = TextStyle::new(15.0, 600.0, 1.0).tracking(0.01);
    let block = Block::single(ui, &tile_initials(name), style, fade(c.text));
    block.paint(
        painter,
        pos2(
            tile.center().x - block.width() / 2.0,
            tile.center().y - block.height() / 2.0,
        ),
    );
}

/// `.server-tile-call`: someone is in a voice channel of the server. A
/// 16px speaker on the tile's upper corner, ringed in the rail's colour
/// (the count keeps the lower corner), on `surface`, where the theme keeps
/// `online_text` readable; the on-air colour and sign while someone is
/// live. Faded with a muted server's tile, as on the web.
fn call_marker(painter: &egui::Painter, theme: &Theme, tile: Rect, marker: Marker, muted: bool) {
    let c = theme.c;
    let center = pos2(tile.right() + 5.0 - 8.0, tile.top() - 5.0 + 8.0);
    let (fill, ink, icon) = match marker {
        Marker::Live => (c.live, c.on_live, Icon::Live),
        Marker::Voice => (c.surface, c.online_text, Icon::Speaker),
    };
    let fade = |x: Color32| crate::theme::mix(c.rail, x, if muted { 0.6 } else { 1.0 });
    painter.circle_filled(center, 10.0, c.rail);
    painter.circle_filled(center, 8.0, fade(fill));
    icons::paint_centered(
        painter,
        icon,
        Rect::from_center_size(center, Vec2::splat(16.0)),
        11.0,
        fade(ink),
    );
}

/// `.server-rail-mention`: "Neue Erwähnung" in the count's colours, 4px
/// inside the top (`up`) or bottom edge of the server list, its words
/// centred on as many lines as the rail's width needs. Whether it was
/// clicked.
fn mention_pill(ui: &Ui, theme: &Theme, list: Rect, up: bool) -> bool {
    const WIDTH: f32 = 60.0;
    let c = theme.c;
    let style = TextStyle::new(9.5, 700.0, 1.2);
    let block = |text: &str| Block::single(ui, text, style, c.accent_ink);
    // Greedy word wrap, so each line can be centred by itself.
    let mut lines: Vec<String> = Vec::new();
    for word in shell::rail_new_mention().split(' ') {
        match lines.last_mut() {
            Some(line) if block(&format!("{line} {word}")).width() <= WIDTH - 4.0 => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    let blocks: Vec<Block> = lines.iter().map(|line| block(line)).collect();
    let height = 6.0 + blocks.iter().map(Block::height).sum::<f32>();
    let x = list.left() + 10.0 + TILE / 2.0;
    let top = if up {
        list.top() + 4.0
    } else {
        list.bottom() - 4.0 - height
    };
    let rect = Rect::from_min_size(pos2(x - WIDTH / 2.0, top), Vec2::new(WIDTH, height));
    let response = common::click(ui, rect, Id::unique(("rail-mention", up)));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            if up {
                shell::rail_new_mention_above_label()
            } else {
                shell::rail_new_mention_below_label()
            },
        )
    });
    let painter = ui.painter();
    painter.add(theme.shadow_1.as_shape(rect, corner(10.0)));
    painter.rect_filled(rect, corner(10.0), c.accent);
    let mut y = rect.top() + 3.0;
    for block in &blocks {
        block.paint(painter, pos2(x - block.width() / 2.0, y));
        y += block.height();
    }
    common::focus_visible(ui, &response, rect, 10.0);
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
    let shown = ui.ctx().animate_value_with_time(id, height, motion::FAST);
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

#[cfg(test)]
mod tests {

    use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for, workspace};
    use crate::platform::paths::testing::TempConfig;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    const JONAS_DM: &str = "00000000-0000-4000-8000-0000000000e1";

    /// The DMs give way first, down to one row; then the servers.
    #[test]
    fn a_short_rail_shrinks_the_dms_before_the_servers() {
        use super::rail_heights;
        // Room for all.
        assert_eq!(rail_heights(600.0, 316.0, 196.0), (316.0, 196.0));
        // The DMs scroll; the servers keep their height.
        assert_eq!(rail_heights(400.0, 316.0, 196.0), (204.0, 196.0));
        // The DMs keep one row; the servers get the rest.
        assert_eq!(rail_heights(200.0, 316.0, 196.0), (76.0, 124.0));
        assert_eq!(rail_heights(50.0, 316.0, 196.0), (76.0, 0.0));
        // Without DMs the list has it all, as before.
        assert_eq!(rail_heights(100.0, 0.0, 196.0), (0.0, 100.0));
    }

    #[test]
    fn the_focus_goes_to_the_next_avatar_or_the_dm_button() {
        use super::focus_after_leave;
        assert_eq!(focus_after_leave(1, 3), Some(1));
        assert_eq!(focus_after_leave(2, 2), Some(1));
        assert_eq!(focus_after_leave(0, 0), None);
    }

    /// An unread DM sits under the DM button as the web's `.server-rail-dms`
    /// draws it: a 44px avatar 16px under the 52px header line, then the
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
        assert_eq!((avatar.left(), avatar.top()), (10.0, 52.0 + 16.0));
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
        assert_eq!(server.top(), 52.0 + 16.0, "the servers move up");
    }

    use super::{Target, call_text, leads, mentions_out_of_view, rail_target};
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
        // The channel last open, by its name once the channels are known.
        let unnamed = rail_target(Some(general), false, None);
        assert_eq!(leads(&unnamed), "Öffnet den zuletzt geöffneten Kanal");
        assert!(matches!(unnamed, Target::Channel { id, .. } if id == general));
        assert_eq!(
            leads(&rail_target(Some(general), false, Some(&channels))),
            "Öffnet #allgemein"
        );
        assert_eq!(
            leads(&rail_target(Some(kino), false, Some(&channels))),
            "Öffnet den Sprachkanal Kino"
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

    /// Rows are 60px with the first tile 16px down: the middle of row 0 is at
    /// 38, of row 10 at 638.
    #[test]
    fn a_mention_is_out_of_view_once_its_tiles_middle_is() {
        let at = |rows: &'static [usize]| move |i: usize| rows.contains(&i);
        assert_eq!(mentions_out_of_view(20, 0.0, 300.0, at(&[])), (None, None));
        // In view: nothing to point at.
        assert_eq!(
            mentions_out_of_view(20, 0.0, 300.0, at(&[0, 4])),
            (None, None)
        );
        // The nearest one on each side.
        assert_eq!(
            mentions_out_of_view(20, 300.0, 120.0, at(&[0, 3, 5, 9, 12])),
            (Some(3), Some(9))
        );
        // The middle decides: row 10's is at 638.
        assert_eq!(
            mentions_out_of_view(20, 0.0, 637.0, at(&[10])),
            (None, Some(10))
        );
        assert_eq!(
            mentions_out_of_view(20, 0.0, 639.0, at(&[10])),
            (None, None)
        );
        assert_eq!(
            mentions_out_of_view(20, 639.0, 100.0, at(&[10])),
            (Some(10), None)
        );
        // A list not laid out yet shows none.
        assert_eq!(mentions_out_of_view(20, 0.0, 0.0, at(&[10])), (None, None));
    }

    fn server(id: &str, name: &str) -> serde_json::Value {
        json!({
            "id": id, "name": name, "owner_id": JONAS, "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "member",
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
                    json!({"user_id": id, "name": name, "avatar_url": null,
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

    /// The "Neue Erwähnung" pill with `label`, if it shows.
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
        // On the marker's disc, beside its 11px sign.
        let on_marker = egui::pos2(tile.right() - 3.0 - 6.5, tile.top() + 3.0);
        let theme = crate::theme::Theme::dark();
        let pixel = |h: &mut Harness<'_>| {
            let image = h.render().expect("render");
            let [r, g, b, _] = image.get_pixel(on_marker.x as u32, on_marker.y as u32).0;
            egui::Color32::from_rgb(r, g, b)
        };
        let quiet = pixel(&mut h);
        assert!(
            quiet != theme.c.surface && quiet != theme.c.live,
            "{quiet:?}"
        );

        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "m": true}
        ])));
        wait_for(&mut h, "the call on the tile", |h| {
            about(h, "Spieleabend").as_deref()
                == Some("Sprachkanal belegt. Kino: Jonas, Mira. Öffnet die Übersicht")
        });
        assert_eq!(pixel(&mut h), theme.c.surface, "the speaker's disc");

        // Jonas goes live, and Lena sits down in the workshop.
        api.gateway.push(roster(json!([
            {"u": MIRA, "c": KINO}, {"u": JONAS, "c": KINO, "s": true, "ls": 1},
            {"u": crate::app::testkit::LENA, "c": WERKSTATT}
        ])));
        wait_for(&mut h, "the Live on the tile", |h| {
            about(h, "Spieleabend").as_deref()
                == Some(
                    "Live im Sprachkanal. Live · Kino: Jonas, Mira. Werkstatt: Lena. \
                     Öffnet die Übersicht",
                )
        });
        assert_eq!(pixel(&mut h), theme.c.live, "the on-air disc");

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
            about(h, "Spieleabend").as_deref()
                == Some("Sprachkanal belegt. Kino: Jonas, Mira. Öffnet die Übersicht")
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
                == Some("Live im Sprachkanal. Live · Kino: Jonas, Mira. Öffnet die Übersicht")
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

    const BELOW: &str = "Neue Erwähnung weiter unten";
    const ABOVE: &str = "Neue Erwähnung weiter oben";

    /// "Server 00" to "Server 15", more than the rail shows at once, with a
    /// mention on the first and on the last but one.
    fn sixteen_servers() -> FakeApi {
        let id = |n: usize| format!("00000000-0000-4000-8000-0000000001{n:02}");
        FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/servers") => Some(Reply::json(json!(
                (0..16)
                    .map(|n| server(&id(n), &format!("Server {n:02}")))
                    .collect::<Vec<_>>()
            ))),
            // What a tile under the pointer reads.
            ("GET", p) if p.starts_with("/servers/") => {
                let n = (0..16).find(|n| p == format!("/servers/{}", id(*n)))?;
                let mut detail = server(&id(n), &format!("Server {n:02}"));
                for list in ["categories", "channels", "members", "roles"] {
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
                        "latest_order": 5, "unread_count": 1, "mention_count": 1
                    }))
                    .to_vec()
            ))),
            _ => workspace(method, path),
        })
    }

    /// A mention on a server that scrolled out of view shows as "Neue
    /// Erwähnung" at that edge of the list, and a click scrolls there
    /// (GEL-173).
    #[test]
    fn a_mention_out_of_view_shows_a_pill_that_scrolls_there() {
        let _config = TempConfig::new("rail-mention-pill");
        let api = sixteen_servers();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the pill at the lower edge", |h| {
            pill(h, BELOW).is_some()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        // The first server's mention is in view: nothing at the upper edge.
        assert_eq!(pill(&h, ABOVE), None);
        let first = tile_rect(&h, "Server 00").expect("first tile");
        let below = pill(&h, BELOW).expect("pill");
        assert_eq!(below.center().x, first.center().x, "centred on the tiles");
        assert_eq!(below.width(), 60.0);

        click_node(&mut h, "the lower pill", |h| {
            h.query_by_role_and_label(Role::Button, BELOW).map(id_of)
        });
        // The list scrolls to its end: that mention is in view, and the first
        // server's is now above.
        wait_for(&mut h, "the pill at the upper edge", |h| {
            pill(h, ABOVE).is_some() && pill(h, BELOW).is_none()
        });
        crate::app::testkit::wait_until_idle(&mut h);
        let above = pill(&h, ABOVE).expect("pill");
        assert_eq!(above.top(), 52.0 + 4.0, "4px under the list's upper edge");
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

        crate::screens::settings::prefs::update(&h.ctx, |p| p.reduced_motion = true);
        let jump = places_after_click(&mut h, ABOVE, BELOW);
        assert_eq!(jump, [end, top], "there in one step");
    }
}
