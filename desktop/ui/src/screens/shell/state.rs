//! What the shell keeps between frames: where the user was last (web
//! servers/lastPlace.ts, lastChannel.ts, dms/lastDm.ts, per account), which
//! menu or dialog is open, and what the overview fetched. It lives in the
//! egui context under the shell's own id.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, Utc};
use gelabber_client::{
    ApiError, AudioQuality, Channel, ChannelKind, ContentWarning, Invite, Message, SharedFile,
    StarterLayout,
};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::screens::settings::controls::ImageFlow;
use crate::task::Pending;

/// `Place` of lastPlace.ts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Server(Uuid),
    Dm(Uuid),
}

/// One account's memory.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub place: Option<Place>,
    /// server → the channel last open in it.
    pub channels: HashMap<Uuid, Uuid>,
    pub dm: Option<Uuid>,
    /// The channels and DMs opened last, newest first (recentPlaces.ts,
    /// GEL-196). One that is gone stays: who reads the list skips it.
    pub recent: Vec<Uuid>,
    /// What "Erste Schritte" keeps, by server (GEL-115).
    pub first_steps: HashMap<Uuid, super::first_steps::Kept>,
    /// server → the `updated_at` of the welcome text collapsed there
    /// (GEL-156).
    pub collapsed_welcome: HashMap<Uuid, DateTime<Utc>>,
    /// The settings area open last (web pages/lastSettingsArea.ts).
    pub settings_area: Option<String>,
}

/// The most places [`Memory::recent`] keeps.
const RECENT_KEPT: usize = 20;

impl Memory {
    /// `channel` is open now: a server's channel or a DM.
    pub fn visit(&mut self, channel: Uuid) {
        if self.recent.first() != Some(&channel) {
            self.recent.retain(|id| *id != channel);
            self.recent.insert(0, channel);
            self.recent.truncate(RECENT_KEPT);
        }
    }
}

/// The step of the "Server hinzufügen" dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddStep {
    Choose,
    Create,
    Join,
}

/// How long an invite link works, how often and which roles it gives
/// (servers/inviteTerms.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms {
    /// Index into `EXPIRY`.
    pub expiry: usize,
    /// Index into `USES`.
    pub uses: usize,
    /// Whoever joins through the link gets them (GEL-127).
    pub roles: BTreeSet<Uuid>,
}

impl Default for Terms {
    fn default() -> Self {
        // "7 Tage", "Unbegrenzt".
        Self {
            expiry: 2,
            uses: 3,
            roles: BTreeSet::new(),
        }
    }
}

/// A link request's answer with the terms it asked for.
pub type Created = (Terms, Result<Invite, ApiError>);

pub struct InviteState {
    pub server: Uuid,
    pub name: String,
    pub terms: Terms,
    pub invite: Option<(Invite, Terms)>,
    pub creating: Option<Pending<Created>>,
    /// The number of the newest link request; older ones revoke their link.
    pub latest: Arc<AtomicU64>,
    pub error: Option<String>,
    /// The link was copied: it is not revoked when the terms change.
    pub handed_out: bool,
    pub status: Option<(String, crate::widgets::StatusTone)>,
    pub terms_open: bool,
    /// The caller's links from before, newest first; `None` until asked.
    pub own: Option<Vec<Invite>>,
    pub looking: Option<Pending<Vec<Invite>>>,
    /// This dialog created the link shown (false: one from `own`).
    pub made: bool,
    /// When the dialog opened: a link from before says what is left of it
    /// as of then (InviteDialog's `now`).
    pub opened_at: f64,
    /// The friends the link goes to with one click.
    pub friends: super::invite_friends::InviteFriends,
    /// "Rollen vergeben" (GEL-127).
    pub roles: super::invite_roles::InviteRoles,
}

impl InviteState {
    pub fn new(server: Uuid, name: &str) -> Self {
        Self {
            server,
            name: name.to_owned(),
            terms: Terms::default(),
            invite: None,
            creating: None,
            latest: Default::default(),
            error: None,
            handed_out: false,
            status: None,
            terms_open: false,
            own: None,
            looking: None,
            made: false,
            opened_at: chrono::Utc::now().timestamp_millis() as f64,
            friends: Default::default(),
            roles: Default::default(),
        }
    }

