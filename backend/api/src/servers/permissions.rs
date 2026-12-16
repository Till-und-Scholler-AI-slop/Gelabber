//! Coarse permission flags (issue #4). The base role "Alle Mitglieder"
//! (`servers.member_permissions`) and every custom role (`server_roles`, v0.10)
//! hold one bitmask each; a member holds the union of the base role and their
//! roles, and the owner always has every flag. A custom role with
//! `administrator` (GEL-319) gives every flag and every channel; only the
//! owner switches it, and the base role never holds it. There are no general
//! per-channel overwrites: a channel only has two role lists, who sees it
//! (`channels.limited`) and who writes or speaks in it
//! (`channels.send_limited`, GEL-92), and the flags still apply on top:
//! without `view_channels` (GEL-103) a member sees no channel at all.
//!
//! On the wire a set is a JSON array of names (`["send_messages", …]`); in
//! Postgres it is the `INTEGER` bitmask.

use std::fmt;

use serde::ser::SerializeSeq;
use serde::{Serialize, Serializer};

use crate::client_version::Minor;

/// The version that brought `create_invites` (GEL-327), the text flags
/// `add_reactions`, `embed_links` and `read_history` (GEL-329), the voice
/// flags `speak`, `camera` and `voice_activity` (GEL-84) and
/// `view_channels` (GEL-103).
/// remove in v0.20
pub const NEW_FLAGS_SINCE: Minor = (0, 19);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum Permission {
    /// Every other flag, and sight of every channel, limited ones included
    /// (GEL-319). Only the owner switches it, on custom roles only.
    Administrator = 512,
    /// See channels and categories at all (GEL-103). Without it a member
    /// sees none, single-member access included; with it each channel's
    /// own list applies. The owner and administrators always see them all.
    ViewChannels = 131072,
    /// Rename the server, edit roles and member permissions, manage invites.
    ManageServer = 1,
    /// Create, rename, move and delete categories and channels.
    ManageChannels = 2,
    SendMessages = 4,
    SendFiles = 8,
    JoinVoice = 16,
    GoLive = 32,
    /// Delete someone else's message (own delete needs no flag).
    ManageMessages = 64,
    /// `@everyone` and `@here` notify; without it they are plain text.
    MentionEveryone = 128,
    /// Kick and ban members, list and lift bans.
    ModerateMembers = 256,
    /// Create invite links (GEL-327). Links already made keep working when
    /// the flag is taken away.
    CreateInvites = 1024,
    /// Add a reaction (GEL-329). Without `send_messages` a member still
    /// reacts: a read-only channel with reactions. Taking one's own
    /// reaction away needs no flag.
    AddReactions = 2048,
    /// Links in the member's messages get previews (GEL-329).
    EmbedLinks = 4096,
    /// Read messages written before one joined the server (GEL-329).
    /// Without it the history, jumps, search and shared files start at
    /// `server_members.joined_at`.
    ReadHistory = 8192,
    /// Publish one's microphone in a voice channel (GEL-84). Without it a
    /// member who may join voice only listens.
    Speak = 16384,
    /// Publish one's camera in a voice channel (GEL-84).
    Camera = 32768,
    /// Talk by voice activity (GEL-84). Without it the clients use only
    /// push-to-talk in the server; the server itself does not enforce it.
    /// A grant, not a `ptt_only` restriction, because a member holds the
    /// union of their roles and an administrator every flag.
    VoiceActivity = 65536,
}

