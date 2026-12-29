//! The web's rules for message notifications, without any UI:
//! messages/notify.ts, notifyLevel.ts, notificationSettings.ts
//! (`conversationSetting`) and notificationPrivacy.ts.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Utc};
use gelabber_client::store::RequestKind;
use gelabber_client::{
    Attachment, JoinDecline, JoinRequestNotice, Message, NotificationLevel, NotificationSetting,
    ReadState, RequestEvent, SettingScope, State,
};
use uuid::Uuid;

/// Level and mute of a conversation, from its unread row or its settings,
/// and whether its server's setting ignores `@everyone` and `@here`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setting {
    pub level: NotificationLevel,
    pub muted: bool,
    pub muted_until: Option<DateTime<Utc>>,
    pub suppress_everyone: bool,
}

impl Setting {
    pub fn of_row(row: &ReadState) -> Self {
        Self {
            level: row.level,
            muted: row.muted,
            muted_until: row.muted_until,
            suppress_everyone: row.suppress_everyone,
        }
    }

    /// `isMuted`: a mute whose end has passed is over.
    pub fn is_muted(&self, now: DateTime<Utc>) -> bool {
        self.muted && self.muted_until.is_none_or(|until| until > now)
    }
}

fn setting_muted(s: &NotificationSetting, now: DateTime<Utc>) -> bool {
    s.muted && s.muted_until.is_none_or(|until| until > now)
}

/// Where a server channel is, as far as its notifications follow it.
#[derive(Clone, Copy, Debug)]
pub struct InServer {
    pub id: Uuid,
    pub default: NotificationLevel,
    pub category: Option<Uuid>,
}

impl InServer {
    /// A server not (yet) in the list counts as "all".
    pub fn of(state: &State, server: Uuid, channel: Uuid) -> Self {
        Self {
            id: server,
            default: state
                .server(server)
                .map_or(NotificationLevel::All, |s| s.default_notify_level),
            category: state.category_of(server, channel),
        }
    }
}

/// `conversationSetting`: the conversation's own level, else its category's
/// (GEL-171), else its server's, else the server's default (GEL-203; "all"
/// for a DM); muted while its own mute, its server's or, without a level of
/// its own, its category's holds.
pub fn conversation_setting(
    settings: &[NotificationSetting],
    channel: Uuid,
    server: Option<InServer>,
    now: DateTime<Utc>,
) -> Setting {
    let find =
        |scope: SettingScope, id: Uuid| settings.iter().find(|s| s.scope == scope && s.id == id);
    let own = find(SettingScope::Channel, channel);
    let own_level = own.and_then(|s| s.level);
    let category = server
        .and_then(|s| s.category)
        .and_then(|id| find(SettingScope::Category, id));
    let srv = server.and_then(|s| find(SettingScope::Server, s.id));
    let default = server.map_or(NotificationLevel::All, |s| s.default);
    let holding: Vec<&NotificationSetting> = [own, category.filter(|_| own_level.is_none()), srv]
        .into_iter()
        .flatten()
        .filter(|s| setting_muted(s, now))
        .collect();
    let muted_until = if holding.is_empty() || holding.iter().any(|s| s.muted_until.is_none()) {
        None
    } else {
        holding.iter().filter_map(|s| s.muted_until).max()
    };
    Setting {
        level: own_level
            .or_else(|| category.and_then(|s| s.level))
            .or_else(|| srv.and_then(|s| s.level))
            .unwrap_or(default),
        muted: !holding.is_empty(),
        muted_until,
        suppress_everyone: srv.is_some_and(|s| s.suppress_everyone),
    }
}

/// Whether `message` counts as a mention of `me` (GEL-207, the server's
/// rule). While `suppress_everyone` (my setting for its server) holds, only
/// a personal mention counts: one that reached me and names `<@me>` or one
/// of `my_roles`, or answers a message of mine (GEL-228); `@everyone` and
/// `@here` alone do not. With my roles
/// unknown, a role mention that reached me counts as personal.
pub fn mentions_me(
    message: &Message,
    me: Uuid,
    suppress_everyone: bool,
    my_roles: Option<&[Uuid]>,
) -> bool {
    let reached = message.mentions.contains(&me);
    if !suppress_everyone {
        return message.mention_everyone || reached;
    }
    let named = message.content.to_lowercase().contains(&format!("<@{me}>"))
        || message
            .reply
            .as_ref()
            .and_then(|reply| reply.author.as_ref())
            .is_some_and(|author| author.id == me);
    let by_role = match my_roles {
        Some(held) => message.mention_roles.iter().any(|r| held.contains(r)),
        None => !message.mention_roles.is_empty(),
    };
    reached && (named || by_role)
}

/// My roles in `server`, from its cached member list; `None` while it is
/// not cached or does not list me.
pub fn my_roles(state: &State, server: Uuid, me: Uuid) -> Option<&[Uuid]> {
    state
        .raw_detail(server)?
        .members
        .iter()
        .find(|m| m.user_id == me)
        .map(|m| &m.role_ids[..])
}

/// `wantsNotification`.
pub fn wants_notification(
    setting: Option<Setting>,
    dm: bool,
    mentioned: bool,
    now: DateTime<Utc>,
) -> bool {
    let Some(setting) = setting else {
        return true;
    };
    if setting.is_muted(now) {
        return false;
    }
    match setting.level {
        NotificationLevel::None => false,
        NotificationLevel::Mentions => dm || mentioned,
        NotificationLevel::All | NotificationLevel::Unknown => true,
    }
}

/// The kinds of system notification (GEL-235), as the push names them:
/// a server's message, a direct message (and the operators'), a friend or
/// message request and its acceptance, a Live or a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Server,
    Dm,
    Request,
    Voice,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Self::Server, Self::Dm, Self::Request, Self::Voice];

    /// The push's word for it, which the device settings store.
    pub fn key(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Dm => "dm",
            Self::Request => "request",
            Self::Voice => "voice",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }

    pub fn label(self) -> &'static str {
        use gelabber_i18n::notifications as texts;
        match self {
            Self::Server => texts::kind_server(),
            Self::Dm => texts::kind_dm(),
            Self::Request => texts::kind_request(),
            Self::Voice => texts::kind_voice(),
        }
    }
}

/// Which kinds this device shows as system notifications; all until
/// switched off. Only the system notification hangs on it, not the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kinds([bool; 4]);

impl Default for Kinds {
    fn default() -> Self {
        Self([true; 4])
    }
}

impl Kinds {
    pub fn shows(self, kind: Kind) -> bool {
        self.0[kind as usize]
    }

    pub fn set(&mut self, kind: Kind, on: bool) {
        self.0[kind as usize] = on;
    }

    /// The kinds switched on, by their keys.
    pub fn keys(self) -> Vec<&'static str> {
        Kind::ALL
            .into_iter()
            .filter(|kind| self.shows(*kind))
            .map(Kind::key)
            .collect()
    }

    /// Those named; an unknown key is left out.
    pub fn from_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> Self {
        let mut kinds = Self([false; 4]);
        for kind in keys.into_iter().filter_map(Kind::parse) {
            kinds.set(kind, true);
        }
        kinds
    }
}

/// The desktop half of `messageNotificationDecision`: on, the window not
/// in front, someone else's message.
pub fn wants_desktop(enabled: bool, in_front: bool, own: bool) -> bool {
    enabled && !in_front && !own
}

/// `messageSoundInFront` (GEL-201): the cue while the window is in front,
/// where no system notification shows. With the popup of a direct message
/// or mention (`addressed`), unless another client of the account shows
/// the conversation; for the conversation being read only where the switch
/// `openConversationSound` asks for it.
pub fn sound_in_front(
    reading: bool,
    open_sound: bool,
    toasts: bool,
    addressed: bool,
    elsewhere: bool,
) -> bool {
    if reading {
        return open_sound;
    }
    toasts && addressed && !elsewhere
}

