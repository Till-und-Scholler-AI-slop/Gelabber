//! The signed-in workspace (pages/WorkspaceLayout.tsx): the server rail,
//! the sidebar column with the user panel at its bottom, the page column
//! and the member panel. The shell opens the client's view for every
//! route, remembers where the user was, sends "/" there, and runs the
//! workspace shortcuts; the pages draw into the rects it hands them.

pub(crate) mod access;
mod active_calls;
pub mod add_friend;
mod arranging;
mod blocked;
pub mod blocks;
pub(crate) mod call_status;
mod channel_dialog;
mod channel_moves;
pub(crate) mod channel_sidebar;
mod collapsed;
pub(crate) mod common;
pub mod connection;
pub(crate) mod content_notice;
pub mod dialogs;
mod dm_index;
mod dm_sidebar;
mod edges;
pub mod events;
pub mod first_steps;
mod forum_tags;
pub mod friends;
pub mod groups;
mod home;
mod invite_friends;
mod invite_roles;
pub mod join;
mod join_steps;
mod joins_pause;
pub(crate) mod member_messages;
mod members;
mod new_channel;
mod new_server;
pub(crate) mod operator;
pub(crate) mod operator_messages;
pub mod operator_notice;
pub mod overlays;
pub(crate) mod overview;
mod people;
pub(crate) mod person_menu;
mod personal_list;
pub(crate) mod preview;
mod rail;
mod role_choice;
pub(crate) mod row_menu;
pub(crate) mod rules;
pub(crate) mod server_profile;
mod state;
pub(crate) mod status_editor;
#[cfg(test)]
mod tests_channel_dialog;
#[cfg(test)]
mod tests_columns;
#[cfg(test)]
mod tests_content_notice;
#[cfg(test)]
mod tests_density;
#[cfg(test)]
mod tests_events;
#[cfg(test)]
mod tests_forum_dialog;
#[cfg(test)]
mod tests_groups;
#[cfg(test)]
mod tests_join;
#[cfg(test)]
mod tests_join_requests;
#[cfg(test)]
mod tests_list_options;
#[cfg(test)]
mod tests_list_order;
#[cfg(test)]
mod tests_narrow;
#[cfg(test)]
mod tests_new_channel;
#[cfg(test)]
mod tests_new_server;
#[cfg(test)]
mod tests_overview;
#[cfg(test)]
mod tests_role_choice;
#[cfg(test)]
mod tests_rules;
#[cfg(test)]
mod tests_server_tags;
#[cfg(test)]
mod tests_switcher;
#[cfg(test)]
mod tests_welcome;
mod unread_edges;
pub(crate) mod user_panel;
pub mod username_prompt;
pub mod version_notice;
mod voice_crowd;
pub mod welcome;

use egui::{CornerRadius, Key, Modifiers, Rect, Stroke, Ui, UiBuilder, pos2, vec2};
use gelabber_client::{ChannelKind, OpState, View};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::route::Route;
use crate::screens::chat::composer::Tool;
use crate::screens::layout::{self, RAIL_WIDTH};
use crate::screens::{chat, discover, server_settings, settings, voice, whiteboard};
use crate::theme::motion::{PANEL, PANEL_EXIT};
use crate::theme::{Theme, in_sidebar, layout::DOCK_HEIGHT};
use crate::widgets::{edge_v, motion, page_nav};

pub use state::{Memory, Place};

/// `user`'s remembered places, for the desktop app to keep across restarts.
pub fn memory_of(ctx: &egui::Context, user: Uuid) -> Option<Memory> {
    state::with(ctx, |s| s.memory.get(&user).cloned())
}

/// Puts stored places back, unless this run already has some.
pub fn restore_memory(ctx: &egui::Context, user: Uuid, memory: Memory) {
    state::with(ctx, |s| {
        s.memory.entry(user).or_insert(memory);
    });
}

/// The settings area `user` opened last.
pub(crate) fn last_settings_area(ctx: &egui::Context, user: Option<Uuid>) -> Option<String> {
    state::memory(ctx, user).settings_area
}

pub(crate) fn remember_settings_area(ctx: &egui::Context, user: Uuid, area: &str) {
    state::remember(ctx, Some(user), |m| {
        m.settings_area = Some(area.to_owned());
    });
}

/// Another account signed in (or the first one this run): the shell's
/// menus, dialogs, overlays and drafts of the one before are dropped.
pub fn switch_account(ctx: &egui::Context, user: Uuid) {
    let changed = state::with(ctx, |s| s.account != Some(user));
    state::switch_account(ctx, user);
    overlays::switch_account(ctx, user);
    if changed {
        user_panel::switch_account(ctx);
    }
}

/// The user leaves or deletes `server` (the request is on its way): "/"
/// and the remembered places no longer lead there.
pub fn leave_server(ctx: &egui::Context, client: &gelabber_client::Client, server: Uuid) {
    let user = client.with_state(|s| s.me().map(|m| m.id));
    state::remember(ctx, user, |m| {
        m.channels.remove(&server);
        if m.place == Some(Place::Server(server)) {
            m.place = None;
        }
    });
    state::with(ctx, |s| s.left.insert(server));
}

/// Whether the request that leaves or deletes a server has ended, as far
/// as the shell can tell: it failed, or the server list no longer holds the
/// server. A list that has not arrived yet holds nothing and says nothing;
/// read as the end, it dropped the mark and "/" led back into the server
/// when the list came.
fn leave_settled(failed: bool, list_loaded: bool, listed: bool) -> bool {
    failed || (list_loaded && !listed)
}