impl Permission {
    pub const ALL: [Permission; 18] = [
        Self::Administrator,
        Self::ViewChannels,
        Self::ManageServer,
        Self::ModerateMembers,
        Self::CreateInvites,
        Self::ManageChannels,
        Self::ManageMessages,
        Self::MentionEveryone,
        Self::SendMessages,
        Self::SendFiles,
        Self::AddReactions,
        Self::EmbedLinks,
        Self::ReadHistory,
        Self::JoinVoice,
        Self::Speak,
        Self::Camera,
        Self::VoiceActivity,
        Self::GoLive,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Administrator => "administrator",
            Self::ViewChannels => "view_channels",
            Self::ManageServer => "manage_server",
            Self::ManageChannels => "manage_channels",
            Self::ManageMessages => "manage_messages",
            Self::MentionEveryone => "mention_everyone",
            Self::SendMessages => "send_messages",
            Self::SendFiles => "send_files",
            Self::JoinVoice => "join_voice",
            Self::GoLive => "go_live",
            Self::ModerateMembers => "moderate_members",
            Self::CreateInvites => "create_invites",
            Self::AddReactions => "add_reactions",
            Self::EmbedLinks => "embed_links",
            Self::ReadHistory => "read_history",
            Self::Speak => "speak",
            Self::Camera => "camera",
            Self::VoiceActivity => "voice_activity",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// A set of flags. `Default` is the empty set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Permissions(i32);

impl Permissions {
    pub const NONE: Permissions = Permissions(0);
    /// What a fresh server grants its members: see the channels, talk,
    /// share, react, show link previews, read the history, join voice and
    /// speak there with camera and voice activity, go live, invite — but not
    /// manage anything. Mirrored by the column default.
    pub const DEFAULT_MEMBER: Permissions =
        Permissions(4 | 8 | 16 | 32 | 1024 | 2048 | 4096 | 8192 | 16384 | 32768 | 65536 | 131072);
    pub const ALL: Permissions = Permissions(262143);
    /// The flags a desktop app before v0.19 does not know
    /// ([`NEW_FLAGS_SINCE`]). remove in v0.20
    const NEW_IN_0_19: Permissions =
        Permissions(1024 | 2048 | 4096 | 8192 | 16384 | 32768 | 65536 | 131072);
    /// The flags a voice seat and its media ticket are issued with:
    /// `join_voice`, `speak`, `camera` and `go_live`. Losing one cuts the
    /// seat, so the member rejoins with a ticket that matches. Not
    /// `voice_activity`: only the clients enforce it.
    pub const VOICE_SEAT: Permissions = Permissions(16 | 16384 | 32768 | 32);
    /// Either flag makes a member one of the server's flag moderators
    /// (GEL-136): `moderate_members` or `manage_messages`.
    pub const FLAG_MODERATION: Permissions =
        Permissions(Permission::ModerateMembers as i32 | Permission::ManageMessages as i32);
    /// The flags a member does not act with while a timeout runs (GEL-113):
    /// writing, sending files, reacting and every voice flag but
    /// `voice_activity`. The SQL function `server_member_bits` strips the
    /// same mask, 51260.
    pub const TIMEOUT: Permissions = Permissions(4 | 8 | 16 | 32 | 2048 | 16384 | 32768);

    pub fn contains(self, permission: Permission) -> bool {
        self.0 & permission as i32 != 0
    }

    /// Whether the set holds at least one flag of `any`.
    pub fn intersects(self, any: Permissions) -> bool {
        self.0 & any.0 != 0
    }

    /// The flags a holder of this set acts with: all of them with
    /// `administrator`, else the set itself.
    pub fn effective(self) -> Self {
        if self.contains(Permission::Administrator) {
            Self::ALL
        } else {
            self
        }
    }

    pub fn with(self, permission: Permission) -> Self {
        Self(self.0 | permission as i32)
    }

    /// Both sets together: the base role plus a member's roles.
    pub fn union(self, other: Permissions) -> Self {
        Self(self.0 | other.0)
    }

    /// The flags of `self` that `other` lacks: what a change adds, or what
    /// a caller does not hold.
    pub fn minus(self, other: Permissions) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn bits(self) -> i32 {
        self.0
    }

    pub fn iter(self) -> impl Iterator<Item = Permission> {
        Permission::ALL
            .into_iter()
            .filter(move |p| self.contains(*p))
    }

    /// `self`, a whole set a client sent in place of `stored`, as the
    /// client means it. A desktop app from before v0.19
    /// (`client_version::predates`) does not know `create_invites`,
    /// `add_reactions`, `embed_links`, `read_history`, `speak`, `camera`,
    /// `voice_activity` and `view_channels` and leaves them out of every set it sends, so they
    /// stay as `stored` has them instead of switching off with every other
    /// change. remove in v0.20
    pub fn as_meant(self, stored: Permissions, before_new_flags: bool) -> Self {
        if before_new_flags {
            Self(self.0 | (stored.0 & Self::NEW_IN_0_19.0))
        } else {
            self
        }
    }

    /// Parses the JSON-array shape. Unknown names are reported back so the
    /// handler can turn them into a field error instead of a 400.
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> Result<Self, String> {
        let mut set = Self::NONE;
        for name in names {
            let name = name.as_ref();
            match Permission::from_name(name) {
                Some(permission) => set = set.with(permission),
                None => return Err(name.to_owned()),
            }
        }
        Ok(set)
    }
}

/// The set of one flag.
impl From<Permission> for Permissions {
    fn from(permission: Permission) -> Self {
        Self::NONE.with(permission)
    }
}

/// Column → set. Unknown bits (a future migration) are dropped rather than
/// rejected so an older binary keeps working against a newer database.
impl From<i32> for Permissions {
    fn from(bits: i32) -> Self {
        Self(bits & Self::ALL.0)
    }
}

impl Serialize for Permissions {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(None)?;
        for permission in self.iter() {
            seq.serialize_element(permission.name())?;
        }
        seq.end()
    }
}

impl fmt::Display for Permissions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.iter().map(Permission::name).collect();
        write!(f, "[{}]", names.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for permission in Permission::ALL {
            assert_eq!(Permission::from_name(permission.name()), Some(permission));
        }
        assert_eq!(Permission::from_name("admin"), None);
    }

