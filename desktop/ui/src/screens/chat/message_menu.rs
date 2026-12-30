//! A message's menu: the reactions used most, what a click on a link, a
//! picture or a selection adds, then at most six lines and "Löschen".
//! "Kopieren" and "Mehr" open beside it, or in its place where the window
//! has no room for both. "Später" saves with one click; beside it are the
//! two reminders asked for most. In a low window the lines scroll while the
//! reactions and "Löschen" stay.

use std::collections::HashMap;

use egui::{Id, Key, Modifiers, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use gelabber_client::{Attachment, BookmarkChange, OpState, Timestamp, same_reaction};
use gelabber_i18n::{chat as texts, common, shell};
use uuid::Uuid;

use super::actions::{message_path, open_message_link, react};
use super::overlays::written;
use super::pane::PaneState;
use super::{
    ChatState, Conversation, attachments, clipboard, emoji, mentions, row, schedule, time,
};
use crate::app::AppCtx;
use crate::icons::Icon;
use crate::screens::shell::row_menu::{self, RowLook};
use crate::text::{self, Block};
use crate::theme::{Theme, corner};
use crate::widgets::{Popover, eased, popover, scroll};

/// The menu's inner width, with six reactions and "more".
const WIDTH: f32 = 280.0;
const REACTIONS: usize = 6;
const CELL: f32 = 36.0;
const CELL_GAP: f32 = (WIDTH - 7.0 * CELL) / 6.0;
/// A popover's padding and border, on both sides together.
const INSET: f32 = 18.0;
/// The line between groups, with its room.
const LINE: f32 = 9.0;
/// The numbers (`row_menu::item_id`) of the reminders beside "Später", of
/// "Löschen" and of "Zurück".
const SOON: usize = 100;
const DELETE: usize = 110;
const BACK: usize = 1000;

/// The menu's open group.
#[derive(Clone, Copy, Debug)]
pub struct Open {
    /// Which line it is of.
    line: usize,
    /// The keyboard opened it: its first entry takes the focus.
    focus: bool,
    /// That line, and the menu.
    row: Rect,
    menu: Rect,
    /// Where it was drawn last.
    rect: Option<Rect>,
}

enum MenuChoice {
    React(String, bool),
    Picker,
    Entry(MenuEntry),
    Remind(Timestamp),
}

/// "In 1 Stunde" and "Morgen um 09:00": the name, the short one on the
/// button, and the time.
type Soon = (String, &'static str, Timestamp);

pub(super) fn show(
    ui: &mut Ui,
    app: &mut AppCtx,
    conv: &Conversation,
    chat: &mut ChatState,
    me: Uuid,
    names: &HashMap<String, String>,
    channels: &mentions::Channels,
) {
    let ctx = ui.ctx().clone();
    let client = app.client;
    let channel = conv.channel;
    let now_t = ui.input(|i| i.time);
    let pane = chat.panes.entry(channel).or_default();
    say_reminder(app, pane);
    if pane.menu.is_none() {
        pane.menu_target = Default::default();
        pane.menu_open = None;
    }
    let Some((id, anchor)) = pane.menu else {
        return;
    };
    let message = client.with_state(|s| s.messages(channel).and_then(|h| h.get(id).cloned()));
    let Some(message) = message else {
        pane.menu = None;
        return;
    };
    let mine = message.author.id == me;
    let can_react = conv.can_react;
    let can_edit = mine && conv.can_edit && message.text_editable();
    let blocked = matches!(conv.closed, Some(super::Closed::Blocked(_)));
    let can_forward = !message.is_plain() && !conv.preview && !blocked;
    let can_delete = (mine || conv.can_moderate) && !conv.preview;
    // Whether it is pinned, where this account may change that; a line
    // the server wrote is not offered.
    let pinned = if conv.can_pin {
        client
            .with_state(|s| s.pins.get(&channel).map(|pins| pins.holds(id)))
            .filter(|pinned| *pinned || message.system.is_none())
    } else {
        None
    };
    let saved = client
        .with_state(|s| {
            s.bookmarks.as_ref()?;
            Some(match s.bookmark(id) {
                None => Saved::No,
                Some(mark) if mark.remind_at.is_none() => Saved::Bookmark,
                Some(_) => Saved::Reminder,
            })
        })
        .filter(|_| message.system.is_none() && !conv.preview);
    // The server counts no unread replies of a post the user does not
    // follow (GEL-272).
    let counts = client.with_state(|s| s.post_place(channel).is_none() || s.follows(channel));
    let can_report = !mine && !conv.preview;
    // To the server's moderators: server channels only (GEL-136).
    let can_flag = can_report && conv.server.is_some();
    // A former member's account (GEL-121): one whose messages stay
    // after they left or were removed, and who could come back.
    let ban_server = conv.server.filter(|server| {
        conv.can_ban
            && !mine
            && !message.author.id.is_nil()
            && !message.author.webhook
            && client.with_state(|s| {
                s.detail(*server)
                    .is_some_and(|d| !d.members.iter().any(|m| m.user_id == message.author.id))
            })
    });
    let shown = super::reactions::displayed(
        &message.reactions,
        me,
        &super::reactions::votes(&pane.intents, id),
        &conv.emoji,
    );
    let reacted = super::reactions::given_by(&shown, me);
    let target = pane.menu_target.clone();
    let lines = menu_lines(
        &target,
        MenuRights {
            reply: conv.can_send,
            forward: can_forward,
            edit: can_edit,
            reactions: !shown.is_empty(),
            text: !message.content.is_empty(),
            report: can_report,
            flag: can_flag,
            ban: ban_server.is_some(),
            pinned,
            saved,
            mark_unread: !conv.preview && counts,
        },
    );
    let quick: Vec<(String, bool)> = if can_react {
        let quick = emoji::quick(&ctx, me, REACTIONS).into_iter();
        let given = |e: &str| reacted.iter().any(|r| same_reaction(r, e));
        quick.map(|e| (e.clone(), given(&e))).collect()
    } else {
        Vec::new()
    };
    let soon = schedule::soon(client.http().server_now());
    let menu = Menu {
        lines: &lines,
        file: target.file.as_deref(),
        quick: &quick,
        soon: &soon,
        delete: can_delete.then_some(!mine),
    };
    let keyboard = pane.menu_opener.is_some();
    let (open, chosen) = menu.show(ui, id, anchor, keyboard, &mut pane.menu_open);
    if (!open || chosen.is_some())
        && let Some(opener) = pane.menu_opener.take()
    {
        // Not after a click elsewhere, which puts the focus itself.
        if chosen.is_some() || ctx.input(|i| i.key_pressed(Key::Escape)) {
            ctx.memory_mut(|m| m.request_focus(opener));
            crate::widgets::opener::opened_from(&ctx, opener);
        }
    }
    if !open || chosen.is_some() {
        pane.menu = None;
        pane.menu_open = None;
    }
    let Some(choice) = chosen else { return };
    match choice {
        MenuChoice::React(emoji, add) => {
            react(&ctx, client, pane, me, id, &emoji, add, now_t);
        }
        MenuChoice::Picker => pane.picker = Some((id, Default::default())),
        MenuChoice::Entry(MenuEntry::CopySelection) => {
            if let Some(text) = &target.selection {
                clipboard::copy_message(&ctx, text, app.toasts);
            }
        }
        MenuChoice::Entry(MenuEntry::CopyImage) => {
            if let Some(file) = &target.file {
                let url = attachments::attachment_url(file.id);
                clipboard::copy_image(&ctx, client, &url);
            }
        }
        MenuChoice::Entry(MenuEntry::CopyFileLink) => {
            if let Some(file) = &target.file {
                let url = client.http().url(&attachments::attachment_url(file.id));
                clipboard::copy_place_link(&ctx, &url, app.toasts);
            }
        }
        MenuChoice::Entry(MenuEntry::OpenOriginal) => {
            if let Some(file) = &target.file {
                let url = client.http().url(&attachments::attachment_url(file.id));
                open_message_link(&ctx, app, &url);
            }
        }
        MenuChoice::Entry(MenuEntry::SaveFile) => {
            if let Some(file) = &target.file {
                let url = attachments::download_url(file.id);
                attachments::download(&ctx, client, &url, &file.filename);
            }
        }
        MenuChoice::Entry(MenuEntry::CopyLink) => {
            if let Some(link) = &target.link {
                clipboard::copy_message(&ctx, link, app.toasts);
            }
        }
        MenuChoice::Entry(MenuEntry::OpenLink) => {
            if let Some(link) = &target.link {
                open_message_link(&ctx, app, link);
            }
        }
        MenuChoice::Entry(MenuEntry::CopyMessageLink) => {
            let link = client.http().url(&message_path(conv.server, channel, id));
            clipboard::copy_place_link(&ctx, &link, app.toasts);
        }
        MenuChoice::Entry(MenuEntry::Reply) => {
            let composer = chat.composers.entry(channel).or_default();
            let notify = !ctx.input(|i| i.modifiers.shift);
            composer.reply = Some(super::composer::Replying::to(&message, notify));
            composer.focus = true;
        }
        MenuChoice::Entry(MenuEntry::Forward) => {
            let path = message_path(conv.server, channel, id);
            let dialog = super::forward::ForwardDialog::new(&message, path, names, channels);
            chat.forward = Some(dialog);
        }
        MenuChoice::Entry(MenuEntry::Edit) => {
            pane.edit_message(id, &message.content, &conv.members);
        }
        MenuChoice::Entry(MenuEntry::ViewReactions) => {
            pane.reactors = shown.into_iter().next().map(|first| (id, first.emoji));
        }
        MenuChoice::Entry(MenuEntry::CopyText) => {
            let text = written(&message, conv);
            clipboard::copy_message(&ctx, &text, app.toasts);
        }
        MenuChoice::Entry(MenuEntry::Pin) => {
            client.pin_with_undo(channel, id, texts::pins_done().to_owned())
        }
        MenuChoice::Entry(MenuEntry::Unpin) => client.set_pin(channel, id, false),
        MenuChoice::Entry(MenuEntry::Save) => {
            client.change_bookmark(id, BookmarkChange::Save);
        }
        MenuChoice::Entry(MenuEntry::Unsave) => {
            client.change_bookmark(id, BookmarkChange::Remove);
        }
        MenuChoice::Entry(MenuEntry::Remind | MenuEntry::ChangeReminder) => {
            crate::screens::shell::overlays::open_reminder(&ctx, client, id);
        }
        MenuChoice::Entry(MenuEntry::MarkUnread) => {
            pane.hold = Some(super::hold::UnreadHold::begin(pane.at_latest));
            client.mark_unread(channel, id);
        }
        MenuChoice::Entry(MenuEntry::Report) => {
            chat.requests.push(super::ChatRequest::Report {
                message: id,
                author: message.author.id,
                name: message.author.shown_name().to_owned(),
            });
        }
        MenuChoice::Entry(MenuEntry::Flag) => {
            let text = if message.content.is_empty() {
                let names = message.attachments.iter().map(|f| f.shown_name());
                names.collect::<Vec<_>>().join(", ")
            } else {
                written(&message, conv)
            };
            chat.requests.push(super::ChatRequest::Flag {
                message: id,
                name: message.author.shown_name().to_owned(),
                excerpt: gelabber_client::store::excerpt(&text),
            });
        }
        MenuChoice::Entry(MenuEntry::BanAccount) => {
            if let Some(server) = ban_server {
                crate::screens::shell::overlays::ask(
                    &ctx,
                    crate::screens::shell::overlays::Question::ban(
                        server,
                        message.author.id,
                        message.author.shown_name(),
                    ),
                );
            }
        }
        MenuChoice::Entry(MenuEntry::Delete) => {
            super::delete_question::delete(client, pane, id, ctx.input(|i| i.modifiers.shift));
        }
        MenuChoice::Remind(at) => {
            client.change_bookmark(id, BookmarkChange::Remind(at));
            pane.reminding = Some((id, at));
        }
    }
}

/// Confirms a reminder set from the menu once the server has it; a refusal
/// is a toast of its own.
fn say_reminder(app: &mut AppCtx, pane: &mut PaneState) {
    let Some((message, at)) = pane.reminding else {
        return;
    };
    let op = BookmarkChange::Remind(at).op(message);
    match app.client.with_state(|s| s.op(&op).cloned()) {
        Some(OpState::Pending) => return,
        Some(OpState::Done) => {
            let when = time::format_ahead(at, app.client.http().server_now());
            app.toasts.notify(texts::bookmarks_reminder_set(&when));
        }
        _ => {}
    }
    pane.reminding = None;
}

struct Menu<'a> {
    lines: &'a [Line],
    /// The file it is also about.
    file: Option<&'a Attachment>,
    /// The first reactions, and whether I gave each; none where nobody may
    /// react.
    quick: &'a [(String, bool)],
    soon: &'a [Soon],
    /// "Löschen", and whether it asks first.
    delete: Option<bool>,
}

impl Menu<'_> {
    /// Draws it; returns whether it stays open and what was picked.
    fn show(
        &self,
        ui: &mut Ui,
        id: Uuid,
        anchor: Rect,
        keyboard: bool,
        open: &mut Option<Open>,
    ) -> (bool, Option<MenuChoice>) {
        let ctx = ui.ctx().clone();
        let entries = open.and_then(|sub| self.lines.get(sub.line)?.entries());
        // Esc closes the group first.
        if let Some(sub) = *open
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.close_group(&ctx, sub, open);
        }
        self.keys(ui, entries, open);
        let inside = open.is_some_and(|sub| !self.fits_beside(ui, sub));
        let mut chosen = None;
        let mut turn = None;
        let stays = Popover::new(("message-menu", id), anchor)
            .takes_focus(keyboard)
            .align_end()
            .min_width(WIDTH + INSET)
            .also_inside(open.and_then(|sub| sub.rect))
            .show(&ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                match (*open, entries) {
                    (Some(sub), Some(entries)) if inside => {
                        if back(ui) {
                            turn = Some(None);
                        }
                        rule(ui);
                        chosen = self.group(ui, entries, sub.focus, WIDTH);
                    }
                    _ => (chosen, turn) = self.lines(ui, *open),
                }
            })
            .is_some();
        if let Some(sub) = open.as_mut().filter(|_| !inside)
            && let Some(entries) = entries
        {
            let width = self.group_width(ui, entries);
            let mut rect = None;
            let picked = Popover::new(("message-menu-group", id, sub.line), sub.row)
                .beside(sub.menu)
                .takes_focus(sub.focus)
                .min_width(width + INSET)
                .show(&ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    rect = Some(popover::panel(ui.ctx()));
                    self.group(ui, entries, sub.focus, width)
                });
            if sub.rect != rect {
                sub.rect = rect;
                ctx.request_repaint();
            }
            chosen = chosen.or(picked.flatten());
        }
        if let Some(sub) = open.as_mut().filter(|s| s.focus) {
            // Its first entry has the focus, in the pass that counts.
            let first = row_menu::item_id(1, 0);
            sub.focus = ctx.memory(|m| m.focused()) != Some(first);
        }
        match turn {
            Some(Some(sub)) => {
                *open = Some(sub);
                ctx.request_repaint();
            }
            Some(None) => {
                if let Some(sub) = *open {
                    self.close_group(&ctx, sub, open);
                }
            }
            None => {}
        }
        (stays, chosen)
    }

    fn close_group(&self, ctx: &egui::Context, sub: Open, open: &mut Option<Open>) {
        *open = None;
        let line = row_menu::item_id(0, self.quick.len() + 1 + sub.line);
        // Esc took the focus away already.
        if crate::widgets::keyboard_focus(ctx) {
            ctx.memory_mut(|m| m.request_focus(line));
        }
        ctx.request_repaint();
    }

    /// ↑ and ↓ walk the lines, → opens a group and ← closes it.
    fn keys(&self, ui: &Ui, entries: Option<&[MenuEntry]>, open: &mut Option<Open>) {
        let ctx = ui.ctx();
        let line = |i: usize| self.quick.len() + 1 + i;
        let mut items: Vec<usize> = Vec::new();
        if !self.quick.is_empty() {
            items.extend(0..=self.quick.len());
        }
        for (i, entry) in self.lines.iter().enumerate() {
            items.push(line(i));
            if let Line::Later(_) = entry {
                items.extend((0..self.soon.len()).map(|n| SOON + n));
            }
        }
        items.extend(self.delete.map(|_| DELETE));
        row_menu::walk(ui, 0, &items);
        let focused = ctx.memory(|m| m.focused());
        if let (Some(sub), Some(entries)) = (*open, entries) {
            let mut items: Vec<usize> = (0..entries.len()).collect();
            if !self.fits_beside(ui, sub) {
                items.push(BACK);
            }
            row_menu::walk(ui, 1, &items);
            if items
                .iter()
                .any(|i| focused == Some(row_menu::item_id(1, *i)))
                && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft))
            {
                self.close_group(ctx, sub, open);
            }
        }
    }

    /// Whether the group has room right or left of the menu.
    fn fits_beside(&self, ui: &Ui, sub: Open) -> bool {
        let entries = self.lines.get(sub.line).and_then(Line::entries);
        let width = self.group_width(ui, entries.unwrap_or_default()) + INSET + 4.0;
        let room = ui.ctx().content_rect().shrink(8.0);
        sub.menu.right() + width <= room.right() || sub.menu.left() - width >= room.left()
    }

    fn group_width(&self, ui: &Ui, entries: &[MenuEntry]) -> f32 {
        let wide = |e: &MenuEntry| {
            Block::single(ui, e.in_group().1, text::UI, egui::Color32::PLACEHOLDER).width()
        };
        (38.0 + entries.iter().map(wide).fold(0.0, f32::max) + 14.0).ceil()
    }

    fn group(
        &self,
        ui: &mut Ui,
        entries: &[MenuEntry],
        focus: bool,
        width: f32,
    ) -> Option<MenuChoice> {
        let mut chosen = None;
        for (i, entry) in entries.iter().enumerate() {
            let id = row_menu::item_id(1, i);
            if focus && i == 0 {
                ui.memory_mut(|m| m.request_focus(id));
                crate::widgets::set_keyboard_focus(ui.ctx(), true);
            }
            if row_menu::row(ui, id, entry_look(entry.in_group()), width).clicked() {
                chosen = Some(MenuChoice::Entry(*entry));
            }
        }
        chosen
    }

    /// The menu itself. Beside what was picked: the group to open, or
    /// `None` to close the open one.
    #[allow(clippy::type_complexity)]
    fn lines(&self, ui: &mut Ui, open: Option<Open>) -> (Option<MenuChoice>, Option<Option<Open>>) {
        let mut chosen = None;
        let mut turn = None;
        // A group follows the moving pointer, not one that lies there while
        // the keyboard walks the menu.
        let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        let top = ui.cursor().top();
        if !self.quick.is_empty() {
            chosen = self.reactions(ui);
            rule(ui);
        }
        let above = ui.cursor().top() - top;
        let below = if self.delete.is_some() {
            LINE + CELL
        } else {
            0.0
        };
        let window = ui.ctx().content_rect().height() - 16.0 - 2.0 * INSET;
        let room = (window - above - below).max(2.0 * CELL);
        let menu = popover::panel(ui.ctx());
        let area = ScrollArea::vertical().max_height(room).id_salt("lines");
        let elevated = Theme::of(ui.ctx()).c.elevated;
        scroll::soft(ui, area, elevated, 8.0, |ui| {
            let mut after_target = false;
            for (i, line) in self.lines.iter().enumerate() {
                if after_target && !line.of_target() {
                    rule(ui);
                }
                after_target = line.of_target();
                let id = row_menu::item_id(0, self.quick.len() + 1 + i);
                let mut on = false;
                let response = match line {
                    Line::Entry(entry) => {
                        let response = row_menu::row(ui, id, entry.row(self.file), WIDTH);
                        if response.clicked() {
                            chosen = Some(MenuChoice::Entry(*entry));
                        }
                        response
                    }
                    Line::Later(saved) => {
                        let (response, picked) = later(ui, id, *saved, self.soon);
                        chosen = picked.or(chosen.take());
                        response
                    }
                    Line::Group(..) => {
                        on = open.is_some_and(|sub| sub.line == i);
                        let look = RowLook {
                            expanded: Some(on),
                            icon: Some(line.look(self.file).0),
                            label: line.look(self.file).1,
                            ..RowLook::default()
                        };
                        let response = row_menu::row(ui, id, look, WIDTH);
                        let sub = Open {
                            line: i,
                            focus: false,
                            row: response.rect,
                            menu,
                            rect: None,
                        };
                        let right = response.has_focus()
                            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight));
                        let by_key =
                            right || response.clicked() && crate::widgets::keyboard_focus(ui.ctx());
                        if by_key {
                            turn = Some(Some(Open { focus: true, ..sub }));
                        } else if !on
                            && (response.clicked()
                                || moved && response.hovered() && self.fits_beside(ui, sub))
                        {
                            turn = Some(Some(sub));
                        }
                        response
                    }
                };
                if !on && turn.is_none() && open.is_some() && moved && response.hovered() {
                    turn = Some(None);
                }
            }
        });
        if let Some(asks) = self.delete {
            rule(ui);
            let look = RowLook {
                label: common::delete(),
                icon: Some(Icon::Trash),
                // Held, it skips the question.
                aside: asks.then(shell::keys_shift),
                danger: true,
                ..RowLook::default()
            };
            let response = row_menu::row(ui, row_menu::item_id(0, DELETE), look, WIDTH);
            if response.clicked() {
                chosen = Some(MenuChoice::Entry(MenuEntry::Delete));
            } else if moved && response.hovered() && open.is_some() {
                turn = Some(None);
            }
        }
        (chosen, turn)
    }

    fn reactions(&self, ui: &mut Ui) -> Option<MenuChoice> {
        let theme = Theme::of(ui.ctx());
        let c = theme.c;
        let (line, _) = ui.allocate_exact_size(vec2(WIDTH, CELL), Sense::hover());
        let mut chosen = None;
        for i in 0..=self.quick.len() {
            let left = line.left() + i as f32 * (CELL + CELL_GAP);
            let cell = Rect::from_min_size(pos2(left, line.top()), vec2(CELL, CELL));
            let response = ui.interact(cell, row_menu::item_id(0, i), Sense::click());
            let quick = self.quick.get(i);
            let given = quick.is_some_and(|(_, given)| *given);
            let rest = if given { c.selected } else { c.elevated };
            let on = response.hovered();
            let fill = eased(ui.ctx(), response.id.with("fill"), on, rest, c.hover);
            ui.painter()
                .rect_filled(cell, corner(theme.radius.sm), fill);
            if on {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let label = match quick {
                Some((emoji, true)) => texts::menu_remove_reaction(emoji),
                Some((emoji, false)) => texts::menu_react_with(emoji),
                None => texts::menu_other_reaction().to_owned(),
            };
            crate::widgets::announce(&response, egui::Role::MenuItem, &label);
            popover::focus_first(&response);
            if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring_edge(ui.painter(), cell, theme.radius.sm, &theme);
            }
            match quick {
                Some((emoji, given)) => {
                    let glyph = Block::single(ui, emoji, text::glyph(20.0), c.text);
                    glyph.paint(ui.painter(), cell.center() - glyph.size() / 2.0);
                    if response.clicked() {
                        chosen = Some(MenuChoice::React(emoji.clone(), !given));
                    }
                }
                None => {
                    let ink = if on { c.text } else { c.muted };
                    let size = crate::icons::MD;
                    crate::icons::paint_centered(ui.painter(), Icon::Plus, cell, size, ink);
                    if response.clicked() {
                        chosen = Some(MenuChoice::Picker);
                    }
                }
            }
        }
        chosen
    }
}

