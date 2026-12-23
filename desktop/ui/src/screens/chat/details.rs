//! What a conversation shares (GEL-148; components/DetailsPanel.tsx,
//! details.css): its media, files, links and pins over the history.

use std::collections::HashSet;

use egui::{Align2, EventFilter, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use egui::{Vec2, pos2, vec2};
use gelabber_call::Call;
use gelabber_client::store::SharedRead;
use gelabber_client::{Author, Client, Shared, SharedFile, SharedKind, SharedLink, Timestamp};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{self, Around, MediaAction, Sender};
use super::content::ContentAction;
use super::pane;
use super::pins::{self, PinsAction, PinsInput, PinsState};
use super::row::RowAction;
use super::topic::{self, Topic};
use super::{header, search, time};
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::text::{Block, TextStyle, UI, line as one_line};
use crate::theme::{Theme, corner};
use crate::widgets::{Button, IconButton, announce};

const BAR: f32 = 40.0;
const TAB_PAD: f32 = 12.0;
const TILE_MIN: f32 = 160.0;
const TILE_GAP: f32 = 12.0;
/// What the lists keep free at their sides.
const INSET: f32 = 8.0;
const JUMP: f32 = 28.0;
const NAME: TextStyle = TextStyle::new(12.0, 700.0, 1.5);
const WHEN: TextStyle = TextStyle::new(11.0, 400.0, 1.5);
const ADDRESS: TextStyle = TextStyle::new(12.0, 400.0, 1.5);
const TITLE: TextStyle = TextStyle::new(14.0, 600.0, 1.5);

/// What is open over the history.
pub enum Panel {
    Pins(PinsState),
    Details(DetailsState),
}

impl Panel {
    /// The header's button that opens and closes it.
    pub fn button(&self, channel: Uuid) -> egui::Id {
        match self {
            Self::Pins(_) => header::pins_id(channel),
            Self::Details(_) => header::details_id(channel),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Tab {
    #[default]
    Media,
    Files,
    Links,
    Pins,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Self::Media => texts::details_media(),
            Self::Files => texts::details_files(),
            Self::Links => texts::details_links(),
            Self::Pins => texts::details_pins(),
        }
    }

    fn id(self, channel: Uuid) -> egui::Id {
        egui::Id::unique(("gelabber-details-tab", channel, self))
    }
}

/// The open details. The spoilers revealed in them are the chat's.
#[derive(Default)]
pub struct DetailsState {
    tab: Tab,
    /// The tabs drawn before: where they are scrolled to stays.
    shown: HashSet<Tab>,
    /// Runs of blocked messages opened with "Anzeigen", by their first.
    unfolded: HashSet<Uuid>,
    pins: PinsState,
}

pub enum DetailsAction {
    /// What the pin list asks for too.
    Pins(PinsAction),
    /// As the same press on a message's row.
    Row(RowAction),
}

/// Lists whose details were closed or left are not kept current.
pub fn settle(client: &Client, channel: Uuid, open: bool) {
    if client.with_state(|s| s.shared.keys().any(|(of, _)| !open || *of != channel)) {
        client.close_shared();
    }
}

pub fn show(
    ui: &mut Ui,
    rect: Rect,
    state: &mut DetailsState,
    input: &PinsInput,
    call: &Call,
    topic: Option<&Topic>,
) -> Option<DetailsAction> {
    let c = Theme::of(ui.ctx()).c;
    ui.painter().rect_filled(rect, 0.0, c.bg);
    let (mut bottom, closed) = bar(ui, rect, state, input.channel);
    let mut asked = closed.map(DetailsAction::Pins);
    if let Some(topic) = topic {
        let under = rect.with_min_y(bottom + 1.0);
        let (end, action) = topic::details(ui, under, topic);
        let action = action.map(|a| DetailsAction::Row(RowAction::Content(topic.channel, a)));
        (bottom, asked) = (end, asked.or(action));
    }
    let body = Rect::from_min_max(
        pos2(rect.left() + 12.0, bottom + 6.0),
        pos2(rect.right() - 12.0, rect.bottom()),
    );
    let kind = match state.tab {
        Tab::Media => SharedKind::Media,
        Tab::Files => SharedKind::Files,
        Tab::Links => SharedKind::Links,
        Tab::Pins => {
            let action = pins::list(ui, body, &mut state.pins, input);
            return asked.or(action.map(DetailsAction::Pins));
        }
    };
    let action = list(ui, body, state, kind, input, call);
    asked.or(action)
}

/// The tabs, and "Zurück zum Chat" at their right, or under them where it
/// has no room. Returns its bottom.
fn bar(ui: &Ui, rect: Rect, state: &mut DetailsState, channel: Uuid) -> (f32, Option<PinsAction>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let tabs = [Tab::Media, Tab::Files, Tab::Links, Tab::Pins];
    arrows(ui, &tabs, &mut state.tab, channel);

    let back = search::back_label(ui);
    let back_w = back.width() + 16.0;
    let style = UI.weight(600.0);
    let widths: Vec<f32> = tabs
        .iter()
        .map(|tab| Block::single(ui, tab.label(), style, c.text).width())
        .collect();
    // With little room the tabs stand closer together.
    let n = tabs.len() as f32;
    let words = widths.iter().sum::<f32>() + 4.0 * (n - 1.0);
    let pad = ((rect.width() - 2.0 * 12.0 - words) / (2.0 * n)).clamp(2.0, TAB_PAD);
    let mut x = rect.left() + 20.0f32.min(12.0 + (rect.width() - words - 2.0 * n * pad) / 2.0);
    for (tab, width) in tabs.iter().zip(widths) {
        let on = *tab == state.tab;
        let at = Rect::from_min_size(pos2(x, rect.top()), vec2(width + 2.0 * pad, BAR));
        x = at.right() + 4.0;
        // Tab reaches the selected one, the arrows the others.
        let sense = if on { Sense::click() } else { Sense::CLICK };
        let response = ui
            .interact(at, tab.id(channel), sense)
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, tab.label()));
        let lit = on || response.hovered();
        let style = if on { style } else { UI };
        let label = Block::single(ui, tab.label(), style, if lit { c.text } else { c.muted });
        label.paint(ui.painter(), at.center() - label.size() / 2.0);
        if on {
            let line = at.with_min_y(at.bottom() - 2.0);
            ui.painter().rect_filled(line, 0.0, c.accent);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), at, 5.0, &theme);
        }
        if response.clicked() {
            state.tab = *tab;
            response.request_focus();
        }
    }
    let line = rect.top() + BAR;
    crate::widgets::rule_h(ui.painter(), c.border, rect.x_range(), line);
    let back_left = rect.right() - 20.0 - back_w;
    let (mid, bottom) = if x + 8.0 <= back_left {
        (rect.top() + BAR / 2.0, line)
    } else {
        (line + 6.0 + 13.0, line + 6.0 + 26.0)
    };
    let id = egui::Id::unique(("gelabber-details-back", channel));
    let back = search::back_button(ui, &back, pos2(back_left, mid), id);
    (bottom, back.clicked().then_some(PinsAction::Close))
}

