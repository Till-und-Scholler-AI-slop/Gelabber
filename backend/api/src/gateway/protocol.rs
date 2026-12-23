//! Compact JSON frames for the native WS gateway.
//!
//! Short field names, no envelope beyond `op`. Chat events are `op: "e"`
//! with `t` = create/edit/delete. Voice presence is `op: "sig"` — live
//! only, no seq, never mixed into the chat stream.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::whiteboard::{Place, WhiteboardCursor, WhiteboardFrame};
use crate::auth::user::ProfileSummary;
use crate::i18n::{Locale, TimeFormat};
use crate::operator::messages::Arrived;
use crate::operator::report_notices::ReportNotice;
use crate::typing_style::TypingStyle;

/// Redis Pub/Sub channel / replay-key prefix. Keep it short.
pub const REDIS_PREFIX: &str = "gb:";

/// The key of a message event's delta that lists whom it mentions without
/// showing it to others (GEL-43). It stays on the server: each socket gets
/// the event through [`ServerFrame::for_user`].
pub const HIDDEN_MENTIONS: &str = "hidden_mentions";

/// The key of a message event's delta that holds the fields its author
/// reads otherwise (GEL-21: an edit they made for themselves under a
/// block). It stays on the server too: [`ServerFrame::for_user`] puts the
/// fields on the author's copy and drops them from everyone's.
pub const AUTHOR_VIEW: &str = "author_view";

/// The key of a message event's delta that holds the reply quote's excerpt
/// as the quoted message's author reads it (GEL-21: their own text of it).
/// [`ServerFrame::for_user`] puts it on that author's copy of `reply` and
/// drops it from everyone's.
pub const REPLY_AUTHOR_VIEW: &str = "reply_author_view";

/// The key of a message event's delta (`true`) that marks it for its
/// author's sockets alone (GEL-21: their edit kept for themselves under a
/// block). [`ServerFrame::for_user`] drops the event for everyone else; the
/// key never goes out.
pub const AUTHOR_ONLY: &str = "author_only";

/// The key of a poll message event's delta (`{"user", "mine"}`) that says
/// what the person whose request it is voted for (GEL-90).
/// [`ServerFrame::for_user`] puts it on their copy as `poll.mine` and drops
/// it from everyone's; without `mine` a client keeps the choice it knows.
pub const POLL_VOTER: &str = "poll_voter";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    Server(Uuid),
    Channel(Uuid),
}

impl Topic {
    pub fn redis_channel(self) -> String {
        match self {
            Self::Server(id) => format!("{REDIS_PREFIX}s:{id}"),
            Self::Channel(id) => format!("{REDIS_PREFIX}c:{id}"),
        }
    }

    pub fn seq_key(self) -> String {
        match self {
            Self::Server(id) => format!("{REDIS_PREFIX}n:s:{id}"),
            Self::Channel(id) => format!("{REDIS_PREFIX}n:c:{id}"),
        }
    }

    pub fn epoch_key(self) -> String {
        format!("{}:ep", self.seq_key())
    }

    pub fn delivery_key(self) -> String {
        format!("{}:delivery", self.seq_key())
    }

    pub fn log_key(self) -> String {
        match self {
            Self::Server(id) => format!("{REDIS_PREFIX}l:s:{id}"),
            Self::Channel(id) => format!("{REDIS_PREFIX}l:c:{id}"),
        }
    }

    pub fn from_redis_channel(name: &str) -> Option<Self> {
        let rest = name.strip_prefix(REDIS_PREFIX)?;
        let (kind, id) = rest.split_once(':')?;
        let id = Uuid::parse_str(id).ok()?;
        match kind {
            "s" => Some(Self::Server(id)),
            "c" => Some(Self::Channel(id)),
            _ => None,
        }
    }

    pub fn of(server_id: Uuid, channel_id: Option<Uuid>) -> Self {
        match channel_id {
            Some(id) => Self::Channel(id),
            None => Self::Server(server_id),
        }
    }
}

/// Ephemeral Pub/Sub (issue 8). Not sequenced, not in the replay log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveTopic {
    Presence(Uuid),
    Typing(Uuid),
}

impl LiveTopic {
    pub fn redis_channel(self) -> String {
        match self {
            Self::Presence(id) => format!("{REDIS_PREFIX}p:{id}"),
            Self::Typing(id) => format!("{REDIS_PREFIX}y:{id}"),
        }
    }

    pub fn from_redis_channel(name: &str) -> Option<Self> {
        let rest = name.strip_prefix(REDIS_PREFIX)?;
        let (kind, id) = rest.split_once(':')?;
        let id = Uuid::parse_str(id).ok()?;
        match kind {
            "p" => Some(Self::Presence(id)),
            "y" => Some(Self::Typing(id)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceStatus {
    #[serde(rename = "o")]
    Online,
    #[serde(rename = "i")]
    Idle,
    /// Do not disturb, set by hand (#590). Only ever shown to others: a
    /// socket reports `o` or `i`, the account's mode turns that into `d`.
    #[serde(rename = "d")]
    Dnd,
    #[serde(rename = "x")]
    Offline,
}

impl PresenceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "o",
            Self::Idle => "i",
            Self::Dnd => "d",
            Self::Offline => "x",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "o" => Some(Self::Online),
            "i" => Some(Self::Idle),
            "d" => Some(Self::Dnd),
            "x" => Some(Self::Offline),
            _ => None,
        }
    }

    /// What others see of a connected account (`self`, from its sockets)
    /// under its manual mode (#590). Not connected stays offline.
    pub fn shown(self, mode: PresenceMode) -> Self {
        match (self, mode) {
            (Self::Offline, _) => Self::Offline,
            (_, PresenceMode::Idle) => Self::Idle,
            (_, PresenceMode::Dnd) => Self::Dnd,
            (_, PresenceMode::Invisible) => Self::Offline,
            (status, PresenceMode::Auto) => status,
        }
    }
}

/// The presence an account sets by hand (#590), account-wide. `Auto` is
/// today's behaviour: online while used, away after a while without input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresenceMode {
    #[default]
    Auto,
    Idle,
    Dnd,
    Invisible,
}

impl PresenceMode {
    /// The column value (`users.presence_mode`), also the JSON spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Idle => "idle",
            Self::Dnd => "dnd",
            Self::Invisible => "invisible",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "auto" => Some(Self::Auto),
            "idle" => Some(Self::Idle),
            "dnd" => Some(Self::Dnd),
            "invisible" => Some(Self::Invisible),
            _ => None,
        }
    }

    /// The one-letter Redis value the presence scripts read; `Auto` has no
    /// key at all.
    pub(crate) fn redis(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Idle => Some("i"),
            Self::Dnd => Some("d"),
            Self::Invisible => Some("v"),
        }
    }

    pub(crate) fn from_redis(raw: &str) -> Self {
        match raw {
            "i" => Self::Idle,
            "d" => Self::Dnd,
            "v" => Self::Invisible,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresenceEntry {
    pub u: Uuid,
    pub st: PresenceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    /// Create.
    C,
    /// Edit (delta in `d`).
    E,
    /// Delete.
    D,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::C => "c",
            Self::E => "e",
            Self::D => "d",
        }
    }
}

/// Voice presence kind (`op: "sig"`). Short letters, not chat `t`.
/// SDP and ICE are not on this socket — they go to the media process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SigKind {
    /// Join a voice channel.
    J,
    /// Leave.
    L,
    /// Publish a track.
    P,
    /// Unpublish a track.
    U,
    /// Mute (session-local; `on` is the new value).
    M,
    /// Deafen (session-local; `on` is the new value).
    D,
    /// Occupancy snapshot after a server subscribe (`snap`).
    R,
    /// Watch someone's Live (client: `o`, `on`; server: the full set `w`).
    W,
    /// Server only: a moderator's mute for everyone (GEL-145); `on` is the
    /// new value. A client that sends it gets `bad_request`.
    Sm,
    /// Server only: a moderator's deafen for everyone (GEL-145), likewise.
    Sd,
    /// The user sits on `seat` of the room view (GEL-205), from the client:
    /// wants to.
    Seat,
    /// What limits the user's Live changed (GEL-226); without `r` nothing
    /// does. Only for those in the channel.
    Q,
}

impl SigKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::J => "j",
            Self::L => "l",
            Self::P => "p",
            Self::U => "u",
            Self::M => "m",
            Self::D => "d",
            Self::R => "r",
            Self::W => "w",
            Self::Sm => "sm",
            Self::Sd => "sd",
            Self::Seat => "seat",
            Self::Q => "q",
        }
    }
}

/// What limits the picture of a Live at its owner (GEL-226). Voice seats in
/// Redis store it, so a new value needs the same care as a [`TrackKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LiveLimit {
    /// The upload.
    Bw,
    /// The device.
    Cpu,
}

/// Microphone / camera / screen and the screen's source audio on pub/unpub.
/// Camera (`v`) and screen (`s`) are in-channel (issue 13); a screen is a
/// Live. The old one-per-channel Go Live (`l`/`la`) is gone (#353).
/// Voice seats in Redis store these: an API that reads a kind it does not
/// know fails the whole room read, so a new kind needs older APIs that
/// share the Redis during an upgrade to skip unknown kinds first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    A,
    V,
    S,
    Sa,
}

impl TrackKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "a",
            Self::V => "v",
            Self::S => "s",
            Self::Sa => "sa",
        }
    }

    pub fn source_parent(self) -> Option<Self> {
        match self {
            Self::Sa => Some(Self::S),
            _ => None,
        }
    }

    pub fn source_audio(self) -> Option<Self> {
        match self {
            Self::S => Some(Self::Sa),
            _ => None,
        }
    }
}

/// One occupant in a voice-state snapshot (`t: "r"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceEntry {
    pub u: Uuid,
    pub c: Uuid,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub m: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub d: bool,
    /// Occupant publishes a screen (`s`): Live, several per channel.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub s: bool,
    /// Live since (ms since the epoch), with `s`: clients order Lives by
    /// it. Absent for a seat an API before v0.15 wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ls: Option<u64>,
    /// Occupant publishes a camera (GEL-165).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub v: bool,
    /// Muted by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sm: bool,
    /// Deafened by a moderator (GEL-145).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sd: bool,
    /// See [`SigEvent::seat`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
}

/// The call in an occupied voice channel (GEL-162). Without `since` nobody
/// knows when it began: Redis lost it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallEntry {
    pub c: Uuid,
    /// When the first person sat down (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// The line the people in the channel set for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// The voice snapshot of one server (`t: "r"`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Roster {
    pub seats: Vec<VoiceEntry>,
    /// By channel id.
    pub calls: Vec<CallEntry>,
}

/// A voice channel's status changed (GEL-162): the `vst` frame between API
/// processes. Without `text` it is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceStatus {
    pub s: Uuid,
    pub c: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl From<VoiceStatus> for ServerFrame {
    fn from(VoiceStatus { s, c, text }: VoiceStatus) -> Self {
        Self::VoiceStatus { s, c, text }
    }
}

/// The preview image of a Live changed (GEL-222): the `lp` frame between API
/// processes. `n` numbers the new image, without it there is none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LivePreview {
    pub s: Uuid,
    pub c: Uuid,
    pub u: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<u64>,
}

impl From<LivePreview> for ServerFrame {
    fn from(LivePreview { s, c, u, n }: LivePreview) -> Self {
        Self::LivePreview { s, c, u, n }
    }
}

/// What a moderator imposed on one member's voice in one server (GEL-145):
/// muted or deafened for everyone. Stored in `server_voice_mutes`, carried
/// on the member's voice seats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moderated {
    pub muted: bool,
    pub deafened: bool,
}

/// One of the two flags of [`Moderated`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModeratorFlag {
    Mute,
    Deafen,
}

/// Compact signaling payload. Redis Pub/Sub carries this as `{"op":"sig",…}`.
/// No `n` — ICE and SDP go stale; there is no replay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SigEvent {
    pub t: SigKind,
    pub s: Uuid,
    pub c: Uuid,
    pub u: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k: Option<TrackKind>,
    /// Mute / deafen: the new value. Omitted on join/leave/media.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// Join snapshot: occupant is muted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub m: Option<bool>,
    /// Join snapshot: occupant is deafened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<bool>,
    /// Join: occupant is muted by a moderator (GEL-145). Absent: not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sm: Option<bool>,
    /// Join: occupant is deafened by a moderator (GEL-145). Absent: not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sd: Option<bool>,
    /// Existing occupant replay sent only to the joining connection.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replay: bool,
    /// Watch (`t: "w"`): the complete, sorted set of owners whose Live the
    /// user watches in this channel. `[]` means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<Vec<Uuid>>,
    /// Join and `t: "seat"`: the occupant's seat in the room view, from 0
    /// (GEL-205). A join without it: all seats are taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seat: Option<u8>,
    /// `t: "q"`: what limits the user's Live. A `p` or `u` of the Live
    /// starts over with nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<LiveLimit>,
}

impl SigEvent {
    fn base(kind: SigKind, server_id: Uuid, channel_id: Uuid, user_id: Uuid) -> Self {
        Self {
            t: kind,
            s: server_id,
            c: channel_id,
            u: user_id,
            k: None,
            on: None,
            m: None,
            d: None,
            sm: None,
            sd: None,
            replay: false,
            w: None,
            seat: None,
            r: None,
        }
    }

