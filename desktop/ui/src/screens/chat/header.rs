//! The conversation header (chat.css `.lr-channel-header`,
//! MessagePane.tsx, ChannelPage.tsx, DmChannelPage.tsx): the title, the
//! search field with its Strg F hint, the bell and the member toggle, or
//! in a DM the profile's.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_client::ChannelKind;
use gelabber_i18n::{chat as texts, forums};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::layout;
use crate::screens::shell::common::channel_icon;
use crate::screens::shell::overlays::shortcut_sheet::{self, Row};
use crate::screens::shell::row_menu;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Avatar, Badge, Button, Presence, eased};

pub const HEIGHT: f32 = 52.0;
const TITLE: TextStyle = TextStyle::new(15.0, 650.0, 1.5).tracking(-0.1 / 15.0);
const SEARCH: TextStyle = TextStyle::new(13.0, 400.0, 1.5);

pub enum Title<'a> {
    Channel {
        name: &'a str,
        /// Decides the icon, and the "#" of a text channel.
        kind: ChannelKind,
        /// Limited to roles: a lock after the name.
        limited: bool,
    },
    Dm {
        id: Uuid,
        name: &'a str,
        avatar: Option<&'a str>,
        presence: Presence,
        /// The account was deleted (GEL-291): no profile to open and no
        /// presence, only the name.
        deleted: bool,
    },
    /// A group of friends (GEL-311): two members' avatars stacked, which
    /// open its name and members, and its name.
    Group {
        name: &'a str,
        faces: &'a [(Uuid, String, Option<String>)],
        count: usize,
    },
    /// The chat of a voice channel (GEL-211, components/VoiceChat.tsx).
    VoiceChat {
        /// The channel, for the bell.
        name: &'a str,
        /// Beside the stage: no room for the channel list's button, the
        /// search is a button that opens over the name, and the stage's
        /// header closes the chat. In the stage's place it has its own
        /// close button.
        column: bool,
        /// A server's, with a member list; not a conversation's (GEL-322).
        members: bool,
    },
    /// A post (GEL-272): the way back to its forum, then its title.
    Post {
        name: &'a str,
        forum: &'a str,
        closed: bool,
        /// Whether the account follows it; `None` in a preview, which has
        /// neither "Folgen" nor the menu.
        following: Option<bool>,
    },
}

pub struct HeaderOut {
    pub search_changed: bool,
    pub search_focused: bool,
    /// The scope a shortcut asked for: the whole server or all DMs, or the
    /// open conversation alone.
    pub search_wide: Option<bool>,
    pub peer_clicked: bool,
    /// "Anrufen" (GEL-322).
    pub call_clicked: bool,
    /// Where the bell is, once it was clicked.
    pub bell_clicked: Option<Rect>,
    pub pins_clicked: bool,
    /// The button of the details, or the conversation's name.
    pub details_clicked: bool,
    /// The close button of a voice channel's chat.
    pub close_clicked: bool,
    /// The way back from a post, its "Folgen" and the button of its menu,
    /// with whether that was pressed.
    pub back_clicked: bool,
    pub follow_clicked: bool,
    pub menu: Option<(Rect, bool)>,
    /// Where the title ends and the search field starts, and the middle
    /// line: room for the Live pill between them.
    pub title_right: f32,
    pub search_left: f32,
    /// The search field's frame.
    pub search_rect: Rect,
    pub mid: f32,
}

/// The column a header's last button shows or hides.
#[derive(Clone, Copy)]
pub enum Toggle {
    /// A server's member list.
    Members,
    /// A DM peer's profile (GEL-324).
    Profile,
}

/// The button of the pin list (GEL-116).
#[derive(Clone, Copy)]
pub struct PinsButton {
    /// The list is open.
    pub on: bool,
    /// Someone pinned a message since the list was last opened.
    pub unseen: bool,
}

/// The buttons of what was sent in a conversation.
#[derive(Clone, Copy)]
pub struct Sent {
    pub pins: PinsButton,
    /// What was shared here is listed now (GEL-148).
    pub details: bool,
    /// "Anrufen" is offered (GEL-322).
    pub call: bool,
}

pub fn details_id(channel: uuid::Uuid) -> egui::Id {
    search_id(channel).with("details")
}

