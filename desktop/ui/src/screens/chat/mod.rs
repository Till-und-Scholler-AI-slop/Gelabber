//! Text channels and DMs: the page header and the message pane with its
//! composer (web components/MessagePane.tsx, pages/ChannelPage.tsx,
//! pages/DmChannelPage.tsx).

pub(crate) mod alt_text;
pub(crate) mod attachments;
pub(crate) mod calendar;
pub mod clipboard;
mod code_tokens;
mod commands;
pub(crate) mod composer;
pub(crate) mod content;
mod context;
pub(crate) mod delete_question;
mod details;
mod dm_note;
mod draft_field;
pub(crate) mod draft_look;
pub(crate) mod emoji;
pub(crate) mod emoji_codes;
mod emoji_tone;
pub(crate) mod emoji_usage;
mod field_menu;
mod file_chips;
mod files;
pub(crate) mod format_bar;
mod formatting;
pub(crate) mod forum;
pub(crate) mod forward;
mod gif;
mod header;
mod hold;
pub(crate) mod invite_card;
mod link_text;
pub(crate) use header::members_toggle;
mod list_keys;
pub mod markdown;
mod mass_mention;
pub(crate) mod mentions;
pub(crate) mod message_keys;
pub mod message_text;
mod notice;
pub(crate) mod own_emoji;
pub(crate) mod pane;
pub(crate) mod pictures;
mod pins;
mod place;
pub(crate) mod player;
pub(crate) mod poll;
mod poll_dialogs;
mod reaction_dialog;
mod reactions;
mod recorder_bar;
pub(crate) mod row;
pub(crate) mod schedule;
mod search;
mod search_filters;
mod search_suggest;
mod start_note;
pub(crate) mod suggest;
mod system;
mod text_commands;
pub mod text_file;
mod theme_card;
mod thumbs;
pub mod time;
pub(crate) mod time_dialog;
mod topic;
mod video_player;
mod writing;

mod actions;
mod overlays;
mod pages;

use actions::{
    go_back, here, jump_to, pane_quick, row_action, settle_edit, settle_reply, voice_file,
};
use details::{DetailsAction, Panel};
use overlays::overlays;
#[cfg(test)]
use overlays::{MenuEntry, MenuRights, menu_entries};
pub use pages::{channel_page, dm_page, voice_chat};

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use egui::{Rect, Ui, pos2, vec2};
use gelabber_client::{
    Channel, ChannelKind, Client, PostCard, SearchScope, ServerEmoji, TypingStyle,
};
use gelabber_i18n::{chat as texts, common};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::app::AppCtx;
use crate::screens::layout;
use crate::screens::settings::prefs;
use crate::screens::shell::row_menu;
use crate::screens::voice::{conversation, session};
use crate::text::{Block, TextStyle};
use crate::theme::Theme;
use crate::widgets::{AvatarFrame, Presence, TYPING_DOTS, typing_dots};
pub(crate) use actions::open_message_link;
/// The composer's text field in a channel (the floating view's tests).
#[cfg(test)]
pub(crate) use composer::edit_id as composer_field;
use composer::{ComposerAction, ComposerInput, ComposerState, ReplyCheck};
pub use composer::{Replying, Unsent};
use mentions::Member;
use own_emoji::OwnEmoji;
use pane::{ListAction, ListInput, PaneState, Start};
use row::RowAction;

/// `TYPING_BAR_PX` (ws/live.ts).
const TYPING_BAR: f32 = 28.0;
/// The bar in a closed conversation, in the composer's place.
const CLOSED_BAR: f32 = 76.0;

#[derive(Default)]
struct ChatState {
    panes: HashMap<Uuid, PaneState>,
    composers: HashMap<Uuid, ComposerState>,
    searches: HashMap<Uuid, search::SearchState>,
    /// A message shown in its context, per conversation.
    contexts: HashMap<Uuid, context::ContextState>,
    picker: emoji::PickerState,
    gif: gif::GifState,
    requests: Vec<ChatRequest>,
    /// "Nachricht weiterleiten" (GEL-151); it stays when the reader goes on
    /// to another conversation.
    forward: Option<forward::ForwardDialog>,
    bootstrapped: bool,
    /// The DM page shown last and the frame it was shown in.
    dm_shown: Option<(Uuid, u64)>,
    /// The DM the page fetched in this opening, and the account data's
    /// epoch it asked in.
    dm_asked: Option<(Uuid, u64)>,
    /// The account data's epoch the GIF status was asked in, and when that
    /// ask was seen to fail.
    gifs_asked: Option<(u64, Option<std::time::Instant>)>,
    /// As `gifs_asked`, for the favourite GIFs.
    gif_favourites_asked: Option<(u64, Option<std::time::Instant>)>,
    /// As `gifs_asked`, for the upload quota with the server's attachment
    /// limits (GEL-614).
    limits_asked: Option<(u64, Option<std::time::Instant>)>,
    /// The conversation shown last and the frame it was shown in.
    shown: Option<(Uuid, u64)>,
    /// The page a recording and what plays belong to (GEL-309).
    voice_page: Option<VoicePage>,
    /// The signed-in account all of this belongs to.
    account: Option<Uuid>,
    /// A message to show when its conversation opens next (the overview's
    /// "Geteilt"), per conversation.
    /// channel → the message to open at, and when it was asked for.
    jumps: HashMap<Uuid, (Uuid, std::time::Instant)>,
    /// The search of the whole server a channel opens with, asked for
    /// outside the chat (GEL-144): the channel, the field's text and when.
    search_asked: Option<(Uuid, String, std::time::Instant)>,
    /// The channel a message link asked for that this account does not
    /// see, and the frame its notice was shown in.
    denied: Option<(Uuid, u64)>,
    /// The invite cards' previews and joins (GEL-310).
    invites: invite_card::Invites,
}

fn chat_state(ctx: &egui::Context) -> Arc<Mutex<ChatState>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::unique("gelabber-chat-state"), || {
            Arc::new(Mutex::new(ChatState::default()))
        })
        .clone()
    })
}

/// The workspace data the chat needs: started once, like the shell does.
fn ensure_workspace(client: &Client, chat: &mut ChatState) {
    if !chat.bootstrapped {
        chat.bootstrapped = true;
        // The client core keeps its own session: restoring it also loads
        // the workspace (and starts the gateway).
        let (unknown, idle) = client.with_state(|s| {
            (
                s.session == gelabber_client::Session::Unknown && s.op("session").is_none(),
                !s.bootstrapped && s.op("bootstrap").is_none(),
            )
        });
        if unknown {
            client.restore_session();
        } else if idle {
            client.bootstrap();
        }
    }
    let (epoch, unknown, failed) = client.with_state(|s| {
        let unknown = s.gifs.is_none();
        (
            s.epoch(),
            unknown && s.op("gifs").is_none(),
            unknown && matches!(s.op("gifs"), Some(gelabber_client::OpState::Failed(_))),
        )
    });
    let now = std::time::Instant::now();
    if ask_again(&mut chat.gifs_asked, epoch, unknown, failed, now) {
        client.load_gif_status();
    }
    let (unknown, failed) = client.with_state(|s| {
        let on = s.gifs.as_ref().is_some_and(|g| g.enabled);
        let unknown = on && s.gif_favourites.is_none();
        (
            unknown && s.op("gif_favourites").is_none(),
            unknown
                && matches!(
                    s.op("gif_favourites"),
                    Some(gelabber_client::OpState::Failed(_))
                ),
        )
    });
    if ask_again(&mut chat.gif_favourites_asked, epoch, unknown, failed, now) {
        client.load_gif_favourites();
    }
    // The composer's limits come with the upload quota; until it is here,
    // or while it fails, the defaults, and the server refuses the rest.
    let (unknown, failed) = client.with_state(|s| {
        let unknown = s.upload_quota.is_none();
        (
            unknown && s.op("upload_quota").is_none(),
            unknown
                && matches!(
                    s.op("upload_quota"),
                    Some(gelabber_client::OpState::Failed(_))
                ),
        )
    });
    if ask_again(&mut chat.limits_asked, epoch, unknown, failed, now) {
        client.load_upload_quota();
    }
}