/// The web's `announcedElsewhere`, from the app's side: a client of the
/// account shows the conversation in front, so no client announces it
/// (GEL-125). The app is the native client itself, so `native` says nothing
/// to it.
pub fn shown_elsewhere(notifiers: &gelabber_client::Notifiers, channel: Uuid) -> bool {
    notifiers.front.contains(&channel)
}

/// `conversationPath`.
pub fn conversation_path(dm: bool, server: Uuid, channel: Uuid) -> String {
    if dm {
        format!("/d/{channel}")
    } else {
        format!("/s/{server}/c/{channel}")
    }
}

/// pwa/notifications.ts `tagOf`: one per account and conversation; the
/// account's prefix closes all of them.
pub fn tag_of(user: Uuid, channel: Option<Uuid>) -> String {
    match channel {
        Some(c) => format!("gelabber:{user}:{c}"),
        None => format!("gelabber:{user}:"),
    }
}

/// `messagePreview`.
pub fn preview_text(content: &str, files: &[Attachment], gif: bool) -> String {
    let trimmed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if !trimmed.is_empty() {
        // UTF-16 units, as `String.length` counts them.
        let units: Vec<u16> = trimmed.encode_utf16().collect();
        if units.len() > 140 {
            // Not between the two units of an emoji.
            let end = 137 - usize::from((0xD800..0xDC00).contains(&units[136]));
            return format!("{}…", String::from_utf16_lossy(&units[..end])); // i18n-ok
        }
        return trimmed;
    }
    if gif {
        "GIF".into()
    } else if files.iter().any(|f| f.spoiler) {
        gelabber_i18n::chat::attachment_spoiler().into()
    } else if let Some(voice) = files.iter().find_map(|f| f.voice.as_ref()) {
        voice.name()
    } else if !files.is_empty() {
        gelabber_i18n::app::notify_file().into()
    } else {
        gelabber_i18n::app::notify_new_message().into()
    }
}

/// `TITLE_PART_MAX`: how many characters one part of a notification title
/// keeps before the ellipsis.
pub const TITLE_PART_MAX: usize = 20;

/// `titlePart`: one part of a notification title (who wrote, the channel,
/// the server), cut after [`TITLE_PART_MAX`] characters with an ellipsis,
/// so that a long name does not push the parts after it out where the
/// system shows the title on one line (GEL-201).
pub fn title_part(text: &str) -> String {
    match text.char_indices().nth(TITLE_PART_MAX) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()), // i18n-ok
        None => text.to_owned(),
    }
}

/// Where a post is, for a title: "hilfe › Mein Mikrofon knackt", each part
/// cut on its own; `None` for what is no post.
pub fn post_label(state: &State, channel: Uuid) -> Option<String> {
    let post = state.post_place(channel)?;
    let title = title_part(&post.title);
    Some(match state.forum(post.forum) {
        Some(forum) => gelabber_i18n::forums::place(&title_part(forum.name()), &title),
        None => title,
    })
}

/// A new message in a post the account follows counts like a reply to one
/// of its own (GEL-272).
pub fn followed_post(state: &State, channel: Uuid) -> bool {
    state.follows(channel)
}

/// What a message's notification says.
#[derive(Debug, PartialEq, Eq)]
pub struct NotificationText {
    /// The title while it stands for one message.
    pub title: String,
    pub body: String,
    /// The title once it stands for several, where `title` names a single
    /// one: a channel's place, as they may come from several people
    /// ("#allgemein · Runde"), or with the content hidden "Neue Nachrichten
    /// von Anna". None: `title` holds.
    pub title_many: Option<String>,
    /// The text then, before the count that ends it: "Anna: hi" under a
    /// place. None: `body` holds.
    pub body_many: Option<String>,
    /// The count is not said: the content is hidden, the text stays empty,
    /// and the title says that several came (GEL-514, F14).
    pub no_count: bool,
}

/// `messageNotificationText` / `notificationText` (GEL-514): only who wrote
/// when the account hides the message (#268). A direct message is titled by
/// its author alone, a channel's message by author and place, a mention by
/// the person ("Anna hat dich erwähnt") with the place as the text's first
/// line; several of a channel by place. `label`'s parts are cut already
/// ([`title_part`]); a direct message's is not used. `unconfirmed`, behind a
/// content notice the user has not confirmed (GEL-264), it says only where.
pub fn notification_text(
    hide: bool,
    author: &str,
    dm: bool,
    mentioned: bool,
    label: &str,
    preview: &str,
    unconfirmed: bool,
) -> NotificationText {
    let author = title_part(author);
    if hide {
        return NotificationText {
            title: gelabber_i18n::app::notify_new_message_from(&author),
            body: String::new(),
            title_many: Some(gelabber_i18n::app::notify_new_messages_from(&author)),
            body_many: None,
            no_count: true,
        };
    }
    if unconfirmed {
        return NotificationText {
            title: gelabber_i18n::app::notify_new_message_in(label),
            body: String::new(),
            title_many: Some(gelabber_i18n::app::notify_new_messages_in(label)),
            body_many: None,
            no_count: true,
        };
    }
    if dm {
        return NotificationText {
            title: author,
            body: preview.to_owned(),
            title_many: None,
            body_many: None,
            no_count: false,
        };
    }
    let body_many = Some(gelabber_i18n::app::notify_by_author(&author, preview));
    let (title, body) = if mentioned {
        (
            gelabber_i18n::app::notify_mentioned_title(&author),
            format!("{label}\n{preview}"),
        )
    } else {
        (format!("{author} · {label}"), preview.to_owned())
    };
    NotificationText {
        title,
        body,
        title_many: Some(label.to_owned()),
        body_many,
        no_count: false,
    }
}

/// An official message from the operators (GEL-191): titled by their
/// conversation "{instance} (Operator)" in full, its text unless the
/// account hides it, then only that a message came.
pub fn operator_text(hide: bool, instance: &str, content: &str) -> NotificationText {
    let body = if hide {
        gelabber_i18n::app::notify_new_message().to_owned()
    } else {
        preview_text(
            &crate::screens::chat::markdown::plain_text(content),
            &[],
            false,
        )
    };
    NotificationText {
        title: gelabber_i18n::dms::operator_title(instance),
        body,
        title_many: None,
        body_many: None,
        no_count: hide,
    }
}

/// The tag of the official messages' notification (GEL-191): one per
/// account, under its prefix ([`tag_of`]), so a change of account takes
/// it down with the rest.
pub fn operator_tag(user: Uuid) -> String {
    format!("{}operator", tag_of(user, None))
}

/// The tag of a request's notification (GEL-242): one per DM, or per
/// person for a friend request, under the account's prefix ([`tag_of`]).
pub fn request_tag(user: Uuid, kind: RequestKind, from: Uuid) -> String {
    let about = match kind {
        RequestKind::Friend => from,
        RequestKind::Message { channel } => channel,
    };
    format!("{}request:{about}", tag_of(user, None))
}

/// A reaction notice (GEL-231): (popup, system notification). The server
/// sent it only where the account wants to hear of it; here the device
/// decides as for a direct message: nothing under Do Not Disturb, no popup
/// while the window shows that conversation, the system notification only
/// out of front and not while another client of the account shows the
/// conversation (`elsewhere`).
pub fn reaction_decision(
    channel: Uuid,
    device: LiveDevice,
    dnd: bool,
    elsewhere: bool,
) -> (bool, bool) {
    if dnd {
        return (false, false);
    }
    let viewing = device.in_front && device.viewing == Some(channel);
    (
        device.toasts && !viewing,
        wants_desktop(device.desktop, device.in_front, false) && !elsewhere,
    )
}

