//! The history list (MessagePane.tsx `MessageList`, useMessageScroll.ts):
//! rows laid out on demand with their heights cached, pinned to the end
//! while the reader is there, the top row held in place when older pages
//! arrive; day and "Neu" dividers, the history start, the unread bar and
//! the jump pill.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use chrono::{DateTime, Utc};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_client::{ChannelMessages, FileEdit, Message, ReadState, SendStatus, State};
use gelabber_i18n::chat as texts;
use uuid::Uuid;

use super::attachments::{self, MediaAction};
use super::dm_note::{DmAction, DmNote};
use super::draft_look::Names;
use super::forum::chips;
use super::glide::{Glide, Laid};
use super::header;
use super::hold::{self, UnreadHold};
use super::list_keys::{self, Drawn, Keys, Scroll};
use super::mentions::{self, Channels, Member};
use super::own_emoji::OwnEmoji;
use super::place::Place;
use super::reactions;
use super::row::{self, RowAction, RowCx, SendState};
use super::start_note::{Audience, StartNote};
use super::suggest::{Source, Suggestions};
use super::time;
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::settings::prefs::{self, MessageDisplay};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, ButtonVariant, IconButton, motion, skeleton};

/// "At the end" within this distance (`useMessageScroll.ts`).
const LATEST_SLACK: f32 = 16.0;
/// Closer to an end of a context than this, the next page that way is read
/// (MessageContext.tsx `PAGE_AHEAD`).
pub(super) const PAGE_AHEAD: f32 = 400.0;
const LOADING_ROW: f32 = 32.0;
/// Under this width a row's bar has its three main buttons.
const NARROW: f32 = 560.0;
/// "Ältere Nachrichten nicht geladen." with its button:
/// 12 + a 19.5 line + 8 + the 31.5 button + 9.
const OLDER_FAILED: f32 = LOADING_ROW + 48.0;
const DAY_DIVIDER: f32 = 38.0;
const NEW_DIVIDER: f32 = 24.5;
/// `.lr-blocked-fold`: 4px padding and 2px margin around a 13px line.
pub const FOLD: f32 = 32.0;
/// The round buttons and the 10px under them: room under the last row while
/// they show, so they cover none of it (GEL-213).
pub const PILL_SPACE: f32 = 10.0 + PILL;

/// Where the conversation's history begins.
#[derive(Clone, Debug)]
pub enum Start {
    /// A server channel, or the chat of a voice channel (`voice`, GEL-211).
    Channel {
        name: String,
        voice: bool,
        /// The first line of its topic, as plain text.
        topic: Option<String>,
        note: StartNote,
    },
    /// A DM, with how the user stands to the other person (GEL-289).
    Dm {
        id: Uuid,
        name: String,
        avatar: Option<String>,
        note: DmNote,
    },
    /// A group of friends (GEL-311), by what it is called.
    Group { name: String },
    /// A post (GEL-272), with its tags as their chips say them.
    Post { title: String, tags: Vec<String> },
}

/// A post's title over its first message, with room for the arrow behind it.
fn post_title(ui: &Ui, title: &str, width: f32) -> Block {
    let c = Theme::of(ui.ctx()).c;
    Block::wrapped(ui, title, text::PAGE, c.text, width - header::CHEVRON)
}

/// The large title of the post `channel`.
pub fn post_title_id(channel: Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-post-title", channel))
}

/// A line under the start's first one, as "Nur für …"
/// (GEL-103), wrapped to `width`.
fn note_block(ui: &Ui, line: &str, width: f32) -> Block {
    let c = Theme::of(ui.ctx()).c;
    Block::wrapped(ui, line, text::UI.weight(400.0), c.muted, width)
}

/// Above the start, and the lines of its name.
const START_TOP: f32 = 24.0;
const START_NAME: f32 = 28.0;
/// A DM's picture with the room under it.
const START_AVATAR: f32 = 64.0 + 12.0;
/// Above the start's buttons: the column's gap and their row's margin.
const START_ACTIONS_GAP: f32 = 4.0 + 8.0;
/// Between rows of the start's buttons.
const START_ROW_GAP: f32 = 8.0;

/// The start's buttons, by their labels, in a row `width` wide, from its
/// top left: 8 apart, on more rows where they do not fit beside each other
/// (`flex-wrap`; a narrow window at a large text size, GEL-259).
fn action_spots(ui: &Ui, labels: &[&str], width: f32) -> Vec<Rect> {
    let mut at = Vec2::ZERO;
    labels
        .iter()
        .map(|label| {
            let size = vec2(
                Button::new(label).small().natural_width(ui),
                crate::theme::control::SM,
            );
            if at.x > 0.0 && at.x + size.x > width {
                at = vec2(0.0, at.y + size.y + START_ROW_GAP);
            }
            let spot = Rect::from_min_size(at.to_pos2(), size);
            at.x += size.x + 8.0;
            spot
        })
        .collect()
}

/// What a start shows under its first line: lines, then a row of buttons,
/// then a DM's "👋 Winken" on a row of its own. Each button with whether
/// its request is on its way, which locks it.
struct Below {
    lines: Vec<String>,
    actions: Vec<(Pressed, bool)>,
    greet: Option<bool>,
}

/// A button of the start.
#[derive(Clone, Copy)]
enum Pressed {
    Invite,
    Dm(DmAction),
}

impl Pressed {
    fn label(self) -> &'static str {
        match self {
            Self::Invite => texts::list_start_invite(),
            Self::Dm(action) => action.label(),
        }
    }

    fn list_action(self) -> ListAction {
        match self {
            Self::Invite => ListAction::Invite,
            Self::Dm(action) => ListAction::Dm(action),
        }
    }
}

impl Below {
    fn labels(&self) -> Vec<&'static str> {
        self.actions.iter().map(|(a, _)| a.label()).collect()
    }

    /// Its height under the first line, `width` wide.
    fn height(&self, ui: &Ui, width: f32) -> f32 {
        let lines: f32 = self
            .lines
            .iter()
            .map(|line| 4.0 + note_block(ui, line, width).height())
            .sum();
        let spots = action_spots(ui, &self.labels(), width);
        let actions = spots
            .last()
            .map_or(0.0, |last| START_ACTIONS_GAP + last.bottom());
        let greet = if self.greet.is_none() {
            0.0
        } else if spots.is_empty() {
            START_ACTIONS_GAP + crate::theme::control::SM
        } else {
            START_ROW_GAP + crate::theme::control::SM
        };
        lines + actions + greet
    }
}

impl Start {
    /// The start of a channel about `topic`.
    pub fn about(mut self, about: Option<String>) -> Self {
        if let Start::Channel { topic, .. } = &mut self {
            *topic = about;
        }
        self
    }

    fn below(&self) -> Below {
        match self {
            Start::Channel {
                voice, topic, note, ..
            } => Below {
                lines: voice
                    .then(|| texts::list_start_of_voice_chat().to_owned())
                    .into_iter()
                    .chain(topic.clone())
                    .chain(note.audience.as_ref().map(Audience::line))
                    .collect(),
                actions: note
                    .invite
                    .then_some((Pressed::Invite, false))
                    .into_iter()
                    .collect(),
                greet: None,
            },
            Start::Dm { name, note, .. } => Below {
                lines: note.lines(name),
                actions: note
                    .actions()
                    .into_iter()
                    .map(|a| (Pressed::Dm(a), note.busy(a)))
                    .collect(),
                greet: note.greet.then(|| note.busy(DmAction::Wave)),
            },
            Start::Group { .. } | Start::Post { .. } => Below {
                lines: Vec::new(),
                actions: Vec::new(),
                greet: None,
            },
        }
    }

    /// Its height in a list whose rows are `width` wide inside their
    /// padding.
    fn height(&self, ui: &Ui, width: f32) -> f32 {
        let head = match self {
            Start::Channel { .. } | Start::Group { .. } => START_NAME,
            Start::Post { title, tags } => {
                let tags = if tags.is_empty() {
                    0.0
                } else {
                    4.0 + chips::HEIGHT
                };
                post_title(ui, title, width).height() + tags
            }
            Start::Dm { .. } => START_AVATAR + START_NAME,
        };
        START_TOP + head + self.below().height(ui, width) + 8.0
    }
}

/// The read position when the conversation opened (the web's `ReadMark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReadMark {
    /// The last message read, and its server order.
    Read { id: Uuid, order: Option<i64> },
    /// No read position since the user joined: everything from then on is
    /// unread, as the server counts it.
    Since(DateTime<Utc>),
}

impl ReadMark {
    /// The web's `readMarkOf`: where "Neu" goes, `None` when nothing is
    /// unread. A read position from before joining (again) does not count.
    pub fn of(row: &ReadState) -> Option<ReadMark> {
        if row.unread_count <= 0 {
            return None;
        }
        Some(match row.last_read() {
            Some(id) => ReadMark::Read {
                id,
                order: row.read_order,
            },
            None => ReadMark::Since(row.membership_at),
        })
    }
}

#[derive(Default)]
pub struct PaneState {
    /// Scroll position from the top of the scroll content.
    offset: f32,
    stick: bool,
    /// How much of the placeholders showed when the rows came.
    waited: f32,
    /// How the drawing lags behind that position.
    glide: Glide,
    /// Where the list's top was on the screen.
    page_top: Option<f32>,
    /// A text file was collapsed in the last frame: a list that is at its end
    /// now follows it again.
    collapsed: bool,
    initialised: bool,
    /// The first row in view, its distance below the viewport top and its
    /// height.
    anchor: Option<(Uuid, f32, f32)>,
    /// When the row on top was written.
    top_written: Option<gelabber_client::Timestamp>,
    heights: HashMap<Uuid, (u64, f32)>,
    /// `undefined` (None) until the read state is known.
    pub new_after: Option<Option<ReadMark>>,
    pub unread_count: Option<i64>,
    pub opened_at_unread: bool,
    opened: bool,
    /// Older pages the opening may still ask for.
    seek_left: u8,
    /// The newest message (its `created_order`) when the reader left the end.
    away_from: Option<i64>,
    pub highlight: Option<(Uuid, f64)>,
    pub editing: Option<(Uuid, String)>,
    pub edit_ui: row::EditUi,
    /// Why the edit cannot be saved as it is (`validateContent`).
    pub edit_error: Option<String>,
    pub saving: Option<Saving>,
    pub menu: Option<(Uuid, Rect)>,
    /// The menu's group that is open beside it.
    pub menu_open: Option<super::message_menu::Open>,
    /// A reminder set from the menu, until the server has it.
    pub reminding: Option<(Uuid, gelabber_client::Timestamp)>,
    /// The card of a role whose chip was clicked (GEL-107), under the chip.
    pub role_card: Option<(Uuid, Rect)>,
    /// What the right click that opened the menu was on.
    pub menu_target: row::MenuTarget,
    /// What had the focus as a key opened the menu: the menu takes the
    /// focus then, and gives it back.
    pub menu_opener: Option<egui::Id>,
    /// The reaction picker, and for which message.
    pub picker: Option<(Uuid, super::emoji::PickerState)>,
    pub confirm_delete: Option<Uuid>,
    /// "Umfrage beenden?" is asked for this poll (GEL-90).
    pub confirm_end_poll: Option<Uuid>,
    pub poll_voters: Option<super::poll_dialogs::Voters>,
    /// The answer the pointer rests on, and who voted for it.
    pub poll_peek: Option<super::poll_dialogs::Peek>,
    /// "Reaktionen ansehen" (GEL-100): the message and the emoji whose
    /// people show.
    pub reactors: Option<(Uuid, String)>,
    pub revealed: HashMap<Uuid, HashSet<usize>>,
    pub copied: Option<(Uuid, usize, bool, f64)>,
    /// My optimistic reaction votes: (message, emoji) → (add, since).
    pub intents: HashMap<(Uuid, String), (bool, f64)>,
    /// The `react:<id>` failure count when a message's vote was cast.
    pub intent_failures: HashMap<Uuid, u64>,
    hover_bar: Option<(Uuid, Rect)>,
    pub last_marked: Option<Uuid>,
    /// The oldest row older history was last asked before.
    older_asked: Option<Uuid>,
    /// The end newer history was asked after, until the client loads it.
    newer_asked: Option<(DateTime<Utc>, Uuid)>,
    /// The messages around the first unread one were asked for.
    unread_asked: bool,
    /// The newest messages were asked for, to go to them.
    latest_asked: bool,
    /// A scroll to the end was asked for (sent, jump pill).
    pub to_latest: bool,
    /// A scroll to the first unread row was asked for ("Springen",
    /// Umschalt+Bild↑).
    pub to_unread: bool,
    /// The pills showed last frame: the list keeps room for them.
    pills_shown: bool,
    /// A loaded row to scroll to and highlight.
    pub focus: Option<Uuid>,
    /// The list glides to it from where it stands.
    pub focus_glides: bool,
    /// The row the look-up is on: tinted for as long as it is.
    pub lit: Option<Uuid>,
    /// Whether the history's start is in view; `None` before the first list.
    pub big_title: Option<bool>,
    /// A loaded row to put this far below the list's top (going back, a
    /// context the list takes over from).
    pub place_at: Option<(Uuid, f32)>,
    /// Where the reader was before each jump, the last on top (GEL-314).
    pub back: Vec<Place>,
    /// The row on top and how far below the list's top its message starts.
    top: Option<(Uuid, f32)>,
    /// When a key was last pressed.
    key_at: Option<f64>,
    /// When the reader last scrolled (wheel or keys); none yet on opening.
    scrolled_at: Option<f64>,
    pub at_latest: bool,
    /// The editor takes the keyboard on its next frame.
    pub edit_autofocus: bool,
    /// Pictures shown large.
    pub lightbox: Option<super::attachments::Lightbox>,
    /// A text file opened large (GEL-128).
    pub text_view: Option<super::text_file::TextView>,
    /// The alt text of one of my sent pictures being written (#575).
    pub alt: Option<super::alt_text::AltDialog>,
    /// Runs of blocked messages opened with "Anzeigen", by their first
    /// message (#565).
    unfolded: HashSet<Uuid>,
    /// Reply quotes of blocked people opened with "Anzeigen", by the
    /// message that replies (GEL-316).
    pub quotes_shown: HashSet<Uuid>,
    /// The list's one Tab stop and its arrow keys (GEL-491).
    pub keys: Keys,
    /// The bar's quick reactions, taken once when the conversation opens
    /// (a new `PaneState`): a click raises its own count, and a bar that
    /// reordered under the pointer would send the next click elsewhere.
    pub quick: Option<Vec<String>>,
    /// "Als ungelesen markieren" keeps the list from marking the
    /// conversation read (GEL-225).
    pub hold: Option<UnreadHold>,
    /// "👋 Winken" was pressed and its message is not in the history yet
    /// (GEL-289): the button takes no second click.
    pub waving: bool,
}