/// A failed ask of [`ask_again`] goes again after this long.
const ASK_RETRY: std::time::Duration = std::time::Duration::from_secs(30);
/// How long a request to open a channel at a message waits for its page
/// (`messageJump.ts`'s `JUMP_TTL_MS`).
const JUMP_TTL: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether to ask for what the composer needs of the server (the GIF
/// status, the upload quota with its limits): once per account data (a
/// sign-in drops it), and again [`ASK_RETRY`] after a failure.
fn ask_again(
    asked: &mut Option<(u64, Option<std::time::Instant>)>,
    epoch: u64,
    unknown: bool,
    failed: bool,
    now: std::time::Instant,
) -> bool {
    match asked {
        Some((e, failed_at)) if *e == epoch => {
            if !failed {
                *failed_at = None;
                return false;
            }
            match failed_at {
                None => {
                    *failed_at = Some(now);
                    false
                }
                Some(at) if now.duration_since(*at) >= ASK_RETRY => {
                    *failed_at = None;
                    true
                }
                Some(_) => false,
            }
        }
        _ if unknown || failed => {
            *asked = Some((epoch, None));
            true
        }
        _ => false,
    }
}

/// A page with players.
#[derive(Clone, Debug, PartialEq)]
enum VoicePage {
    Conversation(Uuid),
    /// Any page without a conversation, as a server's overview.
    Other(crate::route::Route),
}

impl ChatState {
    /// Leaving a page drops a recording, stops what plays and leaves a
    /// video's full screen.
    fn voice_at(&mut self, ctx: &egui::Context, call: &gelabber_call::Call, page: VoicePage) {
        if self.voice_page.as_ref() != Some(&page) {
            call.discard_recording();
            call.stop_audio();
            video_player::leave_full_screen(ctx);
            self.voice_page = Some(page);
        }
    }
}

/// After the pages of a pass: the one at `route` showed no conversation.
/// Then a video full screen, and pausing the videos no longer drawn.
pub fn voice_left(ctx: &egui::Context, call: &gelabber_call::Call, route: &crate::route::Route) {
    let state = chat_state(ctx);
    let mut chat = state.lock();
    let frame = ctx.cumulative_frame_nr();
    if chat.shown.is_none_or(|(_, at)| at != frame) {
        chat.voice_at(ctx, call, VoicePage::Other(route.clone()));
    }
    drop(chat);
    video_player::after_pages(ctx, call);
}

/// Another account signed in: the chat's drafts, files, hits and lists of
/// the one before are dropped, not shown to it or stored as its own.
pub fn switch_account(ctx: &egui::Context, user: Uuid) {
    let state = chat_state(ctx);
    let mut chat = state.lock();
    if chat.account != Some(user) {
        // A message link opened before any account was known is the
        // first one's.
        let jumps = if chat.account.is_none() {
            std::mem::take(&mut chat.jumps)
        } else {
            HashMap::new()
        };
        *chat = ChatState {
            account: Some(user),
            jumps,
            ..ChatState::default()
        };
    }
}

/// The unsent texts per conversation with what they answer
/// (messages/drafts.ts keeps them across restarts; the desktop app stores
/// them).
pub fn drafts(ctx: &egui::Context) -> HashMap<Uuid, Unsent> {
    chat_state(ctx)
        .lock()
        .composers
        .iter()
        .filter(|(_, c)| !c.draft.is_empty())
        .map(|(id, c)| {
            let (text, reply) = (c.draft.clone(), c.reply.clone());
            (*id, Unsent { text, reply })
        })
        .collect()
}

/// The conversations with an unsent draft (`hasDraft`: text beyond
/// whitespace, files or a GIF), for the sidebars' pencil.
pub fn with_drafts(ctx: &egui::Context) -> std::collections::HashSet<Uuid> {
    chat_state(ctx)
        .lock()
        .composers
        .iter()
        .filter(|(_, c)| !c.draft.trim().is_empty() || !c.files.is_empty() || c.gif.is_some())
        .map(|(id, _)| *id)
        .collect()
}

/// Whether a message is being edited in the conversation on screen. Leaving
/// a conversation ends its edit, so one left open elsewhere does not count.
pub fn editing(ctx: &egui::Context) -> bool {
    let state = chat_state(ctx);
    let chat = state.lock();
    let frame = ctx.cumulative_frame_nr();
    chat.shown
        .filter(|(_, at)| at + 1 >= frame)
        .and_then(|(channel, _)| chat.panes.get(&channel))
        .is_some_and(|pane| pane.editing.is_some())
}

/// The server's largest file and message (GEL-614); the defaults until the
/// upload quota is read.
fn attachment_limits(s: &gelabber_client::State) -> gelabber_client::AttachmentLimits {
    s.upload_quota
        .as_ref()
        .map(gelabber_client::UploadQuota::attachment_limits)
        .unwrap_or_default()
}

/// Puts stored drafts back where this run has none yet.
pub fn restore_drafts(ctx: &egui::Context, drafts: HashMap<Uuid, Unsent>) {
    let state = chat_state(ctx);
    let mut chat = state.lock();
    for (channel, unsent) in drafts {
        let composer = chat.composers.entry(channel).or_default();
        if composer.draft.is_empty() {
            composer.draft = unsent.text;
            composer.reply_check = unsent.reply.as_ref().map(ReplyCheck::of);
            composer.reply = unsent.reply;
        }
    }
}

/// What the chat asks the rest of the app to open: dialogs it does not own.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatRequest {
    /// The header's bell, drawn in `bell`.
    Notifications {
        channel: Uuid,
        server: Option<Uuid>,
        name: String,
        bell: Rect,
    },
    /// The DM header's person or someone who reacted there
    /// (`UserProfileDialog`).
    Profile { user: Uuid },
    /// Someone of a server who reacted (`MemberProfileDialog`, GEL-100).
    Member { server: Uuid, user: Uuid },
    /// The message menu's "Nachricht melden" (GEL-131): `name` is the
    /// author's.
    Report {
        message: Uuid,
        author: Uuid,
        name: String,
    },
    /// The message menu's "An Moderation melden" (GEL-136): `name` is the
    /// author's, `excerpt` the text in one line.
    Flag {
        message: Uuid,
        name: String,
        excerpt: String,
    },
}

/// Opens `channel` at `message` when its page shows next: a loaded
/// message is scrolled to, one that is not opens in its context (`jumpTo`).
pub fn open_at(ctx: &egui::Context, channel: Uuid, message: Uuid) {
    chat_state(ctx)
        .lock()
        .jumps
        .insert(channel, (message, std::time::Instant::now()));
}

/// Opens `channel` with the search of its whole server for what the member
/// `username` wrote, when its page shows next (`requestSearch`).
pub fn search_from(ctx: &egui::Context, channel: Uuid, username: &str) {
    let text = search_filters::put("", search_filters::Key::From, username);
    chat_state(ctx).lock().search_asked = Some((channel, text, std::time::Instant::now()));
}

/// Whether the page of `channel`, which the server does not list, says
/// "Kein Zugriff": a message link asked for it, in this opening.
fn denied(chat: &mut ChatState, channel: Uuid, frame: u64) -> bool {
    let fresh = chat
        .jumps
        .remove(&channel)
        .is_some_and(|(_, at)| at.elapsed() < JUMP_TTL);
    let kept = chat
        .denied
        .is_some_and(|(c, f)| c == channel && f + 1 >= frame);
    let shown = fresh || kept;
    chat.denied = shown.then_some((channel, frame));
    shown
}

/// Whether a request to open `channel` at a message (`peekMessageJump`) or
/// with a search (`peekSearchRequest`) waits: a voice channel's chat opens
/// for it.
pub fn open_pending(ctx: &egui::Context, channel: Uuid) -> bool {
    let chat = chat_state(ctx);
    let chat = chat.lock();
    let jump = chat.jumps.get(&channel).map(|(_, at)| at);
    let search = chat.search_asked.as_ref();
    let search = search.filter(|(c, ..)| *c == channel).map(|(.., at)| at);
    jump.into_iter()
        .chain(search)
        .any(|at| at.elapsed() < JUMP_TTL)
}

/// "Erwähnen" of the person menu (GEL-313): `@name ` into the composer of
/// `channel`, which takes the keyboard.
pub fn mention(ctx: &egui::Context, channel: Uuid, user: Uuid, name: &str) {
    chat_state(ctx)
        .lock()
        .composers
        .entry(channel)
        .or_default()
        .mention(name, user);
    ctx.request_repaint();
}

/// Requests since the last call, for whoever draws those dialogs.
pub fn take_requests(ctx: &egui::Context) -> Vec<ChatRequest> {
    std::mem::take(&mut chat_state(ctx).lock().requests)
}

