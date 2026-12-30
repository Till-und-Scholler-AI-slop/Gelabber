//! What the voice parts draw, from the call (gelabber_call::CallState) and
//! the gateway's roster: whether this client sits in a room, who is there
//! with which flags, who speaks, and the pictures of the call (web
//! VoiceRoom.tsx state model, voice/roster.ts, voice/speaking.ts).

use gelabber_call::{CallState, CallStatus, VideoKey};
use gelabber_client::store::{collation_key, conversation_call};
use gelabber_client::{Permission, State, VoiceOccupant};
use gelabber_i18n::voice as texts;
use std::collections::HashMap;
use uuid::Uuid;

use super::place::Guest;
use super::stage::{Kind, PicId};
use crate::app::AppCtx;
use crate::route::Route;
use crate::widgets::AvatarFrame;

/// The call's room while one runs (`voice.status === "joined"`).
pub fn joined(call: &CallState) -> Option<(Uuid, Uuid)> {
    if call.status == CallStatus::Idle {
        return None;
    }
    Some((call.server?, call.channel?))
}

/// Whether `channel` on `server` is the room of this device's call, whose
/// people the profile offers a volume for (web `room.channelId === myRoom`).
/// A call on another device does not count.
pub fn in_own_call(app: &AppCtx, server: Uuid, channel: Uuid) -> bool {
    app.call.with_state(joined) == Some((server, channel))
}

/// "Profil und Lautstärke" for someone in this device's call, whose profile
/// has the volume, else "Profil" (GEL-275).
pub fn profile_label(app: &AppCtx, server: Uuid, channel: Uuid) -> &'static str {
    if in_own_call(app, server, channel) {
        gelabber_i18n::shell::participant_profile_and_volume()
    } else {
        gelabber_i18n::shell::participant_profile()
    }
}

/// The own seat on `server`: the call's, else the gateway's.
pub fn own_seat(app: &AppCtx, server: Uuid) -> Option<(Uuid, bool, bool)> {
    let call = app
        .call
        .with_state(|c| joined(c).map(|(s, ch)| (s, ch, c.muted, c.deafened)));
    match call {
        Some((s, ch, muted, deafened)) if s == server => Some((ch, muted, deafened)),
        Some(_) => None,
        None => app.client.with_state(|s| {
            (s.voice_self.server == Some(server))
                .then_some(s.voice_self.channel)
                .flatten()
                .map(|ch| (ch, s.voice_self.muted, s.voice_self.deafened))
        }),
    }
}

/// Whether the signed-in user may join `server`'s voice channels; a server
/// still loading counts as allowed, as its room does. Never during a
/// preview of the server as a role (GEL-110).
pub fn can_join(app: &AppCtx, server: Uuid) -> bool {
    app.client.with_state(|s| may_join(s, server))
}

pub(crate) fn may_join(s: &State, server: Uuid) -> bool {
    !s.previewing(server)
        && s.server(server)
            .is_none_or(|v| v.can(Permission::JoinVoice))
}

/// Joins `channel` on `server`, or moves the running call there (web
/// voice/joinChannel.ts): what "Beitreten" and the free seats on the
/// channel's page do, and its row in the channel list. Without the
/// permission, or during one's own timeout there, it does not join and
/// returns `false`.
pub fn join(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, channel: Uuid) -> bool {
    can_join(app, server) && ask(ctx, app, Join::new(server, channel))
}

/// "Erneut versuchen" for the user's own failed or lost call: it joins
/// again as the user, by the user's own rights, so a preview of the
/// server as a role (GEL-110) holds it back no more than it holds back
/// the running call.
pub fn retry(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, channel: Uuid) {
    let allowed = app.client.with_state(|s| {
        s.raw_server(server)
            .is_none_or(|v| v.can(Permission::JoinVoice))
    });
    if allowed {
        offer(ctx, app, Join::new(server, channel));
    }
}

/// [`join`], and the channel's page opens with it, as "Beitreten" on the
/// page leaves the user there.
pub fn join_and_open(ctx: &egui::Context, app: &mut AppCtx, server: Uuid, channel: Uuid) {
    if join(ctx, app, server, channel) {
        app.nav.navigate_route(&Route::of_call(server, channel));
    }
}