/// An edit on its way to the server.
pub struct Saving {
    pub id: Uuid,
    /// What was typed, who was picked for its names and what becomes of the
    /// files: the editor opens again with them if it is turned down.
    pub draft: String,
    pub picked: HashMap<String, Uuid>,
    pub files: FileEdit,
    /// The text as it was sent.
    pub wire: String,
    /// The `edit:<id>` failure count when it was sent.
    pub failures: u64,
}

impl PaneState {
    /// Opens the editor on the message `id` with its `content`.
    pub fn edit_message(&mut self, id: Uuid, content: &str, members: &[Member]) {
        self.start_edit(id, mentions::from_wire(content, members));
        self.edit_ui.picked = mentions::names_in(content, members);
    }

    pub fn start_edit(&mut self, id: Uuid, draft: String) {
        self.editing = Some((id, draft));
        self.edit_ui = row::EditUi::default();
        self.edit_autofocus = true;
        // From the menu or the composer: back to the message afterwards.
        self.keys.forget_edit_opener();
        self.menu = None;
    }

    /// Where the reader is in the list, for the way back.
    pub fn place(&self) -> Place {
        match self.top {
            Some((id, offset)) if !self.at_latest => Place::List { id, offset },
            _ => Place::Latest,
        }
    }

    /// To the end, with no way back: "Zu den neuesten Nachrichten", a sent
    /// message.
    pub fn go_latest(&mut self) {
        self.to_latest = true;
        self.back.clear();
    }
}

pub struct ListInput<'a> {
    pub channel: Uuid,
    pub state: &'a State,
    pub me: Uuid,
    pub names: &'a HashMap<String, String>,
    /// The server's roles, for their mentions (GEL-107); none in a DM.
    pub roles: &'a HashMap<Uuid, super::content::RoleTag>,
    /// The channels the reader knows (GEL-338).
    pub channels: &'a Channels,
    /// The server's own emoji (GEL-349); none in a DM.
    pub own: OwnEmoji<'a>,
    pub can_send: bool,
    pub can_edit: bool,
    pub can_react: bool,
    pub can_moderate: bool,
    /// The rows' bars, menus and reactions; off during a preview of the
    /// server as a role (GEL-110), which changes nothing.
    pub actions: bool,
    pub start: Start,
    pub now: DateTime<Utc>,
    pub images: &'a Images,
    pub call: &'a gelabber_call::Call,
    pub http: &'a gelabber_client::Http,
    /// For the invite cards' requests.
    pub client: &'a gelabber_client::Client,
    pub invites: &'a super::invite_card::Invites,
    /// Fold runs of messages by people the user blocks (server channels,
    /// #565, and groups, GEL-311).
    pub fold: bool,
    /// The bar's quick reactions (GEL-177).
    pub quick: &'a [String],
    /// Shift is held and no message menu is open: my own messages' bars
    /// offer "Löschen".
    pub shift: bool,
    /// Who the names of an edited message may stand for.
    pub members: &'a [Member],
    /// Who the editor's `@…` suggestions offer, as the composer's.
    pub mentionable: &'a [Member],
    /// How each author's name is drawn, by user id (GEL-82).
    pub author_styles: &'a HashMap<Uuid, gelabber_client::NameStyle>,
    /// The frame around each author's avatar, by user id (GEL-335).
    pub author_frames: &'a HashMap<Uuid, crate::widgets::AvatarFrame>,
    pub keywords: bool,
    /// The rows' and the history start's inline padding (`row::PAD_X`, or
    /// `row::PAD_X_COLUMN` in a voice chat beside the stage).
    pub pad_x: f32,
    /// The message whose files stand above the list (GEL-276).
    pub files_above: Option<Uuid>,
}

/// What the list asks for once the state lock is released.
pub enum ListAction {
    Row(RowAction),
    LoadOlder,
    /// The next page of rows apart from the newest.
    LoadNewer,
    /// The messages around the first unread one.
    LoadUnread,
    /// The newest messages, from rows apart from them.
    LoadNewest,
    MarkRead,
    Reload,
    MarkReadNow,
    /// "Zurück zur vorherigen Stelle".
    Back,
    /// "Leute einladen" at the history start (GEL-103).
    Invite,
    /// A button of a DM's history start (GEL-289).
    Dm(DmAction),
    /// A post's large title was pressed, which opens the post's menu.
    Menu(Rect),
}

/// A row of the list: a loaded message or my own pending send.
struct Item<'a> {
    msg: std::borrow::Cow<'a, Message>,
    send: Option<SendState>,
    uploads: Option<Vec<gelabber_client::store::UploadState>>,
    day: Option<String>,
    new_divider: bool,
    start: bool,
    continued: bool,
    fold: Option<Fold>,
}

/// A row in a run of messages by someone the user blocks (#565).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// The run's first row: "Blockierte Nachricht(en)  Anzeigen" for all
    /// `n` of them.
    First(u64),
    Hidden,
}

/// `blockedRuns` (blocks/runs.ts): the folds of `rows`, each a message and
/// whether its author is blocked, except runs opened with "Anzeigen".
pub fn folds(
    rows: impl Iterator<Item = (Uuid, bool)>,
    unfolded: &HashSet<Uuid>,
) -> Vec<Option<Fold>> {
    let mut folds: Vec<Option<Fold>> = Vec::new();
    let mut run: Option<(usize, bool)> = None;
    for (i, (id, blocked)) in rows.enumerate() {
        if !blocked {
            run = None;
            folds.push(None);
            continue;
        }
        let first = run.is_none();
        let (start, open) = *run.get_or_insert_with(|| (i, unfolded.contains(&id)));
        folds.push(match (open, first) {
            (true, _) => None,
            (false, true) => Some(Fold::First(1)),
            (false, false) => Some(Fold::Hidden),
        });
        if !first && let Some(Fold::First(n)) = &mut folds[start] {
            *n += 1;
        }
    }
    folds
}

fn fold_runs(items: &mut [Item], state: &State, unfolded: &HashSet<Uuid>) {
    let blocked = |it: &Item| it.send.is_none() && state.blocks_user(it.msg.author.id);
    let folds = folds(items.iter().map(|it| (it.msg.id, blocked(it))), unfolded);
    for (item, fold) in items.iter_mut().zip(folds) {
        item.fold = fold;
    }
}

/// The fold line in place of a blocked run, with its "Anzeigen".
pub fn paint_fold(ui: &mut Ui, at: egui::Pos2, count: u64) -> egui::Response {
    let c = Theme::of(ui.ctx()).c;
    let style = text::UI.weight(400.0);
    let note = Block::single(
        ui,
        &format!("{}  ", gelabber_i18n::blocks::folded(count)),
        style,
        c.muted,
    );
    let y = at.y + 2.0 + 4.0;
    note.paint(ui.painter(), pos2(at.x, y));
    let label = gelabber_i18n::blocks::folded_show();
    let link = Block::single(ui, label, style, c.text);
    let rect = Rect::from_min_size(
        pos2(at.x + note.width(), y),
        vec2(link.width(), link.height()),
    );
    ui.put(
        rect,
        crate::widgets::Link::new(label).style(style).color(c.text),
    )
}

/// `isContinued`: same author within 5 minutes, no reply or forwarded
/// message, and no line of the server's on either side.
pub fn is_continued(previous: Option<&Message>, message: &Message) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if message.reply.is_some()
        || message.forward.is_some()
        || message.system.is_some()
        || previous.system.is_some()
    {
        return false;
    }
    if previous.author.id != message.author.id {
        return false;
    }
    // A webhook's message can go by a name of its own (GEL-337).
    if message.author.webhook && previous.author.name != message.author.name {
        return false;
    }
    let delta = message.created_at - previous.created_at;
    delta >= chrono::Duration::zero() && delta < chrono::Duration::minutes(5)
}

/// Older pages a conversation fetches to open at its first unread row
/// (`UNREAD_SEEK_PAGES`, web/src/messages/pages.ts).
pub const UNREAD_SEEK_PAGES: u8 = 10;

/// `UnreadAnchor`: where a conversation opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Nothing unread follows a loaded row.
    End,
    /// The first unread row.
    Row(usize),
    /// The read position is not loaded yet, and older history exists.
    Older,
}

/// `unreadAnchor`: where the conversation opens for this read mark.
pub fn unread_anchor(items: &[&Message], read: Option<ReadMark>, has_more: bool) -> Anchor {
    let index = match read {
        None => None,
        Some(ReadMark::Since(at)) => {
            // The oldest loaded row is already past joining: older ones may
            // be too.
            if has_more && items.first().is_none_or(|m| m.created_at >= at) {
                return Anchor::Older;
            }
            items.iter().position(|m| m.created_at >= at)
        }
        Some(ReadMark::Read { id, order }) => match items.iter().position(|m| m.id == id) {
            Some(i) => Some(i + 1),
            None => {
                let reached = order.is_some_and(|o| items.iter().any(|m| m.created_order <= o));
                if !reached && has_more {
                    return Anchor::Older;
                }
                order.and_then(|o| items.iter().position(|m| m.created_order > o))
            }
        },
    };
    match index {
        Some(i) if i < items.len() => Anchor::Row(i),
        _ => Anchor::End,
    }
}

/// What the opening does this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    /// Ask for an older page.
    Ask,
    /// One is on its way.
    Wait,
    /// Open now: at this row, or at the end.
    At(Option<usize>),
}

fn opening(anchor: Anchor, pages_left: u8, loading_older: bool, failed: bool) -> Opening {
    match anchor {
        Anchor::Row(index) => Opening::At(Some(index)),
        Anchor::End => Opening::At(None),
        Anchor::Older if failed => Opening::At(None),
        // Before the count: the last page counts once it is here.
        Anchor::Older if loading_older => Opening::Wait,
        Anchor::Older if pages_left == 0 => Opening::At(Some(0)),
        Anchor::Older => Opening::Ask,
    }
}

