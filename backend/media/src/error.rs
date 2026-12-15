//! Closed SFU failures. The WebSocket adapter maps [`SfuError::code`] and
//! [`SfuError::detail`] onto `ServerFrame::Err`. Native detail stays on
//! [`Display`] for `warn!`.

use std::fmt;

#[derive(Debug)]
pub enum SfuError {
    NotInRoom,
    BadAnnounce,
    /// A source announced without its ticket bit (`a`, `v` or `g`), or a
    /// request on what is not the peer's.
    Forbidden,
    ProtocolVersion,
    UnsupportedCodec,
    /// Native worker/listener is unavailable.
    Unavailable,
    /// The room holds `PEERS_PER_ROOM` peers.
    RoomFull,
    /// The user holds `PEERS_PER_USER` peers across all rooms.
    TooManyDevices,
    /// Authority revoked: member/channel generation or session mismatch,
    /// expiry, or peer removed.
    Revoked,
    /// The authority check could not be made, or the room is draining or on a
    /// lost worker: the peer is removed and the client rejoins with a new ticket.
    Gone,
    Negotiation(String),
    Ice(String),
}

impl SfuError {
    pub fn negotiation(err: impl fmt::Display) -> Self {
        Self::Negotiation(err.to_string())
    }

    pub fn ice(err: impl fmt::Display) -> Self {
        Self::Ice(err.to_string())
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::NotInRoom | Self::BadAnnounce => "bad_request",
            Self::Forbidden => "forbidden",
            Self::ProtocolVersion => "unsupported_media_version",
            Self::UnsupportedCodec => "unsupported_codec",
            Self::Unavailable | Self::RoomFull | Self::TooManyDevices => "unavailable",
            Self::Revoked => "unauthorized",
            Self::Gone => "gone",
            Self::Negotiation(_) => "negotiation_failed",
            Self::Ice(_) => "ice_failed",
        }
    }

    /// Sent beside [`Self::code`] as `detail`. Clients before v0.17 read
    /// only the code.
    pub fn detail(&self) -> Option<&'static str> {
        match self {
            Self::RoomFull => Some("room_full"),
            Self::TooManyDevices => Some("too_many_devices"),
            _ => None,
        }
    }
}

impl fmt::Display for SfuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInRoom => write!(f, "not in room"),
            Self::BadAnnounce => write!(f, "bad announce"),
            Self::Forbidden => write!(f, "forbidden"),
            Self::ProtocolVersion => write!(f, "unsupported media protocol version"),
            Self::UnsupportedCodec => write!(f, "unsupported media codec"),
            Self::Unavailable => write!(f, "unavailable"),
            Self::RoomFull => write!(f, "room full"),
            Self::TooManyDevices => write!(f, "user holds too many peers"),
            Self::Revoked => write!(f, "revoked"),
            Self::Gone => write!(f, "gone"),
            Self::Negotiation(source) | Self::Ice(source) => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for SfuError {}