/// Whether the page stands beside the rail alone: it has no list, as the
/// directory, or there is none yet, before the first server.
fn sidebarless(ctx: &egui::Context, app: &AppCtx, route: &Route) -> bool {
    match route {
        _ if crate::screens::missing(ctx, app) => true,
        Route::Discover(_) | Route::OwnRequests => true,
        Route::Home => app
            .client
            .with_state(|s| s.servers_loaded && s.servers.is_empty()),
        _ => false,
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx) {
    let theme = Theme::of(ui.ctx());
    let screen = ui.ctx().content_rect();
    crate::gradient::paint_page(ui.painter(), screen);
    effects(ui, app);
    layout::settle_drawer(ui.ctx());
    voice::video::sweep(ui.ctx(), app.call);
    voice::look::hear(ui.ctx(), app.call.levels());
    let route = app.nav.route().clone();
    // A modal that is not the shell's (a voice or chat dialog, a settings
    // confirm) holds the shortcuts too, as useShellShortcuts does.
    let other_modal = ui.ctx().memory(|m| m.top_modal_layer().is_some())
        && !dialog_open(ui.ctx())
        && !overlays::is_open(ui.ctx());
    overlays::keys(ui, dialog_open(ui.ctx()) || other_modal);
    // Until its content notice is confirmed, nothing of a page is there.
    let notice = content_notice::of(app, &route);
    let stage = stage_of(app, &route).filter(|_| notice.is_none());
    // The chat beside a stage belongs to its page.
    if stage.is_none() || blocked_route(app, &route).is_some() {
        voice::chat::clear(ui.ctx());
    }
    shortcuts(ui, app, &route, other_modal);

    // A running call's bar takes the bottom strip next to the user panel;
    // the page and the member panel end above it.
    // A voice channel's open chat folds the member list away where only
    // the list's room keeps it from standing beside the stage (design
    // review F1): `fold` is the page's width without the list.
    let fold = match route {
        Route::Channel(s, c)
            if is_voice(app, c) && blocked_route(app, &route).is_none() && notice.is_none() =>
        {
            chat_fold(ui.ctx(), app, screen, s, c)
        }
        _ => None,
    };
    let chat_room = fold.is_some() && layout::sidebars(ui.ctx()).chat_open;
    layout::set_members_chat_room(ui.ctx(), chat_room);
    // A DM's profile takes the member list's place (GEL-324).
    let profile = match route {
        // The stage of its call takes that room.
        Route::Dm(c) if stage.is_none() && layout::profile_visible(ui.ctx()) => {
            profile_peer(app, c)
        }
        _ => None,
    };
    let readable = blocked_route(app, &route).is_none() && notice.is_none();
    let members_shown = match route {
        // The overview's panel opens and closes as on the channel pages.
        Route::Server(_) | Route::Channel(..) => layout::members_visible(ui.ctx()),
        Route::Dm(_) => profile.is_some(),
        _ => false,
    } && readable;
    // A narrow window shows the list over the page instead (GEL-259).
    let roomy = layout::members_beside(screen.width());
    let beside = members_shown && roomy;
    let mut cols = layout::columns(ui.ctx(), screen, members_shown);
    let bare = sidebarless(ui.ctx(), app, &route);
    let folded = layout::collapsed(ui.ctx()) || bare;
    let list_width = cols.sidebar_open;
    if bare {
        (cols.sidebar, cols.sidebar_open, cols.over) = (0.0, 0.0, false);
    }
    // Both columns slide: they keep their width and only as much of them
    // shows. The page has the width it ends with from the first frame, so
    // its text wraps once, and moves along with the channel list.
    let slide = |id: egui::Id, open: bool| {
        let seconds = if open { PANEL } else { PANEL_EXIT };
        motion::toggled_in(ui.ctx(), id, open, seconds)
    };
    let narrow = layout::channels_narrow(screen.width());
    let list_open = slide(egui::Id::unique(("channel-list", narrow)), !folded);
    let list_edge = screen.left() + RAIL_WIDTH + list_width * list_open;
    // What stands at the page's right belongs to a server or to a person:
    // going elsewhere is a new page, not a column that closes.
    let side_of = match route {
        Route::Server(s) | Route::Channel(s, _) if readable => Some(s),
        Route::Dm(c) if readable && stage.is_none() => Some(c),
        _ => None,
    };
    let side_open = side_of.map_or(0.0, |id| {
        slide(egui::Id::unique(("side", id, roomy)), members_shown)
    });
    // Leaving, it still has the width it had beside the page.
    let side_width = layout::columns(ui.ctx(), screen, true).members;
    let side_edge = if roomy {
        screen.right() - side_width * side_open
    } else {
        screen.right()
    };
    // The bar starts where the page does.
    let bar_left = cols.page_left(screen);
    let bar = bar_height(ui, app, screen, bar_left);
    let content = Rect::from_min_max(screen.min, pos2(screen.right(), screen.bottom() - bar));

    let rail_full = Rect::from_min_max(
        screen.min,
        pos2(screen.left() + RAIL_WIDTH, screen.bottom()),
    );
    // Folded, the user panel takes the rail's foot (`.is-nav-collapsed`).
    let rail = if folded {
        Rect::from_min_max(
            rail_full.min,
            pos2(
                rail_full.right(),
                rail_full.bottom() - crate::screens::layout::RAIL_PANEL_HEIGHT,
            ),
        )
    } else {
        rail_full
    };
    let column = Rect::from_min_max(
        pos2(list_edge - list_width, screen.top()),
        pos2(list_edge, screen.bottom()),
    );
    // The column comes out from under the rail.
    let list_view = Rect::from_min_max(pos2(rail.right(), screen.top()), column.max);
    // The sidebar's own part ends where the user panel starts. The panel
    // is one strip with the call bar: a bar taller with a notice in its own
    // row makes it as tall, so their top lines meet (GEL-515).
    let panel_height = if folded {
        DOCK_HEIGHT
    } else {
        bar.max(DOCK_HEIGHT)
    };
    let panel_top = column.bottom() - panel_height;
    // An update that waits for the restart has a row over the panel.
    let update = pos2(
        column.left(),
        panel_top - user_panel::update_height(ui.ctx()),
    );
    let update = Rect::from_min_max(update, pos2(column.right(), panel_top));
    let sidebar = Rect::from_min_max(column.min, pos2(column.right(), update.top()));
    let foot = Rect::from_min_max(pos2(rail.left(), rail.bottom()), rail_full.max);
    let dock = if folded {
        // The own picture goes along with the list that closes.
        foot.translate(vec2(RAIL_WIDTH * list_open, 0.0))
    } else {
        Rect::from_min_max(pos2(column.left(), panel_top), column.max)
    };
    let sidebars = theme.sidebars.as_ref().unwrap_or(&theme);
    if folded {
        ui.painter().rect_filled(foot, 0.0, sidebars.c.rail);
        edge_v(
            ui.painter(),
            sidebars,
            foot.right() - 1.0,
            foot.top()..=foot.bottom(),
        );
    }
    // Closing, the list is still drawn, and takes no part in anything else.
    let open = list_open > 0.0;
    if open {
        let painter = ui.painter().with_clip_rect(list_view);
        let fill = sidebars.sidebar_fill();
        fill.paint(&painter, column, CornerRadius::ZERO, Stroke::NONE);
        edge_v(
            &painter,
            sidebars,
            column.right() - 1.0,
            column.top()..=column.bottom(),
        );
    }

    // Drawn in the web's Tab order: rail, sidebar, user panel, then the page.
    let (active_server, dm_active, context) = match route {
        Route::Server(s)
        | Route::Channel(s, _)
        | Route::ServerSettings(s)
        | Route::Whiteboard(s) => (Some(s), false, Some(s)),
        Route::Dms | Route::Friends | Route::OperatorMessages => (None, true, None),
        Route::Dm(c) => (None, true, Some(c)),
        _ => (None, false, None),
    };
    in_sidebar(ui, |ui| rail::show(ui, app, rail, active_server, dm_active));
    // Before the pages: an open row menu takes Esc and the arrows first.
    row_menu::show(ui, app);
    // The settings have their pages in the channel list's place; what comes
    // there fades in.
    let list = match route {
        Route::Settings(_) => "settings",
        Route::ServerSettings(s)
            if server_settings::has_pages(app, s) && blocked_route(app, &route).is_none() =>
        {
            "server-settings"
        }
        _ => "channels",
    };
    let lists_pages = list != "channels";
    let list_shown = page_nav::enter(ui.ctx(), "shell-sidebar", list, None).shown;
    let channels = |ui: &mut Ui, app: &mut AppCtx, s, channel, overview| {
        in_column(ui, list_view, |ui| {
            let mut side = ui.new_child(UiBuilder::new().max_rect(sidebar));
            side.multiply_opacity(list_shown);
            channel_sidebar::show(&mut side, app, sidebar, s, channel, overview);
        });
    };
    friends::settle(ui.ctx(), app);
    // The navigation ends with the user panel; the page (`<main>`) follows.
    let main_at = pos2(list_edge, screen.top());
    // Then, as the web's DOM has them, the channel list's edge and the
    // button at the page's start; edges::paint draws them over the page.
    let panel = |ui: &mut Ui, app: &mut AppCtx| {
        let view = if folded { screen } else { list_view };
        in_column(ui, view, |ui| {
            if !folded {
                user_panel::update_row(ui, app, update);
            }
            user_panel::show(ui, app, dock, context)
        });
        if !bare {
            edges::channels(ui, column, cols, !folded);
        }
        // Where the settings have their list as a page, "Zurück" stands here.
        if !bare && !(folded && lists_pages) {
            edges::toggle(ui, main_at.x, main_at.y);
        }
        crate::app::content_anchor(ui, main_at);
        // Esc closes a drawer, before the page under it but after a menu, a
        // card or a dialog over it.
        let covered = other_modal || dialog_open(ui.ctx()) || overlays::is_open(ui.ctx());
        if layout::drawer_open(ui.ctx())
            && !covered
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            if cols.over {
                ui.memory_mut(|m| m.request_focus(edges::toggle_id()));
            }
            layout::close_drawer(ui.ctx());
        }
    };
    // SelectedServer: a server an operator blocked opens to its notice.
    let blocked_server = blocked_route(app, &route);
    let page = layout::page_rect(content, cols, beside);
    let page = if narrow {
        page
    } else {
        page.translate(vec2(list_edge - cols.page_left(screen), 0.0))
    };
    let place = PageAt {
        page,
        view: Rect::from_min_max(
            pos2(list_edge, content.top()),
            pos2(side_edge, content.bottom()),
        ),
        waits: cols.over,
    };
    let side = Side {
        page,
        rect: Rect::from_min_size(
            pos2(side_edge, content.top()),
            vec2(side_width, content.height()),
        ),
        open: side_open,
        beside: roomy,
        shown: members_shown,
    };
    match route.clone() {
        _ if crate::screens::missing(ui.ctx(), app) => {
            panel(ui, app);
            crate::screens::auth::not_found::pane(&mut page_ui(ui, place), app, page);
        }
        _ if let Some(server) = &blocked_server => {
            if open {
                in_column(ui, list_view, |ui| {
                    channel_sidebar::brand_named(ui, sidebar, &server.name)
                });
            }
            panel(ui, app);
            blocked::show(&mut page_ui(ui, place), app, page, server);
        }
        Route::Server(s) | Route::Channel(s, _) | Route::Whiteboard(s)
            if let Some(notice) = notice =>
        {
            if open {
                let channel = match route {
                    // A post stands in the list as its forum.
                    Route::Channel(_, c) => {
                        Some(app.client.with_state(|state| state.listed_channel(c)))
                    }
                    _ => None,
                };
                channels(ui, app, s, channel, channel.is_none());
            }
            panel(ui, app);
            content_notice::show(&mut page_ui(ui, place), app, page, notice);
        }
        Route::Server(s) => {
            if open {
                channels(ui, app, s, None, true);
            }
            panel(ui, app);
            overview::show(&mut page_ui(ui, place), app, page, s);
            edges::members(ui, side_edge, content.y_range(), cols, beside);
            side.show(ui, |ui, rect| members::show(ui, app, rect, s, None));
        }
        Route::Channel(s, c) => {
            // A post stands in the lists as its forum.
            let listed = app.client.with_state(|state| state.listed_channel(c));
            if open {
                channels(ui, app, s, Some(listed), false);
            }
            panel(ui, app);
            let voice_room = is_voice(app, c);
            if voice_room {
                // Shown from the user's own choice, the list folds as the
                // chat opens.
                // Asked anew: the channel may have come in during this pass.
                let fold = chat_fold(ui.ctx(), app, screen, s, c)
                    .filter(|_| layout::members_chosen(ui.ctx()));
                voice_page(ui, app, place, s, c, fold);
                let mut stage = page;
                stage.min.y += layout::HEADER_HEIGHT;
                overview::rooms::growing(ui, c, stage);
            } else {
                let mut main = page_ui(ui, place);
                chat::channel_page(&mut main, app, s, c);
            }
            edges::members(ui, side_edge, content.y_range(), cols, beside);
            side.show(ui, |ui, rect| members::show(ui, app, rect, s, Some(listed)));
        }
        Route::ServerSettings(s) => {
            if open {
                if lists_pages {
                    in_column(ui, list_view, |ui| {
                        let mut side = ui.new_child(UiBuilder::new().max_rect(sidebar));
                        side.multiply_opacity(list_shown);
                        server_settings::sidebar(&mut side, app, s);
                    });
                } else {
                    channels(ui, app, s, None, false);
                }
            }
            panel(ui, app);
            let mut main = page_ui(ui, place);
            server_settings::page(&mut main, app, s);
        }
        Route::Whiteboard(s) => {
            if open {
                channels(ui, app, s, None, false);
            }
            panel(ui, app);
            whiteboard::show(&mut page_ui(ui, place), app, page, s);
        }
        Route::Settings(area) => {
            if open {
                in_column(ui, list_view, |ui| {
                    let mut side = ui.new_child(UiBuilder::new().max_rect(sidebar));
                    side.multiply_opacity(list_shown);
                    settings::sidebar(&mut side, app, area.as_deref());
                });
            }
            panel(ui, app);
            let mut main = page_ui(ui, place);
            settings::page(&mut main, app, area.as_deref());
        }
        Route::Dms => {
            if open {
                in_column(ui, list_view, |ui| dm_sidebar::show(ui, app, sidebar, None));
            }
            panel(ui, app);
            dm_index::show(&mut page_ui(ui, place), app, page);
        }
        Route::Friends => {
            if open {
                in_column(ui, list_view, |ui| dm_sidebar::show(ui, app, sidebar, None));
            }
            panel(ui, app);
            let mut main = page_ui(ui, place);
            friends::friends_page(&mut main, app, page);
        }
        Route::OperatorMessages => {
            if open {
                in_column(ui, list_view, |ui| dm_sidebar::show(ui, app, sidebar, None));
            }
            panel(ui, app);
            operator_messages::page(&mut page_ui(ui, place), app, page);
        }
        Route::Dm(c) => {
            if open {
                in_column(ui, list_view, |ui| {
                    dm_sidebar::show(ui, app, sidebar, Some(c))
                });
            }
            panel(ui, app);
            if stage.is_some() {
                voice_page(ui, app, place, c, c, None);
            } else {
                chat::dm_page(&mut page_ui(ui, place), app, c);
            }
            // After the page: the column follows the composer in Tab order.
            if let Some(peer) = profile.or_else(|| profile_peer(app, c)) {
                side.show(ui, |ui, rect| {
                    overlays::profile::column(ui, app, rect, peer);
                });
            }
        }
        Route::Discover(search) => {
            panel(ui, app);
            let mut main = page_ui(ui, place);
            discover::page(&mut main, app, &search);
        }
        Route::OwnRequests => {
            panel(ui, app);
            let mut main = page_ui(ui, place);
            discover::own::page(&mut main, app);
        }
        _ => {
            // `/`: the brand sidebar; the page sends the user on.
            if open {
                in_column(ui, list_view, |ui| channel_sidebar::brand(ui, sidebar));
            }
            panel(ui, app);
            if !home::redirect(ui, app) {
                home::first_server(&mut page_ui(ui, place), app, page);
            } else if home::loading(ui.ctx(), app) {
                crate::widgets::skeleton::main(
                    &page_ui(ui, place),
                    page,
                    crate::widgets::skeleton::Kind::Overview,
                    egui::Id::unique("home-skeleton"),
                );
            }
        }
    }
    if narrow && open {
        // The page waits under the channel list, dimmed, and a click on it
        // closes the list, as the web's drawer's backdrop does.
        let strip = Rect::from_min_max(pos2(list_edge, content.top()), content.max);
        let dim = theme.c.backdrop.gamma_multiply(list_open);
        ui.painter().rect_filled(strip, 0.0, dim);
        let id = egui::Id::unique("gelabber-channel-list-backdrop");
        if cols.over && ui.interact(strip, id, egui::Sense::click()).clicked() {
            layout::set_collapsed(ui.ctx(), true);
        }
    }
    // Over the page's header line: the channel list's button and the edges.
    edges::paint(ui);
    // The watched Live stays in view off the call's page (GEL-147); after
    // the page, whose composer it keeps clear of.
    voice::floating::show(ui, app, &route, page);
    call_bar(ui, app, screen, bar_left, list_edge);
    preview::banner(ui, app, &route);
    joins_pause::banner(ui, app, &route);
    join_steps::open(ui.ctx(), app, &route);
    dialogs::show(ui, app);
    crate::screens::feedback::dialog::show(ui.ctx(), app);
    overlays::show(ui, app);
}