fn pending_message(p: &gelabber_client::PendingMessage, state: &State) -> Message {
    let me = state.me();
    Message {
        id: p.nonce,
        channel_id: p.channel_id,
        author: gelabber_client::Author {
            id: me.map(|u| u.id).unwrap_or_default(),
            name: me.map(|u| u.name.clone()).unwrap_or_default(),
            avatar_url: me.and_then(|u| u.avatar_url.clone()),
            deleted: false,
            bot: false,
            webhook: false,
        },
        content: p.content.clone(),
        created_at: p.created_at,
        edited_at: None,
        revision: 0,
        created_order: i64::MAX,
        attachments: p
            .files
            .iter()
            .map(|f| gelabber_client::Attachment {
                id: Uuid::nil(),
                filename: f.filename.clone(),
                content_type: f.content_type.clone(),
                size: f.data.len() as i64,
                description: f.description.clone(),
                voice: f.voice.clone(),
                spoiler: f.spoiler,
                ..Default::default()
            })
            .collect(),
        reactions: Vec::new(),
        gif: p.gif.as_ref().map(|g| g.gif.clone()),
        mentions: Vec::new(),
        mention_everyone: false,
        mention_roles: Vec::new(),
        reply: None,
        previews: Vec::new(),
        nonce: Some(p.nonce),
        poll: None,
        system: None,
        forward: None,
    }
}

/// The per-row UI state of one frame.
struct Snap {
    intents: HashMap<(Uuid, String), (bool, f64)>,
    revealed: HashMap<Uuid, HashSet<usize>>,
    /// [`RowCx::spoilers_shown`].
    spoilers_shown: bool,
    display: MessageDisplay,
    text_scale: f32,
    editing: Option<(Uuid, String)>,
    /// Who was picked for the names of the draft being edited.
    edit_picked: HashMap<String, Uuid>,
    /// [`row::EditUi::files`].
    edit_files: FileEdit,
    edit_error: Option<String>,
    edit_suggestions: Suggestions,
    copied: Option<(Uuid, usize, bool, f64)>,
    highlight: Option<(Uuid, f64)>,
    lit: Option<Uuid>,
    /// [`PaneState::quotes_shown`].
    quotes_shown: HashSet<Uuid>,
    empty: HashSet<usize>,
    now_t: f64,
    narrow: bool,
}

fn make_cx<'a>(item: &'a Item<'a>, input: &'a ListInput<'a>, snap: &'a Snap) -> RowCx<'a> {
    let m: &Message = &item.msg;
    let mine = m.author.id == input.me;
    let edited = snap.editing.as_ref().filter(|(id, _)| *id == m.id);
    let votes = reactions::votes(&snap.intents, m.id);
    let server = input.state.channel(input.channel).and_then(|c| c.server_id);
    RowCx {
        msg: m,
        continued: item.continued,
        mine,
        mentioned: !mine && (m.mention_everyone || m.mentions.contains(&input.me)),
        reply_folded: input.fold
            && !snap.quotes_shown.contains(&m.id)
            && m.reply
                .as_ref()
                .and_then(|r| r.author.as_ref())
                .is_some_and(|a| input.state.blocks_user(a.id)),
        send: item.send.clone(),
        can_send: input.can_send,
        can_edit: input.can_edit,
        can_react: input.can_react,
        can_delete: mine || input.can_moderate,
        can_end_poll: mine || input.can_moderate,
        me: input.me,
        names: input.names,
        channels: input.channels,
        own: input.own,
        roles: input.roles,
        now: input.now,
        revealed: snap.revealed.get(&m.id).unwrap_or(&snap.empty),
        spoilers_shown: snap.spoilers_shown,
        copied: snap
            .copied
            .filter(|(id, _, _, at)| *id == m.id && snap.now_t - at < 1.5)
            .map(|(_, i, ok, _)| (i, ok)),
        images: input.images,
        call: input.call,
        reactions: reactions::displayed(&m.reactions, input.me, &votes, input.own.list),
        poll: input.state.shown_poll(m),
        edit: edited.map(|(_, text)| {
            let names = Names {
                members: input.members,
                picked: &snap.edit_picked,
                keywords: input.keywords,
            };
            names.of(text)
        }),
        edit_files: edited.map(|_| &snap.edit_files),
        edit_error: snap.edit_error.as_deref().filter(|_| edited.is_some()),
        edit_suggestions: edited.map_or(&super::suggest::NONE, |_| &snap.edit_suggestions),
        highlight: snap
            .highlight
            .filter(|(id, _)| *id == m.id)
            .map(|(_, at)| {
                let age = (snap.now_t - at) as f32;
                if age < 2.0 {
                    1.0
                } else {
                    (1.0 - (age - 2.0) / 0.6).max(0.0)
                }
            })
            .unwrap_or(0.0)
            .max(f32::from(u8::from(snap.lit == Some(m.id)))),
        uploads: item.uploads.clone(),
        gif_url: m.gif.as_ref().map(|g| {
            input
                .http
                .gif_media_url(g.still.as_deref().unwrap_or(&g.url))
        }),
        // Not for a GIF still on its way.
        star: m
            .gif
            .as_ref()
            .filter(|_| input.actions && item.send.is_none())
            .and_then(|g| super::gif::Star::of(input.state.gif_favourites.as_ref(), g)),
        actions: input.actions,
        quick: input.quick,
        shift: input.shift,
        narrow: snap.narrow,
        display: snap.display,
        text_scale: snap.text_scale,
        pad_x: input.pad_x,
        // Not for a message still on its way, nor for plain text.
        invites: if item.send.is_none() && !m.is_plain() {
            input.invites.cards(input.client, &m.content)
        } else {
            Vec::new()
        },
        author_style: input.author_styles.get(&m.author.id),
        author_frame: input.author_frames.get(&m.author.id).copied(),
        saved: input.state.bookmark(m.id).is_some(),
        files_above: input.files_above == Some(m.id) && !m.attachments.is_empty(),
        origin_hidden: m
            .forward
            .as_ref()
            .and_then(|forward| forward.origin.as_ref())
            .and_then(|origin| origin.server_id.zip(origin.forum_id))
            .is_some_and(|(server, forum)| input.state.content_hidden(server, forum)),
        author: Some(input.state.shown(
            server,
            m.author.id,
            m.author.shown_name(),
            m.author.avatar_url.as_deref(),
        )),
        reply_author: m
            .reply
            .as_ref()
            .and_then(|r| r.author.as_ref())
            .filter(|a| !a.deleted)
            .map(|a| input.state.shown(server, a.id, &a.name, None).name),
    }
}

fn row_key(ctx: &egui::Context, cx: &RowCx, item: &Item, width: f32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    width.to_bits().hash(&mut h);
    cx.pad_x.to_bits().hash(&mut h);
    cx.display.hash(&mut h);
    crate::screens::settings::messages::shown(ctx).hash(&mut h);
    cx.text_scale.to_bits().hash(&mut h);
    item.continued.hash(&mut h);
    item.day.hash(&mut h);
    item.new_divider.hash(&mut h);
    item.start.hash(&mut h);
    cx.msg.revision.hash(&mut h);
    cx.msg.edited_at.hash(&mut h);
    cx.msg.content.hash(&mut h);
    cx.msg.forward.hash(&mut h);
    cx.own.widths(ctx, &cx.msg.content).hash(&mut h);
    if let Some(poll) = &cx.poll {
        poll.hash(&mut h);
        super::poll::foot(poll, cx.now).hash(&mut h);
    }
    cx.can_end_poll.hash(&mut h);
    for r in &cx.reactions {
        r.emoji.hash(&mut h);
        r.users.len().hash(&mut h);
        cx.own.widths(ctx, &r.emoji).hash(&mut h);
    }
    cx.msg.attachments.len().hash(&mut h);
    cx.files_above.hash(&mut h);
    for att in &cx.msg.attachments {
        // A file that plays is taller, and one that failed to play lower.
        (
            super::player::plays(cx.call, att),
            cx.call.playback(att.id).is_some(),
            super::video_player::plays(ctx, cx.call, att),
        )
            .hash(&mut h);
        super::text_file::look(ctx, cx.images, att).hash(&mut h);
        attachments::covered(ctx, att, cx.spoilers_shown).hash(&mut h);
    }
    for preview in &cx.msg.previews {
        attachments::preview_covered(ctx, cx.msg.id, preview, cx.spoilers_shown).hash(&mut h);
    }
    for upload in cx.uploads.iter().flatten() {
        std::mem::discriminant(upload).hash(&mut h);
    }
    cx.msg.previews.len().hash(&mut h);
    cx.invites.len().hash(&mut h);
    format!("{:?}", cx.send).hash(&mut h);
    // The editor wraps: its height follows the whole draft.
    cx.edit.hash(&mut h);
    cx.edit_files.hash(&mut h);
    cx.edit_error.is_some().hash(&mut h);
    cx.edit_suggestions.len().hash(&mut h);
    cx.revealed.len().hash(&mut h);
    // A linked channel may get another name, and a relative time another
    // text, while the row stays the same.
    if cx.msg.content.contains("<#") {
        cx.channels.len().hash(&mut h);
    }
    if cx.msg.content.contains("<t:") {
        (cx.now.timestamp() / 60).hash(&mut h);
    }
    h.finish()
}

/// What goes above the row: the history start (`start_h` tall), the day
/// and "Neu" dividers.
fn pre_height(item: &Item, start_h: f32) -> f32 {
    let mut h = 0.0;
    if item.start {
        h += start_h;
    }
    if item.day.is_some() {
        h += DAY_DIVIDER;
    }
    if item.new_divider {
        h += NEW_DIVIDER;
    }
    h
}