/// A reaction notice's title and text (GEL-231): who reacted with what and
/// how many more; the message's excerpt unless the account hides what
/// notifications say.
pub fn reaction_text(hide: bool, notice: &gelabber_client::ReactionNotice) -> (String, String) {
    let title = gelabber_i18n::notifications::reaction_sentence(
        &title_part(&notice.from.notified_name(&notice.from.name)),
        &notice.emoji,
        notice.others,
    );
    let body = if hide {
        String::new()
    } else {
        notice.excerpt.clone()
    };
    (title, body)
}

/// Where a notice about a message leads: its conversation, at the message;
/// with `voice_chat` the open chat of its voice channel.
pub fn message_path(
    server: Option<Uuid>,
    channel: Uuid,
    message: Uuid,
    voice_chat: bool,
) -> String {
    let path = match server {
        Some(server) => conversation_path(false, server, channel),
        None => conversation_path(true, Uuid::nil(), channel),
    };
    if voice_chat {
        format!(
            "{path}?m={message}#{}",
            crate::screens::voice::chat::FRAGMENT
        )
    } else {
        format!("{path}?m={message}")
    }
}

/// A due reminder (GEL-120): (popup, system notification). As a direct
/// message's, also for the conversation on screen, where the message
/// itself may be far up.
pub fn reminder_decision(device: LiveDevice, dnd: bool) -> (bool, bool) {
    if dnd {
        return (false, false);
    }
    (
        device.toasts,
        wants_desktop(device.desktop, device.in_front, false),
    )
}

/// A due reminder's title and text, as its push has them.
pub fn reminder_text(hide: bool, notice: &gelabber_client::ReminderNotice) -> (String, String) {
    use gelabber_i18n::notifications as texts;
    if hide {
        return (texts::reminder_hidden().to_owned(), String::new());
    }
    let from = notice.from.notified_name(notice.from.shown_name());
    let title = texts::reminder_sentence(&title_part(&from));
    (title, notice.excerpt.clone())
}

/// What happened to an event the account is going to (GEL-280): title and
/// text as its push has them, with the new time, which only the app knows
/// in the reader's time zone.
pub fn event_text(
    hide: bool,
    notice: &gelabber_client::EventNotice,
    now: DateTime<Utc>,
) -> (String, String) {
    use gelabber_client::EventNews;
    use gelabber_i18n::notifications as texts;
    if hide {
        let title = match notice.k {
            EventNews::Started => texts::event_started_hidden(),
            EventNews::Moved => texts::event_moved_hidden(),
            EventNews::Cancelled => texts::event_cancelled_hidden(),
        };
        return (title.to_owned(), String::new());
    }
    let title = title_part(&notice.title);
    match notice.k {
        EventNews::Started => (
            texts::event_started(&title),
            format!("{} · {}", notice.voice, notice.server_name),
        ),
        EventNews::Moved => {
            let when = crate::screens::chat::time::format_ahead(notice.starts_at, now);
            (texts::event_moved(&title), texts::event_new_time(&when))
        }
        EventNews::Cancelled => (texts::event_cancelled(&title), notice.server_name.clone()),
    }
}

/// Where a click on it leads: into the voice channel at the start, else to
/// the server's overview.
pub fn event_path(notice: &gelabber_client::EventNotice) -> String {
    match notice.k {
        gelabber_client::EventNews::Started => {
            conversation_path(false, notice.server, notice.channel)
        }
        _ => format!("/s/{}", notice.server),
    }
}

/// The tag of such a notice: each its own.
pub fn event_tag(user: Uuid, notice: Uuid) -> String {
    format!("{}event:{notice}", tag_of(user, None))
}

/// A ring's title and text (GEL-202), as its push has them.
pub fn ring_text(hide: bool, rung: &gelabber_client::store::OpenRing) -> (String, String) {
    use gelabber_i18n::voice as texts;
    let name = title_part(rung.ring.from.shown_name());
    if rung.ring.is_call() {
        // A DM is named after who calls: only a group says where.
        let place = title_part(&rung.channel_name);
        let group = (!hide && place != name).then_some(place);
        return (texts::call_notice(&name), group.unwrap_or_default());
    }
    if hide {
        return (texts::ring_notice_hidden(&name), String::new());
    }
    (
        format!("{name} · {}", title_part(&rung.server_name)),
        texts::ring_notice(&name, &rung.channel_name),
    )
}

/// The tag of a ring: each its own, as it goes with it.
pub fn ring_tag(user: Uuid, ring: Uuid) -> String {
    format!("{}ring:{ring}", tag_of(user, None))
}

/// The tag of a due reminder: each its own.
pub fn reminder_tag(user: Uuid, reminder: Uuid) -> String {
    format!("{}reminder:{reminder}", tag_of(user, None))
}

/// The tag of a reaction notice: one per message under the account's
/// prefix ([`tag_of`]), apart from its conversation's messages.
pub fn reaction_tag(user: Uuid, message: Uuid) -> String {
    format!("{}reaction:{message}", tag_of(user, None))
}

/// `createNotificationDedupe`: each message once per account.
pub struct Dedupe {
    seen: HashSet<(Uuid, Uuid)>,
    order: VecDeque<(Uuid, Uuid)>,
    limit: usize,
}

impl Default for Dedupe {
    fn default() -> Self {
        Self {
            seen: HashSet::new(),
            order: VecDeque::new(),
            limit: 2048,
        }
    }
}

impl Dedupe {
    pub fn first(&mut self, channel: Uuid, message: Uuid) -> bool {
        if !self.seen.insert((channel, message)) {
            return false;
        }
        self.order.push_back((channel, message));
        if self.order.len() > self.limit
            && let Some(old) = self.order.pop_front()
        {
            self.seen.remove(&old);
        }
        true
    }
}

/// `createNotificationPacing`: one per key in `gap` milliseconds.
pub struct Pacing {
    taken: HashMap<Uuid, i64>,
    gap: i64,
}

impl Pacing {
    pub fn new(gap_ms: i64) -> Self {
        Self {
            taken: HashMap::new(),
            gap: gap_ms,
        }
    }

    pub fn take(&mut self, key: Uuid, now: i64) -> bool {
        if self
            .taken
            .get(&key)
            .is_some_and(|last| now - last < self.gap)
        {
            return false;
        }
        self.taken.insert(key, now);
        true
    }
}

impl Default for Pacing {
    fn default() -> Self {
        Self::new(5_000)
    }
}

/// Live deliveries only: replays older than this on the server clock do
/// not notify.
pub const LIVE_WINDOW_MS: i64 = 30_000;

/// What the window and the switches say about a Live notice (`LiveDevice`)
/// or a reaction notice.
#[derive(Clone, Copy, Debug)]
pub struct LiveDevice {
    /// The `messageToasts` switch.
    pub toasts: bool,
    /// The `desktopNotify` switch.
    pub desktop: bool,
    /// Focused, not minimized and not in the tray.
    pub in_front: bool,
    /// The channel this window shows.
    pub viewing: Option<Uuid>,
}

/// At most one Live notice per streamer and server in this long
/// (GEL-235), as the push's limiter `push-live`.
pub const LIVE_NOTICE_GAP_MS: i64 = 30 * 60_000;

/// One Live notice per server and streamer in [`LIVE_NOTICE_GAP_MS`], in
/// this device's memory, by the local clock the start was heard at. Asked
/// again about the same start (`seq`), it answers the same.
#[derive(Debug, Default)]
pub struct LiveRate {
    /// (server, streamer) → the start last announced and when it came.
    last: HashMap<(Uuid, Uuid), (u64, i64)>,
}

impl LiveRate {
    pub fn take(&mut self, start: &gelabber_client::store::LiveStart) -> bool {
        let key = (start.server, start.user);
        match self.last.get(&key) {
            Some(&(seq, _)) if seq == start.seq => return true,
            Some(&(_, at)) if start.heard_ms - at < LIVE_NOTICE_GAP_MS => return false,
            _ => {}
        }
        self.last
            .retain(|_, (_, at)| start.heard_ms - *at < LIVE_NOTICE_GAP_MS);
        self.last.insert(key, (start.seq, start.heard_ms));
        true
    }
}

