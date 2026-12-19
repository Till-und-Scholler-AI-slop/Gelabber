use crate::http::ApiError;
use crate::models::{NewMessage, PickedGif, ReplyAuthor, ReplyTo, Timestamp};
use gelabber_i18n::chat;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A send the server has not confirmed yet (the web's `tmp:<nonce>` row).
#[derive(Clone, Debug, PartialEq)]
pub struct PendingMessage {
    pub nonce: Uuid,
    pub channel_id: Uuid,
    pub content: String,
    pub reply: Option<ReplyTo>,
    pub gif: Option<PickedGif>,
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
    /// How much of the file going up has left, in whole percents.
    pub percent: u8,
    /// How often an upload broke off since the user last sent it, while the
    /// gateway was open (GEL-307).
    pub breaks: u8,
}

impl PendingMessage {
    pub fn new(channel_id: Uuid, content: String, created_at: Timestamp) -> Self {
        Self {
            nonce: Uuid::new_v4(),
            channel_id,
            content,
            reply: None,
            gif: None,
            files: Vec::new(),
            created_at,
            status: SendStatus::Sending,
            stage: SendStage::Bind,
            uploaded: Vec::new(),
            arrived: 0,
            percent: 0,
            breaks: 0,
        }
    }

    /// What its request says, with its files' ids and without its nonce.
    pub(crate) fn body(&self, ids: Vec<Uuid>) -> NewMessage {
        let attachment_descriptions = self
            .files
            .iter()
            .zip(&ids)
            .filter_map(|(file, id)| {
                let text = file.description.as_deref()?.trim();
                (!text.is_empty()).then(|| (*id, text.to_owned()))
            })
            .collect();
        let attachment_spoilers = self
            .files
            .iter()
            .zip(&ids)
            .filter(|(file, _)| file.spoiler)
            .map(|(_, id)| (*id, true))
            .collect();
        NewMessage {
            content: self.content.clone(),
            attachment_ids: self.gif.is_none().then_some(ids),
            attachment_descriptions,
            attachment_spoilers,
            gif: self.gif.as_ref().map(|g| g.pick.clone()),
            reply_to: self.reply.as_ref().map(|r| r.id),
            reply_mention: self.reply.as_ref().map(|r| r.mention),
            nonce: None,
            poll: None,
        }
    }

    /// [`crate::Message::text_editable`] once it is sent.
    pub fn text_editable(&self) -> bool {
        let voice = self.files.first().is_some_and(|f| f.voice.is_some());
        !voice && (self.gif.is_none() || !self.content.is_empty())
    }

    /// Files are still missing on the server and it goes by itself: "Abbrechen"
    /// stops it ([`crate::Client::stop_upload`]).
    pub fn uploading(&self) -> bool {
        !self.stopped() && self.gif.is_none() && self.uploaded.len() < self.files.len()
    }

    /// File `index` (`attachment.upload`): arrived, going up now, or
    /// waiting for the ones before it or, queued, for the next try. A
    /// failure keeps the marks where it stopped, as the web does: the file
    /// it failed on still goes up.
    pub fn upload_state(&self, index: usize) -> UploadState {
        if index == self.uploaded.len() && self.stage != SendStage::Bind {
            if self.status == SendStatus::Queued {
                return UploadState::Waiting;
            }
            UploadState::Uploading {
                percent: self.percent,
            }
        } else if index < self.uploaded.len().max(self.arrived) {
            UploadState::Done
        } else {
            UploadState::Waiting
        }
    }

    /// It stopped and waits for the user: failed, not on its way and not
    /// waiting for the connection ("N nicht gesendet").
    pub fn stopped(&self) -> bool {
        matches!(self.status, SendStatus::Failed(_))
    }

    /// What the app keeps of it across a restart.
    pub fn stored(&self) -> StoredSend {
        StoredSend {
            nonce: self.nonce,
            channel_id: self.channel_id,
            content: self.content.clone(),
            reply_to: self.reply.as_ref().map(|r| r.id),
            reply_mention: self.reply.as_ref().is_none_or(|r| r.mention),
            reply_author: self.reply.as_ref().map(|r| r.author.clone()),
            gif: self.gif.clone(),
            created_at: self.created_at,
            stage: self.stage,
            status: self.status.clone(),
            files: self.files.iter().map(OutgoingFile::shown_name).collect(),
        }
    }

    /// The row a stored send comes back as after a restart. One that was
    /// on its way goes again with its nonce, which the server answers with
    /// the message it saved, should it have saved it.
    pub fn restored(stored: StoredSend) -> Self {
        let status = match stored.status {
            // The files' bytes are gone: it never goes by itself, and
            // sending it again would leave them out.
            SendStatus::Sending | SendStatus::Queued | SendStatus::Failed(_)
                if !stored.files.is_empty() =>
            {
                SendStatus::Failed(SendError::FilesLost(stored.files))
            }
            SendStatus::Sending | SendStatus::Queued => SendStatus::Queued,
            kept => kept,
        };
        Self {
            nonce: stored.nonce,
            channel_id: stored.channel_id,
            content: stored.content,
            reply: stored.reply_to.map(|id| ReplyTo {
                id,
                mention: stored.reply_mention,
                author: stored.reply_author.unwrap_or_default(),
            }),
            gif: stored.gif,
            files: Vec::new(),
            created_at: stored.created_at,
            status,
            stage: stored.stage,
            uploaded: Vec::new(),
            arrived: 0,
            percent: 0,
            breaks: 0,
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
}

impl SendStatus {
    /// Where a send that stopped with `error` stands, at `at`. One whose
    /// answer the missing connection kept away waits for it, a bind too:
    /// the server answers its nonce again with the message it saved.
    pub fn after(error: ApiError, at: Timestamp) -> Self {
        if connection_lost(&error) {
            Self::Queued
        } else {
            Self::Failed(SendError::Request { error, at })
        }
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
    /// "Abbrechen" while its files went up, and the composer had no room
    /// for them.
    Stopped,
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
    /// The reply mentions the original's author (GEL-228); a send stored
    /// before reads as one that does, as the server takes a missing one.
    #[serde(default = "mentions")]
    pub reply_mention: bool,
    /// Whom the reply answers; none in a send stored before v0.23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_author: Option<ReplyAuthor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gif: Option<PickedGif>,
    pub created_at: Timestamp,
    #[serde(default)]
    pub stage: SendStage,
    pub status: SendStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
}

fn mentions() -> bool {
    true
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

/// One file of a pending send (`upload: "waiting" | "uploading" | "done"`,
/// `progress`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadState {
    Waiting,
    Uploading { percent: u8 },
    Done,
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
    /// The file is a voice message (GEL-309).
    pub voice: Option<crate::Voice>,
    /// The file is covered until a reader reveals it (GEL-112).
    pub spoiler: bool,
}
