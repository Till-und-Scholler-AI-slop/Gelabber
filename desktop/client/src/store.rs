//! Everything the interface draws, in one place it reads each frame
//! ([`crate::Client::state`]). Only the client runtime writes it; the
//! reducers here are pure so they are tested without a server.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gelabber_i18n::{chat, dms, friends, servers, shell};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::gateway::GatewayStatus;
use crate::http::ApiError;
use crate::models::*;

/// Remote typing entries expire after the last `on: true` (`TYPING_TTL_MS`).
pub const TYPING_TTL: Duration = Duration::from_millis(6_000);
/// First page and every older page (`messages/rules.ts`).
pub const PAGE_SIZE: u32 = 50;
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

/// What the user looks at; drives topics, read marks and badges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct View {
    pub server: Option<Uuid>,
    /// A text channel of `server`, or a DM when `server` is `None`.
    pub channel: Option<Uuid>,
}

/// A send the server has not confirmed yet (the web's `tmp:<nonce>` row).
#[derive(Clone, Debug, PartialEq)]
pub struct PendingMessage {
    pub nonce: Uuid,
    pub channel_id: Uuid,
    pub content: String,
    pub reply_to: Option<Uuid>,
    pub gif: Option<GifPick>,
    pub files: Vec<OutgoingFile>,
    pub created_at: Timestamp,
    pub status: SendStatus,
    /// Where the send is, or where it stopped.
    pub stage: SendStage,
    /// Uploads that arrived, in file order; a retry binds them again.
    pub uploaded: Vec<Uuid>,
    /// How many files ever arrived: a retry that uploads them again keeps
    /// them marked as done until it gets there (`markUpload`).
    pub arrived: usize,
}

impl PendingMessage {
    pub fn new(channel_id: Uuid, content: String, created_at: Timestamp) -> Self {
        Self {
            nonce: Uuid::new_v4(),
            channel_id,
            content,
            reply_to: None,
            gif: None,
            files: Vec::new(),
            created_at,
            status: SendStatus::Sending,
            stage: SendStage::Bind,
            uploaded: Vec::new(),
            arrived: 0,
        }
    }

    /// File `index` (`attachment.upload`): arrived, going up now, or
    /// waiting for the ones before it. A failure keeps the marks where it
    /// stopped, as the web does: the file it failed on still goes up.
    pub fn upload_state(&self, index: usize) -> UploadState {
        if index == self.uploaded.len() && self.stage != SendStage::Bind {
            UploadState::Uploading
        } else if index < self.uploaded.len().max(self.arrived) {
            UploadState::Done
        } else {
            UploadState::Waiting
        }
    }

    /// It stopped and waits for the user: failed or uncertain, not on its
    /// way and not waiting for the connection ("N nicht gesendet").
    pub fn stopped(&self) -> bool {
        matches!(
            self.status,
            SendStatus::Failed(_) | SendStatus::Uncertain(_)
        )
    }

    /// What the app keeps of it across a restart.
    pub fn stored(&self) -> StoredSend {
        StoredSend {
            nonce: self.nonce,
            channel_id: self.channel_id,
            content: self.content.clone(),
            reply_to: self.reply_to,
            gif: self.gif.clone(),
            created_at: self.created_at,
            stage: self.stage,
            status: self.status.clone(),
            files: self.files.iter().map(|f| f.filename.clone()).collect(),
        }
    }

    /// The row a stored send comes back as after a restart. `dedupe`: the
    /// server drops a repeated nonce (v0.18 on), so a bind that may have
    /// left can go again.
    pub fn restored(stored: StoredSend, dedupe: bool) -> Self {
        let status = match stored.status {
            // The files' bytes are gone: it never goes by itself, and
            // sending it again would leave them out.
            SendStatus::Sending | SendStatus::Queued | SendStatus::Failed(_)
                if !stored.files.is_empty() =>
            {
                SendStatus::Failed(SendError::FilesLost(stored.files))
            }
            // The app ended while the bind was on its way, and a server
            // before v0.18 could save it twice (remove in v0.19).
            SendStatus::Sending if stored.stage == SendStage::Bind && !dedupe => {
                SendStatus::Uncertain(ApiError::network(
                    crate::NetworkFault::Interrupted,
                    "restart",
                ))
            }
            SendStatus::Sending | SendStatus::Queued => SendStatus::Queued,
            kept => kept,
        };
        Self {
            nonce: stored.nonce,
            channel_id: stored.channel_id,
            content: stored.content,
            reply_to: stored.reply_to,
            gif: stored.gif,
            files: Vec::new(),
            created_at: stored.created_at,
            status,
            stage: stored.stage,
            uploaded: Vec::new(),
            arrived: 0,
        }
    }
}

/// Where a send stands (`SendAttempt.status`). One value, so a row is
/// never failed and on its way at once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendStatus {
    /// A request is on its way.
    Sending,
    /// Not sent only because the connection is missing: it goes by itself,
    /// with the same nonce, once the connection is back ("Wird gesendet,
    /// sobald die Verbindung steht"); "Abbrechen" takes it back.
    Queued,
    /// Refused by the server or otherwise final: "Bearbeiten",
    /// "Verwerfen", and "Erneut senden" where sending the same can help.
    Failed(SendError),
    /// The bind's answer was lost and the server does not drop a repeated
    /// nonce (before v0.18): the message may be saved, so it is not sent
    /// again.
    Uncertain(ApiError),
}

impl SendStatus {
    /// Where a send that stopped at `stage` with `error` stands, at `at`.
    /// `dedupe`: the server drops a repeated nonce (v0.18 on), so a bind
    /// whose answer was lost waits for the connection like any other.
    pub fn after(stage: SendStage, error: ApiError, dedupe: bool, at: Timestamp) -> Self {
        // The request may have reached the server: it did not fail before
        // a connection came about.
        let left = !matches!(
            error,
            ApiError::Transport {
                fault: crate::NetworkFault::Unreachable | crate::NetworkFault::Tls,
                ..
            }
        );
        let unclear = stage == SendStage::Bind && left;
        // `!dedupe`: a server before v0.18 could save it twice (remove in
        // v0.19).
        if connection_lost(&error) {
            return if unclear && !dedupe {
                Self::Uncertain(error)
            } else {
                Self::Queued
            };
        }
        if !dedupe && send_uncertain(stage, &error) {
            return Self::Uncertain(error);
        }
        Self::Failed(SendError::Request { error, at })
    }
}

/// Why a send failed for good.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendError {
    /// The request's error; `at` is when it came back: a limit's wait
    /// counts from then.
    Request { error: ApiError, at: Timestamp },
    /// Back after a restart without its files, whose bytes are not kept:
    /// their names.
    FilesLost(Vec<String>),
}

/// What the app keeps of an unsent message across a restart, per account:
/// everything but its files' bytes, of which only the names stay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredSend {
    pub nonce: Uuid,
    pub channel_id: Uuid,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gif: Option<GifPick>,
    pub created_at: Timestamp,
    #[serde(default)]
    pub stage: SendStage,
    pub status: SendStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

/// The send got no answer because the connection is missing: no answer at
/// all, or a timeout or gateway in front of the API answered for it (408,
/// 502, 503, 504). The API's own answer about the GIF service is final.
pub fn connection_lost(error: &ApiError) -> bool {
    match error {
        ApiError::Transport { .. } => true,
        ApiError::Api { code, .. }
            if matches!(code.as_str(), "upstream_unavailable" | "upstream_quota") =>
        {
            false
        }
        ApiError::Api { status, .. } => matches!(status, 0 | 408 | 502 | 503 | 504),
        ApiError::Decode(_) => false,
    }
}

/// `SendAttempt.stage` (messages/queries.ts).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendStage {
    Presign,
    Upload,
    #[default]
    Bind,
}

impl SendStage {
    /// The start of the row's failure line: "{stage} fehlgeschlagen.".
    pub fn failed(self) -> &'static str {
        match self {
            Self::Presign => chat::send_presign_failed(),
            Self::Upload => chat::send_upload_failed(),
            Self::Bind => chat::send_bind_failed(),
        }
    }
}

/// One file of a pending send (`upload: "waiting" | "uploading" | "done"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadState {
    Waiting,
    Uploading,
    Done,
}

/// Whether a failed send may be saved anyway: only a bind whose answer
/// was lost (network, timeout, 408, 5xx) is in doubt. A server that drops
/// a repeated nonce takes it again without a doubt ([`SendStatus::after`]). The API's own answer
/// about the GIF service comes before it saves anything (`resolve_gif`).
pub fn send_uncertain(stage: SendStage, error: &ApiError) -> bool {
    stage == SendStage::Bind
        && match error {
            ApiError::Api { code, .. }
                if matches!(code.as_str(), "upstream_unavailable" | "upstream_quota") =>
            {
                false
            }
            ApiError::Api { status, .. } => *status == 0 || *status == 408 || *status >= 500,
            ApiError::Transport { .. } | ApiError::Decode(_) => true,
        }
}

/// Uploads the bind turned down (`rejectedUploads`), which go up again on
/// a retry: each `(file index, field, code)` the server named, or `None`
/// when the error is not about the uploads.
pub fn rejected_uploads(error: &ApiError) -> Option<Vec<(Option<usize>, String, String)>> {
    let ApiError::Api { code, fields, .. } = error else {
        return None;
    };
    if code != "validation_failed" {
        return None;
    }
    let fields: Vec<(String, String)> = fields
        .as_object()?
        .iter()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect();
    let about_uploads = fields.iter().any(|(field, code)| {
        field.starts_with("attachment_ids.")
            || (field == "attachment_ids" && code == "invalid")
            // The bind's: an upload of another size than announced. The
            // presign's `size` (empty, too large) is about the file itself.
            || (field == "size" && code == "invalid")
    });
    about_uploads.then(|| {
        fields
            .into_iter()
            .map(|(field, code)| {
                let index = field
                    .strip_prefix("attachment_ids.")
                    .and_then(|n| n.parse().ok());
                (index, field, code)
            })
            .collect()
    })
}

/// The toast's first words when an optimistic write fails
/// (`notifyError(error, failed)`), by op key; `None`: no toast.
pub fn failure_text(op: &str) -> Option<&'static str> {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    Some(match kind {
        "server_update" | "member_permissions" => servers::error_server_not_saved(),
        "delete_server" => servers::error_server_not_deleted(),
        "leave" => servers::error_server_not_left(),
        "create_category" => servers::error_category_not_created(),
        "category" => servers::error_category_not_saved(),
        "delete_category" => servers::error_category_not_deleted(),
        "create_channel" => servers::error_channel_not_created(),
        "channel" => servers::error_channel_not_saved(),
        "delete_channel" => servers::error_channel_not_deleted(),
        "revoke" => servers::error_invite_not_revoked(),
        "kick" => servers::error_member_not_kicked(),
        "ban" => servers::error_member_not_banned(),
        "unban" => servers::error_member_not_unbanned(),
        "edit" => chat::row_edit_failed(),
        "delete" => chat::delete_failed(),
        "react" => chat::reactions_not_saved(),
        "alt" => chat::alt_save_failed(),
        "dm" => dms::open_failed(),
        "friend_send" => friends::send_failed(),
        "friend_accept" | "friend_decline" | "friend_withdraw" | "friend_remove" | "dm_accept"
        | "dm_decline" => friends::action_failed(),
        "friend_code_new" => friends::code_regenerate_failed(),
        // A row menu's choices; the dialog shows its own failure.
        "notify_menu" => shell::row_menu_not_saved(),
        "read" | "read_all" => shell::row_menu_not_marked_read(),
        "presence_mode" => shell::presence_mode_not_saved(),
        _ => return None,
    })
}

/// The fields whose errors the op's form shows at the field itself, by op
/// key: no toast says them a second time (the web's `useFriendAction`
/// with `shownFields`, GEL-265).
pub fn form_fields(op: &str) -> &'static [&'static str] {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    match kind {
        // Only "Freund hinzufügen" sends a code.
        "friend_send" => &["code"],
        _ => &[],
    }
}

/// What a `not_found` means for a failed write by op key, where the
/// generic "Das gibt es nicht (mehr)." says too little
/// (`notifyError(error, failed, gone)`).
pub fn gone_text(op: &str) -> Option<&'static str> {
    let kind = op.split_once(':').map_or(op, |(kind, _)| kind);
    // The message, its conversation or your access to it is gone.
    (kind == "react").then(chat::reactions_gone)
}

/// A file to attach; kept with the pending row so a retry can send it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutgoingFile {
    pub filename: String,
    pub content_type: String,
    pub data: std::sync::Arc<Vec<u8>>,
    /// The picture's alt text (#575), written before sending.
    pub description: Option<String>,
}

/// One conversation's loaded history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelMessages {
    /// Oldest → newest, by `(created_at, id)`.
    pub messages: Vec<Message>,
    /// Older messages exist on the server.
    pub has_more: bool,
    pub loaded: bool,
    pub loading: bool,
    pub loading_older: bool,
    pub error: Option<ApiError>,
    pub pending: Vec<PendingMessage>,
    /// Missed events (gap): fetch again when opened.
    pub stale: bool,
    /// The last read mark was not saved ("Lesestatus nicht gespeichert.").
    pub read_failed: bool,
    /// The newest deleted ids, oldest first; never shown again.
    deleted: std::collections::VecDeque<Uuid>,
}

impl ChannelMessages {
    pub fn get(&self, id: Uuid) -> Option<&Message> {
        self.messages.iter().find(|m| m.id == id)
    }

    /// Inserts or updates by id; a stale copy never replaces a newer one.
    /// Clears the pending row its nonce names.
    pub fn upsert(&mut self, message: Message) {
        if let Some(nonce) = message.nonce {
            self.pending.retain(|p| p.nonce != nonce);
        }
        if self.deleted.contains(&message.id) {
            return;
        }
        if let Some(existing) = self.messages.iter_mut().find(|m| m.id == message.id) {
            if message.is_newer_than(existing) {
                *existing = message;
            }
            let updated = existing.clone();
            self.refresh_replies(&updated);
            return;
        }
        let key = message.order_key();
        let at = self.messages.partition_point(|m| m.order_key() < key);
        self.messages.insert(at, message);
    }

    pub fn remove(&mut self, id: Uuid) -> bool {
        if !self.deleted.contains(&id) {
            self.deleted.push_back(id);
            if self.deleted.len() > TOMBSTONES {
                self.deleted.pop_front();
            }
        }
        let before = self.messages.len();
        self.messages.retain(|m| m.id != id);
        for message in &mut self.messages {
            if let Some(reply) = &mut message.reply
                && reply.id == id
            {
                *reply = Reply {
                    id,
                    deleted: true,
                    author: None,
                    excerpt: None,
                    has_attachment: false,
                    has_gif: false,
                };
            }
        }
        before != self.messages.len()
    }

