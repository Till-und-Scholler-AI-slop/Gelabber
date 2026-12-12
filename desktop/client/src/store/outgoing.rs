use crate::http::ApiError;
use crate::models::{GifPick, Timestamp};
use gelabber_i18n::chat;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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

/// A file to attach; kept with the pending row so a retry can send it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutgoingFile {
    pub filename: String,
    pub content_type: String,
    pub data: std::sync::Arc<Vec<u8>>,
    /// The picture's alt text (#575), written before sending.
    pub description: Option<String>,
}
