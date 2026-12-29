//! New-message toasts at the top right (components/MessageToasts.tsx,
//! messages/toasts.ts, notify.ts, useMessageToasts.ts): a message by
//! someone else in a conversation you are not looking at, when its level
//! and mute allow it. A burst in one channel stacks onto one card. Also
//! hands the client's other notices (kicked, banned, errors) to the toasts,
//! and announces friend and message requests and their acceptance with a
//! way to answer them (GEL-242), and rings into a voice channel (GEL-202).

use std::collections::HashMap;
use std::time::Instant;

use egui::{Id, Order, Rangef, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2};
use gelabber_client::store::{OpenRing, RequestKind};
use gelabber_client::{
    Attachment, ChannelKind, FriendAction, Message, Notice, NotificationLevel, Personal,
    RequestEvent, State,
};
use gelabber_i18n::{chat, shell, voice};
use uuid::Uuid;

use crate::app::AppCtx;
use crate::icons::Icon;
use crate::platform::notify::rules::{self, InServer, conversation_setting};
use crate::route::Route;
use crate::screens::chat::mentions;
use crate::screens::settings::prefs;
use crate::screens::shell::common::{self, line};
use crate::screens::shell::top_notices;
use crate::screens::voice::{chat as chat_panel, hint, ring, session};
use crate::text::{self, Block, TextStyle};
use crate::theme::{Theme, corner, mix};
use crate::widgets::{Button, IconButton};

/// `TOAST_HOLD_MS`, `MENTION_HOLD_MS`, `TOAST_STACK_MS`, `TOAST_MAX`,
/// `RELEASE_MIN_MS`.
pub(crate) const HOLD: f64 = 6.0;
/// A toast that mentions me stays twice as long (GEL-217).
pub(crate) const MENTION_HOLD: f64 = 2.0 * HOLD;
pub(crate) const STACK: f64 = 1.6;
const MAX: usize = 4;
pub(crate) const RELEASE_MIN: f64 = 1.5;

/// How long a toast stays and how many messages of a burst it counts
/// (messages/toasts.ts): held while someone reads it, with a moment left
/// once let go. The latest message of the burst sets the time: twice as
/// long for one that mentions me (GEL-217). The preview over a voice channel's stage counts and holds
/// the same (voice/chat.rs, design review F3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Countdown {
    pub count: u32,
    /// When the last message of the burst came.
    at: f64,
    /// Running: when it goes. Held: the time it has left.
    until: f64,
    held: Option<f64>,
}

/// The popup of an event that begins stays long enough to come back to the
/// computer (`EVENT_START_HOLD_MS`).
const EVENT_START_HOLD: f64 = 60.0;

/// How long a toast of a message stays (`holdFor`).
fn hold_for(mentioned: bool) -> f64 {
    if mentioned { MENTION_HOLD } else { HOLD }
}

impl Countdown {
    pub fn new(now: f64, mentioned: bool) -> Self {
        Self {
            count: 1,
            at: now,
            until: now + hold_for(mentioned),
            held: None,
        }
    }

    /// Whether a message at `now` belongs to this burst.
    pub fn stacks(&self, now: f64) -> bool {
        now - self.at <= STACK
    }

    /// One more message of the burst: counted, and the full time again.
    pub fn bump(&mut self, now: f64, mentioned: bool) {
        self.count += 1;
        self.at = now;
        let hold = hold_for(mentioned);
        match self.held.as_mut() {
            Some(left) => *left = left.max(hold),
            None => self.until = now + hold,
        }
    }

    /// Stays `hold` seconds from `now` on.
    fn stay(&mut self, now: f64, hold: f64) {
        match self.held.as_mut() {
            Some(left) => *left = hold,
            None => self.until = now + hold,
        }
    }

    /// Held while `held`; back from it there is always a moment left.
    pub fn hold(&mut self, held: bool, now: f64) {
        match (held, self.held) {
            (true, None) => self.held = Some(self.until - now),
            (false, Some(left)) => {
                self.until = now + left.max(RELEASE_MIN);
                self.held = None;
            }
            _ => {}
        }
    }

    /// Still on screen at `now`.
    pub fn alive(&self, now: f64) -> bool {
        self.held.is_some() || self.until > now
    }

    /// When it goes by itself, unless held.
    pub fn ends(&self) -> Option<f64> {
        self.held.is_none().then_some(self.until)
    }
}

#[derive(Clone, Debug)]
struct Toast {
    id: u64,
    channel: Uuid,
    server: Uuid,
    dm: bool,
    /// A message of a voice channel's chat: opening it opens that chat.
    voice_chat: bool,
    label: String,
    author: String,
    avatar: Option<String>,
    /// Whose picture it has: its initials sit on their tint.
    person: Option<Uuid>,
    mentioned: bool,
    preview: String,
    source: Source,
    countdown: Countdown,
}

impl Toast {
    /// A request's card has a row of buttons under its text.
    fn height(&self) -> f32 {
        match self.source {
            Source::Request(_) | Source::JoinRequests | Source::Ring(_) | Source::Event(_) => {
                HEIGHT + ACTIONS
            }
            Source::JoinDeclined => HEIGHT + ACTIONS + text::BODY.line_px(),
            // Without the line of its text.
            Source::Hidden => HEIGHT - text::BODY.line_px(),
            _ => HEIGHT,
        }
    }

    /// Its text is a sentence that names the person itself, over a row of
    /// buttons.
    fn asks(&self) -> bool {
        matches!(
            self.source,
            Source::Request(_)
                | Source::JoinRequests
                | Source::JoinDeclined
                | Source::Ring(_)
                | Source::Event(_)
        )
    }

    /// What a burst stacks on: [`Source::key`].
    fn key(&self) -> Uuid {
        self.source.key(self.channel)
    }
}

#[derive(Default)]
pub struct MessageToasts {
    items: Vec<Toast>,
    next: u64,
    /// The last Live start (`State::live_started`) handled.
    live_seen: u64,
    /// One Live notice per streamer and server in half an hour (GEL-235).
    live_rate: crate::platform::notify::rules::LiveRate,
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
}

/// What a toast announces.
#[derive(Clone, Debug)]
enum Source {
    /// A message in a channel or a DM, with its author's account name:
    /// the picture's initials keep it under a nickname (GEL-313).
    Message(String),
    /// A message behind a content notice not confirmed yet (GEL-264): it
    /// says only where, so there is no picture.
    Hidden,
    /// An official message from the operators (GEL-191): their mark in
    /// place of a picture, and a click opens their conversation.
    Operator,
    Live(LiveToast),
    Request(RequestToast),
    /// New requests to join the server (GEL-146): a click opens their queue.
    JoinRequests,
    /// The account's own request to join was declined (GEL-150): a click
    /// opens its requests.
    JoinDeclined,
    AtMessage(AtMessage),
    /// An event the account is going to begins, moved or was cancelled
    /// (GEL-280): at its start with the way into the call.
    Event(EventToast),
    /// Someone rings the account into a voice channel (GEL-202): the card
    /// stays until the ring is answered or over.
    Ring(Uuid),
}

impl Source {
    /// What a burst stacks on: [`AtMessage::key`], so it never counts as
    /// one of its conversation's messages; else the conversation, `channel`.
    fn key(&self, channel: Uuid) -> Uuid {
        match self {
            Source::AtMessage(at) => at.key,
            Source::Ring(id) => *id,
            Source::Event(event) => event.event,
            _ => channel,
        }
    }
}

/// A reaction to the account's message (GEL-231) or a due reminder of a
/// saved one (GEL-120): the toast's author line is the sentence, and a
/// click opens the conversation at the message.
#[derive(Clone, Debug)]
struct AtMessage {
    message: Uuid,
    /// The reacted message, or the reminder itself.
    key: Uuid,
    /// Whose picture it has, for the initials.
    name: String,
    /// A reminder comes once: it stays as long as a mention.
    reminder: bool,
}

/// News of an event (GEL-280).
#[derive(Clone, Debug)]
struct EventToast {
    event: Uuid,
    started: bool,
    /// Where "Ansehen" leads.
    path: String,
}

/// Someone went live (`MessageToast.live`): who, in which voice channel.
#[derive(Clone, Debug)]
struct LiveToast {
    user: Uuid,
    voice: String,
    /// The account's name: the picture's initials keep it under a
    /// nickname (GEL-91).
    account: String,
}

/// A friend or message request, or the acceptance of the account's own
/// (GEL-242): "Ansehen" opens where it shows, and one that waits for an
/// answer can be accepted from here.
#[derive(Clone, Copy, Debug)]
struct RequestToast {
    event: RequestEvent,
    kind: RequestKind,
    user: Uuid,
}

/// The parts of a toast before it is stacked.
struct Incoming {
    channel: Uuid,
    server: Uuid,
    dm: bool,
    voice_chat: bool,
    label: String,
    author: String,
    avatar: Option<String>,
    person: Option<Uuid>,
    mentioned: bool,
    preview: String,
    source: Source,
}

impl MessageToasts {
    /// Jonas's direct message, as `collect` makes its toast, for the
    /// floating view's tests (GEL-147).
    #[cfg(test)]
    pub(crate) fn push_direct_message(&mut self, now: f64) {
        self.push(
            Incoming {
                channel: Uuid::from_u128(0x5d),
                server: Uuid::nil(),
                dm: true,
                voice_chat: false,
                label: "Direktnachricht".into(),
                author: "Jonas".into(),
                avatar: None,
                person: None,
                mentioned: false,
                preview: "Hast du kurz Zeit?".into(),
                source: Source::Message("Jonas".into()),
            },
            now,
        );
    }