    /// Rows that quote an edited message show its new text.
    fn refresh_replies(&mut self, original: &Message) {
        for message in &mut self.messages {
            if let Some(reply) = &mut message.reply
                && reply.id == original.id
                && !reply.deleted
            {
                reply.excerpt = Some(excerpt(&original.content));
                reply.has_attachment = !original.attachments.is_empty();
                reply.has_gif = original.gif.is_some();
            }
        }
    }

    /// The first page (or a refetch after a gap) replaces what was loaded.
    /// Rows newer than the page came live while it was requested and stay;
    /// before the first load, every row held came that way.
    pub fn replace(&mut self, mut page: MessagePage) {
        let first_load = !self.loaded;
        page.messages.retain(|m| !self.deleted.contains(&m.id));
        let newest = page.messages.last().map(Message::order_key);
        // With more history on the server, a row older than the page (an
        // edit of an old message) would hide everything between.
        let oldest = page
            .messages
            .first()
            .filter(|_| page.has_more)
            .map(Message::order_key);
        let held = std::mem::replace(&mut self.messages, page.messages);
        for message in held {
            let keep = if first_load {
                oldest.is_none_or(|o| message.order_key() >= o)
            } else {
                newest.is_some_and(|n| message.order_key() > n)
            };
            if keep {
                self.upsert(message);
            }
        }
        self.has_more = page.has_more;
        self.loaded = true;
        self.loading = false;
        self.stale = false;
        self.error = None;
    }

    /// An older page goes in front; duplicates are skipped.
    pub fn prepend(&mut self, page: MessagePage) {
        self.loading_older = false;
        // Nothing in it could be read: the cursor would not move and the
        // pane would ask for the same page again. The error row stops it.
        if page.messages.is_empty() && page.has_more {
            self.error = Some(ApiError::Decode(shell::error_unreadable_page().into()));
            return;
        }
        self.has_more = page.has_more;
        for message in page.messages {
            if self.get(message.id).is_none() {
                self.upsert(message);
            }
        }
    }

    /// The newest page after missed events: rows in its range that it lacks
    /// were deleted meanwhile; without overlap it replaces everything.
    pub fn merge_latest(&mut self, page: MessagePage) {
        let overlaps = match (page.messages.first(), self.messages.last()) {
            (Some(first), Some(last)) => first.order_key() <= last.order_key(),
            _ => false,
        };
        if !overlaps {
            self.replace(page);
            return;
        }
        let start = page.messages[0].order_key();
        let end = page.messages[page.messages.len() - 1].order_key();
        // Rows past the page's end came live after it was read.
        self.messages.retain(|m| {
            let key = m.order_key();
            key < start || key > end || page.messages.iter().any(|p| p.id == m.id)
        });
        for message in page.messages {
            self.upsert(message);
        }
        self.stale = false;
        self.error = None;
    }

    pub fn oldest_cursor(&self) -> Option<String> {
        self.messages.first().map(Message::cursor)
    }
}

/// The server's reply excerpt (`messages/replies.rs`): one line, spoilers
/// masked, at most 100 characters plus `…`, no cut mention token.
pub fn excerpt(content: &str) -> String {
    let line = content.split_whitespace().collect::<Vec<_>>().join(" ");
    let parts: Vec<&str> = line.split("||").collect();
    let mut masked = String::with_capacity(line.len());
    for (index, part) in parts.iter().enumerate() {
        let inside = index % 2 == 1;
        if inside && index + 1 < parts.len() {
            masked.push_str("▒▒▒");
        } else {
            if inside {
                masked.push_str("||");
            }
            masked.push_str(part);
        }
    }
    let mut chars = masked.chars();
    let mut out: String = chars.by_ref().take(100).collect();
    if chars.next().is_some() {
        if let Some(start) = out.rfind("<@")
            && !out[start..].contains('>')
        {
            out.truncate(start);
        }
        out.push('…');
    }
    out
}

/// Where someone sits in voice (`voice/roster.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceOccupant {
    pub channel_id: Uuid,
    pub muted: bool,
    pub deafened: bool,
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

/// A server's pending requests to join, as the last `jq` said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JoinRequestCount {
    pub pending: i64,
    /// Bumped by every `jq`, so a queue on screen reads itself again even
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
}

