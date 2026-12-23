//! "Geplante Nachrichten" (GEL-96): every message of the account that is
//! still to go out or could not, over all conversations, to send now,
//! change, move or delete.

use egui::{Color32, Event, Key, Rect, Sense, Ui, Vec2, pos2, vec2};
use gelabber_client::{
    ApiError, Attachment, ChannelKind, OpState, Permission, Scheduled, ScheduledChange,
    ScheduledFailure, ScheduledTarget, State, Timestamp,
};
use gelabber_i18n::servers::starter_name;
use gelabber_i18n::{auth, blocks, chat as texts, common as words, forums};
use uuid::Uuid;

use super::{ConfirmAction, Question, ask};
use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::chat::mentions::{self, Channels, Member};
use crate::screens::chat::schedule::edit::{Asked, Edit, Names};
use crate::screens::chat::schedule::when::{self, Outcome, TimeDialog};
use crate::screens::chat::{markdown, time};
use crate::screens::shell::common;
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, space};
use crate::widgets::{Button, Link, Modal, ModalWidth, hairline_h};

pub(super) const TEXT_ROWS: usize = 4;

#[derive(Default)]
pub struct ScheduledDialog {
    opened: bool,
    editing: Option<Edit>,
    /// The message getting another time; its dialog takes the list's place.
    moving: Option<Move>,
}

struct Move {
    id: Uuid,
    dialog: TimeDialog,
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
        format!("{name} · {}", gelabber_i18n::chat::attachment_spoiler())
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
                name: format!("{name} · {server_name}"),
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

enum Act {
    Open(String),
    Retry,
    SendNow(Uuid),
    Edit(Uuid),
    CancelEdit,
    SaveEdit { id: Uuid, text: String },
    Move(Uuid),
    Delete(Uuid),
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, dialog: &mut ScheduledDialog) -> bool {
    let ctx = ui.ctx().clone();
    let now = app.client.http().server_now();
    if !dialog.opened {
        dialog.opened = true;
        open(app);
    }
    let (rows, load) = app.client.with_state(|s| {
        let channels = mentions::known_channels(s);
        let rows = s.scheduled.as_ref().map(|list| {
            let mut all: Vec<&Scheduled> = list.messages.iter().collect();
            all.sort_by_key(|m| (m.failure.is_none(), m.send_at));
            all.into_iter()
                .map(|m| Row::of(s, m, &channels, now))
                .collect::<Vec<_>>()
        });
        (rows, s.op("scheduled").cloned())
    });
    dialog.settle(rows.as_deref().unwrap_or_default());
    if let Some(moving) = &mut dialog.moving {
        let row = rows.iter().flatten().find(|r| r.id == moving.id);
        let refused = row.and_then(Row::error);
        match when::show(
            &ctx,
            &mut moving.dialog,
            now,
            moving.saving,
            refused.as_deref(),
        ) {
            Outcome::Open => {}
            Outcome::Close => dialog.moving = None,
            Outcome::Pick(at) => {
                moving.saving = true;
                app.client
                    .change_scheduled(moving.id, ScheduledChange::Time(at));
            }
        }
        return true;
    }

    if let Some(edit) = &mut dialog.editing
        && edit.ask_time(&ctx)
    {
        return true;
    }

    // An open editor's Esc is its own: the dialog would close with it.
    let held = dialog
        .editing
        .is_some()
        .then(|| take_escape(&ctx))
        .flatten();
    let dirty = dialog.editing.as_ref().is_some_and(Edit::dirty);
    let mut act = None;
    let output = Modal::new("scheduled", texts::schedule_title())
        .width(ModalWidth::Large)
        .dirty(dirty)
        .show(
            &ctx,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if let Some(escape) = held {
                    ui.input_mut(|i| i.events.push(escape));
                }
                let pending = matches!(load, Some(OpState::Pending));
                if matches!(load, Some(OpState::Failed(_))) || (rows.is_none() && !pending) {
                    if crate::widgets::load_error(ui, blocks::area_load_failed(), false) {
                        act = Some(Act::Retry);
                    }
                    ui.add_space(space::S4);
                }
                match rows.as_deref() {
                    None if pending => muted(ui, words::loading()),
                    None => {}
                    Some([]) => muted(ui, texts::schedule_empty()),
                    Some(rows) => {
                        for (i, row) in rows.iter().enumerate() {
                            if i > 0 {
                                rule(ui);
                            }
                            let edit = dialog.editing.as_mut().filter(|e| e.id == row.id);
                            show_row(ui, app.images, row, edit, &mut act);
                        }
                    }
                }
            },
            None,
        );
    match act {
        Some(Act::Open(path)) => {
            app.nav.navigate(&path);
            return false;
        }
        Some(Act::Retry) => app.client.load_scheduled(),
        Some(Act::SendNow(id)) => app.client.change_scheduled(id, ScheduledChange::SendNow),
        Some(Act::Edit(id)) => {
            app.client.clear_op(op_key(id));
            dialog.editing = rows
                .iter()
                .flatten()
                .find(|r| r.id == id)
                .map(|r| Edit::new(id, &r.content, !r.files.is_empty(), &r.names));
        }
        Some(Act::CancelEdit) => dialog.editing = None,
        Some(Act::SaveEdit { id, text }) => {
            app.client.change_scheduled(id, ScheduledChange::Text(text));
        }
        Some(Act::Move(id)) => {
            app.client.clear_op(op_key(id));
            dialog.moving = rows.iter().flatten().find(|r| r.id == id).map(|row| Move {
                id,
                dialog: TimeDialog::moving(row.send_at, now),
                saving: false,
            });
        }
        Some(Act::Delete(id)) => ask(
            &ctx,
            Question::danger(
                texts::schedule_delete_title(),
                Some(texts::schedule_delete_message()),
                words::delete(),
                ConfirmAction::DeleteScheduled { id },
            ),
        ),
        None => {}
    }
    !output.close_requested
}

