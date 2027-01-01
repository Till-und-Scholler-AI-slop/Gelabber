//! The conversation header (chat.css `.lr-channel-header`,
//! MessagePane.tsx, ChannelPage.tsx, DmChannelPage.tsx): the title, then
//! calling, looking up and the member toggle, or in a DM the profile's.

use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::ChannelKind;
use gelabber_i18n::{chat as texts, forums};
use uuid::Uuid;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::layout;
use crate::screens::shell::common::channel_icon;
use crate::screens::shell::overlays::shortcut_sheet;
use crate::screens::shell::row_menu;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Avatar, Badge, Presence, eased};

pub const HEIGHT: f32 = 52.0;
const TITLE: TextStyle = crate::text::TITLE_SM;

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
        /// Beside the stage: no room for the channel list's button, and the
        /// stage's header closes the chat. In the stage's place it has its
        /// own close button.
        column: bool,
        /// A server's, with a member list; not a conversation's (GEL-322).
        members: bool,
    },
    /// A post (GEL-272): the way back to its forum, then its title.
    Post {
        name: &'a str,
        forum: &'a str,
        closed: bool,
        /// How far the title stands here: the page has it large at its top.
        shown: f32,
    },
}

#[derive(Default)]
pub struct HeaderOut {
    pub peer_clicked: bool,
    /// "Anrufen" (GEL-322).
    pub call_clicked: bool,
    pub lookup_clicked: bool,
    /// The close button of a voice channel's chat.
    pub close_clicked: bool,
    /// The way back from a post.
    pub back_clicked: bool,
    /// The conversation's name, which opens its menu, and whether it was
    /// pressed.
    pub name: Option<(Rect, bool)>,
    /// Where the title ends and the buttons start, and the middle line:
    /// room for the topic between them.
    pub title_right: f32,
    pub buttons_left: f32,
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

/// The buttons for the whole conversation.
#[derive(Clone, Copy)]
pub struct Buttons {
    /// The look-up is open.
    pub lookup: bool,
    /// Someone pinned a message since the pins were last looked at
    /// (GEL-116).
    pub unseen_pins: bool,
    /// "Anrufen" is offered (GEL-322).
    pub call: bool,
}

pub fn lookup_id(channel: uuid::Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-header-lookup", channel))
}

fn call_id(channel: uuid::Uuid) -> egui::Id {
    lookup_id(channel).with("call")
}

/// The conversation's name, which opens its menu.
pub fn name_id(channel: uuid::Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-header-name", channel))
}

/// The arrow after the name, with its gap.
pub const CHEVRON: f32 = 4.0 + 16.0;
/// The lock after the name of a limited channel, with its gap.
const LOCK_ROOM: f32 = 10.0 + 14.0;
/// With less room than this the name is left out, rather than run under
/// the buttons (a narrow window at a large text size, GEL-259).
const NAME_FLOOR: f32 = 24.0;
/// A page narrower than this sets its buttons 6 apart, as the column does:
/// the smallest window at 150 % keeps them all beside the channel list's
/// button.
const TIGHT_BELOW: f32 = 300.0;
/// Narrower, a post's title keeps the room from its tags; and narrower
/// still, the forum's name is left to the forum (forums.css).
pub const POST_ROOMY: f32 = 900.0;
const POST_TIGHT: f32 = 600.0;
const BACK: TextStyle = crate::text::BODY;

/// The strip of a header at the top of `page`: its middle line.
fn strip(ui: &Ui, page: Rect) -> f32 {
    let c = Theme::of(ui.ctx()).c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEIGHT));
    let painter = ui.painter_at(rect);
    crate::gradient::paint_page(&painter, rect);
    crate::widgets::rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    rect.top() + (HEIGHT - 1.0) / 2.0
}

/// A channel's header with its name alone: nothing of the channel is there
/// yet.
pub fn plain(ui: &Ui, page: Rect, name: &str, kind: ChannelKind) {
    let c = Theme::of(ui.ctx()).c;
    let mid = strip(ui, page);
    let left = page.left() + layout::HEADER_LEAD + 20.0;
    let icon = channel_icon(kind);
    icons::paint(ui.painter(), icon, pos2(left, mid - 9.0), 18.0, c.muted);
    let left = left + 18.0 + 10.0;
    let name = crate::text::line(ui, name, TITLE, c.text, page.right() - 12.0 - left);
    name.paint(ui.painter(), pos2(left, mid - TITLE.line_px() / 2.0));
}