fn call_id(channel: uuid::Uuid) -> egui::Id {
    search_id(channel).with("call")
}

pub fn pins_id(channel: uuid::Uuid) -> egui::Id {
    search_id(channel).with("pins")
}

pub fn search_id(channel: uuid::Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-header-search", channel))
}

/// The least of a channel's or a person's name beside the search field;
/// with less room the field is a button.
const NAME_MIN: f32 = 80.0;
/// The lock after the name of a limited channel, with its gap.
const LOCK_ROOM: f32 = 10.0 + 14.0;
/// With less room than this the name is left out, rather than run under
/// the buttons (a narrow window at a large text size, GEL-259).
const NAME_FLOOR: f32 = 24.0;
/// A page narrower than this sets its buttons 6 apart, as the column does:
/// the smallest window at 150 % keeps them all beside the channel list's
/// button.
const TIGHT_BELOW: f32 = 300.0;
/// Narrower, a post's title keeps the room and the search is a button; and
/// narrower still, "Folgen" is in the menu alone and the forum's name and
/// bell are left to the forum (forums.css).
pub const POST_ROOMY: f32 = 900.0;
const POST_TIGHT: f32 = 600.0;
const BACK: TextStyle = TextStyle::new(14.0, 400.0, 1.5);

/// Draws the header at the top of `page`. A forum has no messages of its
/// own, so nothing `sent`.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    page: Rect,
    channel: uuid::Uuid,
    title: Title,
    toggle: Option<Toggle>,
    muted: bool,
    sent: Option<Sent>,
    search: &mut String,
    images: &Images,
) -> HeaderOut {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEIGHT));
    let painter = ui.painter_at(rect);
    crate::gradient::paint_page(&painter, rect);
    crate::widgets::rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (HEIGHT - 1.0) / 2.0;
    let mut out = HeaderOut {
        search_changed: false,
        search_focused: false,
        search_wide: None,
        peer_clicked: false,
        call_clicked: false,
        bell_clicked: None,
        pins_clicked: false,
        details_clicked: false,
        close_clicked: false,
        back_clicked: false,
        follow_clicked: false,
        menu: None,
        title_right: rect.left(),
        search_left: rect.right(),
        search_rect: Rect::NOTHING,
        mid,
    };
    // A chat beside the stage is as narrow as a phone
    // (`.voice-chat-column.is-column`): gap 6, the title at 16.
    let column = matches!(title, Title::VoiceChat { column: true, .. });
    let close = matches!(title, Title::VoiceChat { column: false, .. });
    let gap = if column || rect.width() < TIGHT_BELOW {
        6.0
    } else {
        10.0
    };
    // Right side, from the end: the member or profile toggle, the chat's close
    // button where it covers the stage (the stage's member toggle goes
    // with the stage, so the chat has one too), the bell, the details,
    // the pin list, the search.
    let mut right = rect.right() - 12.0;
    let mut take = |width: f32| {
        let r = Rect::from_min_size(pos2(right - width, mid - 16.0), vec2(width, 32.0));
        right -= width + gap;
        r
    };
    // Over the stage the chat has the stage's member toggle too.
    let toggle = toggle
        .or(matches!(
            title,
            Title::VoiceChat {
                column: false,
                members: true,
                ..
            }
        )
        .then_some(Toggle::Members))
        .map(|toggle| (toggle, take(32.0)));
    let close_rect = close.then(|| take(32.0));
    let small_post = matches!(title, Title::Post { .. }) && rect.width() < POST_TIGHT;
    if let Title::Post {
        following: Some(following),
        ..
    } = title
    {
        let at = take(32.0);
        let open = row_menu::is_open_for(ui.ctx(), channel);
        // Its tooltip would cover the open menu.
        let tip = if open { "" } else { forums::post_menu() };
        let button = header_icon(ui, at, Icon::More, 18.0, open, tip, menu_id(channel));
        button.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, forums::post_menu())
        });
        out.menu = Some((at, button.clicked()));
        if !small_post {
            let button = if following {
                Button::new(forums::post_following()).ghost()
            } else {
                Button::new(forums::post_follow())
            };
            let button = button.small();
            let at = take(button.natural_width(ui));
            let button = ui.put(at, button);
            Tooltip::new(forums::post_follow_hint()).on_hover(&button, Side::Below);
            out.follow_clicked = button.clicked();
        }
    }
    let bell_rect = (!small_post).then(|| take(32.0));
    if let Some(Sent {
        pins,
        details,
        call,
    }) = sent
    {
        let (id, label) = (details_id(channel), texts::details_title());
        let button = header_icon(ui, take(32.0), Icon::Info, 16.0, details, label, id);
        button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, details, label));
        out.details_clicked = button.clicked();
        let button = pins_button(ui, take(32.0), pins, pins_id(channel));
        out.pins_clicked = button.clicked();
        if call {
            let label = gelabber_i18n::voice::call_start();
            let at = take(32.0);
            let button = header_icon(ui, at, Icon::Phone, 16.0, false, label, call_id(channel));
            button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            out.call_clicked = button.clicked();
        }
    }

    // The title starts after the channel list's button (`HEADER_LEAD`).
    let lead = if column { -4.0 } else { layout::HEADER_LEAD };
    // The search of the narrow column: a button, open over the name while
    // it is focused or filled.
    let id = search_id(channel);
    let focused = ui.memory(|m| m.has_focus(id));
    let wide = focused || !search.is_empty();
    let back = match title {
        Title::Post { forum, .. } => {
            let roomy = rect.width() >= if wide { POST_ROOMY } else { POST_TIGHT };
            Some(Back::new(ui, forum, roomy))
        }
        _ => None,
    };
    let closed_badge = match title {
        Title::Post { closed: true, .. } => {
            let label = forums::card_closed().to_uppercase();
            Block::single(ui, &label, crate::text::CAPS, c.muted).width() + 12.0 + 10.0
        }
        _ => 0.0,
    };
    // Where the name starts, after the icon or the avatar.
    let (icon, gap_after) = match title {
        Title::Channel { .. } => (18.0, 10.0),
        Title::Dm { .. } | Title::Group { .. } => (32.0, 10.0),
        Title::VoiceChat { .. } => (18.0, 8.0),
        Title::Post { .. } => back.as_ref().map_or((0.0, 0.0), Back::room),
    };
    let icon_left = rect.left() + lead + 20.0;
    let name_left = icon_left + icon + gap_after;
    // The page can be too narrow for the name and the field, over the stage
    // beside the member list also for the whole name and "Chat": the search
    // is the column's button then, as the web's at that width (`chat.css`,
    // max-width 800).
    let chat = Block::single(ui, texts::voice_chat_title(), crate::text::UI, c.muted);
    let name_need = match title {
        Title::VoiceChat { name, .. } => {
            Block::single(ui, name, TITLE, c.text).width() + 8.0 + chat.width()
        }
        Title::Channel { limited: true, .. } => NAME_MIN + LOCK_ROOM,
        Title::Post { .. } => NAME_MIN + closed_badge,
        _ => NAME_MIN,
    };
    let narrow = column
        || matches!(title, Title::Post { .. }) && rect.width() < POST_ROOMY
        || name_left + name_need + 10.0 > right - 200.0;
    // Narrow, the open search covers the name.
    let covered = narrow && wide;
    // The name's room beside the field in use, or beside its button.
    let name_room = if narrow {
        right - 34.0 - 10.0 - name_left
    } else {
        (right - 260.0 - 10.0 - name_left).max(name_need)
    };
    let name_block = |name: &str, room: f32| {
        let mut job = crate::text::job(name, TITLE, c.text, Some(room));
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        Block::new(ui, job, TITLE)
    };
    let name_top = mid - TITLE.line_px() / 2.0;
    // NotificationBell's aria-label: "#allgemein", the voice channel or
    // the person.
    let bell_name = match &title {
        Title::Channel {
            name,
            kind: ChannelKind::Text,
            ..
        } => texts::header_bell_label(&format!("#{name}"), muted),
        // The bell is the forum's, also from a post of it.
        Title::Channel { name, .. } | Title::Post { forum: name, .. } => {
            texts::header_bell_label(name, muted)
        }
        Title::Dm { name, .. } | Title::Group { name, .. } | Title::VoiceChat { name, .. } => {
            texts::header_bell_label(name, muted)
        }
    };
    out.title_right = icon_left + icon;
    // What a click on opens the details: the name as shown.
    let mut name_shown = None;
    let glyph = match title {
        Title::Channel { kind, .. } => Some(channel_icon(kind)),
        Title::VoiceChat { column: false, .. } => Some(Icon::Speaker),
        Title::VoiceChat { .. } => Some(Icon::ChatLines),
        Title::Dm { .. } | Title::Group { .. } | Title::Post { .. } => None,
    };
    // The glyph only where it stays clear of the search's button.
    let glyph = glyph.filter(|_| !narrow || icon_left + icon + gap <= right - 34.0);
    if let Some(glyph) = glyph {
        icons::paint(
            ui.painter(),
            glyph,
            pos2(icon_left, mid - 9.0),
            18.0,
            c.muted,
        );
    }
    match title {
        Title::Channel { name, limited, .. }
            if !covered && name_room - if limited { LOCK_ROOM } else { 0.0 } >= NAME_FLOOR =>
        {
            // `.lr-channel-title-lock` keeps its 14 and the 10 gap.
            let lock_room = if limited { LOCK_ROOM } else { 0.0 };
            let block = name_block(name, name_room - lock_room);
            block.paint(ui.painter(), pos2(name_left, name_top));
            out.title_right = name_left + block.width();
            name_shown = Some((name, block.width()));
            if limited {
                let id = egui::Id::unique(("gelabber-header-title", channel));
                let lock = crate::screens::shell::access::lock(
                    ui,
                    ui.painter(),
                    id,
                    out.title_right + 10.0,
                    mid,
                );
                out.title_right = lock.right();
            }
        }
        Title::Dm {
            id,
            name,
            avatar,
            presence,
            deleted,
        } => {
            let block = (!covered && name_room >= NAME_FLOOR).then(|| name_block(name, name_room));
            // The name opens the details, the avatar alone the profile.
            let button = Rect::from_min_size(
                pos2(icon_left - 6.0, mid - 20.0),
                vec2(6.0 + 32.0 + 6.0, 40.0),
            );
            let response = ui.interact(
                button,
                egui::Id::unique(("gelabber-dm-peer", channel)),
                if deleted {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            // The button reads its contents: the presence, then the name.
            response.widget_info(|| {
                if deleted {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, name)
                } else {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{} {name}", presence.label()),
                    )
                }
            });
            let fill = eased(
                ui.ctx(),
                response.id.with("hover"),
                response.hovered() && !deleted,
                Color32::TRANSPARENT,
                c.hover,
            );
            ui.painter().rect_filled(button, corner(7.0), fill);
            let avatar_rect = Rect::from_min_size(pos2(icon_left, mid - 16.0), Vec2::splat(32.0));
            Avatar::new(Some(id), name)
                .image(avatar, images)
                .presence((!deleted).then_some(presence))
                .paint(ui, avatar_rect);
            if let Some(block) = block {
                block.paint(ui.painter(), pos2(name_left, name_top));
                out.title_right = name_left + block.width();
                name_shown = Some((name, block.width()));
            }
            if !deleted {
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                Tooltip::new(&texts::header_profile_of(name)).on_hover(&response, Side::Below);
                out.peer_clicked = response.clicked();
            }
        }
        Title::Group { name, faces, count } => {
            let block = (!covered && name_room >= NAME_FLOOR).then(|| name_block(name, name_room));
            // As a DM's: the name opens the details, the avatars the
            // group's own dialog.
            let button = Rect::from_min_size(
                pos2(icon_left - 6.0, mid - 20.0),
                vec2(6.0 + 32.0 + 6.0, 40.0),
            );
            let response = ui.interact(
                button,
                egui::Id::unique(("gelabber-group-head", channel)),
                Sense::click(),
            );
            let members = gelabber_i18n::dms::group_member_count(count);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}, {members}"))
            });
            let fill = eased(
                ui.ctx(),
                response.id.with("hover"),
                response.hovered(),
                Color32::TRANSPARENT,
                c.hover,
            );
            ui.painter().rect_filled(button, corner(7.0), fill);
            let size = 22.0;
            let spots = [
                Rect::from_min_size(pos2(icon_left, mid - 16.0), Vec2::splat(size)),
                Rect::from_min_size(
                    pos2(icon_left + 32.0 - size, mid + 16.0 - size),
                    Vec2::splat(size),
                ),
            ];
            for (i, ((id, face, url), spot)) in faces.iter().zip(spots).enumerate() {
                if i > 0 {
                    ui.painter()
                        .circle_filled(spot.center(), size / 2.0 + 2.0, c.bg);
                }
                Avatar::new(Some(*id), face)
                    .image(url.as_deref(), images)
                    .paint(ui, spot);
            }
            if let Some(block) = block {
                block.paint(ui.painter(), pos2(name_left, name_top));
                out.title_right = name_left + block.width();
                name_shown = Some((name, block.width()));
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            Tooltip::new(&format!(
                "{}, {members}",
                gelabber_i18n::dms::group_details()
            ))
            .on_hover(&response, Side::Below);
            out.peer_clicked = response.clicked();
        }
        // In the stage's place it names the channel as the stage's header
        // did, with "Chat" after it (`.voice-chat-title.is-named`).
        Title::VoiceChat {
            name,
            column: false,
            ..
        } if !covered && name_room - 8.0 - chat.width() >= NAME_FLOOR => {
            let block = name_block(name, name_room - 8.0 - chat.width());
            block.paint(ui.painter(), pos2(name_left, name_top));
            name_shown = Some((name, block.width()));
            let after = name_left + block.width() + 8.0;
            chat.paint(
                ui.painter(),
                pos2(after, mid - crate::text::UI.line_px() / 2.0),
            );
            out.title_right = after + chat.width();
            // The web's `h2`: the channel's name, then "Chat".
            let title = Rect::from_min_max(
                pos2(icon_left, name_top),
                pos2(out.title_right, mid + TITLE.line_px() / 2.0),
            );
            ui.interact(
                title,
                egui::Id::unique(("gelabber-voice-chat-title", channel)),
                Sense::hover(),
            )
            .widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Heading,
                    true,
                    format!("{name} {}", texts::voice_chat_title()),
                )
            });
        }
        Title::VoiceChat { column: true, .. } if !covered => {
            let title = texts::voice_chat_title();
            let block = Block::single(ui, title, TITLE, c.text);
            block.paint(ui.painter(), pos2(name_left, name_top));
            out.title_right = name_left + block.width();
            name_shown = Some((title, block.width()));
        }
        Title::Post { name, closed, .. } if !covered && name_room - closed_badge >= NAME_FLOOR => {
            let block = name_block(name, name_room - closed_badge);
            block.paint(ui.painter(), pos2(name_left, name_top));
            out.title_right = name_left + block.width();
            name_shown = Some((name, block.width()));
            if closed {
                let at = pos2(out.title_right + 10.0, mid - 10.0);
                let size = vec2(closed_badge - 10.0, 20.0);
                let label = forums::card_closed();
                let badge = ui.put(Rect::from_min_size(at, size), Badge::new(label));
                crate::widgets::announce(&badge, egui::Role::Label, label);
                out.title_right = at.x + size.x;
            }
        }
        Title::Channel { .. } | Title::VoiceChat { .. } | Title::Post { .. } => {}
    }
    if let Some(back) = &back {
        out.back_clicked = back.show(ui, pos2(icon_left, mid), channel);
    }
    if let Some((name, width)) = name_shown {
        let name_rect =
            Rect::from_min_size(pos2(name_left, name_top), vec2(width, TITLE.line_px()));
        if sent.is_some() {
            out.details_clicked |= name_button(ui, name_rect, name, channel).clicked();
        } else {
            let id = egui::Id::unique(("gelabber-header-name", channel));
            let title = ui.interact(name_rect, id, Sense::hover());
            crate::widgets::announce(&title, egui::Role::Heading, name);
        }
    }

    // The search field: 200 wide, 260 while focused or filled. Where it is
    // narrow 34, and up to the title's icon while in use.
    let width = if narrow {
        if wide {
            right - (icon_left + icon + gap)
        } else {
            34.0
        }
    } else {
        let open = 260f32.min(right - 10.0 - out.title_right);
        ui.ctx().animate_value_with_time(
            id.with("width"),
            if wide { open } else { 200.0 },
            crate::theme::motion::time(ui.ctx(), 0.1),
        )
    };
    let closed = narrow && !wide;
    let field = Rect::from_min_size(pos2(right - width, mid - 15.0), vec2(width, 30.0));
    out.search_left = field.left();
    out.search_rect = field;
    // Clicking the frame focuses the input; Tab reaches only the input.
    let field_resp = ui.interact(field, id.with("box"), Sense::CLICK);
    let hot = field_resp.hovered() || focused || !search.is_empty();
    // `.ui-field-shell` (#561): the field tokens, the flush ring in focus.
    let f = theme.field;
    let border = if focused { f.border_focus } else { f.border };
    ui.painter().rect(
        field,
        corner(f.radius),
        f.bg,
        crate::widgets::line(ui.ctx(), border),
        StrokeKind::Inside,
    );
    if focused {
        crate::widgets::field_focus_ring(ui.painter(), field, f.radius, &theme, false);
    }
    let pad = if narrow { 8.0 } else { 11.0 };
    icons::paint(
        ui.painter(),
        Icon::Search,
        pos2(field.left() + pad, mid - 8.0),
        16.0,
        if hot { c.text } else { c.muted },
    );
    let kbd = Block::single(
        ui,
        texts::header_search_shortcut(),
        TextStyle::new(11.0, 400.0, 1.5),
        c.muted,
    );
    let kbd_rect = Rect::from_min_size(
        pos2(field.right() - 11.0 - kbd.width() - 12.0, mid - 9.25),
        vec2(kbd.width() + 12.0, 18.5),
    );
    let input_left = field.left() + pad + 16.0 + 8.0;
    // Chromium's search input while it is focused and holds text shows its
    // clear control. The input has no box of its own: the frame is the one
    // surface (#561).
    let filled = focused && !search.is_empty();
    let clear = Rect::from_center_size(pos2(field.right() - 18.5, mid - 0.5), vec2(14.0, 14.0));
    let input_right = if search.is_empty() && !narrow {
        kbd_rect.left()
    } else if filled {
        clear.left() - 4.0
    } else {
        field.right() - 11.0
    };
    if filled {
        let ink = if theme.is_dark() {
            Color32::WHITE
        } else {
            Color32::from_gray(0x55)
        };
        let center = clear.center();
        for (a, b) in [(-1.0, -1.0), (-1.0, 1.0)] {
            ui.painter().line_segment(
                [
                    center + vec2(3.6 * a, 3.6 * b),
                    center - vec2(3.6 * a, 3.6 * b),
                ],
                Stroke::new(2.2, ink),
            );
        }
        // `::-webkit-search-cancel-button`: not in the accessibility tree.
        let hit = ui.interact(clear, id.with("clear"), Sense::CLICK);
        if hit.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        }
        if hit.clicked() {
            search.clear();
            out.search_changed = true;
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    let input = Rect::from_min_max(
        pos2(input_left, field.top() + 1.0),
        pos2(input_right, field.bottom() - 1.0),
    );
    // `consume_key` ignores an extra Umschalt, so the Umschalt chord goes first.
    out.search_wide = ui.input_mut(|i| {
        if shortcut_sheet::take(i, Row::SearchWide) {
            Some(true)
        } else {
            shortcut_sheet::take(i, Row::Search).then_some(false)
        }
    });
    if out.search_wide.is_some() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let had_focus = focused || ui.memory(|m| m.had_focus_last_frame(id));
    if had_focus && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        // Not also "mark as read"; egui already let go of the field.
        if !search.is_empty() {
            search.clear();
            out.search_changed = true;
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    if field_resp.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if closed {
        // The button stands for the field, as the web's icon-wide label.
        field_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, texts::pane_search_placeholder())
        });
        if field_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        Tooltip::new(texts::pane_search_hint()).on_hover(&field_resp, Side::Below);
        return finish(
            ui, out, id, bell_rect, toggle, close_rect, muted, &bell_name,
        );
    }
    let color = c.text;
    let mut layouter = move |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| {
        let mut job = crate::text::job(buf.as_str(), SEARCH, color, None);
        job.keep_trailing_whitespace = true;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let edit = ui
        .scope_builder(egui::UiBuilder::new().max_rect(input), |ui| {
            egui::TextEdit::singleline(search)
                .id(id)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 4,
                    bottom: 4,
                }))
                .desired_width(input.width())
                .min_size(input.size())
                .char_limit(200)
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;
    // The web names the field by its aria-label "Suchen".
    let edit_response = edit
        .response
        .response
        .clone()
        .accessible_name(texts::pane_search_placeholder());
    out.search_changed |= edit_response.changed();
    out.search_focused = edit_response.has_focus();
    if search.is_empty() {
        let hint = Block::single(ui, texts::pane_search_placeholder(), SEARCH, c.subtle);
        hint.paint(ui.painter(), pos2(input_left, mid - SEARCH.line_px() / 2.0));
    }
    // The key hint has no room in the narrow field (`> kbd`).
    if search.is_empty() && !narrow {
        ui.painter().rect(
            kbd_rect,
            corner(5.0),
            Color32::TRANSPARENT,
            Stroke::new(1.0, c.border),
            StrokeKind::Inside,
        );
        kbd.paint(
            ui.painter(),
            pos2(kbd_rect.left() + 6.0, kbd_rect.top() + 1.0),
        );
    }
    if field_resp.hovered() || edit.response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }
    Tooltip::new(texts::pane_search_hint()).on_hover(&field_resp, Side::Below);

    finish(
        ui, out, id, bell_rect, toggle, close_rect, muted, &bell_name,
    )
}