    fn push(&mut self, input: Incoming, now: f64) {
        // Same channel within the stack window: bump the count.
        let key = input.source.key(input.channel);
        let long = input.mentioned
            || matches!(&input.source, Source::AtMessage(at) if at.reminder)
            || matches!(input.source, Source::Event(_));
        let starts = matches!(&input.source, Source::Event(event) if event.started);
        if let Some(t) = self
            .items
            .iter_mut()
            .find(|t| t.key() == key && t.countdown.stacks(now))
        {
            t.countdown.bump(now, long);
            if starts {
                t.countdown.stay(now, EVENT_START_HOLD);
            }
            t.voice_chat = input.voice_chat;
            t.label = input.label;
            t.author = input.author;
            t.avatar = input.avatar;
            t.person = input.person;
            t.mentioned = input.mentioned;
            t.preview = input.preview;
            t.source = input.source;
            return;
        }
        // A new burst replaces the channel's old card.
        self.items.retain(|t| t.key() != key);
        let mut toast = self.toast(input, Countdown::new(now, long));
        if starts {
            toast.countdown.stay(now, EVENT_START_HOLD);
        }
        self.items.push(toast);
        // The oldest goes, but no ring.
        let rings = self.ring_count();
        let over = (self.items.len() - rings).saturating_sub(MAX);
        self.items.drain(rings..rings + over);
    }

    /// The rings' cards, which stand above the others.
    fn ring_count(&self) -> usize {
        self.items
            .iter()
            .take_while(|t| matches!(t.source, Source::Ring(_)))
            .count()
    }

    /// Shows the rings open by now, and those only.
    fn follow_rings(&mut self, open: Vec<OpenRing>, now: f64, at: Instant) {
        let old: Vec<Toast> = self.items.drain(..self.ring_count()).collect();
        let cards: Vec<Toast> = open
            .into_iter()
            .map(
                |OpenRing {
                     ring,
                     server_name,
                     channel_name,
                     avatar_url,
                 }| {
                    if let Some(card) = old.iter().find(|t| t.key() == ring.id) {
                        return card.clone();
                    }
                    let countdown = Countdown {
                        until: now + (ring.until - at).as_secs_f64(),
                        ..Countdown::new(now, false)
                    };
                    let name = ring.from.shown_name();
                    let call = ring.is_call();
                    let incoming = Incoming {
                        channel: ring.channel,
                        server: ring.server,
                        dm: call,
                        voice_chat: false,
                        label: server_name,
                        preview: if call {
                            voice::call_notice(name)
                        } else {
                            voice::ring_notice(name, &channel_name)
                        },
                        author: name.to_owned(),
                        avatar: avatar_url,
                        person: Some(ring.from.id),
                        mentioned: false,
                        source: Source::Ring(ring.id),
                    };
                    self.toast(incoming, countdown)
                },
            )
            .collect();
        self.items.splice(..0, cards);
    }

    fn toast(&mut self, input: Incoming, countdown: Countdown) -> Toast {
        self.next += 1;
        Toast {
            id: self.next,
            channel: input.channel,
            server: input.server,
            dm: input.dm,
            voice_chat: input.voice_chat,
            label: input.label,
            author: input.author,
            avatar: input.avatar,
            person: input.person,
            mentioned: input.mentioned,
            preview: input.preview,
            source: input.source,
            countdown,
        }
    }
}

/// `messagePreview`: whitespace collapsed, at most 140 characters.
pub fn preview_text(content: &str, files: &[Attachment], gif: bool) -> String {
    let trimmed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if !trimmed.is_empty() {
        let chars: Vec<char> = trimmed.chars().collect();
        return if chars.len() > 140 {
            chars[..137].iter().collect::<String>() + "…" // i18n-ok
        } else {
            trimmed
        };
    }
    if gif {
        "GIF".into()
    } else if let Some(voice) = files.iter().find_map(|f| f.voice.as_ref()) {
        voice.name()
    } else if !files.is_empty() {
        chat::notify_file().into()
    } else {
        chat::notify_new_message().into()
    }
}

/// The words after the on-air tag: " in {voice}" (chat `toast.live`
/// without its `<b>` piece).
fn live_after_tag(voice: &str) -> String {
    gelabber_i18n::pieces(chat::toast_live())
        .iter()
        .filter(|p| p.tag.is_none())
        .map(|p| p.text)
        .collect::<String>()
        .replace("{voice}", voice)
}

/// Takes the client's notices: messages become toasts here, the rest the
/// app's toasts.
pub fn collect(ctx: &egui::Context, app: &mut AppCtx, toasts: &mut MessageToasts) {
    let now = ctx.input(|i| i.time);
    let on_page = match app.nav.route() {
        Route::Channel(_, c) | Route::Dm(c) => Some(*c),
        _ => None,
    };
    // A voice channel whose chat is closed puts no conversation in front.
    let stage = chat_panel::closed_on_page(ctx);
    let viewing = viewed_conversation(on_page, stage);
    // Do not disturb (#590): no message or Live toasts; the rest stays.
    let quiet = app
        .client
        .with_state(|s| s.presence_mode_now() == gelabber_client::PresenceMode::Dnd);
    for notice in app.client.take_notices() {
        match notice {
            Notice::Kicked { server, text }
            | Notice::Banned { server, text }
            | Notice::Blocked { server, text } => {
                app.toasts.notify(text);
                if app.nav.route().server() == Some(server) {
                    app.nav.replace("/");
                }
            }
            Notice::Error(text) => app.toasts.error(text),
            Notice::Info(text) => app.toasts.notify(text),
            Notice::Undoable { text, undo } => app.toasts.undoable(text, undo),
            Notice::Failed {
                failed,
                gone,
                error,
            } => app.toasts.failure(failed, gone, &error),
            Notice::Message {
                server,
                message,
                personal,
            } => {
                let prefs = prefs::get(ctx);
                let (place, enabled) = popup(
                    stage,
                    message.channel_id,
                    prefs.message_toasts,
                    prefs.voice_chat_preview,
                );
                if quiet || !enabled || viewing == Some(message.channel_id) {
                    continue;
                }
                let Some(incoming) = incoming(app, server, &message, personal) else {
                    continue;
                };
                match place {
                    Place::Toasts => toasts.push(incoming, now),
                    Place::Stage => chat_panel::show_preview(
                        ctx,
                        chat_panel::Preview {
                            channel: incoming.channel,
                            account: match &incoming.source {
                                Source::Message(account) => account.clone(),
                                _ => incoming.author.clone(),
                            },
                            author: incoming.author,
                            avatar: incoming.avatar,
                            person: incoming.person,
                            text: incoming.preview,
                            mentioned: incoming.mentioned,
                        },
                        now,
                    ),
                }
            }
            Notice::Joined { text, .. } => {
                crate::screens::discover::requests_changed(ctx);
                app.toasts.notify(text)
            }
        }
    }
    // Counted while quiet too, so they do not all come once it ends.
    let lives = live_toasts(
        ctx,
        app,
        &mut toasts.live_seen,
        &mut toasts.live_rate,
        quiet,
        on_page,
    );
    for incoming in lives {
        toasts.push(incoming, now);
    }
    let reading = *app.nav.route() == Route::OperatorMessages;
    for incoming in operator_toasts(app, &mut toasts.operator_seen) {
        if !quiet && !reading && prefs::get(ctx).message_toasts {
            toasts.push(incoming, now);
        }
    }
    for incoming in request_toasts(app, &mut toasts.request_seen) {
        if !quiet && prefs::get(ctx).message_toasts {
            toasts.push(incoming, now);
        }
    }
    // Taken while quiet too, so they do not all come once it ends.
    let (reactions, reminders, events, join_requests, declines) = app.client.with_state(|s| {
        (
            s.reactions_arrived.since(&mut toasts.reaction_seen),
            s.reminders_arrived.since(&mut toasts.reminder_seen),
            s.event_notices.since(&mut toasts.event_seen),
            s.join_requests_arrived.since(&mut toasts.join_request_seen),
            s.joins_declined.since(&mut toasts.decline_seen),
        )
    });
    let device = crate::platform::notify::rules::LiveDevice {
        toasts: prefs::get(ctx).message_toasts,
        desktop: false,
        in_front: ctx.input(|i| i.focused),
        viewing,
    };
    for notice in reactions {
        if let Some(incoming) = reaction_toast(app, &notice, device, quiet) {
            toasts.push(incoming, now);
        }
    }
    for notice in reminders {
        if let Some(incoming) = reminder_toast(app, &notice, device, quiet) {
            toasts.push(incoming, now);
        }
    }
    // On "Nicht stören" too: the person said they are going, and such news
    // is only this popup then.
    if device.toasts {
        let at = app.client.http().server_now();
        for notice in events {
            toasts.push(event_toast(&notice, at), now);
        }
    }
    for (server, new) in join_requests {
        let open = *app.nav.route() == Route::ServerSettings(server);
        if !quiet
            && !open
            && device.toasts
            && let Some(incoming) = join_request_toast(app, server, &new)
        {
            toasts.push(incoming, now);
        }
    }
    if !declines.is_empty() {
        crate::screens::discover::requests_changed(ctx);
    }
    for decline in declines {
        if !quiet && device.toasts && *app.nav.route() != Route::OwnRequests {
            toasts.push(decline_toast(decline), now);
        }
    }
    // Meant for this person alone: whatever the toasts' switch says, and on
    // "Nicht stören" too (GEL-202).
    let at = Instant::now();
    let rings = app.client.with_state(|s| s.open_rings(at));
    toasts.follow_rings(rings, now, at);
}

/// New requests to join a server (GEL-146) as a popup under its name: who
/// asked, or how many are new.
fn join_request_toast(
    app: &AppCtx,
    server: Uuid,
    new: &gelabber_client::JoinRequestNotice,
) -> Option<Incoming> {
    use crate::platform::notify::rules;
    let at = app.client.http().server_now();
    app.client.with_state(|s| {
        let name = s.server(server)?.name.clone();
        rules::join_notice_wanted(s, server, at).then(|| Incoming {
            channel: server,
            server,
            dm: false,
            voice_chat: false,
            author: new.u.as_ref().map_or(&name, |u| &u.name).clone(),
            label: name,
            avatar: new.u.as_ref().and_then(|u| u.avatar_url.clone()),
            person: new.u.as_ref().map(|u| u.id),
            mentioned: false,
            preview: rules::join_notice_text(new),
            source: Source::JoinRequests,
        })
    })
}