impl SessionEnd {
    /// The close reason; one this client does not know is an expiry.
    pub fn parse(reason: &str) -> Self {
        match reason {
            "signed_out" => Self::SignedOut,
            "password_changed" => Self::PasswordChanged,
            "disabled" => Self::Disabled,
            "deleted" => Self::Deleted,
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
        }
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub session: Session,
    /// The last failed session check (network, 5xx): retry later.
    pub session_error: Option<ApiError>,
    /// The startup requests have answered.
    pub bootstrapped: bool,
    pub servers: Vec<Server>,
    pub servers_loaded: bool,
    pub server_details: HashMap<Uuid, ServerDetail>,
    pub dms: Vec<DirectMessage>,
    pub dms_loaded: bool,
    /// Friends and friend requests (#563); `None` until read.
    pub friends: Option<FriendList>,
    /// Incoming message requests (#563), newest first; `None` until read.
    pub dm_requests: Option<Vec<DirectMessage>>,
    /// Whom the user blocks (#565), newest first; `None` until read.
    pub blocks: Option<Vec<BlockedUser>>,
    /// The account's friend code; `None` until read.
    pub friend_code: Option<String>,
    pub channels: HashMap<Uuid, ChannelMessages>,
    pub read: HashMap<Uuid, ReadState>,
    pub notification_settings: Vec<NotificationSetting>,
    pub notification_privacy: Option<NotificationPrivacy>,
    /// The account's manual presence (#590), as the server last said.
    pub presence_mode: ModeState,
    /// Who announces the account's messages (GEL-125); empty until the
    /// socket hears otherwise.
    pub notifiers: Notifiers,
    pub themes: Option<ThemeDocument>,
    pub mail: Option<MailStatus>,
    pub gifs: Option<GifStatus>,
    pub profiles: HashMap<Uuid, PublicProfile>,
    /// server (or DM id) → user → status; absent = offline.
    pub presence: HashMap<Uuid, HashMap<Uuid, PresenceStatus>>,
    /// channel → user → expiry.
    pub typing: HashMap<Uuid, HashMap<Uuid, Instant>>,
    /// server → user → seat.
    pub voice: HashMap<Uuid, HashMap<Uuid, VoiceOccupant>>,
    /// server → channel → users who are live, in the order they went live.
    pub live: HashMap<Uuid, HashMap<Uuid, Vec<Uuid>>>,
    /// server → channel → watcher → the owners whose Live they watch there
    /// (`sig t:"w"`). Per channel, as the web keeps it: the gateway sends
    /// each room's set, and one person's seats can sit in two rooms.
    pub watches: HashMap<Uuid, HashMap<Uuid, HashMap<Uuid, Vec<Uuid>>>>,
    pub voice_self: VoiceSelf,
    /// The account took its call to another device (`vm`, GEL-304) since
    /// its data loaded: a call a start would join again stays left.
    pub voice_moved: bool,
    pub gateway: GatewayStatus,
    /// Why the gateway's upgrade is turned down (`HTTP 403`, `TLS: …`,
    /// `too_many_connections`) while it retries only slowly; `None` once
    /// it opens.
    pub gateway_refused: Option<String>,
    pub view: View,
    pub ops: HashMap<String, OpState>,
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
    pub join_requests: HashMap<Uuid, JoinRequestCount>,
    /// The account's signed-in devices (`load_devices`); `None` until read.
    pub devices: Option<Vec<DeviceSession>>,
    /// The account's data export (`load_export`); `None` until read.
    pub export: Option<ExportStatus>,
    /// Today's uploads against the daily limit (`load_upload_quota`);
    /// `None` until read.
    pub upload_quota: Option<UploadQuota>,
    /// The servers a refused deletion named (`409 owns_servers`).
    pub owned_servers: Option<Vec<OwnedServer>>,
    /// The account was deleted from here ("Dein Konto wurde gelöscht." on
    /// the login page).
    pub account_deleted: bool,
    /// When the server list and each server's detail were last fetched
    /// (or a background refetch began), for the stale refetch.
    pub(crate) servers_fetched: Option<Instant>,
    pub(crate) server_fetched: HashMap<Uuid, Instant>,
    /// When a server's detail was last asked for only for its names
    /// (`Client::load_server_names`).
    pub(crate) server_names_asked: HashMap<Uuid, Instant>,
    /// Each read of a server's detail is numbered when it is sent; per
    /// server, the number of the read whose answer was written last. An
    /// answer to an earlier read is older than that one and is dropped.
    pub(crate) server_reads_sent: u64,
    pub(crate) server_read_written: HashMap<Uuid, u64>,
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

    pub(crate) fn has_queued(&self) -> bool {
        self.channels
            .values()
            .any(|h| h.pending.iter().any(|p| p.status == SendStatus::Queued))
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

    pub fn failures(&self, key: &str) -> u64 {
        self.failures.get(key).copied().unwrap_or(0)
    }

    pub fn op(&self, key: &str) -> Option<&OpState> {
        self.ops.get(key)
    }

    pub fn server(&self, id: Uuid) -> Option<&Server> {
        self.servers.iter().find(|s| s.id == id)
    }

    pub fn detail(&self, id: Uuid) -> Option<&ServerDetail> {
        self.server_details.get(&id)
    }

    /// A channel of any loaded server.
    pub fn channel(&self, id: Uuid) -> Option<&Channel> {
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
        self.dms.iter().find(|d| d.id == id).or_else(|| {
            self.dm_requests
                .as_ref()
                .and_then(|list| list.iter().find(|d| d.id == id))
        })
    }

    /// The server took the user's message into `channel`: a message
    /// request of theirs counts down what may still go at once, before the
    /// DM is fetched again (#563). True while `channel` is a request.
    pub fn count_request_send(&mut self, channel: Uuid) -> bool {
        if let Some(request) = self
            .dms
            .iter_mut()
            .find(|d| d.id == channel)
            .and_then(|d| d.request.as_mut())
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

    /// Bumped by every reset of the account data: answers asked for before
    /// one are dropped.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Clears all account data (sign-out, other account).
    pub fn reset_account(&mut self) {
        let mail = self.mail;
        let public_pages = self.public_pages.take();
        let epoch = self.epoch + 1;
        *self = State {
            mail,
            public_pages,
            epoch,
            ..State::default()
        };
    }

    // ----------------------------------------------------------- badges

    /// The sidebar badge of one conversation (`notifyLevel.ts` `badgeOf`).
    pub fn channel_badge(&self, channel: Uuid, now: Timestamp) -> Badge {
        self.read
            .get(&channel)
            .map(|r| r.badge(self.view.channel, now))
            .unwrap_or_default()
    }

    /// The server rail badge: the sum over its channels.
    pub fn server_badge(&self, server: Uuid, now: Timestamp) -> Badge {
        self.read
            .values()
            .filter(|r| r.server_id == Some(server))
            .fold(Badge::default(), |acc, r| {
                acc + r.badge(self.view.channel, now)
            })
    }

    /// The DM button badge: every DM's count but those in `except`, which
    /// the rail shows as avatars (GEL-65).
    pub fn dms_badge(&self, now: Timestamp, except: &[Uuid]) -> Badge {
        self.read
            .values()
            .filter(|r| r.server_id.is_none() && !except.contains(&r.channel_id))
            .fold(Badge::default(), |acc, r| {
                acc + r.badge(self.view.channel, now)
            })
    }

    /// What is unread outside the window's lists: the tray, the title and
    /// the launcher's count (the web's `unreadMark`). `reading` is the
    /// conversation in front, if the window is.
    pub fn outside_badge(&self, reading: Option<Uuid>, now: Timestamp) -> Badge {
        self.read.values().fold(Badge::default(), |acc, r| {
            acc + r.outside_badge(reading, now)
        })
    }

    /// The DMs the rail shows as avatars above the servers (GEL-65, the
    /// web's `railDms`): listed DMs whose badge has a number, the newest
    /// message first, at most `max`. One set to "nothing", the one being
    /// read and a muted one without a mention have none; an incoming
    /// message request is not listed until accepted.
    pub fn rail_dms(&self, now: Timestamp, max: usize) -> Vec<(&DirectMessage, i64)> {
        let mut unread: Vec<(usize, &DirectMessage, i64, Option<i64>)> = self
            .dms
            .iter()
            .enumerate()
            .filter_map(|(index, dm)| {
                let row = self.read.get(&dm.id).filter(|r| r.server_id.is_none())?;
                let count = row.badge(self.view.channel, now).count;
                (count > 0).then_some((index, dm, count, row.latest_order))
            })
            .collect();
        // The newest message first; without one, the list's own order.
        unread.sort_by(|a, b| b.3.cmp(&a.3).then(a.0.cmp(&b.0)));
        unread
            .into_iter()
            .take(max)
            .map(|(_, dm, count, _)| (dm, count))
            .collect()
    }

    /// Read rows from REST, by position like `rd` (`apply_sync`): an answer
    /// read before a newer mark landed does not undo it.
    pub fn apply_read_states(&mut self, rows: Vec<ReadState>) {
        for row in rows {
            match self.read.get(&row.channel_id) {
                Some(current) if row.position() < current.position() => {}
                _ => {
                    self.read.insert(row.channel_id, row);
                }
            }
        }
    }

    /// The whole `GET /messages/unread` list: conversations it lacks are
    /// gone, the others are taken as [`Self::apply_read_states`] does.
    pub fn replace_read_states(&mut self, rows: Vec<ReadState>) {
        self.read
            .retain(|id, _| rows.iter().any(|r| r.channel_id == *id));
        self.apply_read_states(rows);
    }

    /// `rd` from another device; true when the counts must be refetched.
    pub fn apply_read_sync(&mut self, rows: &[ReadSync]) -> bool {
        let mut recount = false;
        for row in rows {
            if let Some(current) = self.read.get_mut(&row.channel_id) {
                recount |= current.apply_sync(row) == Some(true);
            }
        }
        recount
    }

    // ----------------------------------------------------------- messages

    pub fn channel_mut(&mut self, channel: Uuid) -> &mut ChannelMessages {
        self.channels.entry(channel).or_default()
    }

    /// A message from a REST answer or a create/edit event. Histories not
    /// loaded yet stay untouched: opening fetches them.
    pub fn apply_message(&mut self, message: Message) {
        let Some(channel) = self.channels.get_mut(&message.channel_id) else {
            return;
        };
        // While the first page loads, live rows are kept: they may be newer
        // than the page, and `replace` merges them in.
        if !channel.loaded && !channel.loading {
            if let Some(nonce) = message.nonce {
                channel.pending.retain(|p| p.nonce != nonce);
            }
            return;
        }
        // An edit or reaction of a message older than the loaded window
        // would hide everything between it and the window: paging fetches
        // it (the web drops it too).
        let below = channel.loaded
            && channel.has_more
            && channel.get(message.id).is_none()
            && channel
                .messages
                .first()
                .is_some_and(|oldest| message.order_key() < oldest.order_key());
        if below {
            return;
        }
        channel.upsert(message);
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
                }
            }
            (None, EventKind::E) if event.kind() == Some("m") => {
                if let Some(profile) = event.profile() {
                    self.apply_profile(&profile);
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

    /// Someone's new profile (`k: "m"` from each of their servers, `pf`
    /// from a DM, GEL-278) in every copy of it held here: member rows
    /// (role and join date stay), message and reply authors, DM peers. The
    /// full card is read again when next opened: its bio, banner and
    /// pronouns are not in the update. Taking the same update twice
    /// changes nothing.
    pub fn apply_profile(&mut self, profile: &ProfileUpdate) {
        let user = profile.user_id;
        for detail in self.server_details.values_mut() {
            for member in detail.members.iter_mut().filter(|m| m.user_id == user) {
                member.name.clone_from(&profile.name);
                member.avatar_url.clone_from(&profile.avatar_url);
                member.status_text.clone_from(&profile.status_text);
                member.accent_color.clone_from(&profile.accent_color);
                member
                    .avatar_decoration
                    .clone_from(&profile.avatar_decoration);
            }
        }
        for history in self.channels.values_mut() {
            for message in &mut history.messages {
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
        let requests = self.dm_requests.iter_mut().flatten();
        for dm in self.dms.iter_mut().chain(requests) {
            if dm.peer.id == user {
                dm.peer.name.clone_from(&profile.name);
                dm.peer.avatar_url.clone_from(&profile.avatar_url);
            }
        }
        self.profiles.remove(&user);
    }

    /// A member's account was deleted (`k: "x"`): their messages leave the
    /// loaded histories of the server's channels, as deleted ones do; the
    /// server removes them without an event per message.
    pub fn drop_author_messages(&mut self, server: Uuid, author: Uuid) {
        let Some(detail) = self.server_details.get(&server) else {
            return;
        };
        let channels: Vec<Uuid> = detail.channels.iter().map(|c| c.id).collect();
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
        if let Some(detail) = self.server_details.remove(&server) {
            for channel in detail.channels {
                self.channels.remove(&channel.id);
                self.typing.remove(&channel.id);
            }
        }
        self.read.retain(|_, r| r.server_id != Some(server));
        self.presence.remove(&server);
        self.voice.remove(&server);
        self.live.remove(&server);
        self.watches.remove(&server);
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

    // ----------------------------------------------------------- presence

    pub fn apply_presence(
        &mut self,
        server: Uuid,
        user: Option<Uuid>,
        status: Option<PresenceStatus>,
        snap: Option<&[PresenceEntry]>,
    ) {
        if let Some(snap) = snap {
            let map = snap
                .iter()
                .filter(|e| e.st != PresenceStatus::Offline)
                .map(|e| (e.u, e.st))
                .collect();
            self.presence.insert(server, map);
            return;
        }
        let (Some(user), Some(status)) = (user, status) else {
            return;
        };
        let map = self.presence.entry(server).or_default();
        if status == PresenceStatus::Offline {
            map.remove(&user);
        } else {
            map.insert(user, status);
        }
    }

    /// The manual mode in effect now: an end that passed is automatic.
    pub fn presence_mode_now(&self) -> PresenceMode {
        self.presence_mode.at(chrono::Utc::now())
    }

    pub fn presence_of(&self, server: Uuid, user: Uuid) -> PresenceStatus {
        self.presence
            .get(&server)
            .and_then(|m| m.get(&user))
            .copied()
            .unwrap_or(PresenceStatus::Offline)
    }

    /// The member list's groups (`live.ts`): Online (with do not disturb),
    /// Abwesend, Offline, each sorted by name; empty groups left out.
    pub fn member_groups(&self, server: Uuid) -> Vec<(PresenceStatus, Vec<&Member>)> {
        let Some(detail) = self.server_details.get(&server) else {
            return Vec::new();
        };
        let mut groups = Vec::new();
        for status in [
            PresenceStatus::Online,
            PresenceStatus::Idle,
            PresenceStatus::Offline,
        ] {
            let mut members: Vec<&Member> = detail
                .members
                .iter()
                .filter(|m| group_of(self.presence_of(server, m.user_id)) == status)
                .collect();
            members.sort_by_cached_key(|m| collation_key(&m.name));
            if !members.is_empty() {
                groups.push((status, members));
            }
        }
        groups
    }

    // ------------------------------------------------------------- typing

    pub fn apply_typing(&mut self, channel: Uuid, user: Uuid, on: bool, now: Instant) {
        if on {
            self.typing
                .entry(channel)
                .or_default()
                .insert(user, now + TYPING_TTL);
        } else if let Some(map) = self.typing.get_mut(&channel) {
            map.remove(&user);
        }
    }

    /// Drops expired typing entries; true when something changed.
    pub fn prune_typing(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for map in self.typing.values_mut() {
            let before = map.len();
            map.retain(|_, until| *until > now);
            changed |= map.len() != before;
        }
        self.typing.retain(|_, m| !m.is_empty());
        changed
    }

    /// Who types in `channel`, without me, in a stable order.
    pub fn typers(&self, channel: Uuid, now: Instant) -> Vec<Uuid> {
        let me = self.me().map(|u| u.id);
        let mut users: Vec<Uuid> = self
            .typing
            .get(&channel)
            .map(|m| {
                m.iter()
                    .filter(|(u, until)| Some(**u) != me && **until > now)
                    .map(|(u, _)| *u)
                    .collect()
            })
            .unwrap_or_default();
        users.sort();
        users
    }

    /// A display name for a user seen in `channel`'s server or DM.
    pub fn name_of(&self, channel: Uuid, user: Uuid) -> Option<String> {
        if let Some(dm) = self.dm(channel)
            && dm.peer.id == user
        {
            return Some(dm.peer.name.clone());
        }
        let server = self.channel(channel).and_then(|c| c.server_id);
        server
            .and_then(|s| self.server_details.get(&s))
            .and_then(|d| d.members.iter().find(|m| m.user_id == user))
            .map(|m| m.name.clone())
    }

    /// The typing bar's text (`live.ts`), "" when nobody types.
    pub fn typing_text(&self, channel: Uuid, now: Instant) -> String {
        let names: Vec<String> = self
            .typers(channel, now)
            .into_iter()
            // Someone the user blocks types unseen (#565).
            .filter(|u| !self.blocks_user(*u))
            .map(|u| {
                self.name_of(channel, u)
                    .unwrap_or_else(|| shell::someone().into())
            })
            .collect();
        typing_text(&names)
    }

    // -------------------------------------------------------------- voice

    /// A `sig` frame into the server-wide roster (`voice/roster.ts`).
    pub fn apply_sig(&mut self, sig: &SigFrame) {
        let server = sig.s;
        if sig.t == SigKind::R {
            let snap = sig.snap.as_deref().unwrap_or_default();
            let roster = snap
                .iter()
                .map(|e| {
                    (
                        e.u,
                        VoiceOccupant {
                            channel_id: e.c,
                            muted: e.m,
                            deafened: e.d,
                        },
                    )
                })
                .collect();
            self.voice.insert(server, roster);
            // Lives by when they began, ties by user id; not in the
            // snapshot's order.
            let mut lives: Vec<&VoiceEntry> = snap.iter().filter(|e| e.s).collect();
            lives.sort_by_key(|e| (e.ls, e.u));
            let mut live: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
            for entry in lives {
                live.entry(entry.c).or_default().push(entry.u);
            }
            self.live.insert(server, live);
            // The snapshot carries no watches: keep those of people still
            // in a call.
            if let Some(watches) = self.watches.get_mut(&server) {
                let roster = &self.voice[&server];
                for people in watches.values_mut() {
                    people.retain(|u, _| roster.contains_key(u));
                }
                watches.retain(|_, people| !people.is_empty());
            }
            return;
        }
        let (Some(channel), Some(user)) = (sig.c, sig.u) else {
            return;
        };
        let roster = self.voice.entry(server).or_default();
        match sig.t {
            SigKind::J => {
                let previous = roster.get(&user).copied();
                roster.insert(
                    user,
                    VoiceOccupant {
                        channel_id: channel,
                        muted: sig.m.or(previous.map(|p| p.muted)).unwrap_or(false),
                        deafened: sig.d.or(previous.map(|p| p.deafened)).unwrap_or(false),
                    },
                );
            }
            SigKind::L => {
                // Nobody watches from a channel they left; the watches of a
                // seat in another channel stay, set by that room's `w`.
                if let Some(watches) = self.watches.get_mut(&server)
                    && let Some(people) = watches.get_mut(&channel)
                {
                    people.remove(&user);
                    if people.is_empty() {
                        watches.remove(&channel);
                    }
                }
                let shown = roster.get(&user).map(|o| o.channel_id);
                let live = self.live.entry(server).or_default();
                if let Some(users) = live.get_mut(&channel) {
                    users.retain(|u| *u != user);
                }
                if shown.is_some_and(|c| c != channel) {
                    return;
                }
                roster.remove(&user);
                if let Some(old) = shown
                    && let Some(users) = live.get_mut(&old)
                {
                    users.retain(|u| *u != user);
                }
            }
            SigKind::M => {
                if let Some(o) = roster.get_mut(&user) {
                    o.muted = sig.on == Some(true);
                }
            }
            SigKind::D => {
                if let Some(o) = roster.get_mut(&user) {
                    o.deafened = sig.on == Some(true);
                    if o.deafened {
                        o.muted = true;
                    }
                }
            }
            SigKind::P if sig.k == Some(TrackKind::S) => {
                let users = self
                    .live
                    .entry(server)
                    .or_default()
                    .entry(channel)
                    .or_default();
                if !users.contains(&user) {
                    users.push(user);
                }
            }
            SigKind::U if sig.k == Some(TrackKind::S) => {
                if let Some(users) = self.live.get_mut(&server).and_then(|l| l.get_mut(&channel)) {
                    users.retain(|u| *u != user);
                }
            }
            SigKind::W => {
                // The full set of the room: it replaces what was there.
                self.watches
                    .entry(server)
                    .or_default()
                    .entry(channel)
                    .or_default()
                    .insert(user, sig.w.clone().unwrap_or_default());
            }
            _ => {}
        }
    }

    /// The people in `channel` other than `owner` who watch `owner`'s Live,
    /// and the others there, each sorted by name (web `watchersOf`). Only
    /// the gateway's sets: the own watch is the call's to add.
    pub fn watchers_of(&self, server: Uuid, channel: Uuid, owner: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
        let watches = self.watches.get(&server).and_then(|w| w.get(&channel));
        let mut watching = Vec::new();
        let mut not_watching = Vec::new();
        for (user, _) in self.voice_occupants(server, channel) {
            if user == owner {
                continue;
            }
            let watches_owner = watches
                .and_then(|w| w.get(&user))
                .is_some_and(|owners| owners.contains(&owner));
            if watches_owner {
                watching.push(user);
            } else {
                not_watching.push(user);
            }
        }
        (watching, not_watching)
    }

    /// Who sits in a voice channel, sorted by name like the sidebar.
    pub fn voice_occupants(&self, server: Uuid, channel: Uuid) -> Vec<(Uuid, VoiceOccupant)> {
        let mut out: Vec<(Uuid, VoiceOccupant)> = self
            .voice
            .get(&server)
            .map(|r| {
                r.iter()
                    .filter(|(_, o)| o.channel_id == channel)
                    .map(|(u, o)| (*u, *o))
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by_cached_key(|(u, _)| {
            let name = self
                .server_details
                .get(&server)
                .and_then(|d| d.members.iter().find(|m| m.user_id == *u))
                .map(|m| collation_key(&m.name))
                .unwrap_or_default();
            (name, *u)
        });
        out
    }

    /// Where the account sits in a voice channel on another device
    /// (GEL-304, the web's `seatElsewhere`): its own seat in the roster of
    /// any server, in a channel other than `here`, the one this device's
    /// call is in (`None` outside a call). The first by server and channel
    /// when there are several.
    pub fn seat_elsewhere(&self, here: Option<(Uuid, Uuid)>) -> Option<(Uuid, Uuid)> {
        let me = self.me()?.id;
        self.voice
            .iter()
            .filter_map(|(server, seats)| Some((*server, seats.get(&me)?.channel_id)))
            .filter(|seat| Some(*seat) != here)
            .min()
    }

    /// A server's occupied voice channels as its rail tile tells of them
    /// (`railCalls`): those with a Live first, then the fuller ones, so
    /// the tooltip's few lines name what matters most.
    pub fn rail_calls(&self, server: Uuid) -> Vec<RailCall> {
        let mut by_channel: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for (user, seat) in self.voice.get(&server).into_iter().flatten() {
            by_channel.entry(seat.channel_id).or_default().push(*user);
        }
        let mut calls: Vec<RailCall> = by_channel
            .into_iter()
            .map(|(channel, mut users)| {
                users.sort();
                let live_users: Vec<Uuid> = users
                    .iter()
                    .copied()
                    .filter(|u| self.is_live(server, channel, *u))
                    .collect();
                RailCall {
                    channel,
                    users,
                    live: !live_users.is_empty(),
                    live_users,
                }
            })
            .collect();
        calls.sort_by_key(|c| (!c.live, std::cmp::Reverse(c.users.len()), c.channel));
        calls
    }

    /// The tooltip's lines for `calls` (`railCallLines`) and how many more
    /// channels there are, named from the server's detail: none until it
    /// is loaded. A channel the detail does not list (one the user may not
    /// see) has no line; a person it does not list is only counted. Who is
    /// live is named first; the signed-in user among them only as
    /// `you_live`.
    pub fn rail_call_lines(&self, server: Uuid, calls: &[RailCall]) -> (Vec<RailCallLine>, usize) {
        let Some(detail) = self.server_details.get(&server) else {
            return (Vec::new(), 0);
        };
        let me = self.me().map(|m| m.id);
        let known = |users: &mut dyn Iterator<Item = &Uuid>| {
            let mut names: Vec<&str> = users
                .filter_map(|u| detail.members.iter().find(|m| m.user_id == *u))
                .map(|m| m.name.as_str())
                .collect();
            names.sort_by_cached_key(|name| collation_key(name));
            names
        };
        let mut lines: Vec<RailCallLine> = calls
            .iter()
            .filter_map(|call| {
                let channel = detail.channels.iter().find(|c| c.id == call.channel)?;
                let you_live = me.is_some_and(|me| call.live_users.contains(&me));
                let mut room = RAIL_CALL_NAMES_MAX - usize::from(you_live);
                let mut live_names = known(&mut call.live_users.iter().filter(|u| Some(**u) != me));
                live_names.truncate(room);
                room -= live_names.len();
                let mut names =
                    known(&mut call.users.iter().filter(|u| !call.live_users.contains(u)));
                names.truncate(room);
                Some(RailCallLine {
                    channel: channel.name.clone(),
                    more: call.users.len() - usize::from(you_live) - live_names.len() - names.len(),
                    live_names: live_names.into_iter().map(str::to_owned).collect(),
                    you_live,
                    names: names.into_iter().map(str::to_owned).collect(),
                    live: call.live,
                })
            })
            .collect();
        let more = lines.len().saturating_sub(RAIL_CALLS_MAX);
        lines.truncate(RAIL_CALLS_MAX);
        (lines, more)
    }

    pub fn is_live(&self, server: Uuid, channel: Uuid, user: Uuid) -> bool {
        self.live
            .get(&server)
            .and_then(|l| l.get(&channel))
            .is_some_and(|users| users.contains(&user))
    }

    // ------------------------------------------------------------- topics

    /// The gateway topics the web subscribes (`useGateway.ts`): the open
    /// server and channel, every channel of the open (or last) server (a
    /// voice channel has a chat too, GEL-211), every DM, the voice room
    /// while in a call, and every listed server.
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
                for channel in &detail.channels {
                    topics.push(Topic::channel(server, channel.id));
                }
            }
        }
        for dm in &self.dms {
            topics.push(Topic::dm(dm.id));
        }
        if let (Some(server), Some(channel)) = (self.voice_self.server, self.voice_self.channel) {
            topics.push(Topic::server(server));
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

/// Once per person and voice channel until they have been off Live there
/// this long (`LIVE_NOTICE_COOLDOWN_MS`), as the server held its notice.
pub const LIVE_NOTICE_COOLDOWN_MS: i64 = 10 * 60_000;
/// A Live a roster showed only this recently is still new to its start
/// event (`LIVE_ROSTER_GRACE_MS`): they come in either order.
pub const LIVE_ROSTER_GRACE_MS: i64 = 5_000;
/// Starts kept for the consumers that have not seen them yet.
const LIVE_STARTED_MAX: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    live: bool,
    /// When an end took the Live away; its cooldown runs from there.
    ended_at: Option<i64>,
    /// Live only as far as a roster says, since then.
    roster_at: Option<i64>,
}

/// `createLiveStarts`: which start events begin a Live worth a notice on
/// this device. Not one it already knows of (from an event or a roster),
/// not one back within the cooldown after its end (a reconnect), and never
/// one it only ever saw in a roster.
#[derive(Clone, Debug, Default)]
pub struct LiveStarts {
    /// (server, voice channel, person) → what is known.
    seats: HashMap<(Uuid, Uuid, Uuid), Seen>,
}

impl LiveStarts {
    /// A start event (`p` of a screen); true when it is news.
    pub fn start(&mut self, server: Uuid, channel: Uuid, user: Uuid, now: i64) -> bool {
        let key = (server, channel, user);
        let seen = self.seats.get(&key).copied();
        let known = seen.is_some_and(|s| {
            s.live
                && s.roster_at
                    .is_none_or(|at| now - at >= LIVE_ROSTER_GRACE_MS)
        });
        let recent = seen
            .and_then(|s| s.ended_at)
            .is_some_and(|ended| now - ended < LIVE_NOTICE_COOLDOWN_MS);
        self.seats.insert(
            key,
            Seen {
                live: true,
                ended_at: seen.and_then(|s| s.ended_at),
                roster_at: None,
            },
        );
        !known && !recent
    }

    /// An end event: `u` of a screen, or `l` out of the channel.
    pub fn end(&mut self, server: Uuid, channel: Uuid, user: Uuid, now: i64) {
        let key = (server, channel, user);
        if self.seats.get(&key).is_some_and(|s| s.live) {
            self.seats.insert(
                key,
                Seen {
                    live: false,
                    ended_at: Some(now),
                    roster_at: None,
                },
            );
        }
    }

    /// A roster (`r`): on subscribe, after a reconnect, or as it changes.
    pub fn roster(&mut self, server: Uuid, entries: &[VoiceEntry], now: i64) {
        let live: Vec<(Uuid, Uuid, Uuid)> = entries
            .iter()
            .filter(|e| e.s)
            .map(|e| (server, e.c, e.u))
            .collect();
        self.seats.retain(|key, seen| {
            if key.0 != server || (seen.live && live.contains(key)) {
                return true;
            }
            // Gone without an end event (missed while offline): when it
            // ended is unknown, so it starts no cooldown.
            seen.live = false;
            seen.roster_at = None;
            seen.ended_at
                .is_some_and(|ended| now - ended < LIVE_NOTICE_COOLDOWN_MS)
        });
        for key in live {
            let seen = self.seats.get(&key).copied();
            if !seen.is_some_and(|s| s.live) {
                self.seats.insert(
                    key,
                    Seen {
                        live: true,
                        ended_at: seen.and_then(|s| s.ended_at),
                        roster_at: Some(now),
                    },
                );
            }
        }
    }
}

/// A Live that began now: the UI and the system notifications decide
/// whether and how to announce it (`liveNoticeDecision`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveStart {
    pub seq: u64,
    pub server: Uuid,
    pub channel: Uuid,
    pub user: Uuid,
    /// When the frame came, by the local clock (ms).
    pub heard_ms: i64,
    /// And by the server's.
    pub at: Timestamp,
}

impl State {
    /// Whether a Live on `server` is announced (`liveNoticeServers`): on the
    /// open or last server and on the call's. The app subscribes every
    /// listed server for the rail's markers (GEL-173) and so hears all
    /// their Lives; a notice stays where it was before that.
    pub fn announces_lives(&self, server: Uuid) -> bool {
        self.view.server.or(self.last_server) == Some(server)
            || (self.voice_self.server == Some(server) && self.voice_self.channel.is_some())
    }

    /// A gateway voice frame for the Live notices (`createLiveNotices`):
    /// rosters and ends update what is known, a new start on a server whose
    /// Lives are announced is queued.
    pub fn live_event(&mut self, sig: &SigFrame, now_ms: i64, at: Timestamp) {
        if sig.t == SigKind::R {
            let snap = sig.snap.as_deref().unwrap_or_default();
            self.live_starts.roster(sig.s, snap, now_ms);
            return;
        }
        let (Some(user), Some(channel)) = (sig.u, sig.c) else {
            return;
        };
        if self.me().map(|m| m.id) == Some(user) {
            return;
        }
        let screen = sig.k == Some(TrackKind::S);
        if sig.t == SigKind::L || (sig.t == SigKind::U && screen) {
            self.live_starts.end(sig.s, channel, user, now_ms);
            return;
        }
        // A replay describes who is there already; it starts nothing.
        if sig.t != SigKind::P || !screen || sig.replay {
            return;
        }
        if !self.live_starts.start(sig.s, channel, user, now_ms) {
            return;
        }
        // Heard for the rail's marker only: known from here on, and quiet.
        if !self.announces_lives(sig.s) {
            return;
        }
        let seq = self.live_started.last().map_or(1, |l| l.seq + 1);
        self.live_started.push(LiveStart {
            seq,
            server: sig.s,
            channel,
            user,
            heard_ms: now_ms,
            at,
        });
        let over = self.live_started.len().saturating_sub(LIVE_STARTED_MAX);
        self.live_started.drain(..over);
    }
}

/// `"{name} tippt…"` and friends, as web/src/ws/live.ts.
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
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn message(n: u128, secs: i64, revision: i64) -> Message {
        Message {
            id: id(n),
            channel_id: id(100),
            author: Author {
                id: id(1),
                name: "Jonas".into(),
                avatar_url: None,
            },
            content: format!("m{n}"),
            created_at: chrono::DateTime::from_timestamp(secs, 0).unwrap(),
            edited_at: None,
            revision,
            created_order: n as i64,
            attachments: vec![],
            reactions: vec![],
            gif: None,
            mentions: vec![],
            mention_everyone: false,
            reply: None,
            previews: vec![],
            nonce: None,
        }
    }

    #[test]
    fn upsert_keeps_order_and_newest_revision() {
        let mut c = ChannelMessages::default();
        c.upsert(message(2, 20, 2));
        c.upsert(message(1, 10, 1));
        c.upsert(message(3, 30, 3));
        assert_eq!(
            c.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
            vec![id(1), id(2), id(3)]
        );
        let mut edited = message(2, 20, 5);
        edited.content = "neu".into();
        c.upsert(edited);
        let stale = message(2, 20, 4);
        c.upsert(stale);
        assert_eq!(c.get(id(2)).unwrap().content, "neu");
    }

    #[test]
    fn nonce_confirms_pending_and_delete_marks_replies() {
        let mut c = ChannelMessages::default();
        let nonce = id(77);
        c.pending.push(PendingMessage {
            nonce,
            ..PendingMessage::new(id(100), "x".into(), chrono::Utc::now())
        });
        let mut original = message(1, 10, 1);
        original.nonce = Some(nonce);
        c.upsert(original);
        assert!(c.pending.is_empty());
        let mut reply = message(2, 20, 2);
        reply.reply = Some(Reply {
            id: id(1),
            deleted: false,
            author: Some(ReplyAuthor {
                id: id(1),
                name: "Jonas".into(),
            }),
            excerpt: Some("m1".into()),
            has_attachment: false,
            has_gif: false,
        });
        c.upsert(reply);
        let mut edit = message(1, 10, 3);
        edit.content = "geändert ||geheim||".into();
        c.upsert(edit);
        assert_eq!(
            c.get(id(2))
                .unwrap()
                .reply
                .as_ref()
                .unwrap()
                .excerpt
                .as_deref(),
            Some("geändert ▒▒▒")
        );
        assert!(c.remove(id(1)));
        let quoted = c.get(id(2)).unwrap().reply.clone().unwrap();
        assert!(quoted.deleted && quoted.author.is_none());
    }

    fn page(messages: Vec<Message>) -> MessagePage {
        serde_json::from_value(serde_json::json!({
            "messages": messages,
            "has_more": false,
        }))
        .unwrap()
    }

    #[test]
    fn live_rows_survive_a_racing_page() {
        let mut s = State::default();
        s.channel_mut(id(100)).loading = true;
        // Created live while the first page was requested.
        s.apply_message(message(3, 30, 3));
        s.channel_mut(id(100))
            .replace(page(vec![message(1, 10, 1), message(2, 20, 2)]));
        let ids = |s: &State| {
            s.channels[&id(100)]
                .messages
                .iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&s), vec![id(1), id(2), id(3)]);
        // A stale refetch read before 4 arrived: 2 was deleted meanwhile.
        s.apply_message(message(4, 40, 4));
        s.channel_mut(id(100))
            .merge_latest(page(vec![message(1, 10, 1), message(3, 30, 3)]));
        assert_eq!(ids(&s), vec![id(1), id(3), id(4)]);
        // Without overlap the page replaces everything but newer live rows.
        s.channel_mut(id(100))
            .merge_latest(page(vec![message(5, 50, 5)]));
        assert_eq!(ids(&s), vec![id(5)]);
    }

    /// An older page whose messages a newer server shaped beyond reading
    /// stops paging with the error row instead of asking for it forever.
    #[test]
    fn an_unreadable_older_page_stops_paging() {
        let mut c = ChannelMessages {
            loaded: true,
            has_more: true,
            loading_older: true,
            ..Default::default()
        };
        c.upsert(message(5, 50, 5));
        c.prepend(MessagePage {
            messages: vec![],
            has_more: true,
        });
        assert!(!c.loading_older);
        assert!(c.error.is_some());
        // A readable page goes on as before.
        c.error = None;
        c.prepend(page(vec![message(1, 10, 1)]));
        assert_eq!(c.oldest_cursor(), Some(message(1, 10, 1).cursor()));
        assert!(c.error.is_none() && !c.has_more);
    }

    /// An edit of a message older than the loaded window stays out while
    /// older pages exist: paging would skip what lies between.
    #[test]
    fn an_edit_older_than_the_window_stays_out() {
        let mut s = State::default();
        let more = |messages| MessagePage {
            messages,
            has_more: true,
        };
        s.channel_mut(id(100)).loading = true;
        // Arrives while the first page is on its way.
        s.apply_message(message(1, 10, 2));
        s.channel_mut(id(100))
            .replace(more(vec![message(5, 50, 5), message(6, 60, 6)]));
        s.apply_message(message(2, 20, 3));
        let ids: Vec<Uuid> = s.channels[&id(100)].messages.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![id(5), id(6)]);
        assert_eq!(
            s.channels[&id(100)].oldest_cursor(),
            Some(message(5, 50, 5).cursor())
        );
        // Without older pages it is simply part of the history.
        s.channel_mut(id(100)).has_more = false;
        s.apply_message(message(2, 20, 3));
        assert_eq!(s.channels[&id(100)].messages.len(), 3);
    }

    /// A delete that came before the page holding the message (first page
    /// or an older one in flight) keeps it away.
    #[test]
    fn a_deleted_message_does_not_come_back_with_a_page() {
        let mut s = State::default();
        s.channel_mut(id(100)).loading = true;
        s.apply_delete(id(100), id(2));
        let ids = |s: &State| {
            s.channels[&id(100)]
                .messages
                .iter()
                .map(|m| m.id)
                .collect::<Vec<_>>()
        };
        s.channel_mut(id(100))
            .replace(page(vec![message(2, 20, 2), message(3, 30, 3)]));
        assert_eq!(ids(&s), vec![id(3)]);
        s.apply_delete(id(100), id(1));
        s.channel_mut(id(100))
            .prepend(page(vec![message(1, 10, 1)]));
        s.apply_message(message(2, 20, 4));
        assert_eq!(ids(&s), vec![id(3)]);
    }

    /// A server with voice channels Lounge (10), Kino (11) and Werkstatt
    /// (12) and the members Ada … Eve (1 … 5), for the rail's calls.
    fn calls_state() -> State {
        let mut s = State::default();
        let member = |n: u128, name: &str| {
            serde_json::json!({"user_id": id(n), "name": name, "avatar_url": null,
                "joined_at": "2026-10-01T00:00:00Z", "role": "member", "role_ids": []})
        };
        let voice = |n: u128, name: &str| {
            serde_json::json!({"id": id(n), "server_id": id(1), "limited": false,
                "role_ids": [], "category_id": null, "name": name, "kind": "voice",
                "created_at": "2026-10-01T00:00:00Z"})
        };
        let detail: ServerDetail = serde_json::from_value(serde_json::json!({
            "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [],
            "channels": [voice(10, "Lounge"), voice(11, "Kino"), voice(12, "Werkstatt")],
            "members": [member(1, "Ada"), member(2, "Bo"), member(3, "Cy"),
                member(4, "Dee"), member(5, "Eve")],
        }))
        .unwrap();
        s.servers.push(detail.server.clone());
        s.server_details.insert(id(1), detail);
        s
    }

    fn seat(s: &mut State, user: u128, channel: u128) {
        s.voice.entry(id(1)).or_default().insert(
            id(user),
            VoiceOccupant {
                channel_id: id(channel),
                muted: false,
                deafened: false,
            },
        );
    }

    /// `railCalls`: one per occupied channel, a Live first, then the fuller.
    #[test]
    fn a_servers_calls_put_a_live_first_and_then_the_fuller_channel() {
        let mut s = calls_state();
        assert!(s.rail_calls(id(1)).is_empty());
        for user in 1..=3 {
            seat(&mut s, user, 10);
        }
        seat(&mut s, 4, 11);
        seat(&mut s, 5, 12);
        s.live.entry(id(1)).or_default().insert(id(12), vec![id(5)]);
        let calls = s.rail_calls(id(1));
        let channels: Vec<Uuid> = calls.iter().map(|c| c.channel).collect();
        assert_eq!(channels, [id(12), id(10), id(11)]);
        let live: Vec<bool> = calls.iter().map(|c| c.live).collect();
        assert_eq!(live, [true, false, false]);
        assert_eq!(calls[1].users, [id(1), id(2), id(3)]);
        // A Live left over from someone no longer seated marks nothing.
        s.live.entry(id(1)).or_default().insert(id(11), vec![id(1)]);
        assert!(!s.rail_calls(id(1))[2].live);
        // Another server's seats are not this one's.
        assert!(s.rail_calls(id(2)).is_empty());
    }

    /// `railCallLines`: the channel, up to three names sorted like the
    /// sidebar, and the others counted.
    #[test]
    fn a_calls_line_names_three_people_and_counts_the_others() {
        let mut s = calls_state();
        for user in [5, 4, 3, 2, 1] {
            seat(&mut s, user, 10);
        }
        let calls = s.rail_calls(id(1));
        let (lines, more) = s.rail_call_lines(id(1), &calls);
        assert_eq!(
            lines,
            [RailCallLine {
                channel: "Lounge".into(),
                live_names: vec![],
                you_live: false,
                names: vec!["Ada".into(), "Bo".into(), "Cy".into()],
                more: 2,
                live: false,
            }]
        );
        assert_eq!(more, 0);
    }

    /// Who is live is named first, before the others (GEL-173); the
    /// viewer only as `you_live`, which takes one of the three names.
    #[test]
    fn a_calls_line_names_who_is_live_first() {
        let mut s = calls_state();
        for user in [1, 2, 4, 5] {
            seat(&mut s, user, 10);
        }
        s.live.entry(id(1)).or_default().insert(id(10), vec![id(5)]);
        let calls = s.rail_calls(id(1));
        assert_eq!(calls[0].live_users, [id(5)]);
        let (lines, _) = s.rail_call_lines(id(1), &calls);
        assert_eq!(
            lines,
            [RailCallLine {
                channel: "Lounge".into(),
                live_names: vec!["Eve".into()],
                you_live: false,
                names: vec!["Ada".into(), "Bo".into()],
                more: 1,
                live: true,
            }]
        );

        // Bo is the one signed in, and live too.
        s.session = Session::Authenticated(Box::new(
            serde_json::from_value(serde_json::json!({
                "id": id(2), "email": "bo@example.test", "name": "Bo",
                "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
                "locale": "de",
            }))
            .unwrap(),
        ));
        s.live
            .entry(id(1))
            .or_default()
            .insert(id(10), vec![id(2), id(5)]);
        let calls = s.rail_calls(id(1));
        let (lines, _) = s.rail_call_lines(id(1), &calls);
        assert_eq!(
            (
                &lines[0].live_names,
                lines[0].you_live,
                &lines[0].names,
                lines[0].more
            ),
            (&vec!["Eve".to_owned()], true, &vec!["Ada".to_owned()], 1)
        );
    }

    #[test]
    fn a_tooltip_lists_two_calls_and_counts_the_others() {
        let mut s = calls_state();
        seat(&mut s, 1, 10);
        seat(&mut s, 2, 11);
        seat(&mut s, 3, 12);
        s.live.entry(id(1)).or_default().insert(id(11), vec![id(2)]);
        let calls = s.rail_calls(id(1));
        let (lines, more) = s.rail_call_lines(id(1), &calls);
        let shown: Vec<(&str, bool)> = lines.iter().map(|l| (l.channel.as_str(), l.live)).collect();
        assert_eq!(shown, [("Kino", true), ("Lounge", false)]);
        assert_eq!(more, 1);
    }

    /// Without the server's detail there is nothing to name; a channel it
    /// does not list has no line, a person it does not list is counted.
    #[test]
    fn a_calls_line_waits_for_the_detail_and_skips_what_it_does_not_list() {
        let mut s = calls_state();
        seat(&mut s, 1, 10);
        seat(&mut s, 77, 10);
        seat(&mut s, 2, 99);
        let calls = s.rail_calls(id(1));
        assert_eq!(calls.len(), 2);
        let (lines, more) = s.rail_call_lines(id(1), &calls);
        assert_eq!(
            lines,
            [RailCallLine {
                channel: "Lounge".into(),
                live_names: vec![],
                you_live: false,
                names: vec!["Ada".into()],
                more: 1,
                live: false,
            }]
        );
        assert_eq!(more, 0);
        s.server_details.clear();
        assert_eq!(s.rail_call_lines(id(1), &calls), (Vec::new(), 0));
    }

    /// GEL-173: the gateway sends a server's voice roster only to sockets
    /// subscribed to it, so every listed server is, also one never opened.
    #[test]
    fn every_listed_server_is_subscribed_for_its_calls() {
        let mut s = calls_state();
        let mut other = s.servers[0].clone();
        other.id = id(2);
        s.servers.push(other);
        let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
        assert!(keys.contains(&Topic::server(id(1)).key()));
        assert!(keys.contains(&Topic::server(id(2)).key()));
        // Its server topic only: channels are subscribed where it is open.
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn last_server_stays_subscribed_and_reset_bumps_the_epoch() {
        let mut s = State::default();
        let (server, dm) = (id(1), id(2));
        s.last_server = Some(server);
        s.view = View {
            server: None,
            channel: Some(dm),
        };
        let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
        assert!(keys.contains(&Topic::server(server).key()));
        assert!(keys.contains(&Topic::dm(dm).key()));
        s.forget_server(server);
        assert_eq!(s.last_server, None);
        let epoch = s.epoch;
        s.reset_account();
        assert_eq!(s.epoch, epoch + 1);
    }

    /// A voice channel has a chat (GEL-211): its events come like a text
    /// channel's, whether or not the user sits in the room.
    #[test]
    fn every_channel_of_the_server_is_subscribed() {
        let mut s = State::default();
        let channel = |n: u128, kind: &str| {
            serde_json::json!({"id": id(n), "server_id": id(1), "limited": false,
                "role_ids": [], "category_id": null, "name": "kanal", "kind": kind,
                "created_at": "2026-10-01T00:00:00Z"})
        };
        let detail: ServerDetail = serde_json::from_value(serde_json::json!({
            "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [], "members": [],
            "channels": [channel(100, "text"), channel(200, "voice")],
        }))
        .unwrap();
        s.server_details.insert(id(1), detail);
        s.view = View {
            server: Some(id(1)),
            channel: None,
        };
        let keys: Vec<String> = s.desired_topics().iter().map(Topic::key).collect();
        assert!(keys.contains(&Topic::channel(id(1), id(100)).key()));
        assert!(keys.contains(&Topic::channel(id(1), id(200)).key()));
    }

    /// A blocked server stays listed, marked, without anything else of it;
    /// a second block is no news.
    #[test]
    fn a_blocked_server_stays_listed_and_marked() {
        let mut s = State::default();
        let server = |n: u128, name: &str| -> Server {
            serde_json::from_value(serde_json::json!({
                "id": id(n), "name": name, "owner_id": id(9), "icon_url": null,
                "created_at": "2026-10-01T00:00:00Z", "role": "member",
                "permissions": [], "blocked": false, "member_permissions": [],
            }))
            .unwrap()
        };
        s.servers = vec![server(1, "Wohnzimmer"), server(2, "Spieleabend")];
        let blocked = id(1);
        s.view = View {
            server: Some(blocked),
            channel: None,
        };
        s.last_server = Some(blocked);
        s.voice_self.server = Some(blocked);
        s.voice.insert(blocked, HashMap::new());
        assert!(s.mark_server_blocked(blocked));
        let names: Vec<&str> = s.servers.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["Wohnzimmer", "Spieleabend"]);
        assert!(s.servers[0].blocked && !s.servers[1].blocked);
        assert_eq!(s.view, View::default());
        assert_eq!(s.last_server, None);
        assert_eq!(s.voice_self, VoiceSelf::default());
        assert!(!s.voice.contains_key(&blocked));
        assert!(
            !s.desired_topics()
                .iter()
                .any(|t| t.key() == Topic::server(blocked).key())
        );
        assert!(!s.mark_server_blocked(blocked));
        // Not listed (yet): still news.
        assert!(s.mark_server_blocked(id(3)));
        assert_eq!(s.servers.len(), 2);
    }

    fn api(status: u16, code: &str, fields: serde_json::Value) -> ApiError {
        ApiError::Api {
            status,
            code: code.into(),
            message: String::new(),
            fields,
            retry_after: None,
            request_id: None,
            scope: None,
        }
    }

    /// GEL-306: a send the missing connection stopped waits for it, an
    /// answer is final, and a bind whose answer was lost waits only where
    /// the server drops a repeated nonce; elsewhere it stays uncertain.
    #[test]
    fn a_send_without_connection_waits_and_an_answer_is_final() {
        let at = chrono::Utc::now();
        let none = serde_json::Value::Null;
        let lost = ApiError::network(crate::NetworkFault::Interrupted, "connection reset");
        let refused = ApiError::network(crate::NetworkFault::Unreachable, "connection refused");
        for dedupe in [true, false] {
            // Before the bind nothing can be saved.
            assert_eq!(
                SendStatus::after(SendStage::Upload, lost.clone(), dedupe, at),
                SendStatus::Queued
            );
            assert_eq!(
                SendStatus::after(
                    SendStage::Presign,
                    api(503, "internal", none.clone()),
                    dedupe,
                    at
                ),
                SendStatus::Queued
            );
            // No connection came about: the bind never left.
            assert_eq!(
                SendStatus::after(SendStage::Bind, refused.clone(), dedupe, at),
                SendStatus::Queued
            );
            for (status, code) in [
                (403, "forbidden"),
                (422, "validation_failed"),
                (429, "rate_limited"),
                (502, "upstream_unavailable"),
            ] {
                let after =
                    SendStatus::after(SendStage::Bind, api(status, code, none.clone()), dedupe, at);
                assert!(
                    matches!(after, SendStatus::Failed(SendError::Request { .. })),
                    "{status} {code}: {after:?}"
                );
            }
        }
        for error in [
            lost.clone(),
            api(408, "internal", none.clone()),
            api(502, "internal", none.clone()),
            api(503, "internal", none.clone()),
            api(504, "internal", none.clone()),
        ] {
            assert_eq!(
                SendStatus::after(SendStage::Bind, error.clone(), true, at),
                SendStatus::Queued,
                "{error:?}"
            );
            assert_eq!(
                SendStatus::after(SendStage::Bind, error.clone(), false, at),
                SendStatus::Uncertain(error)
            );
        }
        // A server fault at the bind: sending it again is safe only where
        // the server recognises the nonce.
        let fault = api(500, "internal", none);
        assert_eq!(
            SendStatus::after(SendStage::Bind, fault.clone(), false, at),
            SendStatus::Uncertain(fault.clone())
        );
        assert_eq!(
            SendStatus::after(SendStage::Bind, fault.clone(), true, at),
            SendStatus::Failed(SendError::Request { error: fault, at })
        );
    }

    /// GEL-306: what the app keeps across a restart comes back queued (a
    /// bind on its way only where the server recognises the nonce), failed
    /// and uncertain ones as they were, and one with files failed, naming
    /// them, with its text.
    #[test]
    fn a_kept_send_comes_back_queued_or_as_it_was_and_without_its_files() {
        let at = chrono::Utc::now();
        let row = |n: u128, status: SendStatus| PendingMessage {
            nonce: id(n),
            status,
            reply_to: Some(id(50)),
            ..PendingMessage::new(id(100), format!("Nachricht {n}"), at)
        };
        let forbidden = api(403, "forbidden", serde_json::Value::Null);
        let lost = ApiError::network(crate::NetworkFault::Interrupted, "connection reset");
        let mut with_files = row(3, SendStatus::Queued);
        with_files.stage = SendStage::Upload;
        with_files.files = ["a.png", "b.pdf"]
            .map(|name| OutgoingFile {
                filename: name.into(),
                content_type: "application/octet-stream".into(),
                data: std::sync::Arc::new(vec![1, 2, 3]),
                description: None,
            })
            .to_vec();
        let rows = [
            row(1, SendStatus::Queued),
            row(2, SendStatus::Sending),
            with_files,
            row(
                4,
                SendStatus::Failed(SendError::Request {
                    error: forbidden.clone(),
                    at,
                }),
            ),
            row(5, SendStatus::Uncertain(lost.clone())),
        ];
        let kept: Vec<StoredSend> = rows.iter().map(PendingMessage::stored).collect();
        let json = serde_json::to_string(&kept).unwrap();
        let back: Vec<StoredSend> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, kept);
        let restored = |dedupe| -> Vec<PendingMessage> {
            back.iter()
                .cloned()
                .map(|s| PendingMessage::restored(s, dedupe))
                .collect()
        };
        let statuses = |rows: Vec<PendingMessage>| -> Vec<SendStatus> {
            rows.into_iter().map(|p| p.status).collect()
        };
        let files_lost =
            SendStatus::Failed(SendError::FilesLost(vec!["a.png".into(), "b.pdf".into()]));
        let refused = SendStatus::Failed(SendError::Request {
            error: forbidden,
            at,
        });
        assert_eq!(
            statuses(restored(true)),
            [
                SendStatus::Queued,
                SendStatus::Queued,
                files_lost.clone(),
                refused.clone(),
                SendStatus::Uncertain(lost.clone()),
            ]
        );
        let old = restored(false);
        assert!(matches!(old[1].status, SendStatus::Uncertain(_)));
        assert_eq!(old[0].status, SendStatus::Queued);
        assert_eq!(old[2].status, files_lost);
        let again = restored(true);
        assert_eq!(again[2].content, "Nachricht 3");
        assert!(again[2].files.is_empty());
        assert_eq!(
            (again[0].nonce, again[0].reply_to, again[0].channel_id),
            (id(1), Some(id(50)), id(100))
        );
    }

    /// The live echo of my own message settles the queued send it names.
    #[test]
    fn a_live_echo_settles_a_queued_send() {
        let mut c = ChannelMessages::default();
        c.pending.push(PendingMessage {
            nonce: id(77),
            status: SendStatus::Queued,
            ..PendingMessage::new(id(100), "x".into(), chrono::Utc::now())
        });
        let mut echo = message(1, 10, 1);
        echo.nonce = Some(id(77));
        c.upsert(echo);
        assert!(c.pending.is_empty());
    }

    #[test]
    fn a_lost_bind_answer_leaves_the_send_uncertain() {
        let none = serde_json::Value::Null;
        let lost = ApiError::network(crate::NetworkFault::Interrupted, "connection reset");
        assert!(send_uncertain(SendStage::Bind, &lost));
        assert!(send_uncertain(
            SendStage::Bind,
            &api(502, "internal", none.clone())
        ));
        assert!(send_uncertain(
            SendStage::Bind,
            &api(408, "internal", none.clone())
        ));
        // A refusal is an answer: the message was not saved.
        assert!(!send_uncertain(
            SendStage::Bind,
            &api(403, "forbidden", none.clone())
        ));
        // The API asks the GIF service before it saves anything.
        assert!(!send_uncertain(
            SendStage::Bind,
            &api(502, "upstream_unavailable", none.clone())
        ));
        assert!(!send_uncertain(
            SendStage::Bind,
            &api(503, "upstream_quota", none.clone())
        ));
        // Before the bind nothing can be saved yet.
        assert!(!send_uncertain(SendStage::Upload, &lost));
        assert!(!send_uncertain(SendStage::Presign, &lost));
        assert_eq!(
            SendStage::Bind.failed(),
            "Nachricht speichern fehlgeschlagen."
        );

        let mut p = PendingMessage::new(id(100), "x".into(), chrono::Utc::now());
        p.files = vec![
            OutgoingFile {
                filename: "a.txt".into(),
                content_type: "text/plain".into(),
                data: Default::default(),
                description: None,
            };
            3
        ];
        p.stage = SendStage::Upload;
        p.uploaded = vec![id(1)];
        assert_eq!(p.upload_state(0), UploadState::Done);
        assert_eq!(p.upload_state(1), UploadState::Uploading);
        assert_eq!(p.upload_state(2), UploadState::Waiting);
        // Failed on the second file: it stays going up, the third waits.
        p.status = SendStatus::Failed(SendError::Request {
            error: api(500, "internal", none.clone()),
            at: chrono::Utc::now(),
        });
        assert_eq!(p.upload_state(1), UploadState::Uploading);
        assert_eq!(p.upload_state(2), UploadState::Waiting);
        // A retry that uploads again keeps those that arrived before done.
        p.status = SendStatus::Sending;
        p.arrived = 2;
        p.uploaded.clear();
        p.stage = SendStage::Presign;
        assert_eq!(p.upload_state(0), UploadState::Uploading);
        assert_eq!(p.upload_state(1), UploadState::Done);
        assert_eq!(p.upload_state(2), UploadState::Waiting);

        let rejected = api(
            422,
            "validation_failed",
            serde_json::json!({"attachment_ids.1": "mismatch"}),
        );
        assert_eq!(
            rejected_uploads(&rejected),
            Some(vec![(
                Some(1),
                "attachment_ids.1".into(),
                "mismatch".into()
            )])
        );
        let content = api(
            422,
            "validation_failed",
            serde_json::json!({"content": "too_long"}),
        );
        assert_eq!(rejected_uploads(&content), None);
        // The presign's complaint about the file is not a lost upload.
        let too_large = api(
            422,
            "validation_failed",
            serde_json::json!({"size": "too_long"}),
        );
        assert_eq!(rejected_uploads(&too_large), None);
        let wrong_size = api(
            422,
            "validation_failed",
            serde_json::json!({"size": "invalid"}),
        );
        assert_eq!(
            rejected_uploads(&wrong_size),
            Some(vec![(None, "size".into(), "invalid".into())])
        );
    }

    const MINUTE: i64 = 60_000;

    fn live(u: Uuid, c: Uuid) -> VoiceEntry {
        VoiceEntry {
            u,
            c,
            m: false,
            d: false,
            s: true,
            ls: None,
        }
    }

    // liveNotices.test.ts "which starts are new".
    #[test]
    fn a_start_is_new_and_the_same_live_again_is_not() {
        let (srv, lounge, ada) = (id(1), id(2), id(3));
        let mut starts = LiveStarts::default();
        assert!(starts.start(srv, lounge, ada, 0));
        assert!(!starts.start(srv, lounge, ada, 20 * MINUTE));
    }

    #[test]
    fn a_live_from_a_roster_is_no_start_unless_its_event_follows_at_once() {
        let (srv, lounge, ada, bob) = (id(1), id(2), id(3), id(4));
        let mut starts = LiveStarts::default();
        starts.roster(srv, &[live(ada, lounge)], 0);
        // Opened while Ada was live: a start frame for it later is no news.
        assert!(!starts.start(srv, lounge, ada, LIVE_ROSTER_GRACE_MS));
        // The server can send the roster a moment before the start event.
        starts.roster(srv, &[live(bob, lounge)], MINUTE);
        assert!(starts.start(srv, lounge, bob, MINUTE + 300));
    }

    #[test]
    fn a_restart_within_the_cooldown_after_the_end_is_not_new() {
        let (srv, lounge, ada) = (id(1), id(2), id(3));
        let mut starts = LiveStarts::default();
        assert!(starts.start(srv, lounge, ada, 0));
        // Live for half an hour: the cooldown runs from the end.
        starts.end(srv, lounge, ada, 30 * MINUTE);
        assert!(!starts.start(srv, lounge, ada, 39 * MINUTE));
        starts.end(srv, lounge, ada, 39 * MINUTE + 1);
        assert!(starts.start(srv, lounge, ada, 49 * MINUTE + 1));
    }

    #[test]
    fn the_cooldown_holds_when_the_roster_shows_the_restart_first() {
        let (srv, lounge, ada) = (id(1), id(2), id(3));
        let mut starts = LiveStarts::default();
        starts.start(srv, lounge, ada, 0);
        starts.end(srv, lounge, ada, MINUTE);
        starts.roster(srv, &[live(ada, lounge)], 2 * MINUTE);
        assert!(!starts.start(srv, lounge, ada, 2 * MINUTE + 100));
    }

    #[test]
    fn a_live_a_roster_found_gone_starts_no_cooldown_but_keeps_an_earlier_one() {
        let (srv, lounge, ada) = (id(1), id(2), id(3));
        let mut starts = LiveStarts::default();
        starts.start(srv, lounge, ada, 0);
        // Ended while this device was offline: when is not known.
        starts.roster(srv, &[], 3 * 60 * MINUTE);
        assert!(starts.start(srv, lounge, ada, 3 * 60 * MINUTE + 1));
        starts.end(srv, lounge, ada, 4 * 60 * MINUTE);
        starts.roster(srv, &[live(ada, lounge)], 4 * 60 * MINUTE);
        starts.roster(srv, &[], 4 * 60 * MINUTE + 1);
        assert!(!starts.start(srv, lounge, ada, 4 * 60 * MINUTE + 2));
    }

    #[test]
    fn starts_count_per_server_voice_channel_and_person() {
        let (srv, other, lounge, bar, ada, bob) = (id(1), id(9), id(2), id(5), id(3), id(4));
        let mut starts = LiveStarts::default();
        assert!(starts.start(srv, lounge, ada, 0));
        assert!(starts.start(srv, bar, ada, 0));
        assert!(starts.start(srv, lounge, bob, 0));
        assert!(starts.start(other, lounge, ada, 0));
    }

    // "live notices from voice frames": what reaches the queue.
    #[test]
    fn frames_queue_only_new_lives_of_others() {
        let (srv, lounge, bar, ada) = (id(1), id(2), id(5), id(3));
        let mut s = State::default();
        let me = Author {
            id: id(7),
            name: "Ich".into(),
            avatar_url: None,
        };
        s.session = Session::Authenticated(Box::new(
            serde_json::from_value(serde_json::json!({
                "id": me.id, "email": "ich@example.test", "name": "Ich",
                "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
                "locale": "de",
            }))
            .unwrap(),
        ));
        // The open server: its Lives are announced.
        s.view.server = Some(srv);
        let frame = |t, u: Uuid, c: Uuid, replay| SigFrame {
            t,
            s: srv,
            c: Some(c),
            u: Some(u),
            k: Some(TrackKind::S),
            on: None,
            m: None,
            d: None,
            snap: None,
            replay,
            w: None,
        };
        let at = chrono::Utc::now();
        let roster = SigFrame {
            c: None,
            u: None,
            k: None,
            snap: Some(vec![live(ada, lounge)]),
            ..frame(SigKind::R, ada, lounge, false)
        };
        s.live_event(&roster, 0, at);
        s.live_event(&frame(SigKind::P, id(8), bar, true), 0, at);
        s.live_event(
            &frame(SigKind::P, ada, lounge, false),
            LIVE_ROSTER_GRACE_MS,
            at,
        );
        // My own Live is no news either.
        s.live_event(&frame(SigKind::P, me.id, bar, false), MINUTE, at);
        assert!(s.live_started.is_empty());
        s.live_event(&frame(SigKind::P, ada, bar, false), MINUTE, at);
        assert_eq!(s.live_started.len(), 1);
        assert_eq!((s.live_started[0].seq, s.live_started[0].channel), (1, bar));
        // A reconnect's stop and start announce nothing more.
        s.live_event(&frame(SigKind::U, ada, bar, false), 2 * MINUTE, at);
        s.live_event(&frame(SigKind::P, ada, bar, false), 2 * MINUTE + 2_000, at);
        assert_eq!(s.live_started.len(), 1);
        s.live_event(&frame(SigKind::U, ada, bar, false), 3 * MINUTE, at);
        s.live_event(
            &frame(SigKind::P, ada, bar, false),
            3 * MINUTE + LIVE_NOTICE_COOLDOWN_MS,
            at,
        );
        assert_eq!(s.live_started.len(), 2);
        assert_eq!(s.live_started[1].seq, 2);
    }

    /// The app hears the Lives of every listed server, for the rail's
    /// markers (GEL-173). Only those of the open or last server and of the
    /// call's server reach the queue the toast, the system notification and
    /// the cue are made from.
    #[test]
    fn a_live_is_queued_only_on_the_open_or_last_server_and_the_calls() {
        let (open, last, call, other) = (id(1), id(11), id(12), id(13));
        let (lounge, ada) = (id(2), id(3));
        let start = |s: Uuid| SigFrame {
            t: SigKind::P,
            s,
            c: Some(lounge),
            u: Some(ada),
            k: Some(TrackKind::S),
            on: None,
            m: None,
            d: None,
            snap: None,
            replay: false,
            w: None,
        };
        let stop = |s: Uuid| SigFrame {
            t: SigKind::U,
            ..start(s)
        };
        let at = chrono::Utc::now();
        let queued = |s: &State| s.live_started.iter().map(|l| l.server).collect::<Vec<_>>();
        let mut s = State::default();
        s.view.server = Some(open);
        s.last_server = Some(last);

        s.live_event(&start(other), 0, at);
        // The server last open is not the one that counts while one is open.
        s.live_event(&start(last), 0, at);
        assert!(s.live_started.is_empty());
        s.live_event(&start(open), 0, at);
        assert_eq!(queued(&s), [open]);

        // In settings no server is open: the last one's Lives are announced.
        s.view.server = None;
        s.live_event(&start(other), 0, at);
        assert_eq!(queued(&s), [open]);
        s.live_event(&stop(last), MINUTE, at);
        s.live_event(&start(last), MINUTE + LIVE_NOTICE_COOLDOWN_MS, at);
        assert_eq!(queued(&s), [open, last]);

        // And those of the server whose call I am in.
        s.live_event(&start(call), 0, at);
        assert_eq!(queued(&s), [open, last]);
        s.voice_self.server = Some(call);
        s.voice_self.channel = Some(id(5));
        s.live_event(&stop(call), MINUTE, at);
        s.live_event(&start(call), MINUTE + LIVE_NOTICE_COOLDOWN_MS, at);
        assert_eq!(queued(&s), [open, last, call]);

        // A Live heard while its server was quiet is no news once I open
        // that server: it is known, as one a roster showed.
        s.view.server = Some(other);
        s.live_event(&start(other), 2 * MINUTE, at);
        assert_eq!(queued(&s), [open, last, call]);
    }

    #[test]
    fn failed_writes_name_what_did_not_happen() {
        assert_eq!(failure_text("delete:1"), Some("Nachricht nicht gelöscht."));
        assert_eq!(
            failure_text("delete_channel:1"),
            Some("Kanal nicht gelöscht.")
        );
        assert_eq!(failure_text("dm"), Some("Unterhaltung nicht geöffnet."));
        assert_eq!(failure_text("notify_menu"), Some("Nicht gespeichert."));
        assert_eq!(failure_text("read:1"), Some("Nicht als gelesen markiert."));
        assert_eq!(failure_text("notifications"), None);
        // Loads and form-only writes have their own error places.
        assert_eq!(failure_text("server:1"), None);
        assert_eq!(failure_text("login"), None);
        assert_eq!(
            gone_text("react:1"),
            Some("Die Nachricht gibt es nicht mehr.")
        );
        assert_eq!(gone_text("delete:1"), None);
    }

    #[test]
    fn excerpt_matches_the_server() {
        let long = "a ".repeat(80);
        let e = excerpt(&long);
        assert_eq!(e.chars().count(), 101);
        assert!(e.ends_with('…'));
        assert_eq!(excerpt("x\n\ny  z"), "x y z");
        assert_eq!(excerpt("a || b"), "a || b");
    }

    #[test]
    fn typing_text_is_german() {
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(typing_text(&n(&[])), "");
        assert_eq!(typing_text(&n(&["Lena"])), "Lena tippt…");
        assert_eq!(typing_text(&n(&["A", "B"])), "A und B tippen…");
        assert_eq!(
            typing_text(&n(&["A", "B", "C", "D"])),
            "A, B und 2 weitere tippen…"
        );
        let mut s = State::default();
        let now = Instant::now();
        s.apply_typing(id(5), id(6), true, now);
        assert_eq!(s.typing_text(id(5), now), "Jemand tippt…");
        assert!(s.prune_typing(now + TYPING_TTL));
        assert_eq!(s.typing_text(id(5), now), "");
    }

    #[test]
    fn typing_text_in_english() {
        let _english = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::En);
        let n = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(typing_text(&n(&["Lena"])), "Lena is typing…");
        assert_eq!(typing_text(&n(&["A", "B"])), "A and B are typing…");
        assert_eq!(
            typing_text(&n(&["A", "B", "C"])),
            "A, B and 1 other are typing…"
        );
        assert_eq!(
            typing_text(&n(&["A", "B", "C", "D"])),
            "A, B and 2 others are typing…"
        );
        assert_eq!(failure_text("kick:1"), Some("Member not removed."));
        assert_eq!(SendStage::Upload.failed(), "File upload failed.");
    }

    #[test]
    fn presence_snapshot_and_updates() {
        let mut s = State::default();
        let snap = [
            PresenceEntry {
                u: id(1),
                st: PresenceStatus::Online,
            },
            PresenceEntry {
                u: id(2),
                st: PresenceStatus::Offline,
            },
        ];
        s.apply_presence(id(9), None, None, Some(&snap));
        assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Online);
        assert_eq!(s.presence[&id(9)].len(), 1);
        s.apply_presence(id(9), Some(id(1)), Some(PresenceStatus::Idle), None);
        assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Idle);
        s.apply_presence(id(9), Some(id(1)), Some(PresenceStatus::Offline), None);
        assert_eq!(s.presence_of(id(9), id(1)), PresenceStatus::Offline);
    }