/// "Anrufen" in the conversation `id` (GEL-322): joins its call and rings
/// the others there.
pub fn call(ctx: &egui::Context, app: &mut AppCtx, id: Uuid) -> bool {
    let way = Way::Call;
    ask(
        ctx,
        app,
        Join {
            way,
            ..Join::new(id, id)
        },
    )
}

/// How a conversation's call (GEL-322) is joined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// "Beitreten", as into any voice channel.
    #[default]
    Join,
    /// "Anrufen": it rings the others there.
    Call,
    /// "Annehmen": it joins once the server says that it still rang.
    Answer,
}

/// A join the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Join {
    pub server: Uuid,
    pub channel: Uuid,
    /// "Zuschauen" from outside a call: joined muted (GEL-114), these
    /// people's Lives watched from the start.
    pub watch: Option<Vec<Uuid>>,
    pub way: Way,
    /// Leaving the running call was confirmed.
    pub switches: bool,
}

impl Join {
    pub fn new(server: Uuid, channel: Uuid) -> Self {
        Self {
            server,
            channel,
            watch: None,
            way: Way::Join,
            switches: false,
        }
    }
}

/// Every join the person asks for goes through here (`joinCall`). It asks
/// first for a content notice not confirmed yet (GEL-264), then when someone
/// the person blocks is in the channel (GEL-155), then before it leaves this
/// device's call when either is a conversation's (GEL-322), then while the
/// account sits in a call on another device (GEL-304): to move that call
/// here, to join as well or not at all; otherwise the join starts. A rejoin
/// nobody asked for (a start's, a new socket's) never
/// asks. Whether the join goes on.
pub fn ask(ctx: &egui::Context, app: &mut AppCtx, join: Join) -> bool {
    !app.client.with_state(|s| s.previewing(join.server)) && offer(ctx, app, join)
}

/// [`ask`] without the preview's refusal. During one's own timeout
/// (GEL-113) or waiting period (GEL-157) in the server it says until when
/// instead of joining, with rules to accept first (GEL-160) that, and of a
/// full channel (GEL-158) that it is. A "Trotzdem beitreten" comes back here.
pub(super) fn offer(ctx: &egui::Context, app: &mut AppCtx, join: Join) -> bool {
    // The popup of an event that begins can come from a server not read yet;
    // only its detail says what may stand before the call.
    let unread = !conversation_call(join.server, join.channel)
        && app.client.with_state(|s| {
            s.raw_server(join.server).is_some() && s.raw_detail(join.server).is_none()
        });
    if unread {
        super::dialogs::read_first(ctx, app, join);
        return true;
    }
    let now = app.client.http().server_now();
    let hold = app.client.with_state(|s| {
        s.raw_server(join.server)
            .and_then(|v| crate::timeout::hold(ctx, v, now))
    });
    if hold == Some(gelabber_client::Hold::Rules) {
        crate::screens::shell::rules::open(ctx, join.server);
        return false;
    }
    if let Some(hold) = hold {
        app.toasts.error(crate::timeout::sentence(hold, now));
        return false;
    }
    // The notice before the page of a marked channel or an 18+ server
    // (GEL-264) comes before the call too, wherever it is joined from.
    if let Some(notice) = app
        .client
        .with_state(|s| s.content_notice(join.server, Some(join.channel)))
    {
        super::dialogs::ask_content(ctx, join, notice);
        return true;
    }
    // A full channel (GEL-158) says so; a running call stays where it is.
    if app
        .client
        .with_state(|s| s.kept_out(join.server, join.channel))
    {
        app.toasts.error(gelabber_i18n::auth::error_channel_full());
        return false;
    }
    let (account, blocked) = app.client.with_state(|s| {
        (
            s.me().map(|me| me.id),
            s.blocked_inside(join.server, join.channel),
        )
    });
    if let Some(account) = account
        && blocked
        && !super::dialogs::joined_anyway(ctx, account, join.channel)
    {
        super::dialogs::ask_blocked(ctx, account, join);
        return true;
    }
    let here = app.call.with_state(joined);
    if let Some(left) = here.filter(|_| !join.switches)
        && left != (join.server, join.channel)
        && (conversation_call(left.0, left.1) || conversation_call(join.server, join.channel))
    {
        let name = call_name(app, left);
        super::dialogs::ask_switch(ctx, join, name);
        return true;
    }
    match app.client.with_state(|s| s.seat_elsewhere(here)) {
        Some(seat) => {
            let name = call_name(app, seat);
            let sentence = if conversation_call(seat.0, seat.1) {
                texts::call_elsewhere_conversation(&name)
            } else {
                texts::call_elsewhere(&name)
            };
            super::dialogs::ask_move(ctx, join, sentence);
        }
        None => start(ctx, app, join, false),
    }
    true
}