/// The decline of the account's own request to join (GEL-150) as a popup
/// under the server's name, with when it may ask again.
fn decline_toast(decline: gelabber_client::JoinDecline) -> Incoming {
    use crate::platform::notify::rules;
    let retry = rules::decline_retry(&decline);
    Incoming {
        channel: decline.server,
        server: decline.server,
        dm: false,
        voice_chat: false,
        label: decline.name.clone(),
        author: decline.name,
        avatar: decline.icon_url,
        person: Some(decline.server),
        mentioned: false,
        preview: format!(
            "{}. {retry}",
            gelabber_i18n::discovery::decline_notice_title()
        ),
        source: Source::JoinDeclined,
    }
}

/// A reaction to the account's message (GEL-231) as a popup: under where
/// the message is, who reacted with what, and the message's excerpt, as
/// the official messages' popup shows their text whatever the account
/// hides in system notifications.
fn reaction_toast(
    app: &AppCtx,
    notice: &gelabber_client::ReactionNotice,
    device: crate::platform::notify::rules::LiveDevice,
    quiet: bool,
) -> Option<Incoming> {
    use crate::platform::notify::rules;
    let (toast, _) = rules::reaction_decision(notice.channel, device, quiet, false);
    if !toast {
        return None;
    }
    let (author, _) = rules::reaction_text(false, notice);
    let (label, voice_chat) = place(app, notice.server, notice.channel);
    Some(Incoming {
        channel: notice.channel,
        server: notice.server.unwrap_or_default(),
        dm: notice.server.is_none(),
        voice_chat,
        label,
        author,
        avatar: picture_of(app, notice.channel, &notice.from),
        person: Some(notice.from.id),
        mentioned: false,
        preview: notice.excerpt.clone(),
        source: Source::AtMessage(AtMessage {
            message: notice.message,
            key: notice.message,
            name: notice.from.name.clone(),
            reminder: false,
        }),
    })
}

/// A due reminder (GEL-120) as a popup, also while its conversation is on
/// screen.
fn reminder_toast(
    app: &AppCtx,
    notice: &gelabber_client::ReminderNotice,
    device: crate::platform::notify::rules::LiveDevice,
    quiet: bool,
) -> Option<Incoming> {
    use crate::platform::notify::rules;
    let (toast, _) = rules::reminder_decision(device, quiet);
    if !toast {
        return None;
    }
    let (author, preview) = rules::reminder_text(false, notice);
    let (label, _) = place(app, notice.server, notice.channel);
    Some(Incoming {
        channel: notice.channel,
        server: notice.server.unwrap_or_default(),
        dm: notice.server.is_none(),
        voice_chat: notice.voice_chat,
        label,
        author,
        avatar: picture_of(app, notice.channel, &notice.from),
        person: Some(notice.from.id),
        mentioned: false,
        preview,
        source: Source::AtMessage(AtMessage {
            message: notice.message,
            key: notice.id,
            name: notice.from.shown_name().to_owned(),
            reminder: true,
        }),
    })
}

/// News of an event (GEL-280) as a popup under its server's name.
fn event_toast(
    notice: &gelabber_client::EventNotice,
    now: chrono::DateTime<chrono::Utc>,
) -> Incoming {
    use gelabber_client::EventNews;

    use crate::platform::notify::rules;
    let (title, body) = rules::event_text(false, notice, now);
    Incoming {
        channel: notice.channel,
        server: notice.server,
        dm: false,
        voice_chat: false,
        label: notice.server_name.clone(),
        author: notice.server_name.clone(),
        avatar: None,
        person: Some(notice.server),
        mentioned: false,
        preview: if notice.k == EventNews::Moved {
            format!("{title}. {body}")
        } else {
            title
        },
        source: Source::Event(EventToast {
            event: notice.event,
            started: notice.k == EventNews::Started,
            path: rules::event_path(notice),
        }),
    }
}

/// The picture `author` has where the notice is from (GEL-94).
fn picture_of(app: &AppCtx, channel: Uuid, author: &gelabber_client::Author) -> Option<String> {
    app.client.with_state(|s| {
        let shown = s.shown_author(channel, author);
        shown.avatar_url.map(str::to_owned)
    })
}

/// Where a message is, as its popup names it, and whether that is a voice
/// channel's chat.
fn place(app: &AppCtx, server: Option<Uuid>, channel: Uuid) -> (String, bool) {
    match server {
        None => (chat::toast_direct_message().to_owned(), false),
        Some(server) => app.client.with_state(|s| server_place(s, server, channel)),
    }
}

/// As [`place`] for a channel of `server`.
fn server_place(s: &State, server: Uuid, channel: Uuid) -> (String, bool) {
    let detail = s.detail(server);
    let server = detail.map(|d| d.server.name.as_str());
    if let Some(post) = rules::post_label(s, channel) {
        return (with_server(&post, server), false);
    }
    let found = detail.and_then(|d| d.channels.iter().find(|c| c.id == channel));
    let voice_chat = found.is_some_and(|c| c.kind == ChannelKind::Voice);
    let place = found.map_or_else(
        || chat::toast_channel().to_owned(),
        |c| channel_label(c.name(), voice_chat),
    );
    (with_server(&rules::title_part(&place), server), voice_chat)
}

/// The friend and message requests since `seen` (GEL-242): "{name} hat
/// dir eine Freundschaftsanfrage geschickt" under "Freundschaftsanfrage".
/// A request stacks on its DM, a friend request on the person.
fn request_toasts(app: &AppCtx, seen: &mut u64) -> Vec<Incoming> {
    use crate::platform::notify::rules;
    app.client.with_state(|s| {
        // A new account counts anew.
        if s.request_arrived.last().is_none_or(|a| a.seq < *seen) {
            *seen = 0;
        }
        let arrived: Vec<_> = s.request_arrived.iter().filter(|a| a.seq > *seen).collect();
        if let Some(last) = arrived.last() {
            *seen = last.seq;
        }
        arrived
            .into_iter()
            .map(|arrival| Incoming {
                channel: match arrival.kind {
                    RequestKind::Friend => arrival.user.id,
                    RequestKind::Message { channel } => channel,
                },
                server: Uuid::nil(),
                dm: false,
                voice_chat: false,
                label: rules::request_label(arrival.kind).to_owned(),
                author: arrival.user.name.clone(),
                avatar: arrival.user.avatar_url.clone(),
                person: Some(arrival.user.id),
                mentioned: false,
                preview: rules::request_text(arrival.event, arrival.kind, &arrival.user.name),
                source: Source::Request(RequestToast {
                    event: arrival.event,
                    kind: arrival.kind,
                    user: arrival.user.id,
                }),
            })
            .collect()
    })
}

/// The official messages since `seen` (GEL-191), as a direct message's
/// popup: from "{instance} (Operator)" under "Offizielle Nachricht".
fn operator_toasts(app: &AppCtx, seen: &mut u64) -> Vec<Incoming> {
    let host = crate::platform::title::instance_host(app.client.http().base()).unwrap_or_default();
    app.client.with_state(|s| {
        // A new account counts anew.
        if s.operator_arrived.last().is_none_or(|a| a.seq < *seen) {
            *seen = 0;
        }
        let arrived: Vec<_> = s
            .operator_arrived
            .iter()
            .filter(|a| a.seq > *seen)
            .collect();
        if let Some(last) = arrived.last() {
            *seen = last.seq;
        }
        let author = gelabber_i18n::dms::operator_title(s.operator_instance(&host));
        arrived
            .into_iter()
            .map(|arrival| Incoming {
                channel: OPERATOR,
                server: Uuid::nil(),
                dm: true,
                voice_chat: false,
                label: gelabber_i18n::dms::operator_toast_label().to_owned(),
                author: author.clone(),
                avatar: None,
                person: None,
                mentioned: false,
                preview: preview_text(
                    &crate::screens::chat::markdown::plain_text(&arrival.message.content),
                    &[],
                    false,
                ),
                source: Source::Operator,
            })
            .collect()
    })
}

/// The stack's key for the official messages' popup: a burst of them is
/// one card. No conversation has it (ids are random, version 4).
const OPERATOR: Uuid = Uuid::max();

/// The conversation the page puts in front of the user
/// (`viewedConversation`): a voice channel whose chat is closed (`stage`)
/// shows none, so its messages are announced like any other channel's.
fn viewed_conversation(on_page: Option<Uuid>, stage: Option<Uuid>) -> Option<Uuid> {
    on_page.filter(|c| Some(*c) != stage)
}

/// Where a new message pops up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// Over the stage of the voice channel on the page.
    Stage,
    Toasts,
}

/// Where a new message of `channel` pops up, and whether its switch in the
/// settings allows it (`messagePopup`): on the page of that voice channel,
/// with its chat closed, the preview over the stage; anywhere else a toast.
fn popup(stage: Option<Uuid>, channel: Uuid, toasts: bool, preview: bool) -> (Place, bool) {
    if stage == Some(channel) {
        (Place::Stage, preview)
    } else {
        (Place::Toasts, toasts)
    }
}

/// Whether I sit in that voice channel, here or on another device.
pub fn sits_in(app: &AppCtx, server: Uuid, channel: Uuid) -> bool {
    let joined = app.call.with_state(crate::screens::voice::session::joined);
    joined == Some((server, channel))
        || app.client.with_state(|s| {
            let me = s.me().map(|m| m.id);
            me.and_then(|me| s.voice.get(&server).and_then(|r| r.get(&me)))
                .is_some_and(|seat| seat.channel_id == channel)
        })
}

