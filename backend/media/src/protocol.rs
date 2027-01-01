//! Own mediasoup control protocol. No product SDP or ICE-candidate messages.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// API, media and web ship together: a join of any other version gets
/// `update_required` before its ticket is consumed.
pub const MEDIA_PROTOCOL_VERSION: u8 = 4;
// One announcement plus latest state/layers per allowed consumer, with RPC headroom.
pub const OUTBOUND_CAPACITY: usize = 3 * 1024 + 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    #[serde(rename = "a")]
    Mic,
    #[serde(rename = "v")]
    Camera,
    #[serde(rename = "s")]
    Screen,
    #[serde(rename = "sa")]
    ScreenAudio,
}
impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mic => "a",
            Self::Camera => "v",
            Self::Screen => "s",
            Self::ScreenAudio => "sa",
        }
    }
    pub fn is_video(self) -> bool {
        matches!(self, Self::Camera | Self::Screen)
    }
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::ScreenAudio => Some(Self::Screen),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WatchKind {
    /// A Live: received only while watched.
    #[serde(rename = "s")]
    Screen,
    /// A camera: received unless hidden (GEL-180).
    #[serde(rename = "v")]
    Camera,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransportDirection {
    Send,
    Recv,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum ClientFrame {
    #[serde(rename = "j")]
    Join {
        #[serde(default)]
        id: u32,
        #[serde(default)]
        tk: String,
        #[serde(default)]
        v: u8,
    },
    #[serde(rename = "capabilities")]
    Capabilities { id: u32, rtp: Value },
    #[serde(rename = "transport")]
    CreateTransport {
        id: u32,
        direction: TransportDirection,
    },
    #[serde(rename = "connect")]
    ConnectTransport {
        id: u32,
        #[serde(rename = "transportId")]
        transport_id: String,
        dtls: Value,
    },
    #[serde(rename = "restartIce")]
    RestartIce {
        id: u32,
        #[serde(rename = "transportId")]
        transport_id: String,
    },
    #[serde(rename = "closeTransport")]
    CloseTransport {
        id: u32,
        #[serde(rename = "transportId")]
        transport_id: String,
    },
    #[serde(rename = "produce")]
    Produce {
        id: u32,
        k: SourceKind,
        rtp: Value,
        epoch: Uuid,
        #[serde(default)]
        parent: Option<String>,
        #[serde(default, rename = "expectedOldProducerId")]
        expected_old_producer_id: Option<String>,
        #[serde(default)]
        height: u16,
        #[serde(default)]
        paused: bool,
    },
    #[serde(rename = "pauseProducer")]
    PauseProducer {
        id: u32,
        #[serde(rename = "producerId")]
        producer_id: String,
    },
    #[serde(rename = "resumeProducer")]
    ResumeProducer {
        id: u32,
        #[serde(rename = "producerId")]
        producer_id: String,
    },
    #[serde(rename = "closeProducer")]
    CloseProducer {
        id: u32,
        #[serde(rename = "producerId")]
        producer_id: String,
    },
    #[serde(rename = "consumerReady")]
    ConsumerReady {
        id: u32,
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
    },
    /// GEL-1033: a camera nobody can see now, such as in a hidden tab, stops
    /// arriving until the next `consumerReady`.
    #[serde(rename = "pauseConsumer")]
    PauseConsumer {
        id: u32,
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
    },
    #[serde(rename = "consumerFailed")]
    ConsumerFailed {
        id: u32,
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
    },
    #[serde(rename = "w")]
    Watch {
        id: u32,
        u: Uuid,
        k: WatchKind,
        on: bool,
    },
    /// GEL-32: whether the sender's Live keeps text sharp. A Live without
    /// this frame counts as smooth.
    #[serde(rename = "screenMode")]
    ScreenMode {
        id: u32,
        #[serde(rename = "producerId")]
        producer_id: String,
        sharp: bool,
    },
    /// GEL-32: how this viewer wants `u`'s Live: `true` keeps text sharp,
    /// `false` keeps it smooth, absent follows the sender's choice.
    #[serde(rename = "viewMode")]
    ViewMode {
        id: u32,
        u: Uuid,
        #[serde(default)]
        sharp: Option<bool>,
    },
    /// GEL-1035: the highest layer this viewer has use for of a camera that it
    /// shows small; null for the full picture.
    #[serde(rename = "preferLayer")]
    PreferLayer {
        id: u32,
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
        layer: Option<u8>,
    },
    #[serde(rename = "l")]
    Leave { id: u32 },
}
impl ClientFrame {
    pub fn id(&self) -> u32 {
        match self {
            Self::Join { id, .. }
            | Self::Capabilities { id, .. }
            | Self::CreateTransport { id, .. }
            | Self::ConnectTransport { id, .. }
            | Self::RestartIce { id, .. }
            | Self::CloseTransport { id, .. }
            | Self::Produce { id, .. }
            | Self::PauseProducer { id, .. }
            | Self::ResumeProducer { id, .. }
            | Self::CloseProducer { id, .. }
            | Self::ConsumerReady { id, .. }
            | Self::PauseConsumer { id, .. }
            | Self::ConsumerFailed { id, .. }
            | Self::Watch { id, .. }
            | Self::ScreenMode { id, .. }
            | Self::ViewMode { id, .. }
            | Self::PreferLayer { id, .. }
            | Self::Leave { id } => *id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum ServerFrame {
    #[serde(rename = "result")]
    Result { id: u32, data: Value },
    #[serde(rename = "err")]
    Err {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
        e: String,
        /// Narrows `e` for clients that know it; older clients read only `e`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    #[serde(rename = "consumer")]
    Consumer {
        #[serde(rename = "consumerId")]
        consumer_id: String,
        #[serde(rename = "producerId")]
        producer_id: String,
        owner: Uuid,
        k: SourceKind,
        epoch: Uuid,
        generation: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        kind: String,
        #[serde(rename = "rtpParameters")]
        rtp_parameters: Value,
        #[serde(default)]
        paused: bool,
    },
    #[serde(rename = "consumerClosed")]
    ConsumerClosed {
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
    },
    #[serde(rename = "consumerState")]
    ConsumerState {
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
        paused: bool,
    },
    #[serde(rename = "producerClosed")]
    ProducerClosed {
        #[serde(rename = "producerId")]
        producer_id: String,
        epoch: Uuid,
    },
    /// The video codecs every receiver in the room can decode, sent when
    /// the set changes. A publisher sends one of them. A frame can overtake
    /// the `capabilities` result: the higher revision is the newer set.
    #[serde(rename = "codecs")]
    Codecs { video: Vec<String>, revision: u64 },
    /// Whether any viewer takes the full layer of the receiver's own camera.
    /// "Not wanted" is repeated and holds for a while only (sfu/spare.rs).
    /// Clients before v0.34 ignore the frame.
    #[serde(rename = "fullLayer")]
    FullLayer {
        #[serde(rename = "producerId")]
        producer_id: String,
        wanted: bool,
    },
    #[serde(rename = "layers")]
    Layers {
        #[serde(rename = "consumerId")]
        consumer_id: String,
        generation: Uuid,
        #[serde(rename = "spatialLayer")]
        spatial_layer: Option<u8>,
        #[serde(rename = "temporalLayer")]
        temporal_layer: Option<u8>,
    },
}
impl ServerFrame {
    pub fn error(code: &'static str) -> Self {
        Self::Err {
            id: None,
            e: code.into(),
            detail: None,
        }
    }
    pub fn request_error(id: u32, code: &'static str) -> Self {
        Self::Err {
            id: Some(id),
            e: code.into(),
            detail: None,
        }
    }
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_old_sdp_and_unknown_fields() {
        for raw in [
            r#"{"op":"o","sdp":"v=0"}"#,
            r#"{"op":"a","sdp":"v=0"}"#,
            r#"{"op":"i","ice":"candidate"}"#,
            r#"{"op":"l","id":1,"user":"other"}"#,
        ] {
            assert!(serde_json::from_str::<ClientFrame>(raw).is_err());
        }
    }
    #[test]
    fn source_and_generation_are_explicit() {
        let epoch = Uuid::new_v4();
        let raw = serde_json::json!({"op":"produce","id":3,"k":"sa","rtp":{},"epoch":epoch,"parent":"parent-producer"});
        let frame: ClientFrame = serde_json::from_value(raw).unwrap();
        assert!(matches!(
            &frame,
            ClientFrame::Produce {
                k: SourceKind::ScreenAudio,
                parent: Some(_),
                ..
            }
        ));
        assert_eq!(frame.id(), 3);
    }
    #[test]
    fn screen_mode_names_the_producer_and_the_mode() {
        let raw = r#"{"op":"screenMode","id":9,"producerId":"p1","sharp":true}"#;
        let frame: ClientFrame = serde_json::from_str(raw).unwrap();
        assert_eq!(
            frame,
            ClientFrame::ScreenMode {
                id: 9,
                producer_id: "p1".into(),
                sharp: true
            }
        );
        assert_eq!(frame.id(), 9);
        // The mode is required: a frame without it is a client bug.
        assert!(
            serde_json::from_str::<ClientFrame>(r#"{"op":"screenMode","id":9,"producerId":"p1"}"#)
                .is_err()
        );
    }
    #[test]
    fn view_mode_without_a_choice_follows_the_sender() {
        let u = "8a7d4c2e-3b1f-4f6a-9c0d-1e2f3a4b5c6d";
        for (sharp, expected) in [
            (",\"sharp\":false", Some(false)),
            (",\"sharp\":null", None),
            ("", None),
        ] {
            let raw = format!(r#"{{"op":"viewMode","id":4,"u":"{u}"{sharp}}}"#);
            let frame: ClientFrame = serde_json::from_str(&raw).unwrap();
            assert_eq!(
                frame,
                ClientFrame::ViewMode {
                    id: 4,
                    u: u.parse().unwrap(),
                    sharp: expected
                }
            );
            assert_eq!(frame.id(), 4);
        }
    }
    #[test]
    fn old_join_can_be_rejected_before_consuming_ticket() {
        let old: ClientFrame =
            serde_json::from_str(r#"{"op":"j","tk":"abcdefghijkl","v":2}"#).unwrap();
        assert!(matches!(old, ClientFrame::Join { v: 2, id: 0, .. }));
        assert_eq!(MEDIA_PROTOCOL_VERSION, 4);
    }
    #[test]
    fn errors_correlate_with_their_request() {
        let error = serde_json::to_value(ServerFrame::error("gone")).unwrap();
        assert!(error.get("id").is_none());
        let error = serde_json::to_value(ServerFrame::request_error(7, "forbidden")).unwrap();
        assert_eq!(error["id"], 7);
    }
    #[test]
    fn an_error_detail_is_sent_only_when_present() {
        let plain = serde_json::to_value(ServerFrame::request_error(3, "unavailable")).unwrap();
        assert_eq!(
            plain,
            serde_json::json!({"op":"err","id":3,"e":"unavailable"})
        );
        let detailed = ServerFrame::Err {
            id: Some(3),
            e: "unavailable".into(),
            detail: Some("room_full".into()),
        };
        assert_eq!(
            serde_json::to_value(detailed).unwrap(),
            serde_json::json!({"op":"err","id":3,"e":"unavailable","detail":"room_full"})
        );
    }
}