/// The bell and the buttons at the end (`.lr-header-icon`): the close
/// button of a voice channel's chat, and the member or profile toggle.
#[allow(clippy::too_many_arguments)]
fn finish(
    ui: &mut Ui,
    mut out: HeaderOut,
    id: egui::Id,
    bell_rect: Option<Rect>,
    toggle: Option<(Toggle, Rect)>,
    close_rect: Option<Rect>,
    muted: bool,
    bell_name: &str,
) -> HeaderOut {
    if let Some(r) = bell_rect {
        let (icon, title) = if muted {
            (Icon::BellOff, texts::header_bell_title_muted())
        } else {
            (Icon::Bell, texts::header_bell_title())
        };
        let bell = header_icon(ui, r, icon, 16.0, false, title, id.with("bell"));
        bell.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, bell_name));
        out.bell_clicked = bell.clicked().then_some(r);
    }
    if let Some(r) = close_rect {
        let label = texts::voice_chat_close();
        let button = header_icon(ui, r, Icon::Close, 18.0, false, label, close_id());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        out.close_clicked = button.clicked();
    }
    match toggle {
        Some((Toggle::Members, r)) => {
            members_toggle(ui, r, id.with("members"));
        }
        Some((Toggle::Profile, r)) => profile_toggle(ui, r, id.with("profile")),
        None => {}
    }
    out
}