    pub fn join(server_id: Uuid, channel_id: Uuid, user_id: Uuid) -> Self {
        Self::join_state(server_id, channel_id, user_id, false, false)
    }

    pub fn join_state(
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
        muted: bool,
        deafened: bool,
    ) -> Self {
        let mut event = Self::base(SigKind::J, server_id, channel_id, user_id);
        event.m = muted.then_some(true);
        event.d = deafened.then_some(true);
        event
    }

    /// A join that also says whether a moderator muted or deafened the
    /// occupant (GEL-145).
    pub fn moderated(mut self, by: Moderated) -> Self {
        self.sm = by.muted.then_some(true);
        self.sd = by.deafened.then_some(true);
        self
    }

    pub fn leave(server_id: Uuid, channel_id: Uuid, user_id: Uuid) -> Self {
        Self::base(SigKind::L, server_id, channel_id, user_id)
    }

    pub fn published(server_id: Uuid, channel_id: Uuid, user_id: Uuid, kind: TrackKind) -> Self {
        let mut event = Self::base(SigKind::P, server_id, channel_id, user_id);
        event.k = Some(kind);
        event
    }

    pub fn unpublished(server_id: Uuid, channel_id: Uuid, user_id: Uuid, kind: TrackKind) -> Self {
        let mut event = Self::base(SigKind::U, server_id, channel_id, user_id);
        event.k = Some(kind);
        event
    }

    pub fn muted(server_id: Uuid, channel_id: Uuid, user_id: Uuid, on: bool) -> Self {
        let mut event = Self::base(SigKind::M, server_id, channel_id, user_id);
        event.on = Some(on);
        event
    }

    pub fn deafened(server_id: Uuid, channel_id: Uuid, user_id: Uuid, on: bool) -> Self {
        let mut event = Self::base(SigKind::D, server_id, channel_id, user_id);
        event.on = Some(on);
        event
    }

    /// A moderator's mute (`sm`) or deafen (`sd`) for everyone changed.
    pub fn moderator(
        kind: ModeratorFlag,
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
        on: bool,
    ) -> Self {
        let kind = match kind {
            ModeratorFlag::Mute => SigKind::Sm,
            ModeratorFlag::Deafen => SigKind::Sd,
        };
        let mut event = Self::base(kind, server_id, channel_id, user_id);
        event.on = Some(on);
        event
    }

    /// `owners` is sorted here, so every copy of a set reads the same.
    pub fn watching(server_id: Uuid, channel_id: Uuid, user_id: Uuid, owners: Vec<Uuid>) -> Self {
        let mut owners = owners;
        owners.sort();
        owners.dedup();
        let mut event = Self::base(SigKind::W, server_id, channel_id, user_id);
        event.w = Some(owners);
        event
    }

    /// The user sits on this seat of the room view now (GEL-205).
    pub fn seated(server_id: Uuid, channel_id: Uuid, user_id: Uuid, seat: u8) -> Self {
        let mut event = Self::base(SigKind::Seat, server_id, channel_id, user_id);
        event.seat = Some(seat);
        event
    }

    /// What limits the user's Live now (GEL-226).
    pub fn limited(
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
        limit: Option<LiveLimit>,
    ) -> Self {
        let mut event = Self::base(SigKind::Q, server_id, channel_id, user_id);
        event.r = limit;
        event
    }
}

/// One compact create/edit/delete event. This is what Redis stores and
/// what the client sees as `{"op":"e", …}`.
///
/// Field order matters: `PUBLISH_LUA` (hub.rs) replaces the first `"n":0`
/// and the first `"ep":null` of the serialized placeholder. Keep `n` and
/// `ep` before `d`, and keep `ep` serialized as `null` when unset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub t: EventKind,
    pub s: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
    pub n: u64,
    #[serde(default)]
    pub ep: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub i: Option<Uuid>,
    /// Shared: one fan-out queues a clone of the event per recipient socket,
    /// and a socket that waits for its check can hold hundreds of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<Arc<Value>>,
}

impl Event {
    pub fn topic(&self) -> Topic {
        Topic::of(self.s, self.c)
    }
}

/// Draft an event before a sequence number is assigned. Issue 5 fills this
/// after a successful REST write; the gateway owns seq + fan-out.
#[derive(Debug, Clone)]
pub struct EventDraft {
    pub kind: EventKind,
    pub server_id: Uuid,
    pub channel_id: Option<Uuid>,
    pub entity_id: Option<Uuid>,
    pub delta: Option<Value>,
}

impl EventDraft {
    pub fn topic(&self) -> Topic {
        Topic::of(self.server_id, self.channel_id)
    }
}

/// Inbound gateway ops. Same JSON as before (`{"op":"s",…}`). Unknown `op`
/// fails to decode; the socket answers `bad_request`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "op")]
pub enum ClientFrame {
    #[serde(rename = "h")]
    Heartbeat,
    #[serde(rename = "s")]
    Subscribe {
        s: Uuid,
        #[serde(default)]
        c: Option<Uuid>,
        #[serde(default)]
        n: Option<u64>,
        #[serde(default)]
        ep: Option<Uuid>,
    },
    #[serde(rename = "u")]
    Unsubscribe {
        s: Uuid,
        #[serde(default)]
        c: Option<Uuid>,
    },
    /// Presence plane for voice: join, leave, pub, mute, deafen.
    /// SDP and ICE are not fields here.
    #[serde(rename = "sig")]
    Sig {
        #[serde(default)]
        s: Option<Uuid>,
        #[serde(default)]
        c: Option<Uuid>,
        #[serde(default)]
        t: Option<SigKind>,
        #[serde(default)]
        k: Option<TrackKind>,
        #[serde(default)]
        on: Option<bool>,
        /// Watch (`t: "w"`): the owner of the Live.
        #[serde(default)]
        o: Option<Uuid>,
        /// Join (`t: "j"`) that moves the call here (GEL-304): the account's
        /// other sockets lose their seats.
        #[serde(default)]
        x: bool,
        /// The seat to take (`t: "seat"`, GEL-205).
        #[serde(default)]
        seat: Option<u8>,
        /// What limits the own Live (`t: "q"`, GEL-226), or nothing.
        #[serde(default)]
        r: Option<LiveLimit>,
        /// Join of a conversation (GEL-322) that starts the call and rings
        /// the others. Without it only a call that runs is joined, so a
        /// reconnect rings nobody.
        #[serde(default)]
        ring: bool,
    },
    /// The page is in front (focused and visible) or not (#243): while one
    /// is, no Web Push goes to the account. `c` is the conversation it
    /// shows in front, `n` that this client shows system notifications
    /// itself (the desktop app with them on): both feed the account's `nf`
    /// (GEL-125). Clients before v0.15 send only `on`.
    #[serde(rename = "f")]
    Focus {
        on: bool,
        #[serde(default)]
        c: Option<Uuid>,
        #[serde(default)]
        n: bool,
    },
    /// Presence: `o` / `i`. Absent `st` means "I am active".
    #[serde(rename = "p")]
    Presence {
        #[serde(default)]
        st: Option<PresenceStatus>,
        /// Whether there was input or the user spoke on this device in the
        /// last seconds, for the AFK channel (GEL-198).
        #[serde(default)]
        a: Option<bool>,
    },
    #[serde(rename = "y")]
    Typing { s: Uuid, c: Uuid, on: bool },
    /// Sets the status of voice channel `c` (GEL-162), or without `text`
    /// clears it.
    #[serde(rename = "vst")]
    VoiceStatus {
        s: Uuid,
        c: Uuid,
        #[serde(default)]
        text: Option<String>,
    },
    /// Opens the server's whiteboard on this socket (GEL-284), or closes it.
    #[serde(rename = "wb")]
    Whiteboard { s: Uuid, on: bool },
    /// Where the user points on the open whiteboard.
    #[serde(rename = "wbc")]
    WhiteboardCursor {
        s: Uuid,
        #[serde(flatten)]
        at: Place,
    },
}

impl ClientFrame {
    /// Whether a bot may send the frame (GEL-292); the others answer
    /// `forbidden`.
    pub fn open_to_bots(&self) -> bool {
        matches!(
            self,
            Self::Heartbeat | Self::Subscribe { .. } | Self::Unsubscribe { .. }
        )
    }
}

