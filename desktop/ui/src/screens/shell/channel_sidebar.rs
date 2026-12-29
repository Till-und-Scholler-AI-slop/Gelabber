//! The channel sidebar of a server (components/ChannelSidebar.tsx,
//! index.css `.channel-sidebar`): the header with the server menu and the
//! invite button, "Übersicht", then categories, channels and who sits in
//! each voice room.

use egui::{Color32, Id, Rect, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_client::{
    Category, Channel, ChannelKind, JoinMode, ListRow, Occupancy, Permission, SettingScope,
    SlotKind, VoiceOccupant,
};
use gelabber_i18n::{servers, shell};
use uuid::Uuid;

use super::arranging;
use super::call_status;
use super::channel_moves;
use super::collapsed;
use super::common::{self, line, paint_mid};
use super::content_notice;
use super::new_channel::{self, Draft};
use super::overlays::notify;
use super::personal_list::{self, Personal};
use super::row_menu::{self, Owner};
use super::state;
use super::unread_edges::{self, UnreadRow};
use super::voice_crowd::{self, Crowd};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::ImageState;
use crate::screens::server_settings::Page;
use crate::screens::voice::{live_preview, session};
use crate::text::{self, Block};
use crate::theme::layout::ListSizes;
use crate::theme::{Theme, corner, mix, motion};
use crate::widgets::motion::presence_in;
use crate::widgets::{
    AvatarFrame, Button, Popover, count_badge, hairline_h, mention_badge, tooltip,
};

/// What the list shows, in the web's order (servers/rows.ts).
enum Row {
    /// "Angeheftet" (GEL-182).
    Pinned,
    /// The line that ends the pinned channels where no heading follows.
    Divider,
    Section,
    /// Whether it is folded (GEL-171).
    Category(Category, bool),
    Empty,
    Channel(Channel),
    /// The status of a voice channel's call (GEL-162).
    Status(Uuid, String),
    Crowd(Crowd),
    Person(Seat),
    /// The channel being created, and how high its row is by now.
    Draft(Draft, f32),
}

/// One person in a voice channel of the list.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seat {
    pub user: Uuid,
    pub occupant: VoiceOccupant,
    pub live: bool,
}

impl Seat {
    pub(super) fn speaks(&self, app: &AppCtx) -> bool {
        let o = &self.occupant;
        app.call.with_state(|call| {
            session::speaking(call, self.user, o.muted || o.moderator_muted, o.deafened)
        })
    }
}

impl Row {
    fn slot(&self, sizes: ListSizes) -> f32 {
        match self {
            Row::Pinned | Row::Section | Row::Category(..) => sizes.row,
            Row::Divider => 13.0,
            Row::Empty | Row::Crowd(_) | Row::Person(_) => sizes.person,
            Row::Channel(_) => sizes.row + sizes.row_gap,
            Row::Status(..) => 22.0,
            Row::Draft(_, height) => *height,
        }
    }

    fn kind(&self) -> SlotKind {
        match self {
            Row::Pinned | Row::Section => SlotKind::Heading,
            Row::Category(category, _) => SlotKind::Row(ListRow::Category(category.id)),
            Row::Empty | Row::Divider | Row::Draft(..) => SlotKind::Empty,
            Row::Channel(channel) => SlotKind::Row(ListRow::Channel(channel.id)),
            Row::Status(..) | Row::Crowd(_) | Row::Person(_) => SlotKind::People,
        }
    }

    /// The row as one that can be moved (GEL-174), and what it is called.
    fn movable(&self) -> Option<(ListRow, &str)> {
        match self {
            Row::Category(c, _) => Some((ListRow::Category(c.id), c.name())),
            Row::Channel(c) => Some((ListRow::Channel(c.id), c.name())),
            _ => None,
        }
    }
}

/// The dark layer between the server's banner and its name (GEL-130): white
/// text is readable on it over a white picture, whatever the theme.
const BANNER_SCRIM: Color32 = Color32::from_black_alpha(153);

/// The colours of the header, and of a button on it.
#[derive(Clone, Copy)]
struct Ink {
    text: Color32,
    muted: Color32,
    hover: Color32,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        Self {
            text: theme.c.text,
            muted: theme.c.muted,
            hover: theme.c.hover,
        }
    }

    /// On the banner: what the pointer is on darkens further.
    const ON_BANNER: Self = Self {
        text: Color32::WHITE,
        muted: Color32::WHITE,
        hover: Color32::from_black_alpha(89),
    };
}

/// The header (52), "Übersicht" and the list, into `rect` (the column
/// above the user panel). `channel` is the open one, `overview` whether
/// the overview page is shown.
pub fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    rect: Rect,
    server: Uuid,
    channel: Option<Uuid>,
    overview: bool,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let Some((detail, can_manage, can_settings, can_invite, views)) = app.client.with_state(|s| {
        s.detail(server).map(|d| {
            let me = s.server(server).unwrap_or(&d.server);
            (
                d.clone(),
                me.can(Permission::ManageChannels),
                me.can(Permission::ManageServer),
                me.may_invite(),
                me.views_channels(),
            )
        })
    }) else {
        let failed = app.client.with_state(|s| {
            matches!(
                s.op(&format!("server:{server}")),
                Some(gelabber_client::OpState::Failed(_))
            )
        });
        placeholder(
            ui,
            app,
            rect,
            failed.then_some(shell::channels_load_failed()),
            &mut || app.client.refresh_server(server),
        );
        return;
    };
    let painter = ui.painter().clone();

    // The banner behind the header, once it is loaded.
    let banner = detail.server.banner_url.as_deref();
    let ink = match banner.map(|url| app.images.get(ui.ctx(), url)) {
        Some(ImageState::Ready(texture)) => {
            let max = pos2(rect.right() - 1.0, rect.top() + 51.0);
            let header = Rect::from_min_max(rect.min, max);
            crate::images::paint_cover(&painter, header, corner(0.0), &texture);
            painter.rect_filled(header, corner(0.0), BANNER_SCRIM);
            Ink::ON_BANNER
        }
        _ => Ink::of(&theme),
    };

    // Header: menu button (name + chevron), the quick switcher's (GEL-196)
    // and, for those who may, the invite button; without it the others move
    // up.
    let menu_open = state::with(ui.ctx(), |s| s.server_menu);
    let invite_w = if can_invite { 30.0 + 2.0 } else { 0.0 };
    let button = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top() + 6.5),
        pos2(
            rect.right() - 1.0 - 6.0 - invite_w - 32.0,
            rect.top() + 44.5,
        ),
    );
    let response = common::click(ui, button, Id::unique(("server-menu", server)))
        .on_hover_text(&detail.server.name);
    // The web's `<summary>`: a disclosure named by the server's name.
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::DisclosureTriangle,
            true,
            detail.server.name.clone(),
        )
    });
    if response.hovered() || menu_open {
        common::fill(&painter, button, theme.radius.sm, ink.hover);
    }
    common::focus_visible(ui, &response, button, theme.radius.sm);
    let muted = app.client.with_state(|s| {
        let now = chrono::Utc::now();
        s.notification_settings.iter().any(|n| {
            n.scope == gelabber_client::SettingScope::Server
                && n.id == server
                && n.muted
                && n.muted_until.is_none_or(|until| until > now)
        })
    });
    let name_style = text::TITLE_SM.size(15.0).tracking(-0.01);
    let mut name_max = button.width() - 16.0 - 16.0 - 6.0;
    if muted {
        name_max -= 15.0 + 6.0;
    }
    let name = line(ui, &detail.server.name, name_style, ink.text, name_max);
    paint_mid(&painter, &name, button.left() + 8.0, button.center().y);
    if muted {
        icons::paint(
            &painter,
            Icon::BellOff,
            pos2(
                button.left() + 8.0 + name.width() + 6.0,
                button.center().y - 7.5,
            ),
            15.0,
            ink.muted,
        );
    }
    let chevron = pos2(button.right() - 8.0 - 16.0, button.center().y - 8.0);
    let turn = ui.ctx().animate_bool_with_time(
        Id::unique("server-menu-turn"),
        menu_open,
        crate::theme::motion::time(ui.ctx(), crate::theme::motion::FEEDBACK),
    );
    if turn > 0.5 {
        icons::paint_rotated(&painter, Icon::Chevron, chevron, 16.0, ink.muted);
    } else {
        icons::paint(&painter, Icon::Chevron, chevron, 16.0, ink.muted);
    }
    if response.clicked() {
        state::with(ui.ctx(), |s| s.server_menu = !s.server_menu);
    }
    let search = Rect::from_min_size(
        pos2(button.right() + 2.0, rect.top() + 8.5),
        Vec2::new(30.0, 34.0),
    );
    if icon_button(
        ui,
        search,
        Icon::Search,
        16.0,
        shell::switcher_open(),
        Id::unique("switcher-button"),
        true,
        ink,
    )
    .clicked()
    {
        super::overlays::open_switcher(ui.ctx());
    }
    let invite = Rect::from_min_size(
        pos2(rect.right() - 1.0 - 6.0 - 30.0, rect.top() + 8.5),
        Vec2::new(30.0, 34.0),
    );
    if can_invite
        && icon_button(
            ui,
            invite,
            Icon::Link,
            16.0,
            shell::server_menu_invite(),
            Id::unique("invite-button"),
            true,
            ink,
        )
        .clicked()
    {
        super::dialogs::open_invite(ui.ctx(), server, &detail.server.name);
    }
    hairline_h(
        &painter,
        &theme,
        rect.left()..=rect.right() - 1.0,
        rect.top() + 51.0,
    );

    // The open flags for their moderators (GEL-136), beside the entry to
    // the settings.
    let flags = if detail.server.moderates_flags() {
        app.client.load_flag_count(server);
        app.client
            .with_state(|s| s.flags.get(&server).map(|f| f.pending))
            .filter(|n| *n > 0)
            .map(|n| n.min(i64::from(u32::MAX)) as u32)
    } else {
        None
    };
    if menu_open {
        let owner = detail.server.role == gelabber_client::Role::Owner;
        // A preview of the server as a role (GEL-110) leaves nothing.
        let previewing = app.client.with_state(|s| s.previewing(server));
        server_menu(
            ui,
            app,
            button,
            server,
            &detail.server.name,
            ServerMenu {
                muted,
                can_invite,
                can_manage,
                can_settings,
                stays: owner || previewing,
                // A preview changes nothing of the account.
                profile: !previewing,
                chooses: super::role_choice::offered(app, server),
                rules: detail.rules.is_some(),
                // Everyone but the owner (GEL-136).
                reports: !owner && !previewing,
                // `manage_server` or `moderate_members` (GEL-157).
                pauses: (owner
                    || detail.server.can(Permission::ManageServer)
                    || detail.server.can(Permission::ModerateMembers))
                    && !previewing,
                flags,
                join_requests: app.client.with_state(|s| s.open_join_requests(server)),
                listed: detail.directory_join_mode,
            },
        );
    }

    let sizes = crate::screens::settings::prefs::list_sizes(ui.ctx());
    // "Übersicht".
    let link = Rect::from_min_size(
        pos2(rect.left() + 8.0, rect.top() + 62.0),
        Vec2::new(rect.width() - 1.0 - 16.0, sizes.row),
    );
    let response = common::click(ui, link, Id::unique(("overview-link", server)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, shell::overview()));
    let (fill, color, icon_color) = if overview {
        (c.selected, c.text, c.text)
    } else if response.hovered() {
        (c.hover, c.text, c.text)
    } else {
        (Color32::TRANSPARENT, c.muted, c.muted)
    };
    common::fill(&painter, link, theme.radius.sm, fill);
    common::focus_visible(ui, &response, link, theme.radius.sm);
    icons::paint(
        &painter,
        Icon::Chat,
        pos2(link.left() + 10.0, link.center().y - 10.0),
        20.0,
        icon_color,
    );
    let style = if overview {
        text::BODY.weight(600.0)
    } else {
        text::BODY
    };
    let label = Block::single(ui, shell::overview(), style, color);
    paint_mid(&painter, &label, link.left() + 40.0, link.center().y);
    if response.clicked() {
        app.nav.navigate(&format!("/s/{server}"));
    }

    show_new(ui.ctx(), app, &detail);
    // The list: rows from 2px under the link, padding 0 8 12.
    let personal = Personal::of(ui.ctx(), app, &detail);
    let (mut rows, pins) = build_rows(ui.ctx(), app, &detail, &personal, channel);
    let draft_shown = draft_shown(ui, &detail);
    if let Some((draft, t)) = &draft_shown {
        place_draft(&mut rows, pins, &detail, draft, *t, sizes);
    }
    let list = Rect::from_min_max(
        pos2(rect.left(), link.bottom() + 2.0),
        pos2(rect.right() - 1.0, rect.bottom()),
    );
    if rows.is_empty() {
        // Who may create a channel gets the button, others are told the
        // server has none for them (GEL-261), or that none of their roles
        // lets them see channels (GEL-103). Or the user hides them all
        // (GEL-182).
        let hidden = !detail.channels.is_empty();
        let create = can_manage && views && !hidden;
        let message = if hidden {
            shell::channels_all_hidden()
        } else if !views {
            shell::channels_no_view()
        } else if create {
            shell::channels_empty()
        } else {
            shell::channels_empty_member()
        };
        let block = Block::wrapped(
            ui,
            message,
            text::BODY.line_height(1.6),
            c.muted,
            list.width() - 44.0,
        );
        let top = pos2(list.left() + 22.0, list.top() + 24.0);
        block.paint(&painter, top);
        let said = ui.interact(
            Rect::from_min_size(top, block.size()),
            Id::unique(("channels-empty", server)),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&said, egui::Role::Label, message);
        if create {
            let button = Button::new(shell::server_menu_create_channel())
                .icon(Icon::Plus)
                .small();
            let at = Rect::from_min_size(
                pos2(top.x, top.y + block.height() + 12.0),
                Vec2::new(button.natural_width(ui), crate::theme::control::SM),
            );
            if ui.put(at, button).clicked() {
                super::dialogs::open_channel(ui.ctx(), server, None, None);
            }
        }
        return;
    }
    let content_h: f32 = rows.iter().map(|row| row.slot(sizes)).sum::<f32>() + 12.0;
    let now = chrono::Utc::now();
    // Who may join gets into a voice channel from its row (GEL-167).
    let can_join = session::can_join(app, server);
    let own_voice = session::own_seat(app, server).map(|(c, _, _)| c);
    // One Tab stop for the list; the rows that take focus, in order.
    let mut nav = Vec::new();
    let mut nav_of = vec![None; rows.len()];
    for (i, row) in rows.iter().enumerate() {
        let items = match row {
            Row::Channel(ch) => {
                let mut items = vec![Id::unique(("channel-row", ch.id))];
                let join = joinable(ch, can_join, own_voice);
                if join {
                    items.push(Id::unique(("join-channel", ch.id)));
                }
                if can_manage {
                    items.push(Id::unique(("edit-channel", ch.id)));
                }
                // Every channel has a conversation, so its notifications
                // in the menu (GEL-211).
                items.push(Id::unique(("channel-more", ch.id)));
                items
            }
            Row::Category(category, _) => {
                let mut items = vec![category_link_id(category.id)];
                if can_manage {
                    items.push(Id::unique(("category-add", category.id)));
                }
                items.push(Id::unique(("category-more", category.id)));
                items
            }
            Row::Crowd(crowd) => vec![voice_crowd::row_id(crowd.channel)],
            _ => continue,
        };
        nav_of[i] = Some(nav.len());
        nav.push(common::NavRow {
            key: items[0],
            items,
        });
    }
    let preferred = rows.iter().enumerate().find_map(|(i, row)| match row {
        Row::Channel(ch) if channel == Some(ch.id) => nav_of[i],
        _ => None,
    });
    let roved = common::rove(ui, Id::unique(("channel-list", server)), &nav, preferred);
    // Members have each channel's menu ("…") as its action: its
    // notifications.
    let hint = if can_manage || rows.iter().any(|row| matches!(row, Row::Channel(_))) {
        shell::channels_key_hint_actions()
    } else {
        shell::channels_key_hint()
    };
    common::list_hint(ui, list, Id::unique(("channel-list", server)), hint);
    // The open conversation shows its draft in the composer already.
    let drafts = crate::screens::chat::with_drafts(ui.ctx());
    // The unread channels' rows, for the bars at the list's edges; the
    // channels of a folded category have none (GEL-213).
    let unread: Vec<UnreadRow> = app.client.with_state(|s| {
        let mut y = 0.0;
        rows.iter()
            .filter_map(|row| {
                let top = y;
                y += row.slot(sizes);
                let Row::Channel(ch) = row else { return None };
                let badge = s.channel_badge(ch.id, now);
                (badge.count > 0 || badge.dot).then_some(UnreadRow {
                    id: ch.id,
                    mention: badge.count > 0,
                    top,
                    bottom: top + sizes.row,
                })
            })
            .collect()
    });
    // The row a bar was clicked for, scrolled to in this frame.
    let reveal_id = reveal_id(server);
    let reveal = ui.data_mut(|d| d.remove_temp::<Uuid>(reveal_id));
    // Who manages channels moves them for everyone (GEL-174), everyone
    // moves their pinned ones (GEL-182).
    let by_mouse = !arranging::by_finger(ui);
    let view = channel_moves::View {
        server: &detail,
        personal: &personal,
        slots: channel_moves::slots(&rows, |row| (row.kind(), row.slot(sizes))),
        pins,
    };
    let carried = channel_moves::carried(ui, personal.account, &detail);
    let follow = channel_moves::follow(ui);
    let mut moved = None;
    let mut stepped = None;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let scrolled = egui::ScrollArea::vertical()
        .id_salt(("sidebar-scroll", server))
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(list.width(), content_h), egui::Sense::hover());
            let mut y = area.top();
            let left = area.left() + 8.0;
            let right = area.right() - 8.0;
            for (index, row) in rows.iter().enumerate() {
                let slot = Rect::from_min_max(pos2(left, y), pos2(right, y + row.slot(sizes)));
                y += row.slot(sizes);
                let at = nav_of[index];
                let stop = at.and_then(|r| roved.stop.filter(|(s, _)| *s == r).map(|(_, i)| i));
                let within = at.is_some_and(|r| roved.has_focus_within(r));
                // A row's actions hide once focus leaves it: Tab comes back
                // to its link (`useRovingRow` resetOnLeave).
                let stop = match row {
                    Row::Channel(_) | Row::Category(..) if !within => stop.map(|_| 0),
                    _ => stop,
                };
                if let Row::Channel(ch) = row
                    && reveal == Some(ch.id)
                {
                    ui.scroll_to_rect(slot, Some(egui::Align::Center));
                }
                // The stop and the focused row stay in the frame off screen
                // too: egui drops focus from a widget it does not see.
                // So does the carried row, which tells when it is let go.
                let movable = row.movable().filter(|_| can_manage || index < pins);
                let own = movable.map(|(row, _)| row);
                let carried = carried.as_ref().filter(|drag| Some(drag.row) == own);
                let follows = follow.is_some() && follow == own.map(ListRow::id);
                if follows {
                    ui.scroll_to_rect(slot, None);
                }
                if !ui.is_rect_visible(slot)
                    && stop.is_none()
                    && !within
                    && carried.is_none()
                    && !follows
                {
                    continue;
                }
                let opacity = ui.opacity();
                if let (Row::Draft(..), Some((_, t))) = (row, &draft_shown) {
                    ui.set_opacity(opacity * t);
                }
                if carried.is_some() {
                    ui.set_opacity(opacity * 0.4);
                }
                if within
                    && let Some(row) = own
                    && let Some(direction) = arranging::key(ui)
                {
                    stepped = Some((row, direction));
                }
                if within
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                    })
                {
                    ui.scroll_to_rect(slot, None);
                }
                let keys = RowKeys { stop, within };
                match row {
                    Row::Pinned => {
                        caps(ui, slot, shell::channels_pinned(), slot.width() - 11.0);
                    }
                    Row::Divider => {
                        let x = slot.left() + 8.0..=slot.right() - 8.0;
                        hairline_h(ui.painter(), &theme, x, slot.center().y.floor());
                    }
                    Row::Section => {
                        caps(ui, slot, servers::voice_heading(), slot.width() - 11.0);
                    }
                    Row::Category(category, folded) => {
                        if category_row(
                            ui, app, slot, server, category, *folded, can_manage, now, keys,
                        ) {
                            let existing = detail.categories.iter().map(|c| c.id);
                            let account = personal.account;
                            collapsed::toggle(ui.ctx(), account, server, category.id, existing);
                        }
                    }
                    Row::Empty => {
                        let block = Block::single(
                            ui,
                            shell::channels_empty_category(),
                            text::META.line_height(1.5),
                            c.muted,
                        );
                        paint_mid(ui.painter(), &block, slot.left() + 8.0, slot.center().y);
                    }
                    Row::Channel(ch) => {
                        let size = Vec2::new(slot.width(), sizes.row);
                        let row_rect = Rect::from_min_size(slot.min, size);
                        let draft = drafts.contains(&ch.id) && channel != Some(ch.id);
                        channel_row(
                            ui,
                            app,
                            &theme,
                            row_rect,
                            server,
                            ch,
                            channel == Some(ch.id),
                            can_manage,
                            joinable(ch, can_join, own_voice),
                            now,
                            draft,
                            keys,
                        );
                    }
                    Row::Status(channel, status) => {
                        call_status::sidebar_row(ui, slot, *channel, status);
                    }
                    Row::Crowd(crowd) => {
                        voice_crowd::row(ui, app, &theme, slot, &detail, crowd, keys);
                    }
                    Row::Person(seat) => {
                        person_row(ui, app, &theme, slot, &detail, seat);
                    }
                    Row::Draft(draft, _) => draft_row(ui, &theme, slot, draft, sizes),
                }
                ui.set_opacity(opacity);
                let Some((row, name)) = movable.filter(|_| by_mouse) else {
                    continue;
                };
                let link = match row {
                    ListRow::Channel(id) => row_link_id(id),
                    ListRow::Category(id) => category_link_id(id),
                };
                let Some(link) = ui.ctx().read_response(link) else {
                    continue;
                };
                // The link keeps its click and can be dragged too. It keeps the
                // focus an action of the row gave it in this frame: egui takes
                // that from a widget that senses none.
                let sense = match link.has_focus() {
                    true => egui::Sense::DRAG | egui::Sense::FOCUSABLE,
                    false => egui::Sense::DRAG,
                };
                let link = link.interact(sense);
                if let Some(drop) = channel_moves::drag(ui, &link, row, &view, list, area.top()) {
                    moved = Some(drop.made);
                }
                if let Some(drag) = carried {
                    channel_moves::carried_copy(ui, &theme, drag, link.rect.size(), name);
                }
            }
            channel_moves::mark(ui, &theme, &view, list, area);
        });
    if let Some(made) = moved {
        channel_moves::go(ui.ctx(), app, server, &personal, made);
    } else if let Some((row, direction)) = stepped {
        channel_moves::step(ui.ctx(), app, server, row, direction);
    }
    channel_moves::announce(ui, list);
    // Over the list, after its rows in Tab order.
    let top = scrolled.state.clamped_offset().y;
    let view = egui::Rangef::new(top, top + scrolled.inner_rect.height());
    let (above, below) = unread_edges::edge_hints(&unread, view);
    for (hint, up) in [(above, true), (below, false)] {
        if let Some(hint) = hint
            && unread_edges::bar(ui, list, hint, up)
        {
            ui.data_mut(|d| d.insert_temp(reveal_id, hint.id));
            // The bar may go once the row is in view: the focus goes to it.
            if ui.memory(|m| m.has_focus(Id::unique(("channel-edge-bar", up)))) {
                ui.memory_mut(|m| m.request_focus(row_link_id(hint.id)));
            }
            ui.ctx().request_repaint();
        }
    }
}

