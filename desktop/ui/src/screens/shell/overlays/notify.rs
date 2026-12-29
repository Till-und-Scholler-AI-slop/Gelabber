//! The notifications of a server, category (GEL-171), channel or person: the
//! level, how long they are muted, and under "Mehr" what only a server has.
//! It opens as a menu at the conversation's bell, else as a dialog. Every
//! choice is saved at once. The row menus (row_menu.rs) offer the same
//! choices and share what is here.

use chrono::{DateTime, Datelike, Local, Utc};
use egui::{Id, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2};
use gelabber_client::{
    Channel, ChannelKind, ModeDuration, NotificationLevel, NotificationSetting,
    NotificationSettingBody, OpState, ReadScope, ReadTarget, SettingScope, SettingTarget,
};
use gelabber_i18n::{Locale, Text, common as common_texts, intl, notifications as texts, shell};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::icons::{self, Icon};
use crate::screens::chat::time::format_o_clock;
use crate::screens::settings::controls::{self, place, radio_mark};
use crate::screens::shell::common::{self, paint_mid};
use crate::text::{self, Block};
use crate::theme::{Theme, control, corner, space};
use crate::widgets::{
    Button, ButtonSize, Modal, Popover, eased, focus_ring, keyboard_focus, snap, unfold,
};

/// `NotificationTarget`.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub scope: SettingScope,
    pub id: Uuid,
    /// "#allgemein", a server's, a category's or a person's name.
    pub name: String,
    /// A server channel or a category inherits from this server.
    pub server: Option<Uuid>,
    pub dm: bool,
    /// Every conversation (the rail's home tile, whose menu only marks
    /// them read).
    pub all_dms: bool,
    /// A voice channel: its notifications are those of its chat (GEL-211),
    /// and its menu says so.
    pub voice_chat: bool,
    /// A forum: what is unread in it are the posts the user follows.
    pub forum: bool,
}

impl Target {
    pub fn server(id: Uuid, name: &str) -> Self {
        Self {
            scope: SettingScope::Server,
            id,
            name: name.to_owned(),
            server: None,
            dm: false,
            all_dms: false,
            voice_chat: false,
            forum: false,
        }
    }

    pub fn of_channel(server: Uuid, channel: &Channel) -> Self {
        let name = common::channel_tag(channel.kind, channel.name());
        Self {
            voice_chat: channel.kind == ChannelKind::Voice,
            forum: channel.kind.holds_posts(),
            ..Self::channel(channel.id, server, name)
        }
    }

    /// `name` is "#channel".
    pub fn channel(id: Uuid, server: Uuid, name: String) -> Self {
        Self {
            scope: SettingScope::Channel,
            id,
            name,
            server: Some(server),
            dm: false,
            all_dms: false,
            voice_chat: false,
            forum: false,
        }
    }

    pub fn category(id: Uuid, server: Uuid, name: String) -> Self {
        Self {
            scope: SettingScope::Category,
            ..Self::channel(id, server, name)
        }
    }

    pub fn dm(id: Uuid, name: String) -> Self {
        Self {
            scope: SettingScope::Channel,
            id,
            name,
            server: None,
            dm: true,
            all_dms: false,
            voice_chat: false,
            forum: false,
        }
    }

    pub fn all_dms() -> Self {
        Self {
            scope: SettingScope::Channel,
            id: Uuid::nil(),
            name: shell::rail_dms().into(),
            server: None,
            dm: false,
            all_dms: true,
            voice_chat: false,
            forum: false,
        }
    }
}

pub struct NotifyDialog {
    pub(super) target: Target,
    /// The bell it hangs from as a menu; a dialog without one.
    pub(super) bell: Option<Rect>,
    /// "Mehr" is unfolded.
    more: bool,
    /// When a save was sent whose answer is outstanding, and whether its
    /// op was seen running (an older answer may still be in the slot).
    saving: Option<(f64, bool)>,
    /// The setting when that save was sent: a changed one is its answer,
    /// even when the op ran between two frames.
    before: Setting,
    error: Option<&'static str>,
    /// `notifications` failures when that save was sent: a refusal can
    /// fail the op between two frames, before it is ever seen running.
    failures: u64,
    /// "Als gelesen markieren" was pressed and its answer is outstanding
    /// (op `MARK_OP`): the dialog closes once it is done.
    marking: bool,
}

/// The dialog's own op for marking read: no toast, it shows the failure
/// itself, like the web's `MarkRead`.
const MARK_OP: &str = "notify_read";

impl NotifyDialog {
    pub fn new(target: Target, bell: Option<Rect>) -> Self {
        Self {
            target,
            bell,
            more: false,
            saving: None,
            before: Setting::default(),
            error: None,
            failures: 0,
            marking: false,
        }
    }
}

/// Why a save did not go through, under the dialog's choices.
fn failure_text(e: &gelabber_client::ApiError) -> &'static str {
    if matches!(e, gelabber_client::ApiError::Api { code, .. } if code == "unknown_level") {
        // The client refused it: the stored level is newer than this app.
        shell::notify_unknown_level()
    } else if e.status() == Some(404) {
        texts::dialog_gone()
    } else {
        texts::dialog_not_saved()
    }
}

/// `MUTES` of notificationActions.ts: the length and its minutes (none:
/// until turned back on).
/// The presence modes offer the same lengths (GEL-199).
pub(crate) const MUTES: [(Text, Option<i64>); 7] = [
    mute(ModeDuration::QuarterHour),
    mute(ModeDuration::Hour),
    mute(ModeDuration::ThreeHours),
    mute(ModeDuration::EightHours),
    mute(ModeDuration::Day),
    mute(ModeDuration::ThreeDays),
    mute(ModeDuration::Forever),
];

/// A length's name and its minutes.
const fn mute(duration: ModeDuration) -> (Text, Option<i64>) {
    let name: Text = match duration {
        ModeDuration::QuarterHour => texts::mute_quarter_hour,
        ModeDuration::Hour => texts::mute_hour,
        ModeDuration::ThreeHours => texts::mute_three_hours,
        ModeDuration::EightHours => texts::mute_eight_hours,
        ModeDuration::Day => texts::mute_day,
        ModeDuration::ThreeDays => texts::mute_three_days,
        ModeDuration::Forever => texts::mute_forever,
    };
    (name, duration.minutes())
}

/// A presence mode's length, in the words of a mute.
pub(crate) fn duration_name(duration: ModeDuration) -> &'static str {
    (mute(duration).0)()
}

pub(crate) const LEVELS: [(NotificationLevel, Text); 3] = [
    (NotificationLevel::All, texts::level_all),
    (NotificationLevel::Mentions, texts::level_mentions),
    (NotificationLevel::None, texts::level_none),
];

pub(crate) fn level_name(level: NotificationLevel) -> &'static str {
    LEVELS
        .iter()
        .find(|(l, _)| *l == level)
        .map_or_else(texts::level_all, |(_, n)| n())
}