/// What differs between a server channel, a post of a forum and a DM.
struct Conversation {
    channel: Uuid,
    server: Option<Uuid>,
    title: String,
    /// The forum this is (GEL-272), with its posts in the messages' place,
    /// or whose post this is.
    forum: Option<Channel>,
    post: Option<PostCard>,
    start: Start,
    /// Write and edit: `send_messages`, and in a text channel its
    /// "Schreiben" list ([`gelabber_client::ServerDetail::talks_in`],
    /// GEL-92).
    can_send: bool,
    /// Edit what one wrote: as `can_send`, and still in a closed post.
    can_edit: bool,
    /// The roles a text channel's "Schreiben" list lets write, when it
    /// leaves this account out although it holds `send_messages` (GEL-92):
    /// the composer names them.
    only_roles: Option<Vec<String>>,
    /// Why one's own timeout (GEL-113) or waiting period (GEL-157) holds
    /// back writing here, where one would write otherwise: the composer
    /// says it.
    held: Option<String>,
    /// It is the rules, which the composer leads to.
    rules: bool,
    /// A preview of the server as a role runs (GEL-110): nothing is sent
    /// or changed, and the messages take no actions.
    preview: bool,
    /// The previewed role writes here: the composer says nothing is sent
    /// instead of why one cannot write.
    preview_writes: bool,
    /// Add reactions: `Server::may_react` in a server (GEL-329), no flag
    /// in a DM. Taking one's own away needs none.
    can_react: bool,
    can_send_files: bool,
    /// Delete others' messages and take their reactions off (GEL-149):
    /// `manage_messages` in a server, never in a DM.
    can_moderate: bool,
    /// Pin and unpin messages (GEL-116): `Server::may_pin` in a server,
    /// both people in a DM one can write in.
    can_pin: bool,
    /// `moderate_members` in a server: the message menu bans the author of
    /// a message who is no member any more (GEL-121).
    can_ban: bool,
    can_everyone: bool,
    /// The members and, in a server, its roles (GEL-107).
    members: Vec<Member>,
    /// The server's own emoji (GEL-349); none in a DM.
    emoji: Vec<ServerEmoji>,
    peer: Option<DmPeer>,
    /// A group of friends (GEL-311), for the header.
    group: Option<GroupHead>,
    muted: bool,
    /// Who the `@…` suggestions offer: `members`, or in a channel limited
    /// to roles only who can read it, and the roles this account mentions
    /// with effect (GEL-107). Names in messages still resolve against every
    /// member and role.
    mentionable: Vec<Member>,
    /// Limited to roles: the header's lock.
    limited: bool,
    /// What a server's channel is for (GEL-186).
    topic: Option<String>,
    /// A DM that is still a message request (#563): its bar or note.
    request: Option<gelabber_client::DirectMessage>,
    /// Why a DM takes nothing new: its bar instead of the composer.
    closed: Option<Closed>,
    /// The chat of a voice channel (GEL-211) or of a conversation in its
    /// call (GEL-322), and whether it stands beside the stage (`true`) or in
    /// its place.
    voice_chat: Option<bool>,
}

impl Conversation {
    /// Messages of people the user blocks fold: in a server's channels and
    /// in a group (GEL-311), not in a DM, which a block closes.
    fn folds_blocked(&self) -> bool {
        self.server.is_some() || self.group.is_some()
    }

    /// The forum whose posts the page lists.
    fn list_of_posts(&self) -> Option<&Channel> {
        self.forum.as_ref().filter(|_| self.post.is_none())
    }

    /// The post of a media channel whose files stand above its replies
    /// (GEL-276); a blocked person's stay folded with their message.
    fn staged(&self, client: &Client) -> Option<&PostCard> {
        let blocked = |id| client.with_state(|s| s.blocks_user(id));
        self.post
            .as_ref()
            .filter(|post| !post.media.is_empty() && !blocked(post.author.id))
    }

    /// The conversation as the composer addresses it, "#allgemein": a voice
    /// channel and a post have no mark.
    fn placeholder(&self) -> String {
        if (self.server.is_some() && self.voice_chat.is_some()) || self.post.is_some() {
            return self.title.clone();
        }
        let mark = if self.server.is_some() { '#' } else { '@' };
        format!("{mark}{}", self.title)
    }
}

/// A group's faces in the header (GEL-311): two of its other members.
struct GroupHead {
    faces: Vec<(Uuid, String, Option<String>)>,
    count: usize,
}

/// The other person of a DM, for the header.
struct DmPeer {
    id: Uuid,
    name: String,
    avatar: Option<String>,
    presence: Presence,
    /// The account was deleted (GEL-291).
    deleted: bool,
}

/// Why a DM has a bar in the composer's place.
enum Closed {
    /// The user blocks the other person (#565).
    Blocked(Box<gelabber_client::DirectMessage>),
    /// The other person deleted their account (GEL-291): the conversation
    /// stays readable.
    PeerDeleted,
    /// The post takes no more replies (GEL-272); `may_open`: this account
    /// opens it again.
    Post { may_open: bool },
    /// A forum has posts, no messages of its own.
    Forum,
}

impl Closed {
    /// How tall what stands in the composer's place is.
    fn height(&self) -> f32 {
        match self {
            Self::Blocked(_) | Self::PeerDeleted => CLOSED_BAR,
            Self::Post { .. } => 48.0 + composer::BOTTOM,
            Self::Forum => 0.0,
        }
    }
}

/// The list goes to its end; a context shown for a jump closes.
fn show_latest(
    pane: &mut PaneState,
    contexts: &mut HashMap<Uuid, context::ContextState>,
    channel: Uuid,
) {
    pane.go_latest();
    if contexts.get(&channel).is_some_and(|x| x.query.is_none()) {
        contexts.remove(&channel);
    }
}

/// How the authors' names are drawn, by user id (GEL-82): in a server
/// channel with the member's roles (GEL-321), in a DM or a group each
/// person's own style.
fn author_styles(
    s: &gelabber_client::State,
    server: Option<Uuid>,
    channel: Uuid,
) -> HashMap<Uuid, gelabber_client::NameStyle> {
    use gelabber_client::NameStyle;
    if let Some(server) = server {
        let Some(detail) = s.detail(server) else {
            return HashMap::new();
        };
        return detail
            .members
            .iter()
            .map(|m| (m.user_id, NameStyle::member(m, detail)))
            .collect();
    }
    let peer = s.dm(channel).map(|dm| (dm.peer.id, &dm.peer.style));
    let group = s.group(channel).into_iter().flat_map(|g| &g.members);
    let mine = s.my_style();
    let me = s.me().map(|u| u.id).zip(mine.as_ref());
    peer.into_iter()
        .chain(group.map(|m| (m.id, &m.style)))
        .chain(me)
        .map(|(id, style)| (id, NameStyle::personal(style)))
        .collect()
}

/// The authors' avatar frames, by user id (GEL-335): in a server channel
/// its members', so an author who left has none, else the people's of the
/// DM or the group.
fn author_frames(
    s: &gelabber_client::State,
    server: Option<Uuid>,
    channel: Uuid,
) -> HashMap<Uuid, AvatarFrame> {
    let of = |id: Uuid, decoration: &Option<String>, accent: &Option<String>| {
        Some((
            id,
            AvatarFrame::of(decoration.as_deref(), accent.as_deref())?,
        ))
    };
    if let Some(server) = server {
        let members = s.detail(server).into_iter().flat_map(|d| &d.members);
        return members
            .filter_map(|m| of(m.user_id, &m.avatar_decoration, &m.accent_color))
            .collect();
    }
    let peer = s.dm(channel).map(|dm| (dm.peer.id, &dm.peer.frame));
    let group = s.group(channel).into_iter().flat_map(|g| &g.members);
    let me = s
        .me()
        .and_then(|u| of(u.id, &u.avatar_decoration, &u.accent_color));
    peer.into_iter()
        .chain(group.map(|m| (m.id, &m.frame)))
        .filter_map(|(id, frame)| Some((id, AvatarFrame::styled(frame)?)))
        .chain(me)
        .collect()
}

