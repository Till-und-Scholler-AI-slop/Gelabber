//! The composer (components/Composer.tsx, chat.css `.lr-composer`): one
//! field holding attach, the draft (as tall as its lines, up to
//! `draft_cap`), emoji and send; the reply bar, files to attach and the
//! `/…`, `@…` and `:…` suggestions above the row. While a voice message is
//! recorded, its bar (`recorder_bar`) takes the row's place.

use std::collections::{HashMap, HashSet};

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use gelabber_call::RecorderState;
use gelabber_client::{
    ApiError, AttachmentLimits, MessageContext, OutgoingFile, PendingMessage, PickedGif,
};
use gelabber_i18n::{chat as texts, polls};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::attachments::format_size;
use super::commands::{self, CommandContext, Plan};
use super::draft_field::DraftField;
use super::draft_look::Names;
use super::emoji_codes::draft_to_wire;
use super::files;
use super::mass_mention::{self, Answer, Question};
use super::mentions::Member;
use super::recorder_bar::{self, BarAction, RecorderBar};
use super::suggest::{self, Suggestions, Took};
use super::tray::{self, Tray};
use crate::icons::{self, Icon};
use crate::images::Images;
use crate::screens::shell::row_menu::{self, RowLook};
use crate::task::Pending;
use crate::text::{Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::tooltip::{Side, Tooltip};
use crate::widgets::{Button, Popover};

/// `CONTENT_MAX` (messages/rules.ts).
pub(crate) const CONTENT_MAX: i64 = 2000;
const DRAFT: TextStyle = crate::text::BODY;
/// The row's padding around the draft and its buttons.
const ROW_PAD: f32 = 5.0 + 5.0;
/// A row of the paperclip's menu: the popover's least width inside its
/// padding and border.
const ATTACH_ROW: f32 = 180.0 - 18.0;
/// The draft's field: one line and its padding, the least it is.
const DRAFT_MIN: f32 = 34.0;
/// The draft's limit on phones (chat.css), the least it is beside a mouse.
const DRAFT_MIN_CAP: f32 = 160.0;

#[derive(Default)]
pub struct ComposerState {
    pub draft: String,
    pub reply: Option<Replying>,
    reply_last: Option<Replying>,
    /// Asks the server for the message a stored draft answers.
    pub reply_check: Option<ReplyCheck>,
    pub files: Vec<OutgoingFile>,
    /// The GIF that goes with the text (GEL-351): one, and never with files.
    pub gif: Option<PickedGif>,
    /// The files left out last, and why (`fileError`).
    pub file_error: Option<String>,
    /// When the note's time (`FILE_NOTE_SECS`) last started; `None` starts
    /// it with the next frame (`useFileNote`).
    file_error_since: Option<f64>,
    /// What the field has grown for.
    pub tray: Option<Tray>,
    /// The tray to fill in this frame, also while it goes.
    pub tray_place: Option<tray::Place>,
    pub tray_drawn: bool,
    /// Keys typed in the draft that are the tray's.
    pub tray_keys: TrayKeys,
    /// The tray opened last: what shows while it goes.
    tray_last: Option<Tray>,
    list: suggest::List,
    pub picked: HashMap<String, Uuid>,
    /// Asked whether the draft should notify so many people (GEL-340).
    pub asked: Option<Question>,
    pub focus: bool,
    /// The page gave it the keyboard, nobody moved there.
    given_focus: bool,
    was_focused: bool,
    /// Someone moved the keyboard here: the field has its ring.
    ring: bool,
    /// Its conversation just opened: the keyboard comes here as soon as no
    /// dialog covers the page (GEL-143; the quick switcher closes after).
    pub open_focus: bool,
    /// Files chosen in the system's file dialog, once it closes.
    chosen: Option<crate::platform::files::PickedMany>,
    /// Files being read (or a pasted picture encoded) off the UI thread,
    /// in the order they came.
    loading: Vec<files::Loading>,
    /// Rows of attached-file chips the last frame drew.
    chip_rows: usize,
    /// A file to attach being renamed or described (#575, GEL-307).
    pub alt: Option<super::alt_text::AltDialog>,
    /// "Umfrage erstellen" (GEL-90).
    pub poll: Option<super::poll_dialogs::CreatePoll>,
    /// The paperclip's menu, where it has one.
    attach_open: bool,
    /// The time to insert being asked for (GEL-338).
    pub time: Option<super::time_dialog::TimeDialog>,
    /// Where the caret goes once the field shows the new draft.
    caret: Option<usize>,
    last_caret: Option<usize>,
    /// The message's way into the scheduled ones (GEL-96).
    pub schedule: super::schedule::Schedule,
    /// The caret (for a selection its larger end) the field last reported
    /// while it had the keyboard. Unlike `last_caret` it outlives the
    /// keyboard going to the emoji picker, so picks with Shift land there.
    kept_caret: Option<usize>,
    recorder: RecorderBar,
    /// A paste came with Strg (⌘) or Shift held and its V or Insert is not
    /// let go yet: that key's release pastes nothing more.
    chord_pasted: bool,
}

/// With `:herz` before the caret the open emoji filter by it, and these
/// keys pick there.
#[derive(Clone, Copy, Debug, Default)]
pub struct TrayKeys {
    /// Enter or Tab: the first match.
    pub enter: Option<bool>,
    /// ↓: into the grid.
    pub down: bool,
}

impl ComposerState {
    /// The `:…` before the caret while the emoji are open: they filter by
    /// it, and no list shows the same again.
    pub fn typed_emoji(&self) -> Option<suggest::Typed> {
        self.tray.filter(|tray| *tray == Tray::Emoji)?;
        super::emoji_codes::emoji_at(&self.draft, self.last_caret?)
    }

    /// Opens `tray`, or closes it again.
    fn toggle(&mut self, tray: Tray) {
        if self.tray == Some(tray) {
            self.tray = None;
            self.focus = true;
        } else {
            self.tray = Some(tray);
        }
    }

    /// Takes the `:…` out of the draft, for the emoji picked with it.
    pub fn take_typed(&mut self, (start, query): &suggest::Typed) {
        let typed = *start..start + 1 + query.chars().count();
        let kept = |(i, c)| (!typed.contains(&i)).then_some(c);
        self.draft = self.draft.chars().enumerate().filter_map(kept).collect();
        self.last_caret = Some(*start);
    }

    /// Shows the note naming the files left out, or closes it for `None`
    /// (GEL-8). A new note gets its full time.
    pub fn set_file_error(&mut self, error: Option<String>) {
        self.file_error = error;
        self.file_error_since = None;
    }

    /// A text command did what the draft says: it is used up.
    pub fn clear_draft(&mut self) {
        self.draft.clear();
        self.picked.clear();
    }

    /// The open question; the next edit drops it.
    fn asking(&self) -> Option<&Question> {
        self.asked.as_ref().filter(|q| q.draft == self.draft)
    }

    /// A picked GIF waits here for its text: there is some, or a GIF waits
    /// already. With an empty composer it is sent at once.
    pub fn holds_gifs(&self) -> bool {
        self.gif.is_some() || !self.draft.trim().is_empty()
    }

    /// Nothing is written or attached, or about to be: a voice message
    /// stands alone.
    fn is_empty(&self) -> bool {
        self.draft.trim().is_empty()
            && self.files.is_empty()
            && self.gif.is_none()
            && self.chosen.is_none()
            && self.loading.is_empty()
    }

    /// "Bearbeiten" on an unsent message, or "Abbrechen" while it uploads:
    /// its `text` comes back after anything written since, its reply unless
    /// another one was chosen. Not, with a note why, when its GIF or files
    /// have no room beside what is attached here, which must not be lost.
    pub fn take_back(
        &mut self,
        text: String,
        row: PendingMessage,
        limits: AttachmentLimits,
    ) -> bool {
        let PendingMessage {
            files, gif, reply, ..
        } = row;
        let blocked = match gif {
            Some(_) => self.gif.is_some() || !self.files.is_empty(),
            None if files.is_empty() => false,
            None => self.gif.is_some() || !self.has_room(&files, limits),
        };
        if blocked {
            self.set_file_error(Some(texts::composer_take_back_blocked().to_owned()));
            return false;
        }
        self.draft = if self.draft.trim().is_empty() {
            commands::literal_draft(text)
        } else {
            format!("{}\n{text}", self.draft)
        };
        self.files.extend(files);
        self.gif = gif.or(self.gif.take());
        if self.reply.is_none()
            && let Some(reply) = reply.map(Replying::unsent)
        {
            self.reply_check = Some(ReplyCheck::of(&reply));
            self.reply = Some(reply);
        }
        self.focus = true;
        true
    }

    /// Whether `files` fit into one message with those attached here.
    fn has_room(&self, files: &[OutgoingFile], limits: AttachmentLimits) -> bool {
        let sizes: Vec<usize> = self
            .files
            .iter()
            .chain(files)
            .map(|f| f.data.len())
            .collect();
        self.files.is_empty() || files::validate_attachment_set(&sizes, limits).is_none()
    }

    /// Puts `token`, the time asked for, in the place of what was typed.
    pub fn insert_time(&mut self, token: &str) {
        if let Some(dialog) = self.time.take() {
            let (text, caret) = suggest::replace_typed(&self.draft, &dialog.typed, token);
            self.draft = text;
            self.caret = Some(caret);
            self.focus = true;
        }
    }

    /// "Erwähnen" of the person menu (GEL-313): `@name ` at the caret in
    /// the mention format the draft sends, with the account's name, never
    /// a nickname; the draft takes the keyboard.
    pub fn mention(&mut self, name: &str, user: Uuid) {
        let at = self
            .last_caret
            .or(self.kept_caret)
            .unwrap_or(self.draft.chars().count())
            .min(self.draft.chars().count());
        let byte = self
            .draft
            .char_indices()
            .nth(at)
            .map_or(self.draft.len(), |(b, _)| b);
        let before = self.draft[..byte].chars().next_back();
        let space = if before.is_none_or(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let text = format!("{space}@{name} ");
        self.draft.insert_str(byte, &text);
        self.picked.insert(name.to_owned(), user);
        let after = at + text.chars().count();
        self.caret = Some(after);
        self.last_caret = Some(after);
        self.kept_caret = Some(after);
        self.focus = true;
    }

    /// Inserts `emoji` at the caret (emoji picker). `focus`: the draft takes
    /// the keyboard back; false while the picker stays open (Shift).
    pub fn insert(&mut self, emoji: &str, focus: bool) {
        let at = self
            .last_caret
            .or(self.kept_caret)
            .unwrap_or(self.draft.chars().count())
            .min(self.draft.chars().count());
        let byte = self
            .draft
            .char_indices()
            .nth(at)
            .map_or(self.draft.len(), |(b, _)| b);
        let before = self.draft[..byte].chars().next_back();
        let text = &super::emoji_codes::for_draft(emoji, before);
        self.draft.insert_str(byte, text);
        self.set_file_error(None);
        let after = at + text.chars().count();
        self.caret = Some(after);
        self.last_caret = Some(after);
        self.kept_caret = Some(after);
        if focus {
            self.focus = true;
        }
    }
}

/// The space under the composer's field (`.lr-composer`'s 14).
pub const BOTTOM: f32 = 14.0;

pub struct ComposerInput<'a> {
    pub channel: Uuid,
    /// `#allgemein` / `@Jonas` for the placeholder.
    pub placeholder: String,
    /// The hint in place of "Nachricht an …", which stays the accessible
    /// name: "Nachricht" in the narrow column of a voice channel's chat
    /// (GEL-512), "Antworten" in a post.
    pub hint: Option<&'static str>,
    /// The space under the field: [`BOTTOM`], or 12 in a voice chat beside
    /// its stage, whose sides are 12 too (`.voice-chat-column.is-column
    /// .lr-composer`: `0 12 12`; the caller widens the pane by 4 a side).
    pub bottom: f32,
    pub can_send: bool,
    /// Without `can_send`, the roles that write here (GEL-92): the note
    /// names them instead of saying one cannot write.
    pub only_roles: Option<&'a [String]>,
    /// Without `can_send` because of one's own timeout (GEL-113) or
    /// waiting period (GEL-157): the note, which says until when.
    pub held: Option<&'a str>,
    /// `held` is the rules: "Regeln" beside it opens them.
    pub rules: bool,
    /// Without `can_send` only because a preview of the server as a role
    /// runs (GEL-110): the role writes here, and the note says nothing is
    /// sent.
    pub preview: bool,
    pub can_send_files: bool,
    /// Polls can be created here (GEL-90).
    pub polls: bool,
    /// The GIF button (`useGifStatus`): only where the server said that it
    /// has GIFs, and not in a message request (GEL-318).
    pub gifs: bool,
    pub images: &'a Images,
    pub members: &'a [Member],
    pub me: Option<Uuid>,
    pub keywords: bool,
    /// Who is online in the server; `None` while that is not known.
    pub online: Option<&'a HashSet<Uuid>>,
    /// Unsent attempts (failed rows).
    pub unsent: usize,
    /// Who the `@…` suggestions offer (`mentionable`): in a channel limited
    /// to roles only who can read it; `members` still turns names into
    /// mentions.
    pub mentionable: &'a [Member],
    /// The conversation page's height: the draft grows up to half of it.
    pub page_height: f32,
    /// The server's largest file and message (GEL-614).
    pub limits: gelabber_client::AttachmentLimits,
    /// The server's time, while messages can be scheduled (GEL-96).
    pub schedules: Option<chrono::DateTime<chrono::Utc>>,
    /// The voice message being recorded; `None` where this build records
    /// none.
    pub recorder: Option<RecorderState>,
    /// The call has the microphone.
    pub in_call: bool,
}

impl ComposerInput<'_> {
    fn recording(&self) -> bool {
        self.can_send_files && self.recorder.is_some_and(|r| r != RecorderState::Idle)
    }

    /// Whether the microphone button is there.
    fn offers_voice(&self, state: &ComposerState) -> bool {
        self.can_send_files && self.recorder.is_some() && state.is_empty()
    }
}

impl<'a> ComposerInput<'a> {
    fn names(&self, picked: &'a HashMap<String, Uuid>) -> Names<'a> {
        Names {
            members: self.members,
            picked,
            keywords: self.keywords,
        }
    }
}

/// What a restart keeps of a composer: the text and what it answers
/// (GEL-342).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unsent {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<Replying>,
}

/// The message the composer answers (issue #251).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Replying {
    pub id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    /// The reply bar's switch (GEL-228): the reply mentions the author
    /// like an @mention. Shift+click on "Antworten" starts with it off.
    pub notify: bool,
}

impl Replying {
    pub fn to(message: &gelabber_client::Message, notify: bool) -> Self {
        Self {
            id: message.id,
            author_id: message.author.id,
            author_name: message.author.shown_name().to_owned(),
            notify,
        }
    }

    pub fn sent(self) -> gelabber_client::ReplyTo {
        gelabber_client::ReplyTo {
            id: self.id,
            mention: self.notify,
            author: gelabber_client::ReplyAuthor {
                id: self.author_id,
                name: self.author_name,
                deleted: false,
                bot: false,
                webhook: false,
            },
        }
    }

    /// [`Self::sent`] of a message that was not sent after all.
    fn unsent(reply: gelabber_client::ReplyTo) -> Self {
        Self {
            id: reply.id,
            author_id: reply.author.id,
            author_name: reply.author.name,
            notify: reply.mention,
        }
    }
}

/// Whether the message a stored draft answers is still there. Until the
/// server says that it is gone, the reply bar shows the stored name.
pub struct ReplyCheck {
    /// The message asked about: another reply started since needs no check.
    pub message: Uuid,
    pub request: Option<Pending<Result<MessageContext, ApiError>>>,
    /// When to ask again after a failure (no connection).
    pub again_at: Option<std::time::Instant>,
}

impl ReplyCheck {
    pub fn of(reply: &Replying) -> Self {
        Self {
            message: reply.id,
            request: None,
            again_at: None,
        }
    }
}

/// What the composer asks for.
pub enum ComposerAction {
    /// The server's rules, which hold back writing.
    ShowRules,
    Send {
        text: String,
        reply: Option<gelabber_client::ReplyTo>,
        files: Vec<OutgoingFile>,
        gif: Option<Box<PickedGif>>,
    },
    /// Opens the GIF picker with this search (GEL-85).
    Gif(String),
    /// Opens the conversation with who has this name (GEL-85).
    Message(String),
    /// As [`Plan::Replace`]; the draft stays until it worked.
    Replace {
        find: String,
        by: String,
    },
    /// As [`Plan::React`]; the draft stays until it worked.
    React(String),
    /// To go out at `at` (GEL-96). The composer keeps what it holds until
    /// the server has it.
    Schedule {
        text: String,
        reply: Option<gelabber_client::ReplyTo>,
        files: Vec<OutgoingFile>,
        at: chrono::DateTime<chrono::Utc>,
    },
    /// Opens "Umfrage erstellen" with this question (GEL-90).
    Poll(String),
    Typing(String),
    StopTyping,
    EditLast,
    ShowUnsent,
    /// Start a voice message.
    Record,
    /// Drop it.
    DiscardRecording,
    /// End and send it.
    SendRecording(Option<gelabber_client::ReplyTo>),
}

fn suggestions_for(
    ctx: &egui::Context,
    state: &ComposerState,
    input: &ComposerInput,
) -> Suggestions {
    if state.typed_emoji().is_some() {
        return Suggestions::default();
    }
    let source = suggest::Source {
        mentionable: input.mentionable,
        me: input.me.unwrap_or_default(),
        keywords: input.keywords,
        commands: Some(command_context(input)),
    };
    state
        .list
        .suggestions(ctx, &state.draft, state.last_caret, &source)
}

/// Whether files dropped on the window attach here. Not under a dialog: a
/// drop there is the dialog's. Nor beside a voice message being recorded.
pub fn takes_files(ctx: &egui::Context, input: &ComposerInput) -> bool {
    input.can_send
        && input.can_send_files
        && !input.recording()
        && !crate::widgets::modal::any_open(ctx)
}

/// Files hover the window while they are dragged over it: the pane says
/// where they go ("Loslassen zum Anhängen").
pub fn dropping(ctx: &egui::Context, input: &ComposerInput) -> bool {
    takes_files(ctx, input) && crate::drops::hovering(ctx)
}

/// The bar with whom the message answers, 8 under the field's edge.
const REPLY: f32 = 8.0 + 40.0;

const NOTE: TextStyle = crate::text::META;
/// The note's × (`.lr-composer-file-error button`).
const NOTE_CLOSE: f32 = 28.0;
/// The note goes by itself after this long (`FILE_NOTE_MS`), unless the
/// pointer is on it or its × has focus.
pub const FILE_NOTE_SECS: f64 = 8.0;

/// How wide the note's text wraps in a pane `width` wide: the composer's
/// width less the 6px in front and the × after a 4px gap.
fn file_error_wrap(width: f32) -> f32 {
    width - 32.0 - 6.0 - 4.0 - NOTE_CLOSE
}

/// The file note's height (`.lr-composer-file-error`), at `width`: its
/// lines below 4px, or the × where that is taller.
fn file_error_height(ctx: &egui::Context, state: &ComposerState, width: f32) -> f32 {
    let Some(error) = &state.file_error else {
        return 0.0;
    };
    let galley = ctx.fonts_mut(|f| {
        f.layout_job(crate::text::job(
            error,
            NOTE,
            Color32::WHITE,
            Some(file_error_wrap(width)),
        ))
    });
    4.0 + (4.0 + galley.rows.len() as f32 * NOTE.line_px()).max(NOTE_CLOSE)
}