impl ClientFrame {
    pub fn is_heartbeat(&self) -> bool {
        matches!(self, Self::Heartbeat)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ServerFrame {
    #[serde(rename = "resync")]
    Resync,
    #[serde(rename = "dm")]
    Dm { c: Uuid },
    /// Group `c` changed for the account (GEL-311): created, renamed,
    /// someone added or gone, or the account left it. The client reads the
    /// group again, and a `404` tells it that it is no longer a member.
    #[serde(rename = "group")]
    Group { c: Uuid },
    #[serde(rename = "h")]
    Heartbeat,
    #[serde(rename = "ok")]
    Ok {
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        n: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
        /// The server's version ([`crate::SERVER_VERSION`]), so a client
        /// whose socket comes back after an upgrade learns of it (GEL-283).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        v: Option<String>,
    },
    #[serde(rename = "e")]
    Event {
        t: EventKind,
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        n: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        i: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        d: Option<Arc<Value>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<i64>,
    },
    #[serde(rename = "gap")]
    Gap {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ep: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    /// Voice signaling. Separate `op` so chat clients never see SDP/ICE
    /// on the sequenced event stream.
    #[serde(rename = "sig")]
    Sig {
        t: SigKind,
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        u: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        k: Option<TrackKind>,
        #[serde(skip_serializing_if = "Option::is_none")]
        on: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        m: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        d: Option<bool>,
        /// See [`SigEvent::sm`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sm: Option<bool>,
        /// See [`SigEvent::sd`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sd: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        snap: Option<Vec<VoiceEntry>>,
        /// With `snap`: the calls of the occupied channels (GEL-162).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calls: Option<Vec<CallEntry>>,
        /// See [`SigEvent::replay`]: clients stay quiet about these.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replay: bool,
        /// See [`SigEvent::w`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        w: Option<Vec<Uuid>>,
        /// See [`SigEvent::seat`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seat: Option<u8>,
        /// See [`SigEvent::r`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<LiveLimit>,
    },
    #[serde(rename = "err")]
    Err {
        e: &'static str,
        /// Why, where `e` alone does not say: `channel_full` (GEL-158) or
        /// `rules_not_accepted` (GEL-160) on a refused join, and in a
        /// conversation `call_unavailable`, `call_over`, `blocked` or
        /// `peer_deleted` (GEL-322). `e` stays a code every client knows. On a refused
        /// `vst` it is `voice_status` (GEL-162), so that nobody takes the
        /// error for one about their seat, and on a refused change of the
        /// seat in the room view `voice_seat` (GEL-205).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        s: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    /// Presence update or snapshot. Never sequenced — not a chat event.
    #[serde(rename = "p")]
    Presence {
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        u: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        st: Option<PresenceStatus>,
        #[serde(skip_serializing_if = "Option::is_none")]
        snap: Option<Vec<PresenceEntry>>,
    },
    /// Typing start / stop in a channel.
    #[serde(rename = "y")]
    Typing {
        s: Uuid,
        c: Uuid,
        u: Uuid,
        on: bool,
        /// The typist's style ([`TypingStyle::wire`]), absent for the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        st: Option<u8>,
    },
    /// A message was pinned or unpinned in a channel or DM (GEL-116).
    #[serde(rename = "pin")]
    Pin { s: Uuid, c: Uuid, m: Uuid, on: bool },
    /// Post `p` of forum `c` is new or changed (GEL-272): its title, tags,
    /// state, first message or replies. Fetch `/api/posts/{p}` again, or
    /// with `x` drop it: it was deleted. To whoever has the forum or the
    /// post open, a deletion to everyone on the server who sees the forum.
    #[serde(rename = "po")]
    Post {
        s: Uuid,
        c: Uuid,
        p: Uuid,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        x: bool,
    },
    /// The posts the account follows changed (GEL-272), on some device or
    /// because one was deleted: fetch `/api/messages/unread` again. Only to
    /// the account's own sockets.
    #[serde(rename = "fp")]
    FollowedPosts,
    /// See [`PostMention`]. Only to the sockets of who is mentioned.
    #[serde(rename = "mp")]
    MentionedInPost(Box<PostMention>),
    /// The account's notification settings changed on some device: fetch
    /// them again. Only to that account's own sockets.
    #[serde(rename = "ns")]
    NotificationSettings,
    /// How the account's clients show messages changed on some device
    /// (GEL-244): fetch it again. Only to that account's own sockets.
    #[serde(rename = "ds")]
    DisplaySettings,
    /// Read positions moved on some device (issue #244): the account's
    /// other sockets clear badges and notifications without asking.
    #[serde(rename = "rd")]
    Read { d: Vec<ReadSync> },
    /// The account's language changed on some device (issue #515): every
    /// socket of the account switches. Only to that account's own sockets.
    #[serde(rename = "lc")]
    Locale { l: Locale },
    /// The account's time format changed on some device (GEL-260): every
    /// socket of the account switches. Only to that account's own sockets.
    #[serde(rename = "tf")]
    TimeFormat { f: TimeFormat },
    /// The account's manual presence (#590) changed on some device or ran
    /// out: `m` the mode, `u` when it ends (none: until changed). Only to
    /// that account's own sockets, which show it instead of what others see.
    #[serde(rename = "pm")]
    PresenceMode {
        m: PresenceMode,
        #[serde(skip_serializing_if = "Option::is_none")]
        u: Option<chrono::DateTime<chrono::Utc>>,
    },
    /// The account is now a member of server `s`: its request to join was
    /// accepted (issue #520). Only to that account's own sockets.
    #[serde(rename = "jn")]
    Joined { s: Uuid },
    /// The account accepted the rules of server `s` on some device
    /// (GEL-160): it takes part there now. Only to its own sockets.
    #[serde(rename = "ra")]
    RulesAccepted { s: Uuid },
    /// The account confirmed a content notice of server `s` on some device
    /// (GEL-264): of its channel `c`, or without one its own. Only to its own
    /// sockets.
    #[serde(rename = "ca")]
    ContentAcknowledged {
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    /// Server `s` has `n` pending requests to join now (issue #520). Only to
    /// the accounts that answer them, on every change and, since v0.30, for
    /// each of their servers when a socket opens (0 included). With `w` new
    /// ones came in (GEL-146), to be announced.
    #[serde(rename = "jq")]
    JoinRequests {
        s: Uuid,
        n: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        w: Option<JoinRequestNotice>,
    },
    /// The account's request to join was declined (GEL-150), to be
    /// announced. Only to that account's own sockets.
    #[serde(rename = "jd")]
    JoinDeclined(JoinDecline),
    /// Server `s` has `n` open flagged messages now (GEL-136). Only to the
    /// accounts that handle them (`servers::flags`).
    #[serde(rename = "fl")]
    Flags { s: Uuid, n: i64 },
    /// One of the account's reports or flags was handled (GEL-136): show
    /// the notice `n`. Only to the reporter's sockets.
    #[serde(rename = "rh")]
    ReportHandled { n: ReportNotice },
    /// The account's friends or friend requests changed (issue #563): fetch
    /// `/api/friends` again. Only to the two accounts concerned. With `n`
    /// the change is news to announce (GEL-242): someone asked the account,
    /// or accepted its request.
    #[serde(rename = "fr")]
    Friends {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RequestNotice>,
    },
    /// The account's incoming message requests changed (issue #563): fetch
    /// `/api/dms/requests` again. To the recipient's sockets, and with `n`
    /// to the sender's when the recipient accepted (GEL-242).
    #[serde(rename = "mr")]
    MessageRequests {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RequestNotice>,
    },
    /// The account blocked or unblocked someone (issue #565): fetch
    /// `/api/users/me/blocks` again. Only to the blocker's sockets; the
    /// blocked person is not told.
    #[serde(rename = "bl")]
    Blocks,
    /// The account's private nicknames changed (GEL-313): one was set or
    /// removed on some device. Fetch `/api/me/nicknames` again. Only to the
    /// account's own sockets; the person named is not told.
    #[serde(rename = "nn")]
    Nicknames,
    /// Whom the account takes message and friend requests from changed
    /// (GEL-320), on some device. Fetch `/api/privacy` again. Only to the
    /// account's own sockets.
    #[serde(rename = "pv")]
    Privacy,
    /// The account's themes changed on some device (GEL-220) and are at
    /// revision `n` now: a client that shows an older one fetches
    /// `/api/me/themes/v2` again. Only to the account's own sockets.
    #[serde(rename = "th")]
    Themes { n: i64 },
    /// The account arranged its servers anew on some device, their order
    /// (GEL-189) or folders (GEL-192): fetch `/api/servers` again. Only to
    /// its own sockets.
    #[serde(rename = "so")]
    Rail,
    /// The account's scheduled messages changed (GEL-96): one was added,
    /// edited, deleted, sent or failed. Fetch `/api/me/scheduled` again.
    #[serde(rename = "sc")]
    Scheduled,
    /// The account's bookmarks changed (GEL-120): fetch
    /// `/api/me/bookmarks/marks` again. With `n` the reminder of one is due,
    /// to be announced.
    #[serde(rename = "bm")]
    Bookmarks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<ReminderNotice>,
    },
    /// What waits for the operators changed (GEL-172): a report was filed
    /// or closed, a feedback entry opened, was done or deleted. Fetch
    /// `/api/operator` again. Only to the operators' sockets.
    #[serde(rename = "oc")]
    OperatorCounts,
    /// The account's official operator messages changed (GEL-191): fetch
    /// `/api/me/operator-messages` again. With `m` a new one arrived, to be
    /// announced like a DM; without it the read state changed. Only to the
    /// recipient's sockets.
    #[serde(rename = "om")]
    OperatorMessage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        m: Option<Arrived>,
    },
    /// Who announces the account's messages (GEL-125): `front` the
    /// conversations its clients show in front, `native` whether a client
    /// that shows system notifications itself (the desktop app) is
    /// connected. Only to that account's own sockets: on a change, and to a
    /// socket that connects while either is set.
    #[serde(rename = "nf")]
    Notifiers { front: Vec<Uuid>, native: bool },
    /// A DM peer's profile changed (GEL-278): clients patch the DM list,
    /// message authors and member rows of that user. Only to the sockets of
    /// accounts that share a DM with them, and to that user's own, which
    /// alone get `u`, when the status ends (GEL-111; `null`: never).
    #[serde(rename = "pf")]
    Profile {
        p: ProfileSummary,
        #[serde(
            default,
            deserialize_with = "crate::profile::present",
            skip_serializing_if = "Option::is_none"
        )]
        u: Option<Option<DateTime<Utc>>>,
    },
    /// The operators' notice changed (GEL-308): fetch `/api/notice` again.
    /// To every socket of every account.
    #[serde(rename = "nt")]
    Notice,
    /// Another socket of the account took the call over to channel `c` of
    /// server `s` (GEL-304): this one lost its voice seat and leaves the call
    /// without signaling. Only to that account's own sockets.
    #[serde(rename = "vm")]
    VoiceMoved { s: Uuid, c: Uuid },
    /// A moderator disconnected this socket from channel `c` of server `s`,
    /// or with `to` moved it to channel `to` (GEL-145). The seat is gone
    /// already: the client ends the call without a leave and, with `to`,
    /// joins that channel. Only to the sockets that held the seat.
    #[serde(rename = "vr")]
    VoiceRemoved {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<Uuid>,
        /// Who or what did it; none is a moderator.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<RemovalReason>,
    },
    /// Someone reacted to one of the account's messages (GEL-231), and the
    /// account wants to hear of it there. Only to the author's sockets.
    #[serde(rename = "rx")]
    Reaction(ReactionNotice),
    /// The status of voice channel `c` changed (GEL-162); without `text` it
    /// is gone. To whoever sees who sits there.
    #[serde(rename = "vst")]
    VoiceStatus {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The Live of `u` in voice channel `c` has a new preview image (GEL-222),
    /// numbered `n`, or without `n` none any more. The image itself is
    /// fetched from `/api/channels/{c}/live-preview/{u}`. To whoever sees the
    /// channel; not replayed.
    #[serde(rename = "lp")]
    LivePreview {
        s: Uuid,
        c: Uuid,
        u: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<u64>,
    },
    /// With `n` someone rings the account into voice channel `c` of server
    /// `s` (GEL-202): clients show a notice for two minutes. Without it the
    /// account answered on some device, and the others close theirs. Only
    /// to that account's own sockets.
    #[serde(rename = "rg")]
    Ring {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    /// With `n` someone calls the account in DM or group `c` (GEL-322):
    /// clients ring for up to 30 seconds. Without it the ring is over: the
    /// account answered on some device, or the call ended. Only to that
    /// account's own sockets.
    #[serde(rename = "cr")]
    CallRing {
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    /// How the ring of the account's own call in `c` goes (GEL-322).
    #[serde(rename = "cs")]
    CallStatus(CallStatus),
    /// News of a server event the account is going to (GEL-280). Only to
    /// sockets that know events ([`crate::knows`]).
    #[serde(rename = "ev")]
    ServerEvent { n: EventNotice },
    /// The server's whiteboard changed (GEL-284). Only to the sockets that
    /// opened it.
    #[serde(rename = "wb")]
    Whiteboard(WhiteboardFrame),
    /// Someone points on the whiteboard, likewise.
    #[serde(rename = "wbc")]
    WhiteboardCursor(WhiteboardCursor),
    /// Someone blocked or unblocked the account (GEL-316). Never written to
    /// a socket: the connection task updates whom it hides
    /// ([`BlockChange::apply`]) and sends what follows from it.
    #[serde(skip)]
    BlockedBy(Box<BlockChange>),
}

/// `u` blocked (`on`) or unblocked the account of the sockets that hear of
/// it (GEL-316), with what those read of `u` from now on: its profile
/// summary `p` and its status `st` on each server and DM `at` it is
/// announced on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockChange {
    pub u: Uuid,
    pub on: bool,
    pub p: ProfileSummary,
    pub st: PresenceStatus,
    pub at: Vec<Uuid>,
}

impl BlockChange {
    /// Updates `blockers`, whom the socket's account is blocked by, and
    /// returns the frames that show `u` anew: its presence on each of `at`
    /// and its profile. They still pass [`ServerFrame::for_user`] and
    /// [`ServerFrame::reduce_card`], so after a block they read offline and
    /// reduced.
    pub fn apply(self, blockers: &mut HashSet<Uuid>) -> Vec<ServerFrame> {
        if self.on {
            blockers.insert(self.u);
        } else {
            blockers.remove(&self.u);
        }
        let mut frames: Vec<ServerFrame> = self
            .at
            .iter()
            .map(|s| ServerFrame::presence(*s, self.u, self.st))
            .collect();
        frames.push(ServerFrame::Profile { p: self.p, u: None });
        frames
    }
}

/// What the one who started a call reads about whom it rings (GEL-322).
/// Who joined is in the roster, not here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallStatus {
    pub c: Uuid,
    /// Milliseconds the ring still goes on; whoever is `ringing` at 0 did
    /// not answer.
    pub left: u64,
    pub people: BTreeMap<Uuid, RingState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RingState {
    Ringing,
    Declined,
    /// Not rung: the same caller rang them less than two minutes ago.
    Limited,
}

/// Who rings, and how (GEL-202).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingNotice {
    /// Its push names the ring by the same two, so that a device which hears
    /// both shows one notification.
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub u: crate::messages::Author,
    /// Do not disturb is on or the server muted: the notice comes without a
    /// sound and without a system notification.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub q: bool,
}

/// What happened to a server event (GEL-280).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventNews {
    Started,
    /// Its start is another now.
    Moved,
    Cancelled,
}

/// News of a server event for someone going (GEL-280): the `ev` frame and
/// the push (`push::events`) say the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventNotice {
    /// This notice's own: its notification on a page and its push share the
    /// tag made of it.
    pub id: Uuid,
    pub k: EventNews,
    pub event: Uuid,
    pub server: Uuid,
    /// The voice channel, which may be gone with a cancelled event.
    pub channel: Uuid,
    pub title: String,
    pub server_name: String,
    /// The voice channel's name, in the account's language.
    pub voice: String,
    pub starts_at: DateTime<Utc>,
    pub at: DateTime<Utc>,
    /// As [`RingNotice::q`]: shown without a sound and without a system
    /// notification.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub q: bool,
}

/// Why a seat was taken from its user, when no moderator did it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemovalReason {
    /// Idle for the server's AFK time (GEL-198).
    Afk,
    /// The call of a conversation is not theirs any more (GEL-322): a
    /// block, or they left the group.
    CallClosed,
}

/// What the author of a message hears of a reaction to it (GEL-231): the
/// `rx` frame and the push (`push::reaction`) say the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReactionNotice {
    pub message: Uuid,
    pub channel: Uuid,
    /// None in a DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Uuid>,
    /// The emoji just added, in its canonical form; a server's own emoji as
    /// `:name:`.
    pub emoji: String,
    /// Who added it.
    pub from: crate::messages::Author,
    /// Everyone else, the author aside, with an open reaction on the
    /// message whom the author does not block: those a bundled notice
    /// stands for too.
    pub others: i64,
    /// The message as its push previews it, in the author's language; empty
    /// while they have not confirmed the content notice in front of it.
    pub excerpt: String,
    pub at: DateTime<Utc>,
}

/// A due reminder of a saved message (GEL-120): the `bm` frame and the push
/// (`push::reminder`) say the same.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderNotice {
    /// This reminder's own: its notification on a page and its push share
    /// the tag made of it.
    pub id: Uuid,
    pub message: Uuid,
    pub channel: Uuid,
    /// None in a DM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Uuid>,
    /// The message is in a voice channel's chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice_chat: bool,
    /// Who wrote the message.
    pub from: crate::messages::Author,
    /// The message as its push previews it, in the account's language; empty
    /// while it has not confirmed the content notice in front of it.
    pub excerpt: String,
    pub at: DateTime<Utc>,
}