/// How wide the page of a voice channel is without the member list, where
/// only the list's room keeps the chat from standing beside the stage.
fn chat_fold(
    ctx: &egui::Context,
    app: &AppCtx,
    screen: Rect,
    server: Uuid,
    channel: Uuid,
) -> Option<f32> {
    let page =
        |members| layout::page_rect(screen, layout::columns(ctx, screen, members), members).width();
    let without = page(false);
    let stage = voice::chat::stage_min(app, server, channel);
    voice::chat::foldable(ctx, page(true), without, stage).then_some(without)
}

/// Where the page is drawn: `page` is the room it ends with, `view` what of
/// it shows while a column beside it still slides.
#[derive(Clone, Copy)]
struct PageAt {
    page: Rect,
    view: Rect,
    /// A channel list lies over it (GEL-259).
    waits: bool,
}

/// What stands at the page's right end: the member list or a DM's profile.
#[derive(Clone, Copy)]
struct Side {
    page: Rect,
    /// Its place as a column, as far out as it is now.
    rect: Rect,
    /// How far out it is, 0 to 1.
    open: f32,
    /// There is room for it beside the page; else it lies over the page.
    beside: bool,
    shown: bool,
}

impl Side {
    fn show(self, ui: &mut Ui, draw: impl FnOnce(&mut Ui, Rect)) {
        if self.open <= 0.0 {
            return;
        }
        if self.beside {
            in_column(ui, self.rect, |ui| draw(ui, self.rect));
        } else {
            self.over_page(ui, draw);
        }
    }

