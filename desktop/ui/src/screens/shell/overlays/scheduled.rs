//! "Geplant" in the inbox (GEL-96): every message of the account that is
//! still to go out or could not, over all conversations, to send now,
//! change, move or delete.

use egui::{Event, Id, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{
    ApiError, Attachment, ChannelKind, OpState, Permission, Scheduled, ScheduledChange,
    ScheduledFailure, ScheduledTarget, State, Timestamp,
};
use gelabber_i18n::servers::starter_name;
use gelabber_i18n::{auth, blocks, chat as texts, common as words, forums};
use uuid::Uuid;

use super::inbox::Act;
use super::{ConfirmAction, Question, ask};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::mentions::{self, Channels, Member};
use crate::screens::chat::schedule::AskTime;
use crate::screens::chat::schedule::edit::{Asked, Edit, Names};
use crate::screens::chat::schedule::when::{Outcome, Purpose};
use crate::screens::chat::small_row::{self, Rows, Stop};
use crate::screens::chat::{lookup, markdown, time};
use crate::screens::shell::common;
use crate::text::{self, Block};
use crate::theme::{Theme, space};

const TEXT_ROWS: usize = 4;
/// The sign before a row, and what it is apart from the text.
const SIGN: f32 = 24.0;
const GAP: f32 = space::S2;

#[derive(Default)]
pub(super) struct Tab {
    editing: Option<Edit>,
    /// Its height, and whether it changed just now: then all of it comes
    /// into view, in the frame after too, once the list has the new height.
    reveal: Option<(f32, bool)>,
    /// The message getting another time.
    moving: Option<Move>,
}

struct Move {
    id: Uuid,
    asking: AskTime,
    saving: bool,
}

struct Row {
    id: Uuid,
    target: String,
    /// Where its conversation opens, while the account sees it.
    path: Option<String>,
    when: String,
    reply: bool,
    content: String,
    /// `content` as the list shows it.
    text: String,
    files: Vec<String>,
    failure: Option<&'static str>,
    send_at: Timestamp,
    /// Its conversation is still there.
    sendable: bool,
    names: Names,
    op: Option<OpState>,
}

impl Row {
    fn of(s: &State, m: &Scheduled, channels: &Channels, now: Timestamp) -> Self {
        let place = place(s, m);
        let plain = markdown::plain_text(&m.content);
        Self {
            id: m.id,
            target: place.name,
            path: place.path,
            when: time::format_ahead(m.send_at, now),
            reply: m.reply_to.is_some(),
            content: m.content.clone(),
            text: mentions::readable(&plain, &mentions::names(&place.names.members), channels),
            files: m.attachments.iter().map(file_name).collect(),
            failure: m.failure.map(reason),
            send_at: m.send_at,
            sendable: m.channel_id.is_some(),
            names: place.names,
            op: s.op(&op_key(m.id)).cloned(),
        }
    }

    fn busy(&self) -> bool {
        matches!(self.op, Some(OpState::Pending))
    }

    /// Why the last request for it failed.
    fn error(&self) -> Option<String> {
        match &self.op {
            Some(OpState::Failed(error)) => refusal(error),
            _ => None,
        }
    }
}

fn file_name(file: &Attachment) -> String {
    let name = file.shown_name();
    if file.spoiler {
        format!("{name}, {}", texts::attachment_spoiler())
    } else {
        name
    }
}

fn op_key(id: Uuid) -> String {
    format!("scheduled:{id}")
}

fn refusal(error: &ApiError) -> Option<String> {
    match error.code() {
        // Refused for the conversation, not for the message.
        "not_found" | "forbidden" => {
            let stage = gelabber_client::store::SendStage::Bind;
            Some(crate::rules::send_failure(stage, error, false, chrono::Utc::now()).text)
        }
        _ => crate::toasts::error_text(error),
    }
}

fn reason(failure: ScheduledFailure) -> &'static str {
    match failure {
        ScheduledFailure::NoAccess => texts::schedule_reason_no_access(),
        ScheduledFailure::NoPermission => texts::schedule_reason_no_permission(),
        ScheduledFailure::Blocked => texts::schedule_reason_blocked(),
        ScheduledFailure::PeerDeleted => auth::error_peer_deleted(),
        ScheduledFailure::ServerBlocked => auth::error_server_blocked(),
        ScheduledFailure::MessageRequest => texts::schedule_reason_message_request(),
        ScheduledFailure::AccountInactive => texts::schedule_reason_account_inactive(),
        ScheduledFailure::Files => texts::schedule_reason_files(),
        ScheduledFailure::TooLate => texts::schedule_reason_too_late(),
        ScheduledFailure::Rejected => texts::schedule_reason_rejected(),
    }
}

