//! The member panel beside channels and the overview
//! (components/MemberPanel.tsx, index.css `.member-panel`): the roles
//! shown apart, then Online, Abwesend and Offline groups with counts, one
//! row per member with presence, name in their style (GEL-82), server tag
//! (GEL-98), the owner's crown, status line, voice line and voice state icons. In a limited
//! channel only who sees it, under "Zugriff: {summary}" (GEL-99).

use egui::{Id, PointerButton, Rect, Sense, Ui, Vec2, pos2};
use gelabber_client::store::MemberHeading;
use gelabber_client::{NameStyle, PresenceStatus};
use gelabber_i18n::{members, roles};
use uuid::Uuid;

use super::access::List;
use super::common::{self, baseline_top, line, paint_mid};
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::screens::voice;
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block, TextStyle};
use crate::theme::Theme;
use crate::theme::layout::ListSizes;
use crate::widgets::{AvatarFrame, IconButton, edge_v, framed, hairline_h};

struct Entry {
    id: Uuid,
    presence: PresenceStatus,
    /// How the name is drawn: their roles' colour and icon, their font
    /// (GEL-82).
    style: NameStyle,
    owner: bool,
    /// The account's name: the avatar's initials and the person menu.
    name: String,
    /// The name shown ([`gelabber_client::State::shown`]): the viewer's
    /// nickname for them (GEL-313), their nickname in the server (GEL-91),
    /// else `name`.
    shown: String,
    username: String,
    avatar: Option<String>,
    /// Around the avatar (GEL-335).
    frame: Option<AvatarFrame>,
    status: Option<String>,
    voice: Option<(String, bool, bool)>,
    live: bool,
    /// The end of the member's timeout (GEL-113): the clock after the name.
    timeout: Option<chrono::DateTime<chrono::Utc>>,
    /// Deactivated by its owner (GEL-287): " · Deaktiviert" after the name.
    deactivated: bool,
    /// A bot (GEL-292): no presence, "Bot" after the name.
    bot: bool,
}

impl Entry {
    /// The line under the name and status: "Live in …" or the voice
    /// channel's name (MemberPanel's `<small>`).
    fn voice_line(&self) -> Option<String> {
        let channel = self.voice.as_ref().map(|(n, _, _)| n.as_str());
        if self.live {
            return Some(match channel {
                Some(n) => members::row_live_in(if n.is_empty() {
                    members::row_a_voice_channel()
                } else {
                    n
                }),
                None => members::row_live().to_owned(),
            });
        }
        channel.map(|n| {
            if n.is_empty() {
                members::row_in_voice().to_owned()
            } else {
                n.to_owned()
            }
        })
    }
}

/// The row's text column at its width: the voice line wraps there
/// (`.member-description > small`, `overflow-wrap: anywhere`) and the row
/// grows with it, as the web list measures its rows (GEL-63).
struct RowText {
    voice: Option<Block>,
    /// Name, status line and voice line together.
    lines_h: f32,
}

impl RowText {
    fn new(ui: &Ui, e: &Entry, width: f32, color: egui::Color32) -> Self {
        let voice = e
            .voice_line()
            .map(|line| Block::wrapped(ui, &line, TextStyle::new(11.0, 400.0, 1.4), color, width));
        let mut lines_h = 21.0;
        if e.status.is_some() {
            lines_h += 2.0 + 18.0;
        }
        if let Some(voice) = &voice {
            lines_h += 3.0 + voice.height();
        }
        Self { voice, lines_h }
    }

    /// The row: the padding above and below the lines, at least the button.
    fn row_h(&self, sizes: ListSizes) -> f32 {
        f32::max(self.lines_h + 2.0 * sizes.member_pad, sizes.member)
    }
}

/// The text column's width in a list `list_w` wide: the list's 10px
/// padding, then avatar (6 + 32 + 10) on the left and the 22px voice
/// state column (10 + 22 + 6) on the right.
fn text_width(list_w: f32) -> f32 {
    list_w - 2.0 * 10.0 - (6.0 + 32.0 + 10.0) - (10.0 + 22.0 + 6.0)
}