fn show_conversation(ui: &mut Ui, app: &mut AppCtx, conv: Conversation) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = theme.c;
    let page = ui.max_rect();
    crate::gradient::paint_page(ui.painter(), page);
    let chat = chat_state(ui.ctx());
    let mut chat = chat.lock();
    let chat = &mut *chat;
    let channel = conv.channel;
    let client = app.client;
    // Opening a conversation starts its list afresh (the web remounts the
    // pane): at the end or the first unread row, no menu, no edit.
    let frame = ui.ctx().cumulative_frame_nr();
    let fresh = chat
        .shown
        .is_none_or(|(c, f)| c != channel || f + 1 < frame);
    if fresh {
        chat.panes.insert(channel, PaneState::default());
        attachments::cover_again(ui.ctx());
        chat.contexts.remove(&channel);
        // So do the search and its hits.
        chat.searches.remove(&channel);
        // The composer's pickers close with the page that had them, as on
        // the web (a route change, back with Alt+←); the draft stays.
        if let Some(composer) = chat.composers.get_mut(&channel) {
            composer.emoji_open = false;
            composer.gif_open = false;
            // The note on files left out goes with the page, as on the
            // web, where the composer is mounted afresh (GEL-8).
            composer.set_file_error(None);
            composer.asked = None;
        }
        // Opened, the conversation takes what is typed next (GEL-143).
        chat.composers.entry(channel).or_default().open_focus = true;
        chat.picker = Default::default();
        chat.gif = Default::default();
    }
    chat.shown = Some((channel, frame));
    chat.voice_at(ui.ctx(), app.call, VoicePage::Conversation(channel));
    // A request no page took up in time is dropped, as on the web: a
    // later visit opens as usual. A link within the open conversation
    // leaves a way back.
    if let Some((id, at)) = chat.jumps.remove(&channel)
        && at.elapsed() < JUMP_TTL
    {
        let from = (!fresh).then(|| here(chat, channel, ui.input(|i| i.time)));
        jump_to(chat, client, channel, id, from);
    }
    let (pins_asked, pins_unseen) = client.with_state(|s| {
        let pins = s.pins.get(&channel);
        let asked = pins.is_some() || s.op(&format!("pins:{channel}")).is_some();
        (asked, pins.is_some_and(|pins| pins.unseen))
    });
    if conv.list_of_posts().is_none() && (fresh || !pins_asked) {
        client.load_pins(channel);
    }
    let me = client
        .with_state(|s| s.me().map(|u| u.id))
        .unwrap_or_default();
    let names = match conv.server {
        Some(_) => client.with_state(|s| mentions::shown_names(&conv.members, s)),
        None => mentions::names(&conv.members),
    };
    let channels = client.with_state(mentions::known_channels);
    let own = OwnEmoji {
        list: &conv.emoji,
        images: app.images,
    };
    // The server's roles for their mentions (GEL-107); a DM has none.
    let roles: HashMap<Uuid, content::RoleTag> = conv
        .server
        .and_then(|server| client.with_state(|s| s.detail(server).map(content::role_tags)))
        .unwrap_or_default();
    let (author_styles, author_frames) = client.with_state(|s| {
        (
            author_styles(s, conv.server, channel),
            author_frames(s, conv.server, channel),
        )
    });
    let gifs =
        composer::Gifs::from_enabled(client.with_state(|s| s.gifs.as_ref().map(|g| g.enabled)));
    let unsent = client.with_state(|s| {
        s.messages(channel)
            .map_or(0, |h| h.pending.iter().filter(|p| p.stopped()).count())
    });

    // Header.
    let search_state = chat.searches.entry(channel).or_default();
    search_state.settle();
    let field = header::search_id(channel);
    if let Some((_, text, at)) = chat.search_asked.take_if(|(c, ..)| *c == channel)
        && at.elapsed() < JUMP_TTL
    {
        search_state.open(ui, channel, text);
        // The field takes what is typed next, not the composer.
        chat.composers.entry(channel).or_default().open_focus = false;
    }
    search_state.focus_opened(ui.ctx(), channel);
    let people = search_people(client, &conv);
    let mut written = search_state
        .suggest
        .keys(ui, field, &mut search_state.text, &people);
    let panel = chat
        .panes
        .get(&channel)
        .and_then(|p| p.panel.as_ref())
        .filter(|_| !search_state.active(ui.input(|i| i.time)));
    let pins_open = matches!(panel, Some(Panel::Pins(_)));
    let details_open = matches!(panel, Some(Panel::Details(_)));
    details::settle(client, channel, details_open);
    // A DM's profile column (GEL-324): not for a deleted account, nor in a
    // window that folds the conversation list.
    let width = ui.ctx().content_rect().width();
    let profile = conv.voice_chat.is_none()
        && conv.peer.as_ref().is_some_and(|peer| !peer.deleted)
        && !layout::channels_narrow(width);
    // "Anrufen" (GEL-322), until the call runs: then the line under the
    // header has "Beitreten".
    let callable = conv.server.is_none()
        && conv.voice_chat.is_none()
        && conversation::people(app, channel) == 0
        && client.with_state(|s| s.callable(channel));
    let title = match (&conv.peer, &conv.group, conv.voice_chat) {
        (_, _, Some(column)) => header::Title::VoiceChat {
            name: &conv.title,
            column,
            members: conv.server.is_some(),
        },
        (Some(peer), ..) => header::Title::Dm {
            id: peer.id,
            name: &peer.name,
            avatar: peer.avatar.as_deref(),
            presence: peer.presence,
            deleted: peer.deleted,
        },
        (None, Some(group), None) => header::Title::Group {
            name: &conv.title,
            faces: &group.faces,
            count: group.count,
        },
        (None, None, None) => match (&conv.forum, &conv.post) {
            (Some(forum), Some(post)) => header::Title::Post {
                name: &conv.title,
                forum: forum.name(),
                closed: post.closed,
                following: (!conv.preview).then_some(post.following),
            },
            (forum, _) => header::Title::Channel {
                name: &conv.title,
                kind: forum.as_ref().map_or(ChannelKind::Text, |f| f.kind),
                limited: conv.limited,
            },
        },
    };
    let head = header::show(
        ui,
        page,
        channel,
        title,
        // Beside a voice channel's chat the stage's header has the toggle.
        if conv.server.is_some() && conv.voice_chat.is_none() {
            Some(header::Toggle::Members)
        } else {
            profile.then_some(header::Toggle::Profile)
        },
        conv.muted,
        conv.list_of_posts().is_none().then_some(header::Sent {
            pins: header::PinsButton {
                on: pins_open,
                unseen: pins_unseen,
            },
            details: details_open,
            call: callable,
        }),
        &mut search_state.text,
        app.images,
    );
    if head.search_changed {
        search_state.suggest.typed();
        written = true;
    }
    written |= search_state.suggest.show(
        ui,
        app.images,
        field,
        head.search_rect,
        &mut search_state.text,
        &people,
    );
    if written {
        search_state.changed(ui.input(|i| i.time));
    }
    search_state.read(&people);
    let in_field = ui.memory(|m| m.has_focus(field));
    search_state.ask(head.search_wide, in_field);
    if head.pins_clicked {
        search_state.text.clear();
        let pane = chat.panes.entry(channel).or_default();
        pane.panel = (!pins_open).then(|| Panel::Pins(Default::default()));
    }
    if head.details_clicked {
        search_state.text.clear();
        let pane = chat.panes.entry(channel).or_default();
        pane.panel = (!details_open).then(|| Panel::Details(Default::default()));
    }
    if head.call_clicked {
        session::call(ui.ctx(), app, channel);
    }
    if let Some(bell) = head.bell_clicked {
        // A post's notifications are its forum's, a voice channel's those
        // of its chat.
        let (channel, name) = match &conv.forum {
            Some(forum) => (forum.id, forum.name().to_owned()),
            None if conv.server.is_some() => (channel, conv.placeholder()),
            None => (channel, conv.title.clone()),
        };
        chat.requests.push(ChatRequest::Notifications {
            channel,
            server: conv.server,
            name,
            bell,
        });
    }
    if let (Some(server), Some(post)) = (conv.server, &conv.post) {
        if head.back_clicked {
            app.nav
                .navigate(&format!("/s/{server}/c/{}", post.forum_id));
        }
        if head.follow_clicked {
            client.follow_post(post.id, !post.following);
        }
        if let Some((anchor, true)) = head.menu {
            let owner = row_menu::Owner::Post(post.id);
            row_menu::open(ui.ctx(), owner, anchor, Some(header::menu_id(channel)));
        }
    }
    if head.peer_clicked && conv.group.is_some() {
        let name = client.with_state(|s| s.group(channel).and_then(|g| g.name.clone()));
        crate::screens::shell::groups::open(ui.ctx(), channel, name);
    } else if head.peer_clicked
        && layout::members_beside(width)
        && layout::profile_visible(ui.ctx())
    {
        crate::screens::shell::overlays::profile::focus_column(ui.ctx());
    } else if head.peer_clicked
        && let Some(peer) = conv.members.first()
    {
        chat.requests.push(ChatRequest::Profile { user: peer.id });
    }

    let revealed = chat
        .panes
        .get(&channel)
        .and_then(|pane| pane.revealed.get(&channel).cloned())
        .unwrap_or_default();
    let named_roles: Vec<Uuid> = roles.keys().copied().collect();
    let topic = conv.topic.as_deref().map(|text| topic::Topic {
        channel,
        text,
        guideline: conv.forum.is_some(),
        mentions: content::Mentions {
            names: &names,
            roles: &roles,
            channels: &channels,
            me: Some(me),
            everyone: false,
            mentions: &[],
            // Every role it names is drawn as one, though nobody was
            // notified.
            mention_roles: &named_roles,
            replied: None,
            own: Some(own),
            spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(conv.can_moderate),
        },
        revealed: &revealed,
        copied: chat
            .panes
            .get(&channel)
            .and_then(|pane| pane.copied)
            .filter(|(of, ..)| *of == channel)
            .map(|(_, n, copied, _)| (n, copied)),
    });

    // Who is live on the server: a pill in the header, on a narrow window
    // a strip under it (ChannelPage.tsx `LiveHint`).
    let mut top = page.top() + header::HEIGHT;
    let mut topic_right = head.search_left - 10.0;
    // The stage's header has the pill of a voice channel.
    if let Some(server) = conv.server.filter(|_| conv.voice_chat.is_none()) {
        let narrow = crate::screens::voice::hint::narrow(ui.ctx());
        if !narrow {
            let pill = crate::screens::voice::hint::pill_right(
                ui,
                app,
                server,
                head.search_left - 10.0,
                head.mid,
                head.title_right + 10.0,
            );
            topic_right = pill.map_or(topic_right, |left| left - 10.0);
        } else {
            let h = crate::screens::voice::hint::strip_height(app, server);
            let strip = Rect::from_min_size(pos2(page.left(), top), vec2(page.width(), h));
            crate::screens::voice::hint::strip(ui, app, server, strip);
            if h > 0.0 {
                // A new message's toast starts under it (GEL-513).
                crate::screens::shell::top_notices::report(ui.ctx(), "gelabber-live-hint", strip);
            }
            top += h;
        }
    }
    // A narrow window has the topic in the details alone.
    let mut topic_action = None;
    if let Some(topic) = &topic
        && !crate::screens::voice::hint::narrow(ui.ctx())
    {
        let open = &mut chat.panes.entry(channel).or_default().topic_open;
        let room = (head.title_right + 10.0, topic_right);
        topic_action = topic::line(ui, topic, room, head.mid, open);
    }
    if conv.server.is_none() && conv.voice_chat.is_none() {
        let under = Rect::from_min_max(pos2(page.left(), top), page.max);
        top += conversation::running(ui, app, channel, under);
    }
    if let Start::Post { tags, .. } = &conv.start
        && page.width() >= header::POST_ROOMY
    {
        let room = (head.title_right + 10.0, topic_right);
        forum::chips::line(
            ui,
            tags,
            room,
            head.mid,
            egui::Id::unique("gelabber-post-tags"),
        );
    }
    // "Lesestatus nicht gespeichert." with its retry (MessagePane.tsx).
    let read_failed = client.with_state(|s| s.messages(channel).is_some_and(|h| h.read_failed));
    if read_failed {
        let r = Rect::from_min_size(
            pos2(page.left() + 16.0, top + 8.0),
            vec2(page.width() - 32.0, 30.0),
        );
        if notice::inline_notice(ui, r, texts::pane_read_not_saved(), common::try_again()) {
            client.mark_read(channel);
        }
        top = r.bottom();
    }

    // The voice chat's narrow column beside the stage has the web's insets
    // there (design review F12): rows 16 in, the composer 12 from its sides
    // and its bottom.
    let column = conv.voice_chat == Some(true);
    let room_chat = conv.server.is_some() && conv.voice_chat.is_some();
    // The composer's field is 16 in from its pane: a pane 4 wider on each
    // side (clipped to the column) puts it 12 in.
    let composer_inset = if column { -4.0 } else { 0.0 };
    let online: Option<HashSet<Uuid>> = conv
        .server
        .filter(|_| conv.can_everyone)
        .and_then(|id| client.with_state(|s| Some(s.presence.get(&id)?.keys().copied().collect())));
    // Composer height first: the list gives way to it.
    let composer_input = ComposerInput {
        channel,
        placeholder: conv.placeholder(),
        voice: room_chat,
        bottom: if column { 12.0 } else { composer::BOTTOM },
        can_send: conv.can_send,
        only_roles: conv.only_roles.as_deref(),
        held: conv.held.as_deref(),
        rules: conv.rules,
        preview: conv.preview_writes,
        can_send_files: conv.can_send_files,
        polls: conv.request.is_none(),
        // A message request takes text alone (GEL-318): no GIF button.
        gifs: if conv.request.is_some() {
            composer::Gifs::Unknown
        } else {
            gifs
        },
        images: app.images,
        members: &conv.members,
        me: Some(me),
        keywords: conv.server.is_some() && conv.can_everyone,
        online: online.as_ref(),
        unsent,
        mentionable: &conv.mentionable,
        page_height: page.height(),
        limits: client.with_state(attachment_limits),
        schedules: client
            .with_state(|s| s.scheduled.is_some())
            .then(|| client.http().server_now()),
        recorder: app.call.has_voice_messages().then(|| app.call.recorder()),
        in_call: app.call.with_state(gelabber_call::in_call),
    };
    for (id, state) in &mut chat.composers {
        schedule::settle(state, client, *id);
    }
    let composer_state = chat.composers.entry(channel).or_default();
    settle_reply(ui.ctx(), composer_state, client, channel);
    // A message request (#563): the peer's waits for an answer in a bar
    // instead of the composer; the user's own says what may still go.
    let incoming = conv
        .request
        .as_ref()
        .filter(|dm| dm.request.is_some_and(|r| r.incoming));
    let note = conv
        .request
        .as_ref()
        .and_then(crate::screens::shell::friends::outgoing_note)
        .map(|note| {
            let block = crate::text::Block::wrapped(
                ui,
                &note,
                crate::text::META.line_height(1.5),
                c.muted,
                page.width() - 32.0,
            );
            (block, note)
        });
    // A recording ends with its bar, which alone can stop it: a right lost
    // meanwhile, a timeout or a closed DM takes it away.
    let records = conv.can_send && conv.can_send_files;
    if !records || incoming.is_some() || conv.closed.is_some() {
        app.call.discard_recording();
    }
    let note_h = note.as_ref().map_or(0.0, |(b, _)| b.height() + 8.0);
    let composer_h = if let Some(closed) = &conv.closed {
        closed.height()
    } else if let Some(dm) = &incoming {
        crate::screens::shell::friends::incoming_bar_height(ui, app, dm, page.width())
    } else {
        composer::height(
            ui.ctx(),
            composer_state,
            &composer_input,
            page.width() - 2.0 * composer_inset,
        ) + note_h
    };
    // How many messages are scheduled here, over whatever is below.
    let scheduled = if conv.preview {
        schedule::Line::default()
    } else {
        schedule::Line::of(client, channel)
    };
    let composer_h = composer_h + scheduled.height();
    // `.lr-toast-space` between the typing bar and the composer.
    let toasts = crate::toasts::space(ui.ctx());
    let below = if conv.list_of_posts().is_some() {
        0.0
    } else {
        toasts + toasts.min(12.0) + TYPING_BAR
    };
    // A window too low for the list leaves it none high, not less.
    let list_rect = Rect::from_min_max(
        pos2(page.left(), top),
        pos2(page.right(), (page.bottom() - composer_h - below).max(top)),
    );
    let typing_rect = Rect::from_min_size(
        pos2(page.left(), list_rect.bottom()),
        vec2(page.width(), TYPING_BAR),
    );

    let pad_x = if column {
        row::PAD_X_COLUMN
    } else {
        row::PAD_X
    };
    // The list, or the search hits over it.
    let now = client.http().server_now();
    conversation_keys(ui, chat, channel);
    let pane_state = chat.panes.entry(channel).or_default();
    settle_edit(ui.ctx(), pane_state, client, &conv);
    let searching = chat
        .searches
        .get_mut(&channel)
        .is_some_and(|s| s.active(ui.input(|i| i.time)));
    // A hit's context holds while its query is typed; a reply's while no
    // search runs (MessageSearch `opened`, MessagePane `contextTarget`).
    let typed = chat
        .searches
        .get(&channel)
        .map(|s| s.text.trim().to_owned())
        .unwrap_or_default();
    if chat
        .contexts
        .get(&channel)
        .is_some_and(|x| x.query.as_ref().is_some_and(|q| *q != typed))
    {
        chat.contexts.remove(&channel);
    }
    let showing_panel = !searching && pane_state.panel.is_some();
    let in_context = chat
        .contexts
        .get(&channel)
        .is_some_and(|x| x.query.is_some() == searching);
    let mut list_actions = Vec::new();
    let mut context_actions = Vec::new();
    let staged = conv.staged(client);
    let files_above = staged.and_then(|post| post.first_message_id);
    let mut stage_action = None;
    let list_rect = match staged {
        Some(post) if !searching && !showing_panel => {
            let editable = post.author.id == me && !conv.preview;
            let shown = prefs::get(ui.ctx()).spoilers.shown(conv.can_moderate);
            let (high, action) = forum::stage::show(ui, app, list_rect, post, (editable, shown));
            stage_action = action;
            Rect::from_min_max(list_rect.min + vec2(0.0, high), list_rect.max)
        }
        _ => list_rect,
    };
    if showing_panel {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        let input = pins::PinsInput {
            client,
            channel,
            names: &names,
            channels: &channels,
            images: app.images,
            now,
            fold: conv.folds_blocked(),
            can_pin: conv.can_pin,
            spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(conv.can_moderate),
        };
        let pane = chat.panes.entry(channel).or_default();
        let action = match &mut pane.panel {
            Some(Panel::Pins(state)) => pins::show(&mut child, list_rect, state, &input),
            Some(Panel::Details(state)) => {
                match details::show(
                    &mut child,
                    list_rect,
                    state,
                    &input,
                    app.call,
                    topic.as_ref(),
                ) {
                    Some(DetailsAction::Pins(action)) => Some(action),
                    Some(DetailsAction::Row(row)) => {
                        list_actions.push(ListAction::Row(row));
                        None
                    }
                    None => None,
                }
            }
            None => None,
        };
        match action {
            Some(pins::PinsAction::Close) => close_panel(ui, pane, channel),
            Some(pins::PinsAction::Jump(id)) => {
                let from = here(chat, channel, ui.input(|i| i.time));
                jump_to(chat, client, channel, id, Some(from));
            }
            Some(pins::PinsAction::Unpin(id)) => client.set_pin(channel, id, false),
            Some(pins::PinsAction::Reload) => client.load_pins(channel),
            None => {}
        }
    } else if in_context {
        let state = client.state();
        let input = ListInput {
            channel,
            state: &state,
            me,
            names: &names,
            roles: &roles,
            channels: &channels,
            own,
            can_send: conv.can_send,
            can_edit: conv.can_edit,
            can_react: conv.can_react,
            can_moderate: conv.can_moderate,
            actions: !conv.preview,
            start: conv.start.clone(),
            now,
            images: app.images,
            call: app.call,
            http: client.http(),
            client,
            invites: &chat.invites,
            fold: conv.folds_blocked(),
            // A context's rows have no bar.
            quick: &[],
            shift: false,
            members: &conv.members,
            mentionable: &conv.mentionable,
            author_styles: &author_styles,
            author_frames: &author_frames,
            keywords: conv.server.is_some() && conv.can_everyone,
            pad_x,
            files_above,
        };
        let view = chat.contexts.get_mut(&channel).expect("context state");
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        let revealed = chat
            .panes
            .get(&channel)
            .map(|p| p.revealed.clone())
            .unwrap_or_default();
        let back = chat.panes.get(&channel).is_some_and(|p| !p.back.is_empty());
        context_actions = context::show(
            &mut child, list_rect, client, channel, view, &input, &revealed, back,
        );
    } else if searching {
        let s = chat.searches.get_mut(&channel).expect("search state");
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list_rect));
        child.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        let place = search::Place {
            channel,
            all: (!conv.preview).then(|| conv.server.map_or(SearchScope::Dms, SearchScope::Server)),
            fold: conv.folds_blocked(),
            spoilers_shown: prefs::get(ui.ctx()).spoilers.shown(conv.can_moderate),
            here: match (&conv.forum, &conv.post) {
                (Some(forum), None) if forum.kind == ChannelKind::Media => search::Here::Media,
                (Some(_), None) => search::Here::Forum,
                (_, Some(_)) => search::Here::Post,
                (None, None) => search::Here::Conversation,
            },
        };
        let names = match conv.server {
            Some(_) => names.clone(),
            None => client.with_state(|s| {
                let peers = s.conversation_peers();
                let peers = peers
                    .iter()
                    .map(|p| Member::person(p.id, p.shown_name().to_owned()));
                let mut all = mentions::names(&peers.collect::<Vec<_>>());
                all.extend(names.clone());
                all
            }),
        };
        match search::show(
            &mut child,
            list_rect,
            client,
            &place,
            s,
            (&names, &roles, &channels, own),
            me,
            now,
            (&people, app.images, app.call),
        ) {
            Some(search::SearchAction::Media(media)) => {
                list_actions.push(ListAction::Row(RowAction::Media(media)));
            }
            Some(search::SearchAction::Close) => {
                s.text.clear();
                ui.memory_mut(|m| m.request_focus(header::search_id(channel)));
            }
            Some(search::SearchAction::Open {
                channel: of,
                message,
            }) if of == channel => {
                let query = s.text.trim().to_owned();
                chat.contexts
                    .insert(channel, context::ContextState::new(message, Some(query)));
            }
            Some(search::SearchAction::Open {
                channel: of,
                message,
            }) => {
                chat.jumps.insert(of, (message, std::time::Instant::now()));
                app.nav.navigate(&match conv.server {
                    Some(server) => crate::screens::shell::overview::chat_path(client, server, of),
                    None => format!("/d/{of}"),
                });
            }
            Some(search::SearchAction::OpenPost(post)) if post == channel => s.text.clear(),
            Some(search::SearchAction::OpenPost(post)) => {
                if let Some(server) = conv.server {
                    app.nav.navigate(&format!("/s/{server}/c/{post}"));
                }
            }
            None => {}
        }
    } else if let Some(of) = conv.list_of_posts() {
        let page = forum::Page {
            conv: &conv,
            forum: of,
            names: &names,
            channels: &channels,
            guideline: topic.as_ref(),
            now,
        };
        let asked = forum::show(ui, app, list_rect, &page);
        list_actions.extend(asked.map(|a| ListAction::Row(RowAction::Content(channel, a))));
    } else {
        let quick = pane_quick(ui.ctx(), me, pane_state);
        // As on the web, not while a message's menu is open.
        let shift = ui.input(|i| i.modifiers.shift) && pane_state.menu.is_none();
        let state = client.state();
        let input = ListInput {
            channel,
            state: &state,
            me,
            names: &names,
            roles: &roles,
            channels: &channels,
            own,
            can_send: conv.can_send,
            can_edit: conv.can_edit,
            can_react: conv.can_react,
            can_moderate: conv.can_moderate,
            actions: !conv.preview,
            start: conv.start.clone(),
            now,
            images: app.images,
            call: app.call,
            http: client.http(),
            client,
            invites: &chat.invites,
            fold: conv.folds_blocked(),
            quick: &quick,
            shift,
            members: &conv.members,
            mentionable: &conv.mentionable,
            author_styles: &author_styles,
            author_frames: &author_frames,
            keywords: conv.server.is_some() && conv.can_everyone,
            pad_x,
            files_above,
        };
        list_actions = pane::show(ui, list_rect, &input, pane_state);
    }
    list_actions.extend(stage_action.map(|a| ListAction::Row(RowAction::Media(a))));

    // Typing bar.
    if conv.list_of_posts().is_none() {
        let (typing, style) = client.with_state(|s| {
            let now = std::time::Instant::now();
            (s.typing_text(channel, now), s.typing_style_in(channel, now))
        });
        crate::gradient::paint_page(ui.painter(), typing_rect);
        paint_typing(ui, typing_rect.shrink2(vec2(22.0, 0.0)), &typing, style);
    }
    // The floating Live ends above it, clear of the toasts under it, and
    // hands its focus to the composer when it goes (GEL-147).
    let composer_field =
        (incoming.is_none() && conv.closed.is_none()).then(|| composer::edit_id(channel));
    crate::screens::voice::floating::set_floor(ui.ctx(), typing_rect.top(), composer_field);

    // Composer.
    let line_rect = Rect::from_min_size(
        pos2(page.left(), page.bottom() - composer_h),
        vec2(page.width(), scheduled.height()),
    );
    let composer_rect = Rect::from_min_max(line_rect.left_bottom(), page.max);
    let composer_state = chat.composers.entry(channel).or_default();
    let composer_actions = match (&conv.closed, incoming) {
        (Some(Closed::Blocked(dm)), _) => {
            crate::screens::shell::blocks::closed_bar(ui, app, composer_rect, dm);
            Vec::new()
        }
        (Some(Closed::PeerDeleted), _) => {
            crate::screens::shell::blocks::peer_deleted_bar(ui, composer_rect);
            Vec::new()
        }
        (Some(Closed::Post { may_open }), _) => {
            forum::closed_bar(ui, app, composer_rect, channel, *may_open);
            Vec::new()
        }
        (Some(Closed::Forum), _) => Vec::new(),
        (None, Some(dm)) => {
            crate::screens::shell::friends::incoming_bar(ui, app, composer_rect, dm);
            Vec::new()
        }
        (None, None) => {
            if let Some((note, text)) = &note {
                let rect = Rect::from_min_size(composer_rect.min, vec2(page.width(), note_h));
                crate::gradient::paint_page(ui.painter(), rect);
                // `role="status"`: screen readers hear the count change.
                let response = ui.interact(
                    rect,
                    egui::Id::unique("gelabber-request-note"),
                    egui::Sense::hover(),
                );
                crate::widgets::announce(&response, egui::Role::Status, text);
                note.paint(
                    ui.painter(),
                    pos2(composer_rect.left() + 16.0, composer_rect.top() + 4.0),
                );
            }
            if composer::takes_files(ui.ctx(), &composer_input) {
                crate::drops::chat_takes(ui.ctx(), page);
            }
            composer::show(
                ui,
                composer_rect.shrink2(vec2(composer_inset, 0.0)),
                composer_state,
                &composer_input,
            )
        }
    };
    if scheduled.height() > 0.0 {
        // The toasts sit above it, as above the composer.
        crate::toasts::set_anchor(ui.ctx(), line_rect.union(composer_rect));
        match scheduled.show(ui, line_rect.shrink2(vec2(composer_inset, 0.0)), channel) {
            Some(schedule::Pressed::ShowList) => {
                crate::screens::shell::overlays::open_scheduled(ui.ctx());
            }
            Some(schedule::Pressed::StopUpload) => client.stop_scheduling(channel),
            None => {}
        }
    }
    // `.lr-message-pane.is-drop-target`: a dashed accent outline 6px inside.
    // A forum's page has no composer to take them.
    if conv.closed.is_none() && composer::dropping(ui.ctx(), &composer_input) {
        let r = page.shrink(6.0 + 1.0);
        let stroke = egui::Stroke::new(2.0, Theme::of(ui.ctx()).c.accent.gamma_multiply(0.7));
        let corners = [
            r.left_top(),
            r.right_top(),
            r.right_bottom(),
            r.left_bottom(),
            r.left_top(),
        ];
        ui.painter()
            .extend(egui::Shape::dashed_line(&corners, stroke, 6.0, 6.0));
    }

    // The rows' requests, now that the state lock is released.
    for action in context_actions {
        match action {
            context::ContextAction::Hits => {
                chat.contexts.remove(&channel);
            }
            context::ContextAction::Chat => {
                chat.contexts.remove(&channel);
                if let Some(s) = chat.searches.get_mut(&channel)
                    && !s.text.is_empty()
                {
                    s.text.clear();
                    ui.memory_mut(|m| m.request_focus(header::search_id(channel)));
                }
            }
            context::ContextAction::Latest => {
                chat.contexts.remove(&channel);
                chat.panes.entry(channel).or_default().go_latest();
            }
            context::ContextAction::Back => go_back(chat, client, channel),
            context::ContextAction::Join(id, offset) => {
                chat.contexts.remove(&channel);
                chat.panes.entry(channel).or_default().place_at = Some((id, offset));
            }
            context::ContextAction::Row(RowAction::JumpTo(id)) => {
                let from = chat
                    .contexts
                    .get(&channel)
                    .map(context::ContextState::place);
                jump_to(chat, client, channel, id, from);
            }
            context::ContextAction::Row(row) => list_actions.push(ListAction::Row(row)),
        }
    }
    for text in attachments::take_download_errors(ui.ctx()) {
        app.toasts.error(text);
    }
    let requests = crate::screens::discover::requests_version(ui.ctx());
    chat.invites.follow_requests(requests);
    chat.invites.retry_failed(ui.ctx());
    // An invite card's join: the server opens, as from the invite page.
    for joined in chat.invites.take_joined() {
        match joined {
            invite_card::Joined::Open(server) => {
                client.refresh_servers();
                app.nav.navigate(&format!("/s/{server}"));
            }
            invite_card::Joined::Refused(text) => app.toasts.error(text),
        }
    }
    let now_t = ui.input(|i| i.time);
    let topic_action = topic_action.map(|a| ListAction::Row(RowAction::Content(channel, a)));
    for action in list_actions.into_iter().chain(topic_action) {
        match action {
            ListAction::LoadOlder => client.load_older(channel),
            ListAction::MarkRead => {
                if ui.ctx().input(|i| i.focused) {
                    client.mark_read(channel);
                }
            }
            ListAction::MarkReadNow => {
                client.mark_read(channel);
                if let Some(pane) = chat.panes.get_mut(&channel) {
                    pane.hold = None;
                }
            }
            ListAction::Reload => client.reload_channel(channel),
            ListAction::Row(RowAction::JumpTo(id)) => {
                let from = chat.panes.get(&channel).map(PaneState::place);
                jump_to(chat, client, channel, id, from);
            }
            ListAction::Back => go_back(chat, client, channel),
            ListAction::Start(action) => {
                if let Some(server) = conv.server {
                    start_note::run(ui.ctx(), app, server, channel, action);
                }
            }
            ListAction::Dm(action) => {
                let Start::Dm { name, note, .. } = &conv.start else {
                    continue;
                };
                match action {
                    dm_note::DmAction::Profile => {
                        chat.requests.push(ChatRequest::Profile { user: note.peer });
                    }
                    dm_note::DmAction::Wave => {
                        client.send_message(channel, dm_note::WAVE, None);
                        let pane_state = chat.panes.entry(channel).or_default();
                        pane_state.waving = true;
                        show_latest(pane_state, &mut chat.contexts, channel);
                    }
                    _ => dm_note::run(ui.ctx(), app, note.peer, name, action),
                }
            }
            ListAction::Row(RowAction::Invite(action)) => match action {
                invite_card::InviteAction::Join(code) => chat.invites.join(client, &code),
                invite_card::InviteAction::Request(code) => {
                    app.nav.navigate(&format!("/invite/{code}"));
                }
                invite_card::InviteAction::Open(server) => {
                    app.nav.navigate(&format!("/s/{server}"));
                }
            },
            ListAction::Row(action) => {
                let pane_state = chat.panes.entry(channel).or_default();
                let composer_state = chat.composers.entry(channel).or_default();
                row_action(ui, app, &conv, pane_state, composer_state, action, now_t);
            }
        }
    }
    let pane_state = chat.panes.entry(channel).or_default();
    let composer_state = chat.composers.entry(channel).or_default();
    let mut edited = None;
    for action in composer_actions {
        match action {
            ComposerAction::Send {
                text,
                reply,
                files,
                gif,
            } => {
                if let Some(gif) = gif {
                    client.send_gif(channel, &text, *gif, reply);
                } else if files.is_empty() {
                    client.send_message(channel, &text, reply);
                } else {
                    client.send_files(channel, &text, files, reply);
                }
                show_latest(pane_state, &mut chat.contexts, channel);
            }
            ComposerAction::Replace { find, by } => {
                match text_commands::replace(client, pane_state, &conv, me, &find, &by) {
                    Ok(id) => {
                        edited = Some(id);
                        composer_state.clear_draft();
                        client.stop_typing();
                    }
                    Err(why) => app.toasts.notify(why.text()),
                }
            }
            ComposerAction::React(emoji) => {
                let now = ui.input(|i| i.time);
                match text_commands::react(ui.ctx(), client, pane_state, &conv, me, &emoji, now) {
                    Ok(()) => {
                        show_latest(pane_state, &mut chat.contexts, channel);
                        composer_state.clear_draft();
                        client.stop_typing();
                    }
                    Err(why) => app.toasts.notify(why.text()),
                }
            }
            ComposerAction::Schedule {
                text,
                reply,
                files,
                at,
            } => client.schedule_message(channel, &text, files, reply, at),
            ComposerAction::Record => app.call.start_recording(),
            ComposerAction::DiscardRecording => app.call.discard_recording(),
            ComposerAction::SendRecording(reply) => {
                let sender = client.clone();
                app.call.finish_recording(move |recording| {
                    sender.send_files(channel, "", vec![voice_file(recording)], reply);
                });
                show_latest(pane_state, &mut chat.contexts, channel);
            }
            ComposerAction::Typing(text) => client.typing_input(channel, &text),
            ComposerAction::StopTyping => client.stop_typing(),
            ComposerAction::EditLast => {
                let last = client.with_state(|s| {
                    s.messages(channel).and_then(|h| {
                        h.messages
                            .iter()
                            .rev()
                            .find(|m| m.author.id == me && m.text_editable())
                            .map(|m| (m.id, m.content.clone()))
                    })
                });
                if let Some((id, content)) = last
                    && conv.can_send
                {
                    pane_state.edit_message(id, &content, &conv.members);
                    pane_state.focus = Some(id);
                }
            }
            ComposerAction::Gif(search) => {
                composer_state.gif_open = true;
                chat.gif = gif::GifState::searching(&search);
            }
            ComposerAction::Message(name) => {
                crate::screens::shell::dialogs::open_new_message_to(ui.ctx(), &name);
            }
            ComposerAction::Poll(question) => {
                composer_state.poll = Some(poll_dialogs::CreatePoll::new(&question));
            }
            ComposerAction::ShowRules => {
                if let Some(server) = conv.server {
                    crate::screens::shell::rules::open(ui.ctx(), server);
                }
            }
            ComposerAction::ShowUnsent => {
                let first = client.with_state(|s| {
                    s.messages(channel)
                        .and_then(|h| h.pending.iter().find(|p| p.stopped()).map(|p| p.nonce))
                });
                if let Some(id) = first {
                    pane_state.focus = Some(id);
                }
            }
        }
    }

    if let Some(id) = edited {
        jump_to(chat, client, channel, id, None);
    }

    let overlay_open = overlay_open(ui.ctx(), chat, channel);
    overlays(ui, app, &conv, chat, me, &names, &channels);
    // A theme tried on ends before Esc does anything here (GEL-224).
    if !overlay_open {
        crate::screens::settings::themes::escape_preview(ui.ctx());
    }
    // Esc in a voice channel's empty composer goes back to the stage
    // (design review F8): covering it, the chat closes; beside it, the
    // focus goes to the stage's Chat button. A draft, a file or a reply
    // keep Esc for the composer.
    let mut leave = false;
    if let Some(column) = conv.voice_chat
        && !overlay_open
    {
        let edit_id = egui::Id::unique(("gelabber-composer", channel));
        let was_in = ui.memory(|m| m.has_focus(edit_id) || m.had_focus_last_frame(edit_id));
        let empty = chat.composers.get(&channel).is_none_or(|c| {
            c.draft.is_empty()
                && c.files.is_empty()
                && c.gif.is_none()
                && c.reply.is_none()
                && c.file_error.is_none()
        });
        if was_in
            && empty
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if column {
                let toggle = crate::screens::voice::chat::toggle_id();
                ui.memory_mut(|m| m.request_focus(toggle));
            } else {
                leave = true;
            }
        }
    }
    // Esc nobody else used closes the panel, or marks the conversation
    // read; Shift+Esc the
    // server, with the menu's notice and its "Rückgängig" (GEL-225). Not
    // while the search hits are shown, as on the web.
    if !overlay_open && !searching && conv.list_of_posts().is_none() {
        let (esc, shift) = ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Escape) {
                (true, true)
            } else {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    false,
                )
            }
        });
        if esc {
            if showing_panel {
                close_panel(ui, chat.panes.entry(channel).or_default(), channel);
                return head.close_clicked || leave;
            }
            match (shift, conv.server) {
                (true, Some(server)) => {
                    let name = client
                        .with_state(|s| s.server(server).map(|x| x.name.clone()))
                        .unwrap_or_default();
                    client.mark_read_with_undo(
                        gelabber_client::ReadTarget::Server(server),
                        gelabber_i18n::notifications::done_marked_read(&name),
                    );
                }
                _ => client.mark_read(channel),
            }
            if let Some(pane) = chat.panes.get_mut(&channel) {
                pane.unread_count = None;
                pane.hold = None;
            }
        }
    }
    head.close_clicked || leave
}

