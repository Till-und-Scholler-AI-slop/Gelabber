//! The permissions a role holds: their names, and the groups the editor
//! shows them in.

use gelabber_client::Permission;
use gelabber_i18n::{Text, server_settings as texts};

/// `PERMISSIONS` of servers/permissions.ts, in canonical order; with what a
/// name alone does not say.
pub(in super::super) const PERMISSIONS: [(Permission, Text, Option<Text>); 19] = [
    (
        Permission::Administrator,
        texts::permission_administrator_label,
        Some(texts::permission_administrator_hint),
    ),
    (
        Permission::ViewChannels,
        texts::permission_view_channels_label,
        Some(texts::permission_view_channels_hint),
    ),
    (
        Permission::ManageServer,
        texts::permission_manage_server_label,
        Some(texts::permission_manage_server_hint),
    ),
    (
        Permission::ModerateMembers,
        texts::permission_moderate_members_label,
        Some(texts::permission_moderate_members_hint),
    ),
    (
        Permission::CreateInvites,
        texts::permission_create_invites_label,
        Some(texts::permission_create_invites_hint),
    ),
    (
        Permission::ManageChannels,
        texts::permission_manage_channels_label,
        Some(texts::permission_manage_channels_hint),
    ),
    (
        Permission::ManageMessages,
        texts::permission_manage_messages_label,
        Some(texts::permission_manage_messages_hint),
    ),
    (
        Permission::PinMessages,
        texts::permission_pin_messages_label,
        None,
    ),
    (
        Permission::MentionEveryone,
        texts::permission_mention_everyone_label,
        Some(texts::permission_mention_everyone_hint),
    ),
    (
        Permission::SendMessages,
        texts::permission_send_messages_label,
        None,
    ),
    (
        Permission::SendFiles,
        texts::permission_send_files_label,
        None,
    ),
    (
        Permission::AddReactions,
        texts::permission_add_reactions_label,
        None,
    ),
    (
        Permission::EmbedLinks,
        texts::permission_embed_links_label,
        Some(texts::permission_embed_links_hint),
    ),
    (
        Permission::ReadHistory,
        texts::permission_read_history_label,
        Some(texts::permission_read_history_hint),
    ),
    (
        Permission::JoinVoice,
        texts::permission_join_voice_label,
        None,
    ),
    (Permission::Speak, texts::permission_speak_label, None),
    (Permission::Camera, texts::permission_camera_label, None),
    (
        Permission::VoiceActivity,
        texts::permission_voice_activity_label,
        Some(texts::permission_voice_activity_hint),
    ),
    (
        Permission::GoLive,
        texts::permission_go_live_label,
        Some(texts::permission_go_live_hint),
    ),
];

/// The groups of "Rechte", each in the order of its switches.
pub(super) const GROUPS: [(Text, &[Permission]); 4] = [
    (
        texts::permission_group_text,
        &[
            Permission::ViewChannels,
            Permission::ReadHistory,
            Permission::SendMessages,
            Permission::SendFiles,
            Permission::AddReactions,
            Permission::EmbedLinks,
        ],
    ),
    (
        texts::permission_group_voice,
        &[
            Permission::JoinVoice,
            Permission::Speak,
            Permission::VoiceActivity,
            Permission::Camera,
            Permission::GoLive,
        ],
    ),
    (
        texts::permission_group_moderation,
        &[
            Permission::ModerateMembers,
            Permission::ManageMessages,
            Permission::PinMessages,
            Permission::MentionEveryone,
            Permission::CreateInvites,
        ],
    ),
    (
        texts::permission_group_server,
        &[
            Permission::ManageChannels,
            Permission::ManageServer,
            Permission::Administrator,
        ],
    ),
];

/// The name of `flag`, and what it means where the name does not say it.
pub(super) fn named(flag: Permission) -> (&'static str, &'static str) {
    PERMISSIONS
        .iter()
        .find(|(permission, _, _)| *permission == flag)
        .map_or(("", ""), |(_, label, hint)| {
            (label(), hint.map(|hint| hint()).unwrap_or_default())
        })
}

/// Whether `flags` let their holder do what `flag` stands for: who deletes
/// messages pins them too.
pub(super) fn holds(flags: &[Permission], flag: Permission) -> bool {
    flags.contains(&flag)
        || (flag == Permission::PinMessages && flags.contains(&Permission::ManageMessages))
}

/// The labels of `permissions`, in canonical order.
pub(crate) fn permission_labels(permissions: &[Permission]) -> Vec<&'static str> {
    PERMISSIONS
        .iter()
        .filter(|(permission, _, _)| permissions.contains(permission))
        .map(|(_, label, _)| label())
        .collect()
}