/// `liveNoticeWanted` (GEL-235): whether my settings announce a Live in
/// `channel` of `server`. The server's own choice `live` wins: on
/// announces it even at "Only @mentions" or "Nothing", off silences it
/// whatever the level. Without one, the account's switch `live_notices`
/// and the level "all" of that voice channel decide, else of its category
/// or server, else the server's default (a Live mentions nobody), as before
/// the choice existed. A mute of the voice channel, its category or the
/// server holds either way (`liveNoticeSetting`, GEL-512).
pub fn live_wanted(
    state: &gelabber_client::State,
    server: Uuid,
    channel: Uuid,
    default: NotificationLevel,
    now: DateTime<Utc>,
) -> bool {
    let setting = conversation_setting(
        &state.notification_settings,
        channel,
        Some(InServer {
            id: server,
            default,
            category: state.category_of(server, channel),
        }),
        now,
    );
    if setting.is_muted(now) {
        return false;
    }
    let own = state
        .notification_settings
        .iter()
        .find(|s| s.scope == SettingScope::Server && s.id == server)
        .and_then(|s| s.live);
    own.unwrap_or_else(|| {
        // Not loaded yet: on, as the account starts.
        state.notification_privacy.is_none_or(|p| p.live_notices)
            && wants_notification(Some(setting), false, false, now)
    })
}

/// `liveNoticeDecision`: (toast, system notification) for a new Live. Not
/// my own, not in the voice channel I sit in (`here`), only in a voice
/// channel of a server I may join, only where my settings announce it
/// ([`live_wanted`]) and only once per streamer and server in
/// [`LIVE_NOTICE_GAP_MS`] (`rate`); then as a message in that channel
/// would be. A Live the rate takes counts whether or not this window then
/// shows it, so the popup and the system notification agree.
pub fn live_decision(
    state: &gelabber_client::State,
    start: &gelabber_client::store::LiveStart,
    here: bool,
    device: LiveDevice,
    now: DateTime<Utc>,
    rate: &mut LiveRate,
) -> (bool, bool) {
    let none = (false, false);
    // Someone blocked raises nothing (#565), a Live start neither (GEL-247).
    if state.me().map(|m| m.id) == Some(start.user) || here || state.blocks_user(start.user) {
        return none;
    }
    let Some(detail) = state.detail(start.server) else {
        return none;
    };
    let voice = detail
        .channels
        .iter()
        .any(|c| c.id == start.channel && c.kind == gelabber_client::ChannelKind::Voice);
    let may_join = detail.server.role == gelabber_client::Role::Owner
        || detail.server.can(gelabber_client::Permission::JoinVoice);
    if !voice || !may_join {
        return none;
    }
    let default = detail.server.default_notify_level;
    if !live_wanted(state, start.server, start.channel, default, now) || !rate.take(start) {
        return none;
    }
    (
        device.toasts && device.viewing != Some(start.channel),
        wants_desktop(device.desktop, device.in_front, false),
    )
}

/// A request's place above its sender in the popup (GEL-242).
pub fn request_label(kind: RequestKind) -> &'static str {
    match kind {
        RequestKind::Friend => gelabber_i18n::friends::toast_label(),
        RequestKind::Message { .. } => gelabber_i18n::dms::request_toast_label(),
    }
}

/// What a request's popup and notification say (GEL-242), as the push
/// does: who asked or accepted, never what they wrote.
pub fn request_text(event: RequestEvent, kind: RequestKind, name: &str) -> String {
    use gelabber_i18n::{dms, friends};
    match (event, kind) {
        (RequestEvent::Incoming, RequestKind::Friend) => friends::toast_incoming(name),
        (RequestEvent::Accepted, RequestKind::Friend) => friends::toast_accepted(name),
        (RequestEvent::Incoming, RequestKind::Message { .. }) => dms::request_incoming(name),
        (RequestEvent::Accepted, RequestKind::Message { .. }) => dms::request_accepted(name),
    }
}

/// Where "Ansehen" and a click on a request's notification lead
/// (GEL-242), as the push's link: the friend list, the message requests,
/// or the DM an accepted message request became.
pub fn request_path(event: RequestEvent, kind: RequestKind) -> String {
    match (event, kind) {
        (_, RequestKind::Friend) => crate::route::Route::Friends.path(),
        (RequestEvent::Incoming, RequestKind::Message { .. }) => {
            crate::route::Route::DmRequests.path()
        }
        (RequestEvent::Accepted, RequestKind::Message { channel }) => format!("/d/{channel}"),
    }
}

/// Whether new requests to join `server` are announced (GEL-146): not
/// while it is muted or at "nothing", its own level or its default.
pub fn join_notice_wanted(state: &State, server: Uuid, now: DateTime<Utc>) -> bool {
    let Some(entry) = state.server(server) else {
        return false;
    };
    let setting = conversation_setting(
        &state.notification_settings,
        server,
        Some(InServer {
            id: server,
            default: entry.default_notify_level,
            category: None,
        }),
        now,
    );
    !setting.is_muted(now) && setting.level != NotificationLevel::None
}

/// `joinNoticeText`: "{name} möchte beitreten", or how many requests are
/// new.
pub fn join_notice_text(notice: &JoinRequestNotice) -> String {
    use gelabber_i18n::discovery as texts;
    match &notice.u {
        Some(user) => texts::join_notice_one(&user.name),
        None => texts::join_notice_many(u64::from(notice.n)),
    }
}

/// When the account may ask to join again, for the notice of a declined
/// request (GEL-150).
pub fn decline_retry(decline: &JoinDecline) -> String {
    gelabber_i18n::discovery::actions_declined_until(&crate::rules::format_day(decline.retry_at))
}

/// `joinRequestsPath`: where the requests to join `server` are answered.
pub fn join_requests_path(server: Uuid) -> String {
    format!("/s/{server}/settings#server-settings-beitrittsanfragen")
}

/// `liveText`: "Ada ist live in Lounge.".
pub fn live_text(author: &str, voice: &str) -> String {
    let sentence = crate::screens::voice::summary::live_sentence(&[author.to_owned()], false);
    format!("{sentence} in {voice}.")
}

