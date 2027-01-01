//! Everything the interface draws, in one place it reads each frame
//! ([`crate::Client::state`]). Only the client runtime writes it; the
//! reducers here are pure so they are tested without a server.

mod active_calls;
mod arrivals;
mod badges;
mod dm_list;
mod history;
mod live;
mod live_previews;
mod mentions;
mod operator;
mod outgoing;
mod presence;
mod requests;
mod rings;
mod shared;
mod voice;
mod whiteboard;

pub use active_calls::{ActiveCall, ActiveRow, CallPerson, PersonCall, fresh_rows, held_rows};
pub use arrivals::Arrivals;
pub use dm_list::{dm_list_order, dm_recency_order};
pub use history::{Apart, ChannelMessages, excerpt, plain_excerpt};
pub use live::{LIVE_NOTICE_COOLDOWN_MS, LIVE_ROSTER_GRACE_MS, LiveStart, LiveStarts};
pub(crate) use live_previews::LiveKey;
pub use live_previews::{LivePicture, PREVIEW_KEPT};
pub use mentions::{MentionRead, Mentions};
pub use outgoing::{
    OutgoingFile, PendingMessage, SendError, SendStage, SendStatus, StoredSend, UploadState,
    connection_lost, rejected_uploads,
};
pub use presence::{MemberGroup, MemberHeading};
pub use requests::{RequestArrival, RequestKind};
pub use rings::{CALL_RINGS_FOR, CallAnswers, OpenRing, RING_FOR, Ring, conversation_call};
pub use shared::{SharedList, SharedRead};
pub(crate) use whiteboard::{BoardChange, BoardWriteKind};
pub use whiteboard::{BoardCursor, CURSOR_KEPT, Whiteboard};

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gelabber_i18n::{chat, dms, forums, friends, polls, servers, settings, shell};
use uuid::Uuid;

use crate::gateway::{GatewayStatus, Refusal};
use crate::http::ApiError;
use crate::models::*;
use crate::preview::Preview;

/// Whose profile, and the server it was read for (GEL-94).
pub type ProfileOf = (Uuid, Option<Uuid>);

/// The op key of reading a profile.
pub fn profile_op(user: Uuid, server: Option<Uuid>) -> String {
    match server {
        Some(server) => format!("profile:{user}:{server}"),
        None => format!("profile:{user}"),
    }
}

/// Someone typing in a conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typist {
    /// When they stop, unless they type on.
    pub until: Instant,
    pub style: TypingStyle,
}

/// Remote typing entries expire after the last `on: true` (`TYPING_TTL_MS`).
pub const TYPING_TTL: Duration = Duration::from_millis(6_000);
/// First page and every older page (`messages/rules.ts`).
pub const PAGE_SIZE: u32 = 50;
/// The server counts unread messages up to this many.
pub const UNREAD_COUNTED: i64 = 100;
/// Deleted ids kept per conversation, so a page read before the delete
/// does not bring the message back (the web's revision floors).
const TOMBSTONES: usize = 256;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Session {
    /// Not asked yet, or the check failed (see `State::session_error`).
    #[default]
    Unknown,
    Anonymous,
    Authenticated(Box<User>),
}

/// Progress of a named command (`"login"`, `"send"`, …) for forms and
/// spinners.
#[derive(Clone, Debug, PartialEq)]
pub enum OpState {
    Pending,
    Done,
    Failed(ApiError),
}

impl PartialEq for ApiError {
    fn eq(&self, other: &Self) -> bool {
        self.to_string() == other.to_string() && self.code() == other.code()
    }
}

/// The messages saved for later, while their list is open: what can be
/// read of them changes without a frame, so none is kept for later.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum SavedView {
    #[default]
    Closed,
    /// Open and not read yet.
    Loading,
    /// The newest bookmark first.
    Shown(Vec<SavedRow>),
}

/// What the user looks at; drives topics, read marks and badges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub server: Option<Uuid>,
    /// A text channel of `server`, or a DM when `server` is `None`.
    pub channel: Option<Uuid>,
}

/// The toast's first words when an optimistic write fails
/// (`notifyError(error, failed)`), by op key; `None`: no toast.
pub fn failure_text(op: &str) -> Option<&'static str> {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    Some(match kind {
        "server_update"
        | "member_permissions"
        | "default_notify_level"
        | "afk"
        | "system_channel"
        | "welcome_text"
        | "rules_text"
        | "rules_required"
        | "adult" => servers::error_server_not_saved(),
        "accept_rules" => servers::error_rules_not_accepted(),
        "acknowledge" => servers::error_content_not_confirmed(),
        "ask_rules_again" => servers::error_rules_not_asked_again(),
        "delete_server" => servers::error_server_not_deleted(),
        "leave" => servers::error_server_not_left(),
        "create_category" => servers::error_category_not_created(),
        "category" => servers::error_category_not_saved(),
        "delete_category" => servers::error_category_not_deleted(),
        "create_channel" => servers::error_channel_not_created(),
        "channel" => servers::error_channel_not_saved(),
        "delete_channel" => servers::error_channel_not_deleted(),
        "forum_tags" => forums::tags_not_saved(),
        "post_follow" | "post_pin" | "post_close" => forums::post_not_saved(),
        "post_delete" => forums::post_not_deleted(),
        // Creating a post and changing its title or tags fail in their
        // dialogs.
        "revoke" => servers::error_invite_not_revoked(),
        "kick" => servers::error_member_not_kicked(),
        "ban" => servers::error_member_not_banned(),
        "unban" => servers::error_member_not_unbanned(),
        "timeout" => servers::error_member_not_timed_out(),
        "lift_timeout" => servers::error_timeout_not_lifted(),
        "nickname_reset" => servers::error_nickname_not_reset(),
        "whiteboard_clear" => gelabber_i18n::whiteboard::not_cleared(),
        "pause_joins" => servers::error_joins_not_paused(),
        "resume_joins" => servers::error_joins_not_resumed(),
        "choose_role" => servers::error_member_roles_not_saved(),
        crate::ARRANGE_RAIL => shell::rail_not_saved(),
        crate::MOVE_IN_LIST => servers::error_not_moved(),
        "voice_disconnect" => gelabber_i18n::voice::error_not_disconnected(),
        "voice_move" => gelabber_i18n::voice::error_not_moved(),
        "voice_mute" => gelabber_i18n::voice::error_mute_not_changed(),
        "voice_deafen" => gelabber_i18n::voice::error_deafen_not_changed(),
        "edit" => chat::row_edit_failed(),
        "delete" => chat::delete_failed(),
        "pin" => chat::pins_not_pinned(),
        "unpin" => chat::pins_not_unpinned(),
        "bookmark" => chat::bookmarks_not_saved(),
        "unbookmark" => chat::bookmarks_not_removed(),
        // No `reminder`: setting one fails in its dialog.
        "reminder_done" => chat::bookmarks_reminder_not_done(),
        "event_going" => servers::events_going_not_saved(),
        "react" => chat::reactions_not_saved(),
        "react_remove" => chat::reactions_not_removed(),
        "poll_vote" => polls::vote_failed(),
        "poll_end" => polls::end_failed(),
        "alt" => chat::alt_save_failed(),
        "gif_star" => chat::gif_star_failed(),
        "dm" => dms::open_failed(),
        "dm_pin" => dms::row_not_pinned(),
        "dm_unpin" => dms::row_not_unpinned(),
        "dm_close" => dms::row_not_closed(),
        // Creating, renaming and adding fail in their dialogs.
        "group_leave" => dms::group_not_left(),
        "friend_send" => friends::send_failed(),
        "friend_accept" | "friend_decline" | "friend_withdraw" | "friend_remove" | "dm_accept"
        | "dm_decline" => friends::action_failed(),
        "friend_code_new" => friends::code_regenerate_failed(),
        // A row menu's choices; the dialog shows its own failure.
        "notify_menu" => shell::row_menu_not_saved(),
        "read" | "read_all" => shell::row_menu_not_marked_read(),
        "unread" | "read_restore" => chat::pane_read_not_saved(),
        "presence_mode" => shell::presence_mode_not_saved(),
        "recent_avatar_remove" => settings::profile_recent_not_removed(),
        _ => return None,
    })
}

/// The fields whose errors the op's form shows at the field itself, by op
/// key: no toast says them a second time (the web's `useFriendAction`
/// with `shownFields`, GEL-265).
pub fn form_fields(op: &str) -> &'static [&'static str] {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    match kind {
        // Only "Freund hinzufügen" sends a code or a username.
        "friend_send" => &["code", "username"],
        "welcome_text" => &["welcome_text"],
        "rules_text" => &["rules_text"],
        _ => &[],
    }
}