/// The way from a post to its forum, with the "›" after it.
struct Back {
    label: String,
    name: Option<Block>,
    divider: Block,
}

impl Back {
    const ICON: f32 = 18.0;
    const PAD: f32 = 6.0;

    /// Without `named` only the arrow.
    fn new(ui: &Ui, forum: &str, named: bool) -> Self {
        let c = Theme::of(ui.ctx()).c;
        Self {
            label: forums::post_back(forum),
            name: named.then(|| crate::text::line(ui, forum, BACK, c.muted, 144.0)),
            divider: Block::single(ui, "›", BACK, c.muted), // i18n-ok
        }
    }

    fn width(&self) -> f32 {
        Self::ICON + self.name.as_ref().map_or(0.0, |n| Self::PAD + n.width())
    }

    /// How wide it is, and the gap to the title.
    fn room(&self) -> (f32, f32) {
        let divider = match self.name {
            Some(_) => self.divider.width() + 8.0,
            None => 0.0,
        };
        (self.width(), Self::PAD + 2.0 + divider)
    }

    /// From `left`, the middle of its left side; whether it was pressed.
    fn show(&self, ui: &Ui, left: egui::Pos2, channel: Uuid) -> bool {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let rect = Rect::from_min_size(left, vec2(self.width(), 0.0))
            .expand2(vec2(Self::PAD, BACK.line_px() / 2.0 + 4.0));
        let id = egui::Id::unique(("gelabber-post-back", channel));
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        crate::widgets::announce(&response, egui::Role::Link, &self.label);
        if response.hovered() {
            ui.painter().rect_filled(rect, corner(7.0), c.hover);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), rect, 7.0, &theme);
        }
        let color = if response.hovered() { c.text } else { c.muted };
        let icon = pos2(left.x, left.y - Self::ICON / 2.0);
        icons::paint(ui.painter(), Icon::Back, icon, Self::ICON, color);
        if let Some(name) = &self.name {
            let top = left.y - BACK.line_px() / 2.0;
            let at = pos2(left.x + Self::ICON + Self::PAD, top);
            name.paint_tinted(ui.painter(), at, Some(color));
            let after = pos2(left.x + self.width() + Self::PAD + 2.0, top);
            self.divider.paint(ui.painter(), after);
        }
        Tooltip::new(&self.label).on_hover(&response, Side::Below);
        response.clicked()
    }
}

