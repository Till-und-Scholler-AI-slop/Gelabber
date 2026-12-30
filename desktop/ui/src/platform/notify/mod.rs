//! System notifications for new messages (web messages/useMessageToasts.ts,
//! the desktop half): D-Bus on Linux (`dbus.rs`), toasts on Windows
//! (`toast.rs`), nothing elsewhere. The rules are the web's (`rules.rs`); a
//! click brings the window to the front and opens the conversation.

#[cfg(target_os = "linux")]
mod dbus;
pub mod picture;
pub mod rules;
#[cfg(windows)]
mod toast;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use gelabber_client::store::OpenRing;
use gelabber_client::{Client, EventFrame, EventKind, EventTap, Personal, State};
use parking_lot::Mutex;
use uuid::Uuid;

use picture::{Lookup, Picture, Pictures};
use rules::{Dedupe, Kind, Kinds, LiveRate, Pacing, Setting};

/// Longest tag and text, as the Tauri app's notify.rs capped them.
const TAG_MAX: usize = 200;
const TEXT_MAX: usize = 400;
/// Events kept while the UI thread is busy; a flood beyond is dropped.
const INBOX_MAX: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub tag: String,
    pub title: String,
    pub body: String,
    /// The title once the notice stands for several messages, where `title`
    /// names a single one ([`rules::NotificationText::title_many`]); the
    /// services never see it, nor the two below.
    pub title_many: Option<String>,
    /// The text then, before the count ([`rules::NotificationText::body_many`]).
    pub body_many: Option<String>,
    /// No count is said ([`rules::NotificationText::no_count`]).
    pub no_count: bool,
    /// The sender's avatar, where the service shows one (GEL-201).
    pub picture: Option<Arc<Picture>>,
}

impl Notice {
    pub fn new(tag: String, title: String, body: String) -> Option<Self> {
        if tag.is_empty() || tag.len() > TAG_MAX {
            return None;
        }
        let cut = |text: String| match text.char_indices().nth(TEXT_MAX) {
            Some((end, _)) => format!("{}…", &text[..end]), // i18n-ok
            None => text,
        };
        Some(Self {
            tag,
            title: cut(title),
            body: cut(body),
            title_many: None,
            body_many: None,
            no_count: false,
            picture: None,
        })
    }
}

/// What a backend reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// A click on the notification with this tag; on Wayland with the
    /// desktop's activation token.
    Clicked {
        tag: String,
        activation: Option<String>,
    },
    /// The notification with this tag is gone without a click (dismissed,
    /// or expired from a service that keeps none): the next one of its
    /// conversation replaces nothing.
    Closed { tag: String },
}

pub type Callback = Arc<dyn Fn(Report) + Send + Sync>;

pub trait Backend: Send + Sync {
    /// Whether notifications can be shown; may wait a moment for the service.
    fn available(&self) -> bool;
    /// The same without waiting; `None` while unknown.
    fn known(&self) -> Option<bool>;
    fn show(&self, notice: Notice) -> Result<(), String>;
    fn close(&self, tag: &str, prefix: bool);
    /// Takes down everything this run showed (the app ends).
    fn clear(&self);
    /// Whether the system holds notifications back right now (Do Not
    /// Disturb, Focus assist): the banner waits, so the app's own message
    /// and Live cues stay quiet too (GEL-247). Calls are not asked.
    fn quiet(&self) -> bool {
        false
    }
}

/// Whether a shown tag goes with a close of `tag` (or all under it).
pub fn matches(shown: &str, tag: &str, prefix: bool) -> bool {
    if prefix {
        shown.starts_with(tag)
    } else {
        shown == tag
    }
}

/// Body text for a service that reads markup.
pub fn escape_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// Text inside the toast's XML, attributes included.
pub fn escape_xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            other => out.push(other),
        }
    }
    out
}

/// A toast's template (Windows): bold title, the text below, silent.
/// `picture` (a `file:` URL) takes the place of the app's logo, round as
/// an avatar.
pub fn toast_xml(title: &str, body: &str, picture: Option<&str>) -> String {
    let body = if body.is_empty() {
        String::new()
    } else {
        format!("<text>{}</text>", escape_xml(body))
    };
    let picture = picture.map_or_else(String::new, |src| {
        format!(
            r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#, // i18n-ok
            escape_xml(src)
        )
    });
    format!(
        concat!(
            r#"<toast><visual><binding template="ToastGeneric">"#,
            r#"<text hint-maxLines="2">{}</text>{}{}"#,
            r#"</binding></visual><audio silent="true"/></toast>"#
        ),
        escape_xml(title),
        body,
        picture
    )
}

/// The platform's notifications, or none.
pub fn start_backend(report: Callback) -> Option<Arc<dyn Backend>> {
    #[cfg(target_os = "linux")]
    {
        Some(Arc::new(dbus::Backend::start(None, report)))
    }
    #[cfg(windows)]
    {
        match toast::Backend::start(report) {
            Ok(b) => Some(Arc::new(b)),
            Err(e) => {
                tracing::warn!("notifications: {e}");
                None
            }
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = report;
        None
    }
}

/// What the app does after a pass of the notifier.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    /// A notification was clicked: the window comes to the front.
    pub focus: bool,
    /// Its conversation, for this account.
    pub navigate: Option<String>,
    /// The voice channel of a clicked ring, `(server, channel)`, to join
    /// (GEL-202).
    pub join: Option<(Uuid, Uuid)>,
    /// A direct message while the window is not in front: the taskbar
    /// button flashes (`requestDesktopAttention`).
    pub attention: bool,
    /// A notification was shown, or in front the popup of a direct message
    /// or mention, or a message in the open conversation where that is
    /// asked for (GEL-201): the message cue plays once for a burst.
    pub sound: bool,
    /// A Live notice was shown: its cue plays (`playLiveSound`), never
    /// into a deafened call.
    pub live_sound: bool,
    /// A notice waits for its sender's picture: the next pass is due in
    /// this many milliseconds, when the wait ends (GEL-514). Without it the
    /// pass would come with the next repaint, up to a second later.
    pub wake_in_ms: Option<i64>,
}

/// What a pass needs to know about the window and the app.
#[derive(Clone, Copy, Debug)]
pub struct Context {
    /// Focused, not minimized and not hidden in the tray.
    pub in_front: bool,
    pub desktop_enabled: bool,
    /// The kinds of system notification this device shows (GEL-235).
    pub kinds: Kinds,
    /// The kinds whose sound this device plays.
    pub sounds: Kinds,
    /// The `messageToasts` switch: the popup the cue goes with in front.
    pub toasts: bool,
    /// The `openConversationSound` switch.
    pub open_sound: bool,
    /// The `taskbarFlash` switch.
    pub flash: bool,
    /// The voice channel on the page whose chat is closed (GEL-211): it
    /// puts no conversation in front, and its messages pop up over its
    /// stage, under the switch `voiceChatPreview` (`stage_preview`).
    pub stage: Option<Uuid>,
    pub stage_preview: bool,
    pub now_ms: i64,
    pub server_now: DateTime<Utc>,
    /// The voice channel this device's call is in, `(server, channel)`.
    pub joined: Option<(Uuid, Uuid)>,
    pub deafened: bool,
    /// The page shows the official messages (`/d/operator`, GEL-191).
    pub operator_open: bool,
    /// The server whose settings the page shows, with its requests to join.
    pub server_settings: Option<Uuid>,
    /// The page shows the account's own requests to join (GEL-150).
    pub own_requests: bool,
}

impl Context {
    /// System notifications of `kind` are on: the switch and the kind's.
    /// Only the notification hangs on the kind; the popup, the cue in front
    /// and the taskbar's flash do not.
    fn desktop(&self, kind: Kind) -> bool {
        self.desktop_enabled && self.kinds.shows(kind)
    }
}

/// How a decided notice shows ([`Notifier::show`]).
struct Shown {
    /// Where a click leads.
    path: String,
    picture: Lookup,
    /// [`Decided::missed`].
    missed: u32,
    /// Whose sound comes with it; none for what every kind's sound is for.
    kind: Option<Kind>,
}

/// A notice that waits for its sender's picture.
struct Waiting {
    notice: Notice,
    path: String,
    avatar: String,
    /// It shows without the picture from here on.
    until_ms: i64,
    /// A direct message or a mention: should the window come in front
    /// while the notice waits, its cue goes with the popup instead.
    addressed: bool,
    /// [`Decided::missed`].
    missed: u32,
    kind: Kind,
}

/// What [`Notifier::decide`] found worth a notification.
struct Decided {
    notice: Notice,
    /// Where a click leads.
    path: String,
    /// The author's avatar.
    avatar: Option<String>,
    addressed: bool,
    /// Messages of the conversation that came too fast after its last
    /// notification to be shown (`pacing`): this one counts them too, as
    /// the web's (`missed` in useMessageToasts.ts).
    missed: u32,
    kind: Kind,
}

pub struct Notifier {
    backend: Option<Arc<dyn Backend>>,
    inbox: Arc<Mutex<Vec<EventFrame>>>,
    clicks: Arc<Mutex<Vec<Report>>>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    /// tag → (account, conversation path) of what was shown.
    targets: HashMap<String, (Uuid, String)>,
    /// tag → the messages its standing notification replaced, itself
    /// included: from the second on the text starts with their number.
    counts: HashMap<String, u32>,
    /// tag → the messages that came too fast after its notification to be
    /// shown (`pacing`): the next one counts them too.
    missed: HashMap<String, u32>,
    pictures: Pictures,
    waiting: Vec<Waiting>,
    account: Option<Uuid>,
    dedupe: Dedupe,
    /// The messages an edit mentioned me in for the first time (GEL-217),
    /// apart from `dedupe`, which their creates went through.
    mention_edits: Dedupe,
    pacing: Pacing,
    sound: Pacing,
    attention: Pacing,
    /// The conversation whose notifications were last taken down because
    /// it was read.
    silenced: Option<Uuid>,
    hid_content: bool,
    /// The last Live start (`State::live_started`) handled.
    live_seen: u64,
    live_sound: Pacing,
    /// One Live notice per streamer and server in half an hour (GEL-235).
    live_rate: LiveRate,
    /// The last official message (`State::operator_arrived`) handled.
    operator_seen: u64,
    /// The last request (`State::request_arrived`) handled.
    request_seen: u64,
    /// The last reaction notice (`State::reactions_arrived`) handled.
    reaction_seen: u64,
    /// The last due reminder (`State::reminders_arrived`) handled.
    reminder_seen: u64,
    /// The last news of an event (`State::event_notices`) handled.
    event_seen: u64,
    /// The last notice of new requests to join
    /// (`State::join_requests_arrived`) handled.
    join_request_seen: u64,
    /// The last decline of an own request (`State::joins_declined`)
    /// handled.
    decline_seen: u64,
    /// The open rings (`State::open_rings`) already announced.
    rings: Vec<Uuid>,
    /// The instance's host, which names the official messages'
    /// conversation until the server's answer does.
    host: String,
}

impl Notifier {
    /// `repaint` wakes the UI thread when something arrives.
    pub fn new(
        backend: impl FnOnce(Callback) -> Option<Arc<dyn Backend>>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let clicks: Arc<Mutex<Vec<Report>>> = Arc::default();
        let sink = clicks.clone();
        let wake = repaint.clone();
        let backend = backend(Arc::new(move |report| {
            sink.lock().push(report);
            wake();
        }));
        Self {
            backend,
            inbox: Arc::default(),
            clicks,
            repaint,
            targets: HashMap::new(),
            counts: HashMap::new(),
            missed: HashMap::new(),
            pictures: Pictures::default(),
            waiting: Vec::new(),
            account: None,
            dedupe: Dedupe::default(),
            mention_edits: Dedupe::default(),
            pacing: Pacing::default(),
            sound: Pacing::default(),
            attention: Pacing::default(),
            silenced: None,
            hid_content: false,
            live_seen: 0,
            live_sound: Pacing::default(),
            live_rate: LiveRate::default(),
            operator_seen: 0,
            request_seen: 0,
            reaction_seen: 0,
            reminder_seen: 0,
            event_seen: 0,
            join_request_seen: 0,
            decline_seen: 0,
            rings: Vec::new(),
            host: String::new(),
        }
    }

    pub fn backend(&self) -> Option<&Arc<dyn Backend>> {
        self.backend.as_ref()
    }