/// "Später": a click saves the message or takes it out again, a button
/// beside it saves it with a reminder.
fn later(ui: &mut Ui, id: Id, saved: Saved, soon: &[Soon]) -> (egui::Response, Option<MenuChoice>) {
    let look = RowLook {
        label: texts::menu_later(),
        icon: Some(Icon::Bookmark),
        checked: (saved != Saved::No).then_some(true),
        ..RowLook::default()
    };
    let response = row_menu::row(ui, id, look, WIDTH);
    let mut chosen = None;
    if response.clicked() {
        let entry = if saved == Saved::No {
            MenuEntry::Save
        } else {
            MenuEntry::Unsave
        };
        chosen = Some(MenuChoice::Entry(entry));
    }
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let high = 24.0;
    let mut right = response.rect.right() - 6.0;
    for (n, (name, short, at)) in soon.iter().enumerate().rev() {
        let label = Block::single(ui, short, text::META, c.text);
        let size = vec2(label.width() + 16.0, high);
        let place = pos2(right - size.x, response.rect.center().y - high / 2.0);
        let button = Rect::from_min_size(place, size);
        let on = ui.interact(button, row_menu::item_id(0, SOON + n), Sense::click());
        crate::widgets::announce(&on, egui::Role::MenuItem, name);
        let fill = if on.hovered() { c.selected } else { c.elevated };
        ui.painter().rect(
            button,
            corner(theme.radius.sm),
            fill,
            crate::widgets::line(ui.ctx(), c.border),
            egui::StrokeKind::Inside,
        );
        label.paint(ui.painter(), button.center() - label.size() / 2.0);
        if on.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if on.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), button, theme.radius.sm, &theme);
        }
        if on.clicked() {
            chosen = Some(MenuChoice::Remind(*at));
        }
        right = button.left() - 6.0;
    }
    (response, chosen)
}