    /// Under the page's header, so the button that opened it stays in view
    /// to close it. The rest of the page waits, dimmed; a click there closes
    /// it too.
    fn over_page(self, ui: &Ui, draw: impl FnOnce(&mut Ui, Rect)) {
        let mut under = self.page;
        under.min.y += layout::HEADER_HEIGHT;
        let width = self.rect.width().min(under.width());
        let left = under.right() - width * self.open;
        let rect = Rect::from_min_size(pos2(left, under.top()), vec2(width, under.height()));
        egui::Area::new(egui::Id::unique("gelabber-side-over"))
            .order(egui::Order::Middle)
            .fixed_pos(under.min)
            .constrain(false)
            .interactable(self.shown)
            // It slides in whole, the page's text never shows through.
            .fade_in(false)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(under.size());
                ui.set_clip_rect(under);
                let dim = Theme::of(ui.ctx()).c.backdrop.gamma_multiply(self.open);
                ui.painter().rect_filled(under, 0.0, dim);
                let id = egui::Id::unique("gelabber-side-backdrop");
                let beside = Rect::from_min_max(under.min, pos2(left, under.bottom()));
                if self.shown && ui.interact(beside, id, egui::Sense::click()).clicked() {
                    layout::close_drawer(ui.ctx());
                }
                in_column(ui, rect, |ui| draw(ui, rect));
            });
    }
}

/// Draws in the sidebars' colours and only inside `view`: a column that
/// slides is cut, not squeezed.
fn in_column(ui: &mut Ui, view: Rect, draw: impl FnOnce(&mut Ui)) {
    let clip = ui.clip_rect();
    ui.set_clip_rect(view.intersect(clip));
    in_sidebar(ui, draw);
    ui.set_clip_rect(clip);
}