/// The own setting of a server or conversation; inheriting when absent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Setting {
    pub level: Option<NotificationLevel>,
    pub muted: bool,
    pub until: Option<DateTime<Utc>>,
    /// A server's: push when someone starts a call there (#616).
    pub voice: bool,
    /// A server's: its Lives announced or not, whatever the level
    /// (GEL-235); `None` follows the account and the level.
    pub live: Option<bool>,
    /// A server's: `@everyone` and `@here` alone are no mention (GEL-207).
    pub suppress_everyone: bool,
}

impl Setting {
    pub fn is_muted(&self, now: DateTime<Utc>) -> bool {
        self.muted && self.until.is_none_or(|u| u > now)
    }

    /// `muteState` of a save: muted for this long, or until turned back on.
    pub fn mute(&self, minutes: Option<i64>) -> NotificationSettingBody {
        NotificationSettingBody {
            level: self.level,
            muted: true,
            mute_minutes: minutes,
            voice: None,
            live: None,
            suppress_everyone: None,
        }
    }

    pub fn unmute(&self) -> NotificationSettingBody {
        NotificationSettingBody {
            level: self.level,
            muted: false,
            mute_minutes: None,
            voice: None,
            live: None,
            suppress_everyone: None,
        }
    }

    /// A new level (`None`: what [`Follows`] names) keeps a running mute
    /// and its end.
    pub fn with_level(
        &self,
        level: Option<NotificationLevel>,
        now: DateTime<Utc>,
    ) -> NotificationSettingBody {
        NotificationSettingBody {
            level,
            muted: self.muted,
            mute_minutes: self.minutes_left(now),
            voice: None,
            live: None,
            suppress_everyone: None,
        }
    }

    /// The voice push on or off; level and a running mute stay.
    pub fn with_voice(&self, voice: bool, now: DateTime<Utc>) -> NotificationSettingBody {
        NotificationSettingBody {
            level: self.level,
            muted: self.muted,
            mute_minutes: self.minutes_left(now),
            voice: Some(voice),
            live: None,
            suppress_everyone: None,
        }
    }

    /// The switch for `@everyone` and `@here` on or off (GEL-207); level, a
    /// running mute and the voice push stay.
    pub fn with_suppress(&self, on: bool, now: DateTime<Utc>) -> NotificationSettingBody {
        NotificationSettingBody {
            level: self.level,
            muted: self.muted,
            mute_minutes: self.minutes_left(now),
            voice: None,
            live: None,
            suppress_everyone: Some(on),
        }
    }

    /// The server's Live notices on or off (GEL-235), saved as its own
    /// choice whatever the level; level and a running mute stay.
    pub fn with_live(&self, live: bool, now: DateTime<Utc>) -> NotificationSettingBody {
        NotificationSettingBody {
            level: self.level,
            muted: self.muted,
            mute_minutes: self.minutes_left(now),
            voice: None,
            live: Some(live),
            suppress_everyone: None,
        }
    }

    /// Whether a server's Lives are announced (GEL-235): its own choice,
    /// else the account's switch and the level "all", its own or the
    /// server's default. A mute is shown apart.
    pub fn live_shown(&self, account: bool, default: NotificationLevel) -> bool {
        self.live.unwrap_or_else(|| {
            account
                && matches!(
                    self.level.unwrap_or(default),
                    NotificationLevel::All | NotificationLevel::Unknown
                )
        })
    }

    /// Saves this setting back at `now` (a menu change's "Rückgängig",
    /// GEL-195): its level and mute, a timed mute with what is left of its
    /// end, one whose end has passed as no mute. The voice push stays.
    pub fn restore(&self, now: DateTime<Utc>) -> NotificationSettingBody {
        let muted = self.is_muted(now);
        NotificationSettingBody {
            level: self.level,
            muted,
            mute_minutes: self.minutes_left(now).filter(|_| muted),
            voice: None,
            live: None,
            suppress_everyone: None,
        }
    }

    /// Minutes left of a running mute with an end, so a save keeps it.
    fn minutes_left(&self, now: DateTime<Utc>) -> Option<i64> {
        self.muted
            .then_some(self.until)
            .flatten()
            .map(|u| ((u - now).num_seconds() as f64 / 60.0).ceil().max(1.0) as i64)
    }
}

/// What a target without a level of its own follows (GEL-203), as the
/// server works it out: a channel its category's level (GEL-171); without
/// one, and a category, the server's own level, else the server's default;
/// a server its default.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Follows {
    Category(NotificationLevel),
    Server(NotificationLevel),
    Default(NotificationLevel),
}

impl Follows {
    pub fn level(self) -> NotificationLevel {
        match self {
            Self::Category(level) | Self::Server(level) | Self::Default(level) => level,
        }
    }

    /// The choice's label: "Wie die Kategorie (…)", "Wie der Server (…)",
    /// "Server-Standard: …".
    pub fn label(self) -> String {
        match self {
            Self::Category(level) => texts::level_inherit_category(level_name(level)),
            Self::Server(level) => texts::level_inherit(level_name(level)),
            Self::Default(level) => texts::level_server_default(level_name(level)),
        }
    }
}

/// What `target` follows without a level of its own; a conversation and
/// every DM have no such choice. A server not (yet) in the list counts as
/// "all".
pub(crate) fn follows(s: &gelabber_client::State, target: &Target) -> Option<Follows> {
    let default = |id| {
        s.server(id)
            .map_or(NotificationLevel::All, |v| v.default_notify_level)
    };
    if target.dm || target.all_dms {
        None
    } else if target.scope == SettingScope::Server {
        Some(Follows::Default(default(target.id)))
    } else {
        let server = target.server?;
        if let Some(level) = category_setting(s, target).and_then(|(_, own)| own.level) {
            return Some(Follows::Category(level));
        }
        let own = setting_of(s, SettingScope::Server, server).level;
        Some(Follows::Server(own.unwrap_or_else(|| default(server))))
    }
}

/// The category a channel `target` is in, with its setting.
fn category_setting(s: &gelabber_client::State, target: &Target) -> Option<(Uuid, Setting)> {
    if target.scope != SettingScope::Channel {
        return None;
    }
    let id = s.category_of(target.server?, target.id)?;
    Some((id, setting_of(s, SettingScope::Category, id)))
}

/// What a target is in and whose mute silences it too: its server
/// (GEL-199), or a channel's category (GEL-171).
#[derive(Clone, Debug)]
pub(crate) struct MutedAbove {
    pub scope: SettingScope,
    pub id: Uuid,
    pub name: String,
    pub setting: Setting,
}