/// How tall the draft may grow (`--lr-composer-cap`, composerHeight.ts
/// `capByPane`): half the conversation, at least `DRAFT_MIN_CAP`; it
/// scrolls from there.
pub fn draft_cap(page_height: f32) -> f32 {
    (page_height / 2.0).floor().max(DRAFT_MIN_CAP)
}

/// Whether the paperclip has something to offer.
fn attaches(input: &ComposerInput) -> bool {
    input.can_send_files || input.polls || input.schedules.is_some()
}

/// In a narrower pane, as beside a small stage, the draft gets the room of
/// the GIF and the send button: both are in the menu of the "+".
const NARROW: f32 = 340.0;

/// The draft's width in a pane `width` wide: the row less the buttons
/// beside it (attach, emoji, GIF, microphone, send; 34px and a 2px gap
/// each).
fn draft_width(state: &ComposerState, input: &ComposerInput, width: f32) -> f32 {
    let row = width - 32.0 - 12.0;
    if width < NARROW {
        // The "+" and the emoji.
        let buttons = 2 + usize::from(input.offers_voice(state));
        return row - buttons as f32 * 36.0;
    }
    let buttons = 2
        + usize::from(attaches(input))
        + usize::from(input.gifs)
        + usize::from(input.offers_voice(state));
    row - buttons as f32 * 36.0
}

/// The draft field's height (`field-sizing: content`): its lines at the
/// field's width and the padding, at least one line, at most `draft_cap`.
fn draft_height(
    ctx: &egui::Context,
    state: &ComposerState,
    input: &ComposerInput,
    width: f32,
) -> f32 {
    let wrap = draft_width(state, input, width) - 12.0;
    let look = input.names(&state.picked).of(&state.draft).look(ctx);
    let job = look.job(&Theme::of(ctx), DRAFT, wrap);
    let rows = ctx.fonts_mut(|f| f.layout_job(job)).rows.len().max(1);
    (rows as f32 * DRAFT.line_px() + 13.0).clamp(DRAFT_MIN, draft_cap(input.page_height))
}

/// Whether `caret` (in chars) is inside a ``` code block that is not
/// closed before it, read as the message markdown reads it: a backslash
/// outside a block escapes the next character (composerEnter.ts
/// `inOpenFence`).
pub(super) fn in_open_fence(text: &str, caret: usize) -> bool {
    let chars: Vec<char> = text.chars().take(caret).collect();
    let mut open = false;
    let mut i = 0;
    while i < chars.len() {
        if !open && chars[i] == '\\' {
            i += 2;
        } else if chars[i..].starts_with(&['`'; 3]) {
            open = !open;
            i += 3;
        } else {
            i += 1;
        }
    }
    open
}

/// The composer's height in a pane `width` wide (the list area gives way
/// to it).
pub fn height(
    ctx: &egui::Context,
    state: &ComposerState,
    input: &ComposerInput,
    width: f32,
) -> f32 {
    bare_height(ctx, state, input, width) + tray_size(ctx, state, input, width).0
}

/// How much of the tray there is, and how high it is in full: what else is
/// in the composer and the page's header leave it that much.
fn tray_size(
    ctx: &egui::Context,
    state: &ComposerState,
    input: &ComposerInput,
    width: f32,
) -> (f32, f32) {
    let shown = tray::shown(ctx, input.channel, state.tray.is_some());
    if shown <= 0.0 || !input.can_send {
        return (0.0, 0.0);
    }
    let rest = super::header::HEIGHT + bare_height(ctx, state, input, width);
    let full = tray::full(input.page_height, input.page_height - rest);
    (shown * full, full)
}

/// The composer's height without its tray.
fn bare_height(
    ctx: &egui::Context,
    state: &ComposerState,
    input: &ComposerInput,
    width: f32,
) -> f32 {
    if !input.can_send {
        return input.bottom + 43.5;
    }
    let mut field = 2.0 + ROW_PAD + draft_height(ctx, state, input, width);
    if dropping(ctx, input) {
        field += 10.0 + 19.5;
    }
    field += reply_height(ctx, state, input);
    if !state.files.is_empty() {
        field += 10.0 + chips_height(state.chip_rows);
    } else if state.gif.is_some() {
        field += 10.0 + chips_height(1);
    }
    field += suggest::list_height(suggestions_for(ctx, state, input).len(), input.page_height);
    let mut h = field + input.bottom;
    if input.unsent > 0 {
        h += 8.0 + 30.0;
    }
    h += state.asking().map_or(0.0, Question::height);
    if remaining(ctx, state, input) < 200 {
        h += 4.0 + 18.0;
    }
    h + file_error_height(ctx, state, width)
}

/// The height of the bar "Antwort an …", which folds open and shut.
fn reply_height(ctx: &egui::Context, state: &ComposerState, input: &ComposerInput) -> f32 {
    let height = if state.reply.is_some() { REPLY } else { 0.0 };
    crate::widgets::motion::list_shift(ctx, ("composer-reply", input.channel), height)
}

/// `validateContent` of a message's wire text: the field code, or `None`.
pub fn validate_content(wire: &str) -> Option<&'static str> {
    validate_text(wire, CONTENT_MAX)
}

/// [`validate_content`] of a text that may have `max` characters.
pub fn validate_text(wire: &str, max: i64) -> Option<&'static str> {
    let value = wire.replace("\r\n", "\n").replace('\r', "\n");
    let value = value.trim();
    if value.is_empty() {
        Some("required")
    } else if value.chars().count() as i64 > max {
        Some("too_long")
    } else if value
        .chars()
        .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}'))
    {
        Some("invalid")
    } else {
        None
    }
}

/// Why nothing can be written here: what holds it back, the roles that may,
/// or that a `preview` sends nothing.
pub(super) fn read_only_note(
    held: Option<&str>,
    only_roles: Option<&[String]>,
    preview: bool,
) -> String {
    match (held, only_roles) {
        (Some(held), _) => held.to_owned(),
        (None, Some(roles)) => texts::composer_only_roles(roles),
        (None, None) if preview => texts::composer_preview().to_owned(),
        (None, None) => texts::composer_read_only().to_owned(),
    }
}

fn command_context(input: &ComposerInput) -> CommandContext {
    CommandContext {
        gifs: input.gifs,
        polls: input.polls,
    }
}

/// What sending the draft does now.
fn plan(ctx: &egui::Context, state: &ComposerState, input: &ComposerInput) -> Plan {
    let wire = |text: &str| draft_to_wire(ctx, text, input.members, &state.picked);
    let attached = !state.files.is_empty() || state.gif.is_some();
    commands::plan(&state.draft, command_context(input), &wire, attached)
}

/// The characters left in what is sent, without its blank ends, as
/// `validate_text` counts; a command that sends nothing has them all.
fn chars_left(plan: &Plan) -> i64 {
    match plan {
        Plan::Send(wire) => CONTENT_MAX - wire.trim().replace("\r\n", "\n").chars().count() as i64,
        _ => CONTENT_MAX,
    }
}

fn remaining(ctx: &egui::Context, state: &ComposerState, input: &ComposerInput) -> i64 {
    chars_left(&plan(ctx, state, input))
}

/// The composer's text field in `channel`.
pub fn edit_id(channel: uuid::Uuid) -> egui::Id {
    egui::Id::unique(("gelabber-composer", channel))
}

/// What the shell's keys open here (GEL-210), as the composer's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Emoji,
    Gif,
    Attach,
}

fn tool_id() -> egui::Id {
    egui::Id::unique("gelabber-composer-tool")
}

/// Opens `tool` of the composer this frame draws; nothing without one.
pub fn open_tool(ctx: &egui::Context, tool: Tool) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(tool_id(), Some((frame, tool))));
}

fn tool_asked(ctx: &egui::Context) -> Option<Tool> {
    let asked = ctx.data_mut(|d| d.remove_temp::<Option<(u64, Tool)>>(tool_id()));
    let (frame, tool) = asked.flatten()?;
    (frame == ctx.cumulative_frame_nr()).then_some(tool)
}

/// A dialog or a menu is open: the keys are its.
pub(super) fn covered(ctx: &egui::Context) -> bool {
    crate::widgets::modal::any_open(ctx)
        || crate::screens::shell::dialog_open(ctx)
        || crate::screens::shell::overlays::is_open(ctx)
        || crate::widgets::popover::any_open(ctx)
}

/// GEL-483 (`forwardTypingToComposer`): whether the keys of this frame type
/// into the composer, which is not focused. Only while nothing has the
/// keyboard and no dialog, overlay or menu is open, and only when every key
/// types text (`typesText`) and reaches the composer untouched: a key that
/// the shell or a row used first stays theirs. While the window
/// follows push-to-talk (as the web's `pushToTalk` takes its key), that key
/// stays out, and nothing is typed while it is held: the composer taking
/// the keyboard would close the microphone mid-sentence.
fn takes_typing(ctx: &egui::Context) -> bool {
    if !crate::screens::voice::zoom::keyboard_free(ctx) || covered(ctx) {
        return false;
    }
    let following = crate::screens::voice::call_bar::following(ctx);
    if following.is_some_and(|f| f.down) {
        return false;
    }
    let ptt = following.and_then(|f| f.key);
    ctx.input(|i| typed_only(&i.raw.events, &i.events, i.modifiers, ptt))
}

/// Whether `events`, what is left of this frame's `raw` events, are only
/// whole characters typed (`typesText`): each key press with the text it
/// typed, one character that is not white space (Space keeps its meaning),
/// without Strg, Alt or ⌘, not held down and not the push-to-talk key
/// `ptt`. Nothing of them was taken, and there is no paste, copy or cut.
///
/// Alt Gr types: egui-winit reports it without modifiers (winit drops Strg
/// and Alt while right Alt is down on a layout with Alt Gr, and sends no
/// text with Strg held). The Super key is not seen on Linux and Windows
/// (egui knows it only as ⌘ on macOS), so Super with a letter types here,
/// unless the system takes it first.
///
/// An input method composes only in a field that asks for one (egui-winit
/// allows it while a widget wants text input), so with nothing focused the
/// first key arrives as plain text and is typed as it is; the input method
/// composes from the next key on, in the composer. An `Ime` event that
/// still comes in such a frame is not taken.
fn typed_only(
    raw: &[egui::Event],
    events: &[egui::Event],
    modifiers: egui::Modifiers,
    ptt: Option<crate::shortcuts::WindowKey>,
) -> bool {
    use egui::Event;
    let keys = |events: &[Event]| -> Vec<Event> {
        events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    Event::Key { .. }
                        | Event::Text(_)
                        | Event::Ime(_)
                        | Event::Paste(_)
                        | Event::Copy
                        | Event::Cut
                )
            })
            .cloned()
            .collect()
    };
    let raw = keys(raw);
    if raw != keys(events) {
        return false;
    }
    let types = |m: egui::Modifiers| !(m.alt || m.ctrl || m.command || m.mac_cmd);
    let one_char = |text: &str| {
        let mut chars = text.chars();
        matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_whitespace())
    };
    let mut typed = false;
    let mut events = raw.iter();
    while let Some(event) = events.next() {
        match event {
            Event::Key { pressed: false, .. } => {}
            Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } => {
                let held = crate::screens::voice::page::ptt_of(ptt, *key, *physical_key);
                if *repeat || held == Some(*key) || !types(*modifiers) {
                    return false;
                }
                match events.next() {
                    Some(Event::Text(text)) if one_char(text) => typed = true,
                    _ => return false,
                }
            }
            // A character without a key egui names.
            Event::Text(text) if one_char(text) && types(modifiers) => typed = true,
            _ => return false,
        }
    }
    typed
}

/// The hint in the empty field: the web's placeholder.
fn hint_text(input: &ComposerInput) -> String {
    match input.hint {
        Some(hint) => hint.to_owned(),
        None => texts::composer_message_to(&input.placeholder),
    }
}

