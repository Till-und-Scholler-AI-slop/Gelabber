//! The conversation header (chat.css `.lr-channel-header`,
//! MessagePane.tsx, ChannelPage.tsx, DmChannelPage.tsx): the title, the
//! search field with its Strg F hint, the bell and the member toggle.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, TextBuffer, Ui, Vec2, pos2, vec2};
use gelabber_i18n::chat as texts;

use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::layout;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Avatar, Presence, eased};

pub const HEIGHT: f32 = 52.0;
const TITLE: TextStyle = TextStyle::new(15.0, 650.0, 1.5).tracking(-0.1 / 15.0);
const SEARCH: TextStyle = TextStyle::new(13.0, 400.0, 1.5);

pub enum Title<'a> {
    Channel {
        name: &'a str,
        voice: bool,
        /// Limited to roles: a lock after the name.
        limited: bool,
    },
    Dm {
        name: &'a str,
        avatar: Option<&'a str>,
        presence: Presence,
        /// The account was deleted (GEL-291): no profile to open and no
        /// presence, only the name.
        deleted: bool,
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
    },
}

pub struct HeaderOut {
    pub search_changed: bool,
    pub search_focused: bool,
    /// The scope a shortcut asked for: the whole server or all DMs, or the
    /// open conversation alone.
    pub search_wide: Option<bool>,
    pub peer_clicked: bool,
    pub bell_clicked: bool,
    pub pins_clicked: bool,
    /// The close button of a voice channel's chat.
    pub close_clicked: bool,
    /// Where the title ends and the search field starts, and the middle
    /// line: room for the Live pill between them.
    pub title_right: f32,
    pub search_left: f32,
    /// The search field's frame.
    pub search_rect: Rect,
    pub mid: f32,
}

/// The button of the pin list (GEL-116).
#[derive(Clone, Copy)]
pub struct PinsButton {
    /// The list is open.
    pub on: bool,
    /// Someone pinned a message since the list was last opened.
    pub unseen: bool,
}

pub fn pins_id(channel: uuid::Uuid) -> egui::Id {
    search_id(channel).with("pins")
}

pub fn search_id(channel: uuid::Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-header-search", channel))
}