    /// The dialog goes away: a link on its way revokes itself (`latest`
    /// moves on); returns the code to revoke, if the link shown was made
    /// here and not handed out. A link from before may be in someone's
    /// chat already and stays.
    pub fn leave(&self) -> Option<String> {
        self.latest.fetch_add(1, Ordering::SeqCst);
        let (invite, _) = self.invite.as_ref()?;
        (self.made && !self.handed_out).then(|| invite.code.clone())
    }
}

/// The picture chosen for a server that does not exist yet (GEL-115).
#[derive(Default)]
pub struct NewPicture {
    /// From the file chooser through the crop dialog.
    pub flow: Option<ImageFlow>,
    pub picked: Option<PickedPicture>,
    pub error: Option<String>,
}

/// The cropped picture as it is uploaded, and as it shows.
pub struct PickedPicture {
    pub data: Vec<u8>,
    pub kind: &'static str,
    pub shown: egui::TextureHandle,
}

/// What a new server starts with (GEL-142).
pub enum Structure {
    /// One of the layouts the server offers. While `layouts` is empty
    /// (loading, failed) it gets the usual channels.
    Starter {
        layouts: Vec<StarterLayout>,
        load: Option<Pending<Vec<StarterLayout>>>,
        asked: bool,
        /// The chosen one's id.
        chosen: String,
    },
    /// What the template link with this code holds.
    Link(String),
}

/// The layout every server had before there were others; it is chosen at
/// first.
const EMPTY_LAYOUT: &str = "empty";

impl Default for Structure {
    fn default() -> Self {
        Self::Starter {
            layouts: Vec::new(),
            load: None,
            asked: false,
            chosen: EMPTY_LAYOUT.to_owned(),
        }
    }
}

impl Structure {
    /// Asks once for the layouts and takes them.
    pub fn load(&mut self, app: &crate::app::AppCtx) {
        let Self::Starter {
            layouts,
            load,
            asked,
            ..
        } = self
        else {
            return;
        };
        if !*asked {
            *asked = true;
            let http = app.client.http().clone();
            *load = Some(Pending::spawn(app.client, async move {
                http.starter_layouts().await.unwrap_or_default()
            }));
        }
        if let Some(found) = crate::task::poll(load) {
            *layouts = found;
        }
    }

    /// The layouts are on their way.
    pub fn loading(&self) -> bool {
        matches!(self, Self::Starter { load: Some(_), .. })
    }

    /// Whether the server gets the usual channels without the user having
    /// seen a choice.
    pub fn usual(&self) -> bool {
        !self.loading() && matches!(self, Self::Starter { layouts, .. } if layouts.is_empty())
    }

    /// The user chose another layout.
    pub fn changed(&self) -> bool {
        matches!(self, Self::Starter { chosen, .. } if chosen != EMPTY_LAYOUT)
    }

    /// The new server's `template`.
    pub fn template(&self) -> Option<&str> {
        match self {
            Self::Link(code) => Some(code),
            Self::Starter { chosen, .. } => (!self.usual()).then_some(chosen),
        }
    }
}