/// Draws the composer at the bottom of `pane` (its `height()` tall).
pub fn show(
    ui: &mut Ui,
    pane: Rect,
    state: &mut ComposerState,
    input: &ComposerInput,
) -> Vec<ComposerAction> {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let mut actions = Vec::new();
    state.asked.take_if(|q| q.draft != state.draft);
    let h = height(ui.ctx(), state, input, pane.width());
    let area = Rect::from_min_max(pos2(pane.left(), pane.bottom() - h), pane.max);
    crate::gradient::paint_page(ui.painter(), area);
    if !input.can_send {
        let r = Rect::from_min_max(
            pos2(area.left() + 16.0, area.top()),
            pos2(area.right() - 16.0, area.bottom() - input.bottom),
        );
        ui.painter()
            .rect_filled(r, corner(theme.radius.sm), c.panel);
        crate::toasts::set_anchor(ui.ctx(), r);
        let note = read_only_note(input.held, input.only_roles, input.preview);
        Block::single(ui, &note, crate::text::UI.weight(400.0), c.muted)
            .paint(ui.painter(), pos2(r.left() + 14.0, r.top() + 12.0));
        // The web's note is text a screen reader reads.
        let read = ui.interact(
            r,
            egui::Id::unique(("gelabber-composer-read-only", input.channel)),
            Sense::hover(),
        );
        crate::widgets::announce(&read, egui::Role::Label, &note);
        if input.rules {
            let label = gelabber_i18n::servers::rules_label();
            let button = || Button::new(label).small();
            let width = button().natural_width(ui);
            let center = pos2(r.right() - 6.0 - width / 2.0, r.center().y);
            let at = Rect::from_center_size(center, vec2(width, 32.0));
            if ui.put(at, button()).clicked() {
                actions.push(ComposerAction::ShowRules);
            }
        }
        return actions;
    }
    let left = area.left() + 16.0;
    let right = area.right() - 16.0;
    let mut y = area.top();
    if input.unsent > 0 {
        let r = Rect::from_min_max(pos2(left, y), pos2(right, y + 30.0));
        ui.painter()
            .rect_filled(r, corner(theme.radius.xs), mix(c.panel, c.danger_bg, 0.1));
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(3.0, r.height())),
            0.0,
            c.danger_bg,
        );
        icons::paint(
            ui.painter(),
            Icon::Warning,
            pos2(r.left() + 10.0, r.center().y - 7.0),
            14.0,
            c.danger,
        );
        let label = texts::composer_unsent(input.unsent as u64);
        let style = crate::text::UI;
        Block::single(ui, &label, style, c.text)
            .paint(ui.painter(), pos2(r.left() + 32.0, r.top() + 6.0));
        let show = Block::single(
            ui,
            texts::composer_show_unsent(),
            style.weight(600.0),
            c.text,
        );
        let sr = Rect::from_min_size(
            pos2(r.right() - 10.0 - show.width(), r.top() + 6.0),
            show.size(),
        );
        show.paint(ui.painter(), sr.min);
        crate::widgets::link::underline(
            ui.painter(),
            style,
            sr.top(),
            sr.left(),
            sr.right(),
            c.text,
        );
        if ui
            .interact(
                sr,
                egui::Id::unique(("gelabber-unsent", input.channel)),
                Sense::click(),
            )
            .clicked()
        {
            actions.push(ComposerAction::ShowUnsent);
        }
        y += 38.0;
    }
    let edit_id = edit_id(input.channel);
    // The answer "Senden" or "Planen", with the time of a scheduled message.
    let mut confirmed = None;
    if let Some(question) = &mut state.asked {
        let answer = question.show(ui, pos2(left, y), right - left, edit_id.with("ask"));
        y += question.height();
        if let Some(answer) = answer {
            confirmed = (answer == Answer::Send).then_some(question.at);
            state.asked = None;
            state.focus = true;
            ui.ctx().request_repaint();
        }
    }
    let status_h = if remaining(ui.ctx(), state, input) < 200 {
        22.0
    } else {
        0.0
    };
    let file_h = file_error_height(ui.ctx(), state, pane.width());
    let field = Rect::from_min_max(
        pos2(left, y),
        pos2(right, area.bottom() - input.bottom - status_h - file_h),
    );
    let drop_target = dropping(ui.ctx(), input);
    let focused = ui.memory(|m| m.has_focus(edit_id));
    // Esc drops egui's focus before the frame runs; it was ours.
    let had_focus = focused || ui.memory(|m| m.had_focus_last_frame(edit_id));
    // Files copied in a file manager, before the field types their paths
    // (GEL-267); without any the paste goes on as before.
    let mut pasted = Vec::new();
    if had_focus && input.can_send_files {
        let paste = ui.input(|i| pastes(&i.events, i.modifiers, &mut state.chord_pasted));
        if paste {
            pasted = super::clipboard::copied_files(ui.ctx());
        }
        if !pasted.is_empty() {
            ui.input_mut(|i| {
                i.events
                    .retain(|e| !matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));
            });
        }
    }
    // `.ui-field-shell` (#561): the field tokens, its radius plus the row's
    // 4px padding so the buttons inside sit concentric, the flush ring.
    let f = theme.field;
    let radius = f.radius + 4.0;
    let border = if drop_target {
        c.accent
    } else {
        // The caret says where one writes; the field, the largest thing
        // on the page, says it quietly.
        mix(f.border, f.border_focus, 0.3)
    };
    let border = crate::widgets::eased(
        ui.ctx(),
        edit_id.with("border"),
        focused || drop_target,
        f.border,
        border,
    );
    ui.painter().rect(
        field,
        corner(radius),
        f.bg,
        crate::widgets::line(ui.ctx(), border),
        StrokeKind::Inside,
    );
    if focused != state.was_focused {
        state.ring = focused && !state.given_focus;
        state.was_focused = focused;
        state.given_focus = false;
    }
    if state.ring && !drop_target {
        crate::widgets::field_focus_ring(ui.painter(), field, radius, &theme, false);
    }
    // `anchor-name: --lr-composer` (the whole composer, the pane wide): the
    // toasts sit above it, 16px in from the pane's edge.
    crate::toasts::set_anchor(ui.ctx(), area);
    let mut fy = field.top() + 1.0;
    // What the field has grown for, at its top; filled by tray.rs.
    if input.recording() {
        state.tray = None;
    }
    state.tray_last = state.tray.or(state.tray_last);
    let (grown, full) = tray_size(ui.ctx(), state, input, pane.width());
    state.tray_place = state
        .tray_last
        .filter(|_| grown > 0.0)
        .map(|kind| tray::Place::new(kind, field, grown, full));
    fy += grown;
    if drop_target {
        let note = Block::single(
            ui,
            texts::composer_drop_hint(),
            crate::text::UI.weight(600.0),
            c.accent_text,
        );
        let at = pos2(field.left() + 1.0 + 14.0, fy + 10.0);
        note.paint(ui.painter(), at);
        // Tests find it; the web hides it from screen readers.
        ui.interact(
            Rect::from_min_size(at, note.size()),
            edit_id.with("drop"),
            Sense::hover(),
        )
        .widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Label, true, texts::composer_drop_hint())
        });
        fy += 10.0 + 19.5;
    }

    // The reply bar. While it folds shut it shows whom it was about.
    if state.reply.is_some() {
        state.reply_last.clone_from(&state.reply);
    }
    let reply_h = reply_height(ui.ctx(), state, input);
    if reply_h > 0.0
        && let Some(reply) = state.reply_last.clone()
    {
        let whole = Rect::from_min_size(
            pos2(field.left() + 11.0, fy),
            vec2(field.width() - 22.0, REPLY),
        );
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(whole));
        bar.shrink_clip_rect(whole.with_max_y(fy + reply_h));
        bar.multiply_opacity(reply_h / REPLY);
        if state.reply.is_none() {
            bar.disable();
        }
        let ui = &mut bar;
        let r = whole.with_min_y(fy + 8.0);
        ui.painter()
            .rect_filled(r, corner(theme.radius.sm), c.surface);
        icons::paint(
            ui.painter(),
            Icon::Reply,
            pos2(r.left() + 10.0, r.center().y - 7.0),
            14.0,
            c.muted,
        );
        let style = crate::text::UI.weight(400.0);
        let close = Rect::from_min_size(
            pos2(r.right() - 8.0 - 28.0, r.center().y - 14.0),
            Vec2::splat(28.0),
        );
        // "@ {name} benachrichtigen" (GEL-228), left of the ×; answering
        // oneself notifies nobody, so there is none.
        let mut text_right = close.left() - 8.0;
        if input.me != Some(reply.author_id) {
            let label = texts::composer_reply_notify(&reply.author_name);
            let sw = Rect::from_min_size(
                pos2(close.left() - 8.0 - 38.0, r.center().y - 11.0),
                vec2(38.0, 22.0),
            );
            let block = Block::single(
                ui,
                &label,
                style,
                if reply.notify { c.text } else { c.muted },
            );
            // Narrow, the switch stays and its name goes.
            let named = sw.left() - 6.0 - block.width() > r.left() + 32.0 + 120.0;
            let left = if named {
                sw.left() - 6.0 - block.width()
            } else {
                sw.left()
            };
            let row = Rect::from_min_max(pos2(left, r.top()), pos2(sw.right(), r.bottom()));
            let response = ui.interact(row, edit_id.with("reply-notify-row"), Sense::click());
            let mut notify = reply.notify;
            let switch = crate::screens::settings::controls::place(
                ui,
                egui::UiBuilder::new()
                    .max_rect(sw)
                    .id_salt(edit_id.with("reply-notify")),
                |ui| ui.add(crate::widgets::Switch::new(&mut notify)),
            );
            switch.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Switch, true, reply.notify, &label)
            });
            if response.clicked() && !switch.changed() {
                notify = !notify;
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if let Some(replying) = &mut state.reply {
                replying.notify = notify;
            }
            if named {
                block.paint(
                    ui.painter(),
                    pos2(left, r.center().y - block.height() / 2.0),
                );
            }
            text_right = left - 8.0;
        }
        // "Antwort an <b>{name}</b>": the name goes into the bold piece,
        // so a name cannot add tags.
        let mut rich = crate::text::Rich::new(style);
        for piece in gelabber_i18n::pieces(texts::composer_reply_to()) {
            rich = match piece.tag {
                Some(_) => rich.push(
                    &piece.text.replace("{name}", &reply.author_name),
                    style.weight(600.0),
                    c.text,
                ),
                None => rich.push(piece.text, style, c.muted),
            };
        }
        let text = rich.layout(ui);
        text.paint(
            &ui.painter()
                .with_clip_rect(Rect::from_min_max(r.min, pos2(text_right, r.bottom()))),
            pos2(r.left() + 32.0, r.center().y - style.line_px() / 2.0),
        );
        let resp = ui.interact(close, edit_id.with("reply-close"), Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(close, corner(theme.radius.xs), c.hover);
        }
        icons::paint_centered(
            ui.painter(),
            Icon::Close,
            close,
            14.0,
            if resp.hovered() { c.text } else { c.muted },
        );
        Tooltip::new(texts::composer_cancel_reply_label()).on_hover(&resp, Side::Above);
        if resp.clicked() {
            state.reply = None;
            state.focus = true;
        }
        fy += reply_h;
    }
    // Files to attach, in rows that wrap.
    if !state.files.is_empty() {
        let at = pos2(field.left() + 11.0, fy + 10.0);
        let AttachedChips {
            rows,
            remove,
            describe,
        } = attached_chips(ui, &state.files, at, field.width() - 22.0, edit_id);
        if let Some(i) = remove {
            state.files.remove(i);
            state.set_file_error(None);
        }
        if let Some(i) = describe {
            let file = &state.files[i];
            state.alt = Some(super::alt_text::AltDialog::composer(i, file));
        }
        if rows != state.chip_rows {
            // `height()` laid out the last frame's rows.
            state.chip_rows = rows;
            ui.ctx().request_repaint();
        }
        fy += 10.0 + chips_height(rows);
    } else if let Some(picked) = &state.gif {
        let top = pos2(field.left() + 11.0, fy + 10.0);
        if gif_chip(ui, input.images, picked, top, field.width() - 22.0, edit_id) {
            state.gif = None;
            state.set_file_error(None);
            state.focus = true;
        }
        fy += 10.0 + chips_height(1);
    }
    let mut submit = confirmed == Some(None);
    // The suggestions, inside the field above the row.
    let list = suggestions_for(ui.ctx(), state, input);
    if !list.is_empty() {
        let list_h = suggest::list_height(list.len(), input.page_height);
        // Inside the field's 1px border. Keys belong to the list while it
        // is open.
        let rect = Rect::from_min_size(
            pos2(field.left() + 1.0, fy),
            vec2(field.width() - 2.0, list_h),
        );
        fy += list_h;
        let took = state.list.show(
            ui,
            input.images,
            rect,
            f.bg,
            edit_id,
            &list,
            had_focus,
            &mut state.draft,
            &mut state.picked,
            input.me.unwrap_or_default(),
        );
        submit |= matches!(took, Some(Took::Run(_)));
        match took {
            Some(Took::Picked(caret) | Took::Run(caret)) => {
                state.focus = true;
                state.caret = Some(caret);
                actions.push(ComposerAction::Typing(state.draft.clone()));
            }
            Some(Took::Dismissed) => state.focus = true,
            Some(Took::AsksTime(typed)) => {
                state.time = Some(super::time_dialog::TimeDialog::new(typed));
            }
            None => {}
        }
    }

    // The row: attach, the draft, emoji, GIF, microphone, send; the buttons
    // at its foot (`align-items: flex-end`) while the draft grows.
    let draft_h = draft_height(ui.ctx(), state, input, pane.width());
    let row = Rect::from_min_size(
        pos2(field.left() + 1.0 + 5.0, fy + 5.0),
        vec2(field.width() - 12.0, draft_h),
    );
    let recorder = input.recorder.filter(|_| input.recording());
    if let Some(recorder) = recorder {
        match state.recorder.show(ui, row, edit_id, recorder) {
            Some(BarAction::Discard) => actions.push(ComposerAction::DiscardRecording),
            Some(BarAction::Send) => actions.push(ComposerAction::SendRecording(
                state.reply.take().map(Replying::sent),
            )),
            None => {}
        }
        return actions;
    }
    if state.recorder.close(ui.ctx(), edit_id) {
        state.focus = true;
    }
    let foot = row.bottom() - 34.0;
    let tool = tool_asked(ui.ctx());
    if tool == Some(Tool::Attach) && input.can_send_files {
        choose_files(ui.ctx(), state);
    }
    let blocked = |state: &ComposerState, plan: &Plan| match plan {
        _ if state.schedule.running() => true,
        Plan::Send(wire) => {
            chars_left(plan) < 0
                || (wire.trim().is_empty() && state.files.is_empty() && state.gif.is_none())
        }
        Plan::Incomplete => true,
        Plan::Gif(_)
        | Plan::Message(_)
        | Plan::Poll(_)
        | Plan::Replace { .. }
        | Plan::React(_)
        | Plan::Unknown => false,
    };
    // Why the GIF search does not open now.
    let no_gifs = (!state.files.is_empty()).then(texts::composer_gif_with_files);
    let narrow = pane.width() < NARROW;
    let mut x = row.left();
    if narrow || attaches(input) {
        let r = Rect::from_min_size(pos2(x, foot), Vec2::splat(34.0));
        let mut entries = Vec::new();
        if input.can_send_files {
            entries.push(Entry::new(Added::File));
        }
        if input.polls {
            entries.push(Entry::new(Added::Poll));
        }
        if narrow && input.gifs {
            entries.push(Entry {
                off: no_gifs.is_some(),
                why: no_gifs,
                ..Entry::new(Added::Gif)
            });
        }
        let planned = plan(ui.ctx(), state, input);
        let off = blocked(state, &planned);
        if input.schedules.is_some() {
            let gif = state.gif.is_some();
            entries.push(Entry {
                off: off || gif || !matches!(planned, Plan::Send(_)),
                why: gif.then(texts::schedule_no_gif),
                ..Entry::new(Added::Later)
            });
        }
        if narrow {
            entries.push(Entry {
                off,
                ..Entry::new(Added::Send)
            });
        }
        match attach_button(ui, state, &entries, narrow, r, edit_id.with("attach")) {
            Some(Added::File) => choose_files(ui.ctx(), state),
            Some(Added::Poll) => actions.push(ComposerAction::Poll(String::new())),
            Some(Added::Gif) => state.tray = Some(Tray::Gif),
            Some(Added::Later) => state.schedule.open(),
            Some(Added::Send) => submit = true,
            None => {}
        }
        x += 36.0;
    }
    let plus_rect = Rect::from_min_size(pos2(row.left(), foot), Vec2::splat(34.0));
    let mut rx = row.right();
    let send_rect = (!narrow).then(|| {
        let r = Rect::from_min_size(pos2(rx - 34.0, foot), Vec2::splat(34.0));
        rx -= 36.0;
        r
    });
    let voice_rect = input.offers_voice(state).then(|| {
        let r = Rect::from_min_size(pos2(rx - 34.0, foot), Vec2::splat(34.0));
        rx -= 36.0;
        r
    });
    let gif_rect = (!narrow && input.gifs).then(|| {
        let r = Rect::from_min_size(pos2(rx - 34.0, foot), Vec2::splat(34.0));
        rx -= 36.0;
        r
    });
    let emoji_rect = Rect::from_min_size(pos2(rx - 34.0, foot), Vec2::splat(34.0));
    rx -= 36.0;
    let text_rect = Rect::from_min_max(pos2(x, row.top()), pos2(rx, row.bottom()));

    // Keys before the field sees them: Enter sends (inside an open code
    // block it breaks the line), ↑ edits my last one, Esc drops the reply.
    let ctx = ui.ctx().clone();
    state.tray_keys = TrayKeys::default();
    if focused && state.typed_emoji().is_some() {
        // `:herz` filters the open emoji: Enter and Tab pick there.
        state.tray_keys = ui.input_mut(|i| TrayKeys {
            enter: (super::consume_plain(i, egui::Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
            .then_some(false),
            down: i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
        });
        if state.tray_keys.enter.is_some() || state.tray_keys.down {
            // egui read the key before the pass: the field keeps the
            // keyboard until the grid takes it.
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }
    if focused {
        let caret = egui::TextEdit::load_state(ui.ctx(), edit_id)
            .and_then(|s| s.cursor.char_range())
            .map_or(state.draft.chars().count(), |r| {
                r.primary.index.0.min(r.secondary.index.0)
            });
        if in_open_fence(&state.draft, caret) {
            // The field's own line break (Shift+Enter): at the caret, over
            // a selection, in order with what is typed in the same frame.
            ui.input_mut(|i| {
                for event in &mut i.events {
                    if let egui::Event::Key {
                        key: egui::Key::Enter,
                        modifiers,
                        ..
                    } = event
                        && modifiers.matches_exact(egui::Modifiers::NONE)
                    {
                        *modifiers = egui::Modifiers::SHIFT;
                    }
                }
            });
        } else if ui.input_mut(|i| super::consume_plain(i, egui::Key::Enter)) {
            submit = true;
        }
        if state.draft.is_empty() && ui.input_mut(|i| super::consume_plain(i, egui::Key::ArrowUp)) {
            actions.push(ComposerAction::EditLast);
        }
    }
    // The note first, the reply with the next Esc (GEL-8).
    // The open tray before both.
    let escapes = had_focus && state.tray.is_none();
    if escapes
        && state.file_error.is_some()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.set_file_error(None);
        state.focus = true;
    }
    if escapes
        && state.reply.is_some()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.reply = None;
        state.focus = true;
    }
    if !focused && takes_typing(ui.ctx()) {
        // Before the field runs: it types the letter in this same frame.
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    let before = state.draft.clone();
    if focused {
        super::format_bar::keys(ui.ctx(), edit_id, &mut state.draft);
    }
    let field_shown = ui
        .scope_builder(egui::UiBuilder::new().max_rect(text_rect), |ui| {
            egui::ScrollArea::vertical()
                .id_salt(edit_id.with("scroll"))
                .max_height(draft_h)
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    let field = DraftField {
                        id: edit_id,
                        style: DRAFT,
                        names: input.names(&state.picked),
                    };
                    field.show(ui, &mut state.draft, |edit| {
                        edit.frame(egui::Frame::NONE.inner_margin(egui::Margin {
                            left: 6,
                            right: 6,
                            top: 6,
                            bottom: 7,
                        }))
                        .desired_width(text_rect.width())
                        .desired_rows(1)
                        .min_size(vec2(text_rect.width(), 34.0))
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            egui::Key::Enter,
                        ))
                    })
                })
                .inner
        })
        .inner;
    super::field_menu::show(ui, &field_shown);
    let output = field_shown.output;
    // The web's textarea is labelled "Nachricht an #channel".
    let _ = output
        .response
        .response
        .clone()
        .accessible_name(texts::composer_message_to(&input.placeholder));
    if let Some(range) = output.cursor_range {
        let caret = (range.primary.index == range.secondary.index).then_some(range.primary.index.0);
        if caret != state.last_caret {
            state.list.reset();
        }
        state.last_caret = caret;
        state.kept_caret = Some(range.primary.index.0.max(range.secondary.index.0));
    } else if !output.response.has_focus() {
        state.last_caret = None;
    }
    if let Some(caret) = state.caret.take() {
        let mut s = output.state.clone();
        let cc = egui::text::CCursor::new(caret);
        s.cursor
            .set_char_range(Some(egui::text::CCursorRange::one(cc)));
        s.store(ui.ctx(), edit_id);
        state.last_caret = Some(caret);
        state.kept_caret = Some(caret);
    }
    if state.open_focus && !crate::widgets::modal::any_open(ui.ctx()) {
        state.open_focus = false;
        state.focus = true;
    }
    if std::mem::take(&mut state.focus) {
        state.given_focus = !focused;
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    super::format_bar::show(ui, edit_id, text_rect, &output, &mut state.draft);
    if state.draft != before {
        // The note was read; writing on moves past it.
        state.set_file_error(None);
        actions.push(ComposerAction::Typing(state.draft.clone()));
    }
    if output.response.lost_focus() {
        actions.push(ComposerAction::StopTyping);
    }
    if state.draft.is_empty() {
        // Cut with `…` where the field ends, like the web's placeholder.
        let hint = crate::screens::shell::common::line(
            ui,
            &hint_text(input),
            DRAFT,
            c.subtle,
            text_rect.width() - 12.0,
        );
        let clip = ui.painter().with_clip_rect(text_rect);
        hint.paint(&clip, pos2(text_rect.left() + 6.0, text_rect.top() + 6.0));
    }
    if output.response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
    }

    if composer_icon(
        ui,
        emoji_rect,
        Icon::Smile,
        texts::composer_insert_emoji(),
        edit_id.with("emoji"),
    ) || tool == Some(Tool::Emoji)
    {
        state.toggle(Tray::Emoji);
    }
    if let Some(place) = &mut state.tray_place {
        place.button = match state.tray_last {
            Some(Tray::Gif) => gif_rect.unwrap_or(plus_rect),
            _ => emoji_rect,
        };
    }
    if let Some(r) = gif_rect {
        let on = no_gifs.is_none();
        // Off, still in the focus order, so the reason can be read.
        let sense = if on {
            Sense::click()
        } else {
            Sense::focusable_noninteractive()
        };
        let resp = ui.interact(r, edit_id.with("gif"), sense);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, on, texts::composer_send_gif())
        });
        let lit = on && resp.hovered();
        if lit {
            ui.painter()
                .rect_filled(r, corner(theme.radius.sm), c.hover);
        }
        let label = Block::single(
            ui,
            "GIF",
            crate::text::TIME.weight(600.0),
            if lit {
                c.text
            } else if on {
                c.muted
            } else {
                c.muted.gamma_multiply(0.55)
            },
        );
        label.paint(ui.painter(), r.center() - label.size() / 2.0);
        if let Some(reason) = no_gifs {
            resp.ctx
                .accesskit_node_builder(resp.id, |node| node.set_description(reason));
            Tooltip::new(reason).on_hover_or_focus(&resp, Side::Above);
        } else {
            Tooltip::new(texts::composer_send_gif()).on_hover(&resp, Side::Above);
        }
        if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, 7.0, &theme);
        }
        if on && resp.clicked() {
            state.toggle(Tray::Gif);
        }
    }
    if tool == Some(Tool::Gif) && input.gifs && no_gifs.is_none() {
        state.toggle(Tray::Gif);
    }
    if let Some(r) = voice_rect
        && recorder_bar::record_button(ui, r, edit_id, input.in_call)
    {
        state.set_file_error(None);
        actions.push(ComposerAction::Record);
        actions.push(ComposerAction::StopTyping);
    }
    // Send: accent, or quiet while there is nothing to send.
    let planned = plan(&ctx, state, input);
    let off = blocked(state, &planned);
    let send = send_rect.map(|r| send_button(ui, r, edit_id.with("send"), off));
    let sent = send
        .as_ref()
        .is_some_and(|send| send.clicked() && !state.schedule.held());
    submit |= sent;
    // Only a message can wait, not what a command does.
    let message = match &planned {
        Plan::Send(text) if !off => Some(text),
        _ => None,
    };
    let picked = input.schedules.and_then(|now| {
        let off = message.is_none();
        match &send {
            Some(send) => super::schedule::controls(ui, state, send, off, now),
            None => super::schedule::from_menu(ui, state, plus_rect, off, now),
        }
    });
    let at = picked.or(confirmed.flatten());
    // What is sent is the draft after the field took this frame's typing:
    // a character typed in the same frame as Enter goes along.
    let submit = submit && !off && at.is_none();
    let reach = message
        .filter(|_| (submit || at.is_some()) && confirmed.is_none() && input.keywords)
        .and_then(|text| {
            let (people, audience) = (input.members, input.mentionable);
            // Who will be online when it goes out is not known.
            let online = input.online.filter(|_| at.is_none());
            mass_mention::reach(text, people, audience, input.me, online)
        });
    if let Some(reach) = reach {
        state.asked = Some(Question::new(state.draft.clone(), reach, at));
        if submit && !sent {
            // Enter asked: "Senden" shows that Enter answers.
            crate::widgets::set_keyboard_focus(ui.ctx(), true);
        }
        ui.ctx().request_repaint();
    } else if let (Some(text), Some(at)) = (message, at) {
        actions.push(super::schedule::start(state, text.clone(), at));
    } else if submit {
        // The GIF picker and the dialogs take the keyboard themselves.
        state.focus = !matches!(planned, Plan::Gif(_) | Plan::Message(_) | Plan::Poll(_));
        let action = match planned {
            Plan::Send(text) => {
                state.set_file_error(None);
                Some(ComposerAction::Send {
                    text,
                    reply: state.reply.take().map(Replying::sent),
                    files: std::mem::take(&mut state.files),
                    gif: state.gif.take().map(Box::new),
                })
            }
            Plan::Gif(search) => Some(ComposerAction::Gif(search)),
            Plan::Message(name) => Some(ComposerAction::Message(name)),
            Plan::Replace { find, by } => {
                actions.push(ComposerAction::Replace { find, by });
                None
            }
            Plan::React(emoji) => {
                actions.push(ComposerAction::React(emoji));
                None
            }
            Plan::Poll(question) => Some(ComposerAction::Poll(question)),
            // The text stays, and the list says why.
            Plan::Unknown | Plan::Incomplete => None,
        };
        if let Some(action) = action {
            actions.push(action);
            state.clear_draft();
            actions.push(ComposerAction::StopTyping);
        } else {
            state.list.reopen();
            ui.ctx().request_repaint();
        }
    }
    // "{n} Zeichen übrig" near the limit.
    if status_h > 0.0 {
        let left_chars = remaining(ui.ctx(), state, input);
        let (text, color) = if left_chars < 0 {
            (
                texts::composer_chars_over(left_chars.unsigned_abs()),
                c.danger,
            )
        } else {
            (
                texts::composer_chars_left(left_chars.unsigned_abs()),
                c.muted,
            )
        };
        let style = crate::text::META;
        let block = Block::single(ui, &text, style, color);
        let at = pos2(right - 6.0 - block.width(), field.bottom() + 4.0);
        block.paint(ui.painter(), at);
        // Over the limit the draft can go as message.txt (GEL-185).
        let command = commands::command_name(&state.draft).is_some();
        if left_chars < 0 && input.can_send_files && state.gif.is_none() && !command {
            let label = texts::composer_attach_as_text_file();
            let style = style.weight(600.0);
            let link = Block::single(ui, label, style, c.text);
            let r = Rect::from_min_size(pos2(at.x - 12.0 - link.width(), at.y), link.size());
            link.paint(ui.painter(), r.min);
            crate::widgets::link::underline(
                ui.painter(),
                style,
                r.top(),
                r.left(),
                r.right(),
                c.text,
            );
            let resp = ui.interact(r, edit_id.with("as-text-file"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
                crate::widgets::focus_ring(ui.painter(), r, 0.0, &theme);
            }
            if resp.clicked() {
                let file = files::text_file(&state.draft);
                let note = files::add_files(&mut state.files, vec![file], input.limits);
                // A file that does not fit leaves the draft as it is.
                if note.is_none() {
                    state.draft.clear();
                    state.picked.clear();
                    state.focus = true;
                    actions.push(ComposerAction::StopTyping);
                }
                state.set_file_error(note);
                // The composer's height follows with the next frame.
                ui.ctx().request_repaint();
            }
        }
    }
    // The files left out, under the status line (`role="alert"`), with a
    // × like the reply bar's. It goes by itself after `FILE_NOTE_SECS`.
    if let Some(error) = state.file_error.clone() {
        let top = field.bottom() + status_h + 4.0;
        let block = Block::wrapped(ui, &error, NOTE, c.danger, file_error_wrap(pane.width()));
        let at = pos2(left + 6.0, top + 4.0);
        block.paint(ui.painter(), at);
        ui.interact(
            Rect::from_min_size(at, block.size()),
            edit_id.with("file-error"),
            Sense::hover(),
        )
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &error));
        let close = Rect::from_min_size(pos2(right - NOTE_CLOSE, top), Vec2::splat(NOTE_CLOSE));
        let resp = ui.interact(close, edit_id.with("file-error-close"), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                texts::composer_dismiss_file_error(),
            )
        });
        if resp.hovered() {
            ui.painter()
                .rect_filled(close, corner(theme.radius.xs), c.hover);
        }
        icons::paint_centered(
            ui.painter(),
            Icon::Close,
            close,
            14.0,
            if resp.hovered() { c.text } else { c.muted },
        );
        if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), close, 5.0, &theme);
        }
        Tooltip::new(texts::composer_dismiss_file_error()).on_hover(&resp, Side::Above);
        let note = Rect::from_min_max(
            pos2(left, top),
            pos2(right, close.bottom().max(at.y + block.size().y)),
        );
        let now = ui.input(|i| i.time);
        if resp.clicked() {
            state.set_file_error(None);
            state.focus = true;
        } else if ui.rect_contains_pointer(note) || resp.has_focus() {
            // Held: the time starts over once the pointer and focus go.
            state.file_error_since = Some(now);
        } else {
            let since = *state.file_error_since.get_or_insert(now);
            let left_secs = FILE_NOTE_SECS - (now - since);
            if left_secs <= 0.0 {
                state.set_file_error(None);
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(left_secs));
            }
        }
    }
    let mut sources = Vec::new();
    // Files picked with the paperclip.
    let picked = state.chosen.as_ref().and_then(|slot| slot.lock().take());
    if let Some(paths) = picked {
        state.chosen = None;
        sources.extend(paths.into_iter().map(files::Source::Path));
        state.focus = true;
    }
    // Files dropped on the window attach like the paperclip.
    if takes_files(ui.ctx(), input) {
        for file in ui.input(|i| i.raw.dropped_files.clone()) {
            sources.push(files::Source::Path(file.path().to_path_buf()));
            state.focus = true;
        }
    }
    sources.extend(pasted.into_iter().map(files::Source::Path));
    if input.can_send_files {
        // A picture pasted into the draft (`pastedFiles`).
        if had_focus {
            ui.input(|i| {
                for e in &i.events {
                    if let egui::Event::PasteImage(image) = e {
                        sources.push(files::Source::Pasted(image.clone()));
                    }
                }
            });
        }
    }
    if state.gif.is_some() && !sources.is_empty() {
        sources.clear();
        state.set_file_error(Some(texts::composer_files_with_gif().to_owned()));
    }
    // Read (and a picture encoded) on a worker: a large file must not stop
    // the window, and one over the limit is not read at all.
    if !sources.is_empty() {
        state.loading.push(files::load(
            ui.ctx(),
            sources,
            chrono::Utc::now(),
            input.limits,
        ));
    }
    while let Some(done) = state.loading.first().and_then(|l| l.lock().take()) {
        state.loading.remove(0);
        let (next, mut notes) = done;
        // Attached while the files were being read.
        if state.gif.is_some() {
            notes = vec![texts::composer_files_with_gif().to_owned()];
        } else if let Some(note) = files::add_files(&mut state.files, next, input.limits) {
            notes.push(note);
        }
        state.set_file_error((!notes.is_empty()).then(|| notes.join(" ")));
        // Its time starts with the next frame.
        ui.ctx().request_repaint();
    }
    actions
}

