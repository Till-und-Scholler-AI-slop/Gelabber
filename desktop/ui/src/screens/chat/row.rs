//! One message in the list (components/MessageRow.tsx, chat.css
//! `.lr-message-row`): group head with avatar, name and time, or a
//! continued row with the time in the gutter; the body, its media and
//! reactions; the hover action bar; the send state of my own rows.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::{Attachment, FileEdit, Forward, LinkPreview, Message, Poll};
use gelabber_i18n::intl::{self, TimeFormat};
use gelabber_i18n::{chat as texts, common, polls};
use uuid::Uuid;

use super::attachments::{self, Media, MediaAction, Previews};
use super::content::{self, ContentAction, Laid, Mentions, RowText};
use super::draft_field::DraftField;
use super::draft_look::{Draft, Names};
use super::file_chips::FileChips;
use super::mentions;
use super::message_keys::MessageKey;
use super::own_emoji::OwnEmoji;
use super::poll::{self, PollAction};
use super::reactions::{self, ChipAction, Chips, Shown};
use super::suggest::{self, Suggestions, Took};
use super::{system, time};
use crate::bot_label::{self, BotLabel};
use crate::icons::{self, Icon};
use crate::images::{Images, cover_uv};
use crate::initials::{initials, person_tone};
use crate::screens::settings::messages;
use crate::screens::settings::prefs::MessageDisplay;
use crate::server_tag::{self as chip, Chip};
use crate::text::{self, Block, META, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{AvatarFrame, Button, ButtonVariant, framed};

/// A row's inline padding; the chat of a voice channel beside its stage
/// has [`PAD_X_COLUMN`] (`.voice-chat-column.is-column .lr-message-row`).
pub const PAD_X: f32 = 20.0;
/// The voice chat's narrow column: 16, as on the web (design review F12).
pub const PAD_X_COLUMN: f32 = 16.0;
const AVATAR: f32 = 36.0;
/// The one of who joined, before the line that says so (GEL-138).
const SYSTEM_AVATAR: f32 = 20.0;

/// Text column x: the padding, avatar 36, gap 12.
pub fn column_x(pad_x: f32) -> f32 {
    pad_x + AVATAR + 12.0
}

const NAME: TextStyle = text::BODY.weight(600.0);
const TIME: TextStyle = text::TIME.line_height(1.5);
const GUTTER: TextStyle = text::TIME.line_height(18.0 / 11.0);
const REPLY: TextStyle = text::META.line_height(20.0 / 12.0);
const STATUS: TextStyle = text::META;
const FAILURE: TextStyle = text::UI.weight(400.0);
const EDIT: TextStyle = text::BODY;
/// `.lr-field-error` under the editor.
const EDIT_ERROR: TextStyle = text::META.line_height(1.5);

/// The state of my own row that the server has not confirmed.
#[derive(Clone, Debug, PartialEq)]
pub enum SendState {
    /// Still on its way; the status shows after 400ms. `uploading`: its
    /// files are not all up, "Abbrechen" stops it (GEL-307).
    Sending { visible: bool, uploading: bool },
    /// Waits for the connection and goes by itself; "Abbrechen" takes it
    /// back (GEL-306).
    Queued,
    /// Not sent; `retry`: sending the same again can help (`attempt.retry`).
    Failed { error: String, retry: bool },
}

impl SendState {
    /// `SendStatus`: the words in place of the time.
    pub fn status(&self) -> &'static str {
        match self {
            Self::Sending { .. } => texts::row_sending(),
            Self::Queued => texts::row_queued(),
            Self::Failed { .. } => texts::row_not_sent(),
        }
    }

    /// `SendFailure`: why it was not sent.
    pub fn failure(&self) -> Option<String> {
        match self {
            Self::Sending { .. } | Self::Queued => None,
            Self::Failed { error, .. } => Some(error.clone()),
        }
    }

    fn cancellable(&self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Sending {
                    uploading: true,
                    ..
                }
        )
    }

    /// It stopped and waits for the user: drawn as a failure.
    fn stopped(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }
}

/// `attempt.error` and `attempt.retry`: the server's reason
/// (`sendFailure`), or "{stage} fehlgeschlagen." and the uploads the server
/// turned down, by file name; files lost in a restart their names.
pub fn failure_line(pending: &gelabber_client::PendingMessage) -> crate::rules::SendFailure {
    use gelabber_client::{SendError, SendStatus};
    let mut line = pending.stage.failed().to_owned();
    let (error, at) = match &pending.status {
        SendStatus::Failed(SendError::Request { error, at }) => (error, *at),
        SendStatus::Failed(SendError::FilesLost(names)) => {
            return crate::rules::SendFailure {
                text: texts::send_files_lost(&names.join(", ")),
                retry: false,
            };
        }
        SendStatus::Failed(SendError::Stopped) => {
            return crate::rules::SendFailure {
                text: texts::send_upload_stopped().to_owned(),
                retry: true,
            };
        }
        SendStatus::Sending | SendStatus::Queued => {
            return crate::rules::SendFailure {
                text: line,
                retry: true,
            };
        }
    };
    let retry = match gelabber_client::store::rejected_uploads(error) {
        // A rejection naming its files says why itself.
        Some(rejected) => {
            for (index, field, code) in rejected {
                if let Some(file) = index.and_then(|i| pending.files.get(i)) {
                    line.push(' ');
                    line.push_str(&format!(
                        "{}: {}",
                        file.shown_name(),
                        crate::rules::field_message(&field, &code)
                    ));
                }
            }
            crate::rules::upload_retry_helps(error)
        }
        None => {
            return crate::rules::send_failure(pending.stage, error, pending.gif.is_some(), at);
        }
    };
    crate::rules::SendFailure { text: line, retry }
}

pub struct RowCx<'a> {
    pub msg: &'a Message,
    pub continued: bool,
    pub mine: bool,
    pub mentioned: bool,
    /// The reply quotes someone the user blocks: "Antwort auf eine
    /// blockierte Nachricht" until "Anzeigen" (server channels, GEL-316).
    pub reply_folded: bool,
    pub send: Option<SendState>,
    pub can_send: bool,
    /// Edit one's own: also in a closed post, which takes no reply.
    pub can_edit: bool,
    /// Add reactions (GEL-329); taking one's own away needs no flag.
    pub can_react: bool,
    pub can_delete: bool,
    /// End the poll: its author, or who manages messages (GEL-90).
    pub can_end_poll: bool,
    pub me: Uuid,
    /// Name by token key (`mentions::Member::key`), for mentions.
    pub names: &'a HashMap<String, String>,
    /// The server's roles, for their mentions (GEL-107).
    pub roles: &'a HashMap<Uuid, super::content::RoleTag>,
    /// The channels the reader knows (GEL-338).
    pub channels: &'a mentions::Channels,
    /// The server's own emoji (GEL-349); none in a DM.
    pub own: OwnEmoji<'a>,
    pub now: DateTime<Utc>,
    pub revealed: &'a HashSet<usize>,
    /// Spoilers need no click here (`Spoilers::shown`, GEL-112).
    pub spoilers_shown: bool,
    pub copied: Option<(usize, bool)>,
    pub images: &'a Images,
    /// What plays the audio attachments.
    pub call: &'a gelabber_call::Call,
    pub reactions: Vec<Shown>,
    /// The message's poll with my votes that are on their way.
    pub poll: Option<Poll>,
    /// The draft while this row is being edited.
    pub edit: Option<Draft<'a>>,
    /// What that draft does to the message's files (GEL-108).
    pub edit_files: Option<&'a FileEdit>,
    /// Why that draft cannot be saved.
    pub edit_error: Option<&'a str>,
    /// The editor's `@…` suggestions; empty unless this row is edited.
    pub edit_suggestions: &'a Suggestions,
    /// 0..1: the jump highlight fading out.
    pub highlight: f32,
    /// The GIF's picture through the server's media proxy.
    pub gif_url: Option<String>,
    /// The GIF's star; `None` where there is nothing to keep it in.
    pub star: Option<super::gif::Star>,
    /// My files' upload states while the message is on its way.
    pub uploads: Option<Vec<gelabber_client::store::UploadState>>,
    /// False for a message's context: its rows are not in the loaded
    /// history, so they have no bar and take no reactions.
    pub actions: bool,
    /// The bar's quick reactions (empty: none, as in a message's context).
    pub quick: &'a [String],
    /// Shift is held: my own message's bar offers "Löschen".
    pub shift: bool,
    /// The list is narrow: the bar has only "Reagieren", "Antworten" and
    /// "Weitere Aktionen".
    pub narrow: bool,
    /// "Nachrichtenanzeige" and "Textgröße der Nachrichten" (GEL-240).
    pub display: MessageDisplay,
    pub text_scale: f32,
    /// The row's inline padding: [`PAD_X`], or [`PAD_X_COLUMN`].
    pub pad_x: f32,
    /// The cards of the invite links of this instance in the text.
    pub invites: Vec<super::invite_card::Card>,
    /// How the author's name is drawn (GEL-82); `None`: plain.
    pub author_style: Option<&'a gelabber_client::NameStyle>,
    /// The frame around the author's avatar (GEL-335).
    pub author_frame: Option<AvatarFrame>,
    /// The account saved it for later (GEL-120).
    pub saved: bool,
    /// Its files stand above the list (GEL-276): the row only counts them.
    pub files_above: bool,
    /// It was forwarded from a post whose forum's content notice is not
    /// confirmed: only the forum is named.
    pub origin_hidden: bool,
    /// The author as the reader sees them
    /// ([`gelabber_client::State::shown`]): the reader's nickname for them
    /// (GEL-313), in a server their nickname there (GEL-91); `None`: the
    /// account's name and picture.
    pub author: Option<gelabber_client::Shown<'a>>,
    /// The quoted message's author as the reader sees them, as
    /// [`Self::author`]; `None`: the account's name.
    pub reply_author: Option<&'a str>,
}

impl RowCx<'_> {
    fn pending(&self) -> bool {
        self.send.is_some()
    }

    fn compact(&self) -> bool {
        self.display == MessageDisplay::Compact
    }

    /// The author's name as the reader sees it ([`Self::author`]).
    pub fn author_shown(&self) -> &str {
        self.author
            .map_or_else(|| self.msg.author.shown_name(), |a| a.name)
    }

    /// The author's picture as the reader sees it ([`Self::author`]).
    fn author_avatar(&self) -> Option<&str> {
        self.author
            .map_or(self.msg.author.avatar_url.as_deref(), |a| a.avatar_url)
    }

    fn name_of(&self, user: Uuid) -> Option<String> {
        self.names.get(&user.to_string()).cloned()
    }
}

/// What a right click that opened the menu was on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuTarget {
    /// The address of the link under the pointer.
    pub link: Option<String>,
    /// The text that was selected.
    pub selection: Option<String>,
    /// The attachment under the pointer (GEL-132).
    pub file: Option<Box<Attachment>>,
}

/// What a row asks for after a frame.
pub enum RowAction {
    React(Uuid, String, bool),
    Picker(Uuid),
    /// The message, and whether its author is not mentioned (Shift,
    /// GEL-228).
    Reply(Uuid, bool),
    StartEdit(Uuid),
    Menu(Uuid, Rect, MenuTarget),
    /// The author or someone mentioned (GEL-313): their profile, or with
    /// `menu` their person menu under `anchor`. `name` is the account's.
    Person {
        user: Uuid,
        name: String,
        anchor: Rect,
        menu: bool,
    },
    /// The server tag after the author's name (GEL-98): its server's
    /// listing.
    ServerTag(Uuid),
    /// Who reacted with this emoji.
    Reactions(Uuid, String),
    JumpTo(Uuid),
    /// "Anzeigen" on the folded reply quote of this message (GEL-316).
    ShowReply(Uuid),
    /// The address a forwarded message was copied from.
    Original(String),
    Content(Uuid, ContentAction),
    Media(MediaAction),
    /// Keep the GIF (`true`) or let the favourite go.
    Star(gelabber_client::Gif, bool),
    Retry(Uuid),
    Discard(Uuid),
    TakeBack(Uuid),
    /// "Abbrechen" on a send that waits for the connection.
    Cancel(Uuid),
    SaveEdit(Uuid),
    CancelEdit,
    /// The message, and whether the confirmation is skipped (Shift).
    Delete(Uuid, bool),
    /// Its text to the clipboard.
    Copy(Uuid),
    /// The emoji picker for the edit of this message.
    EditEmoji(Uuid),
    /// An invite card's button.
    Invite(super::invite_card::InviteAction),
    Poll(Uuid, PollAction),
}

struct Head {
    name: Block,
    /// The author's style: the role's dot and icon after the name.
    styled: crate::name::Name,
    bot: Option<BotLabel>,
    tag: Option<Chip>,
    time: Block,
    status: Option<Block>,
    reply: Option<ReplyLine>,
    forward: Option<ForwardLine>,
    /// Where "Kompakt" has the name; `None`: above the text.
    line: Option<HeadLine>,
}

/// The line that a compact row's time, name and text share.
struct HeadLine {
    /// Its top and its baseline, both from the column's top.
    top: f32,
    baseline: f32,
}

impl HeadLine {
    fn new(top: f32, style: TextStyle) -> Self {
        Self {
            top,
            baseline: top + style.baseline(),
        }
    }
}

impl Head {
    /// How much of its line the name takes, with what follows it.
    fn width(&self, send: Option<&SendState>) -> f32 {
        let after = |width: f32| width + 8.0;
        let tag = self.tag.as_ref().map_or(0.0, |tag| after(tag.width()));
        // On its way it shows in the time's place, which moves no text.
        let status = match (&self.status, send) {
            (Some(status), Some(SendState::Queued)) => after(status.width()),
            (Some(status), Some(SendState::Failed { .. })) => after(18.0 + status.width()),
            _ => 0.0,
        };
        let bot = bot_label::width(self.bot.as_ref());
        after(self.name.width() + self.styled.marks_width() + bot) + tag + status
    }
}

struct ReplyLine {
    /// A click jumps to the original: not when it is deleted or folded.
    jumps: bool,
    /// "Anzeigen" follows: the quote of someone the user blocks, folded.
    folded: bool,
    author: Option<Block>,
    bot: Option<BotLabel>,
    excerpt: Block,
    clip: bool,
    target: Uuid,
}

/// "Weitergeleitet", where from and when it was written (GEL-151). The
/// place only for a reader who sees it, as the server decides.
struct ForwardLine {
    place: String,
    from: Block,
    when: Block,
    at: DateTime<Utc>,
    /// "Zum Original" and the original's address.
    open: Option<(Block, String)>,
}