/// Draws the list into `rect`; `overlay` hides it (search shown).
pub fn show(ui: &mut Ui, rect: Rect, input: &ListInput, pane: &mut PaneState) -> Vec<ListAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let now_t = ui.input(|i| i.time);
    let mut actions = Vec::new();
    let history: Option<&ChannelMessages> = input.state.messages(input.channel);
    let loaded = history.is_some_and(|h| h.loaded);
    let has_more = history.is_some_and(|h| h.has_more);
    let loading_older = history.is_some_and(|h| h.loading_older);
    let error = history.and_then(|h| h.error.as_ref());
    let apart = history.and_then(|h| h.apart.as_ref());
    if apart.is_none_or(|apart| apart.loading || apart.failed) {
        pane.newer_asked = None;
    }
    let painter = ui.painter_at(rect);
    crate::gradient::paint_page(&painter, rect);

    // The read mark the conversation opened with (`newAfter`).
    let read: Option<&ReadState> = input.state.read.get(&input.channel);
    if pane.new_after.is_none() && (input.state.bootstrapped || read.is_some()) {
        let mark = read.and_then(ReadMark::of);
        pane.new_after = Some(mark);
        pane.seek_left = UNREAD_SEEK_PAGES;
        pane.unread_count = mark.and(read.map(|r| r.unread_count));
    }
    if pane.unread_count.is_some() && read.is_some_and(|r| r.unread_count == 0) {
        pane.unread_count = None;
    }

    if error.is_some() && !loaded {
        paint_state(ui, rect, texts::list_failed(), &mut actions);
        return actions;
    }
    let waits = egui::Id::unique(("gelabber-chat-waits", input.channel));
    if !loaded {
        let share = skeleton::appear(ui, rect, waits);
        paint_skeleton(ui, rect, input.pad_x, share);
        pane.waited = share;
        return actions;
    }
    // The rows take the place of the placeholders.
    let came = motion::presence_in(
        ui.ctx(),
        waits.with("rows"),
        true,
        crate::theme::motion::FEEDBACK,
        0.0,
    );
    let came = if pane.waited > 0.0 { came } else { 1.0 };
    if came < 1.0 {
        paint_skeleton(ui, rect, input.pad_x, pane.waited * (1.0 - came));
    } else {
        pane.waited = 0.0;
    }

    // Items: loaded rows, then my pending sends.
    let history = history.expect("loaded");
    let pending: Vec<Message> = history
        .pending
        .iter()
        .map(|p| pending_message(p, input.state))
        .collect();
    type Uploads = Option<Vec<gelabber_client::store::UploadState>>;
    let mut all: Vec<(&Message, Option<SendState>, Uploads)> =
        history.messages.iter().map(|m| (m, None, None)).collect();
    // My sends follow the newest message.
    let unsent = history.pending.iter().zip(pending.iter());
    for (p, m) in unsent.filter(|_| apart.is_none()) {
        let sending = p.status == SendStatus::Sending;
        let state = match &p.status {
            SendStatus::Sending => SendState::Sending {
                visible: (input.now - p.created_at).num_milliseconds() >= 400,
                uploading: p.uploading(),
            },
            SendStatus::Queued => SendState::Queued,
            SendStatus::Failed(_) => {
                let failure = row::failure_line(p);
                SendState::Failed {
                    error: failure.text,
                    retry: failure.retry,
                }
            }
        };
        if sending && (input.now - p.created_at).num_milliseconds() < 400 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        // Only a send that goes by itself shows its files' upload states; a
        // failed row hides them (`.is-failed`).
        let uploads =
            (!p.stopped()).then(|| (0..p.files.len()).map(|i| p.upload_state(i)).collect());
        all.push((m, Some(state), uploads));
    }
    let refs: Vec<&Message> = all.iter().map(|(m, _, _)| *m).collect();
    let opens_at = match unread_anchor(&refs, pane.new_after.flatten(), has_more) {
        // All of them are read, but they are not the newest.
        Anchor::End if apart.is_some() && pane.new_after.flatten().is_some() => Anchor::Older,
        anchor => anchor,
    };
    let new_index = match opens_at {
        Anchor::Row(index) => Some(index),
        Anchor::End | Anchor::Older => None,
    };
    let mut items: Vec<Item> = Vec::with_capacity(all.len());
    for (i, (m, send, uploads)) in all.iter().enumerate() {
        let previous = i.checked_sub(1).map(|p| refs[p]);
        let new_day = time::day_break(previous.map(|p| p.created_at), m.created_at);
        let first_new = new_index == Some(i);
        items.push(Item {
            msg: std::borrow::Cow::Borrowed(*m),
            send: send.clone(),
            uploads: uploads.clone(),
            day: new_day.then(|| time::day_label(m.created_at, input.now)),
            new_divider: first_new,
            start: i == 0 && !has_more,
            continued: !new_day && !first_new && is_continued(previous, m),
            fold: None,
        });
    }
    if input.fold {
        fold_runs(&mut items, input.state, &pane.unfolded);
    }

    // Clear of a floating Live over the list's right side.
    let width = rect.width() - crate::screens::voice::floating::covers_right(ui.ctx(), rect);
    let start_h = input.start.height(ui, width - 2.0 * input.pad_x);
    // Heights: cached per row, recomputed when the row changed.
    let mut heights = Vec::with_capacity(items.len());
    let mut raw = Vec::with_capacity(items.len());
    let mut layouts: HashMap<usize, row::RowLayout> = HashMap::new();
    // A snapshot of the per-row UI state, so the rows borrow it, not `pane`.
    let snap = Snap {
        intents: pane.intents.clone(),
        revealed: pane.revealed.clone(),
        spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(input.can_moderate),
        display: prefs::get(ui.ctx()).message_display,
        text_scale: prefs::get(ui.ctx()).message_scale.factor(),
        editing: pane.editing.clone(),
        edit_picked: pane.edit_ui.picked.clone(),
        edit_files: pane.edit_ui.files.clone(),
        edit_error: pane.edit_error.clone(),
        edit_suggestions: pane
            .editing
            .as_ref()
            .map_or_else(Suggestions::default, |(_, draft)| {
                let source = Source {
                    mentionable: input.mentionable,
                    me: input.me,
                    keywords: input.keywords,
                    commands: None,
                };
                pane.edit_ui.suggestions(ui.ctx(), draft, &source)
            }),
        copied: pane.copied,
        highlight: pane.highlight,
        lit: pane.lit,
        quotes_shown: pane.quotes_shown.clone(),
        empty: HashSet::new(),
        now_t,
        narrow: rect.width() < NARROW,
    };
    let make_cx = |item| make_cx(item, input, &snap);
    for (i, item) in items.iter().enumerate() {
        if let Some(fold) = item.fold {
            let h = if fold == Fold::Hidden { 0.0 } else { FOLD };
            raw.push(h);
            heights.push((pre_height(item, start_h) + h).round());
            continue;
        }
        let cx = make_cx(item);
        let key = row_key(ui.ctx(), &cx, item, width);
        let h = match pane.heights.get(&item.msg.id) {
            Some((k, h)) if *k == key => *h,
            _ => {
                let layout = row::layout(ui, &cx, width);
                let h = layout.height;
                pane.heights.insert(item.msg.id, (key, h));
                layouts.insert(i, layout);
                h
            }
        };
        // The virtualizer rounds every measured item (`Math.round`), so
        // items start on whole pixels.
        raw.push(h);
        heights.push((pre_height(item, start_h) + h).round());
    }
    let content_h: f32 = heights.iter().sum();
    let top_row = if error.is_some() {
        OLDER_FAILED
    } else if !items.is_empty() || has_more || loading_older {
        LOADING_ROW
    } else {
        0.0
    };
    let viewport = rect.height();
    let pill_space = if pane.pills_shown { PILL_SPACE } else { 0.0 };
    let newer_failed = apart.is_some_and(|apart| apart.failed);
    let foot = pill_space + if newer_failed { OLDER_FAILED } else { 0.0 };
    let scroll_h = (top_row + content_h + foot).max(viewport);
    let content_top = scroll_h - content_h - foot;
    let max_offset = scroll_h - viewport;
    let starts: Vec<f32> = heights
        .iter()
        .scan(content_top, |y, h| {
            let s = *y;
            *y += h;
            Some(s)
        })
        .collect();

    // Opening: at the end, or at the first unread row when many follow it.
    if !pane.initialised {
        pane.initialised = true;
        pane.stick = true;
        pane.offset = max_offset;
    }
    // Older history is asked for once per oldest row: the client marks the
    // page as loading only after this frame. A failure lets the next ask go
    // again.
    let oldest = items.first().map_or(Uuid::nil(), |it| it.msg.id);
    if error.is_some() {
        pane.older_asked = None;
    }
    if !pane.opened && pane.new_after.is_some() {
        let loading = loading_older || pane.older_asked == Some(oldest) || history.loading;
        // Once: if it fails, page by page.
        let many = !pane.unread_asked && input.state.many_unread(input.channel);
        match opening(opens_at, pane.seek_left, loading, error.is_some()) {
            Opening::Ask if many => {
                pane.unread_asked = true;
                actions.push(ListAction::LoadUnread);
            }
            Opening::Ask => {
                pane.older_asked = Some(oldest);
                pane.seek_left -= 1;
                actions.push(ListAction::LoadOlder);
            }
            Opening::Wait => {}
            Opening::At(index) => {
                pane.opened = true;
                // Nothing unread among rows apart from the newest.
                pane.to_latest |= index.is_none() && apart.is_some();
                if let Some(at) = index.and_then(|i| starts.get(i))
                    && (apart.is_some() || content_h - (at - content_top) > viewport * 2.0 / 3.0)
                {
                    pane.stick = false;
                    pane.offset = (at - (viewport / 3.0).round()).clamp(0.0, max_offset);
                    pane.anchor = None;
                    pane.opened_at_unread = true;
                }
            }
        }
    }
    if pane.to_unread {
        pane.to_unread = false;
        match opens_at {
            Anchor::Row(i) => {
                pane.opened = true;
                pane.offset = (starts[i] - (viewport / 3.0).round()).clamp(0.0, max_offset);
                pane.stick = pane.offset >= max_offset - 0.5;
                pane.anchor = None;
            }
            // Its place is in older history: the opening seeks it again.
            Anchor::Older => {
                pane.opened = false;
                pane.seek_left = UNREAD_SEEK_PAGES;
                pane.unread_asked = false;
                pane.stick = false;
            }
            Anchor::End => {}
        }
    }
    // Whoever goes elsewhere meanwhile stays there.
    let (mut jumped, mut moved) = (None, None);
    if pane.to_latest && apart.is_some() {
        pane.opened = true;
        if !pane.latest_asked {
            pane.latest_asked = true;
            actions.push(ListAction::LoadNewest);
        } else if newer_failed {
            // Where it says so.
            pane.to_latest = false;
            pane.latest_asked = false;
            pane.offset = max_offset;
            pane.anchor = None;
        }
    } else if pane.to_latest {
        pane.to_latest = false;
        // Other rows: there is no way between them to glide.
        let swapped = std::mem::take(&mut pane.latest_asked);
        jumped = (!pane.stick && !swapped).then_some(max_offset - pane.offset);
        pane.stick = true;
        pane.opened = true;
    }
    if let Some(target) = pane.focus.take()
        && let Some(i) = items.iter().position(|it| it.msg.id == target)
    {
        pane.opened = true;
        pane.stick = false;
        pane.anchor = None;
        let was = pane.offset;
        pane.offset = (starts[i] + heights[i] / 2.0 - viewport / 2.0).clamp(0.0, max_offset);
        moved = Some(if pane.focus_glides {
            pane.offset - was
        } else {
            0.0
        });
        pane.focus_glides = false;
        // A message being edited shows its field.
        let edited = pane.editing.as_ref().is_some_and(|(id, _)| *id == target);
        pane.highlight = (!edited).then_some((target, now_t));
    }
    // Something over the list came or went: the text stays on the screen.
    if let (Some(was), Some(anchor)) = (pane.page_top.replace(rect.top()), &mut pane.anchor) {
        anchor.1 -= rect.top() - was;
    }
    if let Some((target, offset)) = pane.place_at.take()
        && let Some(i) = items.iter().position(|it| it.msg.id == target)
    {
        pane.opened = true;
        pane.stick = false;
        let delta = offset - pre_height(&items[i], start_h);
        pane.anchor = Some((target, delta, heights[i]));
    }
    // Hold the row that was on top in place (older pages, rows above
    // changing height); at the end, stay at the end.
    let collapsed = std::mem::take(&mut pane.collapsed);
    if pane.stick {
        pane.offset = max_offset;
    } else if let Some((id, delta, was)) = pane.anchor
        && let Some(i) = items.iter().position(|it| it.msg.id == id)
    {
        let held = held_top(delta, was, heights[i]);
        pane.offset = (starts[i] - held).clamp(0.0, max_offset);
        // The pill's room goes in the next frame.
        pane.stick = collapsed && pane.offset >= max_offset - pill_space - 0.5;
    } else if let (Some(top), Some(first)) = (pane.top_written, items.first())
        && top < first.msg.created_at
    {
        // The rows read there went, for a hole after missed messages: on
        // with the nearest ones, not somewhere among or past the new.
        pane.offset = 0.0;
    } else if let (Some((_, delta, _)), Some(top)) = (pane.anchor, pane.top_written) {
        // It was deleted: the next one takes its place.
        let next = items.iter().position(|it| it.msg.created_at >= top);
        pane.offset = next.map_or(max_offset, |i| starts[i] - delta);
    }
    // Rows deleted while it was empty or further down.
    pane.offset = pane.offset.clamp(0.0, max_offset);
    // Wheel and keys scroll; the reader takes the position over.
    let pointer_in = ui.rect_contains_pointer(rect);
    if pointer_in {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            // Up, from what the reader sees; further down is the end.
            if delta > 0.0 {
                pane.offset -= pane.glide.take(ui.ctx());
            }
            pane.offset = (pane.offset - delta).clamp(0.0, max_offset);
            pane.stick = pane.offset >= max_offset - 0.5;
            pane.scrolled_at = Some(now_t);
            ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
    }
    // The rows' keys: one Tab stop, the arrow keys inside (GEL-491).
    let order: Vec<list_keys::Item> = items
        .iter()
        .map(|it| (it.msg.id, it.fold != Some(Fold::Hidden)))
        .collect();
    let composer = super::composer::edit_id(input.channel);
    let keys = list_keys::begin(ui.ctx(), ui.layer_id(), &mut pane.keys, &order, composer);
    if let Some(scroll) = keys.scroll {
        let offset = match scroll {
            // Only as far as the message needs: a move that leaves the list
            // where it is does not unpin it from its end.
            Scroll::Show(i) => {
                let top = starts[i] + pre_height(&items[i], start_h);
                let bottom = starts[i] + heights[i];
                if top < pane.offset {
                    top
                } else if bottom > pane.offset + viewport {
                    (bottom - viewport).min(top)
                } else {
                    pane.offset
                }
            }
            Scroll::By(delta) => pane.offset + delta,
            Scroll::Start => 0.0,
            Scroll::End => max_offset,
        }
        .clamp(0.0, max_offset);
        if offset != pane.offset || scroll == Scroll::End {
            pane.offset = offset;
            pane.stick = pane.offset >= max_offset - 0.5;
            pane.anchor = None;
            pane.scrolled_at = Some(now_t);
        }
    }
    // PageUp and PageDown on the first or last message still scroll the
    // list.
    let typing_somewhere = !crate::screens::voice::zoom::keyboard_free(ui.ctx()) && !keys.in_list
        || crate::widgets::modal::any_open(ui.ctx());
    if !typing_somewhere
        && let Some(offset) = ui.input(|i| key_scroll(i, pane.offset, max_offset, viewport))
    {
        pane.offset = offset;
        pane.stick = pane.offset >= max_offset - 0.5;
        pane.scrolled_at = Some(now_t);
    }
    // Pages added below rows apart from the newest move nothing.
    pane.stick &= apart.is_none();
    // Measured from the last row, not the room under it: the pill goes
    // before the last row could come under it.
    let at_latest = apart.is_none() && pane.offset >= max_offset - pill_space - LATEST_SLACK;
    pane.at_latest = at_latest;

    // Visible rows.
    let view_top = pane.offset;
    let view_bottom = pane.offset + viewport;
    let first_visible = starts
        .iter()
        .zip(&heights)
        .position(|(s, h)| s + h > view_top);
    pane.anchor = first_visible.map(|i| (items[i].msg.id, starts[i] - view_top, heights[i]));
    pane.top_written = first_visible.map(|i| items[i].msg.created_at);
    pane.top = first_visible.map(|i| {
        let message = starts[i] + pre_height(&items[i], start_h);
        (items[i].msg.id, message - view_top)
    });
    // Older history when the top rows come into view; while the rows do
    // not fill the list (nothing to scroll, so stuck at the end), or none
    // are left, at once.
    let top_in_view = first_visible.is_some_and(|first| first <= 4)
        && (!pane.stick || max_offset <= 0.0)
        || items.is_empty();
    if top_in_view
        && has_more
        && !loading_older
        && error.is_none()
        && pane.older_asked != Some(oldest)
    {
        pane.older_asked = Some(oldest);
        actions.push(ListAction::LoadOlder);
    }
    // Newer ones likewise, when the last rows come into view.
    let bottom_in_view = starts.iter().rev().nth(4).is_none_or(|s| *s < view_bottom);
    let end = apart.map(|apart| apart.end);
    if apart.is_some_and(|apart| !apart.loading && !apart.failed)
        && pane.opened
        && !pane.to_latest
        && bottom_in_view
        && pane.newer_asked != end
    {
        pane.newer_asked = end;
        actions.push(ListAction::LoadNewer);
    }
    if let Some(held) = pane.hold {
        pane.hold = match held.step(hold::Frame {
            at_end: at_latest,
            now: now_t,
            asked: input.state.op(&format!("unread:{}", input.channel)),
            unread: read.is_some_and(|r| r.unread_count > 0),
        }) {
            hold::Step::Held(held) => Some(held),
            hold::Step::Answered(held) => {
                // "Neu" goes to the marked message.
                pane.new_after = None;
                Some(held)
            }
            hold::Step::Over => {
                // Marks what it shows from here on.
                pane.last_marked = None;
                None
            }
        };
        if let Some(at) = pane.hold.and_then(|h| h.ends_at()) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64((at - now_t).max(0.0)));
        }
    }
    // Not before it is settled where the conversation opens; not while
    // marked unread.
    if pane.opened && at_latest && !items.is_empty() && pane.hold.is_none() {
        let newest = refs
            .iter()
            .rev()
            .find(|m| !history.pending.iter().any(|p| p.nonce == m.id))
            .map(|m| m.id);
        // Only a focused window marks; what arrived meanwhile is marked once
        // the window has the focus again.
        if newest.is_some() && newest != pane.last_marked && ui.input(|i| i.focused) {
            pane.last_marked = newest;
            actions.push(ListAction::MarkRead);
        }
    }
    // Who arrived while the reader was away from the end.
    if let Some(apart) = apart {
        pane.away_from = Some(apart.newest);
    } else if at_latest {
        pane.away_from = None;
    } else if pane.away_from.is_none() {
        pane.away_from = history.messages.last().map(|m| m.created_order);
    }
    let arrived = pane.away_from.map_or(0, |newest| {
        history
            .latest()
            .iter()
            .filter(|m| m.created_order > newest && m.new_to(input.me))
            .count()
    });

    let y0 = rect.top() - pane.offset;
    pane.glide.step(
        ui.ctx(),
        Laid {
            rows: items
                .iter()
                .map(|it| it.msg.id)
                .zip(heights.iter().copied())
                .collect(),
            tops: &|i| y0 + starts[i],
            stuck: pane.stick,
            first: first_visible.unwrap_or(0),
            room: pill_space,
            viewport,
            jumped,
            moved,
            typed: pane.editing.is_some(),
        },
    );
    // Where each row is drawn; `starts` is where it belongs.
    let drawn_at: Vec<f32> = (0..items.len())
        .map(|i| starts[i] + pane.glide.shift(ui.ctx(), i))
        .collect();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    if loading_older {
        let block = Block::single(&child, texts::list_loading_older(), text::META, c.muted);
        block.paint(
            child.painter(),
            pos2(rect.center().x - block.width() / 2.0, y0 + 8.0),
        );
    }
    if error.is_some() {
        let r = Rect::from_min_size(pos2(rect.left(), y0), vec2(width, OLDER_FAILED));
        paint_state(&mut child, r, texts::list_older_failed(), &mut actions);
    }
    if newer_failed {
        let top = pos2(rect.left(), y0 + scroll_h - foot);
        let r = Rect::from_min_size(top, vec2(width, OLDER_FAILED));
        paint_state(&mut child, r, texts::list_newer_failed(), &mut actions);
    }
    // Which row the pointer is on; its bar keeps it hovered over the row above.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let blocked = pointer
        .and_then(|p| ui.ctx().layer_id_at(p))
        .is_some_and(|l| l != ui.layer_id());
    let mut hovered_id = None;
    if let (Some(p), true, false) = (pointer, pointer_in, blocked) {
        if let Some((id, bar)) = pane.hover_bar
            && bar.contains(p)
        {
            hovered_id = Some(id);
        }
        if hovered_id.is_none() {
            for (i, item) in items.iter().enumerate() {
                let row_top = y0 + drawn_at[i] + pre_height(item, start_h);
                let row_bottom = y0 + drawn_at[i] + heights[i];
                if p.y >= row_top && p.y < row_bottom {
                    hovered_id = Some(item.msg.id);
                    break;
                }
            }
        }
    }
    // Under an open menu the row it belongs to is the active one; else that
    // under the pointer, unless a key was used since it last moved: then the
    // one that holds the focus.
    let focused = ui.ctx().memory(|m| m.focused());
    let focus_at = focused
        .and_then(|id| ui.ctx().read_response(id))
        .filter(|r| r.layer_id == child.layer_id())
        .map(|r| r.rect.center())
        .filter(|at| rect.contains(*at));
    let menu_id = pane.menu.map(|(id, _)| id);
    if ui.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { .. }))
    }) {
        pane.key_at = Some(now_t);
    }
    let moved = now_t - f64::from(ui.input(|i| i.pointer.time_since_last_movement()));
    let by_key = pane.key_at.is_some_and(|at| at > moved);
    let focus_in_list = keys.in_list;
    let mut new_bar = None;
    let layer = child.layer_id();
    let mut drawn: Vec<Drawn> = Vec::new();
    // The history start's buttons come before the list's Tab stop, as
    // what is drawn above the rows does.
    let start_shown = items.first().is_some_and(|item| item.start)
        && drawn_at[0] + start_h >= view_top - 20.0
        && drawn_at[0] <= view_bottom + 20.0;
    // A post's large title, which the header has once it is scrolled away.
    let big_title =
        items.first().is_some_and(|item| item.start) && drawn_at[0] + start_h > view_top + 32.0;
    if pane.big_title != Some(big_title) {
        pane.big_title = Some(big_title);
        ui.ctx().request_repaint();
    }
    if start_shown
        && let Some(action) = paint_start(
            &mut child,
            pos2(rect.left(), y0 + drawn_at[0]),
            width,
            input,
        )
    {
        actions.push(action);
    }
    list_keys::start(ui.ctx(), &mut pane.keys, &keys);
    for (i, item) in items.iter().enumerate() {
        let top = drawn_at[i];
        let bottom = top + heights[i];
        if bottom < view_top - 20.0 || top > view_bottom + 20.0 {
            continue;
        }
        child.set_opacity(came * pane.glide.opacity(ui.ctx(), i));
        let mut clip = rect.intersect(ui.clip_rect());
        if pane.glide.growing(ui.ctx()) == Some(i) && i + 1 < items.len() {
            clip.max.y = clip.max.y.min(y0 + drawn_at[i + 1]);
        }
        child.set_clip_rect(clip);
        let mut y = y0 + top;
        if item.start {
            y += start_h;
        }
        if let Some(label) = &item.day {
            paint_day(&child, label, pos2(rect.left(), y), width);
            y += DAY_DIVIDER;
        }
        if item.new_divider {
            paint_new(&child, pos2(rect.left(), y), width);
            let divider = child.interact(
                Rect::from_min_size(pos2(rect.left(), y), vec2(width, NEW_DIVIDER)),
                egui::Id::unique(("gelabber-new-divider", item.msg.id)),
                egui::Sense::hover(),
            );
            crate::widgets::announce(&divider, egui::Role::Label, texts::list_new_divider_label());
            y += NEW_DIVIDER;
        }
        match item.fold {
            Some(Fold::First(count)) => {
                let link = paint_fold(&mut child, pos2(rect.left() + 72.0, y), count);
                if link.clicked() {
                    pane.unfolded.insert(item.msg.id);
                }
                drawn.push(Drawn {
                    msg: item.msg.id,
                    index: i,
                    message: None,
                    controls: vec![link.id],
                    own: Vec::new(),
                    bar: Vec::new(),
                    rect: link.rect,
                });
                continue;
            }
            Some(Fold::Hidden) => continue,
            None => {}
        }
        let cx = make_cx(item);
        let layout = layouts
            .remove(&i)
            .unwrap_or_else(|| row::layout(&child, &cx, width));
        if (layout.height - raw[i]).abs() > 0.01 {
            // An image arrived or the row changed under the cache key.
            let key = row_key(ui.ctx(), &cx, item, width);
            pane.heights.insert(item.msg.id, (key, layout.height));
            ui.ctx().request_repaint();
        }
        let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, layout.height));
        let message_id = message_id(item.msg.id);
        let within = focused.is_some_and(|f| {
            f == message_id || pane.keys.within(item.msg.id, f) || row::bar_ids(&cx).contains(&f)
        });
        let focus_here =
            within && rect.intersects(row_rect) || focus_at.is_some_and(|p| row_rect.contains(p));
        let hovered = match (menu_id, hovered_id) {
            (Some(_), _) => false,
            (None, Some(id)) if !(by_key && focus_in_list) => id == item.msg.id,
            _ => focus_here,
        };
        let menu_open = menu_id == Some(item.msg.id);
        let mark = widget_count(ui.ctx(), layer);
        // The message: named by its author and time, described by its
        // text, so the arrow keys announce the message they land on.
        let row_resp = child.interact(row_rect, message_id, Sense::click());
        let (name, text) = row::spoken(&cx, &layout);
        row_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Article, true, &name));
        if !text.is_empty() {
            ui.ctx()
                .accesskit_node_builder(message_id, |node| node.set_description(text));
        }
        let mut draft = pane
            .editing
            .as_mut()
            .filter(|(id, _)| *id == item.msg.id)
            .map(|(_, d)| d.clone());
        let autofocus = draft.is_some() && std::mem::take(&mut pane.edit_autofocus);
        let painted = row::paint(
            &mut child,
            &cx,
            &layout,
            row_rect,
            row::Look { hovered, menu_open },
            draft.as_mut().map(|draft| row::Editing {
                draft,
                autofocus,
                ui: &mut pane.edit_ui,
                enter: row::Enter::Saves,
                bare: None,
            }),
        );
        if let (Some(d), Some((_, current))) = (draft, pane.editing.as_mut()) {
            *current = d;
        }
        if row_resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_inset(child.painter(), row_rect, 0.0, &theme);
        }
        let ids = focusable_since(ui.ctx(), layer, mark, message_id);
        let editing = cx.edit.is_some();
        drawn.push(Drawn {
            msg: item.msg.id,
            index: i,
            message: Some(message_id),
            controls: if editing { Vec::new() } else { ids.clone() },
            own: if editing { ids } else { Vec::new() },
            bar: row::bar_ids(&cx),
            rect: row_rect,
        });
        if hovered || menu_open {
            new_bar = row::bar_rect(&cx, row_rect).map(|b| (item.msg.id, b));
        }
        // The text and files lie over the row, and links over the text: a
        // right click on them opens the menu too.
        if (row_resp.secondary_clicked()
            || painted.text_menu
            || painted.link_menu.is_some()
            || painted.file_menu.is_some())
            && let Some(anchor) = row::more_rect(&cx, row_rect)
        {
            let target = row::MenuTarget {
                link: painted.link_menu,
                selection: crate::selection::at_press(ui.ctx()),
                file: painted.file_menu,
            };
            actions.push(ListAction::Row(RowAction::Menu(
                item.msg.id,
                anchor,
                target,
            )));
        }
        // What expands under the reader's eyes stays in place, also at the end.
        for action in &painted.actions {
            if let RowAction::Media(MediaAction::ExpandText(_, on)) = action {
                pane.stick &= !on;
                pane.collapsed = !on;
            }
        }
        // Umschalt+F10: the message's own menu, whatever the pointer is on.
        if crate::screens::shell::row_menu::menu_key(&child, &row_resp)
            && let Some(anchor) = row::more_rect(&cx, row_rect)
        {
            let target = row::MenuTarget::default();
            actions.push(ListAction::Row(RowAction::Menu(
                item.msg.id,
                anchor,
                target,
            )));
        }
        if let Some((_, key)) = keys.asked.filter(|(msg, _)| *msg == item.msg.id) {
            actions.extend(row::key_action(&cx, key).map(ListAction::Row));
        }
        actions.extend(painted.actions.into_iter().map(ListAction::Row));
    }
    child.set_opacity(1.0);
    pane.hover_bar = new_bar;
    list_keys::end(ui.ctx(), &mut pane.keys, &keys, drawn, rect);
    if let Some((_, at)) = pane.highlight
        && now_t - at < 2.7
    {
        ui.ctx().request_repaint();
    }

    // The app's scrollbar thumb (style.rs): it shows while the reader
    // scrolls and fades out a second after.
    let scrolling = pane.scrolled_at.is_some_and(|at| now_t - at < 1.0);
    let shown = ui
        .ctx()
        .animate_bool_responsive(egui::Id::unique("gelabber-chat-thumb"), scrolling);
    if max_offset > 0.0 && shown > 0.0 {
        let track = rect.shrink2(vec2(0.0, 2.0));
        let thumb_h = (viewport / scroll_h * track.height()).max(24.0);
        let t = pane.offset / max_offset;
        let thumb = Rect::from_min_size(
            pos2(
                rect.right() - 9.0,
                track.top() + t * (track.height() - thumb_h),
            ),
            vec2(7.0, thumb_h),
        );
        let fill = ui.visuals().widgets.inactive.bg_fill;
        ui.painter().rect_filled(
            thumb,
            corner(thumb.width() / 2.0),
            fill.gamma_multiply(shown),
        );
    }
    if scrolling {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    // With older history still to come, the list is not empty.
    if items.is_empty()
        && !has_more
        && let Some(action) = paint_empty(
            &mut child,
            rect.with_max_x(rect.left() + width),
            start_h,
            input,
        )
    {
        actions.push(action);
    }

    // The unread bar over the top of the list.
    if let Some(count) = pane.unread_count
        && pane.opened_at_unread
    {
        let first = new_index.map(|i| refs[i]);
        if let Some(action) = paint_unread_bar(ui, rect, count, first, input.now, pane) {
            actions.push(action);
        }
    }
    // The pills: to the latest messages, back to where the reader was.
    let latest = (!at_latest && !items.is_empty()).then_some(arrived);
    pane.pills_shown = latest.is_some() || !pane.back.is_empty();
    match pills(ui, rect, latest, !pane.back.is_empty()) {
        Some(Pill::Latest) => {
            pane.to_latest = true;
            pane.back.clear();
        }
        Some(Pill::Back) => actions.push(ListAction::Back),
        None => {}
    }
    actions
}