/// The server or category whose mute silences `target` at `now`. The server
/// first: while it is muted, lifting the category's mute would change
/// nothing you notice.
pub(crate) fn muted_above(
    s: &gelabber_client::State,
    target: &Target,
    now: DateTime<Utc>,
) -> Option<MutedAbove> {
    let server = target.server?;
    let setting = setting_of(s, SettingScope::Server, server);
    if setting.is_muted(now) {
        return Some(MutedAbove {
            scope: SettingScope::Server,
            id: server,
            name: s.server(server).map(|v| v.name.clone()).unwrap_or_default(),
            setting,
        });
    }
    let (id, setting) = category_setting(s, target)?;
    let own = setting_of(s, target.scope, target.id);
    (own.level.is_none() && setting.is_muted(now)).then(|| MutedAbove {
        scope: SettingScope::Category,
        id,
        name: s
            .raw_detail(server)
            .and_then(|d| d.categories.iter().find(|c| c.id == id))
            .map(|c| c.name().to_owned())
            .unwrap_or_default(),
        setting,
    })
}

/// "Stumm bis 14:30 Uhr" or "Stumm, bis du es aufhebst".
pub(crate) fn muted_line(until: Option<DateTime<Utc>>) -> String {
    match until {
        Some(until) => texts::muted_until(&format_until(until)),
        None => texts::muted_until_unmuted().to_owned(),
    }
}

/// The crossed bell at the end of a channel's or conversation's row
/// (GEL-195) and its tooltip: a mute that holds, or else a channel's own
/// level "Nichts".
pub(crate) fn row_bell(
    muted: bool,
    until: Option<DateTime<Utc>>,
    own_level: Option<NotificationLevel>,
) -> Option<String> {
    if muted {
        Some(muted_line(until))
    } else {
        (own_level == Some(NotificationLevel::None)).then(|| texts::row_level_none().to_owned())
    }
}

/// A toast's "Rückgängig" (GEL-195): saves `before` back, with no notice
/// of its own.
pub(crate) fn undo(client: &gelabber_client::Client, before: &NotificationSetting) {
    let body = Setting::from(before).restore(client.http().server_now());
    client.set_notifications_from_menu(setting_target(before.scope, before.id), body, None);
}

/// What the target means to "Als gelesen markieren".
pub(crate) fn read_target(target: &Target) -> ReadTarget {
    if target.all_dms {
        return ReadTarget::All(ReadScope::Dms);
    }
    match target.scope {
        SettingScope::Server => ReadTarget::Server(target.id),
        SettingScope::Category => ReadTarget::Category(target.id),
        SettingScope::Channel if target.forum => ReadTarget::Forum(target.id),
        SettingScope::Channel => ReadTarget::Conversation(target.id),
    }
}

/// Whether the target has anything unread to mark read, muted or not.
pub(crate) fn has_unread(s: &gelabber_client::State, target: &Target) -> bool {
    s.read.values().any(|r| {
        r.unread_count > 0
            && match target.scope {
                _ if target.all_dms => r.server_id.is_none(),
                SettingScope::Server => r.server_id == Some(target.id),
                SettingScope::Category => {
                    r.server_id == target.server
                        && r.server_id
                            .and_then(|server| s.category_of(server, r.channel_id))
                            .is_some_and(|category| category == target.id)
                }
                SettingScope::Channel if target.forum => r.forum_id == Some(target.id),
                SettingScope::Channel => r.channel_id == target.id,
            }
    })
}

/// Whether any conversation has anything unread, muted or not.
pub(crate) fn anything_unread(s: &gelabber_client::State) -> bool {
    s.read.values().any(|r| r.unread_count > 0)
}

/// "Alles als gelesen markieren" (GEL-225): every conversation, then the
/// notice with "Rückgängig".
pub(crate) fn mark_everything_read(client: &gelabber_client::Client) {
    client.mark_read_with_undo(
        ReadTarget::All(ReadScope::All),
        texts::done_everything_read().into(),
    );
}

pub(crate) fn setting_target(scope: SettingScope, id: Uuid) -> SettingTarget {
    match scope {
        SettingScope::Server => SettingTarget::Server(id),
        SettingScope::Category => SettingTarget::Category(id),
        SettingScope::Channel => SettingTarget::Channel(id),
    }
}

pub(crate) fn setting_of(s: &gelabber_client::State, scope: SettingScope, id: Uuid) -> Setting {
    s.notification_settings
        .iter()
        .find(|r| r.scope == scope && r.id == id)
        .map(Setting::from)
        .unwrap_or_default()
}

impl From<&NotificationSetting> for Setting {
    fn from(r: &NotificationSetting) -> Self {
        Self {
            level: r.level,
            muted: r.muted,
            until: r.muted_until,
            voice: r.voice,
            live: r.live,
            suppress_everyone: r.suppress_everyone,
        }
    }
}

/// A server, or a category (GEL-171) or channel of one, with a setting of
/// its own (GEL-207).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OwnSetting {
    pub scope: SettingScope,
    pub id: Uuid,
    /// "#allgemein"; the name alone of anything but a text channel.
    pub name: String,
    /// Its level's name, or what it follows.
    pub level: String,
    pub setting: Setting,
}

/// The categories and channels of `server` with a setting of their own, in
/// the sidebar's order. One the member does not see or that is gone is not
/// in the server's detail, and so not listed.
pub(crate) fn own_settings(s: &gelabber_client::State, server: Uuid) -> Vec<OwnSetting> {
    use crate::screens::shell::channel_sidebar::{Listed, listed};
    let Some(detail) = s.raw_detail(server) else {
        return Vec::new();
    };
    listed(detail)
        .into_iter()
        .filter_map(|item| {
            let target = match item {
                Listed::Category(c) => Target::category(c.id, server, c.name().to_owned()),
                Listed::Channel(c) => Target::of_channel(server, c),
                Listed::Section | Listed::Empty => return None,
            };
            own_setting(s, target)
        })
        .collect()
}

/// The servers with a setting of their own, in the rail's order (GEL-210).
pub(crate) fn own_server_settings(s: &gelabber_client::State) -> Vec<OwnSetting> {
    s.servers
        .iter()
        .filter_map(|server| {
            let target = Target::server(server.id, &server.name);
            own_setting(s, target)
        })
        .collect()
}

/// The setting `target` has of its own, if it has one.
fn own_setting(s: &gelabber_client::State, target: Target) -> Option<OwnSetting> {
    let setting = s
        .notification_settings
        .iter()
        .find(|r| r.scope == target.scope && r.id == target.id)
        .map(Setting::from)?;
    let level = match setting.level {
        Some(level) => level_name(level).to_owned(),
        None => follows(s, &target).map(Follows::label).unwrap_or_default(),
    };
    Some(OwnSetting {
        scope: target.scope,
        id: target.id,
        name: target.name,
        level,
        setting,
    })
}

/// A reset from a server's dialog: the category or channel follows what is
/// above it again.
fn reset_body() -> NotificationSettingBody {
    NotificationSettingBody {
        level: None,
        muted: false,
        mute_minutes: None,
        voice: None,
        live: None,
        suppress_everyone: None,
    }
}