impl ForwardLine {
    /// `hidden`: [`RowCx::origin_hidden`].
    fn layout(ui: &Ui, forward: &Forward, hidden: bool, now: DateTime<Utc>, column: f32) -> Self {
        let c = Theme::of(ui.ctx()).c;
        let mut place = texts::forward_label().to_owned();
        if let Some(origin) = &forward.origin {
            place.push_str(", ");
            match origin.server_id {
                Some(_) => match &origin.forum_name {
                    Some(forum) if hidden => place.push_str(forum),
                    Some(forum) => {
                        place.push_str(&gelabber_i18n::forums::place(forum, origin.channel_name()))
                    }
                    None => {
                        place.push('#');
                        place.push_str(origin.channel_name());
                    }
                },
                None => place.push_str(texts::forward_dm()),
            }
        }
        let when = format!(", {}", time::format_when(forward.created_at, now));
        let when = Block::single(ui, &when, REPLY, c.muted);
        let open = forward.origin.as_ref().map(|origin| {
            let label = Block::single(ui, texts::forward_open(), REPLY, c.text);
            let path = super::actions::message_path(
                origin.server_id,
                origin.channel_id,
                origin.message_id,
            );
            (label, path)
        });
        let after = open.as_ref().map_or(0.0, |(label, _)| 6.0 + label.width());
        let room = (column - 13.0 - 6.0 - when.width() - after).max(10.0);
        Self {
            from: crate::screens::shell::common::line(ui, &place, REPLY, c.muted, room),
            place,
            when,
            at: forward.created_at,
            open,
        }
    }

    /// Paints the line with its left top at `at`; the original's address
    /// once it is asked for.
    fn paint(&self, ui: &mut Ui, id: egui::Id, at: Pos2) -> Option<String> {
        let c = Theme::of(ui.ctx()).c;
        icons::paint(
            ui.painter(),
            Icon::Forward,
            at + vec2(0.0, 3.5),
            13.0,
            c.muted,
        );
        let from = Rect::from_min_size(at + vec2(13.0 + 6.0, 0.0), self.from.size());
        self.from.paint(ui.painter(), from.min);
        let when = Rect::from_min_size(from.right_top(), self.when.size());
        self.when.paint(ui.painter(), when.min);
        let line = ui.interact(from.union(when), id.with("forward"), Sense::hover());
        let said = format!("{}{}", self.place, self.when.visible_text());
        crate::widgets::announce(&line, egui::Role::Label, &said);
        let time = ui.interact(when, id.with("forward-time"), Sense::hover());
        Tooltip::new(&time::format_full(self.at)).on_hover(&time, Side::Above);
        let (label, path) = self.open.as_ref()?;
        let button = Rect::from_min_size(when.right_top() + vec2(6.0, 0.0), label.size());
        let link = crate::widgets::Link::new(texts::forward_open())
            .style(REPLY)
            .color(c.text);
        ui.put(button, link).clicked().then(|| path.clone())
    }
}

struct Failure {
    text: Block,
    retry: bool,
    edit: bool,
}

pub struct RowLayout {
    pub height: f32,
    head: Option<Head>,
    gutter: Option<Block>,
    content: Option<(f32, Laid)>,
    poll: Option<(f32, poll::Card)>,
    /// A line of the server's, in place of the head and the content.
    system: Option<system::Line>,
    gif: Option<(f32, Vec2)>,
    media: Option<(f32, Media)>,
    files_above: Option<(f32, Block)>,
    previews: Option<(f32, Previews)>,
    invites: Option<f32>,
    reactions: Option<(f32, Chips)>,
    status_line: Option<(f32, Block)>,
    failure: Option<(f32, Failure)>,
    /// The top of the line with "Abbrechen", for a send that waits.
    cancel: Option<f32>,
    edit: Option<(f32, f32)>,
    edit_files: Option<FileChips>,
}

/// Vertical stacking with CSS margin collapsing between siblings.
struct Stack {
    y: f32,
    pending: f32,
}

impl Stack {
    fn add(&mut self, margin_top: f32, height: f32, margin_bottom: f32) -> f32 {
        self.y += self.pending.max(margin_top);
        let top = self.y;
        self.y += height;
        self.pending = margin_bottom;
        top
    }

    fn end(&self) -> f32 {
        self.y + self.pending
    }
}

/// The room above and below what the row shows (`.lr-message-row`).
fn pad_y(cx: &RowCx) -> (f32, f32) {
    let alone = !cx.continued || cx.edit.is_some() || cx.msg.system.is_some();
    if alone && !cx.compact() {
        (6.0, 4.0)
    } else {
        (1.0, 1.0)
    }
}

/// Lays out the row for a pane `width` wide.
pub fn layout(ui: &Ui, cx: &RowCx, width: f32) -> RowLayout {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let column = (width - column_x(cx.pad_x) - cx.pad_x).max(40.0);
    let msg = cx.msg;
    let mentions = Mentions {
        names: cx.names,
        roles: cx.roles,
        channels: cx.channels,
        me: Some(cx.me),
        everyone: msg.mention_everyone,
        mentions: &msg.mentions,
        mention_roles: &msg.mention_roles,
        replied: msg
            .reply
            .as_ref()
            .and_then(|r| r.author.as_ref())
            .map(|a| a.id),
        own: Some(cx.own),
        spoilers_shown: cx.spoilers_shown,
    };
    let mut out = RowLayout {
        height: 0.0,
        head: None,
        gutter: None,
        content: None,
        poll: None,
        system: None,
        gif: None,
        media: None,
        files_above: None,
        previews: None,
        invites: None,
        reactions: None,
        status_line: None,
        failure: None,
        cancel: None,
        edit: None,
        edit_files: None,
    };
    let when = time::format_when(msg.created_at, cx.now);
    let mut stack = Stack {
        y: 0.0,
        pending: 0.0,
    };
    let head = msg.system.is_none() && (!cx.continued || cx.edit.is_some());
    if msg.system.is_some() {
        let line = system::Line::layout(ui, msg, cx.author_shown(), cx.names, cx.me, &when, column);
        stack.add(0.0, line.height(), 0.0);
        out.system = Some(line);
    } else if head {
        let reply = msg.reply.as_ref().map(|r| {
            let deleted = r.deleted || r.author.is_none();
            if deleted {
                let style = REPLY.italic();
                ReplyLine {
                    jumps: false,
                    folded: false,
                    author: None,
                    bot: None,
                    excerpt: Block::single(ui, texts::row_reply_deleted(), style, c.muted),
                    clip: false,
                    target: r.id,
                }
            } else if cx.reply_folded {
                let note = format!("{}  ", gelabber_i18n::blocks::reply_folded());
                ReplyLine {
                    jumps: false,
                    folded: true,
                    author: None,
                    bot: None,
                    excerpt: Block::single(ui, &note, REPLY, c.muted),
                    clip: false,
                    target: r.id,
                }
            } else {
                let author = r
                    .author
                    .as_ref()
                    .map(|a| cx.reply_author.unwrap_or(a.shown_name()).to_owned())
                    .unwrap_or_default();
                let excerpt = r.excerpt.as_deref();
                let known = if r.joined {
                    Some(texts::row_reply_joined().to_owned())
                } else {
                    excerpt.filter(|_| r.has_poll).map(polls::summary)
                };
                let written = excerpt.filter(|e| !e.is_empty()).map(|e| {
                    let text = super::markdown::plain_text(e);
                    mentions::readable(&text, cx.names, cx.channels)
                });
                let summary = known.or(written).unwrap_or_else(|| {
                    if r.has_gif {
                        "GIF".into()
                    } else if let Some(millis) = r.voice_ms {
                        texts::voice_message(millis)
                    } else if r.has_attachment {
                        texts::row_reply_attachment().into()
                    } else {
                        String::new()
                    }
                });
                let author_block =
                    Block::single(ui, &author, REPLY.weight(600.0), mix(c.muted, c.text, 0.85));
                let bot = r.author.as_ref().and_then(|a| BotLabel::of(ui, a.kind()));
                let bot_w = bot_label::width(bot.as_ref());
                let room = (column - 13.0 - 6.0 - author_block.width() - bot_w - 6.0).max(10.0);
                let mut job = crate::text::job(&summary, REPLY, c.muted, Some(room));
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                ReplyLine {
                    jumps: true,
                    folded: false,
                    author: Some(author_block),
                    bot,
                    excerpt: Block::new(ui, job, REPLY),
                    clip: r.excerpt.is_some() && (r.has_attachment || r.has_gif),
                    target: r.id,
                }
            }
        });
        if reply.is_some() {
            // Off the message above, which a compact row is close to.
            let above = if cx.compact() { 4.0 } else { 0.0 };
            stack.add(above, 20.0, 2.0);
        }
        let forward = msg.forward.as_ref().map(|forward| {
            stack.add(0.0, 20.0, 2.0);
            ForwardLine::layout(ui, forward, cx.origin_hidden, cx.now, column)
        });
        let status = cx.send.as_ref().map(|s| status_block(ui, s, c));
        let styled =
            crate::name::Name::new(ui, cx.author_style.unwrap_or(&Default::default()), NAME);
        out.head = Some(Head {
            name: styled.single(ui, cx.author_shown(), c.text),
            styled,
            bot: BotLabel::of(ui, msg.author.kind()),
            tag: cx
                .author_style
                .and_then(|style| style.tag.as_ref())
                .map(|tag| Chip::new(ui, tag, chip::LINE)),
            time: if cx.compact() {
                clock(ui, msg, c)
            } else {
                Block::single(ui, &when, TIME, c.muted)
            },
            status,
            reply,
            forward,
            line: None,
        });
        if !cx.compact() {
            stack.add(0.0, NAME.line_px(), 0.0);
        }
    } else if cx.send.is_none() {
        out.gutter = Some(clock(ui, msg, c));
    }
    let body = content::scaled(content::BODY, cx.text_scale);
    // A compact row's name, where the text does not begin on its line.
    let name_alone = |out: &mut RowLayout, stack: &mut Stack, style: TextStyle| {
        if let Some(head) = out.head.as_mut().filter(|_| cx.compact()) {
            head.line = Some(HeadLine::new(stack.add(1.0, style.line_px(), 0.0), style));
        }
    };
    let link_only = attachments::hides_link_text(&msg.content, link_previews(ui, msg));
    if let Some(draft) = cx.edit {
        name_alone(&mut out, &mut stack, NAME);
        let editor = edit_field_height(ui, draft, column);
        let files = cx
            .edit_files
            .filter(|_| !msg.attachments.is_empty())
            .map(|edit| FileChips::layout(ui, &msg.attachments, edit, column));
        let chips = files.as_ref().map_or(0.0, |files| 6.0 + files.height());
        // Form: margin-top 4, gap 6, then the actions line: its buttons
        // (padding 4, 12px/1.5) make it 26 tall; an error line above it.
        let error = if cx.edit_error.is_some() {
            EDIT_ERROR.line_px() + 6.0
        } else {
            0.0
        };
        // The `@…` suggestions above the field, with the same gap.
        let list = list_space(ui.ctx(), cx.edit_suggestions.len());
        let h = list + editor + chips + 6.0 + error + 26.0;
        let top = stack.add(4.0, h, 0.0);
        out.edit = Some((top + list, editor));
        out.edit_files = files;
    } else if let Some(poll) = &cx.poll {
        name_alone(&mut out, &mut stack, NAME);
        let rights = poll::Rights {
            actions: cx.actions && !cx.pending(),
            vote: cx.can_react,
            end: cx.can_end_poll,
        };
        let card = poll::layout(ui, &msg.content, poll, rights, cx.now, column);
        out.poll = Some((stack.add(4.0, card.height, 0.0), card));
    } else if msg.system.is_none()
        && (!msg.content.is_empty() || msg.gif.is_none())
        // A message that is only a picture link shows the picture alone,
        // as an image upload does (GEL-159). Its "(bearbeitet)" stays, on a
        // line without text, as under an upload.
        && (!link_only || msg.edited_at.is_some())
    {
        let head = out.head.as_ref().filter(|_| cx.compact());
        let laid = content::layout_row(
            ui,
            if link_only { "" } else { &msg.content },
            column,
            &mentions,
            cx.revealed,
            msg.edited_at,
            RowText {
                scale: cx.text_scale,
                indent: head.map_or(0.0, |head| head.width(cx.send.as_ref())),
            },
        );
        let first = laid.indented();
        if first.is_none() {
            name_alone(&mut out, &mut stack, body);
        }
        let top = stack.add(laid.margin_top, laid.height, laid.margin_bottom);
        if let (Some(style), Some(head)) = (first, &mut out.head) {
            head.line = Some(HeadLine::new(top, style));
        }
        out.content = Some((top, laid));
    } else {
        name_alone(&mut out, &mut stack, body);
    }
    if cx.edit.is_none() {
        add_extras(ui, cx, &mut out, &mut stack, column);
    }
    if !head && let Some(send) = &cx.send {
        let block = status_block(ui, send, c);
        let top = stack.add(2.0, block.height(), 0.0);
        out.status_line = Some((top, block));
    }
    if let Some(send) = &cx.send
        && let Some(failure) = send.failure()
    {
        let text = Block::wrapped(ui, &failure, FAILURE, c.muted, column);
        // Text, then the buttons (32) 6px below.
        let h = text.height() + 6.0 + 32.0;
        let top = stack.add(6.0, h, 0.0);
        out.failure = Some((
            top,
            Failure {
                text,
                // Sending again could save it twice, or fail the same.
                retry: matches!(send, SendState::Failed { retry: true, .. }),
                edit: msg.text_editable(),
            },
        ));
    }
    if cx.send.as_ref().is_some_and(SendState::cancellable) {
        out.cancel = Some(stack.add(6.0, 32.0, 0.0));
    }
    let column_h = stack.end();
    let beside = if head && !cx.compact() {
        2.0 + AVATAR
    } else if out.gutter.is_some() {
        gutter_top(cx) + GUTTER.line_px()
    } else {
        0.0
    };
    let (above, below) = pad_y(cx);
    out.height = above + column_h.max(beside) + below;
    out
}

/// The height of a placeholder of `lines` lines: that of a message.
pub fn placeholder_height(lines: usize, compact: bool) -> f32 {
    let text = 2.0 + lines as f32 * content::BODY.line_px();
    if compact {
        1.0 + text + 1.0
    } else {
        6.0 + (NAME.line_px() + text).max(2.0 + AVATAR) + 4.0
    }
}

/// A row while its message loads: picture, name and lines, each a share of
/// the column wide.
pub fn paint_placeholder(
    ui: &Ui,
    rect: Rect,
    pad_x: f32,
    compact: bool,
    name: f32,
    lines: &[f32],
    share: f32,
) {
    let theme = Theme::of(ui.ctx());
    let fill = theme.c.surface.gamma_multiply(share);
    let line = content::BODY.line_px();
    let x = rect.left() + column_x(pad_x);
    let column = (rect.right() - pad_x - x).max(40.0);
    let bar = |x: f32, mid: f32, width: f32| {
        let at = Rect::from_min_size(pos2(x, mid - 5.0), vec2(width, 10.0));
        ui.painter().rect_filled(at, corner(theme.radius.xs), fill);
    };
    let mut y = rect.top() + if compact { 1.0 } else { 6.0 };
    if compact {
        bar(x - 12.0 - 28.0, y + 1.0 + line / 2.0, 28.0);
    } else {
        let avatar = pos2(rect.left() + pad_x, y + 2.0) + Vec2::splat(AVATAR / 2.0);
        ui.painter().circle_filled(avatar, AVATAR / 2.0, fill);
        bar(x, y + NAME.line_px() / 2.0, name);
        y += NAME.line_px();
    }
    for width in lines {
        bar(x, y + 1.0 + line / 2.0, (column * width).min(720.0));
        y += line;
    }
}