/// `liveNotificationText`: with message content hidden (#268) only who,
/// not where.
pub fn live_notification_text(
    hide: bool,
    author: &str,
    server: &str,
    text: &str,
) -> (String, String) {
    if hide {
        let sentence = crate::screens::voice::summary::live_sentence(&[author.to_owned()], false);
        return (sentence, String::new());
    }
    (format!("{author} · {server}"), text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    mod live {
        use super::*;
        use gelabber_client::store::LiveStart;
        use gelabber_client::{NotificationLevel, NotificationSetting, Session, State};

        fn id(n: u128) -> Uuid {
            Uuid::from_u128(n)
        }

        const ME: u128 = 7;
        const SRV: u128 = 1;
        const LOUNGE: u128 = 2;
        const CHAT: u128 = 4;
        const ADA: u128 = 3;

        fn state(role: &str, permissions: &[&str]) -> State {
            let mut s = State::default();
            s.session = Session::Authenticated(Box::new(
                serde_json::from_value(serde_json::json!({
                    "id": id(ME), "email": "ich@example.test", "name": "Ich", "username": "ich", "username_chosen": true,
                    "created_at": "2026-10-01T00:00:00Z", "locale": "de", "time_format": "auto",
                }))
                .unwrap(),
            ));
            let channel = |n: u128, name: &str, kind: &str| {
                serde_json::json!({
                    "id": id(n), "server_id": id(SRV), "limited": false, "role_ids": [], "category_id": null, "name": name,
                    "kind": kind, "created_at": "2026-10-01T00:00:00Z",
                })
            };
            let detail = serde_json::from_value(serde_json::json!({
                "id": id(SRV), "name": "Runde", "owner_id": id(99), "icon_url": null,
                "created_at": "2026-10-01T00:00:00Z", "role": role,
                "default_notify_level": "all", "afk_timeout_s": 900,
                "description": "", "join_approval": false, "join_message_required": false,
                "role_choice": false, "needs_rules": false,
                "adult": false, "adult_notice": false, "channel_notices": [],
                "permissions": permissions, "blocked": false, "member_permissions": permissions,
                "roles": [], "categories": [],
                "channels": [channel(LOUNGE, "Lounge", "voice"), channel(CHAT, "allgemein", "text")],
                "members": [{
                    "user_id": id(ADA), "name": "Ada", "username": "ada", "deactivated": false, "bot": false,
                    "avatar_url": null,
                    "role_ids": [], "joined_at": "2026-10-01T00:00:00Z", "role": "member",
                }], "emoji": [],
            }))
            .unwrap();
            s.server_details.insert(id(SRV), detail);
            s
        }

        fn start(user: u128, channel: u128) -> LiveStart {
            LiveStart {
                seq: 1,
                server: id(SRV),
                channel: id(channel),
                user: id(user),
                heard_ms: 0,
                at: chrono::Utc::now(),
            }
        }

        /// The decision for a start with no Live announced before.
        fn announce(
            s: &State,
            start: &LiveStart,
            here: bool,
            device: LiveDevice,
            now: DateTime<Utc>,
        ) -> (bool, bool) {
            live_decision(s, start, here, device, now, &mut LiveRate::default())
        }

        /// A hidden window with toasts and system notifications on.
        const HIDDEN: LiveDevice = LiveDevice {
            toasts: true,
            desktop: true,
            in_front: false,
            viewing: None,
        };

        fn at(s: &str) -> DateTime<Utc> {
            s.parse().unwrap()
        }

        // liveNotices.test.ts "whether a new Live is announced".
        #[test]
        fn someone_elses_live_where_i_am_not_is_announced() {
            let s = state("member", &["join_voice", "send_messages"]);
            let now = chrono::Utc::now();
            assert_eq!(
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now),
                (true, true)
            );
            assert_eq!(
                announce(&s, &start(ME, LOUNGE), false, HIDDEN, now),
                (false, false)
            );
            assert_eq!(
                announce(&s, &start(ADA, LOUNGE), true, HIDDEN, now),
                (false, false)
            );
        }

        /// Someone blocked raises nothing (#565): their Live neither pops
        /// up nor notifies (GEL-247).
        #[test]
        fn a_blocked_persons_live_is_not_announced() {
            let mut s = state("member", &["join_voice"]);
            s.blocks = Some(vec![
                serde_json::from_value(serde_json::json!({
                    "id": id(ADA), "name": "Ada", "avatar_url": null,
                    "created_at": "2026-10-01T00:00:00Z",
                }))
                .unwrap(),
            ]);
            let now = chrono::Utc::now();
            assert_eq!(
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now),
                (false, false)
            );
        }

        #[test]
        fn only_the_servers_level_all_announces_and_a_mute_holds() {
            let now = at("2026-10-29T12:00:00Z");
            let decide = |level: Option<NotificationLevel>, muted: bool, until: Option<&str>| {
                let mut s = state("member", &["join_voice"]);
                s.notification_settings = vec![NotificationSetting {
                    scope: SettingScope::Server,
                    id: id(SRV),
                    level,
                    muted,
                    muted_until: until.map(at),
                    voice: false,
                    live: None,
                    suppress_everyone: false,
                }];
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now).0
            };
            assert!(decide(Some(NotificationLevel::All), false, None));
            assert!(!decide(Some(NotificationLevel::Mentions), false, None));
            assert!(!decide(Some(NotificationLevel::None), false, None));
            assert!(!decide(None, true, None));
            assert!(!decide(None, true, Some("2026-10-29T13:00:00Z")));
            // A mute that has run out is over.
            assert!(decide(None, true, Some("2026-10-29T11:00:00Z")));
        }

        // liveNotices.test.ts "follows the voice channel's level and mute,
        // else the server's (GEL-512)".
        #[test]
        fn the_voice_channels_level_and_mute_win_over_the_servers() {
            let now = at("2026-10-29T12:00:00Z");
            let row = |scope: SettingScope, n: u128, level: Option<NotificationLevel>, muted| {
                NotificationSetting {
                    scope,
                    id: id(n),
                    level,
                    muted,
                    muted_until: None,
                    voice: false,
                    live: None,
                    suppress_everyone: false,
                }
            };
            let decide = |rows: Vec<NotificationSetting>| {
                let mut s = state("member", &["join_voice"]);
                s.notification_settings = rows;
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now).0
            };
            use NotificationLevel::{All, Mentions, None as Nothing};
            use SettingScope::{Channel, Server};
            assert!(decide(vec![]));
            assert!(!decide(vec![
                row(Server, SRV, Some(All), false),
                row(Channel, LOUNGE, Some(Nothing), false),
            ]));
            assert!(!decide(vec![
                row(Server, SRV, Some(All), false),
                row(Channel, LOUNGE, Some(Mentions), false),
            ]));
            assert!(decide(vec![
                row(Server, SRV, Some(Mentions), false),
                row(Channel, LOUNGE, Some(All), false),
            ]));
            // Without one of the channel's own, the server's level decides.
            assert!(!decide(vec![row(Server, SRV, Some(Mentions), false)]));
            // A mute of the voice channel holds as one of the server's does.
            assert!(!decide(vec![row(Channel, LOUNGE, Some(All), true)]));
            assert!(!decide(vec![row(Server, SRV, None, true)]));
            // Another channel's setting is not this one's.
            assert!(decide(vec![row(Channel, CHAT, Some(Nothing), false)]));
            // Without a level of either, the server's default (GEL-203).
            let mut quiet = state("member", &["join_voice"]);
            quiet
                .server_details
                .get_mut(&id(SRV))
                .unwrap()
                .server
                .default_notify_level = Mentions;
            assert!(!announce(&quiet, &start(ADA, LOUNGE), false, HIDDEN, now).0);
            quiet.notification_settings = vec![row(Server, SRV, Some(All), false)];
            assert!(announce(&quiet, &start(ADA, LOUNGE), false, HIDDEN, now).0);
        }

        /// The server's row with `level` and `live`, unmuted.
        fn server_row(level: Option<NotificationLevel>, live: Option<bool>) -> NotificationSetting {
            NotificationSetting {
                scope: SettingScope::Server,
                id: id(SRV),
                level,
                muted: false,
                muted_until: None,
                voice: false,
                live,
                suppress_everyone: false,
            }
        }

        // GEL-235: the server's own choice wins over the level; without
        // one, the account's switch and the level "all" decide.
        #[test]
        fn the_servers_live_choice_wins_over_the_level() {
            use NotificationLevel::{All, Mentions, None as Nothing};
            let now = at("2026-10-29T12:00:00Z");
            let decide_with = |row: Option<NotificationSetting>, account: bool| {
                let mut s = state("member", &["join_voice"]);
                s.notification_settings = row.into_iter().collect();
                s.notification_privacy = Some(gelabber_client::NotificationPrivacy {
                    live_notices: account,
                    ..gelabber_client::NotificationPrivacy::default()
                });
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now)
            };
            // Off at "all": quiet; on at "Only @mentions" or "Nothing": both.
            assert_eq!(
                decide_with(Some(server_row(Some(All), Some(false))), true),
                (false, false)
            );
            assert_eq!(
                decide_with(Some(server_row(Some(Mentions), Some(true))), true),
                (true, true)
            );
            assert_eq!(
                decide_with(Some(server_row(Some(Nothing), Some(true))), true),
                (true, true)
            );
            // The account's switch off: quiet where the server has no choice.
            assert_eq!(decide_with(None, false), (false, false));
            assert_eq!(
                decide_with(Some(server_row(Some(All), None)), false),
                (false, false)
            );
            // The server's own "on" holds against it.
            assert_eq!(
                decide_with(Some(server_row(None, Some(true))), false),
                (true, true)
            );
            // No choice and the account on: as before, the level decides.
            assert_eq!(decide_with(None, true), (true, true));
            assert_eq!(
                decide_with(Some(server_row(Some(Mentions), None)), true),
                (false, false)
            );
        }

        #[test]
        fn a_mute_holds_against_the_servers_live_choice() {
            let now = at("2026-10-29T12:00:00Z");
            let mut s = state("member", &["join_voice"]);
            let muted = NotificationSetting {
                muted: true,
                ..server_row(None, Some(true))
            };
            s.notification_settings = vec![muted];
            assert_eq!(
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now),
                (false, false)
            );
            s.notification_settings = vec![
                server_row(None, Some(true)),
                NotificationSetting {
                    scope: SettingScope::Channel,
                    id: id(LOUNGE),
                    muted: true,
                    ..server_row(None, None)
                },
            ];
            assert_eq!(
                announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now),
                (false, false)
            );
        }

        // GEL-235: one Live notice per streamer and server in 30 minutes.
        #[test]
        fn a_second_live_of_the_same_streamer_and_server_within_half_an_hour_is_quiet() {
            const BOB: u128 = 5;
            let mut s = state("member", &["join_voice"]);
            let detail = s.server_details.get_mut(&id(SRV)).unwrap();
            let bob = serde_json::from_value(serde_json::json!({
                "user_id": id(BOB), "name": "Bob", "username": "bob", "deactivated": false, "bot": false,
                "avatar_url": null,
                "role_ids": [], "joined_at": "2026-10-01T00:00:00Z", "role": "member",
            }))
            .unwrap();
            detail.members.push(bob);
            let now = chrono::Utc::now();
            let mut rate = LiveRate::default();
            let heard = |seq, user, minutes: i64| LiveStart {
                seq,
                heard_ms: minutes * 60_000,
                ..start(user, LOUNGE)
            };
            let mut decide =
                |start: LiveStart| live_decision(&s, &start, false, HIDDEN, now, &mut rate);
            assert_eq!(decide(heard(1, ADA, 0)), (true, true));
            // The same start asked again (the popup, then the notification).
            assert_eq!(decide(heard(1, ADA, 0)), (true, true));
            assert_eq!(decide(heard(2, ADA, 29)), (false, false));
            // Someone else is their own.
            assert_eq!(decide(heard(3, BOB, 29)), (true, true));
            // Half an hour after the one announced.
            assert_eq!(decide(heard(4, ADA, 30)), (true, true));
            assert_eq!(decide(heard(5, ADA, 59)), (false, false));
        }

        #[test]
        fn the_rate_counts_per_server() {
            let mut rate = LiveRate::default();
            let first = start(ADA, LOUNGE);
            let elsewhere = LiveStart {
                seq: 2,
                server: id(99),
                ..start(ADA, LOUNGE)
            };
            assert!(rate.take(&first));
            assert!(rate.take(&elsewhere));
            assert!(!rate.take(&LiveStart { seq: 3, ..first }));
        }

        #[test]
        fn it_needs_a_voice_channel_of_a_server_i_may_join() {
            let now = chrono::Utc::now();
            let none = (false, false);
            assert_eq!(
                announce(&State::default(), &start(ADA, LOUNGE), false, HIDDEN, now),
                none
            );
            let s = state("member", &["send_messages"]);
            assert_eq!(announce(&s, &start(ADA, LOUNGE), false, HIDDEN, now), none);
            let owner = state("owner", &[]);
            assert!(announce(&owner, &start(ADA, LOUNGE), false, HIDDEN, now).0);
            let s = state("member", &["join_voice"]);
            assert_eq!(announce(&s, &start(ADA, 66), false, HIDDEN, now), none);
            assert_eq!(announce(&s, &start(ADA, CHAT), false, HIDDEN, now), none);
        }

        #[test]
        fn the_switches_decide_like_for_a_message_in_that_channel() {
            let s = state("member", &["join_voice"]);
            let now = chrono::Utc::now();
            let device = |patch: fn(&mut LiveDevice)| {
                let mut d = HIDDEN;
                patch(&mut d);
                announce(&s, &start(ADA, LOUNGE), false, d, now)
            };
            assert_eq!(device(|d| d.toasts = false), (false, true));
            assert_eq!(device(|d| d.desktop = false), (true, false));
            // In front, the toast is enough; the room itself needs neither.
            assert_eq!(device(|d| d.in_front = true), (true, false));
            assert_eq!(
                device(|d| {
                    d.in_front = true;
                    d.viewing = Some(id(LOUNGE));
                }),
                (false, false)
            );
        }

        // "the words".
        #[test]
        fn the_words_say_who_is_live_where() {
            let text = live_text("Ada", "Lounge");
            assert_eq!(text, "Ada ist live in Lounge.");
            assert_eq!(
                live_notification_text(false, "Ada", "Runde", &text),
                ("Ada · Runde".into(), "Ada ist live in Lounge.".into())
            );
            assert_eq!(
                live_notification_text(true, "Ada", "Runde", &text),
                ("Ada ist live".into(), String::new())
            );
        }
    }
    use chrono::Duration;

    /// GEL-235: the device stores the kinds it shows by the push's words;
    /// an unknown word is left out.
    #[test]
    fn the_kinds_are_stored_by_the_pushs_words() {
        let all = Kinds::default();
        assert_eq!(all.keys(), ["server", "dm", "request", "voice"]);
        let mut some = all;
        some.set(Kind::Dm, false);
        some.set(Kind::Voice, false);
        assert_eq!(some.keys(), ["server", "request"]);
        assert_eq!(Kinds::from_keys(some.keys()), some);
        let read = Kinds::from_keys(["voice", "push", "voice"]);
        assert!(read.shows(Kind::Voice) && !read.shows(Kind::Server));
    }

    fn setting(
        scope: SettingScope,
        id: Uuid,
        level: Option<NotificationLevel>,
        muted: bool,
        until: Option<DateTime<Utc>>,
    ) -> NotificationSetting {
        NotificationSetting {
            scope,
            id,
            level,
            muted,
            muted_until: until,
            voice: false,
            live: None,
            suppress_everyone: false,
        }
    }

    #[test]
    fn levels_and_mutes_as_the_web_decides() {
        let now = Utc::now();
        let all = Setting {
            level: NotificationLevel::All,
            muted: false,
            muted_until: None,
            suppress_everyone: false,
        };
        assert!(wants_notification(None, false, false, now));
        assert!(wants_notification(Some(all), false, false, now));
        let mentions = Setting {
            level: NotificationLevel::Mentions,
            ..all
        };
        assert!(!wants_notification(Some(mentions), false, false, now));
        assert!(wants_notification(Some(mentions), false, true, now));
        assert!(wants_notification(Some(mentions), true, false, now));
        let none = Setting {
            level: NotificationLevel::None,
            ..all
        };
        assert!(!wants_notification(Some(none), true, true, now));
        let muted = Setting { muted: true, ..all };
        assert!(!wants_notification(Some(muted), true, true, now));
        let ended = Setting {
            muted: true,
            muted_until: Some(now - Duration::minutes(1)),
            ..all
        };
        assert!(wants_notification(Some(ended), false, false, now));
    }

    fn in_server(id: Uuid, default: NotificationLevel) -> InServer {
        InServer {
            id,
            default,
            category: None,
        }
    }

    /// GEL-171, as the web's notifyLevel.test.ts: a category's level lies
    /// between the channel's and the server's; its mute spares a channel
    /// with a level of its own.
    #[test]
    fn a_channel_takes_its_categorys_level_and_mute() {
        use NotificationLevel::{All, Mentions, None as Nothing};
        let now = Utc::now();
        let [s, k, plain, loud, muted] = std::array::from_fn(|_| Uuid::new_v4());
        let list = vec![
            setting(SettingScope::Server, s, Some(Nothing), false, None),
            setting(SettingScope::Category, k, Some(Mentions), true, None),
            setting(SettingScope::Channel, loud, Some(All), false, None),
            setting(SettingScope::Channel, muted, None, true, None),
        ];
        let at = |channel, category| {
            let place = InServer {
                category,
                ..in_server(s, All)
            };
            let got = conversation_setting(&list, channel, Some(place), now);
            (got.level, got.muted)
        };
        assert_eq!(at(plain, Some(k)), (Mentions, true));
        assert_eq!(at(loud, Some(k)), (All, false));
        assert_eq!(at(muted, Some(k)), (Mentions, true));
        assert_eq!(at(plain, None), (Nothing, false));
    }

    #[test]
    fn a_channel_inherits_its_servers_level_and_either_mute_holds() {
        let now = Utc::now();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let later = now + Duration::hours(1);
        let latest = now + Duration::hours(2);
        let list = vec![
            setting(
                SettingScope::Server,
                s,
                Some(NotificationLevel::Mentions),
                true,
                Some(later),
            ),
            setting(SettingScope::Channel, c, None, true, Some(latest)),
        ];
        let got = conversation_setting(&list, c, Some(in_server(s, NotificationLevel::All)), now);
        assert_eq!(got.level, NotificationLevel::Mentions);
        assert!(got.muted);
        assert_eq!(got.muted_until, Some(latest));
        // A DM has no server.
        let dm = conversation_setting(&list, Uuid::new_v4(), None, now);
        assert_eq!(dm.level, NotificationLevel::All);
        assert!(!dm.muted);
        // A mute without end wins.
        let forever = vec![
            setting(SettingScope::Server, s, None, true, None),
            setting(
                SettingScope::Channel,
                c,
                Some(NotificationLevel::All),
                true,
                Some(later),
            ),
        ];
        let got =
            conversation_setting(&forever, c, Some(in_server(s, NotificationLevel::All)), now);
        assert!(got.muted && got.muted_until.is_none());
        assert_eq!(got.level, NotificationLevel::All);
        // Without a level of either, the server's default (GEL-203).
        let got =
            conversation_setting(&[], c, Some(in_server(s, NotificationLevel::Mentions)), now);
        assert_eq!(got.level, NotificationLevel::Mentions);
    }

    /// GEL-207: only the server's setting ignores `@everyone` and `@here`,
    /// for its channels and not for a DM.
    #[test]
    fn a_channel_takes_its_servers_switch_for_everyone() {
        let now = Utc::now();
        let (s, c) = (Uuid::new_v4(), Uuid::new_v4());
        let mut server = setting(SettingScope::Server, s, None, false, None);
        server.suppress_everyone = true;
        let list = vec![server];
        let got = conversation_setting(&list, c, Some(in_server(s, NotificationLevel::All)), now);
        assert!(got.suppress_everyone);
        assert!(!conversation_setting(&list, c, None, now).suppress_everyone);
    }

    /// A message to `me` as the server sends it.
    fn message(content: &str, mentions: &[Uuid], everyone: bool, roles: &[Uuid]) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::new_v4(), "channel_id": Uuid::new_v4(),
            "author": {"id": Uuid::new_v4(), "name": "Anna", "avatar_url": null},
            "content": content, "created_at": Utc::now(), "edited_at": null,
            "revision": 1, "created_order": 1, "mentions": mentions,
            "mention_everyone": everyone, "mention_roles": roles,
        }))
        .unwrap()
    }

    /// GEL-207: with the switch on, `@everyone` and `@here` alone are no
    /// mention, while `<@me>` and a role I hold still are; with it off
    /// nothing changes.
    #[test]
    fn a_suppressed_crowd_mention_is_no_mention_and_a_personal_one_is() {
        let me = Uuid::new_v4();
        let (mine, theirs) = (Uuid::new_v4(), Uuid::new_v4());
        let roles = Some(&[mine][..]);
        let everyone = message("@everyone hallo", &[me], true, &[]);
        let here = message("@here hallo", &[me], false, &[]);
        let named = message(&format!("hallo <@{me}>"), &[me], false, &[]);
        let shouted = message(
            &format!("HALLO <@{}>", me.to_string().to_uppercase()),
            &[me],
            true,
            &[],
        );
        let my_role = message("hallo <@&x>", &[me], false, &[mine]);
        let their_role = message("@here und <@&y>", &[me], false, &[theirs]);
        for crowd in [&everyone, &here, &their_role] {
            assert!(!mentions_me(crowd, me, true, roles), "{}", crowd.content);
            assert!(mentions_me(crowd, me, false, roles), "{}", crowd.content);
        }
        for personal in [&named, &shouted, &my_role] {
            assert!(
                mentions_me(personal, me, true, roles),
                "{}",
                personal.content
            );
            assert!(
                mentions_me(personal, me, false, roles),
                "{}",
                personal.content
            );
        }
        // `<@me>` the server did not count (in a code block, say) is none.
        let unmeant = message(&format!("`<@{me}>`"), &[], false, &[]);
        assert!(!mentions_me(&unmeant, me, true, roles));
        assert!(!mentions_me(&unmeant, me, false, roles));
        // My roles unknown: a role mention that reached me is personal.
        assert!(mentions_me(&their_role, me, true, None));
        assert!(!mentions_me(&everyone, me, true, None));
        // A reply to my message (GEL-228) mentions me personally, next to
        // `@here` too; one to someone else's, or one that left the mention
        // off (I am not in `mentions`), does not.
        let reply_to = |to: Uuid, mentions: &[Uuid]| {
            let mut reply = message("@here stimmt", mentions, false, &[]);
            reply.reply = Some(
                serde_json::from_value(serde_json::json!({
                    "id": Uuid::new_v4(), "deleted": false,
                    "author": {"id": to, "name": "Ich"},
                }))
                .unwrap(),
            );
            reply
        };
        assert!(mentions_me(&reply_to(me, &[me]), me, true, roles));
        assert!(!mentions_me(&reply_to(theirs, &[me]), me, true, roles));
        assert!(!mentions_me(&reply_to(me, &[]), me, true, roles));
    }

    #[test]
    fn texts_previews_and_paths() {
        assert_eq!(preview_text("  hallo \n  du ", &[], false), "hallo du");
        assert_eq!(preview_text("", &[Attachment::default()], false), "Datei");
        assert_eq!(preview_text(" ", &[Attachment::default()], true), "GIF");
        assert_eq!(preview_text("", &[], false), "Neue Nachricht");
        let voice = Attachment {
            voice: Some(gelabber_client::Voice::new(42_000, &[0; 100])),
            ..Attachment::default()
        };
        assert_eq!(preview_text("", &[voice], false), "Sprachnachricht (0:42)");
        let long = "ä".repeat(200);
        let spoiler = Attachment {
            spoiler: true,
            ..Default::default()
        };
        let files = [Attachment::default(), spoiler];
        assert_eq!(preview_text("", &files, false), "Spoiler");
        assert_eq!(preview_text("Schaut", &files, false), "Schaut");
        let cut = preview_text(&long, &[], false);
        assert_eq!(cut.chars().count(), 138);
        assert!(cut.ends_with('…'));
        let letters = "a".repeat(136);
        assert_eq!(
            preview_text(&format!("{letters}😀 und mehr"), &[], false),
            format!("{letters}…")
        );
        // GEL-514, Rafi's decisions: a mention's title is the person, the
        // place the text's first line (F12); several of a channel are
        // titled by place, the author before the text (F13).
        assert_eq!(
            notification_text(
                false,
                "Anna",
                false,
                true,
                "#allgemein · Runde",
                "hi",
                false
            ),
            NotificationText {
                title: "Anna hat dich erwähnt".into(),
                body: "#allgemein · Runde\nhi".into(),
                title_many: Some("#allgemein · Runde".into()),
                body_many: Some("Anna: hi".into()),
                no_count: false,
            }
        );
        assert_eq!(
            notification_text(
                false,
                "Anna",
                false,
                false,
                "#allgemein · Runde",
                "hi",
                false
            ),
            NotificationText {
                title: "Anna · #allgemein · Runde".into(),
                body: "hi".into(),
                title_many: Some("#allgemein · Runde".into()),
                body_many: Some("Anna: hi".into()),
                no_count: false,
            }
        );
        // A direct message: its author alone, also with a count.
        assert_eq!(
            notification_text(false, "Anna", true, false, "Direktnachricht", "hi", false),
            NotificationText {
                title: "Anna".into(),
                body: "hi".into(),
                title_many: None,
                body_many: None,
                no_count: false,
            }
        );
        // F14: hidden, only who wrote, no text and no count.
        for dm in [false, true] {
            assert_eq!(
                notification_text(true, "Anna", dm, true, "#allgemein", "hi", false),
                NotificationText {
                    title: "Neue Nachricht von Anna".into(),
                    body: String::new(),
                    // GEL-201 design pass: once it stands for several messages.
                    title_many: Some("Neue Nachrichten von Anna".into()),
                    body_many: None,
                    no_count: true,
                }
            );
        }
        // GEL-201 design pass: a long name is cut, the others stay.
        assert_eq!(
            notification_text(
                false,
                "Maximilian Alexander Müller",
                false,
                true,
                "#allgemein",
                "hi",
                false
            )
            .title,
            "Maximilian Alexander… hat dich erwähnt"
        );
        let (s, c) = (Uuid::nil(), Uuid::max());
        assert_eq!(conversation_path(true, c, c), format!("/d/{c}"));
        assert_eq!(conversation_path(false, s, c), format!("/s/{s}/c/{c}"));
        assert_eq!(tag_of(s, None), format!("gelabber:{s}:"));
        assert!(tag_of(s, Some(c)).starts_with(&tag_of(s, None)));
    }

    #[test]
    fn once_per_message_and_once_per_five_seconds() {
        let mut dedupe = Dedupe::default();
        let (c, m) = (Uuid::new_v4(), Uuid::new_v4());
        assert!(dedupe.first(c, m));
        assert!(!dedupe.first(c, m));
        let mut pacing = Pacing::default();
        assert!(pacing.take(c, 0));
        assert!(!pacing.take(c, 4_999));
        assert!(pacing.take(Uuid::new_v4(), 1));
        assert!(pacing.take(c, 5_000));
        assert!(wants_desktop(true, false, false));
        assert!(!wants_desktop(true, true, false));
        assert!(!wants_desktop(true, false, true));
        assert!(!wants_desktop(false, false, false));
    }

    // notify.test.ts "the cue without a system notification".
    #[test]
    fn in_front_the_cue_goes_with_the_popup_or_the_open_conversation() {
        // Another conversation: a direct message or mention, with the popup.
        assert!(sound_in_front(false, false, true, true, false));
        assert!(!sound_in_front(false, false, true, false, false));
        assert!(!sound_in_front(false, false, false, true, false));
        // Another client of the account shows it: that one is looked at.
        assert!(!sound_in_front(false, false, true, true, true));
        // The conversation being read: only where asked for, then any message.
        assert!(!sound_in_front(true, false, true, true, false));
        assert!(sound_in_front(true, true, false, false, false));
        // The switch for the open conversation says nothing about others.
        assert!(!sound_in_front(false, true, true, false, false));
    }

    /// GEL-231: a reaction notice, as a direct message's would show on
    /// this device.
    mod reactions {
        use super::*;
        use gelabber_client::{Author, ReactionNotice};

        const CHAT: Uuid = Uuid::from_u128(2);

        fn device(in_front: bool, viewing: Option<Uuid>) -> LiveDevice {
            LiveDevice {
                toasts: true,
                desktop: true,
                in_front,
                viewing,
            }
        }

        #[test]
        fn the_device_decides_as_for_a_direct_message() {
            // In front on another conversation: the popup only.
            assert_eq!(
                reaction_decision(CHAT, device(true, None), false, false),
                (true, false)
            );
            // In front on the conversation itself: nothing pops up.
            assert_eq!(
                reaction_decision(CHAT, device(true, Some(CHAT)), false, false),
                (false, false)
            );
            // Out of front: the system notification, also for the
            // conversation last shown.
            assert_eq!(
                reaction_decision(CHAT, device(false, Some(CHAT)), false, false),
                (true, true)
            );
            // Another client of the account shows the conversation.
            assert_eq!(
                reaction_decision(CHAT, device(false, None), false, true),
                (true, false)
            );
            // Do not disturb: nothing at all.
            assert_eq!(
                reaction_decision(CHAT, device(false, None), true, false),
                (false, false)
            );
            assert_eq!(
                reaction_decision(CHAT, device(true, None), true, false),
                (false, false)
            );
            // The switches.
            let off = LiveDevice {
                toasts: false,
                desktop: false,
                ..device(false, None)
            };
            assert_eq!(reaction_decision(CHAT, off, false, false), (false, false));
        }

        fn notice(server: Option<Uuid>, others: u32) -> ReactionNotice {
            ReactionNotice {
                message: Uuid::from_u128(1),
                channel: CHAT,
                server,
                emoji: "👍".into(),
                from: Author {
                    id: Uuid::from_u128(4),
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                others,
                excerpt: "hallo zusammen".into(),
                at: Utc::now(),
            }
        }

        #[test]
        fn the_text_says_who_and_hides_the_message_when_asked() {
            assert_eq!(
                reaction_text(false, &notice(None, 0)),
                (
                    "Ada hat mit 👍 auf deine Nachricht reagiert".into(),
                    "hallo zusammen".into()
                )
            );
            assert_eq!(
                reaction_text(true, &notice(None, 2)),
                (
                    "Ada und 2 weitere haben mit 👍 auf deine Nachricht reagiert".into(),
                    String::new()
                )
            );
            let server = Uuid::from_u128(3);
            assert_eq!(
                message_path(Some(server), CHAT, Uuid::from_u128(1), false),
                format!("/s/{server}/c/{CHAT}?m={}", Uuid::from_u128(1))
            );
            assert_eq!(
                message_path(None, CHAT, Uuid::from_u128(1), false),
                format!("/d/{CHAT}?m={}", Uuid::from_u128(1))
            );
        }

        /// GEL-292, GEL-337: both can have a member's name.
        #[test]
        fn a_reaction_and_a_reminder_say_what_a_bot_or_a_webhook_is() {
            for (webhook, name) in [(false, "Bot Ada"), (true, "Webhook Ada")] {
                let mut reaction = notice(None, 0);
                reaction.from.bot = true;
                reaction.from.webhook = webhook;
                assert_eq!(
                    reaction_text(false, &reaction).0,
                    format!("{name} hat mit 👍 auf deine Nachricht reagiert")
                );
                let reminder = gelabber_client::ReminderNotice {
                    id: Uuid::from_u128(4),
                    message: reaction.message,
                    channel: CHAT,
                    server: None,
                    voice_chat: false,
                    from: reaction.from,
                    excerpt: String::new(),
                    at: Utc::now(),
                };
                assert_eq!(
                    reminder_text(false, &reminder).0,
                    format!("Erinnerung: Nachricht von {name}")
                );
            }
        }
    }
}