/// ←/→/Pos1/Ende on a tab select another, which takes the focus.
fn arrows(ui: &Ui, tabs: &[Tab], selected: &mut Tab, channel: Uuid) {
    let focused = ui.memory(|m| m.focused());
    let Some(at) = tabs.iter().position(|t| focused == Some(t.id(channel))) else {
        return;
    };
    let filter = EventFilter {
        horizontal_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(tabs[at].id(channel), filter));
    let last = tabs.len() - 1;
    let keys = [
        (Key::ArrowRight, if at == last { 0 } else { at + 1 }),
        (Key::ArrowLeft, if at == 0 { last } else { at - 1 }),
        (Key::Home, 0),
        (Key::End, last),
    ];
    let next = ui.input_mut(|i| {
        let mut keys = keys.into_iter();
        keys.find(|(key, _)| i.consume_key(Modifiers::NONE, *key))
    });
    if let Some((_, next)) = next {
        *selected = tabs[next];
        ui.memory_mut(|m| m.request_focus(tabs[next].id(channel)));
        crate::widgets::set_keyboard_focus(ui.ctx(), true);
    }
}

/// One list, read on as its end comes near.
fn list(
    ui: &mut Ui,
    body: Rect,
    state: &mut DetailsState,
    kind: SharedKind,
    input: &PinsInput,
    call: &Call,
) -> Option<DetailsAction> {
    let (client, channel) = (input.client, input.channel);
    if !client.with_state(|s| s.shared.contains_key(&(channel, kind))) {
        client.read_shared(channel, kind, SharedRead::Shown);
    }
    let (entries, loaded, loading, failed, has_more) = client.with_state(|s| {
        let list = s.shared.get(&(channel, kind))?;
        let entries = list.entries.clone();
        let more = list.has_more();
        Some((entries, list.loaded(), list.loading, list.failed, more))
    })?;
    // A message's entries fold together and count once.
    let messages: Vec<&[Shared]> = entries
        .chunk_by(|a, b| a.message() == b.message())
        .collect();
    let folds = if input.fold {
        client.with_state(|s| {
            let rows = messages.iter().map(|of| {
                let blocked = s.blocks_user(of[0].author().id);
                (of[0].message(), blocked)
            });
            pane::folds(rows, &state.unfolded)
        })
    } else {
        vec![None; messages.len()]
    };
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("gelabber-details", channel, state.tab))
        .auto_shrink(false);
    if state.shown.insert(state.tab) {
        area = area.vertical_scroll_offset(0.0);
    }
    let mut action = None;
    area.show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Runs of messages shown, with the folded ones between them.
        let mut at = 0;
        while at < messages.len() {
            if pins::folded(
                ui,
                folds[at],
                messages[at][0].message(),
                &mut state.unfolded,
            ) {
                let first = matches!(folds[at], Some(pane::Fold::First(_)));
                if first && kind == SharedKind::Media {
                    ui.add_space(TILE_GAP);
                }
                at += 1;
                continue;
            }
            let run = folds[at..].iter().take_while(|fold| fold.is_none()).count();
            let shown = &messages[at..at + run];
            at += run;
            let pressed = match kind {
                SharedKind::Media => grid(ui, shown, input),
                SharedKind::Files | SharedKind::Links => rows(ui, shown, input, call),
            };
            action = pressed.or(action.take());
        }
        if let Some(read) = failed {
            if pins::reload(ui, texts::details_failed()) {
                client.read_shared(channel, kind, read);
            }
        } else if !loaded || loading == Some(SharedRead::Next) {
            pins::line(ui, texts::details_loading());
        } else if has_more {
            let ahead = ui.clip_rect().bottom() + pane::PAGE_AHEAD;
            if loading.is_none() && ui.cursor().top() < ahead {
                client.read_shared(channel, kind, SharedRead::Next);
            }
        } else if entries.is_empty() {
            let none = match kind {
                SharedKind::Media => texts::details_no_media(),
                SharedKind::Files => texts::details_no_files(),
                SharedKind::Links => texts::details_no_links(),
            };
            pins::line(ui, none);
        }
        follow_focus(ui);
    });
    action
}