/// The time of day, for the avatar's column.
fn clock(ui: &Ui, msg: &Message, c: crate::theme::Colors) -> Block {
    Block::single(ui, &time::format_clock(msg.created_at), GUTTER, c.muted)
}

/// A clock's top that puts it on the baseline of a text's line, from the top
/// of that line.
fn clock_top(baseline: f32) -> f32 {
    3.0 + baseline - content::BODY.baseline()
}

/// The top of a continued row's clock, from the column's top: its text has
/// 1px above.
fn gutter_top(cx: &RowCx) -> f32 {
    1.0 + clock_top(content::scaled(content::BODY, cx.text_scale).baseline())
}

/// The words in place of the time: a stopped send's in the danger colour.
fn status_block(ui: &Ui, send: &SendState, c: crate::theme::Colors) -> Block {
    if send.stopped() {
        Block::single(ui, send.status(), STATUS.weight(600.0), c.danger)
    } else {
        Block::single(ui, send.status(), STATUS, c.muted)
    }
}

fn add_extras(ui: &Ui, cx: &RowCx, out: &mut RowLayout, stack: &mut Stack, column: f32) {
    let msg = cx.msg;
    if let Some(gif) = &msg.gif {
        let size = attachments::gif_box(gif);
        let top = stack.add(4.0, size.y, 0.0);
        out.gif = Some((top, size));
    }
    if cx.files_above {
        let c = Theme::of(ui.ctx()).c;
        let count = gelabber_i18n::forums::card_files(msg.attachments.len() as u64);
        let line = Block::single(ui, &count, text::UI, c.muted);
        let top = stack.add(0.0, line.height(), 0.0);
        out.files_above = Some((top, line));
    } else if let Some(media) = attachments::layout(
        ui,
        cx.images,
        cx.call,
        &msg.attachments,
        column,
        attachments::Around {
            uploads: cx.uploads.as_deref(),
            editable: (cx.mine && !cx.pending() && msg.forward.is_none()).then_some(msg.id),
            spoilers_shown: cx.spoilers_shown,
            ..Default::default()
        },
    ) {
        let top = stack.add(6.0, media.height, 0.0);
        out.media = Some((top, media));
    }
    if let Some(previews) = attachments::layout_previews(
        ui,
        msg.id,
        link_previews(ui, msg),
        column,
        cx.spoilers_shown,
    ) {
        let top = stack.add(6.0, previews.height, 0.0);
        out.previews = Some((top, previews));
    }
    if !cx.invites.is_empty() {
        let top = stack.add(6.0, super::invite_card::height(&cx.invites), 0.0);
        out.invites = Some(top);
    }
    if messages::shown(ui.ctx()).reactions && !cx.pending() && !cx.reactions.is_empty() {
        let chips = reactions::layout(ui, &cx.reactions, cx.own, column);
        let top = stack.add(6.0, chips.height, 0.0);
        out.reactions = Some((top, chips));
    }
}

/// The previews to draw under `msg`: none where the account wants no cards
/// (GEL-244), and the links stay.
fn link_previews<'a>(ui: &Ui, msg: &'a Message) -> &'a [LinkPreview] {
    if messages::shown(ui.ctx()).link_previews {
        &msg.previews
    } else {
        &[]
    }
}

/// Paints a person's circle: the picture, or initials on their tint.
pub fn paint_avatar(
    ui: &Ui,
    images: &Images,
    rect: Rect,
    id: Option<Uuid>,
    name: &str,
    url: Option<&str>,
    font: f32,
) {
    let theme = Theme::of(ui.ctx());
    let rect = crate::widgets::snap(ui.ctx(), rect);
    let painter = ui.painter();
    let texture = url
        .filter(|u| !u.is_empty())
        .and_then(|u| crate::widgets::avatar::texture(ui, images, rect, u, false));
    if let Some(texture) = texture {
        painter.add(
            egui::epaint::RectShape::filled(
                rect,
                CornerRadius::same((rect.width() / 2.0).round() as u8),
                Color32::WHITE,
            )
            .with_texture(
                texture.id(),
                cover_uv(texture.resolution_vec2(), rect.size()),
            ),
        );
    } else {
        painter.circle_filled(
            rect.center(),
            rect.width() / 2.0,
            theme.tile(person_tone(id, name)),
        );
        let style = text::glyph(font);
        let block = Block::single(ui, &initials(name), style, theme.c.text);
        block.paint(
            painter,
            pos2(
                rect.center().x - block.width() / 2.0,
                rect.center().y - block.height() / 2.0,
            ),
        );
    }
}

/// The row background for its state.
fn background(theme: &Theme, cx: &RowCx, hovered: bool) -> Option<Color32> {
    let c = theme.c;
    let failed = cx.send.as_ref().is_some_and(SendState::stopped);
    let base = if failed {
        Some(if hovered {
            theme.page_tint(c.danger_bg, 0.12)
        } else {
            theme.page_tint(c.danger_bg, 0.08)
        })
    } else if cx.mentioned {
        Some(if hovered {
            theme.page_tint(c.warning, 0.13)
        } else {
            theme.page_tint(c.warning, 0.09)
        })
    } else if hovered {
        Some(theme.page_tint(c.text, 0.035))
    } else {
        None
    };
    if cx.highlight > 0.0 {
        let share = 0.14 * f64::from(cx.highlight);
        return Some(match base {
            // Over the row's own tint, through which the page shows.
            Some(under) if !under.is_opaque() => under.blend(theme.page_tint(c.accent, share)),
            Some(under) => mix(under, c.accent, share),
            None => theme.page_tint(c.accent, share),
        });
    }
    base
}

/// The bar's quick reactions when nothing was used yet (GEL-177).
pub const QUICK_FALLBACK: [&str; 3] = ["👍", "❤️", "😂"];

/// The bar's three: `ranked` (the most used reactions, best first), filled
/// up from QUICK_FALLBACK without repeats; always three (web
/// `quickReactions`).
pub fn quick_reactions(ranked: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = ranked.into_iter().take(QUICK_FALLBACK.len()).collect();
    for emoji in QUICK_FALLBACK {
        if out.len() >= QUICK_FALLBACK.len() {
            break;
        }
        if !out.iter().any(|e| e == emoji) {
            out.push(emoji.to_owned());
        }
    }
    out
}

/// One button of the hover bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarItem {
    /// A quick reaction; `given`: mine is on the message already.
    React {
        emoji: String,
        given: bool,
    },
    Picker,
    Reply,
    Edit,
    /// Only while Shift is held, on my own message.
    Delete,
    More,
}

impl BarItem {
    /// What the button's id is made of: not its label, which changes when
    /// a quick reaction is given or taken back.
    fn key(&self) -> (&'static str, &str) {
        match self {
            BarItem::React { emoji, .. } => ("react", emoji),
            BarItem::Picker => ("picker", ""),
            BarItem::Reply => ("reply", ""),
            BarItem::Edit => ("edit", ""),
            BarItem::Delete => ("delete", ""),
            BarItem::More => ("more", ""),
        }
    }
}

pub struct BarButton {
    pub item: BarItem,
    /// Its accessible name.
    pub label: String,
    /// What it shows on hover: its name, but "Bearbeiten" as the menu says
    /// for "Nachricht bearbeiten" (GEL-250) and the hint for "Löschen".
    pub tooltip: String,
}

impl BarButton {
    /// A button whose tooltip is its name.
    fn named(item: BarItem, label: String) -> Self {
        Self {
            item,
            tooltip: label.clone(),
            label,
        }
    }
}

/// What a click on a bar button asks for; `at` is the button's rect,
/// `shift` the key at the click.
fn bar_action(item: &BarItem, message: Uuid, at: Rect, shift: bool) -> RowAction {
    match item {
        BarItem::React { emoji, given } => RowAction::React(message, emoji.clone(), !given),
        BarItem::Picker => RowAction::Picker(message),
        BarItem::Reply => RowAction::Reply(message, shift),
        BarItem::Edit => RowAction::StartEdit(message),
        BarItem::Delete => RowAction::Delete(message, shift),
        BarItem::More => RowAction::Menu(message, at, MenuTarget::default()),
    }
}

fn bar_id(row: egui::Id, item: &BarItem) -> egui::Id {
    row.with(("bar", item.key()))
}

/// What the reader may do with a message: its bar and its keys offer it.
struct Offers {
    react: bool,
    reply: bool,
    edit: bool,
    delete: bool,
    copy: bool,
}

/// None for a message on its way, being edited, or only looked at.
fn offers(cx: &RowCx) -> Option<Offers> {
    if !cx.actions || cx.pending() || cx.edit.is_some() {
        return None;
    }
    let offers = Offers {
        react: cx.can_react,
        reply: cx.can_send,
        edit: cx.mine && cx.can_edit && cx.msg.text_editable(),
        delete: cx.can_delete,
        copy: !cx.msg.content.is_empty(),
    };
    let any = offers.react || offers.reply || offers.edit || offers.delete || offers.copy;
    any.then_some(offers)
}

/// What `key` on the focused message asks for, if the message offers it.
pub fn key_action(cx: &RowCx, key: MessageKey) -> Option<RowAction> {
    let offers = offers(cx)?;
    let id = cx.msg.id;
    let (offered, action) = match key {
        MessageKey::Reply { quiet } => (offers.reply, RowAction::Reply(id, quiet)),
        MessageKey::Edit => (offers.edit, RowAction::StartEdit(id)),
        MessageKey::React => (offers.react, RowAction::Picker(id)),
        MessageKey::Copy => (offers.copy, RowAction::Copy(id)),
        MessageKey::Delete { skip } => (offers.delete, RowAction::Delete(id, skip)),
    };
    offered.then_some(action)
}

/// The hover bar's buttons for this row (`MessageRow.tsx` actions).
pub fn bar_buttons(cx: &RowCx) -> Vec<BarButton> {
    let Some(offers) = offers(cx) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if offers.react {
        // Three quick reactions lead the bar (GEL-177).
        for emoji in cx.quick.iter().filter(|_| !cx.narrow) {
            let given = cx
                .reactions
                .iter()
                .any(|r| r.emoji == *emoji && r.users.contains(&cx.me));
            out.push(BarButton::named(
                BarItem::React {
                    emoji: emoji.clone(),
                    given,
                },
                if given {
                    texts::menu_remove_reaction(emoji)
                } else {
                    texts::menu_react_with(emoji)
                },
            ));
        }
        out.push(BarButton::named(
            BarItem::Picker,
            texts::reactions_add().to_owned(),
        ));
    }
    if offers.reply {
        out.push(BarButton {
            item: BarItem::Reply,
            label: texts::row_reply().to_owned(),
            tooltip: texts::row_reply_hint().to_owned(),
        });
    }
    if offers.edit && !cx.narrow {
        out.push(BarButton {
            item: BarItem::Edit,
            label: texts::row_edit_label().to_owned(),
            tooltip: texts::row_edit().to_owned(),
        });
    }
    // Shift on my own message (GEL-177): between edit and more, so "more"
    // stays last and keeps its place as the menu's anchor.
    if cx.shift && cx.mine && offers.delete {
        out.push(BarButton {
            item: BarItem::Delete,
            label: common::delete().to_owned(),
            tooltip: common::delete().to_owned(),
        });
    }
    out.push(BarButton::named(
        BarItem::More,
        texts::row_more_label().to_owned(),
    ));
    out
}

/// What the parts of a message's row are named after.
pub fn row_id(message: Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-row", message))
}

/// The ids of the bar's buttons, drawn or not: the focus may be on one
/// while the row is not hovered. Not "Löschen": it takes no keyboard focus,
/// so pressing Shift never changes the focus order.
pub fn bar_ids(cx: &RowCx) -> Vec<egui::Id> {
    let id = row_id(cx.msg.id);
    bar_buttons(cx)
        .iter()
        .filter(|b| b.item != BarItem::Delete)
        .map(|b| bar_id(id, &b.item))
        .collect()
}

/// The characters of a message a screen reader says as the focus lands on it
/// (`excerpt.ts` `CHARS_MAX`).
const SPOKEN_MAX: usize = 200;

/// What a screen reader says for the message (`MessageRow.tsx`'s article):
/// its name, the author and the time (or the send state), and its text, cut
/// at [`SPOKEN_MAX`] characters.
pub fn spoken(cx: &RowCx, layout: &RowLayout) -> (String, String) {
    let when = match &cx.send {
        Some(send) => send.status().to_owned(),
        None => time::format_when(cx.msg.created_at, cx.now),
    };
    if let Some(line) = &layout.system {
        return (line.spoken(&when), String::new());
    }
    let who = cx.author_shown().to_owned();
    let mut text = if cx.poll.is_some() {
        cx.msg.content.clone()
    } else {
        let content = layout.content.as_ref();
        content
            .map(|(_, laid)| laid.visible_text())
            .unwrap_or_default()
    };
    if let Some((end, _)) = text.char_indices().nth(SPOKEN_MAX) {
        text.truncate(text[..end].trim_end().len());
        text.push('…'); // i18n-ok
    }
    (texts::row_article(&who, &when), text)
}

/// The mark of a saved message, `kept` of it filled from the bottom up.
fn bookmark(painter: &egui::Painter, mark: Rect, color: Color32, kept: f32) {
    let ink = color.gamma_multiply(kept);
    icons::paint(painter, Icon::Bookmark, mark.min, mark.width(), ink);
    let at = |x: f32, y: f32| mark.min + mark.size() * vec2(x, y) / 24.0;
    let from = mark.bottom() - mark.height() * kept;
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(mark.with_min_y(from)));
    // Two halves: the notch below makes it no convex shape as one.
    for (outer, inner) in [(6.0, 12.0), (18.0, 12.0)] {
        let half = vec![
            at(outer, 4.0),
            at(inner, 4.0),
            at(inner, 17.0),
            at(outer, 21.0),
        ];
        painter.add(egui::Shape::convex_polygon(half, ink, Stroke::NONE));
    }
}

/// How high the bar is.
const BAR: f32 = 28.0;

/// The bar's rect for a row at `rect`.
pub fn bar_rect(cx: &RowCx, rect: Rect) -> Option<Rect> {
    let n = bar_buttons(cx).len();
    if n == 0 {
        return None;
    }
    let w = n as f32 * 32.0 + 4.0;
    // In its own row; around the line of a row lower than itself.
    let top = if rect.height() < BAR + 4.0 {
        rect.center().y - BAR / 2.0
    } else {
        rect.top() + 2.0
    };
    Some(Rect::from_min_size(
        pos2(rect.right() - 16.0 - w, top),
        vec2(w, BAR),
    ))
}

/// The bar's "more" button for a row at `rect`: the menu's anchor, also
/// when a right click opens it (`setMenu("more")`).
pub fn more_rect(cx: &RowCx, rect: Rect) -> Option<Rect> {
    let bar = bar_rect(cx, rect)?;
    let n = bar_buttons(cx).len() as f32;
    Some(Rect::from_min_size(
        pos2(bar.left() + 3.0 + (n - 1.0) * 32.0, bar.top() + 2.0),
        vec2(30.0, BAR - 4.0),
    ))
}