/// A voice channel's page (`VoiceChatFrame`): its stage, and its chat
/// beside it. Where the page has no room for both, the open chat takes
/// the stage's place.
fn voice_page(
    ui: &mut Ui,
    app: &mut AppCtx,
    place: PageAt,
    server: Uuid,
    channel: Uuid,
    fold: Option<f32>,
) {
    let page = place.page;
    let plan = voice::chat::plan(ui.ctx(), app, (server, channel), page.width(), fold);
    voice::chat::keys(ui, plan);
    if plan.shown && plan.layout == layout::ChatLayout::Panel {
        let mut main = page_ui(ui, place);
        if chat::voice_chat(&mut main, app, server, channel, false) {
            voice::chat::set_shown(ui.ctx(), plan, false);
        }
        return;
    }
    let (width, max) = match plan.layout {
        layout::ChatLayout::Column { chat, max } => (chat, max),
        layout::ChatLayout::Panel => (0.0, 0.0),
    };
    // The stage has its room at once and glides there on its own; the
    // column slides over it, and the header's buttons keep to its edge.
    let split = page.right() - if plan.shown { width } else { 0.0 };
    let ppp = ui.ctx().pixels_per_point();
    let edge = page.right() - (width * plan.share * ppp).round() / ppp;
    if plan.share > 0.0 && plan.share < 1.0 {
        crate::gradient::paint_page(ui.painter(), page);
    }
    let mut main = page_ui(ui, place);
    main.set_max_width(split - page.left());
    voice::show(&mut main, app, server, channel, edge);
    if !plan.shown {
        // Under the stage's header, clear of the toasts at the window's
        // top right.
        voice::chat::preview(&mut main, app, page, layout::HEADER_HEIGHT + 12.0, 12.0);
    }
    if edge < page.right() {
        if plan.shown && layout::chat_edge_moves(max) {
            edges::chat(ui, split, page.y_range(), width, max, plan);
        }
        let column = Rect::from_min_size(pos2(edge, page.top()), vec2(width, page.height()));
        let mut side = ui.new_child(UiBuilder::new().max_rect(column));
        side.set_clip_rect(column.intersect(place.view).intersect(ui.clip_rect()));
        // Beside the stage, the stage's button closes it.
        chat::voice_chat(&mut side, app, server, channel, true);
        // `border-left` of the column, over what the chat painted.
        edge_v(ui.painter(), &Theme::of(ui.ctx()), edge, page.y_range());
    }
}

/// The page's own Ui: what it draws and senses stays inside its room, and
/// out from under the columns beside or over it. Under an open channel list
/// it waits (GEL-259).
fn page_ui(ui: &mut Ui, place: PageAt) -> Ui {
    let mut builder = UiBuilder::new().max_rect(place.page);
    if place.waits {
        builder = builder.disabled();
    }
    let mut main = ui.new_child(builder);
    main.set_clip_rect(place.page.intersect(place.view).intersect(ui.clip_rect()));
    main
}

/// The server an operator blocked, on a route into it.
fn blocked_route(app: &AppCtx, route: &Route) -> Option<gelabber_client::Server> {
    blocked::blocked(app, route.server()?)
}

fn is_voice(app: &AppCtx, channel: Uuid) -> bool {
    app.client
        .with_state(|s| s.channel(channel).map(|ch| ch.kind))
        == Some(ChannelKind::Voice)
}

/// The call whose stage `route` shows: a voice channel's, or that of the
/// conversation whose call this device is in (GEL-322).
fn stage_of(app: &AppCtx, route: &Route) -> Option<(Uuid, Uuid)> {
    match *route {
        Route::Channel(server, channel) => is_voice(app, channel).then_some((server, channel)),
        Route::Dm(id) => voice::conversation::on_stage(app, id).then_some((id, id)),
        _ => None,
    }
}

/// The call bar in the bottom strip, from `left` (the page's; on
/// the pages outside the workspace the window's) to the window's right
/// end; `edge` is where that is while the channel list slides. It comes up
/// from below and goes back there, also after the call has ended.
pub(crate) fn call_bar(ui: &mut Ui, app: &mut AppCtx, screen: Rect, left: f32, edge: f32) {
    let account = app.client.with_state(|s| s.me().map(|m| m.id));
    voice::levels::sync::<voice::volume::Level>(ui.ctx(), app.call, account);
    voice::levels::sync::<gelabber_call::LiveLevel>(ui.ctx(), app.call, account);
    voice::dialogs::show(ui, app);
    let shown = bar_height(ui, app, screen, left);
    let top = screen.bottom() - shown;
    let at = pos2(edge, top);
    if !voice::call_bar::visible(app) {
        motion::left_over(ui, "call-bar", at, if shown > 0.0 { 1.0 } else { 0.0 });
        return;
    }
    let width = screen.right() - left;
    let height = voice::call_bar::height(ui, app, width);
    let rect = Rect::from_min_size(at, vec2(width, height));
    let mut bar = ui.new_child(UiBuilder::new().max_rect(rect));
    motion::pictured(&mut bar, "call-bar", at, |bar| {
        voice::call_bar::show(bar, app, rect);
    });
}

/// How much of the call bar shows (0 without one): taller with a notice in
/// it, and the page above it ends there, as the web reserves the measured
/// dock.
pub(crate) fn bar_height(ui: &Ui, app: &AppCtx, screen: Rect, left: f32) -> f32 {
    let (height, seconds) = if voice::call_bar::visible(app) {
        let height = voice::call_bar::height(ui, app, screen.right() - left);
        (height, PANEL)
    } else {
        (0.0, PANEL_EXIT)
    };
    let across = left <= screen.left();
    motion::list_shift_in(ui.ctx(), ("call-bar", across), height, seconds)
}

/// Whether a shell dialog is open (shortcuts keep off then).
pub fn dialog_open(ctx: &egui::Context) -> bool {
    state::with(ctx, |s| s.dialog.is_some())
}

/// The peer of the DM `channel` whose profile can show: none for a group
/// or a deleted account.
fn profile_peer(app: &AppCtx, channel: Uuid) -> Option<Uuid> {
    app.client.with_state(|s| {
        s.dm(channel)
            .filter(|dm| !dm.peer.deleted)
            .map(|dm| dm.peer.id)
    })
}