/// A conversation's new read position and what is still unread after it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadSync {
    pub channel_id: Uuid,
    pub server_id: Option<Uuid>,
    pub read_message_id: Option<Uuid>,
    pub read_at: Option<chrono::DateTime<chrono::Utc>>,
    pub read_order: Option<i64>,
    pub membership_at: chrono::DateTime<chrono::Utc>,
    pub latest_order: Option<i64>,
    pub unread_count: i64,
    pub mention_count: i64,
    /// The position went back (GEL-225: marked unread, or a read undone):
    /// clients take it as is instead of only moving forward. Absent when
    /// false; older clients ignore it until their next unread snapshot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rewound: bool,
}

impl ServerFrame {
    pub fn event(event: Event) -> Self {
        Self::Event {
            t: event.t,
            s: event.s,
            c: event.c,
            n: event.n,
            ep: event.ep,
            r: event.r,
            i: event.i,
            d: event.d,
        }
    }

    /// Whether it is about server events, for `crate::knows`. remove in
    /// v0.33.
    pub fn is_server_events(&self) -> bool {
        match self {
            Self::ServerEvent { .. } => true,
            Self::Event { c: None, d, .. } => d
                .as_ref()
                .is_some_and(|d| d.get("k").is_some_and(|k| k == "ev")),
            _ => false,
        }
    }

    pub fn subscribed(server_id: Uuid, channel_id: Option<Uuid>, n: u64) -> Self {
        Self::Ok {
            s: server_id,
            c: channel_id,
            n,
            ep: None,
            v: Some(crate::SERVER_VERSION.to_owned()),
        }
    }

    pub fn gap(server_id: Uuid, channel_id: Option<Uuid>) -> Self {
        Self::Gap {
            s: server_id,
            c: channel_id,
            ep: None,
        }
    }

    pub fn with_epoch(mut self, epoch: Uuid) -> Self {
        match &mut self {
            Self::Ok { ep, .. } | Self::Gap { ep, .. } => *ep = Some(epoch),
            _ => {}
        }
        self
    }

    pub fn error(code: &'static str, server_id: Option<Uuid>, channel_id: Option<Uuid>) -> Self {
        Self::Err {
            e: code,
            r: None,
            s: server_id,
            c: channel_id,
        }
    }

    /// A refused join that clients explain: the channel's user limit
    /// (GEL-158), rules to accept (GEL-160) or why a conversation's call
    /// cannot be joined (GEL-322). `forbidden` with the `reason`
    /// beside it: a client waits forever on a code it does not know.
    pub fn join_refused(reason: &'static str, server_id: Uuid, channel_id: Uuid) -> Self {
        Self::Err {
            e: "forbidden",
            r: Some(reason),
            s: Some(server_id),
            c: Some(channel_id),
        }
    }

    /// A refused `vst` (GEL-162).
    pub fn voice_status_refused(code: &'static str, server_id: Uuid, channel_id: Uuid) -> Self {
        Self::Err {
            e: code,
            r: Some("voice_status"),
            s: Some(server_id),
            c: Some(channel_id),
        }
    }

    /// A refused change of the seat in the room view (GEL-205).
    pub fn voice_seat_refused(code: &'static str, server_id: Uuid, channel_id: Uuid) -> Self {
        Self::Err {
            e: code,
            r: Some("voice_seat"),
            s: Some(server_id),
            c: Some(channel_id),
        }
    }

    /// A whiteboard that was not opened (GEL-284).
    pub fn whiteboard_refused(code: &'static str, server_id: Uuid) -> Self {
        Self::Err {
            e: code,
            r: Some(super::whiteboard::REFUSED),
            s: Some(server_id),
            c: None,
        }
    }

    pub fn sig(event: SigEvent) -> Self {
        Self::Sig {
            t: event.t,
            s: event.s,
            c: Some(event.c),
            u: Some(event.u),
            k: event.k,
            on: event.on,
            m: event.m,
            d: event.d,
            sm: event.sm,
            sd: event.sd,
            snap: None,
            calls: None,
            replay: event.replay,
            w: event.w,
            seat: event.seat,
            r: event.r,
        }
    }

    pub fn voice_snap(server_id: Uuid, roster: Roster) -> Self {
        Self::Sig {
            t: SigKind::R,
            s: server_id,
            c: None,
            u: None,
            k: None,
            on: None,
            m: None,
            d: None,
            sm: None,
            sd: None,
            snap: Some(roster.seats),
            calls: Some(roster.calls),
            replay: false,
            w: None,
            seat: None,
            r: None,
        }
    }

    pub fn presence(server_id: Uuid, user_id: Uuid, status: PresenceStatus) -> Self {
        Self::Presence {
            s: server_id,
            u: Some(user_id),
            st: Some(status),
            snap: None,
        }
    }

    /// The frame as someone reads it whose history starts at `from`
    /// ([`crate::servers::membership::Membership::history_from`], GEL-607):
    /// nothing of a message written before, and a quote of one as
    /// unavailable.
    pub fn read_from(&self, from: DateTime<Utc>) -> HistoryCut {
        let Self::Event {
            c: Some(_),
            d: Some(delta),
            ..
        } = self
        else {
            return HistoryCut::Whole;
        };
        let before = |at: &Value| {
            at.as_str()
                .and_then(|at| at.parse::<DateTime<Utc>>().ok())
                .is_some_and(|at| at < from)
        };
        if before(&delta["created_at"]) {
            return HistoryCut::Hidden;
        }
        if !before(&delta["reply"]["created_at"]) {
            return HistoryCut::Whole;
        }
        let Some(id) = delta["reply"]["id"].as_str().and_then(|id| id.parse().ok()) else {
            return HistoryCut::Hidden;
        };
        let mut frame = self.clone();
        if let Self::Event { d: Some(d), .. } = &mut frame {
            let mut cut = (**d).clone();
            cut["reply"] = serde_json::to_value(crate::messages::replies::Reply::unavailable(id))
                .unwrap_or_default();
            *d = Arc::new(cut);
        }
        HistoryCut::Quoted(Box::new(frame))
    }

    /// Whether a bot's socket gets the frame (GEL-292): what happens in its
    /// server, and the answers to its own frames. No presence, no typing, no
    /// voice, and nothing an account's devices tell each other.
    pub fn open_to_bots(&self) -> bool {
        matches!(
            self,
            Self::Resync
                | Self::Heartbeat
                | Self::Ok { .. }
                | Self::Event { .. }
                | Self::Gap { .. }
                | Self::Err { .. }
                | Self::Pin { .. }
        )
    }

    /// The frame as `user` may read it, whom `blockers` block (GEL-316):
    /// each of them reads offline and is left out of presence snapshots.
    /// What of a profile `user` may read is [`Self::reduce_card`]'s part. A
    /// message event names under
    /// [`HIDDEN_MENTIONS`] whom it mentions without showing it to others
    /// (GEL-43): that list never goes out, and `user`, when on it, reads
    /// themselves among the `mentions`, in their stored (ascending) order.
    /// Under [`AUTHOR_VIEW`] it holds what its author reads otherwise
    /// (GEL-21): only the author's copy carries those fields, as only the
    /// quoted message's author's copy carries [`REPLY_AUTHOR_VIEW`]. An event
    /// marked [`AUTHOR_ONLY`] is `None` for everyone but its author, and only
    /// the copy of the one under [`POLL_VOTER`] says what they voted for.
    pub fn for_user(self, user: Uuid, blockers: &HashSet<Uuid>) -> Option<Self> {
        let frame = if blockers.is_empty() {
            self
        } else {
            self.behind_blocks(blockers)
        };
        if let Self::WhiteboardCursor(cursor) = &frame
            && blockers.contains(&cursor.u)
        {
            return None;
        }
        let (t, s, c, n, ep, i, d, r) = match frame {
            Self::Event {
                t,
                s,
                c,
                n,
                ep,
                i,
                d: Some(d),
                r,
            } if [
                HIDDEN_MENTIONS,
                AUTHOR_VIEW,
                REPLY_AUTHOR_VIEW,
                AUTHOR_ONLY,
                POLL_VOTER,
            ]
            .iter()
            .any(|key| d.get(key).is_some()) =>
            {
                (t, s, c, n, ep, i, d, r)
            }
            frame => return Some(frame),
        };
        let mut delta = (*d).clone();
        let me = user.to_string();
        let author = delta["author"]["id"].as_str() == Some(me.as_str());
        let author_only = delta
            .as_object_mut()
            .and_then(|fields| fields.remove(AUTHOR_ONLY));
        if author_only.is_some() && !author {
            return None;
        }
        let author_view = delta
            .as_object_mut()
            .and_then(|fields| fields.remove(AUTHOR_VIEW));
        if author
            && let (Some(fields), Some(Value::Object(view))) = (delta.as_object_mut(), author_view)
        {
            fields.extend(view);
        }
        let reply_view = delta
            .as_object_mut()
            .and_then(|fields| fields.remove(REPLY_AUTHOR_VIEW));
        if let Some(excerpt) = reply_view
            && delta["reply"]["author"]["id"].as_str() == Some(me.as_str())
        {
            delta["reply"]["excerpt"] = excerpt;
        }
        let voter = delta
            .as_object_mut()
            .and_then(|fields| fields.remove(POLL_VOTER));
        if let Some(mut voter) = voter
            && voter["user"].as_str() == Some(me.as_str())
        {
            delta["poll"]["mine"] = voter["mine"].take();
        }
        let hidden = delta
            .as_object_mut()
            .and_then(|fields| fields.remove(HIDDEN_MENTIONS));
        let own = hidden
            .as_ref()
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(me.as_str())));
        if own && let Some(mentions) = delta.get_mut("mentions").and_then(Value::as_array_mut) {
            let at = mentions
                .iter()
                .position(|id| id.as_str().is_some_and(|id| id > me.as_str()))
                .unwrap_or(mentions.len());
            mentions.insert(at, Value::String(me));
        }
        Some(Self::Event {
            t,
            s,
            c,
            n,
            ep,
            i,
            d: Some(Arc::new(delta)),
            r,
        })
    }

    /// The part of [`Self::for_user`] that hides `blockers`.
    fn behind_blocks(self, blockers: &HashSet<Uuid>) -> Self {
        match self {
            Self::Presence {
                s,
                u: Some(u),
                snap,
                ..
            } if blockers.contains(&u) => Self::Presence {
                s,
                u: Some(u),
                st: Some(PresenceStatus::Offline),
                snap,
            },
            Self::Presence {
                s,
                u,
                st,
                snap: Some(mut snap),
            } => {
                snap.retain(|entry| !blockers.contains(&entry.u));
                Self::Presence {
                    s,
                    u,
                    st,
                    snap: Some(snap),
                }
            }
            frame => frame,
        }
    }

    /// Whose card fields the frame carries: a changed profile (`pf`), or the
    /// profile or member row of a server event.
    pub fn card_owner(&self) -> Option<Uuid> {
        match self {
            Self::Profile { p, .. } => Some(p.user_id),
            Self::Event { d: Some(d), .. } => CARD_KEYS
                .iter()
                .find_map(|key| d[*key]["user_id"].as_str()?.parse().ok()),
            _ => None,
        }
    }

    /// Reduces the card fields for a reader who does not see
    /// [`Self::card_owner`]'s card whole
    /// ([`whole_cards`](crate::auth::user::whole_cards)). The socket's task
    /// asks for each such frame as it sends it, so a block, a friendship and
    /// the setting (GEL-102) hold from their commit on, for replayed events
    /// too.
    pub fn reduce_card(&mut self) {
        match self {
            Self::Profile { p, .. } => *p = p.clone().reduced(),
            Self::Event { d: Some(d), .. } => {
                let delta = Arc::make_mut(d);
                for key in CARD_KEYS {
                    if delta[key].is_object() {
                        reduce_summary(&mut delta[key]);
                    }
                }
            }
            _ => {}
        }
    }

    /// The message of an event that carries a poll.
    pub fn poll(&self) -> Option<Uuid> {
        match self {
            Self::Event {
                i, d: Some(delta), ..
            } if delta["poll"].is_object() => *i,
            _ => None,
        }
    }

    /// Puts what the reader voted for (`mine`) on an event that carries a
    /// poll ([`ServerFrame::poll`]).
    pub fn set_votes(&mut self, mine: &[i16]) {
        if let Self::Event { d: Some(delta), .. } = self {
            Arc::make_mut(delta)["poll"]["mine"] = serde_json::json!(mine);
        }
    }

    /// The message of an event that carries a forward (GEL-151).
    pub fn forward(&self) -> Option<Uuid> {
        match self {
            Self::Event {
                i, d: Some(delta), ..
            } if delta["forward"].is_object() => *i,
            _ => None,
        }
    }

    /// Puts where the original is on an event that carries a forward, for a
    /// reader who sees it there ([`crate::messages::forwards::origins`]).
    pub fn set_origin(&mut self, origin: &crate::messages::forwards::Origin) {
        if let Self::Event { d: Some(delta), .. } = self {
            Arc::make_mut(delta)["forward"]["origin"] = serde_json::json!(origin);
        }
    }

    pub fn presence_snap(server_id: Uuid, snap: Vec<PresenceEntry>) -> Self {
        Self::Presence {
            s: server_id,
            u: None,
            st: None,
            snap: Some(snap),
        }
    }

    /// Someone types in their style, or has stopped (`None`).
    pub fn typing(
        server_id: Uuid,
        channel_id: Uuid,
        user_id: Uuid,
        typing: Option<TypingStyle>,
    ) -> Self {
        Self::Typing {
            s: server_id,
            c: channel_id,
            u: user_id,
            on: typing.is_some(),
            st: typing.and_then(TypingStyle::wire),
        }
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

const CARD_KEYS: [&str; 2] = ["profile", "member"];

/// `row`, a profile summary or a member row of an event, with the fields
/// [`ProfileSummary::reduced`] clears emptied.
fn reduce_summary(row: &mut Value) {
    let reduced = serde_json::from_value::<ProfileSummary>(row.clone())
        .map(ProfileSummary::reduced)
        .and_then(serde_json::to_value);
    if let (Value::Object(fields), Ok(Value::Object(reduced))) = (row, reduced) {
        fields.extend(reduced);
    }
}

/// Owned presence, typing, pin or post payload on Redis Pub/Sub. Separate from
/// [`ServerFrame`] so we do not deserialize the `'static` `err` variant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum LiveFrame {
    #[serde(rename = "p")]
    Presence {
        s: Uuid,
        #[serde(skip_serializing_if = "Option::is_none")]
        u: Option<Uuid>,
        #[serde(skip_serializing_if = "Option::is_none")]
        st: Option<PresenceStatus>,
        #[serde(skip_serializing_if = "Option::is_none")]
        snap: Option<Vec<PresenceEntry>>,
    },
    #[serde(rename = "y")]
    Typing {
        s: Uuid,
        c: Uuid,
        u: Uuid,
        on: bool,
        /// The typist's style ([`TypingStyle::wire`]), absent for the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        st: Option<u8>,
    },
    #[serde(rename = "pin")]
    Pin { s: Uuid, c: Uuid, m: Uuid, on: bool },
    #[serde(rename = "po")]
    Post {
        s: Uuid,
        c: Uuid,
        p: Uuid,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        x: bool,
    },
}