/// How the row shows: hovered (or focused), its menu open.
#[derive(Clone, Copy, Default)]
pub struct Look {
    pub hovered: bool,
    pub menu_open: bool,
}

/// The draft of the row being edited.
pub struct Editing<'a> {
    pub draft: &'a mut String,
    /// The editor takes the keyboard this frame.
    pub autofocus: bool,
    pub ui: &'a mut EditUi,
    pub enter: Enter,
    /// Without a box: what stands in its place while it is empty.
    pub bare: Option<&'a str>,
}

/// What Enter does in an editor's field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Enter {
    /// It saves, and Esc cancels.
    Saves,
    /// It breaks the line: a form around the field saves.
    Breaks,
}

/// The open editor's state beside its draft.
#[derive(Default)]
pub struct EditUi {
    /// The caret while the field has focus and nothing is selected.
    last_caret: Option<usize>,
    /// The caret the field last had, kept when it loses focus.
    caret_seen: Option<usize>,
    /// Put the caret here and give the field the keyboard (after an insert).
    caret: Option<usize>,
    list: suggest::List,
    /// Who was picked for a name (`to_wire`).
    pub picked: HashMap<String, Uuid>,
    /// What saving the edit does to the files.
    pub files: FileEdit,
    pub emoji_open: bool,
    /// The time to insert being asked for (GEL-338).
    pub time: Option<super::time_dialog::TimeDialog>,
}

impl EditUi {
    /// The suggestions for the caret in `draft`.
    pub fn suggestions(
        &self,
        ctx: &egui::Context,
        draft: &str,
        source: &suggest::Source,
    ) -> Suggestions {
        self.list.suggestions(ctx, draft, self.last_caret, source)
    }

    /// The suggestions `list` of the field `edit_id`, at `rect` on `ground`.
    #[allow(clippy::too_many_arguments)]
    pub fn show_list(
        &mut self,
        ui: &mut Ui,
        images: &Images,
        edit_id: egui::Id,
        rect: Rect,
        ground: Color32,
        list: &Suggestions,
        draft: &mut String,
        me: Uuid,
    ) {
        let had_focus = ui.memory(|m| m.has_focus(edit_id) || m.had_focus_last_frame(edit_id));
        let took = self.list.show(
            ui,
            images,
            rect,
            ground,
            edit_id,
            list,
            had_focus,
            draft,
            &mut self.picked,
            me,
        );
        match took {
            Some(Took::Dismissed) => ui.memory_mut(|m| m.request_focus(edit_id)),
            Some(Took::Picked(caret) | Took::Run(caret)) => self.caret = Some(caret),
            Some(Took::AsksTime(typed)) => {
                self.time = Some(super::time_dialog::TimeDialog::new(typed));
            }
            None => {}
        }
    }

    /// Puts `token`, the time asked for, in the place of what was typed.
    pub fn insert_time(&mut self, draft: &mut String, token: &str) {
        if let Some(dialog) = self.time.take() {
            let (text, caret) = suggest::replace_typed(draft, &dialog.typed, token);
            *draft = text;
            self.caret = Some(caret);
        }
    }

    /// Inserts `emoji` into `draft` at the caret the field last had (its end
    /// if it had none); the caret goes behind it. Nothing is deleted.
    pub fn insert(&mut self, draft: &mut String, emoji: &str) {
        let end = draft.chars().count();
        let at = self.caret_seen.unwrap_or(end).min(end);
        let byte = draft
            .char_indices()
            .nth(at)
            .map_or(draft.len(), |(byte, _)| byte);
        let before = draft[..byte].chars().next_back();
        let text = &super::emoji_codes::for_draft(emoji, before);
        draft.insert_str(byte, text);
        self.caret = Some(at + text.chars().count());
        // The next one, picked before the field is drawn again, goes behind
        // this one (the picker stays open with Shift, GEL-181).
        self.caret_seen = self.caret;
    }
}

/// The room the editor's suggestions take above the field, with its gap.
pub fn list_space(ctx: &egui::Context, n: usize) -> f32 {
    list_height(ctx, n) + if n > 0 { 6.0 } else { 0.0 }
}

/// Their height in this window.
pub fn list_height(ctx: &egui::Context, n: usize) -> f32 {
    suggest::list_height(n, ctx.content_rect().height())
}

pub struct Painted {
    pub actions: Vec<RowAction>,
    /// A right click on the row's selectable text, which lies over the
    /// row: it asks for the row's menu like a right click beside it.
    pub text_menu: bool,
    /// The address of a link in the text that was right-clicked.
    pub link_menu: Option<String>,
    /// The attachment that was right-clicked.
    pub file_menu: Option<Box<Attachment>>,
}

/// Paints the row into `rect` (its full width). `edit` is the editor's
/// draft while editing; `menu_open` keeps the "more" button lit.
pub fn paint(
    ui: &mut Ui,
    cx: &RowCx,
    layout: &RowLayout,
    rect: Rect,
    look: Look,
    edit: Option<Editing>,
) -> Painted {
    let Look { hovered, menu_open } = look;
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let msg = cx.msg;
    let id = row_id(msg.id);
    // `.lr-message-row:focus-within` looks hovered: the editor has the keyboard.
    let hovered = hovered || (edit.is_some() && ui.memory(|m| m.has_focus(editor_id(msg.id))));
    let mut actions = Vec::new();
    // The selectable text: message, code, link previews and text files.
    let mut text: Option<egui::Response> = None;
    if let Some(fill) = background(&theme, cx, hovered) {
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    let failed = cx.send.as_ref().is_some_and(SendState::stopped);
    if failed {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            0.0,
            c.danger_bg,
        );
    } else if cx.mentioned {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            0.0,
            c.warning,
        );
    }
    let x = rect.left() + column_x(cx.pad_x);
    let column = rect.width() - column_x(cx.pad_x) - cx.pad_x;
    // Not sent yet: the text and files show faded.
    let sending = matches!(cx.send, Some(SendState::Sending { .. } | SendState::Queued));
    let top = rect.top() + pad_y(cx).0;
    // The avatar's column, which has the times of day too.
    let side = rect.left() + cx.pad_x + AVATAR;
    if let Some(head) = &layout.head {
        let avatar = (!cx.compact()).then(|| {
            Rect::from_min_size(pos2(rect.left() + cx.pad_x, top + 2.0), Vec2::splat(AVATAR))
        });
        if let Some(avatar) = avatar {
            framed(ui, avatar, cx.author_frame, theme.c.bg, || {
                paint_avatar(
                    ui,
                    cx.images,
                    avatar,
                    Some(msg.author.id),
                    msg.author.shown_name(),
                    cx.author_avatar(),
                    12.0,
                );
            });
        }
        let mut y = top;
        if cx.compact() && head.reply.is_some() {
            y += 4.0;
        }
        if let Some(reply) = &head.reply {
            let line = Rect::from_min_size(pos2(x, y), vec2(column, 20.0));
            let response = reply
                .jumps
                .then(|| ui.interact(line, id.with("reply"), Sense::click()));
            let hot = response.as_ref().is_some_and(|r| r.hovered());
            icons::paint(ui.painter(), Icon::Reply, pos2(x, y + 3.5), 13.0, c.muted);
            let mut tx = x + 13.0 + 6.0;
            if let Some(author) = &reply.author {
                author.paint(ui.painter(), pos2(tx, y));
                tx += author.width();
                if let Some(bot) = &reply.bot {
                    bot.paint(ui, pos2(tx, y + REPLY.line_px() / 2.0));
                    tx += bot.width();
                }
                tx += 6.0;
            }
            reply
                .excerpt
                .paint_tinted(ui.painter(), pos2(tx, y), hot.then_some(c.text));
            if reply.clip {
                icons::paint(
                    ui.painter(),
                    Icon::Paperclip,
                    pos2(tx + reply.excerpt.width() + 4.0, y + 5.0),
                    12.0,
                    if hot { c.text } else { c.muted },
                );
            }
            if let Some(response) = response {
                if hot {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked() {
                    actions.push(RowAction::JumpTo(reply.target));
                }
            }
            if reply.folded {
                let note = Rect::from_min_size(pos2(tx, y), reply.excerpt.size());
                let read = ui.interact(note, id.with("reply-folded"), Sense::hover());
                let said = gelabber_i18n::blocks::reply_folded();
                crate::widgets::announce(&read, egui::Role::Label, said);
                let label = gelabber_i18n::blocks::folded_show();
                let link = Block::single(ui, label, REPLY, c.text);
                let at = Rect::from_min_size(note.right_top(), link.size());
                let show = crate::widgets::Link::new(label).style(REPLY).color(c.text);
                if ui.put(at, show).clicked() {
                    actions.push(RowAction::ShowReply(msg.id));
                }
            }
            y += 22.0;
        }
        if let Some(forward) = &head.forward {
            actions.extend(forward.paint(ui, id, pos2(x, y)).map(RowAction::Original));
            y += 22.0;
        }
        if let Some(line) = &head.line {
            y = top + line.baseline - NAME.baseline();
        }
        head.name.paint(ui.painter(), pos2(x, y));
        if !msg.author.deleted {
            let name = Rect::from_min_size(pos2(x, y), head.name.size());
            actions.extend(author_links(ui, cx, id, avatar, name));
        }
        let name_end = x + head.name.width();
        let mid = y + NAME.line_px() / 2.0;
        let marks = head.styled.paint_marks(ui, id, name_end, mid);
        let mut tx = name_end + marks;
        if let Some(bot) = &head.bot {
            bot.paint(ui, pos2(tx, mid));
            tx += bot.width();
        }
        tx += 8.0;
        if let Some(tag) = &head.tag {
            // No control of the message: the keyboard reaches the tag on
            // the profile card.
            let sense = Sense::CLICK;
            if tag
                .show(ui, id.with("server-tag"), pos2(tx, mid), sense)
                .clicked()
            {
                actions.push(RowAction::ServerTag(tag.server()));
            }
            tx += tag.width() + 8.0;
        }
        let clock_y = head
            .line
            .as_ref()
            .map(|line| top + line.top + clock_top(line.baseline - line.top));
        match (&head.status, &cx.send) {
            (Some(status), Some(SendState::Sending { visible, .. })) => {
                if let Some(clock_y) = clock_y.filter(|_| *visible) {
                    paint_spinner(ui, pos2(side - 10.0, clock_y + 4.0), c.muted);
                } else if *visible {
                    paint_spinner(ui, pos2(tx, y + 5.0 + 1.5), c.muted);
                    status.paint(ui.painter(), pos2(tx + 15.0, y + 3.0));
                }
            }
            (Some(status), Some(SendState::Queued)) => {
                status.paint(ui.painter(), pos2(tx, y + 3.0));
            }
            (Some(status), Some(send)) if send.stopped() => {
                icons::paint(
                    ui.painter(),
                    Icon::Warning,
                    pos2(tx, y + 5.0),
                    13.0,
                    c.danger,
                );
                status.paint(ui.painter(), pos2(tx + 18.0, y + 3.0));
            }
            _ => {
                let at = match clock_y {
                    Some(clock_y) => pos2(side - head.time.width(), clock_y),
                    None => pos2(tx, y + 4.0),
                };
                let time_rect = Rect::from_min_size(at, head.time.size());
                head.time.paint(ui.painter(), time_rect.min);
                let response = ui.interact(time_rect, id.with("time"), Sense::hover());
                Tooltip::new(&time::format_full(msg.created_at)).on_hover(&response, Side::Above);
            }
        }
    }
    if let Some(gutter) = &layout.gutter
        && hovered
    {
        let at = pos2(side - gutter.width(), top + gutter_top(cx));
        let grect = Rect::from_min_size(at, gutter.size());
        gutter.paint(ui.painter(), grect.min);
        let response = ui.interact(grect, id.with("gutter"), Sense::hover());
        Tooltip::new(&time::format_full(msg.created_at)).on_hover(&response, Side::Above);
    }
    let kept = crate::widgets::motion::toggled(ui.ctx(), id.with("saved-mark"), cx.saved);
    if kept > 0.0 {
        // In the row's margin, where it moves nothing.
        let head = layout.head.is_some() && !cx.compact();
        let down = if head { 9.0 } else { 7.0 };
        // A 12-hour time in the avatar's column runs into the margin
        // (GEL-260): the mark stands in the gap between the time and the text.
        let left = if !head && intl::time_format() == TimeFormat::H12 {
            cx.pad_x + AVATAR
        } else {
            5.0
        };
        let mark = Rect::from_min_size(rect.min + vec2(left, down), Vec2::splat(12.0));
        bookmark(ui.painter(), mark, c.muted, kept);
        let label = texts::bookmarks_title();
        let response = ui.interact(mark, id.with("saved"), Sense::hover());
        crate::widgets::announce(&response, egui::Role::Image, label);
        Tooltip::new(label).on_hover(&response, Side::Above);
    }
    let fade = |ui: &mut Ui, f: &mut dyn FnMut(&mut Ui)| {
        if sending {
            ui.scope(|ui| {
                ui.set_opacity(0.7);
                f(ui);
            });
        } else {
            f(ui);
        }
    };
    let mut link_menu = None;
    let mut card_menu = false;
    let mut file_menu = None;
    if let Some(line) = &layout.system {
        let mark = Rect::from_min_size(
            pos2(rect.left() + cx.pad_x, top),
            vec2(AVATAR, line.line_height()),
        );
        let joined = msg.system.as_ref().is_some_and(|s| s.member_joined());
        let avatar = Rect::from_center_size(mark.center(), Vec2::splat(SYSTEM_AVATAR));
        if joined {
            paint_avatar(
                ui,
                cx.images,
                avatar,
                Some(msg.author.id),
                msg.author.shown_name(),
                cx.author_avatar(),
                8.0,
            );
        } else {
            let call = msg.system.as_ref().and_then(|s| s.call_line());
            let icon = call.map_or(Icon::Poll, |_| Icon::Phone);
            icons::paint_centered(ui.painter(), icon, mark, 14.0, c.muted);
        }
        if line.paint(ui, msg, pos2(x, top), id, &mut text)
            && let Some(reply) = &msg.reply
        {
            actions.push(RowAction::JumpTo(reply.id));
        }
        if !msg.author.deleted
            && let Some(name) = line.name_rect(pos2(x, top))
        {
            actions.extend(author_links(ui, cx, id, Some(avatar), name));
        }
    }
    if let Some((y, card)) = &layout.poll
        && let Some(poll) = &cx.poll
    {
        let painted = card.paint(ui, poll, pos2(x, top + y), id, cx.now, &mut text);
        card_menu = painted.menu;
        actions.extend(painted.action.map(|a| RowAction::Poll(msg.id, a)));
    }
    if let Some((y, laid)) = &layout.content {
        let origin = pos2(x, top + y);
        fade(ui, &mut |ui| {
            let painted = laid.paint(ui, origin, id, true, cx.copied);
            if let Some(action) = painted.action {
                actions.push(RowAction::Content(msg.id, action));
            }
            if let Some(response) = painted.text {
                crate::text::join(&mut text, response);
            }
            link_menu = painted.link_menu;
        });
    }
    if let Some((y, size)) = &layout.gif
        && let (Some(gif), Some(url)) = (&msg.gif, &cx.gif_url)
    {
        let r = Rect::from_min_size(pos2(x, top + y), *size);
        attachments::paint_gif(ui, cx.images, gif, url, msg.id, r, id);
        if let Some(star) = cx.star
            && star.show(ui, r, gif, id.with("gif"))
        {
            actions.push(RowAction::Star(gif.clone(), star == super::gif::Star::Add));
        }
    }
    if let Some((y, media)) = &layout.media {
        let origin = pos2(x, top + y);
        fade(
            ui,
            &mut |ui| match media.paint(ui, cx.images, origin, id, &mut text) {
                Some(MediaAction::Menu(file)) => file_menu = Some(file),
                Some(a) => actions.push(RowAction::Media(a.of(msg))),
                None => {}
            },
        );
    }
    if let Some((y, line)) = &layout.files_above {
        line.paint(ui.painter(), pos2(x, top + y));
    }
    if let Some((y, previews)) = &layout.previews
        && let Some(a) = previews.paint(
            ui,
            cx.images,
            pos2(x, top + y),
            id,
            (cx.actions && cx.can_delete && !cx.pending()).then_some(msg.id),
            &mut text,
        )
    {
        actions.push(RowAction::Media(a.of(msg)));
    }
    if let Some(y) = layout.invites
        && let Some(a) =
            super::invite_card::paint(ui, cx.images, &cx.invites, pos2(x, top + y), column, id)
    {
        actions.push(RowAction::Invite(a));
    }
    if let Some((y, chips)) = &layout.reactions {
        let name_of = |u: Uuid| cx.name_of(u);
        match reactions::paint(
            ui,
            chips,
            pos2(x, top + y),
            id,
            cx.me,
            match (cx.actions, cx.can_react) {
                (false, _) => reactions::Toggle::None,
                (true, true) => reactions::Toggle::Any,
                (true, false) => reactions::Toggle::Mine,
            },
            cx.actions,
            &name_of,
        ) {
            Some(ChipAction::Toggle(emoji, add)) => {
                actions.push(RowAction::React(msg.id, emoji, add));
            }
            Some(ChipAction::Who(emoji)) => {
                actions.push(RowAction::Reactions(msg.id, emoji));
            }
            None => {}
        }
    }
    if let Some((y, block)) = &layout.status_line {
        let p = pos2(x, top + y);
        if cx.send.as_ref().is_some_and(SendState::stopped) {
            icons::paint(
                ui.painter(),
                Icon::Warning,
                pos2(p.x, p.y + 2.0),
                13.0,
                c.danger,
            );
            block.paint(ui.painter(), pos2(p.x + 18.0, p.y));
        } else if matches!(cx.send, Some(SendState::Sending { visible: true, .. })) {
            paint_spinner(ui, pos2(p.x, p.y + 3.8), c.muted);
            block.paint(ui.painter(), pos2(p.x + 15.0, p.y));
        } else if cx.send == Some(SendState::Queued) {
            block.paint(ui.painter(), p);
        }
    }
    if let Some((y, failure)) = &layout.failure {
        let p = pos2(x, top + y);
        failure.text.paint(ui.painter(), p);
        let by = p.y + failure.text.height() + 6.0;
        let mut ui2 = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(p.x, by), vec2(column, 32.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui2.spacing_mut().item_spacing.x = 6.0;
        if failure.retry && ui2.add(Button::new(texts::row_resend()).small()).clicked() {
            actions.push(RowAction::Retry(msg.id));
        }
        if failure.edit
            && ui2
                .add(
                    Button::new(texts::row_edit())
                        .small()
                        .variant(ButtonVariant::Ghost),
                )
                .clicked()
        {
            actions.push(RowAction::TakeBack(msg.id));
        }
        if ui2
            .add(
                Button::new(texts::row_discard())
                    .small()
                    .variant(ButtonVariant::Ghost),
            )
            .clicked()
        {
            actions.push(RowAction::Discard(msg.id));
        }
    }
    if let Some(y) = layout.cancel {
        let mut ui2 = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(pos2(x, top + y), vec2(column, 32.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if ui2
            .add(
                Button::new(common::cancel())
                    .small()
                    .variant(ButtonVariant::Ghost),
            )
            .clicked()
        {
            actions.push(RowAction::Cancel(msg.id));
        }
    }
    if let (Some((y, editor_h)), Some(edit), Some(drawn)) = (layout.edit, edit, cx.edit) {
        let rect = Rect::from_min_size(pos2(x, top + y), vec2(column, editor_h));
        let files = layout.edit_files.as_ref();
        paint_editor(ui, cx, rect, edit, files, drawn.names, &mut actions);
    }
    if (hovered || menu_open)
        && let Some(bar) = bar_rect(cx, rect)
    {
        paint_bar(ui, cx, bar, id, menu_open, &mut actions);
    }
    Painted {
        actions,
        text_menu: card_menu || text.is_some_and(|r| r.secondary_clicked()),
        link_menu,
        file_menu,
    }
}

/// The author's name and avatar open their profile (GEL-313); a right
/// click, Umschalt+F10 or the menu key on them their person menu. The
/// name is a control of the message (`list_keys`), the avatar no Tab stop.
fn author_links(
    ui: &mut Ui,
    cx: &RowCx,
    id: egui::Id,
    avatar: Option<Rect>,
    name: Rect,
) -> Option<RowAction> {
    let theme = Theme::of(ui.ctx());
    let label = bot_label::spoken(cx.author_shown(), cx.msg.author.kind());
    // A webhook is nobody's account (GEL-337): there is nothing to open.
    if cx.msg.author.webhook {
        let name = ui.interact(name, id.with("author"), Sense::hover());
        crate::widgets::announce(&name, egui::Role::Label, &label);
        return None;
    }
    let avatar = avatar.map(|at| ui.interact(at, id.with("author-avatar"), Sense::CLICK));
    let name = ui.interact(name.expand(2.0), id.with("author"), Sense::click());
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &*label));
    if name.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), name.rect, 2.0, &theme);
    }
    if name.hovered() || avatar.as_ref().is_some_and(|a| a.hovered()) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if name.hovered() {
        let y = name.rect.bottom() - 3.0;
        let stroke = Stroke::new(1.0, theme.c.text);
        ui.painter()
            .hline(name.rect.left() + 2.0..=name.rect.right() - 2.0, y, stroke);
    }
    let on_avatar = avatar.filter(|a| a.clicked() || a.secondary_clicked());
    let menu = on_avatar.as_ref().is_some_and(|a| a.secondary_clicked())
        || name.secondary_clicked()
        || crate::screens::shell::row_menu::menu_key(ui, &name);
    let open = on_avatar.is_some() || name.clicked();
    (menu || open).then(|| RowAction::Person {
        user: cx.msg.author.id,
        name: cx.msg.author.name.clone(),
        anchor: on_avatar.map_or(name.rect, |a| a.rect),
        menu,
    })
}