    /// GEL-304: the account's own seat in a roster is a call on another
    /// device, unless it is the channel this device's call is in; others'
    /// seats are not, and signed out there is none.
    #[test]
    fn a_seat_elsewhere_is_the_own_one_outside_this_call() {
        let (home, club, sofa, kino, bar, me, ada) =
            (id(1), id(2), id(3), id(4), id(5), id(7), id(8));
        let seat = |channel_id| VoiceOccupant {
            channel_id,
            muted: false,
            deafened: false,
        };
        let mut s = State::default();
        s.voice.insert(home, [(me, seat(sofa))].into());
        assert_eq!(s.seat_elsewhere(None), None, "signed out");
        s.session = Session::Authenticated(Box::new(
            serde_json::from_value(serde_json::json!({
                "id": me, "email": "ich@example.test", "name": "Ich",
                "email_verified": true, "created_at": "2026-10-01T00:00:00Z",
                "locale": "de",
            }))
            .unwrap(),
        ));
        // Not in a call here: any own seat is elsewhere.
        assert_eq!(s.seat_elsewhere(None), Some((home, sofa)));
        // In that very channel here: the seat is this device's.
        assert_eq!(s.seat_elsewhere(Some((home, sofa))), None);
        // Here in another channel, or on another server: elsewhere.
        assert_eq!(s.seat_elsewhere(Some((home, kino))), Some((home, sofa)));
        assert_eq!(s.seat_elsewhere(Some((club, sofa))), Some((home, sofa)));
        // This device's seat on one server, the other device's on another.
        s.voice
            .insert(club, [(me, seat(bar)), (ada, seat(kino))].into());
        assert_eq!(s.seat_elsewhere(Some((home, sofa))), Some((club, bar)));
        // Someone else's seat is no call of mine.
        s.voice.insert(club, [(ada, seat(bar))].into());
        assert_eq!(s.seat_elsewhere(Some((home, sofa))), None);
        s.voice.clear();
        assert_eq!(s.seat_elsewhere(None), None);
    }