/// Whether `events` paste: a paste event, or Strg+V (⌘V, on Windows also
/// Shift+Insert) let go without one. egui-winit swallows the chord's press
/// and sends nothing for it when the clipboard holds neither text nor a
/// picture, as when Windows Explorer copied files. `chord_pasted` keeps a
/// paste made with the chord until its key is let go, so it is not read
/// twice; one from the field's menu does not count.
fn pastes(events: &[egui::Event], modifiers: egui::Modifiers, chord_pasted: &mut bool) -> bool {
    use egui::{Event, Key};
    let mut pastes = false;
    for event in events {
        match event {
            Event::Paste(_) | Event::PasteImage(_) => {
                pastes = true;
                *chord_pasted |= modifiers.command || modifiers.shift;
            }
            Event::Key {
                key: key @ (Key::V | Key::Insert),
                pressed: false,
                modifiers,
                ..
            } => {
                let chord = match key {
                    Key::V => modifiers.command_only(),
                    _ => cfg!(windows) && modifiers.shift_only(),
                };
                pastes |= chord && !*chord_pasted;
                *chord_pasted = false;
            }
            _ => {}
        }
    }
    pastes
}

/// The GIF that goes with the text, as a chip at `min` at most `width`
/// wide; whether its × was clicked.
fn gif_chip(
    ui: &mut Ui,
    images: &Images,
    picked: &PickedGif,
    min: egui::Pos2,
    width: f32,
    id: egui::Id,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let label = super::gif::label(&picked.gif);
    let name = Block::single(ui, &label, crate::text::UI.weight(600.0), c.text);
    let w = (8.0 + 40.0 + 10.0 + name.width() + 4.0 + 26.0 + 12.0)
        .min(300.0)
        .min(width);
    let r = Rect::from_min_size(min, vec2(w, 56.0));
    ui.painter()
        .rect_filled(r, corner(Theme::of(ui.ctx()).radius.sm), c.surface);
    let thumb = Rect::from_min_size(r.min + Vec2::splat(8.0), Vec2::splat(40.0));
    let playing = crate::theme::motion::autoplay(ui.ctx());
    super::gif::paint_picture(ui, images, &picked.gif, thumb, 5.0, playing, Color32::WHITE);
    let close = Rect::from_min_size(
        pos2(r.right() - 12.0 - 26.0, r.center().y - 13.0),
        Vec2::splat(26.0),
    );
    name.paint(
        &ui.painter()
            .with_clip_rect(r.with_max_x(close.left() - 4.0)),
        pos2(thumb.right() + 10.0, r.center().y - name.height() / 2.0),
    );
    let resp = ui.interact(close, id.with("remove-gif"), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Button,
            true,
            texts::composer_remove_file_label(&label),
        )
    });
    if resp.hovered() {
        ui.painter().circle_filled(close.center(), 13.0, c.hover);
    }
    icons::paint_centered(
        ui.painter(),
        Icon::Close,
        close,
        14.0,
        if resp.hovered() { c.text } else { c.muted },
    );
    Tooltip::new(texts::composer_remove_gif()).on_hover(&resp, Side::Above);
    resp.clicked()
}

/// The side of a chip's thumbnail or type icon.
const THUMB: f32 = 40.0;

/// A file to attach's thumbnail in `tile`, or the icon of its type on a
/// quiet tile (GEL-267).
fn paint_thumb(ui: &Ui, file: &OutgoingFile, tile: Rect) {
    let c = Theme::of(ui.ctx()).c;
    match super::thumbs::thumb(ui.ctx(), file) {
        super::thumbs::Thumb::Picture(texture) => {
            let uv = crate::images::cover_uv(texture.resolution_vec2(), tile.size());
            ui.painter().add(
                egui::epaint::RectShape::filled(
                    tile,
                    corner(Theme::of(ui.ctx()).radius.xs),
                    Color32::WHITE,
                )
                .with_texture(texture.id(), uv),
            );
        }
        super::thumbs::Thumb::Pending => {
            ui.painter()
                .rect_filled(tile, corner(Theme::of(ui.ctx()).radius.xs), c.hover);
        }
        super::thumbs::Thumb::Icon(icon) => {
            ui.painter()
                .rect_filled(tile, corner(Theme::of(ui.ctx()).radius.xs), c.hover);
            icons::paint_centered(ui.painter(), icon, tile, 18.0, c.muted);
        }
    }
}

/// A round button of an attached file's chip; whether it was clicked.
pub(super) fn chip_button(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    tooltip: &str,
    id: egui::Id,
) -> bool {
    let c = Theme::of(ui.ctx()).c;
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), 13.0, c.hover);
    }
    let color = if resp.hovered() { c.text } else { c.muted };
    icons::paint_centered(ui.painter(), icon, rect, 14.0, color);
    Tooltip::new(tooltip).on_hover(&resp, Side::Above);
    resp.clicked()
}

/// What [`attached_chips`] drew and what was pressed, by the file's index.
pub(super) struct AttachedChips {
    pub rows: usize,
    pub remove: Option<usize>,
    pub describe: Option<usize>,
}

/// The files to attach as chips in rows from `at`, `width` wide, each with
/// its buttons to edit and remove it.
pub(super) fn attached_chips(
    ui: &Ui,
    files: &[OutgoingFile],
    at: egui::Pos2,
    width: f32,
    id: egui::Id,
) -> AttachedChips {
    let c = Theme::of(ui.ctx()).c;
    let (mut x, mut top) = (at.x, at.y);
    let mut out = AttachedChips {
        rows: 1,
        remove: None,
        describe: None,
    };
    for (i, file) in files.iter().enumerate() {
        let name = Block::single(ui, &file.filename, crate::text::UI.weight(600.0), c.text);
        let mut note = format_size(file.data.len() as i64);
        if file.spoiler {
            note = format!("{note}, {}", texts::attachment_spoiler());
        }
        let size = Block::single(ui, &note, crate::text::TIME, c.muted);
        let w = (8.0
            + THUMB
            + 10.0
            + name.width().max(size.width())
            + 10.0
            + 2.0 * (4.0 + 26.0)
            + 12.0)
            .min(260.0)
            .min(width);
        if x > at.x && x + w > at.x + width {
            x = at.x;
            top += 56.0 + 8.0;
            out.rows += 1;
        }
        let r = Rect::from_min_size(pos2(x, top), vec2(w, 56.0));
        ui.painter()
            .rect_filled(r, corner(Theme::of(ui.ctx()).radius.sm), c.surface);
        let close = Rect::from_min_size(
            pos2(r.right() - 12.0 - 26.0, r.center().y - 13.0),
            Vec2::splat(26.0),
        );
        let edit = close.translate(vec2(-26.0 - 4.0, 0.0));
        let tile = Rect::from_min_size(r.min + Vec2::splat(8.0), Vec2::splat(THUMB));
        paint_thumb(ui, file, tile);
        let clip = ui.painter().with_clip_rect(r.with_max_x(edit.left() - 4.0));
        let text = tile.right() + 10.0;
        name.paint(&clip, pos2(text, r.top() + 8.0));
        size.paint(&clip, pos2(text, r.top() + 8.0 + 19.5));
        let label = texts::composer_edit_file_label(&file.filename);
        let tip = texts::composer_edit_file();
        if chip_button(ui, edit, Icon::Pencil, &label, tip, id.with(("edit", i))) {
            out.describe = Some(i);
        }
        let label = texts::composer_remove_file();
        if chip_button(ui, close, Icon::Close, label, label, id.with(("remove", i))) {
            out.remove = Some(i);
        }
        x += w + 8.0;
    }
    out
}

/// The chips' height in `rows` rows, 8 apart.
pub(super) fn chips_height(rows: usize) -> f32 {
    let rows = rows.max(1) as f32;
    rows * 56.0 + (rows - 1.0) * 8.0
}

/// What the paperclip's menu, or the "+" of a narrow pane, puts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Added {
    File,
    Poll,
    Gif,
    Later,
    Send,
}

/// A row of that menu.
struct Entry {
    what: Added,
    off: bool,
    /// Why it is off, in a line under it.
    why: Option<&'static str>,
}

impl Entry {
    fn new(what: Added) -> Self {
        Self {
            what,
            off: false,
            why: None,
        }
    }

    fn look(&self) -> RowLook<'static> {
        let (icon, label) = match self.what {
            Added::File => (Icon::Paperclip, polls::attach_file()),
            Added::Poll => (Icon::Poll, polls::poll()),
            Added::Gif => (Icon::Image, texts::composer_send_gif()),
            Added::Later => (Icon::Clock, texts::schedule_open()),
            Added::Send => (Icon::Send, texts::composer_send()),
        };
        RowLook {
            label,
            icon: Some(icon),
            hint: self.why,
            disabled: self.off,
            ..RowLook::default()
        }
    }
}

/// The paperclip (`AttachPicker`), or the "+" of a narrow pane: a menu with
/// `entries`, or for a file alone the file dialog at once. Returns what was
/// picked.
fn attach_button(
    ui: &mut Ui,
    state: &mut ComposerState,
    entries: &[Entry],
    narrow: bool,
    rect: Rect,
    id: egui::Id,
) -> Option<Added> {
    let menu = narrow || entries.iter().any(|e| e.what != Added::File);
    let (icon, label) = match (narrow, menu) {
        (true, _) => (Icon::Plus, texts::composer_more()),
        (false, true) => (Icon::Paperclip, polls::attach()),
        (false, false) => (Icon::Paperclip, texts::composer_attach_file()),
    };
    let clicked = composer_icon(ui, rect, icon, label, id);
    if !menu {
        state.attach_open = false;
        return clicked.then_some(Added::File);
    }
    if clicked {
        state.attach_open = !state.attach_open;
    }
    if !state.attach_open {
        return None;
    }
    let on: Vec<usize> = (0..entries.len()).filter(|i| !entries[*i].off).collect();
    row_menu::walk(ui, 0, &on);
    let mut picked = None;
    let popover = Popover::new(id, rect).above().show(ui.ctx(), |ui| {
        let name = ui.interact(ui.max_rect(), id.with("menu"), Sense::hover());
        crate::widgets::announce(&name, egui::Role::Menu, label);
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, entry) in entries.iter().enumerate() {
            let row = row_menu::row(ui, row_menu::item_id(0, i), entry.look(), ATTACH_ROW);
            if row.clicked() && !entry.off {
                picked = Some(entry.what);
            }
        }
    });
    let escaped = popover.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape));
    state.attach_open = popover.is_some() && picked.is_none();
    if escaped || matches!(picked, Some(Added::File | Added::Send)) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if picked == Some(Added::Poll) {
        crate::widgets::opener::opened_from(ui.ctx(), id);
    }
    picked
}

/// The arrow that sends: the accent's, or quiet while there is nothing to
/// send (`off`).
fn send_button(ui: &Ui, send_rect: Rect, id: egui::Id, off: bool) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let resp = ui.interact(
        send_rect,
        id,
        if off { Sense::hover() } else { Sense::click() },
    );
    if off {
        icons::paint_centered(
            ui.painter(),
            Icon::Send,
            send_rect,
            17.0,
            c.muted.gamma_multiply(0.55),
        );
    } else {
        let pressed = resp.is_pointer_button_down_on();
        let fill = if resp.hovered() {
            theme
                .accent_fill()
                .map(|c| crate::theme::brightness(c, 1.08))
        } else {
            theme.accent_fill()
        };
        let r = if pressed {
            Rect::from_center_size(send_rect.center(), send_rect.size() * 0.97)
        } else {
            send_rect
        };
        fill.paint(ui.painter(), r, corner(theme.radius.sm), Stroke::NONE);
        icons::paint_centered(ui.painter(), Icon::Send, r, 17.0, c.accent_ink);
        if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
            crate::widgets::focus_ring_edge(ui.painter(), r, 7.0, &theme);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, !off, texts::composer_send())
    });
    Tooltip::new(texts::composer_send()).on_hover(&resp, Side::Above);
    resp
}

/// The file dialog, once at a time.
fn choose_files(ctx: &egui::Context, state: &mut ComposerState) {
    if state.chosen.is_none() {
        state.chosen = Some(crate::platform::files::pick_many(
            ctx,
            texts::composer_attach_file(),
        ));
    }
}