/// A message of a post whose topic the account's clients do not have
/// (GEL-272): it names the account in one it does not follow, or wakes one
/// it follows. The frame says what a notification shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostMention {
    pub s: Uuid,
    /// The forum.
    pub c: Uuid,
    /// The post's title.
    pub t: String,
    /// The message, as the post's event stream has it, without what it
    /// answers.
    pub d: Value,
    /// It names the account personally (`names_personally`), not only
    /// through `@everyone` or `@here`. An API of v0.32 beside this one sends
    /// none, as its clients take every mention in the frame for such a one
    /// (remove in v0.34).
    #[serde(default = "named")]
    pub p: bool,
}

fn named() -> bool {
    true
}

/// News of a friend or message request for its popup (GEL-242), on `fr`
/// and `mr`. Sent only where a push would be: not for a request asked again
/// within its cooldown, and never across a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestNotice {
    pub k: RequestEvent,
    /// Who asked, or who accepted.
    pub u: crate::friends::Person,
    /// The message request's DM (`mr` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c: Option<Uuid>,
}

impl RequestNotice {
    pub fn new(k: RequestEvent, u: crate::friends::Person, c: Option<Uuid>) -> Self {
        Self { k, u, c }
    }
}

/// New requests to join a server, as the pages announce them (GEL-146): the
/// first one by name, those of the minutes after it only counted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoinRequestNotice {
    /// How many are new.
    pub n: i64,
    /// Who asked, when it is one person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u: Option<crate::friends::Person>,
}

/// A declined request to join server `s` (GEL-150). The account is no member,
/// so the frame names the server. It does not say who declined.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoinDecline {
    pub s: Uuid,
    /// The server's name.
    pub n: String,
    /// Its picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<String>,
    /// When the account may ask again.
    pub u: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestEvent {
    /// `u` asked the account.
    Incoming,
    /// `u` accepted the account's request.
    Accepted,
}

/// What goes to every socket of one account (`Gateway::publish_user`). Owned,
/// unlike `ServerFrame`, so it comes back out of Redis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum UserFrame {
    #[serde(rename = "ns")]
    NotificationSettings,
    #[serde(rename = "ds")]
    DisplaySettings,
    #[serde(rename = "fp")]
    FollowedPosts,
    #[serde(rename = "mp")]
    MentionedInPost(Box<PostMention>),
    #[serde(rename = "rd")]
    Read { d: Vec<ReadSync> },
    #[serde(rename = "lc")]
    Locale { l: Locale },
    #[serde(rename = "tf")]
    TimeFormat { f: TimeFormat },
    #[serde(rename = "pm")]
    PresenceMode {
        m: PresenceMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        u: Option<chrono::DateTime<chrono::Utc>>,
    },
    #[serde(rename = "jn")]
    Joined { s: Uuid },
    #[serde(rename = "ra")]
    RulesAccepted { s: Uuid },
    #[serde(rename = "ca")]
    ContentAcknowledged {
        s: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        c: Option<Uuid>,
    },
    #[serde(rename = "jq")]
    JoinRequests {
        s: Uuid,
        n: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        w: Option<JoinRequestNotice>,
    },
    #[serde(rename = "jd")]
    JoinDeclined(JoinDecline),
    #[serde(rename = "fl")]
    Flags { s: Uuid, n: i64 },
    #[serde(rename = "rh")]
    ReportHandled { n: ReportNotice },
    #[serde(rename = "fr")]
    Friends {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RequestNotice>,
    },
    #[serde(rename = "mr")]
    MessageRequests {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RequestNotice>,
    },
    #[serde(rename = "bl")]
    Blocks,
    #[serde(rename = "nn")]
    Nicknames,
    #[serde(rename = "pv")]
    Privacy,
    #[serde(rename = "th")]
    Themes { n: i64 },
    #[serde(rename = "so")]
    Rail,
    #[serde(rename = "sc")]
    Scheduled,
    #[serde(rename = "bm")]
    Bookmarks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<ReminderNotice>,
    },
    #[serde(rename = "oc")]
    OperatorCounts,
    #[serde(rename = "om")]
    OperatorMessage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        m: Option<Arrived>,
    },
    #[serde(rename = "nf")]
    Notifiers { front: Vec<Uuid>, native: bool },
    #[serde(rename = "pf")]
    Profile {
        p: ProfileSummary,
        #[serde(
            default,
            deserialize_with = "crate::profile::present",
            skip_serializing_if = "Option::is_none"
        )]
        u: Option<Option<DateTime<Utc>>>,
    },
    /// A take-over's notice. `n` is its stamp (Redis `TIME`, µs): a socket
    /// whose seat took the call over at `n` or later keeps it. It stays
    /// between API processes; sockets get [`ServerFrame::VoiceMoved`].
    #[serde(rename = "vm")]
    VoiceMoved { s: Uuid, c: Uuid, n: u64 },
    /// A moderator's mute or deafen of the account in server `s` changed
    /// (GEL-145): every API process updates the account's seats there. It
    /// stays between API processes; the room hears `sig` `sm` / `sd`.
    #[serde(rename = "vf")]
    VoiceModerated { s: Uuid, f: Moderated },
    /// A moderator took the account out of channel `c` (GEL-145): the API
    /// process that holds a seat there drops it and tells that socket with
    /// [`ServerFrame::VoiceRemoved`], the same fields.
    #[serde(rename = "vr")]
    VoiceRemoved {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<Uuid>,
        /// Who or what did it; none is a moderator.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        r: Option<RemovalReason>,
    },
    #[serde(rename = "rx")]
    Reaction(ReactionNotice),
    #[serde(rename = "rg")]
    Ring {
        s: Uuid,
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    #[serde(rename = "cr")]
    CallRing {
        c: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        n: Option<RingNotice>,
    },
    #[serde(rename = "cs")]
    CallStatus(CallStatus),
    #[serde(rename = "ev")]
    ServerEvent { n: EventNotice },
    /// To the account someone blocked or unblocked (GEL-316). It stays
    /// between API processes; sockets get [`ServerFrame::BlockedBy`].
    #[serde(rename = "bb")]
    BlockedBy(BlockChange),
}

impl UserFrame {
    /// The frame the account's sockets get, or `None` for
    /// [`UserFrame::VoiceModerated`], which none gets. The take-over and the
    /// removal reach only the sockets whose seat their API process dropped.
    pub fn for_sockets(self) -> Option<ServerFrame> {
        Some(match self {
            UserFrame::NotificationSettings => ServerFrame::NotificationSettings,
            UserFrame::DisplaySettings => ServerFrame::DisplaySettings,
            UserFrame::FollowedPosts => ServerFrame::FollowedPosts,
            UserFrame::MentionedInPost(mention) => ServerFrame::MentionedInPost(mention),
            UserFrame::Read { d } => ServerFrame::Read { d },
            UserFrame::Locale { l } => ServerFrame::Locale { l },
            UserFrame::TimeFormat { f } => ServerFrame::TimeFormat { f },
            UserFrame::PresenceMode { m, u } => ServerFrame::PresenceMode { m, u },
            UserFrame::Joined { s } => ServerFrame::Joined { s },
            UserFrame::RulesAccepted { s } => ServerFrame::RulesAccepted { s },
            UserFrame::ContentAcknowledged { s, c } => ServerFrame::ContentAcknowledged { s, c },
            UserFrame::JoinRequests { s, n, w } => ServerFrame::JoinRequests { s, n, w },
            UserFrame::JoinDeclined(notice) => ServerFrame::JoinDeclined(notice),
            UserFrame::Flags { s, n } => ServerFrame::Flags { s, n },
            UserFrame::ReportHandled { n } => ServerFrame::ReportHandled { n },
            UserFrame::Friends { n } => ServerFrame::Friends { n },
            UserFrame::MessageRequests { n } => ServerFrame::MessageRequests { n },
            UserFrame::Blocks => ServerFrame::Blocks,
            UserFrame::Nicknames => ServerFrame::Nicknames,
            UserFrame::Privacy => ServerFrame::Privacy,
            UserFrame::Themes { n } => ServerFrame::Themes { n },
            UserFrame::Rail => ServerFrame::Rail,
            UserFrame::Scheduled => ServerFrame::Scheduled,
            UserFrame::Bookmarks { n } => ServerFrame::Bookmarks { n },
            UserFrame::OperatorCounts => ServerFrame::OperatorCounts,
            UserFrame::OperatorMessage { m } => ServerFrame::OperatorMessage { m },
            UserFrame::Notifiers { front, native } => ServerFrame::Notifiers { front, native },
            UserFrame::Profile { p, u } => ServerFrame::Profile { p, u },
            UserFrame::VoiceMoved { s, c, .. } => ServerFrame::VoiceMoved { s, c },
            UserFrame::VoiceRemoved { s, c, to, r } => ServerFrame::VoiceRemoved { s, c, to, r },
            UserFrame::Reaction(notice) => ServerFrame::Reaction(notice),
            UserFrame::Ring { s, c, n } => ServerFrame::Ring { s, c, n },
            UserFrame::CallRing { c, n } => ServerFrame::CallRing { c, n },
            UserFrame::CallStatus(status) => ServerFrame::CallStatus(status),
            UserFrame::ServerEvent { n } => ServerFrame::ServerEvent { n },
            UserFrame::BlockedBy(change) => ServerFrame::BlockedBy(Box::new(change)),
            UserFrame::VoiceModerated { .. } => return None,
        })
    }
}

/// What goes to every socket on every API process (`Gateway::broadcast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum BroadcastFrame {
    #[serde(rename = "nt")]
    Notice,
}

impl From<BroadcastFrame> for ServerFrame {
    fn from(frame: BroadcastFrame) -> Self {
        match frame {
            BroadcastFrame::Notice => Self::Notice,
        }
    }
}

impl From<LiveFrame> for ServerFrame {
    fn from(frame: LiveFrame) -> Self {
        match frame {
            LiveFrame::Presence { s, u, st, snap } => Self::Presence { s, u, st, snap },
            LiveFrame::Typing { s, c, u, on, st } => Self::Typing { s, c, u, on, st },
            LiveFrame::Pin { s, c, m, on } => Self::Pin { s, c, m, on },
            LiveFrame::Post { s, c, p, x } => Self::Post { s, c, p, x },
        }
    }
}

impl From<Event> for ServerFrame {
    fn from(event: Event) -> Self {
        Self::event(event)
    }
}

/// What [`ServerFrame::read_from`] leaves of a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryCut {
    /// All of it.
    Whole,
    /// Nothing: it is about a message written before the cut.
    Hidden,
    /// This copy, which quotes such a message as unavailable.
    Quoted(Box<ServerFrame>),
}

/// What to send a reconnecting client that last saw `client_n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatchUp<T> {
    /// Already at (or past) the head — nothing to replay.
    None,
    /// Contiguous events `client_n+1 ..= current`.
    Replay(Vec<T>),
    /// The bounded buffer cannot fill the hole; client must refetch REST.
    Gap,
}