#[derive(Default)]
struct Place {
    name: String,
    path: Option<String>,
    names: Names,
}

fn place(s: &State, m: &Scheduled) -> Place {
    let me = s.me();
    let my_id = me.map(|me| me.id).unwrap_or_default();
    match &m.target {
        ScheduledTarget::Channel {
            server_id,
            server_name,
            channel_name,
            channel_starter_key,
            forum_name,
            forum_id,
        } => {
            let detail = server_id.and_then(|id| s.detail(id));
            let listed = m.channel_id.map(|id| s.listed_channel(id));
            let channel = detail.and_then(|d| d.channels.iter().find(|c| Some(c.id) == listed));
            let voice = channel.is_some_and(|c| c.kind == ChannelKind::Voice);
            let path = server_id.zip(m.channel_id).map(|(server, channel)| {
                if voice {
                    crate::screens::voice::chat::path(server, channel)
                } else {
                    format!("/s/{server}/c/{channel}")
                }
            });
            let name = match forum_name {
                Some(forum) => {
                    let hidden = server_id
                        .zip(*forum_id)
                        .is_some_and(|(server, forum)| s.content_hidden(server, forum));
                    forums::place(forum, if hidden { "" } else { channel_name })
                }
                None => {
                    let name = starter_name(channel_name, channel_starter_key.as_deref());
                    format!("#{name}")
                }
            };
            Place {
                name: format!("{name}, {server_name}"),
                path,
                names: Names {
                    members: detail.map(mentions::server_members).unwrap_or_default(),
                    mentionable: detail
                        .zip(channel)
                        .map(|(d, c)| mentions::mentionable(d, c))
                        .unwrap_or_default(),
                    keywords: detail.is_some_and(|d| d.server.can(Permission::MentionEveryone)),
                    me: my_id,
                },
            }
        }
        ScheduledTarget::Dm { peer } => {
            let peer_member = peer.as_ref().map(|p| {
                Member::person(p.id, p.shown_name()).with_face(mentions::Face {
                    avatar: p.avatar_url.clone(),
                    username: None,
                    nickname: None,
                    account: None,
                    bot: false,
                })
            });
            let me = me.map(|me| Member::person(me.id, &me.name));
            let members: Vec<Member> = peer_member.into_iter().chain(me).collect();
            Place {
                name: peer.as_ref().map_or_else(
                    || texts::schedule_gone_dm().to_owned(),
                    |p| format!("@{}", p.shown_name()),
                ),
                path: m.channel_id.map(|id| format!("/d/{id}")),
                names: Names {
                    mentionable: members.clone(),
                    members,
                    keywords: false,
                    me: my_id,
                },
            }
        }
        ScheduledTarget::Group { name } => {
            let group = m.channel_id.and_then(|id| s.group(id));
            let members: Vec<Member> = group
                .map(|g| {
                    g.members
                        .iter()
                        .filter(|member| !member.deleted)
                        .map(|member| Member::person(member.id, member.shown_name()))
                        .collect()
                })
                .unwrap_or_default();
            Place {
                name: name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .or_else(|| group.map(|g| s.group_label(g)))
                    .unwrap_or_else(|| texts::schedule_group().to_owned()),
                path: m.channel_id.map(|id| format!("/d/{id}")),
                names: Names {
                    mentionable: members.clone(),
                    members,
                    keywords: false,
                    me: my_id,
                },
            }
        }
        ScheduledTarget::Unknown => Place {
            name: texts::schedule_conversation().to_owned(),
            ..Place::default()
        },
    }
}