pub fn show(ui: &mut Ui, app: &mut AppCtx, d: &mut NotifyDialog) -> bool {
    let ctx = ui.ctx().clone();
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let now = app.client.http().server_now();
    let target = d.target.clone();
    let server_scope = target.scope == SettingScope::Server && !target.all_dms;
    let (own, above, follows, op, failures, unread, marked, account_live, inside) =
        app.client.with_state(|s| {
            (
                setting_of(s, target.scope, target.id),
                muted_above(s, &target, now),
                follows(s, &target),
                s.op("notifications").cloned(),
                s.failures("notifications"),
                has_unread(s, &target),
                s.op(MARK_OP).cloned(),
                s.notification_privacy.is_none_or(|p| p.live_notices),
                if server_scope {
                    own_settings(s, target.id)
                } else {
                    Vec::new()
                },
            )
        });
    // Marking read: closes once done, stays open with the error otherwise.
    if d.marking {
        match marked {
            Some(OpState::Pending) => ctx.request_repaint(),
            Some(OpState::Failed(_)) => {
                d.marking = false;
                d.error = Some(texts::dialog_not_saved());
            }
            // Done. `run` sets the op to pending as it starts, so an
            // earlier answer in the slot is never taken for this one.
            _ => return false,
        }
    }
    let time = ctx.input(|i| i.time);
    if let Some((since, seen)) = d.saving.as_mut() {
        let stale = time - *since > 1.5;
        match op {
            Some(OpState::Failed(e)) if *seen || failures != d.failures => {
                d.saving = None;
                d.error = Some(failure_text(&e));
            }
            Some(OpState::Pending) => *seen = true,
            _ if *seen || stale || own != d.before => d.saving = None,
            _ => ctx.request_repaint(),
        }
    }
    let saving = d.saving.is_some();
    let mut choice = Choice::default();
    let mut content = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if !target.dm {
            legend(ui, texts::dialog_level_legend());
            let inherited = follows.map(Follows::level);
            let shown = own.level.or(inherited).unwrap_or_default();
            for (level, name) in LEVELS {
                let standard = inherited == Some(level);
                let label = match standard {
                    true => texts::level_standard(name()),
                    false => name().to_owned(),
                };
                if radio_row(ui, &label, shown == level, saving) {
                    // The standard goes on following what it comes from.
                    let level = (!standard).then_some(level);
                    choice.save = Some(own.with_level(level, now));
                }
            }
            ui.add_space(space::S4);
        }
        if let Some(body) = mute_field(ui, &own, now, saving) {
            choice.save = Some(body);
        }
        if let Some(above) = &above {
            ui.add_space(space::S2);
            let note = match above.scope {
                SettingScope::Category => texts::dialog_category_muted(),
                _ => texts::dialog_server_muted(),
            };
            text::label(ui, note, text::META, c.muted);
        }
        if server_scope {
            ui.add_space(space::S3);
            more_row(ui, &mut d.more);
            unfold(ui, Id::unique("notify-more"), d.more, |ui| {
                let default = follows.map_or(NotificationLevel::All, Follows::level);
                let live = own.live_shown(account_live, default);
                server_extras(ui, &own, live, &inside, now, saving, &mut choice);
            });
        }
        if let Some(error) = d.error {
            ui.add_space(space::S3);
            let block = Block::wrapped(ui, error, text::META, c.danger, ui.available_width());
            let shown = text::show(ui, &block);
            crate::widgets::announce(&shown, egui::Role::Alert, error);
        }
        // Like the row menu's entry, it is there for something unread.
        if unread {
            ui.add_space(space::S4);
            let mark = Button::new(texts::dialog_mark_read()).small();
            choice.mark = ui.add(mark.disabled(d.marking)).clicked();
        }
    };
    let keep = match d.bell {
        Some(bell) => Popover::new(Id::unique("gelabber-bell-menu"), bell)
            .also_inside(Some(bell))
            .align_end()
            .min_width(MENU)
            .max_width(MENU)
            .padding(0.0)
            .show(&ctx, |ui| {
                let margin = egui::Margin::same(space::S4 as i8);
                egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    ui.set_width(MENU - 2.0 * space::S4 - 2.0);
                    content(ui);
                });
            })
            .is_some(),
        None => {
            let title = texts::dialog_title_for(&target.name);
            let modal = Modal::new("notification-settings", &title);
            controls::select_takes_escape(&ctx, MUTE);
            !modal.show(&ctx, content, None).close_requested
        }
    };
    if choice.mark {
        app.client.mark_target_read(MARK_OP, read_target(&target));
        d.marking = true;
        d.error = None;
        ctx.request_repaint();
    }
    let sent = choice
        .save
        .map(|body| (setting_target(target.scope, target.id), body))
        .or_else(|| choice.reset.map(|to| (to, reset_body())));
    if let Some((to, body)) = sent {
        app.client.set_notifications(to, body);
        d.saving = Some((time, false));
        d.before = own;
        d.error = None;
        d.failures = failures;
    }
    if choice.to_settings {
        crate::screens::settings::go(&ctx, app, "/settings/notifications");
    }
    keep && !choice.to_settings
}

/// How wide the bell's menu is.
const MENU: f32 = 288.0;

/// The field "Stummschalten".
const MUTE: &str = "notify-mute";

/// What was pressed.
#[derive(Default)]
struct Choice {
    save: Option<NotificationSettingBody>,
    reset: Option<SettingTarget>,
    mark: bool,
    to_settings: bool,
}

fn legend(ui: &mut Ui, title: &str) {
    let c = Theme::of(ui.ctx()).c;
    text::label(ui, title, text::UI.weight(600.0), c.text);
    ui.add_space(space::S1);
}

/// "Stummschalten": off, the end of a running mute, or for how long.
fn mute_field(
    ui: &mut Ui,
    own: &Setting,
    now: DateTime<Utc>,
    saving: bool,
) -> Option<NotificationSettingBody> {
    const OFF: &str = "off";
    const NOW: &str = "now";
    let muted = own.is_muted(now);
    let mut options = vec![(OFF.to_owned(), texts::mute_off().to_owned())];
    if muted {
        options.push((NOW.to_owned(), muted_line(own.until)));
    }
    options.extend(
        MUTES
            .iter()
            .enumerate()
            // Muted until lifted, it cannot be so again.
            .filter(|(_, (_, minutes))| !muted || own.until.is_some() || minutes.is_some())
            .map(|(i, (name, _))| (i.to_string(), name().to_owned())),
    );
    legend(ui, texts::dialog_mute());
    let mut picked = if muted { NOW } else { OFF }.to_owned();
    let changed = ui
        .add_enabled_ui(!saving, |ui| {
            controls::select_named(ui, MUTE, Some(texts::dialog_mute()), &options, &mut picked)
        })
        .inner;
    if !changed {
        return None;
    }
    match picked.parse::<usize>() {
        Ok(i) => Some(own.mute(MUTES[i].1)),
        Err(_) => (picked == OFF).then(|| own.unmute()),
    }
}