/// Back from the pin list or the details, the keyboard on its button.
fn close_panel(ui: &Ui, pane: &mut PaneState, channel: Uuid) {
    if let Some(panel) = pane.panel.take() {
        ui.memory_mut(|m| m.request_focus(panel.button(channel)));
    }
}

/// Whether a menu, picker, dialog or popover of the page or over it is open:
/// it owns the keys.
fn overlay_open(ctx: &egui::Context, chat: &ChatState, channel: Uuid) -> bool {
    let pane = chat.panes.get(&channel);
    let composer = chat.composers.get(&channel);
    video_player::full_screen_open(ctx)
        || pane.is_some_and(|p| {
        p.menu.is_some()
            || p.lightbox.is_some()
            || p.text_view.is_some()
            || p.alt.is_some()
            || p.edit_ui.time.is_some()
            || p.picker.is_some()
            || p.edit_ui.emoji_open
            || p.confirm_delete.is_some()
            || p.confirm_pin.is_some()
            || p.confirm_end_poll.is_some()
            || p.poll_voters.is_some()
            || p.reactors.is_some()
    }) || composer.is_some_and(|c| {
        c.alt.is_some() || c.time.is_some() || c.poll.is_some() || c.gif_open || c.emoji_open
    })
        // A dialog over the page (quick switcher, profile…) owns Esc.
        || ctx.memory(|m| m.top_modal_layer().is_some())
        // So does a menu or popover, also one drawn after the page (the
        // call bar's), as Popover.tsx stops the key on the web.
        || crate::widgets::popover::any_open(ctx)
}