/// The rows of servers/rows.ts `personalRows`, each voice room followed by
/// the people in it: one row of avatars for a crowd the user did not unfold,
/// and for anyone where the server shows avatars only (GEL-182). Beside them
/// how many at the top belong to the pinned channels.
/// A folded category (GEL-171) keeps the channels someone still looks for
/// there: those with a badge, the open one, the own call's and voice
/// channels with people.
fn build_rows(
    ctx: &egui::Context,
    app: &AppCtx,
    detail: &gelabber_client::ServerDetail,
    personal: &Personal,
    active: Option<Uuid>,
) -> (Vec<Row>, usize) {
    let server = detail.server.id;
    let call = app.call.state();
    // Up to how many people a voice channel lists by name.
    let names = if personal.options.avatars_only {
        0
    } else if crate::screens::settings::prefs::get(ctx).participant_names {
        usize::MAX
    } else {
        voice_crowd::NAMED_MAX
    };
    let voice_of = |channel: Uuid| -> Vec<Row> {
        let seats: Vec<Seat> = app.client.with_state(|s| {
            session::occupants(s, &call, server, channel, true)
                .into_iter()
                .map(|(user, occupant)| Seat {
                    user,
                    occupant,
                    live: s.is_live(server, channel, user),
                })
                .collect()
        });
        let status = app
            .client
            .with_state(|s| s.call(server, channel)?.status.clone())
            .filter(|_| !seats.is_empty());
        let mut rows: Vec<Row> = status
            .map(|text| Row::Status(channel, text))
            .into_iter()
            .collect();
        let people = seats.iter().copied().map(Row::Person);
        if seats.len() <= names {
            rows.extend(people);
            return rows;
        }
        let open = voice_crowd::is_open(ctx, channel);
        rows.push(Row::Crowd(Crowd {
            channel,
            seats: seats.clone(),
            open,
            named: names == 0,
        }));
        if open {
            rows.extend(people);
        }
        rows
    };
    let people_in = |ch: &Channel| {
        if ch.kind == ChannelKind::Voice {
            voice_of(ch.id)
        } else {
            Vec::new()
        }
    };
    let collapsed = collapsed::of(ctx, personal.account, server);
    let own_voice = session::own_seat(app, server).map(|(c, _, _)| c);
    let now = chrono::Utc::now();
    let unread = |channel: Uuid| {
        let badge = app.client.with_state(|s| s.channel_badge(channel, now));
        badge.count > 0 || badge.dot
    };
    let mut rows = Vec::new();
    for id in &personal.pinned {
        let channel = detail.channels.iter().find(|c| c.id == *id);
        let Some(channel) = channel else { continue };
        if rows.is_empty() {
            rows.push(Row::Pinned);
        }
        rows.push(Row::Channel(channel.clone()));
        rows.extend(people_in(channel));
    }
    let rest = personal.rest(detail);
    if !rows.is_empty() && matches!(rest.first(), Some(Listed::Channel(_))) {
        rows.push(Row::Divider);
    }
    let pins = rows.len();
    let mut folded = false;
    for item in rest {
        match item {
            Listed::Section => rows.push(Row::Section),
            Listed::Category(category) => {
                folded = collapsed.contains(&category.id);
                rows.push(Row::Category(category.clone(), folded));
            }
            Listed::Empty if folded => {}
            Listed::Empty => rows.push(Row::Empty),
            Listed::Channel(ch) => {
                let people = people_in(ch);
                let stays = [active, own_voice].contains(&Some(ch.id))
                    || !people.is_empty()
                    || unread(ch.id);
                if !folded || stays {
                    rows.push(Row::Channel(ch.clone()));
                    rows.extend(people);
                }
            }
        }
    }
    (rows, pins)
}

/// The channel being created and how far its row is there, from 0 to 1. It
/// goes as it came, unless the channel takes its place.
fn draft_shown(ui: &Ui, detail: &gelabber_client::ServerDetail) -> Option<(Draft, f32)> {
    let id = Id::unique(("channel-draft", detail.server.id));
    let draft = new_channel::draft(ui.ctx(), detail);
    let last: Option<Draft> = ui.data(|d| d.get_temp(id));
    let landed = draft.is_none() && last.as_ref().is_some_and(|last| last.landed(detail));
    let gone = if landed { 0.0 } else { motion::SMALL_EXIT };
    let t = presence_in(ui.ctx(), id, draft.is_some(), motion::SMALL, gone);
    if let Some(draft) = &draft {
        ui.data_mut(|d| d.insert_temp(id, draft.clone()));
    }
    draft.or(last.filter(|_| t > 0.0)).map(|draft| (draft, t))
}

/// Puts the row of `draft` where [`listed`] will have the channel: the last
/// of its category or of the channels without one.
fn place_draft(
    rows: &mut Vec<Row>,
    pins: usize,
    detail: &gelabber_client::ServerDetail,
    draft: &Draft,
    t: f32,
    sizes: ListSizes,
) {
    let end = |rows: &[Row], from: usize| {
        rows[from..]
            .iter()
            .position(|row| matches!(row, Row::Category(..) | Row::Section))
            .map_or(rows.len(), |i| from + i)
    };
    let voice = draft.kind == ChannelKind::Voice;
    let home = detail.voice_home().filter(|_| voice);
    let row = |under: f32| {
        Row::Draft(
            draft.clone(),
            egui::lerp(under..=sizes.row + sizes.row_gap, t),
        )
    };
    let head = draft.category.or(home).and_then(|category| {
        rows.iter()
            .position(|row| matches!(row, Row::Category(c, _) if c.id == category))
    });
    match head {
        Some(head) if matches!(rows.get(head + 1), Some(Row::Empty)) => {
            rows[head + 1] = row(sizes.person);
        }
        Some(head) => {
            let at = end(rows, head + 1);
            rows.insert(at, row(0.0));
        }
        None if voice => {
            let section = rows.iter().position(|row| matches!(row, Row::Section));
            let at = match section {
                Some(section) => end(rows, section + 1),
                None => {
                    let at = end(rows, pins);
                    rows.insert(at, Row::Section);
                    at + 1
                }
            };
            rows.insert(at, row(0.0));
        }
        None => {
            let at = end(rows, pins);
            rows.insert(at, row(0.0));
        }
    }
}

/// The row of a channel that is not there yet, kept in view.
fn draft_row(ui: &Ui, theme: &Theme, slot: Rect, draft: &Draft, sizes: ListSizes) {
    let c = &theme.c;
    let row = Rect::from_min_size(slot.min, Vec2::new(slot.width(), sizes.row));
    ui.scroll_to_rect(row, None);
    let painter = ui.painter().with_clip_rect(slot.intersect(ui.clip_rect()));
    common::fill(&painter, row, theme.radius.sm, c.hover);
    let icon = pos2(row.left() + 10.0, row.center().y - 8.5);
    icons::paint(
        &painter,
        common::channel_icon(draft.kind),
        icon,
        17.0,
        c.muted,
    );
    let mut right = row.right() - 13.0;
    if draft.private {
        let at = pos2(right - 14.0, row.center().y - 7.0);
        icons::paint(&painter, Icon::Lock, at, 14.0, c.muted);
        right -= 24.0;
    }
    let (name, color) = match draft.name.as_str() {
        "" => (servers::channel_draft(), c.muted),
        name => (name, c.text),
    };
    let left = row.left() + 37.0;
    let block = line(ui, name, text::BODY, color, right - left);
    paint_mid(&painter, &block, left, row.center().y);
    let response = ui.interact(slot, Id::unique("channel-draft-row"), egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, name);
}