/// On screen, or the row before or after: Tab reaches it.
fn near(ui: &Ui, row: Rect) -> bool {
    ui.is_rect_visible(row.expand2(vec2(0.0, row.height())))
}

/// What Tab moved to, scrolled into view.
fn follow_focus(ui: &Ui) {
    let focused = ui.memory(|m| m.focused());
    let Some(focused) = focused.and_then(|id| ui.ctx().read_response(id)) else {
        return;
    };
    // The tabs over the list are never cut off.
    if focused.gained_focus() && focused.interact_rect != focused.rect {
        ui.scroll_to_rect(focused.rect, None);
    }
}

fn jump(message: Uuid) -> DetailsAction {
    DetailsAction::Pins(PinsAction::Jump(message))
}

/// The pictures and videos, as many in a row as have [`TILE_MIN`].
fn grid(ui: &mut Ui, messages: &[&[Shared]], input: &PinsInput) -> Option<DetailsAction> {
    let files: Vec<(&SharedFile, &[Shared])> = messages
        .iter()
        .flat_map(|of| of.iter().map(move |entry| (entry, *of)))
        .filter_map(|(entry, of)| match entry {
            Shared::File(file) => Some((file, of)),
            Shared::Link(_) => None,
        })
        .collect();
    let room = ui.available_width() - 2.0 * INSET;
    let columns = (((room + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor() as usize).max(1);
    let width = (room - TILE_GAP * (columns - 1) as f32) / columns as f32;
    let picture = vec2(width, width * 3.0 / 4.0);
    let about = NAME.line_px() + WHEN.line_px();
    let mut action = None;
    for line in files.chunks(columns) {
        let size = vec2(room, picture.y + 4.0 + about + TILE_GAP);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        // Only what is on screen or next loads its picture.
        if !near(ui, row) {
            continue;
        }
        for (n, (file, of)) in line.iter().enumerate() {
            let left = row.left() + INSET + n as f32 * (width + TILE_GAP);
            let at = Rect::from_min_size(pos2(left, row.top()), picture);
            let pressed = ui.push_id(file.attachment.id, |ui| tile(ui, at, file, of, input));
            action = pressed.inner.map(media(file)).or(action.take());
            let top = at.bottom() + 4.0;
            let room = width - JUMP - 4.0;
            sender(
                ui,
                pos2(left, top),
                &file.author,
                file.created_at,
                input,
                room,
                true,
            );
            let button = Rect::from_min_size(
                pos2(at.right() - JUMP, top + (about - JUMP) / 2.0),
                Vec2::splat(JUMP),
            );
            let button = IconButton::new(Icon::Chat, texts::lightbox_jump())
                .icon_size(15.0)
                .at(button);
            let pressed = ui.push_id(("jump", file.attachment.id), |ui| ui.add(button));
            if pressed.inner.clicked() {
                action = Some(jump(file.message_id));
            }
        }
    }
    action
}

/// What was pressed at `file`, with its message for the viewer's bar.
fn media(file: &SharedFile) -> impl FnOnce(MediaAction) -> DetailsAction {
    let from = Sender::new(
        file.channel_id,
        file.message_id,
        &file.author,
        file.created_at,
    );
    |action| DetailsAction::Row(RowAction::Media(action.sent(from)))
}

/// A picture, which opens with the others of its message `of`; or a video,
/// which is a download, as the app plays none.
fn tile(
    ui: &mut Ui,
    rect: Rect,
    file: &SharedFile,
    of: &[Shared],
    input: &PinsInput,
) -> Option<MediaAction> {
    let file = &file.attachment;
    let id = egui::Id::unique(("gelabber-details-tile", file.id));
    if attachments::is_image(&file.content_type) {
        let pictures: Vec<_> = of
            .iter()
            .filter_map(|entry| match entry {
                Shared::File(other) => Some(&other.attachment),
                Shared::Link(_) => None,
            })
            .filter(|other| attachments::is_image(&other.content_type))
            .collect();
        let tile = attachments::tile(ui, file, &pictures, rect.size(), input.spoilers_shown);
        return tile.paint(ui, input.images, rect.min, id, &mut None);
    }
    if attachments::covered(ui.ctx(), file, input.spoilers_shown) {
        attachments::paint_cover(ui, rect, id, &[file.id]);
        return None;
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let size = attachments::format_size(file.size);
    announce(
        &response,
        egui::Role::Link,
        &format!("{} {size}", file.filename),
    );
    let border = if response.hovered() {
        c.border_strong
    } else {
        c.border
    };
    ui.painter().rect(
        rect,
        corner(theme.radius.md),
        c.panel,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let note = if attachments::download_started(ui.ctx(), file.id) {
        texts::attachment_download_started()
    } else {
        &size
    };
    let inner = rect.shrink(INSET);
    let name = Block::wrapped(ui, &file.filename, ADDRESS, c.text, inner.width());
    let note = Block::single(ui, note, WHEN, c.muted);
    let top = inner.center().y - (20.0 + 6.0 + name.height() + note.height()) / 2.0;
    let painter = ui.painter().with_clip_rect(inner.intersect(ui.clip_rect()));
    let icon = Align2::CENTER_TOP.anchor_size(pos2(inner.center().x, top), Vec2::splat(20.0));
    icons::paint(&painter, Icon::Play, icon.min, 20.0, c.accent_text);
    let centered = |block: &Block, top: f32| {
        block.paint(&painter, pos2(inner.center().x - block.width() / 2.0, top));
    };
    centered(&name, top + 20.0 + 6.0);
    centered(&note, top + 20.0 + 6.0 + name.height());
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, theme.radius.md, &theme);
    }
    (response.clicked() && attachments::start_download(ui.ctx(), file.id))
        .then(|| MediaAction::download(file))
}

/// The files or links: each with its sender and "Springen" at the end.
fn rows(
    ui: &mut Ui,
    messages: &[&[Shared]],
    input: &PinsInput,
    call: &Call,
) -> Option<DetailsAction> {
    let c = Theme::of(ui.ctx()).c;
    let mut action = None;
    let jump_label = texts::pane_jump();
    let jump_w = Button::new(jump_label).small().natural_width(ui);
    for (n, entry) in messages.iter().copied().flatten().enumerate() {
        let room = ui.available_width() - 2.0 * INSET - jump_w - 12.0;
        let (height, piece) = match entry {
            Shared::File(file) => {
                let around = Around {
                    spoilers_shown: input.spoilers_shown,
                    small: true,
                    ..Default::default()
                };
                let files = std::slice::from_ref(&file.attachment);
                let Some(row) = attachments::layout(ui, input.images, call, files, room, around)
                else {
                    continue;
                };
                (row.height, Piece::File(file, row))
            }
            Shared::Link(link) => link_piece(ui, link, room, input),
        };
        let size = vec2(
            ui.available_width(),
            10.0 + height + 6.0 + NAME.line_px() + 10.0,
        );
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        if !near(ui, row) {
            continue;
        }
        if n > 0 {
            crate::widgets::rule_h(ui.painter(), c.border, row.x_range(), row.top());
        }
        let at = row.min + vec2(INSET, 10.0);
        let pressed = match piece {
            Piece::File(file, row) => {
                let id = egui::Id::unique(("gelabber-details-file", file.attachment.id));
                let pressed = row.paint(ui, input.images, at, id, &mut None);
                pressed.map(media(file))
            }
            Piece::Covered(link) => {
                attachments::paint_covered_link(ui, at, link.message_id, &link.url);
                None
            }
            Piece::Link(link, lines) => paint_link(ui, at, link, &lines),
        };
        action = pressed.or(action.take());
        let below = at + vec2(0.0, height + 6.0);
        sender(
            ui,
            below,
            entry.author(),
            entry.sent_at(),
            input,
            room,
            false,
        );
        let button = Rect::from_center_size(
            pos2(row.right() - INSET - jump_w / 2.0, row.center().y),
            vec2(jump_w, crate::theme::control::SM),
        );
        let button = ui.push_id(("jump", n, entry.message()), |ui| {
            ui.put(button, Button::new(jump_label).small())
        });
        if button.inner.clicked() {
            action = Some(jump(entry.message()));
        }
    }
    action
}

/// A row's content, laid out.
enum Piece<'a> {
    File(&'a SharedFile, attachments::Media),
    Covered(&'a SharedLink),
    /// The title over the address, or the address alone.
    Link(&'a SharedLink, Vec<Block>),
}

fn link_piece<'a>(ui: &Ui, link: &'a SharedLink, room: f32, input: &PinsInput) -> (f32, Piece<'a>) {
    let c = Theme::of(ui.ctx()).c;
    if link.spoiler
        && !input.spoilers_shown
        && attachments::link_covered(ui.ctx(), link.message_id, &link.url)
    {
        return (attachments::FILE_H, Piece::Covered(link));
    }
    let first = link.title.as_deref().unwrap_or(&link.url);
    let mut lines = vec![one_line(ui, first, TITLE, c.accent_text, room)];
    if link.title.is_some() {
        lines.push(one_line(ui, &link.url, ADDRESS, c.muted, room));
    }
    let height = lines.iter().map(Block::height).sum();
    (height, Piece::Link(link, lines))
}

fn paint_link(ui: &Ui, at: Pos2, link: &SharedLink, lines: &[Block]) -> Option<DetailsAction> {
    let theme = Theme::of(ui.ctx());
    let mut rect = Rect::from_min_size(at, Vec2::ZERO);
    for line in lines {
        let top_left = rect.left_bottom();
        line.paint(ui.painter(), top_left);
        rect = rect.union(Rect::from_min_size(top_left, line.size()));
    }
    let id = egui::Id::unique(("gelabber-details-link", link.message_id, &link.url));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let label = link.title.as_deref().unwrap_or(&link.url);
    announce(&response, egui::Role::Link, label);
    if response.hovered() {
        let (left, right) = (at.x, at.x + lines[0].width());
        let color = theme.c.accent_text;
        crate::widgets::link::underline(ui.painter(), TITLE, at.y, left, right, color);
    }
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), rect, 3.0, &theme);
    }
    response.clicked().then(|| {
        let open = ContentAction::OpenLink(link.url.clone());
        DetailsAction::Row(RowAction::Content(link.message_id, open))
    })
}