/// Whom a filter of the search can name: the server's members, or whoever
/// has a DM with the reader, and the reader.
fn search_people(client: &Client, conv: &Conversation) -> Vec<Member> {
    let here = conv.members.iter().filter(|m| m.is_person()).cloned();
    if conv.server.is_some() {
        return here.collect();
    }
    client.with_state(|s| {
        let peers = s.conversation_peers();
        let known: Vec<Uuid> = peers.iter().map(|p| p.id).collect();
        let me = here.filter(|m| !known.contains(&m.id));
        let peers = peers.into_iter().filter(|peer| !peer.deleted).map(|peer| {
            Member::person(peer.id, peer.name).with_face(mentions::Face {
                username: None,
                avatar: peer.avatar_url,
                nickname: None,
                account: None,
                bot: false,
            })
        });
        me.chain(peers).collect()
    })
}

/// GEL-213: Umschalt+Bild↑ to the first unread message, Umschalt+Bild↓ and
/// Strg+Ende to the newest (`pane::conversation_key`), from a reply's
/// context too; not under an overlay, nor over the search hits.
fn conversation_keys(ui: &Ui, chat: &mut ChatState, channel: Uuid) {
    let now = ui.input(|i| i.time);
    let searching = chat
        .searches
        .get_mut(&channel)
        .is_some_and(|s| s.active(now));
    if searching || overlay_open(ui.ctx(), chat, channel) {
        return;
    }
    let focus = match ui.memory(|m| m.focused()) {
        Some(id) if egui::TextEdit::load_state(ui.ctx(), id).is_some() => {
            let empty = if id == composer::edit_id(channel) {
                chat.composers
                    .get(&channel)
                    .is_none_or(|c| c.draft.is_empty())
            } else if id == header::search_id(channel) {
                chat.searches
                    .get(&channel)
                    .is_none_or(|s| s.text.is_empty())
            } else {
                false
            };
            if empty {
                pane::Focus::EmptyField
            } else {
                pane::Focus::TextField
            }
        }
        _ => pane::Focus::Elsewhere,
    };
    let Some(jump) = ui
        .ctx()
        .input_mut(|i| pane::take_conversation_key(i, focus))
    else {
        return;
    };
    chat.contexts.remove(&channel);
    let pane = chat.panes.entry(channel).or_default();
    match jump {
        pane::Jump::FirstUnread => {
            pane.panel = None;
            pane.to_unread = true;
        }
        pane::Jump::Latest => pane.go_latest(),
    }
}