/// Draws the header at the top of `page`.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    page: Rect,
    channel: uuid::Uuid,
    title: Title,
    members_toggle: bool,
    muted: bool,
    pins: Option<PinsButton>,
    search: &mut String,
    images: &Images,
) -> HeaderOut {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let rect = Rect::from_min_size(page.min, vec2(page.width(), HEIGHT));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, c.bg);
    crate::widgets::rule_h(&painter, c.border, rect.x_range(), rect.bottom() - 1.0);
    let mid = rect.top() + (HEIGHT - 1.0) / 2.0;
    let mut out = HeaderOut {
        search_changed: false,
        search_focused: false,
        search_wide: None,
        peer_clicked: false,
        bell_clicked: false,
        pins_clicked: false,
        close_clicked: false,
        title_right: rect.left(),
        search_left: rect.right(),
        search_rect: Rect::NOTHING,
        mid,
    };
    // A chat beside the stage is as narrow as a phone
    // (`.voice-chat-column.is-column`): gap 6, the title at 16.
    let column = matches!(title, Title::VoiceChat { column: true, .. });
    let close = matches!(title, Title::VoiceChat { column: false, .. });
    let gap = if column { 6.0 } else { 10.0 };
    // Right side, from the end: the member toggle, the chat's close
    // button where it covers the stage (the stage's member toggle goes
    // with the stage, so the chat has one too), the bell, the pin list,
    // the search.
    let mut right = rect.right() - 12.0;
    let mut take = || {
        let r = Rect::from_min_size(pos2(right - 32.0, mid - 16.0), Vec2::splat(32.0));
        right -= 32.0 + gap;
        r
    };
    let toggle_rect = (members_toggle || close).then(&mut take);
    let close_rect = close.then(&mut take);
    let bell_rect = take();
    if let Some(pins) = pins {
        let button = pins_button(ui, take(), pins, pins_id(channel));
        out.pins_clicked = button.clicked();
    }

    // The title starts after the channel list's button (`HEADER_LEAD`).
    let lead = if column { -4.0 } else { layout::HEADER_LEAD };
    let max_title = right - 260.0 - 10.0 - rect.left() - lead - 20.0;
    // The search of the narrow column: a button, open over the name while
    // it is focused or filled.
    let id = search_id(channel);
    let focused = ui.memory(|m| m.has_focus(id));
    let wide = focused || !search.is_empty();
    // Over the stage beside the member list the page can be too narrow
    // for the name, "Chat" and the field: the search is the column's
    // button then, as the web's at that width (`chat.css`, max-width 800).
    let narrow = column
        || match title {
            Title::VoiceChat {
                name,
                column: false,
            } => {
                let need = Block::single(ui, name, TITLE, c.text).width()
                    + 8.0
                    + Block::single(ui, texts::voice_chat_title(), crate::text::UI, c.muted)
                        .width();
                rect.left() + lead + 20.0 + 26.0 + need + 10.0 > right - 200.0
            }
            _ => false,
        };
    // NotificationBell's aria-label: "#allgemein", the voice channel or
    // the person.
    let bell_name = match &title {
        Title::Channel { name, .. } => texts::header_bell_label(&format!("#{name}"), muted),
        Title::Dm { name, .. } | Title::VoiceChat { name, .. } => {
            texts::header_bell_label(name, muted)
        }
    };
    match title {
        Title::Channel {
            name,
            voice,
            limited,
        } => {
            let x = rect.left() + lead + 20.0;
            icons::paint(
                ui.painter(),
                if voice { Icon::Speaker } else { Icon::Hash },
                pos2(x, mid - 9.0),
                18.0,
                c.muted,
            );
            // `.lr-channel-title-lock` keeps its 14 and the 10 gap.
            let lock_room = if limited { 10.0 + 14.0 } else { 0.0 };
            let mut job =
                crate::text::job(name, TITLE, c.text, Some((max_title - lock_room).max(40.0)));
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let block = Block::new(ui, job, TITLE);
            block.paint(ui.painter(), pos2(x + 28.0, mid - TITLE.line_px() / 2.0));
            out.title_right = x + 28.0 + block.width();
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
            name,
            avatar,
            presence,
            deleted,
        } => {
            let mut job = crate::text::job(name, TITLE, c.text, Some(max_title.max(40.0)));
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let block = Block::new(ui, job, TITLE);
            let button = Rect::from_min_size(
                pos2(rect.left() + lead + 14.0, mid - 20.0),
                vec2(6.0 + 32.0 + 10.0 + block.width() + 6.0, 40.0),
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
            let avatar_rect =
                Rect::from_min_size(pos2(button.left() + 6.0, mid - 16.0), Vec2::splat(32.0));
            Avatar::new(name)
                .image(avatar, images)
                .presence((!deleted).then_some(presence))
                .paint(ui, avatar_rect);
            block.paint(
                ui.painter(),
                pos2(avatar_rect.right() + 10.0, mid - TITLE.line_px() / 2.0),
            );
            if !deleted {
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                Tooltip::new(&texts::header_profile_of(name)).on_hover(&response, Side::Below);
                out.peer_clicked = response.clicked();
            }
        }
        // Narrow, the open search covers the name, as in the column.
        Title::VoiceChat { column: false, .. } if narrow && wide => {
            let x = rect.left() + lead + 20.0;
            icons::paint(
                ui.painter(),
                Icon::Speaker,
                pos2(x, mid - 9.0),
                18.0,
                c.muted,
            );
            out.title_right = x + 18.0;
        }
        // In the stage's place it names the channel as the stage's header
        // did, with "Chat" after it (`.voice-chat-title.is-named`).
        Title::VoiceChat {
            name,
            column: false,
        } => {
            let x = rect.left() + lead + 20.0;
            icons::paint(
                ui.painter(),
                Icon::Speaker,
                pos2(x, mid - 9.0),
                18.0,
                c.muted,
            );
            let chat = Block::single(ui, texts::voice_chat_title(), crate::text::UI, c.muted);
            // Beside the field, or beside its button where that is narrow.
            let room = if narrow {
                right - 34.0 - 10.0 - x - 26.0
            } else {
                max_title
            };
            let mut job = crate::text::job(
                name,
                TITLE,
                c.text,
                Some((room - 8.0 - chat.width()).max(40.0)),
            );
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let block = Block::new(ui, job, TITLE);
            block.paint(ui.painter(), pos2(x + 26.0, mid - TITLE.line_px() / 2.0));
            let after = x + 26.0 + block.width() + 8.0;
            chat.paint(
                ui.painter(),
                pos2(after, mid - crate::text::UI.line_px() / 2.0),
            );
            out.title_right = after + chat.width();
            // The web's `h2`: the channel's name, then "Chat".
            let title = Rect::from_min_max(
                pos2(x, mid - TITLE.line_px() / 2.0),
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
        Title::VoiceChat { .. } => {
            let x = rect.left() + lead + 20.0;
            icons::paint(
                ui.painter(),
                Icon::ChatLines,
                pos2(x, mid - 9.0),
                18.0,
                c.muted,
            );
            out.title_right = x + 18.0;
            if !(column && wide) {
                let block = Block::single(ui, texts::voice_chat_title(), TITLE, c.text);
                block.paint(ui.painter(), pos2(x + 26.0, mid - TITLE.line_px() / 2.0));
                out.title_right = x + 26.0 + block.width();
            }
        }
    }

    // The search field: 200 wide, 260 while focused or filled. Where it is
    // narrow 34, and up to the title's icon while in use.
    let width = if narrow {
        if wide {
            right - (rect.left() + lead + 20.0 + 18.0 + gap)
        } else {
            34.0
        }
    } else {
        ui.ctx()
            .animate_value_with_time(id.with("width"), if wide { 260.0 } else { 200.0 }, 0.1)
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
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if focused {
        crate::widgets::field_focus_ring(ui.painter(), field, f.radius, border);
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
    let command = egui::Modifiers::COMMAND;
    out.search_wide = ui.input_mut(|i| {
        if i.consume_key(command | egui::Modifiers::SHIFT, egui::Key::F) {
            Some(true)
        } else {
            i.consume_key(command, egui::Key::F).then_some(false)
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
            ui,
            out,
            id,
            bell_rect,
            toggle_rect,
            close_rect,
            muted,
            &bell_name,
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
        ui,
        out,
        id,
        bell_rect,
        toggle_rect,
        close_rect,
        muted,
        &bell_name,
    )
}

/// The bell and the buttons at the end (`.lr-header-icon`): the close
/// button of a voice channel's chat, and the member toggle.
#[allow(clippy::too_many_arguments)]
fn finish(
    ui: &mut Ui,
    mut out: HeaderOut,
    id: egui::Id,
    bell_rect: Rect,
    toggle_rect: Option<Rect>,
    close_rect: Option<Rect>,
    muted: bool,
    bell_name: &str,
) -> HeaderOut {
    let bell = header_icon(
        ui,
        bell_rect,
        if muted { Icon::BellOff } else { Icon::Bell },
        16.0,
        false,
        if muted {
            texts::header_bell_title_muted()
        } else {
            texts::header_bell_title()
        },
        id.with("bell"),
    );
    bell.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, bell_name));
    out.bell_clicked = bell.clicked();
    if let Some(r) = close_rect {
        let label = texts::voice_chat_close();
        let button = header_icon(ui, r, Icon::Close, 18.0, false, label, close_id());
        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        out.close_clicked = button.clicked();
    }
    if let Some(r) = toggle_rect {
        self::members_toggle(ui, r, id.with("members"));
    }
    out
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
    label: &str,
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
    Tooltip::new(label).on_hover(&response, Side::Below);
    response
}