/// What the sidebar lists, in order, without the people in the rooms and
/// whatever is folded.
pub(super) enum Listed<'a> {
    Section,
    Category(&'a Category),
    Empty,
    Channel(&'a Channel),
}

/// `sidebarRows`: uncategorised text channels and forums, the uncategorised voice
/// rooms under their own heading, then the categories. A category named
/// like the heading in either language ("Sprachkanäle" or "Voice
/// channels") takes the rooms at its top instead, so the heading does not
/// show twice. Only the list merges: the rooms stay uncategorised,
/// so a channel created from one of them is uncategorised too, and deleting
/// that category leaves them under their own heading again.
pub(super) fn listed(detail: &gelabber_client::ServerDetail) -> Vec<Listed<'_>> {
    let loose = |voice: bool| {
        detail
            .channels
            .iter()
            .filter(move |c| c.category_id.is_none() && (c.kind == ChannelKind::Voice) == voice)
    };
    let voice: Vec<&Channel> = loose(true).collect();
    let home = detail.voice_home().filter(|_| !voice.is_empty());
    let mut out: Vec<Listed<'_>> = loose(false).map(Listed::Channel).collect();
    if home.is_none() && !voice.is_empty() {
        out.push(Listed::Section);
        out.extend(voice.iter().map(|c| Listed::Channel(c)));
    }
    for category in &detail.categories {
        out.push(Listed::Category(category));
        let rooms = voice.iter().copied().filter(|_| home == Some(category.id));
        let inside: Vec<&Channel> = rooms
            .chain(
                detail
                    .channels
                    .iter()
                    .filter(|c| c.category_id == Some(category.id)),
            )
            .collect();
        if inside.is_empty() {
            out.push(Listed::Empty);
        }
        out.extend(inside.into_iter().map(Listed::Channel));
    }
    out
}

/// `channelOrder`: every channel in the order the sidebar lists them,
/// folded or not.
pub fn channel_order(detail: &gelabber_client::ServerDetail) -> Vec<Uuid> {
    listed(detail)
        .into_iter()
        .filter_map(|item| match item {
            Listed::Channel(c) => Some(c.id),
            _ => None,
        })
        .collect()
}

/// The first text channel the sidebar lists: where a page whose channel
/// is gone (deleted, or the user lost access) goes instead.
pub fn first_text_channel(detail: &gelabber_client::ServerDetail) -> Option<Uuid> {
    listed(detail).into_iter().find_map(|item| match item {
        Listed::Channel(c) if c.kind == ChannelKind::Text => Some(c.id),
        _ => None,
    })
}

/// A caps heading whose text box ends 7px above the slot's bottom.
fn caps(ui: &Ui, slot: Rect, label: &str, max: f32) {
    let theme = Theme::of(ui.ctx());
    let block = line(ui, &label.to_uppercase(), text::CAPS, theme.c.muted, max);
    block.paint(
        ui.painter(),
        pos2(slot.left() + 8.0, slot.bottom() - 7.0 - block.height()),
    );
}

/// A row's part in its list's roving Tab stop.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RowKeys {
    /// The item of this row that Tab reaches, when the row holds the stop.
    pub(super) stop: Option<usize>,
    /// Focus is inside the row: its actions show as on hover.
    within: bool,
}

/// A category: its row folds its channels away and back (GEL-171), under a
/// chevron that says which, and offers its menu and, with `can_add`, a new
/// channel in it. Whether folding was asked for.
#[allow(clippy::too_many_arguments)]
fn category_row(
    ui: &mut Ui,
    app: &AppCtx,
    slot: Rect,
    server: Uuid,
    category: &Category,
    folded: bool,
    can_add: bool,
    now: chrono::DateTime<chrono::Utc>,
    keys: RowKeys,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let id = category_link_id(category.id);
    let focused = ui.memory(|m| m.focused());
    let stop_at = |i: usize, id: Id| keys.stop == Some(i) || focused == Some(id);
    let response = common::click_stop(ui, slot, id, stop_at(0, id));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, category.name()));
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(!folded));
    let owner = || Owner::Category(server, category.clone());
    if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
        row_menu::open(ui.ctx(), owner(), slot, Some(id));
    }
    // The room of the hidden actions stays free.
    let actions = 26.0 * (1 + u8::from(can_add)) as f32;
    let bell = app.client.with_state(|s| {
        let own = notify::setting_of(s, SettingScope::Category, category.id);
        notify::row_bell(own.is_muted(now), own.until, own.level)
    });
    let color = if response.hovered() {
        theme.c.text
    } else {
        theme.c.muted
    };
    let left = slot.left() + 8.0 + 12.0 + 4.0;
    let mut max = slot.right() - 3.0 - actions - 5.0 - left;
    if bell.is_some() {
        max -= 4.0 + 14.0;
    }
    let name = line(ui, &category.name().to_uppercase(), text::CAPS, color, max);
    let top = slot.bottom() - 7.0 - name.height();
    let middle = top + name.height() / 2.0;
    let painter = ui.painter().clone();
    let quarters = if folded { 3 } else { 0 };
    let chevron = pos2(slot.left() + 8.0, middle - 6.0);
    icons::paint_turned(&painter, Icon::Chevron, chevron, 12.0, color, quarters);
    name.paint(&painter, pos2(left, top));
    if let Some(tip) = &bell {
        let right = left + name.width() + 4.0 + 14.0;
        common::row_bell(ui, &painter, &response, tip, right, middle);
    }
    common::focus_visible(ui, &response, slot, theme.radius.sm);
    // Out of sight the actions are not drawn at all, as a channel's: the
    // name is the row's way in. Renaming and deleting are in the menu.
    let menu_open = row_menu::is_open_for(ui.ctx(), category.id);
    if ui.rect_contains_pointer(slot) || keys.within || menu_open {
        let mut at = Rect::from_min_size(
            pos2(slot.right() - 3.0 - actions, slot.bottom() - 27.0),
            Vec2::splat(26.0),
        );
        if can_add {
            let id = Id::unique(("category-add", category.id));
            let label = shell::category_create_channel_label(category.name());
            let add = shell_icon_button_stop(ui, at, Icon::Plus, 14.0, &label, id, stop_at(1, id));
            if row_menu::menu_key(ui, &add) {
                row_menu::open(ui.ctx(), owner(), at, Some(id));
            } else if add.clicked() {
                super::dialogs::open_channel(ui.ctx(), server, None, Some(category.id));
            }
            at = at.translate(Vec2::new(26.0, 0.0));
        }
        let id = Id::unique(("category-more", category.id));
        let label = shell::category_actions_label(category.name());
        let stop = stop_at(1 + usize::from(can_add), id);
        let more = shell_icon_button_stop(ui, at, Icon::More, 14.0, &label, id, stop);
        if row_menu::menu_key(ui, &more) || more.clicked() {
            row_menu::open(ui.ctx(), owner(), at, Some(id));
        }
    }
    response.clicked()
}

/// Whether `ch`'s row offers to join it: a voice channel, for who may join
/// (`can_join`), unless the own call (`own`) runs in it already.
fn joinable(ch: &Channel, can_join: bool, own: Option<Uuid>) -> bool {
    ch.kind == ChannelKind::Voice && can_join && own != Some(ch.id)
}

/// [`joinable`] for the menu of `ch`'s row.
pub(super) fn offers_join(app: &AppCtx, server: Uuid, ch: &Channel) -> bool {
    joinable(
        ch,
        session::can_join(app, server),
        session::own_seat(app, server).map(|(c, _, _)| c),
    )
}

/// Opens `channel`'s page as a click on its row: an unread voice row opens
/// its chat with the page, as a toast of that chat does (design review
/// F5); read, it opens the stage.
fn open_page(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, ch: &Channel, unread: bool) {
    if ch.kind == ChannelKind::Voice && unread {
        crate::screens::voice::chat::ask(ctx, ch.id);
    }
    app.nav.navigate(&format!("/s/{server}/c/{}", ch.id));
}

/// "Kanal öffnen" in the menu of `ch`'s row.
pub(super) fn open_from_menu(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, ch: &Channel) {
    let now = app.client.http().server_now();
    let badge = app.client.with_state(|s| s.channel_badge(ch.id, now));
    open_page(ctx, app, server, ch, badge.count > 0 || badge.dot);
}

/// The link part of a category's row, which folds it.
fn category_link_id(category: Uuid) -> Id {
    Id::unique(("category-toggle", category))
}

/// The link of `channel`'s row.
pub(super) fn row_link_id(channel: Uuid) -> Id {
    Id::unique(("channel-row", channel))
}

/// Where the channel to scroll to in the next frame is kept.
fn reveal_id(server: Uuid) -> Id {
    Id::unique(("channel-edge-reveal", server))
}

/// Shows the voice channel just created (GEL-178): opens its category,
/// scrolls to its row and focuses it. Before the rows are drawn: egui takes
/// the focus back from a widget it does not see.
fn show_new(ctx: &egui::Context, app: &AppCtx, detail: &gelabber_client::ServerDetail) {
    let Some(channel) = new_channel::take_new_in_list(ctx, detail) else {
        return;
    };
    let server = detail.server.id;
    // By place, not `category_id`: see `listed`.
    let mut category = None;
    for item in listed(detail) {
        match item {
            Listed::Category(c) => category = Some(c.id),
            Listed::Channel(c) if c.id == channel => break,
            _ => {}
        }
    }
    let account = app.client.with_state(|s| s.me().map(|me| me.id));
    let account = account.unwrap_or_default();
    if let Some(category) = category
        && collapsed::of(ctx, account, server).contains(&category)
    {
        let existing = detail.categories.iter().map(|c| c.id);
        collapsed::toggle(ctx, account, server, category, existing);
    }
    ctx.data_mut(|d| d.insert_temp(reveal_id(server), channel));
    ctx.memory_mut(|m| m.request_focus(row_link_id(channel)));
    crate::widgets::set_keyboard_focus(ctx, true);
    ctx.request_repaint();
}

/// Hands the focus from one of the row's actions to its link: after a
/// join the actions can be gone, and a widget not drawn loses the focus.
pub(super) fn focus_link_from_actions(ctx: &egui::Context, channel: Uuid) {
    let actions =
        ["join-channel", "edit-channel", "channel-more"].map(|a| Id::unique((a, channel)));
    if ctx
        .memory(|m| m.focused())
        .is_some_and(|id| actions.contains(&id))
    {
        ctx.memory_mut(|m| m.request_focus(row_link_id(channel)));
    }
}

/// What a channel row could show after its name.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    mention: bool,
    live: bool,
    /// How full a voice channel with a user limit is (GEL-158).
    seats: bool,
    /// What the channel warns of (GEL-264).
    warning: bool,
    draft: bool,
    lock: bool,
}

/// `trailingMarks` (channelRowMarks.ts): two marks at most, in this order
/// (design review F25, GEL-512). The unread "@" and the Live say what
/// happens now, a draft is the user's own, the lock never changes. How full
/// a voice channel is and what a channel warns of always show and take the
/// room of one each.
fn trailing_marks(has: Marks) -> Marks {
    let mut room = 2;
    let mut take = |wanted: bool| {
        let shown = wanted && room > 0;
        if shown {
            room -= 1;
        }
        shown
    };
    let mention = take(has.mention);
    let live = take(has.live);
    take(has.seats);
    take(has.warning);
    let draft = take(has.draft);
    Marks {
        mention,
        live,
        seats: has.seats,
        warning: has.warning,
        draft,
        lock: take(has.lock),
    }
}