/// The message's own focus target in the list.
pub fn message_id(msg: Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-row-bg", msg))
}

/// How many widgets `layer` has in this pass so far.
fn widget_count(ctx: &egui::Context, layer: egui::LayerId) -> usize {
    ctx.viewport(|v| v.this_pass.widgets.get_layer(layer).count())
}

/// The widgets added to `layer` since there were `from`, that take focus
/// and are visible, other than `except`.
fn focusable_since(
    ctx: &egui::Context,
    layer: egui::LayerId,
    from: usize,
    except: egui::Id,
) -> Vec<egui::Id> {
    ctx.viewport(|v| {
        v.this_pass
            .widgets
            .get_layer(layer)
            .skip(from)
            .filter(|w| {
                w.id != except
                    && w.enabled
                    && w.sense.is_focusable()
                    && w.interact_rect.is_positive()
            })
            .map(|w| w.id)
            .collect()
    })
}

/// How far below the viewport's top the row on top goes, which was `delta`
/// below it and `was` high. Of a row that starts above the top only the end
/// shows: that stays in place when the row gets lower, as a text file does
/// that collapses.
fn held_top(delta: f32, was: f32, height: f32) -> f32 {
    if delta < 0.0 {
        (delta + (was - height).max(0.0)).min(0.0)
    } else {
        delta
    }
}