/// Draws the header at the top of `page`.
pub fn show(
    ui: &mut Ui,
    page: Rect,
    channel: uuid::Uuid,
    title: Title,
    toggle: Option<Toggle>,
    buttons: Buttons,
    images: &Images,
) -> HeaderOut {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEIGHT));
    let mid = strip(ui, page);
    let mut out = HeaderOut {
        title_right: rect.left(),
        mid,
        ..HeaderOut::default()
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
    // with the stage, so the chat has one too), the look-up, the call.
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
    let close = close.then(|| take(32.0));
    let lookup = take(32.0);
    let call = buttons.call.then(|| take(32.0));
    let ends = Ends {
        call,
        lookup,
        close,
        toggle,
    };
    out.buttons_left = right + gap;

    // The title starts after the channel list's button (`HEADER_LEAD`).
    let lead = if column { -4.0 } else { layout::HEADER_LEAD };
    let back = match title {
        Title::Post { forum, .. } => Some(Back::new(ui, forum, rect.width() >= POST_TIGHT)),
        _ => None,
    };
    let closed_badge = match title {
        Title::Post { closed: true, .. } => {
            let style = crate::text::TIME.weight(500.0);
            Block::single(ui, forums::card_closed(), style, c.muted).width() + 12.0 + 10.0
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
    let chat = Block::single(ui, texts::voice_chat_title(), crate::text::UI, c.muted);
    let name_room = right - name_left - CHEVRON;
    let name_block = |name: &str, room: f32| {
        let mut job = crate::text::job(name, TITLE, c.text, Some(room));
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        Block::new(ui, job, TITLE)
    };
    let name_top = mid - TITLE.line_px() / 2.0;
    out.title_right = icon_left + icon;
    // The name as shown, which opens the menu.
    let mut name_shown = None;
    let glyph = match title {
        Title::Channel { kind, .. } => Some(channel_icon(kind)),
        Title::VoiceChat { column: false, .. } => Some(Icon::Speaker),
        Title::VoiceChat { .. } => Some(Icon::ChatLines),
        Title::Dm { .. } | Title::Group { .. } | Title::Post { .. } => None,
    };
    // The glyph only where it stays clear of the buttons.
    let glyph = glyph.filter(|_| icon_left + icon <= right);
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
            if name_room - if limited { LOCK_ROOM } else { 0.0 } >= NAME_FLOOR =>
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
            let block = (name_room >= NAME_FLOOR).then(|| name_block(name, name_room));
            // The name opens the menu, the avatar alone the profile.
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
            ui.painter()
                .rect_filled(button, corner(theme.radius.sm), fill);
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
            let block = (name_room >= NAME_FLOOR).then(|| name_block(name, name_room));
            // As a DM's: the name opens the menu, the avatars the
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
            ui.painter()
                .rect_filled(button, corner(theme.radius.sm), fill);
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
        } if name_room - 8.0 - chat.width() >= NAME_FLOOR => {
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
        Title::VoiceChat { column: true, .. } => {
            let title = texts::voice_chat_title();
            let block = Block::single(ui, title, TITLE, c.text);
            block.paint(ui.painter(), pos2(name_left, name_top));
            out.title_right = name_left + block.width();
            name_shown = Some((title, block.width()));
        }
        Title::Post {
            name,
            closed,
            shown,
            ..
        } if shown > 0.0 && name_room - closed_badge >= NAME_FLOOR => {
            let block = name_block(name, name_room - closed_badge);
            let ink = c.text.gamma_multiply(shown);
            block.paint_tinted(ui.painter(), pos2(name_left, name_top), Some(ink));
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
        let titled = match title {
            Title::Post { shown, .. } => shown,
            _ => 1.0,
        };
        out.back_clicked = back.show(ui, pos2(icon_left, mid), channel, titled);
    }
    if let Some((name, _)) = name_shown {
        let end = out.title_right + CHEVRON;
        let rect = Rect::from_min_max(
            pos2(name_left - 6.0, mid - 16.0),
            pos2(end + 4.0, mid + 16.0),
        );
        let arrow = pos2(end - 16.0, mid - 8.0);
        let button = name_button(ui, rect, arrow, name, name_id(channel));
        out.name = Some((rect, button.clicked()));
        out.title_right = end;
    }

    finish(ui, out, channel, buttons, ends)
}

/// The buttons at the end (`.lr-header-icon`) and their places, from left to
/// right.
struct Ends {
    call: Option<Rect>,
    lookup: Rect,
    /// The close button of a voice channel's chat.
    close: Option<Rect>,
    toggle: Option<(Toggle, Rect)>,
}

/// Draws them last, so Tab goes from the name to them.
fn finish(
    ui: &mut Ui,
    mut out: HeaderOut,
    channel: uuid::Uuid,
    buttons: Buttons,
    ends: Ends,
) -> HeaderOut {
    let id = lookup_id(channel);
    if let Some(r) = ends.call {
        let label = gelabber_i18n::voice::call_start();
        let button = header_icon(ui, r, Icon::Phone, 16.0, false, label, call_id(channel));
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        out.call_clicked = button.clicked();
    }
    out.lookup_clicked = lookup_button(ui, ends.lookup, buttons, id).clicked();
    if let Some(r) = ends.close {
        let label = texts::voice_chat_close();
        let button = header_icon(ui, r, Icon::Close, 18.0, false, label, close_id());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        out.close_clicked = button.clicked();
    }
    match ends.toggle {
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
    /// `titled`: how much of the title after it shows, and so of the "›".
    fn show(&self, ui: &Ui, left: egui::Pos2, channel: Uuid, titled: f32) -> bool {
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
            ui.painter()
                .rect_filled(rect, corner(theme.radius.sm), c.hover);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), rect, theme.radius.sm, &theme);
        }
        let color = if response.hovered() { c.text } else { c.muted };
        let icon = pos2(left.x, left.y - Self::ICON / 2.0);
        icons::paint(ui.painter(), Icon::Back, icon, Self::ICON, color);
        if let Some(name) = &self.name {
            let top = left.y - BACK.line_px() / 2.0;
            let at = pos2(left.x + Self::ICON + Self::PAD, top);
            name.paint_tinted(ui.painter(), at, Some(color));
            let after = pos2(left.x + self.width() + Self::PAD + 2.0, top);
            let ink = c.muted.gamma_multiply(titled);
            self.divider.paint_tinted(ui.painter(), after, Some(ink));
        }
        Tooltip::new(&self.label).on_hover(&response, Side::Below);
        response.clicked()
    }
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

/// The conversation's name with the arrow behind it: everything that
/// belongs to the conversation is in its menu. `arrow`: its top left.
pub fn name_button(
    ui: &Ui,
    rect: Rect,
    arrow: egui::Pos2,
    name: &str,
    id: egui::Id,
) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let open = row_menu::is_open_from(ui.ctx(), id);
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    crate::widgets::announce(&response, egui::Role::Button, name);
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_expanded(open));
    let lit = open || response.hovered();
    let ink = eased(ui.ctx(), id.with("arrow"), lit, c.muted, c.text);
    icons::paint(ui.painter(), Icon::Chevron, arrow, 16.0, ink);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
    }
    response
}

/// What the conversation holds (GEL-148), with a dot while a pin is new.
fn lookup_button(ui: &mut Ui, rect: Rect, buttons: Buttons, id: egui::Id) -> egui::Response {
    let c = Theme::of(ui.ctx()).c;
    let label = if buttons.unseen_pins {
        texts::details_title_new()
    } else {
        texts::details_title()
    };
    let tip = shortcut_sheet::tip(label, shortcut_sheet::Row::Search);
    let button = header_icon(ui, rect, Icon::Search, 18.0, buttons.lookup, &tip, id);
    if buttons.unseen_pins {
        // `.unread-dot`, 2 in from the corner, with a ring of the page's fill.
        let center = rect.right_top() + vec2(-6.0, 6.0);
        ui.painter().circle_filled(center, 6.0, c.bg);
        ui.painter().circle_filled(center, 4.0, c.accent);
    }
    button.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, buttons.lookup, label)
    });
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
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.sm, &theme);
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