/// Decides replay vs gap. `events` is the Redis log (any order). `current`
/// is the topic's latest seq. `client_n == None` means a fresh subscribe:
/// do not dump history (REST owns that).
pub fn plan_catch_up<T: Clone>(
    client_n: Option<u64>,
    current: u64,
    events: &[T],
    seq_of: impl Fn(&T) -> u64,
) -> CatchUp<T> {
    let Some(client_n) = client_n else {
        return CatchUp::None;
    };
    if client_n > current {
        return CatchUp::Gap;
    }
    if client_n == current {
        return CatchUp::None;
    }

    let mut replay: Vec<T> = events
        .iter()
        .filter(|event| seq_of(event) > client_n && seq_of(event) <= current)
        .cloned()
        .collect();
    replay.sort_by_key(|event| seq_of(event));

    let mut expect = client_n + 1;
    for event in &replay {
        if seq_of(event) != expect {
            return CatchUp::Gap;
        }
        expect += 1;
    }
    if expect != current + 1 {
        return CatchUp::Gap;
    }
    CatchUp::Replay(replay)
}

#[cfg(test)]
mod tests {
    /// The frame the socket writes, not only the event, carries `replay`.
    #[test]
    fn occupant_replay_is_explicit_and_legacy_events_default_to_live() {
        let id = uuid::Uuid::new_v4();
        let live = super::SigEvent::join(id, id, id);
        let json = serde_json::to_value(super::ServerFrame::sig(live.clone())).unwrap();
        assert!(json.get("replay").is_none(), "{json}");
        let decoded: super::SigEvent = serde_json::from_value(json).unwrap();
        assert!(!decoded.replay);
        let mut replay = live;
        replay.replay = true;
        let json = serde_json::to_value(super::ServerFrame::sig(replay)).unwrap();
        assert_eq!(json["replay"], true, "{json}");
    }

    use super::*;

    fn ev(n: &u64) -> u64 {
        *n
    }

    #[test]
    fn topic_keys_round_trip() {
        let id = Uuid::from_u128(1);
        let topic = Topic::Channel(id);
        for topic in [topic, Topic::Server(id)] {
            assert_eq!(
                Topic::from_redis_channel(&topic.redis_channel()),
                Some(topic)
            );
        }
        assert!(topic.seq_key().starts_with("gb:n:c:"));
        assert!(topic.log_key().starts_with("gb:l:c:"));
        for live in [LiveTopic::Presence(id), LiveTopic::Typing(id)] {
            assert_eq!(
                LiveTopic::from_redis_channel(&live.redis_channel()),
                Some(live)
            );
            assert!(Topic::from_redis_channel(&live.redis_channel()).is_none());
        }
    }

    #[test]
    fn every_topic_keeps_its_own_redis_keys() {
        // Two topics sharing a key would share a cursor, an epoch or a log:
        // a reset of one would send every client of the other a gap.
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut keys = std::collections::HashSet::new();
        for topic in [
            Topic::Server(a),
            Topic::Server(b),
            Topic::Channel(a),
            Topic::Channel(b),
        ] {
            for key in [
                topic.redis_channel(),
                topic.seq_key(),
                topic.epoch_key(),
                topic.delivery_key(),
                topic.log_key(),
            ] {
                assert!(keys.insert(key.clone()), "{key:?} of {topic:?} is shared");
            }
        }
        for live in [LiveTopic::Presence(a), LiveTopic::Typing(a)] {
            let key = live.redis_channel();
            assert!(keys.insert(key.clone()), "{key:?} of {live:?} is shared");
        }
    }

    #[test]
    fn event_frame_is_compact() {
        let event = Event {
            t: EventKind::C,
            s: Uuid::from_u128(1),
            c: Some(Uuid::from_u128(2)),
            n: 7,
            ep: None,
            r: None,
            i: Some(Uuid::from_u128(3)),
            d: Some(Arc::new(serde_json::json!({"b":"hi"}))),
        };
        let json = ServerFrame::event(event).to_json().unwrap();
        assert!(json.starts_with(r#"{"op":"e","t":"c""#));
    }

    /// GEL-316, GEL-102: whom the reader is blocked by reads offline and
    /// leaves the snapshot; whose card the reader does not see whole has the
    /// reduced summary in `pf`, in the profile event and in the member row
    /// of a join. Everyone else is untouched. Their nickname in the server
    /// (GEL-91) stays.
    #[test]
    fn frames_about_a_blocker_read_offline_and_hidden_cards_reduced() {
        let (reader, blocker, other, s) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(9),
        );
        let blockers = HashSet::from([blocker]);
        let read = |frame: ServerFrame| {
            let mut frame = frame.for_user(reader, &blockers).unwrap();
            if frame.card_owner() == Some(blocker) {
                frame.reduce_card();
            }
            serde_json::to_value(frame).unwrap()
        };
        let summary = |user: Uuid| ProfileSummary {
            user_id: user,
            name: "Ada".into(),
            username: "ada".into(),
            avatar_url: Some("/a.png".into()),
            status_text: Some("Im Urlaub".into()),
            status_emoji: Some("🌴".into()),
            accent_color: Some("#3366ff".into()),
            avatar_decoration: Some("rainbow".into()),
            name_style: crate::auth::user::NameStyle {
                name_font: Some("italic".into()),
                name_color: Some("teal".into()),
            },
            tag: Some(crate::directory::tags::ServerTag {
                server_id: s,
                text: "FILM".into(),
                emoji: None,
            }),
        };
        let reduced = |user: Uuid| {
            serde_json::json!({
                "user_id": user, "name": "Ada", "username": "ada", "avatar_url": "/a.png",
                "status_text": null, "status_emoji": null, "accent_color": null,
                "avatar_decoration": "rainbow",
                "name_font": "italic", "name_color": "teal", "tag": null,
            })
        };
        let event = |d: serde_json::Value| {
            ServerFrame::event(Event {
                t: EventKind::E,
                s,
                c: None,
                n: 1,
                ep: None,
                r: None,
                i: None,
                d: Some(Arc::new(d)),
            })
        };

        let online = |u| ServerFrame::presence(s, u, PresenceStatus::Online);
        assert_eq!(read(online(blocker))["st"], "x");
        assert_eq!(read(online(other))["st"], "o");
        let snap = ServerFrame::presence_snap(
            s,
            [blocker, other]
                .map(|u| PresenceEntry {
                    u,
                    st: PresenceStatus::Online,
                })
                .to_vec(),
        );
        assert_eq!(
            read(snap)["snap"],
            serde_json::json!([{ "u": other, "st": "o" }])
        );
        assert_eq!(
            read(ServerFrame::Profile {
                p: summary(blocker),
                u: None,
            })["p"],
            reduced(blocker)
        );
        assert_eq!(
            read(ServerFrame::Profile {
                p: summary(other),
                u: None
            })["p"],
            serde_json::to_value(summary(other)).unwrap()
        );
        let changed =
            |u| event(serde_json::json!({ "k": "m", "profile": summary(u), "nickname": "Adi" }));
        assert_eq!(read(changed(blocker))["d"]["profile"], reduced(blocker));
        assert_eq!(read(changed(blocker))["d"]["nickname"], "Adi");
        assert_eq!(
            read(changed(other))["d"]["profile"]["status_text"],
            "Im Urlaub"
        );
        assert_eq!(read(changed(other))["d"]["profile"]["status_emoji"], "🌴");
        let joined = |u| {
            let mut member = serde_json::to_value(summary(u)).unwrap();
            member["nickname"] = "Adi".into();
            member["joined_at"] = "2026-12-01T00:00:00Z".into();
            member["role"] = "member".into();
            event(serde_json::json!({ "k": "j", "member": member }))
        };
        let row = read(joined(blocker))["d"]["member"].clone();
        let mut want = reduced(blocker);
        want["nickname"] = "Adi".into();
        want["joined_at"] = "2026-12-01T00:00:00Z".into();
        want["role"] = "member".into();
        assert_eq!(row, want);
        assert_eq!(
            read(joined(other))["d"]["member"]["accent_color"],
            "#3366ff"
        );
    }

    /// Hidden mentions (GEL-43) never go out; the one they name reads
    /// themselves among the mentions, in order.
    #[test]
    fn hidden_mentions_reach_only_whom_they_name() {
        let (a, b, c) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let event = |d: serde_json::Value| {
            ServerFrame::event(Event {
                t: EventKind::C,
                s: Uuid::from_u128(9),
                c: Some(Uuid::from_u128(8)),
                n: 1,
                ep: None,
                r: None,
                i: Some(Uuid::from_u128(7)),
                d: Some(Arc::new(d)),
            })
        };
        let delta = |frame: ServerFrame| match frame {
            ServerFrame::Event { d: Some(d), .. } => (*d).clone(),
            other => panic!("not an event: {other:?}"),
        };
        let sent = event(serde_json::json!({"mentions": [a, c], "hidden_mentions": [b]}));
        assert_eq!(
            delta(sent.clone().for_user(b, &HashSet::new()).unwrap()),
            serde_json::json!({"mentions": [a, b, c]})
        );
        assert_eq!(
            delta(sent.for_user(a, &HashSet::new()).unwrap()),
            serde_json::json!({"mentions": [a, c]})
        );
        // Anything else passes untouched.
        let plain = event(serde_json::json!({"mentions": [a]}));
        assert_eq!(plain.clone().for_user(a, &HashSet::new()), Some(plain));
        assert_eq!(
            ServerFrame::Heartbeat.for_user(a, &HashSet::new()),
            Some(ServerFrame::Heartbeat)
        );

        // The author's own view (GEL-21) reaches the author alone.
        let edited = event(serde_json::json!({
            "author": {"id": a},
            "content": "alt",
            "edited_at": null,
            "author_view": {"content": "neu", "edited_at": "2026-11-23T10:00:00Z"},
        }));
        assert_eq!(
            delta(edited.clone().for_user(a, &HashSet::new()).unwrap()),
            serde_json::json!({
                "author": {"id": a},
                "content": "neu",
                "edited_at": "2026-11-23T10:00:00Z",
            })
        );
        assert_eq!(
            delta(edited.for_user(b, &HashSet::new()).unwrap()),
            serde_json::json!({"author": {"id": a}, "content": "alt", "edited_at": null})
        );
        // An event marked for its author reaches no one else.
        let own = event(serde_json::json!({
            "author": {"id": a},
            "content": "neu",
            "author_only": true,
        }));
        assert_eq!(
            delta(own.clone().for_user(a, &HashSet::new()).unwrap()),
            serde_json::json!({"author": {"id": a}, "content": "neu"})
        );
        assert_eq!(own.for_user(b, &HashSet::new()), None);
        // A quote of the author's own text reads so for its author alone.
        let quoting = event(serde_json::json!({
            "author": {"id": b},
            "reply": {"id": c, "author": {"id": a}, "excerpt": "alt"},
            "reply_author_view": "neu",
        }));
        assert_eq!(
            delta(quoting.clone().for_user(a, &HashSet::new()).unwrap()),
            serde_json::json!({
                "author": {"id": b},
                "reply": {"id": c, "author": {"id": a}, "excerpt": "neu"},
            })
        );
        assert_eq!(
            delta(quoting.for_user(b, &HashSet::new()).unwrap()),
            serde_json::json!({
                "author": {"id": b},
                "reply": {"id": c, "author": {"id": a}, "excerpt": "alt"},
            })
        );
    }

    /// The publish template as `EventLog::publish_revision` builds it: the
    /// Lua substitutes the first `"n":0` and `"ep":null`, which must be the
    /// envelope's even when the delta holds the same text.
    #[test]
    fn event_placeholders_precede_delta() {
        let template = serde_json::to_string(&Event {
            t: EventKind::E,
            s: Uuid::from_u128(1),
            c: Some(Uuid::from_u128(2)),
            n: 0,
            ep: None,
            r: Some(9),
            i: Some(Uuid::from_u128(3)),
            d: Some(Arc::new(serde_json::json!({"n":0,"ep":null,"x":[{"n":0}]}))),
        })
        .unwrap();
        let delta = template.find(r#""d":"#).expect("delta");
        let n = template.find(r#""n":0"#).expect("n placeholder");
        let ep = template.find(r#""ep":null"#).expect("ep placeholder");
        assert!(n < delta, "{template}");
        assert!(ep < delta, "{template}");
    }

    #[test]
    fn presence_and_typing_frames_are_compact_and_unsequenced() {
        let json = ServerFrame::presence(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            PresenceStatus::Online,
        )
        .to_json()
        .unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"op":"p","s":"{}","u":"{}","st":"o"}}"#,
                Uuid::from_u128(1),
                Uuid::from_u128(2)
            )
        );
        let json = ServerFrame::typing(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Some(TypingStyle::Dots),
        )
        .to_json()
        .unwrap();
        // The default style is left out.
        assert_eq!(
            json,
            format!(
                r#"{{"op":"y","s":"{}","c":"{}","u":"{}","on":true}}"#,
                Uuid::from_u128(1),
                Uuid::from_u128(2),
                Uuid::from_u128(3)
            )
        );
    }