/// A message on its way: a turning ring, a clock under reduced motion.
fn paint_spinner(ui: &Ui, min: Pos2, color: Color32) {
    if crate::theme::motion::reduced(ui.ctx()) {
        icons::paint(ui.painter(), Icon::Clock, min, 10.0, color);
        return;
    }
    let t = ui.input(|i| i.time) as f32;
    let center = min + Vec2::splat(5.0);
    let start = (t / 0.8).fract() * std::f32::consts::TAU;
    let points: Vec<Pos2> = (0..=24)
        .map(|i| {
            let a = start + i as f32 / 24.0 * std::f32::consts::TAU * 0.75;
            center + vec2(a.cos(), a.sin()) * 4.0
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(2.0, color)));
    ui.ctx().request_repaint();
}

fn paint_bar(
    ui: &mut Ui,
    cx: &RowCx,
    bar: Rect,
    id: egui::Id,
    menu_open: bool,
    actions: &mut Vec<RowAction>,
) {
    let theme = Theme::of(ui.ctx());
    let bar = crate::widgets::snap(ui.ctx(), bar);
    let c = theme.c;
    let painter = ui.painter();
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(41),
    };
    let rounding = corner(theme.radius.sm);
    painter.add(shadow.as_shape(bar, rounding));
    painter.rect(
        bar,
        rounding,
        c.panel,
        crate::widgets::line(ui.ctx(), c.border),
        StrokeKind::Inside,
    );
    let mut x = bar.left() + 3.0;
    for button in bar_buttons(cx) {
        let r = Rect::from_min_size(pos2(x, bar.top() + 2.0), vec2(30.0, BAR - 4.0));
        let more = button.item == BarItem::More;
        let delete = button.item == BarItem::Delete;
        // "Löschen" takes no keyboard focus (`tabIndex={-1}`).
        let sense = if delete {
            Sense::click() - Sense::FOCUSABLE
        } else {
            Sense::click()
        };
        let response = ui.interact(r, bar_id(id, &button.item), sense);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &button.label));
        let lit = response.hovered() || (menu_open && more);
        let given = matches!(button.item, BarItem::React { given: true, .. });
        if given {
            ui.painter()
                .rect_filled(r, corner(theme.radius.xs), c.selected);
        } else if lit {
            ui.painter()
                .rect_filled(r, corner(theme.radius.xs), c.hover);
        }
        if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, theme.radius.xs, &theme);
        }
        let fg = if lit { c.text } else { c.muted };
        match &button.item {
            BarItem::React { emoji, .. } => {
                let glyph = Block::single(ui, emoji, text::glyph(16.0), c.text);
                glyph.paint(
                    ui.painter(),
                    r.center() - vec2(glyph.width(), glyph.height()) / 2.0,
                );
            }
            BarItem::Delete => icons::paint_centered(ui.painter(), Icon::Trash, r, 14.0, c.danger),
            item => {
                let (icon, size) = match item {
                    BarItem::Picker => (Icon::Smile, 16.0),
                    BarItem::Reply => (Icon::Reply, 14.0),
                    BarItem::Edit => (Icon::Pencil, 14.0),
                    _ => (Icon::More, 14.0),
                };
                icons::paint_centered(ui.painter(), icon, r, size, fg);
            }
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !(menu_open && more) {
            Tooltip::new(&button.tooltip).on_hover(&response, Side::Above);
        }
        if response.clicked() {
            let shift = ui.input(|i| i.modifiers.shift);
            actions.push(bar_action(&button.item, cx.msg.id, r, shift));
        }
        x += 32.0;
    }
}

pub(super) fn editor_id(message: Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-edit", message))
}

/// What a key in an editor's field asks for.
pub enum EditKey {
    Save,
    Cancel,
}

/// The text field of an editor (a message's, a scheduled message's) at
/// `rect`, its suggestions `list` above it.
#[allow(clippy::too_many_arguments)]
pub fn edit_field(
    ui: &mut Ui,
    images: &Images,
    edit_id: egui::Id,
    rect: Rect,
    list: &Suggestions,
    invalid: bool,
    me: Uuid,
    edit: Editing,
    names: Names,
) -> Option<EditKey> {
    let theme = Theme::of(ui.ctx());
    let Editing {
        draft,
        autofocus,
        ui: state,
        enter,
        bare,
    } = edit;
    let mut asked = None;
    // The list's keys before the editor's own.
    if !list.is_empty() {
        let list_rect = Rect::from_min_size(
            pos2(rect.left(), rect.top() - list_space(ui.ctx(), list.len())),
            vec2(rect.width(), list_height(ui.ctx(), list.len())),
        );
        let ground = theme.c.elevated;
        state.show_list(ui, images, edit_id, list_rect, ground, list, draft, me);
    }
    let focused = ui.memory(|m| m.has_focus(edit_id));
    // `.ui-field` (#561), the danger frame while the edit is not valid.
    if bare.is_none() {
        crate::widgets::field_box(ui.painter(), rect, &theme, focused, invalid);
    }
    let side = if bare.is_some() { 0 } else { 9 };
    // Enter saves only what may be saved; it never breaks the line.
    let saves = enter == Enter::Saves;
    if saves && focused && ui.input_mut(|i| super::consume_plain(i, egui::Key::Enter)) && !invalid {
        asked = Some(EditKey::Save);
    }
    // Esc drops egui's focus before the frame runs; it was the editor's.
    if saves
        && (focused || ui.memory(|m| m.had_focus_last_frame(edit_id)))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        asked = Some(EditKey::Cancel);
    }
    if focused {
        super::format_bar::keys(ui.ctx(), edit_id, draft);
    }
    let inner = rect.shrink(1.0);
    let shown = ui
        .scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_clip_rect(inner.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(edit_id.with("scroll"))
                .max_height(inner.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let field = DraftField {
                        id: edit_id,
                        style: EDIT,
                        names: Names {
                            picked: &state.picked,
                            ..names
                        },
                    };
                    field.show(ui, draft, |edit| {
                        let edit = match bare {
                            Some(words) => edit.hint_text(egui::text::LayoutJob::single_section(
                                words.to_owned(),
                                EDIT.format(theme.c.subtle),
                            )),
                            None => edit,
                        };
                        edit.frame(egui::Frame::NONE.inner_margin(egui::Margin {
                            left: side,
                            right: side,
                            top: 7,
                            bottom: 7,
                        }))
                        .desired_width(inner.width())
                        .min_size(inner.size())
                    })
                })
                .inner
        })
        .inner;
    super::field_menu::show(ui, &shown);
    let output = shown.output;
    if let Some(range) = output.cursor_range {
        let caret = (range.primary.index == range.secondary.index).then_some(range.primary.index.0);
        if caret != state.last_caret {
            state.list.reset();
        }
        state.last_caret = caret;
        state.caret_seen = Some(range.primary.index.0);
    } else if !output.response.has_focus() {
        state.last_caret = None;
    }
    let end = autofocus.then(|| draft.chars().count());
    if let Some(caret) = state.caret.take().or(end) {
        output.response.request_focus();
        let mut field = output.state.clone();
        let at = egui::text::CCursor::new(caret);
        field
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(at)));
        field.store(ui.ctx(), edit_id);
        state.last_caret = Some(caret);
        state.caret_seen = Some(caret);
    }
    super::format_bar::show(ui, edit_id, inner, &output, draft);
    asked
}

/// How tall an editor's field `width` wide is: as many lines as `draft`
/// wraps to inside its padding; past 400 it scrolls.
pub fn edit_field_height(ui: &Ui, draft: Draft, width: f32) -> f32 {
    let theme = Theme::of(ui.ctx());
    let job = draft.look(ui.ctx()).job(&theme, EDIT, width - 2.0 - 18.0);
    let lines = ui.fonts_mut(|f| f.layout_job(job)).rows.len().max(1) as f32;
    (lines * EDIT.line_px() + 18.0).clamp(50.75, 400.0)
}