/// Where a list key takes the reader: a page of 90% of the view, or Home
/// and End to the oldest loaded and newest row (End sticks to the end).
pub(super) fn key_scroll(
    input: &egui::InputState,
    offset: f32,
    max_offset: f32,
    viewport: f32,
) -> Option<f32> {
    let page = viewport * 0.9;
    let target = if input.key_pressed(egui::Key::PageUp) {
        offset - page
    } else if input.key_pressed(egui::Key::PageDown) {
        offset + page
    } else if input.key_pressed(egui::Key::Home) {
        0.0
    } else if input.key_pressed(egui::Key::End) {
        max_offset
    } else {
        return None;
    };
    Some(target.clamp(0.0, max_offset))
}

/// What has the keyboard, for [`conversation_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// No text field: the list, a button, nothing.
    Elsewhere,
    EmptyField,
    /// A text field that holds text, or one whose text is unknown here.
    TextField,
}

/// Where a conversation key goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    FirstUnread,
    Latest,
}

/// GEL-213: Umschalt+Bild↑ goes to the first unread message, Umschalt+Bild↓
/// and Strg+Ende (⌘+Ende) to the newest. In a text field that holds text
/// they select or move the caret there; an empty one (the empty composer)
/// leaves them to the conversation.
pub fn conversation_key(key: egui::Key, modifiers: egui::Modifiers, focus: Focus) -> Option<Jump> {
    if focus == Focus::TextField {
        return None;
    }
    let shift = modifiers.matches_exact(egui::Modifiers::SHIFT);
    match key {
        egui::Key::PageUp if shift => Some(Jump::FirstUnread),
        egui::Key::PageDown if shift => Some(Jump::Latest),
        egui::Key::End if modifiers.matches_exact(egui::Modifiers::COMMAND) => Some(Jump::Latest),
        _ => None,
    }
}

/// Takes the first conversation key pressed this frame, so the list's
/// own Bild↑/↓ and Ende do not scroll as well.
pub fn take_conversation_key(input: &mut egui::InputState, focus: Focus) -> Option<Jump> {
    let mut jump = None;
    input.events.retain(|event| match event {
        egui::Event::Key {
            key,
            modifiers,
            pressed: true,
            ..
        } if jump.is_none() => {
            jump = conversation_key(*key, *modifiers, focus);
            jump.is_none()
        }
        _ => true,
    });
    jump
}

fn paint_state(ui: &mut Ui, rect: Rect, message: &str, actions: &mut Vec<ListAction>) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, message, text::UI.weight(400.0), c.text);
    let y = rect.top() + 12.0;
    block.paint(ui.painter(), pos2(rect.center().x - block.width() / 2.0, y));
    let label = Block::single(ui, texts::list_reload(), text::UI.weight(400.0), c.text);
    let button = Rect::from_min_size(
        pos2(
            rect.center().x - (label.width() + 26.0) / 2.0,
            y + block.height() + 8.0,
        ),
        vec2(label.width() + 26.0, label.height() + 12.0),
    );
    let response = ui.interact(
        button,
        egui::Id::unique(("gelabber-list-retry", rect.top() as i32)),
        Sense::click(),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, texts::list_reload()));
    let fill = if response.hovered() { c.hover } else { c.panel };
    ui.painter().rect(
        button,
        corner(theme.radius.sm),
        fill,
        Stroke::new(1.0, c.border),
        StrokeKind::Inside,
    );
    label.paint(ui.painter(), pos2(button.left() + 13.0, button.top() + 6.0));
    if response.clicked() {
        actions.push(ListAction::Reload);
    }
}

/// Rows as they will come, from the bottom of `rect` up: names and lines
/// of varying width, in the measures of real ones.
pub(super) fn paint_skeleton(ui: &Ui, rect: Rect, pad_x: f32, share: f32) {
    const NAMES: [f32; 4] = [92.0, 64.0, 118.0, 76.0];
    const LINES: [&[f32]; 6] = [
        &[0.38],
        &[0.86, 0.52],
        &[0.62],
        &[0.74, 0.92, 0.3],
        &[0.48],
        &[0.66],
    ];
    if share <= 0.0 {
        return;
    }
    let compact = prefs::get(ui.ctx()).message_display == MessageDisplay::Compact;
    let mut bottom = rect.bottom();
    for (i, lines) in LINES.iter().cycle().enumerate().take(24) {
        let h = row::placeholder_height(lines.len(), compact);
        bottom -= h;
        if bottom + h < rect.top() {
            break;
        }
        let at = Rect::from_min_size(pos2(rect.left(), bottom), vec2(rect.width(), h));
        row::paint_placeholder(ui, at, pad_x, compact, NAMES[i % 4], lines, share);
    }
}

/// The history's start, `pad_x` in, as the rows, in a list `width` wide:
/// the name, under it the topic and whom a limited channel is for (GEL-103),
/// or how the user stands to a DM's other person (GEL-289), and the buttons.
/// The button pressed.
fn paint_start(ui: &mut Ui, at: egui::Pos2, width: f32, input: &ListInput) -> Option<ListAction> {
    let c = Theme::of(ui.ctx()).c;
    let x = at.x + input.pad_x;
    let mut y = at.y + START_TOP;
    let named = |ui: &Ui, icon: Icon, name: &str, y: f32| {
        icons::paint(ui.painter(), icon, pos2(x, y + 4.0), 20.0, c.muted);
        Block::single(ui, name, text::PAGE, c.text).paint(ui.painter(), pos2(x + 26.0, y));
    };
    match &input.start {
        Start::Channel { name, voice, .. } => {
            let icon = if *voice { Icon::Speaker } else { Icon::Hash };
            named(ui, icon, name, y);
        }
        Start::Group { name } => named(ui, Icon::Users, name, y),
        Start::Dm {
            id, name, avatar, ..
        } => {
            row::paint_avatar(
                ui,
                input.images,
                Rect::from_min_size(pos2(x, y), Vec2::splat(64.0)),
                Some(*id),
                name,
                avatar.as_deref(),
                20.0,
            );
            y += START_AVATAR;
            Block::single(ui, name, text::PAGE, c.text).paint(ui.painter(), pos2(x, y));
        }
        Start::Post { title, tags } => {
            let block = post_title(ui, title, width - 2.0 * input.pad_x);
            block.paint(ui.painter(), pos2(x, y));
            // It stands for the header's name until it is scrolled away, and
            // opens the same menu.
            let end = block
                .galley
                .rows
                .last()
                .map_or(Rect::ZERO, |row| row.rect());
            let size = vec2(block.width() + header::CHEVRON, block.height());
            let place = Rect::from_min_size(pos2(x, y), size);
            let arrow = pos2(x + end.right() + 4.0, y + end.center().y - 8.0);
            let id = post_title_id(input.channel);
            let pressed = header::name_button(ui, place, arrow, title, id).clicked();
            if !tags.is_empty() {
                let mid = y + block.height() + 4.0 + chips::HEIGHT / 2.0;
                let id = egui::Id::unique("gelabber-post-start");
                chips::line(ui, tags, (x, at.x + width - input.pad_x), mid, id);
            }
            return pressed.then_some(ListAction::Menu(place));
        }
    }
    y += START_NAME;
    let below = input.start.below();
    let inner = width - 2.0 * input.pad_x;
    for (i, line) in below.lines.iter().enumerate() {
        y += 4.0;
        let block = note_block(ui, line, inner);
        block.paint(ui.painter(), pos2(x, y));
        let said = ui.interact(
            Rect::from_min_size(pos2(x, y), block.size()),
            egui::Id::unique(("gelabber-start-line", i)),
            Sense::hover(),
        );
        crate::widgets::announce(&said, egui::Role::Label, line);
        y += block.height();
    }
    let mut clicked = None;
    let spots = action_spots(ui, &below.labels(), inner);
    let row_top = y + START_ACTIONS_GAP;
    for ((action, busy), spot) in below.actions.iter().zip(&spots) {
        let button = Button::new(action.label()).small().disabled(*busy);
        if ui.put(spot.translate(vec2(x, row_top)), button).clicked() {
            clicked = Some(*action);
        }
    }
    if let Some(busy) = below.greet {
        let top = match spots.last() {
            Some(last) => row_top + last.bottom() + START_ROW_GAP,
            None => row_top,
        };
        let wave = Pressed::Dm(DmAction::Wave);
        let button = Button::new(wave.label()).small().disabled(busy);
        let size = vec2(button.natural_width(ui), crate::theme::control::SM);
        if ui
            .put(Rect::from_min_size(pos2(x, top), size), button)
            .clicked()
        {
            clicked = Some(wave);
        }
    }
    clicked.map(Pressed::list_action)
}