/// The voice channel or the conversation whose call it is.
fn call_name(app: &AppCtx, (server, channel): (Uuid, Uuid)) -> String {
    app.client
        .with_state(|s| s.call_name(server, channel))
        .unwrap_or_else(|| texts::call_voice_channel().to_owned())
}

/// Starts `join`; `move_here` takes the call from the account's other
/// devices ("Hierher holen").
pub(super) fn start(ctx: &egui::Context, app: &mut AppCtx, join: Join, move_here: bool) {
    let (server, channel) = (join.server, join.channel);
    match join.way {
        Way::Join => {}
        Way::Call => return app.call.start_call(channel, move_here),
        Way::Answer => return super::ring::accept(ctx, app, join, move_here),
    }
    let muted = join.watch.is_some();
    match (move_here, muted) {
        (true, _) => app.call.move_here(server, channel, muted),
        (false, true) => app.call.join_muted(server, channel),
        (false, false) => app.call.join(server, channel),
    }
    if let Some(people) = &join.watch {
        app.toasts.notify(texts::watch_joined_muted());
        for user in people {
            app.call.watch(*user, true);
        }
    }
}

/// Above the threshold and not silenced (`VoiceRoom.tsx` `speaks`).
pub fn speaking(call: &CallState, user: Uuid, muted: bool, deafened: bool) -> bool {
    !muted
        && !deafened
        && call
            .participants
            .iter()
            .any(|p| p.user == user && p.speaking)
}

/// Who sits in `channel`, sorted by name: the roster, the own seat from
/// the call (the local join shows before its echo), and the own flags as
/// the call has them. `with_me` keeps the own seat while the call is
/// elsewhere (the sidebar lists the roster as it is).
pub fn occupants(
    s: &State,
    call: &CallState,
    server: Uuid,
    channel: Uuid,
    with_me: bool,
) -> Vec<(Uuid, VoiceOccupant)> {
    let me = s.me().map(|m| m.id);
    let here = joined(call) == Some((server, channel));
    let mut out = s.voice_occupants(server, channel);
    if let Some(me) = me {
        if here {
            let seat = out.iter().find(|(u, _)| *u == me).and_then(|(_, o)| o.seat);
            let own = VoiceOccupant {
                channel_id: channel,
                muted: call.muted || call.test_muted,
                deafened: call.deafened,
                moderator_muted: call.moderator_muted,
                moderator_deafened: call.moderator_deafened,
                camera: call.camera,
                seat,
            };
            match out.iter_mut().find(|(u, _)| *u == me) {
                Some(entry) => entry.1 = own,
                None => {
                    out.push((me, own));
                    out.sort_by_cached_key(|(u, _)| (s.voice_sort_key(server, *u), *u));
                }
            }
        } else if !with_me || joined(call).is_some_and(|(sv, _)| sv == server) {
            // The roster still lists a seat the call has left or moved.
            out.retain(|(u, _)| *u != me);
        }
    }
    out
}

/// One person in a room.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: Uuid,
    /// The name shown: the viewer's nickname for them (GEL-313), else
    /// [`Self::account`].
    pub name: String,
    /// The member's name, the own account's, or "Mitglied".
    pub account: String,
    /// How the name is drawn: the member's roles and font (GEL-82).
    pub name_style: gelabber_client::NameStyle,
    pub avatar: Option<String>,
    /// Around the avatar while they do not speak (GEL-335).
    pub frame: Option<AvatarFrame>,
    pub me: bool,
    /// A member record exists, or they are in the conversation: the profile
    /// and "…" are offered.
    pub member: bool,
    /// They are in the call of a conversation (GEL-322), not in a channel.
    pub in_conversation: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Muted or deafened for everyone by a moderator (GEL-145).
    pub moderator_muted: bool,
    pub moderator_deafened: bool,
    /// The viewer may disconnect, mute, deafen and move this person
    /// (GEL-145): `moderate_members` and a higher rank, never oneself.
    pub moderate: bool,
    pub speaking: bool,
    pub live: bool,
    /// Their camera runs, whether or not the stage has its picture.
    pub camera: bool,
    /// And it is hidden here ("Kamera ausblenden", GEL-180).
    pub camera_hidden: bool,
    /// Their seat in the room view, from 0 (GEL-205).
    pub seat: Option<u8>,
}

