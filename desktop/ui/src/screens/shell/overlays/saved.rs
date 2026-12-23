//! "Gespeichert" (GEL-120): every message the account saved for later, the
//! newest bookmark first. One that was deleted or that the account no
//! longer sees says only that.

use std::collections::HashSet;

use egui::{Align, Layout, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::store::SavedView;
use gelabber_client::{
    AuthorKind, BookmarkChange, ChannelKind, OpState, SavedMessage, SavedRow, State, Timestamp,
};
use gelabber_i18n::{blocks, chat as texts, common as words, forums};
use uuid::Uuid;

use super::reminder::{self, ReminderDialog};
use super::scheduled::{TEXT_ROWS, muted, rule, say, with_icon};
use crate::app::AppCtx;
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::platform::notify::rules;
use crate::screens::chat::mentions::{self, Channels, Member};
use crate::screens::chat::{delete_question, time};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, space};
use crate::widgets::{Button, Modal, ModalWidth};

#[derive(Default)]
pub struct SavedDialog {
    /// Takes the list's place while it asks.
    reminding: Option<ReminderDialog>,
    /// The servers asked for, whose members and channels the texts name.
    servers: HashSet<Uuid>,
}

struct Row {
    id: Uuid,
    /// When the reminder comes, or came and waits for "Erledigt".
    reminder: Option<(String, bool)>,
    shown: Option<Shown>,
    busy: bool,
}

struct Shown {
    /// Behind a content notice not confirmed yet (GEL-264): only where it
    /// is.
    hidden: bool,
    place: String,
    /// Opens the conversation at the message.
    path: String,
    author: String,
    kind: AuthorKind,
    written: String,
    text: String,
    files: Vec<String>,
}

impl Row {
    fn of(s: &State, row: &SavedRow, channels: &Channels, now: Timestamp) -> Self {
        let mark = row.bookmark;
        let id = mark.message_id;
        Self {
            id,
            reminder: mark.remind_at.map(|at| {
                let when = time::format_ahead(at, now);
                let line = if mark.due {
                    texts::bookmarks_due(&when)
                } else {
                    texts::bookmarks_reminder_set(&when)
                };
                (line, mark.due)
            }),
            shown: row.saved.as_ref().map(|m| Shown::of(s, m, channels, now)),
            busy: [BookmarkChange::Done, BookmarkChange::Remove]
                .iter()
                .any(|change| s.op(&change.op(id)) == Some(&OpState::Pending)),
        }
    }
}

impl Shown {
    fn of(s: &State, saved: &SavedMessage, channels: &Channels, now: Timestamp) -> Self {
        let message = &saved.message;
        let peer = saved.peer.as_ref();
        let members = match saved.server_id {
            Some(server) => s
                .detail(server)
                .map(mentions::server_members)
                .unwrap_or_default(),
            None => {
                let peer = peer.map(|p| Member::person(p.id, p.shown_name()));
                let me = s.me().map(|me| Member::person(me.id, &me.name));
                peer.into_iter().chain(me).collect()
            }
        };
        let files = message.attachments.iter().filter(|f| f.voice.is_none());
        let hidden = saved.server_id.is_some_and(|server| {
            s.content_hidden(server, saved.forum_id.unwrap_or(message.channel_id))
        });
        Self {
            hidden,
            place: place(s, saved, hidden),
            path: rules::message_path(
                saved.server_id,
                message.channel_id,
                message.id,
                saved.channel_kind == ChannelKind::Voice,
            ),
            author: message.author.shown_name().to_owned(),
            kind: message.author.kind(),
            written: time::format_when(message.created_at, now),
            text: delete_question::excerpt(message, &mentions::names(&members), channels),
            files: files
                .map(|f| match f.spoiler {
                    true => texts::attachment_spoiler().to_owned(),
                    false => f.shown_name(),
                })
                .collect(),
        }
    }
}