/// The button of a post's menu.
pub fn menu_id(channel: Uuid) -> egui::Id {
    search_id(channel).with("post-menu")
}

/// The close button of a voice channel's chat where it takes the stage's
/// place: opening the chat hands it the focus.
pub fn close_id() -> egui::Id {
    egui::Id::unique("gelabber-voice-chat-close")
}

/// `MemberPanelToggle`: shows or hides the member list, in a channel's
/// header and in the overview's bar.
pub fn members_toggle(ui: &mut Ui, rect: Rect, id: egui::Id) -> egui::Response {
    let on = layout::members_visible(ui.ctx());
    let label = if on {
        texts::header_members_hide()
    } else {
        texts::header_members_show()
    };
    let toggle = header_icon(ui, rect, Icon::Users, 18.0, on, label, id);
    toggle.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if toggle.clicked() {
        layout::toggle_members(ui.ctx());
    }
    toggle
}

/// The DM's profile column (GEL-324), as the member list's toggle: its
/// name stays, its tooltip says what a click does.
fn profile_toggle(ui: &mut Ui, rect: Rect, id: egui::Id) {
    use gelabber_i18n::dms;
    let on = layout::profile_visible(ui.ctx());
    let tip = if on {
        dms::profile_hide()
    } else {
        dms::profile_show()
    };
    let toggle = header_icon(ui, rect, Icon::User, 18.0, on, tip, id);
    toggle.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, on, dms::profile_panel())
    });
    if toggle.clicked() {
        layout::toggle_profile(ui.ctx());
    }
}