    #[test]
    fn all_holds_the_eighteen_flags_in_canonical_order() {
        assert_eq!(Permissions::ALL.bits(), 262143);
        assert_eq!(
            Permission::ALL.iter().fold(0, |bits, p| bits | *p as i32),
            262143
        );
        let names: Vec<&str> = Permissions::ALL.iter().map(Permission::name).collect();
        assert_eq!(
            names,
            [
                "administrator",
                "view_channels",
                "manage_server",
                "moderate_members",
                "create_invites",
                "manage_channels",
                "manage_messages",
                "mention_everyone",
                "send_messages",
                "send_files",
                "add_reactions",
                "embed_links",
                "read_history",
                "join_voice",
                "speak",
                "camera",
                "voice_activity",
                "go_live",
            ]
        );
        assert!(Permissions::from(256).contains(Permission::ModerateMembers));
        assert_eq!(Permissions::from(262144 | 256).bits(), 256);
    }

    #[test]
    fn administrator_acts_with_every_flag() {
        let admin = Permissions::NONE.with(Permission::Administrator);
        assert_eq!(admin.effective(), Permissions::ALL);
        assert_eq!(
            Permissions::DEFAULT_MEMBER.effective(),
            Permissions::DEFAULT_MEMBER
        );
        assert_eq!(Permissions::from(-1), Permissions::ALL, "SQL's every flag");
    }

    #[test]
    fn a_timeout_suspends_writing_reacting_and_voice() {
        let names: Vec<&str> = Permissions::TIMEOUT.iter().map(Permission::name).collect();
        assert_eq!(
            names,
            [
                "send_messages",
                "send_files",
                "add_reactions",
                "join_voice",
                "speak",
                "camera",
                "go_live"
            ]
        );
        assert_eq!(Permissions::TIMEOUT.bits(), 51260, "the mask in SQL");
    }

    #[test]
    fn default_member_can_talk_but_not_manage() {
        let set = Permissions::DEFAULT_MEMBER;
        assert!(set.contains(Permission::ViewChannels));
        assert!(set.contains(Permission::SendMessages));
        assert!(set.contains(Permission::SendFiles));
        assert!(set.contains(Permission::JoinVoice));
        assert!(set.contains(Permission::GoLive));
        assert!(set.contains(Permission::CreateInvites));
        assert!(set.contains(Permission::AddReactions));
        assert!(set.contains(Permission::EmbedLinks));
        assert!(set.contains(Permission::ReadHistory));
        assert!(set.contains(Permission::Speak));
        assert!(set.contains(Permission::Camera));
        assert!(set.contains(Permission::VoiceActivity));
        assert!(!set.contains(Permission::ManageServer));
        assert!(!set.contains(Permission::ManageChannels));
        assert!(!set.contains(Permission::ModerateMembers));
        assert_eq!(set.bits(), 261180, "matches the column default");
    }

    #[test]
    fn an_app_before_v0_19_keeps_the_stored_new_flags() {
        let stored = Permissions::DEFAULT_MEMBER;
        let sent = Permissions::NONE.with(Permission::SendMessages);
        assert_eq!(
            sent.as_meant(stored, true),
            sent.with(Permission::CreateInvites)
                .with(Permission::AddReactions)
                .with(Permission::EmbedLinks)
                .with(Permission::ReadHistory)
                .with(Permission::Speak)
                .with(Permission::Camera)
                .with(Permission::VoiceActivity)
                .with(Permission::ViewChannels)
        );
        assert_eq!(
            sent.as_meant(Permissions::NONE.with(Permission::ReadHistory), true),
            sent.with(Permission::ReadHistory),
            "only what was stored"
        );
        assert_eq!(sent.as_meant(stored, false), sent, "a current app means it");
        assert_eq!(
            sent.as_meant(Permissions::NONE, true),
            sent,
            "nothing to keep"
        );
    }

    #[test]
    fn from_names_rejects_unknown() {
        assert_eq!(
            Permissions::from_names(&["send_messages", "go_live"]),
            Ok(Permissions::NONE
                .with(Permission::SendMessages)
                .with(Permission::GoLive))
        );
        assert_eq!(
            Permissions::from_names(&["send_messages", "nuke"]),
            Err("nuke".to_owned())
        );
        assert_eq!(Permissions::from_names::<&str>(&[]), Ok(Permissions::NONE));
    }

    #[test]
    fn a_flag_named_twice_is_granted() {
        let set = Permissions::from_names(&["send_messages", "send_messages"]).unwrap();
        assert!(
            set.contains(Permission::SendMessages),
            "send_messages lost: {set}"
        );
    }

    #[test]
    fn serialises_as_name_array_and_masks_unknown_bits() {
        let json = serde_json::to_value(Permissions::from(1 | 4 | 262144)).unwrap();
        assert_eq!(json, serde_json::json!(["manage_server", "send_messages"]));
        assert_eq!(
            serde_json::to_value(Permissions::NONE).unwrap(),
            serde_json::json!([])
        );
    }
}