    #[test]
    fn omits_absent_optional_fields() {
        let json = ServerFrame::Heartbeat.to_json().unwrap();
        assert_eq!(json, r#"{"op":"h"}"#);

        let json = ServerFrame::subscribed(Uuid::from_u128(1), None, 4)
            .to_json()
            .unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"op":"ok","s":"{}","n":4,"v":"{}"}}"#,
                Uuid::from_u128(1),
                crate::SERVER_VERSION
            )
        );
    }

    #[test]
    fn catch_up_none_without_resume_or_when_current() {
        assert_eq!(plan_catch_up(None, 9, &[1, 2, 3], ev), CatchUp::None);
        assert_eq!(plan_catch_up(Some(9), 9, &[7, 8, 9], ev), CatchUp::None);
        assert_eq!(plan_catch_up(Some(0), 0, &[] as &[u64], ev), CatchUp::None);
    }

    #[test]
    fn legacy_future_cursor_requires_gap_even_at_an_empty_head() {
        assert_eq!(plan_catch_up(Some(42), 0, &[] as &[u64], ev), CatchUp::Gap);
        assert_eq!(plan_catch_up(Some(42), 1, &[1], ev), CatchUp::Gap);
    }

    #[test]
    fn catch_up_replays_contiguous_gap() {
        assert_eq!(
            plan_catch_up(Some(5), 8, &[8, 6, 7, 5], ev),
            CatchUp::Replay(vec![6, 7, 8])
        );
    }

    #[test]
    fn catch_up_gap_when_buffer_dropped_the_next_seq() {
        assert_eq!(plan_catch_up(Some(2), 8, &[6, 7, 8], ev), CatchUp::Gap);
        assert_eq!(plan_catch_up(Some(5), 8, &[6, 8], ev), CatchUp::Gap);
        assert_eq!(plan_catch_up(Some(5), 8, &[] as &[u64], ev), CatchUp::Gap);
    }

    #[test]
    fn client_frame_parses_subscribe_with_resume() {
        let frame: ClientFrame =
            serde_json::from_str(r#"{"op":"s","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","n":12}"#).unwrap();
        assert_eq!(
            frame,
            ClientFrame::Subscribe {
                s: Uuid::from_u128(1),
                c: Some(Uuid::from_u128(2)),
                n: Some(12),
                ep: None,
            }
        );
    }

    #[test]
    fn sig_frame_is_compact_and_not_a_chat_event() {
        let json = ServerFrame::sig(SigEvent::join(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
        ))
        .to_json()
        .unwrap();
        assert!(json.starts_with(r#"{"op":"sig","t":"j""#));
        assert!(!json.contains("\"n\""));
        assert!(!json.contains(r#""op":"e""#));
    }

    #[test]
    fn mute_deafen_and_roster_frames_are_compact() {
        let json = ServerFrame::sig(SigEvent::muted(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            true,
        ))
        .to_json()
        .unwrap();
        assert!(json.starts_with(r#"{"op":"sig","t":"m""#));
        assert!(json.contains(r#""on":true"#));

        let json = ServerFrame::voice_snap(
            Uuid::from_u128(1),
            Roster {
                seats: vec![VoiceEntry {
                    u: Uuid::from_u128(3),
                    c: Uuid::from_u128(2),
                    m: true,
                    d: false,
                    s: true,
                    ls: None,
                    v: false,
                    sm: false,
                    sd: false,
                    seat: None,
                }],
                calls: Vec::new(),
            },
        )
        .to_json()
        .unwrap();
        assert!(json.starts_with(r#"{"op":"sig","t":"r""#));
        assert!(json.contains(r#""m":true"#));
        assert!(json.contains(r#""s":true"#));
        assert!(!json.contains(r#""d""#));
        assert!(!json.contains(r#""v""#));
        assert!(!json.contains("\"n\""));
    }

    /// GEL-162: the calls stand beside the snapshot's rows, and a status
    /// comes under an `op` of its own.
    #[test]
    fn a_call_stands_beside_the_rows() {
        let (s, c, u) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let row = VoiceEntry {
            u,
            c,
            m: false,
            d: false,
            s: false,
            ls: None,
            v: false,
            sm: false,
            sd: false,
            seat: None,
        };
        let json = |frame: ServerFrame| serde_json::to_value(frame).unwrap();
        let call = CallEntry {
            c,
            since: Some(1_766_000_000_000),
            status: Some("Spieleabend 🎲".into()),
        };
        let mut snap = json(ServerFrame::voice_snap(
            s,
            Roster {
                seats: vec![row],
                calls: vec![call],
            },
        ));
        assert_eq!(
            snap.as_object_mut().unwrap().remove("calls").unwrap(),
            serde_json::json!([{"c": c, "since": 1_766_000_000_000u64, "status": "Spieleabend 🎲"}])
        );
        assert_eq!(
            snap,
            serde_json::json!({"op": "sig", "t": "r", "s": s, "snap": [{"u": u, "c": c}]})
        );
        let status = |text: Option<&str>| {
            json(ServerFrame::from(VoiceStatus {
                s,
                c,
                text: text.map(str::to_owned),
            }))
        };
        assert_eq!(
            status(Some("Film")),
            serde_json::json!({"op": "vst", "s": s, "c": c, "text": "Film"})
        );
        assert_eq!(
            status(None),
            serde_json::json!({"op": "vst", "s": s, "c": c})
        );
    }

    #[test]
    fn camera_and_screen_pub_kinds_are_compact() {
        let json = ServerFrame::sig(SigEvent::published(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            TrackKind::V,
        ))
        .to_json()
        .unwrap();
        assert!(json.contains(r#""t":"p""#));
        assert!(json.contains(r#""k":"v""#));
        let json = ServerFrame::sig(SigEvent::published(
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            TrackKind::S,
        ))
        .to_json()
        .unwrap();
        assert!(json.contains(r#""k":"s""#));
    }

    #[test]
    fn watch_request_decodes_with_its_owner() {
        let owner = Uuid::from_u128(4);
        let frame: ClientFrame = serde_json::from_value(serde_json::json!({
            "op": "sig", "t": "w", "s": Uuid::from_u128(1), "c": Uuid::from_u128(2),
            "o": owner, "k": "s", "on": true,
        }))
        .unwrap();
        let ClientFrame::Sig { t, o, k, on, .. } = frame else {
            panic!("not a sig frame");
        };
        assert_eq!(
            (t, o, k, on),
            (
                Some(SigKind::W),
                Some(owner),
                Some(TrackKind::S),
                Some(true)
            )
        );
    }

    #[test]
    fn watch_frame_carries_the_full_set_and_others_omit_it() {
        let (s, c, u) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let (a, b) = (Uuid::from_u128(5), Uuid::from_u128(4));
        let json =
            serde_json::to_value(ServerFrame::sig(SigEvent::watching(s, c, u, vec![a, b, a])))
                .unwrap();
        assert_eq!(json["t"], "w");
        assert_eq!(json["w"], serde_json::json!([b, a]));
        let json = ServerFrame::sig(SigEvent::watching(s, c, u, Vec::new()))
            .to_json()
            .unwrap();
        assert!(json.contains(r#""w":[]"#), "{json}");
        let json = ServerFrame::sig(SigEvent::join(s, c, u)).to_json().unwrap();
        assert!(!json.contains(r#""w""#), "{json}");
        // Redis carries the Lua-built frame; it decodes back with the set.
        let raw = format!(r#"{{"t":"w","s":"{s}","c":"{c}","u":"{u}","w":["{b}"]}}"#);
        let event: SigEvent = serde_json::from_str(&raw).unwrap();
        assert_eq!(event.w, Some(vec![b]));
    }

    /// The language frame survives Redis and reaches the socket as `lc`.
    #[test]
    fn locale_frame_wire_format() {
        let frame = super::UserFrame::Locale {
            l: crate::i18n::Locale::En,
        };
        let raw = serde_json::to_string(&frame).unwrap();
        assert_eq!(raw, r#"{"op":"lc","l":"en"}"#);
        assert_eq!(
            serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
            frame
        );
        assert_eq!(
            frame.for_sockets().unwrap().to_json().unwrap(),
            r#"{"op":"lc","l":"en"}"#
        );
    }

    /// The manual presence frame survives Redis and reaches the socket as
    /// `pm`; "until changed" carries no end.
    #[test]
    fn presence_mode_frame_wire_format() {
        let until = chrono::DateTime::parse_from_rfc3339("2026-11-15T18:30:00Z")
            .unwrap()
            .to_utc();
        for (frame, wire) in [
            (
                super::UserFrame::PresenceMode {
                    m: super::PresenceMode::Dnd,
                    u: Some(until),
                },
                r#"{"op":"pm","m":"dnd","u":"2026-11-15T18:30:00Z"}"#,
            ),
            (
                super::UserFrame::PresenceMode {
                    m: super::PresenceMode::Auto,
                    u: None,
                },
                r#"{"op":"pm","m":"auto"}"#,
            ),
        ] {
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(raw, wire);
            assert_eq!(
                serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
                frame
            );
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
    }

    /// Others see the mode on top of what the sockets report; nobody
    /// connected stays offline whatever the mode.
    #[test]
    fn manual_mode_over_socket_status() {
        use super::{PresenceMode as M, PresenceStatus as S};
        for (raw, mode, shown) in [
            (S::Online, M::Auto, S::Online),
            (S::Idle, M::Auto, S::Idle),
            (S::Online, M::Idle, S::Idle),
            (S::Online, M::Dnd, S::Dnd),
            (S::Idle, M::Dnd, S::Dnd),
            (S::Online, M::Invisible, S::Offline),
            (S::Offline, M::Dnd, S::Offline),
            (S::Offline, M::Idle, S::Offline),
        ] {
            assert_eq!(raw.shown(mode), shown, "{raw:?} under {mode:?}");
        }
        assert_eq!(serde_json::to_string(&S::Dnd).unwrap(), r#""d""#);
    }

    /// The directory's and the reports' frames survive Redis and reach the
    /// socket as `jn`, `jq`, `fl` and `rh`.
    #[test]
    fn join_frames_wire_format() {
        let s = Uuid::from_u128(1);
        for (frame, wire) in [
            (
                super::UserFrame::Joined { s },
                r#"{"op":"jn","s":"00000000-0000-0000-0000-000000000001"}"#,
            ),
            (
                super::UserFrame::RulesAccepted { s },
                r#"{"op":"ra","s":"00000000-0000-0000-0000-000000000001"}"#,
            ),
            (
                super::UserFrame::ContentAcknowledged { s, c: None },
                r#"{"op":"ca","s":"00000000-0000-0000-0000-000000000001"}"#,
            ),
            (
                super::UserFrame::ContentAcknowledged {
                    s,
                    c: Some(Uuid::from_u128(2)),
                },
                r#"{"op":"ca","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002"}"#,
            ),
            (
                super::UserFrame::JoinDeclined(super::JoinDecline {
                    s,
                    n: "Filmclub".into(),
                    i: None,
                    u: chrono::DateTime::UNIX_EPOCH,
                }),
                r#"{"op":"jd","s":"00000000-0000-0000-0000-000000000001","n":"Filmclub","u":"1970-01-01T00:00:00Z"}"#,
            ),
            (
                super::UserFrame::JoinRequests { s, n: 3, w: None },
                r#"{"op":"jq","s":"00000000-0000-0000-0000-000000000001","n":3}"#,
            ),
            (
                super::UserFrame::Flags { s, n: 2 },
                r#"{"op":"fl","s":"00000000-0000-0000-0000-000000000001","n":2}"#,
            ),
            (
                super::UserFrame::ReportHandled {
                    n: super::ReportNotice {
                        id: Uuid::from_u128(2),
                        target_kind: crate::operator::reports::Kind::Message,
                        target_name: "Tom".into(),
                        created_at: "2026-12-16T10:00:00Z".parse().unwrap(),
                    },
                },
                r#"{"op":"rh","n":{"id":"00000000-0000-0000-0000-000000000002","target_kind":"message","target_name":"Tom","created_at":"2026-12-16T10:00:00Z"}}"#,
            ),
            (super::UserFrame::Friends { n: None }, r#"{"op":"fr"}"#),
            (
                super::UserFrame::Friends {
                    n: Some(super::RequestNotice::new(
                        super::RequestEvent::Incoming,
                        crate::friends::Person {
                            id: Uuid::from_u128(4),
                            name: "Tom".into(),
                            username: "tom".into(),
                            avatar_url: None,
                            name_style: Default::default(),
                        },
                        None,
                    )),
                },
                r#"{"op":"fr","n":{"k":"incoming","u":{"id":"00000000-0000-0000-0000-000000000004","name":"Tom","username":"tom","avatar_url":null,"name_font":null,"name_color":null}}}"#,
            ),
            (
                super::UserFrame::MessageRequests { n: None },
                r#"{"op":"mr"}"#,
            ),
            (
                super::UserFrame::MessageRequests {
                    n: Some(super::RequestNotice::new(
                        super::RequestEvent::Accepted,
                        crate::friends::Person {
                            id: Uuid::from_u128(4),
                            name: "Tom".into(),
                            username: "tom".into(),
                            avatar_url: Some("/avatars/t.png".into()),
                            name_style: crate::auth::user::NameStyle {
                                name_font: Some("bold".into()),
                                name_color: None,
                            },
                        },
                        Some(s),
                    )),
                },
                r#"{"op":"mr","n":{"k":"accepted","u":{"id":"00000000-0000-0000-0000-000000000004","name":"Tom","username":"tom","avatar_url":"/avatars/t.png","name_font":"bold","name_color":null},"c":"00000000-0000-0000-0000-000000000001"}}"#,
            ),
            (super::UserFrame::Blocks, r#"{"op":"bl"}"#),
            (super::UserFrame::Nicknames, r#"{"op":"nn"}"#),
            (super::UserFrame::Privacy, r#"{"op":"pv"}"#),
            (super::UserFrame::Themes { n: 7 }, r#"{"op":"th","n":7}"#),
            (super::UserFrame::Scheduled, r#"{"op":"sc"}"#),
            (super::UserFrame::Bookmarks { n: None }, r#"{"op":"bm"}"#),
            (
                super::UserFrame::Bookmarks {
                    n: Some(super::ReminderNotice {
                        id: Uuid::from_u128(5),
                        message: Uuid::from_u128(3),
                        channel: Uuid::from_u128(2),
                        server: Some(Uuid::from_u128(1)),
                        voice_chat: false,
                        from: crate::messages::Author {
                            id: Uuid::from_u128(4),
                            name: "Tom".into(),
                            avatar_url: None,
                            deleted: false,
                            bot: false,
                            webhook: false,
                        },
                        excerpt: "the plan".into(),
                        at: "2026-12-19T09:00:00Z".parse().unwrap(),
                    }),
                },
                r#"{"op":"bm","n":{"id":"00000000-0000-0000-0000-000000000005","message":"00000000-0000-0000-0000-000000000003","channel":"00000000-0000-0000-0000-000000000002","server":"00000000-0000-0000-0000-000000000001","from":{"id":"00000000-0000-0000-0000-000000000004","name":"Tom","avatar_url":null},"excerpt":"the plan","at":"2026-12-19T09:00:00Z"}}"#,
            ),
            (super::UserFrame::OperatorCounts, r#"{"op":"oc"}"#),
            (
                super::UserFrame::OperatorMessage { m: None },
                r#"{"op":"om"}"#,
            ),
            (
                super::UserFrame::OperatorMessage {
                    m: Some(super::Arrived {
                        id: Uuid::from_u128(3),
                        content: "**Wartung** heute".into(),
                        created_at: "2026-12-16T10:00:00Z".parse().unwrap(),
                    }),
                },
                r#"{"op":"om","m":{"id":"00000000-0000-0000-0000-000000000003","content":"**Wartung** heute","created_at":"2026-12-16T10:00:00Z"}}"#,
            ),
        ] {
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(raw, wire);
            assert_eq!(
                serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
                frame
            );
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
    }

    /// GEL-231: a reaction notice survives Redis and reaches the author's
    /// socket as `rx`, without `server` in a DM.
    #[test]
    fn reaction_frame_wire_format() {
        let notice = |server| super::ReactionNotice {
            message: Uuid::from_u128(1),
            channel: Uuid::from_u128(2),
            server,
            emoji: "👍".into(),
            from: crate::messages::Author {
                id: Uuid::from_u128(4),
                name: "Ada".into(),
                avatar_url: None,
                deleted: false,
                bot: false,
                webhook: false,
            },
            others: 3,
            excerpt: "hallo zusammen".into(),
            at: "2026-12-17T10:00:00Z".parse().unwrap(),
        };
        let ids = r#""message":"00000000-0000-0000-0000-000000000001","channel":"00000000-0000-0000-0000-000000000002""#;
        let rest = r#""emoji":"👍","from":{"id":"00000000-0000-0000-0000-000000000004","name":"Ada","avatar_url":null},"others":3,"excerpt":"hallo zusammen","at":"2026-12-17T10:00:00Z""#;
        for (server, wire) in [
            (None, format!(r#"{{"op":"rx",{ids},{rest}}}"#)),
            (
                Some(Uuid::from_u128(3)),
                format!(
                    r#"{{"op":"rx",{ids},"server":"00000000-0000-0000-0000-000000000003",{rest}}}"#
                ),
            ),
        ] {
            let frame = super::UserFrame::Reaction(notice(server));
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(raw, wire);
            assert_eq!(
                serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
                frame
            );
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
    }

    /// A DM peer's profile survives Redis and reaches the socket as `pf`,
    /// with every field present (`null` when unset); the account's own has
    /// the status's end too, `null` for never.
    #[test]
    fn profile_frame_wire_format() {
        let p = crate::auth::user::ProfileSummary {
            user_id: Uuid::from_u128(1),
            name: "Ada".into(),
            username: "ada".into(),
            avatar_url: None,
            status_text: Some("Im Urlaub".into()),
            status_emoji: Some("🌴".into()),
            accent_color: Some("#3366ff".into()),
            avatar_decoration: None,
            name_style: crate::auth::user::NameStyle {
                name_font: None,
                name_color: Some("violet".into()),
            },
            tag: Some(crate::directory::tags::ServerTag {
                server_id: Uuid::from_u128(2),
                text: "FILM".into(),
                emoji: Some("🎬".into()),
            }),
        };
        let end = DateTime::parse_from_rfc3339("2026-12-21T23:00:00Z").unwrap();
        let peer = r##"{"op":"pf","p":{"user_id":"00000000-0000-0000-0000-000000000001","name":"Ada","username":"ada","avatar_url":null,"status_text":"Im Urlaub","status_emoji":"🌴","accent_color":"#3366ff","avatar_decoration":null,"name_font":null,"name_color":"violet","tag":{"server_id":"00000000-0000-0000-0000-000000000002","text":"FILM","emoji":"🎬"}}}"##;
        for (u, extra) in [
            (None, ""),
            (Some(None), r#","u":null"#),
            (Some(Some(end.to_utc())), r#","u":"2026-12-21T23:00:00Z""#),
        ] {
            let wire = format!("{}{extra}}}", peer.strip_suffix('}').unwrap());
            let frame = super::UserFrame::Profile { p: p.clone(), u };
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(raw, wire);
            assert_eq!(
                serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
                frame
            );
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
    }

    /// A changed notice survives Redis and reaches every socket as `nt`,
    /// with nothing else in it.
    #[test]
    fn notice_frame_wire_format() {
        let frame = super::BroadcastFrame::Notice;
        let wire = r#"{"op":"nt"}"#;
        let raw = serde_json::to_string(&frame).unwrap();
        assert_eq!(raw, wire);
        assert_eq!(
            serde_json::from_str::<super::BroadcastFrame>(&raw).unwrap(),
            frame
        );
        assert_eq!(super::ServerFrame::from(frame).to_json().unwrap(), wire);
    }

    /// A take-over's notice crosses Redis with its stamp and reaches the
    /// socket as `vm` without it.
    #[test]
    fn voice_moved_frame_wire_format() {
        let (s, c) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let frame = super::UserFrame::VoiceMoved {
            s,
            c,
            n: 1_765_000_000_123_456,
        };
        let raw = serde_json::to_string(&frame).unwrap();
        assert_eq!(
            raw,
            r#"{"op":"vm","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002","n":1765000000123456}"#
        );
        assert_eq!(
            serde_json::from_str::<super::UserFrame>(&raw).unwrap(),
            frame
        );
        assert_eq!(
            frame.for_sockets().unwrap().to_json().unwrap(),
            r#"{"op":"vm","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002"}"#
        );
    }

    /// GEL-145: a moderator's flags on the room's events and roster, and
    /// the notice to a socket a moderator took out of a call.
    #[test]
    fn voice_moderation_frames_wire_format() {
        let (s, c, u) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let ids = r#""s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002""#;
        let user = r#""u":"00000000-0000-0000-0000-000000000003""#;
        let json = |event| ServerFrame::sig(event).to_json().unwrap();
        assert_eq!(
            json(SigEvent::moderator(ModeratorFlag::Mute, s, c, u, true)),
            format!(r#"{{"op":"sig","t":"sm",{ids},{user},"on":true}}"#)
        );
        assert_eq!(
            json(SigEvent::moderator(ModeratorFlag::Deafen, s, c, u, false)),
            format!(r#"{{"op":"sig","t":"sd",{ids},{user},"on":false}}"#)
        );
        let muted = Moderated {
            muted: true,
            deafened: false,
        };
        assert_eq!(
            json(SigEvent::join_state(s, c, u, false, false).moderated(muted)),
            format!(r#"{{"op":"sig","t":"j",{ids},{user},"sm":true}}"#)
        );
        assert!(!json(SigEvent::join(s, c, u)).contains(r#""sm""#));
        let row = |sm, sd| VoiceEntry {
            u,
            c,
            m: false,
            d: false,
            s: false,
            ls: None,
            v: false,
            sm,
            sd,
            seat: None,
        };
        let seats = vec![row(true, true), row(false, false)];
        let snap = ServerFrame::voice_snap(
            s,
            Roster {
                seats,
                calls: Vec::new(),
            },
        )
        .to_json()
        .unwrap();
        assert!(snap.contains(r#""sm":true,"sd":true}"#), "{snap}");
        assert_eq!(snap.matches(r#""sm""#).count(), 1, "{snap}");

        let to = Uuid::from_u128(4);
        for (frame, wire) in [
            (
                UserFrame::VoiceRemoved {
                    s,
                    c,
                    to: None,
                    r: None,
                },
                format!(r#"{{"op":"vr",{ids}}}"#),
            ),
            (
                UserFrame::VoiceRemoved {
                    s,
                    c,
                    to: Some(to),
                    r: None,
                },
                format!(r#"{{"op":"vr",{ids},"to":"00000000-0000-0000-0000-000000000004"}}"#),
            ),
            (
                UserFrame::VoiceRemoved {
                    s,
                    c,
                    to: Some(to),
                    r: Some(RemovalReason::Afk),
                },
                format!(
                    r#"{{"op":"vr",{ids},"to":"00000000-0000-0000-0000-000000000004","r":"afk"}}"#
                ),
            ),
        ] {
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(serde_json::from_str::<UserFrame>(&raw).unwrap(), frame);
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
        let flags = UserFrame::VoiceModerated { s, f: muted };
        let raw = serde_json::to_string(&flags).unwrap();
        assert_eq!(serde_json::from_str::<UserFrame>(&raw).unwrap(), flags);
        assert_eq!(
            flags.for_sockets(),
            None,
            "no socket gets the flags as such"
        );
    }

    /// GEL-202: a ring, a quiet one, and its end.
    #[test]
    fn ring_frames_wire_format() {
        let (s, c) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let ring = |q| UserFrame::Ring {
            s,
            c,
            n: Some(RingNotice {
                id: Uuid::from_u128(4),
                at: DateTime::UNIX_EPOCH,
                u: crate::messages::Author {
                    id: Uuid::from_u128(3),
                    name: "Tom".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                q,
            }),
        };
        let ids = r#""op":"rg","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002""#;
        let tom = r#""id":"00000000-0000-0000-0000-000000000004","at":"1970-01-01T00:00:00Z","u":{"id":"00000000-0000-0000-0000-000000000003","name":"Tom","avatar_url":null}"#;
        for (frame, wire) in [
            (ring(false), format!(r#"{{{ids},"n":{{{tom}}}}}"#)),
            (ring(true), format!(r#"{{{ids},"n":{{{tom},"q":true}}}}"#)),
            (UserFrame::Ring { s, c, n: None }, format!(r#"{{{ids}}}"#)),
        ] {
            let raw = serde_json::to_string(&frame).unwrap();
            assert_eq!(serde_json::from_str::<UserFrame>(&raw).unwrap(), frame);
            assert_eq!(frame.for_sockets().unwrap().to_json().unwrap(), wire);
        }
    }

    /// GEL-280: news of an event, and which frames only a client that knows
    /// events gets.
    #[test]
    fn server_event_frames_wire_format() {
        let frame = UserFrame::ServerEvent {
            n: EventNotice {
                id: Uuid::from_u128(1),
                k: EventNews::Started,
                event: Uuid::from_u128(2),
                server: Uuid::from_u128(3),
                channel: Uuid::from_u128(4),
                title: "Game night".into(),
                server_name: "Club".into(),
                voice: "Lounge".into(),
                starts_at: DateTime::UNIX_EPOCH,
                at: DateTime::UNIX_EPOCH,
                q: false,
            },
        };
        let raw = serde_json::to_string(&frame).unwrap();
        assert_eq!(serde_json::from_str::<UserFrame>(&raw).unwrap(), frame);
        let sent = frame.for_sockets().unwrap();
        assert_eq!(
            sent.to_json().unwrap(),
            r#"{"op":"ev","n":{"id":"00000000-0000-0000-0000-000000000001","k":"started","event":"00000000-0000-0000-0000-000000000002","server":"00000000-0000-0000-0000-000000000003","channel":"00000000-0000-0000-0000-000000000004","title":"Game night","server_name":"Club","voice":"Lounge","starts_at":"1970-01-01T00:00:00Z","at":"1970-01-01T00:00:00Z"}}"#
        );
        assert!(sent.is_server_events());
    }

    /// Only the join that moves the call here carries `x`; older clients'
    /// joins and every other one are plain.
    #[test]
    fn take_over_flag_defaults_to_a_plain_join() {
        let join = |extra: &str| {
            let raw = format!(
                r#"{{"op":"sig","t":"j","s":"00000000-0000-0000-0000-000000000001","c":"00000000-0000-0000-0000-000000000002"{extra}}}"#
            );
            match serde_json::from_str::<super::ClientFrame>(&raw).unwrap() {
                super::ClientFrame::Sig { x, .. } => x,
                other => panic!("{other:?}"),
            }
        };
        assert!(!join(""));
        assert!(!join(r#","x":false"#));
        assert!(join(r#","x":true"#));
    }
}