/// "Mehr", which unfolds what is under it.
fn more_row(ui: &mut Ui, open: &mut bool) {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let size = Vec2::new(ui.available_width(), control::MD);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let label = common_texts::more();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, *open, label)
    });
    let shown = rect.expand2(Vec2::new(space::S2, 0.0));
    let none = egui::Color32::TRANSPARENT;
    let fill = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered(),
        none,
        c.hover,
    );
    ui.painter()
        .rect_filled(shown, corner(theme.radius.sm), fill);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_inset(ui.painter(), shown, theme.radius.sm, &theme);
    }
    let block = Block::single(ui, label, text::UI.weight(600.0), c.text);
    paint_mid(ui.painter(), &block, rect.left(), rect.center().y);
    let at = Rect::from_center_size(pos2(rect.right() - 8.0, rect.center().y), Vec2::splat(16.0));
    match *open {
        true => icons::paint_rotated(ui.painter(), Icon::Chevron, at.min, 16.0, c.muted),
        false => icons::paint(ui.painter(), Icon::Chevron, at.min, 16.0, c.muted),
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        *open = !*open;
    }
}

/// What only a server has: the switch for `@everyone` and `@here`
/// (GEL-207), the push for calls (#616), its Live notices (GEL-235), and its
/// categories and channels with a setting of their own.
fn server_extras(
    ui: &mut Ui,
    own: &Setting,
    live: bool,
    inside: &[OwnSetting],
    now: DateTime<Utc>,
    saving: bool,
    choice: &mut Choice,
) {
    let switch = |ui: &mut Ui, id: &str, label: &str, mut on: bool| {
        controls::switch_row_open(ui, id, label, None, &mut on, saving).then_some(on)
    };
    let label = texts::suppress_everyone();
    if let Some(on) = switch(ui, "notify-suppress", label, own.suppress_everyone) {
        choice.save = Some(own.with_suppress(on, now));
    }
    if let Some(on) = switch(ui, "notify-voice", texts::voice_call(), own.voice) {
        choice.save = Some(own.with_voice(on, now));
    }
    // What holds now, the account's and the level's included; a change is
    // the server's own.
    if let Some(on) = switch(ui, "notify-live", texts::live_notices(), live) {
        choice.save = Some(own.with_live(on, now));
    }
    if !inside.is_empty() {
        ui.add_space(space::S3);
        legend(ui, texts::dialog_channels_legend());
        for row in inside {
            let name = texts::dialog_channel_reset_label(&row.name);
            let button = Button::new(texts::dialog_channel_reset())
                .name(&name)
                .disabled(saving);
            if own_setting_row(ui, row, now, button) {
                choice.reset = Some(setting_target(row.scope, row.id));
            }
        }
    }
    ui.add_space(space::S2);
    if controls::link_line(ui, "notify-all", texts::dialog_all_settings()) {
        choice.to_settings = true;
    }
}

/// What has a setting of its own (GEL-207): its name, its level and a
/// running mute in muted meta lines under it, and `button` on the right.
/// Whether that was pressed.
pub(crate) fn own_setting_row(
    ui: &mut Ui,
    row: &OwnSetting,
    now: DateTime<Utc>,
    button: Button<'_>,
) -> bool {
    let button = button.size(ButtonSize::Sm);
    let muted = row.setting.is_muted(now);
    let mute = muted.then(|| muted_line(row.setting.until));
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let button_w = button.natural_width(ui);
    let text_w = (width - button_w - 12.0).max(0.0);
    let lines: Vec<(&str, Block)> = [(row.name.as_str(), text::UI, c.text)]
        .into_iter()
        .chain(
            [Some(row.level.as_str()), mute.as_deref()]
                .into_iter()
                .flatten()
                .map(|t| (t, text::META, c.muted)),
        )
        .map(|(t, style, color)| (t, Block::wrapped(ui, t, style, color, text_w)))
        .collect();
    let content = lines.iter().map(|(_, b)| b.height() + 2.0).sum::<f32>() - 2.0;
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(width, (content + 8.0).max(36.0)), Sense::hover());
    let mut top = rect.center().y - content / 2.0;
    for (i, (line, block)) in lines.iter().enumerate() {
        let at = Rect::from_min_size(
            pos2(rect.left(), top),
            Vec2::new(block.width(), block.height()),
        );
        block.paint(ui.painter(), at.min);
        let id = ui.scope_id().with(("notify-own-channel", row.id, i));
        crate::widgets::announce(
            &ui.interact(at, id, Sense::hover()),
            egui::Role::Label,
            line,
        );
        top += block.height() + 2.0;
    }
    let at = Rect::from_min_size(
        pos2(rect.right() - button_w, rect.center().y - 16.0),
        Vec2::new(button_w, 32.0),
    );
    let at = UiBuilder::new()
        .max_rect(at)
        .id_salt(("notify-own-button", row.id));
    place(ui, at, |ui| ui.add(button).clicked())
}

/// A `RadioCard` whose description is optional.
pub(crate) fn radio_card(
    ui: &mut Ui,
    label: &str,
    desc: Option<&str>,
    checked: bool,
    disabled: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let text_w = width - 2.0 - 24.0 - 20.0 - 12.0;
    let l = Block::wrapped(ui, label, text::UI, c.text, text_w);
    let d = desc.map(|d| Block::wrapped(ui, d, text::META, c.muted, text_w));
    let text_h = l.height() + d.as_ref().map_or(0.0, |d| 2.0 + d.height());
    // The radio sits 1px down; the row is as tall as the taller column.
    let h = 2.0 + 24.0 + text_h.max(21.0);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, h.max(44.0)), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, !disabled, checked, label)
    });
    if let Some(desc) = desc {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(desc));
    }
    let hover = eased(
        ui.ctx(),
        response.id.with("hover"),
        response.hovered() && !disabled,
        c.panel,
        c.hover,
    );
    let (fill, border) = if checked {
        (c.selected, c.text)
    } else {
        (hover, c.border_strong)
    };
    let alpha = if disabled { 0.6 } else { 1.0 };
    let painter = ui.painter().clone();
    let shown = snap(ui.ctx(), rect);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        focus_ring(&painter, shown, theme.radius.sm, &theme);
    }
    painter.rect(
        shown,
        corner(theme.radius.sm),
        fill.gamma_multiply(alpha),
        Stroke::new(1.0, border.gamma_multiply(alpha)),
        StrokeKind::Inside,
    );
    radio_mark(ui, pos2(rect.left() + 13.0, rect.top() + 14.0), checked);
    l.paint(&painter, pos2(rect.left() + 45.0, rect.top() + 13.0));
    if let Some(d) = d {
        d.paint(
            &painter,
            pos2(rect.left() + 45.0, rect.top() + 13.0 + l.height() + 2.0),
        );
    }
    if response.hovered() && !disabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked() && !checked
}