/// What a `not_found` means for a failed write by op key, where the
/// generic "Das gibt es nicht mehr." says too little
/// (`notifyError(error, failed, gone)`).
pub fn gone_text(op: &str) -> Option<&'static str> {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    match kind {
        // The message, its conversation or your access to it is gone.
        "react" | "react_remove" | "poll_vote" | "poll_end" => Some(chat::reactions_gone()),
        "gif_star" => Some(chat::send_gif_gone()),
        _ => None,
    }
}

/// Where someone sits in voice (`voice/roster.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceOccupant {
    pub channel_id: Uuid,
    pub muted: bool,
    pub deafened: bool,
    /// Muted for everyone by a moderator (GEL-145); `muted` stays the
    /// person's own choice.
    pub moderator_muted: bool,
    /// Deafened for everyone by a moderator (GEL-145).
    pub moderator_deafened: bool,
    pub camera: bool,
    /// Their seat in the room view, from 0 (GEL-205).
    pub seat: Option<u8>,
}

/// The call in an occupied voice channel (GEL-162).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceCall {
    /// When it began, on the server's clock (ms); `None` when the server
    /// does not know.
    pub since: Option<i64>,
    /// The same moment on this device's clock, fixed when the call was first
    /// heard of, so the duration runs evenly.
    pub started_at: Option<Timestamp>,
    pub status: Option<String>,
}

/// What the user may do with the status of a voice channel (GEL-162).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusRights {
    pub set: bool,
    pub clear: bool,
}

/// How full a voice channel with a user limit is (GEL-158).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occupancy {
    pub people: usize,
    pub limit: u8,
}

impl Occupancy {
    pub fn is_full(self) -> bool {
        self.people >= usize::from(self.limit)
    }
}

/// Names in one line of a rail tooltip; the others are counted ("+2")
/// (`RAIL_CALL_NAMES_MAX`, web/src/voice/railCalls.ts).
pub const RAIL_CALL_NAMES_MAX: usize = 3;
/// Voice channels one rail tooltip lists; the others are counted.
pub const RAIL_CALLS_MAX: usize = 2;

/// One occupied voice channel of a server, as its rail tile tells of it
/// (`RailCall`, web/src/voice/railCalls.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RailCall {
    pub channel: Uuid,
    pub users: Vec<Uuid>,
    /// Those of `users` who are live.
    pub live_users: Vec<Uuid>,
    /// Someone there is live.
    pub live: bool,
}

/// One line of a rail tooltip: a voice channel and who is in it
/// (`RailCallLine`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RailCallLine {
    pub channel: String,
    /// Those who are live there, named first, without the viewer.
    pub live_names: Vec<String>,
    /// The viewer is live there too: "Du" / "You" goes before `live_names`.
    pub you_live: bool,
    /// The others, sorted like the sidebar; with `live_names` and the
    /// viewer at most [`RAIL_CALL_NAMES_MAX`].
    pub names: Vec<String>,
    /// People in the channel beyond those named.
    pub more: usize,
    pub live: bool,
}

/// This account's own seat as far as the gateway is concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceSelf {
    pub server: Option<Uuid>,
    pub channel: Option<Uuid>,
    pub muted: bool,
    pub deafened: bool,
}

/// What a notice's "Rückgängig" puts back.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    /// A row menu's notification change (GEL-195): the target's own
    /// setting before it.
    Notifications(NotificationSetting),
    /// A mark read (GEL-225): the read positions it moved away from.
    Read(Vec<ReadPosition>),
    /// A DM closed (GEL-282): its peer, with whom `POST /api/dms` opens it
    /// again.
    ClosedDm { peer: Uuid },
    /// An own message deleted (GEL-913), until its delete leaves.
    Deleted(Uuid),
    /// A message pinned (GEL-913).
    Pinned { channel: Uuid, message: Uuid },
    /// A request declined in the list: it goes out once the notice is gone.
    Declined(Declined),
}

/// A request the user declined whose answer is not sent yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// The friend request of this person.
    Friend(Uuid),
    /// The message request in this DM.
    Message(Uuid),
}

/// A one-off message for a toast.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Kicked {
        server: Uuid,
        text: String,
    },
    Banned {
        server: Uuid,
        text: String,
    },
    Error(String),
    /// An info toast ("Anfrage an Ada gesendet.").
    Info(String),
    /// A change went through: an info toast with "Rückgängig", which puts
    /// back what `undo` holds.
    Undoable {
        text: String,
        undo: Undo,
    },
    /// An optimistic write the server turned down: `failed` names it
    /// ("Nachricht nicht gelöscht."), the UI adds the error's text, or
    /// `gone` when the error is `not_found`.
    Failed {
        failed: &'static str,
        gone: Option<&'static str>,
        error: ApiError,
    },
    /// A new message by someone else (`useMessageToastsBridge`): the UI
    /// decides whether it shows as a toast.
    Message {
        server: Uuid,
        message: Box<Message>,
        /// As [`crate::EventFrame::personal`].
        personal: crate::Personal,
    },
    /// An operator blocked the server: like a kick it leaves the server's
    /// view, but the server stays listed, marked.
    Blocked {
        server: Uuid,
        text: String,
    },
    /// A request to join was accepted (`jn`): the server is in the list
    /// now, and `text` names it.
    Joined {
        server: Uuid,
        text: String,
    },
}

/// A server's open queue for its moderators, as the last frame said: the
/// requests to join (`jq`) or the flagged messages (`fl`, GEL-136).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueueCount {
    pub pending: i64,
    /// Bumped by every frame, so a queue on screen reads itself again even
    /// when the number stayed (one answered, one new).
    pub changes: u64,
}

/// Why the server ended the session (GEL-83): the reason of the gateway's
/// close frame `4401` (`docs/native/protocol-gateway.md` §1.5), or
/// `Expired` when nothing said why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEnd {
    Expired,
    SignedOut,
    PasswordChanged,
    Disabled,
    Deleted,
    /// The account was deactivated on another device (GEL-287).
    Deactivated,
}

impl SessionEnd {
    /// The close reason; one this client does not know is an expiry.
    pub fn parse(reason: &str) -> Self {
        match reason {
            "signed_out" => Self::SignedOut,
            "password_changed" => Self::PasswordChanged,
            "disabled" => Self::Disabled,
            "deleted" => Self::Deleted,
            "deactivated" => Self::Deactivated,
            _ => Self::Expired,
        }
    }

    /// As the login page's `reason=` takes it, the same as the web's.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::SignedOut => "signed_out",
            Self::PasswordChanged => "password_changed",
            Self::Disabled => "disabled",
            Self::Deleted => "deleted",
            Self::Deactivated => "deactivated",
        }
    }
}

/// How the account was closed from this client (Einstellungen →
/// Sicherheit): the login page says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountClosed {
    Deleted,
    /// Until the next sign-in, which restores it (GEL-287).
    Deactivated,
}

impl AccountClosed {
    pub const ALL: [Self; 2] = [Self::Deleted, Self::Deactivated];

    /// The op key of the request that closes it.
    pub fn op_key(self) -> &'static str {
        match self {
            Self::Deleted => "delete_account",
            Self::Deactivated => "deactivate_account",
        }
    }

    /// As the login page's `reason=` takes it, as [`SessionEnd::as_str`].
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Deactivated => "deactivated",
        }
    }
}

/// A file's bytes and the id the server gave it.
pub(crate) type UploadedFile = (Arc<Vec<u8>>, Uuid);