/// The new Lives since `seen` that show as a toast (useLiveNotices.ts):
/// "Ada ist live in Lounge." under the server's name. While `quiet` (do
/// not disturb) none, and none counts as announced in `rate`.
fn live_toasts(
    ctx: &egui::Context,
    app: &AppCtx,
    seen: &mut u64,
    rate: &mut crate::platform::notify::rules::LiveRate,
    quiet: bool,
    viewing: Option<Uuid>,
) -> Vec<Incoming> {
    let starts: Vec<gelabber_client::store::LiveStart> = app.client.with_state(|s| {
        // A new account starts its count anew.
        if s.live_started.last().is_none_or(|l| l.seq < *seen) {
            *seen = 0;
            *rate = Default::default();
        }
        s.live_started
            .iter()
            .filter(|l| l.seq > *seen)
            .cloned()
            .collect()
    });
    let Some(last) = starts.last() else {
        return Vec::new();
    };
    *seen = last.seq;
    if quiet {
        return Vec::new();
    }
    let device = crate::platform::notify::rules::LiveDevice {
        toasts: prefs::get(ctx).message_toasts,
        desktop: false,
        in_front: ctx.input(|i| i.focused),
        viewing,
    };
    let now = app.client.http().server_now();
    let mut out = Vec::new();
    for start in starts {
        let here = sits_in(app, start.server, start.channel);
        let incoming = app.client.with_state(|s| {
            let (toast, _) =
                crate::platform::notify::rules::live_decision(s, &start, here, device, now, rate);
            if !toast {
                return None;
            }
            let detail = s.detail(start.server)?;
            let voice = detail.channels.iter().find(|c| c.id == start.channel)?;
            let member = detail.members.iter().find(|m| m.user_id == start.user);
            let shown = member.map(|m| s.shown_member(m));
            let author = shown.map_or(shell::someone(), |p| p.name).to_owned();
            Some(Incoming {
                channel: start.channel,
                server: start.server,
                dm: false,
                voice_chat: false,
                label: detail.server.name.clone(),
                preview: crate::platform::notify::rules::live_text(&author, voice.name()),
                author,
                avatar: shown.and_then(|p| p.avatar_url).map(str::to_owned),
                person: Some(start.user),
                mentioned: false,
                source: Source::Live(LiveToast {
                    user: start.user,
                    voice: voice.name().to_owned(),
                    account: member.map_or_else(|| shell::someone().to_owned(), |m| m.name.clone()),
                }),
            })
        });
        out.extend(incoming);
    }
    out
}

/// Whether and how a message shows (`wantsNotification`, `channelLabel`).
/// `personal`: as [`gelabber_client::EventFrame::personal`].
fn incoming(app: &AppCtx, server: Uuid, message: &Message, personal: Personal) -> Option<Incoming> {
    let channel = message.channel_id;
    let at = app.client.http().server_now();
    app.client.with_state(|s| {
        let me = s.me()?.id;
        if message.author.id == me {
            return None;
        }
        // A DM or a group (GEL-311): a conversation outside servers.
        let dm = s.conversation_people(channel);
        let (level, muted, suppress_everyone) = match s.notify_row(channel) {
            Some(row) => (row.level, row.is_muted(at), row.suppress_everyone),
            None => {
                // A conversation too new for a row: as the server works it
                // out.
                let place = dm.is_none().then(|| InServer::of(s, server, channel));
                let own = conversation_setting(&s.notification_settings, channel, place, at);
                (own.level, own.muted, own.suppress_everyone)
            }
        };
        let roles = crate::platform::notify::rules::my_roles(s, server, me);
        let mentioned = personal == Personal::Named
            || rules::mentions_me(message, me, suppress_everyone, roles);
        let addressed = mentioned || personal != Personal::No || rules::followed_post(s, channel);
        let wanted = !muted
            && match level {
                NotificationLevel::None => false,
                NotificationLevel::Mentions => dm.is_some() || addressed,
                NotificationLevel::All | NotificationLevel::Unknown => true,
            };
        if !wanted {
            return None;
        }
        let mut voice_chat = false;
        let (label, names) = match &dm {
            Some(people) => {
                let mut names: HashMap<String, String> = people
                    .iter()
                    .map(|(id, name)| (id.to_string(), name.clone()))
                    .collect();
                names.insert(
                    me.to_string(),
                    s.me().map(|m| m.name.clone()).unwrap_or_default(),
                );
                // The author already names a DM: the place says what it
                // is; a group's is its name.
                let label = match s.group(channel) {
                    Some(group) => s.group_label(group),
                    None => chat::toast_direct_message().to_owned(),
                };
                (label, names)
            }
            None => {
                let label;
                (label, voice_chat) = server_place(s, server, channel);
                let detail = s.detail(server);
                let names = detail.map(mentions::server_names).unwrap_or_default();
                (label, names)
            }
        };
        // Behind a content notice not confirmed yet (GEL-264): only where.
        if dm.is_none() && s.content_hidden(server, channel) {
            return Some(Incoming {
                channel,
                server,
                dm: false,
                voice_chat,
                label,
                author: chat::notify_new_message().to_owned(),
                avatar: None,
                person: None,
                mentioned: false,
                preview: String::new(),
                source: Source::Hidden,
            });
        }
        let preview = preview_text(
            &crate::screens::chat::poll::one_line(message, &names, &mentions::known_channels(s)),
            &message.attachments,
            message.gif.is_some(),
        );
        // As the viewer sees them there (GEL-313, GEL-91).
        let author = s.shown(
            dm.is_none().then_some(server),
            message.author.id,
            &message.author.name,
            message.author.avatar_url.as_deref(),
        );
        Some(Incoming {
            channel,
            server,
            dm: dm.is_some(),
            voice_chat,
            label,
            author: message.author.notified_name(author.name),
            avatar: author.avatar_url.map(str::to_owned),
            person: Some(message.author.id),
            mentioned,
            preview,
            source: Source::Message(message.author.name.clone()),
        })
    })
}

/// Where a message landed (`channelLabel`): "#name", or "Chat in name" for
/// the chat of a voice channel.
fn channel_label(name: &str, voice_chat: bool) -> String {
    if voice_chat {
        chat::toast_voice_chat(name)
    } else {
        format!("#{name}")
    }
}

/// The place with its server, as the system notification's title has them
/// (`label` in platform/notify): two servers may each have an #allgemein
/// (GEL-514). `place` comes cut; the popup's one line may still clip two
/// long names.
fn with_server(place: &str, server: Option<&str>) -> String {
    match server {
        Some(server) => format!("{place} · {}", rules::title_part(server)),
        None => place.to_owned(),
    }
}

/// A toast's card (`.ui-message-toast`), and its fill: one that mentions
/// me in the colours of such a message in the chat (`[data-mentioned]`,
/// `row.rs`; GEL-217), its mark along the straight part of the left edge.
pub(crate) fn paint_card(
    painter: &egui::Painter,
    theme: &Theme,
    rect: Rect,
    hover: bool,
    mentioned: bool,
) -> egui::Color32 {
    let c = theme.c;
    let (fill, border) = card_colors(theme, hover, mentioned);
    painter.add(theme.shadow_2.as_shape(rect, corner(theme.radius.lg)));
    painter.rect(
        rect,
        corner(theme.radius.lg),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if mentioned {
        let r = theme.radius.lg;
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), rect.top() + r),
                pos2(rect.left() + 2.0, rect.bottom() - r),
            ),
            0.0,
            c.warning,
        );
    }
    fill
}

/// A card's fill and border ([`paint_card`]).
fn card_colors(theme: &Theme, hover: bool, mentioned: bool) -> (egui::Color32, egui::Color32) {
    let c = theme.c;
    match (mentioned, hover) {
        (true, true) => (
            mix(c.elevated, c.warning, 0.13),
            mix(c.border, c.warning, 0.4),
        ),
        (true, false) => (
            mix(c.elevated, c.warning, 0.09),
            mix(c.border, c.warning, 0.4),
        ),
        (false, true) => (mix(c.elevated, c.text, 0.08), c.border),
        (false, false) => (c.elevated, c.border),
    }
}

const WHO: TextStyle = text::UI.weight(600.0);
/// `.ui-message-toast__live > b`: the on-air tag.
const LIVE_TAG: TextStyle = TextStyle::new(10.0, 600.0, 1.3).tracking(0.04);

fn bottom_id() -> Id {
    Id::unique("gelabber-message-toasts-bottom")
}

/// The bottom of the stack last frame; `None` without one. The floating
/// view starts under it in a top corner (GEL-147), as the web's room
/// starts under `--lr-message-toasts`.
pub fn bottom(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<Option<f32>>(bottom_id()))
        .flatten()
}

/// Publishes the stack's bottom; a change draws the next frame, so what
/// keeps clear of it moves at once.
pub(crate) fn set_bottom(ctx: &egui::Context, bottom: Option<f32>) {
    if bottom != self::bottom(ctx) {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(bottom_id(), bottom));
}

/// The stack's width at most, and its gap to the window's right edge.
const WIDTH: f32 = 352.0;
const RIGHT: f32 = 16.0;

/// The stack's left edge in a window `screen` wide; the voice chat's
/// preview starts under the stack where it reaches over it.
pub fn left(screen: Rect) -> f32 {
    screen.right() - RIGHT - WIDTH.min(screen.width() - 2.0 * RIGHT)
}

/// A card's height: padding, the where line, the name and the preview.
const HEIGHT: f32 = 2.0 + 24.0 + 16.8 + 2.0 + 17.55 + 2.0 + 21.0;
/// What a request's row of buttons adds: a small button and its gap.
const ACTIONS: f32 = 32.0 + 8.0;

/// Where the stack starts: 64 under the window's top; in a narrow window
/// (the web's phone width) 8 under what hangs under the top bar and
/// reaches into the column `x`. Wider, it lies over those, as on the web.
fn top(ctx: &egui::Context, screen: Rect, x: Rangef) -> f32 {
    let top = screen.top() + 64.0;
    if !hint::narrow(ctx) {
        return top;
    }
    top_notices::bottom_over(ctx, x).map_or(top, |bottom| top.max(bottom + 8.0))
}