/// Who sent it and when; `stacked` the time goes under the name.
fn sender(
    ui: &Ui,
    at: Pos2,
    author: &Author,
    sent: Timestamp,
    input: &PinsInput,
    room: f32,
    stacked: bool,
) {
    let c = Theme::of(ui.ctx()).c;
    let when = time::format_when(sent, input.now);
    let time = Block::single(ui, &when, WHEN, c.muted);
    let beside = if stacked { 0.0 } else { time.width() + 8.0 };
    let bot = BotLabel::of(ui, author.kind());
    let bot_w = bot_label::width(bot.as_ref());
    let name = one_line(ui, author.shown_name(), NAME, c.text, room - beside - bot_w);
    name.paint(ui.painter(), at);
    if let Some(bot) = &bot {
        bot.paint(ui, at + vec2(name.width(), name.height() / 2.0));
    }
    let time_at = if stacked {
        at + vec2(0.0, name.height())
    } else {
        at + vec2(
            name.width() + bot_w + 8.0,
            NAME.baseline() - WHEN.baseline(),
        )
    };
    time.paint(ui.painter(), time_at);
    let rect =
        Rect::from_min_size(at, name.size()).union(Rect::from_min_size(time_at, time.size()));
    let said = ui.interact(
        rect,
        ui.next_auto_id().with(("sender", sent, at.x as i32)),
        Sense::hover(),
    );
    announce(
        &said,
        egui::Role::Label,
        &format!(
            "{}, {when}",
            bot_label::spoken(author.shown_name(), author.kind())
        ),
    );
}