/// What a route does besides drawing: the client's view (topics, history,
/// read marks), the remembered places, and leaving a server that is gone.
fn effects(ui: &Ui, app: &mut AppCtx) {
    new_channel::settle(ui.ctx(), app);
    let route = app.nav.route().clone();
    let href = app.nav.location().href();
    let first = state::with(ui.ctx(), |s| {
        let first = s.effects_for.as_deref() != Some(href.as_str());
        s.effects_for = Some(href.clone());
        if first {
            s.row_menu = None;
        }
        first
    });
    // A narrow window's open list closes with its page.
    if first {
        layout::close_drawer(ui.ctx());
    }
    let user = app.client.with_state(|s| s.me().map(|m| m.id));
    let blocked = blocked_route(app, &route).is_some();
    // Nor is a board read before the server, or before its notice is
    // confirmed.
    let board = whiteboard::shown_on(ui.ctx(), app, &route).filter(|s| {
        !blocked
            && content_notice::of(app, &route).is_none()
            && app.client.with_state(|st| st.detail(*s).is_some())
    });
    whiteboard::keep_open(ui.ctx(), app, board);
    match &route {
        // Blocked: nothing of it loads; the notice needs only the list.
        _ if blocked => {
            if app.client.with_state(|s| s.view != View::default()) {
                app.client.close_view();
            }
        }
        Route::Server(s) | Route::Whiteboard(s) => {
            app.client.open_server(*s);
            if first {
                state::remember(ui.ctx(), user, |m| m.place = Some(Place::Server(*s)));
            }
        }
        Route::Channel(s, c) => {
            let kind = app.client.with_state(|st| st.channel(*c).map(|ch| ch.kind));
            // A notification of a voice chat's message leads to that chat.
            if first && voice::chat::asked_by(&app.nav.location().fragment) {
                voice::chat::ask(ui.ctx(), *c);
            }
            match kind {
                // Neither loaded nor read before the notice is confirmed.
                _ if content_notice::of(app, &route).is_some() => app.client.open_server(*s),
                // A voice room's chat is its conversation while it shows
                // (GEL-211); else the server's view keeps its topics (the
                // call subscribes the room) and reads nothing.
                Some(ChannelKind::Voice) if !voice::chat::showing(ui.ctx(), *c) => {
                    app.client.open_server(*s)
                }
                // Unknown yet (the server still loads): the chat page draws
                // and opens the channel, so the same view here, not a rival.
                _ => app.client.open_server_channel(*s, *c),
            }
            if first || kind.is_some() {
                let listed = app.client.with_state(|st| st.listed_channel(*c));
                state::remember(ui.ctx(), user, |m| {
                    m.place = Some(Place::Server(*s));
                    m.channels.insert(*s, listed);
                    m.visit(*c);
                });
            }
        }
        Route::ServerSettings(s) => app.client.open_server(*s),
        Route::Dm(c) => {
            if !voice::conversation::on_stage(app, *c) {
                app.client.open_dm(*c);
            } else if voice::chat::closed_on_page(ui.ctx()) == Some(*c)
                && app.client.with_state(|s| s.view != View::default())
            {
                // Beside its call the open chat opens the conversation
                // itself; closed, nothing of it is read.
                app.client.close_view();
            }
            if first {
                state::remember(ui.ctx(), user, |m| {
                    m.place = Some(Place::Dm(*c));
                    m.dm = Some(*c);
                    m.visit(*c);
                });
            }
        }
        _ => {
            if first && app.client.with_state(|s| s.view != View::default()) {
                app.client.close_view();
            }
        }
    }
    // A left server is forgotten once its request ended; a failed one is
    // a way back again.
    let left = state::with(ui.ctx(), |s| s.left.clone());
    for server in left {
        let settled = app.client.with_state(|s| {
            let failed = [format!("leave:{server}"), format!("delete_server:{server}")]
                .iter()
                .any(|key| matches!(s.op(key), Some(OpState::Failed(_))));
            leave_settled(
                failed,
                s.servers_loaded,
                s.servers.iter().any(|v| v.id == server),
            )
        });
        if settled {
            state::with(ui.ctx(), |s| s.left.remove(&server));
        }
    }
    // SelectedServer: a server that is gone or forbidden leaves for "/".
    if let Some(s) = route.server() {
        let gone = app
            .client
            .with_state(|st| match st.op(&format!("server:{s}")) {
                Some(OpState::Failed(e)) => matches!(e.code(), "not_found" | "forbidden"),
                _ => false,
            });
        if gone {
            app.toasts.notify(gelabber_i18n::shell::server_gone());
            app.client.clear_op(format!("server:{s}"));
            state::remember(ui.ctx(), user, |m| {
                m.channels.remove(&s);
                if m.place == Some(Place::Server(s)) {
                    m.place = None;
                }
            });
            app.nav.replace("/");
        }
    }
}

/// Where Alt+↑/↓ steps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Channel,
    Unread,
    /// A channel whose badge counts (GEL-213): a mention in a server's text
    /// channel, any message in a DM.
    Mention,
    Server,
}

/// shellShortcuts.ts: Alt+↑/↓ the previous or next channel, with Umschalt
/// the previous or next unread one, with Strg the previous or next server,
/// with both the previous or next one with a mention.
fn step_of(m: Modifiers) -> Option<Step> {
    match (m.alt, m.shift, m.command) {
        (true, false, false) => Some(Step::Channel),
        (true, true, false) => Some(Step::Unread),
        (true, false, true) => Some(Step::Server),
        (true, true, true) => Some(Step::Mention),
        (false, _, _) => None,
    }
}

/// What the shell's own keys do ([`shortcuts`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShellKey {
    /// Fold the channel list, or bring it back.
    Fold,
    /// Show or hide the member list, in a DM the profile.
    Members,
    Settings,
    /// Open the running call's voice channel.
    Call,
    /// Open one of the composer's tools.
    Tool(Tool),
    /// By one, forwards (1) or back (-1).
    Step(Step, i32),
}

fn shell_key(key: Key, modifiers: Modifiers) -> Option<ShellKey> {
    let step = |by| step_of(modifiers).map(|step| ShellKey::Step(step, by));
    // Why these letters: shellShortcuts.ts.
    let letters = modifiers.command && modifiers.alt && !modifiers.shift;
    match key {
        Key::ArrowDown => step(1),
        Key::ArrowUp => step(-1),
        Key::Comma if modifiers.command && !modifiers.alt && !modifiers.shift => {
            Some(ShellKey::Settings)
        }
        Key::S if letters => Some(ShellKey::Fold),
        Key::Y if letters => Some(ShellKey::Members),
        Key::V if letters => Some(ShellKey::Call),
        Key::O if letters => Some(ShellKey::Tool(Tool::Emoji)),
        Key::G if letters => Some(ShellKey::Tool(Tool::Gif)),
        Key::A if letters => Some(ShellKey::Tool(Tool::Attach)),
        _ => None,
    }
}

