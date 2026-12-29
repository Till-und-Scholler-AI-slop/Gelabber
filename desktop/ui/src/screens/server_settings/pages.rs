//! The pages of the server settings: who sees which, in which group, and
//! the address each one has.

use gelabber_client::{Permission, Role, Server};
use gelabber_i18n::{Text, server_settings as texts};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    /// What waits for an answer: requests to join, then reports.
    Open,
    /// The server as others see it.
    Profile,
    Greeting,
    Emoji,
    Members,
    Roles,
    Invites,
    Safety,
    Bans,
    Audit,
    Directory,
    Bots,
    Stats,
    Handover,
}

/// The pages in the list's order, with the group each one is in.
pub(super) const PAGES: [(Page, Option<Text>); 14] = [
    (Page::Open, None),
    (Page::Profile, Some(texts::group_server)),
    (Page::Greeting, Some(texts::group_server)),
    (Page::Emoji, Some(texts::group_server)),
    (Page::Members, Some(texts::group_people)),
    (Page::Roles, Some(texts::group_people)),
    (Page::Invites, Some(texts::group_people)),
    (Page::Safety, Some(texts::group_safety)),
    (Page::Bans, Some(texts::group_safety)),
    (Page::Audit, Some(texts::group_safety)),
    (Page::Directory, Some(texts::group_more)),
    (Page::Bots, Some(texts::group_more)),
    (Page::Stats, Some(texts::group_more)),
    (Page::Handover, None),
];

/// The section ids of the one long page before v0.34, which the web still
/// has: links in notifications and messages name them.
const ALIASES: [(&str, Page); 7] = [
    ("beitrittsanfragen", Page::Open),
    ("gemeldet", Page::Open),
    ("allgemein", Page::Profile),
    ("sicherheit", Page::Safety),
    ("integrationen", Page::Bots),
    ("vorlagen", Page::Handover),
    ("gefahrenzone", Page::Handover),
];

const PREFIX: &str = "server-settings-";

impl Page {
    /// The id in the address; German, as the web's fragments.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Open => "offen",
            Self::Profile => "auftritt",
            Self::Greeting => "regeln",
            Self::Emoji => "emojis",
            Self::Members => "mitglieder",
            Self::Roles => "rollen",
            Self::Invites => "einladungen",
            Self::Safety => "schutz",
            Self::Bans => "sperren",
            Self::Audit => "protokoll",
            Self::Directory => "verzeichnis",
            Self::Bots => "bots",
            Self::Stats => "statistik",
            Self::Handover => "weitergeben",
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Open => texts::page_open(),
            Self::Profile => texts::page_profile(),
            Self::Greeting => texts::page_greeting(),
            Self::Emoji => texts::section_emoji(),
            Self::Members => texts::section_members(),
            Self::Roles => texts::section_roles(),
            Self::Invites => texts::section_invites(),
            Self::Safety => texts::page_safety(),
            Self::Bans => texts::page_bans(),
            Self::Audit => texts::page_audit(),
            Self::Directory => texts::section_directory(),
            Self::Bots => texts::page_bots(),
            Self::Stats => texts::section_stats(),
            Self::Handover => texts::page_handover(),
        }
    }

    /// The page with `id`, as the list names it.
    pub(super) fn of_id(id: &str) -> Option<Self> {
        PAGES
            .iter()
            .map(|(page, _)| *page)
            .find(|page| page.id() == id)
            .or_else(|| ALIASES.iter().find(|(old, _)| *old == id).map(|(_, p)| *p))
    }

    /// The page an address names with `fragment`.
    pub(super) fn of_fragment(fragment: &str) -> Option<Self> {
        Self::of_id(fragment.strip_prefix(PREFIX)?)
    }

    /// The page's address in `server`'s settings.
    pub(crate) fn href(self, server: Uuid) -> String {
        format!("/s/{server}/settings#{PREFIX}{}", self.id())
    }

    /// Whether the caller sees the page: the one place that decides it.
    /// `manage_server` edits the server; `moderate_members` answers requests
    /// to join and bans; `manage_messages` answers reports (GEL-136).
    /// Everyone sees the members. The owner alone hands the server over and
    /// lists it, once the instance answered whether it runs a directory
    /// (`directory`); switched off, the page only says so (GEL-219).
    pub(super) fn shown(self, server: &Server, directory: Option<bool>) -> bool {
        let manage = server.can(Permission::ManageServer);
        let owner = server.role == Role::Owner;
        let moderate = owner || server.can(Permission::ModerateMembers);
        match self {
            Self::Open => moderate || server.moderates_flags(),
            Self::Members => true,
            Self::Bans => moderate,
            Self::Audit => manage || moderate,
            Self::Directory => owner && directory.is_some(),
            Self::Handover => owner,
            Self::Profile
            | Self::Greeting
            | Self::Emoji
            | Self::Roles
            | Self::Invites
            | Self::Safety
            | Self::Bots
            | Self::Stats => manage,
        }
    }
}

/// The pages the caller sees, in the list's order.
pub(super) fn shown(server: &Server, directory: Option<bool>) -> Vec<Page> {
    PAGES
        .iter()
        .map(|(page, _)| *page)
        .filter(|page| page.shown(server, directory))
        .collect()
}

/// Where the channel dialog's way to the roles leads (GEL-99), for whom may
/// edit them.
pub(crate) fn roles_href(server: &Server) -> Option<String> {
    Page::Roles
        .shown(server, None)
        .then(|| Page::Roles.href(server.id))
}