impl Person {
    /// `Taub` / `Stumm` / `Spricht` / `Im Raum`, then `Live` / `Kamera an`
    /// and `Kamera ausgeblendet`: what the stage shows without a word.
    pub fn status(&self) -> String {
        let media = if self.live {
            Some(texts::live_badge())
        } else if self.camera && !self.camera_hidden {
            Some(texts::room_camera_on())
        } else {
            None
        };
        let hidden = self.camera_hidden.then(texts::room_camera_hidden);
        [Some(self.state()), media, hidden]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Person {
    /// The name in the watchers list (`useLiveWatchers`): "Jemand" without
    /// a member record.
    pub fn list_name(&self) -> String {
        if self.member {
            self.name.clone()
        } else {
            texts::people_someone().to_owned()
        }
    }

    /// The microphone sends nothing: muted, deafened, or muted by a
    /// moderator.
    pub fn mic_off(&self) -> bool {
        self.muted || self.deafened || self.moderator_muted
    }

    /// Hears nobody: deafened, or deafened by a moderator.
    pub fn headset_off(&self) -> bool {
        self.deafened || self.moderator_deafened
    }

    /// `Taub` / `Stumm` / `Spricht` / `Im Raum`, or a moderator's deafen
    /// or mute (GEL-145).
    pub fn state(&self) -> &'static str {
        if self.moderator_deafened {
            texts::moderator_deafened()
        } else if self.deafened {
            texts::participant_deafened()
        } else if self.moderator_muted {
            texts::moderator_muted()
        } else if self.muted {
            texts::participant_muted()
        } else if self.speaking {
            texts::participant_speaking()
        } else if self.in_conversation {
            texts::participant_present_in_call()
        } else {
            texts::participant_present()
        }
    }
}

/// A camera or a Live on the stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub id: PicId,
    pub key: Option<VideoKey>,
    /// `{name} — Live`, or the name for a camera (`(du)` for the own).
    pub label: String,
    pub mirror: bool,
    pub speaking: bool,
    /// Someone else's Live that this client watches.
    pub watching: bool,
    /// This client's choice for that Live (GEL-32): sharp, smooth, or as
    /// its owner set it (`None`).
    pub view_mode: Option<bool>,
    pub own: bool,
}

impl Picture {
    /// In front it can be zoomed (GEL-218).
    pub fn can_zoom(&self) -> bool {
        self.watched_live()
    }

    /// Someone else's Live that plays here, whose sound and quality this
    /// viewer chooses.
    pub fn watched_live(&self) -> bool {
        self.id.kind == Kind::Live && !self.own && self.watching
    }
}

/// The room as the channel's page draws it; the overview reads its Lives.
#[derive(Clone, Debug, Default)]
pub struct Room {
    pub server: Uuid,
    pub channel: Uuid,
    pub channel_name: String,
    pub here: bool,
    /// In another call: the button says "Hierher wechseln".
    pub elsewhere: bool,
    pub elsewhere_name: Option<String>,
    pub allowed: bool,
    /// A preview of the server as a role runs (GEL-110): not `allowed`,
    /// and the page says why.
    pub preview: bool,
    /// At its user limit for this account (GEL-158): not `allowed`, and the
    /// page says so.
    pub full: bool,
    pub me: Option<Uuid>,
    /// The own account while it is not in this call.
    pub own_guest: Option<Guest>,
    pub occupants: Vec<Person>,
    pub shares: Vec<Picture>,
    /// The Lives in there as who has not joined sees them: no stream, only
    /// what the owner lets be seen (GEL-222).
    pub outside: Vec<Picture>,
    pub cameras: Vec<Picture>,
    /// The own camera sends and the stage leaves its picture out (GEL-180).
    pub own_picture_hidden: bool,
    /// A watched Live of someone else plays (the stream sound control).
    pub watching_any: bool,
    /// Per live occupant: who else here watches the Live, and who does
    /// not, each sorted by name (web `useLiveWatchers`).
    pub watchers: HashMap<Uuid, (Vec<Uuid>, Vec<Uuid>)>,
}