/// The keys of [`shell_key`].
/// Alt Gr does not count: egui-winit reports it without Strg and Alt
/// (`composer`).
fn shortcuts(ui: &Ui, app: &mut AppCtx, route: &Route, other_modal: bool) {
    if other_modal || dialog_open(ui.ctx()) || overlays::is_open(ui.ctx()) {
        return;
    }
    let mut pressed = Vec::new();
    ui.ctx().input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat: false,
                ..
            } = event
            else {
                return true;
            };
            let does = shell_key(*key, *modifiers);
            pressed.extend(does);
            does.is_none()
        });
    });
    let ctx = ui.ctx();
    let Some(does) = pressed.pop() else { return };
    let (kind, step) = match does {
        ShellKey::Step(kind, step) => (kind, step),
        ShellKey::Fold => {
            return layout::set_collapsed(ctx, !layout::collapsed(ctx));
        }
        ShellKey::Members => return toggle_side_panel(ctx, app, route),
        ShellKey::Settings => {
            let href = settings::entry(ctx, app);
            return settings::go(ctx, app, &href);
        }
        ShellKey::Call => {
            if let Some((server, channel)) = app.call.with_state(voice::session::joined) {
                settings::go(ctx, app, &Route::of_call(server, channel).path());
            }
            return;
        }
        ShellKey::Tool(tool) => return chat::composer::open_tool(ctx, tool),
    };
    let server = route.server();
    let current = match route {
        Route::Channel(_, c) => Some(app.client.with_state(|s| s.listed_channel(*c))),
        Route::Dm(c) => Some(*c),
        _ => None,
    };
    if kind == Step::Server {
        let list = app
            .client
            .with_state(|s| s.servers.iter().map(|v| v.id).collect::<Vec<_>>());
        let index = server.and_then(|s| list.iter().position(|x| *x == s));
        let Some(next) = step_index(list.len(), index, step).map(|i| list[i]) else {
            return;
        };
        let user = app.client.with_state(|s| s.me().map(|m| m.id));
        let in_voice = app
            .client
            .with_state(|s| s.voice.get(&next).is_some_and(|r| !r.is_empty()));
        let target = (!in_voice)
            .then(|| state::memory(ui.ctx(), user).channels.get(&next).copied())
            .flatten();
        match target {
            Some(c) => app.nav.navigate(&format!("/s/{next}/c/{c}")),
            None => app.nav.navigate(&format!("/s/{next}")),
        }
        return;
    }
    let now = chrono::Utc::now();
    let ids: Vec<Uuid> = match server {
        Some(server) => {
            let detail = app.client.with_state(|s| s.detail(server).cloned());
            let order = |d| personal_list::Personal::of(ctx, app, d).order(d);
            detail.as_ref().map(order).unwrap_or_default()
        }
        None if matches!(
            route,
            Route::Dms | Route::Friends | Route::OperatorMessages | Route::Dm(_)
        ) =>
        {
            app.client.with_state(|s| {
                let ids = s.dms.iter().map(gelabber_client::Conversation::id);
                ids.collect()
            })
        }
        None => Vec::new(),
    };
    let index = current.and_then(|c| ids.iter().position(|x| *x == c));
    let at = if kind == Step::Channel {
        step_index(ids.len(), index, step)
    } else {
        let flagged: Vec<bool> = app.client.with_state(|s| {
            ids.iter()
                .map(|id| flagged(s.channel_badge(*id, now), kind))
                .collect()
        });
        next_unread(&flagged, index, step)
    };
    let Some(next) = at.map(|i| ids[i]) else {
        return;
    };
    match server {
        Some(server) => app.nav.navigate(&format!("/s/{server}/c/{next}")),
        None => app.nav.navigate(&format!("/d/{next}")),
    }
}

/// The member list, or a DM's profile, where the page has one
/// (`toggleSidePanel`).
fn toggle_side_panel(ctx: &egui::Context, app: &AppCtx, route: &Route) {
    match route {
        Route::Server(_) | Route::Channel(..)
            if blocked_route(app, route).is_none() && content_notice::of(app, route).is_none() =>
        {
            layout::toggle_members(ctx);
        }
        Route::Dm(c) if profile_peer(app, *c).is_some() => layout::toggle_profile(ctx),
        _ => {}
    }
}

/// `stepIndex`: the neighbour, or `None` at the end; from outside the
/// list the first step goes to either end.
fn step_index(count: usize, index: Option<usize>, step: i32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match index {
        None => Some(if step > 0 { 0 } else { count - 1 }),
        Some(i) => {
            let next = i as i64 + i64::from(step);
            (0..count as i64).contains(&next).then_some(next as usize)
        }
    }
}

/// Whether the unread or the mention step stops at a channel with this
/// badge (GEL-213: a mention is a badge that counts).
fn flagged(badge: gelabber_client::Badge, step: Step) -> bool {
    badge.count > 0 || (step == Step::Unread && badge.dot)
}

