//! What the shell keeps between frames: where the user was last (web
//! servers/lastPlace.ts, lastChannel.ts, dms/lastDm.ts, per account), which
//! menu or dialog is open, and what the overview fetched. It lives in the
//! egui context under the shell's own id.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use gelabber_client::{
    ApiError, AudioQuality, Channel, ChannelKind, ContentWarning, Invite, Message, SharedFile,
};
use parking_lot::Mutex;
use uuid::Uuid;

use crate::task::{Pending, poll};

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
        // "1 Woche", "Unbegrenzt".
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

pub enum Dialog {
    /// "Server hinzufügen".
    Add,
    /// "Server erstellen".
    Create(super::new_server::Form),
    /// "Server beitreten".
    Join(Box<super::join::Form>),
    Invite(Box<InviteState>),
    Channel(Box<super::channel_dialog::ChannelForm>),
    Category(Box<super::channel_dialog::CategoryForm>),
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
    /// "Freund hinzufügen".
    AddFriend(super::add_friend::Form),
    /// "Gesendete Anfragen".
    SentRequests,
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

/// After a failed fetch of a [`Refetched`].
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// What the overview fetched for one of its cards: `shown` stays while it
/// is fetched again.
pub struct Refetched<T> {
    /// The `latest_order` it was fetched for.
    key: Option<i64>,
    shown: Option<T>,
    pending: Option<Pending<Option<T>>>,
    /// After a failed fetch: when to ask again.
    retry_at: Option<Instant>,
}

impl<T: Clone + Send + 'static> Refetched<T> {
    pub fn new(key: Option<i64>, pending: Pending<Option<T>>) -> Self {
        Self {
            key,
            shown: None,
            pending: Some(pending),
            retry_at: None,
        }
    }

    /// What there is now; asks again once `key` is another one. A failed
    /// fetch keeps what was there and asks again later.
    pub fn follow(
        &mut self,
        ctx: &egui::Context,
        key: Option<i64>,
        fetch: impl FnOnce() -> Pending<Option<T>>,
    ) -> Option<T> {
        if let Some(fetched) = poll(&mut self.pending) {
            if fetched.is_some() {
                self.shown = fetched;
                self.retry_at = None;
            } else {
                self.retry_at = Some(Instant::now() + RETRY_AFTER);
            }
        }
        let left = (self.retry_at).map(|at| at.saturating_duration_since(Instant::now()));
        let retry = left.is_some_and(|left| left.is_zero());
        if let Some(left) = left {
            ctx.request_repaint_after(left);
        }
        if (self.key != key || retry) && self.pending.is_none() {
            self.key = key;
            self.retry_at = None;
            self.pending = Some(fetch());
        }
        self.shown.clone()
    }
}

#[derive(Default)]
pub struct ShellState {
    /// The account the rest belongs to; `memory` is kept per account.
    pub account: Option<Uuid>,
    pub memory: HashMap<Uuid, Memory>,
    pub dialog: Option<Dialog>,
    /// channel → the overview card's messages.
    pub missed: HashMap<Uuid, Refetched<Vec<Message>>>,
    /// server → the overview's shared files.
    pub shared: HashMap<Uuid, Refetched<Vec<SharedFile>>>,
    /// server → how its welcome text shows.
    pub welcome: HashMap<Uuid, super::welcome::View>,
    /// The channel asked for last (GEL-178), until the server has it.
    pub creating_channel: Option<super::new_channel::Creating>,
    /// The new voice channel whose row is still to be shown.
    pub new_in_list: Option<super::new_channel::NewInList>,
    /// The location the route effects ran for last.
    pub effects_for: Option<String>,
    /// The first server, while its owner names it.
    pub first_server: Option<super::new_server::Form>,
    /// server → the invite link its first steps show.
    pub first_links: HashMap<Uuid, InviteState>,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The window sleeps until a failed fetch is tried again: each frame asks
    /// to be woken for it, not only the one that saw it fail.
    #[test]
    fn a_failed_fetch_wakes_the_window_to_try_again() {
        let ctx = egui::Context::default();
        let failed = || Pending::<Option<u8>>::thread(&ctx, || None, || None);
        let mut card = Refetched::new(None, failed());
        let mut frame = || {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                card.follow(ui.ctx(), None, failed);
            });
            out.textures_delta.clear();
            let wake = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            (card.retry_at.is_some(), wake)
        };
        while !frame().0 {
            std::thread::yield_now();
        }
        // The answer itself asks for the next frames.
        for _ in 0..5 {
            frame();
        }
        let (waits, wake) = frame();
        assert!(waits && wake <= RETRY_AFTER, "{wake:?}");
    }
}