impl Room {
    pub fn staged(&self) -> bool {
        !self.shares.is_empty() || !self.cameras.is_empty()
    }

    /// The room without the own camera's picture ("Eigenes Bild
    /// ausblenden"); the own Live stays.
    pub fn without_own_picture(&self) -> Self {
        let mut room = self.clone();
        room.cameras.retain(|picture| !picture.own);
        room.own_picture_hidden = room.cameras.len() < self.cameras.len();
        room
    }

    /// The call of a DM or group (GEL-322): it has no roles, moderation,
    /// status, seats or invites.
    pub fn conversation(&self) -> bool {
        conversation_call(self.server, self.channel)
    }

    /// "Leute holen" is there: in the call, and not in a preview.
    pub fn can_ring(&self) -> bool {
        self.here && !self.preview && !self.conversation()
    }

    /// Whose place the stage shows, and how many it leaves out (GEL-180):
    /// everyone, or with `only_with_picture`, while there are pictures, those
    /// who show one. The own hidden picture counts nobody: the line under the
    /// stage says that the camera sends.
    pub fn people(&self, only_with_picture: bool) -> (Vec<&Person>, usize) {
        let only = only_with_picture && self.staged();
        let pictures = self.shares.iter().chain(&self.cameras);
        let has = |id| pictures.clone().any(|t| t.id.user == id);
        let (shown, hidden): (Vec<_>, Vec<_>) =
            self.occupants.iter().partition(|p| !only || has(p.id));
        let own = |p: &&&Person| p.me && self.own_picture_hidden;
        let own = hidden.iter().filter(own).count();
        (shown, hidden.len() - own)
    }

    pub fn person(&self, id: Uuid) -> Option<&Person> {
        self.occupants.iter().find(|p| p.id == id)
    }

    /// `nameOf`: `{name} (du)` for the own account.
    pub fn name_of(&self, id: Uuid) -> String {
        match self.person(id) {
            Some(p) if p.me => texts::people_you(&p.name),
            Some(p) => p.name.clone(),
            None => texts::people_member().into(),
        }
    }
}

/// The room of `channel` on `server`, or `None` while the server (or the
/// conversation whose call it is) loads.
pub fn room(app: &AppCtx, server: Uuid, channel: Uuid) -> Option<Room> {
    let call = app.call.state();
    app.client.with_state(|s| build(s, &call, server, channel))
}