pub enum Dialog {
    Add {
        step: AddStep,
        name: String,
        structure: Structure,
        picture: NewPicture,
        code: String,
        error: Option<String>,
        /// "create_server" was sent; the answer opens the server.
        sent: bool,
    },
    Invite(Box<InviteState>),
    Channel {
        server: Uuid,
        /// The channel being edited; `None` creates one.
        editing: Option<Uuid>,
        kind: ChannelKind,
        name: String,
        category: Option<Uuid>,
        error: Option<String>,
        /// The name it opened with, for the dirty check.
        initial_name: String,
        access: Box<ChannelAccess>,
        /// An edited voice channel's settings (GEL-158).
        voice_edit: Option<Box<VoiceEdit>>,
        topic: Box<TopicEdit>,
        warning: WarningEdit,
        tags: Box<super::forum_tags::TagsEdit>,
        /// An edited text channel's (GEL-337); they save by themselves.
        webhooks: Option<Box<crate::screens::server_settings::webhooks::Webhooks>>,
        /// A new channel's lists show the chosen category's until the
        /// user edits one of them (GEL-95).
        follow: bool,
    },
    Category {
        server: Uuid,
        editing: Option<Uuid>,
        name: String,
        error: Option<String>,
        /// "Zugriff" and "Schreiben und Sprechen" (GEL-95), as on a
        /// channel, and what they and the name opened with.
        access: super::access::Selection,
        talk: super::access::Selection,
        initial_name: String,
        initial_access: super::access::Selection,
        initial_talk: super::access::Selection,
        /// "Auch auf {n} Kanäle übertragen" is checked.
        apply: bool,
    },
    /// The status of a voice channel's call (GEL-162).
    CallStatus(super::call_status::Edit),
    /// What the account shows in one server (GEL-91, GEL-94).
    ServerProfile(Box<super::server_profile::Edit>),
    /// "Rollen wählen" (GEL-163).
    RoleChoice(super::role_choice::Edit),
    /// An event being created or changed (GEL-280).
    Event(Box<super::events::EventDialog>),
    /// The rules (GEL-160).
    Rules(super::rules::Reading),
    /// A new folder on the rail, or another name for one (GEL-192).
    RailFolder(super::rail::folder_dialog::Edit),
    /// A group's name, members and leaving (GEL-311).
    Group(Box<super::groups::GroupDialog>),
    NewMessage(NewMessage),
    /// "Neuer Beitrag" (GEL-272).
    NewPost(Box<crate::screens::chat::forum::new_post::Draft>),
    /// A post's title or tags.
    PostEdit(crate::screens::chat::forum::edit::Edit),
}

/// "Neue Nachricht".
#[derive(Default)]
pub struct NewMessage {
    pub picker: super::overlays::picker::PickerState,
    /// The person picked; the dialog waits for their DM.
    pub waiting: Option<Uuid>,
    /// The servers without a loaded member list were asked for.
    pub loaded: bool,
    /// Who to write to (GEL-85), until everyone is known: the DM opens
    /// when exactly one person has that name.
    pub to: Option<String>,
    /// Whom the user picked (GEL-311).
    pub pick: super::groups::Pick,
    /// The name of the group to create.
    pub name: String,
    /// The group was asked for; the dialog waits to open it.
    pub creating: bool,
    /// This dialog asked for a group: only then is a refusal of
    /// `group_create` its own, not one left from an earlier dialog.
    pub asked: bool,
}

/// The channel dialog's lists and what they opened with, for the dirty
/// check and to send each list only when it changed.
pub struct ChannelAccess {
    /// "Zugriff": `None` is "Alle Mitglieder" (`AccessSelection`).
    pub value: super::access::Selection,
    /// "Schreiben" or "Sprechen" (GEL-92): `None` is "Alle, die den Kanal
    /// sehen".
    pub talk: super::access::Selection,
    /// The search of "Einzelne Mitglieder" (GEL-99).
    pub member_query: String,
    pub initial: super::access::Selection,
    pub initial_talk: super::access::Selection,
}

/// What an edited voice channel allows (GEL-158), in its dialog.
#[derive(Clone, PartialEq, Eq)]
pub struct VoiceSettings {
    /// The user limit as typed; blank is none.
    pub limit: String,
    pub quality: AudioQuality,
}

impl VoiceSettings {
    /// Those of `channel`; `None` for any other than a voice channel.
    pub fn of(channel: &Channel) -> Option<Self> {
        (channel.kind == ChannelKind::Voice).then(|| Self {
            limit: channel
                .user_limit
                .map(|limit| limit.to_string())
                .unwrap_or_default(),
            quality: channel.audio_quality,
        })
    }

    /// The limit to save: 0 for a blank field, `None` for anything that is
    /// no number from 1 to 99.
    pub fn user_limit(&self) -> Option<u8> {
        let text = self.limit.trim();
        if text.is_empty() {
            return Some(0);
        }
        let digits = text.bytes().all(|b| b.is_ascii_digit());
        text.parse()
            .ok()
            .filter(|limit| digits && (1..=99).contains(limit))
    }
}

/// The voice settings of the channel dialog and what they opened with.
pub struct VoiceEdit {
    pub value: VoiceSettings,
    pub initial: VoiceSettings,
    pub error: bool,
}

/// The content warning in the channel dialog (GEL-264), and the one it
/// opened with.
#[derive(Clone, Copy)]
pub struct WarningEdit {
    pub value: Option<ContentWarning>,
    pub initial: Option<ContentWarning>,
}