#[derive(Clone, Copy)]
enum Does {
    SendNow,
    Edit,
    Move,
    Delete,
}

impl Tab {
    /// A menu or a dialog of its own is open.
    pub fn asking(&self) -> bool {
        self.moving.is_some() || self.editing.as_ref().is_some_and(Edit::asks_time)
    }

    /// An editor holds text that is not saved.
    pub fn dirty(&self) -> bool {
        self.editing.as_ref().is_some_and(Edit::dirty)
    }

    /// The Esc of this frame, while an editor is open: it is for that one.
    pub fn take_escape(&self, ctx: &egui::Context) -> Option<Event> {
        (self.editing.is_some() && !self.asking())
            .then(|| take_escape(ctx))
            .flatten()
    }

    /// Asks for another time, or for one to write into a text, over the
    /// list.
    pub fn ask(&mut self, ui: &Ui, app: &AppCtx) {
        if let Some(edit) = &mut self.editing
            && edit.ask_time(ui.ctx())
        {
            return;
        }
        let Some(moving) = &mut self.moving else {
            return;
        };
        let now = app.client.http().server_now();
        let op = app.client.with_state(|s| s.op(&op_key(moving.id)).cloned());
        let refused = match &op {
            Some(OpState::Failed(error)) => refusal(error),
            _ => None,
        };
        match moving
            .asking
            .show(ui, now, moving.saving, refused.as_deref())
        {
            Outcome::Open => {}
            Outcome::Close => self.moving = None,
            Outcome::Pick(at) => {
                moving.saving = true;
                app.client
                    .change_scheduled(moving.id, ScheduledChange::Time(at));
            }
        }
    }

    /// Forgets what an earlier opening could not do, and asks for the servers
    /// whose names the texts may hold.
    pub fn open(&self, app: &AppCtx) {
        let (failed, missing) = app.client.with_state(|s| {
            let all = || s.scheduled.iter().flat_map(|list| &list.messages);
            let failed: Vec<Uuid> = all()
                .filter(|m| matches!(s.op(&op_key(m.id)), Some(OpState::Failed(_))))
                .map(|m| m.id)
                .collect();
            let mut missing: Vec<Uuid> = all()
                .filter_map(|m| match m.target {
                    ScheduledTarget::Channel { server_id, .. } => server_id,
                    _ => None,
                })
                .filter(|id| s.detail(*id).is_none())
                .collect();
            missing.sort_unstable();
            missing.dedup();
            (failed, missing)
        });
        for id in failed {
            app.client.clear_op(op_key(id));
        }
        for id in missing {
            app.client.refresh_server(id);
        }
    }

    /// Ends an edit or a move that is saved, or whose message is gone.
    fn settle(&mut self, rows: &[Row]) {
        let goes_on = |id: Uuid, saving: &mut bool| {
            let Some(row) = rows.iter().find(|r| r.id == id) else {
                return false;
            };
            if *saving && matches!(row.op, Some(OpState::Failed(_))) {
                *saving = false;
            }
            !*saving || row.busy()
        };
        self.editing
            .take_if(|edit| !goes_on(edit.id, &mut edit.saving));
        self.moving
            .take_if(|moving| !goes_on(moving.id, &mut moving.saving));
    }