    #[test]
    fn voice_roster_follows_sig() {
        let mut s = State::default();
        let (srv, a, b, u) = (id(1), id(2), id(3), id(4));
        let sig = |t, c: Option<Uuid>| SigFrame {
            t,
            s: srv,
            c,
            u: Some(u),
            k: None,
            on: None,
            m: None,
            d: None,
            snap: None,
            replay: false,
            w: None,
        };
        s.apply_sig(&SigFrame {
            snap: Some(vec![VoiceEntry {
                u,
                c: a,
                m: true,
                d: false,
                s: true,
                ls: None,
            }]),
            u: None,
            ..sig(SigKind::R, None)
        });
        assert!(s.voice_occupants(srv, a)[0].1.muted);
        assert!(s.is_live(srv, a, u));
        s.apply_sig(&sig(SigKind::J, Some(b)));
        assert!(s.voice_occupants(srv, a).is_empty());
        assert!(s.voice_occupants(srv, b)[0].1.muted);
        s.apply_sig(&SigFrame {
            on: Some(true),
            ..sig(SigKind::D, Some(b))
        });
        let o = s.voice_occupants(srv, b)[0].1;
        assert!(o.deafened && o.muted);
        // A leave of the old room only drops the Live there.
        s.apply_sig(&sig(SigKind::L, Some(a)));
        assert!(!s.is_live(srv, a, u));
        assert_eq!(s.voice_occupants(srv, b).len(), 1);
        s.apply_sig(&sig(SigKind::L, Some(b)));
        assert!(s.voice_occupants(srv, b).is_empty());
    }