/// The topic field of the channel dialog (GEL-186).
#[derive(Default)]
pub struct TopicEdit {
    pub text: crate::screens::chat::message_text::MessageText,
    /// The topic it opened with, "" for none.
    pub saved: String,
}

/// A channel's newest messages for the overview's "Verpasst" card.
pub struct Missed {
    /// The `latest_order` they were fetched for.
    pub order: Option<i64>,
    pub shown: Option<Vec<Message>>,
    pub pending: Option<Pending<Option<Vec<Message>>>>,
    /// After a failed fetch: when to ask again.
    pub retry_at: Option<std::time::Instant>,
}

/// A server's newest shared files for the overview's "Geteilt".
pub struct SharedFiles {
    /// The newest `latest_order` of its channels when they were fetched.
    pub key: Option<i64>,
    pub shown: Vec<SharedFile>,
    pub pending: Option<Pending<Option<Vec<SharedFile>>>>,
    /// After a failed fetch: when to ask again.
    pub retry_at: Option<std::time::Instant>,
}

#[derive(Default)]
pub struct ShellState {
    /// The account the rest belongs to; `memory` is kept per account.
    pub account: Option<Uuid>,
    pub memory: HashMap<Uuid, Memory>,
    pub dialog: Option<Dialog>,
    pub server_menu: bool,
    /// channel → the overview card's messages.
    pub missed: HashMap<Uuid, Missed>,
    /// server → the overview's shared files.
    pub shared: HashMap<Uuid, SharedFiles>,
    /// server → how its welcome text shows.
    pub welcome: HashMap<Uuid, super::welcome::View>,
    /// channel → the text in the overview's reply field.
    pub replies: HashMap<Uuid, String>,
    /// A picture of the overview's cards shown large.
    pub lightbox: Option<crate::screens::chat::attachments::Lightbox>,
    /// A text file of the overview's cards opened large.
    pub text_view: Option<crate::screens::chat::text_file::TextView>,
    /// The channel asked for last (GEL-178), until the server has it.
    pub creating_channel: Option<super::new_channel::Creating>,
    /// The new voice channel whose row is still to be shown.
    pub new_in_list: Option<super::new_channel::NewInList>,
    /// The location the route effects ran for last.
    pub effects_for: Option<String>,
    /// A server just created: its overview opens the invite dialog.
    pub invite_prompt: Option<(Uuid, String)>,
    /// The menu of a channel, category, server or conversation row.
    pub row_menu: Option<super::row_menu::Open>,
    /// The full voice channels whose people the user unfolded to names.
    pub open_crowds: HashSet<Uuid>,
    /// The memberships, by server and when they began, whose steps after
    /// joining were closed here.
    pub closed_join_steps: HashSet<(Uuid, chrono::DateTime<chrono::Utc>)>,
    /// The rules closed without accepting them: the server, when the
    /// membership began, and the version.
    pub closed_rules: HashSet<(Uuid, chrono::DateTime<chrono::Utc>, i32)>,
    /// Servers being left or deleted: still listed until the request ends.
    pub left: HashSet<Uuid>,
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<ShellState>>);

/// Runs `f` on the shell's state.
pub fn with<R>(ctx: &egui::Context, f: impl FnOnce(&mut ShellState) -> R) -> R {
    let shared = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Shared>(egui::Id::unique("gelabber-shell-state"))
            .clone()
    });
    let mut state = shared.0.lock();
    f(&mut state)
}

/// Another account signed in: its menus, dialogs and overview data start
/// empty; the remembered places stay, each under its own account.
pub fn switch_account(ctx: &egui::Context, user: Uuid) {
    with(ctx, |s| {
        if s.account != Some(user) {
            *s = ShellState {
                account: Some(user),
                memory: std::mem::take(&mut s.memory),
                ..ShellState::default()
            };
        }
    });
}

/// The memory of `user`.
pub fn memory(ctx: &egui::Context, user: Option<Uuid>) -> Memory {
    match user {
        Some(user) => with(ctx, |s| s.memory.get(&user).cloned().unwrap_or_default()),
        None => Memory::default(),
    }
}

pub fn remember(ctx: &egui::Context, user: Option<Uuid>, f: impl FnOnce(&mut Memory)) {
    if let Some(user) = user {
        with(ctx, |s| f(s.memory.entry(user).or_default()));
    }
}