#[derive(Debug, Default)]
pub struct State {
    /// See [`Self::revision`].
    revision: u64,
    pub session: Session,
    /// The last failed session check (network, 5xx): retry later.
    pub session_error: Option<ApiError>,
    /// The startup requests have answered.
    pub bootstrapped: bool,
    pub servers: Vec<Server>,
    pub servers_loaded: bool,
    pub server_details: HashMap<Uuid, ServerDetail>,
    /// DMs and groups (GEL-311), as [`dm_list_order`] has them.
    pub dms: Vec<Conversation>,
    pub dms_loaded: bool,
    /// The group "Neue Nachricht" created last (GEL-311), for it to open;
    /// the dialog takes it.
    pub created_group: Option<Uuid>,
    /// Friends and friend requests (#563); `None` until read.
    pub friends: Option<FriendList>,
    /// Incoming message requests (#563), newest first; `None` until read.
    pub dm_requests: Option<Vec<DirectMessage>>,
    /// Requests declined but still listed: "Rückgängig" is offered, or the
    /// answer is on its way. They count no more.
    pub declined: Vec<Declined>,
    /// Whom the user blocks (#565), newest first; `None` until read.
    pub blocks: Option<Vec<BlockedUser>>,
    /// The account's nicknames by person (GEL-313); empty until read.
    pub nicknames: HashMap<Uuid, String>,
    /// Who may send the account message and friend requests (GEL-320);
    /// `None` until read.
    pub privacy: Option<crate::Privacy>,
    /// The server tags the account may wear and the one it wears (GEL-98);
    /// `None` until read, and while the server's directory is off.
    pub server_tags: Option<crate::ServerTagChoices>,
    /// The account's scheduled messages (GEL-96); `None` until read, and
    /// from a server that has none: nothing of them shows then.
    pub scheduled: Option<ScheduledList>,
    /// Numbered reads of the list, as for `/notice`.
    pub(crate) scheduled_reads_sent: u64,
    pub(crate) scheduled_read_written: u64,
    /// The pinned messages by conversation (GEL-116), read anew whenever
    /// one opens; none from a server that has no pins.
    pub pins: HashMap<Uuid, Pins>,
    /// The number of the last read of a conversation's pins: an earlier
    /// one answered late is dropped.
    pub(crate) pin_reads: HashMap<Uuid, u64>,
    /// The messages the account saved for later (GEL-120); `None` until
    /// read, and from a server that has none: nothing of them shows then.
    pub bookmarks: Option<HashMap<Uuid, Bookmark>>,
    pub saved: SavedView,
    /// Numbered reads of both, as for `scheduled`.
    pub(crate) bookmark_reads_sent: u64,
    pub(crate) bookmark_read_written: u64,
    /// The servers' events (GEL-280), read when a server's overview opens
    /// and again while it shows.
    pub events: HashMap<Uuid, Vec<ServerEvent>>,
    /// Numbered reads of them, as for `scheduled`.
    pub(crate) event_reads_sent: u64,
    pub(crate) event_read_written: u64,
    /// What conversations share (GEL-148): the lists their open details
    /// have shown, see [`crate::Client::read_shared`].
    pub shared: HashMap<(Uuid, SharedKind), SharedList>,
    pub(crate) shared_reads: u64,
    /// What [`crate::Client::schedule_message`] has on its way, by
    /// conversation, or why the last one failed.
    pub scheduling: HashMap<Uuid, PendingMessage>,
    /// The account's friend code; `None` until read.
    pub friend_code: Option<String>,
    pub channels: HashMap<Uuid, ChannelMessages>,
    pub read: HashMap<Uuid, ReadState>,
    /// Of servers, categories and channels.
    pub notification_settings: Vec<NotificationSetting>,
    pub notification_privacy: Option<NotificationPrivacy>,
    /// How the account wants messages shown (GEL-244); `None`, which means
    /// everything on, until read.
    pub display_settings: Option<DisplaySettings>,
    /// How the account's typing looks to others; read when the settings
    /// show it.
    pub typing_style: Option<TypingStyle>,
    /// The account's manual presence (#590), as the server last said.
    pub presence_mode: ModeState,
    /// Who announces the account's messages (GEL-125); empty until the
    /// socket hears otherwise.
    pub notifiers: Notifiers,
    pub themes: Option<ThemeDocument>,
    /// The newest revision of them the gateway told of (GEL-220), or may
    /// have told of while the socket was down.
    pub(crate) themes_announced: i64,
    pub gifs: Option<GifStatus>,
    /// The account's favourite GIFs; `None` until read, and from a server
    /// that keeps none.
    pub gif_favourites: Option<GifFavourites>,
    pub profiles: HashMap<ProfileOf, PublicProfile>,
    /// Whose profile changed after its last read began.
    pub(crate) profiles_outdated: HashSet<ProfileOf>,
    /// server (or DM id) → user → status; absent = offline.
    pub presence: HashMap<Uuid, HashMap<Uuid, PresenceStatus>>,
    /// channel → user → their typing.
    pub typing: HashMap<Uuid, HashMap<Uuid, Typist>>,
    /// server → user → seat.
    pub voice: HashMap<Uuid, HashMap<Uuid, VoiceOccupant>>,
    /// server → channel → users who are live, in the order they went live.
    pub live: HashMap<Uuid, HashMap<Uuid, Vec<Uuid>>>,
    /// server → (channel, who is live) → when their Live there began, on the
    /// server's clock (ms); only what a roster told (`ls`).
    pub(crate) live_since: HashMap<Uuid, HashMap<(Uuid, Uuid), u64>>,
    pub(crate) live_previews: live_previews::LivePreviews,
    /// server → channel → watcher → the owners whose Live they watch there
    /// (`sig t:"w"`). Per channel, as the web keeps it: the gateway sends
    /// each room's set, and one person's seats can sit in two rooms.
    pub watches: HashMap<Uuid, HashMap<Uuid, HashMap<Uuid, Vec<Uuid>>>>,
    /// server → occupied voice channel → its call.
    pub calls: HashMap<Uuid, HashMap<Uuid, VoiceCall>>,
    pub voice_self: VoiceSelf,
    /// The account took its call to another device (`vm`, GEL-304) since
    /// its data loaded: a call a start would join again stays left.
    pub voice_moved: bool,
    pub gateway: GatewayStatus,
    /// Since when the gateway is open; `None` while it is not.
    pub gateway_open_since: Option<std::time::Instant>,
    /// Why the gateway's upgrade is turned down while it retries only
    /// slowly; `None` once it opens.
    pub gateway_refused: Option<Refusal>,
    pub view: View,
    pub ops: HashMap<String, OpState>,
    /// Roles the user just picked (`true`) or handed back, by role, until
    /// the server answers (GEL-163).
    pub role_choices: HashMap<Uuid, bool>,
    /// The layout the user just gave the rail, until the server answers
    /// (GEL-189, GEL-192): a list read meanwhile is shown in it.
    pub(crate) rail_pending: Option<crate::RailLayout>,
    /// The moves in the channel lists that the server did not answer yet
    /// (GEL-174), by server: no read of the server is shown meanwhile.
    pub(crate) list_moves: HashMap<Uuid, crate::list_moves::PendingMoves>,
    /// How often each op failed: a view that waits for an answer compares
    /// counts, which an op failing between two frames still changes.
    pub failures: HashMap<String, u64>,
    /// The newest "Alle Mitglieder" write the server took, by server: an
    /// older one's refusal after it says nothing (GEL-452).
    pub member_permissions_taken: HashMap<Uuid, u64>,
    /// Registration answered with a confirmation mail ("Postfach prüfen").
    pub verification_sent: bool,
    /// The server ended the session, and why (the login page's notice).
    pub session_ended: Option<SessionEnd>,
    /// Why the gateway's close frame said the session ended (GEL-83), kept
    /// for the 401 that confirms it; a socket that opens again forgets it.
    pub session_end_said: Option<SessionEnd>,
    /// The server no longer supports this app's version (`426
    /// update_required`); the app shows one notice instead of its pages
    /// until it is updated.
    pub update_required: bool,
    /// The last gateway `err` frame: code, server, channel (voice joins).
    pub gateway_error: Option<(String, Option<Uuid>, Option<Uuid>)>,
    /// The last server shown; its channels stay subscribed in DMs and
    /// settings, like the web's remembered server (`useGateway.ts`).
    pub last_server: Option<Uuid>,
    /// Which Lives this device knows of (`createLiveStarts`).
    pub live_starts: LiveStarts,
    /// The newest Lives worth a notice, oldest first; each consumer keeps
    /// the last `seq` it handled.
    pub live_started: Vec<LiveStart>,
    /// server → its pending requests to join, from `jq` (owner and
    /// `moderate_members` only); absent until the first frame.
    pub join_requests: HashMap<Uuid, QueueCount>,
    /// server → its open flags (GEL-136), for its flag moderators: seeded
    /// by `GET /servers/{id}/flags`, then set by `fl`.
    pub flags: HashMap<Uuid, QueueCount>,
    /// The account's notices of handled reports, newest first (GEL-136).
    pub report_notices: Vec<ReportNotice>,
    /// The account's signed-in devices (`load_devices`); `None` until read.
    pub devices: Option<Vec<DeviceSession>>,
    /// The account's data export (`load_export`); `None` until read.
    pub export: Option<ExportStatus>,
    /// Today's uploads against the daily limit (`load_upload_quota`);
    /// `None` until read.
    pub upload_quota: Option<UploadQuota>,
    /// The pictures the account had before (`load_recent_avatars`,
    /// GEL-332); `None` until read.
    pub recent_avatars: Option<Vec<RecentAvatar>>,
    /// The servers a refused deletion named (`409 owns_servers`).
    pub owned_servers: Option<Vec<OwnedServer>>,
    /// The account was deleted or deactivated from here ("Dein Konto wurde
    /// gelöscht." on the login page).
    pub account_closed: Option<AccountClosed>,
    /// When the deletion from here is carried out (GEL-291); until then
    /// signing in restores the account. `None` once it went at once.
    pub deletion_due: Option<crate::models::Timestamp>,
    /// When the server list and each server's detail were last fetched
    /// (or a background refetch began), for the stale refetch.
    pub(crate) servers_fetched: Option<Instant>,
    pub(crate) server_fetched: HashMap<Uuid, Instant>,
    /// When a server's detail was last asked for only for its names
    /// (`Client::load_server_names`).
    pub(crate) server_names_asked: HashMap<Uuid, Instant>,
    /// Channels with a call that their server's detail did not list, for
    /// which it was read again (`Client::load_calls`).
    pub(crate) call_channels_asked: HashSet<Uuid>,
    /// Each read of a server's detail is numbered when it is sent; per
    /// server, the number of the read whose answer was written last. An
    /// answer to an earlier read is older than that one and is dropped.
    pub(crate) server_reads_sent: u64,
    pub(crate) server_read_written: HashMap<Uuid, u64>,
    /// Likewise for the reads of the server list and of the DM list.
    pub(crate) server_list_reads_sent: u64,
    pub(crate) server_list_read_written: u64,
    pub(crate) dm_list_reads_sent: u64,
    pub(crate) dm_list_read_written: u64,
    /// Per DM the last message an event brought, with the number of reads of
    /// the DM list sent by then: the answer to one of those may be older
    /// than the message (GEL-746).
    pub(crate) dm_list_news: HashMap<Uuid, (u64, LastMessage)>,
    /// Bumped by every account reset; answers started before are dropped.
    pub(crate) epoch: u64,
    /// The queued send the outbox's flush has on its way: a new send in its
    /// conversation goes behind it.
    pub(crate) flushing: Option<Uuid>,
    /// `/public-pages.json`: what the instance published (the legal links
    /// under the sign-in card); `None` until it answered. Fixed per
    /// instance, so it outlives a change of account.
    pub public_pages: Option<PublicPages>,
    /// The operator's notice for everyone (GEL-308), as `/notice` last
    /// answered; `None` while none is up or before the first answer.
    pub notice: Option<OperatorNotice>,
    /// Reads of `/notice` are numbered when sent; the number of the one
    /// whose answer was written last. An earlier read's answer is older
    /// and dropped.
    pub(crate) notice_reads_sent: u64,
    pub(crate) notice_read_written: u64,
    /// The account's official messages from the operators (GEL-191), as
    /// `/me/operator-messages` last answered; `None` before the first
    /// answer and from a server without them.
    pub operator_messages: Option<OperatorMessages>,
    /// Numbered reads of `/me/operator-messages`, as for `/notice`.
    pub(crate) operator_reads_sent: u64,
    pub(crate) operator_read_written: u64,
    /// The official messages the gateway announced (`om` with `m`), oldest
    /// first, for the popup and the system notification; each consumer
    /// keeps the last `seq` it handled.
    pub operator_arrived: Arrivals<OperatorMessageArrived>,
    /// The friend and message requests the gateway announced (`fr`, `mr`
    /// with `n`, GEL-242), oldest first, as `operator_arrived`.
    pub request_arrived: Arrivals<RequestArrival>,
    /// The reactions to the account's messages the gateway announced
    /// (`rx`, GEL-231), oldest first, for the popup and the system
    /// notification; each consumer keeps the last `seq` it handled.
    pub reactions_arrived: Arrivals<ReactionNotice>,
    /// The due reminders of saved messages (`bm` with `n`, GEL-120), as
    /// `reactions_arrived`.
    pub reminders_arrived: Arrivals<ReminderNotice>,
    /// The new requests to join a server (`jq` with `w`, GEL-146), as
    /// `reactions_arrived`: the server, and what came in.
    pub join_requests_arrived: Arrivals<(Uuid, JoinRequestNotice)>,
    /// The account's own requests to join that were declined (`jd`,
    /// GEL-150), as `reactions_arrived`.
    pub joins_declined: Arrivals<JoinDecline>,
    /// News of events the account is going to (`ev`, GEL-280), as
    /// `reactions_arrived`.
    pub event_notices: Arrivals<EventNotice>,
    /// The rings into voice channels (`rg`, GEL-202), as
    /// [`State::open_rings`] reads them.
    pub(crate) rings: Vec<Ring>,
    /// How the people this device called answer (`cs`, GEL-322), as
    /// [`State::call_answers`] reads it.
    pub(crate) call_answers: Option<CallAnswers>,
    /// Bumped by every `oc` and every recovery after a (re)connect: the
    /// operator counts on screen read themselves again (GEL-172).
    pub operator_changes: u64,
    /// The inbox's mentions (GEL-221), as `/me/mentions` answered.
    pub mentions: Mentions,
    /// The server as a role would see it (GEL-110), while that preview
    /// runs; never kept, and gone with the account's data.
    pub(crate) preview: Option<Preview>,
    /// The answers the reader wants in a poll, by message, until the server
    /// has them all: what the poll shows meanwhile.
    pub(crate) poll_votes: HashMap<Uuid, Vec<usize>>,
    /// The whiteboard on screen by server (GEL-284), and those that still
    /// send the account's changes ([`State::whiteboard`]).
    pub(crate) whiteboards: HashMap<Uuid, Whiteboard>,
    /// The posts of forums (GEL-272) this client has read, by id.
    pub posts: HashMap<Uuid, crate::PostCard>,
    /// The list of each forum that was opened.
    pub post_lists: HashMap<Uuid, crate::PostList>,
    /// Posts the account does not follow and was named in (`mp`).
    pub(crate) mentioned_posts: HashMap<Uuid, crate::PostPlace>,
    /// Posts that are gone since this client held them, with their forum:
    /// a page still on one goes there.
    pub gone_posts: HashMap<Uuid, Uuid>,
    /// The messages announced last, the newest first, with their revision.
    pub(crate) announced: VecDeque<(Uuid, i64)>,
    /// The nonce and the id of the post created last, for its dialog to
    /// open; the dialog takes it.
    pub created_post: Option<(Uuid, Uuid)>,
    /// The files a new post that did not go through has uploaded, with its
    /// nonce: a retry does not send them again.
    pub(crate) post_uploads: Option<(Uuid, Vec<UploadedFile>)>,
}