/// Back from a group that took the menu's place.
fn back(ui: &mut Ui) -> bool {
    let look = RowLook {
        label: common::back(),
        // Keeps the icon's room.
        checked: Some(false),
        ..RowLook::default()
    };
    let response = row_menu::row(ui, row_menu::item_id(1, BACK), look, WIDTH);
    crate::widgets::announce(&response, egui::Role::MenuItem, common::back());
    let size = crate::icons::MD;
    let at = pos2(
        response.rect.left() + 10.0,
        response.rect.center().y - size / 2.0,
    );
    let muted = Theme::of(ui.ctx()).c.muted;
    crate::icons::paint_turned(ui.painter(), Icon::Chevron, at, size, muted, 1);
    response.clicked()
}

/// The line between two groups.
fn rule(ui: &mut Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(WIDTH, LINE), Sense::hover());
    let theme = Theme::of(ui.ctx());
    let across = line.x_range();
    crate::widgets::hairline_h(ui.painter(), &theme, across, line.top() + 4.0);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuEntry {
    CopySelection,
    CopyImage,
    /// The address of the file (GEL-132).
    CopyFileLink,
    OpenOriginal,
    SaveFile,
    CopyLink,
    OpenLink,
    Reply,
    /// Into other conversations (GEL-151).
    Forward,
    Edit,
    CopyText,
    /// The message's own address (GEL-310).
    CopyMessageLink,
    /// For this account alone, later (GEL-120).
    Save,
    Unsave,
    Remind,
    ChangeReminder,
    /// The conversation unread from this message on (GEL-225).
    MarkUnread,
    /// Who reacted (GEL-100).
    ViewReactions,
    /// For the whole conversation (GEL-116).
    Pin,
    Unpin,
    /// Someone else's message to the server's moderators (GEL-136).
    Flag,
    /// Someone else's message to the operator (GEL-131).
    Report,
    /// The account of a former member, for a moderator (GEL-121).
    BanAccount,
    Delete,
}