/// Paints the stack: top 64, right 16, 352 wide, newest at the bottom; in
/// a narrow window under the notices and the Live strip it would cover
/// (GEL-513).
pub fn show(ui: &Ui, app: &mut AppCtx, toasts: &mut MessageToasts) {
    if toasts.items.is_empty() {
        set_bottom(ui.ctx(), None);
        return;
    }
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    toasts.items.retain(|t| t.countdown.alive(now));
    let theme = Theme::of(&ctx);
    let c = theme.c;
    let screen = ctx.content_rect();
    let width = WIDTH.min(screen.width() - 2.0 * RIGHT);
    let right = screen.right() - RIGHT;
    let mut closed = None;
    let mut opened = None;
    let mut watched = None;
    let mut accepted = None;
    let mut rung = None;
    let mut hovered_ids = Vec::new();
    let joined = app.call.with_state(session::joined);
    let mut stack_bottom = None;
    egui::Area::new(Id::unique("gelabber-message-toasts"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(&ctx, |ui| {
            let mut y = top(&ctx, screen, Rangef::new(right - width, right));
            for toast in &toasts.items {
                let rect =
                    Rect::from_min_size(pos2(right - width, y), Vec2::new(width, toast.height()));
                y = rect.bottom() + 8.0;
                stack_bottom = Some(rect.bottom());
                // A ring is answered with its buttons only.
                let ring = matches!(toast.source, Source::Ring(_));
                let sense = if ring { Sense::hover() } else { Sense::click() };
                let card = ui.interact(rect, Id::unique(("message-toast", toast.id)), sense);
                // A request's card has buttons: with "Annehmen" where it
                // can be answered from here.
                let request = match toast.source {
                    Source::Request(request) => Some(request.event == RequestEvent::Incoming),
                    Source::JoinRequests | Source::JoinDeclined | Source::Event(_) => Some(false),
                    _ => None,
                };
                // Each request is one, or its sentence counts: no count.
                let where_ = if toast.countdown.count > 1 && request.is_none() {
                    chat::toast_new_count(&toast.label, u64::from(toast.countdown.count))
                } else {
                    toast.label.clone()
                };
                if ring {
                    crate::widgets::announce(&card, egui::Role::Status, &toast.preview);
                    ctx.accesskit_node_builder(card.id, |node| {
                        node.set_live(egui::accesskit::Live::Polite)
                    });
                } else {
                    card.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            if request.is_some() || matches!(toast.source, Source::Live(_)) {
                                shell::toast_open_live_label(&where_, &toast.preview)
                            } else if toast.mentioned {
                                shell::toast_open_mentioned_label(
                                    &where_,
                                    &toast.author,
                                    &toast.preview,
                                )
                            } else {
                                shell::toast_open_label(&where_, &toast.author, &toast.preview)
                            },
                        )
                    });
                }
                let hover = !ring && ui.rect_contains_pointer(rect);
                if hover {
                    hovered_ids.push(toast.id);
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let painter = ui.painter();
                let fill = paint_card(painter, &theme, rect, hover, toast.mentioned);
                let avatar = Rect::from_min_size(rect.min + Vec2::splat(13.0), Vec2::splat(32.0));
                let hidden = matches!(toast.source, Source::Hidden);
                if matches!(toast.source, Source::Operator) {
                    crate::screens::shell::operator_messages::paint_mark(ui, avatar);
                } else if !hidden {
                    let name = match &toast.source {
                        Source::AtMessage(at) => &at.name,
                        Source::Message(account) | Source::Live(LiveToast { account, .. }) => {
                            account
                        }
                        _ => &toast.author,
                    };
                    common::avatar(
                        ui,
                        app.images,
                        avatar,
                        toast.person,
                        name,
                        toast.avatar.as_deref(),
                        12.0,
                        1.0,
                        fill,
                    );
                }
                let left = if hidden {
                    avatar.left()
                } else {
                    avatar.right() + 12.0
                };
                let max = rect.right() - 41.0 - left;
                let mut ty = rect.top() + 13.0;
                let w = line(ui, &where_, text::META, c.muted, max);
                w.paint(painter, pos2(left, ty));
                ty += text::META.line_px() + 2.0;
                if !toast.asks() {
                    let who = line(ui, &toast.author, WHO, c.text, max);
                    who.paint(painter, pos2(left, ty));
                    if toast.mentioned {
                        let small = line(
                            ui,
                            &format!(" {}", chat::toast_mentioned_you()),
                            text::UI.weight(400.0),
                            c.muted,
                            (max - who.width()).max(0.0),
                        );
                        small.paint(painter, pos2(left + who.width(), ty));
                    }
                    ty += WHO.line_px() + 2.0;
                }
                // A Live: the name stands once, above; here the on-air tag,
                // where, and a way to watch.
                let live = match &toast.source {
                    Source::Live(live) => Some(live),
                    _ => None,
                };
                let watch = live.map(|live| {
                    let label = hint::watch_label(joined, toast.server, toast.channel);
                    let w = Block::single(ui, label, text::UI, c.text).width() + 2.0 * 12.0 + 2.0;
                    let r = Rect::from_min_size(
                        pos2(rect.right() - 13.0 - w, rect.bottom() - 13.0 - 32.0),
                        Vec2::new(w, 32.0),
                    );
                    (live, label, r)
                });
                if let Some((live, _, r)) = &watch {
                    let mid = ty + text::BODY.line_px() / 2.0;
                    let tag = Block::single(ui, "LIVE", LIVE_TAG, c.on_live);
                    let t = Rect::from_min_size(
                        // `vertical-align: 1px`.
                        pos2(left, mid - (tag.height() + 2.0) / 2.0 - 1.0),
                        Vec2::new(tag.width() + 10.0, tag.height() + 2.0),
                    );
                    painter.rect_filled(t, corner(theme.radius.xs), c.live);
                    tag.paint(painter, t.min + Vec2::new(5.0, 1.0));
                    let x = t.right() + 4.0;
                    let rest = (r.left() - 8.0 - x).max(0.0);
                    line(ui, &live_after_tag(&live.voice), text::BODY, c.muted, rest)
                        .paint(painter, pos2(x, ty));
                } else if toast.asks() {
                    let declined = matches!(toast.source, Source::JoinDeclined);
                    let rows = if declined { 3 } else { 2 };
                    sentence(ui, &toast.preview, c.text, max, rows).paint(painter, pos2(left, ty));
                } else {
                    line(ui, &toast.preview, text::BODY, c.muted, max)
                        .paint(painter, pos2(left, ty));
                }
                let mut watch_clicked = false;
                if let Some((_, label, r)) = watch {
                    watch_clicked = ui.put(r, Button::new(label).small()).clicked();
                }
                let (accept_clicked, view_clicked) = match request {
                    Some(_) if matches!(&toast.source, Source::Event(event) if event.started) => {
                        let here = joined == Some((toast.server, toast.channel));
                        let join =
                            (!here).then(|| Button::new(voice::ring_join()).small().primary());
                        let view = Button::new(gelabber_i18n::friends::requests_open()).small();
                        actions(ui, rect, join, view, &toast.preview)
                    }
                    Some(answer) => request_actions(ui, rect, answer, &toast.preview),
                    None => (false, false),
                };
                if ring {
                    let (join, later) = if toast.dm {
                        (voice::call_accept(), voice::call_decline())
                    } else {
                        (voice::ring_join(), voice::ring_later())
                    };
                    let join = Button::new(join).small().primary();
                    let later = Button::new(later).small();
                    let (join, later) = actions(ui, rect, Some(join), later, &toast.preview);
                    if join || later {
                        rung = Some((toast.server, toast.channel, join));
                    }
                    // "Später" closes it.
                    continue;
                }
                let close = Rect::from_min_size(
                    pos2(rect.right() - 6.0 - 28.0, rect.top() + 6.0),
                    Vec2::splat(28.0),
                );
                if ui
                    .add(
                        IconButton::new(Icon::Close, gelabber_i18n::common::close())
                            .size(28.0)
                            .icon_size(14.0)
                            .at(close),
                    )
                    .clicked()
                {
                    closed = Some(toast.id);
                } else if watch_clicked {
                    watched = Some(toast.clone());
                } else if accept_clicked {
                    accepted = Some(toast.clone());
                } else if view_clicked || card.clicked() {
                    opened = Some(toast.clone());
                }
            }
        });
    set_bottom(&ctx, stack_bottom);
    // Hover holds a toast; back from it there is always a moment left.
    for t in &mut toasts.items {
        t.countdown.hold(hovered_ids.contains(&t.id), now);
    }
    if let Some(id) = closed {
        toasts.items.retain(|t| t.id != id);
    }
    if let Some(t) = watched
        && let Source::Live(live) = &t.source
    {
        toasts.items.retain(|x| x.id != t.id);
        hint::join_to_watch(ui.ctx(), app, t.server, t.channel, &[live.user]);
    }
    if let Some(t) = accepted {
        toasts.items.retain(|x| x.id != t.id);
        match t.source {
            Source::Request(request) => match request.kind {
                RequestKind::Friend => app.client.friend_action(FriendAction::Accept, request.user),
                RequestKind::Message { channel } => app.client.accept_dm_request(channel),
            },
            Source::Event(_) => session::join_and_open(&ctx, app, t.server, t.channel),
            _ => {}
        }
    }
    match rung {
        Some((server, channel, true)) => ring::join(&ctx, app, server, channel),
        Some((server, channel, false)) => ring::decline(app, server, channel),
        None => {}
    }
    if let Some(t) = opened {
        toasts.items.retain(|x| x.id != t.id);
        let at = match &t.source {
            Source::AtMessage(at) => format!("?m={}", at.message),
            _ => String::new(),
        };
        if let Source::Request(request) = t.source {
            app.nav
                .navigate(&crate::platform::notify::rules::request_path(
                    request.event,
                    request.kind,
                ));
        } else if let Source::Event(event) = &t.source {
            app.nav.navigate(&event.path);
        } else if matches!(t.source, Source::JoinRequests) {
            app.nav
                .navigate(&crate::platform::notify::rules::join_requests_path(
                    t.server,
                ));
        } else if matches!(t.source, Source::JoinDeclined) {
            app.nav.navigate(&Route::OwnRequests.path());
        } else if matches!(t.source, Source::Operator) {
            app.nav.navigate(&Route::OperatorMessages.path());
        } else if t.dm {
            // In its call the page is the stage: the message is beside it.
            if session::in_own_call(app, t.channel, t.channel) {
                chat_panel::ask(ui.ctx(), t.channel);
            }
            app.nav.navigate(&format!("/d/{}{at}", t.channel));
        } else {
            // A message of a voice channel's chat opens that chat, not
            // only the stage.
            if t.voice_chat {
                chat_panel::ask(&ctx, t.channel);
            }
            app.nav
                .navigate(&format!("/s/{}/c/{}{at}", t.server, t.channel));
        }
    }
    if let Some(next) = toasts
        .items
        .iter()
        .filter_map(|t| t.countdown.ends())
        .reduce(f64::min)
    {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((next - now).max(0.0)));
    }
}