/// [`room`] from the two states (tests build them by hand).
pub fn build(s: &State, call: &CallState, server: Uuid, channel: Uuid) -> Option<Room> {
    let detail = s.detail(server);
    let channel_name = if conversation_call(server, channel) {
        s.call_name(server, channel)?
    } else {
        let found = detail?.channels.iter().find(|c| c.id == channel);
        found.map(|c| c.name().to_owned()).unwrap_or_default()
    };
    let me_user = s.me();
    let me = me_user.map(|u| u.id);
    let current = joined(call);
    let here = current == Some((server, channel));
    let elsewhere = current.is_some() && !here;
    let elsewhere_name = current.and_then(|(server, channel)| s.call_name(server, channel));
    let may_join = may_join(s, server);
    let full = may_join && !here && s.kept_out(server, channel);
    let live_order: Vec<Uuid> = s
        .live
        .get(&server)
        .and_then(|l| l.get(&channel))
        .cloned()
        .unwrap_or_default();
    // The web keeps the roster's order: the server's snapshots list seats
    // by user id, so the room does too.
    let mut seats = occupants(s, call, server, channel, false);
    seats.sort_by_key(|(u, _)| *u);
    let participant = |u: Uuid| call.participants.iter().find(|p| p.user == u);
    // Voice moderation (GEL-145) as kicking: only members ranked below
    // oneself.
    let moderates = |u: Uuid| {
        detail.is_some_and(|detail| {
            detail.server.can(Permission::ModerateMembers)
                && me.is_some_and(|me| gelabber_client::rank::outranks_member(me, u, detail))
        })
    };
    let mut room = Room {
        server,
        channel,
        channel_name,
        here,
        elsewhere,
        elsewhere_name,
        allowed: may_join && !full,
        full,
        preview: s.previewing(server),
        me,
        own_guest: me_user.filter(|_| !here).map(|me| {
            let shown = s.shown(Some(server), me.id, &me.name, me.avatar_url.as_deref());
            Guest {
                id: me.id,
                name: shown.name.to_owned(),
                avatar: shown.avatar_url.map(str::to_owned),
                asked: false,
            }
        }),
        ..Room::default()
    };
    for (id, flags) in seats {
        let member = detail.and_then(|d| Some((d.members.iter().find(|m| m.user_id == id)?, d)));
        let own = Some(id) == me;
        // The others of a conversation, whose call it is.
        let peer = s.conversation_person(channel, id);
        let known = member.is_some() || peer.is_some() || (own && detail.is_none());
        let member_name = member.map(|(m, _)| m.name.clone());
        let peer_name = peer.as_ref().map(|p| p.shown_name().to_owned());
        let name = member_name.or(peer_name).unwrap_or_else(|| {
            if own {
                me_user.map_or(texts::names_you().into(), |u| u.name.clone())
            } else {
                texts::people_member().into()
            }
        });
        let avatar = match (member, &peer) {
            (Some((m, _)), _) => m.avatar_url.clone(),
            (None, Some(p)) => p.avatar_url.clone(),
            (None, None) => None,
        }
        .or_else(|| {
            own.then(|| me_user.and_then(|u| u.avatar_url.clone()))
                .flatten()
        });
        // As the viewer sees them in the server (GEL-313, GEL-91, GEL-94); the
        // avatar's initials and the person menu keep the account's name.
        let shown = s.shown(Some(server), id, &name, avatar.as_deref());
        let (shown_name, avatar) = (shown.name.to_owned(), shown.avatar_url.map(str::to_owned));
        let p = participant(id);
        let camera = here
            && if own {
                call.camera
            } else {
                p.is_some_and(|p| p.camera.is_some())
            };
        let camera_hidden = camera && !own && p.is_some_and(|p| p.camera_hidden);
        let sharing = here
            && if own {
                call.live
            } else {
                p.is_some_and(|p| p.live.is_some())
            };
        let live = live_order.contains(&id) || sharing;
        let speaks = speaking(
            call,
            id,
            flags.muted || flags.moderator_muted,
            flags.deafened,
        );
        let myself = me_user.filter(|_| own);
        let name_style = match (member, &peer) {
            (Some((m, detail)), _) => gelabber_client::NameStyle::member(m, detail),
            (None, Some(p)) => gelabber_client::NameStyle::personal(&p.style),
            (None, None) => myself
                .map(|u| gelabber_client::NameStyle::personal(&u.style))
                .unwrap_or_default(),
        };
        let frame = match (member, &peer) {
            (Some((m, _)), _) => {
                AvatarFrame::of(m.avatar_decoration.as_deref(), m.accent_color.as_deref())
            }
            (None, Some(p)) => AvatarFrame::styled(&p.frame),
            (None, None) => myself.filter(|_| detail.is_none()).and_then(|u| {
                AvatarFrame::of(u.avatar_decoration.as_deref(), u.accent_color.as_deref())
            }),
        };
        room.occupants.push(Person {
            id,
            name: shown_name.clone(),
            account: name,
            name_style,
            avatar,
            frame,
            me: own,
            member: known,
            in_conversation: conversation_call(server, channel),
            muted: flags.muted,
            deafened: flags.deafened,
            moderator_muted: flags.moderator_muted,
            moderator_deafened: flags.moderator_deafened,
            moderate: !own && member.is_some() && moderates(id),
            speaking: speaks,
            live,
            camera,
            camera_hidden,
            seat: flags.seat,
        });
        let shown = if own {
            texts::people_you(&shown_name)
        } else {
            shown_name
        };
        if live && !here {
            room.outside.push(Picture {
                id: PicId {
                    user: id,
                    kind: Kind::Live,
                },
                key: None,
                label: texts::room_live_tile(&shown),
                mirror: false,
                speaking: false,
                watching: false,
                view_mode: None,
                own,
            });
        }
        if sharing {
            room.shares.push(Picture {
                id: PicId {
                    user: id,
                    kind: Kind::Live,
                },
                key: p.and_then(|p| p.live),
                label: texts::room_live_tile(&shown),
                mirror: false,
                speaking: false,
                watching: !own && p.is_some_and(|p| p.watching),
                view_mode: p.and_then(|p| p.view_mode),
                own,
            });
        }
        if camera && !camera_hidden {
            room.cameras.push(Picture {
                id: PicId {
                    user: id,
                    kind: Kind::Camera,
                },
                key: p.and_then(|p| p.camera),
                label: shown,
                mirror: own,
                speaking: speaks,
                watching: false,
                view_mode: None,
                own,
            });
        }
    }
    // Whoever went live first stays first, and on the wall, when another
    // goes live.
    let rank = |u: &Uuid| {
        live_order
            .iter()
            .position(|x| x == u)
            .unwrap_or(live_order.len())
    };
    room.shares.sort_by_key(|t| rank(&t.id.user));
    room.outside.sort_by_key(|t| rank(&t.id.user));
    room.watching_any = room.shares.iter().any(|t| t.watching);
    room.watchers = watchers(s, call, &room);
    Some(room)
}

