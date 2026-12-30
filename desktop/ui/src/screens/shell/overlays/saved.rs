//! "Gespeichert" in the inbox (GEL-120): every message the account saved
//! for later, the newest first. One that was deleted or that the account no
//! longer sees says only that.

use egui::{Id, Ui, pos2};
use gelabber_client::store::SavedView;
use gelabber_client::{
    BookmarkChange, ChannelKind, OpState, SavedMessage, SavedRow, State, Timestamp,
};
use gelabber_i18n::{blocks, chat as texts};
use uuid::Uuid;

use super::inbox::{Act, Entry, Names, Spot, open_pressed};
use super::reminder::{self, Reminder};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::platform::notify::rules;
use crate::screens::chat::small_row::{self, Look, Rows, Stop};
use crate::screens::chat::{lookup, time};
use crate::screens::shell::common;
use crate::text;
use crate::theme::Theme;

#[derive(Default)]
pub(super) struct Tab {
    reminding: Option<Reminder>,
}

struct Row {
    id: Uuid,
    /// When the reminder comes, or came and waits for "Erledigt".
    reminder: Option<(String, bool)>,
    shown: Option<Entry>,
    busy: bool,
}

impl Row {
    fn of(s: &State, row: &SavedRow, now: Timestamp) -> Self {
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
            shown: row.saved.as_ref().map(|m| entry(s, m)),
            busy: [BookmarkChange::Done, BookmarkChange::Remove]
                .iter()
                .any(|change| s.op(&change.op(id)) == Some(&OpState::Pending)),
        }
    }
}

fn entry(s: &State, saved: &SavedMessage) -> Entry {
    let message = &saved.message;
    let forum = saved.forum_name.as_deref();
    let spot = Spot {
        server: saved.server_id.zip(saved.server_name.as_deref()),
        kind: saved.channel_kind,
        channel: saved.channel_name(),
        forum: saved.forum_id.zip(forum),
    };
    let path = rules::message_path(
        saved.server_id,
        message.channel_id,
        message.id,
        saved.channel_kind == ChannelKind::Voice,
    );
    Entry::new(s, message, &spot, path)
}

#[derive(Clone, Copy)]
enum Does {
    Done,
    Remind,
    Remove,
}

impl Tab {
    /// A menu or a dialog of its own is open.
    pub fn asking(&self) -> bool {
        self.reminding.is_some()
    }

    /// Asks when to remind, over the list.
    pub fn ask(&mut self, ui: &Ui, app: &mut AppCtx) {
        if let Some(reminding) = &mut self.reminding
            && !reminder::show(ui, app, reminding)
        {
            self.reminding = None;
        }
    }

    /// The list; returns the servers its rows name.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        app: &mut AppCtx,
        rows: &mut Rows,
        act: &mut Option<Act>,
    ) -> Vec<Uuid> {
        let now = app.client.http().server_now();
        let (list, names, servers, failed) = app.client.with_state(|s| {
            let failed = matches!(s.op("bookmarks"), Some(OpState::Failed(_)));
            let SavedView::Shown(all) = &s.saved else {
                return (None, Names::of(s, []), Vec::new(), failed);
            };
            let list: Vec<Row> = all.iter().map(|row| Row::of(s, row, now)).collect();
            let names = Names::of(s, list.iter().filter_map(|row| row.shown.as_ref()));
            let servers = all.iter().filter_map(|row| row.saved.as_ref()?.server_id);
            (Some(list), names, servers.collect(), failed)
        });
        if failed && lookup::reload(ui, blocks::area_load_failed()) {
            app.client.load_bookmarks();
        }
        let Some(list) = list else {
            if !failed {
                lookup::loading(ui, Id::unique("inbox-saved"));
            }
            return servers;
        };
        if list.is_empty() {
            lookup::note(ui, texts::bookmarks_empty());
        }
        for row in &list {
            let Some(does) = show_row(ui, app, rows, &names, row) else {
                continue;
            };
            let change = match does {
                Does::Done => BookmarkChange::Done,
                Does::Remove => BookmarkChange::Remove,
                Does::Remind => {
                    self.reminding = Some(Reminder::new(ui.ctx(), app.client, row.id));
                    continue;
                }
            };
            app.client.change_bookmark(row.id, change);
        }
        open_pressed(rows, list.iter().filter_map(|row| row.shown.as_ref()), act);
        servers
    }
}

fn show_row(ui: &mut Ui, app: &AppCtx, rows: &mut Rows, names: &Names, row: &Row) -> Option<Does> {
    let mut does = Vec::new();
    let mut actions = Vec::new();
    if row.shown.is_some() {
        if row.reminder.is_some() {
            does.push(Does::Done);
            actions.push((Icon::Check, texts::bookmarks_done()));
        }
        does.push(Does::Remind);
        actions.push(match row.reminder {
            Some(_) => (Icon::Clock, texts::bookmarks_change_reminder()),
            None => (Icon::Clock, texts::bookmarks_remind_me()),
        });
    }
    does.push(Does::Remove);
    actions.push((Icon::Close, texts::bookmarks_remove()));
    let pressed = match &row.shown {
        Some(entry) => {
            let look = Look {
                note: row
                    .reminder
                    .as_ref()
                    .map(|(words, due)| (words.as_str(), *due)),
                actions: &actions,
                busy: row.busy,
                ..Look::default()
            };
            names.row(ui, app, rows, entry, look).action
        }
        None => gone(ui, rows, row, &actions),
    };
    pressed.map(|n| does[n])
}

/// Only that it is gone.
fn gone(ui: &mut Ui, rows: &mut Rows, row: &Row, actions: &[(Icon, &str)]) -> Option<usize> {
    const SIGN: f32 = 24.0;
    let c = Theme::of(ui.ctx()).c;
    let stop = Stop {
        list: Uuid::nil(),
        channel: Uuid::nil(),
        message: row.id,
    };
    let words = texts::bookmarks_gone();
    let plate = small_row::plate(ui, rows, stop, SIGN, words)?;
    let sign = egui::Rect::from_min_size(plate.at.min, egui::Vec2::splat(SIGN));
    icons::paint_centered(ui.painter(), Icon::Bookmark, sign, icons::SM, c.muted);
    let left = sign.right() + crate::theme::space::S2;
    let style = text::UI.weight(400.0);
    let line = common::line(ui, words, style, c.muted, plate.at.right() - left);
    let at = pos2(left, plate.at.center().y - line.height() / 2.0);
    line.paint(ui.painter(), at);
    plate.actions(ui, rows, actions, row.busy)
}
