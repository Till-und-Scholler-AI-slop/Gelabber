//! The DM sidebar for `/d` routes (components/DmSidebar.tsx,
//! index.css `.dm-sidebar`): "Direktnachrichten" with "Neue Nachricht", then
//! one 44px row per conversation in a 48px slot: the name and the time of
//! the last message, under them the message or the peer's status (GEL-279).
//! Pinned conversations lead the list with a pin by the name (GEL-282).
//! A group (GEL-311) has its first two other members' avatars stacked and,
//! without a message to show, its member count under the name.

use std::collections::HashMap;

use egui::{Color32, Id, Rect, Ui, Vec2, pos2};
use gelabber_client::{Conversation, LastMessage, LastMessageKind};
use gelabber_i18n::{dms as dm_texts, friends, polls, shell};
use uuid::Uuid;

use super::common::{self, line, paint_mid};
use super::overlays::notify;
use super::row_menu::{self, Owner};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::route::Route;
use crate::screens::chat::mentions::{self, Channels};
use crate::screens::chat::{markdown, time};
use crate::text::{self, Block};
use crate::theme::{Theme, mix};
use crate::widgets::{
    AvatarFrame, Button, IconButton, TYPING_DOTS, count_badge, framed, hairline_h, typing_dots,
};

const SLOT: f32 = 48.0;
/// The centres of a row's two lines from its centre: the name's line and
/// the one under it. A row without a second line has its name in the
/// middle; every row is 44px high either way.
const FIRST_LINE: f32 = -9.0;
const SECOND_LINE: f32 = 10.0;

/// What a row shows under the name (GEL-279).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SecondLine {
    /// The last message as one line of plain text; `own` when the user
    /// wrote it ("Du: " before it).
    Message {
        own: bool,
        text: String,
    },
    /// The peer's status text.
    Status(String),
    /// A group's member count (GEL-311).
    Members(usize),
    None,
}

impl SecondLine {
    /// The line as the row shows it.
    fn shown(&self) -> Option<String> {
        match self {
            Self::Message { own: true, text } => Some(dm_texts::preview_own(text)),
            Self::Message { own: false, text } | Self::Status(text) => Some(text.clone()),
            Self::Members(count) => Some(dm_texts::group_member_count(*count)),
            Self::None => None,
        }
    }
}

/// Who reads the list: the mentions of them read as their name.
pub(crate) struct Reader<'a> {
    pub id: Uuid,
    pub name: &'a str,
    pub channels: &'a Channels,
}

/// The people of a conversation whose mentions read as their names.
fn people_of(conversation: &Conversation) -> Vec<(Uuid, &str)> {
    match conversation {
        Conversation::Dm(dm) => vec![(dm.peer.id, dm.peer.shown_name())],
        Conversation::Group(group) => group
            .members
            .iter()
            .map(|m| (m.id, m.shown_name()))
            .collect(),
    }
}

/// The second line of a conversation's row: its last message while
/// `preview` is on, else (or without one) a DM peer's status text or a
/// group's member count, else nothing.
pub(crate) fn second_line(
    conversation: &Conversation,
    reader: &Reader,
    preview: bool,
) -> SecondLine {
    let message = conversation.last_message().filter(|_| preview);
    if let Some(last) = message
        && let Some(text) = message_text(&people_of(conversation), last, reader)
    {
        let own = last.author_id == reader.id && last.kind != LastMessageKind::System;
        return SecondLine::Message { own, text };
    }
    let dm = match conversation {
        Conversation::Dm(dm) => dm,
        Conversation::Group(group) => return SecondLine::Members(group.members.len()),
    };
    match gelabber_client::status_line(
        dm.peer.status_emoji.as_deref(),
        dm.peer.status_text.as_deref(),
    ) {
        Some(status) => SecondLine::Status(status),
        None => SecondLine::None,
    }
}