impl State {
    /// Whether sends wait for the connection in `channel`: a new one there
    /// goes behind them, never ahead.
    pub(crate) fn queue_ahead(&self, channel: Uuid) -> bool {
        self.channels.get(&channel).is_some_and(|h| {
            h.pending
                .iter()
                .any(|p| p.status == SendStatus::Queued || self.flushing == Some(p.nonce))
        })
    }

    /// Whether any message is not sent yet: signing out drops them all.
    pub fn has_unsent(&self) -> bool {
        self.channels.values().any(|h| !h.pending.is_empty())
    }

    pub(crate) fn has_queued(&self) -> bool {
        self.channels
            .values()
            .any(|h| h.pending.iter().any(|p| p.status == SendStatus::Queued))
    }

    /// The pending row `nonce` of `channel`, or the message being scheduled
    /// there, while it is on its way.
    pub(crate) fn sending_mut(
        &mut self,
        channel: Uuid,
        nonce: Uuid,
    ) -> Option<&mut PendingMessage> {
        let scheduling = self.scheduling.get_mut(&channel);
        self.channels
            .entry(channel)
            .or_default()
            .pending
            .iter_mut()
            .chain(scheduling)
            .find(|p| p.nonce == nonce && p.status == SendStatus::Sending)
    }

    /// The next queued send, marked as on its way for the flush: the first
    /// in its conversation's order, of the conversation that waits longest.
    pub(crate) fn take_queued(&mut self) -> Option<PendingMessage> {
        let next = self
            .channels
            .values_mut()
            .filter_map(|h| {
                h.pending
                    .iter_mut()
                    .find(|p| p.status == SendStatus::Queued)
            })
            .min_by_key(|p| (p.created_at, p.nonce))?;
        next.status = SendStatus::Sending;
        let next = next.clone();
        self.flushing = Some(next.nonce);
        Some(next)
    }

    /// Every unsent message as the app keeps it across a restart, each
    /// conversation's in their order.
    pub fn outbox(&self) -> Vec<StoredSend> {
        let mut channels: Vec<(&Uuid, &ChannelMessages)> = self.channels.iter().collect();
        channels.sort_by_key(|(id, _)| **id);
        channels
            .into_iter()
            .flat_map(|(_, h)| h.pending.iter().map(PendingMessage::stored))
            .collect()
    }

    pub fn me(&self) -> Option<&User> {
        match &self.session {
            Session::Authenticated(user) => Some(user.as_ref()),
            _ => None,
        }
    }

    /// How my name is drawn outside servers: my own style with the server
    /// tag I wear (GEL-98), which the session does not carry.
    pub fn my_style(&self) -> Option<PersonStyle> {
        let worn = self.server_tags.as_ref().and_then(|tags| tags.worn());
        Some(PersonStyle {
            tag: worn.cloned(),
            ..self.me()?.style.clone()
        })
    }