/// `hidden`: behind a content notice, so of a post only its forum.
fn place(s: &State, saved: &SavedMessage, hidden: bool) -> String {
    if saved.channel_kind == ChannelKind::Group {
        // Its name, else its members as the DM list names them (GEL-311).
        return saved
            .stored_channel_name
            .clone()
            .filter(|name| !name.is_empty())
            .or_else(|| s.group(saved.message.channel_id).map(|g| s.group_label(g)))
            .unwrap_or_else(|| texts::schedule_group().to_owned());
    }
    match (&saved.stored_channel_name, &saved.server_name) {
        (Some(title), Some(server)) if let Some(forum) = &saved.forum_name => {
            let title = if hidden { "" } else { title };
            format!("{} · {server}", forums::place(forum, title))
        }
        (Some(_), Some(server)) => format!("#{} · {server}", saved.channel_name()),
        _ => saved
            .peer
            .as_ref()
            .map(|p| format!("@{}", p.shown_name()))
            .unwrap_or_default(),
    }
}

enum Act {
    Retry,
    Jump(String),
    Done(Uuid),
    Remind(Uuid),
    Remove(Uuid),
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, dialog: &mut SavedDialog) -> bool {
    let ctx = ui.ctx().clone();
    if let Some(reminding) = &mut dialog.reminding {
        if !reminder::show(&ctx, app, reminding) {
            dialog.reminding = None;
        }
        return true;
    }
    let now = app.client.http().server_now();
    let (rows, load, servers) = app.client.with_state(|s| {
        let SavedView::Shown(all) = &s.saved else {
            return (None, s.op("bookmarks").cloned(), HashSet::new());
        };
        let channels = mentions::known_channels(s);
        let rows: Vec<Row> = all.iter().map(|r| Row::of(s, r, &channels, now)).collect();
        let servers = all
            .iter()
            .filter_map(|r| r.saved.as_ref()?.server_id)
            .filter(|id| s.detail(*id).is_none())
            .collect();
        (Some(rows), s.op("bookmarks").cloned(), servers)
    });
    for server in servers {
        if dialog.servers.insert(server) {
            app.client.refresh_server(server);
        }
    }
    let mut act = None;
    let output = Modal::new("saved", texts::bookmarks_title())
        .width(ModalWidth::Large)
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let failed = matches!(load, Some(OpState::Failed(_)));
                if failed {
                    if crate::widgets::load_error(ui, blocks::area_load_failed(), false) {
                        act = Some(Act::Retry);
                    }
                    ui.add_space(space::S4);
                }
                match rows.as_deref() {
                    None if failed => {}
                    None => muted(ui, words::loading()),
                    Some([]) => muted(ui, texts::bookmarks_empty()),
                    Some(rows) => {
                        for (i, row) in rows.iter().enumerate() {
                            if i > 0 {
                                rule(ui);
                            }
                            show_row(ui, row, &mut act);
                        }
                    }
                }
            },
            None,
        );
    let change = |id, change| app.client.change_bookmark(id, change);
    match act {
        Some(Act::Retry) => app.client.load_bookmarks(),
        Some(Act::Jump(path)) => {
            app.nav.navigate(&path);
            return false;
        }
        Some(Act::Done(id)) => change(id, BookmarkChange::Done),
        Some(Act::Remove(id)) => change(id, BookmarkChange::Remove),
        Some(Act::Remind(id)) => dialog.reminding = Some(ReminderDialog::new(app.client, id)),
        None => {}
    }
    !output.close_requested
}