/// The excerpt as plain text with mentions of `people` as `@Name`, as a
/// reply's header reads it; where it has no text, what the message is.
pub(crate) fn message_text(
    people: &[(Uuid, &str)],
    last: &LastMessage,
    reader: &Reader,
) -> Option<String> {
    let excerpt = last.excerpt.as_str();
    let text = match last.kind {
        LastMessageKind::System => excerpt.to_owned(),
        LastMessageKind::Poll if !excerpt.is_empty() => polls::summary(excerpt),
        _ if !excerpt.is_empty() => {
            let mut names: HashMap<String, String> = people
                .iter()
                .map(|(id, name)| (id.to_string(), (*name).to_owned()))
                .collect();
            names.insert(reader.id.to_string(), reader.name.to_owned());
            mentions::readable(&markdown::plain_text(excerpt), &names, reader.channels)
        }
        LastMessageKind::Image => dm_texts::preview_image().to_owned(),
        LastMessageKind::File => dm_texts::preview_file().to_owned(),
        LastMessageKind::Gif => dm_texts::preview_gif().to_owned(),
        LastMessageKind::Voice => dm_texts::preview_voice().to_owned(),
        LastMessageKind::Poll => dm_texts::preview_poll().to_owned(),
        LastMessageKind::Forward => dm_texts::preview_forward().to_owned(),
        LastMessageKind::Text => String::new(),
    };
    Some(text).filter(|t| !t.trim().is_empty())
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, active: Option<Uuid>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    let (loaded, failed) = app.client.with_state(|s| {
        (
            s.dms_loaded,
            matches!(s.op("bootstrap"), Some(gelabber_client::OpState::Failed(_))),
        )
    });
    if !loaded {
        super::channel_sidebar::placeholder(
            ui,
            app,
            rect,
            failed.then_some(shell::dms_load_failed()),
            &mut || app.client.bootstrap(),
        );
        return;
    }

    let style = text::TITLE_SM.size(15.0);
    let title = Block::single(ui, dm_texts::sidebar_title(), style, c.text);
    paint_mid(&painter, &title, rect.left() + 16.0, rect.top() + 25.5);
    // A link to the overview (`/d`), with Freunde, while the rail's tile
    // opens the last conversation (GEL-265).
    let title_rect = Rect::from_min_size(
        pos2(rect.left() + 16.0, rect.top() + 25.5 - title.height() / 2.0),
        title.size(),
    );
    let overview = crate::widgets::Link::interact(
        ui,
        title_rect,
        egui::Id::unique("dm-sidebar-heading"),
        dm_texts::sidebar_title(),
    );
    if overview.hovered() {
        crate::widgets::link::underline(
            &painter,
            style,
            title_rect.top(),
            title_rect.left(),
            title_rect.right(),
            c.text,
        );
    }
    if overview.clicked() {
        app.nav.navigate("/d");
    }
    let plus = Rect::from_min_size(
        pos2(rect.right() - 1.0 - 8.0 - 32.0, rect.top() + 25.5 - 16.0),
        Vec2::splat(32.0),
    );
    if ui
        .put(
            plus,
            IconButton::new(Icon::Plus, dm_texts::new_message())
                .size(32.0)
                .icon_size(18.0),
        )
        .clicked()
    {
        super::dialogs::open_new_message(ui.ctx());
    }
    hairline_h(
        &painter,
        &theme,
        rect.left()..=rect.right() - 1.0,
        rect.top() + 51.0,
    );

    let nav_bottom = friend_nav(ui, app, rect);
    // The official messages, pinned above the conversations (GEL-191).
    let nav_bottom = super::operator_messages::entry(ui, app, rect, nav_bottom);
    let dms = app.client.with_state(|s| s.dms.clone());
    let list = Rect::from_min_max(
        pos2(rect.left(), nav_bottom),
        pos2(rect.right() - 1.0, rect.bottom()),
    );
    if dms.is_empty() {
        let block = Block::wrapped(
            ui,
            dm_texts::sidebar_empty(),
            text::BODY.line_height(1.6),
            c.muted,
            list.width() - 44.0,
        );
        block.paint(&painter, pos2(list.left() + 22.0, list.top() + 24.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(
                list.left() + 22.0,
                list.top() + 24.0 + block.height() + 12.0,
            ),
            Vec2::new(list.width() - 44.0, 32.0),
        )));
        if child
            .add(
                Button::new(dm_texts::new_message())
                    .small()
                    .icon(Icon::Plus),
            )
            .clicked()
        {
            super::dialogs::open_new_message(ui.ctx());
        }
        return;
    }
    let now = chrono::Utc::now();
    let preview = crate::screens::settings::prefs::get(ui.ctx()).dm_preview;
    let (me, channels) = app.client.with_state(|s| {
        let me = s.me().map(|u| (u.id, u.name.clone()));
        (me.unwrap_or_default(), mentions::known_channels(s))
    });
    let reader = Reader {
        id: me.0,
        name: &me.1,
        channels: &channels,
    };
    let content_h = 8.0 + SLOT * dms.len() as f32 + 12.0;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical()
        .id_salt("dm-sidebar-scroll")
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(list.width(), content_h), egui::Sense::hover());
            // The list is one Tab stop; ↑ and ↓ move between conversations,
            // → to a row's "…".
            let nav: Vec<common::NavRow> = dms
                .iter()
                .map(|dm| {
                    let item = Id::unique(("dm-row", dm.id()));
                    common::NavRow {
                        key: item,
                        items: vec![item, Id::unique(("dm-more", dm.id()))],
                    }
                })
                .collect();
            let preferred = dms.iter().position(|dm| active == Some(dm.id()));
            let roved = common::rove(ui, Id::unique("dm-list"), &nav, preferred);
            common::list_hint(ui, area, Id::unique("dm-list"), common::list_hint_text());
            let drafts = crate::screens::chat::with_drafts(ui.ctx());
            for (i, conversation) in dms.iter().enumerate() {
                let id = conversation.id();
                let row = Rect::from_min_size(
                    pos2(area.left() + 8.0, area.top() + 8.0 + SLOT * i as f32),
                    Vec2::new(area.width() - 16.0, 44.0),
                );
                let item = Id::unique(("dm-row", id));
                let more_id = Id::unique(("dm-more", id));
                let within = roved.has_focus_within(i);
                // The "…" hides once focus leaves the row: Tab comes back to
                // the link.
                let stop = roved
                    .stop
                    .is_some_and(|(r, at)| r == i && (at == 0 || !within))
                    || ui.memory(|m| m.has_focus(item));
                if !ui.is_rect_visible(row) && !stop {
                    continue;
                }
                if roved.has_focus_within(i)
                    && ui.input(|i| {
                        i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)
                    })
                {
                    ui.scroll_to_rect(row, None);
                }
                let response = common::click_stop(ui, row, item, stop);
                // The viewer's nickname for the person (GEL-313), a group's
                // name or its members' (GEL-311).
                let shown = app.client.with_state(|s| match conversation {
                    Conversation::Dm(dm) => {
                        s.display_name(dm.peer.id, dm.peer.shown_name()).to_owned()
                    }
                    Conversation::Group(group) => s.group_label(group),
                });
                let owner = || Owner::Dm(id, shown.clone());
                if response.secondary_clicked() || row_menu::menu_key(ui, &response) {
                    row_menu::open(ui.ctx(), owner(), row, Some(item));
                }
                let menu_open = row_menu::is_open_for(ui.ctx(), id);
                let is_active = active == Some(id);
                let (badge, muted, bell, presence, typing, me) = app.client.with_state(|s| {
                    let read = s.read.get(&id);
                    let muted = read.is_some_and(|r| r.is_muted(now));
                    let presence = conversation.as_dm().map(|dm| s.presence_of(id, dm.peer.id));
                    (
                        s.channel_badge(id, now),
                        muted,
                        notify::row_bell(muted, read.and_then(|r| r.muted_until), None),
                        presence,
                        s.typing_style_in(id, std::time::Instant::now()),
                        s.me().map(|u| u.id),
                    )
                });
                // Hover wins over active for DM rows (rule order).
                let lit = response.hovered() || ui.rect_contains_pointer(row) || menu_open;
                let fill = if lit {
                    c.hover
                } else if is_active {
                    c.selected
                } else {
                    Color32::TRANSPARENT
                };
                common::fill(ui.painter(), row, theme.radius.md, fill);
                let under = if fill == Color32::TRANSPARENT {
                    c.panel
                } else {
                    fill
                };
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Link,
                        true,
                        common::with_unread(&shown, badge),
                    )
                });
                let unread = badge.count > 0 || badge.dot;
                if unread {
                    common::edge_bar(ui.painter(), &theme, row.left() - 8.0, row.center().y);
                }
                let fade = if muted { 0.5 } else { 1.0 };
                let avatar = Rect::from_min_size(
                    pos2(row.left() + 10.0, row.center().y - 16.0),
                    Vec2::splat(32.0),
                );
                match conversation {
                    Conversation::Dm(dm) => {
                        let frame = AvatarFrame::styled(&dm.peer.frame).map(|f| f.faded(fade));
                        framed(ui, avatar, frame, c.bg, || {
                            common::avatar(
                                ui,
                                app.images,
                                avatar,
                                Some(dm.peer.id),
                                dm.peer.shown_name(),
                                dm.peer.avatar_url.as_deref(),
                                12.0,
                                fade,
                                under,
                            );
                        });
                        // A deleted account (GEL-291) is never online.
                        if !dm.peer.deleted
                            && let Some(presence) = presence
                        {
                            let dot = common::presence(presence);
                            common::presence_dot(ui.painter(), &theme, avatar, dot);
                        }
                    }
                    Conversation::Group(group) => {
                        let faces = group.others(me.unwrap_or_default()).take(2);
                        let faces: Vec<(Uuid, &str, Option<&str>)> = faces
                            .map(|m| (m.id, m.shown_name(), m.avatar_url.as_deref()))
                            .collect();
                        stacked_avatars(ui, app, avatar, &faces, fade, under);
                    }
                }
                let second = second_line(conversation, &reader, preview).shown();
                let first_y = row.center().y + if second.is_some() { FIRST_LINE } else { 0.0 };
                let mut right = row.right() - 10.0;
                // The time of the last message ends the name's line.
                if let Some(last) = conversation.last_message() {
                    let when = time::format_list_time(last.created_at, now);
                    let color = mix(under, c.muted, fade.into());
                    let block = line(ui, &when, text::META, color, row.width() / 2.0);
                    right -= block.width();
                    paint_mid(ui.painter(), &block, right, first_y);
                    right -= 8.0;
                }
                if badge.count > 0 {
                    let r = count_badge(
                        ui.painter(),
                        ui,
                        pos2(right, first_y + 9.0),
                        badge.count.min(u32::MAX as i64) as u32,
                        None,
                    );
                    right = r.left() - 10.0;
                }
                if conversation.pinned_at().is_some() {
                    let pin =
                        Rect::from_min_size(pos2(right - 13.0, first_y - 6.5), Vec2::splat(13.0));
                    crate::icons::paint(ui.painter(), Icon::Pin, pin.min, 13.0, c.muted);
                    let mark = ui.interact(pin, item.with("pinned"), egui::Sense::hover());
                    crate::widgets::announce(&mark, egui::Role::Label, dm_texts::row_pinned());
                    mark.on_hover_text(dm_texts::row_pinned());
                    right = pin.left() - 10.0;
                }
                if let Some(tip) = &bell {
                    right =
                        common::row_bell(ui, ui.painter(), &response, tip, right, first_y) - 10.0;
                }
                if drafts.contains(&id) && !is_active {
                    // `.channel-row-draft` as in the channel list.
                    let pencil =
                        Rect::from_min_size(pos2(right - 13.0, first_y - 6.5), Vec2::splat(13.0));
                    crate::icons::paint(
                        ui.painter(),
                        crate::icons::Icon::Pencil,
                        pencil.min,
                        13.0,
                        c.muted,
                    );
                    let mark = ui.interact(pencil, item.with("draft"), egui::Sense::hover());
                    crate::widgets::announce(&mark, egui::Role::Label, shell::channel_draft());
                    mark.on_hover_text(shell::channel_draft());
                    right = pencil.left() - 10.0;
                }
                if let Some(style) = typing {
                    // `.dm-row-typing`: after the name (GEL-81).
                    let dots = Rect::from_min_size(
                        pos2(right - TYPING_DOTS.x, first_y - TYPING_DOTS.y / 2.0),
                        TYPING_DOTS,
                    );
                    typing_dots(ui, dots.left_center(), style, c.muted);
                    let mark = ui.interact(dots, item.with("typing"), egui::Sense::hover());
                    crate::widgets::announce(&mark, egui::Role::Label, &shell::typing_one(&shown));
                    right = dots.left() - 10.0;
                }
                let color = if lit || is_active || unread {
                    c.text
                } else {
                    c.muted
                };
                let style = if unread {
                    text::BODY.weight(600.0)
                } else {
                    text::BODY
                };
                let left = avatar.right() + 10.0;
                // A DM's person in their own style (GEL-82); a group's
                // label, a deleted account and a muted row stay plain.
                let name_style = match conversation {
                    Conversation::Dm(dm) if !dm.peer.deleted && !muted => {
                        gelabber_client::NameStyle::personal(&dm.peer.style)
                    }
                    _ => Default::default(),
                };
                let name = crate::name::Name::new(ui, &name_style, style).line(
                    ui,
                    &shown,
                    mix(under, color, fade.into()),
                    right - left,
                );
                paint_mid(ui.painter(), &name, left, first_y);
                if let Some(said) = &second {
                    // An unread row's line is as strong as its name.
                    let color = if unread { c.text } else { c.muted };
                    let color = mix(under, color, fade.into());
                    let width = row.right() - 10.0 - left;
                    let block = line(ui, said, text::META, color, width);
                    let y = row.center().y + SECOND_LINE;
                    paint_mid(ui.painter(), &block, left, y);
                    let at =
                        Rect::from_center_size(pos2(left + block.width() / 2.0, y), block.size());
                    let mark = ui.interact(at, item.with("second"), egui::Sense::hover());
                    crate::widgets::announce(&mark, egui::Role::Label, said);
                }
                common::focus_visible(ui, &response, row, theme.radius.md);
                // `.sidebar-row-actions`: "…" over the row's end in its fill,
                // only while in sight (hover, focus in the row, menu open).
                if lit || within {
                    let actions = Rect::from_min_max(
                        pos2(row.right() - 3.0 - 6.0 - 26.0, row.center().y - 13.0),
                        pos2(row.right() - 3.0, row.center().y + 13.0),
                    );
                    ui.painter()
                        .rect_filled(actions, crate::theme::corner(theme.radius.md), fill);
                    let more = Rect::from_min_size(
                        pos2(actions.left() + 6.0, actions.top()),
                        Vec2::splat(26.0),
                    );
                    let more_stop =
                        roved.is_stop(i, 1) && within || ui.memory(|m| m.has_focus(more_id));
                    let label = shell::channel_actions_label(&shown);
                    let pressed = super::channel_sidebar::shell_icon_button_stop(
                        ui,
                        more,
                        Icon::More,
                        14.0,
                        &label,
                        more_id,
                        more_stop,
                    );
                    if pressed.clicked() || row_menu::menu_key(ui, &pressed) {
                        row_menu::open(ui.ctx(), owner(), more, Some(more_id));
                        continue;
                    }
                }
                if response.clicked() {
                    app.nav.navigate(&format!("/d/{id}"));
                }
            }
        });
}