fn paint_day(ui: &Ui, label: &str, at: egui::Pos2, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, label, text::GROUP, c.muted);
    let line_y = (at.y + 14.0 + 9.0 - 0.5).floor();
    let text_x = at.x + (width - block.width()) / 2.0;
    let left = at.x + 20.0;
    let right = at.x + width - 20.0;
    crate::widgets::rule_h(ui.painter(), c.border, left..=text_x - 12.0, line_y);
    crate::widgets::rule_h(
        ui.painter(),
        c.border,
        text_x + block.width() + 12.0..=right,
        line_y,
    );
    block.paint(
        ui.painter(),
        pos2(text_x, at.y + 23.0 - block.height() / 2.0),
    );
}

fn paint_new(ui: &Ui, at: egui::Pos2, width: f32) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let block = Block::single(ui, texts::list_new_divider(), text::GROUP, c.accent_text);
    let right = at.x + width - 20.0;
    let text_x = right - block.width();
    let line_y = (at.y + 6.0 + 8.25 - 0.5).floor();
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(at.x + 20.0, line_y), pos2(text_x - 12.0, line_y + 1.0)),
        0.0,
        Color32::from_rgba_unmultiplied(c.accent.r(), c.accent.g(), c.accent.b(), 153),
    );
    block.paint(
        ui.painter(),
        pos2(text_x, at.y + 14.25 - block.height() / 2.0),
    );
}

/// "Noch keine Nachrichten." at the bottom of `rect`,
/// the history start (`start_h` tall) above it. The start's button
/// pressed.
fn paint_empty(ui: &mut Ui, rect: Rect, start_h: f32, input: &ListInput) -> Option<ListAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let style = text::UI.weight(400.0);
    let wrap = rect.width() - 2.0 * input.pad_x;
    let note = Block::new(
        ui,
        text::job(texts::list_empty(), style, c.muted, Some(wrap)),
        style,
    );
    let bottom = rect.bottom() - 16.0;
    let note_top = bottom - note.height();
    note.paint(ui.painter(), pos2(rect.left() + input.pad_x, note_top));
    let at = pos2(rect.left(), note_top - start_h);
    paint_start(ui, at, rect.width(), input)
}

fn paint_unread_bar(
    ui: &mut Ui,
    rect: Rect,
    count: i64,
    first: Option<&Message>,
    now: DateTime<Utc>,
    pane: &mut PaneState,
) -> Option<ListAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 37.0));
    ui.painter().rect_filled(bar, 0.0, c.selected);
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(bar.left(), bar.bottom() - 1.0), bar.max),
        0.0,
        mix(c.border, c.accent, 0.35),
    );
    let shown = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let lead = texts::pane_new_messages(count as u64, &shown);
    let style = text::UI.weight(400.0);
    let words = |since: bool| {
        let mut rich = text::Rich::new(style).push(&lead, style.weight(600.0), c.text);
        if let Some(first) = first.filter(|_| since) {
            let when = time::format_when(first.created_at, now);
            rich = rich.push(
                &format!(" {}", texts::pane_unread_since(&when)),
                style,
                c.text,
            );
        }
        rich.layout(ui)
    };
    let row = Rect::from_min_max(
        pos2(bar.left() + 20.0, bar.top() + 2.0),
        pos2(bar.right() - 12.0, bar.top() + 34.0),
    );
    // Where not all of it fits, "seit …" goes first, then the words of
    // the button that Esc presses too.
    let mark_read = format!("{}  Esc", texts::pane_mark_read());
    let mark_read = Button::new(&mark_read)
        .small()
        .variant(ButtonVariant::Ghost);
    let jump = Button::new(texts::pane_jump()).small();
    let room = row.width() - jump.natural_width(ui) - 2.0 * 8.0;
    let roomy = room - mark_read.natural_width(ui);
    let narrow = words(false).width() > roomy;
    let mut block = words(true);
    if block.width() > if narrow { room - control::SM } else { roomy } {
        block = words(false);
    }
    block.paint(
        ui.painter(),
        pos2(row.left(), row.center().y - style.line_px() / 2.0),
    );
    let mut out = None;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 8.0;
    let marked = if narrow {
        let icon = IconButton::new(Icon::Check, texts::pane_mark_read());
        child.add(icon.size(control::SM).icon_size(icons::MD))
    } else {
        child.add(mark_read)
    };
    if marked.clicked() {
        out = Some(ListAction::MarkReadNow);
    }
    if child.add(jump).clicked() {
        pane.to_unread = true;
    }
    out
}

/// A pill over the bottom of the list or a context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pill {
    /// "Zu den neuesten Nachrichten", or how many arrived.
    Latest,
    /// "Zurück zur vorherigen Stelle".
    Back,
}

const PILL: f32 = 36.0;

/// Round buttons in the bottom right corner, 8 apart: back to where the
/// reader was with `back`, and down to the latest messages with how many
/// `latest` arrived. The one clicked.
pub fn pills(ui: &mut Ui, rect: Rect, latest: Option<usize>, back: bool) -> Option<Pill> {
    // Beside a floating Live in a bottom corner (GEL-147).
    let free = crate::screens::voice::floating::beside(ui.ctx(), rect);
    let mut right = free.right() - 16.0;
    let arrived = latest.unwrap_or(0);
    let to_latest = match arrived {
        0 => texts::pane_to_latest().to_owned(),
        n => texts::pane_new_messages(n as u64, &n.to_string()),
    };
    let mut clicked = None;
    for (pill, open, icon, label, count) in [
        (
            Pill::Latest,
            latest.is_some(),
            Icon::ArrowDown,
            to_latest.as_str(),
            arrived,
        ),
        (Pill::Back, back, Icon::Reply, texts::pane_to_previous(), 0),
    ] {
        let id = egui::Id::unique(("gelabber-jump", pill));
        let share = motion::presence(ui.ctx(), (id, rect.left() as i32), open);
        if share <= 0.0 {
            continue;
        }
        let (r, pressed) = ui
            .scope(|ui| {
                ui.multiply_opacity(share);
                round(
                    ui,
                    id,
                    pos2(right, rect.bottom() - 10.0),
                    icon,
                    label,
                    count,
                    open,
                )
            })
            .inner;
        right = r.left() - 8.0;
        if pressed {
            clicked = Some(pill);
        }
    }
    clicked
}

/// A round button with its bottom right corner at `corner_at`, wider with a
/// `count` before the icon.
fn round(
    ui: &Ui,
    id: egui::Id,
    corner_at: egui::Pos2,
    icon: Icon,
    label: &str,
    count: usize,
    open: bool,
) -> (Rect, bool) {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let news = count > 0;
    let fg = if news { c.accent_ink } else { c.text };
    let number = news.then(|| {
        let shown = if count > 99 {
            "99+".to_owned()
        } else {
            count.to_string()
        };
        Block::single(ui, &shown, text::UI.weight(600.0), fg)
    });
    let extra = number.as_ref().map_or(0.0, |n| (n.width() + 8.0).round());
    let r = Rect::from_min_max(corner_at - vec2(PILL + extra, PILL), corner_at);
    let sense = if open { Sense::click() } else { Sense::hover() };
    let response = ui.interact(r, id, sense);
    if open {
        crate::widgets::announce(&response, egui::Role::Button, label);
    }
    let hovered = open && response.hovered();
    let fill = match (news, hovered) {
        (true, false) => theme.accent_fill(),
        (true, true) => theme
            .accent_fill()
            .map(|c| crate::theme::brightness(c, 1.08)),
        (false, true) => c.hover.into(),
        (false, false) => c.surface.into(),
    };
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(41),
    };
    let rounding = corner(PILL / 2.0);
    ui.painter().add(shadow.as_shape(r, rounding));
    let edge = if news { Color32::TRANSPARENT } else { c.border };
    fill.paint(
        ui.painter(),
        r,
        rounding,
        crate::widgets::line(ui.ctx(), edge),
    );
    if response.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring(ui.painter(), r, PILL / 2.0, &theme);
    }
    if let Some(number) = &number {
        number.paint(
            ui.painter(),
            pos2(r.left() + 14.0, r.center().y - number.height() / 2.0),
        );
    }
    let end = Rect::from_min_max(pos2(r.right() - PILL, r.top()), r.max);
    icons::paint_centered(ui.painter(), icon, end, icons::MD, fg);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        Tooltip::new(label).on_hover(&response, Side::Above);
    }
    (r, response.clicked())
}

/// Where the context list stands (MessageContext.tsx).
#[derive(Default)]
pub struct ContextScroll {
    pub offset: f32,
    /// The row on top and how far below the view's top it starts: held
    /// there while pages come in above. Set before the rows are placed, the
    /// view opens with it.
    pub top: Option<(Uuid, f32)>,
    /// Its height, once it was placed.
    height: f32,
    /// The rows were placed: around `top`, or the found message in the
    /// middle.
    placed: bool,
}

impl ContextScroll {
    /// Opens with row `id` `offset` below the view's top.
    pub fn at(id: Uuid, offset: f32) -> Self {
        Self {
            offset: 0.0,
            top: Some((id, offset)),
            height: 0.0,
            placed: false,
        }
    }
}

/// Which way the reader scrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scrolled {
    /// Towards older messages.
    Up,
    Down,
}

/// A context's frame: what its rows asked for, and where the reader is.
pub struct ContextFrame {
    pub actions: Vec<RowAction>,
    /// The reader scrolled this frame.
    pub scrolled: Option<Scrolled>,
    /// The oldest row, or the newest, is less than [`PAGE_AHEAD`] away.
    pub near_older: bool,
    pub near_newer: bool,
}