fn show_row(ui: &mut Ui, row: &Row, act: &mut Option<Act>) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    head(ui, row);
    if row.shown.as_ref().is_some_and(|shown| shown.hidden) {
        ui.add_space(space::S1);
        let hidden = gelabber_i18n::servers::content_notice_hidden();
        let block = Block::wrapped(ui, hidden, text::BODY, c.text, width);
        say(ui, &block, hidden);
    } else if let Some(shown) = &row.shown {
        ui.add_space(space::S1);
        author(ui, shown);
        if !shown.text.is_empty() {
            ui.add_space(space::S1);
            let mut job = text::job(&shown.text, text::BODY, c.text, Some(width));
            job.wrap.max_rows = TEXT_ROWS;
            let block = Block::new(ui, job, text::BODY);
            say(ui, &block, &shown.text);
        }
        if !shown.files.is_empty() {
            ui.add_space(space::S1);
            with_icon(ui, Icon::Paperclip, &shown.files.join(", "), c.muted);
        }
    }
    ui.add_space(space::S2);
    super::row(ui, 32.0, 4.0, |ui| {
        let mut button = |button: Button, what: Act| {
            if ui.add(button.small().disabled(row.busy)).clicked() {
                *act = Some(what);
            }
        };
        if let Some(shown) = &row.shown {
            button(
                Button::new(texts::pane_jump()),
                Act::Jump(shown.path.clone()),
            );
            let remind = if row.reminder.is_some() {
                button(
                    Button::new(texts::bookmarks_done()).ghost(),
                    Act::Done(row.id),
                );
                texts::bookmarks_change_reminder()
            } else {
                texts::bookmarks_remind_me()
            };
            button(Button::new(remind).ghost(), Act::Remind(row.id));
        }
        let remove = Button::new(texts::bookmarks_remove()).ghost();
        button(remove, Act::Remove(row.id));
    });
}

/// Where the message is, and its reminder at the end of the line.
fn head(ui: &mut Ui, row: &Row) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let place = match &row.shown {
        Some(shown) => &shown.place,
        None => texts::bookmarks_gone(),
    };
    let reminder = row.reminder.as_ref().map(|(words, due)| {
        let (style, color) = match due {
            true => (text::META.weight(600.0), c.text),
            false => (text::META, c.muted),
        };
        (
            common::line(ui, words, style, color, width * 0.6),
            words,
            color,
        )
    });
    let taken = reminder
        .as_ref()
        .map_or(0.0, |(r, ..)| r.width() + 18.0 + 12.0);
    let name = common::line(ui, place, text::UI, c.muted, width - taken);
    let height = name.height();
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let mut parts = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    say(&mut parts, &name, place);
    if let Some((block, words, color)) = reminder {
        let at = pos2(
            rect.right() - block.width(),
            rect.center().y - block.height() / 2.0,
        );
        block.paint(ui.painter(), at);
        let clock = pos2(at.x - 18.0, rect.center().y - 6.5);
        icons::paint(ui.painter(), Icon::Clock, clock, 13.0, color);
        let response = ui.interact(
            egui::Rect::from_min_size(at, block.size()),
            egui::Id::unique(("saved-reminder", row.id)),
            Sense::hover(),
        );
        crate::widgets::announce(&response, egui::Role::Label, words);
    }
}

/// Who wrote it, and when.
fn author(ui: &mut Ui, shown: &Shown) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let written = common::line(ui, &shown.written, text::META, c.muted, width * 0.4);
    let bot = BotLabel::of(ui, shown.kind);
    let bot_w = bot_label::width(bot.as_ref());
    let room = width - written.width() - 8.0 - bot_w;
    let name = common::line(ui, &shown.author, text::UI.weight(700.0), c.text, room);
    let (rect, response) = ui.allocate_exact_size(vec2(width, name.height()), Sense::hover());
    name.paint(ui.painter(), rect.min);
    if let Some(bot) = &bot {
        bot.paint(ui, pos2(rect.left() + name.width(), rect.center().y));
    }
    let at = pos2(
        rect.left() + name.width() + bot_w + 8.0,
        rect.center().y - written.height() / 2.0,
    );
    written.paint(ui.painter(), at);
    let who = bot_label::spoken(&shown.author, shown.kind);
    let words = format!("{who}, {}", shown.written);
    crate::widgets::announce(&response, egui::Role::Label, &words);
}