/// The editor with its field at `rect`, its suggestions above it, and the
/// message's files and its actions below.
fn paint_editor(
    ui: &mut Ui,
    cx: &RowCx,
    rect: Rect,
    edit: Editing,
    files: Option<&FileChips>,
    names: Names,
    actions: &mut Vec<RowAction>,
) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let (id, error) = (cx.msg.id, cx.edit_error);
    let edit_id = editor_id(id);
    match edit_field(
        ui,
        cx.images,
        edit_id,
        rect,
        cx.edit_suggestions,
        error.is_some(),
        cx.me,
        Editing {
            ui: &mut *edit.ui,
            ..edit
        },
        names,
    ) {
        Some(EditKey::Save) => actions.push(RowAction::SaveEdit(id)),
        Some(EditKey::Cancel) => actions.push(RowAction::CancelEdit),
        None => {}
    }
    // The two keys, the emoji, "Abbrechen" and "Speichern": the
    // actions line starts 6 below the field or the files; its text sits 4
    // below that.
    let mut line = rect.bottom() + 6.0;
    if let Some(files) = files {
        let at = pos2(rect.left(), line);
        files.paint(ui, cx.images, at);
        files.controls(ui, at, edit_id, &mut edit.ui.files);
        line += files.height() + 6.0;
    }
    if let Some(error) = error {
        let block = Block::single(ui, error, EDIT_ERROR, c.danger);
        block.paint(ui.painter(), pos2(rect.left(), line));
        ui.interact(
            Rect::from_min_size(pos2(rect.left(), line), block.size()),
            edit_id.with("error"),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, error));
        line += EDIT_ERROR.line_px() + 6.0;
    }
    let y = line + 4.0;
    let label = META.weight(600.0);
    let save = Block::single(ui, common::save(), label, c.accent_ink);
    let cancel = Block::single(ui, common::cancel(), label, c.text);
    let save_rect = Rect::from_min_size(
        pos2(rect.right() - save.width() - 20.0, line),
        vec2(save.width() + 20.0, 26.0),
    );
    let cancel_rect = Rect::from_min_size(
        pos2(save_rect.left() - 6.0 - cancel.width() - 20.0, line),
        vec2(cancel.width() + 20.0, 26.0),
    );
    // Before "Abbrechen", also in the Tab order.
    let emoji_rect = Rect::from_min_size(
        pos2(cancel_rect.left() - 6.0 - 36.0, line),
        vec2(36.0, 26.0),
    );
    // Only where it fits beside the buttons.
    let hint = Block::single(ui, texts::row_edit_hint(), META, c.muted);
    if rect.left() + hint.width() + 12.0 <= emoji_rect.left() {
        hint.paint(ui.painter(), pos2(rect.left(), y));
    }
    let r_emoji = ui.interact(emoji_rect, edit_id.with("emoji"), Sense::click());
    let emoji = texts::composer_insert_emoji();
    r_emoji.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, emoji));
    if r_emoji.hovered() {
        ui.painter()
            .rect_filled(emoji_rect, corner(theme.radius.xs), c.hover);
    }
    icons::paint_centered(
        ui.painter(),
        Icon::Smile,
        emoji_rect,
        16.0,
        if r_emoji.hovered() { c.text } else { c.muted },
    );
    Tooltip::new(emoji).on_hover(&r_emoji, Side::Above);
    if r_emoji.clicked() {
        actions.push(RowAction::EditEmoji(id));
    }
    let r_cancel = ui.interact(cancel_rect, edit_id.with("cancel"), Sense::click());
    r_cancel.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, common::cancel()));
    if r_cancel.hovered() {
        ui.painter()
            .rect_filled(cancel_rect, corner(theme.radius.xs), c.hover);
    }
    cancel.paint(ui.painter(), pos2(cancel_rect.left() + 10.0, y));
    // `disabled` while the draft cannot be saved.
    let alpha = if error.is_some() { 0.5 } else { 1.0 };
    let fill = theme.accent_fill().map(|c| c.gamma_multiply(alpha));
    fill.paint(
        ui.painter(),
        save_rect,
        corner(theme.radius.xs),
        Stroke::NONE,
    );
    save.paint_tinted(
        ui.painter(),
        pos2(save_rect.left() + 10.0, y),
        error.map(|_| c.accent_ink.gamma_multiply(alpha)),
    );
    let r_save = ui.interact(
        save_rect,
        edit_id.with("save"),
        if error.is_some() {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    r_save.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, error.is_none(), common::save())
    });
    if r_cancel.clicked() {
        actions.push(RowAction::CancelEdit);
    }
    if r_save.clicked() {
        actions.push(RowAction::SaveEdit(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of a message's context has no bar: its message is not in the
    /// loaded history, where reply, edit and the menu look it up.
    #[test]
    fn a_context_row_has_no_bar() {
        let me = Uuid::from_u128(1);
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::nil(),
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let quick = quick_reactions(Vec::new());
        let cx = RowCx {
            msg: &msg,
            continued: false,
            mine: true,
            mentioned: false,
            reply_folded: false,
            send: None,
            can_send: true,
            can_edit: true,
            can_react: true,
            can_delete: true,
            poll: None,
            can_end_poll: false,
            me,
            names: &names,
            roles: crate::screens::chat::content::no_roles(),
            channels: crate::screens::chat::content::no_channels(),
            own: crate::screens::chat::own_emoji::tests::none(),
            now: chrono::Utc::now(),
            revealed: &revealed,
            spoilers_shown: false,
            copied: None,
            images: &images,
            call: super::super::player::tests::no_call(),
            reactions: Vec::new(),
            edit: None,
            edit_files: None,
            edit_error: None,
            edit_suggestions: &suggest::NONE,
            highlight: 0.0,
            gif_url: None,
            star: None,
            uploads: None,
            actions: true,
            quick: &quick,
            shift: false,
            narrow: false,
            pad_x: PAD_X,
            display: MessageDisplay::Cozy,
            text_scale: 1.0,
            invites: Vec::new(),
            author_style: None,
            author_frame: None,
            saved: false,
            files_above: false,
            origin_hidden: false,
            author: None,
            reply_author: None,
        };
        // Three quick reactions lead the bar (GEL-177).
        assert_eq!(bar_buttons(&cx).len(), 7);
        let shown = RowCx {
            actions: false,
            ..cx
        };
        assert!(bar_buttons(&shown).is_empty());
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 40.0));
        assert!(bar_rect(&shown, rect).is_none());
    }

    /// What a `RowCx` borrows, for the bar's tests: my own message.
    struct Fixture {
        me: Uuid,
        msg: Message,
        names: HashMap<String, String>,
        revealed: HashSet<usize>,
        images: Images,
        quick: Vec<String>,
    }

    /// GEL-260: the saved mark is beside the time in the avatar's column on
    /// either clock, not over it, and the row is equally tall.
    #[test]
    fn the_saved_mark_is_beside_the_time_on_either_clock() {
        let _clock = intl::clock_on_this_thread(TimeFormat::Auto);
        let draw = |clock, display, continued, saved| {
            intl::set_time_format(clock);
            let fixture = Fixture::new();
            let mut harness = egui_kittest::Harness::builder()
                .with_size(vec2(600.0, 60.0))
                .renderer(crate::app::testkit::gpu_renderer())
                .build_ui_state(
                    move |ui, height: &mut f32| {
                        crate::fonts::install(ui.ctx());
                        crate::theme::ensure(ui.ctx());
                        let cx = RowCx {
                            display,
                            continued,
                            saved,
                            ..fixture.cx()
                        };
                        let laid = layout(ui, &cx, 600.0);
                        *height = laid.height;
                        let rect = Rect::from_min_size(Pos2::ZERO, vec2(600.0, laid.height));
                        let look = Look {
                            hovered: true,
                            menu_open: false,
                        };
                        paint(ui, &cx, &laid, rect, look, None);
                    },
                    0.0,
                );
            harness.run_steps(4);
            (harness.render().expect("render"), *harness.state())
        };
        for (display, continued) in [
            (MessageDisplay::Cozy, true),
            (MessageDisplay::Compact, true),
            (MessageDisplay::Compact, false),
        ] {
            let heights = [TimeFormat::H23, TimeFormat::H12].map(|clock| {
                let (plain, height) = draw(clock, display, continued, false);
                let (marked, _) = draw(clock, display, continued, true);
                let ground = *plain.get_pixel(1, 12);
                let mut mark = 0;
                for (x, y, pixel) in marked.enumerate_pixels() {
                    if pixel != plain.get_pixel(x, y) {
                        mark += 1;
                        let under = *plain.get_pixel(x, y);
                        assert_eq!(under, ground, "{clock:?} {display:?} at {x}, {y}");
                    }
                }
                assert!(mark > 0, "the mark shows");
                height
            });
            assert_eq!(heights[0], heights[1]);
        }
    }

    impl Fixture {
        fn new() -> Self {
            let me = Uuid::from_u128(1);
            let msg = serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(2),
                "channel_id": Uuid::nil(),
                "author": {"id": me, "name": "Lena", "avatar_url": null},
                "content": "Hallo",
                "created_at": "2026-11-05T16:21:00Z",
                "edited_at": null,
                "revision": 0,
                "created_order": 1,
            }))
            .expect("message");
            Fixture {
                me,
                msg,
                names: HashMap::new(),
                revealed: HashSet::new(),
                images: Images::new(
                    gelabber_client::Client::new("http://127.0.0.1:9").expect("client"),
                ),
                quick: quick_reactions(Vec::new()),
            }
        }

        /// My message, which I may answer, edit and delete; Shift up.
        fn cx(&self) -> RowCx<'_> {
            RowCx {
                msg: &self.msg,
                continued: false,
                mine: true,
                mentioned: false,
                reply_folded: false,
                send: None,
                can_send: true,
                can_edit: true,
                can_react: true,
                can_delete: true,
                poll: None,
                can_end_poll: false,
                me: self.me,
                names: &self.names,
                roles: crate::screens::chat::content::no_roles(),
                channels: crate::screens::chat::content::no_channels(),
                own: crate::screens::chat::own_emoji::tests::none(),
                now: chrono::Utc::now(),
                revealed: &self.revealed,
                spoilers_shown: false,
                copied: None,
                images: &self.images,
                call: super::super::player::tests::no_call(),
                reactions: Vec::new(),
                edit: None,
                edit_files: None,
                edit_error: None,
                edit_suggestions: &suggest::NONE,
                highlight: 0.0,
                gif_url: None,
                star: None,
                uploads: None,
                actions: true,
                quick: &self.quick,
                shift: false,
                narrow: false,
                pad_x: PAD_X,
                display: MessageDisplay::Cozy,
                text_scale: 1.0,
                invites: Vec::new(),
                author_style: None,
                author_frame: None,
                saved: false,
                files_above: false,
                origin_hidden: false,
                author: None,
                reply_author: None,
            }
        }
    }

    fn items(cx: &RowCx) -> Vec<BarItem> {
        bar_buttons(cx).into_iter().map(|b| b.item).collect()
    }

    fn react(emoji: &str, given: bool) -> BarItem {
        BarItem::React {
            emoji: emoji.to_owned(),
            given,
        }
    }

    #[test]
    fn quick_reactions_fill_up_from_the_fallback() {
        let quick =
            |ranked: &[&str]| quick_reactions(ranked.iter().map(|e| (*e).to_owned()).collect());
        assert_eq!(quick(&[]), ["👍", "❤️", "😂"]);
        assert_eq!(quick(&["🎉"]), ["🎉", "👍", "❤️"]);
        assert_eq!(quick(&["❤️", "🎉"]), ["❤️", "🎉", "👍"]);
        assert_eq!(quick(&["🎉", "😮", "😢", "👀"]), ["🎉", "😮", "😢"]);
    }

    /// `MessageRow.tsx`'s bar: three quick reactions, then "Reaktion
    /// hinzufügen", "Antworten", "Nachricht bearbeiten", "Weitere Aktionen".
    #[test]
    fn the_bar_starts_with_three_quick_reactions() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let f = Fixture::new();
        let cx = f.cx();
        assert_eq!(
            items(&cx),
            [
                react("👍", false),
                react("❤️", false),
                react("😂", false),
                BarItem::Picker,
                BarItem::Reply,
                BarItem::Edit,
                BarItem::More,
            ]
        );
        assert_eq!(bar_buttons(&cx)[0].label, "Mit 👍 reagieren");
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 40.0));
        let bar = bar_rect(&cx, rect).expect("bar");
        assert_eq!(bar.width(), 7.0 * 32.0 + 4.0);
        // In its own row, so that it covers no other message.
        assert!(rect.contains_rect(bar), "{bar:?}");
        let narrow = RowCx {
            narrow: true,
            ..f.cx()
        };
        assert_eq!(
            items(&narrow),
            [BarItem::Picker, BarItem::Reply, BarItem::More]
        );

        let given = RowCx {
            reactions: vec![Shown {
                emoji: "👍".into(),
                users: vec![f.me],
            }],
            ..f.cx()
        };
        let first = &bar_buttons(&given)[0];
        assert_eq!(first.item, react("👍", true));
        assert_eq!(first.label, "Reaktion 👍 entfernen");

        let silent = RowCx {
            can_send: false,
            can_edit: false,
            can_react: false,
            ..f.cx()
        };
        assert!(
            !items(&silent)
                .iter()
                .any(|i| matches!(i, BarItem::React { .. } | BarItem::Picker | BarItem::Reply))
        );

        // GEL-329: reacting follows add_reactions, not send_messages.
        let reader = RowCx {
            can_send: false,
            can_edit: false,
            ..f.cx()
        };
        assert_eq!(
            items(&reader),
            [
                react("👍", false),
                react("❤️", false),
                react("😂", false),
                BarItem::Picker,
                BarItem::More,
            ]
        );
        let writer = RowCx {
            can_react: false,
            ..f.cx()
        };
        assert_eq!(
            items(&writer),
            [BarItem::Reply, BarItem::Edit, BarItem::More]
        );
    }

    /// Shift adds "Löschen" between edit and more on my own message; it
    /// takes no keyboard focus, so the focus order stays as it was.
    #[test]
    fn shift_adds_delete_to_my_own_message_only() {
        let f = Fixture::new();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 40.0));
        let held = RowCx {
            shift: true,
            narrow: false,
            ..f.cx()
        };
        let all = items(&held);
        assert_eq!(
            all[all.len() - 3..],
            [BarItem::Edit, BarItem::Delete, BarItem::More]
        );
        let bar = bar_rect(&held, rect).expect("bar");
        assert_eq!(bar.width(), 8.0 * 32.0 + 4.0);
        assert_eq!(
            more_rect(&held, rect).expect("more").right(),
            bar.right() - 3.0
        );
        let theirs = RowCx {
            mine: false,
            can_delete: true,
            poll: None,
            can_end_poll: false,
            shift: true,
            narrow: false,
            ..f.cx()
        };
        assert!(!items(&theirs).contains(&BarItem::Delete));
        assert!(!items(&f.cx()).contains(&BarItem::Delete));
        assert_eq!(bar_ids(&held), bar_ids(&f.cx()));
    }

    /// GEL-250: the bar's tooltips are its names, but "Nachricht bearbeiten"
    /// shows "Bearbeiten" as the menu names it, and "Löschen" and
    /// "Antworten" their Shift hints (GEL-228).
    #[test]
    fn the_bar_shows_its_names_as_tooltips_but_edit_delete_and_reply() {
        let _german = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let f = Fixture::new();
        let held = RowCx {
            shift: true,
            narrow: false,
            ..f.cx()
        };
        let buttons = bar_buttons(&held);
        let edit = buttons
            .iter()
            .find(|b| b.item == BarItem::Edit)
            .expect("edit");
        assert_eq!(edit.label, "Nachricht bearbeiten");
        assert_eq!(edit.tooltip, "Bearbeiten");
        let delete = buttons
            .iter()
            .find(|b| b.item == BarItem::Delete)
            .expect("delete");
        assert_eq!(delete.label, "Löschen");
        assert_eq!(delete.tooltip, "Löschen");
        let reply = buttons
            .iter()
            .find(|b| b.item == BarItem::Reply)
            .expect("reply");
        assert_eq!(reply.label, "Antworten");
        assert_eq!(reply.tooltip, "Antworten (Umschalt: ohne Benachrichtigung)");
        for button in &buttons {
            if !matches!(
                button.item,
                BarItem::Edit | BarItem::Delete | BarItem::Reply
            ) {
                assert_eq!(button.tooltip, button.label, "{:?}", button.item);
            }
        }
    }

    #[test]
    fn a_click_on_a_bar_button_asks_for_its_action() {
        let id = Uuid::from_u128(7);
        let r = Rect::from_min_size(pos2(5.0, 6.0), vec2(30.0, 28.0));
        assert!(matches!(
            bar_action(&react("👍", false), id, r, false),
            RowAction::React(i, e, true) if i == id && e == "👍"
        ));
        assert!(matches!(
            bar_action(&react("👍", true), id, r, false),
            RowAction::React(i, e, false) if i == id && e == "👍"
        ));
        assert!(matches!(
            bar_action(&BarItem::Delete, id, r, true),
            RowAction::Delete(i, true) if i == id
        ));
        assert!(matches!(
            bar_action(&BarItem::Delete, id, r, false),
            RowAction::Delete(i, false) if i == id
        ));
        assert!(matches!(
            bar_action(&BarItem::More, id, r, false),
            RowAction::Menu(i, at, _) if i == id && at == r
        ));
    }

    /// The editor is as tall as the draft wraps, not as its hard lines;
    /// an error line makes room for itself.
    #[test]
    fn the_editor_grows_with_wrapped_lines() {
        let me = Uuid::from_u128(1);
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::nil(),
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let long = "Wort ".repeat(80);
        let plain_names = Names {
            members: &[],
            picked: &HashMap::new(),
            keywords: false,
        };
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut heights = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for (draft, error) in [
                ("kurz", None),
                (long.as_str(), None),
                ("kurz", Some("Nachricht fehlt.")),
            ] {
                let cx = RowCx {
                    msg: &msg,
                    continued: false,
                    mine: true,
                    mentioned: false,
                    reply_folded: false,
                    send: None,
                    can_send: true,
                    can_edit: true,
                    can_react: true,
                    can_delete: true,
                    poll: None,
                    can_end_poll: false,
                    me,
                    names: &names,
                    roles: crate::screens::chat::content::no_roles(),
                    channels: crate::screens::chat::content::no_channels(),
                    own: crate::screens::chat::own_emoji::tests::none(),
                    now: chrono::Utc::now(),
                    revealed: &revealed,
                    spoilers_shown: false,
                    copied: None,
                    images: &images,
                    call: super::super::player::tests::no_call(),
                    reactions: Vec::new(),
                    edit: Some(plain_names.of(draft)),
                    edit_files: None,
                    edit_error: error,
                    edit_suggestions: &suggest::NONE,
                    highlight: 0.0,
                    gif_url: None,
                    star: None,
                    uploads: None,
                    actions: true,
                    quick: &[],
                    shift: false,
                    narrow: false,
                    pad_x: PAD_X,
                    display: MessageDisplay::Cozy,
                    text_scale: 1.0,
                    invites: Vec::new(),
                    author_style: None,
                    author_frame: None,
                    saved: false,
                    files_above: false,
                    origin_hidden: false,
                    author: None,
                    reply_author: None,
                };
                heights.push(layout(ui, &cx, 600.0).edit.expect("editor"));
            }
        });
        output.textures_delta.clear();
        let (short, long, with_error) = (heights[0], heights[1], heights[2]);
        assert_eq!(short.1, 50.75);
        // 400 characters in a column about 500 wide: several lines.
        assert!(long.1 > short.1 + 2.0 * EDIT.line_px(), "{long:?}");
        assert_eq!(with_error.1, short.1);
    }

    const ME: Uuid = Uuid::from_u128(1);

    struct EditorState {
        draft: String,
        ui: EditUi,
        actions: Vec<RowAction>,
        height: f32,
        autofocus: bool,
        members: Vec<mentions::Member>,
    }

    impl EditorState {
        fn suggestions(&self, ctx: &egui::Context) -> Suggestions {
            let source = suggest::Source {
                mentionable: &self.members,
                me: ME,
                keywords: false,
                commands: None,
            };
            self.ui.suggestions(ctx, &self.draft, &source)
        }

        fn saves(&self) -> usize {
            let save = |a: &&RowAction| matches!(a, RowAction::SaveEdit(_));
            self.actions.iter().filter(save).count()
        }

        fn cancels(&self) -> usize {
            let cancel = |a: &&RowAction| matches!(a, RowAction::CancelEdit);
            self.actions.iter().filter(cancel).count()
        }
    }

    /// My message "Hallo" with its editor open on "Hallo ", which has the
    /// keyboard, among Tom and Atom.
    fn editor() -> egui_kittest::Harness<'static, EditorState> {
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(9),
            "channel_id": Uuid::nil(),
            "author": {"id": ME, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(700.0, 400.0))
            // The editor's field has no accessible name.
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, state: &mut EditorState| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::ensure(ui.ctx());
                    let (names, revealed) = Default::default();
                    let suggestions = state.suggestions(ui.ctx());
                    let mut draft = state.draft.clone();
                    let picked = state.ui.picked.clone();
                    let cx = RowCx {
                        msg: &msg,
                        continued: false,
                        mine: true,
                        mentioned: false,
                        reply_folded: false,
                        send: None,
                        can_send: true,
                        can_edit: true,
                        can_react: true,
                        can_delete: true,
                        poll: None,
                        can_end_poll: false,
                        me: ME,
                        names: &names,
                        roles: crate::screens::chat::content::no_roles(),
                        channels: crate::screens::chat::content::no_channels(),
                        own: crate::screens::chat::own_emoji::tests::none(),
                        now: chrono::Utc::now(),
                        revealed: &revealed,
                        spoilers_shown: false,
                        copied: None,
                        images: &images,
                        call: super::super::player::tests::no_call(),
                        reactions: Vec::new(),
                        edit: Some(
                            Names {
                                members: &state.members,
                                picked: &picked,
                                keywords: false,
                            }
                            .of(&state.draft),
                        ),
                        edit_files: None,
                        edit_error: None,
                        edit_suggestions: &suggestions,
                        quick: &[],
                        shift: false,
                        narrow: false,
                        pad_x: PAD_X,
                        display: MessageDisplay::Cozy,
                        text_scale: 1.0,
                        invites: Vec::new(),
                        highlight: 0.0,
                        gif_url: None,
                        star: None,
                        uploads: None,
                        actions: true,
                        author_style: None,
                        author_frame: None,
                        saved: false,
                        files_above: false,
                        origin_hidden: false,
                        author: None,
                        reply_author: None,
                    };
                    let laid = layout(ui, &cx, 600.0);
                    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(600.0, laid.height));
                    let editing = Editing {
                        draft: &mut draft,
                        autofocus: std::mem::take(&mut state.autofocus),
                        ui: &mut state.ui,
                        enter: Enter::Saves,
                        bare: None,
                    };
                    let painted = paint(ui, &cx, &laid, rect, Look::default(), Some(editing));
                    state.height = laid.height;
                    state.draft = draft;
                    state.actions.extend(painted.actions);
                },
                EditorState {
                    draft: "Hallo ".into(),
                    ui: EditUi::default(),
                    actions: Vec::new(),
                    height: 0.0,
                    autofocus: true,
                    members: [(2, "Tom"), (3, "Atom")]
                        .map(|(id, name)| mentions::Member::person(Uuid::from_u128(id), name))
                        .into(),
                },
            );
        harness.run_steps(3);
        harness
    }

    fn type_text(harness: &mut egui_kittest::Harness<'_, EditorState>, text: &str) {
        harness.event(egui::Event::Text(text.into()));
        harness.run_steps(3);
    }

    fn press(harness: &mut egui_kittest::Harness<'_, EditorState>, key: egui::Key) {
        harness.key_press(key);
        harness.run_steps(3);
    }

    /// GEL-333: Strg/⌘+B and the bar format the selected text in the editor.
    #[test]
    fn the_editor_formats_the_selected_text() {
        use egui_kittest::kittest::Queryable as _;
        let mut harness = editor();
        type_text(&mut harness, "Welt");
        for _ in 0.."Welt".len() {
            harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowLeft);
        }
        harness.run_steps(3);
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
        harness.run_steps(3);
        assert_eq!(harness.state().draft, "Hallo **Welt**");
        harness.get_by_label("Fett").click();
        harness.run_steps(3);
        assert_eq!(harness.state().draft, "Hallo Welt");
    }

    /// GEL-336: the editor takes a mention as one, as the composer does.
    #[test]
    fn the_editor_deletes_a_mention_as_one() {
        let mut harness = editor();
        type_text(&mut harness, "@Tom");
        press(&mut harness, egui::Key::ArrowLeft);
        type_text(&mut harness, "x ");
        assert_eq!(harness.state().draft, "Hallo x @Tom");
        press(&mut harness, egui::Key::Delete);
        assert_eq!(harness.state().draft, "Hallo x ");
    }

    #[test]
    fn the_editor_grows_by_its_mention_list() {
        let mut harness = editor();
        let before = harness.state().height;
        type_text(&mut harness, "@to");
        assert_eq!(harness.state().suggestions(&harness.ctx).len(), 2);
        assert_eq!(harness.state().height, before + 75.0 + 6.0);
    }

    /// GEL-342: the editor has the text field's menu too.
    #[test]
    fn a_right_click_in_the_editor_opens_its_menu() {
        use egui_kittest::kittest::Queryable as _;
        let mut harness = editor();
        let field = harness
            .ctx
            .read_response(editor_id(Uuid::from_u128(9)))
            .expect("the field");
        harness.hover_at(field.rect.center());
        harness.step();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: field.rect.center(),
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(2);
        for label in ["Ausschneiden", "Kopieren", "Einfügen"] {
            harness.get_by_label(label);
        }
        harness.get_by_label("Alles auswählen").click();
        harness.run_steps(3);
        // Selected, and the keyboard is back: what is pasted replaces it.
        harness.event(egui::Event::Paste("Tschüss".into()));
        harness.run_steps(2);
        assert_eq!(harness.state().draft, "Tschüss");
        assert_eq!(harness.state().saves(), 0);
    }

    #[test]
    fn the_editor_picks_a_mention_before_it_saves() {
        let mut harness = editor();
        let before = harness.state().height;
        type_text(&mut harness, "@to");
        press(&mut harness, egui::Key::Enter);
        let state = harness.state();
        assert_eq!(state.draft, "Hallo @Tom ");
        assert_eq!(state.ui.picked.get("Tom"), Some(&Uuid::from_u128(2)));
        assert_eq!(state.saves(), 0);
        assert_eq!(state.height, before);
        press(&mut harness, egui::Key::Enter);
        assert_eq!(harness.state().saves(), 1);
    }

    /// Tab picks too, and the keyboard stays in the field behind the name.
    #[test]
    fn the_editor_keeps_the_keyboard_after_tab_picked_a_mention() {
        let mut harness = editor();
        type_text(&mut harness, "@to");
        press(&mut harness, egui::Key::ArrowDown);
        press(&mut harness, egui::Key::Tab);
        assert_eq!(harness.state().draft, "Hallo @Atom ");
        type_text(&mut harness, "und");
        assert_eq!(harness.state().draft, "Hallo @Atom und");
    }

    /// GEL-344: the editor offers emoji as the composer does; the pick
    /// counts as a use, so it leads the next list.
    #[test]
    fn the_editor_picks_an_emoji_by_name() {
        let mut harness = editor();
        type_text(&mut harness, ":gri");
        press(&mut harness, egui::Key::ArrowDown);
        press(&mut harness, egui::Key::Tab);
        assert_eq!(harness.state().draft, "Hallo 😃 ");
        type_text(&mut harness, ":gri");
        press(&mut harness, egui::Key::Enter);
        assert_eq!(harness.state().draft, "Hallo 😃 😃 ");
        assert_eq!(harness.state().saves(), 0);
    }

    /// Where row `i` of the open list is.
    fn suggestion_at(harness: &egui_kittest::Harness<'_, EditorState>, i: usize) -> egui::Pos2 {
        let id = editor_id(Uuid::from_u128(9)).with(("mention", i));
        let row = harness.ctx.read_response(id).expect("the row");
        row.rect.center()
    }

    /// GEL-658: a list that opens under a resting pointer leaves the arrow
    /// keys their row.
    #[test]
    fn a_resting_pointer_does_not_undo_the_arrow_key() {
        let mut harness = editor();
        type_text(&mut harness, ":gri");
        let third = suggestion_at(&harness, 2);
        let mut harness = editor();
        harness.hover_at(third);
        harness.run_steps(3);
        type_text(&mut harness, ":gri");
        press(&mut harness, egui::Key::ArrowDown);
        press(&mut harness, egui::Key::Tab);
        assert_eq!(harness.state().draft, "Hallo 😃 ");
    }

    #[test]
    fn a_moving_pointer_lights_a_suggestion() {
        let mut harness = editor();
        type_text(&mut harness, ":gri");
        for row in [2, 1] {
            harness.hover_at(suggestion_at(&harness, row));
            harness.run_steps(3);
        }
        press(&mut harness, egui::Key::Tab);
        assert_eq!(harness.state().draft, "Hallo 😃 ");
    }

    #[test]
    fn a_click_picks_a_suggestion() {
        let mut harness = editor();
        type_text(&mut harness, ":gri");
        let pos = suggestion_at(&harness, 1);
        harness.hover_at(pos);
        harness.run_steps(3);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(3);
        assert_eq!(harness.state().draft, "Hallo 😃 ");
    }

    /// From the picker, which has the keyboard by then.
    #[test]
    fn an_emoji_goes_where_the_caret_was() {
        let insert = |caret_seen| {
            let mut ui = EditUi {
                caret_seen,
                ..EditUi::default()
            };
            let mut draft = "Hallo Welt".to_owned();
            ui.insert(&mut draft, "👍");
            (draft, ui.caret)
        };
        assert_eq!(insert(Some(5)), ("Hallo👍 Welt".into(), Some(6)));
        assert_eq!(insert(None), ("Hallo Welt👍".into(), Some(11)));
        // The draft got shorter since.
        assert_eq!(insert(Some(99)), ("Hallo Welt👍".into(), Some(11)));
    }

    /// Picked with Shift, one after the other.
    #[test]
    fn emoji_picked_in_a_row_stand_in_the_order_picked() {
        let mut ui = EditUi {
            caret_seen: Some(5),
            ..EditUi::default()
        };
        let mut draft = "Hallo Welt".to_owned();
        ui.insert(&mut draft, "👍");
        ui.insert(&mut draft, "🎉");
        assert_eq!(draft, "Hallo👍🎉 Welt");
        assert_eq!(ui.caret, Some(7));
    }

    /// The caret is still known after the field lost the keyboard.
    #[test]
    fn the_editor_remembers_its_caret_for_the_emoji_picker() {
        let mut harness = editor();
        press(&mut harness, egui::Key::ArrowLeft);
        harness
            .ctx
            .memory_mut(|m| m.request_focus(egui::Id::unique("elsewhere")));
        harness.run_steps(3);
        let state = harness.state_mut();
        let mut draft = std::mem::take(&mut state.draft);
        state.ui.insert(&mut draft, "👍");
        state.draft = draft;
        harness.run_steps(3);
        assert_eq!(harness.state().draft, "Hallo👍 ");
        type_text(&mut harness, "!");
        assert_eq!(harness.state().draft, "Hallo👍! ");
    }

    #[test]
    fn escape_closes_the_list_before_the_edit() {
        let mut harness = editor();
        type_text(&mut harness, "@to");
        press(&mut harness, egui::Key::Escape);
        assert_eq!(harness.state().cancels(), 0);
        assert!(harness.state().suggestions(&harness.ctx).is_empty());
        assert_eq!(harness.state().draft, "Hallo @to");
        press(&mut harness, egui::Key::Escape);
        assert_eq!(harness.state().cancels(), 1);
    }

    /// A message that is only a picture link shows its picture without the
    /// address (GEL-159); text beside the link keeps the text, and an edited
    /// one keeps a line for its "(bearbeitet)".
    #[test]
    fn only_a_picture_link_is_drawn_without_its_address() {
        let me = Uuid::from_u128(1);
        let url = "https://pics.example/katze.gif";
        let message = |content: &str, edited: Option<&str>| -> Message {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(2),
                "channel_id": Uuid::nil(),
                "author": {"id": me, "name": "Lena", "avatar_url": null},
                "content": content,
                "created_at": "2026-11-05T16:21:00Z",
                "edited_at": edited,
                "revision": 0,
                "created_order": 1,
                "previews": [{
                    "url": url,
                    "kind": "image",
                    "image": {"url": "/api/previews/x/y", "width": 1200, "height": 630},
                }],
            }))
            .expect("message")
        };
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut laid = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for msg in [
                message(url, None),
                message(&format!("schau {url}"), None),
                message(url, Some("2026-11-05T16:25:00Z")),
            ] {
                let cx = RowCx {
                    msg: &msg,
                    continued: false,
                    mine: true,
                    mentioned: false,
                    reply_folded: false,
                    send: None,
                    can_send: true,
                    can_edit: true,
                    can_react: true,
                    can_delete: true,
                    poll: None,
                    can_end_poll: false,
                    me,
                    names: &names,
                    roles: crate::screens::chat::content::no_roles(),
                    channels: crate::screens::chat::content::no_channels(),
                    own: crate::screens::chat::own_emoji::tests::none(),
                    now: chrono::Utc::now(),
                    revealed: &revealed,
                    spoilers_shown: false,
                    copied: None,
                    images: &images,
                    call: super::super::player::tests::no_call(),
                    reactions: Vec::new(),
                    edit: None,
                    edit_files: None,
                    edit_error: None,
                    edit_suggestions: &suggest::NONE,
                    quick: &[],
                    shift: false,
                    narrow: false,
                    pad_x: PAD_X,
                    display: MessageDisplay::Cozy,
                    text_scale: 1.0,
                    invites: Vec::new(),
                    highlight: 0.0,
                    gif_url: None,
                    star: None,
                    uploads: None,
                    actions: true,
                    author_style: None,
                    author_frame: None,
                    saved: false,
                    files_above: false,
                    origin_hidden: false,
                    author: None,
                    reply_author: None,
                };
                let row = layout(ui, &cx, 600.0);
                laid.push(row.content.map(|(_, text)| text.height));
            }
        });
        output.textures_delta.clear();
        let (alone, with_text, edited) = (laid[0], laid[1], laid[2]);
        assert_eq!(alone, None, "the picture stands for the address");
        let with_text = with_text.expect("text beside the link stays");
        // The edited mark alone takes one line, as the text beside a link does.
        assert_eq!(edited, Some(with_text));
    }

    #[test]
    fn a_refused_gif_says_why() {
        let mut p =
            gelabber_client::PendingMessage::new(Uuid::nil(), String::new(), chrono::Utc::now());
        p.gif = Some(super::super::gif::tests::picked());
        p.status = failed(gelabber_client::ApiError::Api {
            status: 422,
            code: "validation_failed".into(),
            message: String::new(),
            fields: serde_json::json!({"gif": "invalid"}),
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        });
        let failure = failure_line(&p);
        assert_eq!(failure.text, "Dieses GIF ist nicht mehr verfügbar.");
        assert!(!failure.retry, "the same GIF is refused again");
    }

    /// The upload limit's time counts from when the refusal came back, so
    /// the row says the same time on every frame (GEL-227).
    #[test]
    fn an_upload_limit_names_the_time_from_the_refusal() {
        use gelabber_client::store::SendStage;
        let mut p =
            gelabber_client::PendingMessage::new(Uuid::nil(), String::new(), chrono::Utc::now());
        p.stage = SendStage::Presign;
        p.status = gelabber_client::SendStatus::Failed(gelabber_client::SendError::Request {
            error: gelabber_client::ApiError::Api {
                status: 429,
                code: "rate_limited".into(),
                message: String::new(),
                fields: serde_json::Value::Null,
                retry_after: Some(1800.0),
                request_id: None,
                scope: Some(gelabber_client::LimitScope::Uploads),
                limit: None,
                measure: None,
            },
            at: "2026-12-10T08:00:00Z".parse().unwrap(),
        });
        let failure = failure_line(&p);
        let time =
            crate::screens::chat::time::format_clock("2026-12-10T08:30:00Z".parse().unwrap());
        assert_eq!(
            failure.text,
            format!("Upload-Limit erreicht. Versuch es um {time} noch mal.")
        );
        assert!(failure.retry);
    }

    #[test]
    fn a_failed_send_names_what_failed() {
        use gelabber_client::store::SendStage;
        let mut p =
            gelabber_client::PendingMessage::new(Uuid::nil(), "Hallo".into(), chrono::Utc::now());
        // A refused upload names the file.
        p.stage = SendStage::Bind;
        p.files = vec![gelabber_client::OutgoingFile {
            filename: "liste.txt".into(),
            content_type: "text/plain".into(),
            data: Default::default(),
            description: None,
            voice: None,
            spoiler: false,
        }];
        p.status = failed(gelabber_client::ApiError::Api {
            status: 422,
            code: "validation_failed".into(),
            message: String::new(),
            fields: serde_json::json!({"attachment_ids.0": "mismatch"}),
            retry_after: None,
            request_id: None,
            scope: None,
            limit: None,
            measure: None,
        });
        let failure = failure_line(&p);
        assert_eq!(
            failure.text,
            "Nachricht speichern fehlgeschlagen. liste.txt: Der Inhalt der Datei passt nicht zu ihrem Typ."
        );
        assert!(!failure.retry, "the same file is refused again");
        p.stage = SendStage::Upload;
        p.status = failed(gelabber_client::ApiError::network(
            gelabber_client::NetworkFault::Interrupted,
            "timeout",
        ));
        let failure = failure_line(&p);
        assert_eq!(failure.text, "Dateiübertragung fehlgeschlagen.");
        assert!(failure.retry);
        // Files a restart lost are named; sending without them cannot help.
        p.status =
            gelabber_client::SendStatus::Failed(gelabber_client::SendError::FilesLost(vec![
                "liste.txt".into(),
                "foto.png".into(),
            ]));
        let failure = failure_line(&p);
        assert_eq!(
            failure.text,
            "Anhänge verloren: liste.txt, foto.png. Hänge sie neu an."
        );
        assert!(!failure.retry);
        // GEL-307: stopped, and the composer had no room for it.
        p.status = gelabber_client::SendStatus::Failed(gelabber_client::SendError::Stopped);
        let failure = failure_line(&p);
        assert_eq!(failure.text, "Der Upload wurde abgebrochen.");
        assert!(failure.retry);
    }

    fn failed(error: gelabber_client::ApiError) -> gelabber_client::SendStatus {
        gelabber_client::SendStatus::Failed(gelabber_client::SendError::Request {
            error,
            at: chrono::Utc::now(),
        })
    }

    /// A failed row offers "Erneut senden" only where sending the same
    /// again can help; "Bearbeiten" and "Verwerfen" stay (GEL-216).
    #[test]
    fn a_failed_row_offers_a_retry_only_where_it_helps() {
        use egui_kittest::kittest::Queryable as _;
        let me = Uuid::from_u128(1);
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::nil(),
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let quick = quick_reactions(Vec::new());
        for retry in [true, false] {
            let send = SendState::Failed {
                error: "Du darfst hier keine Nachrichten senden.".into(),
                retry,
            };
            let mut harness = drawn(&msg, me, send, &names, &revealed, &images, &quick);
            harness.run_steps(2);
            assert_eq!(
                harness.query_all_by_label("Erneut senden").count(),
                usize::from(retry),
                "retry {retry}"
            );
            assert_eq!(harness.query_all_by_label("Bearbeiten").count(), 1);
            assert_eq!(harness.query_all_by_label("Verwerfen").count(), 1);
        }
    }

    /// GEL-307: "Abbrechen" while files go up, and only then.
    #[test]
    fn a_row_offers_cancel_while_it_uploads() {
        use egui_kittest::kittest::Queryable as _;
        let me = Uuid::from_u128(1);
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::nil(),
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let quick = quick_reactions(Vec::new());
        for uploading in [true, false] {
            let send = SendState::Sending {
                visible: true,
                uploading,
            };
            let mut harness = drawn(&msg, me, send, &names, &revealed, &images, &quick);
            harness.run_steps(2);
            assert_eq!(harness.query_by_label("Abbrechen").is_some(), uploading);
            if uploading {
                harness.get_by_label("Abbrechen").click();
                harness.run_steps(2);
                assert!(
                    matches!(harness.state().as_slice(), [RowAction::Cancel(id)] if *id == msg.id)
                );
            }
        }
    }

    /// GEL-252: a message on its way turns a ring; under reduced motion a
    /// clock stands there, and nothing asks for the next frame.
    #[test]
    fn a_sending_row_stands_still_under_reduced_motion() {
        use crate::screens::settings::prefs::{self, Motion};
        let _config = crate::platform::paths::testing::TempConfig::new("sending-still");
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let pass = |motion, time| {
            prefs::update(&ctx, |p| p.motion = motion);
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                paint_spinner(ui, pos2(10.0, 10.0), Color32::WHITE);
            });
            out.textures_delta.clear();
            let repaint = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let drawn: Vec<_> = out.shapes.into_iter().map(|s| s.shape).collect();
            (drawn, repaint.is_zero())
        };
        // The changed setting itself asks for a pass or two.
        for time in [0.0, 0.1, 0.2] {
            pass(Motion::Reduce, time);
        }
        let (first, repaints) = pass(Motion::Reduce, 1.0);
        assert!(!first.is_empty() && !repaints);
        assert_eq!(pass(Motion::Reduce, 1.3), (first, false));
        let (turned, repaints) = pass(Motion::Full, 1.6);
        assert!(repaints);
        assert_ne!(pass(Motion::Full, 1.9).0, turned);
    }

    /// GEL-306: a send that waits for the connection says so and offers
    /// "Abbrechen" alone, which takes it back.
    #[test]
    fn a_queued_row_says_it_waits_and_offers_only_cancel() {
        use egui_kittest::kittest::Queryable as _;
        let me = Uuid::from_u128(1);
        let msg: Message = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(2),
            "channel_id": Uuid::nil(),
            "author": {"id": me, "name": "Lena", "avatar_url": null},
            "content": "Hallo",
            "created_at": "2026-11-05T16:21:00Z",
            "edited_at": null,
            "revision": 0,
            "created_order": 1,
        }))
        .expect("message");
        let names = HashMap::new();
        let revealed = HashSet::new();
        let images =
            Images::new(gelabber_client::Client::new("http://127.0.0.1:9").expect("client"));
        let quick = quick_reactions(Vec::new());
        let mut harness = drawn(
            &msg,
            me,
            SendState::Queued,
            &names,
            &revealed,
            &images,
            &quick,
        );
        harness.run_steps(2);
        assert_eq!(
            SendState::Queued.status(),
            "Wird gesendet, sobald du online bist"
        );
        assert_eq!(SendState::Queued.failure(), None);
        for gone in ["Erneut senden", "Bearbeiten", "Verwerfen"] {
            assert_eq!(harness.query_all_by_label(gone).count(), 0, "{gone}");
        }
        harness.get_by_label("Abbrechen").click();
        harness.run_steps(2);
        assert!(
            matches!(harness.state().as_slice(), [RowAction::Cancel(id)] if *id == msg.id),
            "the click asks to take it back"
        );
    }

    /// My row `msg` in the send state `send`, drawn by itself; the harness
    /// keeps the actions of its last pass.
    fn drawn<'a>(
        msg: &'a Message,
        me: Uuid,
        send: SendState,
        names: &'a HashMap<String, String>,
        revealed: &'a HashSet<usize>,
        images: &'a Images,
        quick: &'a [String],
    ) -> egui_kittest::Harness<'a, Vec<RowAction>> {
        egui_kittest::Harness::builder()
            .with_size(vec2(700.0, 300.0))
            .build_ui_state(
                move |ui, actions: &mut Vec<RowAction>| {
                    crate::fonts::install(ui.ctx());
                    let cx = RowCx {
                        msg,
                        continued: false,
                        mine: true,
                        mentioned: false,
                        reply_folded: false,
                        send: Some(send.clone()),
                        can_send: true,
                        can_edit: true,
                        can_react: true,
                        can_delete: true,
                        poll: None,
                        can_end_poll: false,
                        me,
                        names,
                        roles: crate::screens::chat::content::no_roles(),
                        channels: crate::screens::chat::content::no_channels(),
                        own: crate::screens::chat::own_emoji::tests::none(),
                        now: chrono::Utc::now(),
                        revealed,
                        spoilers_shown: false,
                        copied: None,
                        images,
                        call: super::super::player::tests::no_call(),
                        reactions: Vec::new(),
                        edit: None,
                        edit_files: None,
                        edit_error: None,
                        edit_suggestions: &suggest::NONE,
                        highlight: 0.0,
                        gif_url: None,
                        star: None,
                        uploads: None,
                        actions: true,
                        quick,
                        shift: false,
                        narrow: false,
                        pad_x: PAD_X,
                        display: MessageDisplay::Cozy,
                        text_scale: 1.0,
                        invites: Vec::new(),
                        author_style: None,
                        author_frame: None,
                        saved: false,
                        files_above: false,
                        origin_hidden: false,
                        author: None,
                        reply_author: None,
                    };
                    let laid = layout(ui, &cx, 600.0);
                    let rect = Rect::from_min_size(ui.cursor().min, vec2(600.0, laid.height));
                    let look = Look {
                        hovered: false,
                        menu_open: false,
                    };
                    actions.extend(paint(ui, &cx, &laid, rect, look, None).actions);
                },
                Vec::new(),
            )
    }
}