/// A request's sentence: up to `rows` lines, where a message's name and
/// preview stand, cut with `…` after that.
fn sentence(ui: &Ui, text: &str, color: egui::Color32, max_width: f32, rows: usize) -> Block {
    let mut job = text::job(text, text::BODY, color, None);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(1.0),
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    Block::new(ui, job, text::BODY)
}

/// A request card's buttons: "Ansehen", and "Annehmen" for one to `answer`
/// from here. Returns which was clicked.
fn request_actions(ui: &mut Ui, rect: Rect, answer: bool, text: &str) -> (bool, bool) {
    let accept = answer.then(|| {
        Button::new(gelabber_i18n::friends::action_accept())
            .small()
            .primary()
    });
    let view = Button::new(gelabber_i18n::friends::requests_open()).small();
    actions(ui, rect, accept, view, text)
}

/// A card's buttons at its bottom right, `primary` on the right of
/// `other`. A screen reader hears what they answer, `text`. Returns which
/// was clicked.
fn actions(
    ui: &mut Ui,
    rect: Rect,
    primary: Option<Button<'_>>,
    other: Button<'_>,
    text: &str,
) -> (bool, bool) {
    let top = rect.bottom() - 13.0 - 32.0;
    let mut x = rect.right() - 13.0;
    let mut place = |ui: &Ui, button: &Button| {
        let w = button.natural_width(ui);
        x -= w;
        let r = Rect::from_min_size(pos2(x, top), Vec2::new(w, 32.0));
        x -= 8.0;
        r
    };
    let primary = primary.map(|button| {
        let r = place(ui, &button);
        (button, r)
    });
    let other_rect = place(ui, &other);
    let described = |ui: &Ui, response: egui::Response| {
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_description(text));
        response.clicked()
    };
    let chosen = primary.is_some_and(|(button, r)| {
        let response = ui.put(r, button);
        described(ui, response)
    });
    let response = ui.put(other_rect, other);
    let other = described(ui, response);
    (chosen, other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incoming(channel: Uuid) -> Incoming {
        Incoming {
            channel,
            server: Uuid::nil(),
            dm: false,
            voice_chat: false,
            label: "#allgemein".into(),
            author: "Jonas".into(),
            avatar: None,
            person: None,
            mentioned: false,
            preview: "Hallo".into(),
            source: Source::Message("Jonas".into()),
        }
    }

    #[test]
    fn bursts_stack_and_the_stack_holds_four() {
        let mut t = MessageToasts::default();
        let a = Uuid::from_u128(1);
        t.push(incoming(a), 0.0);
        t.push(incoming(a), 1.0);
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.items[0].countdown.count, 2);
        // After the window a new burst replaces the card.
        t.push(incoming(a), 5.0);
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.items[0].countdown.count, 1);
        for n in 2..=6 {
            t.push(incoming(Uuid::from_u128(n)), 6.0);
        }
        assert_eq!(t.items.len(), 4);
    }

    /// The card shows the last writer: the initials' colour is theirs too.
    #[test]
    fn a_stacked_card_takes_the_last_writers_colour() {
        let mut t = MessageToasts::default();
        for person in [Uuid::from_u128(7), Uuid::from_u128(8)] {
            t.push(
                Incoming {
                    person: Some(person),
                    ..incoming(Uuid::from_u128(1))
                },
                0.0,
            );
        }
        assert_eq!(t.items.len(), 1);
        assert_eq!(t.items[0].person, Some(Uuid::from_u128(8)));
    }

    /// GEL-217: a toast that mentions me stays twice as long, and the
    /// latest message of a burst sets the time.
    #[test]
    fn a_mention_stays_twice_as_long() {
        let mut t = MessageToasts::default();
        let (plain, mention) = (Uuid::from_u128(1), Uuid::from_u128(2));
        t.push(incoming(plain), 0.0);
        t.push(
            Incoming {
                mentioned: true,
                ..incoming(mention)
            },
            0.0,
        );
        let alive = |t: &MessageToasts, now: f64| -> Vec<Uuid> {
            t.items
                .iter()
                .filter(|toast| toast.countdown.alive(now))
                .map(|toast| toast.channel)
                .collect()
        };
        assert_eq!(MENTION_HOLD, 2.0 * HOLD);
        assert_eq!(alive(&t, HOLD), vec![mention]);
        assert_eq!(alive(&t, MENTION_HOLD - 0.01), vec![mention]);
        assert!(alive(&t, MENTION_HOLD).is_empty());
        t.push(incoming(mention), 1.0);
        assert_eq!(alive(&t, 1.0 + HOLD), Vec::<Uuid>::new());
    }

    /// GEL-217: a card that mentions me is tinted with the chat's mention
    /// colour, in both themes; any other keeps the plain card.
    #[test]
    fn a_mentions_card_takes_the_mention_colour() {
        for theme in [Theme::dark(), Theme::light()] {
            let c = theme.c;
            assert_eq!(card_colors(&theme, false, false), (c.elevated, c.border));
            let (fill, border) = card_colors(&theme, false, true);
            assert_eq!(fill, mix(c.elevated, c.warning, 0.09));
            assert_ne!(fill, c.elevated);
            assert_ne!(border, c.border);
            assert_eq!(
                card_colors(&theme, true, true).0,
                mix(c.elevated, c.warning, 0.13)
            );
        }
    }

    /// GEL-231: a reaction's card stands beside its conversation's
    /// message card, neither counted with nor replacing it.
    #[test]
    fn a_reaction_is_not_one_of_its_conversations_messages() {
        let mut t = MessageToasts::default();
        let a = Uuid::from_u128(1);
        t.push(incoming(a), 0.0);
        let reaction = || Incoming {
            source: Source::AtMessage(AtMessage {
                message: Uuid::from_u128(9),
                key: Uuid::from_u128(9),
                name: "Ada".into(),
                reminder: false,
            }),
            ..incoming(a)
        };
        t.push(reaction(), 0.5);
        assert_eq!(t.items.len(), 2);
        assert_eq!(t.items[0].countdown.count, 1);
        t.push(incoming(a), 5.0);
        assert_eq!(t.items.len(), 2, "a new burst replaces its own card only");
        assert_eq!(t.items[0].key(), Uuid::from_u128(9));
    }

    /// GEL-231: a reaction to my message pops up with who reacted and the
    /// message, apart from the conversation's own popups, and a click
    /// opens the conversation.
    #[test]
    fn a_reaction_pops_up_and_opens_its_conversation() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{By, NodeT, Queryable};
        use serde_json::json;

        use crate::app::testkit::{
            FakeApi, click_role, launcher, wait_for, wait_for_path, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("reaction-popup");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, "/d");
        // `push` reaches open sockets only.
        wait_for(&mut h, "the socket", |_| {
            !api.gateway.sent_by_app().is_empty()
        });
        let chat = "00000000-0000-4000-8000-0000000000c1";
        api.gateway.push(json!({"op": "rx",
            "message": "00000000-0000-4000-8000-0000000000c2",
            "channel": chat,
            "emoji": "👍",
            "from": {"id": "00000000-0000-4000-8000-0000000000c3", "name": "Ada",
                     "avatar_url": null},
            "others": 2,
            "excerpt": "hallo zusammen",
            "at": "2026-12-17T10:00:00Z"}));
        let popup = |h: &egui_kittest::Harness<'_, crate::Launcher>| {
            h.query_all(By::new().role(Role::Button))
                .filter_map(|n| n.accesskit_node().label())
                .find(|l| {
                    l.contains("Direktnachricht")
                        && l.contains("Ada und 2 weitere haben mit 👍 auf deine Nachricht reagiert")
                        && l.contains("hallo zusammen")
                })
        };
        wait_for(&mut h, "the popup", |h| popup(h).is_some());
        let label = popup(&h).unwrap();
        click_role(&mut h, Role::Button, &label);
        wait_for_path(&mut h, &format!("/d/{chat}"));
    }

    /// GEL-292, GEL-337: the popup of a bot's or a webhook's message says
    /// what wrote it, under the name shown in the server.
    #[test]
    fn the_popup_of_a_bot_or_a_webhook_says_what_it_is() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{By, NodeT, Queryable};
        use serde_json::json;

        use crate::app::testkit::{
            ALLGEMEIN, EPOCH, FakeApi, HOME, Reply, SPIELE, launcher, wait_for, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("bot-popup");
        let bot = "00000000-0000-4000-8000-0000000000b5";
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            let reply = workspace(method, path)?;
            if (method, path) != ("GET", &format!("/servers/{HOME}")) {
                return Some(reply);
            }
            let mut detail = reply.body;
            let mut member = detail["members"][0].clone();
            member["user_id"] = json!(bot);
            member["name"] = json!("Ada");
            member["nickname"] = json!("Wetterfee");
            member["role"] = json!("member");
            member["bot"] = json!(true);
            detail["members"].as_array_mut().unwrap().push(member);
            Some(Reply::json(detail))
        });
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the server's topic", |_| {
            api.gateway.subscribed(HOME, None)
        });
        let hook = "00000000-0000-4000-8000-0000000000b6";
        for (n, author, webhook, name) in [
            (1, bot, false, "Bot Wetterfee"),
            (2, hook, true, "Webhook Ada"),
        ] {
            let id = format!("00000000-0000-4000-8000-0000000000c{n}");
            api.gateway.push(json!({
                "op": "e", "t": "c", "s": HOME, "c": SPIELE, "n": n, "ep": EPOCH, "i": id,
                "r": 0, "d": {
                    "id": id, "channel_id": SPIELE, "content": "Es regnet",
                    "author": {"id": author, "name": "Ada", "avatar_url": null,
                               "bot": true, "webhook": webhook},
                    "created_at": chrono::Utc::now(), "edited_at": null,
                    "revision": 1, "created_order": n,
                },
            }));
            wait_for(&mut h, name, |h| {
                h.query_all(By::new().role(Role::Button))
                    .filter_map(|n| n.accesskit_node().label())
                    .any(|l| l.contains(name) && l.contains("Es regnet"))
            });
        }
    }

    /// GEL-120: a due reminder pops up with whose message it is, also over
    /// its own conversation.
    #[test]
    fn a_due_reminder_pops_up_over_its_own_conversation() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{By, NodeT, Queryable};
        use serde_json::json;

        use crate::app::testkit::{ALLGEMEIN, FakeApi, HOME, launcher, wait_for, workspace};
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("reminder-popup");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the channel's topic", |_| {
            api.gateway.subscribed(HOME, Some(ALLGEMEIN))
        });
        api.gateway.push(json!({"op": "bm", "n": {
            "id": "00000000-0000-4000-8000-0000000000b1",
            "message": "00000000-0000-4000-8000-0000000000b2",
            "channel": ALLGEMEIN,
            "server": HOME,
            "from": {"id": "00000000-0000-4000-8000-0000000000b3", "name": "Ada",
                     "avatar_url": null},
            "excerpt": "hallo zusammen",
            "at": "2026-12-17T10:00:00Z"}}));
        wait_for(&mut h, "the popup", |h| {
            h.query_all(By::new().role(Role::Button))
                .filter_map(|n| n.accesskit_node().label())
                .any(|l| {
                    l.contains("Erinnerung: Nachricht von Ada") && l.contains("hallo zusammen")
                })
        });
    }

    /// GEL-280: an event that begins pops up with the way into its voice
    /// channel, one that moved with the new time and the way to the
    /// overview.
    #[test]
    fn news_of_an_event_pops_up_with_the_way_to_it() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use serde_json::json;

        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, click_role, launcher, wait_for, wait_for_path, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("event-popup");
        let api = FakeApi::with_gateway(true, |method, path, _| workspace(method, path));
        let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
        wait_for(&mut h, "the channel's topic", |_| {
            api.gateway.subscribed(HOME, Some(ALLGEMEIN))
        });
        let voice = "00000000-0000-4000-8000-0000000000c2";
        let tell = |k: &str, id: &str| {
            api.gateway.push(json!({"op": "ev", "n": {
                "id": format!("00000000-0000-4000-8000-0000000000{id}"),
                "k": k,
                "event": format!("00000000-0000-4000-8000-0000000001{id}"),
                "server": HOME, "channel": voice, "title": "Spieleabend",
                "server_name": "Zuhause", "voice": "Wohnzimmer",
                "starts_at": "2030-12-17T19:00:00Z", "at": "2026-12-17T10:00:00Z"}}));
        };
        tell("started", "b1");
        wait_for(&mut h, "the popup", |h| {
            h.query_by_role_and_label(Role::Button, "Beitreten")
                .is_some()
        });
        assert!(
            h.query_all_by_label_contains("Spieleabend beginnt")
                .next()
                .is_some()
        );
        click_role(&mut h, Role::Button, "Ansehen");
        wait_for_path(&mut h, &format!("/s/{HOME}/c/{voice}"));

        tell("moved", "b2");
        wait_for(&mut h, "the news of its new time", |h| {
            h.query_all_by_label_contains("Spieleabend wurde verschoben. Neue Zeit: ")
                .next()
                .is_some()
        });
        click_role(&mut h, Role::Button, "Ansehen");
        wait_for_path(&mut h, &format!("/s/{HOME}"));
    }

    /// The popup can come before the event's server is read, which alone says
    /// that its channel has a content notice (GEL-264): that is asked before
    /// the call.
    #[test]
    fn joining_an_event_of_a_server_not_read_yet_asks_for_its_notice() {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;
        use serde_json::{Value, json};

        use crate::app::testkit::{
            FakeApi, HOME, Reply, click_last, click_role, launcher, wait_for, wait_until, workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        let _config = TempConfig::new("event-notice");
        let voice = "00000000-0000-4000-8000-0000000000c2";
        let reading = std::sync::Arc::new(parking_lot::Mutex::new(()));
        let reads = reading.clone();
        let api = FakeApi::with_gateway(true, move |method, path, _| {
            if path == format!("/channels/{voice}/acknowledge") {
                return Some(Reply::status(204, Value::Null));
            }
            let mut reply = workspace(method, path)?;
            if path == format!("/servers/{HOME}") {
                drop(reads.lock());
                reply.body["channel_notices"] = json!([voice]);
                for channel in reply.body["channels"].as_array_mut()? {
                    if channel["id"] == voice {
                        channel["content_warning"] = json!("adult");
                    }
                }
            }
            Some(reply)
        });
        let held = reading.lock();
        let mut h = launcher(&api, "/d");
        wait_for(&mut h, "the server's topic", |_| {
            api.gateway.subscribed(HOME, None)
        });
        let call = h.state_mut().app().expect("the app").call().clone();
        call.count_joins_only();
        api.gateway.push(json!({"op": "ev", "n": {
            "id": "00000000-0000-4000-8000-0000000000b1", "k": "started",
            "event": "00000000-0000-4000-8000-0000000001b1",
            "server": HOME, "channel": voice, "title": "Spieleabend",
            "server_name": "Zuhause", "voice": "Wohnzimmer",
            "starts_at": "2030-12-17T19:00:00Z", "at": "2026-12-17T10:00:00Z"}}));
        let button = |h: &egui_kittest::Harness<'_, crate::Launcher>, label: &str| {
            h.query_by_role_and_label(Role::Button, label).is_some()
        };
        wait_for(&mut h, "the popup", |h| button(h, "Beitreten"));
        click_role(&mut h, Role::Button, "Beitreten");
        h.run_steps(4);
        assert_eq!(call.join_attempts(), 0);
        drop(held);
        wait_for(&mut h, "the question", |h| button(h, "Abbrechen"));
        assert_eq!(call.join_attempts(), 0);
        click_last(&mut h, Role::Button, "Ich bin 18 oder älter");
        wait_until(&mut h, "the join", |_| call.join_attempts() == 1);
    }

    #[test]
    fn a_closed_voice_chat_is_announced_over_its_stage() {
        let (lobby, text) = (Uuid::from_u128(1), Uuid::from_u128(2));
        // On the voice channel's page with its chat closed nothing is in
        // front: its messages pop up over the stage, by their own switch.
        assert_eq!(viewed_conversation(Some(lobby), Some(lobby)), None);
        assert_eq!(popup(Some(lobby), lobby, false, true), (Place::Stage, true));
        assert_eq!(
            popup(Some(lobby), lobby, true, false),
            (Place::Stage, false)
        );
        // Another channel's message is a toast there, by the toasts' switch.
        assert_eq!(popup(Some(lobby), text, true, false), (Place::Toasts, true));
        assert_eq!(
            popup(Some(lobby), text, false, true),
            (Place::Toasts, false)
        );
        // With the chat open it is the conversation in front, and a text
        // channel always is.
        assert_eq!(viewed_conversation(Some(lobby), None), Some(lobby));
        assert_eq!(popup(None, lobby, true, false), (Place::Toasts, true));
        assert_eq!(viewed_conversation(Some(text), Some(lobby)), Some(text));
        assert_eq!(viewed_conversation(None, None), None);
    }

    #[test]
    fn a_voice_chats_message_says_where_it_landed() {
        assert_eq!(channel_label("allgemein", false), "#allgemein");
        assert_eq!(channel_label("Lounge", true), "Chat in Lounge");
    }

    /// GEL-514: the popup names the server, in the order of the system
    /// notification's title, each part cut on its own.
    #[test]
    fn a_channels_popup_names_its_server() {
        assert_eq!(
            with_server("#allgemein", Some("Runde")),
            "#allgemein · Runde"
        );
        assert_eq!(
            with_server("Chat in Lounge", Some("Die Wohnzimmer-Runde am Sonntag")),
            "Chat in Lounge · Die Wohnzimmer-Runde…"
        );
        assert_eq!(with_server("Kanal", None), "Kanal");
    }

    #[test]
    fn previews_like_the_web() {
        assert_eq!(preview_text("  a \n b ", &[], false), "a b");
        assert_eq!(preview_text("", &[Attachment::default()], false), "Datei");
        assert_eq!(preview_text("", &[], true), "GIF");
        assert_eq!(preview_text("", &[], false), "Neue Nachricht");
        let voice = Attachment {
            voice: Some(gelabber_client::Voice::new(42_000, &[0; 100])),
            ..Attachment::default()
        };
        assert_eq!(preview_text("", &[voice], false), "Sprachnachricht (0:42)");
        let long = "x".repeat(200);
        assert_eq!(preview_text(&long, &[], false).chars().count(), 138);
        let id = Uuid::from_u128(7);
        let names = HashMap::from([(id.to_string(), "Lena".to_owned())]);
        assert_eq!(
            mentions::readable(
                &format!("hi <@{id}> <@{}>", Uuid::from_u128(8)),
                &names,
                &HashMap::new()
            ),
            "hi @Lena @Unbekannt"
        );
    }

    /// GEL-242: requests announced by the gateway pop up, and are answered
    /// from the popup.
    mod requests {
        use egui::accesskit::Role;
        use egui_kittest::kittest::{NodeT, Queryable};
        use serde_json::{Value, json};

        use crate::app::testkit::{
            ALLGEMEIN, FakeApi, HOME, Reply, click_role, launcher, wait_for, wait_for_path,
            workspace,
        };
        use crate::platform::paths::testing::TempConfig;

        const JONAS: &str = "00000000-0000-4000-8000-00000000007c";
        const DM: &str = "00000000-0000-4000-8000-0000000000d1";

        fn jonas() -> Value {
            json!({"id": JONAS, "name": "Jonas", "username": "jonas", "avatar_url": null})
        }

        /// A stand-in API with a gateway that takes both accepts; the app
        /// on a channel, once its socket is up (`push` reaches open sockets
        /// only).
        fn start(
            config: &str,
        ) -> (
            TempConfig,
            FakeApi,
            egui_kittest::Harness<'static, crate::Launcher>,
        ) {
            let config = TempConfig::new(config);
            let api = FakeApi::with_gateway(true, |method, path, _| match (method, path) {
                ("POST", p) if p == format!("/friends/requests/{JONAS}/accept") => {
                    Some(Reply::status(204, Value::Null))
                }
                ("POST", p) if p == format!("/dms/{DM}/accept") => Some(Reply::json(json!({
                    "id": DM, "kind": "dm", "callable": false, "created_at": "2026-12-16T10:00:00Z", "peer": jonas(),
                }))),
                _ => workspace(method, path),
            });
            let mut h = launcher(&api, &format!("/s/{HOME}/c/{ALLGEMEIN}"));
            wait_for(&mut h, "the socket", |_| {
                !api.gateway.sent_by_app().is_empty()
            });
            (config, api, h)
        }

        /// The popups' buttons, as a screen reader hears them: label and
        /// what they answer.
        fn actions(h: &egui_kittest::Harness<'_, crate::Launcher>) -> Vec<(String, String)> {
            h.query_all(egui_kittest::kittest::By::new().role(Role::Button))
                .filter_map(|n| {
                    let node = n.accesskit_node();
                    Some((node.label()?, node.description()?))
                })
                .filter(|(label, _)| label == "Annehmen" || label == "Ansehen")
                .collect()
        }

        #[test]
        fn an_incoming_request_is_accepted_from_its_popup() {
            let (_config, api, mut h) = start("toast-request-accept");
            api.gateway
                .push(json!({"op": "fr", "n": {"k": "incoming", "u": jonas()}}));
            let friend = "Jonas hat dir eine Freundschaftsanfrage geschickt";
            wait_for(&mut h, "the friend request's popup", |h| {
                actions(h).len() == 2
            });
            assert_eq!(
                actions(&h),
                [
                    ("Annehmen".to_owned(), friend.to_owned()),
                    ("Ansehen".to_owned(), friend.to_owned()),
                ]
            );
            click_role(&mut h, Role::Button, "Annehmen");
            wait_for(&mut h, "the friend accept", |_| {
                api.saw(&format!("POST /friends/requests/{JONAS}/accept"))
            });
            wait_for(&mut h, "the popup to go", |h| actions(h).is_empty());

            api.gateway
                .push(json!({"op": "mr", "n": {"k": "incoming", "u": jonas(), "c": DM}}));
            wait_for(&mut h, "the message request's popup", |h| {
                actions(h)
                    .first()
                    .is_some_and(|(_, d)| d == "Jonas hat dir eine Nachrichtenanfrage geschickt")
            });
            click_role(&mut h, Role::Button, "Annehmen");
            wait_for(&mut h, "the message request accept", |_| {
                api.saw(&format!("POST /dms/{DM}/accept"))
            });
        }

        /// An accepted request has nothing to accept: "Ansehen" opens the
        /// DM it became. A frame without a notice only reloads.
        #[test]
        fn an_accepted_request_opens_its_conversation() {
            let (_config, api, mut h) = start("toast-request-accepted");
            api.gateway.push(json!({"op": "fr"}));
            api.gateway
                .push(json!({"op": "mr", "n": {"k": "accepted", "u": jonas(), "c": DM}}));
            let accepted = "Jonas hat deine Nachrichtenanfrage angenommen";
            wait_for(&mut h, "the popup", |h| !actions(h).is_empty());
            assert_eq!(
                actions(&h),
                [("Ansehen".to_owned(), accepted.to_owned())],
                "one popup, and nothing to accept"
            );
            assert!(
                h.query_by_label_contains("Freundschaftsanfrage").is_none(),
                "fr without n pops nothing up"
            );
            click_role(&mut h, Role::Button, "Ansehen");
            wait_for_path(&mut h, &format!("/d/{DM}"));
        }

        /// GEL-146: a new request to join pops up with who asked, once for
        /// each notice; "Ansehen" leads to the queue. A frame that only
        /// counts says nothing.
        #[test]
        fn a_new_request_to_join_opens_the_queue() {
            let (_config, api, mut h) = start("toast-join-request");
            api.gateway.push(json!({"op": "jq", "s": HOME, "n": 1}));
            api.gateway.push(json!({
                "op": "jq", "s": HOME, "n": 2, "w": {"n": 1, "u": jonas()}
            }));
            wait_for(&mut h, "the popup", |h| !actions(h).is_empty());
            assert_eq!(
                actions(&h),
                [("Ansehen".to_owned(), "Jonas möchte beitreten".to_owned())]
            );
            click_role(&mut h, Role::Button, "Ansehen");
            wait_for_path(&mut h, &format!("/s/{HOME}/settings"));
        }
    }

    /// The live toast drawn in egui_kittest against a hand-made call state
    /// and an unreachable server.
    mod drawn {
        use egui::{Ui, vec2};
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use gelabber_call::{Call, CallState, CallStatus};
        use gelabber_client::{Client, GatewayStatus};
        use uuid::Uuid;

        use super::super::{HEIGHT, Incoming, LiveToast, MessageToasts, Source, bottom, show};
        use crate::app::{AppCtx, Nav, Session};
        use crate::images::Images;
        use crate::toasts::Toasts;

        const SERVER: Uuid = Uuid::from_u128(0x10);
        const SOFA: Uuid = Uuid::from_u128(0x20);
        const KINO: Uuid = Uuid::from_u128(0x21);
        const JONAS: Uuid = Uuid::from_u128(0x7c);

        struct Probe(Box<dyn FnMut(&mut Ui)>);

        impl eframe::App for Probe {
            fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
                (self.0)(ui);
            }
        }

        /// Jonas went live in Sofa; the toast stack drawn each frame.
        fn harness(call: Call) -> Harness<'static, Probe> {
            harness_with(call, vec2(1280.0, 800.0), None)
        }

        /// As [`harness`], in a window of `size`, and with the connection
        /// pill saying the server turned the connection down for `refused`.
        fn harness_with(
            call: Call,
            size: egui::Vec2,
            refused: Option<&'static str>,
        ) -> Harness<'static, Probe> {
            let client = call.client().clone();
            let images = Images::new(client.clone());
            let mut toasts = MessageToasts::default();
            toasts.push(
                Incoming {
                    channel: SOFA,
                    server: SERVER,
                    dm: false,
                    voice_chat: false,
                    label: "Wohnzimmer".into(),
                    author: "Jonas".into(),
                    avatar: None,
                    person: Some(JONAS),
                    mentioned: false,
                    preview: "Jonas ist live in Sofa.".into(),
                    source: Source::Live(LiveToast {
                        user: JONAS,
                        voice: "Sofa".into(),
                        account: "Jonas".into(),
                    }),
                },
                0.0,
            );
            Harness::builder()
                .with_size(size)
                .with_step_dt(0.05)
                .build_eframe(move |cc| {
                    crate::fonts::install(&cc.egui_ctx);
                    crate::theme::set(&cc.egui_ctx, crate::theme::Theme::dark());
                    Probe(Box::new(move |ui| {
                        let mut nav = Nav::new("/");
                        let mut session = Session::new();
                        let mut app_toasts = Toasts::default();
                        let mut app = AppCtx {
                            client: &client,
                            call: &call,
                            images: &images,
                            nav: &mut nav,
                            session: &mut session,
                            account_mail: None,
                            toasts: &mut app_toasts,
                            public_pages: None,
                        };
                        show(ui, &mut app, &mut toasts);
                        // After the page, as the app draws it.
                        if let Some(reason) = refused {
                            crate::screens::shell::connection::show(
                                ui,
                                GatewayStatus::Reconnecting,
                                Some(reason),
                            );
                        }
                    }))
                })
        }

        fn offline() -> Call {
            Call::new(Client::new("http://127.0.0.1:9").expect("client"))
        }

        #[test]
        fn outside_a_call_the_live_toast_joins_to_watch() {
            let call = offline();
            let mut h = harness(call.clone());
            h.run_steps(4);
            assert!(h.query_by_label("Zum Kanal").is_none());
            h.get_by_label("Zuschauen").click();
            h.run_steps(4);
            assert_eq!(call.join_attempts(), 1);
            assert!(h.query_by_label("Zuschauen").is_none(), "the toast goes");
        }

        #[test]
        fn in_another_call_the_live_toast_only_goes_to_the_channel() {
            let call = offline();
            call.set_state(CallState {
                status: CallStatus::Connected,
                server: Some(SERVER),
                channel: Some(KINO),
                ..CallState::default()
            });
            let mut h = harness(call.clone());
            h.run_steps(4);
            assert!(h.query_by_label("Zuschauen").is_none());
            h.get_by_label("Zum Kanal").click();
            h.run_steps(4);
            assert_eq!(call.join_attempts(), 0, "the room asks before it switches");
        }

        /// The toast's card and the connection pill, once both have settled.
        fn card_and_pill(size: egui::Vec2) -> (egui::Rect, egui::Rect) {
            let mut h = harness_with(offline(), size, Some("HTTP 503"));
            // A second: the pill has faded in, the toast (6 s) still shows.
            h.run_steps(60);
            let pill = h
                .get_by_label("Keine Verbindung – vom Server abgelehnt (HTTP 503)")
                .rect();
            let bottom = bottom(&h.ctx).expect("a toast");
            let card = egui::Rect::from_min_max(
                egui::pos2(
                    size.x - 16.0 - 352.0_f32.min(size.x - 32.0),
                    bottom - HEIGHT,
                ),
                egui::pos2(size.x - 16.0, bottom),
            );
            (card, pill)
        }

        /// GEL-513: in the narrowest window the stack would lie over the
        /// pill under the top bar; it starts under it instead, as a
        /// phone's pop-up does on the web.
        #[test]
        fn in_a_narrow_window_the_toast_starts_under_the_connection_pill() {
            let (card, pill) = card_and_pill(vec2(480.0, 360.0));
            assert!(pill.max.x > card.min.x, "the pill reaches into the column");
            assert!(
                (card.top() - (pill.bottom() + 8.0)).abs() < 0.01,
                "{pill:?} {card:?}"
            );
        }

        /// Wider than a phone it keeps its place over the notices, as the
        /// web's does.
        #[test]
        fn in_a_wider_window_the_toast_keeps_its_place_over_the_pill() {
            let (card, pill) = card_and_pill(vec2(900.0, 600.0));
            assert!(pill.max.x > card.min.x, "the pill reaches into the column");
            assert!((card.top() - 64.0).abs() < 0.01, "{card:?}");
        }
    }
}