/// Consumes `key` pressed without any modifier. egui's `consume_key`
/// ignores an extra Shift, so Shift+Enter would send instead of breaking the line.
fn consume_plain(input: &mut egui::InputState, key: egui::Key) -> bool {
    let before = input.events.len();
    input.events.retain(|event| {
        !matches!(
            event,
            egui::Event::Key { key: k, modifiers, pressed: true, .. }
                if *k == key && modifiers.matches_exact(egui::Modifiers::NONE)
        )
    });
    input.events.len() != before
}

/// The typing line: the dots in `style` before `text`, nothing without one.
pub(crate) fn paint_typing(ui: &Ui, rect: Rect, text: &str, style: Option<TypingStyle>) {
    let Some(style) = style else { return };
    let c = Theme::of(ui.ctx()).c;
    let left = pos2(rect.left(), rect.center().y);
    typing_dots(ui, left, style, c.muted);
    let x = left.x + TYPING_DOTS.x + 7.0;
    let mut job = crate::text::job(
        text,
        TextStyle::new(12.0, 400.0, 1.5),
        c.muted,
        Some(rect.right() - x),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let block = Block::new(ui, job, TextStyle::new(12.0, 400.0, 1.5));
    block.paint(ui.painter(), pos2(x, rect.center().y - 9.0));
}

#[cfg(test)]
mod tests_blocks;
#[cfg(test)]
mod tests_bookmarks;
#[cfg(test)]
mod tests_details;
#[cfg(test)]
mod tests_dm_start;
#[cfg(test)]
mod tests_edits;
#[cfg(test)]
pub(crate) mod tests_forums;
#[cfg(test)]
mod tests_forwards;
#[cfg(test)]
mod tests_gifs;
#[cfg(test)]
mod tests_helpers;
#[cfg(test)]
mod tests_images;
#[cfg(test)]
mod tests_joins;
#[cfg(test)]
mod tests_jumps;
#[cfg(test)]
mod tests_links;
#[cfg(test)]
mod tests_media;
#[cfg(test)]
mod tests_message_content;
#[cfg(test)]
mod tests_message_display;
#[cfg(test)]
mod tests_moderation;
#[cfg(test)]
mod tests_new_post;
#[cfg(test)]
mod tests_open;
#[cfg(test)]
mod tests_people;
#[cfg(test)]
mod tests_pins;
#[cfg(test)]
mod tests_polls;
#[cfg(test)]
mod tests_profile_column;
#[cfg(test)]
mod tests_reactions;
#[cfg(test)]
mod tests_schedule;
#[cfg(test)]
mod tests_search;
#[cfg(test)]
mod tests_text_files;
#[cfg(test)]
mod tests_theme_file;
#[cfg(test)]
mod tests_topic;
#[cfg(test)]
mod tests_uploads;
#[cfg(test)]
mod tests_video;
#[cfg(test)]
mod tests_voice;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "tests_pages.rs"]
mod page_tests;