    pub fn show(&mut self, ui: &mut Ui, app: &AppCtx, rows: &mut Rows, act: &mut Option<Act>) {
        let now = app.client.http().server_now();
        let (list, load) = app.client.with_state(|s| {
            let channels = mentions::known_channels(s);
            let list = s.scheduled.as_ref().map(|list| {
                let mut all: Vec<&Scheduled> = list.messages.iter().collect();
                all.sort_by_key(|m| (m.failure.is_none(), m.send_at));
                all.into_iter()
                    .map(|m| Row::of(s, m, &channels, now))
                    .collect::<Vec<_>>()
            });
            (list, s.op("scheduled").cloned())
        });
        self.settle(list.as_deref().unwrap_or_default());
        let pending = matches!(load, Some(OpState::Pending));
        let failed = matches!(load, Some(OpState::Failed(_))) || (list.is_none() && !pending);
        if failed && lookup::reload(ui, blocks::area_load_failed()) {
            app.client.load_scheduled();
        }
        let Some(list) = list else {
            if pending {
                lookup::loading(ui, Id::unique("inbox-scheduled"));
            }
            return;
        };
        if list.is_empty() {
            lookup::note(ui, texts::schedule_empty());
        }
        for row in &list {
            let id = row.id;
            if let Some(edit) = self.editing.as_mut().filter(|e| e.id == id) {
                let top = ui.cursor().top();
                let asked = show_edit(ui, app, row, edit);
                let height = ui.cursor().top() - top;
                let last = self.reveal;
                let changed = last.is_none_or(|(before, _)| before != height);
                self.reveal = Some((height, changed));
                if changed || last.is_some_and(|(_, just)| just) {
                    let rows = ui.available_rect_before_wrap().x_range();
                    // Clear of the shade over what scrolls on.
                    let below = ui.spacing().scroll.fade.size;
                    let drawn = Rect::from_x_y_ranges(rows, top..=top + height + below);
                    ui.scroll_to_rect(drawn, None);
                    ui.ctx().request_repaint();
                }
                match asked {
                    Some(Asked::Save(text)) => {
                        app.client.change_scheduled(id, ScheduledChange::Text(text));
                    }
                    Some(Asked::Cancel) => self.editing = None,
                    None => {}
                }
                continue;
            }
            match show_row(ui, rows, row) {
                Some(Does::SendNow) => app.client.change_scheduled(id, ScheduledChange::SendNow),
                Some(Does::Edit) => {
                    app.client.clear_op(op_key(id));
                    let files = !row.files.is_empty();
                    self.editing = Some(Edit::new(id, &row.content, files, &row.names));
                    self.reveal = None;
                }
                Some(Does::Move) => {
                    app.client.clear_op(op_key(id));
                    let anchor = crate::widgets::opener::place(ui.ctx());
                    self.moving = Some(Move {
                        id,
                        asking: AskTime::new(Purpose::Move, anchor, Some(row.send_at)),
                        saving: false,
                    });
                }
                Some(Does::Delete) => ask(
                    ui.ctx(),
                    Question::danger(
                        texts::schedule_delete_title(),
                        Some(texts::schedule_delete_message()),
                        words::delete(),
                        ConfirmAction::DeleteScheduled { id },
                    ),
                ),
                None => {}
            }
        }
        if let Some(stop) = rows.pressed
            && let Some(row) = list.iter().find(|row| row.id == stop.message)
            && let Some(path) = &row.path
        {
            *act = Some(Act::Open(path.clone()));
        }
    }
}

fn take_escape(ctx: &egui::Context) -> Option<Event> {
    ctx.input_mut(|i| {
        let at = i.events.iter().position(|event| {
            matches!(
                event,
                Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                }
            )
        })?;
        Some(i.events.remove(at))
    })
}

/// Where a message goes, and when.
struct Head {
    target: Block,
    when: Block,
}

impl Head {
    fn of(ui: &Ui, row: &Row, width: f32) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let when = common::line(ui, &row.when, text::TIME, c.muted, width * 0.6);
        let room = width - when.width() - GAP;
        let target = common::line(ui, &row.target, text::UI.weight(600.0), c.text, room);
        Self { target, when }
    }

    fn paint(&self, ui: &Ui, at: egui::Pos2) {
        self.target.paint(ui.painter(), at);
        let mid = at.y + self.target.height() / 2.0;
        let left = at.x + self.target.width() + GAP;
        self.when
            .paint(ui.painter(), pos2(left, mid - self.when.height() / 2.0));
    }
}

fn paint_sign(ui: &Ui, row: &Row, at: egui::Pos2) {
    let c = Theme::of(ui.ctx()).c;
    let (icon, color) = match row.failure {
        Some(_) => (Icon::Warning, c.danger),
        None => (Icon::Clock, c.muted),
    };
    let sign = Rect::from_min_size(at, Vec2::splat(SIGN));
    icons::paint_centered(ui.painter(), icon, sign, icons::MD, color);
}