    /// Whether the system shows notifications: false once it turned out to
    /// have no notification service, true while it is still asked. The
    /// settings show the switch off without one.
    pub fn shows_notifications(&self) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.known() != Some(false))
    }

    /// For [`Client::set_event_tap`]: chat creates go to the inbox, and
    /// edits that mention someone for the first time (GEL-217).
    pub fn tap(&self, repaint: Arc<dyn Fn() + Send + Sync>) -> EventTap {
        let inbox = self.inbox.clone();
        Arc::new(move |event: &EventFrame| {
            let mentions_now = event.t == EventKind::E
                && event
                    .d
                    .as_ref()
                    .is_some_and(|d| d.get("mentioned_now").is_some());
            if (event.t != EventKind::C && !mentions_now) || event.c.is_none() {
                return;
            }
            let mut inbox = inbox.lock();
            if inbox.len() < INBOX_MAX {
                inbox.push(event.clone());
                repaint();
            }
        })
    }

    /// One pass on the UI thread.
    pub fn frame(&mut self, client: &Client, cx: Context) -> Outcome {
        if let Some(host) = crate::platform::title::instance_host(client.http().base()) {
            self.host = host;
        }
        let state = client.state();
        let out = self.pass(&state, cx);
        for url in self.pictures.take_wanted() {
            self.fetch(client, url);
        }
        out
    }

    /// Fetches an avatar through the session and wakes the UI thread once
    /// it is decoded, for the notice that waits for it.
    fn fetch(&self, client: &Client, url: String) {
        let http = client.http().clone();
        let fetch = self.pictures.fetch(url.clone());
        let bytes = async move {
            http.bytes(&url, gelabber_client::Download::Image)
                .await
                .ok()
        };
        client.spawn(fetched(fetch, bytes, self.repaint.clone()));
    }

    fn pass(&mut self, state: &State, cx: Context) -> Outcome {
        let mut out = Outcome::default();
        let events = std::mem::take(&mut *self.inbox.lock());
        let clicks = std::mem::take(&mut *self.clicks.lock());
        let me = state.me().map(|u| u.id);
        if me != self.account {
            // An account takes its notifications with it.
            if let (Some(old), Some(backend)) = (self.account, &self.backend) {
                backend.close(&rules::tag_of(old, None), true);
            }
            self.targets.retain(|_, (user, _)| Some(*user) == me);
            self.counts.clear();
            self.missed.clear();
            self.waiting.clear();
            self.account = me;
            self.dedupe = Dedupe::default();
            self.mention_edits = Dedupe::default();
            self.pacing = Pacing::default();
            self.live_rate = LiveRate::default();
            self.silenced = None;
            self.hid_content = false;
        }
        let open_rings = state.open_rings(Instant::now());
        for report in clicks {
            let tag = match report {
                Report::Clicked { tag, .. } => {
                    out.focus = true;
                    if let Some((user, path)) = self.targets.remove(&tag)
                        && Some(user) == me
                    {
                        out.join = open_rings
                            .iter()
                            .find(|open| rules::ring_tag(user, open.ring.id) == tag)
                            .map(|open| (open.ring.server, open.ring.channel));
                        if out.join.is_none() {
                            out.navigate = Some(path);
                        }
                    }
                    tag
                }
                Report::Closed { tag } => tag,
            };
            // Nothing stands for the conversation any more: the count
            // starts again.
            self.counts.remove(&tag);
            self.missed.remove(&tag);
        }
        let Some(me) = me else {
            return out;
        };
        let hide = hides_content(state);
        if hide && !self.hid_content {
            // Once switched on, what shows the message already goes.
            if let Some(backend) = &self.backend {
                backend.close(&rules::tag_of(me, None), true);
            }
            self.counts.clear();
            self.missed.clear();
            self.waiting.clear();
        }
        self.hid_content = hide;
        // The conversation being read takes its notification down.
        let reading = viewed(state, cx);
        if reading != self.silenced {
            if let (Some(channel), Some(backend)) = (reading, &self.backend) {
                backend.close(&rules::tag_of(me, Some(channel)), false);
                self.targets.remove(&rules::tag_of(me, Some(channel)));
            }
            if let Some(channel) = reading {
                let tag = rules::tag_of(me, Some(channel));
                self.counts.remove(&tag);
                self.missed.remove(&tag);
                self.waiting.retain(|w| w.notice.tag != tag);
            }
            self.silenced = reading;
        }
        self.rings(state, me, open_rings, cx, &mut out);
        // Do not disturb (#590): no notification, cue or flash; what came
        // meanwhile is dropped, not saved up for later.
        if state.presence_mode_now() == gelabber_client::PresenceMode::Dnd {
            self.live_seen = state.live_started.last().map_or(0, |l| l.seq);
            self.operator_seen = state.operator_arrived.last().map_or(0, |a| a.seq);
            self.request_seen = state.request_arrived.last().map_or(0, |a| a.seq);
            self.reaction_seen = state.reactions_arrived.newest();
            self.reminder_seen = state.reminders_arrived.newest();
            self.event_seen = state.event_notices.newest();
            self.join_request_seen = state.join_requests_arrived.newest();
            self.decline_seen = state.joins_declined.newest();
            self.waiting.clear();
            return out;
        }
        // What waited for its picture shows with it, or without once the
        // wait is over.
        for waiting in std::mem::take(&mut self.waiting) {
            if cx.in_front {
                // The window came in front meanwhile, on another
                // conversation (the one being read dropped its notices
                // above): in front no system notification shows. The popup
                // is up; its cue goes with it as for a message that arrives
                // now.
                let wanted = rules::sound_in_front(
                    false,
                    cx.open_sound,
                    cx.toasts,
                    waiting.addressed,
                    false,
                );
                if wanted && self.cue(Some(waiting.kind), cx) {
                    out.sound = true;
                }
                continue;
            }
            match self.pictures.waited(&waiting.avatar) {
                Lookup::Loading if cx.now_ms < waiting.until_ms => self.waiting.push(waiting),
                found => {
                    if found == Lookup::Loading {
                        // Later notices of this author do not wait again
                        // while the same fetch is still on its way.
                        self.pictures.late(&waiting.avatar);
                    }
                    let shown = Shown {
                        path: waiting.path,
                        picture: found,
                        missed: waiting.missed,
                        kind: Some(waiting.kind),
                    };
                    self.show(me, waiting.notice, shown, cx, &mut out);
                }
            }
        }
        for event in events {
            let Some(decided) = self.decide(state, me, &event, cx, &mut out) else {
                continue;
            };
            let Decided {
                notice,
                path,
                avatar,
                addressed,
                missed,
                kind,
            } = decided;
            match (self.pictures.want(avatar.as_deref()), avatar) {
                (Lookup::Loading, Some(avatar)) => self.waiting.push(Waiting {
                    notice,
                    path,
                    avatar,
                    until_ms: cx.now_ms + picture::WAIT_MS,
                    addressed,
                    missed,
                    kind,
                }),
                (picture, _) => {
                    let shown = Shown {
                        path,
                        picture,
                        missed,
                        kind: Some(kind),
                    };
                    self.show(me, notice, shown, cx, &mut out);
                }
            }
        }
        self.live(state, me, cx, &mut out);
        self.operator(state, me, cx, &mut out);
        self.requests(state, me, cx, &mut out);
        self.reactions(state, me, cx, &mut out);
        self.reminders(state, me, cx, &mut out);
        self.events(state, me, cx, &mut out);
        self.join_requests(state, me, cx, &mut out);
        self.declines(state, me, cx, &mut out);
        // The system holds notifications back (GEL-247): what they bring
        // comes without a cue, as the banner would.
        if (out.sound || out.live_sound) && self.backend.as_ref().is_some_and(|b| b.quiet()) {
            out.sound = false;
            out.live_sound = false;
        }
        out.wake_in_ms = self
            .waiting
            .iter()
            .map(|waiting| (waiting.until_ms - cx.now_ms).max(0))
            .min();
        out
    }

    /// Whether the cue plays now: `kind`'s sound is on (any kind's for
    /// what belongs to none), and the last cue is not just over.
    fn cue(&mut self, kind: Option<Kind>, cx: Context) -> bool {
        let on = kind.map_or(cx.sounds.any(), |kind| cx.sounds.shows(kind));
        on && self.sound.take(Uuid::nil(), cx.now_ms)
    }

    /// Shows a message's notice. One that replaces older ones of its
    /// conversation ends with how many messages it stands for, as the
    /// web's (pwa/notifications.ts `countOn`, `countedBody`; GEL-514).
    fn show(&mut self, me: Uuid, mut notice: Notice, shown: Shown, cx: Context, out: &mut Outcome) {
        let Shown {
            path,
            picture,
            missed,
            kind,
        } = shown;
        // On from what stands, with the messages that came too fast after
        // it to be shown. With nothing standing (read, clicked or
        // dismissed) the count starts at one.
        let count = match self.counts.get(&notice.tag) {
            Some(standing) => standing + missed + 1,
            None => 1,
        };
        if count > 1 {
            if let Some(many) = notice.title_many.take() {
                notice.title = many;
            }
            if let Some(body) = notice.body_many.take() {
                notice.body = body;
            }
            if !notice.no_count {
                let more = gelabber_i18n::app::notify_new_count(count);
                notice.body = if notice.body.is_empty() {
                    more
                } else {
                    format!("{}\n{more}", notice.body)
                };
            }
        }
        if let Lookup::Ready(picture) = picture {
            notice.picture = Some(picture);
        }
        let shown = match &self.backend {
            Some(backend) => backend.show(notice.clone()).is_ok(),
            None => false,
        };
        if shown {
            self.counts.insert(notice.tag.clone(), count);
            self.targets.insert(notice.tag, (me, path));
            if self.cue(kind, cx) {
                out.sound = true;
            }
        }
    }

    /// New Lives as system notifications (`createLiveNotices`): one per
    /// voice channel, a click opens it; the cue with a shown notice.
    fn live(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        if state
            .live_started
            .last()
            .is_none_or(|l| l.seq < self.live_seen)
        {
            self.live_seen = 0;
        }
        let starts: Vec<_> = state
            .live_started
            .iter()
            .filter(|l| l.seq > self.live_seen)
            .cloned()
            .collect();
        for start in starts {
            self.live_seen = start.seq;
            let here = cx.joined == Some((start.server, start.channel))
                || state
                    .voice
                    .get(&start.server)
                    .and_then(|r| r.get(&me))
                    .is_some_and(|seat| seat.channel_id == start.channel);
            let device = rules::LiveDevice {
                toasts: false,
                desktop: cx.desktop(Kind::Voice),
                in_front: cx.in_front,
                viewing: state.view.channel,
            };
            let (_, desktop) = rules::live_decision(
                state,
                &start,
                here,
                device,
                cx.server_now,
                &mut self.live_rate,
            );
            let Some(detail) = state.server_details.get(&start.server) else {
                continue;
            };
            let Some(voice) = detail.channels.iter().find(|c| c.id == start.channel) else {
                continue;
            };
            if !desktop {
                continue;
            }
            let author = detail
                .members
                .iter()
                .find(|m| m.user_id == start.user)
                .map_or_else(
                    || gelabber_i18n::app::notify_someone().to_owned(),
                    |m| m.server_name().to_owned(),
                );
            let text = rules::live_text(&author, voice.name());
            let (title, body) = rules::live_notification_text(
                hides_content(state),
                &author,
                &detail.server.name,
                &text,
            );
            let tag = rules::tag_of(me, Some(start.channel));
            let path = rules::conversation_path(false, start.server, start.channel);
            let Some(notice) = Notice::new(tag, title, body) else {
                continue;
            };
            let shown = match &self.backend {
                Some(backend) => backend.show(notice.clone()).is_ok(),
                None => false,
            };
            if shown {
                // It replaced what stood for this channel.
                self.counts.remove(&notice.tag);
                self.missed.remove(&notice.tag);
                self.targets.insert(notice.tag, (me, path));
                if !cx.deafened
                    && cx.sounds.shows(Kind::Voice)
                    && self.live_sound.take(Uuid::nil(), cx.now_ms)
                {
                    out.live_sound = true;
                }
            }
        }
    }

    /// New official messages from the operators (GEL-191), as a direct
    /// message's: a system notification out of front, the taskbar's flash,
    /// in front the cue with the popup or, on their page, where
    /// `openConversationSound` asks for it. They come whatever the
    /// message-request rules, and no level or mute holds them back.
    fn operator(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        let tag = rules::operator_tag(me);
        if cx.in_front && cx.operator_open && self.targets.remove(&tag).is_some() {
            // Read on their page: what stands for them goes.
            if let Some(backend) = &self.backend {
                backend.close(&tag, false);
            }
            self.counts.remove(&tag);
        }
        if state
            .operator_arrived
            .last()
            .is_none_or(|a| a.seq < self.operator_seen)
        {
            // A new account counts anew.
            self.operator_seen = 0;
        }
        let arrived: Vec<_> = state
            .operator_arrived
            .iter()
            .filter(|a| a.seq > self.operator_seen)
            .cloned()
            .collect();
        let Some(last) = arrived.last() else {
            return;
        };
        self.operator_seen = last.seq;
        if cx.in_front {
            let wanted =
                rules::sound_in_front(cx.operator_open, cx.open_sound, cx.toasts, true, false);
            if wanted && self.cue(Some(Kind::Dm), cx) {
                out.sound = true;
            }
            return;
        }
        if cx.flash && self.attention.take(Uuid::nil(), cx.now_ms) {
            out.attention = true;
        }
        if !rules::wants_desktop(cx.desktop(Kind::Dm), cx.in_front, false) {
            return;
        }
        let instance = state.operator_instance(&self.host).to_owned();
        for arrival in arrived {
            let text =
                rules::operator_text(hides_content(state), &instance, &arrival.message.content);
            let Some(mut notice) = Notice::new(tag.clone(), text.title, text.body) else {
                continue;
            };
            notice.no_count = text.no_count;
            let shown = Shown {
                path: crate::route::Route::OperatorMessages.path(),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Dm),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// Friend and message requests and their acceptance (GEL-242), as an
    /// official message's: a system notification out of front ("{name} hat
    /// dir eine Freundschaftsanfrage geschickt", as the push says it), the
    /// taskbar's flash, in front the cue with the popup. Someone the account
    /// blocks announced nothing (`State::request_arrive`).
    fn requests(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        if state
            .request_arrived
            .last()
            .is_none_or(|a| a.seq < self.request_seen)
        {
            // A new account counts anew.
            self.request_seen = 0;
        }
        let arrived: Vec<_> = state
            .request_arrived
            .iter()
            .filter(|a| a.seq > self.request_seen)
            .cloned()
            .collect();
        let Some(last) = arrived.last() else {
            return;
        };
        self.request_seen = last.seq;
        if cx.in_front {
            let wanted = rules::sound_in_front(false, cx.open_sound, cx.toasts, true, false);
            if wanted && self.cue(Some(Kind::Request), cx) {
                out.sound = true;
            }
            return;
        }
        if cx.flash && self.attention.take(Uuid::nil(), cx.now_ms) {
            out.attention = true;
        }
        if !rules::wants_desktop(cx.desktop(Kind::Request), cx.in_front, false) {
            return;
        }
        for arrival in arrived {
            let tag = rules::request_tag(me, arrival.kind, arrival.user.id);
            let title = rules::request_text(arrival.event, arrival.kind, &arrival.user.name);
            let Some(mut notice) = Notice::new(tag, title, String::new()) else {
                continue;
            };
            notice.no_count = true;
            let shown = Shown {
                path: rules::request_path(arrival.event, arrival.kind),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Request),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// Reactions to the account's messages (GEL-231): out of front a
    /// system notification per message, which a click opens at the
    /// message; in front the cue with the popup, as for a direct message.
    fn reactions(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        for notice in state.reactions_arrived.since(&mut self.reaction_seen) {
            let viewing = viewed(state, cx);
            // A reaction in a server is that server's message's kind, in a
            // DM a direct message's (GEL-235), as its push.
            let kind = if notice.server.is_some() {
                Kind::Server
            } else {
                Kind::Dm
            };
            let device = rules::LiveDevice {
                toasts: cx.toasts,
                desktop: cx.desktop(kind),
                in_front: cx.in_front,
                viewing,
            };
            let elsewhere = rules::shown_elsewhere(&state.notifiers, notice.channel);
            let (popup, desktop) =
                rules::reaction_decision(notice.channel, device, false, elsewhere);
            if cx.in_front {
                let reading = viewing == Some(notice.channel);
                let wanted = rules::sound_in_front(reading, false, popup, true, elsewhere);
                if wanted && self.cue(Some(kind), cx) {
                    out.sound = true;
                }
                continue;
            }
            if !desktop {
                continue;
            }
            let (title, body) = rules::reaction_text(hides_content(state), &notice);
            let tag = rules::reaction_tag(me, notice.message);
            let Some(mut notice_shown) = Notice::new(tag, title, body) else {
                continue;
            };
            // The sentence counts the people already.
            notice_shown.no_count = true;
            let shown = Shown {
                path: rules::message_path(notice.server, notice.channel, notice.message, false),
                picture: Lookup::None,
                missed: 0,
                kind: Some(kind),
            };
            self.show(me, notice_shown, shown, cx, out);
        }
    }

    /// The due reminders of saved messages (GEL-120): out of front a
    /// system notification each, in front the cue with the popup. The
    /// account asked for them itself, so no kind switches them off.
    fn reminders(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        for reminder in state.reminders_arrived.since(&mut self.reminder_seen) {
            let device = rules::LiveDevice {
                toasts: cx.toasts,
                desktop: cx.desktop_enabled,
                in_front: cx.in_front,
                viewing: None,
            };
            let (popup, desktop) = rules::reminder_decision(device, false);
            if cx.in_front {
                if popup && self.cue(None, cx) {
                    out.sound = true;
                }
                continue;
            }
            if !desktop {
                continue;
            }
            let (title, body) = rules::reminder_text(hides_content(state), &reminder);
            let tag = rules::reminder_tag(me, reminder.id);
            let Some(mut notice) = Notice::new(tag, title, body) else {
                continue;
            };
            notice.no_count = true;
            let shown = Shown {
                path: rules::message_path(
                    reminder.server,
                    reminder.channel,
                    reminder.message,
                    reminder.voice_chat,
                ),
                picture: Lookup::None,
                missed: 0,
                kind: None,
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// News of events the account is going to (GEL-280), of the kind for
    /// servers: out of front a system notification each, in front the cue
    /// with the popup. A quiet one has only the popup.
    fn events(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        for news in state.event_notices.since(&mut self.event_seen) {
            if news.q {
                continue;
            }
            if cx.in_front {
                if cx.toasts && self.cue(Some(Kind::Server), cx) {
                    out.sound = true;
                }
                continue;
            }
            if !rules::wants_desktop(cx.desktop(Kind::Server), cx.in_front, false) {
                continue;
            }
            let (title, body) = rules::event_text(hides_content(state), &news, cx.server_now);
            let tag = rules::event_tag(me, news.id);
            let Some(mut notice) = Notice::new(tag, title, body) else {
                continue;
            };
            notice.no_count = true;
            let shown = Shown {
                path: rules::event_path(&news),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Server),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// New requests to join a server, for who answers them (GEL-146): a
    /// message of that server's kind, out of front a system notification,
    /// which a click opens at the queue, in front the cue with the popup.
    fn join_requests(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        for (server, new) in state
            .join_requests_arrived
            .since(&mut self.join_request_seen)
        {
            if !rules::join_notice_wanted(state, server, cx.server_now) {
                continue;
            }
            if cx.in_front {
                let reading = cx.server_settings == Some(server);
                let wanted = rules::sound_in_front(reading, cx.open_sound, cx.toasts, true, false);
                if wanted && self.cue(Some(Kind::Server), cx) {
                    out.sound = true;
                }
                continue;
            }
            if !rules::wants_desktop(cx.desktop(Kind::Server), cx.in_front, false) {
                continue;
            }
            let body = match state.server(server) {
                Some(entry) if !hides_content(state) => entry.name.clone(),
                _ => String::new(),
            };
            let tag = rules::tag_of(me, Some(server));
            let Some(mut notice) = Notice::new(tag, rules::join_notice_text(&new), body) else {
                continue;
            };
            // The sentence counts the requests already.
            notice.no_count = true;
            let shown = Shown {
                path: rules::join_requests_path(server),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Server),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// The declines of the account's own requests to join (GEL-150), of the
    /// kind for requests: out of front a system notification, which a click
    /// opens at the own requests, in front the cue with the popup.
    fn declines(&mut self, state: &State, me: Uuid, cx: Context, out: &mut Outcome) {
        for decline in state.joins_declined.since(&mut self.decline_seen) {
            if cx.in_front {
                let wanted =
                    rules::sound_in_front(cx.own_requests, cx.open_sound, cx.toasts, true, false);
                if wanted && self.cue(Some(Kind::Request), cx) {
                    out.sound = true;
                }
                continue;
            }
            if !rules::wants_desktop(cx.desktop(Kind::Request), cx.in_front, false) {
                continue;
            }
            let title = gelabber_i18n::discovery::decline_notice_title().to_owned();
            let body = if hides_content(state) {
                String::new()
            } else {
                format!("{}: {}", decline.name, rules::decline_retry(&decline))
            };
            let tag = format!("{}declined:{}", rules::tag_of(me, None), decline.server);
            let Some(mut notice) = Notice::new(tag, title, body) else {
                continue;
            };
            notice.no_count = true;
            let shown = Shown {
                path: crate::route::Route::OwnRequests.path(),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Request),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// Rings into voice channels (GEL-202): the cue, and out of front a
    /// system notification, which goes with the ring. A quiet ring has only
    /// its card in the app.
    fn rings(
        &mut self,
        state: &State,
        me: Uuid,
        open: Vec<OpenRing>,
        cx: Context,
        out: &mut Outcome,
    ) {
        let (stay, over): (Vec<Uuid>, Vec<Uuid>) = std::mem::take(&mut self.rings)
            .into_iter()
            .partition(|id| open.iter().any(|open| open.ring.id == *id));
        self.rings = stay;
        for id in over {
            let tag = rules::ring_tag(me, id);
            self.counts.remove(&tag);
            if let (Some(_), Some(backend)) = (self.targets.remove(&tag), &self.backend) {
                backend.close(&tag, false);
            }
        }
        let dnd = state.presence_mode_now() == gelabber_client::PresenceMode::Dnd;
        for rung in open {
            if self.rings.contains(&rung.ring.id) {
                continue;
            }
            self.rings.push(rung.ring.id);
            let channel = rung.ring.channel;
            // `front` names what this window shows, too.
            let elsewhere = viewed(state, cx) != Some(channel)
                && rules::shown_elsewhere(&state.notifiers, channel);
            if rung.ring.quiet || dnd || elsewhere {
                continue;
            }
            if self.cue(Some(Kind::Voice), cx) {
                out.sound = true;
            }
            if !cx.in_front && cx.flash && self.attention.take(Uuid::nil(), cx.now_ms) {
                out.attention = true;
            }
            if !rules::wants_desktop(cx.desktop(Kind::Voice), cx.in_front, false) {
                continue;
            }
            let (title, body) = rules::ring_text(hides_content(state), &rung);
            let tag = rules::ring_tag(me, rung.ring.id);
            let Some(notice) = Notice::new(tag, title, body) else {
                continue;
            };
            let shown = Shown {
                path: rules::conversation_path(rung.ring.is_call(), rung.ring.server, channel),
                picture: Lookup::None,
                missed: 0,
                kind: Some(Kind::Voice),
            };
            self.show(me, notice, shown, cx, out);
        }
    }

    /// The notice for one event, with where its click leads and its
    /// author's avatar.
    fn decide(
        &mut self,
        state: &State,
        me: Uuid,
        event: &EventFrame,
        cx: Context,
        out: &mut Outcome,
    ) -> Option<Decided> {
        let channel = event.c?;
        // An edit that mentions me for the first time is announced as a new
        // mention, as of the edit (GEL-217).
        let (message, at) = if event.t == EventKind::E {
            let message = event.announced(me)?;
            if !self.mention_edits.first(channel, message.id) {
                return None;
            }
            let at = message.edited_at.unwrap_or(message.created_at);
            (message, at)
        } else {
            let message = event.message()?;
            if !self.dedupe.first(channel, message.id) {
                return None;
            }
            let at = message.created_at;
            (message, at)
        };
        let own = message.author.id == me;
        // Someone blocked raises nothing, not even a mention (#565): no
        // notification, no cue, no flash. The popup is held back where it
        // is made (gelabber-client `commands.rs`). Nor does a line of the
        // server's (GEL-90).
        if message.system.is_some() || (!own && state.blocks_user(message.author.id)) {
            return None;
        }
        let dm = event.s == channel;
        let setting = state
            .notify_row(channel)
            .map(Setting::of_row)
            .unwrap_or_else(|| {
                rules::conversation_setting(
                    &state.notification_settings,
                    channel,
                    (!dm).then(|| rules::InServer::of(state, event.s, channel)),
                    cx.server_now,
                )
            });
        let mentioned = !own
            && (event.personal == Personal::Named
                || rules::mentions_me(
                    &message,
                    me,
                    setting.suppress_everyone,
                    rules::my_roles(state, event.s, me),
                ));
        // An edit is announced only as a new mention (GEL-217), and one
        // through an ignored `@everyone` or `@here` is none (GEL-207).
        if event.t == EventKind::E && !mentioned {
            return None;
        }
        let addressed =
            mentioned || (!own && (event.personal != Personal::No || state.follows(channel)));
        if !rules::wants_notification(setting, dm, addressed, cx.server_now) {
            return None;
        }
        let live = (cx.server_now - at).num_milliseconds() < rules::LIVE_WINDOW_MS;
        // Switched off, it leaves the pacing alone (GEL-204).
        if dm
            && !own
            && !cx.in_front
            && live
            && cx.flash
            && self.attention.take(Uuid::nil(), cx.now_ms)
        {
            out.attention = true;
        }
        let elsewhere = rules::shown_elsewhere(&state.notifiers, channel);
        let kind = if dm { Kind::Dm } else { Kind::Server };
        if cx.in_front {
            // In front no system notification shows: the cue goes with the
            // popup, or with the conversation being read (GEL-201).
            // The popup is the preview over the stage on the page of
            // this voice channel with its chat closed (GEL-211).
            let popup = if cx.stage == Some(channel) {
                cx.stage_preview
            } else {
                cx.toasts
            };
            let wanted = rules::sound_in_front(
                viewed(state, cx) == Some(channel),
                cx.open_sound,
                popup,
                dm || addressed,
                elsewhere,
            );
            if !own && live && wanted && self.cue(Some(kind), cx) {
                out.sound = true;
            }
            return None;
        }
        if !rules::wants_desktop(cx.desktop(kind), cx.in_front, own) || !live {
            return None;
        }
        // Another client of the account shows it in front (GEL-125).
        if elsewhere {
            return None;
        }
        let tag = rules::tag_of(me, Some(channel));
        if !self.pacing.take(channel, cx.now_ms) {
            // Too close to the conversation's last notification to show:
            // the next one says that it came.
            *self.missed.entry(tag).or_default() += 1;
            return None;
        }
        let missed = self.missed.remove(&tag).unwrap_or(0);
        let label = label(state, event.s, channel, dm);
        // A group's author does not name it: it is titled like a channel,
        // with the group as the place (GEL-311).
        let by_author = dm && state.group(channel).is_none();
        let text = crate::screens::chat::poll::one_line(
            &message,
            &names(state, event.s, channel, dm),
            &crate::screens::chat::mentions::known_channels(state),
        );
        let preview = rules::preview_text(&text, &message.attachments, message.gif.is_some());
        // As a push shows them: in a server by their nickname (GEL-91) and
        // picture (GEL-94) there, never by the viewer's own nickname.
        let member = (!dm)
            .then(|| state.server_details.get(&event.s))
            .flatten()
            .and_then(|d| d.members.iter().find(|m| m.user_id == message.author.id));
        let unconfirmed = !dm && state.content_hidden(event.s, channel);
        let author = member.map_or(&*message.author.name, |m| m.server_name());
        let author = message.author.notified_name(author);
        let text = rules::notification_text(
            hides_content(state),
            &author,
            by_author,
            mentioned,
            &label,
            &preview,
            unconfirmed,
        );
        let path = if !dm && voice_channel(state, event.s, channel).is_some() {
            // The voice channel's page, with its chat open (GEL-211).
            crate::screens::voice::chat::path(event.s, channel)
        } else {
            rules::conversation_path(dm, event.s, channel)
        };
        Notice::new(tag, text.title, text.body).map(|mut notice| Decided {
            notice: {
                notice.title_many = text.title_many;
                notice.body_many = text.body_many;
                notice.no_count = text.no_count;
                notice
            },
            path,
            avatar: member
                .and_then(|m| m.server_avatar_url.clone())
                .or_else(|| message.author.avatar_url.clone())
                .filter(|_| !unconfirmed),
            addressed: dm || addressed,
            missed,
            kind,
        })
    }

    /// Takes down everything this run showed (the app ends).
    pub fn clear(&self) {
        if let Some(backend) = &self.backend {
            backend.clear();
        }
    }
}

/// The work of [`Notifier::fetch`]: `bytes`, then the decoding on a thread
/// of its own. However it ends, the picture settles: a task dropped or a
/// thread not started before that settles it without one
/// ([`picture::Fetch`]), so no later notice waits for it.
async fn fetched(
    fetch: picture::Fetch,
    bytes: impl Future<Output = Option<Vec<u8>>>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let bytes = bytes.await;
    // Decoding is not for the two runtime workers.
    let decode = move || {
        fetch.settle(bytes.as_deref());
        repaint();
    };
    // Not started, the closure goes and `fetch` with it.
    let _ = std::thread::Builder::new()
        .name("gelabber-notify-picture".into())
        .spawn(decode);
}

/// `hidesContent`: unknown counts as hidden.
fn hides_content(state: &State) -> bool {
    state.notification_privacy.is_none_or(|p| p.hide_content)
}

/// `channelLabel`: the author already names a DM, the place says what it
/// is; a group its name (GEL-311); a channel with its server, as several
/// have a "#allgemein" (GEL-201).
fn label(state: &State, server: Uuid, channel: Uuid, dm: bool) -> String {
    if dm {
        return state.group(channel).map_or_else(
            || gelabber_i18n::app::notify_direct_message().into(),
            |group| state.group_label(group),
        );
    }
    let Some(d) = state.server_details.get(&server) else {
        return gelabber_i18n::app::notify_channel().into();
    };
    let place = rules::post_label(state, channel).unwrap_or_else(|| {
        // A channel the details do not list (yet) is "Kanal", still with
        // its server, as the web titles it (GEL-514).
        let place = d.channels.iter().find(|c| c.id == channel).map_or_else(
            || gelabber_i18n::app::notify_channel().to_owned(),
            |channel| {
                if channel.kind == gelabber_client::ChannelKind::Voice {
                    // A voice channel's chat (GEL-211).
                    gelabber_i18n::chat::toast_voice_chat(channel.name())
                } else {
                    format!("#{}", channel.name())
                }
            },
        );
        rules::title_part(&place)
    });
    // Each part cut on its own: the server, added last, still shows where
    // the system clips a long title.
    format!("{place} · {}", rules::title_part(&d.server.name))
}

/// The conversation in front of the user (`viewedConversation`): the one
/// on the page while the window is in front, but none for a voice channel
/// whose chat is closed (GEL-211).
fn viewed(state: &State, cx: Context) -> Option<Uuid> {
    state
        .view
        .channel
        .filter(|c| cx.in_front && cx.stage != Some(*c))
}

/// The voice channel whose chat `channel` is (GEL-211), if it is one.
fn voice_channel(state: &State, server: Uuid, channel: Uuid) -> Option<&gelabber_client::Channel> {
    state
        .server_details
        .get(&server)?
        .channels
        .iter()
        .find(|c| c.id == channel && c.kind == gelabber_client::ChannelKind::Voice)
}

/// `conversationMembers`: names for the mention tokens of a preview, a
/// server's roles' among them (GEL-107).
fn names(state: &State, server: Uuid, channel: Uuid, dm: bool) -> HashMap<String, String> {
    let mut names = HashMap::new();
    if dm {
        if let Some(me) = state.me() {
            names.insert(me.id.to_string(), me.name.clone());
        }
        if let Some(d) = state.dm(channel) {
            names.insert(d.peer.id.to_string(), d.peer.shown_name().to_owned());
        }
        for m in state.group(channel).iter().flat_map(|g| &g.members) {
            names.insert(m.id.to_string(), m.shown_name().to_owned());
        }
    } else if let Some(detail) = state.server_details.get(&server) {
        names = crate::screens::chat::mentions::server_names(detail);
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_client::{NotificationPrivacy, NotificationSetting, Session, SettingScope, User};
    use serde_json::json;

    /// Records what it is asked to show and close.
    #[derive(Default)]
    struct Fake {
        shown: Mutex<Vec<Notice>>,
        closed: Mutex<Vec<(String, bool)>>,
        /// The system's Do Not Disturb.
        quiet: std::sync::atomic::AtomicBool,
    }

    impl Backend for Fake {
        fn available(&self) -> bool {
            true
        }
        fn known(&self) -> Option<bool> {
            Some(true)
        }
        fn show(&self, notice: Notice) -> Result<(), String> {
            self.shown.lock().push(notice);
            Ok(())
        }
        fn close(&self, tag: &str, prefix: bool) {
            self.closed.lock().push((tag.to_owned(), prefix));
        }
        fn clear(&self) {}
        fn quiet(&self) -> bool {
            self.quiet.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    /// A notification service that answered `known` so far.
    struct Service(Option<bool>);

    impl Backend for Service {
        fn available(&self) -> bool {
            self.0 == Some(true)
        }
        fn known(&self) -> Option<bool> {
            self.0
        }
        fn show(&self, _: Notice) -> Result<(), String> {
            Ok(())
        }
        fn close(&self, _: &str, _: bool) {}
        fn clear(&self) {}
    }

    /// GEL-201 design pass: the settings show the switch off where the
    /// system has no notification service, and only there.
    #[test]
    fn a_system_without_a_notification_service_shows_none() {
        let shows = |known: Option<Option<bool>>| {
            Notifier::new(
                move |_| known.map(|k| Arc::new(Service(k)) as Arc<dyn Backend>),
                Arc::new(|| {}),
            )
            .shows_notifications()
        };
        assert!(!shows(None), "no backend on this platform");
        assert!(!shows(Some(Some(false))), "no service on the session bus");
        assert!(shows(Some(Some(true))));
        assert!(shows(Some(None)), "still asking: not taken away yet");
    }

    fn state(me: Uuid) -> State {
        let user: User = serde_json::from_value(json!({
            "id": me, "email": "lena@example.org", "name": "Lena", "username": "lena", "username_chosen": true,
            "created_at": "2026-01-01T00:00:00Z", "locale": "de", "time_format": "auto",
        }))
        .unwrap();
        let mut state = State::default();
        state.session = Session::Authenticated(Box::new(user));
        state.notification_privacy = Some(NotificationPrivacy {
            hide_content: false,
            ..NotificationPrivacy::default()
        });
        // The unread rows are there: no content notice is in the way.
        let elsewhere = Uuid::new_v4();
        state.read.insert(
            elsewhere,
            serde_json::from_value(json!({
                "channel_id": elsewhere, "server_id": Uuid::new_v4(), "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "unread_count": 0, "mention_count": 0, "suppress_everyone": false, "content_hidden": false,
            }))
            .unwrap(),
        );
        state
    }

    fn created(
        server: Uuid,
        channel: Uuid,
        author: Uuid,
        content: &str,
        mentions: &[Uuid],
    ) -> EventFrame {
        let message = json!({
            "id": Uuid::new_v4(), "channel_id": channel,
            "author": {"id": author, "name": "Anna", "avatar_url": null},
            "content": content, "created_at": Utc::now(), "edited_at": null,
            "revision": 1, "created_order": 1, "mentions": mentions,
        });
        EventFrame {
            t: EventKind::C,
            s: server,
            c: Some(channel),
            n: 1,
            ep: None,
            i: None,
            d: Some(message),
            r: None,
            personal: Personal::No,
        }
    }

    /// The message as its author with an avatar sends it.
    fn pictured(mut event: EventFrame, avatar: &str) -> EventFrame {
        event.d.as_mut().unwrap()["author"]["avatar_url"] = json!(avatar);
        event
    }

    /// The server "Runde" with the text channel "allgemein".
    fn detail(server: Uuid, channel: Uuid) -> gelabber_client::ServerDetail {
        serde_json::from_value(json!({
            "id": server, "name": "Runde", "owner_id": Uuid::new_v4(), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [],
            "channels": [{
                "id": channel, "server_id": server, "limited": false, "role_ids": [],
                "category_id": null, "name": "allgemein", "kind": "text",
                "created_at": "2026-10-01T00:00:00Z",
            }],
            "members": [], "emoji": [],
        }))
        .unwrap()
    }

    fn notifier() -> (Notifier, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        (Notifier::new(move |_| Some(backend), Arc::new(|| {})), fake)
    }

    fn cx(in_front: bool) -> Context {
        Context {
            in_front,
            desktop_enabled: true,
            kinds: Kinds::default(),
            sounds: Kinds::default(),
            toasts: true,
            open_sound: false,
            flash: true,
            stage: None,
            stage_preview: true,
            now_ms: 0,
            server_now: Utc::now(),
            joined: None,
            deafened: false,
            operator_open: false,
            server_settings: None,
            own_requests: false,
        }
    }

    /// GEL-242: a friend or message request, and the acceptance of the
    /// account's own, notifies as the push says it; a click opens the
    /// friend list, the message requests or the DM. In front only the cue
    /// with the popup (none with the popups switched off); under
    /// do-not-disturb nothing, and someone the account blocks announces
    /// nothing at all.
    #[test]
    fn a_request_and_its_acceptance_notify_who() {
        use gelabber_client::RequestEvent::{Accepted, Incoming};
        use gelabber_client::store::RequestKind;
        let (mut notifier, fake) = notifier();
        let me = Uuid::new_v4();
        let mut st = state(me);
        let jonas = gelabber_client::FriendPerson {
            id: Uuid::new_v4(),
            name: "Jonas".into(),
            username: "jonas".into(),
            avatar_url: None,
            style: Default::default(),
        };
        let dm = Uuid::new_v4();
        // A minute apart, past the cue's pacing.
        let at = |minute: i64, in_front: bool, toasts: bool| Context {
            now_ms: minute * 60_000,
            toasts,
            ..cx(in_front)
        };

        st.request_arrive(Incoming, RequestKind::Friend, jonas.clone());
        st.request_arrive(
            Accepted,
            RequestKind::Message { channel: dm },
            jonas.clone(),
        );
        let out = notifier.pass(&st, at(1, false, true));
        assert!(out.sound && out.attention);
        let shown: Vec<_> = fake
            .shown
            .lock()
            .iter()
            .map(|n| (n.title.clone(), n.body.clone()))
            .collect();
        assert_eq!(
            shown,
            [
                (
                    "Jonas hat dir eine Freundschaftsanfrage geschickt".to_owned(),
                    String::new()
                ),
                (
                    "Jonas hat deine Nachrichtenanfrage angenommen".to_owned(),
                    String::new()
                ),
            ]
        );
        let target = |tag: String| notifier.targets.get(&tag).map(|(_, p)| p.clone());
        let friend_tag = format!("gelabber:{me}:request:{}", jonas.id);
        let dm_tag = format!("gelabber:{me}:request:{dm}");
        assert_eq!(target(friend_tag), Some("/d/friends".into()));
        assert_eq!(target(dm_tag), Some(format!("/d/{dm}")));

        // In front: no notification, the cue with the popup.
        st.request_arrive(
            Incoming,
            RequestKind::Message { channel: dm },
            jonas.clone(),
        );
        let out = notifier.pass(&st, at(2, true, true));
        assert!(out.sound && !out.attention);
        st.request_arrive(Incoming, RequestKind::Friend, jonas.clone());
        assert!(
            !notifier.pass(&st, at(3, true, false)).sound,
            "no popup, no cue"
        );
        assert_eq!(fake.shown.lock().len(), 2);

        // Do not disturb drops what comes meanwhile.
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        st.request_arrive(Incoming, RequestKind::Friend, jonas.clone());
        let out = notifier.pass(&st, at(4, false, true));
        assert!(!out.sound && !out.attention);
        st.presence_mode = gelabber_client::ModeState::default();
        assert!(
            !notifier.pass(&st, at(5, false, true)).sound,
            "not saved up for later"
        );
        assert_eq!(fake.shown.lock().len(), 2);

        // Blocked: nothing arrives to announce.
        st.blocks = Some(vec![gelabber_client::BlockedUser {
            id: jonas.id,
            name: jonas.name.clone(),
            avatar_url: None,
            created_at: Utc::now(),
        }]);
        st.request_arrive(Incoming, RequestKind::Friend, jonas.clone());
        let out = notifier.pass(&st, at(6, false, true));
        assert!(!out.sound && !out.attention);
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// GEL-202: a ring notifies as its push says it, with the cue, and a
    /// click joins; with the ring the notification goes. In front only the
    /// cue; quiet, under do-not-disturb or while another client shows the
    /// channel, nothing.
    #[test]
    fn a_ring_notifies_until_it_is_over() {
        let (mut notifier, fake) = notifier();
        let (me, server, lounge, ada) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details
            .insert(server, voice_detail(server, lounge, ada));
        let ring = |st: &mut State, quiet: bool| {
            let notice = gelabber_client::RingNotice {
                id: Uuid::new_v4(),
                at: Utc::now(),
                u: gelabber_client::Author {
                    id: ada,
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                q: quiet,
            };
            st.ring_arrived(server, lounge, notice, Instant::now());
        };
        let at = |minute: i64, in_front: bool| Context {
            now_ms: minute * 60_000,
            ..cx(in_front)
        };
        let shown = || fake.shown.lock().len();

        ring(&mut st, false);
        let out = notifier.pass(&st, at(1, false));
        assert!(out.sound && out.attention);
        let first = fake.shown.lock()[0].clone();
        assert_eq!(
            (first.title.as_str(), first.body.as_str()),
            ("Ada · Runde", "Ada holt dich in Lounge")
        );
        assert_eq!(notifier.pass(&st, at(2, false)), Outcome::default(), "once");
        notifier.clicks.lock().push(Report::Clicked {
            tag: first.tag,
            activation: None,
        });
        let out = notifier.pass(&st, at(3, false));
        assert_eq!((out.focus, out.join), (true, Some((server, lounge))));
        assert_eq!(out.navigate, None);

        // Rung again, and answered on another device.
        ring(&mut st, false);
        notifier.pass(&st, at(4, false));
        let tag = fake.shown.lock()[1].tag.clone();
        assert!(fake.closed.lock().is_empty());
        st.ring_over(lounge);
        notifier.pass(&st, at(5, false));
        assert_eq!(*fake.closed.lock(), [(tag, false)]);

        ring(&mut st, false);
        assert!(notifier.pass(&st, at(6, true)).sound);
        ring(&mut st, true);
        assert_eq!(notifier.pass(&st, at(7, false)), Outcome::default());
        st.notifiers.front = vec![lounge];
        ring(&mut st, false);
        assert_eq!(notifier.pass(&st, at(8, false)), Outcome::default());
        // Shown in front by this window itself, it has the cue.
        st.view.channel = Some(lounge);
        ring(&mut st, false);
        assert!(notifier.pass(&st, at(9, true)).sound);
        st.notifiers.front.clear();
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        ring(&mut st, false);
        assert_eq!(notifier.pass(&st, at(10, false)), Outcome::default());
        assert_eq!(shown(), 2);

        // With hidden content neither the server nor the channel.
        st.presence_mode = gelabber_client::ModeState::default();
        st.notification_privacy = None;
        ring(&mut st, false);
        notifier.pass(&st, at(11, false));
        let hidden = fake.shown.lock()[2].clone();
        assert_eq!(
            (hidden.title.as_str(), hidden.body.as_str()),
            ("Ada holt dich in einen Sprachkanal", "")
        );
    }

    /// GEL-322: a call in a conversation notifies like a ring: titled who
    /// calls, of a group its name too unless the content is hidden; a click
    /// takes the call.
    #[test]
    fn a_conversations_call_notifies_like_a_ring() {
        let (mut notifier, fake) = notifier();
        let (me, group, ada) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let member = |id: Uuid, name: &str| {
            serde_json::json!({"id": id, "name": name, "avatar_url": null,
                "joined_at": "2026-12-01T00:00:00Z"})
        };
        st.dms = vec![
            serde_json::from_value(serde_json::json!({
                "id": group, "kind": "group", "callable": false, "created_at": "2026-12-01T00:00:00Z",
                "name": "Wanderfreunde", "members": [member(me, "Ich"), member(ada, "Ada")],
            }))
            .unwrap(),
        ];
        let ring = |st: &mut State| {
            let notice = gelabber_client::RingNotice {
                id: Uuid::new_v4(),
                at: Utc::now(),
                u: gelabber_client::Author {
                    id: ada,
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                q: false,
            };
            st.ring_arrived(group, group, notice, Instant::now());
        };
        let at = |minute: i64| Context {
            now_ms: minute * 60_000,
            ..cx(false)
        };
        ring(&mut st);
        let out = notifier.pass(&st, at(1));
        assert!(out.sound && out.attention);
        let shown = fake.shown.lock()[0].clone();
        assert_eq!(
            (shown.title.as_str(), shown.body.as_str()),
            ("Ada ruft an", "Wanderfreunde")
        );
        notifier.clicks.lock().push(Report::Clicked {
            tag: shown.tag,
            activation: None,
        });
        assert_eq!(notifier.pass(&st, at(2)).join, Some((group, group)));

        st.notification_privacy = None;
        ring(&mut st);
        notifier.pass(&st, at(3));
        let hidden = fake.shown.lock()[1].clone();
        assert_eq!(
            (hidden.title.as_str(), hidden.body.as_str()),
            ("Ada ruft an", "")
        );
    }

    /// An official message from the operators (GEL-191) notifies like a
    /// direct message: titled "{instance} (Operator)", its text or only
    /// that one came, a click opens their conversation. In front only the
    /// cue; on their page, under do-not-disturb, nothing.
    #[test]
    fn an_official_message_notifies_like_a_direct_message() {
        let (mut notifier, fake) = notifier();
        let me = Uuid::new_v4();
        let mut st = state(me);
        st.operator_messages = Some(
            serde_json::from_value(json!({
                "instance": "gelabber.example.org", "contact": null, "unread": 1,
                "messages": [],
            }))
            .unwrap(),
        );
        let arrive = |st: &mut State, content: &str| {
            st.operator_arrive(gelabber_client::OperatorMessageArrived {
                id: Uuid::new_v4(),
                content: content.into(),
                created_at: Utc::now(),
            });
        };
        arrive(&mut st, "Dein Server ist **wieder sichtbar**.");
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "gelabber.example.org (Operator)");
        assert_eq!(shown[0].body, "Dein Server ist wieder sichtbar.");
        assert!(out.sound && out.attention);
        let tag = format!("gelabber:{me}:operator");
        assert_eq!(shown[0].tag, tag);
        assert_eq!(
            notifier.targets.get(&tag).map(|(_, p)| p.clone()),
            Some("/d/operator".into())
        );
        // Each once.
        notifier.pass(
            &st,
            Context {
                now_ms: 60_000,
                ..cx(false)
            },
        );
        assert_eq!(fake.shown.lock().len(), 1);

        // Hidden content: only that one came.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        arrive(&mut st, "Geheim");
        notifier.pass(
            &st,
            Context {
                now_ms: 120_000,
                ..cx(false)
            },
        );
        let last = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(last.title, "gelabber.example.org (Operator)");
        assert_eq!(last.body, "Neue Nachricht");

        // In front: no system notification, the cue with the popup; on
        // their page the cue only where it is asked for.
        arrive(&mut st, "Vorne");
        let out = notifier.pass(
            &st,
            Context {
                now_ms: 180_000,
                ..cx(true)
            },
        );
        assert!(out.sound);
        arrive(&mut st, "Auf der Seite");
        let page = Context {
            now_ms: 240_000,
            operator_open: true,
            ..cx(true)
        };
        assert!(!notifier.pass(&st, page).sound);
        assert_eq!(fake.shown.lock().len(), 2);
        // Read there, their notification goes.
        assert!(fake.closed.lock().contains(&(tag.clone(), false)));

        // Do not disturb drops what comes meanwhile.
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        arrive(&mut st, "Still");
        notifier.pass(
            &st,
            Context {
                now_ms: 300_000,
                ..cx(false)
            },
        );
        st.presence_mode = gelabber_client::ModeState::default();
        let out = notifier.pass(
            &st,
            Context {
                now_ms: 360_000,
                ..cx(false)
            },
        );
        assert_eq!(fake.shown.lock().len(), 2);
        assert!(!out.sound);
    }

    /// GEL-231: a reaction to my message out of front is a system
    /// notification of its own per message, which a click opens at the
    /// message; with the content hidden only who reacted. In front only
    /// the cue with the popup, none on the conversation itself; under do
    /// not disturb nothing, and nothing saved up for later.
    #[test]
    fn a_reaction_notifies_out_of_front_and_opens_the_message() {
        let (mut notifier, fake) = notifier();
        let me = Uuid::new_v4();
        let chat = Uuid::new_v4();
        let mut st = state(me);
        let react = |st: &mut State, others: u32| {
            let message = Uuid::new_v4();
            st.reactions_arrived.push(gelabber_client::ReactionNotice {
                message,
                channel: chat,
                server: None,
                emoji: "👍".into(),
                from: gelabber_client::Author {
                    id: Uuid::new_v4(),
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                others,
                excerpt: "hallo zusammen".into(),
                at: Utc::now(),
            });
            message
        };
        let at = |now_ms, in_front| Context {
            now_ms,
            ..cx(in_front)
        };
        let first = react(&mut st, 0);
        let out = notifier.pass(&st, at(0, false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].title,
            "Ada hat mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(shown[0].body, "hallo zusammen");
        let tag = format!("gelabber:{me}:reaction:{first}");
        assert_eq!(shown[0].tag, tag);
        assert_eq!(
            notifier.targets.get(&tag).map(|(_, p)| p.clone()),
            Some(format!("/d/{chat}?m={first}"))
        );
        assert!(out.sound);
        assert!(!out.attention, "a reaction is no direct message");
        // Each once.
        notifier.pass(&st, at(60_000, false));
        assert_eq!(fake.shown.lock().len(), 1);

        // Hidden content: who reacted, without the message.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        react(&mut st, 1);
        notifier.pass(&st, at(120_000, false));
        let last = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(
            last.title,
            "Ada und 1 weitere Person haben mit 👍 auf deine Nachricht reagiert"
        );
        assert_eq!(last.body, "");

        // In front: no system notification, the cue with the popup; none
        // while the conversation is on the page.
        react(&mut st, 0);
        assert!(notifier.pass(&st, at(180_000, true)).sound);
        st.view.channel = Some(chat);
        react(&mut st, 0);
        assert!(!notifier.pass(&st, at(240_000, true)).sound);
        st.view.channel = None;
        assert_eq!(fake.shown.lock().len(), 2);

        // Do not disturb drops what comes meanwhile.
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        react(&mut st, 0);
        assert!(!notifier.pass(&st, at(300_000, false)).sound);
        st.presence_mode = gelabber_client::ModeState::default();
        assert!(!notifier.pass(&st, at(360_000, false)).sound);
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// GEL-146: a new request to join notifies who answers it with who
    /// asked, several with how many; a click opens the queue. Muted, at
    /// "nothing" or under do not disturb it says nothing, nor with the kind
    /// for servers off; with the content hidden it does not name the
    /// server. In front the cue with the popup, none on that page.
    #[test]
    fn new_requests_to_join_notify_and_open_the_queue() {
        let (mut notifier, fake) = notifier();
        let (me, server) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        st.servers = vec![detail(server, Uuid::new_v4()).server];
        let ask = |st: &mut State, new: serde_json::Value| {
            st.join_requests_arrived
                .push((server, serde_json::from_value(new).unwrap()));
        };
        let kai = json!({"n": 1, "u": {"id": Uuid::new_v4(), "name": "Kai", "username": "kai"}});
        let said = |fake: &Fake| {
            let shown = fake.shown.lock();
            shown.last().map(|n| (n.title.clone(), n.body.clone()))
        };
        let setting = |level: Option<&str>, muted: bool| -> Vec<NotificationSetting> {
            serde_json::from_value(json!([{
                "scope": "server", "id": server, "level": level, "muted": muted,
                "muted_until": null, "voice": false, "live": null, "suppress_everyone": false,
            }]))
            .unwrap()
        };

        ask(&mut st, kai.clone());
        assert!(notifier.pass(&st, without(Kind::Request, false, 0)).sound);
        assert_eq!(
            said(&fake),
            Some(("Kai möchte beitreten".into(), "Runde".into()))
        );
        let tag = format!("gelabber:{me}:{server}");
        assert_eq!(
            notifier.targets.get(&tag).map(|(_, p)| p.clone()),
            Some(format!(
                "/s/{server}/settings#server-settings-beitrittsanfragen"
            ))
        );
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        ask(&mut st, json!({"n": 3}));
        notifier.pass(&st, without(Kind::Request, false, 1));
        assert_eq!(
            said(&fake),
            Some(("3 neue Beitrittsanfragen".into(), String::new()))
        );

        ask(&mut st, kai.clone());
        assert!(!notifier.pass(&st, without(Kind::Server, false, 2)).sound);
        for silent in [setting(None, true), setting(Some("none"), false)] {
            st.notification_settings = silent;
            ask(&mut st, kai.clone());
            assert!(!notifier.pass(&st, without(Kind::Dm, false, 3)).sound);
        }
        st.notification_settings.clear();
        st.presence_mode.mode = gelabber_client::PresenceMode::Dnd;
        ask(&mut st, kai.clone());
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 4)).sound);
        st.presence_mode = gelabber_client::ModeState::default();
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 5)).sound);
        assert_eq!(fake.shown.lock().len(), 2);

        ask(&mut st, kai.clone());
        assert!(notifier.pass(&st, without(Kind::Dm, true, 6)).sound);
        ask(&mut st, kai);
        let there = Context {
            server_settings: Some(server),
            ..without(Kind::Dm, true, 7)
        };
        assert!(!notifier.pass(&st, there).sound);
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// GEL-150: the decline of the own request to join names the server and
    /// when to ask again, and leads to the own requests; with the content
    /// hidden it names neither. With the kind for requests off, or under do
    /// not disturb, it says nothing; in front the cue with the popup, none
    /// on that page.
    #[test]
    fn a_declined_request_to_join_notifies_and_opens_the_own_requests() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let (mut notifier, fake) = notifier();
        let (me, server) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let decline = |st: &mut State| {
            st.joins_declined.push(gelabber_client::JoinDecline {
                server,
                name: "Ruderverein".into(),
                icon_url: None,
                retry_at: "2026-12-29T10:00:00Z".parse().unwrap(),
            });
        };
        let title = "Deine Beitrittsanfrage wurde nicht angenommen";
        decline(&mut st);
        assert!(notifier.pass(&st, without(Kind::Server, false, 0)).sound);
        decline(&mut st);
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        assert!(notifier.pass(&st, without(Kind::Server, false, 1)).sound);
        let body = "Ruderverein: Du kannst ab dem 29. Dezember 2026 wieder anfragen.";
        let said: Vec<_> = {
            let shown = fake.shown.lock();
            shown
                .iter()
                .map(|n| (n.title.clone(), n.body.clone()))
                .collect()
        };
        assert_eq!(
            said,
            [
                (title.to_owned(), body.to_owned()),
                (title.to_owned(), String::new())
            ]
        );
        let tag = format!("gelabber:{me}:declined:{server}");
        let path = notifier.targets.get(&tag).map(|(_, path)| path.as_str());
        assert_eq!(path, Some("/join-requests"));

        decline(&mut st);
        assert!(!notifier.pass(&st, without(Kind::Request, false, 2)).sound);
        st.presence_mode.mode = gelabber_client::PresenceMode::Dnd;
        decline(&mut st);
        assert!(!notifier.pass(&st, without(Kind::Server, false, 3)).sound);
        st.presence_mode = gelabber_client::ModeState::default();
        decline(&mut st);
        assert!(notifier.pass(&st, without(Kind::Server, true, 4)).sound);
        decline(&mut st);
        let there = Context {
            own_requests: true,
            ..without(Kind::Server, true, 5)
        };
        assert!(!notifier.pass(&st, there).sound);
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// GEL-120: a due reminder out of front is a system notification of its
    /// own, which a click opens at the message, also with a message's kind
    /// off; with the content hidden it says only that one is due. In front
    /// the cue with the popup, also over its own conversation; under do not
    /// disturb nothing.
    #[test]
    fn a_due_reminder_notifies_and_opens_the_message() {
        let (mut notifier, fake) = notifier();
        let me = Uuid::new_v4();
        let (chat, message) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let remind = |st: &mut State| {
            let id = Uuid::new_v4();
            st.reminders_arrived.push(gelabber_client::ReminderNotice {
                id,
                message,
                channel: chat,
                server: None,
                voice_chat: false,
                from: gelabber_client::Author {
                    id: Uuid::new_v4(),
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                excerpt: "hallo zusammen".into(),
                at: Utc::now(),
            });
            id
        };
        let id = remind(&mut st);
        assert!(notifier.pass(&st, without(Kind::Dm, false, 0)).sound);
        let shown = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(shown.title, "Erinnerung: Nachricht von Ada");
        assert_eq!(shown.body, "hallo zusammen");
        let tag = format!("gelabber:{me}:reminder:{id}");
        assert_eq!(shown.tag, tag);
        assert_eq!(
            notifier.targets.get(&tag).map(|(_, p)| p.clone()),
            Some(format!("/d/{chat}?m={message}"))
        );

        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        remind(&mut st);
        notifier.pass(&st, without(Kind::Dm, false, 1));
        let shown = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(shown.title, "Erinnerung an eine gespeicherte Nachricht");
        assert_eq!(shown.body, "");

        st.view.channel = Some(chat);
        remind(&mut st);
        assert!(notifier.pass(&st, without(Kind::Dm, true, 2)).sound);
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        remind(&mut st);
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 3)).sound);
        st.presence_mode = gelabber_client::ModeState::default();
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 4)).sound);
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// GEL-280: the start of an event is a system notification that opens
    /// its voice channel, a cancelled one opens the overview; a quiet one
    /// shows none, and neither does one that came in "Nicht stören".
    #[test]
    fn news_of_an_event_notifies_and_opens_its_channel() {
        use gelabber_client::{EventNews, EventNotice};

        let (mut notifier, fake) = notifier();
        let me = Uuid::new_v4();
        let (server, channel) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let tell = |st: &mut State, k: EventNews, q: bool| {
            let id = Uuid::new_v4();
            st.event_notices.push(EventNotice {
                id,
                k,
                event: Uuid::new_v4(),
                server,
                channel,
                title: "Spieleabend".into(),
                server_name: "Runde".into(),
                voice: "Lounge".into(),
                starts_at: Utc::now(),
                at: Utc::now(),
                q,
            });
            format!("gelabber:{me}:event:{id}")
        };
        let target = |notifier: &Notifier, tag: &str| {
            let (_, path) = notifier.targets.get(tag).cloned().unwrap();
            path
        };
        let tag = tell(&mut st, EventNews::Started, false);
        assert!(notifier.pass(&st, without(Kind::Dm, false, 0)).sound);
        let shown = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(shown.title, "Spieleabend beginnt");
        assert_eq!(shown.body, "Lounge · Runde");
        assert_eq!(target(&notifier, &tag), format!("/s/{server}/c/{channel}"));

        let tag = tell(&mut st, EventNews::Cancelled, false);
        notifier.pass(&st, without(Kind::Dm, false, 1));
        let shown = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(shown.title, "Spieleabend wurde abgesagt");
        assert_eq!(target(&notifier, &tag), format!("/s/{server}"));

        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        tell(&mut st, EventNews::Moved, false);
        notifier.pass(&st, without(Kind::Dm, false, 2));
        let shown = fake.shown.lock().last().cloned().unwrap();
        assert_eq!(shown.title, "Ein Event wurde verschoben");
        assert_eq!(shown.body, "");
        assert_eq!(fake.shown.lock().len(), 3);

        // In front only the cue, with the popup.
        tell(&mut st, EventNews::Started, false);
        assert!(notifier.pass(&st, without(Kind::Dm, true, 3)).sound);
        tell(&mut st, EventNews::Started, true);
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 4)).sound);
        tell(&mut st, EventNews::Started, false);
        assert!(!notifier.pass(&st, without(Kind::Server, false, 5)).sound);
        st.presence_mode = gelabber_client::ModeState {
            mode: gelabber_client::PresenceMode::Dnd,
            until: None,
        };
        tell(&mut st, EventNews::Started, false);
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 6)).sound);
        st.presence_mode = gelabber_client::ModeState::default();
        assert!(!notifier.pass(&st, without(Kind::Dm, false, 7)).sound);
        assert_eq!(fake.shown.lock().len(), 3);
    }

    /// The server "Runde" with the voice channel "Lounge" I may join, and
    /// Ada.
    fn voice_detail(server: Uuid, lounge: Uuid, ada: Uuid) -> gelabber_client::ServerDetail {
        serde_json::from_value(json!({
            "id": server, "name": "Runde", "owner_id": Uuid::new_v4(), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": ["join_voice"], "blocked": false, "member_permissions": ["join_voice"],
            "roles": [], "categories": [],
            "channels": [{
                "id": lounge, "server_id": server, "limited": false, "role_ids": [], "category_id": null, "name": "Lounge",
                "kind": "voice", "created_at": "2026-10-01T00:00:00Z",
            }],
            "members": [{
                "user_id": ada, "name": "Ada", "username": "ada", "deactivated": false, "bot": false,
                "avatar_url": null,
                "role_ids": [], "joined_at": "2026-10-01T00:00:00Z", "role": "member",
            }], "emoji": [],
        }))
        .unwrap()
    }

    fn live_start(
        seq: u64,
        server: Uuid,
        lounge: Uuid,
        user: Uuid,
    ) -> gelabber_client::store::LiveStart {
        gelabber_client::store::LiveStart {
            seq,
            server,
            channel: lounge,
            user,
            heard_ms: 0,
            at: Utc::now(),
        }
    }

    /// GEL-235: a reaction in a DM is a direct message's kind, one in a
    /// server a server message's: with that kind off, no system
    /// notification.
    #[test]
    fn a_reaction_follows_the_kind_of_its_conversation() {
        let (mut notifier, fake) = notifier();
        let mut st = state(Uuid::new_v4());
        let react = |st: &mut State, server: Option<Uuid>| {
            st.reactions_arrived.push(gelabber_client::ReactionNotice {
                message: Uuid::new_v4(),
                channel: Uuid::new_v4(),
                server,
                emoji: "👍".into(),
                from: gelabber_client::Author {
                    id: Uuid::new_v4(),
                    name: "Ada".into(),
                    avatar_url: None,
                    deleted: false,
                    bot: false,
                    webhook: false,
                },
                others: 0,
                excerpt: "hallo".into(),
                at: Utc::now(),
            });
        };
        react(&mut st, None);
        notifier.pass(&st, without(Kind::Dm, false, 0));
        assert_eq!(fake.shown.lock().len(), 0);
        react(&mut st, Some(Uuid::new_v4()));
        notifier.pass(&st, without(Kind::Dm, false, 1));
        assert_eq!(fake.shown.lock().len(), 1);
        react(&mut st, Some(Uuid::new_v4()));
        notifier.pass(&st, without(Kind::Server, false, 2));
        assert_eq!(fake.shown.lock().len(), 1);
    }

    /// A pass's context with system notifications of `kind` switched off.
    fn without(kind: Kind, in_front: bool, minute: i64) -> Context {
        let mut kinds = Kinds::default();
        kinds.set(kind, false);
        Context {
            kinds,
            now_ms: minute * 60_000,
            ..cx(in_front)
        }
    }

    /// The titles shown so far.
    fn titles(fake: &Fake) -> Vec<String> {
        fake.shown.lock().iter().map(|n| n.title.clone()).collect()
    }

    /// GEL-910: a kind without its sound still shows; the other kinds keep
    /// theirs.
    #[test]
    fn a_kind_without_its_sound_shows_quietly() {
        use gelabber_client::RequestEvent::Incoming;
        use gelabber_client::store::RequestKind;
        let (mut notifier, fake) = notifier();
        let mut st = state(Uuid::new_v4());
        let mut sounds = Kinds::default();
        sounds.set(Kind::Request, false);
        let quiet = |minute: i64| Context {
            sounds,
            now_ms: minute * 60_000,
            ..cx(false)
        };
        notifier.pass(&st, quiet(0));
        let mia = gelabber_client::FriendPerson {
            id: Uuid::new_v4(),
            name: "Mia".into(),
            username: "mia".into(),
            avatar_url: None,
            style: Default::default(),
        };
        st.request_arrive(Incoming, RequestKind::Friend, mia);
        assert!(!notifier.pass(&st, quiet(1)).sound);
        assert_eq!(titles(&fake).len(), 1);
    }

    /// GEL-235: "Servernachrichten" off, a server's message shows no system
    /// notification, a mention neither, and with none its cue stays
    /// quiet; a direct message still shows. In front the popup's cue holds.
    #[test]
    fn server_messages_switched_off_show_no_system_notification() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "hallo", &[]));
        tap(&created(server, Uuid::new_v4(), anna, "du", &[me]));
        let out = notifier.pass(&st, without(Kind::Server, false, 1));
        assert!(titles(&fake).is_empty() && !out.sound);
        let dm = Uuid::new_v4();
        tap(&created(dm, dm, anna, "privat", &[]));
        notifier.pass(&st, without(Kind::Server, false, 2));
        assert_eq!(titles(&fake), ["Anna"]);
        tap(&created(server, channel, anna, "vorne", &[me]));
        assert!(notifier.pass(&st, without(Kind::Server, true, 3)).sound);
    }

    /// GEL-235: "Direktnachrichten" off, a direct message and an official
    /// message show no system notification; the taskbar still flashes,
    /// and a server's message still shows.
    #[test]
    fn direct_messages_switched_off_show_no_system_notification() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let dm = Uuid::new_v4();
        tap(&created(dm, dm, anna, "privat", &[]));
        let out = notifier.pass(&st, without(Kind::Dm, false, 1));
        assert!(titles(&fake).is_empty() && !out.sound);
        assert!(out.attention, "the flash is not the notification");
        st.operator_arrive(gelabber_client::OperatorMessageArrived {
            id: Uuid::new_v4(),
            content: "Wartung".into(),
            created_at: Utc::now(),
        });
        notifier.pass(&st, without(Kind::Dm, false, 2));
        assert!(titles(&fake).is_empty());
        tap(&created(server, channel, anna, "hallo", &[]));
        notifier.pass(&st, without(Kind::Dm, false, 3));
        assert_eq!(fake.shown.lock().len(), 1);
        assert_eq!(fake.shown.lock()[0].body, "hallo");
    }

    /// GEL-311: a group's message is titled with the group, as its author
    /// alone does not say where it came from; a mention names the group
    /// above the text.
    #[test]
    fn a_group_message_names_the_group() {
        let (me, anna, ben, group) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let member = |id: Uuid, name: &str| json!({"id": id, "name": name, "avatar_url": null, "joined_at": "2026-12-01T00:00:00Z"});
        st.dms = vec![
            serde_json::from_value(json!({
                "id": group, "kind": "group", "callable": false, "created_at": "2026-12-01T00:00:00Z",
                "name": "Wanderfreunde",
                "members": [member(me, "Lena"), member(anna, "Anna"), member(ben, "Ben")],
            }))
            .unwrap(),
        ];
        let shown = |content: &str, mentions: &[Uuid]| {
            let (mut notifier, fake) = notifier();
            let tap = notifier.tap(Arc::new(|| {}));
            tap(&created(group, group, anna, content, mentions));
            notifier.pass(&st, cx(false));
            let shown = fake.shown.lock();
            assert_eq!(shown.len(), 1, "{content}");
            (shown[0].title.clone(), shown[0].body.clone())
        };
        assert_eq!(
            shown("Samstag?", &[]),
            ("Anna · Wanderfreunde".to_owned(), "Samstag?".to_owned())
        );
        assert_eq!(
            shown("Kommst du?", &[me]),
            (
                "Anna hat dich erwähnt".to_owned(),
                "Wanderfreunde\nKommst du?".to_owned()
            )
        );
    }

    /// GEL-235: "Freundschafts- und Nachrichtenanfragen" off, a request
    /// shows no system notification; the taskbar still flashes, a direct
    /// message still shows.
    #[test]
    fn requests_switched_off_show_no_system_notification() {
        use gelabber_client::RequestEvent::Incoming;
        use gelabber_client::store::RequestKind;
        let (mut notifier, fake) = notifier();
        let (me, anna) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let jonas = gelabber_client::FriendPerson {
            id: Uuid::new_v4(),
            name: "Jonas".into(),
            username: "jonas".into(),
            avatar_url: None,
            style: Default::default(),
        };
        st.request_arrive(Incoming, RequestKind::Friend, jonas);
        let out = notifier.pass(&st, without(Kind::Request, false, 1));
        assert!(titles(&fake).is_empty() && !out.sound);
        assert!(out.attention);
        let tap = notifier.tap(Arc::new(|| {}));
        let dm = Uuid::new_v4();
        tap(&created(dm, dm, anna, "privat", &[]));
        notifier.pass(&st, without(Kind::Request, false, 2));
        assert_eq!(titles(&fake), ["Anna"]);
    }

    /// GEL-235: "Anrufe und Live" off, a new Live shows no system
    /// notification and plays no cue; messages still show.
    #[test]
    fn calls_and_live_switched_off_show_no_system_notification() {
        let (mut notifier, fake) = notifier();
        let (me, ada, server, lounge) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details
            .insert(server, voice_detail(server, lounge, ada));
        st.live_started = vec![live_start(1, server, lounge, ada)];
        let out = notifier.pass(&st, without(Kind::Voice, false, 1));
        assert!(titles(&fake).is_empty() && !out.live_sound);
        let tap = notifier.tap(Arc::new(|| {}));
        let dm = Uuid::new_v4();
        tap(&created(dm, dm, ada, "privat", &[]));
        notifier.pass(&st, without(Kind::Voice, false, 2));
        assert_eq!(titles(&fake), ["Anna"]);
    }

    /// GEL-235: one Live notice per streamer and server in half an hour;
    /// the server's "Live notices" on announce it at "Only @mentions", off
    /// silence it at "all", and the account's switch off silences it where
    /// the server has no choice.
    #[test]
    fn live_notices_follow_the_live_choice_and_come_once_per_half_hour() {
        let (mut notifier, fake) = notifier();
        let (me, ada, server, lounge) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details
            .insert(server, voice_detail(server, lounge, ada));
        let mut seq = 0;
        let mut live = |st: &mut State, minute: i64| {
            seq += 1;
            st.live_started.push(gelabber_client::store::LiveStart {
                heard_ms: minute * 60_000,
                ..live_start(seq, server, lounge, ada)
            });
            let at = Context {
                now_ms: minute * 60_000,
                ..cx(false)
            };
            notifier.pass(st, at);
            fake.shown.lock().len()
        };
        let row = |level, live| NotificationSetting {
            scope: SettingScope::Server,
            id: server,
            level: Some(level),
            muted: false,
            muted_until: None,
            voice: false,
            live,
            suppress_everyone: false,
        };
        use gelabber_client::NotificationLevel::{All, Mentions};
        assert_eq!(live(&mut st, 0), 1);
        // The same streamer on the same server within half an hour.
        assert_eq!(live(&mut st, 29), 1);
        st.notification_settings = vec![row(Mentions, Some(true))];
        assert_eq!(live(&mut st, 30), 2);
        st.notification_settings = vec![row(All, Some(false))];
        assert_eq!(live(&mut st, 61), 2);
        st.notification_settings = vec![row(All, None)];
        st.notification_privacy = Some(NotificationPrivacy {
            live_notices: false,
            ..NotificationPrivacy::default()
        });
        assert_eq!(live(&mut st, 92), 2);
        st.notification_privacy = Some(NotificationPrivacy::default());
        assert_eq!(live(&mut st, 123), 3);
    }

    /// liveNotices.test.ts "announces a start event with a toast, a
    /// notification and the cue", and no cue deafened.
    #[test]
    fn a_new_live_notifies_with_the_cue_and_a_click_opens_its_channel() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, ada, server, lounge) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details
            .insert(server, voice_detail(server, lounge, ada));
        // Half an hour apart, past the rate of Live notices (GEL-235).
        let start = |seq| gelabber_client::store::LiveStart {
            heard_ms: seq as i64 * rules::LIVE_NOTICE_GAP_MS,
            ..live_start(seq, server, lounge, ada)
        };
        st.live_started = vec![start(1)];
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Ada · Runde");
        assert_eq!(shown[0].body, "Ada ist live in Lounge.");
        assert!(out.live_sound);
        // Each start once; deafened the notice comes without its cue.
        assert!(!notifier.pass(&st, cx(false)).live_sound);
        st.live_started.push(start(2));
        let out = notifier.pass(
            &st,
            Context {
                deafened: true,
                now_ms: 60_000,
                ..cx(false)
            },
        );
        assert_eq!(fake.shown.lock().len(), 2);
        assert!(!out.live_sound);
        // In the call there, nothing.
        st.live_started.push(start(3));
        notifier.pass(
            &st,
            Context {
                joined: Some((server, lounge)),
                ..cx(false)
            },
        );
        assert_eq!(fake.shown.lock().len(), 2);
        // The system holds notifications back (GEL-247): the notice goes
        // to it, the cue stays quiet.
        fake.quiet.store(true, std::sync::atomic::Ordering::Relaxed);
        st.live_started.push(start(4));
        let out = notifier.pass(
            &st,
            Context {
                now_ms: 120_000,
                ..cx(false)
            },
        );
        assert_eq!(fake.shown.lock().len(), 3);
        assert!(!out.live_sound);
        let tag = format!("gelabber:{me}:{lounge}");
        assert_eq!(
            notifier.targets.get(&tag).map(|(_, p)| p.clone()),
            Some(format!("/s/{server}/c/{lounge}"))
        );
    }

    /// GEL-211: a message of a voice channel's chat names the chat, and
    /// its click opens the chat, not only the stage.
    #[test]
    fn a_voice_chats_message_names_the_chat_and_a_click_opens_it() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, anna, server, lounge) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let detail = serde_json::from_value(json!({
            "id": server, "name": "Runde", "owner_id": Uuid::new_v4(), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [],
            "channels": [{
                "id": lounge, "server_id": server, "limited": false, "role_ids": [], "category_id": null, "name": "Lounge",
                "kind": "voice", "created_at": "2026-10-01T00:00:00Z",
            }],
            "members": [], "emoji": [],
        }))
        .unwrap();
        st.server_details.insert(server, detail);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, lounge, anna, "kommt wer?", &[]));
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Anna · Chat in Lounge · Runde");
        assert_eq!(
            notifier.targets.get(&shown[0].tag).map(|(_, p)| p.clone()),
            Some(format!("/s/{server}/c/{lounge}#chat"))
        );
    }

    /// GEL-272: a reply in a followed post notifies like one to the
    /// account's own message, also at "Nur @Erwähnungen", under its forum
    /// and title; muted it does not.
    #[test]
    fn a_reply_in_a_followed_post_notifies_with_its_place() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (forum, post) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let mut detail = detail(server, forum);
        detail.channels[0].kind = gelabber_client::ChannelKind::Forum;
        detail.channels[0].stored_name = "hilfe".into();
        st.server_details.insert(server, detail);
        let row = |muted: bool| {
            serde_json::from_value(json!({
                "channel_id": post, "server_id": server, "forum_id": forum,
                "title": "Mein Mikrofon knackt", "following": true,
                "read_message_id": null, "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "unread_count": 0, "mention_count": 0, "level": "mentions",
                "muted": muted, "muted_until": null, "suppress_everyone": false, "content_hidden": false,
            }))
            .unwrap()
        };
        let tap = notifier.tap(Arc::new(|| {}));
        st.read.insert(post, row(true));
        tap(&created(server, post, anna, "bei mir auch", &[]));
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());

        st.read.insert(post, row(false));
        tap(&created(server, post, anna, "bei mir auch", &[]));
        let mut later = cx(false);
        later.now_ms += 60_000;
        notifier.pass(&st, later);
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].title,
            "Anna · hilfe › Mein Mikrofon knackt · Runde"
        );
        assert_eq!(
            notifier.targets.get(&shown[0].tag).map(|(_, p)| p.clone()),
            Some(format!("/s/{server}/c/{post}"))
        );
    }

    /// GEL-272: what came as `mp` names the account, also where nothing in
    /// the message says so (a reply to it); the post's topic brings it a
    /// second time without a second notification.
    #[test]
    fn a_reply_from_mp_notifies_where_only_mentions_do() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let post = Uuid::new_v4();
        let mut st = state(me);
        let row = json!({
            "channel_id": post, "server_id": server, "read_message_id": null,
            "read_at": null, "read_order": null, "membership_at": "2026-01-01T00:00:00Z",
            "latest_order": null, "unread_count": 0, "mention_count": 0, "level": "mentions",
            "muted": false, "muted_until": null, "suppress_everyone": true, "content_hidden": false,
        });
        st.read.insert(post, serde_json::from_value(row).unwrap());
        let tap = notifier.tap(Arc::new(|| {}));
        let mut reply = created(server, post, anna, "Sieben sind es", &[me]);
        tap(&reply);
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());

        reply.d.as_mut().unwrap()["id"] = json!(Uuid::new_v4());
        reply.personal = Personal::Named;
        tap(&reply);
        reply.personal = Personal::No;
        tap(&reply);
        notifier.pass(&st, cx(false));
        assert_eq!(fake.shown.lock().len(), 1);
    }

    /// The first reply after a quiet time comes as `mp` to all who follow the
    /// post, whether or not it names them. `@here` does so only for who does
    /// not ignore it (GEL-207).
    #[test]
    fn a_reply_from_mp_is_a_mention_only_where_here_counts() {
        for (text, here, ignored, title) in [
            ("Sieben", false, false, "Anna · #allgemein · Runde"),
            ("@here Sieben", true, true, "Anna · #allgemein · Runde"),
            ("@here Sieben", true, false, "Anna hat dich erwähnt"),
        ] {
            let (mut notifier, fake) = notifier();
            let [me, anna, server, post] = [(); 4].map(|()| Uuid::new_v4());
            let mut st = state(me);
            st.server_details.insert(server, detail(server, post));
            let row = json!({
                "channel_id": post, "server_id": server, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "unread_count": 0, "mention_count": 0, "level": "mentions",
                "muted": false, "muted_until": null, "suppress_everyone": ignored, "content_hidden": false,
            });
            st.read.insert(post, serde_json::from_value(row).unwrap());
            let tap = notifier.tap(Arc::new(|| {}));
            let named = if here { vec![me] } else { Vec::new() };
            let mut reply = created(server, post, anna, text, &named);
            reply.personal = Personal::Reply;
            tap(&reply);
            notifier.pass(&st, cx(false));
            let shown = fake.shown.lock().clone();
            assert_eq!(shown[0].title, title, "{text}, ignored: {ignored}");
        }
    }

    /// GEL-514: a channel the server's details do not list yet is
    /// "Kanal", with its server, as the web titles it.
    #[test]
    fn an_unknown_channel_still_names_its_server() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, anna, server, fresh) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let detail = serde_json::from_value(json!({
            "id": server, "name": "Runde", "owner_id": Uuid::new_v4(), "icon_url": null,
            "created_at": "2026-10-01T00:00:00Z", "role": "member",
            "default_notify_level": "all", "afk_timeout_s": 900,
            "description": "", "join_approval": false, "join_message_required": false,
            "role_choice": false, "needs_rules": false,
            "adult": false, "adult_notice": false, "channel_notices": [],
            "permissions": [], "blocked": false, "member_permissions": [],
            "roles": [], "categories": [], "channels": [], "members": [], "emoji": [],
        }))
        .unwrap();
        st.server_details.insert(server, detail);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, fresh, anna, "neu hier", &[]));
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Anna · Kanal · Runde");
    }

    #[test]
    fn a_foreign_message_notifies_once_while_the_window_is_away_and_a_click_opens_it() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let clicks: Arc<Mutex<Option<Callback>>> = Arc::default();
        let keep = clicks.clone();
        let mut notifier = Notifier::new(
            move |report| {
                *keep.lock() = Some(report);
                Some(backend)
            },
            Arc::new(|| {}),
        );
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let first = created(
            server,
            channel,
            anna,
            "hallo <@00000000-0000-0000-0000-000000000000>",
            &[],
        );
        tap(&first);
        tap(&first);
        // In front: nothing; then away.
        let out = notifier.pass(&st, cx(true));
        assert!(fake.shown.lock().is_empty() && !out.sound);
        tap(&created(server, channel, anna, "noch mal", &[me]));
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        // GEL-514 (F12): a mention's title is the person, the place the
        // text's first line.
        assert_eq!(shown[0].title, "Anna hat dich erwähnt");
        assert_eq!(shown[0].body, "Kanal\nnoch mal");
        assert_eq!(shown[0].tag, format!("gelabber:{me}:{channel}"));
        assert!(out.sound && !out.attention);
        // Five seconds per conversation; own messages never.
        tap(&created(server, channel, anna, "und noch", &[]));
        tap(&created(server, Uuid::new_v4(), me, "meins", &[]));
        notifier.pass(&st, cx(false));
        assert_eq!(fake.shown.lock().len(), 1);
        // The click brings the window and the conversation.
        let report = clicks.lock().clone().unwrap();
        report(Report::Clicked {
            tag: shown[0].tag.clone(),
            activation: None,
        });
        let out = notifier.pass(&st, cx(false));
        assert!(out.focus);
        assert_eq!(out.navigate, Some(format!("/s/{server}/c/{channel}")));
        // Reading the conversation takes its notification down.
        st.view.channel = Some(channel);
        notifier.pass(&st, cx(true));
        assert!(fake.closed.lock().contains(&(shown[0].tag.clone(), false)));
    }

    /// GEL-217: an edit that mentions me for the first time notifies as a
    /// new mention, live as of the edit however old the message, and once
    /// however often its event comes; an edit that does not stays quiet.
    #[test]
    fn an_edit_that_mentions_me_anew_notifies_once() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details.insert(server, detail(server, channel));
        let tap = notifier.tap(Arc::new(|| {}));
        let edited = |now: &[Uuid]| {
            let mut event = created(server, channel, anna, "hallo <@x>", &[me]);
            event.t = EventKind::E;
            let d = event.d.as_mut().unwrap();
            d["created_at"] = json!(Utc::now() - chrono::Duration::hours(1));
            d["edited_at"] = json!(Utc::now());
            d["mentioned_now"] = json!(now);
            event
        };
        // Someone else's new mention, and an edit that names nobody anew.
        tap(&edited(&[Uuid::new_v4()]));
        let mut plain = edited(&[]);
        plain
            .d
            .as_mut()
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("mentioned_now");
        tap(&plain);
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());

        let mention = edited(&[me]);
        tap(&mention);
        tap(&mention);
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Anna hat dich erwähnt");
        assert!(out.sound);
        let mut later = cx(false);
        later.now_ms += 60_000;
        tap(&mention);
        notifier.pass(&st, later);
        assert_eq!(fake.shown.lock().len(), 1);
    }

    /// GEL-207: with the server's switch on, `@everyone` and `@here` alone
    /// do not notify at "Nur @Erwähnungen", and an edit that adds one is no
    /// new mention, while `<@me>` and a role I hold still notify as a
    /// mention. The switch comes from the read row, else from the settings.
    #[test]
    fn an_ignored_everyone_does_not_notify_and_a_personal_mention_does() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel, role) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let mut detail = detail(server, channel);
        detail.members = vec![
            serde_json::from_value(json!({
                "user_id": me, "name": "Lena", "username": "lena", "deactivated": false, "bot": false,
                "avatar_url": null,
                "joined_at": "2026-10-01T00:00:00Z", "status_text": null,
                "accent_color": null, "avatar_decoration": null, "role": "member",
                "role_ids": [role], "timeout_until": null,
            }))
            .unwrap(),
        ];
        st.server_details.insert(server, detail);
        st.read.insert(
            channel,
            serde_json::from_value(json!({
                "channel_id": channel, "server_id": server, "read_message_id": null,
                "read_at": null, "read_order": null,
                "membership_at": "2026-01-01T00:00:00Z", "latest_order": null,
                "unread_count": 0, "mention_count": 0, "level": "mentions",
                "muted": false, "muted_until": null, "suppress_everyone": true, "content_hidden": false,
            }))
            .unwrap(),
        );
        let tap = notifier.tap(Arc::new(|| {}));
        let everyone = |content: &str| {
            let mut event = created(server, channel, anna, content, &[me]);
            event.d.as_mut().unwrap()["mention_everyone"] = json!(true);
            event
        };
        tap(&everyone("@everyone essen"));
        tap(&created(server, channel, anna, "@here essen", &[me]));
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());
        let mut later = cx(false);
        later.now_ms += 60_000;
        tap(&created(
            server,
            channel,
            anna,
            &format!("essen <@{me}>"),
            &[me],
        ));
        notifier.pass(&st, later);
        assert_eq!(fake.shown.lock().len(), 1);
        assert_eq!(fake.shown.lock()[0].title, "Anna hat dich erwähnt");
        let mut by_role = created(server, channel, anna, "essen <@&x>", &[me]);
        by_role.d.as_mut().unwrap()["mention_roles"] = json!([role]);
        tap(&by_role);
        later.now_ms += 60_000;
        notifier.pass(&st, later);
        assert_eq!(fake.shown.lock().len(), 2);

        // At "Alle Nachrichten" an edit that adds `@everyone` is no new
        // mention; the switch from the settings, without a read row.
        st.read.clear();
        st.notification_settings = vec![NotificationSetting {
            scope: SettingScope::Server,
            id: server,
            level: Some(gelabber_client::NotificationLevel::All),
            muted: false,
            muted_until: None,
            voice: false,
            live: None,
            suppress_everyone: true,
        }];
        let mut edit = everyone("@everyone essen jetzt");
        edit.t = EventKind::E;
        let d = edit.d.as_mut().unwrap();
        d["created_at"] = json!(Utc::now() - chrono::Duration::hours(1));
        d["edited_at"] = json!(Utc::now());
        d["mentioned_now"] = json!([me]);
        tap(&edit);
        later.now_ms += 60_000;
        notifier.pass(&st, later);
        assert_eq!(fake.shown.lock().len(), 2);
        // Off, the same edit is a mention.
        st.notification_settings[0].suppress_everyone = false;
        let mut again = edit.clone();
        again.d.as_mut().unwrap()["id"] = json!(Uuid::new_v4());
        tap(&again);
        later.now_ms += 60_000;
        notifier.pass(&st, later);
        assert_eq!(fake.shown.lock().len(), 3);
    }

    /// One message, one notification per account (GEL-125): a conversation
    /// another client of the account shows in front is not announced here;
    /// one it does not show is.
    #[test]
    fn a_conversation_shown_in_front_elsewhere_is_left_to_that_client() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, anna, server, channel, other) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.notifiers = gelabber_client::Notifiers {
            front: vec![channel],
            native: true,
        };
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "gesehen", &[]));
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());
        tap(&created(server, other, anna, "woanders", &[]));
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].body, "woanders");
    }

    #[test]
    fn mutes_hidden_content_and_direct_messages() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.notification_settings = vec![NotificationSetting {
            scope: SettingScope::Server,
            id: server,
            level: None,
            muted: true,
            muted_until: None,
            voice: false,
            live: None,
            suppress_everyone: false,
        }];
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "leise", &[]));
        notifier.pass(&st, cx(false));
        assert!(fake.shown.lock().is_empty());
        // A DM, with the content hidden: who wrote, nothing more, and the
        // taskbar asks for attention.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        let dm = Uuid::new_v4();
        tap(&created(dm, dm, anna, "geheim", &[]));
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Neue Nachricht von Anna");
        assert_eq!(shown[0].body, "");
        assert!(out.attention);
        // Switching it on took down what showed the message before.
        assert!(
            fake.closed
                .lock()
                .contains(&(format!("gelabber:{me}:"), true))
        );
        // Signed out: the account's notifications go.
        st.session = Session::Anonymous;
        notifier.pass(&st, cx(false));
        assert_eq!(
            fake.closed.lock().last().unwrap(),
            &(format!("gelabber:{me}:"), true)
        );
    }

    /// GEL-204: with the flash switched off a direct message still notifies,
    /// and does not use up the next one's flash.
    #[test]
    fn a_direct_message_flashes_the_taskbar_only_with_the_switch_on() {
        let (mut notifier, fake) = notifier();
        let (me, anna) = (Uuid::new_v4(), Uuid::new_v4());
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let mut message = |flash| {
            let dm = Uuid::new_v4();
            tap(&created(dm, dm, anna, "hallo", &[]));
            notifier.pass(&st, Context { flash, ..cx(false) }).attention
        };
        assert!(!message(false));
        assert_eq!(fake.shown.lock().len(), 1);
        assert!(message(true), "the same moment, switched on again");
        assert_eq!(fake.shown.lock().len(), 2);
    }

    /// The author alone names a DM (GEL-514), and the preview is plain
    /// text.
    #[test]
    fn a_direct_message_names_its_author_once() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let mut notifier = Notifier::new(move |_| Some(backend), Arc::new(|| {}));
        let (me, anna, dm) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(dm, dm, anna, "**Film** oder ||Spiel||?", &[]));
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].title, "Anna");
        assert_eq!(shown[0].body, "Film oder ▒▒▒?");
    }

    /// GEL-292, GEL-337: they can write under any name, also a member's; a
    /// bot is a member and can have a nickname.
    #[test]
    fn the_notification_of_a_bot_or_a_webhook_says_what_it_is() {
        for (webhook, title) in [
            (false, "Bot Wetterfee hat dich erwähnt"),
            (true, "Webhook Anna hat dich erwähnt"),
        ] {
            let (mut notifier, fake) = notifier();
            let [me, poster, server, channel] = [(); 4].map(|()| Uuid::new_v4());
            let mut st = state(me);
            let mut detail = detail(server, channel);
            if !webhook {
                let bot = json!({
                    "user_id": poster, "name": "Anna", "username": "anna", "nickname": "Wetterfee",
                    "deactivated": false, "avatar_url": null, "role_ids": [], "bot": true,
                    "joined_at": "2026-10-01T00:00:00Z", "role": "member",
                });
                detail.members = vec![serde_json::from_value(bot).unwrap()];
            }
            st.server_details.insert(server, detail);
            let mut posted = created(server, channel, poster, "fertig", &[me]);
            let author = &mut posted.d.as_mut().unwrap()["author"];
            author["bot"] = json!(true);
            author["webhook"] = json!(webhook);
            let tap = notifier.tap(Arc::new(|| {}));
            tap(&posted);
            notifier.pass(&st, cx(false));
            let shown = fake.shown.lock().clone();
            assert_eq!(shown[0].title, title);
        }
    }

    /// Behind a content notice not confirmed yet a notification says only
    /// where, without who and what (GEL-264).
    #[test]
    fn a_marked_channels_notification_says_only_where() {
        let (mut notifier, fake) = notifier();
        let [me, anna, server, channel] = [(); 4].map(|()| Uuid::new_v4());
        let mut st = state(me);
        let mut marked = detail(server, channel);
        marked.channels[0].content_warning = Some(gelabber_client::ContentWarning::Spoiler);
        marked.channel_notices = vec![channel];
        st.server_details.insert(server, marked);
        let tap = notifier.tap(Arc::new(|| {}));
        let says = pictured(
            created(server, channel, anna, "geheim", &[me]),
            "/uploads/a.webp",
        );
        tap(&says);
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().last().cloned().expect("a notification");
        assert_eq!(shown.title, "Neue Nachricht in #allgemein · Runde");
        assert_eq!(shown.body, "");
        assert!(shown.picture.is_none());
    }

    /// Before the unread rows are loaded nobody knows whether a notice is in
    /// front of the channel (GEL-264).
    #[test]
    fn a_message_before_the_unread_rows_says_only_where() {
        let (mut notifier, fake) = notifier();
        let [me, anna, server, channel] = [(); 4].map(|()| Uuid::new_v4());
        let mut st = state(me);
        st.read.clear();
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "geheim", &[me]));
        notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().last().cloned().expect("a notification");
        assert_eq!(shown.body, "");
        assert!(!shown.title.contains("Anna"), "{}", shown.title);
    }

    /// Several servers have a "#allgemein": the title says which (GEL-201).
    #[test]
    fn a_channels_notification_names_its_server() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.server_details.insert(server, detail(server, channel));
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "hallo", &[]));
        notifier.pass(&st, cx(false));
        tap(&created(server, channel, anna, "du da", &[me]));
        notifier.pass(
            &st,
            Context {
                now_ms: 6_000,
                ..cx(false)
            },
        );
        let shown: Vec<(String, String)> = fake
            .shown
            .lock()
            .iter()
            .map(|n| (n.title.clone(), n.body.clone()))
            .collect();
        // GEL-514 (F13): the second, which replaces the first, may come
        // from someone else: titled by place, the author before the text,
        // the count last.
        assert_eq!(
            shown,
            [
                ("Anna · #allgemein · Runde".into(), "hallo".into()),
                (
                    "#allgemein · Runde".into(),
                    "Anna: du da\n2 neue Nachrichten".into()
                ),
            ]
        );
        // With the content hidden, neither the channel nor the server.
        // Switching that on took the standing notification down.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        tap(&created(server, channel, anna, "geheim", &[]));
        notifier.pass(
            &st,
            Context {
                now_ms: 12_000,
                ..cx(false)
            },
        );
        let last = fake.shown.lock().last().unwrap().clone();
        assert_eq!(
            (last.title.as_str(), last.body.as_str()),
            ("Neue Nachricht von Anna", "")
        );
        // GEL-201 design pass: each part is cut on its own, so a long name
        // does not push the server out of a title shown on one line.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: false,
            ..NotificationPrivacy::default()
        });
        let mut long = detail(server, channel);
        long.server.name = "Die Wohnzimmer-Runde am Sonntag".into();
        long.channels[0].stored_name = "ankündigungen-und-termine".into();
        st.server_details.insert(server, long);
        // Read meanwhile: the next is one message again.
        st.view.channel = Some(channel);
        notifier.pass(&st, cx(true));
        st.view.channel = None;
        tap(&created(server, channel, anna, "lang", &[me]));
        notifier.pass(
            &st,
            Context {
                now_ms: 18_000,
                ..cx(false)
            },
        );
        let last = fake.shown.lock().last().unwrap().clone();
        assert_eq!(last.title, "Anna hat dich erwähnt");
        assert_eq!(
            last.body,
            "#ankündigungen-und-t… · Die Wohnzimmer-Runde…\nlang"
        );
    }

    /// In front no system notification shows; the cue goes with the popup
    /// of a direct message or mention (GEL-201).
    #[test]
    fn in_front_a_direct_message_or_mention_sounds_with_its_popup() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel, dm) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let mut now_ms = 0;
        // Each pass a burst later, so only the rules decide.
        let mut sounds = |notifier: &mut Notifier, st: &State, event: EventFrame, cx: Context| {
            now_ms += 6_000;
            tap(&event);
            notifier.pass(st, Context { now_ms, ..cx }).sound
        };
        let front = cx(true);
        // Any message of a channel has its popup, but only who is addressed
        // hears it.
        let plain = || created(server, channel, anna, "hallo", &[]);
        let mention = || created(server, channel, anna, "du", &[me]);
        let direct = || created(dm, dm, anna, "hallo", &[]);
        assert!(!sounds(&mut notifier, &st, plain(), front));
        assert!(sounds(&mut notifier, &st, mention(), front));
        assert!(sounds(&mut notifier, &st, direct(), front));
        assert!(!sounds(
            &mut notifier,
            &st,
            created(dm, dm, me, "meins", &[]),
            front
        ));
        // Without the popup there is nothing the cue goes with.
        let no_popup = Context {
            toasts: false,
            ..front
        };
        assert!(!sounds(&mut notifier, &st, direct(), no_popup));
        // Another client of the account shows the conversation.
        st.notifiers.front = vec![dm];
        assert!(!sounds(&mut notifier, &st, direct(), front));
        st.notifiers.front.clear();
        // A muted conversation stays silent.
        st.notification_settings = vec![NotificationSetting {
            scope: SettingScope::Channel,
            id: dm,
            level: None,
            muted: true,
            muted_until: None,
            voice: false,
            live: None,
            suppress_everyone: false,
        }];
        assert!(!sounds(&mut notifier, &st, direct(), front));
        st.notification_settings.clear();
        // Nothing of this is a system notification.
        assert!(fake.shown.lock().is_empty());
        // One cue for a burst.
        tap(&direct());
        tap(&mention());
        let at = Context {
            now_ms: 1_000_000,
            ..front
        };
        assert!(notifier.pass(&st, at).sound);
        tap(&direct());
        let soon = Context {
            now_ms: 1_004_000,
            ..front
        };
        assert!(!notifier.pass(&st, soon).sound);
    }

    /// The conversation being read is silent unless the switch "Ton für die
    /// geöffnete Unterhaltung" asks for the cue; then any message has it.
    #[test]
    fn the_open_conversation_sounds_only_where_asked_for() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.view.channel = Some(channel);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "du", &[me]));
        assert!(!notifier.pass(&st, cx(true)).sound);
        let asked = |now_ms| Context {
            open_sound: true,
            now_ms,
            ..cx(true)
        };
        tap(&created(server, channel, anna, "hallo", &[]));
        assert!(notifier.pass(&st, asked(6_000)).sound);
        // My own message is not news to me.
        tap(&created(server, channel, me, "meins", &[]));
        assert!(!notifier.pass(&st, asked(12_000)).sound);
        // Another conversation keeps its own rule: no cue for a plain message.
        tap(&created(server, Uuid::new_v4(), anna, "nebenan", &[]));
        assert!(!notifier.pass(&st, asked(18_000)).sound);
        assert!(fake.shown.lock().is_empty());
    }

    /// GEL-211 with GEL-201: a voice channel on the page whose chat is
    /// closed is not being read. A mention there pops up over the stage,
    /// and the cue goes with that preview under its own switch; with the
    /// chat open it is the conversation being read.
    #[test]
    fn a_voice_channel_with_its_chat_closed_sounds_with_the_stage_preview() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, lounge) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.view.channel = Some(lounge);
        let tap = notifier.tap(Arc::new(|| {}));
        let closed = |now_ms, stage_preview| Context {
            stage: Some(lounge),
            stage_preview,
            toasts: false,
            now_ms,
            ..cx(true)
        };
        tap(&created(server, lounge, anna, "du", &[me]));
        assert!(notifier.pass(&st, closed(0, true)).sound);
        tap(&created(server, lounge, anna, "du", &[me]));
        assert!(!notifier.pass(&st, closed(6_000, false)).sound);
        assert!(fake.shown.lock().is_empty());
    }

    /// A notification that replaces older ones of its conversation says how
    /// many messages it stands for (GEL-201).
    #[test]
    fn a_notification_that_replaces_older_ones_counts_the_messages() {
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let reports: Arc<Mutex<Option<Callback>>> = Arc::default();
        let keep = reports.clone();
        let mut notifier = Notifier::new(
            move |report| {
                *keep.lock() = Some(report);
                Some(backend)
            },
            Arc::new(|| {}),
        );
        let (me, anna, server, channel, other) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let mut now_ms = 0;
        let mut body = |notifier: &mut Notifier, st: &State, channel: Uuid, text: &str| {
            now_ms += 6_000;
            tap(&created(server, channel, anna, text, &[]));
            notifier.pass(
                st,
                Context {
                    now_ms,
                    ..cx(false)
                },
            );
            fake.shown.lock().last().unwrap().body.clone()
        };
        assert_eq!(body(&mut notifier, &st, channel, "eins"), "eins");
        assert_eq!(
            body(&mut notifier, &st, channel, "zwei"),
            "Anna: zwei\n2 neue Nachrichten"
        );
        // Each conversation counts its own.
        assert_eq!(body(&mut notifier, &st, other, "nebenan"), "nebenan");
        assert_eq!(
            body(&mut notifier, &st, channel, "drei"),
            "Anna: drei\n3 neue Nachrichten"
        );
        // Dismissed, the next one replaces nothing.
        let report = reports.lock().clone().unwrap();
        report(Report::Closed {
            tag: format!("gelabber:{me}:{channel}"),
        });
        assert_eq!(body(&mut notifier, &st, channel, "vier"), "vier");
        assert_eq!(
            body(&mut notifier, &st, channel, "fünf"),
            "Anna: fünf\n2 neue Nachrichten"
        );
        // Read, the count starts again.
        st.view.channel = Some(channel);
        notifier.pass(&st, cx(true));
        st.view.channel = None;
        assert_eq!(body(&mut notifier, &st, channel, "sechs"), "sechs");
        // A click opens the conversation: the same.
        report(Report::Clicked {
            tag: format!("gelabber:{me}:{channel}"),
            activation: None,
        });
        assert_eq!(body(&mut notifier, &st, channel, "sieben"), "sieben");
        // GEL-514 (F14): with the content hidden the text stays empty, no
        // count either. Switching that on took the standing notifications
        // down.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        assert_eq!(body(&mut notifier, &st, channel, "acht"), "");
        assert_eq!(body(&mut notifier, &st, channel, "neun"), "");
        // GEL-201 design pass: and the title names several messages.
        let titles: Vec<String> = fake
            .shown
            .lock()
            .iter()
            .rev()
            .take(2)
            .map(|n| n.title.clone())
            .collect();
        assert_eq!(
            titles,
            ["Neue Nachrichten von Anna", "Neue Nachricht von Anna"]
        );
    }

    /// "3 neue Nachrichten" counts messages (GEL-201): also those that
    /// came too fast after a notification to get one of their own.
    #[test]
    fn messages_that_came_too_fast_to_show_count_with_the_next_notification() {
        use picture::tests::{AVATAR, png};
        let fake = Arc::new(Fake::default());
        let backend: Arc<dyn Backend> = fake.clone();
        let reports: Arc<Mutex<Option<Callback>>> = Arc::default();
        let keep = reports.clone();
        let mut notifier = Notifier::new(
            move |report| {
                *keep.lock() = Some(report);
                Some(backend)
            },
            Arc::new(|| {}),
        );
        let (me, anna, dm, other) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        // The bodies shown so far, after `event` arrived at `now_ms`.
        let bodies = |notifier: &mut Notifier, now_ms: i64, event: EventFrame| {
            tap(&event);
            notifier.pass(
                &st,
                Context {
                    now_ms,
                    ..cx(false)
                },
            );
            let shown = fake.shown.lock();
            shown.iter().map(|n| n.body.clone()).collect::<Vec<_>>()
        };
        let direct = |text: &str| created(dm, dm, anna, text, &[]);
        // Three within four seconds: one notification. The fourth says four.
        assert_eq!(bodies(&mut notifier, 0, direct("eins")), ["eins"]);
        assert_eq!(bodies(&mut notifier, 2_000, direct("zwei")), ["eins"]);
        assert_eq!(bodies(&mut notifier, 4_000, direct("drei")), ["eins"]);
        assert_eq!(
            bodies(&mut notifier, 6_000, direct("vier")).last().unwrap(),
            "vier\n4 neue Nachrichten"
        );
        // Dismissed, nothing stands: what comes too fast after that is not
        // counted on, and the count starts again.
        let report = reports.lock().clone().unwrap();
        report(Report::Closed {
            tag: format!("gelabber:{me}:{dm}"),
        });
        assert_eq!(bodies(&mut notifier, 8_000, direct("fünf")).len(), 2);
        assert_eq!(
            bodies(&mut notifier, 12_000, direct("sechs"))
                .last()
                .unwrap(),
            "sechs"
        );
        assert_eq!(
            bodies(&mut notifier, 18_000, direct("sieben"))
                .last()
                .unwrap(),
            "sieben\n2 neue Nachrichten"
        );
        // A message that came while the first one still waited for its
        // sender's picture counts too.
        let face = |text: &str| pictured(created(other, other, anna, text, &[]), AVATAR);
        assert_eq!(bodies(&mut notifier, 30_000, face("a")).len(), 4);
        // Both within the picture's wait (`picture::WAIT_MS`).
        assert_eq!(bodies(&mut notifier, 30_200, face("b")).len(), 4);
        notifier.pictures.settle(AVATAR, Some(&png(8, 8)));
        assert_eq!(
            bodies(&mut notifier, 30_300, created(dm, dm, me, "meins", &[]))
                .last()
                .unwrap(),
            "a"
        );
        assert_eq!(
            bodies(&mut notifier, 36_000, face("c")).last().unwrap(),
            "c\n3 neue Nachrichten"
        );
    }

    /// Someone blocked raises nothing, not even a mention (#565): neither
    /// the cue in front (GEL-201) nor a notification, its cue or the flash.
    #[test]
    fn someone_blocked_raises_nothing() {
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel, dm) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        st.blocks = Some(vec![
            serde_json::from_value(json!({
                "id": anna, "name": "Anna", "avatar_url": null,
                "created_at": "2026-10-01T00:00:00Z",
            }))
            .unwrap(),
        ]);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&created(server, channel, anna, "du", &[me]));
        assert_eq!(notifier.pass(&st, cx(true)), Outcome::default());
        tap(&created(server, channel, anna, "du", &[me]));
        tap(&created(dm, dm, anna, "hallo", &[]));
        let away = Context {
            now_ms: 6_000,
            ..cx(false)
        };
        assert_eq!(notifier.pass(&st, away), Outcome::default());
        assert!(fake.shown.lock().is_empty());
        // No longer blocked, the same mention is heard in front.
        st.blocks = Some(Vec::new());
        tap(&created(server, channel, anna, "du", &[me]));
        let front = Context {
            now_ms: 12_000,
            ..cx(true)
        };
        assert!(notifier.pass(&st, front).sound);
    }

    /// GEL-247: while the system holds notifications back (Do Not
    /// Disturb, Focus assist), a message plays no cue, in front or away;
    /// the notification still goes to the system, which holds it.
    #[test]
    fn while_the_system_holds_notifications_a_message_plays_no_cue() {
        use std::sync::atomic::Ordering;
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel, dm) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        fake.quiet.store(true, Ordering::Relaxed);
        tap(&created(dm, dm, anna, "hallo", &[]));
        let out = notifier.pass(&st, cx(false));
        assert_eq!(fake.shown.lock().len(), 1);
        assert!(!out.sound);
        assert!(out.attention, "the taskbar still flashes");
        tap(&created(server, channel, anna, "du", &[me]));
        let front = Context {
            now_ms: 6_000,
            ..cx(true)
        };
        assert!(!notifier.pass(&st, front).sound);
        // The system lets notifications through again: the cue is back.
        fake.quiet.store(false, Ordering::Relaxed);
        tap(&created(server, channel, anna, "du", &[me]));
        let front = Context {
            now_ms: 12_000,
            ..cx(true)
        };
        assert!(notifier.pass(&st, front).sound);
    }

    /// A notice that waits for its picture is a system notification for a
    /// window that is away. Should the window come in front meanwhile, on
    /// another conversation, none shows: the popup is up, and the cue of a
    /// direct message or mention goes with it.
    #[test]
    fn a_notice_that_waits_for_its_picture_is_dropped_once_the_window_is_in_front() {
        use picture::tests::{AVATAR, png};
        let (mut notifier, fake) = notifier();
        let (me, anna, server, channel, dm) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let at = |in_front, now_ms| Context {
            now_ms,
            ..cx(in_front)
        };
        tap(&pictured(created(dm, dm, anna, "hallo", &[]), AVATAR));
        assert!(!notifier.pass(&st, at(false, 0)).sound);
        let out = notifier.pass(&st, at(true, 500));
        assert!(out.sound);
        // The picture comes, the window goes away again: it stays dropped.
        notifier.pictures.settle(AVATAR, Some(&png(8, 8)));
        assert!(!notifier.pass(&st, at(false, 1_000)).sound);
        assert!(!notifier.pass(&st, at(false, picture::WAIT_MS)).sound);
        assert!(fake.shown.lock().is_empty());
        // A channel message that names nobody has no cue in front.
        let other = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/2b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        tap(&pictured(
            created(server, channel, anna, "an alle", &[]),
            other,
        ));
        assert!(!notifier.pass(&st, at(false, 10_000)).sound);
        assert!(!notifier.pass(&st, at(true, 10_500)).sound);
        notifier.pass(&st, at(false, 10_000 + picture::WAIT_MS));
        assert!(fake.shown.lock().is_empty());
    }

    /// GEL-94: a message in a server comes with the picture its author has
    /// there, a direct message with their account's.
    #[test]
    fn a_server_message_comes_with_the_picture_there() {
        use picture::tests::AVATAR;
        let there = format!(
            "/api/server-avatars/{id}/{id}/{id}",
            id = Uuid::from_u128(1)
        );
        let (server, channel, dm) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (me, anna) = (Uuid::new_v4(), Uuid::new_v4());
        let mut st = state(me);
        let mut detail = detail(server, channel);
        detail.members = serde_json::from_value(json!([{
            "user_id": anna, "name": "Anna", "username": "anna", "avatar_url": AVATAR,
            "server_avatar_url": there, "joined_at": "2026-10-01T00:00:00Z",
            "status_text": null, "accent_color": null, "avatar_decoration": null,
            "role": "member", "role_ids": [], "deactivated": false, "bot": false,
        }]))
        .unwrap();
        st.server_details.insert(server, detail);
        for (event, picture) in [
            (
                created(server, channel, anna, "hallo", &[me]),
                there.as_str(),
            ),
            (created(dm, dm, anna, "hallo", &[]), AVATAR),
        ] {
            let (mut notifier, _fake) = notifier();
            notifier.tap(Arc::new(|| {}))(&pictured(event, AVATAR));
            notifier.pass(&st, cx(false));
            assert_eq!(notifier.pictures.take_wanted(), [picture]);
        }
    }

    /// A picture that is slow (the fetch may run far longer than a notice
    /// waits) holds back one notice, not every later one of its author.
    #[test]
    fn a_slow_picture_is_waited_for_once() {
        use picture::tests::{AVATAR, png};
        let (mut notifier, fake) = notifier();
        let (me, anna, dm) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        let shown = |notifier: &mut Notifier, now_ms: i64, text: Option<&str>| {
            if let Some(text) = text {
                tap(&pictured(created(dm, dm, anna, text, &[]), AVATAR));
            }
            notifier.pass(
                &st,
                Context {
                    now_ms,
                    ..cx(false)
                },
            );
            let shown = fake.shown.lock();
            shown
                .iter()
                .map(|n| (n.body.clone(), n.picture.is_some()))
                .collect::<Vec<_>>()
        };
        assert!(shown(&mut notifier, 0, Some("eins")).is_empty());
        assert_eq!(notifier.pictures.take_wanted(), [AVATAR]);
        // The app wakes when the wait ends, not with its next repaint
        // (GEL-514).
        let out = notifier.pass(
            &st,
            Context {
                now_ms: 100,
                ..cx(false)
            },
        );
        assert_eq!(out.wake_in_ms, Some(picture::WAIT_MS - 100));
        assert_eq!(
            shown(&mut notifier, picture::WAIT_MS, None),
            [("eins".to_owned(), false)]
        );
        // Still on its way: the next notice shows at once, and nothing is
        // asked for a second time.
        assert_eq!(
            shown(&mut notifier, 10_000, Some("zwei")).last().unwrap(),
            &("zwei\n2 neue Nachrichten".to_owned(), false)
        );
        assert!(notifier.pictures.take_wanted().is_empty());
        // Once it has come, it shows.
        notifier.pictures.settle(AVATAR, Some(&png(8, 8)));
        assert_eq!(
            shown(&mut notifier, 20_000, Some("drei")).last().unwrap(),
            &("drei\n3 neue Nachrichten".to_owned(), true)
        );
    }

    /// The sender's uploaded avatar is the notification's picture: the
    /// notice waits for it, and shows without one when it does not come.
    #[test]
    fn a_notification_shows_its_senders_picture() {
        use picture::tests::{AVATAR, png};
        let (mut notifier, fake) = notifier();
        let (me, anna, dm, slow) = (
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        );
        let mut st = state(me);
        let tap = notifier.tap(Arc::new(|| {}));
        tap(&pictured(created(dm, dm, anna, "hallo", &[]), AVATAR));
        let out = notifier.pass(&st, cx(false));
        // Nothing yet, and no cue without its notification.
        assert!(fake.shown.lock().is_empty() && !out.sound);
        assert_eq!(notifier.pictures.take_wanted(), [AVATAR]);
        assert!(!notifier.pass(&st, cx(false)).sound);
        assert!(fake.shown.lock().is_empty());
        notifier.pictures.settle(AVATAR, Some(&png(8, 8)));
        let out = notifier.pass(&st, cx(false));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].body, "hallo");
        let picture = shown[0].picture.as_deref().expect("a picture");
        assert_eq!((picture.width, picture.height), (8, 8));
        assert!(out.sound);
        // The next one has it at once; with the content hidden too, as a
        // face says nothing the name does not.
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: true,
            ..NotificationPrivacy::default()
        });
        tap(&pictured(created(dm, dm, anna, "geheim", &[]), AVATAR));
        notifier.pass(
            &st,
            Context {
                now_ms: 6_000,
                ..cx(false)
            },
        );
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[1].title, "Neue Nachricht von Anna");
        assert!(shown[1].picture.is_some());
        st.notification_privacy = Some(NotificationPrivacy {
            hide_content: false,
            ..NotificationPrivacy::default()
        });
        // A linked avatar is another host's: the app's icon stays, at once.
        tap(&pictured(
            created(slow, slow, anna, "verlinkt", &[]),
            "https://bilder.example/anna.png",
        ));
        notifier.pass(
            &st,
            Context {
                now_ms: 12_000,
                ..cx(false)
            },
        );
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[2].picture, None);
        assert!(notifier.pictures.take_wanted().is_empty());
        // A picture that does not come: the notice shows without it once
        // the wait is over, not before.
        let other = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/2b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        tap(&pictured(created(slow, slow, anna, "langsam", &[]), other));
        let at = |now_ms| Context {
            now_ms,
            ..cx(false)
        };
        notifier.pass(&st, at(20_000));
        notifier.pass(&st, at(20_000 + picture::WAIT_MS - 1));
        assert_eq!(fake.shown.lock().len(), 3);
        let out = notifier.pass(&st, at(20_000 + picture::WAIT_MS));
        let shown = fake.shown.lock().clone();
        assert_eq!(shown.len(), 4);
        // It replaces the one before in this conversation.
        assert_eq!(shown[3].body, "langsam\n2 neue Nachrichten");
        assert_eq!(shown[3].picture, None);
        assert!(out.sound);
        // Read before the picture came, the notice is not needed any more.
        notifier.pictures.settle(other, None);
        tap(&pictured(created(slow, slow, anna, "gelesen", &[]), other));
        notifier.pass(&st, at(30_000));
        st.view.channel = Some(slow);
        notifier.pass(
            &st,
            Context {
                in_front: true,
                ..at(30_001)
            },
        );
        st.view.channel = None;
        notifier.pass(&st, at(30_000 + picture::WAIT_MS));
        assert_eq!(fake.shown.lock().len(), 4);
    }

    /// The avatar comes through the client's session from the server.
    #[test]
    fn the_picture_is_fetched_from_the_server() {
        use picture::tests::{AVATAR, png};
        let origin = crate::images::tests::serve(vec![(AVATAR, png(200, 200))]);
        let client = Client::new(&origin).expect("client");
        let (notifier, _fake) = notifier();
        assert_eq!(notifier.pictures.want(Some(AVATAR)), Lookup::Loading);
        for url in notifier.pictures.take_wanted() {
            notifier.fetch(&client, url);
        }
        let mut found = Lookup::Loading;
        crate::app::testkit::eventually("the avatar to be fetched and decoded", || {
            found = notifier.pictures.waited(AVATAR);
            found != Lookup::Loading
        });
        let Lookup::Ready(picture) = found.clone() else {
            panic!("no picture");
        };
        assert_eq!(
            (picture.width, picture.height),
            (picture::SIDE, picture::SIDE)
        );
        // A file the server does not have settles too, without a picture.
        let gone = "/api/avatars/0b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d/3b7c5f0e-8a0e-4c11-9f43-3f1d1b2a4c5d";
        assert_eq!(notifier.pictures.want(Some(gone)), Lookup::Loading);
        notifier.fetch(&client, gone.to_owned());
        crate::app::testkit::eventually("the missing avatar to settle", || {
            found = notifier.pictures.waited(gone);
            found != Lookup::Loading
        });
        assert_eq!(found, Lookup::None);
    }

    /// A fetch that ends without an answer (its task dropped before the
    /// bytes came) leaves no avatar loading: later notices of its author do
    /// not wait for it, and the next one asks for it again.
    #[test]
    fn a_fetch_that_ends_early_settles_its_picture() {
        use picture::tests::AVATAR;
        let pictures = Pictures::default();
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        let work = fetched(
            pictures.fetch(AVATAR.to_owned()),
            std::future::pending(),
            Arc::new(|| {}),
        );
        assert_eq!(pictures.waited(AVATAR), Lookup::Loading);
        drop(work);
        assert_eq!(pictures.waited(AVATAR), Lookup::None);
        assert_eq!(pictures.take_wanted(), [AVATAR]);
        assert_eq!(pictures.want(Some(AVATAR)), Lookup::Loading);
        assert_eq!(pictures.take_wanted(), [AVATAR]);
    }

    #[test]
    fn notices_need_a_tag_and_long_texts_are_cut() {
        assert!(Notice::new(String::new(), "t".into(), "b".into()).is_none());
        assert!(Notice::new("x".repeat(201), "t".into(), "b".into()).is_none());
        let n = Notice::new("tag".into(), "ä".repeat(TEXT_MAX + 10), "kurz".into()).unwrap();
        assert_eq!(n.title.chars().count(), TEXT_MAX + 1);
        assert!(n.title.ends_with('…'));
    }

    #[test]
    fn message_text_cannot_become_markup() {
        assert_eq!(
            escape_markup("<b>Tom & Jerry</b>"),
            "&lt;b&gt;Tom &amp; Jerry&lt;/b&gt;"
        );
        assert_eq!(
            toast_xml("Anna · #a&b", "<hi>", None),
            concat!(
                r#"<toast><visual><binding template="ToastGeneric">"#,
                r#"<text hint-maxLines="2">Anna · #a&amp;b</text><text>&lt;hi&gt;</text>"#,
                r#"</binding></visual><audio silent="true"/></toast>"#
            )
        );
        assert!(!toast_xml("Neue Nachricht von Anna", "", None).contains("<text></text>"));
        // The sender's picture takes the logo's place; its path is text too.
        assert_eq!(
            toast_xml("Anna", "", Some("file:///C:/Users/a&b/x.png")),
            concat!(
                r#"<toast><visual><binding template="ToastGeneric">"#,
                r#"<text hint-maxLines="2">Anna</text>"#,
                r#"<image placement="appLogoOverride" hint-crop="circle" src="file:///C:/Users/a&amp;b/x.png"/>"#,
                r#"</binding></visual><audio silent="true"/></toast>"#
            )
        );
        assert!(matches("gelabber:u1:c1", "gelabber:u1:", true));
        assert!(!matches("gelabber:u1:c1", "gelabber:u1:", false));
    }
}