    /// GEL-109: a snapshot (a reconnect, a subscribe) keeps the order people
    /// went live in, not its own order by user id.
    #[test]
    fn a_snapshot_keeps_the_order_lives_began_in() {
        let mut s = State::default();
        let (srv, room) = (id(1), id(2));
        let entry = |u, ls| VoiceEntry {
            u,
            c: room,
            m: false,
            d: false,
            s: true,
            ls,
        };
        let snap = |entries| SigFrame {
            t: SigKind::R,
            s: srv,
            c: None,
            u: None,
            k: None,
            on: None,
            m: None,
            d: None,
            snap: Some(entries),
            replay: false,
            w: None,
        };
        // id(9) went live first, id(5) after.
        s.apply_sig(&snap(vec![
            entry(id(5), Some(2_000)),
            VoiceEntry {
                s: false,
                ..entry(id(7), None)
            },
            entry(id(9), Some(1_000)),
        ]));
        assert_eq!(s.live[&srv][&room], vec![id(9), id(5)]);
        // A Live that starts now goes behind them, and the next snapshot
        // keeps it there.
        s.apply_sig(&SigFrame {
            t: SigKind::P,
            c: Some(room),
            u: Some(id(4)),
            k: Some(TrackKind::S),
            snap: None,
            ..snap(vec![])
        });
        assert_eq!(s.live[&srv][&room], vec![id(9), id(5), id(4)]);
        s.apply_sig(&snap(vec![
            entry(id(4), Some(3_000)),
            entry(id(5), Some(2_000)),
            entry(id(9), Some(1_000)),
        ]));
        assert_eq!(s.live[&srv][&room], vec![id(9), id(5), id(4)]);
    }