/// A group's picture (GEL-311): two of its members' avatars in the 32px
/// box, the second over the first's lower right with a ring in the row's
/// fill; one alone fills the box.
pub(crate) fn stacked_avatars(
    ui: &Ui,
    app: &AppCtx,
    rect: Rect,
    faces: &[(Uuid, &str, Option<&str>)],
    fade: f32,
    under: Color32,
) {
    match faces {
        [] => {}
        [(id, name, url)] => {
            common::avatar(
                ui,
                app.images,
                rect,
                Some(*id),
                name,
                *url,
                12.0,
                fade,
                under,
            );
        }
        [
            (first_id, first, first_url),
            (second_id, second, second_url),
            ..,
        ] => {
            let size = rect.width() * 0.68;
            let back = Rect::from_min_size(rect.min, Vec2::splat(size));
            common::avatar(
                ui,
                app.images,
                back,
                Some(*first_id),
                first,
                *first_url,
                9.0,
                fade,
                under,
            );
            let front = Rect::from_min_size(rect.max - Vec2::splat(size), Vec2::splat(size));
            ui.painter()
                .circle_filled(front.center(), size / 2.0 + 2.0, under);
            common::avatar(
                ui,
                app.images,
                front,
                Some(*second_id),
                second,
                *second_url,
                9.0,
                fade,
                under,
            );
        }
    }
}