fn show_row(ui: &mut Ui, rows: &mut Rows, row: &Row) -> Option<Does> {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width() - 2.0 * space::S3 - SIGN - GAP;
    let head = Head::of(ui, row, width);
    let mut lines: Vec<(Option<Icon>, Block)> = Vec::new();
    let small = |icon, words: &str| {
        let block = common::line(ui, words, text::META, c.muted, width - 18.0);
        (Some(icon), block)
    };
    if row.reply {
        lines.push(small(Icon::Reply, texts::schedule_is_reply()));
    }
    if !row.content.is_empty() {
        let mut job = text::job(&row.text, text::BODY, c.text, Some(width));
        job.wrap.max_rows = TEXT_ROWS;
        lines.push((None, Block::new(ui, job, text::BODY)));
    }
    if !row.files.is_empty() {
        lines.push(small(Icon::Paperclip, &row.files.join(", ")));
    }
    let failure = row.failure.map(texts::schedule_failed);
    let wrong: Vec<String> = failure.into_iter().chain(row.error()).collect();
    for words in &wrong {
        let block = Block::wrapped(ui, words, text::META, c.danger, width);
        lines.push((None, block));
    }
    let height = head.target.height() + lines.iter().map(|(_, b)| b.height() + 2.0).sum::<f32>();
    let mut label = format!("{}, {}: {}", row.target, row.when, row.text);
    for words in &wrong {
        label = format!("{label} {words}");
    }
    let stop = Stop {
        list: Uuid::nil(),
        channel: Uuid::nil(),
        message: row.id,
    };
    let plate = small_row::plate(ui, rows, stop, height, &label)?;
    paint_sign(ui, row, plate.at.min);
    let x = plate.at.left() + SIGN + GAP;
    let mut y = plate.at.top();
    head.paint(ui, pos2(x, y));
    y += head.target.height();
    for (icon, block) in &lines {
        y += 2.0;
        let mut left = x;
        if let Some(icon) = icon {
            let at = pos2(x, y + (block.height() - icons::SM) / 2.0);
            icons::paint(ui.painter(), *icon, at, icons::SM, c.muted);
            left += 18.0;
        }
        block.paint(ui.painter(), pos2(left, y));
        y += block.height();
    }
    let mut does = vec![Does::Edit, Does::Move, Does::Delete];
    let mut actions = vec![
        (Icon::Pencil, texts::row_edit()),
        (Icon::Clock, texts::schedule_reschedule()),
        (Icon::Trash, words::delete()),
    ];
    if row.sendable {
        does.insert(0, Does::SendNow);
        actions.insert(0, (Icon::Send, texts::schedule_send_now()));
    }
    plate
        .actions(ui, rows, &actions, row.busy())
        .map(|n| does[n])
}

/// The row while its text is changed: a field in the text's place.
fn show_edit(ui: &mut Ui, app: &AppCtx, row: &Row, edit: &mut Edit) -> Option<Asked> {
    let c = Theme::of(ui.ctx()).c;
    let margin = egui::Margin {
        left: (space::S3 + SIGN + GAP) as i8,
        right: space::S3 as i8,
        top: space::S2 as i8,
        bottom: space::S2 as i8,
    };
    let top = ui.cursor().min + vec2(space::S3, space::S2);
    paint_sign(ui, row, top);
    let framed = egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
        let width = ui.available_width();
        let head = Head::of(ui, row, width);
        let size = vec2(width, head.target.height() + space::S1);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        head.paint(ui, rect.min);
        let label = format!("{}, {}", row.target, row.when);
        crate::widgets::announce(&response, egui::Role::Label, &label);
        let asked = edit.show(ui, app.images, &row.names);
        if let Some(error) = row.error() {
            ui.add_space(space::S1);
            let block = Block::wrapped(ui, &error, text::META, c.danger, width);
            let (at, response) = ui.allocate_exact_size(block.size(), Sense::hover());
            block.paint(ui.painter(), at.min);
            crate::widgets::announce(&response, egui::Role::Alert, &error);
        }
        asked
    });
    framed.inner
}