impl MenuEntry {
    /// Whether it is about what was clicked, not the whole message.
    fn of_target(self) -> bool {
        matches!(
            self,
            Self::CopySelection
                | Self::CopyImage
                | Self::CopyFileLink
                | Self::OpenOriginal
                | Self::SaveFile
                | Self::CopyLink
                | Self::OpenLink
        )
    }

    /// `file`: the one the menu is also about.
    fn look(self, file: Option<&Attachment>) -> (Icon, &'static str) {
        match self {
            Self::CopySelection => (Icon::Copy, texts::menu_copy_selection()),
            Self::CopyImage => (Icon::Copy, texts::image_copy()),
            Self::CopyFileLink => (Icon::Link, texts::place_link_copy()),
            Self::OpenOriginal => (Icon::External, texts::menu_open_original()),
            Self::SaveFile if file.is_some_and(is_picture) => (Icon::Download, texts::image_save()),
            Self::SaveFile => (Icon::Download, common::save()),
            Self::CopyLink => (Icon::Copy, texts::menu_copy_link()),
            Self::OpenLink => (Icon::Link, texts::menu_open_link()),
            Self::Reply => (Icon::Reply, texts::row_reply()),
            Self::Forward => (Icon::Forward, texts::forward_action()),
            Self::Edit => (Icon::Pencil, texts::row_edit()),
            Self::ViewReactions => (Icon::Smile, texts::menu_view_reactions()),
            Self::CopyText => (Icon::Copy, texts::menu_copy_text()),
            Self::CopyMessageLink if file.is_some() => {
                (Icon::Link, texts::menu_copy_message_link())
            }
            Self::CopyMessageLink => (Icon::Link, texts::place_link_copy()),
            Self::Pin => (Icon::Pin, texts::menu_pin()),
            Self::Unpin => (Icon::Pin, texts::pins_unpin()),
            Self::Save | Self::Unsave => (Icon::Bookmark, texts::menu_later()),
            Self::Remind => (Icon::Clock, texts::bookmarks_remind_me()),
            Self::ChangeReminder => (Icon::Clock, texts::bookmarks_change_reminder()),
            Self::MarkUnread => (Icon::EyeOff, texts::menu_mark_unread()),
            Self::Report => (Icon::Warning, texts::menu_report()),
            Self::Flag => (Icon::Warning, texts::menu_flag()),
            Self::BanAccount => (Icon::Lock, texts::menu_ban_account()),
            Self::Delete => (Icon::Trash, common::delete()),
        }
    }