    pub fn failures(&self, key: &str) -> u64 {
        self.failures.get(key).copied().unwrap_or(0)
    }

    pub fn op(&self, key: &str) -> Option<&OpState> {
        self.ops.get(key)
    }

    /// The server's list entry, as the screens read it: during a preview
    /// of it (GEL-110) the previewed member's.
    pub fn server(&self, id: Uuid) -> Option<&Server> {
        match self.previewed(id) {
            Some(shown) => Some(&shown.server),
            None => self.raw_server(id),
        }
    }

    /// The server's detail, as the screens read it: during a preview of it
    /// (GEL-110) as the previewed member would get it
    /// ([`crate::preview::preview_detail`]).
    pub fn detail(&self, id: Uuid) -> Option<&ServerDetail> {
        self.previewed(id).or_else(|| self.raw_detail(id))
    }

    /// The server's list entry as the API sent it, for what acts as the
    /// signed-in user whatever a preview shows: the call's rights.
    pub fn raw_server(&self, id: Uuid) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    /// The server's detail as the API sent it (see [`Self::raw_server`]).
    pub fn raw_detail(&self, id: Uuid) -> Option<&ServerDetail> {
        self.server_details.get(&id)
    }

    /// Which read of the server's detail was written last: another number
    /// means that it was read again, whether or not it differs.
    pub fn detail_read(&self, id: Uuid) -> u64 {
        self.server_read_written
            .get(&id)
            .copied()
            .unwrap_or_default()
    }

    /// The notice the user still has to confirm before what is in `server`,
    /// or in `channel` of it (GEL-264); the server's own comes first. Their
    /// own, whatever a preview shows.
    pub fn content_notice(&self, server: Uuid, channel: Option<Uuid>) -> Option<ContentNotice> {
        let detail = self.raw_detail(server);
        let entry = detail
            .map(|d| &d.server)
            .or_else(|| self.raw_server(server))?;
        if entry.adult && entry.adult_notice {
            return Some(ContentNotice::Server);
        }
        // A post has its forum's notice (GEL-272).
        let (detail, channel) = (detail?, self.listed_channel(channel?));
        if !detail.channel_notices.contains(&channel) {
            return None;
        }
        let marked = detail.channels.iter().find(|c| c.id == channel)?;
        Some(ContentNotice::Channel(channel, marked.content_warning?))
    }

    /// Whether previews leave out what is written in `channel` of `server`:
    /// the user has not confirmed its notice or the server's (GEL-264). By
    /// the unread rows while the server's detail is not loaded. For a channel
    /// without one the server's others decide; before all of them it is
    /// hidden.
    pub fn content_hidden(&self, server: Uuid, channel: Uuid) -> bool {
        if self.content_notice(server, Some(channel)).is_some() {
            return true;
        }
        if self.raw_detail(server).is_some() {
            return false;
        }
        match self.read.get(&self.listed_channel(channel)) {
            Some(row) => row.content_hidden,
            None => {
                let mut rows = self.read.values();
                self.read.is_empty()
                    || rows.any(|row| row.server_id == Some(server) && row.content_hidden)
            }
        }
    }

    /// The category `channel` of `server` is in, as far as the server's
    /// detail is loaded.
    pub fn category_of(&self, server: Uuid, channel: Uuid) -> Option<Uuid> {
        let channel = self.listed_channel(channel);
        self.raw_detail(server)?
            .channels
            .iter()
            .find(|c| c.id == channel)?
            .category_id
    }

    /// Both lists of notification settings; what failed to load stays as
    /// it was.
    pub(crate) fn take_notification_settings(
        &mut self,
        settings: Result<Vec<NotificationSetting>, ApiError>,
        categories: Result<Vec<NotificationSetting>, ApiError>,
    ) {
        let rows = &mut self.notification_settings;
        if let Ok(list) = settings {
            rows.retain(|r| r.scope == SettingScope::Category);
            rows.extend(list);
        }
        if let Ok(list) = categories {
            rows.retain(|r| r.scope != SettingScope::Category);
            rows.extend(list);
        }
    }