pub(super) fn composer_icon(ui: &Ui, rect: Rect, icon: Icon, label: &str, id: egui::Id) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let fill = crate::widgets::eased(
        ui.ctx(),
        id.with("fill"),
        resp.hovered(),
        Color32::TRANSPARENT,
        c.hover,
    );
    ui.painter()
        .rect_filled(rect, corner(theme.radius.sm), fill);
    icons::paint_centered(
        ui.painter(),
        icon,
        rect,
        18.0,
        if resp.hovered() { c.text } else { c.muted },
    );
    // Inside the composer's frame: a ring along the button's edge (#561).
    if resp.has_focus() && crate::widgets::keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_edge(ui.painter(), rect, 7.0, &theme);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if !crate::widgets::popover::open_at(ui.ctx(), rect) {
        Tooltip::new(label).on_hover(&resp, Side::Above);
    }
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::super::gif::tests::picked;
    use super::*;
    use crate::screens::shell::overlays::shortcut_sheet::{Row, keys_of};
    use egui_kittest::kittest::{NodeT as _, Queryable as _};

    fn composer<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        members: &'a [Member],
    ) -> egui_kittest::Harness<'a> {
        composer_with(state, members, true)
    }

    fn composer_with<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        members: &'a [Member],
        can_send_files: bool,
    ) -> egui_kittest::Harness<'a> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let input = ComposerInput {
                    channel: Uuid::nil(),
                    placeholder: "#allgemein".into(),
                    hint: None,
                    bottom: BOTTOM,
                    can_send: true,
                    only_roles: None,
                    held: None,
                    rules: false,
                    preview: false,
                    can_send_files,
                    polls: false,
                    gifs: false,
                    images: crate::images::tests::none(),
                    members,
                    me: None,
                    keywords: false,
                    online: None,
                    unsent: 0,
                    mentionable: members,
                    page_height: 400.0,
                    limits: Default::default(),
                    schedules: None,
                    recorder: None,
                    in_call: false,
                };
                let pane = ui.max_rect();
                let _ = show(ui, pane, &mut state.borrow_mut(), &input);
            })
    }

    /// The composer with the GIF button or without.
    fn composer_gifs(
        state: &std::cell::RefCell<ComposerState>,
        gifs: bool,
    ) -> egui_kittest::Harness<'_> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .with_step_dt(1.0 / 60.0)
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let input = ComposerInput {
                    gifs,
                    ..input_for(&[], 400.0)
                };
                let pane = ui.max_rect();
                let _ = show(ui, pane, &mut state.borrow_mut(), &input);
            })
    }

    /// Where the server has no GIFs there is no button for them; the one
    /// there opens the tray, and closes it again.
    #[test]
    fn the_gif_button_is_there_only_where_there_are_gifs() {
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer_gifs(&state, true);
        harness.run_steps(2);
        let press = |harness: &mut egui_kittest::Harness<'_>| {
            let gif = harness.get_by_role_and_label(egui::accesskit::Role::Button, "GIF senden");
            assert!(!gif.accesskit_node().is_disabled());
            gif.click();
            harness.run_steps(2);
        };
        press(&mut harness);
        assert_eq!(state.borrow().tray, Some(Tray::Gif));
        press(&mut harness);
        assert_eq!(state.borrow().tray, None);
        drop(harness);

        let mut harness = composer_gifs(&state, false);
        harness.run_steps(2);
        assert!(harness.query_by_label("GIF senden").is_none());
    }

    /// The field grows for its tray and shrinks again, and moves on the way.
    #[test]
    fn the_field_grows_for_the_tray() {
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer_gifs(&state, true);
        harness.run_steps(2);
        let now = |harness: &egui_kittest::Harness<'_>| {
            height(&harness.ctx, &state.borrow(), &input_for(&[], 400.0), 800.0)
        };
        let shut = now(&harness);
        state.borrow_mut().tray = Some(Tray::Emoji);
        harness.step();
        harness.step();
        let growing = now(&harness);
        harness.run_steps(30);
        let open = now(&harness);
        assert!(shut < growing && growing < open, "{shut} {growing} {open}");
        assert!(open - shut >= 200.0);
        state.borrow_mut().tray = None;
        harness.step();
        harness.step();
        let shrinking = now(&harness);
        assert!(shut < shrinking && shrinking < open);
        harness.run_steps(30);
        assert_eq!(now(&harness), shut);
    }

    /// With reduced motion the tray is there in the first frame.
    #[test]
    fn without_motion_the_tray_is_there_at_once() {
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer_gifs(&state, true);
        {
            use crate::screens::settings::prefs::{self, Motion};
            prefs::update(&harness.ctx, |p| p.motion = Motion::Reduce);
        }
        harness.run_steps(2);
        let now = |harness: &egui_kittest::Harness<'_>| {
            height(&harness.ctx, &state.borrow(), &input_for(&[], 400.0), 800.0)
        };
        state.borrow_mut().tray = Some(Tray::Emoji);
        harness.step();
        let first = now(&harness);
        harness.run_steps(30);
        assert_eq!(first, now(&harness));
    }

    /// Beside a small stage the draft gets the room of the GIF and the send
    /// button: the "+" has both, and what it has works as the buttons do.
    #[test]
    fn a_narrow_pane_has_the_gif_and_the_arrow_in_its_plus() {
        let state = std::cell::RefCell::new(ComposerState::default());
        let sent = std::cell::Cell::new(0);
        let run = |width: f32| {
            let (state, sent) = (&state, &sent);
            // The harness keeps 8 px free around the pane.
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(width + 16.0, 400.0))
                .build_ui(move |ui| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                    let input = ComposerInput {
                        gifs: true,
                        can_send_files: true,
                        schedules: Some(chrono::Utc::now()),
                        ..input_for(&[], 400.0)
                    };
                    let pane = ui.max_rect();
                    let actions = show(ui, pane, &mut state.borrow_mut(), &input);
                    let send = |a: &&ComposerAction| matches!(a, ComposerAction::Send { .. });
                    sent.set(sent.get() + actions.iter().filter(send).count());
                });
            harness.run_steps(3);
            harness
        };
        let wide = run(NARROW);
        assert!(wide.query_by_label("Mehr").is_none());
        wide.get_by_label("Senden");
        drop(wide);

        let mut h = run(320.0);
        for gone in ["Senden", "GIF senden", "Planen…"] {
            assert!(h.query_by_label(gone).is_none(), "{gone}");
        }
        let pick = |h: &mut egui_kittest::Harness<'_>, entry: &str| {
            h.get_by_label("Mehr").click();
            h.run_steps(3);
            h.get_by_label(entry).click();
            h.run_steps(3);
        };
        pick(&mut h, "GIF senden");
        assert!(state.borrow().tray == Some(Tray::Gif));
        state.borrow_mut().tray = None;
        h.run_steps(2);
        // Nothing to send yet.
        h.get_by_label("Mehr").click();
        h.run_steps(3);
        assert!(h.get_by_label("Senden").accesskit_node().is_disabled());
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        state.borrow_mut().draft = "Hallo".into();
        h.run_steps(2);
        pick(&mut h, "Planen…");
        h.get_by_label("Datum und Uhrzeit wählen…");
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        assert_eq!(sent.get(), 0);
        pick(&mut h, "Senden");
        assert_eq!(sent.get(), 1);
        assert_eq!(state.borrow().draft, "");
    }

    /// GEL-210: the shell's keys open what the buttons open, and nothing
    /// where the button is off or missing.
    #[test]
    fn the_shells_keys_open_the_composers_tools() {
        use crate::platform::files::{Choosers, set_choosers};
        // Whether the picker, the GIF search and the file dialog are open.
        let opened = |tool, gifs, can_send_files| {
            let state = std::cell::RefCell::new(ComposerState::default());
            let mut asked = Some(tool);
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(800.0, 400.0))
                .build_ui(|ui| {
                    crate::fonts::install(ui.ctx());
                    crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                    // No dialog of the system in a test.
                    set_choosers(
                        ui.ctx(),
                        Choosers {
                            portal: false,
                            native: false,
                            osascript: "gelabber-test-no-osascript".into(),
                            zenity: "gelabber-test-no-zenity".into(),
                            kdialog: "gelabber-test-no-kdialog".into(),
                            ..Choosers::default()
                        },
                    );
                    if let Some(tool) = asked.take() {
                        open_tool(ui.ctx(), tool);
                    }
                    let input = ComposerInput {
                        gifs,
                        can_send_files,
                        ..input_for(&[], 400.0)
                    };
                    let pane = ui.max_rect();
                    let _ = show(ui, pane, &mut state.borrow_mut(), &input);
                });
            harness.run_steps(2);
            drop(harness);
            let state = state.into_inner();
            (state.tray, state.chosen.is_some())
        };
        assert_eq!(opened(Tool::Emoji, true, true), (Some(Tray::Emoji), false));
        assert_eq!(opened(Tool::Gif, true, true), (Some(Tray::Gif), false));
        assert_eq!(opened(Tool::Attach, true, true), (None, true));
        assert_eq!(opened(Tool::Gif, false, true), (None, false));
        assert_eq!(opened(Tool::Attach, true, false), (None, false));
    }

    /// GEL-351: a message takes files or a GIF, and each side says so.
    #[test]
    fn files_and_a_gif_do_not_go_together() {
        let state = std::cell::RefCell::new(ComposerState {
            files: vec![files::text_file("Liste")],
            ..Default::default()
        });
        let mut harness = composer_gifs(&state, true);
        harness.run_steps(2);
        let gif = harness.get_by_role_and_label(egui::accesskit::Role::Button, "GIF senden");
        assert!(gif.accesskit_node().is_disabled());
        assert_eq!(
            gif.accesskit_node().description().as_deref(),
            Some("Entferne zuerst die Dateien.")
        );
        gif.click();
        harness.run_steps(2);
        assert_eq!(state.borrow().tray, None);
        drop(harness);

        let dir = temp_dir("gif-and-files");
        let path = dir.join("liste.txt");
        std::fs::write(&path, "Liste").expect("write");
        let state = std::cell::RefCell::new(ComposerState {
            gif: Some(picked()),
            ..Default::default()
        });
        let mut harness = composer_gifs(&state, true);
        harness
            .input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(path)));
        harness.run_steps(2);
        let _ = std::fs::remove_dir_all(&dir);
        let state = state.borrow();
        assert!(state.files.is_empty() && state.loading.is_empty());
        assert!(state.gif.is_some());
        assert_eq!(
            state.file_error.as_deref(),
            Some("Entferne zuerst das GIF.")
        );
    }

    /// "Bearbeiten" on an unsent message never loses what is attached.
    #[test]
    fn a_message_comes_back_only_where_its_gif_or_files_have_room() {
        let file = || vec![files::text_file("Liste")];
        let mut state = ComposerState {
            draft: "Neu".into(),
            ..Default::default()
        };
        let limits = AttachmentLimits::default();
        let row = |files, gif| PendingMessage {
            files,
            gif,
            ..PendingMessage::new(Uuid::nil(), String::new(), chrono::Utc::now())
        };
        assert!(state.take_back("Alt".into(), row(Vec::new(), Some(picked())), limits));
        assert_eq!(state.draft, "Neu\nAlt");
        assert_eq!(state.gif, Some(picked()));
        for (files, gif) in [(file(), None), (Vec::new(), Some(picked()))] {
            assert!(!state.take_back("Noch eins".into(), row(files, gif), limits));
            assert_eq!(state.draft, "Neu\nAlt");
            assert!(state.file_error.is_some());
        }
        // Text alone has room beside the GIF, which stays.
        assert!(state.take_back("Mehr".into(), row(Vec::new(), None), limits));
        assert_eq!(state.gif, Some(picked()));
        let mut state = ComposerState {
            files: file(),
            ..Default::default()
        };
        assert!(!state.take_back(String::new(), row(Vec::new(), Some(picked())), limits));
        assert!(state.take_back(String::new(), row(file(), None), limits));
        assert_eq!(state.files.len(), 2);
        // GEL-307: more than one message takes; the files here stay alone.
        let nine = vec![files::text_file("Liste"); 9];
        assert!(!state.take_back("Alt".into(), row(nine.clone(), None), limits));
        assert_eq!((state.files.len(), state.draft.as_str()), (2, ""));
        assert_eq!(
            state.file_error.as_deref(),
            Some("Sende oder entferne zuerst, was hier angehängt ist.")
        );
        let small = AttachmentLimits {
            file: 10,
            message: 12,
        };
        assert!(!state.take_back(String::new(), row(file(), None), small));
        state.files.clear();
        assert!(state.take_back(String::new(), row(nine, None), limits));
    }

    /// GEL-307: the reply comes back with its switch and is checked, unless
    /// another message is answered meanwhile.
    #[test]
    fn a_message_comes_back_with_its_reply() {
        let answering = |n: u128, name: &str| Replying {
            id: Uuid::from_u128(n),
            author_id: Uuid::from_u128(n + 100),
            author_name: name.into(),
            notify: false,
        };
        let row = PendingMessage {
            reply: Some(answering(1, "Jonas").sent()),
            ..PendingMessage::new(Uuid::nil(), String::new(), chrono::Utc::now())
        };
        let limits = AttachmentLimits::default();
        let mut state = ComposerState::default();
        assert!(state.take_back("Alt".into(), row.clone(), limits));
        assert_eq!(state.reply, Some(answering(1, "Jonas")));
        assert_eq!(
            state.reply_check.as_ref().map(|c| c.message),
            Some(Uuid::from_u128(1))
        );
        state.reply = Some(answering(2, "Kai"));
        assert!(state.take_back("Alt".into(), row, limits));
        assert_eq!(state.reply, Some(answering(2, "Kai")));
    }

    /// GEL-85: what reads like a command comes back as text.
    #[test]
    fn a_message_that_reads_like_a_command_comes_back_as_text() {
        let row = PendingMessage::new(Uuid::nil(), String::new(), chrono::Utc::now());
        let mut state = ComposerState::default();
        assert!(state.take_back("/me winkt".into(), row, AttachmentLimits::default()));
        assert_eq!(state.draft, "//me winkt");
    }

    /// Steps until the files being read are in.
    fn loaded(harness: &mut egui_kittest::Harness<'_>, state: &std::cell::RefCell<ComposerState>) {
        crate::app::testkit::eventually("the files", || {
            harness.step();
            state.borrow().loading.is_empty()
        });
        harness.run_steps(2);
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("gelabber-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);
    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            panic!("read on the UI thread")
        }
    }

    /// Files dragged over the window: the composer says where they go;
    /// dropped, the ones it would refuse are named and left out.
    #[test]
    fn files_over_the_window_show_where_they_go() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        assert!(harness.query_by_label("Loslassen zum Anhängen").is_none());
        harness.input_mut().hovered_files.push(egui::HoveredFile {
            path: Some("liste.txt".into()),
            mime: String::new(),
        });
        harness.run_steps(2);
        harness.get_by_label("Loslassen zum Anhängen");
        harness.input_mut().hovered_files.clear();
        let dir = temp_dir("drop");
        for (name, bytes) in [("liste.txt", b"Milch".to_vec()), ("leer.txt", Vec::new())] {
            std::fs::write(dir.join(name), bytes).expect("write");
            harness
                .input_mut()
                .dropped_files
                .push(std::sync::Arc::new(Dropped(dir.join(name))));
        }
        harness.step();
        loaded(&mut harness, &state);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(harness.query_by_label("Loslassen zum Anhängen").is_none());
        harness.get_by_label("leer.txt ist leer.");
        let state = state.borrow();
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.files[0].content_type, "text/plain");
    }

    /// Emoji picked with Shift go where the caret was, one after the other,
    /// and leave the keyboard with the picker until the last one (GEL-181).
    #[test]
    fn emoji_land_at_the_caret_in_the_order_picked() {
        let mut state = ComposerState {
            draft: "ab".into(),
            kept_caret: Some(1),
            ..ComposerState::default()
        };
        state.insert("😀", false);
        state.insert("😃", false);
        assert_eq!(state.draft, "a😀😃b");
        assert!(!state.focus);
        state.insert("!", true);
        assert_eq!(state.draft, "a😀😃!b");
        assert!(state.focus);
        // A caret past the end (the draft got shorter) lands at the end.
        let mut state = ComposerState {
            draft: "ab".into(),
            kept_caret: Some(9),
            ..ComposerState::default()
        };
        state.insert("😀", false);
        assert_eq!(state.draft, "ab😀");
    }

    /// The picker takes the keyboard from the draft; the caret it had is
    /// where the emoji goes (GEL-181).
    #[test]
    fn the_caret_is_kept_while_the_field_has_no_keyboard() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        state.borrow_mut().focus = true;
        harness.run_steps(3);
        harness.event(egui::Event::Text("ab".into()));
        harness.run_steps(2);
        harness.key_press(egui::Key::ArrowLeft);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "ab");
        let field = harness
            .ctx
            .memory(|m| m.focused())
            .expect("the draft has the keyboard");
        harness.ctx.memory_mut(|m| m.surrender_focus(field));
        harness.run_steps(2);
        assert_eq!(harness.ctx.memory(|m| m.focused()), None);
        state.borrow_mut().insert("😀", false);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "a😀b");
    }

    const AS_FILE: &str = "Als Textdatei anhängen";

    /// GEL-185: a draft over the limit becomes message.txt and the field is
    /// free for a comment.
    #[test]
    fn over_the_limit_the_draft_goes_as_a_text_file() {
        let state = std::cell::RefCell::new(ComposerState {
            draft: "a".repeat(2000),
            ..ComposerState::default()
        });
        let mut harness = composer(&state, &[]);
        harness.run_steps(2);
        assert!(harness.query_by_label(AS_FILE).is_none());
        state.borrow_mut().draft.push('a');
        harness.run_steps(2);
        harness.get_by_label(AS_FILE).click();
        harness.run_steps(2);
        assert!(harness.query_by_label(AS_FILE).is_none());
        let state = state.borrow();
        assert_eq!(state.draft, "");
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.files[0].filename, "message.txt");
        assert_eq!(state.files[0].data.len(), 2001);
    }

    /// Blank ends are not sent, so they do not keep a full message back.
    #[test]
    fn blank_ends_do_not_count_against_the_limit() {
        let state = std::cell::RefCell::new(ComposerState {
            draft: format!("{}\n ", "a".repeat(2000)),
            ..ComposerState::default()
        });
        let mut harness = composer(&state, &[]);
        harness.run_steps(2);
        assert!(!is_disabled(&harness, "Senden"));
        state.borrow_mut().draft.insert(0, 'a');
        harness.run_steps(2);
        assert!(is_disabled(&harness, "Senden"));
    }

    /// The file holds the names as the field shows them, and what the draft
    /// left behind (who was picked, an older note) goes with it.
    #[test]
    fn the_text_file_takes_the_drafts_names_and_note_with_it() {
        let mut state = ComposerState {
            draft: format!("@Ada {}", "a".repeat(1996)),
            ..ComposerState::default()
        };
        state.picked.insert("Ada".into(), Uuid::nil());
        state.set_file_error(Some("Nicht angehängt: alt.bin.".into()));
        let state = std::cell::RefCell::new(state);
        let mut harness = composer(&state, &[]);
        harness.run_steps(2);
        harness.get_by_label(AS_FILE).click();
        harness.run_steps(2);
        let state = state.borrow();
        assert!(state.files[0].data.starts_with("@Ada a".as_bytes()));
        assert!(state.picked.is_empty());
        assert_eq!(state.file_error, None);
    }

    #[test]
    fn a_text_file_that_does_not_fit_leaves_the_draft() {
        let attached = |n: usize| OutgoingFile {
            filename: format!("{n}.txt"),
            content_type: "text/plain".into(),
            data: std::sync::Arc::new(b"Sonne".to_vec()),
            description: None,
            voice: None,
            spoiler: false,
        };
        let state = std::cell::RefCell::new(ComposerState {
            draft: "a".repeat(2001),
            files: (0..10).map(attached).collect(),
            ..ComposerState::default()
        });
        let mut harness = composer(&state, &[]);
        harness.run_steps(2);
        harness.get_by_label(AS_FILE).click();
        harness.run_steps(2);
        harness.get_by_label("Nicht angehängt: message.txt. Höchstens 10 Dateien pro Nachricht.");
        let state = state.borrow();
        assert_eq!(state.draft.chars().count(), 2001);
        assert_eq!(state.files.len(), 10);
    }

    #[test]
    fn without_the_right_to_send_files_no_text_file_is_offered() {
        let state = std::cell::RefCell::new(ComposerState {
            draft: "a".repeat(2001),
            ..ComposerState::default()
        });
        let mut harness = composer_with(&state, &[], false);
        harness.run_steps(2);
        assert!(harness.query_by_label(AS_FILE).is_none());
    }

    /// A character typed in the same frame as Enter is sent with the rest.
    #[test]
    fn typing_and_enter_in_one_frame_send_everything() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState {
            draft: "Hallo".into(),
            ..ComposerState::default()
        });
        let sent = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let input = ComposerInput {
                    channel: Uuid::nil(),
                    placeholder: "#allgemein".into(),
                    hint: None,
                    bottom: BOTTOM,
                    can_send: true,
                    only_roles: None,
                    held: None,
                    rules: false,
                    preview: false,
                    can_send_files: true,
                    polls: false,
                    gifs: false,
                    images: crate::images::tests::none(),
                    members: &members,
                    me: None,
                    keywords: false,
                    online: None,
                    unsent: 0,
                    mentionable: &members,
                    page_height: 300.0,
                    limits: Default::default(),
                    schedules: None,
                    recorder: None,
                    in_call: false,
                };
                let pane = ui.max_rect();
                for action in show(ui, pane, &mut state.borrow_mut(), &input) {
                    if let ComposerAction::Send { text, .. } = action {
                        sent.borrow_mut().push(text);
                    }
                }
            });
        state.borrow_mut().focus = true;
        harness.run_steps(3);
        // Both in one frame (`event` would give each its own).
        let events = &mut harness.input_mut().events;
        events.push(egui::Event::Text("!".into()));
        events.push(egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
        assert_eq!(*sent.borrow(), ["Hallo!"]);
        assert_eq!(state.borrow().draft, "");
    }

    /// GEL-228: the reply bar's switch says whom it notifies, starts as
    /// "Antworten" left it and goes with the send; answering oneself has
    /// none.
    #[test]
    fn the_reply_bar_switch_decides_whether_the_author_is_notified() {
        let members: Vec<Member> = Vec::new();
        let me = Uuid::from_u128(1);
        let jonas = Uuid::from_u128(2);
        let state = std::cell::RefCell::new(ComposerState {
            draft: "Hallo".into(),
            reply: Some(Replying {
                id: Uuid::from_u128(9),
                author_id: jonas,
                author_name: "Jonas".into(),
                notify: true,
            }),
            ..ComposerState::default()
        });
        let sent = std::cell::RefCell::new(Vec::new());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 300.0))
            .build_ui(|ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let input = ComposerInput {
                    me: Some(me),
                    ..input_for(&members, 300.0)
                };
                let pane = ui.max_rect();
                for action in show(ui, pane, &mut state.borrow_mut(), &input) {
                    if let ComposerAction::Send { reply, .. } = action {
                        sent.borrow_mut().push(reply);
                    }
                }
            });
        harness.run_steps(2);
        let toggled = |harness: &egui_kittest::Harness<'_>| {
            harness
                .get_by_role_and_label(egui::accesskit::Role::Switch, "@ Jonas benachrichtigen")
                .accesskit_node()
                .toggled()
        };
        assert_eq!(toggled(&harness), Some(egui::accesskit::Toggled::True));
        harness
            .get_by_role_and_label(egui::accesskit::Role::Switch, "@ Jonas benachrichtigen")
            .click();
        harness.run_steps(2);
        assert_eq!(toggled(&harness), Some(egui::accesskit::Toggled::False));
        state.borrow_mut().focus = true;
        harness.run_steps(2);
        key(&mut harness, egui::Key::Enter);
        assert_eq!(
            *sent.borrow(),
            [Some(gelabber_client::ReplyTo {
                id: Uuid::from_u128(9),
                mention: false,
                author: gelabber_client::ReplyAuthor {
                    id: jonas,
                    name: "Jonas".into(),
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
            })]
        );

        state.borrow_mut().reply = Some(Replying {
            id: Uuid::from_u128(10),
            author_id: me,
            author_name: "Ich".into(),
            notify: true,
        });
        harness.run_steps(2);
        assert!(
            harness
                .query_by_role(egui::accesskit::Role::Switch)
                .is_none()
        );
    }

    /// A file over the limit is named by its size on disk; ten chips wrap
    /// inside the field, each with its remove button.
    #[test]
    fn dropped_files_are_checked_before_reading_and_their_chips_wrap() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let dir = temp_dir("chips");
        // Sparse: 26 MB on paper, nothing on the disk.
        let big = std::fs::File::create(dir.join("film.mp4")).expect("file");
        big.set_len(26 * 1024 * 1024).expect("size");
        let mut names = vec!["film.mp4".to_owned()];
        for i in 0..10 {
            let name = format!("Urlaubsbericht-Teil-{i}.txt");
            std::fs::write(dir.join(&name), b"Sonne").expect("write");
            names.push(name);
        }
        for name in &names {
            harness
                .input_mut()
                .dropped_files
                .push(std::sync::Arc::new(Dropped(dir.join(name))));
        }
        harness.step();
        loaded(&mut harness, &state);
        let _ = std::fs::remove_dir_all(&dir);
        harness.get_by_label("film.mp4: Die Datei ist zu groß (max. 25 MB).");
        assert_eq!(state.borrow().files.len(), 10);
        let buttons: Vec<egui::Rect> = harness
            .query_all_by_label("Anhang entfernen")
            .map(|n| n.rect())
            .collect();
        assert_eq!(buttons.len(), 10);
        assert!(
            buttons.iter().all(|r| r.right() <= 800.0 - 16.0),
            "{buttons:?}"
        );
        assert!(state.borrow().chip_rows > 1);
    }

    /// GEL-267: a dropped picture's chip shows its thumbnail.
    #[test]
    fn a_dropped_pictures_chip_shows_its_thumbnail() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let dir = temp_dir("thumb");
        std::fs::write(dir.join("hund.png"), crate::images::tests::png(120, 90)).expect("write");
        harness
            .input_mut()
            .dropped_files
            .push(std::sync::Arc::new(Dropped(dir.join("hund.png"))));
        harness.step();
        loaded(&mut harness, &state);
        let _ = std::fs::remove_dir_all(&dir);
        let file = state.borrow().files[0].clone();
        let super::super::thumbs::Thumb::Picture(texture) =
            super::super::thumbs::tests::settled(&harness.ctx, &file)
        else {
            panic!("no thumbnail");
        };
        harness.run_steps(2);
        let painted = harness.output().shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill_texture_id() == texture.id()),
        );
        assert!(painted, "the chip does not show the thumbnail");
    }

    const NOTE_TEXT: &str = "setup.exe ist leer.";

    fn with_note(state: &std::cell::RefCell<ComposerState>) {
        state.borrow_mut().set_file_error(Some(NOTE_TEXT.into()));
    }

    fn pressed(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn key(harness: &mut egui_kittest::Harness<'_>, key: egui::Key) {
        harness.input_mut().events.push(pressed(key));
        harness.run_steps(2);
    }

    /// GEL-8: the note on files left out has a × that closes it.
    #[test]
    fn file_note_closes_with_its_button() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        with_note(&state);
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        harness.get_by_label(NOTE_TEXT);
        harness.get_by_label("Hinweis schließen").click();
        harness.run_steps(2);
        assert!(harness.query_by_label(NOTE_TEXT).is_none());
        assert!(harness.query_by_label("Hinweis schließen").is_none());
    }

    /// GEL-8: writing on in the draft moves past the note.
    #[test]
    fn file_note_closes_when_typing() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        with_note(&state);
        state.borrow_mut().focus = true;
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        harness.get_by_label(NOTE_TEXT);
        harness
            .input_mut()
            .events
            .push(egui::Event::Text("H".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "H");
        assert!(state.borrow().file_error.is_none());
        assert!(harness.query_by_label(NOTE_TEXT).is_none());
    }

    /// GEL-8: Esc closes the note first, the reply with the next one.
    #[test]
    fn escape_closes_the_file_note_before_the_reply() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState {
            reply: Some(Replying {
                id: Uuid::nil(),
                author_id: Uuid::from_u128(2),
                author_name: "Jonas".into(),
                notify: true,
            }),
            focus: true,
            ..ComposerState::default()
        });
        with_note(&state);
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        let (held, on) = keys_of(Row::CancelWriting);
        assert_eq!(held, egui::Modifiers::NONE);
        key(&mut harness, on[0]);
        assert!(state.borrow().file_error.is_none());
        assert!(state.borrow().reply.is_some());
        key(&mut harness, on[0]);
        assert!(state.borrow().reply.is_none());
    }

    /// The right button pressed and let go at `pos`, as a mouse does.
    fn right_click_at<S>(harness: &mut egui_kittest::Harness<'_, S>, pos: egui::Pos2) {
        harness.hover_at(pos);
        harness.step();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run_steps(2);
    }

    /// Picks `label` in the open menu; what it asks the window for.
    fn pick(harness: &mut egui_kittest::Harness<'_>, label: &str) -> Vec<egui::ViewportCommand> {
        harness.get_by_label(label).click();
        let mut asked = Vec::new();
        for _ in 0..4 {
            harness.step();
            for viewport in harness.output().viewport_output.values() {
                asked.extend(viewport.commands.iter().cloned());
            }
        }
        asked.retain(|command| {
            matches!(
                command,
                egui::ViewportCommand::RequestCut
                    | egui::ViewportCommand::RequestCopy
                    | egui::ViewportCommand::RequestPaste
            )
        });
        asked
    }

    fn selection(harness: &egui_kittest::Harness<'_>) -> std::ops::Range<usize> {
        let range = egui::TextEdit::load_state(&harness.ctx, edit_id(Uuid::nil()))
            .and_then(|s| s.cursor.char_range())
            .expect("a caret");
        let (a, b) = (range.primary.index.0, range.secondary.index.0);
        a.min(b)..a.max(b)
    }

    fn is_disabled(harness: &egui_kittest::Harness<'_>, label: &str) -> bool {
        harness.get_by_label(label).accesskit_node().is_disabled()
    }

    const MENU: [&str; 4] = ["Ausschneiden", "Kopieren", "Einfügen", "Alles auswählen"];

    /// A composer with "Hallo Welt", its caret at the end.
    fn hallo_welt() -> std::cell::RefCell<ComposerState> {
        std::cell::RefCell::new(ComposerState {
            draft: "Hallo Welt".into(),
            focus: true,
            ..ComposerState::default()
        })
    }

    /// GEL-342: a right click opens the field's menu; entries that do not
    /// apply are disabled.
    #[test]
    fn a_right_click_in_the_composer_opens_its_menu() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let field = harness.ctx.read_response(edit_id(Uuid::nil())).unwrap();
        right_click_at(&mut harness, field.rect.center());
        assert_eq!(
            MENU.map(|label| is_disabled(&harness, label)),
            [true, true, false, true]
        );
        // A disabled entry does nothing.
        assert!(pick(&mut harness, "Kopieren").is_empty());
        harness.get_by_label("Kopieren");
        key(&mut harness, egui::Key::Escape);
        assert!(harness.query_by_label("Kopieren").is_none());

        // With a text and nothing selected there is something to select.
        state.borrow_mut().draft = "Hallo Welt".into();
        right_click_at(&mut harness, field.rect.center());
        assert_eq!(
            MENU.map(|label| is_disabled(&harness, label)),
            [true, true, false, false]
        );
    }

    /// The right click keeps the selection it lands on, and the events the
    /// window answers the entries with work on it.
    #[test]
    fn the_menu_cuts_copies_and_pastes_the_selection() {
        let members: Vec<Member> = Vec::new();
        let state = hallo_welt();
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        let field = harness.ctx.read_response(edit_id(Uuid::nil())).unwrap();
        // "Hallo Welt" begins at the field's padding.
        let on_text = field.rect.left_top() + vec2(20.0, 17.0);
        right_click_at(&mut harness, on_text);
        assert!(pick(&mut harness, "Alles auswählen").is_empty());
        assert_eq!(selection(&harness), 0..10);

        right_click_at(&mut harness, on_text);
        assert!(!is_disabled(&harness, "Kopieren"));
        assert_eq!(
            pick(&mut harness, "Kopieren"),
            [egui::ViewportCommand::RequestCopy]
        );
        assert_eq!(selection(&harness), 0..10);
        harness.event(egui::Event::Copy);
        harness.step();
        assert!(
            harness
                .output()
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(text) if text == "Hallo Welt"))
        );

        right_click_at(&mut harness, on_text);
        assert_eq!(
            pick(&mut harness, "Ausschneiden"),
            [egui::ViewportCommand::RequestCut]
        );
        harness.event(egui::Event::Cut);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "");

        right_click_at(&mut harness, on_text);
        assert_eq!(
            pick(&mut harness, "Einfügen"),
            [egui::ViewportCommand::RequestPaste]
        );
        harness.event(egui::Event::Paste("Guten Tag".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Guten Tag");
    }

    /// A right click beside the selection moves the caret there: what is
    /// pasted lands where the click was.
    #[test]
    fn a_right_click_beside_the_selection_moves_the_caret() {
        let members: Vec<Member> = Vec::new();
        let state = hallo_welt();
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        for _ in 0..4 {
            harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowLeft);
        }
        harness.run_steps(2);
        assert_eq!(selection(&harness), 6..10);
        let field = harness.ctx.read_response(edit_id(Uuid::nil())).unwrap();
        right_click_at(&mut harness, field.rect.left_top() + vec2(6.0, 17.0));
        assert!(is_disabled(&harness, "Kopieren"));
        pick(&mut harness, "Einfügen");
        harness.event(egui::Event::Paste("Na, ".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Na, Hallo Welt");
    }

    /// Like Strg+V: a picture becomes an attachment.
    #[test]
    fn the_menu_pastes_a_picture_as_an_attachment() {
        let members: Vec<Member> = Vec::new();
        let state = hallo_welt();
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        let field = harness.ctx.read_response(edit_id(Uuid::nil())).unwrap();
        right_click_at(&mut harness, field.rect.center());
        assert_eq!(
            pick(&mut harness, "Einfügen"),
            [egui::ViewportCommand::RequestPaste]
        );
        harness.event(egui::Event::PasteImage(std::sync::Arc::new(
            egui::ColorImage::filled([2, 2], Color32::RED),
        )));
        harness.run_steps(2);
        loaded(&mut harness, &state);
        assert_eq!(state.borrow().files.len(), 1);
        assert_eq!(state.borrow().draft, "Hallo Welt");
    }

    /// The files `copied` names, as a file manager put them on the
    /// clipboard: a text file and a folder.
    fn copied(harness: &egui_kittest::Harness<'_>) -> std::path::PathBuf {
        let dir = temp_dir("copied");
        std::fs::write(dir.join("bericht.txt"), b"Sonne").expect("write");
        std::fs::create_dir_all(dir.join("Fotos")).expect("folder");
        super::super::clipboard::set_file_reader(&harness.ctx, |_| {
            let dir = temp_dir("copied");
            vec![dir.join("bericht.txt"), dir.join("Fotos")]
        });
        dir
    }

    /// GEL-267: Strg+V with files copied in a file manager attaches them,
    /// not their paths, and names the folder it leaves out; letting go of
    /// the keys reads the clipboard no second time.
    #[test]
    fn a_paste_attaches_files_copied_in_a_file_manager() {
        let members: Vec<Member> = Vec::new();
        let state = focused();
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let dir = copied(&harness);
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
        harness.event(egui::Event::Paste(format!(
            "file://{}\nfile://{}",
            dir.join("bericht.txt").display(),
            dir.join("Fotos").display()
        )));
        harness.step();
        harness.event(egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        harness.run_steps(2);
        loaded(&mut harness, &state);
        let _ = std::fs::remove_dir_all(&dir);
        harness.get_by_label("Ordner gehen nicht. Zieh die Dateien hierher.");
        let state = state.borrow();
        let names: Vec<&str> = state.files.iter().map(|f| f.filename.as_str()).collect();
        assert_eq!(names, ["bericht.txt"]);
        assert_eq!(state.draft, "");
    }

    /// Without files on the clipboard a paste types its text, as before.
    #[test]
    fn without_copied_files_a_paste_types_its_text() {
        let members: Vec<Member> = Vec::new();
        let state = focused();
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        super::super::clipboard::set_file_reader(&harness.ctx, |_| Vec::new());
        harness.event(egui::Event::Paste("Guten Tag".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Guten Tag");
        assert!(state.borrow().loading.is_empty());
        assert!(state.borrow().files.is_empty());
    }

    /// Windows Explorer copies files without text or a picture: egui sends
    /// no paste for Strg+V, and letting go of V reads the files.
    #[test]
    fn strg_v_without_a_paste_event_attaches_the_copied_files() {
        let members: Vec<Member> = Vec::new();
        let state = focused();
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let dir = copied(&harness);
        harness.event(egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        });
        harness.run_steps(2);
        loaded(&mut harness, &state);
        let _ = std::fs::remove_dir_all(&dir);
        let state = state.borrow();
        let names: Vec<&str> = state.files.iter().map(|f| f.filename.as_str()).collect();
        assert_eq!(names, ["bericht.txt"]);
    }

    /// Esc closes the menu alone; the reply stays until the next one, and
    /// the field has the keyboard again.
    #[test]
    fn escape_closes_the_field_menu_before_the_reply() {
        let members: Vec<Member> = Vec::new();
        let state = hallo_welt();
        state.borrow_mut().reply = Some(Replying {
            id: Uuid::from_u128(9),
            author_id: Uuid::from_u128(2),
            author_name: "Jonas".into(),
            notify: true,
        });
        let mut harness = composer(&state, &members);
        harness.run_steps(3);
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        harness.run_steps(3);
        harness.get_by_label("Einfügen");
        key(&mut harness, egui::Key::Escape);
        assert!(harness.query_by_label("Einfügen").is_none());
        assert!(state.borrow().reply.is_some());
        harness.event(egui::Event::Text("!".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Hallo Welt!");
        key(&mut harness, egui::Key::Escape);
        assert!(state.borrow().reply.is_none());
    }

    /// GEL-8: the note goes by itself once its time is up, but not while
    /// the pointer is on it; its time then starts over.
    #[test]
    fn file_note_goes_after_its_time_unless_held() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        with_note(&state);
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        harness.get_by_label(NOTE_TEXT).hover();
        harness.run_steps(2);
        state.borrow_mut().file_error_since = Some(-FILE_NOTE_SECS * 2.0);
        harness.run_steps(2);
        harness.get_by_label(NOTE_TEXT);
        let held = state.borrow().file_error_since.expect("timer");
        assert!(held >= 0.0, "hover restarts the time: {held}");
        // The pointer goes: the time runs out.
        harness.input_mut().events.push(egui::Event::PointerGone);
        harness.run_steps(2);
        state.borrow_mut().file_error_since = Some(-FILE_NOTE_SECS * 2.0);
        harness.run_steps(2);
        assert!(state.borrow().file_error.is_none());
        assert!(harness.query_by_label(NOTE_TEXT).is_none());
    }

    /// GEL-8: a file that is fine, added after one left out, leaves no
    /// note behind; leaving the page drops it as well.
    #[test]
    fn valid_file_after_a_refused_one_shows_no_note() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = composer(&state, &members);
        harness.run_steps(2);
        let dir = temp_dir("note");
        std::fs::write(dir.join("setup.exe"), b"").expect("write");
        std::fs::write(dir.join("liste.txt"), b"Milch").expect("write");
        for name in ["setup.exe", "liste.txt"] {
            harness
                .input_mut()
                .dropped_files
                .push(std::sync::Arc::new(Dropped(dir.join(name))));
            harness.step();
            loaded(&mut harness, &state);
            if name == "setup.exe" {
                harness.get_by_label(NOTE_TEXT);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(state.borrow().file_error.is_none());
        assert!(harness.query_by_label(NOTE_TEXT).is_none());
        assert_eq!(state.borrow().files.len(), 1);
    }

    // GEL-512: "Nachricht an <name>" did not fit the voice chat's column.
    #[test]
    fn a_voice_chat_hints_only_nachricht() {
        let mut input = input_for(&[], 400.0);
        assert_eq!(hint_text(&input), "Nachricht an #allgemein");
        input.placeholder = "Wohnzimmer".into();
        input.hint = Some(texts::composer_message());
        assert_eq!(hint_text(&input), "Nachricht");
    }

    fn input_for(members: &[Member], page_height: f32) -> ComposerInput<'_> {
        ComposerInput {
            channel: Uuid::nil(),
            placeholder: "#allgemein".into(),
            hint: None,
            bottom: BOTTOM,
            can_send: true,
            only_roles: None,
            held: None,
            rules: false,
            preview: false,
            can_send_files: true,
            polls: false,
            gifs: false,
            images: crate::images::tests::none(),
            members,
            me: None,
            keywords: false,
            online: None,
            unsent: 0,
            mentionable: members,
            page_height,
            limits: Default::default(),
            schedules: None,
            recorder: None,
            in_call: false,
        }
    }

    /// The composer in a page `page_height` tall, under a dialog while
    /// `covered` holds; what it sends lands in `sent`.
    fn page<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        members: &'a [Member],
        page_height: f32,
        covered: &'a std::cell::Cell<bool>,
        sent: &'a std::cell::RefCell<Vec<String>>,
    ) -> egui_kittest::Harness<'a> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, page_height))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                // The shell's keys come first, as in the app.
                crate::screens::shell::overlays::keys(ui, false);
                let input = input_for(members, page_height);
                let pane = ui.max_rect();
                for action in show(ui, pane, &mut state.borrow_mut(), &input) {
                    if let ComposerAction::Send { text, .. } = action {
                        sent.borrow_mut().push(text);
                    }
                }
                if covered.get() {
                    egui::Modal::new(egui::Id::unique("dialog")).show(ui.ctx(), |ui| {
                        ui.label("Dialog");
                    });
                }
            })
    }

    fn typed(harness: &mut egui_kittest::Harness<'_>, text: &str) {
        harness.event(egui::Event::Text(text.into()));
        harness.run_steps(2);
    }

    /// Selects the last `count` characters of the draft `text`.
    fn with_selection<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        covered: &'a std::cell::Cell<bool>,
        sent: &'a std::cell::RefCell<Vec<String>>,
        text: &str,
        count: usize,
    ) -> egui_kittest::Harness<'a> {
        state.borrow_mut().focus = true;
        let mut harness = page(state, &[], 400.0, covered, sent);
        harness.run_steps(3);
        typed(&mut harness, text);
        for _ in 0..count {
            harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowLeft);
            harness.run_steps(1);
        }
        harness.run_steps(2);
        harness
    }

    /// GEL-333: Strg/⌘+B, +I and +U put the marks around the selected text
    /// and take them away again; without a selection they do nothing.
    #[test]
    fn the_keys_format_the_selected_text() {
        use egui::{Key, Modifiers};
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let mut harness = with_selection(&state, &covered, &sent, "ein Wort", 4);
        let mut press = |key| {
            harness.key_press_modifiers(Modifiers::COMMAND, key);
            harness.run_steps(2);
            state.borrow().draft.clone()
        };
        for (key, marked) in [
            (Key::B, "ein **Wort**"),
            (Key::I, "ein *Wort*"),
            (Key::U, "ein __Wort__"),
        ] {
            assert_eq!(press(key), marked);
            assert_eq!(press(key), "ein Wort");
        }
        harness.key_press(Key::ArrowRight);
        harness.run_steps(2);
        for key in [Key::B, Key::U] {
            harness.key_press_modifiers(Modifiers::COMMAND, key);
            harness.run_steps(2);
            assert_eq!(state.borrow().draft, "ein Wort");
        }
        // Strg/⌘+I is the inbox's again.
        let inbox = |h: &egui_kittest::Harness| crate::screens::shell::overlays::is_open(&h.ctx);
        assert!(!inbox(&harness));
        harness.key_press_modifiers(Modifiers::COMMAND, Key::I);
        harness.run_steps(2);
        assert!(inbox(&harness));
        assert_eq!(state.borrow().draft, "ein Wort");
    }

    /// The bar is there while text is selected; its buttons format it and
    /// leave the keyboard in the field.
    #[test]
    fn the_bar_formats_the_selected_text() {
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let mut harness = with_selection(&state, &covered, &sent, "ein Wort", 4);
        for (name, marked) in [
            ("Fett", "ein **Wort**"),
            ("Kursiv", "ein *Wort*"),
            ("Unterstrichen", "ein __Wort__"),
            ("Durchgestrichen", "ein ~~Wort~~"),
            ("Spoiler", "ein ||Wort||"),
            ("Code", "ein `Wort`"),
            ("Zitat", "> ein Wort"),
        ] {
            for draft in [marked, "ein Wort"] {
                harness.get_by_label(name).click();
                harness.run_steps(2);
                assert_eq!(state.borrow().draft, draft, "{name}");
            }
        }
        // By keyboard, too: Tab goes to its first button.
        harness.key_press(egui::Key::Tab);
        harness.run_steps(2);
        harness.key_press(egui::Key::Space);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "ein **Wort**");
        typed(&mut harness, "Satz");
        assert_eq!(state.borrow().draft, "ein **Satz**");
        assert!(harness.query_by_label("Fett").is_none());
    }

    /// Enter in the `@…` list picks, and does not send.
    #[test]
    fn a_typed_mention_is_picked_from_the_list() {
        let members =
            [(1, "Tom"), (2, "Lena")].map(|(id, name)| Member::person(Uuid::from_u128(id), name));
        let state = std::cell::RefCell::new(ComposerState {
            focus: true,
            ..ComposerState::default()
        });
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(3);
        typed(&mut harness, "@to");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(state.borrow().draft, "@Tom ");
        assert_eq!(state.borrow().picked.get("Tom"), Some(&Uuid::from_u128(1)));
        assert!(sent.borrow().is_empty());
    }

    /// A composer with the keyboard.
    fn focused() -> std::cell::RefCell<ComposerState> {
        std::cell::RefCell::new(ComposerState {
            focus: true,
            ..ComposerState::default()
        })
    }

    /// GEL-338: `#` and a letter list the channels; of two with one name
    /// the picked one is sent.
    #[test]
    fn a_typed_channel_is_picked_from_the_list() {
        let channels = [(1, "Projekte"), (2, "Archiv")].map(|(id, category)| Member {
            id: Uuid::from_u128(id),
            name: "pläne".into(),
            kind: crate::screens::chat::mentions::Kind::Channel {
                channel: gelabber_client::ChannelKind::Text,
                category: Some(category.into()),
            },
        });
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &channels, 400.0, &covered, &sent);
        harness.run_steps(3);
        typed(&mut harness, "siehe #pl");
        key(&mut harness, egui::Key::ArrowDown);
        key(&mut harness, egui::Key::Enter);
        assert_eq!(state.borrow().draft, "siehe #pläne ");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(
            *sent.borrow(),
            [format!("siehe <#{}> ", Uuid::from_u128(2))]
        );
    }

    /// GEL-344: two letters after a colon list eight emoji with their
    /// names; Tab inserts the lit one.
    #[test]
    fn a_typed_emoji_is_picked_from_the_list() {
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &[], 400.0, &covered, &sent);
        harness.run_steps(3);
        let height = |harness: &egui_kittest::Harness<'_>| {
            height(&harness.ctx, &state.borrow(), &input_for(&[], 400.0), 800.0)
        };
        typed(&mut harness, ":g");
        let closed = height(&harness);
        typed(&mut harness, "ri");
        assert_eq!(height(&harness) - closed, suggest::list_height(8, 400.0));
        key(&mut harness, egui::Key::ArrowDown);
        key(&mut harness, egui::Key::Tab);
        assert_eq!(state.borrow().draft, "😃 ");
        assert_eq!(height(&harness), closed);
        // The keyboard stayed in the field, the caret behind the emoji.
        typed(&mut harness, "ja");
        assert_eq!(state.borrow().draft, "😃 ja");
        assert!(sent.borrow().is_empty());
    }

    /// GEL-349: the server's emoji come first, those that start with what was
    /// typed before those that contain it, and `_` and digits find them; a
    /// pick stands as `:name:` and is sent as the token.
    #[test]
    fn a_servers_emoji_is_picked_from_the_list() {
        let own = [(1, "big_fire"), (2, "fire_1"), (3, "42")].map(|(id, name)| Member {
            id: Uuid::from_u128(id),
            name: name.into(),
            kind: crate::screens::chat::mentions::Kind::Emoji { url: "/e".into() },
        });
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &own, 400.0, &covered, &sent);
        harness.run_steps(3);
        let rows = |harness: &egui_kittest::Harness<'_>| {
            suggestions_for(&harness.ctx, &state.borrow(), &input_for(&own, 400.0)).len()
        };
        typed(&mut harness, ":fire");
        assert_eq!(rows(&harness), 8);
        key(&mut harness, egui::Key::ArrowDown);
        key(&mut harness, egui::Key::Tab);
        assert_eq!(state.borrow().draft, ":big_fire: ");
        typed(&mut harness, ":fire");
        key(&mut harness, egui::Key::Tab);
        assert_eq!(state.borrow().draft, ":big_fire: :fire_1: ");
        typed(&mut harness, ":42");
        assert_eq!(rows(&harness), 1);
        key(&mut harness, egui::Key::Tab);
        key(&mut harness, egui::Key::Enter);
        let token = |n: usize| own[n].token();
        assert_eq!(
            *sent.borrow(),
            [format!("{} {} {} ", token(0), token(1), token(2))]
        );
    }

    /// The list offers an emoji once, in the skin tone chosen in the picker;
    /// a whole name typed out stays the emoji it names.
    #[test]
    fn a_typed_emoji_has_the_chosen_skin_tone() {
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &[], 400.0, &covered, &sent);
        super::super::emoji_tone::choose(&harness.ctx, Uuid::nil(), 4);
        harness.run_steps(3);
        typed(&mut harness, ":waving_h");
        key(&mut harness, egui::Key::Tab);
        assert_eq!(state.borrow().draft, "👋🏾 ");
        typed(&mut harness, ":waving_hand:");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*sent.borrow(), ["👋🏾 👋"]);
    }

    /// Esc closes the list and leaves the text; a time opens none.
    #[test]
    fn the_emoji_list_closes_with_escape_and_stays_closed_for_a_time() {
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &[], 400.0, &covered, &sent);
        harness.run_steps(3);
        for time in ["12:30", "um :30"] {
            typed(&mut harness, time);
            key(&mut harness, egui::Key::Enter);
        }
        typed(&mut harness, ":gri");
        key(&mut harness, egui::Key::Escape);
        assert_eq!(state.borrow().draft, ":gri");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*sent.borrow(), ["12:30", "um :30", ":gri"]);
    }

    /// What is sent has emoji for complete names, outside of code; for
    /// emoticons only once that is on.
    #[test]
    fn names_and_emoticons_are_sent_as_emoji() {
        let state = focused();
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &[], 400.0, &covered, &sent);
        harness.run_steps(3);
        let text = "Hi :smile: `:smile:` :)";
        typed(&mut harness, text);
        key(&mut harness, egui::Key::Enter);
        crate::screens::settings::prefs::update(&harness.ctx, |p| p.emoticons = true);
        typed(&mut harness, text);
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*sent.borrow(), ["Hi 😄 `:smile:` :)", "Hi 😄 `:smile:` 🙂"]);
    }

    /// The composer where GIFs are on; what it asks for lands in `asked`.
    fn asking<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        asked: &'a std::cell::RefCell<Vec<String>>,
    ) -> egui_kittest::Harness<'a> {
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            // The "ツ" of /shrug comes from the system's fonts, where it has one.
            .allow_missing_glyphs()
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                let input = ComposerInput {
                    gifs: true,
                    ..input_for(&[], 400.0)
                };
                let pane = ui.max_rect();
                for action in show(ui, pane, &mut state.borrow_mut(), &input) {
                    asked.borrow_mut().push(match action {
                        ComposerAction::Send {
                            text,
                            reply,
                            files,
                            gif,
                        } => {
                            let reply = if reply.is_some() { " as a reply" } else { "" };
                            let gif = if gif.is_some() { " and a GIF" } else { "" };
                            format!("send {text}{reply} with {}{gif}", files.len())
                        }
                        ComposerAction::Gif(search) => format!("gif {search}"),
                        ComposerAction::Message(name) => format!("message {name}"),
                        _ => continue,
                    });
                }
            });
        harness.run_steps(3);
        harness
    }

    fn with_reply_and_file() -> std::cell::RefCell<ComposerState> {
        std::cell::RefCell::new(ComposerState {
            focus: true,
            reply: Some(Replying {
                id: Uuid::from_u128(9),
                author_id: Uuid::from_u128(2),
                author_name: "Jonas".into(),
                notify: true,
            }),
            files: vec![OutgoingFile {
                filename: "a.txt".into(),
                content_type: "text/plain".into(),
                data: std::sync::Arc::new(b"Sonne".to_vec()),
                description: None,
                voice: None,
                spoiler: false,
            }],
            ..ComposerState::default()
        })
    }

    /// GEL-85: "/" lists the commands, typing filters them, Tab completes
    /// the lit one.
    #[test]
    fn a_typed_command_is_completed_from_the_list() {
        let (state, asked) = (focused(), Default::default());
        let mut harness = asking(&state, &asked);
        let rows = |harness: &egui_kittest::Harness<'_>| {
            let input = ComposerInput {
                gifs: true,
                ..input_for(&[], 400.0)
            };
            suggestions_for(&harness.ctx, &state.borrow(), &input).len()
        };
        typed(&mut harness, "/");
        assert_eq!(rows(&harness), 5);
        typed(&mut harness, "s");
        assert_eq!(rows(&harness), 2);
        key(&mut harness, egui::Key::ArrowDown);
        key(&mut harness, egui::Key::Tab);
        assert_eq!(state.borrow().draft, "/shrug ");
        assert_eq!(rows(&harness), 0);
        typed(&mut harness, "na ja");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*asked.borrow(), [r"send na ja ¯\\\_(ツ)\_/¯ with 0"]);
    }

    /// The field's keys, as the shortcut sheet names them (GEL-206).
    #[test]
    fn the_sheets_keys_break_the_line_and_send() {
        let (state, asked) = (focused(), Default::default());
        let mut harness = asking(&state, &asked);
        let press = |harness: &mut egui_kittest::Harness<'_>, row| {
            let (held, on) = keys_of(row);
            harness.key_press_modifiers(held, on[0]);
            harness.run_steps(2);
        };
        typed(&mut harness, "a");
        press(&mut harness, Row::NewLine);
        typed(&mut harness, "b");
        assert_eq!(state.borrow().draft, "a\nb");
        assert!(asked.borrow().is_empty());
        press(&mut harness, Row::Send);
        assert_eq!(*asked.borrow(), ["send a\nb with 0"]);
    }

    /// Enter runs the lit command; one that still needs a text is only
    /// completed and does not go.
    #[test]
    fn enter_runs_the_lit_command() {
        let (state, asked) = (focused(), Default::default());
        let mut harness = asking(&state, &asked);
        typed(&mut harness, "/me");
        key(&mut harness, egui::Key::Enter);
        key(&mut harness, egui::Key::Enter);
        assert_eq!(state.borrow().draft, "/me ");
        assert!(asked.borrow().is_empty());
        typed(&mut harness, "winkt");
        key(&mut harness, egui::Key::Enter);
        typed(&mut harness, "/g");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*asked.borrow(), ["send *winkt* with 0", "gif "]);
        assert_eq!(state.borrow().draft, "");
    }

    /// "/gif" and "/msg" leave the files and the reply; what sends a
    /// message takes them along, or the GIF that waits.
    #[test]
    fn only_a_message_takes_the_files_and_the_reply() {
        let (state, asked) = (with_reply_and_file(), Default::default());
        let mut harness = asking(&state, &asked);
        for text in ["/gif cats", "/msg Ada"] {
            typed(&mut harness, text);
            key(&mut harness, egui::Key::Enter);
            let state = state.borrow();
            assert_eq!(state.draft, "");
            assert!(state.reply.is_some() && state.files.len() == 1);
        }
        typed(&mut harness, "/spoiler das Ende");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(
            *asked.borrow(),
            [
                "gif cats",
                "message Ada",
                "send ||das Ende|| as a reply with 1"
            ]
        );
        state.borrow_mut().gif = Some(picked());
        typed(&mut harness, "/me lacht");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(
            asked.borrow().last().map(String::as_str),
            Some("send *lacht* with 0 and a GIF")
        );
    }

    /// An unknown command stays in the field; the list says so, again on
    /// Enter and on the send button once Esc closed it. "//" and a path go
    /// as text.
    #[test]
    fn an_unknown_command_is_not_sent() {
        let (state, asked) = (focused(), Default::default());
        let mut harness = asking(&state, &asked);
        let note = |harness: &egui_kittest::Harness<'_>| {
            harness
                .query_by_label_contains("Diesen Befehl gibt es nicht")
                .is_some()
        };
        // Not the command that starts like it.
        typed(&mut harness, "/s bar");
        assert!(note(&harness));
        key(&mut harness, egui::Key::Enter);
        assert_eq!(state.borrow().draft, "/s bar");
        state.borrow_mut().draft.clear();
        harness.run_steps(2);
        typed(&mut harness, "/foo bar");
        assert!(note(&harness));
        key(&mut harness, egui::Key::Escape);
        assert!(!note(&harness));
        key(&mut harness, egui::Key::Enter);
        harness.run_steps(2);
        assert!(note(&harness));
        assert_eq!(state.borrow().draft, "/foo bar");
        assert!(asked.borrow().is_empty());
        for (text, sent) in [
            ("//foo", "send /foo with 0"),
            ("/home/x", "send /home/x with 0"),
        ] {
            state.borrow_mut().draft.clear();
            harness.run_steps(2);
            typed(&mut harness, text);
            key(&mut harness, egui::Key::Enter);
            assert_eq!(asked.borrow().last().map(String::as_str), Some(sent));
        }
    }

    /// GEL-143: Enter inside a ``` block that is still open breaks the
    /// line; once the block is closed it sends.
    #[test]
    fn enter_in_an_open_code_block_breaks_the_line() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState {
            focus: true,
            ..ComposerState::default()
        });
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(3);
        typed(&mut harness, "```js");
        key(&mut harness, egui::Key::Enter);
        typed(&mut harness, "let a = 1;");
        key(&mut harness, egui::Key::Enter);
        assert!(sent.borrow().is_empty());
        assert_eq!(state.borrow().draft, "```js\nlet a = 1;\n");
        typed(&mut harness, "```");
        key(&mut harness, egui::Key::Enter);
        assert_eq!(*sent.borrow(), ["```js\nlet a = 1;\n```"]);
    }

    /// The fences are read as the message markdown reads them.
    #[test]
    fn open_fences_follow_the_markdown() {
        let at = |text: &str| {
            let caret = text.chars().position(|c| c == '|').expect("caret");
            in_open_fence(&text.replace('|', ""), caret)
        };
        assert!(at("```|"));
        assert!(at("```a``` und ```b|"));
        assert!(at("```\nlet a;|\n```"));
        assert!(!at("Hallo|"));
        assert!(!at("```a```|"));
        assert!(!at("\\```|"));
        assert!(!at("```a\\```|"));
        assert!(!at("``|`"));
    }

    /// A composer with the keyboard and `draft`, its caret at `caret`,
    /// among Ada, Adam and Ada Lovelace.
    fn drafting<'a>(
        state: &'a std::cell::RefCell<ComposerState>,
        members: &'a [Member],
        covered: &'a std::cell::Cell<bool>,
        sent: &'a std::cell::RefCell<Vec<String>>,
        draft: &str,
        caret: usize,
    ) -> egui_kittest::Harness<'a> {
        state.borrow_mut().draft = draft.into();
        state.borrow_mut().caret = Some(caret);
        let mut harness = page(state, members, 400.0, covered, sent);
        harness.run_steps(3);
        harness
    }

    fn ada() -> [Member; 3] {
        [(1, "Ada"), (2, "Adam"), (3, "Ada Lovelace")]
            .map(|(id, name)| Member::person(Uuid::from_u128(id), name))
    }

    /// GEL-336: Backspace behind a mention and Entf before it remove all of
    /// it, also where the next one starts with its name; one undo brings it
    /// back.
    #[test]
    fn a_mention_is_deleted_as_one() {
        use egui::{Key, Modifiers};
        let (covered, sent) = Default::default();
        let members = ada();
        for (draft, caret, modifiers, key, left) in [
            (
                "Hi @Ada Lovelace",
                16,
                Modifiers::NONE,
                Key::Backspace,
                "Hi ",
            ),
            ("Hi @Ada Lovelace!", 3, Modifiers::NONE, Key::Delete, "Hi !"),
            (
                "Hi @Ada Lovelace",
                16,
                Modifiers::ALT,
                Key::Backspace,
                "Hi ",
            ),
            ("@Ada @Adam", 4, Modifiers::NONE, Key::Backspace, " @Adam"),
            ("@Ada @Adam", 10, Modifiers::NONE, Key::Backspace, "@Ada "),
            (
                "um <t:1700000000:t>",
                19,
                Modifiers::NONE,
                Key::Backspace,
                "um ",
            ),
            ("um `@Ada`", 8, Modifiers::NONE, Key::Backspace, "um `@Ad`"),
        ] {
            let state = focused();
            let mut harness = drafting(&state, &members, &covered, &sent, draft, caret);
            harness.key_press_modifiers(modifiers, key);
            harness.run_steps(2);
            assert_eq!(state.borrow().draft, left, "{draft}");
            harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
            harness.run_steps(2);
            assert_eq!(state.borrow().draft, draft);
            assert_eq!(selection(&harness), caret..caret, "{draft}");
        }
    }

    /// The keys of one frame, as a slow frame has them: each one finds what
    /// the last one left.
    #[test]
    fn a_mention_stays_one_for_several_keys_in_a_frame() {
        use egui::Key;
        let (covered, sent) = Default::default();
        let members = ada();
        for (caret, first, left) in [
            (0, Key::ArrowRight, "@Adax!"),
            (4, Key::ArrowLeft, "x@Ada!"),
            (4, Key::Backspace, "x!"),
        ] {
            let state = focused();
            let mut harness = drafting(&state, &members, &covered, &sent, "@Ada!", caret);
            let x = egui::Event::Text("x".into());
            harness.input_mut().events.extend([pressed(first), x]);
            harness.run_steps(2);
            assert_eq!(state.borrow().draft, left);
        }
        // The undo of what was typed along goes to the mention as well.
        let state = focused();
        let mut harness = drafting(&state, &members, &covered, &sent, "", 0);
        let texts = ["Hi ", "@Ada"].map(|text| egui::Event::Text(text.into()));
        harness.input_mut().events.extend(texts);
        harness.input_mut().events.push(pressed(Key::Backspace));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Hi ");
        harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "Hi @Ada");
    }

    /// The caret steps over a mention, and a selection covers all of it.
    #[test]
    fn the_caret_steps_over_a_mention() {
        use egui::{Key, Modifiers};
        let (covered, sent) = Default::default();
        let members = ada();
        let state = focused();
        // The mention is 2..15.
        let draft = "a @Ada Lovelace b";
        let mut harness = drafting(&state, &members, &covered, &sent, draft, 2);
        for (modifiers, key, expected) in [
            (Modifiers::NONE, Key::ArrowRight, 15..15),
            (Modifiers::NONE, Key::ArrowLeft, 2..2),
            (Modifiers::ALT, Key::ArrowRight, 15..15),
            (Modifiers::ALT, Key::ArrowLeft, 2..2),
            (Modifiers::SHIFT, Key::ArrowRight, 2..15),
            (Modifiers::SHIFT, Key::ArrowRight, 2..16),
            (Modifiers::SHIFT, Key::ArrowLeft, 2..15),
            (Modifiers::SHIFT, Key::ArrowLeft, 2..2),
        ] {
            harness.key_press_modifiers(modifiers, key);
            harness.run_steps(2);
            assert_eq!(selection(&harness), expected, "{modifiers:?} {key:?}");
        }
        typed(&mut harness, "x");
        assert_eq!(state.borrow().draft, "a x@Ada Lovelace b");
    }

    /// An `@` typed before a name makes a mention of it: writing goes on
    /// behind it, not before the `@`.
    #[test]
    fn typing_goes_on_behind_the_mention_it_makes() {
        let (covered, sent) = Default::default();
        let members = ada();
        let state = focused();
        let mut harness = drafting(&state, &members, &covered, &sent, "Ada Lovelace b", 0);
        typed(&mut harness, "@");
        assert_eq!(state.borrow().draft, "@Ada Lovelace b");
        assert_eq!(selection(&harness), 13..13);
    }

    /// Where the char `at` of the draft begins on the screen.
    fn place_of(harness: &egui_kittest::Harness<'_>, text: &str, at: usize) -> egui::Pos2 {
        let field = harness.ctx.read_response(edit_id(Uuid::nil())).unwrap();
        let members = ada();
        let picked = HashMap::new();
        let names = input_for(&members, 400.0).names(&picked);
        let look = names.of(text).look(&harness.ctx);
        let job = look.job(&Theme::of(&harness.ctx), DRAFT, f32::INFINITY);
        let galley = harness.ctx.fonts_mut(|f| f.layout_job(job));
        let caret = galley.pos_from_cursor(egui::text::CCursor::new(at));
        field.rect.left_top() + vec2(6.0, 6.0) + caret.center().to_vec2()
    }

    /// A click inside a mention goes to its nearer end; a double click and
    /// a drag select all of it.
    #[test]
    fn a_click_does_not_land_inside_a_mention() {
        let (covered, sent) = Default::default();
        let members = ada();
        let draft = "a @Ada Lovelace b";
        let state = focused();
        let mut harness = drafting(&state, &members, &covered, &sent, draft, 0);
        let button = |harness: &mut egui_kittest::Harness<'_>, pos, pressed| {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        };
        for (at, end) in [(4, 2), (13, 15)] {
            let pos = place_of(&harness, draft, at);
            harness.hover_at(pos);
            harness.step();
            for pressed in [true, false] {
                button(&mut harness, pos, pressed);
                assert_eq!(selection(&harness), end..end);
            }
            // Too late for a double click.
            harness.run_steps(8);
        }
        let pos = place_of(&harness, draft, 4);
        harness.hover_at(pos);
        harness.step();
        for pressed in [true, false, true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        harness.run_steps(2);
        assert_eq!(selection(&harness), 2..15);

        // From "b" into the mention.
        harness.run_steps(8);
        let from = place_of(&harness, draft, 16);
        harness.hover_at(from);
        button(&mut harness, from, true);
        let into = place_of(&harness, draft, 8);
        harness.hover_at(into);
        harness.run_steps(2);
        assert_eq!(selection(&harness), 2..16);
        button(&mut harness, into, false);
        assert_eq!(selection(&harness), 2..16);
    }

    /// The clipboard has the plain text, and the menu cuts a mention whole.
    #[test]
    fn a_mention_is_copied_and_cut_whole() {
        let (covered, sent) = Default::default();
        let members = ada();
        let state = focused();
        let draft = "a @Ada Lovelace b";
        let mut harness = drafting(&state, &members, &covered, &sent, draft, 2);
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        harness.run_steps(2);
        let pos = place_of(&harness, draft, 8);
        for entry in ["Kopieren", "Ausschneiden"] {
            right_click_at(&mut harness, pos);
            pick(&mut harness, entry);
            let event = if entry == "Kopieren" {
                egui::Event::Copy
            } else {
                egui::Event::Cut
            };
            harness.event(event);
            harness.step();
            let commands = &harness.output().platform_output.commands;
            assert!(commands.iter().any(
                |c| matches!(c, egui::OutputCommand::CopyText(text) if text == "@Ada Lovelace")
            ));
        }
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "a  b");
        // A right click inside a mention pastes beside it.
        state.borrow_mut().draft = draft.into();
        harness.run_steps(2);
        let pos = place_of(&harness, draft, 4);
        right_click_at(&mut harness, pos);
        pick(&mut harness, "Einfügen");
        harness.event(egui::Event::Paste("x".into()));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "a x@Ada Lovelace b");
    }

    /// What an input method composes is left alone, also while it reads as
    /// a name.
    #[test]
    fn a_composition_may_pass_a_name() {
        let (covered, sent) = Default::default();
        let members = ada();
        let state = focused();
        let mut harness = drafting(&state, &members, &covered, &sent, "@", 1);
        for text in ["A", "Ada", "Adan", "Ada"] {
            harness.event(egui::Event::Ime(egui::ImeEvent::Preedit {
                text: text.into(),
                active_range_chars: None,
            }));
            harness.run_steps(2);
            assert_eq!(state.borrow().draft, format!("@{text}"));
        }
        harness.event(egui::Event::Ime(egui::ImeEvent::Commit("Ada".into())));
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "@Ada");
        harness.key_press(egui::Key::Backspace);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "");
    }

    /// GEL-143: the draft is as tall as its lines, up to half the page
    /// and at least 160px, and the list above gives way to it.
    #[test]
    fn the_draft_grows_up_to_half_the_page() {
        let members: Vec<Member> = Vec::new();
        let (covered, sent) = Default::default();
        let state = std::cell::RefCell::new(ComposerState::default());
        let mut harness = page(&state, &members, 900.0, &covered, &sent);
        harness.run_steps(2);
        let tall = |draft: &str, page_height: f32| {
            let state = ComposerState {
                draft: draft.into(),
                ..ComposerState::default()
            };
            height(
                &harness.ctx,
                &state,
                &input_for(&members, page_height),
                800.0,
            )
        };
        let one = tall("", 900.0);
        // Two more lines of 21px.
        assert_eq!(tall("eins\nzwei\ndrei", 900.0) - one, 42.0);
        // A line break at the end is a line too.
        assert_eq!(tall("eins\n", 900.0) - one, 21.0);
        let long = "Zeile\n".repeat(40);
        // Half of 900px, then it scrolls.
        assert_eq!(tall(&long, 900.0) - one, 450.0 - 34.0);
        // Never under the phone's 160px.
        assert_eq!(tall(&long, 240.0) - one, 160.0 - 34.0);
    }

    /// A key pressed with the text it types, in one frame, as egui-winit
    /// sends them; `None` for a character without a key egui names.
    fn press(
        harness: &mut egui_kittest::Harness<'_>,
        key: Option<egui::Key>,
        modifiers: egui::Modifiers,
        text: &str,
    ) {
        let events = &mut harness.input_mut().events;
        if let Some(key) = key {
            events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: true,
                repeat: false,
                modifiers,
            });
        }
        events.push(egui::Event::Text(text.into()));
        harness.run_steps(2);
        if let Some(key) = key {
            harness.input_mut().events.push(egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed: false,
                repeat: false,
                modifiers,
            });
            harness.run_steps(2);
        }
    }

    /// The composer beside another text field (`other`, while it is
    /// shown), under a dialog while `covered` holds; before the composer
    /// a part of the page takes the key `taken` (as the stage takes F).
    struct Beside<'a> {
        state: &'a std::cell::RefCell<ComposerState>,
        other: &'a std::cell::RefCell<Option<String>>,
        covered: &'a std::cell::Cell<bool>,
        taken: Option<egui::Key>,
    }

    fn beside<'a>(b: Beside<'a>, members: &'a [Member]) -> egui_kittest::Harness<'a> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 400.0))
            .build_ui(move |ui| {
                crate::fonts::install(ui.ctx());
                crate::theme::set(ui.ctx(), crate::theme::Theme::dark());
                if let Some(key) = b.taken {
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
                }
                if let Some(text) = b.other.borrow_mut().as_mut() {
                    let field =
                        ui.add(egui::TextEdit::singleline(text).id(egui::Id::unique("other")));
                    let _ = field.accessible_name("Suche");
                }
                let input = input_for(members, 400.0);
                let pane = ui.max_rect();
                show(ui, pane, &mut b.state.borrow_mut(), &input);
                if b.covered.get() {
                    egui::Modal::new(egui::Id::unique("dialog")).show(ui.ctx(), |ui| {
                        ui.label("Dialog");
                    });
                }
            })
    }

    const FIELD: &str = "Nachricht an #allgemein";

    /// GEL-483: a letter typed while nothing has the keyboard moves it into
    /// the composer and lands there, the first one too; also after Esc took
    /// the keyboard out of it.
    #[test]
    fn a_letter_typed_while_nothing_has_the_keyboard_lands_in_the_composer() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(2);
        assert!(!harness.get_by_label(FIELD).is_focused());
        press(
            &mut harness,
            Some(egui::Key::H),
            egui::Modifiers::SHIFT,
            "H",
        );
        assert_eq!(state.borrow().draft, "H");
        assert!(harness.get_by_label(FIELD).is_focused());
        typed(&mut harness, "allo");
        key(&mut harness, egui::Key::Escape);
        assert!(!harness.get_by_label(FIELD).is_focused());
        press(
            &mut harness,
            Some(egui::Key::Num1),
            egui::Modifiers::NONE,
            "1",
        );
        assert_eq!(state.borrow().draft, "Hallo1");
        assert!(harness.get_by_label(FIELD).is_focused());
    }

    /// GEL-483: Alt Gr types, as egui-winit reports it: the key and its
    /// character without modifiers (winit drops Strg and Alt while right
    /// Alt is down on a layout with Alt Gr). So does a character without a
    /// key egui names.
    #[test]
    fn alt_gr_and_unnamed_characters_land_in_the_composer() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(2);
        press(&mut harness, Some(egui::Key::Q), egui::Modifiers::NONE, "@");
        assert_eq!(state.borrow().draft, "@");
        key(&mut harness, egui::Key::Escape);
        assert!(!harness.get_by_label(FIELD).is_focused());
        press(&mut harness, None, egui::Modifiers::NONE, "ß");
        assert_eq!(state.borrow().draft, "@ß");
    }

    /// GEL-483: Space keeps its meaning, keys with Strg, Alt or ⌘ are not
    /// taken, nor is a held key. A stray input method event is not taken
    /// either; a real input method does not compose while nothing has the
    /// keyboard (see `typed_only`), so this is no claim about one.
    #[test]
    fn space_shortcuts_held_keys_and_stray_ime_events_stay_out_of_the_composer() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(2);
        press(
            &mut harness,
            Some(egui::Key::Space),
            egui::Modifiers::NONE,
            " ",
        );
        press(&mut harness, Some(egui::Key::A), egui::Modifiers::ALT, "a");
        press(
            &mut harness,
            Some(egui::Key::A),
            egui::Modifiers::COMMAND,
            "a",
        );
        press(
            &mut harness,
            Some(egui::Key::A),
            egui::Modifiers::MAC_CMD,
            "a",
        );
        // Held down (egui tells the repeat from the key still being down).
        let down = egui::Event::Key {
            key: egui::Key::A,
            physical_key: Some(egui::Key::A),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        harness.input_mut().events.push(down.clone());
        harness.run_steps(2);
        harness
            .input_mut()
            .events
            .extend([down, egui::Event::Text("a".into())]);
        harness.run_steps(2);
        harness
            .input_mut()
            .events
            .push(egui::Event::Ime(egui::ImeEvent::Preedit {
                text: "か".into(),
                active_range_chars: None,
            }));
        harness.run_steps(2);
        harness.input_mut().events.extend([
            egui::Event::Ime(egui::ImeEvent::Commit("漢".into())),
            egui::Event::Text("a".into()),
        ]);
        harness.run_steps(2);
        assert_eq!(state.borrow().draft, "");
        assert!(!harness.get_by_label(FIELD).is_focused());
    }

    /// GEL-483: nothing moves under a dialog or out of another field, and
    /// a key the page used first (the stage's F) stays there.
    #[test]
    fn a_dialog_another_field_or_a_used_key_keeps_the_letter() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let other = std::cell::RefCell::new(Some(String::new()));
        let covered = std::cell::Cell::new(true);
        let mut harness = beside(
            Beside {
                state: &state,
                other: &other,
                covered: &covered,
                taken: Some(egui::Key::K),
            },
            &members,
        );
        harness.run_steps(2);
        press(&mut harness, Some(egui::Key::A), egui::Modifiers::NONE, "a");
        assert_eq!(state.borrow().draft, "", "under the dialog");
        covered.set(false);
        harness.run_steps(2);
        harness
            .ctx
            .memory_mut(|m| m.request_focus(egui::Id::unique("other")));
        harness.run_steps(2);
        press(&mut harness, Some(egui::Key::A), egui::Modifiers::NONE, "a");
        assert_eq!(state.borrow().draft, "", "another field has the keyboard");
        assert_eq!(other.borrow().as_deref(), Some("a"));
        // The other field goes; nothing has the keyboard now.
        *other.borrow_mut() = None;
        harness
            .ctx
            .memory_mut(|m| m.surrender_focus(egui::Id::unique("other")));
        harness.run_steps(2);
        press(&mut harness, Some(egui::Key::K), egui::Modifiers::NONE, "k");
        assert_eq!(state.borrow().draft, "", "the page took K");
        assert!(!harness.get_by_label(FIELD).is_focused());
        press(&mut harness, Some(egui::Key::B), egui::Modifiers::NONE, "b");
        assert_eq!(state.borrow().draft, "b");
    }

    /// GEL-483: outside a call the push-to-talk key is a letter like any
    /// other: the window follows it only in a call (`chat::page_tests` has
    /// the call).
    #[test]
    fn outside_a_call_the_push_to_talk_letter_lands_in_the_composer() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = Default::default();
        let _config = crate::platform::paths::testing::TempConfig::new("ptt-typing");
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        crate::screens::settings::prefs::update(&harness.ctx, |p| {
            p.voice_input = "ptt".into();
            p.set_ptt_key("KeyV", "V");
        });
        harness.run_steps(2);
        press(&mut harness, Some(egui::Key::V), egui::Modifiers::NONE, "v");
        assert_eq!(state.borrow().draft, "v");
        assert!(harness.get_by_label(FIELD).is_focused());
    }

    /// GEL-143: an opened conversation's composer takes the keyboard, once
    /// no dialog covers it (the quick switcher closes after it opened).
    #[test]
    fn an_opened_composer_takes_the_keyboard_after_the_dialog() {
        let members: Vec<Member> = Vec::new();
        let state = std::cell::RefCell::new(ComposerState::default());
        let (covered, sent) = (std::cell::Cell::new(true), Default::default());
        let mut harness = page(&state, &members, 400.0, &covered, &sent);
        harness.run_steps(2);
        // Opened from the switcher, which is still drawn for a frame.
        state.borrow_mut().open_focus = true;
        harness.run_steps(3);
        assert!(!harness.get_by_label("Nachricht an #allgemein").is_focused());
        covered.set(false);
        harness.run_steps(3);
        assert!(harness.get_by_label("Nachricht an #allgemein").is_focused());
        typed(&mut harness, "Hallo");
        assert_eq!(state.borrow().draft, "Hallo");
    }
}