    /// [`Self::look`] in a group, whose name says what is copied from.
    fn in_group(self) -> (Icon, &'static str) {
        match self {
            Self::CopyMessageLink => (Icon::Link, texts::menu_link()),
            _ => self.look(None),
        }
    }

    fn row(self, file: Option<&Attachment>) -> RowLook<'static> {
        entry_look(self.look(file))
    }
}

fn entry_look((icon, label): (Icon, &'static str)) -> RowLook<'static> {
    RowLook {
        icon: Some(icon),
        label,
        ..RowLook::default()
    }
}

fn is_picture(file: &Attachment) -> bool {
    attachments::is_image(&file.content_type)
}

/// A line of the menu between the reactions and "Löschen".
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Entry(MenuEntry),
    /// "Später", with what the account has of the message.
    Later(Saved),
    /// Entries of their own beside the menu.
    Group(Group, Vec<MenuEntry>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Copy,
    More,
}

impl Line {
    /// A group of one entry is that entry.
    fn group(group: Group, entries: Vec<MenuEntry>) -> Option<Self> {
        match entries[..] {
            [] => None,
            [one] => Some(Self::Entry(one)),
            _ => Some(Self::Group(group, entries)),
        }
    }

    fn entries(&self) -> Option<&[MenuEntry]> {
        match self {
            Self::Group(_, entries) => Some(entries),
            _ => None,
        }
    }

    fn of_target(&self) -> bool {
        matches!(self, Self::Entry(entry) if entry.of_target())
    }

    fn look(&self, file: Option<&Attachment>) -> (Icon, &'static str) {
        match self {
            Self::Entry(entry) => entry.look(file),
            Self::Later(_) => MenuEntry::Save.look(file),
            Self::Group(Group::Copy, _) => (Icon::Copy, common::copy()),
            Self::Group(Group::More, _) => (Icon::More, texts::menu_more()),
        }
    }
}

/// What the account has of a message it can save for later (GEL-120).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Saved {
    No,
    Bookmark,
    Reminder,
}

/// Which lines the message's menu may show, besides those `target` decides.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct MenuRights {
    pub reply: bool,
    pub forward: bool,
    pub edit: bool,
    /// Someone reacted.
    pub reactions: bool,
    /// The message has text to copy.
    pub text: bool,
    pub report: bool,
    pub flag: bool,
    pub ban: bool,
    /// Whether the message is pinned; `None` where it cannot be changed.
    pub pinned: Option<bool>,
    /// `None` where it cannot be saved.
    pub saved: Option<Saved>,
    /// Anything but a preview of the server as a role (GEL-110).
    pub mark_unread: bool,
}