/// Who watches each Live in `room`: the gateway's sets, and the own watch
/// as the call has it, so it does not wait for the echo (web `watchersOf`).
fn watchers(s: &State, call: &CallState, room: &Room) -> HashMap<Uuid, (Vec<Uuid>, Vec<Uuid>)> {
    let mut out = HashMap::new();
    for owner in room.occupants.iter().filter(|p| p.live).map(|p| p.id) {
        let (sets, _) = s.watchers_of(room.server, room.channel, owner);
        let (mut watching, mut not_watching): (Vec<&Person>, Vec<&Person>) = room
            .occupants
            .iter()
            .filter(|p| p.id != owner)
            .partition(|p| {
                if p.me {
                    room.here
                        && call
                            .participants
                            .iter()
                            .any(|x| x.user == owner && x.watching)
                } else {
                    sets.contains(&p.id)
                }
            });
        let by_name = |p: &&Person| (collation_key(&p.list_name()), p.id);
        watching.sort_by_cached_key(by_name);
        not_watching.sort_by_cached_key(by_name);
        let ids = |people: Vec<&Person>| people.iter().map(|p| p.id).collect();
        out.insert(owner, (ids(watching), ids(not_watching)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gelabber_call::Participant;

    #[test]
    fn joined_needs_a_running_call() {
        let mut call = CallState::default();
        assert_eq!(joined(&call), None);
        call.server = Some(Uuid::from_u128(1));
        call.channel = Some(Uuid::from_u128(2));
        assert_eq!(joined(&call), None);
        call.status = CallStatus::Connecting;
        assert!(joined(&call).is_some());
    }

    #[test]
    fn silenced_people_do_not_speak() {
        let user = Uuid::from_u128(5);
        let call = CallState {
            participants: vec![Participant {
                user,
                speaking: true,
                ..Participant::default()
            }],
            ..CallState::default()
        };
        assert!(speaking(&call, user, false, false));
        assert!(!speaking(&call, user, true, false));
        assert!(!speaking(&call, user, false, true));
        assert!(!speaking(&call, Uuid::from_u128(6), false, false));
    }

    #[test]
    fn status_lines() {
        let mut p = Person {
            id: Uuid::nil(),
            name: "Mia".into(),
            account: "Mia".into(),
            name_style: Default::default(),
            avatar: None,
            frame: None,
            me: false,
            member: true,
            in_conversation: false,
            muted: false,
            deafened: false,
            moderator_muted: false,
            moderator_deafened: false,
            moderate: false,
            speaking: true,
            live: false,
            camera: true,
            camera_hidden: false,
            seat: None,
        };
        assert_eq!(p.status(), "Spricht, Kamera an");
        p.camera_hidden = true;
        assert_eq!(p.status(), "Spricht, Kamera ausgeblendet");
        p.muted = true;
        p.live = true;
        assert_eq!(p.status(), "Stumm, Live, Kamera ausgeblendet");
    }
}