/// The rows of a message's context, each a whole row (`continued: false`)
/// below 12px of padding; the found one, if any, tinted as after a jump and
/// scrolled to the middle.
/// `room` is left free under the last row, for the pills over it.
#[allow(clippy::too_many_arguments)]
pub fn context_rows(
    ui: &mut Ui,
    rect: Rect,
    room: f32,
    input: &ListInput,
    messages: &[Message],
    target: Option<Uuid>,
    scroll: &mut ContextScroll,
    revealed: &HashMap<Uuid, HashSet<usize>>,
) -> ContextFrame {
    let now_t = ui.input(|i| i.time);
    // Spoilers open as in the list; the rows are shown only (`RowCx::actions`),
    // and fold nothing, as their blocked messages do not.
    let make_cx = |item, input, snap| RowCx {
        actions: false,
        reply_folded: false,
        ..make_cx(item, input, snap)
    };
    let snap = Snap {
        intents: HashMap::new(),
        revealed: revealed.clone(),
        spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(input.can_moderate),
        // These rows have no day lines, which "Kompakt" leaves the date to.
        display: MessageDisplay::Cozy,
        text_scale: prefs::get(ui.ctx()).message_scale.factor(),
        editing: None,
        edit_picked: HashMap::new(),
        edit_files: FileEdit::default(),
        edit_error: None,
        edit_suggestions: Suggestions::default(),
        copied: None,
        highlight: None,
        lit: target,
        quotes_shown: HashSet::new(),
        empty: HashSet::new(),
        now_t,
        narrow: rect.width() < NARROW,
    };
    let items: Vec<Item> = messages
        .iter()
        .map(|m| Item {
            msg: std::borrow::Cow::Borrowed(m),
            send: None,
            uploads: None,
            day: None,
            new_divider: false,
            start: false,
            continued: false,
            fold: None,
        })
        .collect();
    let mut layouts = Vec::with_capacity(items.len());
    let mut y = 12.0;
    let mut spans = Vec::with_capacity(items.len());
    for item in &items {
        let cx = make_cx(item, input, &snap);
        let layout = row::layout(ui, &cx, rect.width());
        let h = layout.height.round();
        spans.push((y, h));
        y += h;
        layouts.push(layout);
    }
    let content_h = y + 12.0 + room;
    let max_offset = (content_h - rect.height()).max(0.0);
    let row_of = |id: Uuid| items.iter().position(|it| it.msg.id == id);
    // The row on top stays where it was; the first time, the found
    // message goes to the middle unless a row was asked for.
    match scroll.top.and_then(|(id, delta)| {
        let (top, height) = spans[row_of(id)?];
        Some(top - held_top(delta, scroll.height, height))
    }) {
        Some(offset) => scroll.offset = offset,
        None if !scroll.placed => {
            if let Some(i) = target.and_then(row_of) {
                let (top, h) = spans[i];
                scroll.offset = top + h / 2.0 - rect.height() / 2.0;
            }
        }
        None => {}
    }
    scroll.placed = true;
    let mut scrolled = None;
    if ui.rect_contains_pointer(rect) {
        let delta = ui.input(|i| i.smooth_scroll_delta.y);
        if delta != 0.0 {
            scroll.offset -= delta;
            scrolled = Some(if delta > 0.0 {
                Scrolled::Up
            } else {
                Scrolled::Down
            });
        }
    }
    scroll.offset = scroll.offset.clamp(0.0, max_offset);
    let on_top = spans.iter().position(|(top, h)| top + h > scroll.offset);
    scroll.top = on_top.map(|i| (items[i].msg.id, spans[i].0 - scroll.offset));
    scroll.height = on_top.map_or(0.0, |i| spans[i].1);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let mut actions = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let (top, h) = spans[i];
        let y = rect.top() + top - scroll.offset;
        if y + h < rect.top() - 20.0 || y > rect.bottom() + 20.0 {
            continue;
        }
        let cx = make_cx(item, input, &snap);
        let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), h));
        let hovered = pointer.is_some_and(|p| row_rect.contains(p) && rect.contains(p));
        let painted = row::paint(
            &mut child,
            &cx,
            &layouts[i],
            row_rect,
            row::Look {
                hovered,
                menu_open: false,
            },
            None,
        );
        actions.extend(painted.actions);
    }
    ContextFrame {
        actions,
        scrolled,
        near_older: scroll.offset < PAGE_AHEAD,
        near_newer: max_offset - scroll.offset < PAGE_AHEAD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(author: u128, minutes: i64) -> Message {
        let at = DateTime::<Utc>::from_timestamp(1_760_000_000 + minutes * 60, 0).unwrap();
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(minutes as u128 + 100),
            "channel_id": Uuid::nil(),
            "author": {"id": Uuid::from_u128(author), "name": "A", "avatar_url": null},
            "content": "x",
            "created_at": at,
            "edited_at": null,
            "revision": 0,
            "created_order": minutes,
        }))
        .unwrap()
    }

    #[test]
    fn runs_of_blocked_messages_fold_until_opened() {
        let msgs: Vec<Message> = [1, 9, 9, 8, 1, 9]
            .iter()
            .enumerate()
            .map(|(i, a)| message(*a, i as i64))
            .collect();
        let item = |m: &Message| Item {
            msg: std::borrow::Cow::Owned(m.clone()),
            send: None,
            uploads: None,
            day: None,
            new_divider: false,
            start: false,
            continued: false,
            fold: None,
        };
        let mut state = State::default();
        state.blocks = Some(
            [9, 8]
                .iter()
                .map(|id| {
                    serde_json::from_value(serde_json::json!({
                        "id": Uuid::from_u128(*id), "name": "B",
                        "avatar_url": null, "created_at": "2026-11-15T10:00:00Z",
                    }))
                    .unwrap()
                })
                .collect(),
        );
        let folds = |unfolded: &HashSet<Uuid>| {
            let mut items: Vec<Item> = msgs.iter().map(item).collect();
            fold_runs(&mut items, &state, unfolded);
            items.iter().map(|i| i.fold).collect::<Vec<_>>()
        };
        assert_eq!(
            folds(&HashSet::new()),
            [
                None,
                Some(Fold::First(3)),
                Some(Fold::Hidden),
                Some(Fold::Hidden),
                None,
                Some(Fold::First(1)),
            ]
        );
        let opened = HashSet::from([msgs[1].id]);
        assert_eq!(
            folds(&opened),
            [None, None, None, None, None, Some(Fold::First(1))]
        );
    }

    #[test]
    fn grouping() {
        let a = message(1, 0);
        assert!(is_continued(Some(&a), &message(1, 4)));
        assert!(!is_continued(Some(&a), &message(1, 5)));
        assert!(!is_continued(Some(&a), &message(2, 1)));
        assert!(!is_continued(None, &a));
        // A forwarded message shows where it is from, so it starts a group
        // (GEL-151), and the next message goes on with it.
        let mut copy = message(1, 1);
        copy.forward = Some(gelabber_client::Forward {
            created_at: a.created_at,
            origin: None,
        });
        assert!(!is_continued(Some(&a), &copy));
        assert!(is_continued(Some(&copy), &message(1, 2)));
    }

    /// A webhook can give each message a name of its own (GEL-337).
    #[test]
    fn a_webhooks_other_name_starts_anew() {
        let from = |name: &str, minute| {
            let mut m = message(1, minute);
            m.author.webhook = true;
            m.author.name = name.into();
            m
        };
        let first = from("Build", 0);
        assert!(is_continued(Some(&first), &from("Build", 1)));
        assert!(!is_continued(Some(&first), &from("Deploy", 1)));
    }

    fn pressed(key: egui::Key) -> egui::InputState {
        let mut input = egui::InputState::default();
        input.events = vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }];
        input
    }

    #[test]
    fn list_keys() {
        let at = |key| key_scroll(&pressed(key), 500.0, 2000.0, 400.0);
        assert_eq!(at(egui::Key::PageUp), Some(140.0));
        assert_eq!(at(egui::Key::PageDown), Some(860.0));
        // Home goes to the oldest loaded row, End to the newest.
        assert_eq!(at(egui::Key::Home), Some(0.0));
        assert_eq!(at(egui::Key::End), Some(2000.0));
        assert_eq!(at(egui::Key::ArrowUp), None);
        assert_eq!(
            key_scroll(&pressed(egui::Key::PageUp), 100.0, 2000.0, 400.0),
            Some(0.0)
        );
    }

    /// GEL-213: the conversation's keys, and a text field with text keeps
    /// them; an empty one does not.
    #[test]
    fn conversation_keys() {
        use egui::{Key, Modifiers};
        let shift = Modifiers::SHIFT;
        let key = |k, m| conversation_key(k, m, Focus::Elsewhere);
        assert_eq!(key(Key::PageUp, shift), Some(Jump::FirstUnread));
        assert_eq!(key(Key::PageDown, shift), Some(Jump::Latest));
        // Strg as egui-winit reports it, and ⌘ on a Mac.
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let cmd = Modifiers::MAC_CMD | Modifiers::COMMAND;
        assert_eq!(key(Key::End, ctrl), Some(Jump::Latest));
        assert_eq!(key(Key::End, cmd), Some(Jump::Latest));
        // The list's own keys stay the list's.
        assert_eq!(key(Key::PageUp, Modifiers::NONE), None);
        assert_eq!(key(Key::End, Modifiers::NONE), None);
        assert_eq!(key(Key::End, ctrl | shift), None);
        assert_eq!(key(Key::PageUp, ctrl | shift), None);
        assert_eq!(key(Key::PageUp, shift | Modifiers::ALT), None);
        assert_eq!(
            conversation_key(Key::PageUp, shift, Focus::EmptyField),
            Some(Jump::FirstUnread)
        );
        for (k, m) in [
            (Key::PageUp, shift),
            (Key::PageDown, shift),
            (Key::End, ctrl),
        ] {
            assert_eq!(conversation_key(k, m, Focus::TextField), None, "{k:?}");
        }
        // Taken, the key does not reach the list's Bild↑ as well.
        let mut input = pressed(Key::PageUp);
        if let egui::Event::Key { modifiers, .. } = &mut input.events[0] {
            *modifiers = shift;
        }
        assert_eq!(
            take_conversation_key(&mut input, Focus::Elsewhere),
            Some(Jump::FirstUnread)
        );
        assert!(input.events.is_empty());
    }

    #[test]
    fn unread() {
        let rows = [message(1, 0), message(1, 1), message(2, 2)];
        let refs: Vec<&Message> = rows.iter().collect();
        let mark = |id: Uuid, order| Some(ReadMark::Read { id, order });
        let at = |read, has_more| unread_anchor(&refs, read, has_more);
        assert_eq!(at(mark(rows[0].id, Some(0)), false), Anchor::Row(1));
        assert_eq!(at(mark(rows[2].id, Some(2)), false), Anchor::End);
        // The read message was deleted: the first row after its order.
        assert_eq!(at(mark(Uuid::nil(), Some(1)), false), Anchor::Row(2));
        assert_eq!(at(None, false), Anchor::End);
        // Never read since joining: the first row from then on.
        let since = |index: usize| Some(ReadMark::Since(rows[index].created_at));
        assert_eq!(at(since(1), false), Anchor::Row(1));
        let later = rows[2].created_at + chrono::Duration::minutes(1);
        assert_eq!(at(Some(ReadMark::Since(later)), false), Anchor::End);
        // Its place may be in older history.
        assert_eq!(at(mark(Uuid::nil(), Some(-1)), true), Anchor::Older);
        assert_eq!(at(mark(Uuid::nil(), Some(-1)), false), Anchor::Row(0));
        assert_eq!(at(mark(Uuid::nil(), Some(1)), true), Anchor::Row(2));
        assert_eq!(at(mark(Uuid::nil(), None), true), Anchor::Older);
        assert_eq!(at(mark(Uuid::nil(), None), false), Anchor::End);
        assert_eq!(at(since(0), true), Anchor::Older);
        assert_eq!(at(since(0), false), Anchor::Row(0));
        assert_eq!(unread_anchor(&[], since(0), true), Anchor::Older);
    }

    #[test]
    fn the_opening_asks_for_older_pages_until_it_is_settled() {
        assert_eq!(opening(Anchor::Older, 10, false, false), Opening::Ask);
        assert_eq!(opening(Anchor::Older, 10, true, false), Opening::Wait);
        assert_eq!(opening(Anchor::Older, 0, true, false), Opening::Wait);
        assert_eq!(
            opening(Anchor::Older, 0, false, false),
            Opening::At(Some(0))
        );
        assert_eq!(opening(Anchor::Older, 3, false, true), Opening::At(None));
        assert_eq!(
            opening(Anchor::Row(7), 0, true, false),
            Opening::At(Some(7))
        );
        assert_eq!(opening(Anchor::End, 10, false, false), Opening::At(None));
    }

    #[test]
    fn read_mark_of_a_read_state() {
        let joined = DateTime::<Utc>::from_timestamp(1_760_000_000, 0).unwrap();
        let row = |read: Option<(Uuid, i64)>, read_at: Option<DateTime<Utc>>, unread| ReadState {
            channel_id: Uuid::nil(),
            server_id: None,
            read_message_id: read.map(|(id, _)| id),
            read_at,
            read_order: read.map(|(_, order)| order),
            membership_at: joined,
            latest_order: None,
            unread_count: unread,
            mention_count: 0,
            level: Default::default(),
            muted: false,
            muted_until: None,
            suppress_everyone: false,
            content_hidden: false,
            forum_id: None,
            title: None,
            following: false,
        };
        let later = joined + chrono::Duration::minutes(5);
        let earlier = joined - chrono::Duration::minutes(5);
        let id = Uuid::from_u128(7);
        assert_eq!(
            ReadMark::of(&row(Some((id, 3)), Some(later), 2)),
            Some(ReadMark::Read { id, order: Some(3) })
        );
        assert_eq!(ReadMark::of(&row(Some((id, 3)), Some(later), 0)), None);
        assert_eq!(
            ReadMark::of(&row(None, None, 2)),
            Some(ReadMark::Since(joined))
        );
        // Read before leaving and joining again: counted from joining.
        assert_eq!(
            ReadMark::of(&row(Some((id, 3)), Some(earlier), 2)),
            Some(ReadMark::Since(joined))
        );
    }
}
