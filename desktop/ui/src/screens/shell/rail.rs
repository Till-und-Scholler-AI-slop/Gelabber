//! The server rail (components/ServerRail.tsx, index.css `.server-rail`):
//! the DM button, the avatars of unread direct messages, one tile per server
//! with its edge pill, unread count and tooltip, and under the list a line
//! and the "Server hinzufügen" and "Entdecken" tiles (GEL-74).

use egui::{Color32, CornerRadius, Id, Rect, Ui, Vec2, pos2};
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
                let in_voice = s.voice.get(&server.id).is_some_and(|r| !r.is_empty());
                (
                    server.id,
                    server.name.clone(),
                    server.icon_url.clone(),
                    badge,
                    muted,
                    in_voice,
                )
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
    let content_h = 16.0 + ROW * count as f32;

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
        .map(|(id, ..)| {
            let item = Id::unique(("rail-server", *id));
            common::NavRow {
                key: item,
                items: vec![item],
            }
        })
        .collect();
    let preferred = servers.iter().position(|(id, ..)| active == Some(*id));
    let roved = if loaded {
        common::rove(ui, Id::unique("rail-list"), &nav, preferred)
    } else {
        common::Roved::default()
    };
    common::list_hint(ui, list, Id::unique("rail-list"), common::list_hint_text());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list);
    egui::ScrollArea::vertical()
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
                        pos2(area.left() + 10.0, area.top() + 16.0 + ROW * i as f32),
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
            for (i, (id, name, icon, badge, muted, in_voice)) in servers.iter().enumerate() {
                let tile = Rect::from_min_size(
                    pos2(area.left() + 10.0, area.top() + 16.0 + ROW * i as f32),
                    Vec2::splat(TILE),
                );
                let is_active = active == Some(*id);
                let item = Id::unique(("rail-server", *id));
                let stop = roved.is_stop(i, 0) || ui.memory(|m| m.has_focus(item));
                let response = common::click_stop(ui, tile, item, stop);
                if roved.has_focus_within(i)
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                    })
                {
                    ui.scroll_to_rect(tile, None);
                }
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
                common::describe_unread(ui, &response, *badge);
                // Its menu: mark read, mute, notifications.
                if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
                    row_menu::open(ui.ctx(), Owner::Server(*id, name.clone()), tile, Some(item));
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
                // The open menu takes the tooltip's place.
                if !row_menu::is_open_for(ui.ctx(), *id) {
                    Tooltip::new(name)
                        .detail(summary.as_deref())
                        .on_hover_or_focus(&response, Side::Right);
                }
                server_tile(
                    ui,
                    app,
                    &theme,
                    tile,
                    *id,
                    name,
                    icon.as_deref(),
                    is_active,
                    response.hovered(),
                    *muted,
                );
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
                    // railChannel: the overview while someone talks there.
                    let target = if *in_voice {
                        None
                    } else {
                        memory.channels.get(id).copied()
                    };
                    clicked = Some((*id, target));
                }
            }
        });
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
                        pos2(area.left() + 10.0, area.top() + 16.0 + ROW * i as f32),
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
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, name));
    common::describe_unread(ui, &response, gelabber_client::Badge { count, dot: true });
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
    use egui_kittest::kittest::Queryable;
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
    /// line, and the servers 16px under it. A click opens it, and read, it
    /// leaves the rail (GEL-65).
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
            h.query_all_by_label("Jonas")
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
            h.query_all_by_label("Jonas")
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

    /// Tabs to Wohnzimmer's tile on the rail and opens its menu with
    /// Umschalt+F10 (`row_menu::menu_key`).
    fn open_tile_menu(h: &mut egui_kittest::Harness<'_, crate::Launcher>) {
        use egui_kittest::kittest::{By, NodeT};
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
        wait_for(&mut h, "the server tile", |h| {
            h.query_all_by_label("Wohnzimmer")
                .any(|n| n.rect().left() < 64.0)
        });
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