/// A radio in a plain list: the label after its mark, without a box. True
/// when it was chosen.
pub(crate) fn radio_row(ui: &mut Ui, label: &str, checked: bool, disabled: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let c = &theme.c;
    let width = ui.available_width();
    let inset = 20.0 + space::S3;
    let l = Block::wrapped(ui, label, text::UI, c.text, width - inset - space::S2);
    let height = (l.height() + 2.0 * space::S2).max(control::MD);
    let sense = if disabled {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, !disabled, checked, label)
    });
    let shown = snap(ui.ctx(), rect.expand2(Vec2::new(space::S2, 0.0)));
    let over = response.hovered() && !disabled;
    let none = egui::Color32::TRANSPARENT;
    let fill = eased(ui.ctx(), response.id.with("hover"), over, none, c.hover);
    let painter = ui.painter().clone();
    painter.rect_filled(shown, corner(theme.radius.sm), fill);
    if response.has_focus() && keyboard_focus(ui.ctx()) {
        crate::widgets::focus_ring_inset(&painter, shown, theme.radius.sm, &theme);
    }
    radio_mark(ui, pos2(rect.left(), rect.center().y - 10.0), checked);
    l.paint(
        &painter,
        pos2(rect.left() + inset, rect.center().y - l.height() / 2.0),
    );
    if over {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked() && !checked
}

/// `formatUntil`: "14:30 Uhr" today, else "Mi., 5. Nov., 14:30 Uhr"
/// ("14:30", "Wed 5 Nov, 14:30" in English), on a 12-hour clock "2:30 PM".
fn format_until(until: DateTime<Utc>) -> String {
    let local = until.with_timezone(&Local);
    let today = Local::now().date_naive();
    let time = format_o_clock(until);
    if local.date_naive() == today {
        time
    } else {
        let weekday = intl::weekday_name(local.weekday().num_days_from_monday(), true);
        let month = intl::month_name(local.month(), true);
        let day = local.day();
        // `weekday: short, day: numeric, month: short` in de-DE / en-GB.
        let date = match gelabber_i18n::get() {
            Locale::De => format!("{weekday}, {day}. {month}"),
            Locale::En => format!("{weekday} {day} {month}"),
        };
        format!("{date}, {time}")
    }
}

#[cfg(test)]
mod tests {
    use crate::app::testkit::{
        ALLGEMEIN, FakeApi, HOME, Reply, click, click_role, launcher, wait_for_label,
        wait_for_text, workspace,
    };
    use crate::platform::paths::testing::TempConfig;
    use egui_kittest::kittest::{NodeT, Queryable};

    /// GEL-195: a muted row shows the crossed bell with its mute's end, a
    /// channel whose own level is "Nichts" with that level; a mute wins,
    /// and a row with neither has no bell.
    #[test]
    fn a_row_bell_says_its_mute_or_its_level_none() {
        use chrono::TimeZone;
        use gelabber_client::NotificationLevel;
        let none = Some(NotificationLevel::None);
        let until = chrono::Local
            .with_ymd_and_hms(2026, 12, 17, 23, 59, 0)
            .unwrap()
            .with_timezone(&chrono::Utc);
        assert_eq!(
            super::row_bell(true, None, None).as_deref(),
            Some("Stumm, bis du es aufhebst")
        );
        assert_eq!(
            super::row_bell(true, Some(until), none),
            Some(super::muted_line(Some(until)))
        );
        assert!(super::muted_line(Some(until)).starts_with("Stumm bis "));
        assert_eq!(
            super::row_bell(false, None, none).as_deref(),
            Some("Benachrichtigungen: Nichts")
        );
        assert_eq!(super::row_bell(false, None, None), None);
        assert_eq!(
            super::row_bell(false, None, Some(NotificationLevel::Mentions)),
            None
        );
    }

    /// Chooses `length` in "Stummschalten".
    fn mute(h: &mut egui_kittest::Harness<'_, crate::Launcher>, length: &str) {
        use egui::accesskit::Role;
        click_role(h, Role::ComboBox, "Stummschalten");
        click_role(h, Role::ListBoxOption, length);
    }