// friends.css `.dm-nav`: `padding: 8px 8px 4px`, `gap: 2px` and a 1px
// border under it; index.css `.dm-row`: 44px high, `padding: 0 10px`.
const NAV_PAD_TOP: f32 = 8.0;
const NAV_PAD_BOTTOM: f32 = 4.0;
const NAV_GAP: f32 = 2.0;
const NAV_ROW: f32 = 44.0;
const NAV_INSET: f32 = 10.0;

/// "Freunde" and "Anfragen" above the conversations (#563), with counts of
/// what waits for an answer. Returns where the list starts.
fn friend_nav(ui: &mut Ui, app: &mut AppCtx, rect: Rect) -> f32 {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (friend_count, request_count) = app.client.with_state(|s| {
        (
            s.friends.as_ref().map_or(0, |f| f.incoming.len()),
            s.dm_requests.as_ref().map_or(0, Vec::len),
        )
    });
    let route = app.nav.route().clone();
    let rows = [
        (
            friends::nav_friends(),
            "/d/friends",
            friend_count,
            route == Route::Friends,
        ),
        (
            friends::nav_requests(),
            "/d/requests",
            request_count,
            route == Route::DmRequests,
        ),
    ];
    let top = rect.top() + 52.0 + NAV_PAD_TOP;
    for (i, (label, href, count, active)) in rows.into_iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(rect.left() + 8.0, top + (NAV_ROW + NAV_GAP) * i as f32),
            Vec2::new(rect.width() - 1.0 - 16.0, NAV_ROW),
        );
        let id = Id::unique(("dm-nav", href));
        let response = ui.interact(row, id, egui::Sense::click());
        let lit = response.hovered();
        let fill = if lit {
            c.hover
        } else if active {
            c.selected
        } else {
            Color32::TRANSPARENT
        };
        common::fill(ui.painter(), row, theme.radius.md, fill);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, label));
        let mut right = row.right() - NAV_INSET;
        if count > 0 {
            let r = count_badge(
                ui.painter(),
                ui,
                pos2(right, row.center().y + 9.0),
                count.min(u32::MAX as usize) as u32,
                None,
            );
            right = r.left() - 10.0;
        }
        // A count leaves the label muted, as on the web (no `.is-unread`).
        let color = if lit || active { c.text } else { c.muted };
        let left = row.left() + NAV_INSET;
        let name = line(ui, label, text::BODY, color, right - left);
        paint_mid(ui.painter(), &name, left, row.center().y);
        common::focus_visible(ui, &response, row, theme.radius.md);
        if response.clicked() {
            app.nav.navigate(href);
        }
    }
    let bottom = top + NAV_ROW * 2.0 + NAV_GAP + NAV_PAD_BOTTOM;
    hairline_h(
        ui.painter(),
        &theme,
        rect.left()..=rect.right() - 1.0,
        bottom,
    );
    bottom + 1.0
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{FakeApi, Reply, launcher, wait_for, wait_for_label, workspace};
    use crate::platform::paths::testing::TempConfig;
    use egui_kittest::kittest::Queryable;
    use serde_json::json;

    use super::{Reader, SecondLine, second_line};
    use crate::screens::chat::mentions::Channels;

    const ME: &str = "00000000-0000-4000-8000-000000000037";
    const JONAS: &str = "00000000-0000-4000-8000-00000000007c";

    /// Jonas's DM with `last` as its last message (or none) and `status` as
    /// his status text.
    fn jonas_dm(
        last: Option<(&str, &str, &str)>,
        status: Option<&str>,
    ) -> gelabber_client::DirectMessage {
        let mut dm = json!({
            "id": "00000000-0000-4000-8000-0000000000d1", "kind": "dm",
            "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null},
        });
        if let Some(status) = status {
            dm["peer"]["status_text"] = json!(status);
        }
        if let Some((author, kind, excerpt)) = last {
            dm["last_message"] = json!({
                "id": "00000000-0000-4000-8000-0000000000e1", "author_id": author,
                "excerpt": excerpt, "kind": kind, "created_at": "2026-01-02T10:00:00Z"
            });
        }
        serde_json::from_value(dm).unwrap()
    }

    fn line_of(dm: &gelabber_client::DirectMessage, preview: bool) -> SecondLine {
        let channels = Channels::new();
        let reader = Reader {
            id: uuid::Uuid::parse_str(ME).unwrap(),
            name: "Lena",
            channels: &channels,
        };
        second_line(&dm.clone().into(), &reader, preview)
    }

    fn message(own: bool, text: &str) -> SecondLine {
        SecondLine::Message {
            own,
            text: text.into(),
        }
    }

    /// GEL-279: the last message as plain text with mentions as names, the
    /// user's own marked; without text, what it is.
    #[test]
    fn the_second_line_is_the_last_message() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let said = format!(
            "Bis **morgen**, <@{ME}> und <@{JONAS}> und <@{}>",
            uuid::Uuid::nil()
        );
        let dm = jonas_dm(Some((ME, "text", &said)), Some("im Urlaub"));
        assert_eq!(
            line_of(&dm, true),
            message(true, "Bis morgen, @Lena und @Jonas und @Unbekannt")
        );
        assert_eq!(
            line_of(&dm, true).shown().as_deref(),
            Some("Du: Bis morgen, @Lena und @Jonas und @Unbekannt")
        );
        for (kind, word) in [
            ("image", "Bild"),
            ("file", "Datei"),
            ("gif", "GIF"),
            ("voice", "Sprachnachricht"),
            ("poll", "Umfrage"),
            ("forward", "Weitergeleitete Nachricht"),
        ] {
            let dm = jonas_dm(Some((JONAS, kind, "")), None);
            assert_eq!(line_of(&dm, true), message(false, word), "{kind}");
        }
        // A picture with text shows the text.
        let dm = jonas_dm(Some((JONAS, "image", "Schau mal")), None);
        assert_eq!(line_of(&dm, true), message(false, "Schau mal"));
        // A poll names its question, a server's line is nobody's own.
        let dm = jonas_dm(Some((JONAS, "poll", "Pizza?")), None);
        assert_eq!(line_of(&dm, true), message(false, "Umfrage: Pizza?"));
        let dm = jonas_dm(Some((ME, "system", "Pizza? Ja")), None);
        assert_eq!(line_of(&dm, true), message(false, "Pizza? Ja"));
    }

    /// Without a message, or with the preview switched off, the peer's
    /// status shows; without either, nothing.
    #[test]
    fn otherwise_the_second_line_is_the_status() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let status = SecondLine::Status("im Urlaub".into());
        let written = jonas_dm(Some((JONAS, "text", "Hallo")), Some("im Urlaub"));
        assert_eq!(line_of(&written, false), status);
        assert_eq!(line_of(&jonas_dm(None, Some("im Urlaub")), true), status);
        assert_eq!(line_of(&jonas_dm(None, Some("  ")), true), SecondLine::None);
        let empty = jonas_dm(Some((JONAS, "text", "")), None);
        assert_eq!(line_of(&empty, true), SecondLine::None);
        assert_eq!(line_of(&jonas_dm(None, None), true), SecondLine::None);
        assert_eq!(SecondLine::None.shown(), None);
    }

    /// GEL-111: a row's status has its emoji in front, the emoji alone
    /// too, and goes when the person's status ends (their profile change).
    #[test]
    fn a_rows_status_shows_its_emoji_until_it_ends() {
        const MARA: &str = "00000000-0000-4000-8000-00000000007d";
        const WITH_JONAS: &str = "00000000-0000-4000-8000-0000000000d1";
        const WITH_MARA: &str = "00000000-0000-4000-8000-0000000000d2";
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-status-emoji");
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([
                {"id": WITH_JONAS, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                 "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null,
                          "status_text": "im Urlaub", "status_emoji": "🌴"}},
                {"id": WITH_MARA, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                 "peer": {"id": MARA, "name": "Mara", "avatar_url": null,
                          "status_emoji": "🎧"}},
            ]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "🌴 im Urlaub");
        wait_for_label(&mut h, "🎧");
        wait_for(&mut h, "the conversations' topics", |_| {
            [WITH_JONAS, WITH_MARA]
                .iter()
                .all(|id| api.gateway.subscribed(id, Some(id)))
        });
        api.gateway.push(json!({"op": "pf", "p": {
            "user_id": JONAS, "name": "Jonas", "username": "jonas", "avatar_url": null,
            "status_text": null, "status_emoji": null, "accent_color": null,
            "avatar_decoration": null
        }}));
        wait_for(&mut h, "the ended status to go", |h| {
            h.query_by_label("🌴 im Urlaub").is_none()
        });
        h.get_by_label("🎧");
    }

    /// GEL-279: every row is as high as before, with a second line or
    /// without; a new message brings its conversation to the top with its
    /// text, the preview switched off leaves the status, and deleting the
    /// last message reads the list again.
    #[test]
    fn rows_show_the_last_message_and_follow_new_ones() {
        const MARA: &str = "00000000-0000-4000-8000-00000000007d";
        const KAI: &str = "00000000-0000-4000-8000-00000000007e";
        const WITH_JONAS: &str = "00000000-0000-4000-8000-0000000000d1";
        const WITH_MARA: &str = "00000000-0000-4000-8000-0000000000d2";
        const WITH_KAI: &str = "00000000-0000-4000-8000-0000000000d3";
        const LAST: &str = "00000000-0000-4000-8000-0000000000e1";
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-second-line");
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([
                {"id": WITH_JONAS, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                 "peer": {"id": JONAS, "name": "Jonas", "avatar_url": null},
                 "last_message": {"id": LAST, "author_id": ME, "excerpt": "Bis **morgen**",
                                  "kind": "text", "created_at": "2026-01-02T10:00:00Z"}},
                {"id": WITH_MARA, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                 "peer": {"id": MARA, "name": "Mara", "avatar_url": null,
                          "status_text": "im Urlaub"}},
                {"id": WITH_KAI, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                 "peer": {"id": KAI, "name": "Kai", "avatar_url": null}},
            ]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the conversations' topics", |_| {
            [WITH_JONAS, WITH_MARA, WITH_KAI]
                .iter()
                .all(|id| api.gateway.subscribed(id, Some(id)))
        });
        wait_for_label(&mut h, "Du: Bis morgen");
        let row = |h: &egui_kittest::Harness<'_, crate::setup::Launcher>, name: &str| {
            h.get_by_label(name).rect()
        };
        let (jonas, mara, kai) = (row(&h, "Jonas"), row(&h, "Mara"), row(&h, "Kai"));
        assert!(h.query_by_label("im Urlaub").is_some());
        for r in [jonas, mara, kai] {
            assert_eq!(r.height(), 44.0, "{r:?}");
        }
        assert_eq!(
            (mara.top() - jonas.top(), kai.top() - mara.top()),
            (48.0, 48.0)
        );
        assert!(jonas.contains_rect(h.get_by_label("Du: Bis morgen").rect()));

        api.gateway.push(json!({
            "op": "e", "t": "c", "s": WITH_KAI, "c": WITH_KAI, "n": 1, "ep": crate::app::testkit::EPOCH,
            "i": "00000000-0000-4000-8000-0000000000e2", "r": 1,
            "d": {"id": "00000000-0000-4000-8000-0000000000e2", "channel_id": WITH_KAI,
                  "author": {"id": KAI, "name": "Kai", "avatar_url": null},
                  "content": "Hallo <@00000000-0000-4000-8000-000000000037>",
                  "created_at": "2026-01-03T10:00:00Z", "edited_at": null,
                  "revision": 1, "created_order": 1}
        }));
        wait_for_label(&mut h, "Hallo @Lena");
        h.run_steps(2);
        assert_eq!(row(&h, "Kai"), jonas, "Kai's conversation on top");
        assert_eq!(row(&h, "Jonas"), mara);

        crate::screens::settings::prefs::update(&h.ctx, |p| p.dm_preview = false);
        wait_for(&mut h, "the messages to go", |h| {
            h.query_by_label("Hallo @Lena").is_none()
                && h.query_by_label("Du: Bis morgen").is_none()
        });
        assert!(h.query_by_label("im Urlaub").is_some(), "the status stays");

        let reads = || api.seen.lock().iter().filter(|r| *r == "GET /dms").count();
        let before = reads();
        api.gateway.push(json!({
            "op": "e", "t": "d", "s": WITH_JONAS, "c": WITH_JONAS, "n": 1,
            "ep": crate::app::testkit::EPOCH, "i": LAST
        }));
        wait_for(&mut h, "the list read again", |_| reads() > before);
    }

    const MARA: &str = "00000000-0000-4000-8000-00000000007d";
    const WITH_JONAS: &str = "00000000-0000-4000-8000-0000000000d1";
    const WITH_MARA: &str = "00000000-0000-4000-8000-0000000000d2";

    /// A listed DM whose last message (`n`) came at `at`.
    fn listed(id: &str, peer: &str, name: &str, n: u8, at: &str) -> serde_json::Value {
        json!({
            "id": id, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
            "peer": {"id": peer, "name": name, "avatar_url": null},
            "last_message": {"id": format!("00000000-0000-4000-8000-0000000000e{n}"),
                             "author_id": peer, "excerpt": "Hallo", "kind": "text",
                             "created_at": at}
        })
    }

    fn jonas() -> serde_json::Value {
        listed(WITH_JONAS, JONAS, "Jonas", 1, "2026-01-02T10:00:00Z")
    }

    fn mara() -> serde_json::Value {
        listed(WITH_MARA, MARA, "Mara", 2, "2026-01-02T09:00:00Z")
    }

    /// The row of `name` in the list.
    fn row(h: &egui_kittest::Harness<'_, crate::setup::Launcher>, name: &str) -> egui::Rect {
        h.get_by_role_and_label(egui::accesskit::Role::Link, name)
            .rect()
    }

    fn has_row(h: &egui_kittest::Harness<'_, crate::setup::Launcher>, name: &str) -> bool {
        h.query_by_role_and_label(egui::accesskit::Role::Link, name)
            .is_some()
    }

    fn menu(h: &mut egui_kittest::Harness<'_, crate::setup::Launcher>, name: &str, entry: &str) {
        h.get_by_role_and_label(egui::accesskit::Role::Link, name)
            .click_secondary();
        wait_for_label(h, entry);
        crate::app::testkit::click(h, entry);
    }

    /// GEL-282: "Anheften" puts a conversation on top with a pin by its
    /// name; "Lösen" puts it back among the others by its last message.
    #[test]
    fn a_pinned_conversation_leads_the_list() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-pin");
        let pinned = std::sync::Arc::new(AtomicBool::new(false));
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            let mara = || {
                let mut dm = mara();
                if pinned.load(Ordering::SeqCst) {
                    dm["pinned_at"] = json!("2026-12-21T08:00:00Z");
                }
                dm
            };
            let pin = format!("/dms/{WITH_MARA}/pin");
            match (method, path) {
                ("GET", "/dms") if pinned.load(Ordering::SeqCst) => {
                    Some(Reply::json(json!([mara(), jonas()])))
                }
                ("GET", "/dms") => Some(Reply::json(json!([jonas(), mara()]))),
                ("PUT" | "DELETE", p) if p == pin => {
                    pinned.store(method == "PUT", Ordering::SeqCst);
                    Some(Reply::json(mara()))
                }
                _ => workspace(method, path),
            }
        });
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "both rows", |h| {
            has_row(h, "Jonas") && has_row(h, "Mara")
        });
        let (first, second) = (row(&h, "Jonas"), row(&h, "Mara"));
        assert!(h.query_by_label("Angeheftet").is_none());

        menu(&mut h, "Mara", "Anheften");
        wait_for(&mut h, "Mara on top", |h| row(h, "Mara") == first);
        assert_eq!(row(&h, "Jonas"), second);
        assert!(first.contains_rect(h.get_by_label("Angeheftet").rect()));

        menu(&mut h, "Mara", "Lösen");
        wait_for(&mut h, "Jonas on top again", |h| row(h, "Jonas") == first);
        assert!(h.query_by_label("Angeheftet").is_none());
        let seen = api.seen.lock().clone();
        let pins: Vec<_> = seen.iter().filter(|r| r.ends_with("/pin")).collect();
        assert_eq!(
            pins,
            [
                &format!("PUT /dms/{WITH_MARA}/pin"),
                &format!("DELETE /dms/{WITH_MARA}/pin")
            ]
        );
    }

    /// GEL-282: closing the open conversation takes its row away at once,
    /// asks nothing and leads to the list's page; "Rückgängig" opens it
    /// again with the peer, and so does following a link to it.
    #[test]
    fn a_closed_conversation_comes_back_by_undo_or_a_link() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-close");
        let closed = std::sync::Arc::new(AtomicBool::new(false));
        let api = FakeApi::with_gateway(true, move |method, path, body| {
            let jonas_dm = format!("/dms/{WITH_JONAS}");
            match (method, path) {
                ("GET", "/dms") if closed.load(Ordering::SeqCst) => {
                    Some(Reply::json(json!([mara()])))
                }
                ("GET", "/dms") => Some(Reply::json(json!([jonas(), mara()]))),
                ("GET", p) if p == jonas_dm => {
                    let mut dm = jonas();
                    if closed.load(Ordering::SeqCst) {
                        dm["closed_at"] = json!("2026-12-21T08:00:00Z");
                    }
                    Some(Reply::json(dm))
                }
                ("POST", p) if p == format!("{jonas_dm}/close") => {
                    closed.store(true, Ordering::SeqCst);
                    Some(Reply::status(204, serde_json::Value::Null))
                }
                ("POST", "/dms") if body.contains(JONAS) => {
                    closed.store(false, Ordering::SeqCst);
                    Some(Reply::json(jonas()))
                }
                _ => workspace(method, path),
            }
        });
        let mut h = launcher(&api, &format!("/d/{WITH_JONAS}"));
        wait_for(&mut h, "both rows", |h| {
            has_row(h, "Jonas") && has_row(h, "Mara")
        });
        let first = row(&h, "Jonas");
        let reopened = || api.seen.lock().iter().filter(|r| *r == "POST /dms").count();

        menu(&mut h, "Jonas", "Unterhaltung schließen");
        crate::app::testkit::wait_for_path(&mut h, "/d");
        assert!(!has_row(&h, "Jonas"), "gone at once");
        assert_eq!(row(&h, "Mara"), first);
        wait_for_label(&mut h, "Unterhaltung geschlossen.");
        crate::app::testkit::click(&mut h, "Rückgängig");
        wait_for(&mut h, "Jonas back on top", |h| {
            has_row(h, "Jonas") && row(h, "Jonas") == first
        });
        assert_eq!(reopened(), 1);

        menu(&mut h, "Jonas", "Unterhaltung schließen");
        wait_for(&mut h, "the close", |_| {
            api.seen
                .lock()
                .iter()
                .filter(|r| r.ends_with("/close"))
                .count()
                == 2
        });
        assert!(!has_row(&h, "Jonas"));
        h.state_mut()
            .app()
            .expect("the app")
            .navigate(&format!("/d/{WITH_JONAS}"));
        wait_for(&mut h, "Jonas back by the link", |h| {
            has_row(h, "Jonas") && row(h, "Jonas") == first
        });
        assert_eq!(reopened(), 2);
    }

    /// GEL-282: a v0.27 server can neither pin nor close a conversation;
    /// its menu offers neither (remove in v0.29).
    #[test]
    fn a_v0_27_server_offers_no_pin_and_no_close() {
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-pin-v027");
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/auth/session") => Some(Reply::json(json!({
                "user": crate::app::testkit::lena(), "csrf_token": "csrf",
                "operator": false, "server_version": "0.27.1"
            }))),
            ("GET", "/dms") => Some(Reply::json(json!([jonas()]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the row", |h| has_row(h, "Jonas"));
        h.get_by_role_and_label(egui::accesskit::Role::Link, "Jonas")
            .click_secondary();
        wait_for_label(&mut h, "Als gelesen markieren");
        assert!(h.query_by_label("Anheften").is_none());
        assert!(h.query_by_label("Unterhaltung schließen").is_none());
    }

    /// "Freunde" and "Anfragen" as the web draws them (friends.css
    /// `.dm-nav`, index.css `.dm-row`): 44px rows 2px apart under 8px, 4px
    /// and a border below, the conversations 8px under that border, the
    /// label 10px in.
    #[test]
    fn friend_rows_sit_like_the_web() {
        let _config = TempConfig::new("dm-nav-rows");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([{
                "id": "00000000-0000-4000-8000-0000000000d1", "kind": "dm",
                "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007c", "name": "Jonas",
                         "avatar_url": null}
            }]))),
            _ => workspace(method, path),
        });
        let mut h = launcher(&api, "/d");
        wait_for_label(&mut h, "Jonas");
        h.run_steps(4);
        let friends = h.get_by_label("Freunde").rect();
        let requests = h.get_by_label("Anfragen").rect();
        let jonas = h.get_by_label("Jonas").rect();
        // The sidebar starts at the window's top: its 52px header, then 8px.
        assert_eq!(friends.top(), 52.0 + 8.0, "under the header");
        assert_eq!((friends.height(), requests.height()), (44.0, 44.0));
        assert_eq!(requests.top() - friends.bottom(), 2.0, "gap");
        // 4px padding, the 1px border, then the list's 8px.
        assert_eq!(jonas.top() - requests.bottom(), 4.0 + 1.0 + 8.0);

        let image = h.render().expect("render");
        let theme = crate::theme::Theme::dark();
        let is = |c: egui::Color32, x: f32, y: f32| {
            image.get_pixel(x as u32, y as u32).0[..3] == c.to_array()[..3]
        };
        // The divider fills the pixel row 4px under "Anfragen", only that one.
        let line = requests.bottom() + 4.0;
        for x in [friends.left() + 20.0, friends.right() - 20.0] {
            assert!(is(theme.c.border, x, line), "divider at {x},{line}");
            assert!(!is(theme.c.border, x, line - 1.0) && !is(theme.c.border, x, line + 1.0));
        }
        // The label's first ink is 10px in (plus the glyph's own bearing).
        let ink = (0..40)
            .map(|dx| friends.left() + dx as f32)
            .find(|&x| {
                (friends.top() as u32..friends.bottom() as u32)
                    .any(|y| !is(theme.c.panel, x, y as f32))
            })
            .expect("the label");
        let inset = ink - friends.left();
        assert!((10.0..12.0).contains(&inset), "label inset {inset}");
    }

    /// GEL-81: the row of a conversation that is not open says that the
    /// other person types, until they stop; someone I block types unseen.
    #[test]
    fn a_row_shows_who_types() {
        const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
        const MARA: &str = "00000000-0000-4000-8000-00000000007d";
        const WITH_JONAS: &str = "00000000-0000-4000-8000-0000000000d1";
        const WITH_MARA: &str = "00000000-0000-4000-8000-0000000000d2";
        let _locale = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let _config = TempConfig::new("dm-typing");
        let dm = |id: &str, peer: &str, name: &str| {
            json!({"id": id, "kind": "dm", "created_at": "2026-01-01T00:00:00Z",
                   "peer": {"id": peer, "name": name, "avatar_url": null}})
        };
        let api = FakeApi::with_gateway(true, move |method, path, _| match (method, path) {
            ("GET", "/dms") => Some(Reply::json(json!([
                dm(WITH_JONAS, JONAS, "Jonas"),
                dm(WITH_MARA, MARA, "Mara"),
            ]))),
            ("GET", "/users/me/blocks") => Some(Reply::json(json!([
                {"id": MARA, "name": "Mara", "avatar_url": null,
                 "created_at": "2026-01-01T00:00:00Z"},
            ]))),
            _ => workspace(method, path),
        });
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let state = client.clone();
        let mut h = crate::app::testkit::launcher_with(&api, client, "/d");
        wait_for(&mut h, "both conversations' topics and the blocks", |_| {
            [WITH_JONAS, WITH_MARA]
                .iter()
                .all(|id| api.gateway.subscribed(id, Some(id)))
                && state.with_state(|s| s.blocks.is_some())
        });
        let typing = |dm: &str, who: &str, on: bool| {
            api.gateway
                .push(json!({"op": "y", "s": dm, "c": dm, "u": who, "on": on}));
        };
        wait_for_label(&mut h, "Jonas");
        let row = h.get_by_label("Jonas").rect();
        // Frames arrive in order: Mara's typing is in before Jonas's.
        typing(WITH_MARA, MARA, true);
        typing(WITH_JONAS, JONAS, true);
        wait_for_label(&mut h, "Jonas tippt…");
        assert!(h.query_by_label("Mara tippt…").is_none(), "blocked");
        assert_eq!(h.get_by_label("Jonas").rect(), row);
        assert!(row.contains_rect(h.get_by_label("Jonas tippt…").rect()));
        typing(WITH_JONAS, JONAS, false);
        wait_for(&mut h, "the dots to go", |h| {
            h.query_by_label("Jonas tippt…").is_none()
        });
    }

    /// A waiting request shows its count, but "Anfragen" stays muted: the
    /// web's `.dm-row` is `--lr-muted` and the nav rows never get
    /// `.is-unread`.
    #[test]
    fn a_count_leaves_the_label_muted() {
        let _config = TempConfig::new("dm-nav-count");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/dms/requests") => Some(Reply::json(json!([{
                "id": "00000000-0000-4000-8000-0000000000d2", "kind": "dm",
                "created_at": "2026-01-01T00:00:00Z",
                "peer": {"id": "00000000-0000-4000-8000-00000000007d", "name": "Mara",
                         "avatar_url": null},
                "request": {"incoming": true}
            }]))),
            _ => workspace(method, path),
        });
        let client = gelabber_client::Client::new(&api.origin).expect("client");
        let state = client.clone();
        let mut h = crate::app::testkit::launcher_with(&api, client, "/d");
        wait_for(&mut h, "the request", |_| {
            state.with_state(|s| s.dm_requests.as_ref().is_some_and(|r| r.len() == 1))
        });
        wait_for_label(&mut h, "Anfragen");
        h.run_steps(4);
        let row = h.get_by_label("Anfragen").rect();

        let image = h.render().expect("render");
        let theme = crate::theme::Theme::dark();
        let px = |x: f32, y: f32| image.get_pixel(x as u32, y as u32).0;
        let ys = row.top() as u32..row.bottom() as u32;
        // The badge is drawn at the row's right end.
        let accent = theme.c.accent.to_array();
        assert!(
            (row.right() as u32 - 40..row.right() as u32).any(|x| ys
                .clone()
                .any(|y| px(x as f32, y as f32)[..3] == accent[..3])),
            "the count badge"
        );
        // The label (well left of the badge) has ink, none of it brighter
        // than the muted colour; the dark theme's full text colour would be.
        let peak = |p: &[u8]| p[..3].iter().copied().max().unwrap_or(0);
        let brightest = (row.left() as u32 + 8..row.left() as u32 + 80)
            .flat_map(|x| ys.clone().map(move |y| peak(&px(x as f32, y as f32))))
            .max()
            .unwrap_or(0);
        let muted = peak(&theme.c.muted.to_array());
        let panel = peak(&theme.c.panel.to_array());
        assert!(brightest > panel + 60, "the label has ink ({brightest})");
        assert!(
            brightest <= muted + 4,
            "label brighter than muted ({brightest} > {muted})"
        );
    }
}