/// The panel of `server`, on `channel`'s page or (`None`) the overview.
pub fn show(ui: &mut Ui, app: &mut AppCtx, rect: Rect, server: Uuid, channel: Option<Uuid>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let painter = ui.painter().clone();
    crate::gradient::paint_sidebar(&painter, rect);
    edge_v(&painter, &theme, rect.left(), rect.top()..=rect.bottom());
    let own_seat = crate::screens::voice::session::own_seat(app, server);
    let now = app.client.http().server_now();
    let data = app.client.with_state(|s| {
        let detail = s.detail(server)?;
        let me = s.me();
        let names = |channel: Uuid| {
            detail
                .channels
                .iter()
                .find(|c| c.id == channel)
                .map(|c| c.name().to_owned())
        };
        // On a channel only who sees it (GEL-103: not who lacks
        // `view_channels`), and a limited one says what it is limited to.
        let shown = channel.and_then(|id| detail.channels.iter().find(|c| c.id == id));
        let access = shown.and_then(|c| List::See.of(c));
        let header = access.as_ref().map(|_| {
            let summary =
                super::access::summary(List::See, &access, &detail.roles, &detail.members);
            gelabber_i18n::servers::channel_access_header(&summary)
        });
        let groups: Vec<(String, Vec<Entry>)> = s
            .member_groups(server)
            .into_iter()
            .map(|mut group| {
                if shown.is_some() {
                    group
                        .members
                        .retain(|(m, _)| super::access::sees(detail, m, &access));
                }
                group
            })
            .filter(|group| !group.members.is_empty())
            .map(|group| {
                let label = match group.heading {
                    MemberHeading::Role(role) => role.name.clone(),
                    MemberHeading::Bots => members::bots().to_owned(),
                    MemberHeading::Presence(PresenceStatus::Idle) => {
                        members::card_away().to_owned()
                    }
                    MemberHeading::Presence(PresenceStatus::Offline) => {
                        gelabber_i18n::common::offline().to_owned()
                    }
                    // Do not disturb is grouped with Online (`presenceGroup`).
                    MemberHeading::Presence(PresenceStatus::Online | PresenceStatus::Dnd) => {
                        gelabber_i18n::common::online().to_owned()
                    }
                };
                let entries = group
                    .members
                    .into_iter()
                    .map(|(m, presence)| {
                        let own = me.filter(|u| u.id == m.user_id);
                        let occupant = if own.is_some() {
                            own_seat
                        } else {
                            s.voice
                                .get(&server)
                                .and_then(|r| r.get(&m.user_id))
                                .map(|o| (o.channel_id, o.muted, o.deafened))
                        };
                        let live = s
                            .live
                            .get(&server)
                            .is_some_and(|l| l.values().any(|users| users.contains(&m.user_id)));
                        // My own row has my name and picture as I last set
                        // them.
                        let name = own.map_or_else(|| m.name.clone(), |u| u.name.clone());
                        let avatar =
                            own.map_or_else(|| m.avatar_url.clone(), |u| u.avatar_url.clone());
                        let shown = match own {
                            Some(_) => s.shown(Some(server), m.user_id, &name, avatar.as_deref()),
                            None => s.shown_member(m),
                        };
                        let style = match own {
                            Some(u) => NameStyle::member(
                                &gelabber_client::Member {
                                    // The tag comes with the member row.
                                    style: gelabber_client::PersonStyle {
                                        tag: m.style.tag.clone(),
                                        ..u.style.clone()
                                    },
                                    ..m.clone()
                                },
                                detail,
                            ),
                            None => NameStyle::member(m, detail),
                        };
                        Entry {
                            id: m.user_id,
                            presence,
                            style,
                            owner: m.user_id == detail.server.owner_id
                                || m.role == gelabber_client::Role::Owner,
                            shown: shown.name.to_owned(),
                            avatar: shown.avatar_url.map(str::to_owned),
                            frame: match own {
                                Some(u) => AvatarFrame::of(
                                    u.avatar_decoration.as_deref(),
                                    u.accent_color.as_deref(),
                                ),
                                None => AvatarFrame::of(
                                    m.avatar_decoration.as_deref(),
                                    m.accent_color.as_deref(),
                                ),
                            },
                            name,
                            username: own
                                .map_or_else(|| m.username.clone(), |u| u.username.clone()),
                            status: own.map_or_else(
                                || {
                                    gelabber_client::status_line(
                                        m.status_emoji.as_deref(),
                                        m.status_text.as_deref(),
                                    )
                                },
                                |u| u.status_at(now),
                            ),
                            voice: occupant.map(|(ch, muted, deaf)| {
                                (names(ch).unwrap_or_default(), muted, deaf)
                            }),
                            live,
                            timeout: crate::timeout::active(ui.ctx(), m.timeout_until, now),
                            deactivated: m.deactivated,
                            bot: m.bot,
                        }
                    })
                    .collect();
                (label, entries)
            })
            .collect();
        let count = if access.is_some() {
            groups.iter().map(|(_, entries)| entries.len()).sum()
        } else {
            detail.members.len()
        };
        Some((count, groups, me.map(|m| m.id), header))
    });
    let Some((count, groups, me, header)) = data else {
        return;
    };

    // Heading: "Mitglieder" and the count.
    let title = Block::single(
        ui,
        members::panel_title(),
        TextStyle::new(15.0, 650.0, 1.5).tracking(-0.2 / 15.0),
        c.text,
    );
    paint_mid(
        &painter,
        &title,
        rect.left() + 1.0 + 16.0,
        rect.top() + 25.5,
    );
    let n = Block::single(
        ui,
        &count.to_string(),
        TextStyle::new(12.0, 400.0, 1.5),
        c.muted,
    );
    // Beside the call one is in, more people come in from here.
    let call = channel.map(|channel| (server, channel));
    let inside = call.is_some() && app.call.with_state(voice::session::joined) == call;
    let mut end = rect.right() - 16.0;
    if let Some((server, channel)) = call.filter(|_| inside) {
        let at = Rect::from_center_size(pos2(end - 12.0, rect.top() + 25.5), Vec2::splat(32.0));
        let label = gelabber_i18n::voice::ring_open();
        if ui.add(IconButton::new(Icon::Plus, label).at(at)).clicked() {
            voice::ring::open(ui.ctx(), app, server, channel);
        }
        end = at.left() - 4.0;
    }
    paint_mid(&painter, &n, end - n.width(), rect.top() + 25.5);
    hairline_h(
        &painter,
        &theme,
        rect.left() + 1.0..=rect.right(),
        rect.top() + 51.0,
    );

    let list = Rect::from_min_max(pos2(rect.left() + 1.0, rect.top() + 52.0), rect.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    let sizes = crate::screens::settings::prefs::list_sizes(ui.ctx());
    let heading_style = TextStyle::new(11.0, 650.0, 1.5).tracking(0.6 / 11.0);
    let texts: Vec<Vec<RowText>> = groups
        .iter()
        .map(|(_, entries)| {
            entries
                .iter()
                .map(|e| RowText::new(&child, e, text_width(list.width()), c.muted))
                .collect()
        })
        .collect();
    // "Zugriff: {summary}" with the lock, wrapped, 14 above the groups.
    let header = header.map(|h| {
        let w = list.width() - 2.0 * 10.0 - 6.0 - 14.0 - 6.0;
        let block = Block::wrapped(&child, &h, text::META, c.muted, w);
        (h, block)
    });
    let header_h = header.as_ref().map_or(0.0, |(_, b)| 14.0 + b.height());
    let content_h: f32 = header_h
        + 14.0
        + texts
            .iter()
            .map(|t| {
                8.0 + 16.5
                    + 6.0
                    + t.iter()
                        .map(|x| x.row_h(sizes) + sizes.row_gap)
                        .sum::<f32>()
            })
            .sum::<f32>()
        + (2.0 + sizes.group_gap) * groups.len().saturating_sub(1) as f32
        + 16.0;
    egui::ScrollArea::vertical()
        .id_salt(("members-scroll", server))
        .max_height(list.height())
        .auto_shrink([false, false])
        .show(&mut child, |ui| {
            let (area, _) =
                ui.allocate_exact_size(Vec2::new(list.width(), content_h), egui::Sense::hover());
            let left = area.left() + 10.0;
            let right = area.right() - 10.0;
            let mut y = area.top() + 14.0;
            if let Some((h, block)) = &header {
                let at = Rect::from_min_size(
                    pos2(left + 6.0, y),
                    Vec2::new(right - left - 6.0, block.height()),
                );
                let lock_top = y + (text::META.line_px() - 14.0) / 2.0;
                icons::paint(
                    ui.painter(),
                    Icon::Lock,
                    pos2(at.left(), lock_top),
                    14.0,
                    c.muted,
                );
                block.paint(ui.painter(), pos2(at.left() + 14.0 + 6.0, y));
                let mark = ui.interact(
                    at,
                    Id::unique(("member-access", server)),
                    egui::Sense::hover(),
                );
                crate::widgets::announce(&mark, egui::Role::Label, h);
                y += block.height() + 14.0;
            }
            for (gi, (label, entries)) in groups.iter().enumerate() {
                y += if gi == 0 { 8.0 } else { sizes.group_gap };
                let heading = Block::single(
                    ui,
                    &format!("{} — {}", label, entries.len()).to_uppercase(),
                    heading_style,
                    c.muted,
                );
                heading.paint(ui.painter(), pos2(left + 6.0, y));
                y += 16.5 + 6.0;
                for (e, text) in entries.iter().zip(&texts[gi]) {
                    let offline = e.presence == PresenceStatus::Offline && !e.bot;
                    let mut label = if e.owner {
                        members::row_owner_profile_label(&e.shown)
                    } else {
                        members::row_profile_label(&e.shown)
                    };
                    if e.bot {
                        label = bot_label::spoken(&label, true).into_owned();
                    }
                    if let Some(tag) = &e.style.tag {
                        label = format!("{label}, {}", members::tag_label(&tag.text));
                    }
                    if e.deactivated {
                        label = format!("{label}, {}", members::deactivated());
                    }
                    let h = text.row_h(sizes);
                    let row = Rect::from_min_size(pos2(left, y), Vec2::new(right - left, h));
                    y += h + sizes.row_gap;
                    let response = common::click(ui, row, Id::unique(("member-row", server, e.id)));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone())
                    });
                    if response.clicked() {
                        super::overlays::open_member(ui.ctx(), server, e.id);
                    }
                    // The person menu (GEL-313).
                    if response.secondary_clicked() || super::row_menu::menu_key(ui, &response) {
                        let person = super::person_menu::Person::new(
                            e.id,
                            e.name.clone(),
                            super::person_menu::Surface::MemberList,
                        )
                        .in_server(Some(server));
                        let owner = super::row_menu::Owner::Person(Box::new(person));
                        super::row_menu::open(ui.ctx(), owner, row, Some(response.id));
                    }
                    // A row out of view keeps its place in the Tab order and
                    // its focus, but is neither laid out nor painted.
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let response = response.on_hover_text(format!("{label} · @{}", e.username));
                    let under = if response.hovered() {
                        common::fill(ui.painter(), row, theme.radius.sm, c.hover);
                        c.hover
                    } else {
                        c.panel
                    };
                    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                        crate::widgets::focus_ring(ui.painter(), row, theme.radius.sm, &theme);
                    }
                    let avatar = Rect::from_min_size(
                        pos2(row.left() + 6.0, row.center().y - 16.0),
                        Vec2::splat(32.0),
                    );
                    let opacity = if offline { 0.55 } else { 1.0 };
                    let frame = e.frame.map(|f| f.faded(opacity));
                    framed(ui, avatar, frame, c.bg, || {
                        common::avatar(
                            ui,
                            app.images,
                            avatar,
                            Some(e.id),
                            &e.name,
                            e.avatar.as_deref(),
                            13.0,
                            opacity,
                            under,
                        );
                    });
                    if !e.bot {
                        common::presence_dot(
                            ui.painter(),
                            &theme,
                            avatar,
                            common::presence(e.presence),
                        );
                    }
                    let text_left = avatar.right() + 10.0;
                    let text_right = row.right() - 6.0 - 22.0 - 10.0;
                    let mut ty = row.center().y - text.lines_h / 2.0;
                    // Offline names keep the font, not the colour (GEL-82).
                    let styled = crate::name::Name::new(
                        ui,
                        &if offline {
                            e.style.clone().offline()
                        } else {
                            e.style.clone()
                        },
                        text::BODY.weight(600.0),
                    );
                    let own = me == Some(e.id);
                    let small_style = TextStyle::new(11.0, 400.0, 1.5);
                    // " · Du", " · Deaktiviert" in the name's line.
                    let marks: String = [
                        own.then(members::row_you),
                        e.deactivated.then(members::deactivated),
                    ]
                    .into_iter()
                    .flatten()
                    .map(|mark| format!(" · {mark}"))
                    .collect();
                    let du = (!marks.is_empty())
                        .then(|| Block::single(ui, &marks, small_style, c.muted));
                    let du_w = du.as_ref().map_or(0.0, Block::width);
                    // `.member-owner`: 4px gap, 14px.
                    let marks_w = styled.marks_width();
                    let bot = BotLabel::of(ui, e.bot);
                    let bot_w = bot_label::width(bot.as_ref());
                    let tag = e.style.tag.as_ref().map(|t| Chip::new(ui, t, chip::LINE));
                    let tag_w = tag.as_ref().map_or(0.0, |t| 6.0 + t.width());
                    let crown_w = if e.owner { 4.0 + 14.0 } else { 0.0 };
                    let clock_w = if e.timeout.is_some() { 4.0 + 14.0 } else { 0.0 };
                    let name = styled.line(
                        ui,
                        &e.shown,
                        if offline { c.muted } else { c.text },
                        text_right - text_left - du_w - marks_w - bot_w - tag_w - crown_w - clock_w,
                    );
                    name.paint(ui.painter(), pos2(text_left, ty));
                    let mut nx = text_left + name.width();
                    let mid = ty + 21.0 / 2.0;
                    nx += styled.paint_marks(ui, Id::unique(("member-name", e.id)), nx, mid);
                    if let Some(bot) = &bot {
                        bot.paint(ui, pos2(nx, mid));
                        nx += bot_w;
                    }
                    if let Some(tag) = tag {
                        // Hover only: a click there is the row's, whose
                        // label names the tag, and opens the listing in
                        // place of the profile.
                        let id = Id::unique(("member-tag", server, e.id));
                        let chip = tag.show(ui, id, pos2(nx + 6.0, mid), Sense::hover());
                        if chip.contains_pointer() && response.clicked_by(PointerButton::Primary) {
                            super::overlays::open_listing(ui.ctx(), tag.server());
                        }
                        nx += tag_w;
                    }
                    if e.owner {
                        let crown =
                            Rect::from_min_size(pos2(nx + 4.0, mid - 7.0), Vec2::splat(14.0));
                        icons::paint(ui.painter(), Icon::Crown, crown.min, 14.0, c.warning);
                        let _ = ui
                            .interact(
                                crown,
                                Id::unique(("member-owner", e.id)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(roles::owner());
                        nx += crown_w;
                    }
                    if let Some(end) = e.timeout {
                        let clock =
                            Rect::from_min_size(pos2(nx + 4.0, mid - 7.0), Vec2::splat(14.0));
                        paint_clock(ui.painter(), clock, c.danger);
                        let mark = crate::timeout::mark(end);
                        let hover = ui
                            .interact(
                                clock,
                                Id::unique(("member-timeout", e.id)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(&mark);
                        crate::widgets::announce(&hover, egui::Role::Image, &mark);
                        nx += clock_w;
                    }
                    if let Some(du) = du {
                        let top = baseline_top(text::BODY, ty, small_style);
                        du.paint(ui.painter(), pos2(nx, top));
                    }
                    ty += 21.0;
                    if let Some(status) = &e.status {
                        ty += 2.0;
                        let block = line(
                            ui,
                            status,
                            TextStyle::new(12.0, 400.0, 1.5),
                            c.muted,
                            text_right - text_left,
                        );
                        block.paint(ui.painter(), pos2(text_left, ty));
                        ty += 18.0;
                    }
                    if let Some(voice) = &text.voice {
                        ty += 3.0;
                        voice.paint(ui.painter(), pos2(text_left, ty));
                    }
                    // The 22px column centres its parts, gap 5: VoiceStateIcons
                    // (a 32px box, its two 14px slots at the end) above the Live icon.
                    let column_x = row.right() - 6.0 - 11.0;
                    let parts_h = match (e.voice.is_some(), e.live) {
                        (true, true) => 14.0 + 5.0 + 20.0,
                        (true, false) => 14.0,
                        (false, true) => 20.0,
                        (false, false) => 0.0,
                    };
                    let mut part_top = row.center().y - parts_h / 2.0;
                    if let Some((channel, muted, deafened)) = &e.voice {
                        let slot1 =
                            Rect::from_min_size(pos2(column_x - 14.0, part_top), Vec2::splat(14.0));
                        let slot2 = slot1.translate(Vec2::new(16.0, 0.0));
                        part_top += 14.0 + 5.0;
                        let (icon, tone) = if *muted || *deafened {
                            (Icon::MicOff, c.muted)
                        } else {
                            // `.voice-state-icons-speaker` (room.css).
                            (Icon::Speaker, c.muted)
                        };
                        icons::paint(ui.painter(), icon, slot1.min, 14.0, tone);
                        if *deafened {
                            icons::paint(ui.painter(), Icon::HeadsetOff, slot2.min, 14.0, c.muted);
                        }
                        let hint = if *deafened {
                            members::row_deafened_in(channel)
                        } else if *muted {
                            members::row_muted_in(channel)
                        } else {
                            members::row_in_channel(channel)
                        };
                        let _ = ui
                            .interact(
                                slot1.union(slot2),
                                Id::unique(("member-voice", e.id)),
                                egui::Sense::hover(),
                            )
                            .on_hover_text(hint);
                    }
                    if e.live {
                        icons::paint(
                            ui.painter(),
                            Icon::Live,
                            pos2(column_x - 10.0, part_top),
                            20.0,
                            c.muted,
                        );
                    }
                }
            }
        });
}

/// A clock face in `rect`: the timeout's mark (GEL-113). The icon set,
/// generated from the web's, has no clock.
fn paint_clock(painter: &egui::Painter, rect: Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let center = rect.center();
    painter.circle_stroke(center, rect.width() / 2.0 - 1.5, stroke);
    painter.line_segment([center, center - Vec2::new(0.0, 3.5)], stroke);
    painter.line_segment([center, center + Vec2::new(2.5, 1.5)], stroke);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::{Entry, RowText, text_width};
    use crate::theme::layout::COMFORTABLE;

    /// GEL-269: pointing at a row shows the member's username.
    #[test]
    fn a_rows_tooltip_says_the_username() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-username");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Lena, Inhaber");
        harness.get_by_label("Profil von Lena, Inhaber").hover();
        wait_for(&mut harness, "the tooltip", |h| {
            h.query_by_label_contains("@lena").is_some()
        });
    }

    /// GEL-287: a deactivated member's row says so after the name, and
    /// its accessible name too; the others' do not.
    #[test]
    fn a_deactivated_member_is_marked() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::screens::auth::tests::painted;
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-deactivated");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-00000000007d", "name": "Kai", "username": "kai",
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "role": "member", "role_ids": [], "deactivated": true, "bot": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai, Deaktiviert");
        assert!(painted(&harness, " · Deaktiviert"));
        harness.get_by_label("Profil von Lena, Inhaber");
        assert_eq!(
            harness.query_all_by_label_contains("Deaktiviert").count(),
            1
        );
    }

    /// GEL-292: a bot has no presence. It stands in its own group, and its
    /// row says what it is.
    #[test]
    fn a_bot_is_listed_apart() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use crate::screens::auth::tests::painted;
        let _config = crate::platform::paths::testing::TempConfig::new("members-bot");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-0000000000b9", "name": "Wetter",
                    "username": "bot", "bot": true,
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": null, "accent_color": null, "avatar_decoration": null,
                    "role": "member", "role_ids": [], "deactivated": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Wetter, Bot");
        assert!(painted(&harness, "BOTS — 1"));
    }

    /// GEL-111: a member's status line has its emoji in front.
    #[test]
    fn a_members_status_shows_its_emoji() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for, wait_for_label, workspace};
        use crate::screens::auth::tests::painted;
        let _config = crate::platform::paths::testing::TempConfig::new("members-emoji");
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let members = reply.body["members"].as_array_mut()?;
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-00000000007d", "name": "Kai", "username": "kai",
                    "avatar_url": null, "joined_at": "2026-01-02T00:00:00Z",
                    "status_text": "Urlaub", "status_emoji": "🌴", "accent_color": null,
                    "avatar_decoration": null, "role": "member", "role_ids": [], "deactivated": false, "bot": false
                }));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        wait_for(&mut harness, "the status line", |h| painted(h, "🌴 Urlaub"));
    }

    /// GEL-82: a member's highest role with an icon puts it after the
    /// name, read as the role's name; a member without one has none.
    #[test]
    fn a_role_icon_reads_as_its_role() {
        use crate::app::testkit::{
            EPOCH, FakeApi, HOME, LENA, MODERATION, STAMMGAESTE, launcher, wait_for_label,
            workspace,
        };
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-role-icon");
        let api = FakeApi::with_gateway(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                reply.body["roles"][0]["icon"] = "🛡️".into();
                reply.body["roles"][1]["icon"] = "⭐".into();
                reply.body["roles"][1]["color2"] = "teal".into();
                let members = reply.body["members"].as_array_mut()?;
                members[0]["role_ids"] = serde_json::json!([STAMMGAESTE, MODERATION]);
                // Offline: a plain name, no icon.
                members.push(serde_json::json!({
                    "user_id": "00000000-0000-4000-8000-000000000038", "name": "Jonas",
                    "username": "jonas", "deactivated": false, "bot": false, "avatar_url": null,
                    "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                    "accent_color": null, "avatar_decoration": null, "role": "member",
                    "role_ids": [MODERATION], "name_font": "italic"
                }));
            }
            Some(reply)
        });
        api.gateway.push(serde_json::json!({
            "op": "p", "s": HOME, "ep": EPOCH, "snap": [{"u": LENA, "st": "o"}]
        }));
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Jonas");
        // Lena is online: Moderation ranks above Stammgäste, so its icon,
        // not both. Jonas is offline: none.
        wait_for_label(&mut harness, "Moderation");
        assert!(harness.query_by_label("Stammgäste").is_none());
        assert_eq!(harness.query_all_by_label("Moderation").count(), 1);
    }

    /// GEL-113: a member whose timeout runs carries the clock, named by
    /// its end; one whose timeout ended does not.
    #[test]
    fn a_timeout_is_marked() {
        use crate::app::testkit::{FakeApi, HOME, launcher, wait_for_label, workspace};
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-timeout");
        let now = chrono::Utc::now();
        let (running, ended) = (
            now + chrono::Duration::hours(1),
            now - chrono::Duration::hours(1),
        );
        let api = FakeApi::start(true, move |method, path, _| {
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                let member = |id: &str, name: &str, until: chrono::DateTime<chrono::Utc>| {
                    serde_json::json!({
                        "user_id": id, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-02T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": [], "timeout_until": until
                    })
                };
                let members = reply.body["members"].as_array_mut()?;
                members.push(member(
                    "00000000-0000-4000-8000-00000000007c",
                    "Jonas",
                    running,
                ));
                members.push(member("00000000-0000-4000-8000-00000000007d", "Kai", ended));
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        let mark = |end| {
            format!(
                "Auszeit bis {}",
                crate::screens::chat::time::format_when(end, chrono::Utc::now())
            )
        };
        wait_for_label(&mut harness, &mark(running));
        assert_eq!(
            harness.query_all_by_label_contains("Auszeit bis").count(),
            1
        );
    }

    /// GEL-99: a limited channel lists only who sees it, under what it is
    /// limited to; an open channel and the overview list everyone.
    #[test]
    fn a_limited_channel_lists_who_sees_it() {
        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, MODERATION, SPIELE, launcher, wait_for_label, workspace,
        };
        use egui_kittest::kittest::Queryable;
        let _config = crate::platform::paths::testing::TempConfig::new("members-limited");
        let api = FakeApi::start(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut().expect("members");
                for (user, name, roles) in [
                    (
                        "00000000-0000-4000-8000-000000000038",
                        "Jonas",
                        serde_json::json!([MODERATION]),
                    ),
                    (
                        "00000000-0000-4000-8000-000000000039",
                        "Ada",
                        serde_json::json!([]),
                    ),
                ] {
                    members.push(serde_json::json!({
                        "user_id": user, "name": name, "username": name.to_lowercase(), "deactivated": false, "bot": false,
                        "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": null, "avatar_decoration": null, "role": "member",
                        "role_ids": roles
                    }));
                }
            }
            Some(reply)
        });
        let header = "Zugriff: Moderation, Stammgäste";
        let mut limited = launcher(&api, &format!("/s/{HOME}/c/{SPIELE}"));
        wait_for_label(&mut limited, "Profil von Jonas");
        limited.get_by_label(header);
        limited.get_by_label("Profil von Lena, Inhaber");
        assert!(limited.query_by_label("Profil von Ada").is_none());
        drop(limited);
        for page in [format!("/s/{HOME}/c/{ALLGEMEIN}"), format!("/s/{HOME}")] {
            let mut open = launcher(&api, &page);
            wait_for_label(&mut open, "Profil von Ada");
            assert!(open.query_by_label(header).is_none(), "{page}");
        }
    }

    /// GEL-111: each row's dot shows the member's own presence, also where
    /// the group says otherwise: do not disturb is listed under Online. A
    /// frame around the avatar leaves the dot in sight (GEL-335).
    #[test]
    fn a_rows_dot_shows_the_members_own_presence() {
        use crate::app::testkit::{
            EPOCH, FakeApi, HOME, LENA, drawn_dots, launcher, wait_for_label, wait_until, workspace,
        };
        use crate::widgets::Presence;
        use egui_kittest::kittest::Queryable;
        const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
        const MIA: &str = "00000000-0000-4000-8000-00000000007d";
        const KAI: &str = "00000000-0000-4000-8000-00000000007e";
        let _config = crate::platform::paths::testing::TempConfig::new("members-dots");
        let api = FakeApi::with_gateway(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            if (method, path) == ("GET", &format!("/servers/{HOME}")) {
                let members = reply.body["members"].as_array_mut()?;
                for (user, name, frame) in [
                    (JONAS, "Jonas", "ring"),
                    (MIA, "Mia", "stars"),
                    (KAI, "Kai", "rainbow"),
                ] {
                    members.push(serde_json::json!({
                        "user_id": user, "name": name, "username": name.to_lowercase(),
                        "deactivated": false, "bot": false, "avatar_url": null,
                        "joined_at": "2026-01-01T00:00:00Z", "status_text": null,
                        "accent_color": "#ff5500", "avatar_decoration": frame, "role": "member",
                        "role_ids": []
                    }));
                }
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}"));
        wait_for_label(&mut harness, "Profil von Kai");
        api.gateway.push(serde_json::json!({
            "op": "p", "s": HOME, "ep": EPOCH, "snap": [
                {"u": LENA, "st": "o"}, {"u": JONAS, "st": "d"}, {"u": MIA, "st": "i"}
            ]
        }));
        wait_until(&mut harness, "the presence", |h| {
            let home = HOME.parse().expect("an id");
            let app = h.state_mut().app().expect("the app");
            app.client()
                .with_state(|s| s.presence.get(&home).is_some_and(|m| m.len() == 3))
        });
        let rows = [
            "Profil von Lena, Inhaber",
            "Profil von Jonas",
            "Profil von Mia",
            "Profil von Kai",
        ];
        let dots = drawn_dots(&mut harness, |h| {
            rows.iter()
                .map(|label| {
                    let row = h.get_by_label(label).rect();
                    egui::Rect::from_min_size(
                        egui::pos2(row.left() + 6.0, row.center().y - 16.0),
                        egui::Vec2::splat(32.0),
                    )
                })
                .collect()
        });
        assert_eq!(
            dots,
            [
                Some(Presence::Online),
                Some(Presence::Dnd),
                Some(Presence::Away),
                Some(Presence::Offline),
            ]
        );
    }

    fn in_voice(live: bool) -> Entry {
        Entry {
            id: uuid::Uuid::nil(),
            presence: gelabber_client::PresenceStatus::Online,
            style: Default::default(),
            owner: false,
            name: "Rafi".into(),
            shown: "Rafi".into(),
            username: "rafi".into(),
            avatar: None,
            frame: None,
            status: Some("Viben".into()),
            voice: Some(("Lernen 1 a bubensahne".into(), false, false)),
            live,
            timeout: None,
            deactivated: false,
            bot: false,
        }
    }

    /// GEL-63: in a narrow member list a long voice line wraps, and its
    /// row grows with it instead of running into the next one.
    #[test]
    fn a_wrapped_voice_line_makes_its_row_taller() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let out = Rc::clone(&seen);
        let mut harness = egui_kittest::Harness::new_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            let mut out = out.borrow_mut();
            out.clear();
            for live in [false, true] {
                for list_w in [200.0, 360.0] {
                    let text = RowText::new(
                        ui,
                        &in_voice(live),
                        text_width(list_w),
                        ui.visuals().text_color(),
                    );
                    let rows = text.voice.as_ref().map_or(0, |v| v.rows());
                    let voice_h = text.voice.as_ref().map_or(0.0, |v| v.height());
                    out.push((live, list_w, rows, voice_h, text.row_h(COMFORTABLE)));
                }
            }
        });
        harness.run_steps(2);
        let seen = seen.borrow();
        let narrow_live = seen.iter().find(|s| s.0 && s.1 == 200.0).expect("narrow");
        let wide_live = seen.iter().find(|s| s.0 && s.1 == 360.0).expect("wide");
        assert!(
            narrow_live.2 > 1,
            "the voice line wraps when narrow: {seen:?}"
        );
        assert!(
            narrow_live.4 > wide_live.4,
            "the narrow row grows with its wrapped line: {seen:?}"
        );
        for &(_, _, _, voice_h, row_h) in seen.iter() {
            // Name, status and voice line fit between the row's 4px edges.
            assert!(
                4.0 + 21.0 + 2.0 + 18.0 + 3.0 + voice_h + 4.0 <= row_h + 0.01,
                "a row holds its lines: {seen:?}"
            );
        }
    }
}