    #[test]
    fn watches_follow_sig_and_split_the_room() {
        let mut s = State::default();
        let (srv, room, other) = (id(1), id(2), id(3));
        let (owner, ada, bea, cid) = (id(10), id(11), id(12), id(13));
        let sig = |t, u: Uuid, c: Uuid| SigFrame {
            t,
            s: srv,
            c: Some(c),
            u: Some(u),
            k: None,
            on: None,
            m: None,
            d: None,
            snap: None,
            replay: false,
            w: None,
        };
        let watch = |u: Uuid, c: Uuid, owners: Vec<Uuid>| SigFrame {
            w: Some(owners),
            ..sig(SigKind::W, u, c)
        };
        for u in [owner, ada, bea, cid] {
            s.apply_sig(&sig(SigKind::J, u, room));
        }
        assert_eq!(
            s.watchers_of(srv, room, owner),
            (vec![], vec![ada, bea, cid])
        );
        s.apply_sig(&watch(ada, room, vec![owner]));
        s.apply_sig(&watch(bea, room, vec![cid, owner]));
        assert_eq!(s.watchers_of(srv, room, owner), (vec![ada, bea], vec![cid]));
        // The owner is never in either list.
        assert_eq!(s.watchers_of(srv, room, cid), (vec![bea], vec![owner, ada]));
        // Each frame is the full set.
        s.apply_sig(&watch(bea, room, vec![]));
        assert_eq!(s.watchers_of(srv, room, owner).0, vec![ada]);
        // A frame without the set reads as watching nothing.
        s.apply_sig(&sig(SigKind::W, ada, room));
        assert!(s.watchers_of(srv, room, owner).0.is_empty());
        s.apply_sig(&watch(ada, room, vec![owner]));
        s.apply_sig(&watch(bea, room, vec![owner]));
        // A leave of another room keeps the watches here.
        s.apply_sig(&sig(SigKind::L, ada, other));
        assert_eq!(s.watchers_of(srv, room, owner).0, vec![ada, bea]);
        s.apply_sig(&sig(SigKind::L, ada, room));
        assert_eq!(s.watchers_of(srv, room, owner), (vec![bea], vec![cid]));
        assert!(!s.watches[&srv][&room].contains_key(&ada));
        // A snapshot keeps the watches of those still in a call.
        let entry = |u| VoiceEntry {
            u,
            c: room,
            m: false,
            d: false,
            s: u == owner,
            ls: None,
        };
        s.apply_sig(&watch(cid, room, vec![owner]));
        s.apply_sig(&SigFrame {
            snap: Some(vec![entry(owner), entry(bea)]),
            c: None,
            u: None,
            ..sig(SigKind::R, owner, room)
        });
        assert_eq!(s.watchers_of(srv, room, owner), (vec![bea], vec![]));
        assert!(!s.watches[&srv][&room].contains_key(&cid));
        s.forget_server(srv);
        assert!(s.watches.is_empty());
    }

    #[test]
    fn badges_follow_the_web_rules() {
        let now = chrono::Utc::now();
        let row = |channel: u128, server: Option<Uuid>, unread, mentions| ReadState {
            channel_id: id(channel),
            server_id: server,
            read_message_id: None,
            read_at: None,
            read_order: None,
            membership_at: now,
            latest_order: None,
            unread_count: unread,
            mention_count: mentions,
            level: NotificationLevel::All,
            muted: false,
            muted_until: None,
        };
        let mut s = State::default();
        s.apply_read_states(vec![
            row(1, Some(id(50)), 3, 0),
            row(2, Some(id(50)), 1, 1),
            row(3, None, 2, 0),
        ]);
        assert_eq!(
            s.channel_badge(id(1), now),
            Badge {
                count: 0,
                dot: true
            }
        );
        assert_eq!(
            s.server_badge(id(50), now),
            Badge {
                count: 1,
                dot: true
            }
        );
        assert_eq!(
            s.dms_badge(now, &[]),
            Badge {
                count: 2,
                dot: true
            }
        );
        assert_eq!(s.dms_badge(now, &[id(3)]), Badge::default());
        s.view.channel = Some(id(3));
        assert_eq!(s.dms_badge(now, &[]), Badge::default());
    }

    #[test]
    fn only_mentions_stays_out_of_the_tray_without_a_mention() {
        let now = chrono::Utc::now();
        let row = |channel: u128, server: Option<Uuid>, mentions| ReadState {
            channel_id: id(channel),
            server_id: server,
            read_message_id: None,
            read_at: None,
            read_order: None,
            membership_at: now,
            latest_order: None,
            unread_count: 3,
            mention_count: mentions,
            level: NotificationLevel::Mentions,
            muted: false,
            muted_until: None,
        };
        let mut s = State::default();
        s.apply_read_states(vec![row(1, Some(id(50)), 0)]);
        // Bold in the list, nothing outside.
        assert_eq!(
            s.channel_badge(id(1), now),
            Badge {
                count: 0,
                dot: true
            }
        );
        assert_eq!(s.outside_badge(None, now), Badge::default());
        s.apply_read_states(vec![row(2, Some(id(50)), 1)]);
        assert_eq!(
            s.outside_badge(None, now),
            Badge {
                count: 1,
                dot: false
            }
        );
        // A DM on only mentions still counts every message.
        s.apply_read_states(vec![row(3, None, 0)]);
        assert_eq!(
            s.outside_badge(None, now),
            Badge {
                count: 4,
                dot: false
            }
        );
    }

    #[test]
    fn a_muted_dm_counts_its_mentions() {
        let now = chrono::Utc::now();
        let row = |mentions, level| ReadState {
            channel_id: id(3),
            server_id: None,
            read_message_id: None,
            read_at: None,
            read_order: None,
            membership_at: now,
            latest_order: None,
            unread_count: 4,
            mention_count: mentions,
            level,
            muted: true,
            muted_until: None,
        };
        let mut s = State::default();
        s.apply_read_states(vec![row(1, NotificationLevel::All)]);
        assert_eq!(
            s.channel_badge(id(3), now),
            Badge {
                count: 1,
                dot: false
            }
        );
        s.read.clear();
        s.apply_read_states(vec![row(0, NotificationLevel::All)]);
        assert_eq!(s.channel_badge(id(3), now), Badge::default());
        s.read.clear();
        s.apply_read_states(vec![row(1, NotificationLevel::None)]);
        assert_eq!(s.channel_badge(id(3), now), Badge::default());
    }