/// The menu's lines between the reactions and "Löschen", in order.
pub(super) fn menu_lines(target: &row::MenuTarget, rights: MenuRights) -> Vec<Line> {
    let file = target.file.is_some();
    let picture = target.file.as_deref().is_some_and(is_picture);
    let only = |entries: &[(bool, MenuEntry)]| -> Vec<MenuEntry> {
        let shown = entries.iter().filter(|(shown, _)| *shown);
        shown.map(|(_, entry)| *entry).collect()
    };
    let first = only(&[
        (target.selection.is_some(), MenuEntry::CopySelection),
        (picture, MenuEntry::CopyImage),
        (file, MenuEntry::CopyFileLink),
        (picture, MenuEntry::OpenOriginal),
        (file, MenuEntry::SaveFile),
        (target.link.is_some(), MenuEntry::CopyLink),
        (target.link.is_some(), MenuEntry::OpenLink),
        (rights.reply, MenuEntry::Reply),
        (rights.forward, MenuEntry::Forward),
        (rights.edit, MenuEntry::Edit),
    ]);
    let copy = only(&[
        (rights.text, MenuEntry::CopyText),
        (true, MenuEntry::CopyMessageLink),
    ]);
    let reminder = rights.saved == Some(Saved::Reminder);
    let more = only(&[
        (rights.saved.is_some() && !reminder, MenuEntry::Remind),
        (reminder, MenuEntry::ChangeReminder),
        (rights.mark_unread, MenuEntry::MarkUnread),
        (rights.reactions, MenuEntry::ViewReactions),
        (rights.pinned == Some(false), MenuEntry::Pin),
        (rights.pinned == Some(true), MenuEntry::Unpin),
        (rights.flag, MenuEntry::Flag),
        (rights.report, MenuEntry::Report),
        (rights.ban, MenuEntry::BanAccount),
    ]);
    let mut lines: Vec<Line> = first.into_iter().map(Line::Entry).collect();
    lines.extend(Line::group(Group::Copy, copy));
    lines.extend(rights.saved.map(Line::Later));
    lines.extend(Line::group(Group::More, more));
    lines
}