    /// A level a newer server stored is never saved back: the client
    /// refuses at once, and the dialog says why instead of going quiet.
    #[test]
    fn a_refused_save_says_why() {
        let _config = TempConfig::new("notify-unknown-level");
        let api = FakeApi::start(true, |method, path, _| match (method, path) {
            ("GET", "/notification-settings") => Some(Reply::json(serde_json::json!([{
                "scope": "channel", "id": ALLGEMEIN, "level": "digest",
                "muted": false, "muted_until": null, "voice": false, "live": null,
                "suppress_everyone": false
            }]))),
            _ => workspace(method, path),
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        click(&mut harness, "Benachrichtigungen für #allgemein");
        mute(&mut harness, "15 Minuten");
        wait_for_text(
            &mut harness,
            "Diese Stufe kennt diese Version von Gelabber nicht.",
        );
        assert!(api.seen.lock().iter().all(|r| !r.starts_with("PUT")));
    }

    /// GEL-203: a server's dialog marks the default its owner chose and
    /// checks it while the member has no level of their own; picking "Alle
    /// Nachrichten" saves "all", and picking the default again no level.
    #[test]
    fn a_servers_dialog_names_its_default() {
        use crate::screens::shell::overlays::{notify::Target, open_notifications};
        use egui::accesskit::Toggled;
        use std::sync::{Arc, Mutex};

        let _config = TempConfig::new("notify-server-default");
        let stored = Arc::new(Mutex::new(serde_json::Value::Null));
        let store = stored.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let settings = format!("/servers/{HOME}/notification-settings");
            let row = |level: &serde_json::Value| {
                serde_json::json!({
                    "scope": "server", "id": HOME, "level": level,
                    "muted": false, "muted_until": null, "voice": false, "live": null,
                    "suppress_everyone": false
                })
            };
            match (method, path) {
                ("PUT", p) if p == settings => {
                    let sent: serde_json::Value = serde_json::from_str(body).expect("json");
                    *store.lock().expect("lock") = sent["level"].clone();
                    return Some(Reply::json(row(&sent["level"])));
                }
                ("GET", "/notification-settings") => {
                    let level = store.lock().expect("lock").clone();
                    return Some(Reply::json(serde_json::json!([row(&level)])));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            match (method, path) {
                ("GET", "/servers") => reply.body[0]["default_notify_level"] = "mentions".into(),
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    reply.body["default_notify_level"] = "mentions".into();
                }
                _ => {}
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        let home = HOME.parse().expect("id");
        open_notifications(&harness.ctx, Target::server(home, "Wohnzimmer"));
        wait_for_label(&mut harness, "Nur @Erwähnungen (Standard)");
        let toggled = |h: &egui_kittest::Harness<'_, _>, label: &str| {
            h.get_by_label(label).accesskit_node().toggled()
        };
        assert_eq!(
            toggled(&harness, "Nur @Erwähnungen (Standard)"),
            Some(Toggled::True)
        );
        assert_eq!(toggled(&harness, "Alle Nachrichten"), Some(Toggled::False));
        click(&mut harness, "Alle Nachrichten");
        crate::app::testkit::wait_for(&mut harness, "the level to be saved", |h| {
            h.query_by_label("Alle Nachrichten")
                .is_some_and(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        });
        assert_eq!(*stored.lock().expect("lock"), serde_json::json!("all"));
        let standard = "Nur @Erwähnungen (Standard)";
        assert_eq!(toggled(&harness, standard), Some(Toggled::False));
        click(&mut harness, standard);
        crate::app::testkit::wait_for(&mut harness, "the default again", |h| {
            h.query_by_label(standard)
                .is_some_and(|n| n.accesskit_node().toggled() == Some(Toggled::True))
        });
        assert!(stored.lock().expect("lock").is_null());
    }

    /// GEL-235: a server's "Live-Hinweise" shows what holds, here off by
    /// the default "Nur @Erwähnungen", and turning it on saves the
    /// server's own choice, level and mute as they were.
    #[test]
    fn a_servers_live_notices_save_its_own_choice() {
        use crate::screens::shell::overlays::{notify::Target, open_notifications};
        use egui::accesskit::Toggled;
        use std::sync::{Arc, Mutex};

        let _config = TempConfig::new("notify-server-live");
        let sent = Arc::new(Mutex::new(serde_json::Value::Null));
        let store = sent.clone();
        let api = FakeApi::start(true, move |method, path, body| {
            let settings = format!("/servers/{HOME}/notification-settings");
            let row = |live: &serde_json::Value| {
                serde_json::json!({
                    "scope": "server", "id": HOME, "level": null,
                    "muted": false, "muted_until": null, "voice": false, "live": live,
                    "suppress_everyone": false
                })
            };
            match (method, path) {
                ("PUT", p) if p == settings => {
                    let body: serde_json::Value = serde_json::from_str(body).expect("json");
                    *store.lock().expect("lock") = body.clone();
                    return Some(Reply::json(row(&body["live"])));
                }
                ("GET", "/notification-settings") => {
                    let live = store.lock().expect("lock")["live"].clone();
                    return Some(Reply::json(serde_json::json!([row(&live)])));
                }
                _ => {}
            }
            let mut reply = workspace(method, path)?;
            match (method, path) {
                ("GET", "/servers") => reply.body[0]["default_notify_level"] = "mentions".into(),
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    reply.body["default_notify_level"] = "mentions".into();
                }
                _ => {}
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        open_notifications(
            &harness.ctx,
            Target::server(HOME.parse().expect("id"), "Wohnzimmer"),
        );
        click(&mut harness, "Mehr");
        let toggled = |h: &egui_kittest::Harness<'_, _>| switched(h, "Live-Hinweise");
        crate::app::testkit::wait_for(&mut harness, "the default to count", |h| {
            toggled(h) == Some(Toggled::False)
        });
        switch(&mut harness, "Live-Hinweise");
        crate::app::testkit::wait_for(&mut harness, "the choice to be saved", |h| {
            toggled(h) == Some(Toggled::True)
        });
        assert_eq!(
            *sent.lock().expect("lock"),
            serde_json::json!({"level": null, "muted": false, "live": true})
        );
    }

    /// The settings API of the stand-in: `rows` as `GET` answers them, and
    /// each `PUT` (path and body) kept in `sent`. A `PUT` replaces its
    /// target's row with what it sent, or drops it once it inherits.
    fn settings_api(
        rows: serde_json::Value,
        sent: std::sync::Arc<std::sync::Mutex<Vec<(String, serde_json::Value)>>>,
    ) -> FakeApi {
        use std::sync::{Arc, Mutex};
        let rows = Arc::new(Mutex::new(rows));
        FakeApi::start(true, move |method, path, body| match (method, path) {
            ("GET", "/notification-settings") => {
                Some(Reply::json(rows.lock().expect("lock").clone()))
            }
            ("PUT", p) if p.ends_with("/notification-settings") => {
                let body: serde_json::Value = serde_json::from_str(body).expect("json");
                sent.lock()
                    .expect("lock")
                    .push((p.to_owned(), body.clone()));
                let id = p.split('/').nth(2).expect("id").to_owned();
                let mut rows = rows.lock().expect("lock");
                let list = rows.as_array_mut().expect("list");
                let at = list.iter().position(|r| r["id"] == id).expect("row");
                let row = &mut list[at];
                for key in ["level", "muted", "voice", "suppress_everyone"] {
                    if let Some(value) = body.get(key) {
                        row[key] = value.clone();
                    }
                }
                let answer = row.clone();
                if answer["level"].is_null() && answer["muted"] == false {
                    list.remove(at);
                }
                Some(Reply::json(answer))
            }
            _ => workspace(method, path),
        })
    }

    fn row(scope: &str, id: &str, level: &str, muted: bool) -> serde_json::Value {
        serde_json::json!({
            "scope": scope, "id": id,
            "level": if level.is_empty() { serde_json::Value::Null } else { level.into() },
            "muted": muted, "muted_until": null, "voice": scope == "server",
            "suppress_everyone": false
        })
    }

    /// The state of the switch `label`; its row says the same.
    fn switched(
        h: &egui_kittest::Harness<'_, crate::Launcher>,
        label: &str,
    ) -> Option<egui::accesskit::Toggled> {
        let node = h.query_all_by_label(label).next()?;
        node.accesskit_node().toggled()
    }

    fn switch(h: &mut egui_kittest::Harness<'_, crate::Launcher>, label: &str) {
        crate::app::testkit::click_node(h, label, |h| {
            h.query_all_by_label(label)
                .next()
                .map(crate::app::testkit::id_of)
        });
    }

    /// Opens Wohnzimmer's dialog with "Mehr" unfolded.
    fn open_server(harness: &mut egui_kittest::Harness<'static, crate::setup::Launcher>) {
        use crate::screens::shell::overlays::{notify::Target, open_notifications};
        wait_for_label(harness, "Benachrichtigungen für #allgemein");
        open_notifications(
            &harness.ctx,
            Target::server(HOME.parse().expect("id"), "Wohnzimmer"),
        );
        click(harness, "Mehr");
        wait_for_label(harness, "Alle Benachrichtigungseinstellungen");
    }

    /// GEL-207: the server's switch for `@everyone` and `@here` saves only
    /// itself and keeps the level, the mute and the voice push.
    #[test]
    fn the_everyone_switch_keeps_the_rest_of_the_setting() {
        use egui::accesskit::Toggled;
        use std::sync::{Arc, Mutex};
        let _config = TempConfig::new("notify-suppress");
        let sent = Arc::new(Mutex::new(Vec::new()));
        let api = settings_api(
            serde_json::json!([row("server", HOME, "mentions", false)]),
            sent.clone(),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        open_server(&mut harness);
        let label = "@everyone und @here ignorieren";
        assert_eq!(switched(&harness, label), Some(Toggled::False));
        switch(&mut harness, label);
        crate::app::testkit::wait_for(&mut harness, "the save", |_| {
            !sent.lock().expect("lock").is_empty()
        });
        assert_eq!(
            *sent.lock().expect("lock"),
            vec![(
                format!("/servers/{HOME}/notification-settings"),
                serde_json::json!({"level": "mentions", "muted": false, "suppress_everyone": true})
            )]
        );
        crate::app::testkit::wait_for(&mut harness, "the switch to show it", |h| {
            switched(h, label) == Some(Toggled::True)
        });
    }

    /// GEL-207: the server's dialog lists its channels with a setting of
    /// their own in the sidebar's order, each with its level (or what it
    /// follows) and a running mute; a channel of another server is not
    /// listed.
    #[test]
    fn a_servers_dialog_lists_its_channels_with_their_own_setting() {
        use std::sync::{Arc, Mutex};
        let _config = TempConfig::new("notify-own-channels");
        // The workspace's #musik, and a channel of another server.
        const MUSIK: &str = "00000000-0000-4000-8000-0000000000c4";
        let elsewhere = "00000000-0000-4000-8000-0000000000f7";
        let api = settings_api(
            serde_json::json!([
                row("channel", elsewhere, "all", false),
                row("channel", MUSIK, "none", false),
                row("channel", ALLGEMEIN, "", true),
            ]),
            Arc::new(Mutex::new(Vec::new())),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        open_server(&mut harness);
        wait_for_label(&mut harness, "#allgemein zurücksetzen");
        let resets: Vec<String> = harness
            .query_all_by_label_contains(" zurücksetzen")
            .map(|n| n.accesskit_node().label().unwrap_or_default())
            .collect();
        assert_eq!(resets, ["#allgemein zurücksetzen", "#musik zurücksetzen"]);
        let top = |label: &str| harness.get_by_label(label).rect().min.y;
        let allgemein = top("#allgemein zurücksetzen");
        let musik = top("#musik zurücksetzen");
        assert!(allgemein < musik);
        let rows = |label: &str| {
            harness
                .query_all_by_label(label)
                .map(|n| n.rect().min.y)
                .filter(|y| (allgemein - 40.0..musik + 40.0).contains(y))
                .count()
        };
        assert_eq!(rows("Wie der Server (Alle Nachrichten)"), 1);
        assert_eq!(rows("Stumm, bis du es aufhebst"), 1);
        assert_eq!(rows("Nichts"), 1);
    }

    /// GEL-207: "Zurücksetzen" lets the channel follow its server again,
    /// unmuted; with none left the dialog has no list of them.
    #[test]
    fn a_reset_channel_follows_the_server_again() {
        use std::sync::{Arc, Mutex};
        let _config = TempConfig::new("notify-reset-channel");
        let sent = Arc::new(Mutex::new(Vec::new()));
        let api = settings_api(
            serde_json::json!([row("channel", ALLGEMEIN, "mentions", true)]),
            sent.clone(),
        );
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        open_server(&mut harness);
        click(&mut harness, "#allgemein zurücksetzen");
        crate::app::testkit::wait_for(&mut harness, "the reset", |_| {
            !sent.lock().expect("lock").is_empty()
        });
        assert_eq!(
            *sent.lock().expect("lock"),
            vec![(
                format!("/channels/{ALLGEMEIN}/notification-settings"),
                serde_json::json!({"level": null, "muted": false})
            )]
        );
        crate::app::testkit::wait_for(&mut harness, "the list to go", |h| {
            h.query_by_label("Eigene Einstellungen").is_none()
        });
    }

    /// A channel follows its server's default while the server has no
    /// level of its own (GEL-203).
    #[test]
    fn a_channel_follows_the_servers_default() {
        let _config = TempConfig::new("notify-channel-default");
        let api = FakeApi::start(true, |method, path, _| {
            let mut reply = workspace(method, path)?;
            match (method, path) {
                ("GET", "/servers") => reply.body[0]["default_notify_level"] = "mentions".into(),
                ("GET", p) if p == format!("/servers/{HOME}") => {
                    reply.body["default_notify_level"] = "mentions".into();
                }
                _ => {}
            }
            Some(reply)
        });
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        click(&mut harness, "Benachrichtigungen für #allgemein");
        wait_for_label(&mut harness, "Nur @Erwähnungen (Standard)");
    }

    /// The read row of #allgemein: `unread` unread messages.
    fn allgemein_unread(unread: i64) -> serde_json::Value {
        serde_json::json!({
            "channel_id": ALLGEMEIN, "server_id": HOME, "read_message_id": null,
            "read_at": null, "read_order": null,
            "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
            "suppress_everyone": false, "content_hidden": false,
            "unread_count": unread, "mention_count": 0, "level": "all",
            "muted": false, "muted_until": null
        })
    }

    /// What the open menu always has.
    const OPEN: &str = "Alle Nachrichten (Standard)";

    /// "Als gelesen markieren" is there for something unread; the bell opens
    /// and closes its menu.
    #[test]
    fn mark_read_waits_for_something_unread() {
        let _config = TempConfig::new("notify-mark-read-idle");
        let api = FakeApi::start(true, |method, path, _| workspace(method, path));
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        click(&mut harness, "Benachrichtigungen für #allgemein");
        wait_for_label(&mut harness, OPEN);
        assert!(harness.query_by_label("Als gelesen markieren").is_none());
        click(&mut harness, "Benachrichtigungen für #allgemein");
        crate::app::testkit::wait_for(&mut harness, "the menu to close", |h| {
            h.query_by_label(OPEN).is_none()
        });
    }

    /// The dialog waits for the answer: a failure keeps it open and says
    /// so, as the web's does; once it went through, the dialog closes.
    #[test]
    fn mark_read_waits_for_the_answer() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let _config = TempConfig::new("notify-mark-read");
        let fail = Arc::new(AtomicBool::new(true));
        let failing = fail.clone();
        let api = FakeApi::start(true, move |method, path, _| match (method, path) {
            ("GET", "/messages/unread") => {
                Some(Reply::json(serde_json::json!([allgemein_unread(2)])))
            }
            ("PUT", p) if p == format!("/channels/{ALLGEMEIN}/read") => {
                Some(if failing.load(Ordering::SeqCst) {
                    Reply::error(500, "internal")
                } else {
                    Reply::json(allgemein_unread(0))
                })
            }
            _ => workspace(method, path),
        });
        // Reading #allgemein marks it read too, and fails the same way.
        let mut harness = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for_label(&mut harness, "Benachrichtigungen für #allgemein");
        click(&mut harness, "Benachrichtigungen für #allgemein");
        wait_for_label(&mut harness, "Als gelesen markieren");
        click(&mut harness, "Als gelesen markieren");
        wait_for_text(&mut harness, "Nicht gespeichert. Versuch es noch einmal.");
        assert!(harness.query_by_label(OPEN).is_some());
        fail.store(false, Ordering::SeqCst);
        click(&mut harness, "Als gelesen markieren");
        crate::app::testkit::wait_for(&mut harness, "the dialog to close", |h| {
            h.query_by_label(OPEN).is_none()
        });
    }
}