    #[test]
    fn the_rail_shows_unread_dms_newest_first() {
        let now = chrono::Utc::now();
        let row = |channel: u128, unread, latest: Option<i64>| ReadState {
            channel_id: id(channel),
            server_id: None,
            read_message_id: None,
            read_at: None,
            read_order: None,
            membership_at: now,
            latest_order: latest,
            unread_count: unread,
            mention_count: 0,
            level: NotificationLevel::All,
            muted: false,
            muted_until: None,
        };
        let dm = |channel: u128| DirectMessage {
            id: id(channel),
            kind: ChannelKind::Dm,
            created_at: now,
            peer: Peer {
                id: id(channel + 100),
                name: format!("peer {channel}"),
                avatar_url: None,
            },
            request: None,
            blocked: false,
        };
        let mut s = State {
            dms: (1..=7).map(dm).collect(),
            ..State::default()
        };
        let mut muted = row(5, 4, Some(50));
        muted.muted = true;
        let mut nothing = row(6, 4, Some(60));
        nothing.level = NotificationLevel::None;
        s.apply_read_states(vec![
            row(1, 2, Some(10)),
            row(2, 0, Some(40)),
            row(3, 1, Some(30)),
            row(4, 3, None),
            muted,
            nothing,
            row(7, 1, None),
            // A message request: not listed, not on the rail.
            row(8, 9, Some(90)),
        ]);
        let ids = |s: &State, max| {
            s.rail_dms(now, max)
                .into_iter()
                .map(|(dm, count)| (dm.id, count))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&s, 5),
            vec![(id(3), 1), (id(1), 2), (id(4), 3), (id(7), 1)]
        );
        assert_eq!(ids(&s, 2), vec![(id(3), 1), (id(1), 2)]);
        // The one being read leaves the rail.
        s.view.channel = Some(id(3));
        assert_eq!(ids(&s, 2), vec![(id(1), 2), (id(4), 3)]);
    }

    #[test]
    fn read_rows_apply_by_position_not_arrival() {
        let now = chrono::Utc::now();
        let row = |channel: u128, read: i64, latest: i64, unread| ReadState {
            channel_id: id(channel),
            server_id: None,
            read_message_id: None,
            read_at: None,
            read_order: Some(read),
            membership_at: now,
            latest_order: Some(latest),
            unread_count: unread,
            mention_count: 0,
            level: NotificationLevel::All,
            muted: false,
            muted_until: None,
        };
        let mut s = State::default();
        s.replace_read_states(vec![row(1, 3, 10, 7), row(2, 1, 1, 0)]);
        // Marked read up to 10, then a list asked for before that answers.
        s.apply_read_states(vec![row(1, 10, 10, 0)]);
        s.replace_read_states(vec![row(1, 3, 10, 7)]);
        assert_eq!(s.read[&id(1)].unread_count, 0);
        // A newer message is taken; a conversation the list lacks is gone.
        s.replace_read_states(vec![row(1, 10, 11, 1)]);
        assert_eq!(s.read[&id(1)].unread_count, 1);
        assert!(!s.read.contains_key(&id(2)));
    }

    #[test]
    fn collation_ignores_case_and_umlauts() {
        let mut names = vec!["Zoe", "ärger", "Anna", "bob"];
        names.sort_by_cached_key(|n| collation_key(n));
        assert_eq!(names, vec!["Anna", "ärger", "bob", "Zoe"]);
    }

    /// A state with Lena signed in (id 5) and one loaded server (id 1,
    /// owner id 9) with a text channel (100), Jonas (id 1) and Kai (id 3)
    /// as members, and a history of both.
    fn workspace() -> State {
        let mut s = State::default();
        let mut me: User = serde_json::from_str(include_str!("../tests/fixtures/me.json")).unwrap();
        me.id = id(5);
        s.session = Session::Authenticated(Box::new(me));
        let member = |n: u128, name: &str| {
            serde_json::json!({"user_id": id(n), "name": name, "avatar_url": null,
                "role_ids": [], "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member"})
        };
        let detail: ServerDetail = serde_json::from_value(serde_json::json!({
            "id": id(1), "name": "Wohnzimmer", "owner_id": id(9), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [],
            "channels": [{"id": id(100), "server_id": id(1), "limited": false, "role_ids": [], "category_id": null,
                "name": "allgemein", "kind": "text", "created_at": "2026-10-01T00:00:00Z"}],
            "members": [member(1, "Jonas"), member(3, "Kai"), member(5, "Lena")],
        }))
        .unwrap();
        s.servers.push(detail.server.clone());
        s.server_details.insert(id(1), detail);
        let history = s.channel_mut(id(100));
        history.loaded = true;
        history.upsert(message(1, 10, 1));
        let mut kai = message(2, 20, 1);
        kai.author.id = id(3);
        history.upsert(kai);
        let mut reply = message(3, 30, 1);
        reply.reply = Some(Reply {
            id: id(1),
            deleted: false,
            author: None,
            excerpt: Some("m1".into()),
            has_attachment: false,
            has_gif: false,
        });
        reply.author.id = id(3);
        history.upsert(reply);
        s
    }

    fn server_event(t: EventKind, user: Option<Uuid>, d: serde_json::Value) -> EventFrame {
        EventFrame {
            t,
            s: id(1),
            c: None,
            n: 1,
            ep: None,
            i: user,
            d: Some(d),
            r: None,
        }
    }

    /// `k: "x"` (`applyAccountDeleted`): the member leaves the list and
    /// their messages leave the histories; replies to them read as deleted.
    #[test]
    fn a_deleted_account_takes_its_messages_along() {
        let mut s = workspace();
        s.apply_presence(id(1), Some(id(1)), Some(PresenceStatus::Online), None);
        let gone = s.apply_event(&server_event(
            EventKind::D,
            Some(id(1)),
            serde_json::json!({"k": "x"}),
        ));
        assert_eq!(gone, None);
        let members: Vec<Uuid> = s.server_details[&id(1)]
            .members
            .iter()
            .map(|m| m.user_id)
            .collect();
        assert_eq!(members, [id(3), id(5)]);
        assert!(!s.presence[&id(1)].contains_key(&id(1)));
        let history = &s.channels[&id(100)];
        let ids: Vec<Uuid> = history.messages.iter().map(|m| m.id).collect();
        assert_eq!(ids, [id(2), id(3)]);
        assert!(history.get(id(3)).unwrap().reply.as_ref().unwrap().deleted);
        // A kick leaves the messages.
        s.apply_event(&server_event(
            EventKind::D,
            Some(id(3)),
            serde_json::json!({"k": "k"}),
        ));
        assert_eq!(s.channels[&id(100)].messages.len(), 2);
    }

    /// The own deletion is no removal: the session ends anyway.
    #[test]
    fn the_own_deleted_account_leaves_nothing() {
        let mut s = workspace();
        let me = server_event(EventKind::D, Some(id(5)), serde_json::json!({"k": "x"}));
        assert_eq!(s.apply_event(&me), None);
        assert_eq!(s.server_details[&id(1)].members.len(), 3);
        // A ban of the own account still is one.
        let banned = server_event(EventKind::D, Some(id(5)), serde_json::json!({"k": "b"}));
        assert_eq!(s.apply_event(&banned), Some((id(1), true)));
    }

    /// `k: "o"`: the list entry and the detail name the new owner.
    #[test]
    fn an_ownership_move_names_the_new_owner() {
        let mut s = workspace();
        let moved = server_event(
            EventKind::E,
            None,
            serde_json::json!({"k": "o", "owner_id": id(5)}),
        );
        assert_eq!(moved.kind(), Some("o"));
        assert_eq!(s.apply_event(&moved), None);
        assert_eq!(s.servers[0].owner_id, id(5));
        assert_eq!(s.server_details[&id(1)].server.owner_id, id(5));
        // Without a readable owner nothing changes.
        s.apply_event(&server_event(
            EventKind::E,
            None,
            serde_json::json!({"k": "o"}),
        ));
        assert_eq!(s.servers[0].owner_id, id(5));
    }

    /// `t: "c"`, `k: "j"` (#621): a new member enters the list once, not
    /// the own account, and not from a row that is not the event's.
    #[test]
    fn a_join_adds_the_member_once() {
        let mut s = workspace();
        let row = |n: u128, name: &str| {
            serde_json::json!({"k": "j", "member": {"user_id": id(n), "name": name,
                "avatar_url": null, "joined_at": "2026-11-17T10:00:00Z",
                "status_text": "neu hier", "accent_color": null,
                "avatar_decoration": null, "role": "member", "role_ids": []}})
        };
        let names = |s: &State| -> Vec<String> {
            s.server_details[&id(1)]
                .members
                .iter()
                .map(|m| m.name.clone())
                .collect()
        };
        assert_eq!(
            s.apply_event(&server_event(EventKind::C, Some(id(7)), row(7, "Tom"))),
            None
        );
        assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Tom"]);
        assert_eq!(
            s.server_details[&id(1)].members[3].status_text.as_deref(),
            Some("neu hier")
        );
        // A replay updates the row.
        s.apply_event(&server_event(EventKind::C, Some(id(7)), row(7, "Thomas")));
        assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Thomas"]);
        // The own account, a row that is not the event's, a broken row.
        s.apply_event(&server_event(EventKind::C, Some(id(5)), row(5, "Lena 2")));
        s.apply_event(&server_event(EventKind::C, Some(id(8)), row(9, "Eve")));
        s.apply_event(&server_event(
            EventKind::C,
            Some(id(8)),
            serde_json::json!({"k": "j", "member": {"user_id": id(8)}}),
        ));
        assert_eq!(names(&s), ["Jonas", "Kai", "Lena", "Thomas"]);
    }

    /// `t: "c"`, `k: "l"` (GEL-22): someone who left drops out of the list
    /// and the presence map; the own leave is no removal and changes
    /// nothing.
    #[test]
    fn a_leave_drops_the_member_and_is_no_removal() {
        let mut s = workspace();
        let left = || serde_json::json!({"k": "l"});
        let names = |s: &State| -> Vec<String> {
            s.server_details[&id(1)]
                .members
                .iter()
                .map(|m| m.name.clone())
                .collect()
        };
        let kai = id(3);
        s.presence
            .entry(id(1))
            .or_default()
            .insert(kai, PresenceStatus::Idle);
        assert_eq!(
            s.apply_event(&server_event(EventKind::C, Some(kai), left())),
            None
        );
        assert_eq!(names(&s), ["Jonas", "Lena"]);
        assert!(!s.presence[&id(1)].contains_key(&kai));
        // A replay changes nothing.
        s.apply_event(&server_event(EventKind::C, Some(kai), left()));
        assert_eq!(names(&s), ["Jonas", "Lena"]);
        // The own account: no removal, the server stays.
        let me = s.me().unwrap().id;
        assert_eq!(
            s.apply_event(&server_event(EventKind::C, Some(me), left())),
            None
        );
        assert_eq!(names(&s), ["Jonas", "Lena"]);
        assert!(s.server_details.contains_key(&id(1)));
    }

    /// `k: "m"` (GEL-278): a member's new profile reaches their member row
    /// (role, roles and join date kept), their messages and the replies
    /// quoting them, the DM with them, and their full card is read again.
    /// Nobody else changes, a second copy of the update changes nothing,
    /// and one that does not read as a profile is left alone.
    #[test]
    fn a_changed_profile_reaches_every_copy_of_the_person() {
        let mut s = workspace();
        let jonas = id(1);
        let kai = id(3);
        let detail = s.server_details.get_mut(&id(1)).unwrap();
        detail.members[0].role_ids = vec![id(50)];
        detail.members[0].role = Role::Owner;
        let history = s.channels.get_mut(&id(100)).unwrap();
        history.messages[2].reply.as_mut().unwrap().author = Some(ReplyAuthor {
            id: jonas,
            name: "Jonas".into(),
        });
        let dm = |n: u128, peer: Uuid, name: &str| -> DirectMessage {
            serde_json::from_value(serde_json::json!({
                "id": id(n), "kind": "dm", "created_at": "2026-10-01T00:00:00Z",
                "peer": {"id": peer, "name": name, "avatar_url": null},
            }))
            .unwrap()
        };
        s.dms = vec![dm(200, jonas, "Jonas"), dm(201, kai, "Kai")];
        s.dm_requests = Some(vec![dm(202, jonas, "Jonas")]);
        let card = |user: Uuid, name: &str| -> PublicProfile {
            serde_json::from_value(serde_json::json!({
                "id": user, "name": name, "avatar_url": null,
                "created_at": "2026-10-01T00:00:00Z", "bio": "alt", "pronouns": null,
                "status_text": null, "accent_color": null, "banner_color": null,
                "banner_url": null, "avatar_decoration": null,
            }))
            .unwrap()
        };
        s.profiles.insert(jonas, card(jonas, "Jonas"));
        s.profiles.insert(kai, card(kai, "Kai"));
        let changed = server_event(
            EventKind::E,
            Some(jonas),
            serde_json::json!({"k": "m", "profile": {
                "user_id": jonas, "name": "Jonas B.", "avatar_url": "/a/jonas.png",
                "status_text": "unterwegs", "accent_color": "#336699",
                "avatar_decoration": "sterne"}}),
        );
        assert_eq!(s.apply_event(&changed), None);

        let members = &s.server_details[&id(1)].members;
        let row = &members[0];
        assert_eq!(row.name, "Jonas B.");
        assert_eq!(row.avatar_url.as_deref(), Some("/a/jonas.png"));
        assert_eq!(row.status_text.as_deref(), Some("unterwegs"));
        assert_eq!(row.accent_color.as_deref(), Some("#336699"));
        assert_eq!(row.avatar_decoration.as_deref(), Some("sterne"));
        assert_eq!(row.role, Role::Owner);
        assert_eq!(row.role_ids, [id(50)]);
        assert_eq!(row.joined_at.to_rfc3339(), "2026-10-01T00:00:00+00:00");
        assert_eq!(members[1].name, "Kai");
        let messages = &s.channels[&id(100)].messages;
        assert_eq!(messages[0].author.name, "Jonas B.");
        assert_eq!(
            messages[0].author.avatar_url.as_deref(),
            Some("/a/jonas.png")
        );
        assert_eq!(messages[1].author.name, "Jonas");
        assert_eq!(messages[1].author.id, kai);
        let quoted = messages[2].reply.as_ref().unwrap().author.as_ref().unwrap();
        assert_eq!(quoted.name, "Jonas B.");
        assert_eq!(s.dms[0].peer.name, "Jonas B.");
        assert_eq!(s.dms[0].peer.avatar_url.as_deref(), Some("/a/jonas.png"));
        assert_eq!(s.dms[1].peer.name, "Kai");
        assert_eq!(s.dm(id(202)).unwrap().peer.name, "Jonas B.");
        assert!(!s.profiles.contains_key(&jonas));
        assert!(s.profiles.contains_key(&kai));

        // The same update from another server or from `pf`.
        let before = (
            s.server_details[&id(1)].members.clone(),
            s.channels[&id(100)].messages.clone(),
            s.dms.clone(),
        );
        s.apply_event(&changed);
        let after = (
            s.server_details[&id(1)].members.clone(),
            s.channels[&id(100)].messages.clone(),
            s.dms.clone(),
        );
        assert_eq!(before, after);

        // A profile that does not read changes nobody.
        s.apply_event(&server_event(
            EventKind::E,
            Some(kai),
            serde_json::json!({"k": "m", "profile": {"user_id": kai, "avatar_url": "/x.png"}}),
        ));
        assert_eq!(s.server_details[&id(1)].members[1].name, "Kai");
        assert_eq!(s.server_details[&id(1)].members[1].avatar_url, None);
    }

    /// `k: "a"` with `channel_deleted` (GEL-278): the channel leaves the
    /// server's detail at once; without it the detail waits for the
    /// refetch.
    #[test]
    fn a_deleted_channel_leaves_the_detail_at_once() {
        let mut s = workspace();
        let channels = |s: &State| s.server_details[&id(1)].channels.len();
        s.apply_event(&server_event(
            EventKind::E,
            None,
            serde_json::json!({"k": "a"}),
        ));
        assert_eq!(channels(&s), 1);
        let deleted = server_event(
            EventKind::E,
            None,
            serde_json::json!({"k": "a", "channel_deleted": id(100)}),
        );
        assert_eq!(deleted.deleted_channel(), Some(id(100)));
        assert_eq!(s.apply_event(&deleted), None);
        assert_eq!(channels(&s), 0);
    }
}