#[allow(clippy::too_many_arguments)]
fn channel_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    row: Rect,
    server: Uuid,
    ch: &Channel,
    active: bool,
    can_manage: bool,
    // The row offers to join its voice channel: a double click, the first
    // of its actions and its menu.
    join: bool,
    now: chrono::DateTime<chrono::Utc>,
    draft: bool,
    keys: RowKeys,
) {
    let c = theme.c;
    let link_id = row_link_id(ch.id);
    let stop = keys.stop == Some(0) || ui.memory(|m| m.has_focus(link_id));
    let response = common::click_stop(ui, row, link_id, stop);
    let voice = ch.kind == ChannelKind::Voice;
    // Its menu: joining a voice channel for those who may, opening it and
    // the notifications of its conversation for everyone, editing and deleting
    // for those who manage channels. A voice channel's row shows what is
    // unread in its chat (GEL-211).
    if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
        row_menu::open(
            ui.ctx(),
            Owner::Channel(server, ch.clone()),
            row,
            Some(link_id),
        );
    }
    let menu_open = row_menu::is_open_for(ui.ctx(), ch.id);
    let own = session::own_seat(app, server).map(|(c, _, _)| c);
    let (badge, muted, bell, in_voice, live, occupancy) = app.client.with_state(|s| {
        let read = s.read.get(&ch.id);
        let muted = read.is_some_and(|r| r.is_muted(now));
        (
            s.channel_badge(ch.id, now),
            muted,
            // A voice channel's mute is its chat's, like its undimmed name:
            // a bell there would read as the microphone (web `ChannelRow`).
            (!voice)
                .then(|| {
                    notify::row_bell(
                        muted,
                        read.and_then(|r| r.muted_until),
                        notify::setting_of(s, SettingScope::Channel, ch.id).level,
                    )
                })
                .flatten(),
            own == Some(ch.id),
            s.live
                .get(&server)
                .and_then(|l| l.get(&ch.id))
                .is_some_and(|users| !users.is_empty()),
            s.occupancy(server, ch.id).filter(|_| voice),
        )
    });
    let full = occupancy.is_some_and(Occupancy::is_full);
    let hovered = response.hovered();
    let fill = if active {
        c.selected
    } else if hovered || menu_open {
        c.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter().clone();
    common::fill(&painter, row, theme.radius.sm, fill);
    let mut color = if active || hovered || in_voice {
        c.text
    } else {
        c.muted
    };
    // `.is-in-voice` comes after `.is-active` in index.css.
    let icon_color = if in_voice { c.online_text } else { color };
    let unread = badge.count > 0 || badge.dot;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Link,
            true,
            common::with_unread(ch.name(), badge),
        )
    });
    if unread {
        common::edge_bar(&painter, theme, row.left() - 8.0, row.center().y);
        color = c.text;
    }
    icons::paint(
        &painter,
        common::channel_icon(ch.kind),
        pos2(row.left() + 10.0, row.center().y - 8.5),
        17.0,
        icon_color,
    );
    let name_left = row.left() + 10.0 + 17.0 + 10.0;
    let mut name_right = row.right() - 3.0 - 10.0;
    // Hover (or focus) actions cover the name's end with the row's own fill:
    // joining a voice channel, edit for those who manage channels, then "…"
    // for the menu, which holds deleting. Out of sight they are not drawn at
    // all, so neither screen readers nor Tab meet them; the link is the
    // row's way in.
    let shown = hovered || ui.rect_contains_pointer(row) || keys.within || menu_open;
    let actions = shown.then(|| {
        let count = (1 + usize::from(can_manage) + usize::from(join)) as f32;
        Rect::from_min_max(
            pos2(
                row.right() - 3.0 - 6.0 - 26.0 * count,
                row.center().y - 13.0,
            ),
            pos2(row.right() - 3.0, row.center().y + 13.0),
        )
    });
    // Two marks at most after the name (design review F25): the others are
    // only read out.
    let marks = trailing_marks(Marks {
        mention: badge.count > 0,
        live: live && voice,
        seats: occupancy.is_some(),
        warning: ch.content_warning.is_some(),
        draft,
        // One lock a row: that of a full channel goes before.
        lock: ch.limited && !full,
    });
    // The LIVE chip sits at the end of the link, the "@" of an unread
    // mention or a forum's unread replies before it.
    if marks.live {
        let chip_style = text::TextStyle::new(10.0, 700.0, 1.5).tracking(0.04);
        let block = Block::single(ui, "LIVE", chip_style, c.on_live);
        let chip = Rect::from_min_max(
            pos2(name_right - block.width() - 10.0, row.center().y - 8.5),
            pos2(name_right, row.center().y + 8.5),
        );
        painter.rect_filled(chip, corner(theme.radius.sm), c.live);
        paint_mid(&painter, &block, chip.left() + 5.0, chip.center().y);
        name_right = chip.left() - 10.0;
    }
    if marks.mention {
        // Beside the hover actions, not under them (GEL-213).
        let right = actions.map_or(name_right, |a| name_right.min(a.left() - 6.0));
        let count = badge.count.min(i64::from(u32::MAX)) as u32;
        let at = pos2(right, row.center().y + 9.0);
        // A forum's number counts replies.
        let r = match ch.kind {
            kind if kind.holds_posts() => count_badge(&painter, ui, at, count, None),
            _ => mention_badge(&painter, ui, at, count, None),
        };
        name_right = r.left() - 10.0;
    }
    if let Some(Occupancy { people, limit }) = occupancy {
        // `.channel-row-seats`: "3/5", behind a lock once the channel is full.
        let count = Block::single(ui, &format!("{people}/{limit}"), text::META, c.muted);
        let icon = if full { 12.0 + 4.0 } else { 0.0 };
        let seats = Rect::from_min_max(
            pos2(name_right - count.width() - icon, row.center().y - 8.0),
            pos2(name_right, row.center().y + 8.0),
        );
        if full {
            let at = pos2(seats.left(), row.center().y - 6.0);
            icons::paint(&painter, Icon::Lock, at, 12.0, c.muted);
        }
        paint_mid(&painter, &count, seats.left() + icon, row.center().y);
        let said = if full {
            shell::channel_seats_full(people, limit)
        } else {
            shell::channel_seats(people, limit)
        };
        let mark = ui.interact(seats, link_id.with("seats"), egui::Sense::hover());
        crate::widgets::announce(&mark, egui::Role::Label, &said);
        name_right = seats.left() - 10.0;
    }
    if let Some(tip) = &bell {
        name_right = common::row_bell(
            ui,
            &painter,
            &response,
            tip,
            name_right,
            response.rect.center().y,
        ) - 10.0;
    }
    let style = if unread {
        text::BODY.weight(600.0)
    } else {
        text::BODY
    };
    let under = if fill == Color32::TRANSPARENT {
        c.panel
    } else {
        fill
    };
    let name_color = if name_dimmed(muted, voice) {
        mix(under, color, 0.5)
    } else {
        color
    };
    if marks.lock {
        // `.channel-row-lock`: after the draft, before the badge; the hover
        // actions lie over it while they show.
        let lock = super::access::lock(ui, &painter, link_id, name_right - 14.0, row.center().y);
        name_right = lock.left() - 10.0;
    } else if ch.limited {
        // Not drawn, still read out (`.sr-only`).
        let mark = ui.interact(
            Rect::from_center_size(pos2(name_right, row.center().y), Vec2::ZERO),
            link_id.with("lock"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(
            &mark,
            egui::Role::Image,
            gelabber_i18n::roles::limited_label(),
        );
    }
    if draft && !marks.draft {
        let mark = ui.interact(
            Rect::from_center_size(pos2(name_right, row.center().y), Vec2::ZERO),
            link_id.with("draft"),
            egui::Sense::hover(),
        );
        crate::widgets::announce(&mark, egui::Role::Label, shell::channel_draft());
    }
    if marks.draft {
        // `.channel-row-draft`: the pencil titled "Entwurf" before the badge.
        let pencil = Rect::from_min_size(
            pos2(name_right - 13.0, row.center().y - 6.5),
            Vec2::splat(13.0),
        );
        icons::paint(&painter, Icon::Pencil, pencil.min, 13.0, c.muted);
        let mark = ui.interact(pencil, link_id.with("draft"), egui::Sense::hover());
        crate::widgets::announce(&mark, egui::Role::Label, shell::channel_draft());
        mark.on_hover_text(shell::channel_draft());
        name_right = pencil.left() - 10.0;
    }
    if let Some(warning) = ch.content_warning {
        // `.channel-row-warning`, a neutral `.ui-badge`.
        let label = content_notice::label(warning);
        let words = Block::single(ui, &label.to_uppercase(), text::CAPS, c.muted);
        let badge = Rect::from_min_max(
            pos2(name_right - words.width() - 12.0, row.center().y - 10.0),
            pos2(name_right, row.center().y + 10.0),
        );
        painter.rect_filled(badge, corner(theme.radius.xs), c.surface);
        paint_mid(&painter, &words, badge.left() + 6.0, badge.center().y);
        let mark = ui.interact(badge, link_id.with("warning"), egui::Sense::hover());
        crate::widgets::announce(&mark, egui::Role::Label, label);
        name_right = badge.left() - 10.0;
    }
    let name = line(ui, ch.name(), style, name_color, name_right - name_left);
    paint_mid(&painter, &name, name_left, row.center().y);
    common::focus_visible(ui, &response, row, theme.radius.sm);
    let title: Vec<String> = [
        in_voice.then(|| shell::channel_connected(ch.name())),
        full.then(|| shell::channel_full().to_owned()),
        // Counts while it is read (GEL-162).
        (voice && hovered)
            .then(|| call_status::duration(ui.ctx(), app, server, ch.id))
            .flatten()
            .map(|time| gelabber_i18n::voice::call_duration_label(&time)),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !title.is_empty() {
        response.clone().on_hover_text(title.join(" · "));
    }

    if let Some(actions) = actions {
        let label = if voice {
            ch.name().to_owned()
        } else {
            format!("#{}", ch.name())
        };
        painter.rect(
            actions,
            corner(theme.radius.sm),
            under,
            Stroke::NONE,
            StrokeKind::Inside,
        );
        let focused = ui.memory(|m| m.focused());
        let stop_at = |i: usize, id: Id| keys.stop == Some(i) || focused == Some(id);
        let mut x = actions.left() + 6.0;
        // The actions after the link, counted for the roving Tab stop.
        let mut index = 0;
        if join {
            let join_id = Id::unique(("join-channel", ch.id));
            let button = Rect::from_min_size(pos2(x, actions.top()), Vec2::splat(26.0));
            x += 26.0;
            index += 1;
            let button = shell_icon_button_stop(
                ui,
                button,
                Icon::Phone,
                14.0,
                &shell::channel_join_label(&label),
                join_id,
                stop_at(index, join_id),
            );
            if row_menu::menu_key(ui, &button) {
                row_menu::open(
                    ui.ctx(),
                    Owner::Channel(server, ch.clone()),
                    row,
                    Some(join_id),
                );
            } else if button.clicked() {
                focus_link_from_actions(ui.ctx(), ch.id);
                session::join_and_open(ui.ctx(), app, server, ch.id);
                return;
            }
        }
        if can_manage {
            let edit_id = Id::unique(("edit-channel", ch.id));
            let edit = Rect::from_min_size(pos2(x, actions.top()), Vec2::splat(26.0));
            x += 26.0;
            index += 1;
            let edit = shell_icon_button_stop(
                ui,
                edit,
                Icon::Pencil,
                14.0,
                &shell::channel_edit_label(&label),
                edit_id,
                stop_at(index, edit_id),
            );
            if row_menu::menu_key(ui, &edit) {
                row_menu::open(
                    ui.ctx(),
                    Owner::Channel(server, ch.clone()),
                    row,
                    Some(edit_id),
                );
            } else if edit.clicked() {
                super::dialogs::open_channel(ui.ctx(), server, Some(ch), ch.category_id);
                return;
            }
        }
        let more_id = Id::unique(("channel-more", ch.id));
        let more = Rect::from_min_size(pos2(x, actions.top()), Vec2::splat(26.0));
        index += 1;
        let response = shell_icon_button_stop(
            ui,
            more,
            Icon::More,
            14.0,
            &shell::channel_actions_label(&label),
            more_id,
            stop_at(index, more_id),
        );
        if response.clicked() || row_menu::menu_key(ui, &response) {
            row_menu::open(
                ui.ctx(),
                Owner::Channel(server, ch.clone()),
                more,
                Some(more_id),
            );
            return;
        }
    }
    // A click opens the page. A double click joins on top: its first click
    // opened the page, and its second one goes to the page already open,
    // which is no navigation (`Nav::navigate`).
    if response.clicked() {
        let unread = unread && !response.double_clicked();
        open_page(ui.ctx(), app, server, ch, unread);
    }
    if join && response.double_clicked() {
        session::join(ui.ctx(), app, server, ch.id);
    }
}

fn person_row(
    ui: &mut Ui,
    app: &mut AppCtx,
    theme: &Theme,
    row: Rect,
    detail: &gelabber_client::ServerDetail,
    seat: &Seat,
) {
    let Seat {
        user,
        occupant,
        live,
    } = *seat;
    let c = theme.c;
    let me = app.client.with_state(|s| s.me().map(|m| m.id));
    let member = detail.members.iter().find(|m| m.user_id == user);
    // The account's name: the menu's questions and the initials.
    let name = member.map_or(shell::someone(), |m| m.name.as_str());
    // As the viewer sees them in the server (GEL-91).
    let (shown, picture) = app.client.with_state(|s| {
        member.map_or((shell::someone().to_owned(), None), |m| {
            let shown = s.shown_member(m);
            (shown.name.to_owned(), shown.avatar_url.map(str::to_owned))
        })
    });
    let title = if me == Some(user) {
        shell::participant_own_profile()
    } else {
        session::profile_label(app, detail.server.id, occupant.channel_id)
    };
    let person_id = Id::unique(("voice-person", occupant.channel_id, user));
    let watch_id = Id::unique(("voice-person-watch", occupant.channel_id, user));
    // Read before the row is drawn: on Tab the row lets the focus go, and
    // its button has to be there to take it.
    let focused = ui.memory(|m| m.focused());
    let focus_within = focused == Some(person_id) || focused == Some(watch_id);
    let response = common::click(ui, row, person_id);
    let server = detail.server.id;
    let offer = crate::screens::voice::hint::watch_offer(app, server, occupant.channel_id, user);
    let open_menu = |ui: &Ui, opener: Id| {
        let owner = Owner::Live {
            server,
            channel: occupant.channel_id,
            user,
            name: name.to_owned(),
        };
        row_menu::open(ui.ctx(), owner, row, Some(opener));
    };
    // A click opens the profile with its volume controls. So does a right
    // click, unless the person is live: that opens the menu with
    // "Zuschauen" (GEL-234).
    if offer.is_some() && (response.secondary_clicked() || row_menu::menu_key(ui, &response)) {
        open_menu(ui, person_id);
    } else if response.clicked() || response.secondary_clicked() {
        super::overlays::open_member(ui.ctx(), server, user);
    }
    let painter = ui.painter().clone();
    let menu_open = offer.is_some() && row_menu::is_open_for(ui.ctx(), user);
    let lit = ui.rect_contains_pointer(row) || menu_open;
    if lit {
        common::fill(&painter, row, theme.radius.sm, c.hover);
    }
    let under = if lit { c.hover } else { c.panel };
    let watch = offer.filter(|_| lit || focus_within).map(|label| {
        let at = Rect::from_center_size(
            pos2(row.right() - 3.0 - 13.0, row.center().y),
            Vec2::splat(26.0),
        );
        (label, at)
    });
    let avatar = Rect::from_min_size(
        pos2(row.left() + 36.0, row.center().y - 10.0),
        Vec2::splat(20.0),
    );
    let speaking = seat.speaks(app);
    response.widget_info(|| {
        let label = participant_label(
            &shown,
            speaking,
            live,
            occupant.camera,
            occupant.muted || occupant.moderator_muted,
            occupant.deafened || occupant.moderator_deafened,
        );
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let frame = member
        .and_then(|m| AvatarFrame::of(m.avatar_decoration.as_deref(), m.accent_color.as_deref()));
    crate::screens::voice::look::avatar(
        ui,
        app.images,
        avatar,
        Some(user),
        name,
        picture.as_deref(),
        9.0,
        under,
        frame,
        speaking,
    );
    let mut right = watch.map_or(row.right() - 8.0, |(_, at)| at.left() - 6.0);
    let mut live_mark = None;
    let mut marks: Vec<(Icon, f32, Color32)> = Vec::new();
    if live {
        marks.push((Icon::Live, 13.0, c.live_text));
    }
    if occupant.camera {
        marks.push((Icon::Camera, 13.0, c.muted));
    }
    // A moderator's deafen and mute (GEL-145) as the person's own.
    if occupant.deafened || occupant.moderator_deafened {
        marks.push((Icon::HeadsetOff, 13.0, c.danger));
    } else if occupant.muted || occupant.moderator_muted {
        marks.push((Icon::MicOff, 13.0, c.danger));
    }
    for (icon, size, color) in marks.iter().rev() {
        right -= size;
        let at = pos2(right, row.center().y - size / 2.0);
        icons::paint(&painter, *icon, at, *size, *color);
        if *icon == Icon::Live {
            live_mark = Some(Rect::from_min_size(at, Vec2::splat(*size)));
        }
        right -= 8.0;
    }
    if speaking {
        right -= SPEAKING_BARS_WIDTH;
        speaking_bars(ui, &painter, theme, pos2(right, row.center().y));
        right -= 8.0;
    }
    let left = avatar.right() + 8.0;
    let block = line(
        ui,
        &shown,
        text::UI.weight(400.0).line_height(1.5),
        if speaking { c.text } else { c.muted },
        right - left,
    );
    paint_mid(&painter, &block, left, row.center().y);
    // The Live's preview picture at its mark (GEL-222), in the row's
    // tooltip's place.
    let preview = live_mark.filter(|_| !menu_open).and_then(|mark| {
        let id = person_id.with("live-mark");
        let hover = ui.interact(mark.expand(3.0), id, egui::Sense::hover());
        let due = tooltip::hovered(&hover) || tooltip::focused(&response);
        let person = (server, occupant.channel_id, user);
        let picture = due.then(|| live_preview::texture(ui.ctx(), app.client, person));
        Some((mark, picture??))
    });
    match preview {
        Some((mark, picture)) => live_preview::card(ui.ctx(), mark, &picture),
        None => {
            response.on_hover_text(title);
        }
    }
    if let Some((label, at)) = watch {
        let button = shell_icon_button_stop(ui, at, Icon::Eye, 14.0, label, watch_id, true);
        if button.secondary_clicked() || row_menu::menu_key(ui, &button) {
            open_menu(ui, watch_id);
        } else if button.clicked() {
            crate::screens::voice::hint::join_to_watch(
                ui.ctx(),
                app,
                server,
                occupant.channel_id,
                &[user],
            );
        }
    }
}

/// A voice member row's accessible name: the web row's hidden texts after
/// the name, in its order. Deafened wins over muted, as in the row's icon.
fn participant_label(
    name: &str,
    speaking: bool,
    live: bool,
    camera: bool,
    muted: bool,
    deafened: bool,
) -> String {
    let state = if deafened {
        Some(shell::participant_deafened())
    } else if muted {
        Some(shell::participant_muted())
    } else {
        None
    };
    [
        Some(name),
        speaking.then_some(shell::participant_speaking()),
        live.then_some("Live"),
        camera.then(gelabber_i18n::voice::room_camera_on),
        state,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

/// `.speaking-bars`: three 3px bars, 2px apart.
const SPEAKING_BARS_WIDTH: f32 = 13.0;

/// `.speaking-bars` (index.css) from `left_mid`, its left edge at mid
/// height: three 12px level bars beside a speaking name, so speaking is not
/// told by the green ring alone. Each scales 35 % → 100 % and back over
/// 0.9s, 0.3s apart; with less motion they rest at 50, 100 and 70 %.
fn speaking_bars(ui: &Ui, painter: &egui::Painter, theme: &Theme, left_mid: egui::Pos2) {
    let reduced = crate::theme::motion::reduced(ui.ctx());
    let time = ui.input(|i| i.time);
    for (i, rest) in [0.5_f32, 1.0, 0.7].into_iter().enumerate() {
        let scale = if reduced {
            rest
        } else {
            // `animation-delay: -0.3s × i`, `alternate`, `ease-in-out`.
            let k = (time + 0.3 * i as f64) / 0.9;
            let f = k.fract() as f32;
            let x = if (k.floor() as i64) % 2 == 0 {
                f
            } else {
                1.0 - f
            };
            0.35 + 0.65 * x * x * (3.0 - 2.0 * x)
        };
        let h = 12.0 * scale;
        let bar = Rect::from_center_size(
            pos2(left_mid.x + 1.5 + 5.0 * i as f32, left_mid.y),
            Vec2::new(3.0, h),
        );
        painter.rect_filled(bar, corner(1.5), theme.c.speaking);
    }
    if !reduced {
        crate::widgets::motion::keep_moving(ui.ctx());
    }
}

/// `.shell-icon-button`: transparent, muted, hover fill and text colour.
pub fn shell_icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    size: f32,
    label: &str,
    id: Id,
) -> egui::Response {
    shell_icon_button_stop(ui, rect, icon, size, label, id, true)
}

/// Like [`shell_icon_button`]; `stop` whether Tab reaches it.
pub fn shell_icon_button_stop(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    size: f32,
    label: &str,
    id: Id,
    stop: bool,
) -> egui::Response {
    let ink = Ink::of(&Theme::of(ui.ctx()));
    icon_button(ui, rect, icon, size, label, id, stop, ink)
}

#[allow(clippy::too_many_arguments)]
fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    size: f32,
    label: &str,
    id: Id,
    stop: bool,
    ink: Ink,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let response = common::click_stop(ui, rect, id, stop).on_hover_text(label);
    common::focus_visible(ui, &response, rect, theme.radius.sm);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let color = if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.sm, ink.hover);
        ink.text
    } else {
        ink.muted
    };
    icons::paint_centered(ui.painter(), icon, rect, size, color);
    response
}

/// What the server menu offers.
struct ServerMenu {
    muted: bool,
    can_invite: bool,
    can_manage: bool,
    can_settings: bool,
    /// No "Server verlassen": the owner's, or a preview's (GEL-110).
    stays: bool,
    /// "Serverprofil bearbeiten" (GEL-91).
    profile: bool,
    /// "Rollen wählen" (GEL-163).
    chooses: bool,
    /// "Regeln" (GEL-160).
    rules: bool,
    /// "Server melden" (GEL-136).
    reports: bool,
    /// "Beitritte pausieren…" (GEL-157).
    pauses: bool,
    /// The open flags, counted beside the entry to the settings.
    flags: Option<u32>,
    /// The requests to join that wait for an answer (GEL-146).
    join_requests: u64,
    /// How strangers join while they find the server in the directory
    /// (GEL-168).
    listed: Option<JoinMode>,
}

/// The server menu under the name (`.shell-menu`): 208 wide at least,
/// 36px items with muted icons.
fn server_menu(
    ui: &mut Ui,
    app: &mut AppCtx,
    anchor: Rect,
    server: Uuid,
    name: &str,
    menu: ServerMenu,
) {
    /// The one red row.
    const LEAVE: u8 = 5;
    const REPORT: u8 = 6;
    const PAUSE: u8 = 7;
    const PROFILE: u8 = 8;
    const ROLES: u8 = 9;
    /// The entry to the settings, which counts the open flags.
    const SETTINGS: u8 = 4;
    const JOIN_REQUESTS: u8 = 10;
    const RULES: u8 = 11;
    const HIDE_MUTED: u8 = 12;
    const AVATARS_ONLY: u8 = 13;
    let account = app.client.with_state(|s| s.me().map(|me| me.id));
    let account = account.unwrap_or_default();
    let options = personal_list::options(ui.ctx(), account, server);
    let ServerMenu {
        muted,
        can_invite,
        can_manage,
        can_settings,
        stays,
        profile,
        chooses,
        rules,
        reports,
        pauses,
        flags,
        join_requests,
        listed,
    } = menu;
    let requests_label = shell::server_menu_join_requests(join_requests);
    let mut items: Vec<(Icon, &str, u8)> = Vec::new();
    if can_invite {
        items.push((Icon::Link, shell::server_menu_invite(), 0));
    }
    items.push((
        if muted { Icon::BellOff } else { Icon::Bell },
        shell::row_menu_notification_settings(),
        1,
    ));
    for (label, action) in [
        (shell::server_menu_hide_muted(), HIDE_MUTED),
        (shell::server_menu_avatars_only(), AVATARS_ONLY),
    ] {
        items.push((Icon::Check, label, action));
    }
    if profile {
        items.push((Icon::Pencil, shell::server_menu_profile(), PROFILE));
    }
    if chooses {
        items.push((Icon::Check, servers::role_choice_title(), ROLES));
    }
    if rules {
        items.push((Icon::File, servers::rules_label(), RULES));
    }
    if can_manage {
        items.push((Icon::Plus, shell::server_menu_create_channel(), 2));
        items.push((Icon::Plus, shell::server_menu_create_category(), 3));
    }
    if can_settings {
        items.push((Icon::Gear, shell::server_menu_settings(), SETTINGS));
    } else {
        items.push((Icon::Users, shell::server_menu_members(), SETTINGS));
    }
    if join_requests > 0 {
        items.push((Icon::UserPlus, &requests_label, JOIN_REQUESTS));
    }
    if pauses {
        items.push((Icon::Lock, shell::server_menu_pause_joins(), PAUSE));
    }
    if reports {
        items.push((Icon::Warning, shell::server_menu_report(), REPORT));
    }
    if !stays {
        items.push((Icon::ArrowRight, shell::server_menu_leave(), LEAVE));
    }
    let widest = items
        .iter()
        .map(|(_, label, _)| Block::single(ui, label, text::UI, Color32::WHITE).width())
        .fold(0.0, f32::max);
    let width = anchor.width().max(208.0).max(widest + 60.0);
    let picked = Popover::new(("server-menu", server), anchor)
        .min_width(width)
        .show(ui.ctx(), |ui| {
            let mut picked = None;
            ui.spacing_mut().item_spacing.y = 2.0;
            if let Some(mode) = listed {
                menu_note(
                    ui,
                    crate::screens::discover::listed_notice(mode),
                    width - 18.0,
                );
            }
            for (icon, label, action) in &items {
                let count = flags.filter(|_| *action == SETTINGS);
                let row = match *action {
                    HIDE_MUTED => option_row(ui, label, width - 18.0, options.hide_muted),
                    AVATARS_ONLY => option_row(ui, label, width - 18.0, options.avatars_only),
                    _ => menu_row(ui, *icon, label, width - 18.0, *action == LEAVE),
                };
                if let Some(n) = count {
                    crate::widgets::count_badge(
                        ui.painter(),
                        ui,
                        pos2(row.rect.right() - 10.0, row.rect.center().y + 9.0),
                        n,
                        None,
                    );
                    let said = gelabber_i18n::server_settings::flags_count(u64::from(n));
                    ui.ctx()
                        .accesskit_node_builder(row.id, |node| node.set_description(said));
                }
                if row.clicked() {
                    picked = Some(*action);
                }
            }
            picked
        });
    match picked {
        None => {
            // Esc or a press outside; a press on the button toggles itself
            // (only a press: the pointer may rest there while Esc is hit).
            let on_button = ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer.interact_pos().is_some_and(|p| anchor.contains(p))
            });
            if !on_button {
                state::with(ui.ctx(), |s| s.server_menu = false);
            }
        }
        Some(None) => {}
        Some(Some(action)) => {
            state::with(ui.ctx(), |s| s.server_menu = false);
            match action {
                0 => super::dialogs::open_invite(ui.ctx(), server, name),
                1 => super::overlays::open_notifications(
                    ui.ctx(),
                    super::overlays::Target::server(server, name),
                ),
                2 => super::dialogs::open_channel(ui.ctx(), server, None, None),
                3 => super::dialogs::open_category(ui.ctx(), server, None),
                LEAVE => {
                    super::overlays::ask(ui.ctx(), super::overlays::Question::leave(server, name))
                }
                PAUSE => {
                    super::overlays::ask(ui.ctx(), super::overlays::Question::pause_joins(server))
                }
                PROFILE => super::server_profile::open(ui.ctx(), server),
                ROLES => super::role_choice::open(ui.ctx(), server),
                RULES => super::rules::open(ui.ctx(), server),
                HIDE_MUTED => personal_list::change(ui.ctx(), account, server, |options| {
                    options.hide_muted = !options.hide_muted;
                }),
                AVATARS_ONLY => personal_list::change(ui.ctx(), account, server, |options| {
                    options.avatars_only = !options.avatars_only;
                }),
                JOIN_REQUESTS => app
                    .nav
                    .navigate(&crate::platform::notify::rules::join_requests_path(server)),
                REPORT => super::overlays::open_report(
                    ui.ctx(),
                    super::overlays::report::Target::Server {
                        id: server,
                        name: name.to_owned(),
                    },
                ),
                _ if can_settings => app.nav.navigate(&format!("/s/{server}/settings")),
                _ => app.nav.navigate(&Page::Members.href(server)),
            }
        }
    }
}