/// The conversation's name, which opens its details.
fn name_button(ui: &Ui, rect: Rect, name: &str, channel: uuid::Uuid) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let id = egui::Id::unique(("gelabber-header-name", channel));
    let response = ui.interact(rect, id, Sense::click());
    crate::widgets::announce(&response, egui::Role::Button, name);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let (top, color) = (rect.top(), theme.c.text);
        crate::widgets::link::underline(ui.painter(), TITLE, top, rect.left(), rect.right(), color);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect.expand2(vec2(3.0, 0.0)), 5.0, &theme);
    }
    Tooltip::new(texts::details_title()).on_hover(&response, Side::Below);
    response
}

fn pins_button(ui: &mut Ui, rect: Rect, pins: PinsButton, id: egui::Id) -> egui::Response {
    let c = Theme::of(ui.ctx()).c;
    let button = header_icon(ui, rect, Icon::Pin, 16.0, pins.on, texts::pins_title(), id);
    if pins.unseen {
        // `.unread-dot`, 2 in from the corner, with a ring of the page's fill.
        let center = rect.right_top() + vec2(-6.0, 6.0);
        ui.painter().circle_filled(center, 6.0, c.bg);
        ui.painter().circle_filled(center, 4.0, c.accent);
    }
    let label = if pins.unseen {
        texts::pins_title_new()
    } else {
        texts::pins_title()
    };
    button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, pins.on, label));
    button
}

fn header_icon(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    size: f32,
    on: bool,
    tip: &str,
    id: egui::Id,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui.interact(rect, id, Sense::click());
    let lit = on || response.hovered();
    let fill = eased(
        ui.ctx(),
        id.with("fill"),
        lit,
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter().rect_filled(rect, corner(7.0), fill);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 7.0, &theme);
    }
    icons::paint_centered(
        ui.painter(),
        icon,
        rect,
        size,
        if lit { c.text } else { c.muted },
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !tip.is_empty() {
        Tooltip::new(tip).on_hover(&response, Side::Below);
    }
    response
}