/// `nextUnread`: round the end of the list.
fn next_unread(unread: &[bool], index: Option<usize>, step: i32) -> Option<usize> {
    let count = unread.len() as i64;
    if count == 0 {
        return None;
    }
    let from = index.map_or(-1, |i| i as i64);
    for offset in 1..=count {
        let at = ((from + i64::from(step) * offset) % count + count) % count;
        if Some(at as usize) != index && unread[at as usize] {
            return Some(at as usize);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen in CI: a server left before the server list had arrived was
    /// taken for gone, and "/" went back into it when the list came.
    #[test]
    fn a_leave_ends_with_a_failure_or_a_loaded_list_without_the_server() {
        // (failed, list loaded, listed)
        assert!(!leave_settled(false, false, false), "no list yet");
        assert!(!leave_settled(false, true, true), "still listed");
        assert!(leave_settled(false, true, false), "gone from the list");
        assert!(leave_settled(true, true, true), "failed: a way back again");
        assert!(leave_settled(true, false, false), "failed before the list");
    }

    #[test]
    fn steps_like_the_web() {
        assert_eq!(step_index(3, None, 1), Some(0));
        assert_eq!(step_index(3, None, -1), Some(2));
        assert_eq!(step_index(3, Some(2), 1), None);
        assert_eq!(step_index(3, Some(1), -1), Some(0));
        assert_eq!(next_unread(&[true, false, true], Some(2), 1), Some(0));
        assert_eq!(next_unread(&[false, false, true], Some(2), 1), None);
    }

    /// GEL-213: Strg+Alt+Umschalt+↑/↓ steps through the channels with a
    /// mention; the other three keep their steps.
    #[test]
    fn the_arrow_keys_modifiers_pick_the_step() {
        let alt = Modifiers::ALT;
        assert_eq!(step_of(alt), Some(Step::Channel));
        assert_eq!(step_of(alt | Modifiers::SHIFT), Some(Step::Unread));
        assert_eq!(step_of(alt | Modifiers::COMMAND), Some(Step::Server));
        assert_eq!(
            step_of(alt | Modifiers::SHIFT | Modifiers::COMMAND),
            Some(Step::Mention)
        );
        assert_eq!(step_of(Modifiers::SHIFT | Modifiers::COMMAND), None);
    }

    /// The mention step goes round the end to the next channel with a
    /// badge count, past channels that only have a dot; the unread step
    /// stops at those.
    #[test]
    fn the_mention_step_wraps_past_dots() {
        use gelabber_client::Badge;
        let badges = [
            Badge {
                count: 0,
                dot: true,
            },
            Badge {
                count: 2,
                dot: false,
            },
            Badge {
                count: 0,
                dot: false,
            },
            Badge {
                count: 0,
                dot: true,
            },
        ];
        let flags = |step| badges.iter().map(|b| flagged(*b, step)).collect::<Vec<_>>();
        assert_eq!(next_unread(&flags(Step::Mention), Some(2), 1), Some(1));
        assert_eq!(next_unread(&flags(Step::Mention), Some(1), -1), None);
        assert_eq!(next_unread(&flags(Step::Unread), Some(2), 1), Some(3));
    }

    /// A dialog, menu or question of one account is not shown to the
    /// next; the remembered places stay with their own account.
    #[test]
    fn another_account_gets_none_of_the_shell_state() {
        let ctx = egui::Context::default();
        let (a, b, server) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        switch_account(&ctx, a);
        state::remember(&ctx, Some(a), |m| m.place = Some(Place::Server(server)));
        join::open(&ctx);
        state::with(&ctx, |s| {
            s.first_server = Some(new_server::Form::first("Wohnzimmer".into()))
        });
        overlays::ask(
            &ctx,
            overlays::Question::danger(
                "Lena sperren?",
                None,
                "Sperren",
                overlays::ConfirmAction::Ban {
                    server,
                    user: b,
                    moderation: overlays::confirm::Moderation::ban(),
                },
            ),
        );
        // The same account again keeps it.
        switch_account(&ctx, a);
        assert!(dialog_open(&ctx));
        assert!(overlays::is_open(&ctx));
        switch_account(&ctx, b);
        assert!(!dialog_open(&ctx));
        assert!(!overlays::is_open(&ctx));
        assert!(state::with(&ctx, |s| s.first_server.is_none()));
        assert_eq!(
            memory_of(&ctx, a).and_then(|m| m.place),
            Some(Place::Server(server))
        );
    }

    /// useShellShortcuts: while any modal dialog is open (here the settings'
    /// confirm), Alt+↓ moves nowhere and Strg+K opens nothing over it.
    #[test]
    fn shortcuts_keep_off_under_a_modal_that_is_not_the_shells() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::platform::paths::testing::TempConfig;
        use crate::screens::settings::controls;

        let _config = TempConfig::new("shortcuts-modal");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/settings"));
        wait_for_label(&mut harness, "Zurück zum Server");
        controls::ask(
            &harness.ctx.clone(),
            controls::Confirm::danger("probe", "Wirklich?", None, "Ja"),
        );
        wait_for_label(&mut harness, "Wirklich?");
        harness.run_steps(2);
        harness.key_press_modifiers(Modifiers::ALT, Key::ArrowDown);
        harness.key_press_modifiers(Modifiers::COMMAND, Key::K);
        harness.run_steps(4);
        let route = harness
            .state_mut()
            .app()
            .expect("app")
            .nav()
            .route()
            .clone();
        assert_eq!(route, Route::ServerSettings(HOME.parse().expect("id")));
        use egui_kittest::kittest::Queryable;
        assert!(harness.query_by_label("Wechseln zu").is_none());
    }

    /// GEL-89: Strg+Alt+S folds the channel list and brings it back, as the
    /// header button does.
    #[test]
    fn ctrl_alt_s_folds_the_channel_list() {
        use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("fold-channel-list");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        let ctx = harness.ctx.clone();
        assert!(!layout::collapsed(&ctx));
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::S);
        harness.run_steps(2);
        assert!(layout::collapsed(&ctx));
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::S);
        harness.run_steps(2);
        assert!(!layout::collapsed(&ctx));
    }

    /// GEL-210: Strg+, leads to Appearance first, then to the area open
    /// last, during a call to Audio; Strg+Alt+V to the call's channel,
    /// nowhere without one. A held key and a key under a dialog do nothing.
    #[test]
    fn the_settings_and_call_keys_lead_there() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, launcher, wait_for_label, wait_for_path, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use overlays::shortcut_sheet::{Row, keys_of, press};

        const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
        let _config = TempConfig::new("settings-and-call-keys");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let channel = format!("/s/{HOME}/c/{ALLGEMEIN}");
        let mut harness = launcher(&api, &channel);
        wait_for_label(&mut harness, "musik");

        press(&mut harness, Row::CallChannel, 0);
        harness.run_steps(3);
        wait_for_path(&mut harness, &channel);

        let go = |harness: &mut egui_kittest::Harness<'_, _>, to: &str| {
            let launcher: &mut crate::setup::Launcher = harness.state_mut();
            launcher.app().expect("app").navigate(to);
            harness.run_steps(3);
            wait_for_path(harness, to);
        };
        let (held, on) = keys_of(Row::Settings);
        let key = |pressed| egui::Event::Key {
            key: on[0],
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: held,
        };
        harness.event(key(true));
        wait_for_path(&mut harness, "/settings/appearance");
        go(&mut harness, &channel);
        // Still down: egui marks the next press as a repeat.
        harness.event(key(true));
        harness.run_steps(3);
        wait_for_path(&mut harness, &channel);
        harness.event(key(false));

        go(&mut harness, "/settings/security");
        go(&mut harness, &channel);
        press(&mut harness, Row::Settings, 0);
        wait_for_path(&mut harness, "/settings/security");

        let call = harness.state_mut().app().expect("app").call().clone();
        call.set_state(gelabber_call::CallState {
            status: gelabber_call::CallStatus::Connected,
            server: HOME.parse().ok(),
            channel: VOICE.parse().ok(),
            ..Default::default()
        });
        press(&mut harness, Row::Settings, 0);
        wait_for_path(&mut harness, "/settings/media");
        press(&mut harness, Row::CallChannel, 0);
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{VOICE}"));

        press(&mut harness, Row::Help, 0);
        wait_for_label(&mut harness, "Tastenkürzel");
        press(&mut harness, Row::Settings, 0);
        harness.run_steps(3);
        wait_for_path(&mut harness, &format!("/s/{HOME}/c/{VOICE}"));
    }

    /// GEL-210: Strg+Alt+Y hides the member list and brings it back.
    #[test]
    fn ctrl_alt_y_hides_the_member_list() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, launcher, wait_for, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;
        use overlays::shortcut_sheet::{Row, press};

        let _config = TempConfig::new("member-list-key");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        for label in ["Mitgliederliste einblenden", "Mitgliederliste ausblenden"] {
            press(&mut harness, Row::MemberList, 0);
            wait_for(&mut harness, label, |h| h.query_by_label(label).is_some());
        }
    }

    /// A channel of a server whose detail fails to load: the shell and the
    /// chat page open the same view, so the failed load is not asked again
    /// and again (each flip of the view refetched it).
    #[test]
    fn a_failed_server_under_a_channel_route_is_asked_once() {
        use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, Reply, launcher, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("channel-detail-failed");
        let api = FakeApi::start(true, |method, path, _| {
            if method == "GET" && path == format!("/servers/{HOME}") {
                return Some(Reply::error(500, "internal"));
            }
            workspace(method, path)
        });
        let detail = format!("GET /servers/{HOME}");
        let asked = || api.seen.lock().iter().filter(|r| **r == detail).count();
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        crate::app::testkit::wait_for(&mut harness, "the detail request", |_| asked() > 0);
        crate::app::testkit::wait_until_idle(&mut harness);
        assert_eq!(asked(), 1, "{:?}", api.seen.lock());
    }

    /// The frame around the conversation in English: rail, sidebar, user
    /// panel and the server's overview.
    #[test]
    fn the_shell_speaks_english() {
        use crate::app::testkit::{
            FakeApi, HOME, english_account, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;

        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let _config = TempConfig::new("shell-english");
        let api = FakeApi::start(true, |method, path, _| {
            english_account(method, path).or_else(|| workspace(method, path))
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Overview");
        for label in ["Direct messages", "Add server", "Settings"] {
            assert!(
                harness.query_all_by_label(label).next().is_some(),
                "{label}"
            );
        }
        assert!(harness.query_by_label("Übersicht").is_none());
        assert!(harness.query_by_label("Server hinzufügen").is_none());
    }
}