/// Text above a menu's entries, a rule under it (`.shell-row-menu-intro`).
fn menu_note(ui: &mut Ui, words: &str, width: f32) {
    let c = Theme::of(ui.ctx()).c;
    let block = Block::wrapped(ui, words, text::META, c.muted, width - 20.0);
    let size = Vec2::new(width, 4.0 + block.height() + 8.0 + 1.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    crate::widgets::announce(&response, egui::Role::Label, words);
    block.paint(ui.painter(), rect.min + Vec2::new(10.0, 4.0));
    let line = rect.bottom() - 1.0;
    crate::widgets::rule_h(ui.painter(), c.border, rect.left()..=rect.right(), line);
    ui.add_space(4.0);
}

/// `.shell-menu-item` of the server menu: min-height 36, padding 0 10,
/// gap 10, radius 5, 16px icons; `danger` in red.
fn menu_row(ui: &mut Ui, icon: Icon, label: &str, width: f32, danger: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let (icon_color, color) = if danger {
        (theme.c.danger, theme.c.danger)
    } else {
        (theme.c.muted, theme.c.text)
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 36.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.sm, theme.c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    icons::paint(
        ui.painter(),
        icon,
        pos2(rect.left() + 10.0, rect.center().y - 8.0),
        16.0,
        icon_color,
    );
    let block = Block::single(ui, label, text::UI, color);
    paint_mid(ui.painter(), &block, rect.left() + 36.0, rect.center().y);
    response
}

/// A [`menu_row`] that is on or off, with a tick while it is on.
fn option_row(ui: &mut Ui, label: &str, width: f32, on: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let block = Block::wrapped(ui, label, text::UI, theme.c.text, width - 36.0 - 10.0);
    let size = Vec2::new(width, block.height().max(36.0));
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    if response.hovered() {
        common::fill(ui.painter(), rect, theme.radius.sm, theme.c.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if on {
        let at = pos2(rect.left() + 10.0, rect.center().y - 8.0);
        icons::paint(ui.painter(), Icon::Check, at, 16.0, theme.c.text);
    }
    paint_mid(ui.painter(), &block, rect.left() + 36.0, rect.center().y);
    response
}

/// `SidebarPlaceholder`: the brand line, four pulsing bars while loading,
/// or the failure with "Erneut versuchen".
pub fn placeholder(
    ui: &mut Ui,
    app: &AppCtx,
    rect: Rect,
    failure: Option<&str>,
    retry: &mut dyn FnMut(),
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    brand(ui, rect);
    let painter = ui.painter().clone();
    // `aria-label` of the <aside>, and its role="status" text.
    let region = ui.interact(
        rect,
        Id::unique("sidebar-placeholder"),
        egui::Sense::hover(),
    );
    crate::widgets::announce(
        &region,
        egui::Role::Navigation,
        if failure.is_some() {
            shell::sidebar_label()
        } else {
            shell::sidebar_loading_label()
        },
    );
    match failure {
        None => {
            let k = crate::widgets::skeleton::pulse(ui);
            for i in 0..4 {
                let bar = Rect::from_min_size(
                    pos2(
                        rect.left() + 18.0,
                        rect.top() + 52.0 + 24.0 + 36.0 * i as f32,
                    ),
                    Vec2::new(rect.width() - 1.0 - 36.0, 22.0),
                );
                painter.rect_filled(bar, corner(theme.radius.sm), c.surface.gamma_multiply(k));
            }
        }
        Some(message) => {
            let block = Block::wrapped(
                ui,
                message,
                text::BODY.line_height(1.6),
                c.muted,
                rect.width() - 45.0,
            );
            let top = rect.top() + 52.0 + 24.0;
            block.paint(&painter, pos2(rect.left() + 22.0, top));
            let status = ui.interact(
                Rect::from_min_size(pos2(rect.left() + 22.0, top), block.size()),
                Id::unique("sidebar-failure"),
                egui::Sense::hover(),
            );
            crate::widgets::announce(&status, egui::Role::Status, message);
            let busy = app.client.busy();
            let label = if busy {
                gelabber_i18n::common::loading()
            } else {
                gelabber_i18n::common::try_again()
            };
            let lb = Block::single(ui, label, text::BODY.weight(600.0), c.text);
            let button = Rect::from_min_size(
                pos2(rect.left() + 22.0, top + block.height() + 12.0),
                Vec2::new(lb.width() + 26.0, 36.0),
            );
            let response = common::click(ui, button, Id::unique("sidebar-retry"));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !busy, label));
            painter.rect(
                button,
                corner(theme.radius.sm),
                if response.hovered() {
                    c.hover
                } else {
                    Color32::TRANSPARENT
                },
                Stroke::new(1.0, c.border),
                StrokeKind::Inside,
            );
            paint_mid(&painter, &lb, button.left() + 13.0, button.center().y);
            if response.clicked() && !busy {
                retry();
            }
        }
    }
}

/// `.sidebar-brand`: "Gelabber" on the 52px header line.
pub fn brand(ui: &Ui, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let style = text::TextStyle::new(16.0, 700.0, 1.5).tracking(-0.3 / 16.0);
    let block = Block::single(ui, "Gelabber", style, theme.c.text);
    paint_mid(ui.painter(), &block, rect.left() + 16.0, rect.top() + 25.5);
    hairline_h(
        ui.painter(),
        &theme,
        rect.left()..=rect.right() - 1.0,
        rect.top() + 51.0,
    );
}

/// [`brand`] with a blocked server's name in it (the notice's sidebar).
pub fn brand_named(ui: &Ui, rect: Rect, name: &str) {
    let theme = Theme::of(ui.ctx());
    let style = text::TextStyle::new(16.0, 700.0, 1.5).tracking(-0.3 / 16.0);
    let block = line(ui, name, style, theme.c.text, rect.width() - 1.0 - 32.0);
    paint_mid(ui.painter(), &block, rect.left() + 16.0, rect.top() + 25.5);
    hairline_h(
        ui.painter(),
        &theme,
        rect.left()..=rect.right() - 1.0,
        rect.top() + 51.0,
    );
}

/// A muted channel's name is dimmed (`.is-muted`), but not a voice
/// channel's: its mute is its chat's, and the room is no less there
/// (design review F6).
fn name_dimmed(muted: bool, voice: bool) -> bool {
    muted && !voice
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testkit::click_role;

    /// Design review F25 (GEL-512): two marks at most after the name, the
    /// mention and the Live first, as channelRowMarks.test.ts.
    #[test]
    fn a_row_shows_two_marks_after_its_name_at_most() {
        let all = Marks {
            mention: true,
            live: true,
            seats: false,
            warning: false,
            draft: true,
            lock: true,
        };
        assert_eq!(
            trailing_marks(all),
            Marks {
                mention: true,
                live: true,
                ..Marks::default()
            }
        );
        let quiet = Marks {
            live: true,
            draft: true,
            lock: true,
            ..Marks::default()
        };
        assert_eq!(
            trailing_marks(quiet),
            Marks {
                live: true,
                draft: true,
                ..Marks::default()
            }
        );
        let locked = Marks {
            lock: true,
            ..Marks::default()
        };
        assert_eq!(trailing_marks(locked), locked);
        // How full the channel is takes the room of one (GEL-158).
        let limited = Marks {
            seats: true,
            draft: true,
            lock: true,
            ..Marks::default()
        };
        assert_eq!(
            trailing_marks(limited),
            Marks {
                lock: false,
                ..limited
            }
        );
        // What the channel warns of likewise (GEL-264).
        let marked = Marks {
            warning: true,
            ..limited
        };
        assert_eq!(
            trailing_marks(marked),
            Marks {
                seats: true,
                warning: true,
                ..Marks::default()
            }
        );
    }

    /// Design review F6: a muted text channel is dimmed, a muted voice
    /// channel is not.
    #[test]
    fn a_muted_voice_channel_is_not_dimmed() {
        assert!(name_dimmed(true, false));
        assert!(!name_dimmed(true, true));
        assert!(!name_dimmed(false, false));
    }

    /// Wohnzimmer with `categories` as (n, name) and `channels` as
    /// (n, category n or 0 for none, name, kind).
    fn detail(
        categories: &[(u8, &str)],
        channels: &[(u8, u8, &str, &str)],
    ) -> gelabber_client::ServerDetail {
        let id = |kind: char, n: u8| format!("00000000-0000-4000-8000-0000000000{kind}{n}");
        let categories: Vec<_> = categories
            .iter()
            .map(|(n, name)| {
                serde_json::json!({
                    "id": id('b', *n), "server_id": id('a', 0), "name": name,
                    "created_at": "2026-01-01T00:00:00Z"
                })
            })
            .collect();
        let channels: Vec<_> = channels
            .iter()
            .map(|(n, category, name, kind)| {
                serde_json::json!({
                    "id": id('c', *n), "server_id": id('a', 0),
                    "limited": false, "role_ids": [], "category_id": (*category > 0).then(|| id('b', *category)),
                    "name": name, "kind": kind, "created_at": "2026-01-01T00:00:00Z"
                })
            })
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": id('a', 0), "name": "Wohnzimmer", "owner_id": id('d', 1), "icon_url": null,
            "created_at": "2026-01-01T00:00:00Z", "role": "owner",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": categories, "channels": channels, "members": [], "emoji": []
        }))
        .expect("server detail")
    }

    fn names(detail: &gelabber_client::ServerDetail) -> Vec<String> {
        listed(detail)
            .into_iter()
            .map(|item| match item {
                Listed::Section => format!("section:{}", servers::voice_heading()),
                Listed::Category(c) => format!("category:{}", c.name()),
                Listed::Empty => "empty".to_owned(),
                Listed::Channel(c) => c.name().to_owned(),
            })
            .collect()
    }

    /// The cases of servers/rows.test.ts "sidebar order".
    #[test]
    fn loose_voice_rooms_get_their_heading_once() {
        let own = detail(
            &[(1, "Textkanäle"), (2, "Voice")],
            &[
                (1, 0, "loose", "text"),
                (2, 0, "Zocken", "voice"),
                (3, 1, "allgemein", "text"),
                (4, 2, "Lounge", "voice"),
            ],
        );
        assert_eq!(
            names(&own),
            [
                "loose",
                "section:Sprachkanäle",
                "Zocken",
                "category:Textkanäle",
                "allgemein",
                "category:Voice",
                "Lounge"
            ]
        );

        let named = detail(
            &[
                (1, "Textkanäle"),
                (2, " sprachkanäle "),
                (3, "Sprachkanäle"),
            ],
            &[
                (1, 0, "loose", "text"),
                (2, 0, "Zocken", "voice"),
                (3, 1, "allgemein", "text"),
                (4, 2, "Sofa", "voice"),
            ],
        );
        assert_eq!(
            names(&named),
            [
                "loose",
                "category:Textkanäle",
                "allgemein",
                "category: sprachkanäle ",
                "Zocken",
                "Sofa",
                "category:Sprachkanäle",
                "empty"
            ]
        );
        let order: Vec<String> = channel_order(&named)
            .into_iter()
            .map(|id| id.to_string()[34..].to_owned())
            .collect();
        assert_eq!(order, ["c1", "c3", "c2", "c4"]);

        let empty = detail(&[(1, "Sprachkanäle")], &[(1, 0, "Zocken", "voice")]);
        assert_eq!(names(&empty), ["category:Sprachkanäle", "Zocken"]);
    }

    /// A server created in English merges for a German viewer, and the
    /// other way round (servers/rows.test.ts "either language").
    #[test]
    fn the_voice_heading_merges_in_either_language() {
        let english = detail(&[(1, "Voice channels")], &[(1, 0, "Living room", "voice")]);
        assert_eq!(names(&english), ["category:Voice channels", "Living room"]);
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let german = detail(&[(1, "Sprachkanäle")], &[(1, 0, "Wohnzimmer", "voice")]);
        assert_eq!(names(&german), ["category:Sprachkanäle", "Wohnzimmer"]);
        let loose = detail(&[], &[(1, 0, "Wohnzimmer", "voice")]);
        assert_eq!(names(&loose), ["section:Voice channels", "Wohnzimmer"]);
    }

    // The web row's hidden texts (ParticipantRowView): screen readers hear
    // who speaks, not only a green ring.
    #[test]
    fn participant_names_say_the_voice_state() {
        assert_eq!(
            participant_label("Bob", false, false, false, false, false),
            "Bob"
        );
        assert_eq!(
            participant_label("Bob", true, false, false, false, false),
            "Bob, spricht"
        );
        assert_eq!(
            participant_label("Bob", true, true, false, false, false),
            "Bob, spricht, Live"
        );
        assert_eq!(
            participant_label("Bob", true, true, true, false, false),
            "Bob, spricht, Live, Kamera an"
        );
        assert_eq!(
            participant_label("Bob", false, false, true, true, false),
            "Bob, Kamera an, stumm"
        );
        assert_eq!(
            participant_label("Bob", false, true, false, true, true),
            "Bob, Live, taub"
        );
    }

    /// Esc closes the server menu also while the pointer still rests on
    /// the name that opened it.
    #[test]
    fn esc_closes_the_server_menu_under_the_pointer() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("server-menu-esc");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Servereinstellungen");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(4);
        assert!(harness.query_by_label("Servereinstellungen").is_none());
        // A click on the name still opens and closes it.
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Servereinstellungen");
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        harness.run_steps(4);
        assert!(harness.query_by_label("Servereinstellungen").is_none());
    }

    /// A member's server menu invites and ends with "Server verlassen",
    /// which asks first, then leaves for "/" (web ChannelSidebar, GEL-193).
    #[test]
    fn the_server_menu_ends_with_leave_for_a_member() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{
            FakeApi, HOME, click, launcher, member_workspace, wait_for, wait_for_label,
            wait_for_path,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("server-menu-leave");
        let api = FakeApi::start(true, |method, path, _| member_workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Server verlassen");
        // The header's button and the menu's first row.
        assert_eq!(harness.query_all_by_label("Leute einladen").count(), 2);
        click(&mut harness, "Server verlassen");
        wait_for_label(&mut harness, "Server „Wohnzimmer“ verlassen?");
        assert!(!api.saw(&format!("POST /servers/{HOME}/leave")));
        click(&mut harness, "Verlassen");
        let leave = format!("POST /servers/{HOME}/leave");
        wait_for(&mut harness, "the leave", |_| api.saw(&leave));
        wait_for_path(&mut harness, "/");
    }

    /// GEL-327: a member without `create_invites` gets neither the
    /// header's invite button nor the menu's row.
    #[test]
    fn a_member_without_create_invites_is_offered_no_invite() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;

        use crate::app::testkit::{
            FakeApi, HOME, Reply, launcher, lena, member_workspace, wait_for_label,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("server-menu-invite");
        let api = FakeApi::start(true, move |method, path, _| {
            if (method, path) == ("GET", "/auth/session") {
                return Some(Reply::json(json!({
                    "user": lena(), "csrf_token": "csrf", "operator": false,
                    "server_version": env!("CARGO_PKG_VERSION")
                })));
            }
            let mut reply = member_workspace(method, path)?;
            match path {
                "/servers" => reply.body[0]["permissions"] = json!([]),
                p if p == format!("/servers/{HOME}") => reply.body["permissions"] = json!([]),
                _ => {}
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Server verlassen");
        assert_eq!(harness.query_all_by_label("Leute einladen").count(), 0);
    }

    /// The owner cannot leave their server, so their menu has no
    /// "Server verlassen".
    #[test]
    fn the_owner_has_no_leave_in_the_server_menu() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("server-menu-owner");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "allgemein");
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Servereinstellungen");
        assert!(harness.query_by_label("Server verlassen").is_none());
        assert_eq!(harness.query_all_by_label("Leute einladen").count(), 2);
    }

    /// GEL-168: a member reads on the overview and in the server menu that
    /// strangers find the server in Entdecken, and no longer once the
    /// operator took it out, without a reload.
    #[test]
    fn a_member_reads_that_the_server_is_listed() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use parking_lot::Mutex;
        use serde_json::{Value, json};

        use crate::app::testkit::{
            EPOCH, FakeApi, HOME, launcher, member_workspace, wait_for, wait_for_label,
        };
        use crate::platform::paths::testing::TempConfig;

        const OPEN: &str = "In Entdecken, Beitritt offen";
        const REQUEST: &str = "In Entdecken, Beitritt auf Anfrage";
        let _config = TempConfig::new("server-menu-listed");
        let mode = std::sync::Arc::new(Mutex::new(json!("open")));
        let answer = std::sync::Arc::clone(&mode);
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            let mut reply = member_workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                reply.body["directory_join_mode"] = answer.lock().clone();
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for(&mut harness, "the notice and the server's events", |h| {
            h.query_by_label(OPEN).is_some() && api.gateway.subscribed(HOME, None)
        });
        click_role(&mut harness, Role::DisclosureTriangle, "Wohnzimmer");
        wait_for_label(&mut harness, "Server verlassen");
        assert_eq!(harness.query_all_by_label(OPEN).count(), 2);
        for (n, next, shown) in [(1, json!("request"), 2), (2, Value::Null, 0)] {
            *mode.lock() = next;
            api.gateway
                .push(json!({"op": "e", "t": "e", "s": HOME, "n": n, "ep": EPOCH,
                                    "d": {"k": "a"}}));
            wait_for(&mut harness, "the new state", |h| {
                h.query_all_by_label(OPEN).count() == 0
                    && h.query_all_by_label(REQUEST).count() == shown
            });
        }
        harness.get_by_label("Server verlassen");
    }

    /// [`workspace`](crate::app::testkit::workspace) without categories or
    /// channels, as `inner` answers it.
    fn no_channels(
        inner: fn(&str, &str) -> Option<crate::app::testkit::Reply>,
    ) -> impl Fn(&str, &str, &str) -> Option<crate::app::testkit::Reply> + Send + Sync + 'static
    {
        move |method, path, _| {
            let mut reply = inner(method, path)?;
            if path == format!("/servers/{}", crate::app::testkit::HOME) {
                reply.body["categories"] = serde_json::json!([]);
                reply.body["channels"] = serde_json::json!([]);
            }
            Some(reply)
        }
    }

    /// Steps until the server's sidebar shows its header and the app is
    /// idle.
    fn settle(h: &mut egui_kittest::Harness<'_, crate::Launcher>) {
        use egui_kittest::kittest::Queryable;

        crate::app::testkit::wait_for(h, "the sidebar's header", |h| {
            h.query_all_by_label("Leute einladen").next().is_some()
        });
        crate::app::testkit::wait_until_idle(h);
    }

    /// GEL-261: who may manage channels finds "Kanal erstellen" under
    /// "Noch keine Kanäle.", and it opens the dialog.
    #[test]
    fn an_empty_channel_list_offers_to_create_one() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("sidebar-empty-manager");
        let api = FakeApi::start(true, no_channels(workspace));
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        settle(&mut h);
        assert!(h.query_by_label("Noch keine Kanäle.").is_some());
        click_role(&mut h, Role::Button, "Kanal erstellen");
        wait_for(&mut h, "the channel dialog", |h| {
            h.query_by_role_and_label(Role::Heading, "Kanal erstellen")
                .is_some()
        });
    }

    /// GEL-261: a member without the right is told there is no channel for
    /// them, with no button.
    #[test]
    fn an_empty_channel_list_offers_a_member_nothing_to_create() {
        use egui_kittest::kittest::Queryable;

        use crate::app::testkit::{FakeApi, HOME, launcher, member_workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("sidebar-empty-member");
        let api = FakeApi::start(true, no_channels(member_workspace));
        let mut h = launcher(&api, &format!("/s/{HOME}"));
        settle(&mut h);
        assert!(
            h.query_by_label("Für dich gibt es hier noch keine Kanäle.")
                .is_some()
        );
        assert!(h.query_by_label("Noch keine Kanäle.").is_none());
        assert!(h.query_by_label("Kanal erstellen").is_none());
    }

    /// GEL-103: a member none of whose roles holds `view_channels` reads
    /// why the list is empty, with no button even where they manage
    /// channels; with it the note stays the old one.
    #[test]
    fn a_member_without_view_channels_is_told_why() {
        use egui_kittest::kittest::Queryable;
        use serde_json::json;

        use crate::app::testkit::{FakeApi, HOME, Reply, launcher, lena, member_workspace};
        use crate::platform::paths::testing::TempConfig;

        const WHY: &str = "Keine deiner Rollen erlaubt dir, Kanäle zu sehen. Frag jemanden, der den Server verwaltet.";
        const NONE_FOR_YOU: &str = "Für dich gibt es hier noch keine Kanäle.";
        for (flags, note) in [
            (&["create_invites"][..], WHY),
            (&["create_invites", "manage_channels"][..], WHY),
            (&["create_invites", "view_channels"][..], NONE_FOR_YOU),
        ] {
            let _config = TempConfig::new("sidebar-no-view");
            let empty = no_channels(member_workspace);
            let api = FakeApi::start(true, move |method, path, body| {
                if (method, path) == ("GET", "/auth/session") {
                    return Some(Reply::json(json!({
                        "user": lena(), "csrf_token": "csrf", "operator": false,
                        "server_version": env!("CARGO_PKG_VERSION")
                    })));
                }
                let mut reply = empty(method, path, body)?;
                let servers = match reply.body.as_array_mut() {
                    Some(list) => list.iter_mut().collect(),
                    None => vec![&mut reply.body],
                };
                for server in servers {
                    if server.get("permissions").is_some() {
                        server["permissions"] = json!(flags);
                    }
                }
                Some(reply)
            });
            let mut h = launcher(&api, &format!("/s/{HOME}"));
            settle(&mut h);
            assert!(h.query_by_label(note).is_some(), "{flags:?}");
            assert!(h.query_by_label("Kanal erstellen").is_none(), "{flags:?}");
        }
    }

    /// GEL-195: a muted channel's row and that of a channel whose own
    /// level is "Nichts" carry their crossed bell's tooltip as their
    /// description; a row with neither has none, and neither has a muted
    /// voice channel's row.
    #[test]
    fn a_muted_or_silent_row_describes_its_bell() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, SPIELE, launcher, wait_for, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::json;

        let _config = TempConfig::new("sidebar-bell");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(json!([{
                "channel_id": "00000000-0000-4000-8000-0000000000c4", "server_id": HOME,
                "read_message_id": null, "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 0, "mention_count": 0, "level": "all",
                "muted": true, "muted_until": null
            }, {
                "channel_id": "00000000-0000-4000-8000-0000000000c2", "server_id": HOME,
                "read_message_id": null, "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 0, "mention_count": 0, "level": "all",
                "muted": true, "muted_until": null
            }]))),
            ("GET", "/notification-settings") => Some(Reply::json(json!([{
                "scope": "channel", "id": SPIELE, "level": "none",
                "muted": false, "muted_until": null, "voice": false, "live": null,
                "suppress_everyone": false
            }]))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        // Each bell comes with an answer of its own, after the rows.
        for (row, bell) in [
            ("musik", "Stumm, bis du es aufhebst"),
            ("spiele", "Benachrichtigungen: Nichts"),
        ] {
            wait_for(&mut harness, &format!("{row}: {bell}"), |h| {
                h.query_by_label(row)
                    .is_some_and(|n| n.accesskit_node().description().as_deref() == Some(bell))
            });
        }
        let allgemein = harness.get_by_role_and_label(egui::accesskit::Role::Link, "allgemein");
        let allgemein = allgemein.accesskit_node();
        assert_eq!(allgemein.description(), None);
        // The muted voice channel Wohnzimmer: its mute is its chat's, so
        // only musik says it.
        let muted_rows = harness
            .query_all(
                egui_kittest::kittest::By::new()
                    .predicate(|n| n.description().as_deref() == Some("Stumm, bis du es aufhebst")),
            )
            .count();
        assert_eq!(muted_rows, 1);
    }

    /// GEL-171, as the web's ChannelSidebar.categories.browser.test.tsx.
    mod categories {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, LENA, Reply, SPIELE, click, focused_label, launcher,
            member_workspace, wait_for, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::{Value, json};

        type Harness = egui_kittest::Harness<'static, crate::Launcher>;
        type Handler = fn(&str, &str) -> Option<Reply>;

        const PLAUDERN: &str = "00000000-0000-4000-8000-0000000000b3";
        const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
        const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
        const UNREAD_MUSIK: &str = "musik, Ungelesene Nachrichten";

        /// A server whose categories have settings, over `rest`.
        fn api(settings: Value, unread: bool, rest: Handler) -> FakeApi {
            let row = move |count: u8| {
                json!([{
                    "channel_id": MUSIK, "server_id": HOME, "read_message_id": null,
                    "read_at": null, "read_order": null,
                    "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                    "suppress_everyone": false, "content_hidden": false, "unread_count": count, "mention_count": 0
                }])
            };
            FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
                ("GET", "/category-notification-settings") => Some(Reply::json(settings.clone())),
                ("GET", "/messages/unread") if unread => Some(Reply::json(row(1))),
                ("PUT", p) if p == format!("/categories/{PLAUDERN}/read") => {
                    Some(Reply::json(row(0)))
                }
                _ => rest(method, path),
            })
        }

        fn open(api: &FakeApi, channel: &str) -> Harness {
            let mut h = launcher(api, &format!("/s/{HOME}/c/{channel}"));
            wait_for_label(&mut h, "Plaudern");
            h
        }

        fn expanded(h: &Harness, name: &str) -> Option<bool> {
            let node = h.get_by_role_and_label(Role::Button, name);
            node.accesskit_node().data().is_expanded()
        }

        fn fold(h: &mut Harness, name: &str) {
            h.get_by_role_and_label(Role::Button, name).click();
            h.run_steps(3);
        }

        fn listed(h: &Harness, name: &str) -> bool {
            h.query_by_role_and_label(Role::Link, name).is_some()
        }

        /// A click, Enter and Space fold and unfold it; the state is there
        /// again after a restart.
        #[test]
        fn a_category_folds_and_stays_folded() {
            let _config = TempConfig::new("sidebar-fold");
            let api = api(json!([]), false, workspace);
            let mut h = open(&api, ALLGEMEIN);
            assert_eq!(expanded(&h, "Plaudern"), Some(true));
            fold(&mut h, "Plaudern");
            assert_eq!(expanded(&h, "Plaudern"), Some(false));
            assert!(!listed(&h, "spiele") && !listed(&h, "musik"));
            assert!(listed(&h, "allgemein"));
            // From the open channel past "Sprachkanäle" and its room.
            h.key_press(egui::Key::Tab);
            h.run_steps(2);
            while focused_label(&h).as_deref() != Some("allgemein") {
                h.key_press(egui::Key::Tab);
                h.run_steps(2);
            }
            for _ in 0..3 {
                h.key_press(egui::Key::ArrowDown);
                h.run_steps(2);
            }
            for (key, open) in [(egui::Key::Enter, true), (egui::Key::Space, false)] {
                assert_eq!(focused_label(&h).as_deref(), Some("Plaudern"));
                h.key_press(key);
                h.run_steps(3);
                assert_eq!(expanded(&h, "Plaudern"), Some(open), "{key:?}");
            }
            drop(h);
            let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
            wait_for_label(&mut h, "Plaudern");
            assert_eq!(expanded(&h, "Plaudern"), Some(false));
            assert!(!listed(&h, "spiele"));
        }

        /// The workspace with a voice channel that is not named like the
        /// server's tile on the rail.
        fn with_lounge(method: &str, path: &str) -> Option<Reply> {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                for channel in reply.body["channels"].as_array_mut()? {
                    if channel["id"] == LOUNGE {
                        channel["name"] = json!("Lounge");
                    }
                }
            }
            Some(reply)
        }

        /// Folded, it keeps the open channel, the unread ones and voice
        /// channels with people.
        #[test]
        fn a_folded_category_keeps_what_someone_looks_for() {
            let _config = TempConfig::new("sidebar-fold-keeps");
            let api = api(json!([]), true, with_lounge);
            let mut h = open(&api, SPIELE);
            wait_for_label(&mut h, UNREAD_MUSIK);
            fold(&mut h, "Plaudern");
            assert!(listed(&h, "spiele") && listed(&h, UNREAD_MUSIK));
            fold(&mut h, "Textkanäle");
            assert!(!listed(&h, "allgemein"));
            fold(&mut h, "Sprachkanäle");
            assert!(!listed(&h, "Lounge"));
            api.gateway.push(json!({
                "op": "sig", "t": "r", "s": HOME,
                "snap": [{"u": LENA, "c": LOUNGE}]
            }));
            wait_for(&mut h, "the occupied room", |h| {
                h.query_by_role_and_label(Role::Link, "Lounge").is_some()
            });
        }

        /// Every member has the menu: marking read, muting and the level;
        /// what manages channels is not in it.
        #[test]
        fn a_member_marks_a_category_read_from_its_menu() {
            let _config = TempConfig::new("sidebar-category-menu");
            let api = api(json!([]), true, member_workspace);
            let mut h = open(&api, ALLGEMEIN);
            wait_for_label(&mut h, UNREAD_MUSIK);
            h.get_by_role_and_label(Role::Button, "Plaudern")
                .click_secondary();
            wait_for_label(&mut h, "Als gelesen markieren");
            for entry in [
                "Stummschalten",
                "Benachrichtigen bei",
                "Benachrichtigungseinstellungen…",
            ] {
                assert!(h.query_by_label_contains(entry).is_some(), "{entry}");
            }
            assert!(h.query_by_label("Kategorie löschen").is_none());
            click(&mut h, "Als gelesen markieren");
            wait_for_label(&mut h, "Plaudern als gelesen markiert");
            assert!(listed(&h, "musik"));
            // The right click folded nothing.
            assert_eq!(expanded(&h, "Plaudern"), Some(true));
        }

        /// A muted category's row describes its bell.
        #[test]
        fn a_muted_category_shows_the_bell() {
            let _config = TempConfig::new("sidebar-category-bell");
            let muted = json!([{
                "scope": "category", "id": PLAUDERN, "level": null, "muted": true,
                "muted_until": null, "voice": false, "live": null, "suppress_everyone": false
            }]);
            let api = api(muted, false, member_workspace);
            let mut h = open(&api, ALLGEMEIN);
            wait_for(&mut h, "the bell", |h| {
                let row = h.get_by_role_and_label(Role::Button, "Plaudern");
                row.accesskit_node().description().as_deref() == Some("Stumm, bis du es aufhebst")
            });
        }
    }

    /// A channel limited to roles shows a lock in its row and in the
    /// header, named "Nur für bestimmte Rollen"; others none.
    #[test]
    fn a_limited_channel_shows_a_lock() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, SPIELE, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;

        let _config = TempConfig::new("sidebar-lock");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let locks = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all_by_label("Nur für bestimmte Rollen").count()
        };
        // allgemein open: only spiele's row.
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "musik");
        harness.run_steps(4);
        assert_eq!(locks(&harness), 1);
        // spiele open: its row and its header.
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        wait_for_label(&mut harness, "musik");
        harness.run_steps(4);
        assert_eq!(locks(&harness), 2);
    }

    /// GEL-158: the row of a voice channel with a user limit counts the
    /// people in it; once it is full, "Voll" is read out with the count.
    #[test]
    fn a_limited_voice_channel_shows_how_full_it_is() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, LENA, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;

        const LOUNGE: &str = "00000000-0000-4000-8000-0000000000c2";
        const MAX: &str = "00000000-0000-4000-8000-0000000000a9";
        let _config = TempConfig::new("sidebar-user-limit");
        let api = FakeApi::with_gateway(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", format!("/servers/{HOME}").as_str()) {
                for ch in reply.body["channels"].as_array_mut().expect("channels") {
                    if ch["id"] == LOUNGE {
                        ch["user_limit"] = json!(2);
                        ch["audio_quality"] = json!("standard");
                    }
                }
            }
            Some(reply)
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut h, "0 von 2 Plätzen belegt");
        let seats = |snap: serde_json::Value| {
            api.gateway
                .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": snap}));
        };
        seats(json!([{"u": MAX, "c": LOUNGE}]));
        wait_for_label(&mut h, "1 von 2 Plätzen belegt");
        seats(json!([{"u": MAX, "c": LOUNGE}, {"u": LENA, "c": LOUNGE}]));
        wait_for_label(&mut h, "Voll, 2 von 2 Plätzen belegt");
        assert!(
            h.get_by_label("Voll, 2 von 2 Plätzen belegt")
                .rect()
                .width()
                > 0.0
        );
    }

    /// Design review F25 (GEL-512): spiele, limited to roles, with an
    /// unread mention and a draft, draws the "@" and the pencil after its
    /// name; its lock is not drawn but still read out.
    #[test]
    fn a_row_draws_two_marks_and_reads_out_the_third() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, SPIELE, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;

        let _config = TempConfig::new("sidebar-two-marks");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(serde_json::json!([{
                "channel_id": SPIELE, "server_id": HOME, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 1, "mention_count": 1
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut h, "spiele, 1 ungelesene Benachrichtigung");
        let spiele: Uuid = SPIELE.parse().expect("an id");
        crate::screens::chat::restore_drafts(
            &h.ctx.clone(),
            std::iter::once((
                spiele,
                crate::screens::chat::Unsent {
                    text: "Hallo".into(),
                    reply: None,
                },
            ))
            .collect(),
        );
        h.run_steps(4);
        // The pencil is drawn: its "Entwurf" has a size.
        let draft = h.get_by_label("Entwurf").rect();
        assert!(draft.width() > 0.0, "{draft:?}");
        // The lock is read out, at no size.
        let lock = h.get_by_label("Nur für bestimmte Rollen").rect();
        assert_eq!(lock.width(), 0.0, "{lock:?}");
    }

    /// GEL-130: over a white banner the name is white on a background that
    /// it reads on at 4.5:1, in each theme.
    #[test]
    fn the_name_is_readable_on_a_white_banner_in_every_theme() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_until_idle, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use crate::theme::contrast;
        use egui_kittest::kittest::Queryable;

        let _config = TempConfig::new("sidebar-banner");
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(96, 32, image::Rgba([255; 4]))
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("png");
        let png = png.into_inner();
        for theme in crate::screens::settings::themes::presets() {
            let (id, png) = (theme.id.clone(), png.clone());
            let api = FakeApi::start(true, move |method, path, _| {
                if path == "/server-banners/white" {
                    return Some(Reply::file(png.clone()));
                }
                if (method, path) == ("GET", "/me/themes/v2") {
                    return Some(Reply::json(serde_json::json!({
                        "version": 2, "revision": 0, "active": id,
                        "system": {"light": "light", "dark": "dark"},
                        "useServerAccents": true, "customThemes": []
                    })));
                }
                let mut reply = workspace(method, path)?;
                if path == format!("/servers/{HOME}") {
                    reply.body["banner_url"] = "/api/server-banners/white".into();
                }
                Some(reply)
            });
            let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
            wait_until_idle(&mut h);
            let page = crate::theme::Theme::of(&h.ctx);
            let now = page.sidebars.as_deref().unwrap_or(&page);
            assert_eq!(now.c.panel, theme.colors.panel, "{}", theme.id);
            let role = egui::accesskit::Role::DisclosureTriangle;
            let name = h.get_by_role_and_label(role, "Wohnzimmer").rect();
            let image = h.render().expect("render");
            let at = |x: u32, y: u32| {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                Color32::from_rgb(r, g, b)
            };
            let background = at(name.left() as u32 + 2, name.center().y as u32);
            let letters = (name.left() as u32..name.center().x as u32)
                .flat_map(|x| (name.top() as u32..name.bottom() as u32).map(move |y| (x, y)))
                .map(|(x, y)| at(x, y))
                .max_by(|a, b| {
                    contrast(*a, Color32::BLACK).total_cmp(&contrast(*b, Color32::BLACK))
                })
                .expect("the name");
            let reads = contrast(letters, background);
            assert!(
                reads >= 4.5,
                "{}: {letters:?} on {background:?}: {reads}",
                theme.id
            );
        }
    }

    /// GEL-213: the mention badge stays in sight while the pointer shows
    /// the row's actions: it moves to their left instead of under them.
    #[test]
    fn the_mention_badge_stays_beside_the_hover_actions() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, launcher, wait_for_label, workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;

        const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
        let _config = TempConfig::new("sidebar-badge-hover");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => Some(Reply::json(serde_json::json!([{
                "channel_id": MUSIK, "server_id": HOME, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                "suppress_everyone": false, "content_hidden": false,
                "unread_count": 3, "mention_count": 3
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        let musik = "musik, 3 ungelesene Benachrichtigungen";
        wait_for_label(&mut h, musik);
        let row = h.get_by_label(musik).rect();
        h.hover_at(row.center());
        h.run_steps(3);
        // The owner's actions: edit, then the menu; their box starts 6 before.
        let actions = h.get_by_label("#musik bearbeiten").rect().left() - 6.0;
        let image = h.render().expect("render");
        let accent = crate::theme::Theme::dark().c.accent.to_array();
        let badge = (row.left() as u32 + 40..actions as u32).any(|x| {
            (row.top() as u32..row.bottom() as u32)
                .any(|y| image.get_pixel(x, y).0[..3] == accent[..3])
        });
        assert!(badge, "the badge left of the actions at {actions}");
    }

    /// GEL-213: thirty more text channels than fit, a mention in the 28th
    /// and a dot in the 25th. The bar at the list's bottom edge says
    /// "Neue Erwähnungen"; a click scrolls the mention's row into view and
    /// opens nothing.
    #[test]
    fn the_bar_at_the_edge_scrolls_to_the_mention_below() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, click, launcher, wait_for_label, wait_until_idle,
            workspace,
        };
        use crate::platform::paths::testing::TempConfig;
        use egui_kittest::kittest::Queryable;

        fn id(n: u8) -> String {
            format!("00000000-0000-4000-8000-0000000003{n:02}")
        }
        let _config = TempConfig::new("sidebar-edge-bar");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => {
                let unread = |n: u8, mentions: u8| {
                    serde_json::json!({
                        "channel_id": id(n), "server_id": HOME, "read_message_id": null,
                        "read_at": null, "read_order": null,
                        "membership_at": "2026-01-01T00:00:00Z", "latest_order": 5,
                        "suppress_everyone": false, "content_hidden": false,
                        "unread_count": 1, "mention_count": mentions
                    })
                };
                Some(Reply::json(serde_json::json!([
                    unread(25, 0),
                    unread(28, 1)
                ])))
            }
            ("GET", p) if p == format!("/servers/{HOME}") => {
                let mut reply = workspace(method, path)?;
                let channels = reply.body["channels"].as_array_mut()?;
                for n in 1..=30 {
                    channels.push(serde_json::json!({
                        "id": id(n), "server_id": HOME,
                        "category_id": "00000000-0000-4000-8000-0000000000b1",
                        "name": format!("kanal {n:02}"), "kind": "text",
                        "created_at": "2026-01-01T00:00:00Z", "limited": false,
                        "role_ids": []
                    }));
                }
                Some(reply)
            }
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut h, "Neue Erwähnungen");
        assert!(h.query_by_label("Neue Nachrichten").is_none());
        let shown = |h: &egui_kittest::Harness<'_, crate::Launcher>, name: &str| {
            h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with(name)))
                .next()
                .is_some()
        };
        assert!(!shown(&h, "kanal 28"));
        click(&mut h, "Neue Erwähnungen");
        wait_until_idle(&mut h);
        assert!(shown(&h, "kanal 28"));
        assert!(h.query_by_label("Neue Erwähnungen").is_none());
        let path = h.state_mut().app().expect("app").nav().route().path();
        assert_eq!(path, format!("/s/{HOME}/c/{ALLGEMEIN}"));
    }

    /// GEL-167: the ways into a voice channel from its row. The stand-in
    /// workspace's voice channel is "Wohnzimmer", like its server.
    mod join {
        use egui::accesskit::Role;
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use gelabber_call::{CallState, CallStatus};
        use uuid::Uuid;

        use super::super::row_link_id;
        use crate::Launcher;
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, focused_label, launcher, press_at,
            wait_for, wait_for_label, wait_for_path, wait_until_idle, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const VOICE: &str = "00000000-0000-4000-8000-0000000000c2";
        const JOIN: &str = "Wohnzimmer beitreten";
        const MORE: &str = "Aktionen für Wohnzimmer";

        fn id(text: &str) -> Uuid {
            text.parse().expect("an id")
        }

        fn page(channel: &str) -> String {
            format!("/s/{HOME}/c/{channel}")
        }

        /// The app on #allgemein, settled. Its call counts the joins and
        /// starts none: signed in, a join would start the media engine,
        /// which needs an audio device (`Call::count_joins_only`).
        fn open(api: &FakeApi) -> Harness<'static, Launcher> {
            let mut h = launcher(api, &page(ALLGEMEIN));
            wait_for_label(&mut h, "musik");
            wait_until_idle(&mut h);
            call(&mut h).count_joins_only();
            h
        }

        fn call(h: &mut Harness<'_, Launcher>) -> gelabber_call::Call {
            h.state_mut().app().expect("the app").call().clone()
        }

        fn path(h: &mut Harness<'_, Launcher>) -> String {
            h.state_mut().app().expect("the app").nav().route().path()
        }

        /// Where the voice channel's row lies.
        fn row(h: &Harness<'_, Launcher>) -> egui::Rect {
            h.ctx
                .read_response(row_link_id(id(VOICE)))
                .expect("the voice channel's row")
                .rect
        }

        /// The pointer on the voice channel's row.
        fn hover_row(h: &mut Harness<'_, Launcher>) {
            let at = row(h).center();
            h.hover_at(at);
            h.run_steps(3);
        }

        /// [`workspace`] as a member with `permissions` sees it.
        fn as_member(
            permissions: &'static [&'static str],
        ) -> impl Fn(&str, &str, &str) -> Option<Reply> + Send + Sync + 'static {
            move |method, path, _| {
                let mut reply = workspace(method, path)?;
                let member = |server: &mut serde_json::Value| {
                    server["role"] = "member".into();
                    server["permissions"] = permissions.into();
                };
                if path.starts_with("/servers") {
                    match &mut reply.body {
                        serde_json::Value::Array(servers) => servers.iter_mut().for_each(member),
                        server => member(server),
                    }
                }
                Some(reply)
            }
        }

        #[test]
        fn a_single_click_only_opens_the_page() {
            let _config = TempConfig::new("sidebar-join-single");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            let at = row(&h).center();
            press_at(&mut h, at);
            wait_for_path(&mut h, &page(VOICE));
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        #[test]
        fn a_double_click_joins_and_opens_the_page_once() {
            let _config = TempConfig::new("sidebar-join-double");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            wait_for_path(&mut h, &page(VOICE));
            let call = call(&mut h);
            assert_eq!(call.join_attempts(), 1);
            assert_eq!(call.last_join(), Some((id(HOME), id(VOICE), false)));
            // One step back is where the double click started: its second
            // click opened nothing again.
            assert!(h.state_mut().app().expect("the app").back());
            assert_eq!(path(&mut h), page(ALLGEMEIN));
        }

        #[test]
        fn the_row_shows_its_join_button_under_the_pointer() {
            let _config = TempConfig::new("sidebar-join-hover");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            assert!(h.query_by_label(JOIN).is_none(), "out of sight at rest");
            hover_row(&mut h);
            // The first of the row's actions, before edit and "…".
            let left = |label: &str| h.get_by_label(label).rect().left();
            assert!(left(JOIN) < left("Wohnzimmer bearbeiten"));
            assert!(left("Wohnzimmer bearbeiten") < left(MORE));
            h.get_by_role_and_label(Role::Button, JOIN);

            click(&mut h, JOIN);
            wait_for_path(&mut h, &page(VOICE));
            let call = call(&mut h);
            assert_eq!(call.join_attempts(), 1);
            assert_eq!(call.last_join(), Some((id(HOME), id(VOICE), false)));
        }

        #[test]
        fn the_keyboard_reaches_the_join_button_in_the_row() {
            let _config = TempConfig::new("sidebar-join-keys");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            assert!(h.query_by_label(JOIN).is_none(), "out of sight at rest");
            // Focus in the row (↑ and ↓ bring it there) shows its actions.
            h.ctx
                .memory_mut(|m| m.request_focus(row_link_id(id(VOICE))));
            h.run_steps(3);
            assert_eq!(focused_label(&h).as_deref(), Some("Wohnzimmer"));
            h.get_by_label(JOIN);
            h.key_press(egui::Key::ArrowRight);
            h.run_steps(3);
            assert_eq!(focused_label(&h).as_deref(), Some(JOIN));
            h.key_press(egui::Key::Enter);
            wait_for_path(&mut h, &page(VOICE));
            assert_eq!(call(&mut h).join_attempts(), 1);
            // The row's link has the focus, not a button that can go.
            h.run_steps(3);
            assert_eq!(focused_label(&h).as_deref(), Some("Wohnzimmer"));
        }

        #[test]
        fn the_menu_of_a_voice_channel_starts_with_the_join() {
            let _config = TempConfig::new("sidebar-join-menu");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            hover_row(&mut h);
            click(&mut h, MORE);
            // The menu's row; the channel's start has a button so named.
            wait_for(&mut h, "the menu", |h| {
                h.query_by_role_and_label(Role::MenuItem, "Kanal bearbeiten")
                    .is_some()
            });
            let top = |label: &str| h.get_by_role_and_label(Role::MenuItem, label).rect().top();
            assert!(top("Beitreten") < top("Kanal öffnen"));
            assert!(top("Kanal öffnen") < top("Kanal bearbeiten"));
            assert!(top("Kanal bearbeiten") < top("Kanal löschen"));

            click_role(&mut h, Role::MenuItem, "Beitreten");
            wait_for_path(&mut h, &page(VOICE));
            assert_eq!(call(&mut h).join_attempts(), 1);
            wait_until_idle(&mut h);
            assert!(
                h.query_by_role_and_label(Role::MenuItem, "Kanal bearbeiten")
                    .is_none(),
                "closed"
            );
        }

        #[test]
        fn without_the_permission_nothing_offers_to_join() {
            use crate::app::{AppCtx, Nav, Session};
            use crate::screens::voice::session;

            let _config = TempConfig::new("sidebar-join-denied");
            let api = FakeApi::start(true, as_member(&["send_messages"]));
            let mut h = open(&api);
            hover_row(&mut h);
            assert!(h.query_by_label(JOIN).is_none());
            // The menu is there to open the channel and for the
            // notifications of its chat (GEL-211), without the join.
            click(&mut h, MORE);
            wait_for_label(&mut h, "Chat-Benachrichtigungen");
            h.get_by_role_and_label(Role::MenuItem, "Kanal öffnen");
            assert!(h.query_by_label("Beitreten").is_none());
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            wait_for_path(&mut h, &page(VOICE));
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);

            // Nor does the join itself go through, whoever asks.
            let client = h.state_mut().app().expect("the app").client().clone();
            let call = gelabber_call::Call::new(client.clone());
            let images = crate::images::Images::new(client.clone());
            let mut nav = Nav::new("/");
            let mut signed_in = Session::new();
            let mut toasts = crate::toasts::Toasts::default();
            let mut app = AppCtx {
                client: &client,
                call: &call,
                images: &images,
                nav: &mut nav,
                session: &mut signed_in,
                account_mail: None,
                toasts: &mut toasts,
                public_pages: None,
            };
            assert!(!session::can_join(&app, id(HOME)));
            let ctx = h.ctx.clone();
            assert!(!session::join(&ctx, &mut app, id(HOME), id(VOICE)));
            session::join_and_open(&ctx, &mut app, id(HOME), id(VOICE));
            assert_eq!(call.join_attempts(), 0);
            assert_eq!(app.nav.location().path, "/");
        }

        /// GEL-155: every member has the menu, from the keyboard too, and
        /// "Kanal öffnen" there opens the page without joining.
        #[test]
        fn the_menu_key_opens_the_menu_that_opens_the_channel() {
            let _config = TempConfig::new("sidebar-open-menu");
            let api = FakeApi::start(true, as_member(&[]));
            let mut h = open(&api);
            h.ctx
                .memory_mut(|m| m.request_focus(row_link_id(id(VOICE))));
            h.run_steps(3);
            h.key_press(egui::Key::Menu);
            h.run_steps(3);
            assert_eq!(focused_label(&h).as_deref(), Some("Kanal öffnen"));
            let top = |label: &str| h.get_by_role_and_label(Role::MenuItem, label).rect().top();
            assert!(top("Kanal öffnen") < top("Als gelesen markieren"));
            assert!(top("Als gelesen markieren") < top("Link kopieren"));
            h.key_press(egui::Key::Enter);
            wait_for_path(&mut h, &page(VOICE));
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        /// GEL-113: during her timeout Lena, who may join, is told until
        /// when instead of joining.
        #[test]
        fn a_timeout_refuses_the_join() {
            let _config = TempConfig::new("sidebar-join-timeout");
            let end = chrono::Utc::now() + chrono::Duration::hours(1);
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = as_member(&["join_voice"])(method, path, body)?;
                if path.starts_with("/servers") {
                    match &mut reply.body {
                        serde_json::Value::Array(servers) => {
                            for server in servers {
                                server["timeout_until"] = serde_json::json!(end);
                            }
                        }
                        server => server["timeout_until"] = serde_json::json!(end),
                    }
                }
                Some(reply)
            });
            let mut h = open(&api);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            let sentence = format!(
                "Du hast eine Auszeit bis {}.",
                crate::screens::chat::time::format_when(end, chrono::Utc::now())
            );
            wait_for_label(&mut h, &sentence);
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        /// GEL-157: during her waiting period as a new member Lena, who may
        /// join, is told when she can instead of joining.
        #[test]
        fn a_waiting_period_refuses_the_join() {
            let _config = TempConfig::new("sidebar-join-waiting");
            let end = chrono::Utc::now() + chrono::Duration::minutes(10);
            let api = FakeApi::start(true, move |method, path, body| {
                let mut reply = as_member(&["join_voice"])(method, path, body)?;
                if path.starts_with("/servers") {
                    match &mut reply.body {
                        serde_json::Value::Array(servers) => {
                            for server in servers {
                                server["waiting_until"] = serde_json::json!(end);
                            }
                        }
                        server => server["waiting_until"] = serde_json::json!(end),
                    }
                }
                Some(reply)
            });
            let mut h = open(&api);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            wait_for_label(&mut h, "Du kannst in 10 Minuten schreiben.");
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        /// GEL-160: likewise until she accepts the rules.
        #[test]
        fn rules_not_accepted_refuse_the_join() {
            let _config = TempConfig::new("sidebar-join-rules");
            let api = FakeApi::start(true, |method, path, body| {
                let mut reply = as_member(&["join_voice"])(method, path, body)?;
                if path.starts_with("/servers") {
                    match &mut reply.body {
                        serde_json::Value::Array(servers) => {
                            for server in servers {
                                server["needs_rules"] = serde_json::json!(true);
                            }
                        }
                        server => {
                            server["needs_rules"] = serde_json::json!(true);
                            server["rules"] = serde_json::json!({
                                "text": "Seid nett.", "required": true, "version": 1
                            });
                        }
                    }
                }
                Some(reply)
            });
            let mut h = open(&api);
            let accept = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
                h.query_by_role_and_label(egui::accesskit::Role::Button, "Akzeptieren")
                    .is_some()
            };
            // Closed once, they no longer open by themselves.
            click_role(&mut h, egui::accesskit::Role::Button, "Später");
            wait_for(&mut h, "the rules closed", |h| !accept(h));
            wait_until_idle(&mut h);
            // That click is no part of the double click that follows.
            h.run_steps(60);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            // The rules open, the only thing between the user and the call.
            wait_for(&mut h, "the rules", |h| accept(h));
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        /// GEL-158: a full channel says so instead of joining.
        #[test]
        fn a_full_channel_refuses_the_join() {
            use serde_json::json;
            let _config = TempConfig::new("sidebar-join-full");
            let api = FakeApi::with_gateway(true, |method, path, body| {
                let mut reply = as_member(&["join_voice"])(method, path, body)?;
                if path == format!("/servers/{HOME}") {
                    for ch in reply.body["channels"].as_array_mut().expect("channels") {
                        if ch["id"] == VOICE {
                            ch["user_limit"] = json!(1);
                        }
                    }
                }
                Some(reply)
            });
            let mut h = open(&api);
            api.gateway
                .push(json!({"op": "sig", "t": "r", "s": HOME, "snap": [
                    {"u": "00000000-0000-4000-8000-0000000000a9", "c": VOICE}
                ]}));
            wait_for_label(&mut h, "Voll, 1 von 1 Plätzen belegt");
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            // On the page the first click opened, and as the join's answer.
            crate::app::testkit::wait_until(&mut h, "both to say so", |h| {
                h.query_all_by_label("Dieser Kanal ist voll.").count() == 2
            });
            wait_until_idle(&mut h);
            assert_eq!(call(&mut h).join_attempts(), 0);
        }

        /// A member who may join has the button and the menu, which starts
        /// with the join; the notifications of the channel's chat follow
        /// (GEL-211).
        #[test]
        fn a_member_who_may_join_has_the_button_and_the_menu() {
            let _config = TempConfig::new("sidebar-join-member");
            let api = FakeApi::start(true, as_member(&["join_voice"]));
            let mut h = open(&api);
            hover_row(&mut h);
            h.get_by_label(JOIN);
            assert!(h.query_by_label("Wohnzimmer bearbeiten").is_none());
            click(&mut h, MORE);
            wait_for_label(&mut h, "Beitreten");
            let items: Vec<_> = h.query_all_by_role(Role::MenuItem).collect();
            assert!(items.len() > 1, "the chat's notifications follow");
            let join = h.get_by_role_and_label(Role::MenuItem, "Beitreten").rect();
            assert!(
                items.iter().all(|item| join.top() <= item.rect().top()),
                "the join comes first"
            );
            assert!(
                h.query_by_role_and_label(Role::MenuItem, "Kanal bearbeiten")
                    .is_none()
            );
        }

        #[test]
        fn the_calls_own_channel_offers_no_join() {
            let _config = TempConfig::new("sidebar-join-own");
            let api = FakeApi::start(true, |method, path, _| workspace(method, path));
            let mut h = open(&api);
            call(&mut h).set_state(CallState {
                status: CallStatus::Connected,
                server: Some(id(HOME)),
                channel: Some(id(VOICE)),
                ..CallState::default()
            });
            h.run_steps(3);
            hover_row(&mut h);
            assert!(h.query_by_label(JOIN).is_none());
            // Those who manage channels keep their menu, without the join.
            click(&mut h, MORE);
            // The menu's row; the channel's start has a button so named.
            wait_for(&mut h, "the menu", |h| {
                h.query_by_role_and_label(Role::MenuItem, "Kanal bearbeiten")
                    .is_some()
            });
            assert!(h.query_by_label("Beitreten").is_none());
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            let at = row(&h).center();
            press_at(&mut h, at);
            press_at(&mut h, at);
            wait_for_path(&mut h, &page(VOICE));
            assert_eq!(call(&mut h).join_attempts(), 0);
        }
    }
}