    /// The running preview (GEL-110), whichever server it shows.
    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref()
    }

    /// Whether a preview of `server` runs: nothing there is sent or
    /// changed (GEL-110).
    pub fn previewing(&self, server: Uuid) -> bool {
        self.preview.as_ref().is_some_and(|p| p.server == server)
    }

    fn previewed(&self, server: Uuid) -> Option<&ServerDetail> {
        self.preview
            .as_ref()
            .filter(|p| p.server == server)
            .map(|p| &p.shown)
    }

    /// Starts a preview of `server` as "Alle Mitglieder" and `roles`
    /// (GEL-110), in place of a running one.
    pub(crate) fn start_preview(&mut self, server: Uuid, roles: Vec<Uuid>) {
        let Some(detail) = self.server_details.get(&server) else {
            return;
        };
        self.preview = Some(Preview {
            server,
            roles,
            shown: detail.clone(),
        });
        self.relens();
    }

    /// Another number after every write, and never one of another client's:
    /// what a screen worked out from the state holds while it is the same.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// After every write: a new [`Self::revision`], and the running
    /// preview's detail made afresh from the server's; it ends when the
    /// server, one of its roles or the account is gone.
    pub(crate) fn relens(&mut self) {
        static LAST: AtomicU64 = AtomicU64::new(0);
        self.revision = LAST.fetch_add(1, Ordering::Relaxed) + 1;
        let Some(preview) = self.preview.as_ref() else {
            return;
        };
        let me = self.me().map(|u| u.id);
        let shown = self
            .server_details
            .get(&preview.server)
            .filter(|d| preview.roles.iter().all(|id| d.role(*id).is_some()))
            .zip(me)
            .map(|(detail, me)| crate::preview::preview_detail(detail, &preview.roles, me));
        match shown {
            Some(shown) => {
                if let Some(preview) = self.preview.as_mut() {
                    preview.shown = shown;
                }
            }
            None => self.preview = None,
        }
    }

    /// A channel of any loaded server; for a post its forum, whose rights
    /// and settings it has.
    pub fn channel(&self, id: Uuid) -> Option<&Channel> {
        let id = self.listed_channel(id);
        self.server_details
            .values()
            .flat_map(|d| d.channels.iter())
            .find(|c| c.id == id)
    }

    /// The user blocks `user` (#565); false until the list is read.
    pub fn blocks_user(&self, user: Uuid) -> bool {
        self.blocks
            .as_ref()
            .is_some_and(|list| list.iter().any(|b| b.id == user))
    }

    /// A listed DM, or an incoming message request (#563), which stays out
    /// of the list until accepted.
    pub fn dm(&self, id: Uuid) -> Option<&DirectMessage> {
        self.dms
            .iter()
            .filter_map(Conversation::as_dm)
            .find(|d| d.id == id)
            .or_else(|| {
                self.dm_requests
                    .as_ref()
                    .and_then(|list| list.iter().find(|d| d.id == id))
            })
    }

    /// A listed group (GEL-311).
    pub fn group(&self, id: Uuid) -> Option<&Group> {
        self.dms
            .iter()
            .filter_map(Conversation::as_group)
            .find(|g| g.id == id)
    }

    /// A DM, a message request or a group: a conversation outside servers.
    pub fn is_conversation(&self, id: Uuid) -> bool {
        self.dm(id).is_some() || self.group(id).is_some()
    }

    /// Everyone the user writes with outside servers, each once and the
    /// user left out: the peers of DMs and the other members of groups
    /// (GEL-311).
    pub fn conversation_peers(&self) -> Vec<Peer> {
        let me = self.me().map(|u| u.id);
        let mut out: Vec<Peer> = Vec::new();
        let mut add = |peer: Peer| {
            if Some(peer.id) != me && !out.iter().any(|p| p.id == peer.id) {
                out.push(peer);
            }
        };
        for conversation in &self.dms {
            match conversation {
                Conversation::Dm(dm) => add(dm.peer.clone()),
                Conversation::Group(group) => {
                    for m in &group.members {
                        add(m.to_peer());
                    }
                }
            }
        }
        out
    }

    /// The people of the DM, message request or group `id`, the user
    /// among a group's members, by id: whose mentions read as names.
    pub fn conversation_people(&self, id: Uuid) -> Option<Vec<(Uuid, String)>> {
        if let Some(dm) = self.dm(id) {
            return Some(vec![(dm.peer.id, dm.peer.shown_name().to_owned())]);
        }
        let group = self.group(id)?;
        Some(
            group
                .members
                .iter()
                .map(|m| (m.id, m.shown_name().to_owned()))
                .collect(),
        )
    }

    /// Someone in the DM or group `id` other than the user.
    pub fn conversation_person(&self, id: Uuid, user: Uuid) -> Option<Peer> {
        if let Some(dm) = self.dm(id) {
            return (dm.peer.id == user).then(|| dm.peer.clone());
        }
        let member = self.group(id)?.members.iter().find(|m| m.id == user)?;
        (self.me().map(|me| me.id) != Some(user)).then(|| member.to_peer())
    }

    /// What the call of `channel` on `server` is named after: the voice
    /// channel, or the conversation (GEL-322). `None` while it is unknown.
    pub fn call_name(&self, server: Uuid, channel: Uuid) -> Option<String> {
        if conversation_call(server, channel) {
            self.conversation_face(channel).map(|(name, _)| name)
        } else {
            self.channel(channel).map(|c| c.name().to_owned())
        }
    }

    /// Whether "Anrufen" is offered in the conversation `id` (GEL-322): the
    /// server says so, and the user does not block the peer meanwhile.
    pub fn callable(&self, id: Uuid) -> bool {
        match self.dm(id) {
            Some(dm) => dm.callable && !self.blocks_user(dm.peer.id),
            None => self.group(id).is_some_and(|group| group.callable),
        }
    }

    /// How the DM, message request or group `id` shows in a list: a DM as
    /// its peer (the user's nickname first), a group as
    /// [`Self::group_label`] with its first other member's picture.
    pub fn conversation_face(&self, id: Uuid) -> Option<(String, Option<String>)> {
        if let Some(dm) = self.dm(id) {
            let name = self.display_name(dm.peer.id, dm.peer.shown_name());
            return Some((name.to_owned(), dm.peer.avatar_url.clone()));
        }
        let group = self.group(id)?;
        let me = self.me().map(|u| u.id).unwrap_or_default();
        let avatar = group.others(me).next().and_then(|m| m.avatar_url.clone());
        Some((self.group_label(group), avatar))
    }

    /// The listed DM with `user`.
    pub fn dm_with(&self, user: Uuid) -> Option<&DirectMessage> {
        self.dms
            .iter()
            .filter_map(Conversation::as_dm)
            .find(|d| d.peer.id == user)
    }

    /// What a group is called for the user: its name, else its other
    /// members as the user names them ([`Group::label`]).
    pub fn group_label(&self, group: &Group) -> String {
        let me = self.me().map(|u| u.id).unwrap_or_default();
        group.label(me, |m| {
            if m.deleted {
                m.shown_name()
            } else {
                self.display_name(m.id, &m.name)
            }
        })
    }

    /// The server took the user's message into `channel`: a message
    /// request of theirs counts down what may still go at once, before the
    /// DM is fetched again (#563). True while `channel` is a request.
    pub fn count_request_send(&mut self, channel: Uuid) -> bool {
        if let Some(request) = self
            .dms
            .iter_mut()
            .find_map(|d| match d {
                Conversation::Dm(dm) if dm.id == channel => dm.request.as_mut(),
                _ => None,
            })
            .filter(|r| !r.incoming)
        {
            request.remaining = (request.remaining - 1).max(0);
        }
        self.dm(channel).is_some_and(|d| d.request.is_some())
    }

    pub fn messages(&self, channel: Uuid) -> Option<&ChannelMessages> {
        self.channels.get(&channel)
    }

    /// Finds a loaded message in any conversation.
    pub fn find_message(&self, id: Uuid) -> Option<&Message> {
        self.channels.values().find_map(|c| c.get(id))
    }

    /// The message's poll as the reader sees it, with their own votes that
    /// are still on their way.
    pub fn shown_poll(&self, message: &Message) -> Option<Poll> {
        let poll = message.poll.as_ref()?;
        Some(match self.poll_votes.get(&message.id) {
            Some(wanted) => poll.with_mine(wanted),
            None => poll.clone(),
        })
    }

    /// A click on an answer of `message`'s poll. Whether requests have to
    /// start: those on their way take the new choice along.
    pub(crate) fn toggle_vote(&mut self, message: Uuid, answer: usize) -> bool {
        let Some(poll) = self.find_message(message).and_then(|m| self.shown_poll(m)) else {
            return false;
        };
        self.poll_votes
            .insert(message, poll.toggled(answer))
            .is_none()
    }

    /// The next vote to set or take back: an answer and whether it counts.
    /// `None` once the server has what the reader wants, which ends the wait.
    /// `last` was sent already: asked for again, the server does not do it.
    pub(crate) fn next_vote(
        &mut self,
        message: Uuid,
        last: Option<(usize, bool)>,
    ) -> Option<(usize, bool)> {
        let wanted = self.poll_votes.get(&message)?;
        let poll = self.find_message(message).and_then(|m| m.poll.as_ref());
        let next = poll.and_then(|poll| {
            // A single choice moves with one request, so adding goes first.
            let add = wanted.iter().find(|&&a| !poll.voted(a));
            let mine = poll.mine.iter().flatten();
            let remove = mine.copied().find(|a| !wanted.contains(a));
            add.map(|&a| (a, true)).or(remove.map(|a| (a, false)))
        });
        let next = next.filter(|_| next != last);
        if next.is_none() {
            self.poll_votes.remove(&message);
        }
        next
    }

    /// Bumped by every reset of the account data: answers asked for before
    /// one are dropped.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Clears all account data (sign-out, other account).
    pub fn reset_account(&mut self) {
        let public_pages = self.public_pages.take();
        let epoch = self.epoch + 1;
        *self = State {
            public_pages,
            epoch,
            ..State::default()
        };
    }

    /// Whether the conversation may have more unread messages than counted.
    pub fn many_unread(&self, channel: Uuid) -> bool {
        let read = self.read.get(&channel);
        read.is_some_and(|r| r.unread_count >= UNREAD_COUNTED)
    }

    pub fn channel_mut(&mut self, channel: Uuid) -> &mut ChannelMessages {
        self.channels.entry(channel).or_default()
    }

    /// Events of `channel` were missed, or of every one.
    pub(crate) fn events_missed(&mut self, channel: Option<Uuid>) {
        for (id, history) in &mut self.channels {
            if channel.is_none_or(|c| c == *id) {
                history.missed();
            }
        }
    }

    /// A message of mine, with the server's answer.
    pub fn apply_sent(&mut self, message: Message) {
        if let Some(channel) = self.channels.get_mut(&message.channel_id) {
            channel.note_answer(&message);
        }
        self.apply_message(message);
    }

    /// A message from a REST answer or a create/edit event. Histories not
    /// loaded yet stay untouched: opening fetches them.
    pub fn apply_message(&mut self, message: Message) {
        let Some(channel) = self.channels.get_mut(&message.channel_id) else {
            return;
        };
        // While the first page loads, live rows are kept: they may be newer
        // than the page, and `replace` merges them in.
        if !channel.loaded && !channel.loading && !channel.asked {
            if let Some(nonce) = message.nonce {
                channel.pending.retain(|p| p.nonce != nonce);
            }
            return;
        }
        // An edit or reaction of it: paging fetches it (the web drops it too).
        // Or my own, sent before all that is held came.
        if channel.is_below(&message) {
            channel.confirm(&message);
        } else {
            channel.upsert(message);
        }
    }

    /// Whether "Rückgängig" still brings back the deleted message `id`.
    pub fn can_undo_delete(&self, id: Uuid) -> bool {
        self.undoable_deletes().any(|held| held == id)
    }

    pub(crate) fn undoable_deletes(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.channels.values().flat_map(|c| c.undoable())
    }

    pub(crate) fn withhold(&mut self, id: Uuid) -> bool {
        self.channels.values_mut().any(|c| c.withhold(id))
    }

    pub(crate) fn give_back(&mut self, id: Uuid) -> bool {
        self.channels.values_mut().any(|c| c.give_back(id))
    }

    /// The delete of `id` leaves now: its channel, unless it was taken back.
    pub(crate) fn send_delete(&mut self, id: Uuid) -> Option<Uuid> {
        let mut channels = self.channels.iter_mut();
        channels.find_map(|(channel, c)| c.send_delete(id).then_some(*channel))
    }

    pub fn apply_delete(&mut self, channel: Uuid, id: Uuid) {
        if let Some(channel) = self.channels.get_mut(&channel) {
            channel.remove(id);
        }
    }

    /// A sequenced chat event (`gateway` already dropped duplicates).
    /// Returns the server whose membership I lost, with whether by ban.
    pub fn apply_event(&mut self, event: &EventFrame) -> Option<(Uuid, bool)> {
        match (event.c, event.t) {
            (Some(channel), EventKind::D) => {
                if let Some(id) = event.i {
                    self.apply_delete(channel, id);
                }
            }
            (Some(_), EventKind::C | EventKind::E) => {
                if let Some(message) = event.message() {
                    // Someone who just wrote stopped typing.
                    if let Some(typers) = self.typing.get_mut(&message.channel_id) {
                        typers.remove(&message.author.id);
                    }
                    if let Some(history) = self.channels.get_mut(&message.channel_id) {
                        match event.t {
                            EventKind::E => history.note_edit(&message),
                            _ => history.note_event(&message),
                        }
                    }
                    self.apply_message(message);
                }
            }
            (None, EventKind::D) => {
                let user = event.i?;
                let me = self.me().map(|u| u.id);
                let kind = event.kind();
                // This account's own deletion ends its sessions; nothing to
                // leave.
                if kind == Some("x") && Some(user) == me {
                    return None;
                }
                if Some(user) == me {
                    let banned = kind == Some("b");
                    return Some((event.s, banned));
                }
                if let Some(detail) = self.server_details.get_mut(&event.s) {
                    detail.members.retain(|m| m.user_id != user);
                }
                if let Some(map) = self.presence.get_mut(&event.s) {
                    map.remove(&user);
                }
                if kind == Some("x") {
                    self.drop_author_messages(event.s, user);
                }
            }
            // Someone joined (#621): they enter the member list at its end,
            // in join order as the server lists them. A replay after a gap
            // updates the row instead of adding it twice; the own join came
            // with its answer and a refetch.
            (None, EventKind::C) if event.kind() == Some("j") => {
                let mut member = event.joined_member()?;
                if Some(member.user_id) == self.me().map(|u| u.id) {
                    return None;
                }
                // Joining never makes the owner.
                member.role = Role::Member;
                if let Some(detail) = self.server_details.get_mut(&event.s) {
                    match detail
                        .members
                        .iter_mut()
                        .find(|m| m.user_id == member.user_id)
                    {
                        Some(listed) => *listed = member,
                        None => detail.members.push(member),
                    }
                }
            }
            // Someone left on their own (GEL-22): they leave the member
            // list and the server's presence, like a kick. The own leave
            // was handled where it was asked for and is no removal.
            (None, EventKind::C) if event.kind() == Some("l") => {
                let user = event.i?;
                if Some(user) == self.me().map(|u| u.id) {
                    return None;
                }
                if let Some(detail) = self.server_details.get_mut(&event.s) {
                    detail.members.retain(|m| m.user_id != user);
                }
                if let Some(map) = self.presence.get_mut(&event.s) {
                    map.remove(&user);
                }
            }
            // A deleted channel is gone for everyone: it leaves the detail
            // before the refetch (`Client::on_gateway`) confirms it.
            (None, EventKind::E) if event.kind() == Some("a") => {
                if let Some(channel) = event.deleted_channel()
                    && let Some(detail) = self.server_details.get_mut(&event.s)
                {
                    detail.channels.retain(|c| c.id != channel);
                    self.posts.retain(|_, post| post.forum_id != channel);
                    self.read.retain(|_, row| row.forum_id != Some(channel));
                    self.post_lists.remove(&channel);
                }
            }
            // A profile change, or the nickname (GEL-91) or the picture
            // (GEL-94) changed in this server: the frame names both as they
            // are now.
            (None, EventKind::E) if event.kind() == Some("m") => {
                if let Some(profile) = event.profile() {
                    self.apply_profile(&profile);
                    let (nickname, avatar_url) = event.member_look();
                    self.set_server_look(event.s, profile.user_id, nickname, avatar_url);
                }
            }
            // Ownership moved: the list entry and the detail name the new
            // owner at once; the caller's role follows with the refetch
            // (`Client::on_gateway`).
            (None, EventKind::E) if event.kind() == Some("o") => {
                let owner = event
                    .d
                    .as_ref()
                    .and_then(|d| d.get("owner_id"))
                    .and_then(|o| o.as_str())
                    .and_then(|o| Uuid::parse_str(o).ok());
                if let Some(owner) = owner {
                    if let Some(entry) = self.servers.iter_mut().find(|v| v.id == event.s) {
                        entry.owner_id = owner;
                    }
                    if let Some(detail) = self.server_details.get_mut(&event.s) {
                        detail.server.owner_id = owner;
                    }
                }
            }
            _ => {}
        }
        None
    }

    /// My own status after an edit on any device, or its end (GEL-111):
    /// text, emoji and end together, which only `pf` to my own sockets
    /// carries.
    pub(crate) fn apply_own_status(&mut self, profile: &ProfileUpdate, until: Option<Timestamp>) {
        if let Session::Authenticated(me) = &mut self.session
            && me.id == profile.user_id
        {
            me.status_text.clone_from(&profile.status_text);
            me.status_emoji.clone_from(&profile.status_emoji);
            me.status_until = until;
        }
    }

    /// Someone's new profile (`k: "m"` from each of their servers, `pf`
    /// from a DM, GEL-278) in every copy of it held here: member rows
    /// (role and join date stay), message and reply authors, DM peers,
    /// group members and friends, with their name style and server tag, and the
    /// loaded card. Its bio, banner, pronouns and what both share are not
    /// in the update: `Client::reread_profile` follows. Taking the same
    /// update twice changes nothing.
    pub fn apply_profile(&mut self, profile: &ProfileUpdate) {
        let user = profile.user_id;
        if let Some(list) = &mut self.friends {
            for friend in list.friends.iter_mut().filter(|f| f.user.id == user) {
                friend.status_text.clone_from(&profile.status_text);
                friend.status_emoji.clone_from(&profile.status_emoji);
            }
        }
        for card in self.posts.values_mut().filter(|c| c.author.id == user) {
            card.author.name.clone_from(&profile.name);
            card.author.avatar_url.clone_from(&profile.avatar_url);
        }
        for detail in self.server_details.values_mut() {
            for member in detail.members.iter_mut().filter(|m| m.user_id == user) {
                member.name.clone_from(&profile.name);
                member.username.clone_from(&profile.username);
                member.avatar_url.clone_from(&profile.avatar_url);
                member.status_text.clone_from(&profile.status_text);
                member.status_emoji.clone_from(&profile.status_emoji);
                member.accent_color.clone_from(&profile.accent_color);
                member
                    .avatar_decoration
                    .clone_from(&profile.avatar_decoration);
                member.style.clone_from(&profile.style);
            }
        }
        for history in self.channels.values_mut() {
            for message in history.held_mut() {
                if message.author.id == user {
                    message.author.name.clone_from(&profile.name);
                    message.author.avatar_url.clone_from(&profile.avatar_url);
                }
                if let Some(author) = message.reply.as_mut().and_then(|r| r.author.as_mut())
                    && author.id == user
                {
                    author.name.clone_from(&profile.name);
                }
            }
        }
        // The list hides the status (GEL-279) and the server tag (GEL-98) of
        // someone I block.
        let blocked = self.blocks_user(user);
        let requests = self.dm_requests.iter_mut().flatten();
        let listed = self.dms.iter_mut().filter_map(|d| match d {
            Conversation::Dm(dm) => Some(dm),
            Conversation::Group(group) => {
                for member in group.members.iter_mut().filter(|m| m.id == user) {
                    member.name.clone_from(&profile.name);
                    member.avatar_url.clone_from(&profile.avatar_url);
                    member.style.clone_from(&profile.style);
                    member.frame.follow(profile);
                }
                None
            }
        });
        for dm in listed.chain(requests) {
            if dm.peer.id == user {
                dm.peer.name.clone_from(&profile.name);
                dm.peer.avatar_url.clone_from(&profile.avatar_url);
                dm.peer.style.clone_from(&profile.style);
                if blocked {
                    dm.peer.style.tag = None;
                }
                dm.peer.frame.follow(profile);
                if !dm.peer.deleted && !blocked {
                    dm.peer.status_text.clone_from(&profile.status_text);
                    dm.peer.status_emoji.clone_from(&profile.status_emoji);
                }
            }
        }
        if let Some(list) = &mut self.friends {
            for friend in list.friends.iter_mut().filter(|f| f.user.id == user) {
                friend.frame.follow(profile);
            }
            let people = list.friends.iter_mut().map(|f| &mut f.user);
            let asked = list.incoming.iter_mut().chain(&mut list.outgoing);
            for person in people.chain(asked.map(|r| &mut r.user)) {
                if person.id == user {
                    person.style.clone_from(&profile.style);
                }
            }
        }
        let cards = self.profiles.iter_mut().filter(|((id, _), _)| *id == user);
        for (_, card) in cards {
            card.name.clone_from(&profile.name);
            card.username.clone_from(&profile.username);
            card.avatar_url.clone_from(&profile.avatar_url);
            card.status_text.clone_from(&profile.status_text);
            card.status_emoji.clone_from(&profile.status_emoji);
            card.accent_color.clone_from(&profile.accent_color);
            card.avatar_decoration
                .clone_from(&profile.avatar_decoration);
            card.style.clone_from(&profile.style);
        }
    }

    /// A member's account was deleted (`k: "x"`): their messages leave the
    /// loaded histories of the server's channels, as deleted ones do; the
    /// server removes them without an event per message. A post that others
    /// replied to stays, without its first message and its author's name.
    pub fn drop_author_messages(&mut self, server: Uuid, author: Uuid) {
        let Some(detail) = self.server_details.get(&server) else {
            return;
        };
        let listed = detail.channels.iter().map(|c| c.id);
        let posts = self.posts.values().filter(|p| p.server_id == server);
        let channels: Vec<Uuid> = listed.chain(posts.map(|p| p.id)).collect();
        for channel in channels {
            let Some(history) = self.channels.get_mut(&channel) else {
                continue;
            };
            let ids: Vec<Uuid> = history
                .messages
                .iter()
                .filter(|m| m.author.id == author)
                .map(|m| m.id)
                .collect();
            for id in ids {
                history.remove(id);
            }
        }
        let written = |p: &&mut crate::PostCard| p.server_id == server && p.author.id == author;
        for post in self.posts.values_mut().filter(written) {
            post.author.deleted = true;
            post.author.avatar_url = None;
            post.first_message_id = None;
            post.excerpt = None;
            post.media.clear();
            post.files = 0;
        }
    }

    /// The answer to the server list's read number `read`
    /// (`Client::read_servers`): what belongs to a server it no longer
    /// holds goes. Dropped when a later read's answer is already shown.
    pub(crate) fn show_servers(&mut self, read: u64, list: Vec<Server>) {
        if read <= self.server_list_read_written {
            return;
        }
        self.server_list_read_written = read;
        let gone: Vec<Uuid> = self
            .server_details
            .keys()
            .filter(|id| !list.iter().any(|v| v.id == **id))
            .copied()
            .collect();
        for id in gone {
            self.forget_server(id);
        }
        self.servers = list;
        if let Some(layout) = self.rail_pending.clone() {
            self.show_rail(&layout);
        }
        self.servers_loaded = true;
        self.servers_fetched = Some(Instant::now());
    }

    /// The answer to the DM list's read number `read`
    /// (`Client::read_dms`). Dropped when a later read's answer is already
    /// shown.
    pub(crate) fn show_dms(&mut self, read: u64, list: Vec<Conversation>) {
        if read <= self.dm_list_read_written {
            return;
        }
        self.dm_list_read_written = read;
        self.dms = list;
        self.dms_loaded = true;
        self.keep_dm_news(read);
    }

    /// Kicked, banned, left or deleted: drop everything of that server.
    pub fn forget_server(&mut self, server: Uuid) {
        // A read of it still on its way must not bring it back (GEL-469).
        self.server_read_written
            .insert(server, self.server_reads_sent);
        self.ops.remove(&format!("server:{server}"));
        self.server_fetched.remove(&server);
        self.server_names_asked.remove(&server);
        self.servers.retain(|s| s.id != server);
        self.forget_posts(server);
        if let Some(detail) = self.server_details.remove(&server) {
            for channel in detail.channels {
                self.channels.remove(&channel.id);
                self.typing.remove(&channel.id);
                self.post_lists.remove(&channel.id);
            }
        }
        self.read.retain(|_, r| r.server_id != Some(server));
        self.presence.remove(&server);
        self.voice.remove(&server);
        self.live.remove(&server);
        let began = self.live_since.remove(&server).unwrap_or_default();
        self.lives_told(server, &began);
        self.watches.remove(&server);
        self.calls.remove(&server);
        self.whiteboards.remove(&server);
        if self.view.server == Some(server) {
            self.view = View::default();
        }
        if self.last_server == Some(server) {
            self.last_server = None;
        }
        if self.voice_self.server == Some(server) {
            self.voice_self = VoiceSelf::default();
        }
        self.join_requests.remove(&server);
        self.flags.remove(&server);
        self.events.remove(&server);
    }

    /// An operator blocked the server (`markServerBlocked`): everything of
    /// it goes as with [`Self::forget_server`], but it stays in the list,
    /// marked, so its tile opens the blocked notice. `false` when the list
    /// already said so: nothing is news then.
    pub fn mark_server_blocked(&mut self, server: Uuid) -> bool {
        let index = self.servers.iter().position(|s| s.id == server);
        if index.is_some_and(|i| self.servers[i].blocked) {
            return false;
        }
        let listed = index.map(|i| {
            let mut entry = self.servers[i].clone();
            entry.blocked = true;
            (i, entry)
        });
        self.forget_server(server);
        if let Some((i, entry)) = listed {
            self.servers.insert(i, entry);
        }
        true
    }

    /// `jq`: the number of a server's pending requests to join changed.
    pub fn set_join_requests(&mut self, server: Uuid, pending: i64) {
        let count = self.join_requests.entry(server).or_default();
        count.pending = pending;
        count.changes += 1;
    }

    /// The requests to join `server` that wait for the account's answer: 0
    /// for who may not answer them.
    pub fn open_join_requests(&self, server: Uuid) -> u64 {
        let answers = self
            .detail(server)
            .map(|d| &d.server)
            .or_else(|| self.server(server))
            .is_some_and(Server::answers_join_requests);
        let count = self.join_requests.get(&server).filter(|_| answers);
        count.map_or(0, |c| u64::try_from(c.pending).unwrap_or(0))
    }

    /// `fl`: the number of a server's open flags changed.
    pub fn set_flags(&mut self, server: Uuid, open: i64) {
        let count = self.flags.entry(server).or_default();
        count.pending = open;
        count.changes += 1;
    }

    /// `rh`: a report was handled; false when the notice is known already.
    pub fn add_report_notice(&mut self, notice: ReportNotice) -> bool {
        if self.report_notices.iter().any(|n| n.id == notice.id) {
            return false;
        }
        self.report_notices.insert(0, notice);
        true
    }

    /// The gateway topics the web subscribes (`useGateway.ts`): the open
    /// server and channel, every channel of the open (or last) server (a
    /// voice channel has a chat too, GEL-211) but its forums, which only
    /// say something of posts on screen, every followed post, every DM, the
    /// voice room while in a call, and every listed server.
    pub fn desired_topics(&self) -> Vec<Topic> {
        let mut topics = Vec::new();
        if let Some(server) = self.view.server {
            topics.push(Topic::server(server));
            if let Some(channel) = self.view.channel {
                topics.push(Topic::channel(server, channel));
            }
        } else if let Some(dm) = self.view.channel {
            topics.push(Topic::dm(dm));
        }
        if let Some(server) = self.view.server.or(self.last_server) {
            topics.push(Topic::server(server));
            if let Some(detail) = self.server_details.get(&server) {
                let forum = |c: &&Channel| c.kind.holds_posts();
                for channel in detail.channels.iter().filter(|c| !forum(c)) {
                    topics.push(Topic::channel(server, channel.id));
                }
            }
        }
        for (post, place) in self.followed_posts() {
            topics.push(Topic::channel(place.server, post));
        }
        for dm in &self.dms {
            topics.push(Topic::dm(dm.id()));
        }
        if let (Some(server), Some(channel)) = (self.voice_self.server, self.voice_self.channel) {
            // A conversation has no server to subscribe to (GEL-322).
            if !conversation_call(server, channel) {
                topics.push(Topic::server(server));
            }
            topics.push(Topic::channel(server, channel));
        }
        // Every listed server (`railTopics`, GEL-173): the gateway sends a
        // server's voice roster and Lives only to sockets subscribed to it,
        // and the rail marks calls and Lives on every tile. A blocked
        // server refuses the subscribe.
        for server in self.servers.iter().filter(|s| !s.blocked) {
            topics.push(Topic::server(server.id));
        }
        topics
    }
}

/// `"{name} tippt …"` and friends, as web/src/ws/live.ts.
pub fn typing_text(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => shell::typing_one(one),
        [a, b] => shell::typing_two(a, b),
        [a, b, rest @ ..] => shell::typing_more(a, b, rest.len() as u64),
    }
}

/// Approximates `localeCompare(…, "de")`: case- and umlaut-insensitive.
pub fn collation_key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ä' => 'a',
            'ö' => 'o',
            'ü' => 'u',
            'ß' => 's',
            'é' | 'è' | 'ê' => 'e',
            'á' | 'à' | 'â' => 'a',
            other => other,
        })
        .collect()
}

/// The member list's group of a status: do not disturb is online.
fn group_of(status: PresenceStatus) -> PresenceStatus {
    match status {
        PresenceStatus::Dnd => PresenceStatus::Online,
        other => other,
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_polls;
#[cfg(test)]
mod tests_server_nicknames;
#[cfg(test)]
mod tests_whiteboard;