/// Forgets what an earlier opening could not do, and asks for the servers
/// whose names the texts may hold.
fn open(app: &AppCtx) {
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

impl ScheduledDialog {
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

pub(super) fn muted(ui: &mut Ui, words: &str) {
    let color = Theme::of(ui.ctx()).c.muted;
    let width = ui.available_width();
    say(
        ui,
        &Block::wrapped(ui, words, text::BODY, color, width),
        words,
    );
}

/// Paints `block`, which a screen reader reads as `words`.
pub(super) fn say(ui: &mut Ui, block: &Block, words: &str) {
    let size = vec2(ui.available_width(), block.height());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    block.paint(ui.painter(), rect.min);
    crate::widgets::announce(&response, egui::Role::Label, words);
}

pub(super) fn rule(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
    hairline_h(ui.painter(), &theme, rect.x_range(), rect.center().y);
}

fn show_row(
    ui: &mut Ui,
    images: &Images,
    row: &Row,
    edit: Option<&mut Edit>,
    act: &mut Option<Act>,
) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    head(ui, row, act);
    if row.reply {
        ui.add_space(space::S1);
        with_icon(ui, Icon::Reply, texts::schedule_is_reply(), c.muted);
    }
    let editing = edit.is_some();
    if let Some(edit) = edit {
        ui.add_space(space::S2);
        match edit.show(ui, images, &row.names) {
            Some(Asked::Save(text)) => *act = Some(Act::SaveEdit { id: row.id, text }),
            Some(Asked::Cancel) => *act = Some(Act::CancelEdit),
            None => {}
        }
    } else if !row.content.is_empty() {
        ui.add_space(space::S1);
        let mut job = text::job(&row.text, text::BODY, c.text, Some(width));
        job.wrap.max_rows = TEXT_ROWS;
        let block = Block::new(ui, job, text::BODY);
        say(ui, &block, &row.text);
    }
    if !row.files.is_empty() {
        ui.add_space(space::S1);
        with_icon(ui, Icon::Paperclip, &row.files.join(", "), c.muted);
    }
    if let Some(failure) = row.failure {
        ui.add_space(space::S1);
        danger(ui, &texts::schedule_failed(failure));
    }
    if let Some(error) = row.error() {
        ui.add_space(space::S1);
        danger(ui, &error);
    }
    if editing {
        return;
    }
    ui.add_space(space::S2);
    super::row(ui, 32.0, 4.0, |ui| {
        let off = row.busy();
        let mut button = |button: Button, make: fn(Uuid) -> Act| {
            if ui.add(button.small().disabled(off)).clicked() {
                *act = Some(make(row.id));
            }
        };
        if row.sendable {
            button(Button::new(texts::schedule_send_now()), Act::SendNow);
        }
        button(Button::new(texts::row_edit()).ghost(), Act::Edit);
        button(Button::new(texts::schedule_reschedule()).ghost(), Act::Move);
        button(Button::new(words::delete()).ghost(), Act::Delete);
    });
}

/// The conversation, a link while it opens, and when the message goes out.
fn head(ui: &mut Ui, row: &Row, act: &mut Option<Act>) {
    let c = Theme::of(ui.ctx()).c;
    let width = ui.available_width();
    let style = text::UI.weight(700.0);
    let when = common::line(ui, &row.when, text::META, c.muted, width * 0.6);
    let room = width - when.width() - 18.0 - 12.0;
    let target = common::line(ui, &row.target, style, c.text, room);
    let height = target.height().max(when.height());
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let name = Rect::from_min_size(rect.min, target.size());
    target.paint(ui.painter(), name.min);
    let id = egui::Id::unique(("scheduled-target", row.id));
    if let Some(path) = &row.path {
        let link = Link::interact(ui, name, id, &row.target);
        if link.hovered() {
            let (left, right) = (name.left(), name.right());
            crate::widgets::link::underline(ui.painter(), style, name.top(), left, right, c.text);
        }
        if link.clicked() {
            *act = Some(Act::Open(path.clone()));
        }
    } else {
        let response = ui.interact(name, id, Sense::hover());
        crate::widgets::announce(&response, egui::Role::Label, &row.target);
    }
    let at = pos2(
        rect.right() - when.width(),
        rect.center().y - when.height() / 2.0,
    );
    when.paint(ui.painter(), at);
    let clock = pos2(at.x - 18.0, rect.center().y - 6.5);
    icons::paint(ui.painter(), Icon::Clock, clock, 13.0, c.muted);
    let response = ui.interact(
        Rect::from_min_size(at, when.size()),
        id.with("when"),
        Sense::hover(),
    );
    crate::widgets::announce(&response, egui::Role::Label, &row.when);
}

pub(super) fn with_icon(ui: &mut Ui, icon: Icon, words: &str, color: Color32) {
    let width = ui.available_width();
    let block = common::line(ui, words, text::META, color, width - 18.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, block.height()), Sense::hover());
    let at = pos2(rect.left(), rect.center().y - 6.5);
    icons::paint(ui.painter(), icon, at, 13.0, color);
    block.paint(ui.painter(), pos2(rect.left() + 18.0, rect.top()));
    crate::widgets::announce(&response, egui::Role::Label, words);
}

pub(super) fn danger(ui: &mut Ui, words: &str) {
    const STYLE: TextStyle = TextStyle::new(12.0, 500.0, 1.4);
    let color = Theme::of(ui.ctx()).c.danger;
    let width = ui.available_width();
    say(ui, &Block::wrapped(ui, words, STYLE, color, width), words);
}
