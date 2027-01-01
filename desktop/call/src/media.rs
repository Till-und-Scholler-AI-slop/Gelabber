//! The call on the native media core: web/src/voice/session.ts (seat,
//! sounds, recovery) and mediasoupConnection.ts (device, transports,
//! producers, consumers) over gelabber-media-core.
//!
//! Ordering rules: `produce` and `consume` block until the transport's
//! CONNECT/PRODUCE requests are answered, so they run on blocking threads
//! and the answers come from the runtime; every request gets an answer (a
//! refusal once the seat is gone), or the transport's lock would stay held;
//! a consumer gets its video sink before it is resumed (`consumerReady`),
//! so its first key frame is not lost.

mod camera_preview;
mod voice;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use gelabber_client::{
    AudioQuality, Client, GatewayEvent, LiveLimit, ServerFrame, SigFrame, SigKind, VoiceRights,
};
use gelabber_i18n::call as texts;
use gelabber_media_core as core;
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::auto_watch::AutoWatch;
use crate::call_output::{CallOutput, OutputSound};
use crate::diagnostics::{Flow, Picture, PictureMeter};
use crate::left_call::{LeftCall, Place};
use crate::live_causes::LIMIT_SEND;
use crate::logic::{self, Kind};
use crate::program_volumes::{self, Wanted};
use crate::socket::{Heard, MediaError, MediaSocket, SocketEvent};
use crate::{
    CallSettings, CallState, CallStatus, Device, Devices, Frame, Inner, LiveApp, LiveSeat,
    LiveSound, MicStatus, MicTestPhase, Participant, Sound, VideoKey, VideoRequest,
};

pub(crate) use camera_preview::set as preview_camera;
pub(crate) use voice::{EngineMicrophone, opus_decoder};

/// What a sink gets until a tile says how large it draws.
const DEFAULT_REQUEST: VideoRequest = VideoRequest {
    width: 1280,
    height: 720,
    fps: 0,
};
/// What a released key's sink gets: next to nothing, until a tile asks.
pub(crate) const RELEASED: VideoRequest = VideoRequest {
    width: 2,
    height: 2,
    fps: 1,
};
/// How often a Live's capture is asked whether it still runs.
const SCREEN_POLL: Duration = Duration::from_millis(1000);
/// Between two steps of the Lives' fade while someone speaks.
const DUCKING_STEP: Duration = Duration::from_millis(10);
/// How often a camera's background effect is asked how it fares.
const BACKGROUND_POLL: Duration = Duration::from_millis(250);
/// How often an open desktop picker is asked for an answer.
const PICKER_POLL: Duration = Duration::from_millis(250);
const FIRST_PICTURE: Duration = Duration::from_secs(5);
const FIRST_PICTURE_POLL: Duration = Duration::from_millis(50);
/// `consumerReady` and `consumerFailed` requests open at once: the socket and
/// the media server refuse more than 64 of all kinds.
const CONSUMER_REQUESTS: usize = 32;
/// How often the quality bars are measured, on a speaking poll.
const QUALITY_PERIOD: Duration = Duration::from_millis(crate::diagnostics::INTERVAL_MS);

#[derive(Default)]
pub(crate) struct Media {
    /// Made on the first join that needs it; a failure is not kept, so a
    /// later join tries again (a sound server started meanwhile, GEL-505).
    engine: Mutex<Option<core::Engine>>,
    /// Held while an engine is made, so two threads make no two engines;
    /// `engine` itself is only held for a look.
    making: Mutex<()>,
    session: Mutex<Option<Arc<Session>>>,
    /// The call left last, whose Lives a rejoin watches again (GEL-222).
    left: Mutex<Option<LeftCall>>,
    /// AV1 decodes smoothly here; asked once (it scans GStreamer).
    av1_decoding: OnceLock<bool>,
    hardware: OnceLock<logic::HardwareVideo>,
    preview: camera_preview::Preview,
    /// Who has the microphone run without a call.
    monitoring: Mutex<HashSet<MonitorUser>>,
}

/// See [`monitor`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MonitorUser {
    Test,
    Recording,
}

/// Has the microphone run for `user` with `options`, or no longer. It stops
/// once nobody wants it: ending the test late does not cut off a recording
/// that began meanwhile.
fn monitor(
    media: &Media,
    engine: &core::Engine,
    user: MonitorUser,
    options: Option<&Value>,
) -> Result<(), core::Error> {
    let mut monitoring = media.monitoring.lock();
    if options.is_some() {
        engine.monitor_audio(options)?;
        monitoring.insert(user);
    } else {
        monitoring.remove(&user);
        if monitoring.is_empty() {
            engine.monitor_audio(None)?;
        }
    }
    Ok(())
}

impl Media {
    /// The engine, made on first use: blocking, so off the UI thread.
    fn engine(&self) -> Result<core::Engine, core::Error> {
        self.engine_made_by(|| {
            core::Engine::new(if crate::fake_media() {
                core::Audio::Dummy
            } else {
                core::Audio::Default
            })
        })
    }

    /// [`Self::engine`], made by `make` when there is none yet.
    fn engine_made_by(
        &self,
        make: impl FnOnce() -> Result<core::Engine, core::Error>,
    ) -> Result<core::Engine, core::Error> {
        let _making = self.making.lock();
        if let Some(engine) = self.engine.lock().clone() {
            return Ok(engine);
        }
        let made = make()?;
        *self.engine.lock() = Some(made.clone());
        Ok(made)
    }

    fn codecs(&self) -> (bool, logic::HardwareVideo) {
        let codecs = || core::video_codecs().unwrap_or(Value::Null);
        let mut probed = None;
        let av1 = *self.av1_decoding.get_or_init(|| {
            let c = probed.get_or_insert_with(codecs);
            c["av1"]["hardwareDecoder"] == true
        });
        let hardware = *self.hardware.get_or_init(|| {
            let c = probed.get_or_insert_with(codecs);
            logic::HardwareVideo::from_codecs(c)
        });
        (av1, hardware)
    }

    fn current(&self) -> Option<Arc<Session>> {
        self.session.lock().clone()
    }

    /// The output of the call that runs. Not of one that ends: the sound for
    /// leaving plays after it.
    pub(crate) fn call_output(&self) -> Option<Arc<dyn CallOutput>> {
        self.current()?;
        let engine = self.engine.lock().clone()?;
        Some(Arc::new(EngineOutput(engine)))
    }

    /// The app goes away in a call: leave like the web's page unload.
    pub(crate) fn shutdown(&self, client: &Client) {
        if let Some(session) = self.session.lock().take() {
            session.stop();
            client.voice_leave();
        }
    }
}

struct EngineOutput(core::Engine);

impl CallOutput for EngineOutput {
    fn play(&self, samples: &[f32], rate: u32) -> Option<Box<dyn OutputSound>> {
        match core::OutputSound::play(&self.0, samples, rate) {
            Ok(sound) => Some(Box::new(sound)),
            Err(error) => {
                tracing::debug!(%error, "a sound does not play in the call's output");
                None
            }
        }
    }
}

impl OutputSound for core::OutputSound {
    fn position(&self) -> u64 {
        self.position()
    }
}

fn me(client: &Client) -> Option<Uuid> {
    client.with_state(|s| s.me().map(|u| u.id))
}

fn spawn(inner: &Inner, work: impl Future<Output = ()> + Send + 'static) {
    inner.runtime().spawn(work);
}

async fn blocking<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(job).await.ok()
}

// ------------------------------------------------------------- commands

pub(crate) fn join(
    inner: &Arc<Inner>,
    server: Uuid,
    channel: Uuid,
    mute: bool,
    kept: Option<(bool, bool)>,
    take_over: bool,
    ring: bool,
) {
    let client = inner.client().clone();
    let Some(me) = me(&client) else { return };
    let previous = inner.media.session.lock().take();
    inner.client().set_voice_speaking(false);
    // The AFK channel's mute ends with it (GEL-198): the own choice is back.
    let from_afk = inner.in_afk_channel();
    let (current, same, moderated) = inner.read(|s| {
        let muted = if from_afk {
            s.pre_deafen_muted
        } else {
            s.muted
        };
        (
            s.channel
                .is_some()
                .then_some((muted, s.deafened, s.pre_deafen_muted)),
            s.server == Some(server) && s.channel == Some(channel),
            // A moderator's mute and deafen hold in the whole server
            // (GEL-145); the join's echo says them again.
            if s.channel.is_some() && s.server == Some(server) {
                (s.moderator_muted, s.moderator_deafened)
            } else {
                (false, false)
            },
        )
    });
    let kept = kept.unwrap_or_else(|| {
        let settings = inner.settings();
        (settings.join_muted, settings.join_deafened)
    });
    // A server not loaded yet allows everything, as joining it does; the
    // call follows its rights once it is (`Call::follow_rights`).
    let rights = inner.rights_in(server, channel).unwrap_or(VoiceRights::ALL);
    let (muted, deafened, pre_deafen_muted) = logic::join_flags(current, kept, mute, rights.speak);
    if let Some(previous) = previous {
        previous.stop();
    }
    let (sign_in, watching) = client.with_state(|s| {
        let place = Place {
            sign_in: s.epoch(),
            server,
            channel,
        };
        let since = |owner| s.live_since(server, channel, owner);
        let left = inner.media.left.lock();
        let watching = left.as_ref().map(|left| left.watched(place, since));
        (place.sign_in, watching.unwrap_or_default())
    });
    inner.drop_frames();
    inner.set_sounds_deafened(deafened);
    if !same {
        inner.place_voices(&[], &HashMap::new());
        inner.diagnostics().clear();
    }
    inner.write(|s| {
        *s = CallState {
            status: CallStatus::Connecting,
            server: Some(server),
            channel: Some(channel),
            rights,
            live_seat: logic::seat_for_live(inner.may_go_live(server)),
            audio_quality: inner.audio_quality_of(server, channel).unwrap_or_default(),
            muted,
            deafened,
            pre_deafen_muted,
            moderator_muted: moderated.0,
            moderator_deafened: moderated.1,
            ..s.without_call()
        }
    });
    // The gateway seat first, in socket order before any media work. One
    // who may not speak sits there muted (GEL-84).
    client.voice_join_flags(
        server,
        channel,
        Some((pre_deafen_muted || !rights.speak, deafened)),
        take_over,
        ring,
    );
    let session = Arc::new(Session {
        call: Arc::downgrade(inner),
        server,
        channel,
        me,
        sign_in,
        fake: crate::fake_media(),
        fake_silent: crate::fake_silent_mic(),
        fake_screen: crate::fake_screen(),
        st: Mutex::new(St {
            awaiting_join: true,
            sound_on_join: !same,
            mic_epoch: Uuid::new_v4(),
            watching,
            ..St::default()
        }),
        stopped: AtomicBool::new(false),
        gating: Mutex::new(()),
        switching: tokio::sync::Mutex::new(()),
        seats: AtomicU64::new(0),
        ducking: Mutex::default(),
    });
    *inner.media.session.lock() = Some(session.clone());
    session.publish_participants();
    spawn(inner, async move { session.start().await });
}

pub(crate) fn leave(inner: &Arc<Inner>) {
    end(inner, true);
}

/// Ends the call as "Verlassen" does; `leave_seat` lets the gateway seat
/// go too, which a move to another device (GEL-304) did already.
pub(crate) fn end(inner: &Arc<Inner>, leave_seat: bool) {
    let Some(session) = inner.media.session.lock().take() else {
        return;
    };
    let had_joined = !session.st.lock().awaiting_join;
    let deafened = inner.read(|s| s.deafened);
    inner.stop_sounds();
    if had_joined && !deafened {
        inner.play(Sound::LeaveSelf, None);
    }
    inner.set_sounds_deafened(false);
    session.stop();
    if leave_seat {
        inner.client().voice_leave();
    }
    inner.drop_frames();
    inner.place_voices(&[], &HashMap::new());
    inner.write(|s| {
        *s = s.without_call();
    });
}

/// Kicked or banned: the client let the gateway seat go, so the call goes
/// too; the client's notice says why.
fn end_taken(inner: &Arc<Inner>, session: &Arc<Session>) {
    let current = inner
        .media
        .current()
        .is_some_and(|s| Arc::ptr_eq(&s, session));
    if current {
        leave(inner);
        sync_push_to_talk(inner);
    }
}

/// The push-to-talk gate as the call now stands (off outside a call), as
/// `Call::leave` sets it.
fn sync_push_to_talk(inner: &Arc<Inner>) {
    crate::Call {
        inner: inner.clone(),
    }
    .sync_push_to_talk();
}

pub(crate) fn set_muted(inner: &Arc<Inner>, muted: bool) {
    let Some(session) = inner.media.current() else {
        return;
    };
    let Some((muted, deafened)) =
        inner.read(|s| logic::mute_change(s.muted, s.deafened, muted, s.rights.speak))
    else {
        return;
    };
    inner.write(|s| {
        if !deafened {
            s.pre_deafen_muted = muted;
        }
        s.muted = muted;
        s.deafened = deafened;
    });
    inner.set_sounds_deafened(deafened);
    inner.play(if muted { Sound::Mute } else { Sound::Unmute }, None);
    inner.client().set_voice_muted(muted);
    apply_local_audio(inner);
    session.publish_participants();
}

pub(crate) fn set_deafened(inner: &Arc<Inner>, deafened: bool) {
    let Some(session) = inner.media.current() else {
        return;
    };
    if inner.read(|s| s.deafened) == deafened {
        return;
    }
    inner.write(|s| {
        if deafened && s.rights.speak {
            s.pre_deafen_muted = s.muted;
        }
        s.muted = deafened || s.pre_deafen_muted || !s.rights.speak;
        s.deafened = deafened;
    });
    inner.set_sounds_deafened(deafened);
    inner.play(
        if deafened {
            Sound::Deafen
        } else {
            Sound::Undeafen
        },
        None,
    );
    inner.client().set_voice_deafened(deafened);
    apply_local_audio(inner);
    session.publish_participants();
}

/// The microphone test muted the call, or gave its mute back (GEL-170).
pub(crate) fn own_mute_changed(inner: &Inner) {
    let Some(session) = inner.media.current() else {
        return;
    };
    apply_local_audio(inner);
    session.publish_participants();
}

/// Microphone on or off as mute, deafen and push-to-talk say
/// (`applyLocalAudio`), and every playback volume.
pub(crate) fn apply_local_audio(inner: &Inner) {
    if let Some(session) = inner.media.current() {
        session.apply_local_audio();
        session.apply_volumes();
    }
}

pub(crate) fn follow_hidden_cameras(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        session.follow_hidden_cameras();
    }
}

pub(crate) fn apply_volumes(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        session.apply_volumes();
    }
}

/// Whether the gateway is still saying who is in the room.
pub(crate) fn awaiting_join(inner: &Inner) -> bool {
    inner
        .media
        .current()
        .is_some_and(|session| session.st.lock().awaiting_join)
}

pub(crate) fn apply_places(inner: &Inner) {
    if let Some(session) = inner.media.current() {
        session.apply_places();
    }
}

/// The volume the core plays `user`'s voice at, once it is received.
pub(crate) fn voice_volume(inner: &Arc<Inner>, user: Uuid) -> Option<f64> {
    let seat = inner.media.current()?.seat()?;
    let consumers = seat.consumers.lock();
    consumers
        .values()
        .find(|r| r.k == Kind::A && r.owner == user)
        .and_then(|r| r.played)
}

pub(crate) fn set_camera(inner: &Arc<Inner>, on: bool) {
    let Some(session) = inner.media.current() else {
        return;
    };
    if on == inner.read(|s| s.camera) {
        return;
    }
    if on {
        inner.write(|s| s.camera = true);
        let opened = camera_preview::take(inner);
        spawn(inner, async move { session.start_camera(opened).await });
    } else {
        spawn(inner, async move { session.stop_video(Kind::V).await });
    }
}

/// The call after its server's rights changed (GEL-84), `settings` being
/// what it followed before. A microphone or camera taken away stops here;
/// the server cuts the seat too, and the next one goes without them. One
/// given back needs a new seat, whose ticket carries it. Voice activity
/// taken away or given back reaches the microphone's gate.
pub(crate) fn rights_changed(
    inner: &Arc<Inner>,
    before: VoiceRights,
    after: VoiceRights,
    settings: &CallSettings,
) {
    let followed = inner.settings();
    if *settings != followed {
        settings_changed(inner, settings, &followed);
    }
    let Some(session) = inner.media.current() else {
        return;
    };
    apply_local_audio(inner);
    session.publish_participants();
    if before.speak && !after.speak {
        let session = session.clone();
        spawn(inner, async move { session.drop_microphone().await });
    }
    if before.camera && !after.camera && inner.read(|s| s.camera) {
        let session = session.clone();
        spawn(inner, async move { session.stop_video(Kind::V).await });
    }
    if (after.speak && !before.speak) || (after.camera && !before.camera) {
        let generation = session.seats.load(Ordering::Acquire);
        session.schedule_rebuild(generation);
    }
}

/// The running senders at the quality the call's channel has now (GEL-158).
pub(crate) fn audio_quality_changed(inner: &Arc<Inner>) {
    if let Some(seat) = inner.media.current().and_then(|session| session.seat()) {
        spawn(inner, async move { seat.apply_parameters().await });
    }
}

/// The call after a moderator's mute or deafen of this account changed
/// (GEL-145), `before` and `after` as (muted, deafened). A mute closes the
/// microphone and takes it off the seat, a deafen silences every voice as
/// the media server stops sending them. Lifted, a new seat's ticket
/// carries the right again, as in [`rights_changed`]. The server renews
/// the seat on each change too: those revocations do not count towards
/// giving up the call.
pub(crate) fn moderation_changed(inner: &Arc<Inner>, before: (bool, bool), after: (bool, bool)) {
    let Some(session) = inner.media.current() else {
        return;
    };
    session.st.lock().revocations.clear();
    apply_local_audio(inner);
    session.publish_participants();
    if after.0 && !before.0 {
        let session = session.clone();
        spawn(inner, async move { session.drop_microphone().await });
    }
    if (before.0 && !after.0) || (before.1 && !after.1) {
        let generation = session.seats.load(Ordering::Acquire);
        session.schedule_rebuild(generation);
    }
}

/// A new seat, with a ticket for what the account may do now (GEL-234).
pub(crate) fn renew_seat(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        session.schedule_rebuild(session.seats.load(Ordering::Acquire));
    }
}

pub(crate) fn start_live(inner: &Arc<Inner>, with_audio: bool) {
    let Some(session) = inner.media.current() else {
        return;
    };
    if inner.read(|s| s.live) {
        return;
    }
    inner.write(|s| s.live = true);
    spawn(inner, async move { session.start_screen(with_audio).await });
}

pub(crate) fn switch_live_source(inner: &Arc<Inner>) {
    let Some(session) = inner.media.current() else {
        return;
    };
    spawn(inner, async move { session.switch_screen().await });
}

pub(crate) fn live_app_chosen(inner: &Arc<Inner>) {
    let Some(session) = inner.media.current() else {
        return;
    };
    let wanted = inner.settings().share_source_audio;
    spawn(inner, async move {
        session.apply_source_audio_choice(wanted, false).await;
    });
}

pub(crate) fn stop_live(inner: &Arc<Inner>) {
    let Some(session) = inner.media.current() else {
        return;
    };
    spawn(inner, async move { session.stop_video(Kind::S).await });
}

pub(crate) fn watch(inner: &Arc<Inner>, user: Uuid, on: bool) {
    let Some(session) = inner.media.current() else {
        return;
    };
    session.set_watch(inner, user, on);
}

impl Session {
    /// Watches `user`'s Live or stops; the media server and the gateway
    /// hear of it.
    fn set_watch(&self, inner: &Arc<Inner>, user: Uuid, on: bool) {
        if user == self.me {
            return;
        }
        {
            let mut st = self.st.lock();
            st.watched_away.remove(&user);
            let changed = if on {
                st.watching.insert(user)
            } else {
                st.watching.remove(&user)
            };
            if !changed {
                return;
            }
            if !on {
                st.auto_watch.released(user);
            }
            // Queued under the lock, so the requests keep the order of the
            // changes; without a seat the next one sends what is watched.
            if let Some(seat) = &st.seat {
                seat.queue_watch(user, on);
            }
            // The gateway tells the room who watches; queued in the same order.
            inner.client().voice_watch(user, on);
        }
        if !on {
            // Off drops the stream and its sound at once.
            self.drop_received(user, &[Kind::S, Kind::Sa]);
            inner.drop_frame(VideoKey::live(user));
        }
        self.publish_participants();
    }

    /// A Live starts in the call: watched without a click where the user
    /// chose so (GEL-222).
    fn watch_new_live(&self, inner: &Arc<Inner>, owner: Uuid) {
        let takes = {
            let mut st = self.st.lock();
            !st.watching.contains(&owner) && st.auto_watch.takes(owner, Instant::now())
        };
        if takes {
            self.set_watch(inner, owner, true);
        }
    }

    /// GEL-454: a Live is watched only after "Zuschauen" for that Live.
    /// When it ends, its watch ends as if the viewer had stopped watching,
    /// and the owner's next Live asks again. The media server and the
    /// gateway keep a watch across Lives, so both hear of it.
    fn end_watch(&self, owner: Uuid) {
        let watched = {
            let mut st = self.st.lock();
            st.watched_away.remove(&owner);
            st.watching.contains(&owner)
        };
        if let Some(inner) = self.inner().filter(|_| watched && self.live()) {
            self.set_watch(&inner, owner, false);
        }
        if let Some(inner) = self.inner().filter(|_| self.live()) {
            inner.write(|s| s.live_causes.live_ended(owner));
        }
    }

    /// The Live's picture stopped arriving. After its owner left the room,
    /// so did the Live: a seat that comes back would have kept it.
    fn live_media_ended(&self, owner: Uuid) {
        if self.st.lock().watched_away.contains(&owner) {
            self.end_watch(owner);
        }
    }

    /// Whether `owner`'s Live picture still arrives on the media seat. A
    /// seat that closed is taken from the session for its rebuild.
    fn live_arriving(&self, owner: Uuid) -> bool {
        self.seat().is_some_and(|seat| {
            seat.consumers
                .lock()
                .values()
                .any(|r| r.owner == owner && r.k == Kind::S)
        })
    }

    /// A watched Live whose owner the room no longer announces: it ended,
    /// unless its picture still arrives (then it ends with the picture).
    fn owner_away(&self, owner: Uuid) {
        if self.live_arriving(owner) {
            self.st.lock().watched_away.insert(owner);
        } else {
            self.end_watch(owner);
        }
    }

    /// GEL-454: once a join's replay is in (it comes before the own `j`),
    /// a watched Live the room does not announce ended while this client
    /// was away: the same rule as `L`.
    fn settle_watches(&self) {
        let away: Vec<Uuid> = {
            let st = self.st.lock();
            st.watching
                .iter()
                .filter(|owner| !st.pubs.get(owner).is_some_and(|p| p.contains(&Kind::S)))
                .copied()
                .collect()
        };
        for owner in away {
            self.owner_away(owner);
        }
    }

    /// The media seat closed, and with it the pictures of owners who left
    /// the room: their Lives end here.
    fn end_watches_away(&self) {
        let away: Vec<Uuid> = self.st.lock().watched_away.iter().copied().collect();
        for owner in away {
            self.end_watch(owner);
        }
    }
}

/// Watches `user`'s Live sharp, smooth or as its owner set it (`None`), for
/// this call (GEL-32).
pub(crate) fn view_mode(inner: &Arc<Inner>, user: Uuid, sharp: Option<bool>) {
    let Some(session) = inner.media.current() else {
        return;
    };
    if user == session.me {
        return;
    }
    {
        let mut st = session.st.lock();
        let old = match sharp {
            Some(sharp) => st.view_modes.insert(user, sharp),
            None => st.view_modes.remove(&user),
        };
        if old == sharp {
            return;
        }
        // In order with the watches; without a seat the next one sends it.
        if let Some(seat) = &st.seat {
            seat.queue("viewMode", json!({ "u": user, "sharp": sharp }));
        }
    }
    session.publish_participants();
}

pub(crate) fn refresh_devices(inner: &Arc<Inner>) {
    let call = Arc::downgrade(inner);
    spawn(inner, async move {
        let Some(inner) = call.upgrade() else { return };
        let listed = blocking({
            let call = call.clone();
            move || {
                let inner = call.upgrade()?;
                let engine = inner.media.engine().ok()?;
                let (_, encoders) = inner.media.codecs();
                Some(Devices {
                    encoders: Some(encoders),
                    ..list_devices(&engine)
                })
            }
        })
        .await
        .flatten();
        if let Some(mut devices) = listed {
            let settings = inner.settings();
            devices.input = Some(settings.input.clone());
            devices.output = Some(settings.output.clone());
            devices.camera = Some(settings.camera.clone());
            inner.write(|s| s.devices = devices);
        }
    });
}

fn list_devices(engine: &core::Engine) -> Devices {
    let entries = |list: &Value| -> Vec<Device> {
        list.as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|d| Device {
                        id: d["id"].as_str().unwrap_or_default().to_owned(),
                        label: d["name"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let audio = engine.audio_devices().unwrap_or(Value::Null);
    let apps = engine.audio_apps();
    let mut cameras = entries(&engine.video_devices().unwrap_or(Value::Null));
    if crate::fake_media() && cameras.is_empty() {
        cameras.push(Device {
            id: "test-pattern".into(),
            label: "Testbild".into(),
        });
    }
    Devices {
        inputs: entries(&audio["inputs"]),
        outputs: entries(&audio["outputs"]),
        cameras,
        raw_inputs: audio["rawInputs"].as_array().map(|ids| {
            let ids = ids.iter().filter_map(Value::as_str);
            ids.map(str::to_owned).collect()
        }),
        // Without PipeWire there are neither programs to list, as in the
        // web's catch, nor volumes to change.
        program_volumes: cfg!(any(windows, target_os = "linux")).then_some(apps.is_ok()),
        apps: entries(&apps.unwrap_or(Value::Null)),
        ..Devices::default()
    }
}

/// The settings that decide how the microphone opens, for before it does.
fn prepare_microphone(engine: &core::Engine, settings: &CallSettings) {
    if crate::fake_media() {
        return;
    }
    let options = json!({
        "systemEcho": settings.system_echo,
        "rawInput": settings.raw_microphone,
    });
    if let Err(e) = engine.configure_audio(&options) {
        tracing::debug!("microphone options: {e}");
    }
}

/// Whether the running microphone follows [`prepare_microphone`].
fn note_microphone(state: &mut CallState, levels: &Value) {
    let failed = |key: &str| levels[key] == "unavailable";
    state.system_echo_failed = failed("echoReference");
    state.raw_microphone_failed = failed("rawInput");
}

/// The chosen microphone, else the system's when that one
/// does not open; returns the one in use ("" the system's).
fn select_input(engine: &core::Engine, id: &str) -> Result<String, String> {
    match engine.configure_audio(&json!({ "input": id })) {
        Ok(()) => Ok(id.to_owned()),
        Err(e) if id.is_empty() => Err(e.to_string()),
        Err(e) => {
            tracing::debug!("microphone {id}: {e}");
            engine
                .configure_audio(&json!({ "input": "" }))
                .map_err(|e| e.to_string())?;
            Ok(String::new())
        }
    }
}

pub(crate) fn retry_microphone(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        spawn(inner, async move { session.retry_microphone().await });
    }
}

/// The same capture mode again: the core's `SetNoiseFilter` reloads Strong
/// after it failed and starts it afresh after it was too slow.
pub(crate) fn retry_noise_filter(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        spawn(inner, async move { session.restart_microphone().await });
    }
}

pub(crate) fn dismiss_silent_mic(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        session.st.lock().silent_mic.dismiss();
    }
}

/// How often the microphone test reads the meters.
const MIC_TEST_POLL: Duration = Duration::from_millis(80);
/// A capture that delivers no block for this long has failed.
const MIC_TEST_STALL: Duration = Duration::from_millis(2000);

/// The microphone test: the core captures and processes without
/// a call; its meters every 80 ms until the turn moves on.
pub(crate) fn start_mic_test(inner: &Arc<Inner>, turn: u64) {
    let call = Arc::downgrade(inner);
    spawn(inner, async move {
        let Some(inner) = call.upgrade() else { return };
        let settings = inner.settings();
        let fail = |inner: &Inner, text: &str| {
            inner.set_mic_test_of(turn, |t| t.phase = MicTestPhase::Error(text.into()));
        };
        let options = json!({
            "processingMode": settings.processing_mode.as_str(),
            "inputGain": settings.input_gain.clamp(0.0, 2.0),
            "gate": settings.gate_options(),
        });
        let call2 = call.clone();
        let chosen = settings.input.clone();
        let fake = crate::fake_media();
        let started = blocking(move || {
            let inner = call2.upgrade()?;
            let engine = inner.media.engine().ok()?;
            prepare_microphone(&engine, &inner.settings());
            // The chosen microphone first, as a call takes it.
            let input = if fake {
                Ok(chosen)
            } else {
                select_input(&engine, &chosen)
            };
            Some(input.and_then(|input| {
                let tape = inner.mic_tape.clone();
                let sink: core::TestSink =
                    Box::new(move |input, processed| tape.lock().add(input, processed));
                engine
                    .set_test_sink(Some(sink))
                    .and_then(|()| {
                        monitor(&inner.media, &engine, MonitorUser::Test, Some(&options))
                    })
                    .map(|()| (engine, input))
                    .map_err(|e| e.to_string())
            }))
        })
        .await
        .flatten();
        let (engine, device) = match started {
            Some(Ok(started)) => started,
            _ => return fail(&inner, texts::mic_test_failed()),
        };
        if inner.mic_test_turn() != turn {
            end_mic_test(inner, engine).await;
            return;
        }
        inner.set_mic_test_of(turn, |t| {
            t.phase = MicTestPhase::Active;
            t.device = Some(device);
        });
        drop(inner);
        let mut blocks = None;
        let mut moved = Instant::now();
        let mut silent = logic::SilentTestMic::default();
        loop {
            tokio::time::sleep(MIC_TEST_POLL).await;
            let Some(inner) = call.upgrade() else { return };
            if inner.mic_test_turn() != turn {
                return;
            }
            let reader = engine.clone();
            let levels = blocking(move || reader.audio_levels()).await;
            let Some(Ok(levels)) = levels else {
                fail(&inner, texts::mic_test_no_levels());
                return end_mic_test(inner, engine).await;
            };
            if inner.mic_tape.lock().is_full() {
                inner.finish_mic_recording();
            }
            let now = Instant::now();
            let count = levels["blocks"].as_u64();
            if count != blocks {
                blocks = count;
                moved = now;
                inner.write(|s| note_microphone(s, &levels));
                let quiet = silent.note(logic::input_db(&levels, true), now);
                inner.set_mic_test_of(turn, |t| {
                    t.silent = quiet;
                    t.input = levels["input"].as_f64().unwrap_or(0.0);
                    t.processed = levels["processed"].as_f64().unwrap_or(0.0);
                    t.clipping = levels["clipping"].as_bool().unwrap_or(false);
                    t.input_gate = logic::gate_levels(&levels);
                    t.noise_filter = logic::noise_filter_levels(&levels);
                });
            } else if now.duration_since(moved) >= MIC_TEST_STALL {
                fail(&inner, texts::mic_test_stalled());
                return end_mic_test(inner, engine).await;
            }
        }
    });
}

async fn end_mic_test(inner: Arc<Inner>, engine: core::Engine) {
    let _ = blocking(move || monitor(&inner.media, &engine, MonitorUser::Test, None)).await;
}

/// Ends the monitor; a call's own capture is not touched by it.
pub(crate) fn stop_mic_test(inner: &Arc<Inner>) {
    let call = Arc::downgrade(inner);
    spawn(inner, async move {
        let _ = blocking(move || {
            let inner = call.upgrade()?;
            let engine = inner.media.engine.lock().clone()?;
            monitor(&inner.media, &engine, MonitorUser::Test, None).ok()
        })
        .await;
    });
}

/// False when no session runs (a state set by an interface test).
pub(crate) fn simulate_media_loss(inner: &Arc<Inner>) -> bool {
    let Some(session) = inner.media.current() else {
        return false;
    };
    if let Some(seat) = session.seat() {
        seat.sock.close();
    }
    true
}

pub(crate) fn apply_request(inner: &Arc<Inner>, key: VideoKey, request: VideoRequest) {
    if key == VideoKey::CAMERA_PREVIEW {
        return camera_preview::apply_request(inner, request);
    }
    if let Some(session) = inner.media.current() {
        session.apply_request(inner, key, request);
    }
}

pub(crate) fn settings_changed(inner: &Arc<Inner>, previous: &CallSettings, next: &CallSettings) {
    let call = Arc::downgrade(inner);
    let (previous, next) = (previous.clone(), next.clone());
    spawn(inner, async move {
        let Some(inner) = call.upgrade() else { return };
        // Devices, gain and the gate are engine-wide, also outside a call.
        if previous.input != next.input
            || previous.output != next.output
            || previous.input_gain != next.input_gain
            || previous.spatial_audio != next.spatial_audio
            || previous.system_echo != next.system_echo
            || previous.raw_microphone != next.raw_microphone
            || previous.gate_options() != next.gate_options()
        {
            let mut options = json!({
                "inputGain": next.input_gain.clamp(0.0, 2.0),
                "gate": next.gate_options(),
            });
            if previous.spatial_audio != next.spatial_audio {
                options["spatial"] = next.spatial_audio.into();
            }
            if previous.system_echo != next.system_echo {
                options["systemEcho"] = next.system_echo.into();
                inner.write(|s| s.system_echo_failed = false);
            }
            if previous.raw_microphone != next.raw_microphone && !crate::fake_media() {
                options["rawInput"] = next.raw_microphone.into();
                inner.write(|s| s.raw_microphone_failed = false);
            }
            if previous.output != next.output {
                options["output"] = next.output.clone().into();
            }
            let engine = inner.media.engine.lock().clone();
            if let Some(engine) = engine {
                let input = (previous.input != next.input && !crate::fake_media())
                    .then(|| next.input.clone());
                let result = blocking(move || {
                    let selected = input.map(|id| select_input(&engine, &id));
                    (selected, engine.configure_audio(&options))
                })
                .await;
                if let Some((selected, configured)) = result {
                    if let Err(e) = configured {
                        tracing::debug!("audio devices: {e}");
                    }
                    match selected {
                        // A running capture moves along with the engine.
                        Some(Ok(input)) => inner.write(|s| {
                            if s.mic_input.is_some() {
                                s.mic_input = Some(input);
                            }
                        }),
                        Some(Err(e)) => tracing::debug!("microphone: {e}"),
                        None => {}
                    }
                }
            }
            inner.write(|s| {
                s.devices.input = Some(next.input.clone());
                s.devices.output = Some(next.output.clone());
            });
        }
        inner.write(|s| s.devices.camera = Some(next.camera.clone()));
        let camera_changed = previous.camera != next.camera
            || previous.camera_profile != next.camera_profile
            || previous.camera_background != next.camera_background;
        if camera_changed {
            camera_preview::settings_changed(&inner);
        }
        let Some(session) = inner.media.current() else {
            return;
        };
        session.apply_volumes();
        session.apply_places();
        let recapture = previous.processing_mode != next.processing_mode
            || previous.echo_cancellation != next.echo_cancellation
            || previous.noise_suppression != next.noise_suppression
            || previous.auto_gain_control != next.auto_gain_control;
        if recapture {
            session.restart_microphone().await;
        }
        if camera_changed && inner.read(|s| s.camera) {
            session.start_camera(None).await;
        }
        let limits_changed = previous.video_upload_limit != next.video_upload_limit
            || previous.economy_mode != next.economy_mode
            || previous.camera_profile != next.camera_profile
            || previous.screen_profile != next.screen_profile
            || previous.keep_text_sharp != next.keep_text_sharp;
        if limits_changed && let Some(seat) = session.seat() {
            seat.apply_parameters().await;
        }
        // Chosen by hand in the settings: it counts for a running Live, and
        // over an earlier choice for the next one. The Live menu's own choice
        // is in effect already.
        let mut chosen = false;
        if previous.source_audio_app != next.source_audio_app {
            let running = session.st.lock().screen.is_some();
            let app = LiveApp::Chosen(next.source_audio_app.clone());
            inner.write(|s| {
                let counts = running || matches!(s.live_app, LiveApp::Chosen(_));
                if counts && s.live_app != app {
                    s.live_app = app;
                    chosen = true;
                }
            });
        }
        if previous.share_source_audio != next.share_source_audio || chosen {
            session
                .apply_source_audio_choice(next.share_source_audio, false)
                .await;
        }
    });
}

pub(crate) fn on_gateway(inner: &Arc<Inner>, event: &GatewayEvent) {
    let Some(session) = inner.media.current() else {
        return;
    };
    if session.seat_taken() {
        return end_taken(inner, &session);
    }
    match event {
        GatewayEvent::Ready => session.on_ready(),
        GatewayEvent::PathDoubt => session.probe_media(),
        GatewayEvent::Frame(ServerFrame::Sig(sig)) => session.on_sig(sig),
        GatewayEvent::Frame(ServerFrame::Err { e, r, s, c }) => {
            // The reason is a code of its own, with its own sentence.
            session.on_gateway_error(r.as_deref().unwrap_or(e), *s, *c)
        }
        _ => {}
    }
}

// --------------------------------------------------------------- session

#[derive(Clone, Copy)]
struct Peer {
    since: Instant,
    muted: bool,
}

/// A capture of this client: its source and the epoch it is sent under.
#[derive(Clone)]
struct Local {
    source: core::Source,
    /// The camera's background effect, `off` for anything else.
    background: String,
    epoch: Uuid,
    height: u32,
}

/// What the person picked to share.
struct Picked {
    source: core::Source,
    height: u32,
    /// Whose window it is, where the system says so.
    app: Option<Device>,
}

/// Why no screen or window is captured.
enum NoScreen {
    /// Called off in the picker, or no longer wanted.
    Cancelled,
    /// The reason, if there is one to tell.
    Failed(String),
}

#[derive(Default)]
struct St {
    awaiting_join: bool,
    sound_on_join: bool,
    republish_on_join: bool,
    /// Awaiting the gateway's answer to `p s`.
    awaiting_screen: bool,
    peers: HashMap<Uuid, Peer>,
    /// What each person publishes, from the gateway.
    pubs: HashMap<Uuid, Vec<Kind>>,
    mic: Option<Local>,
    /// Microphones a switch replaces, per switch: still sending until the
    /// producer took the new one, so gated with it.
    replaced_mics: Vec<(u64, Local)>,
    mic_switch: u64,
    mic_epoch: Uuid,
    camera: Option<Local>,
    screen: Option<Local>,
    screen_audio: Option<Local>,
    /// The id of the application `screen_audio` captures.
    screen_audio_app: String,
    /// Bumped by every camera or Live start and stop, so a capture that
    /// answers late knows it is no longer wanted.
    camera_turn: u64,
    screen_turn: u64,
    /// Bumped by every pick of another source for the running Live.
    source_turn: u64,
    /// Bumped by every change of the Live's sound while it runs.
    sound_turn: u64,
    seat: Option<Arc<Seat>>,
    /// The media connection under way until it holds its seat.
    connecting: Option<u64>,
    /// Rebuilds of the current run of failures; a connected transport ends
    /// the run.
    attempts: u32,
    /// When the current run of failures began.
    failing_since: Option<Instant>,
    rebuilding: bool,
    /// Ends a planned rebuild's wait early: the gateway is back.
    rebuild_wake: Option<tokio::sync::oneshot::Sender<()>>,
    watching: HashSet<Uuid>,
    /// GEL-454: owners whose Live this client watches and who left the
    /// room while its picture still arrived. A seat that comes back keeps
    /// the watch; a picture that ends first ends the Live and the watch.
    watched_away: HashSet<Uuid>,
    auto_watch: AutoWatch,
    /// Who watches the own Live. Kept over a reconnect of the gateway, so
    /// whoever still watches then is no new viewer.
    viewers: logic::LiveViewers,
    /// This client's sharp (true) or smooth (false) choice per Live owner
    /// (GEL-32, `viewMode`); absent follows the owner's own setting.
    view_modes: HashMap<Uuid, bool>,
    /// Kinds announced on the gateway by this connection.
    announced: HashSet<Kind>,
    /// What the call last heard of the own Live's limit, and when (GEL-226).
    sent_limit: (Option<LiveLimit>, Option<Instant>),
    /// Per direction, the recovery under way (its token).
    recovery: HashMap<&'static str, u64>,
    recovery_token: u64,
    speaking: logic::Speaking,
    speaking_now: HashSet<Uuid>,
    /// Whether the open microphone delivers a signal, for this call.
    silent_mic: logic::SilentMic,
    mic_blocks: Option<u64>,
    /// The fake microphone's first beep.
    beep_origin: Option<Instant>,
    played: HashMap<String, u64>,
    /// Bytes received per voice and when, for fake media's levels.
    received: HashMap<String, (u64, Instant)>,
    packets: (u64, u64),
    stream_error_shown: bool,
    /// A seat was refused (`unauthorized`) and the next one runs on a new
    /// ticket.
    renewed: bool,
    /// When a working seat was revoked unasked, for the bound on rebuilds.
    revocations: Vec<Instant>,
    /// What this join learned about its way to the media server; it names
    /// the cause when the seat cannot be built again (GEL-237).
    path: logic::MediaPath,
}

impl St {
    /// What is captured for `kind` now.
    fn local(&self, kind: Kind) -> Option<&Local> {
        match kind {
            Kind::A => &self.mic,
            Kind::V => &self.camera,
            Kind::S => &self.screen,
            Kind::Sa => &self.screen_audio,
        }
        .as_ref()
    }
}

pub(crate) struct Session {
    call: Weak<Inner>,
    server: Uuid,
    channel: Uuid,
    me: Uuid,
    /// The client's `State::epoch` as it joined.
    sign_in: u64,
    fake: bool,
    /// Fake media's microphone delivers no signal (`fake_silent_mic`).
    fake_silent: bool,
    /// Fake media's test pattern stands in for the picker (`fake_screen`).
    fake_screen: bool,
    st: Mutex<St>,
    stopped: AtomicBool,
    /// Held while the microphone's track flag is decided and set.
    gating: Mutex<()>,
    /// Held while the Live's source is replaced: what a failed switch goes
    /// back to is on the wire.
    switching: tokio::sync::Mutex<()>,
    seats: AtomicU64,
    /// Locked after a seat's `consumers`.
    ducking: Mutex<Ducking>,
}

/// Marks [`St::connecting`] for one `run_seat` until it returns.
struct Connecting<'a>(&'a Session, u64);

impl<'a> Connecting<'a> {
    fn start(session: &'a Session, generation: u64) -> Self {
        session.st.lock().connecting = Some(generation);
        Self(session, generation)
    }
}

impl Drop for Connecting<'_> {
    fn drop(&mut self) {
        let mut st = self.0.st.lock();
        if st.connecting == Some(self.1) {
            st.connecting = None;
        }
    }
}

enum Leave {
    /// The server refused the seat: back to no call, with a message.
    Refused(String),
    /// The connection could not be rebuilt: offer to join again.
    Lost,
    /// The API and the media server kept disagreeing about the seat.
    SeatConflict,
}

impl Session {
    fn inner(&self) -> Option<Arc<Inner>> {
        self.call.upgrade()
    }

    fn live(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }

    fn seat(&self) -> Option<Arc<Seat>> {
        self.st.lock().seat.clone()
    }

    /// The client no longer holds this call's gateway seat, which it took
    /// before the own `j` came back (a kick or ban drops it).
    fn seat_taken(&self) -> bool {
        if self.st.lock().awaiting_join {
            return false;
        }
        let Some(inner) = self.inner() else {
            return false;
        };
        let held = inner
            .client()
            .with_state(|s| (s.voice_self.server, s.voice_self.channel));
        held != (Some(self.server), Some(self.channel))
    }

    fn engine(&self) -> Option<core::Engine> {
        self.inner()?.media.engine.lock().clone()
    }

    /// Ends the session: closes the seat and every capture.
    fn stop(&self) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        let (seat, locals) = {
            let mut st = self.st.lock();
            let mut locals: Vec<Local> = [
                st.mic.take(),
                st.camera.take(),
                st.screen.take(),
                st.screen_audio.take(),
            ]
            .into_iter()
            .flatten()
            .collect();
            locals.extend(st.replaced_mics.drain(..).map(|(_, l)| l));
            (st.seat.take(), locals)
        };
        if let Some(inner) = self.inner() {
            *inner.programs.lock() = Wanted::NOTHING;
            program_volumes::want(Wanted::NOTHING);
            inner.live_preview.ended();
            self.remember_watched(&inner);
        }
        if let Some(seat) = seat {
            seat.close(true);
        }
        // Removing a sink waits for a frame in delivery: off this thread.
        std::thread::spawn(move || {
            for local in &locals {
                let _ = local.source.set_video_sink(None);
            }
            drop(locals);
        });
    }

    fn remember_watched(&self, inner: &Inner) {
        let place = Place {
            sign_in: self.sign_in,
            server: self.server,
            channel: self.channel,
        };
        let watching = self.st.lock().watching.clone();
        let left = inner.client().with_state(|s| {
            let since = |owner| s.live_since(self.server, self.channel, owner);
            LeftCall::new(place, &watching, since)
        });
        *inner.media.left.lock() = Some(left);
    }

    async fn start(self: Arc<Self>) {
        let Some(inner) = self.inner() else { return };
        let call = self.call.clone();
        let engine = blocking(move || call.upgrade().map(|i| i.media.engine()))
            .await
            .flatten();
        let engine = match engine {
            Some(Ok(engine)) => engine,
            Some(Err(e)) => {
                tracing::warn!("media engine: {e}");
                let message = match e {
                    core::Error::NoAudioDevice => texts::no_audio_device().to_owned(),
                    e => texts::engine_failed(&e.to_string()),
                };
                self.give_up(Leave::Refused(message));
                return;
            }
            None => return,
        };
        if inner.read(|s| s.devices.inputs.is_empty() && s.devices.cameras.is_empty()) {
            refresh_devices(&inner);
        }
        // The output chosen in the settings; the microphone picks its input
        // as it starts.
        let settings = inner.settings();
        let mut options = json!({});
        if settings.spatial_audio {
            options["spatial"] = true.into();
        }
        if !self.fake && !settings.output.is_empty() {
            options["output"] = settings.output.clone().into();
        }
        let _ = blocking(move || {
            prepare_microphone(&engine, &settings);
            if options != json!({})
                && let Err(e) = engine.configure_audio(&options)
            {
                tracing::debug!("audio devices: {e}");
            }
        })
        .await;
        drop(inner);
        self.run_seat().await;
    }

    /// One media connection: ticket, socket, device, receiving, then what
    /// this client sends. Ends with the seat in place or a rebuild planned.
    async fn run_seat(self: &Arc<Self>) {
        if !self.live() {
            return;
        }
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let generation = self.seats.fetch_add(1, Ordering::AcqRel) + 1;
        let _connecting = Connecting::start(self, generation);
        self.st.lock().path.signalling = None;
        let client = inner.client().clone();
        let mints_live = inner.may_go_live(self.server);
        let ticket = match client.http().media_ticket(self.channel).await {
            Ok(ticket) => ticket,
            Err(error) => {
                let code = error.code();
                let transient = matches!(code, "network" | "timeout" | "internal" | "rate_limited");
                if code == "timeout" {
                    client.check_gateway();
                }
                if transient {
                    self.live_renewal_failed();
                    self.schedule_rebuild(generation);
                } else {
                    self.give_up(Leave::Refused(error.text().into()));
                }
                return;
            }
        };
        let (events_tx, events) = mpsc::unbounded_channel();
        let url = client.http().ws_url(&ticket.media_path);
        let sock = match MediaSocket::connect(&url, events_tx).await {
            Ok(sock) => sock,
            Err(e) => {
                tracing::debug!("media socket: {e}");
                self.st.lock().path.signalling = Some(logic::Signalling::Silent);
                self.live_renewal_failed();
                self.schedule_rebuild(generation);
                return;
            }
        };
        let ice_servers = serde_json::to_value(&ticket.ice_servers).unwrap_or(json!([]));
        let joined = sock
            .request(
                "j",
                json!({ "tk": ticket.ticket, "v": logic::MEDIA_PROTOCOL_VERSION }),
            )
            .await;
        let joined = match joined {
            Ok(joined) => {
                self.st.lock().path.signalling = Some(logic::Signalling::Answered);
                joined
            }
            Err(e) => {
                sock.close();
                self.on_media_error(generation, e.code(), logic::MediaStage::Join);
                return;
            }
        };
        let caps = joined["routerRtpCapabilities"].clone();
        let made = blocking(
            move || -> Result<(core::Device, Value, bool, bool), String> {
                let device = core::Device::new(&engine).map_err(|e| e.to_string())?;
                device.load(&caps).map_err(|e| e.to_string())?;
                let rtp = device.rtp_capabilities().map_err(|e| e.to_string())?;
                let audio = device.can_produce(core::MediaKind::Audio).unwrap_or(false);
                let video = device.can_produce(core::MediaKind::Video).unwrap_or(false);
                Ok((device, rtp, audio, video))
            },
        )
        .await;
        let Some(Ok((device, rtp, can_audio, can_video))) = made else {
            sock.close();
            self.give_up(Leave::Refused(
                logic::media_error_message("negotiation_failed").into(),
            ));
            return;
        };
        let (av1_decoding, hardware) = {
            let call = self.call.clone();
            blocking(move || call.upgrade().map(|i| i.media.codecs()))
                .await
                .flatten()
                .unwrap_or_default()
        };
        let seat = Arc::new(Seat {
            session: Arc::downgrade(self),
            generation,
            sock: sock.clone(),
            device,
            rtp: rtp.clone(),
            can_audio,
            can_video,
            hardware,
            ice_servers,
            send: tokio::sync::Mutex::new(None),
            send_tp: Mutex::new(None),
            recv: Mutex::new(None),
            pause_lock: tokio::sync::Mutex::new(()),
            watch_queue: Mutex::new(std::collections::VecDeque::new()),
            watch_lock: tokio::sync::Mutex::new(()),
            hidden_cameras: Mutex::default(),
            screen_mode_lock: tokio::sync::Mutex::new(()),
            producers: Mutex::new(HashMap::new()),
            consumers: Mutex::new(HashMap::new()),
            removed: Mutex::new(HashSet::new()),
            pending: Mutex::new(HashSet::new()),
            queued: Mutex::new(Vec::new()),
            consume_lock: tokio::sync::Mutex::new(()),
            consumer_requests: tokio::sync::Semaphore::new(CONSUMER_REQUESTS),
            codecs: Mutex::new(None),
            states: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
            heard: Mutex::default(),
            runtime: tokio::runtime::Handle::current(),
        });
        {
            let mut st = self.st.lock();
            if !self.live() || self.seats.load(Ordering::Acquire) != generation {
                drop(st);
                seat.close(true);
                return;
            }
            if let Some(old) = st.seat.replace(seat.clone()) {
                old.close(false);
            }
            st.connecting = None;
        }
        // Ahead of the receive transport, so no hidden camera arrives.
        self.follow_hidden_cameras();
        tokio::spawn(seat.clone().pump(events));
        let capabilities = logic::receivable_capabilities(&rtp, av1_decoding);
        match sock
            .request("capabilities", json!({ "rtp": capabilities }))
            .await
        {
            Ok(answer) => seat.note_codecs(&answer["codecs"]),
            Err(e) => {
                self.on_media_error(generation, e.code(), logic::MediaStage::Building);
                return;
            }
        }
        let recv = match seat.make_transport(core::Direction::Recv).await {
            Ok(recv) => recv,
            Err(e) => {
                self.on_media_error(generation, e.code(), logic::MediaStage::Building);
                return;
            }
        };
        // Under the queue's lock, so no event is queued after the drain.
        let queued = {
            let mut queued = seat.queued.lock();
            *seat.recv.lock() = Some(recv);
            std::mem::take(&mut *queued)
        };
        for event in queued {
            seat.clone().handle_event(event);
        }
        // The seat holds: a later refusal may renew its ticket once more.
        self.st.lock().renewed = false;
        let may_go_live = mints_live && inner.may_go_live(self.server);
        inner.write(|s| {
            s.status = CallStatus::Connected;
            s.watch_supported = true;
            s.live_seat = logic::seat_for_live(may_go_live);
        });
        // Queued under the lock, as `set_watch` and `view_mode` do: a change
        // made meanwhile goes out after these (GEL-819).
        {
            let st = self.st.lock();
            for user in &st.watching {
                seat.queue_watch(*user, true);
            }
            for (user, sharp) in &st.view_modes {
                seat.queue("viewMode", json!({ "u": user, "sharp": sharp }));
            }
        }
        tokio::spawn(self.clone().ticker(generation));
        self.publish_all(&seat).await;
    }

    /// Sends every capture on a new seat: the microphone (captured on the
    /// first one), the camera, the Live and its sound.
    async fn publish_all(self: &Arc<Self>, seat: &Arc<Seat>) {
        let mic = self.st.lock().mic.clone();
        let mic = match mic {
            Some(mic) => Some(mic),
            None => self.capture_microphone().await,
        };
        if let Some(mic) = mic {
            let paused = self.inner().is_some_and(|i| i.read(CallState::mic_closed));
            self.apply_local_audio();
            match seat.publish(Kind::A, &mic, paused).await {
                Ok(()) => self.announce(Kind::A, true),
                Err(e) => return self.mic_not_sent(seat, &e),
            }
        }
        let camera = self.st.lock().camera.clone();
        if let Some(camera) = camera {
            self.send_video(seat, Kind::V, &camera).await;
        }
        let screen = self.st.lock().screen.clone();
        if let Some(screen) = screen
            && self.send_video(seat, Kind::S, &screen).await
        {
            self.send_live_sound(seat, screen.epoch).await;
        }
    }

    /// Sends a camera or Live on `seat` and announces it unless it is
    /// already; whether it went out. A capture stopped meanwhile is taken
    /// back, one the server refuses stops with a word.
    async fn send_video(self: &Arc<Self>, seat: &Arc<Seat>, kind: Kind, local: &Local) -> bool {
        match seat.publish(kind, local, false).await {
            Ok(()) => {
                let kept = self.keep_published(seat, kind, local.epoch).await;
                self.announce_once(kept, kind);
                kept
            }
            Err(e) => {
                self.video_not_sent(seat, kind, local.epoch, &e).await;
                false
            }
        }
    }

    /// The Live's sound as it is now (it may have been switched on while
    /// the picture went out), once the picture of `epoch` is on the seat.
    async fn send_live_sound(self: &Arc<Self>, seat: &Arc<Seat>, epoch: Uuid) {
        let audio = self.st.lock().screen_audio.clone();
        let Some(audio) = audio.filter(|a| a.epoch == epoch) else {
            return;
        };
        match seat.publish(Kind::Sa, &audio, false).await {
            Ok(()) => {
                let kept = self.keep_published(seat, Kind::Sa, epoch).await;
                self.announce_once(kept, Kind::Sa);
            }
            Err(e) if e.code() == "connection_closed" || seat.closed.load(Ordering::Acquire) => {}
            Err(e) => {
                tracing::warn!("Live sound: {e}");
                let current = self
                    .st
                    .lock()
                    .screen_audio
                    .as_ref()
                    .is_some_and(|a| a.epoch == epoch);
                if current {
                    self.stop_live_sound(LiveSound::Unavailable(Some(e.code().to_owned())))
                        .await;
                }
            }
        }
    }

    /// `p` for a capture that went out and is not announced yet; decided on
    /// what was announced, so overlapping starts neither skip nor repeat it.
    fn announce_once(&self, kept: bool, kind: Kind) {
        if kept && !self.st.lock().announced.contains(&kind) {
            self.announce(kind, true);
        }
    }

    /// After a publication of `kind` under `epoch` came back: whether it is
    /// still the capture wanted. One stopped meanwhile is closed here (its
    /// stop found no producer yet); one replaced meanwhile stays for the
    /// newer capture.
    async fn keep_published(&self, seat: &Seat, kind: Kind, epoch: Uuid) -> bool {
        let (now, newer) = {
            let st = self.st.lock();
            let local = st.local(kind);
            (local.is_some_and(|l| l.epoch == epoch), local.is_some())
        };
        let ours = seat
            .producers
            .lock()
            .get(&kind)
            .is_some_and(|h| h.epoch == epoch);
        match logic::published_sound(now && self.live(), newer, ours) {
            logic::PublishedSound::Announce => true,
            logic::PublishedSound::Close => {
                seat.close_source(kind).await;
                false
            }
            logic::PublishedSound::Keep => false,
        }
    }

    /// The microphone could not be sent (`commitMicSend`): a word, then a
    /// new seat. A seat that closed meanwhile has its next one send it.
    fn mic_not_sent(self: &Arc<Self>, seat: &Seat, error: &MediaError) {
        if error.code() == "connection_closed" || seat.closed.load(Ordering::Acquire) {
            return;
        }
        tracing::warn!("microphone not sent: {error}");
        if let Some(inner) = self.inner() {
            let first = !std::mem::replace(&mut self.st.lock().stream_error_shown, true);
            if first {
                inner.notify(logic::media_error_message(error.code()));
            }
        }
        self.schedule_rebuild(seat.generation);
    }

    /// A camera or Live the seat would not take: its capture stops with a
    /// word, as the web's `publish` does.
    async fn video_not_sent(
        self: &Arc<Self>,
        seat: &Seat,
        kind: Kind,
        epoch: Uuid,
        error: &MediaError,
    ) {
        if error.code() == "connection_closed" || seat.closed.load(Ordering::Acquire) {
            return;
        }
        let current = {
            let st = self.st.lock();
            let local = if kind == Kind::S {
                &st.screen
            } else {
                &st.camera
            };
            local.as_ref().is_some_and(|l| l.epoch == epoch)
        };
        if !current || !self.live() {
            return;
        }
        tracing::warn!("{kind:?} not sent: {error}");
        let Some(inner) = self.inner() else { return };
        self.stop_video(kind).await;
        inner.notify(if kind == Kind::S && error.code() == "forbidden" {
            // The server knew better than the loaded rights: the Live menu
            // offers a new seat from here on.
            inner.write(|s| s.live_seat = LiveSeat::Outdated);
            logic::live_refused(inner.may_go_live(self.server))
        } else {
            logic::media_error_message(error.code())
        });
    }

    fn microphone_options(&self) -> Value {
        let settings = self.inner().map(|i| i.settings()).unwrap_or_default();
        logic::microphone_options(
            settings.processing_mode,
            settings.echo_cancellation,
            settings.noise_suppression,
            settings.auto_gain_control,
            settings.input_gain,
            settings.gate_options(),
        )
    }

    /// Captures the microphone; without one the call goes on listening
    /// (`reportJoinMicFailure`): the bar says so and offers to retry.
    async fn capture_microphone(self: &Arc<Self>) -> Option<Local> {
        let (source, input) = match self.open_microphone().await? {
            Ok(opened) => opened,
            Err(e) => {
                tracing::warn!("microphone: {e}");
                if self.live()
                    && let Some(inner) = self.inner()
                {
                    let (status, words) = if logic::mic_refused(&e) {
                        (MicStatus::Denied, texts::mic_denied())
                    } else {
                        (MicStatus::Unavailable, texts::mic_not_found())
                    };
                    // Another try that ends as the last one says nothing new.
                    if inner.read(|s| s.mic != status) {
                        inner.write(|s| s.mic = status);
                        inner.notify(words);
                    }
                }
                return None;
            }
        };
        let mut st = self.st.lock();
        if !self.live() {
            return None;
        }
        let local = Local {
            background: "off".into(),
            source,
            epoch: st.mic_epoch,
            height: 0,
        };
        st.mic = Some(local.clone());
        drop(st);
        if let Some(inner) = self.inner() {
            inner.write(|s| {
                s.mic = MicStatus::Live;
                s.mic_input = Some(input);
            });
        }
        Some(local)
    }

    /// The chosen input (else the system's), then the capture on it; the
    /// source and the input it runs on.
    async fn open_microphone(&self) -> Option<Result<(core::Source, String), String>> {
        // One who may not speak listens: no microphone is captured (GEL-84),
        // nor while a moderator mutes the account (GEL-145).
        if !self.inner()?.read(|s| s.rights.speak && !s.moderator_muted) {
            return None;
        }
        let engine = self.engine()?;
        let options = self.microphone_options();
        let chosen = self.inner().map(|i| i.settings().input).unwrap_or_default();
        let fake = self.fake;
        blocking(move || {
            // Fake media's dummy audio has no devices to pick.
            let input = if fake {
                chosen
            } else {
                select_input(&engine, &chosen)?
            };
            core::Source::microphone(&engine, &options)
                .map(|source| (source, input))
                .map_err(|e| e.to_string())
        })
        .await
    }

    /// The microphone taken away (GEL-84): the others hear of it, its
    /// producer and its capture end.
    async fn drop_microphone(self: &Arc<Self>) {
        let (locals, announced) = {
            let mut st = self.st.lock();
            let mut locals: Vec<Local> = st.mic.take().into_iter().collect();
            locals.extend(st.replaced_mics.drain(..).map(|(_, l)| l));
            (locals, st.announced.contains(&Kind::A))
        };
        if announced {
            self.announce(Kind::A, false);
        }
        if let Some(inner) = self.inner() {
            inner.write(|s| {
                s.mic_input = None;
                s.input_gate = None;
                s.noise_filter = None;
                s.mic_silent = false;
            });
        }
        if let Some(seat) = self.seat() {
            seat.close_source(Kind::A).await;
        }
        let _ = blocking(move || drop(locals)).await;
    }

    /// `retryMicrophone`: capture again and send it on the seat there is.
    async fn retry_microphone(self: &Arc<Self>) {
        if self.st.lock().mic.is_some() {
            return;
        }
        let Some(mic) = self.capture_microphone().await else {
            return;
        };
        self.apply_local_audio();
        if let Some(seat) = self.seat() {
            let paused = self.inner().is_some_and(|i| i.read(CallState::mic_closed));
            match seat.publish(Kind::A, &mic, paused).await {
                Ok(()) => self.announce(Kind::A, true),
                Err(e) => self.mic_not_sent(&seat, &e),
            }
        }
    }

    /// The microphone again with new processing; the producer keeps its id.
    async fn restart_microphone(self: &Arc<Self>) {
        let (source, input) = match self.open_microphone().await {
            Some(Ok(opened)) => opened,
            Some(Err(e)) => {
                tracing::warn!("microphone switch: {e}");
                // The old capture keeps sending; without one this is a retry.
                if let Some(inner) = self.inner()
                    && self.live()
                {
                    if self.st.lock().mic.is_some() {
                        inner.notify(texts::mic_switch_failed());
                    } else {
                        let denied = logic::mic_refused(&e);
                        inner.write(|s| {
                            s.mic = if denied {
                                MicStatus::Denied
                            } else {
                                MicStatus::Unavailable
                            };
                        });
                    }
                }
                return;
            }
            None => return,
        };
        let (local, switch) = {
            let mut st = self.st.lock();
            if !self.live() {
                drop(st);
                std::thread::spawn(move || drop(source));
                return;
            }
            let epoch = st.mic_epoch;
            let local = Local {
                background: "off".into(),
                source,
                epoch,
                height: 0,
            };
            st.mic_switch += 1;
            let switch = st.mic_switch;
            if let Some(previous) = st.mic.replace(local.clone()) {
                st.replaced_mics.push((switch, previous));
            }
            (local, switch)
        };
        if let Some(inner) = self.inner() {
            inner.write(|s| {
                s.mic = MicStatus::Live;
                s.mic_input = Some(input);
            });
        }
        self.apply_local_audio();
        if let Some(seat) = self.seat() {
            let paused = self.inner().is_some_and(|i| i.read(CallState::mic_closed));
            if let Err(e) = seat.publish(Kind::A, &local, paused).await {
                self.mic_not_sent(&seat, &e);
            }
        }
        // The producer sends the new one now (or none): the old one goes.
        let replaced: Vec<Local> = {
            let mut st = self.st.lock();
            let (done, kept) = std::mem::take(&mut st.replaced_mics)
                .into_iter()
                .partition(|(s, _)| *s == switch);
            st.replaced_mics = kept;
            done.into_iter().map(|(_, l)| l).collect()
        };
        if !replaced.is_empty() {
            std::thread::spawn(move || drop(replaced));
        }
    }

    /// `opened`: the capture the preview ran, in place of a new one.
    async fn start_camera(self: &Arc<Self>, opened: Option<core::Source>) {
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let settings = inner.settings();
        let size = logic::capture_size(false, &settings.camera_profile);
        let turn = {
            let mut st = self.st.lock();
            st.camera_turn += 1;
            st.camera_turn
        };
        let fake = self.fake;
        let background = settings.camera_background.clone();
        // Others see no more of a room that is to be hidden while the new
        // capture starts.
        if let Some(running) = &self.st.lock().camera
            && running.background != background
        {
            let _ = running.source.set_enabled(false);
        }
        let device = settings.camera.clone();
        let open = || {
            let (engine, device) = (engine.clone(), device.clone());
            let background = background.clone();
            blocking(move || capture_camera(&engine, &device, &background, size, fake))
        };
        let mut captured = match opened {
            Some(source) => Some(Ok(source)),
            None => open().await,
        };
        // A running camera may hold the device (V4L2 opens it once): it lets
        // go, and the new capture is tried once more.
        let mut released = None;
        if !matches!(captured, Some(Ok(_))) && self.st.lock().camera_turn == turn {
            if let Some(Err(e)) = &captured {
                tracing::debug!("camera beside the running one: {e}");
            }
            released = self.release_camera().await;
            if released.is_some() {
                if self.st.lock().camera_turn != turn {
                    return;
                }
                captured = open().await;
            }
        }
        let source = match captured {
            Some(Ok(source)) => source,
            other => {
                if let Some(Err(e)) = other {
                    tracing::warn!("camera: {e}");
                }
                if self.st.lock().camera_turn == turn {
                    // Nothing is captured any more: nothing may be sent.
                    inner.write(|s| s.camera = false);
                    if let Some(seat) = self.seat() {
                        seat.close_source(Kind::V).await;
                    }
                    // Whichever start let the running camera go, its `p v`
                    // is taken back here; a seat rebuild forgets what was
                    // announced, while the gateway keeps it.
                    if released.is_some() || self.st.lock().announced.contains(&Kind::V) {
                        self.announce(Kind::V, false);
                        inner.play(Sound::CameraOff, Some(false));
                    }
                    inner.drop_frame(VideoKey::camera(self.me));
                    self.publish_participants();
                    inner.notify(texts::camera_unavailable());
                }
                return;
            }
        };
        let replacing = {
            let mut st = self.st.lock();
            if st.camera_turn != turn || !self.live() {
                drop(st);
                std::thread::spawn(move || drop(source));
                return;
            }
            let epoch = st
                .camera
                .as_ref()
                .map(|c| c.epoch)
                .or(released)
                .unwrap_or_else(Uuid::new_v4);
            let local = Local {
                source: source.clone(),
                background: background.clone(),
                epoch,
                height: size.height,
            };
            st.camera.replace(local).is_some() || released.is_some()
        };
        self.preview(Kind::V, &source);
        if background != "off" {
            tokio::spawn(self.clone().watch_background(turn));
        }
        if !replacing {
            inner.play(Sound::CameraOn, None);
        }
        self.publish_participants();
        let local = self.st.lock().camera.clone();
        if let (Some(seat), Some(local)) = (self.seat(), local) {
            self.send_video(&seat, Kind::V, &local).await;
        }
    }

    /// Lets the camera's capture go with its producer, its `p v` kept, so
    /// a new capture can open the device; the epoch it ran under.
    async fn release_camera(self: &Arc<Self>) -> Option<Uuid> {
        let local = self.st.lock().camera.take()?;
        if let Some(seat) = self.seat() {
            seat.close_source(Kind::V).await;
        }
        let epoch = local.epoch;
        let _ = blocking(move || {
            let _ = local.source.set_video_sink(None);
            drop(local);
        })
        .await;
        Some(epoch)
    }

    /// Turns the camera off when its background effect ended: it failed or
    /// is too slow, and delivers no more pictures. The interface says so.
    async fn watch_background(self: Arc<Self>, turn: u64) {
        loop {
            tokio::time::sleep(BACKGROUND_POLL).await;
            let camera = {
                let st = self.st.lock();
                if st.camera_turn != turn || !self.live() {
                    return;
                }
                st.camera.clone()
            };
            let (Some(camera), Some(inner)) = (camera, self.inner()) else {
                return;
            };
            if let Some(problem) = background_fares(&inner, &camera.source, &camera.background) {
                *inner.camera_off_for.lock() = Some(problem);
                drop(camera);
                self.stop_video(Kind::V).await;
                return;
            }
        }
    }

    /// A screen or window from the desktop's picker (fake media's test
    /// pattern), running. The picker stays open until the
    /// person chose or the choice is no longer `wanted`.
    async fn pick_screen(
        &self,
        engine: &core::Engine,
        settings: &CallSettings,
        wanted: impl Fn(&St) -> bool,
    ) -> Result<Picked, NoScreen> {
        let size = logic::capture_size(true, &settings.screen_profile);
        let hint = logic::ScreenMode::from_sharp(settings.keep_text_sharp).content_hint();
        let fake_screen = self.fake_screen;
        let engine = engine.clone();
        let opened = blocking(move || {
            if fake_screen {
                return core::Source::test_pattern(&engine, size.width, size.height, size.fps);
            }
            let options = json!({
                "type": "any", "fps": size.fps, "cursor": true, "contentHint": hint,
            });
            core::Source::screen(&engine, &options)
        })
        .await;
        let source = match opened {
            Some(Ok(source)) => source,
            Some(Err(e)) => return Err(NoScreen::Failed(e.to_string())),
            None => return Err(NoScreen::Cancelled),
        };
        let mut state = source.state().unwrap_or(Value::Null);
        let mut pending = false;
        while state["state"] == "pending" {
            pending = true;
            tokio::time::sleep(PICKER_POLL).await;
            if !wanted(&self.st.lock()) {
                drop_source(source);
                return Err(NoScreen::Cancelled);
            }
            state = source.state().unwrap_or(Value::Null);
        }
        // A failure after the picker was up
        // counts as a cancel; one before it gets the message without reason.
        match state["state"].as_str() {
            Some("live") => {
                let height = state["height"].as_u64().map_or(size.height, |h| h as u32);
                let app = logic::window_app(&state["app"]);
                Ok(Picked {
                    source,
                    height,
                    app,
                })
            }
            Some("cancelled") => Err(NoScreen::Cancelled),
            Some("failed") if pending => Err(NoScreen::Cancelled),
            _ => Err(NoScreen::Failed(String::new())),
        }
    }

    /// "Quelle wechseln" (GEL-212): another screen or window in the running
    /// Live. Its epoch, producer and viewers stay, so nobody sees an end or
    /// a start. The old source runs until the new one has a picture and is
    /// sent; it stays when the picker is called off or the new one fails.
    async fn switch_screen(self: &Arc<Self>) {
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let settings = inner.settings();
        let (live, turn) = {
            let mut st = self.st.lock();
            if st.screen.is_none() {
                return;
            }
            st.source_turn += 1;
            (st.screen_turn, st.source_turn)
        };
        // Neither ended meanwhile nor overtaken by a later pick.
        let wanted =
            |st: &St| st.screen_turn == live && st.source_turn == turn && st.screen.is_some();
        let picked = self.pick_screen(&engine, &settings, wanted).await;
        let failed = || {
            if wanted(&self.st.lock()) {
                inner.notify(texts::source_switch_failed());
            }
        };
        let Picked { source, app, .. } = match picked {
            Ok(picked) => picked,
            Err(NoScreen::Cancelled) => return,
            Err(NoScreen::Failed(reason)) => {
                tracing::warn!("another source for the Live: {reason}");
                return failed();
            }
        };
        let Some(height) = first_picture(&source).await else {
            tracing::warn!("another source for the Live: no picture");
            drop_source(source);
            return failed();
        };

        let switching = self.switching.lock().await;
        let (old, new) = {
            let mut st = self.st.lock();
            if !wanted(&st) || !self.live() {
                drop(st);
                return drop_source(source);
            }
            let old = st.screen.take().expect("a wanted switch has a Live");
            let new = Local {
                source,
                height,
                ..old.clone()
            };
            st.screen = Some(new.clone());
            (old, new)
        };
        // Without a seat, the next one sends what is current then.
        if let Some(seat) = self.seat() {
            match seat.publish(Kind::S, &new, false).await {
                Ok(()) => {
                    let kept = self.keep_published(&seat, Kind::S, new.epoch).await;
                    self.announce_once(kept, Kind::S);
                }
                // The seat went: its next one sends the new source.
                Err(e)
                    if e.code() == "connection_closed" || seat.closed.load(Ordering::Acquire) => {}
                Err(e) => {
                    tracing::warn!("another source for the Live: {e}");
                    let mut st = self.st.lock();
                    if st.screen_turn == live && st.screen.is_some() {
                        st.screen = Some(old);
                        drop(st);
                        inner.notify(texts::source_switch_failed());
                    } else {
                        drop(st);
                        drop_source(old.source);
                    }
                    return drop_source(new.source);
                }
            }
        }
        drop(switching);
        if self.shows(&new.source) {
            self.preview(Kind::S, &new.source);
        }
        drop_source(old.source);
        // The new source's application, unless one was chosen by hand; sound
        // that went with the old source starts again.
        inner.write(|s| s.live_app.follow(app));
        let ended = inner.read(|s| s.live_sound == LiveSound::Ended);
        self.apply_source_audio_choice(inner.settings().share_source_audio, ended)
            .await;
    }

    /// Whether `source` is the own Live's now.
    fn shows(&self, source: &core::Source) -> bool {
        let st = self.st.lock();
        st.screen.as_ref().is_some_and(|s| s.source.same(source))
    }

    async fn start_screen(self: &Arc<Self>, with_audio: bool) {
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let settings = inner.settings();
        let turn = {
            let mut st = self.st.lock();
            st.screen_turn += 1;
            st.screen_turn
        };
        let fake = self.fake;
        let picked = self
            .pick_screen(&engine, &settings, |st| st.screen_turn == turn)
            .await;
        let Picked {
            source,
            height,
            app,
        } = match picked {
            Ok(picked) => picked,
            Err(why) => {
                if self.st.lock().screen_turn == turn {
                    inner.write(|s| s.live = false);
                    if let NoScreen::Failed(reason) = why {
                        inner.notify(logic::screen_failed(&reason));
                    }
                }
                return;
            }
        };
        inner.write(|s| s.live_app.follow(app));
        let mut sound = LiveSound::Off;
        let sound_app = inner.live_app();
        let audio = if with_audio && !fake {
            let app = json!({ "app": sound_app });
            let made = blocking(move || core::Source::app_audio(&engine, &app)).await;
            match made {
                Some(Ok(audio)) => {
                    sound = LiveSound::Sharing;
                    Some(audio)
                }
                Some(Err(e)) => {
                    tracing::warn!("Live sound: {e}");
                    sound = LiveSound::Unavailable(Some(e.to_string()).filter(|e| !e.is_empty()));
                    None
                }
                None => None,
            }
        } else {
            // The test pattern has no sound to give, like a browser picker
            // that withholds it.
            if with_audio {
                sound = LiveSound::Unavailable(None);
            }
            None
        };
        let (screen, screen_audio) = {
            let mut st = self.st.lock();
            if st.screen_turn != turn || !self.live() {
                drop(st);
                std::thread::spawn(move || drop((source, audio)));
                return;
            }
            let epoch = Uuid::new_v4();
            let screen = Local {
                background: "off".into(),
                source: source.clone(),
                epoch,
                height,
            };
            let screen_audio = audio.map(|source| Local {
                background: "off".into(),
                source,
                epoch,
                height: 0,
            });
            st.screen = Some(screen.clone());
            st.screen_audio = screen_audio.clone();
            st.screen_audio_app = sound_app.clone();
            st.awaiting_screen = true;
            (screen, screen_audio)
        };
        // One chosen while the sound opened found no Live to change.
        let overtaken = screen_audio.is_some() && inner.live_app() != sound_app;
        inner.write(|s| {
            s.live_audio = screen_audio.is_some();
            s.live_sound = sound;
        });
        inner.diagnostics().note("stream-start", "Live");
        inner.play(Sound::LiveStart, Some(false));
        self.preview(Kind::S, &source);
        self.publish_participants();
        tokio::spawn(self.clone().watch_screen(turn));
        if let Some(seat) = self.seat()
            && self.send_video(&seat, Kind::S, &screen).await
        {
            self.send_live_sound(&seat, screen.epoch).await;
        }
        if overtaken {
            self.apply_source_audio_choice(inner.settings().share_source_audio, false)
                .await;
        }
    }

    /// `applySourceAudioChoice`: during a Live, "Ton mitsenden" and the
    /// application its sound comes from take effect at once, the video
    /// untouched. `again`: a capture of the right application starts anew.
    async fn apply_source_audio_choice(self: &Arc<Self>, wanted: bool, again: bool) {
        let Some(inner) = self.inner() else { return };
        let app = inner.live_app();
        let (live, running, app_changed, turn) = {
            let mut st = self.st.lock();
            st.sound_turn += 1;
            (
                st.screen.is_some(),
                st.screen_audio.is_some(),
                st.screen_audio_app != app,
                st.sound_turn,
            )
        };
        if !live {
            return;
        }
        let (stop, start) = logic::source_audio_change(wanted, running, app_changed || again);
        if stop {
            self.stop_live_sound(LiveSound::Off).await;
        } else if !wanted {
            inner.write(|s| s.live_sound = LiveSound::Off);
        }
        if start {
            self.add_live_sound(turn).await;
        }
    }

    /// The Live's sound leaves, its video stays.
    async fn stop_live_sound(self: &Arc<Self>, status: LiveSound) {
        let Some(inner) = self.inner() else { return };
        let local = self.st.lock().screen_audio.take();
        inner.write(|s| {
            s.live_audio = false;
            s.live_sound = status;
        });
        if let Some(local) = local {
            self.announce(Kind::Sa, false);
            if let Some(seat) = self.seat() {
                seat.close_source(Kind::Sa).await;
            }
            let _ = blocking(move || drop(local)).await;
        }
        self.publish_participants();
    }

    /// The chosen application's sound joins the
    /// running Live, under its epoch.
    async fn add_live_sound(self: &Arc<Self>, turn: u64) {
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let (screen_turn, epoch) = {
            let st = self.st.lock();
            let Some(screen) = &st.screen else { return };
            (st.screen_turn, screen.epoch)
        };
        let current =
            |st: &St| st.sound_turn == turn && st.screen_turn == screen_turn && st.screen.is_some();
        // The test pattern has no sound to give, as when a Live starts.
        let app = inner.live_app();
        let made = if self.fake {
            None
        } else {
            let app = json!({ "app": app });
            blocking(move || core::Source::app_audio(&engine, &app)).await
        };
        let source = match made {
            Some(Ok(source)) => source,
            other => {
                let reason = match other {
                    Some(Err(e)) => Some(e.to_string()).filter(|e| !e.is_empty()),
                    _ => None,
                };
                if let Some(reason) = &reason {
                    tracing::warn!("Live sound: {reason}");
                }
                if current(&self.st.lock()) {
                    inner.write(|s| s.live_sound = LiveSound::Unavailable(reason));
                }
                return;
            }
        };
        let audio = {
            let mut st = self.st.lock();
            if !current(&st) || !self.live() {
                drop(st);
                std::thread::spawn(move || drop(source));
                return;
            }
            let local = Local {
                background: "off".into(),
                source,
                epoch,
                height: 0,
            };
            st.screen_audio = Some(local.clone());
            st.screen_audio_app = app;
            local
        };
        inner.write(|s| {
            s.live_audio = true;
            s.live_sound = LiveSound::Sharing;
        });
        self.publish_participants();
        // Before the Live is on the wire, `publish_all` sends both.
        let Some(seat) = self.seat() else { return };
        if !seat.producers.lock().contains_key(&Kind::S) {
            return;
        }
        match seat.publish(Kind::Sa, &audio, false).await {
            Ok(()) => {
                // Switched off while it went up: the others never hear of it.
                let (now, newer) = {
                    let st = self.st.lock();
                    (current(&st), st.screen_audio.is_some())
                };
                let ours = seat
                    .producers
                    .lock()
                    .get(&Kind::Sa)
                    .is_some_and(|h| h.epoch == epoch);
                match logic::published_sound(now, newer, ours) {
                    logic::PublishedSound::Announce => self.announce(Kind::Sa, true),
                    logic::PublishedSound::Close => seat.close_source(Kind::Sa).await,
                    logic::PublishedSound::Keep => {}
                }
            }
            // The seat went: its next one publishes the sound with the video.
            Err(e) if e.code() == "connection_closed" => {}
            Err(e) => {
                tracing::warn!("Live sound: {e}");
                if current(&self.st.lock()) {
                    self.stop_live_sound(LiveSound::Unavailable(Some(e.code().to_owned())))
                        .await;
                }
            }
        }
    }

    /// Ends the Live when its capture stops (the person ended it in the
    /// desktop, the window closed).
    async fn watch_screen(self: Arc<Self>, turn: u64) {
        let mut app = String::new();
        let mut quiet = 0;
        let mut size = Value::Null;
        loop {
            tokio::time::sleep(SCREEN_POLL).await;
            // The application may change during the Live.
            let now = self
                .inner()
                .map(|i| {
                    let saved = i.settings().source_audio_app;
                    i.read(|s| s.live_app.name(&saved).to_owned())
                })
                .unwrap_or_default();
            if now != app {
                app = now;
                quiet = 0;
            }
            let source = {
                let st = self.st.lock();
                if st.screen_turn != turn || !self.live() {
                    return;
                }
                st.screen.as_ref().map(|s| s.source.clone())
            };
            let Some(source) = source else { return };
            let state = source.state().unwrap_or(Value::Null);
            if state["state"] != "live" {
                // The end of a source that was just replaced is not the Live's.
                if !self.shows(&source) {
                    continue;
                }
                self.stop_video(Kind::S).await;
                return;
            }
            // The size sent follows the window's, known from its first
            // picture on.
            let now = json!([state["width"], state["height"]]);
            if now != size {
                size = now;
                if let Some(seat) = self.seat() {
                    seat.apply_parameters().await;
                }
            }
            // The sound can end on its own (the application quit) and come
            // back (GEL-827); the picture goes on.
            let audio = self
                .st
                .lock()
                .screen_audio
                .as_ref()
                .map(|a| a.source.clone());
            if let Some(audio) = audio
                && let Ok(state) = audio.state()
                && let Some(inner) = self.inner()
            {
                let live = state["state"].as_str().is_none_or(|st| st == "live");
                // A chosen application that plays nothing.
                let silent = logic::silent_app(&app, state["streams"].as_u64(), &mut quiet);
                inner.write(|s| {
                    if let Some(sound) = logic::polled_sound(&s.live_sound, live, silent) {
                        s.live_sound = sound;
                    }
                });
            }
        }
    }

    /// Camera or Live off: `u` first, then the producers, then the capture.
    async fn stop_video(self: &Arc<Self>, kind: Kind) {
        let Some(inner) = self.inner() else { return };
        if kind == Kind::S {
            inner.live_preview.ended();
        }
        let (locals, had) = {
            let mut st = self.st.lock();
            if kind == Kind::S {
                st.screen_turn += 1;
                st.awaiting_screen = false;
                st.viewers.clear();
                let had = st.screen.is_some();
                let locals: Vec<Local> = [st.screen.take(), st.screen_audio.take()]
                    .into_iter()
                    .flatten()
                    .collect();
                (locals, had)
            } else {
                st.camera_turn += 1;
                // A camera let go for its re-capture is still announced.
                let had = st.camera.is_some() || st.announced.contains(&Kind::V);
                (st.camera.take().into_iter().collect(), had)
            }
        };
        if kind == Kind::S {
            inner.write(|s| {
                s.live = false;
                s.live_audio = false;
                s.live_sound = LiveSound::Off;
                s.live_app = LiveApp::Saved;
                s.live_causes.live_ended(self.me);
            });
            if had {
                inner.diagnostics().note("stream-stop", "Live");
            }
        } else {
            inner.write(|s| s.camera = false);
        }
        if had {
            let kinds: &[Kind] = if kind == Kind::S {
                &[Kind::S, Kind::Sa]
            } else {
                &[Kind::V]
            };
            for k in kinds {
                self.announce(*k, false);
            }
            inner.play(
                if kind == Kind::S {
                    Sound::LiveEnd
                } else {
                    Sound::CameraOff
                },
                Some(false),
            );
        }
        inner.drop_frame(if kind == Kind::S {
            VideoKey::live(self.me)
        } else {
            VideoKey::camera(self.me)
        });
        self.publish_participants();
        if let Some(seat) = self.seat() {
            if kind == Kind::S {
                seat.close_source(Kind::Sa).await;
            }
            seat.close_source(kind).await;
        }
        let _ = blocking(move || {
            for local in &locals {
                let _ = local.source.set_video_sink(None);
            }
            drop(locals);
        })
        .await;
    }

    /// The own camera or Live as a tile, from its capture.
    fn preview(&self, kind: Kind, source: &core::Source) {
        let key = if kind == Kind::S {
            VideoKey::live(self.me)
        } else {
            VideoKey::camera(self.me)
        };
        let Some(inner) = self.inner() else { return };
        let still = (kind == Kind::S).then(|| inner.live_preview.new_source());
        let _ = source.set_video_sink_limits(self.own_limits(&inner, key));
        let flag = inner.open_sink(key);
        let _ = source.set_video_sink(Some(frame_sink(&self.call, key, flag, still)));
    }

    /// What the sink of the own camera or Live gets.
    fn own_limits(&self, inner: &Inner, key: VideoKey) -> core::VideoSinkLimits {
        let request = sink_request(inner, key);
        limits(if key == VideoKey::live(self.me) {
            inner.live_preview.with_still(request)
        } else {
            request
        })
    }

    fn apply_request(&self, inner: &Inner, key: VideoKey, request: VideoRequest) {
        let me = self.me;
        {
            // Under the lock, so that of two callers the later one's limits
            // stay.
            let st = self.st.lock();
            let local = if key == VideoKey::camera(me) {
                st.camera.as_ref()
            } else if key == VideoKey::live(me) {
                st.screen.as_ref()
            } else {
                None
            };
            if let Some(local) = local {
                let _ = local
                    .source
                    .set_video_sink_limits(self.own_limits(inner, key));
                return;
            }
        }
        if let Some(seat) = self.seat() {
            for received in seat.consumers.lock().values() {
                if received.key() == Some(key) {
                    let consumer = received.consumer.lock();
                    let _ = consumer.set_video_sink_limits(limits(request));
                }
            }
        }
    }

    /// `p`/`u` on the gateway for what this client sends.
    fn announce(&self, kind: Kind, on: bool) {
        let Some(inner) = self.inner() else { return };
        {
            let mut st = self.st.lock();
            if on {
                st.announced.insert(kind);
            } else {
                st.announced.remove(&kind);
            }
            let pubs = st.pubs.entry(self.me).or_default();
            pubs.retain(|k| *k != kind);
            if on {
                pubs.push(kind);
            }
            if kind == Kind::S {
                // Each announcement starts over without a limit.
                st.sent_limit.0 = None;
            }
            // Queued under the lock: a limit of the Live comes after it.
            inner.client().voice_publish(kind.track(), on);
        }
        self.publish_participants();
    }

    fn apply_local_audio(&self) {
        let Some(inner) = self.inner() else { return };
        self.gate_mic(&inner);
        if let Some(seat) = self.seat() {
            inner.runtime().spawn(async move { seat.sync_mic().await });
        }
    }

    /// The microphone's track on or off as mute, deafen and push-to-talk say.
    fn gate_mic(&self, inner: &Inner) {
        // Read and set as one step: push-to-talk calls this on the UI
        // thread, a replaced microphone on the runtime.
        let _gating = self.gating.lock();
        let (muted, deafened) = inner.read(|s| (s.mic_muted(), s.deafened));
        let switches = logic::mic_switches(muted, deafened, inner.gate_open());
        // A microphone being replaced may still be the one sending.
        let mics: Vec<core::Source> = {
            let st = self.st.lock();
            st.mic
                .iter()
                .chain(st.replaced_mics.iter().map(|(_, l)| l))
                .map(|l| l.source.clone())
                .collect()
        };
        for mic in &mics {
            let _ = mic.set_enabled(switches.enabled);
        }
    }

    /// The media server stops sending the cameras hidden here and sends the
    /// ones shown again (GEL-180).
    fn follow_hidden_cameras(&self) {
        let Some(inner) = self.inner() else { return };
        // The session's lock keeps two callers' changes in order.
        let st = self.st.lock();
        let Some(seat) = &st.seat else { return };
        let hidden = inner
            .volumes
            .lock()
            .iter()
            .filter(|(user, v)| v.camera_hidden && **user != self.me)
            .map(|(user, _)| *user)
            .collect();
        seat.hide_cameras(hidden);
    }

    /// Fades the Lives to where [`ducking_target`] wants them now.
    fn duck_lives(&self) {
        let Some(inner) = self.inner() else { return };
        // The task needs an `Arc`; a session that is over fades nothing.
        let Some(session) = inner.media.current().filter(|s| std::ptr::eq(&**s, self)) else {
            return;
        };
        {
            let target = ducking_target(&inner);
            let mut ducking = self.ducking.lock();
            ducking.target = target;
            if ducking.db == target || ducking.fading {
                return;
            }
            ducking.fading = true;
        }
        let session = Arc::downgrade(&session);
        spawn(&inner, async move {
            let mut stepped_at = Instant::now();
            loop {
                tokio::time::sleep(DUCKING_STEP).await;
                let Some(session) = session.upgrade() else {
                    return;
                };
                let now = Instant::now();
                if session.step_ducking(now - stepped_at) {
                    return;
                }
                stepped_at = now;
            }
        });
    }

    /// Tells what the other programs are to do now.
    fn lower_programs(&self) {
        let Some(inner) = self.inner() else { return };
        let captured = {
            let st = self.st.lock();
            let sound = st.screen_audio.as_ref();
            sound.map(|_| st.screen_audio_app.clone())
        };
        let next = programs_wanted(&inner, captured);
        let mut wanted = inner.programs.lock();
        // Under the lock: `stop`, which ends the session first, comes after.
        if self.live() && *wanted != next {
            program_volumes::want(next.clone());
            *wanted = next;
        }
    }

    /// Moves the Lives on by `elapsed`; whether they have arrived.
    fn step_ducking(&self, elapsed: Duration) -> bool {
        let seat = self.seat();
        let consumers = seat.as_ref().map(|seat| seat.consumers.lock());
        let mut ducking = self.ducking.lock();
        ducking.db = logic::duck_step(ducking.db, ducking.target, elapsed);
        for r in consumers.iter().flat_map(|c| c.values()) {
            r.duck(&ducking);
        }
        ducking.fading = ducking.db != ducking.target;
        !ducking.fading
    }

    fn apply_volumes(&self) {
        self.duck_lives();
        self.lower_programs();
        let Some(inner) = self.inner() else { return };
        let Some(seat) = self.seat() else { return };
        let deafened = inner.read(CallState::headset_closed);
        let settings = inner.settings();
        // Set and kept under one hold of `consumers`, as `set_paused` does:
        // two callers at once (the UI, the push-to-talk timer) leave what
        // the core plays and `played` the same.
        let mut consumers = seat.consumers.lock();
        for r in consumers.values_mut().filter(|r| r.kind == "audio") {
            let volume = r.volume(&inner, &settings, deafened);
            if r.consumer.lock().set_volume(volume).is_ok() {
                r.played = Some(volume);
            }
        }
    }

    fn apply_places(&self) {
        let Some(inner) = self.inner() else { return };
        let Some(seat) = self.seat() else { return };
        let settings = inner.settings();
        // One hold of `consumers`, as in `apply_volumes`: the places read
        // last are the ones the core keeps.
        let consumers = seat.consumers.lock();
        for r in consumers.values() {
            r.place(&inner, &settings);
        }
    }

    /// The room's other people, as the gateway said them.
    fn others(&self) -> Vec<Uuid> {
        let st = self.st.lock();
        st.pubs.keys().filter(|u| **u != self.me).copied().collect()
    }

    /// Drops what this client receives of `user` in `kinds`.
    fn drop_received(&self, user: Uuid, kinds: &[Kind]) {
        let Some(seat) = self.seat() else { return };
        let ids: Vec<String> = seat
            .consumers
            .lock()
            .iter()
            .filter(|(_, r)| r.owner == user && kinds.contains(&r.k))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            seat.remove_consumer(&id);
        }
    }

    // -------------------------------------------------------- gateway

    fn on_ready(self: &Arc<Self>) {
        let Some(inner) = self.inner() else { return };
        inner.stop_sounds();
        // The server lost the Live and its picture until it is announced
        // again.
        inner.live_preview.ended();
        // A media connection still being made goes on: a rebuild would
        // only take a second seat after it.
        let connecting = self.st.lock().connecting.is_some();
        let keep_media = connecting || self.seat().is_some_and(|s| s.sock.is_open());
        {
            let mut st = self.st.lock();
            st.sound_on_join = false;
            st.peers.clear();
            let mine = st.pubs.remove(&self.me);
            st.pubs.clear();
            if let Some(mine) = mine {
                st.pubs.insert(self.me, mine);
            }
            st.awaiting_join = true;
            st.republish_on_join = keep_media;
        }
        // The new seat's replay says them again.
        inner.write(|s| s.live_causes.forget_owner_limits());
        self.publish_participants();
        if keep_media {
            // What cost the gateway its socket may have taken this one too.
            self.probe_media();
        } else {
            // A rebuild that waits goes ahead now: the way back is open.
            let wake = self.st.lock().rebuild_wake.take();
            match wake {
                Some(wake) => {
                    let _ = wake.send(());
                }
                None => {
                    let generation = self.seats.load(Ordering::Acquire);
                    self.schedule_rebuild(generation);
                }
            }
        }
    }

    fn on_sig(self: &Arc<Self>, sig: &SigFrame) {
        if sig.s != self.server || sig.c != Some(self.channel) {
            return;
        }
        let Some(user) = sig.u else { return };
        let Some(inner) = self.inner() else { return };
        let mine = user == self.me;
        match sig.t {
            SigKind::J => {
                let mut confirmed = (false, false, false);
                {
                    let mut st = self.st.lock();
                    if !mine {
                        let present = st.peers.contains_key(&user) || st.pubs.contains_key(&user);
                        if !present && !st.awaiting_join {
                            drop(st);
                            inner.play(Sound::JoinOther, None);
                            st = self.st.lock();
                        }
                        st.peers.insert(
                            user,
                            Peer {
                                since: Instant::now(),
                                muted: sig.m == Some(true),
                            },
                        );
                        st.pubs.entry(user).or_default();
                        // Back before the Live's picture ended: it ran on.
                        st.watched_away.remove(&user);
                    } else if st.awaiting_join {
                        st.awaiting_join = false;
                        confirmed = (
                            std::mem::take(&mut st.sound_on_join),
                            std::mem::take(&mut st.republish_on_join),
                            true,
                        );
                    }
                }
                if confirmed.0 {
                    inner.play(Sound::JoinSelf, None);
                }
                if confirmed.2 {
                    // The room's replay came first: a watch that ended is
                    // not announced again.
                    self.settle_watches();
                    inner.keep_places(&self.others());
                }
                if confirmed.1 {
                    self.reannounce();
                } else if confirmed.2 {
                    // A new seat on the gateway holds no watches yet.
                    self.announce_watches();
                }
            }
            SigKind::L => {
                if mine {
                    return;
                }
                let (was, watched, replayed) = {
                    let mut st = self.st.lock();
                    st.peers.remove(&user);
                    let pubs = st.pubs.remove(&user);
                    if pubs.as_ref().is_some_and(|p| p.contains(&Kind::S)) {
                        st.auto_watch.owner_left(user, Instant::now());
                    }
                    (
                        pubs.is_some(),
                        st.watching.contains(&user),
                        st.awaiting_join,
                    )
                };
                // While the room is said again, the own `j` settles it.
                if !replayed {
                    inner.keep_places(&self.others());
                }
                // First: the leave's own cue replaces it, where that one
                // plays.
                self.note_viewer(&inner, user, false, false);
                if was {
                    inner.play(Sound::LeaveOther, None);
                }
                // A watched Live without its picture ended with the leave;
                // one whose picture still arrives ends with it
                // (`live_media_ended`). The gateway's leave alone is no end:
                // a seat that comes back announces the Live again.
                if watched {
                    inner.write(|s| s.live_causes.set_owner_limit(user, None));
                    self.owner_away(user);
                } else {
                    inner.write(|s| s.live_causes.live_ended(user));
                }
            }
            SigKind::M => {
                if mine {
                    return;
                }
                let muted = sig.on == Some(true);
                let sound = {
                    let mut st = self.st.lock();
                    let peer = st.peers.get(&user).copied();
                    let settled = peer.is_some_and(|p| p.since.elapsed() >= logic::PEER_SETTLE);
                    st.peers.insert(
                        user,
                        Peer {
                            since: peer.map_or_else(Instant::now, |p| p.since),
                            muted,
                        },
                    );
                    peer.is_some_and(|p| p.muted != muted) && settled
                };
                if sound {
                    inner.play(
                        if muted {
                            Sound::OtherMute
                        } else {
                            Sound::OtherUnmute
                        },
                        None,
                    );
                }
            }
            SigKind::P | SigKind::U => {
                let Some(kind) = sig.k.map(Kind::of_track) else {
                    return;
                };
                let on = sig.t == SigKind::P;
                let mut begun = false;
                let sound = {
                    let mut st = self.st.lock();
                    if on && kind == Kind::S && mine {
                        st.awaiting_screen = false;
                        if st.screen.is_some() {
                            inner.live_preview.announced(&inner, self.channel);
                        }
                    }
                    let replayed = sig.replay || st.awaiting_join;
                    let settled = st
                        .peers
                        .get(&user)
                        .is_some_and(|p| p.since.elapsed() >= logic::PEER_SETTLE);
                    let pubs = st.pubs.entry(user).or_default();
                    let had = pubs.contains(&kind);
                    pubs.retain(|k| *k != kind);
                    if on {
                        pubs.push(kind);
                    }
                    if kind == Kind::S && !mine {
                        begun = on && !had && !replayed;
                        if !on {
                            st.auto_watch.live_ended(user);
                        }
                        if on && !had && settled {
                            Some(Sound::LiveStart)
                        } else if !on && had {
                            Some(Sound::LiveEnd)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(sound) = sound {
                    inner.play(sound, Some(true));
                }
                if kind == Kind::S {
                    inner.write(|s| s.live_causes.set_owner_limit(user, None));
                }
                if begun && inner.settings().auto_watch_lives {
                    self.watch_new_live(&inner, user);
                }
                if !on && !mine {
                    match kind {
                        Kind::V => {
                            self.drop_received(user, &[Kind::V]);
                            inner.drop_frame(VideoKey::camera(user));
                        }
                        Kind::S => {
                            self.drop_received(user, &[Kind::S, Kind::Sa]);
                            inner.drop_frame(VideoKey::live(user));
                            self.end_watch(user);
                        }
                        Kind::Sa => self.drop_received(user, &[Kind::Sa]),
                        Kind::A => {}
                    }
                }
            }
            SigKind::W => {
                if !mine {
                    let watches = sig.w.iter().flatten().any(|owner| *owner == self.me);
                    self.note_viewer(&inner, user, watches, sig.replay);
                }
                return;
            }
            SigKind::Q => {
                if !mine {
                    inner.write(|s| s.live_causes.set_owner_limit(user, sig.r));
                }
                return;
            }
            _ => return,
        }
        self.publish_participants();
    }

    /// `user` starts or stops watching; only the own Live sounds, not what
    /// a reconnect repeats (`noteViewer`).
    fn note_viewer(&self, inner: &Inner, user: Uuid, watches: bool, replay: bool) {
        let silent = inner.read(|s| !s.live || s.headset_closed());
        let sound = {
            let mut st = self.st.lock();
            let quiet = replay || silent || st.awaiting_join;
            st.viewers.note(user, watches, quiet, Instant::now())
        };
        if let Some(sound) = sound {
            inner.play(sound, None);
        }
    }

    fn on_gateway_error(self: &Arc<Self>, code: &str, s: Option<Uuid>, c: Option<Uuid>) {
        if s != Some(self.server) || c != Some(self.channel) {
            return;
        }
        let Some(inner) = self.inner() else { return };
        let (awaiting_join, awaiting_screen) = {
            let st = self.st.lock();
            (st.awaiting_join, st.awaiting_screen)
        };
        if awaiting_join && logic::refuses_join(code) {
            let current = inner.media.session.lock().take();
            if let Some(current) = current {
                current.stop();
            }
            inner.client().voice_leave();
            inner.drop_frames();
            inner.write(|st| {
                *st = CallState {
                    devices: std::mem::take(&mut st.devices),
                    push_to_talk_open: st.push_to_talk_open,
                    ..CallState::default()
                }
            });
            sync_push_to_talk(&inner);
            inner.notify(gelabber_client::error_message(code));
            return;
        }
        if awaiting_screen && !awaiting_join && code == "forbidden" {
            self.st.lock().awaiting_screen = false;
            let session = self.clone();
            inner
                .runtime()
                .spawn(async move { session.stop_video(Kind::S).await });
            inner.notify(texts::live_not_allowed());
        }
    }

    /// The gateway dropped the pubs while away; the media still runs.
    fn reannounce(&self) {
        let (mic, camera, screen, audio) = {
            let st = self.st.lock();
            (
                st.mic.is_some() && st.announced.contains(&Kind::A),
                st.camera.is_some(),
                st.screen.is_some(),
                st.screen_audio.is_some(),
            )
        };
        if mic {
            self.announce(Kind::A, true);
        }
        if camera {
            self.announce(Kind::V, true);
        }
        if screen {
            self.announce(Kind::S, true);
            if audio {
                self.announce(Kind::Sa, true);
            }
        }
        self.announce_watches();
    }

    /// `w` on the gateway for every Live this client watches.
    fn announce_watches(&self) {
        let Some(inner) = self.inner() else { return };
        let mut watching: Vec<Uuid> = self.st.lock().watching.iter().copied().collect();
        watching.sort();
        for owner in watching {
            inner.client().voice_watch(owner, true);
        }
    }

    /// Who is in the room, from the gateway's roster and this session.
    fn publish_participants(&self) {
        let Some(inner) = self.inner() else { return };
        let roster: Vec<(Uuid, bool, bool)> = inner.client().with_state(|s| {
            s.voice
                .get(&self.server)
                .map(|users| {
                    users
                        .iter()
                        .filter(|(_, o)| o.channel_id == self.channel)
                        .map(|(u, o)| (*u, o.muted || o.moderator_muted, o.deafened))
                        .collect()
                })
                .unwrap_or_default()
        });
        let (own_muted, own_deafened, own_camera, own_live, own_live_audio) =
            inner.read(|s| (s.mic_muted(), s.deafened, s.camera, s.live, s.live_audio));
        let st = self.st.lock();
        let mut people: Vec<Participant> = Vec::new();
        let mut others: Vec<(Uuid, bool, bool)> =
            roster.into_iter().filter(|(u, ..)| *u != self.me).collect();
        for user in st.pubs.keys() {
            if *user != self.me && !others.iter().any(|(u, ..)| u == user) {
                others.push((*user, false, false));
            }
        }
        others.sort_by_key(|(u, ..)| *u);
        let own_pubs = st.pubs.get(&self.me);
        let has_frame_source = st.camera.is_some();
        people.push(Participant {
            user: self.me,
            me: true,
            muted: own_muted || own_deafened,
            deafened: own_deafened,
            speaking: st.speaking_now.contains(&self.me) && !own_muted && !own_deafened,
            camera: (own_camera && has_frame_source).then(|| VideoKey::camera(self.me)),
            live: (own_live && st.screen.is_some()).then(|| VideoKey::live(self.me)),
            live_audio: own_live_audio
                && own_pubs.is_some_and(|p| p.contains(&Kind::Sa) || p.contains(&Kind::S)),
            watching: false,
            view_mode: None,
            volume: 1.0,
            locally_muted: false,
            camera_hidden: false,
        });
        for (user, muted, deafened) in others {
            let pubs = st.pubs.get(&user);
            let has = |k: Kind| pubs.is_some_and(|p| p.contains(&k));
            let volume = inner.volume_of(user);
            let muted = muted || deafened || st.peers.get(&user).is_some_and(|p| p.muted);
            people.push(Participant {
                user,
                me: false,
                muted,
                deafened,
                speaking: st.speaking_now.contains(&user) && !muted && !deafened,
                camera: has(Kind::V).then(|| VideoKey::camera(user)),
                live: has(Kind::S).then(|| VideoKey::live(user)),
                live_audio: has(Kind::Sa),
                watching: st.watching.contains(&user),
                view_mode: st.view_modes.get(&user).copied(),
                volume: volume.volume as f32,
                locally_muted: volume.muted,
                camera_hidden: volume.camera_hidden,
            });
        }
        drop(st);
        inner.write(|s| s.participants = people);
        self.duck_lives();
        self.lower_programs();
    }

    // -------------------------------------------------------- recovery

    fn on_transport_state(self: &Arc<Self>, generation: u64, direction: &'static str, state: &str) {
        let Some(inner) = self.inner() else { return };
        if self.seats.load(Ordering::Acquire) != generation || !self.live() {
            return;
        }
        if state == "connected" {
            let calm = {
                let mut st = self.st.lock();
                st.recovery.remove(direction);
                st.attempts = 0;
                st.failing_since = None;
                st.path.connected = true;
                st.recovery.is_empty()
            };
            if calm {
                inner.write(|s| s.status = CallStatus::Connected);
            }
            return;
        }
        if state != "failed" && state != "disconnected" {
            return;
        }
        inner.write(|s| s.status = CallStatus::Reconnecting);
        self.probe_media();
        let token = {
            let mut st = self.st.lock();
            if st.recovery.contains_key(direction) {
                return;
            }
            st.recovery_token += 1;
            let token = st.recovery_token;
            st.recovery.insert(direction, token);
            token
        };
        let session = self.clone();
        let wait = if state == "failed" {
            Duration::ZERO
        } else {
            logic::ICE_DISCONNECTED_RESTART_DELAY
        };
        inner.runtime().spawn(async move {
            tokio::time::sleep(wait).await;
            if session.st.lock().recovery.get(direction) != Some(&token) {
                return;
            }
            let Some(seat) = session.seat().filter(|s| s.generation == generation) else {
                return;
            };
            if seat.state(direction) == "connected" {
                session.st.lock().recovery.remove(direction);
                return;
            }
            let deadline = {
                let session = session.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(logic::ICE_RECOVERY_DEADLINE).await;
                    if session.st.lock().recovery.get(direction) == Some(&token) {
                        session.schedule_rebuild(generation);
                    }
                })
            };
            if let Err(e) = seat.restart_ice(direction).await {
                tracing::debug!("restart ICE {direction}: {}", logic::for_log(&e));
                deadline.abort();
                session.schedule_rebuild(generation);
            }
        });
    }

    /// The path to the media server is in doubt: a seat whose connection
    /// brings nothing any more is made anew at once (GEL-1108). The gateway's
    /// socket may be dead as well.
    fn probe_media(self: &Arc<Self>) {
        let (Some(inner), Some(seat)) = (self.inner(), self.seat()) else {
            return;
        };
        let session = self.clone();
        inner.runtime().spawn(async move {
            let received = || {
                let seat = seat.clone();
                async move { blocking(move || seat.received()).await.unwrap_or_default() }
            };
            let probing = seat.heard.lock().probing();
            if seat.sock.survives(probing, received).await {
                return;
            }
            if let Some(inner) = session.inner().filter(|_| session.live()) {
                tracing::debug!("media connection silent, a new seat");
                inner.client().http().line_lost();
                inner.client().check_gateway();
                session.schedule_rebuild(seat.generation);
            }
        });
    }

    /// A new seat asked for with "Neu beitreten" did not come (GEL-234):
    /// says so once, while the next try runs.
    fn live_renewal_failed(&self) {
        let Some(inner) = self.inner().filter(|_| self.live()) else {
            return;
        };
        if inner.read(|s| s.live_seat) == LiveSeat::Renewing {
            inner.write(|s| s.live_seat = LiveSeat::Outdated);
            inner.notify(texts::live_rejoin_failed());
        }
    }

    /// A new seat after a pause, keeping what is captured (`scheduleSeatRebuild`).
    fn schedule_rebuild(self: &Arc<Self>, generation: u64) {
        let Some(inner) = self.inner() else { return };
        if !self.live() || self.seats.load(Ordering::Acquire) != generation {
            return;
        }
        let (attempt, retry, seat) = {
            let mut st = self.st.lock();
            if st.rebuilding {
                return;
            }
            st.rebuilding = true;
            st.recovery.clear();
            st.announced.clear();
            let attempt = st.attempts;
            st.attempts += 1;
            let failing_for = st.failing_since.get_or_insert_with(Instant::now).elapsed();
            let retry = logic::seat_retry(attempt, st.path.connected, failing_for);
            (attempt, retry, st.seat.take())
        };
        if let Some(seat) = seat {
            seat.close(true);
        }
        self.end_watches_away();
        if !retry {
            self.st.lock().rebuilding = false;
            self.give_up(Leave::Lost);
            return;
        }
        inner.write(|s| {
            s.status = CallStatus::Reconnecting;
            s.quality = 0;
        });
        let jitter = 0.8 + 0.4 * f64::from(rand_unit());
        let wait = logic::seat_backoff(attempt, jitter);
        let (wake_tx, wake) = tokio::sync::oneshot::channel();
        self.st.lock().rebuild_wake = Some(wake_tx);
        let session = self.clone();
        inner.runtime().spawn(async move {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                Ok(()) = wake => {}
            }
            {
                let mut st = session.st.lock();
                st.rebuilding = false;
                st.rebuild_wake = None;
            }
            if session.live() && session.seats.load(Ordering::Acquire) == generation {
                session.run_seat().await;
            }
        });
    }

    fn on_media_error(self: &Arc<Self>, generation: u64, code: &str, stage: logic::MediaStage) {
        let Some(inner) = self.inner() else { return };
        if self.seats.load(Ordering::Acquire) != generation {
            return;
        }
        tracing::debug!("media error {code}");
        if stage != logic::MediaStage::Seat {
            self.st.lock().path.signalling =
                logic::signalling_silent(code).then_some(logic::Signalling::Silent);
        }
        let rebuilding = self.st.lock().attempts > 0;
        // Revoked again and again while the tickets keep coming: bounded
        // apart from `attempts`, which every connected transport resets.
        let revoked = stage == logic::MediaStage::Seat && matches!(code, "unauthorized" | "gone");
        if revoked && logic::revoked_too_often(&mut self.st.lock().revocations, Instant::now()) {
            self.give_up(Leave::SeatConflict);
            return;
        }
        match logic::media_error_action(code, stage, rebuilding) {
            logic::MediaErrorAction::Ignore => {}
            logic::MediaErrorAction::Rebuild => {
                // Not for the old seat, which closes as the new one is asked for.
                if stage != logic::MediaStage::Seat {
                    self.live_renewal_failed();
                }
                self.schedule_rebuild(generation);
            }
            logic::MediaErrorAction::Renew => {
                // A seat with a renewed ticket that is refused again ends it.
                if std::mem::replace(&mut self.st.lock().renewed, true) {
                    self.give_up(Leave::Refused(logic::media_error_message(code).into()));
                } else {
                    self.schedule_rebuild(generation);
                }
            }
            logic::MediaErrorAction::Leave => {
                self.give_up(Leave::Refused(logic::media_error_message(code).into()));
            }
            logic::MediaErrorAction::Notify { once } => {
                let first = !std::mem::replace(&mut self.st.lock().stream_error_shown, true);
                if first || !once {
                    inner.notify(logic::media_error_message(code));
                }
            }
        }
    }

    /// Leaves after a failure (`rollbackSeat`): the gateway seat goes too.
    fn give_up(self: &Arc<Self>, why: Leave) {
        let Some(inner) = self.inner() else { return };
        {
            let mut current = inner.media.session.lock();
            if !current.as_ref().is_some_and(|s| Arc::ptr_eq(s, self)) {
                return;
            }
            *current = None;
        }
        self.stop();
        inner.client().voice_leave();
        inner.drop_frames();
        let cause = match why {
            Leave::Refused(message) => Err(message),
            Leave::Lost => Ok(logic::lost_cause(self.st.lock().path)),
            Leave::SeatConflict => Ok(logic::LostCause::SeatConflict),
        };
        let (message, lost) = match cause {
            Err(message) => (message, None),
            Ok(cause) => (
                cause.message().to_owned(),
                Some(crate::LostCall {
                    server: self.server,
                    channel: self.channel,
                    cause,
                }),
            ),
        };
        inner.write(|s| {
            *s = CallState {
                status: CallStatus::Failed(message.clone()),
                lost_call: lost,
                ..s.without_call()
            }
        });
        sync_push_to_talk(&inner);
        inner.notify(message);
    }

    // ------------------------------------------------- speaking, quality

    async fn ticker(self: Arc<Self>, generation: u64) {
        let poll = if self.fake {
            logic::BROWSER_SPEAKING_POLL
        } else {
            logic::SPEAKING_POLL
        };
        let quality_every = (QUALITY_PERIOD.as_millis() / poll.as_millis()).max(1) as u32;
        let pictures_every = (PictureMeter::EVERY.as_millis() / poll.as_millis()).max(1) as u32;
        let mut tick = tokio::time::interval(poll);
        // A poll still running skips the tick, as the web's `polling` guard.
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut count: u32 = 0;
        loop {
            tick.tick().await;
            if !self.live() || self.seats.load(Ordering::Acquire) != generation {
                return;
            }
            // A kick that came as an event, which the voice hook does not see.
            if self.seat_taken() {
                if let Some(inner) = self.inner() {
                    end_taken(&inner, &self);
                }
                return;
            }
            let Some(seat) = self.seat() else { return };
            let session = self.clone();
            let measure = count.is_multiple_of(quality_every);
            let pictures = count.is_multiple_of(pictures_every);
            count = count.wrapping_add(1);
            let _ = blocking(move || {
                session.measure(&seat, measure);
                if pictures {
                    session.measure_pictures(&seat);
                }
            })
            .await;
        }
    }

    /// The own microphone, open and without a signal (`logic::SilentMic`):
    /// one look at the call as it is at `now`. `level_db` is the capture's
    /// level as `measure` read it; `default` asks the system which
    /// microphone is its default (`logic::default_input`), called only
    /// where the answer can bring the notice back.
    fn note_silent_mic(
        &self,
        inner: &Inner,
        level_db: Option<f64>,
        default: impl FnOnce() -> Option<String>,
        now: Instant,
    ) {
        // Not under the lock: the listing waits for libwebrtc.
        let asks = self.st.lock().silent_mic.asks_default(now);
        if asks && let Some(name) = default() {
            self.st.lock().silent_mic.default_is(&name);
        }
        let (muted, held, mic, device) = inner.read(|s| {
            (
                s.mic_closed(),
                // Push-to-talk's key is up (its gate is open otherwise).
                !s.push_to_talk_open,
                s.mic,
                s.mic_input.clone(),
            )
        });
        let state = self.st.lock().silent_mic.note(
            logic::SilentMicSample {
                level_db,
                device: device.as_deref(),
                muted,
                held,
                mic,
            },
            now,
        );
        // A call that ended meanwhile has put its notice away.
        if self.live() {
            inner.write(|s| {
                s.mic_silent = state.silent;
                s.mic_silent_dismissed = state.silent && !state.notice;
                s.mic_back = state.back;
            });
        }
    }

    /// Speaking levels (own meter, each voice's playout) and every few
    /// rounds the quality bars. Blocking: stats wait for libwebrtc.
    fn measure(&self, seat: &Seat, quality: bool) {
        let Some(inner) = self.inner() else { return };
        let Some(engine) = self.engine() else { return };
        let now = Instant::now();
        let (muted, deafened) = inner.read(|s| (s.mic_muted(), s.deafened));
        let mut levels: Vec<(Uuid, f64)> = Vec::new();
        // The capture's level in dB (`logic::input_db`), for the notice of a
        // microphone that sends no sound; `None` while nothing measures it.
        let mut input_db: Option<f64> = None;
        let sending = !muted && !deafened && inner.gate_open();
        if !sending {
            inner.write(|s| {
                s.input_gate = None;
                s.noise_filter = None;
            });
        }
        if self.fake {
            // Dummy audio captures silence; the fake microphone beeps
            // instead, as Chromium's fake device does for the web.
            let mut st = self.st.lock();
            let origin = *st.beep_origin.get_or_insert(now);
            if sending && st.mic.is_some() {
                if self.fake_silent {
                    input_db = Some(-100.0);
                } else {
                    let level = logic::fake_beep_level(origin, now);
                    input_db = Some(20.0 * level.max(1e-5).log10());
                    levels.push((self.me, level));
                }
            }
        } else if sending && let Ok(meters) = engine.audio_levels() {
            let gate = logic::gate_levels(&meters);
            let filter = logic::noise_filter_levels(&meters);
            inner.write(|s| {
                note_microphone(s, &meters);
                s.input_gate = gate;
                s.noise_filter = filter;
            });
            let blocks = meters["blocks"].as_u64().unwrap_or(0);
            let moved = self.st.lock().mic_blocks.replace(blocks) != Some(blocks);
            input_db = logic::input_db(&meters, moved);
            levels.push((
                self.me,
                logic::Speaking::level(meters["processed"].as_f64().unwrap_or(0.0), moved),
            ));
        }
        let sounds: Vec<(String, Kind, Uuid, Arc<Mutex<core::Consumer>>)> = seat
            .consumers
            .lock()
            .iter()
            .filter(|(_, r)| matches!(r.k, Kind::A | Kind::Sa) && !r.paused)
            .map(|(id, r)| (id.clone(), r.k, r.owner, r.consumer.clone()))
            .collect();
        let mut lives = HashMap::new();
        for (id, kind, owner, consumer) in sounds {
            let stats = consumer.lock().stats();
            let Ok(stats) = stats else { continue };
            let samples = stats["samplesPlayed"].as_u64().unwrap_or(0);
            let moved = self.st.lock().played.insert(id.clone(), samples) != Some(samples);
            let mut level =
                logic::Speaking::level(stats["audioLevel"].as_f64().unwrap_or(0.0), moved);
            if self.fake && samples == 0 {
                // Dummy audio plays nothing out, so nothing is decoded:
                // the received Opus bitrate stands in for the level.
                let bytes: u64 = logic::stats_entries(&stats)
                    .iter()
                    .filter(|e| e["type"] == "inbound-rtp")
                    .filter_map(|e| e["bytesReceived"].as_u64())
                    .sum();
                let previous = self.st.lock().received.insert(id, (bytes, now));
                if let Some((before, at)) = previous {
                    let seconds = now.saturating_duration_since(at).as_secs_f64();
                    level = logic::bitrate_level(bytes.saturating_sub(before), seconds);
                }
            }
            // Only a voice makes its person speak.
            if kind == Kind::Sa {
                lives.insert(owner, level as f32);
            } else {
                levels.push((owner, level));
            }
        }
        inner.set_levels(levels.iter().map(|(u, l)| (*u, *l as f32)).collect(), lives);
        let speaking: HashSet<Uuid> = {
            let mut st = self.st.lock();
            for (user, level) in levels {
                st.speaking.note(user, level, now);
            }
            if muted || deafened {
                st.speaking.forget(self.me);
            }
            st.speaking.speaking(now).into_iter().collect()
        };
        self.note_silent_mic(
            &inner,
            input_db,
            || {
                // Windows' listing does not name the default
                // (`logic::default_input`): nothing to ask it for.
                if cfg!(windows) {
                    return None;
                }
                let devices = engine.audio_devices().ok()?;
                logic::default_input(&devices).map(str::to_owned)
            },
            now,
        );
        let speaks = speaking.contains(&self.me);
        let changed = {
            let mut st = self.st.lock();
            let changed = st.speaking_now != speaking;
            st.speaking_now = speaking;
            changed
        };
        if changed {
            inner.client().set_voice_speaking(speaks);
            self.publish_participants();
        }
        if quality {
            // Both transports, as the web's stats: the receive one connects only
            // with a first consumer, so alone only the send one is measured.
            let send = seat.send_tp.lock().clone();
            let recv = seat.recv.lock().clone();
            let answers: Vec<Value> = [send, recv]
                .into_iter()
                .flatten()
                .filter_map(|tp| tp.native.stats().ok())
                .collect();
            if answers.is_empty() {
                return;
            }
            let stats = logic::merge_stats(&answers);
            seat.heard.lock().round(logic::received_bytes(&stats));
            let rtt = logic::transport_rtt_ms(&stats);
            let (lost, received) = logic::audio_packets(&stats);
            let loss = {
                let mut st = self.st.lock();
                let (lost0, received0) = std::mem::replace(&mut st.packets, (lost, received));
                let dl = lost.saturating_sub(lost0);
                let dr = received.saturating_sub(received0);
                (dl + dr > 0).then(|| dl as f64 / (dl + dr) as f64)
            };
            let mut connection = self.sample(&inner, seat, &stats);
            // The bars' own loss counts both directions since the last round.
            connection.loss = loss.or(connection.loss);
            connection.rtt_ms = rtt.or(connection.rtt_ms);
            // The bars and their tooltip read the same figures (`callQuality`).
            let level = logic::quality_level(connection.rtt_ms, connection.loss);
            inner.write(|s| {
                s.quality = level;
                s.connection = Some(connection);
            });
        }
    }

    /// The figures of every picture while something shows them, and of the
    /// Lives always, for the hint why one stutters (GEL-226).
    fn measure_pictures(&self, seat: &Seat) {
        let Some(inner) = self.inner() else { return };
        let (mut counters, shown) = {
            let mut meter = inner.picture_meter.lock();
            let shown = meter.asked(Instant::now());
            (std::mem::take(&mut meter.counters), shown)
        };
        let (sharing, watching) = {
            let st = self.st.lock();
            (st.screen.is_some(), st.watching.clone())
        };
        let read = |k: Kind| shown || k == Kind::S;
        let sent: Vec<(Kind, Arc<Mutex<core::Producer>>)> = seat
            .producers
            .lock()
            .iter()
            .filter(|(k, h)| !h.paused && read(**k))
            .map(|(k, h)| (*k, h.producer.clone()))
            .collect();
        let received: Vec<(Kind, Uuid, Arc<Mutex<core::Consumer>>)> = seat
            .consumers
            .lock()
            .values()
            .filter(|r| !r.paused && read(r.k))
            .map(|r| (r.k, r.owner, r.consumer.clone()))
            .collect();
        let sent = sent.into_iter().filter_map(|(k, producer)| {
            let key = picture_key(k, self.me)?;
            Some((key, k, self.me, producer.lock().stats().ok()))
        });
        let received = received.into_iter().filter_map(|(k, owner, consumer)| {
            let key = picture_key(k, owner)?;
            Some((key, k, owner, consumer.lock().stats().ok()))
        });
        let at_ms = now_ms();
        let mut pictures = HashMap::new();
        let mut lives: HashMap<Uuid, Vec<Flow>> = HashMap::new();
        for (key, k, owner, stats) in sent.chain(received) {
            let flows = stats.map(|stats| counters.flows(&stats, owner == self.me, k, at_ms));
            if shown {
                let last_known = || inner.read(|s| s.pictures.get(&key).cloned());
                let picture = flows.as_deref().map_or_else(last_known, Picture::of);
                pictures.extend(picture.map(|p| (key, p)));
            }
            if k == Kind::S {
                lives.insert(owner, flows.unwrap_or_default());
            }
        }
        inner.picture_meter.lock().counters = counters;
        if !self.live() {
            return;
        }
        let own = sharing.then(|| lives.remove(&self.me).unwrap_or_default());
        let watched = watching
            .into_iter()
            .map(|owner| (owner, lives.remove(&owner).unwrap_or_default()))
            .collect();
        let settings = inner.settings();
        let now = Instant::now();
        inner.write(|s| {
            s.pictures = pictures;
            let own = own
                .as_deref()
                .map(|flows| (self.me, flows, &settings, seat.hardware));
            s.live_causes.follow(own, &watched, now);
        });
        self.send_live_limit(&inner, now);
    }

    /// Tells the call what limits the own Live, when that changed.
    fn send_live_limit(&self, inner: &Inner, now: Instant) {
        let limit = inner.read(|s| s.live_causes.limit_of(self.me));
        let mut st = self.st.lock();
        let (sent, at) = st.sent_limit;
        let soon = at.is_some_and(|at| now.saturating_duration_since(at) < LIMIT_SEND);
        // Only the seat that announced its Live has a limit to tell.
        if limit == sent || soon || st.awaiting_join || !st.announced.contains(&Kind::S) {
            return;
        }
        st.sent_limit = (limit, Some(now));
        inner.client().voice_live_limit(limit);
    }

    /// One diagnostics sample: the transports' pair,
    /// each producer's and consumer's flows.
    fn sample(&self, inner: &Inner, seat: &Seat, transport_stats: &Value) -> crate::Connection {
        use crate::diagnostics::{self, Sample};
        let at_ms = now_ms();
        let producers: Vec<(Kind, Arc<Mutex<core::Producer>>)> = seat
            .producers
            .lock()
            .iter()
            .filter(|(_, h)| !h.paused)
            .map(|(k, h)| (*k, h.producer.clone()))
            .collect();
        let consumers: Vec<(Kind, Arc<Mutex<core::Consumer>>)> = seat
            .consumers
            .lock()
            .values()
            .filter(|r| !r.paused)
            .map(|r| (r.k, r.consumer.clone()))
            .collect();
        let sent: Vec<(Kind, Value)> = producers
            .into_iter()
            .filter_map(|(k, p)| p.lock().stats().ok().map(|s| (k, s)))
            .collect();
        let received: Vec<(Kind, Value)> = consumers
            .into_iter()
            .filter_map(|(k, c)| c.lock().stats().ok().map(|s| (k, s)))
            .collect();
        let (live, watching) = {
            let st = self.st.lock();
            (st.screen.is_some(), !st.watching.is_empty())
        };
        let room_codecs = seat.codecs.lock().as_ref().map(|(list, _)| list.clone());
        let decodes_av1 = self
            .inner()
            .and_then(|i| i.media.av1_decoding.get().copied())
            .unwrap_or(false);
        let mut diag = inner.diagnostics();
        diag.video = Some(diagnostics::VideoCaps {
            room_codecs,
            encoders: seat.hardware.for_choice(inner.settings().video),
            decodes_av1,
        });
        let mut flows = Vec::new();
        for (k, stats) in &sent {
            flows.extend(diag.counters.flows(stats, true, *k, at_ms));
        }
        for (k, stats) in &received {
            flows.extend(diag.counters.flows(stats, false, *k, at_ms));
        }
        let sample = Sample {
            at: diagnostics::iso(at_ms as i64),
            phase: if watching {
                "watch"
            } else if live {
                "stream-on"
            } else {
                "voice-only"
            },
            transport: diagnostics::transport(transport_stats),
            flows,
        };
        let connection = sample.connection();
        diag.push(sample);
        connection
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// 0..1 from the clock, enough for a retry's jitter.
fn rand_unit() -> f32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    (nanos % 1000) as f32 / 1000.0
}

/// What a new sink of `key` gets: the tile's size, else a default.
fn sink_request(inner: &Inner, key: VideoKey) -> VideoRequest {
    match inner.request_of(key) {
        Some(request) => request,
        None if inner.released(key) => RELEASED,
        None => DEFAULT_REQUEST,
    }
}

fn limits(request: VideoRequest) -> core::VideoSinkLimits {
    core::VideoSinkLimits {
        max_width: request.width,
        max_height: request.height,
        max_fps: request.fps,
    }
}

/// Whether `source`'s background effect ended, noted for the settings as is
/// that it has kept up.
fn background_fares(
    inner: &Inner,
    source: &core::Source,
    effect: &str,
) -> Option<logic::BackgroundProblem> {
    let state = source.state().unwrap_or(Value::Null);
    let problem = logic::BackgroundProblem::of(&state);
    if problem.is_some() || logic::background_keeps_up(&state) {
        inner.set_background_problem(effect, problem);
    }
    problem
}

/// The chosen camera, or the system's when that one does not open; the
/// test pattern in its place for fake media. With a background effect it
/// delivers nothing before the effect's first finished picture. Blocking.
fn capture_camera(
    engine: &core::Engine,
    device: &str,
    background: &str,
    size: logic::StreamProfile,
    fake: bool,
) -> Result<core::Source, core::Error> {
    if fake || device == "test-pattern" {
        return core::Source::test_pattern(engine, size.width, size.height, size.fps);
    }
    let open = |device: &str| {
        let mut options = json!({
            "width": size.width, "height": size.height, "fps": size.fps, "device": device,
        });
        if background != "off" {
            options["background"] = background.into();
        }
        core::Source::camera(engine, &options)
    };
    open(device).or_else(|e| if device.is_empty() { Err(e) } else { open("") })
}

/// The own Live's sink hands out frames for its preview picture too.
pub(crate) fn follow_still(inner: &Arc<Inner>) {
    if let Some(session) = inner.media.current() {
        let key = VideoKey::live(session.me);
        session.apply_request(inner, key, sink_request(inner, key));
    }
}

/// Copies each picture into the call's newest frame of `key`, while
/// `flag` holds. `still`: the number of the own Live's source, for the
/// preview picture.
fn frame_sink(
    call: &Weak<Inner>,
    key: VideoKey,
    flag: Arc<AtomicBool>,
    still: Option<u64>,
) -> core::VideoSink {
    let call = call.clone();
    let mut serial = 0u64;
    Box::new(move |frame: &core::VideoFrame<'_>| {
        if !flag.load(Ordering::Acquire) {
            return;
        }
        let Some(inner) = call.upgrade() else { return };
        let copy = |serial| Frame {
            width: frame.width,
            height: frame.height,
            y: frame.y.to_vec(),
            u: frame.u.to_vec(),
            v: frame.v.to_vec(),
            stride_y: frame.stride_y as u32,
            stride_u: frame.stride_u as u32,
            stride_v: frame.stride_v as u32,
            rotation: frame.rotation,
            serial,
        };
        let size = (frame.width, frame.height);
        let full = (frame.source_width, frame.source_height);
        if let Some(source) = still.filter(|s| inner.live_preview.wants(*s, size, full)) {
            inner.live_preview.give(source, copy(0));
        }
        // Not copied while no tile shows it.
        if inner.released(key) {
            crate::release_elsewhere(inner);
            return;
        }
        serial += 1;
        inner.put_frame(key, &flag, copy(serial));
        // The app may have let go of the call meanwhile: its teardown frees
        // the engine, which waits for this delivery to return.
        crate::release_elsewhere(inner);
    })
}

// ------------------------------------------------------------------ seat

/// A transport and the requests it still waits on: each gets an answer,
/// the server's or a refusal.
struct Tp {
    native: core::Transport,
    direction: &'static str,
    open: Mutex<HashSet<u64>>,
    refused: AtomicBool,
    /// The code of the last request answered with a refusal, so a failed
    /// produce can tell the server's no from the SDK's.
    refusal: Mutex<Option<String>>,
}

impl Tp {
    fn ask(&self, request: u64) -> bool {
        let refused = {
            let mut open = self.open.lock();
            let refused = self.refused.load(Ordering::Acquire);
            if !refused {
                open.insert(request);
            }
            refused
        };
        if refused {
            self.refuse(request, "connection_closed");
        }
        !refused
    }

    /// Refuses `request`, noting why before the waiting call returns.
    fn refuse(&self, request: u64, code: &str) {
        *self.refusal.lock() = Some(code.to_owned());
        let _ = self.native.respond(request, Err(code.to_owned()));
    }

    fn answer(&self, request: u64, answer: Result<Value, String>) {
        if let Err(code) = &answer {
            *self.refusal.lock() = Some(code.clone());
        }
        let _ = self.native.respond(request, answer);
        self.open.lock().remove(&request);
    }

    fn orphan(&self) {
        let open = {
            let mut open = self.open.lock();
            self.refused.store(true, Ordering::Release);
            std::mem::take(&mut *open)
        };
        for request in open {
            self.refuse(request, "connection_closed");
        }
    }
}

struct Held {
    producer: Arc<Mutex<core::Producer>>,
    id: String,
    epoch: Uuid,
    mime: String,
    /// The settings a video started with; changed ones wait for the next.
    video: logic::VideoChoice,
    paused: bool,
    /// The Live mode the server last confirmed for this screen producer
    /// (it starts smooth).
    sharp: bool,
}

struct Received {
    consumer: Arc<Mutex<core::Consumer>>,
    owner: Uuid,
    k: Kind,
    generation: String,
    kind: &'static str,
    paused: bool,
    /// The frame sink's flag of a video.
    sink: Option<Arc<AtomicBool>>,
    /// The volume the core took last, for a sound.
    played: Option<f64>,
}

fn picture_key(k: Kind, owner: Uuid) -> Option<VideoKey> {
    match k {
        Kind::V => Some(VideoKey::camera(owner)),
        Kind::S => Some(VideoKey::live(owner)),
        _ => None,
    }
}

/// A voice and a Live's sound at their person's levels for each.
fn received_volume(
    k: Kind,
    owner: Uuid,
    inner: &Inner,
    settings: &CallSettings,
    deafened: bool,
) -> f64 {
    match k {
        Kind::Sa => {
            let live = inner.live_levels.lock().get(&owner).copied();
            let live = live.unwrap_or_default();
            let muted = live.muted || settings.stream_muted;
            logic::received_volume(settings.stream_volume, live.volume, muted, deafened)
        }
        _ => {
            let user = inner.volume_of(owner);
            logic::received_volume(settings.output_volume, user.volume, user.muted, deafened)
        }
    }
}

/// How far the Lives go down now, in dB: not at all unless someone speaks
/// whom this person hears (web voice/liveDucking.ts).
fn ducking_target(inner: &Inner) -> f64 {
    let settings = inner.settings();
    let Some(strength) = settings.live_ducking else {
        return 0.0;
    };
    if voice_heard(inner, &settings, settings.live_ducking_own) {
        strength.db()
    } else {
        0.0
    }
}

/// Whether someone speaks whom this person hears; their own voice counts
/// with `own`.
fn voice_heard(inner: &Inner, settings: &CallSettings, own: bool) -> bool {
    inner.read(|s| {
        let deafened = s.headset_closed();
        s.participants.iter().any(|p| {
            p.speaking
                && if p.me {
                    own && !deafened
                } else {
                    received_volume(Kind::A, p.user, inner, settings, deafened) > 0.0
                }
        })
    })
}

/// "Andere Programme leiser stellen, wenn jemand spricht" (GEL-263), now.
/// `captured` is the program whose sound the own Live sends ("" all): its
/// viewers would hear it go down.
fn programs_wanted(inner: &Inner, captured: Option<String>) -> Wanted {
    let settings = inner.settings();
    let Some(strength) = settings.program_ducking else {
        return Wanted::NOTHING;
    };
    if inner.read(CallState::headset_closed) || captured.as_deref() == Some("") {
        return Wanted::NOTHING;
    }
    Wanted {
        db: if voice_heard(inner, &settings, false) {
            -strength.db() as u8
        } else {
            0
        },
        at_once: false,
        spared: captured,
    }
}

/// Where the fade of the Lives is (GEL-215), in dB.
#[derive(Default)]
struct Ducking {
    db: f64,
    target: f64,
    /// A task steps it.
    fading: bool,
}

impl Ducking {
    fn gain(&self) -> f64 {
        10f64.powf(self.db / 20.0)
    }
}

/// Where a voice plays. A Live's sound is stereo of its own and stays in
/// the centre.
fn received_pan(k: Kind, owner: Uuid, inner: &Inner, settings: &CallSettings) -> f64 {
    if k != Kind::A || !settings.spatial_audio {
        return 0.0;
    }
    inner.places.lock().get(&owner).copied().unwrap_or(0.0)
}

impl Received {
    /// Applies a `consumerState`.
    fn follow(&mut self, event: &Value) {
        if event["op"] == "consumerState"
            && let Some(paused) = event["paused"].as_bool()
        {
            self.paused = paused;
            let _ = self.consumer.lock().set_paused(paused);
        }
    }

    fn place(&self, inner: &Inner, settings: &CallSettings) {
        if self.kind == "audio" {
            let pan = received_pan(self.k, self.owner, inner, settings);
            let _ = self.consumer.lock().set_pan(pan);
        }
    }

    /// Lowers a Live; voices keep their level.
    fn duck(&self, ducking: &Ducking) {
        if self.k == Kind::Sa {
            let _ = self.consumer.lock().set_fade(ducking.gain());
        }
    }

    fn key(&self) -> Option<VideoKey> {
        picture_key(self.k, self.owner)
    }

    /// Its picture goes at once; the sink itself with the consumer.
    fn close_sink(&self, inner: &Inner) {
        if let (Some(key), Some(flag)) = (self.key(), &self.sink) {
            inner.close_sink(key, flag);
        }
    }

    fn volume(&self, inner: &Inner, settings: &CallSettings, deafened: bool) -> f64 {
        received_volume(self.k, self.owner, inner, settings, deafened)
    }
}

/// What came of a consumer the server announced.
enum Made {
    /// In `consumers`: the server may send.
    Ready(Kind, Uuid),
    /// The server hears of it.
    Failed,
    /// Closed or no longer wanted.
    Dropped,
}

pub(crate) struct Seat {
    session: Weak<Session>,
    generation: u64,
    sock: Arc<MediaSocket>,
    device: core::Device,
    rtp: Value,
    can_audio: bool,
    can_video: bool,
    hardware: logic::HardwareVideo,
    ice_servers: Value,
    /// The send transport, made with the first publication; the lock also
    /// keeps publications one at a time.
    send: tokio::sync::Mutex<Option<Arc<Tp>>>,
    /// The send transport too, for `close` to refuse its requests while a
    /// publication holds `send`.
    send_tp: Mutex<Option<Arc<Tp>>>,
    recv: Mutex<Option<Arc<Tp>>>,
    /// Keeps the microphone's pause in order: each turn sends the state
    /// wanted when it runs, so the last one wins.
    pause_lock: tokio::sync::Mutex<()>,
    /// `w` and `viewMode` requests in the order they were given; one turn
    /// of `watch_lock` sends the oldest.
    watch_queue: Mutex<std::collections::VecDeque<(&'static str, Value)>>,
    watch_lock: tokio::sync::Mutex<()>,
    /// The cameras this seat asked the media server to leave out.
    hidden_cameras: Mutex<logic::HiddenCameras>,
    /// Keeps `screenMode` requests one at a time (web: `serialize("s")`).
    screen_mode_lock: tokio::sync::Mutex<()>,
    producers: Mutex<HashMap<Kind, Held>>,
    consumers: Mutex<HashMap<String, Received>>,
    /// `consumerId:generation` of consumers that closed.
    removed: Mutex<HashSet<String>>,
    pending: Mutex<HashSet<String>>,
    /// Events before the receive transport exists.
    queued: Mutex<Vec<Value>>,
    /// The core takes consumers one by one; the server is told beside it.
    consume_lock: tokio::sync::Mutex<()>,
    consumer_requests: tokio::sync::Semaphore,
    /// What every receiver decodes: codecs and revision.
    codecs: Mutex<Option<(Vec<String>, u64)>>,
    states: Mutex<HashMap<&'static str, String>>,
    closed: AtomicBool,
    /// Whether sound or pictures came lately.
    heard: Mutex<Heard>,
    runtime: tokio::runtime::Handle,
}

/// Where the screen producer's confirmed Live mode is kept: its id and
/// the mode the server confirmed for it.
trait ScreenTold {
    fn screen(&mut self) -> Option<(&str, &mut bool)>;
}

impl ScreenTold for HashMap<Kind, Held> {
    fn screen(&mut self) -> Option<(&str, &mut bool)> {
        self.get_mut(&Kind::S)
            .map(|h| (h.id.as_str(), &mut h.sharp))
    }
}

/// Sends the Live mode `wanted` reads, unless the server confirmed it for
/// the screen producer in `told` already. The mode counts as told once the
/// server answered, and only for the producer it was sent for, so a failed
/// request (a timeout, the socket closing for a moment) is sent again by
/// the next call, as the web's `sendScreenMode` does (GEL-415). Calls take
/// `turn` one at a time and read the wanted mode when their turn comes, so
/// the last one sent is the newest.
async fn tell_screen_mode<T: ScreenTold, F>(
    turn: &tokio::sync::Mutex<()>,
    told: &Mutex<T>,
    wanted: impl FnOnce() -> Option<bool>,
    send: impl FnOnce(Value) -> F,
) where
    F: std::future::Future<Output = Result<Value, MediaError>>,
{
    let _turn = turn.lock().await;
    let Some(sharp) = wanted() else { return };
    let id = {
        let mut told = told.lock();
        let Some((id, confirmed)) = told.screen() else {
            return;
        };
        if *confirmed == sharp {
            return;
        }
        id.to_owned()
    };
    match send(json!({ "producerId": id, "sharp": sharp })).await {
        Ok(_) => {
            let mut told = told.lock();
            if let Some((now, confirmed)) = told.screen()
                && now == id
            {
                *confirmed = sharp;
            }
        }
        Err(e) => tracing::debug!("screenMode: {e}"),
    }
}

fn consumer_key(id: &str, generation: &str) -> String {
    format!("{id}:{generation}")
}

impl Seat {
    fn state(&self, direction: &str) -> String {
        self.states
            .lock()
            .get(direction)
            .cloned()
            .unwrap_or_else(|| "new".into())
    }

    /// The media bytes that arrived so far.
    fn received(&self) -> u64 {
        let Some(recv) = self.recv.lock().clone() else {
            return 0;
        };
        logic::received_bytes(&recv.native.stats().unwrap_or_default())
    }

    /// Ends the seat: every request refused, `l` to the server, and the
    /// media objects freed off the runtime (closing may wait for the core).
    fn close(&self, leave: bool) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let recv = self.recv.lock().take();
        let send = self.send.try_lock().ok().and_then(|mut s| s.take());
        // A publication in flight holds `send`; its transport is refused
        // here all the same and freed when `publish` returns.
        let in_flight = self.send_tp.lock().take();
        for tp in recv.iter().chain(send.iter()).chain(in_flight.iter()) {
            tp.orphan();
        }
        if leave && self.sock.is_open() {
            self.sock.notify("l", json!({}));
        }
        self.sock.close();
        let consumers: Vec<Received> = self.consumers.lock().drain().map(|(_, r)| r).collect();
        let producers: Vec<Held> = self.producers.lock().drain().map(|(_, h)| h).collect();
        if let Some(inner) = self.session.upgrade().and_then(|s| s.inner()) {
            for received in &consumers {
                received.close_sink(&inner);
            }
        }
        let device = self.device.clone();
        std::thread::spawn(move || {
            drop(consumers);
            drop(producers);
            drop(recv);
            drop(send);
            drop(device);
        });
    }

    async fn pump(self: Arc<Self>, mut events: mpsc::UnboundedReceiver<SocketEvent>) {
        while let Some(event) = events.recv().await {
            if self.closed.load(Ordering::Acquire) {
                return;
            }
            match event {
                SocketEvent::Event(frame) => self.clone().handle_event(frame),
                SocketEvent::Error(code) => {
                    if let Some(session) = self.session.upgrade() {
                        session.on_media_error(self.generation, &code, logic::MediaStage::Seat);
                    }
                }
                SocketEvent::Closed => {
                    if let Some(session) = self.session.upgrade() {
                        session.schedule_rebuild(self.generation);
                    }
                    return;
                }
            }
        }
    }

    fn note_codecs(&self, codecs: &Value) {
        let Some(video) = codecs["video"].as_array() else {
            return;
        };
        let revision = codecs["revision"].as_u64().unwrap_or(0);
        let list: Vec<String> = video
            .iter()
            .filter_map(|c| c.as_str().map(str::to_lowercase))
            .collect();
        let changed = {
            let mut current = self.codecs.lock();
            if current.as_ref().is_some_and(|(_, r)| revision <= *r) {
                return;
            }
            *current = Some((list, revision));
            !self.producers.lock().is_empty()
        };
        if changed && let Some(session) = self.session.upgrade() {
            let seat = session.seat();
            if let Some(seat) = seat.filter(|s| s.generation == self.generation) {
                self.runtime
                    .spawn(async move { seat.recode(&session).await });
            }
        }
    }

    /// Sends video again where the best codec changed, its sound after it.
    async fn recode(self: &Arc<Self>, session: &Arc<Session>) {
        let now = session
            .inner()
            .map(|i| i.settings().video)
            .unwrap_or_default();
        for kind in [Kind::V, Kind::S] {
            if !self.sends(kind) || self.keeps_codec(kind, now) {
                continue;
            }
            let local = session.st.lock().local(kind).cloned();
            let Some(local) = local else { continue };
            if self.publish(kind, &local, false).await.is_err() || kind == Kind::V {
                continue;
            }
            // The server ended the Live's sound with its parent.
            let held = self.producers.lock().remove(&Kind::Sa);
            if let Some(held) = held {
                std::thread::spawn(move || drop(held));
            }
            let audio = session.st.lock().screen_audio.clone();
            if let Some(audio) = audio {
                let _ = self.publish(Kind::Sa, &audio, false).await;
            }
        }
    }

    fn sends(&self, kind: Kind) -> bool {
        self.producers.lock().contains_key(&kind)
    }

    /// Whether the codec a running video is sent in is still the one to
    /// choose, by the settings it started with or by those of `now`.
    fn keeps_codec(&self, kind: Kind, now: logic::VideoChoice) -> bool {
        // Not under `producers`: `note_codecs` takes the locks the other way.
        let Some((held, started)) = self
            .producers
            .lock()
            .get(&kind)
            .map(|h| (h.mime.clone(), h.video))
        else {
            return false;
        };
        [started, now]
            .into_iter()
            .any(|choice| self.choose_codec(choice).is_some_and(|(m, _)| m == held))
    }

    /// The codec to send video in and whether VP9 goes in layers.
    fn choose_codec(&self, choice: logic::VideoChoice) -> Option<(String, bool)> {
        let allowed = self.codecs.lock().as_ref().map(|(v, _)| v.clone());
        let codecs = self.rtp["codecs"].as_array().cloned().unwrap_or_default();
        let chosen = logic::choose_video_codec(&codecs, allowed.as_deref(), self.hardware, choice)?;
        Some((
            chosen["mimeType"].as_str()?.to_lowercase(),
            self.hardware.vp9_svc,
        ))
    }

    async fn make_transport(
        self: &Arc<Self>,
        direction: core::Direction,
    ) -> Result<Arc<Tp>, MediaError> {
        let name = match direction {
            core::Direction::Send => "send",
            core::Direction::Recv => "recv",
        };
        let mut params = self
            .sock
            .request("transport", json!({ "direction": name }))
            .await?;
        if params["id"].is_null()
            || params["iceParameters"].is_null()
            || !params["iceCandidates"].is_array()
            || params["dtlsParameters"].is_null()
        {
            return Err(MediaError::new("invalid_transport"));
        }
        params["iceServers"] = self.ice_servers.clone();
        let device = self.device.clone();
        let (native, events) = blocking(move || core::Transport::new(&device, direction, &params))
            .await
            .ok_or_else(|| MediaError::new("connection_closed"))?
            .map_err(|e| {
                tracing::warn!("transport: {e}");
                MediaError::new("negotiation_failed")
            })?;
        let tp = Arc::new(Tp {
            native,
            direction: name,
            open: Mutex::new(HashSet::new()),
            refused: AtomicBool::new(self.closed.load(Ordering::Acquire)),
            refusal: Mutex::new(None),
        });
        let weak = Arc::downgrade(&tp);
        let seat = Arc::downgrade(self);
        let runtime = self.runtime.clone();
        std::thread::Builder::new()
            .name("gelabber-call-transport".into())
            .spawn(move || forward(weak, seat, runtime, events))
            .map_err(|_| MediaError::new("connection_closed"))?;
        Ok(tp)
    }

    async fn restart_ice(&self, direction: &str) -> Result<(), MediaError> {
        let tp = if direction == "recv" {
            self.recv.lock().clone()
        } else {
            self.send.lock().await.clone()
        };
        let tp = tp.ok_or_else(|| MediaError::new("transport_missing"))?;
        let answer = self
            .sock
            .request("restartIce", json!({ "transportId": tp.native.id() }))
            .await?;
        let ice = answer["iceParameters"].clone();
        blocking(move || tp.native.restart_ice(&ice))
            .await
            .ok_or_else(|| MediaError::new("connection_closed"))?
            .map_err(|_| MediaError::new("sdk_failed"))
    }

    /// Sends `local` as `kind`: a new producer, or the same one with a new
    /// source where the codec and epoch stay (mediasoup `replaceTrack`).
    async fn publish(
        self: &Arc<Self>,
        kind: Kind,
        local: &Local,
        paused: bool,
    ) -> Result<(), MediaError> {
        let result = self.publish_now(kind, local, paused).await;
        // `close` cannot take the send transport while a publication holds
        // it: the last one out frees it, off the runtime.
        if self.closed.load(Ordering::Acquire)
            && let Ok(mut send) = self.send.try_lock()
            && let Some(tp) = send.take()
        {
            std::thread::spawn(move || drop(tp));
        }
        result
    }

    async fn publish_now(
        self: &Arc<Self>,
        kind: Kind,
        local: &Local,
        paused: bool,
    ) -> Result<(), MediaError> {
        let mut send = self.send.lock().await;
        if self.closed.load(Ordering::Acquire) {
            return Err(MediaError::new("connection_closed"));
        }
        // Another source may have taken over the Live while this waited.
        let newest = (kind == Kind::S)
            .then(|| self.session.upgrade()?.st.lock().screen.clone())
            .flatten()
            .filter(|newest| newest.epoch == local.epoch);
        let local = newest.as_ref().unwrap_or(local);
        let can = if kind.video() {
            self.can_video
        } else {
            self.can_audio
        };
        if !can {
            return Err(MediaError::new("unsupported_codec"));
        }
        let settings = self
            .session
            .upgrade()
            .and_then(|s| s.inner())
            .map(|i| i.settings())
            .unwrap_or_default();
        let (mime, svc) = if kind.video() {
            self.choose_codec(settings.video)
                .ok_or_else(|| MediaError::new("unsupported_codec"))?
        } else {
            ("audio/opus".to_owned(), false)
        };
        let same = !kind.video() || self.keeps_codec(kind, settings.video);
        let replace = self
            .producers
            .lock()
            .get(&kind)
            .and_then(|h| (same && h.epoch == local.epoch).then(|| h.producer.clone()));
        if let Some(producer) = replace {
            let source = local.source.clone();
            let swapped = producer.clone();
            let replaced = blocking(move || swapped.lock().replace_source(&source)).await;
            return match replaced {
                Some(Ok(())) => {
                    drop(send);
                    // The new capture's size and profile set the limits.
                    self.apply_parameters_of(kind, &producer, local, &settings);
                    if kind == Kind::A {
                        // The new track took the old one's state: the gate's again.
                        if let Some(session) = self.session.upgrade()
                            && let Some(inner) = session.inner()
                        {
                            session.gate_mic(&inner);
                        }
                        self.sync_mic().await;
                    } else {
                        self.set_paused(kind, paused).await;
                    }
                    Ok(())
                }
                _ => Err(MediaError::new("sdk_failed")),
            };
        }
        let parent = match kind {
            Kind::Sa => {
                let producers = self.producers.lock();
                let screen = producers
                    .get(&Kind::S)
                    .filter(|h| h.epoch == local.epoch)
                    .ok_or_else(|| MediaError::new("missing_parent"))?;
                Some(screen.id.clone())
            }
            _ => None,
        };
        if send.is_none() {
            let tp = self.make_transport(core::Direction::Send).await?;
            *self.send_tp.lock() = Some(tp.clone());
            *send = Some(tp);
        }
        let tp = send.clone().expect("send transport");
        let old = self.producers.lock().get(&kind).map(|h| h.id.clone());
        let mut app = json!({
            "k": kind.as_str(),
            "epoch": local.epoch,
            "paused": paused,
        });
        if let Some(parent) = &parent {
            app["parent"] = parent.clone().into();
        }
        if let Some(old) = &old {
            app["expectedOldProducerId"] = old.clone().into();
        }
        if kind.video() {
            app["height"] = local.height.min(65535).into();
        }
        let mut options = json!({
            "codec": mime,
            "codecOptions": logic::codec_options(
                kind,
                settings.processing_mode,
                settings.economy_mode,
                self.audio_quality(),
            ),
            "appData": app,
        });
        if kind.video()
            && let Some(encodings) = logic::video_encodings(&mime, svc)
        {
            options["encodings"] = encodings;
        }
        if kind.video() {
            core::set_software_video_encoding(settings.video.software);
        }
        let source = local.source.clone();
        tp.refusal.lock().take();
        let produced = {
            let tp = tp.clone();
            let options = options.clone();
            blocking(move || tp.native.produce(&source, &options)).await
        };
        let producer = match produced {
            Some(Ok(producer)) => producer,
            // The SDK, not the server, refused the layers: one stream instead.
            Some(Err(e))
                if kind.video()
                    && options.get("encodings").is_some()
                    && !self.closed.load(Ordering::Acquire)
                    && tp.refusal.lock().is_none() =>
            {
                tracing::debug!("produce {kind:?} in layers: {}", logic::for_log(&e));
                options.as_object_mut().map(|o| o.remove("encodings"));
                let source = local.source.clone();
                let retry = tp.clone();
                match blocking(move || retry.native.produce(&source, &options)).await {
                    Some(Ok(producer)) => producer,
                    Some(Err(e)) => return Err(self.produce_error(&tp, &e)),
                    None => return Err(MediaError::new("connection_closed")),
                }
            }
            Some(Err(e)) => return Err(self.produce_error(&tp, &e)),
            None => return Err(MediaError::new("connection_closed")),
        };
        let id = producer.id().to_owned();
        if self.closed.load(Ordering::Acquire) {
            std::thread::spawn(move || drop(producer));
            return Err(MediaError::new("connection_closed"));
        }
        let producer = Arc::new(Mutex::new(producer));
        let previous = self.producers.lock().insert(
            kind,
            Held {
                producer: producer.clone(),
                id,
                epoch: local.epoch,
                mime,
                video: settings.video,
                paused,
                sharp: false,
            },
        );
        // The server already replaced the old producer.
        if let Some(previous) = previous {
            std::thread::spawn(move || drop(previous));
        }
        drop(send);
        if paused && kind != Kind::A {
            let _ = producer.lock().set_paused(true);
        }
        self.apply_parameters_of(kind, &producer, local, &settings);
        if kind == Kind::A {
            // Mute may have changed while the producer was made.
            self.sync_mic().await;
        }
        if kind == Kind::S {
            self.sync_screen_mode().await;
        }
        Ok(())
    }

    /// Tells the server whether the Live keeps text sharp (GEL-32), so it
    /// holds viewers on a weak download at full size; see [`tell_screen_mode`].
    async fn sync_screen_mode(&self) {
        let session = self.session.clone();
        tell_screen_mode(
            &self.screen_mode_lock,
            &self.producers,
            move || Some(session.upgrade()?.inner()?.settings().keep_text_sharp),
            |frame| self.sock.request("screenMode", frame),
        )
        .await;
    }

    /// Why a produce failed: a closed seat, else the server's answer, else
    /// the SDK.
    fn produce_error(&self, tp: &Tp, error: &core::Error) -> MediaError {
        if self.closed.load(Ordering::Acquire) {
            return MediaError::new("connection_closed");
        }
        match tp.refusal.lock().take() {
            Some(code) => MediaError(code),
            None => {
                tracing::debug!("produce: {}", logic::for_log(error));
                MediaError::new("sdk_failed")
            }
        }
    }

    /// Bitrates, rates and priorities of every sender (`VideoLimits`).
    async fn apply_parameters(self: &Arc<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let Some(inner) = session.inner() else { return };
        let settings = inner.settings();
        let held: Vec<(Kind, Arc<Mutex<core::Producer>>)> = self
            .producers
            .lock()
            .iter()
            .map(|(k, h)| (*k, h.producer.clone()))
            .collect();
        for (kind, producer) in held {
            let local = session.st.lock().local(kind).cloned();
            if let Some(local) = local {
                self.apply_parameters_of(kind, &producer, &local, &settings);
            }
        }
        self.sync_screen_mode().await;
    }

    fn apply_parameters_of(
        &self,
        kind: Kind,
        producer: &Arc<Mutex<core::Producer>>,
        local: &Local,
        settings: &CallSettings,
    ) {
        let producer = producer.lock();
        let Ok(current) = producer.parameters() else {
            return;
        };
        let parameters = if kind.video() {
            let profile_id = if kind == Kind::V {
                &settings.camera_profile
            } else {
                &settings.screen_profile
            };
            let profile = logic::capture_size(kind == Kind::S, profile_id);
            let profiles = self.video_profiles(settings);
            let shares = logic::allocate_video_bitrates(
                &profiles.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
                settings.video_upload_limit,
                settings.economy_mode,
            );
            let share = profiles
                .iter()
                .position(|(k, _)| *k == kind)
                .and_then(|i| shares.get(i).copied().flatten());
            let state = local.source.state().unwrap_or(Value::Null);
            let width = state["width"].as_u64().unwrap_or(0) as u32;
            let height = state["height"].as_u64().unwrap_or(0) as u32;
            let mode =
                (kind == Kind::S).then(|| logic::ScreenMode::from_sharp(settings.keep_text_sharp));
            logic::video_parameters(&current, profile, width, height, share, mode)
        } else {
            let bitrate = logic::audio_bitrate(
                kind,
                settings.processing_mode,
                settings.economy_mode,
                self.audio_quality(),
            );
            logic::audio_parameters(&current, bitrate)
        };
        let mut applied = producer.set_parameters(&parameters);
        drop(producer);
        if kind == Kind::S {
            let fps = logic::capture_size(true, &settings.screen_profile).fps;
            applied = applied.and(local.source.set_fps(fps));
            if let Some(inner) = self.session.upgrade().and_then(|s| s.inner()) {
                inner.write(|s| s.live_quality_waits = applied.is_err());
            }
        }
        if let Err(e) = applied {
            tracing::debug!("sender parameters {kind:?}: {}", logic::for_log(&e));
        }
    }

    /// The audio quality of the call's channel (GEL-158).
    fn audio_quality(&self) -> AudioQuality {
        self.session
            .upgrade()
            .and_then(|session| session.inner())
            .map(|inner| inner.read(|s| s.audio_quality))
            .unwrap_or_default()
    }

    fn video_profiles(&self, settings: &CallSettings) -> Vec<(Kind, logic::StreamProfile)> {
        let producers = self.producers.lock();
        [Kind::V, Kind::S]
            .into_iter()
            .filter(|k| producers.contains_key(k))
            .map(|k| {
                let id = if k == Kind::V {
                    &settings.camera_profile
                } else {
                    &settings.screen_profile
                };
                (k, logic::stream_profile(id))
            })
            .collect()
    }

    /// Pauses or resumes the microphone's producer as mute and deafen are
    /// now, in order with the other calls of this.
    async fn sync_mic(&self) {
        let _turn = self.pause_lock.lock().await;
        let Some(inner) = self.session.upgrade().and_then(|s| s.inner()) else {
            return;
        };
        let (muted, deafened) = inner.read(|s| (s.mic_muted(), s.deafened));
        let paused = logic::mic_switches(muted, deafened, true).paused;
        self.set_paused(Kind::A, paused).await;
    }

    /// Queues a `w` behind the ones given before it. Each step counts: an
    /// off already dropped the stream here, so the server must see it too.
    fn queue_watch(self: &Arc<Self>, user: Uuid, on: bool) {
        self.queue("w", json!({ "u": user, "k": "s", "on": on }));
    }

    /// Queues what changed for the media server to leave out the cameras of
    /// `hidden`.
    fn hide_cameras(self: &Arc<Self>, hidden: HashSet<Uuid>) {
        let changes = self.hidden_cameras.lock().change(hidden);
        for (user, on) in changes {
            self.queue("w", json!({ "u": user, "k": "v", "on": on }));
        }
    }

    /// Queues a request about watching behind the ones given before it.
    fn queue(self: &Arc<Self>, method: &'static str, data: Value) {
        self.watch_queue.lock().push_back((method, data));
        let seat = self.clone();
        self.runtime.spawn(async move {
            let _turn = seat.watch_lock.lock().await;
            let Some((method, data)) = seat.watch_queue.lock().pop_front() else {
                return;
            };
            if let Err(e) = seat.sock.request(method, data).await {
                tracing::debug!("{method}: {e}");
            }
        });
    }

    /// Pauses or resumes a producer here (not the microphone's) and on the
    /// server.
    async fn set_paused(&self, kind: Kind, paused: bool) {
        let (producer, id, changed) = {
            let mut producers = self.producers.lock();
            let Some(held) = producers.get_mut(&kind) else {
                return;
            };
            let changed = held.paused != paused;
            held.paused = paused;
            (held.producer.clone(), held.id.clone(), changed)
        };
        // The microphone's track belongs to its gate: libmediasoupclient's
        // resume would enable it with push-to-talk closed.
        if kind != Kind::A {
            let _ = producer.lock().set_paused(paused);
        }
        if !changed {
            return;
        }
        let op = if paused {
            "pauseProducer"
        } else {
            "resumeProducer"
        };
        if let Err(e) = self.sock.request(op, json!({ "producerId": id })).await {
            tracing::debug!("{op}: {e}");
        }
    }

    async fn close_source(&self, kind: Kind) {
        let held = self.producers.lock().remove(&kind);
        let Some(held) = held else { return };
        let id = held.id.clone();
        let _ = blocking(move || drop(held)).await;
        let _ = self
            .sock
            .request("closeProducer", json!({ "producerId": id }))
            .await;
    }

    fn handle_event(self: Arc<Self>, frame: Value) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let op = frame["op"].as_str().unwrap_or_default();
        match op {
            "producerClosed" => {
                let id = frame["producerId"].as_str().unwrap_or_default();
                let epoch = frame["epoch"].as_str().and_then(|e| e.parse::<Uuid>().ok());
                let mut producers = self.producers.lock();
                let kinds: Vec<Kind> = producers
                    .iter()
                    .filter(|(_, h)| h.id == id && Some(h.epoch) == epoch)
                    .map(|(k, _)| *k)
                    .collect();
                for kind in kinds {
                    if let Some(held) = producers.remove(&kind) {
                        std::thread::spawn(move || drop(held));
                    }
                }
                return;
            }
            "codecs" => {
                self.note_codecs(&frame);
                return;
            }
            "consumerClosed" => {
                let id = frame["consumerId"].as_str().unwrap_or_default().to_owned();
                let generation = frame["generation"].as_str().unwrap_or_default();
                let key = consumer_key(&id, generation);
                self.remember_closed(key.clone());
                self.queued.lock().retain(|q| {
                    consumer_key(
                        q["consumerId"].as_str().unwrap_or_default(),
                        q["generation"].as_str().unwrap_or_default(),
                    ) != key
                });
                let matches = self
                    .consumers
                    .lock()
                    .get(&id)
                    .is_some_and(|r| r.generation == generation);
                if matches {
                    self.remove_consumer(&id);
                }
                return;
            }
            _ => {}
        }
        let Some(id) = frame["consumerId"].as_str().map(str::to_owned) else {
            return;
        };
        let generation = frame["generation"].as_str().unwrap_or_default().to_owned();
        let key = consumer_key(&id, &generation);
        if self.removed.lock().contains(&key) {
            return;
        }
        {
            // Decided under the queue's lock, which `run_seat` drains it under.
            let mut queued = self.queued.lock();
            if self.recv.lock().is_none() {
                if let Some(slot) = queued.iter_mut().find(|q| {
                    q["op"] == op
                        && q["consumerId"] == id.as_str()
                        && q["generation"] == generation.as_str()
                }) {
                    *slot = frame;
                } else if queued.len() < 3 * 1024 {
                    queued.push(frame);
                }
                return;
            }
        }
        if op == "consumer" {
            {
                let mut pending = self.pending.lock();
                if pending.contains(&key) || self.consumers.lock().contains_key(&id) {
                    return;
                }
                pending.insert(key.clone());
            }
            let runtime = self.runtime.clone();
            runtime.spawn(async move {
                let made = {
                    let _turn = self.consume_lock.lock().await;
                    self.consume(&frame).await
                };
                match made {
                    Made::Ready(k, owner) => {
                        self.consumer_ready(&id, &generation, k, owner).await;
                    }
                    Made::Failed => self.consumer_failed(&id, &generation).await,
                    Made::Dropped => {}
                }
                self.pending.lock().remove(&key);
            });
            return;
        }
        let mut consumers = self.consumers.lock();
        let Some(received) = consumers.get_mut(&id) else {
            // For a consumer still being made: `consume` applies it, which
            // takes the queue under the consumers' lock too.
            self.queued.lock().push(frame);
            return;
        };
        if received.generation == generation {
            received.follow(&frame);
        }
    }

    fn remember_closed(&self, key: String) {
        let mut removed = self.removed.lock();
        removed.insert(key);
        if removed.len() > 256 {
            let pending = self.pending.lock();
            if let Some(old) = removed.iter().find(|k| !pending.contains(*k)).cloned() {
                removed.remove(&old);
            }
        }
    }

    /// Makes a consumer and puts it in `consumers`.
    async fn consume(self: &Arc<Self>, event: &Value) -> Made {
        let id = event["consumerId"].as_str().unwrap_or_default().to_owned();
        let generation = event["generation"].as_str().unwrap_or_default().to_owned();
        let key = consumer_key(&id, &generation);
        if self.closed.load(Ordering::Acquire)
            || self.removed.lock().contains(&key)
            || self.consumers.lock().contains_key(&id)
        {
            return Made::Dropped;
        }
        let Some(session) = self.session.upgrade() else {
            return Made::Dropped;
        };
        let Some(inner) = session.inner() else {
            return Made::Dropped;
        };
        let k = event["k"].as_str().and_then(Kind::parse);
        let owner = event["owner"].as_str().and_then(|o| o.parse::<Uuid>().ok());
        let media = event["kind"].as_str().unwrap_or_default();
        let (Some(k), Some(owner)) = (k, owner) else {
            return Made::Failed;
        };
        if media != k.media() || (k == Kind::Sa && event["parent"].as_str().is_none()) {
            return Made::Failed;
        }
        // A Live no longer watched: the server closes it after the `w`.
        if !self.wanted(k, owner) {
            return Made::Dropped;
        }
        let Some(recv) = self.recv.lock().clone() else {
            return Made::Dropped;
        };
        let params = json!({
            "id": id,
            "producerId": event["producerId"],
            "kind": media,
            "rtpParameters": event["rtpParameters"],
        });
        let consumed = blocking(move || recv.native.consume(&params)).await;
        let mut consumer = match consumed {
            Some(Ok(consumer)) => consumer,
            other => {
                if let Some(Err(e)) = other {
                    tracing::debug!("consume {id}: {}", logic::for_log(&e));
                }
                return if logic::reports_consumer_failure(self.wanted(k, owner), None) {
                    Made::Failed
                } else {
                    Made::Dropped
                };
            }
        };
        let settings = inner.settings();
        let deafened = inner.read(CallState::headset_closed);
        let kind = if media == "video" { "video" } else { "audio" };
        let paused = event["paused"].as_bool().unwrap_or(false);
        let mut sink = None;
        let mut played = None;
        if kind == "audio" {
            let volume = received_volume(k, owner, &inner, &settings, deafened);
            played = consumer.set_volume(volume).is_ok().then_some(volume);
        } else if let Some(video) = picture_key(k, owner) {
            // The sink before `consumerReady` resumes it: the first key
            // frame reaches it.
            let request = sink_request(&inner, video);
            let _ = consumer.set_video_sink_limits(limits(request));
            let flag = inner.open_sink(video);
            sink = Some(flag.clone());
            let _ = consumer.set_video_sink(Some(frame_sink(&session.call, video, flag, None)));
        }
        if paused {
            let _ = consumer.set_paused(true);
        }
        let mut received = Received {
            consumer: Arc::new(Mutex::new(consumer)),
            owner,
            k,
            generation: generation.clone(),
            kind,
            paused,
            sink,
            played,
        };
        let gone = !self.wanted(k, owner)
            || self.closed.load(Ordering::Acquire)
            || self.removed.lock().contains(&key);
        if gone {
            std::thread::spawn(move || drop(received));
            return Made::Dropped;
        }
        {
            let mut consumers = self.consumers.lock();
            // What came while it was made, before anything newer reaches it
            // in the map (GEL-822).
            for event in self.take_queued(&id, &generation) {
                received.follow(&event);
            }
            received.place(&inner, &inner.settings());
            received.duck(&session.ducking.lock());
            consumers.insert(id.clone(), received);
        }
        Made::Ready(k, owner)
    }

    /// Tells the server that a consumer is made, which starts its media.
    async fn consumer_ready(&self, id: &str, generation: &str, k: Kind, owner: Uuid) {
        // Closed and announced again meanwhile, `id` is another consumer.
        let held = || {
            self.consumers
                .lock()
                .get(id)
                .is_some_and(|r| r.generation == generation)
        };
        let ready = {
            let _open = self.consumer_requests.acquire().await;
            if !held() {
                return;
            }
            self.sock
                .request(
                    "consumerReady",
                    json!({ "consumerId": id, "generation": generation }),
                )
                .await
        };
        if let Err(e) = ready {
            tracing::debug!("consumerReady {id}: {e}");
            // Dropped here meanwhile (a watch switched off) or closed by the
            // server: no failure of this client's to count.
            if !held() {
                return;
            }
            self.remove_consumer(id);
            if logic::reports_consumer_failure(self.wanted(k, owner), Some(e.code())) {
                self.consumer_failed(id, generation).await;
            }
        }
    }

    /// The queued events of one consumer, oldest first.
    fn take_queued(&self, id: &str, generation: &str) -> Vec<Value> {
        let mut queued = self.queued.lock();
        let (mine, rest) = queued
            .drain(..)
            .partition(|q| q["consumerId"] == id && q["generation"] == generation);
        *queued = rest;
        mine
    }

    /// Whether this client still wants `owner`'s `k`: a Live and its sound
    /// only while watched.
    fn wanted(&self, k: Kind, owner: Uuid) -> bool {
        if !matches!(k, Kind::S | Kind::Sa) {
            return true;
        }
        self.session
            .upgrade()
            .is_some_and(|s| s.st.lock().watching.contains(&owner))
    }

    async fn consumer_failed(&self, id: &str, generation: &str) {
        let _open = self.consumer_requests.acquire().await;
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let _ = self
            .sock
            .request(
                "consumerFailed",
                json!({ "consumerId": id, "generation": generation }),
            )
            .await;
    }

    fn remove_consumer(&self, id: &str) {
        let Some(received) = self.consumers.lock().remove(id) else {
            return;
        };
        let session = self.session.upgrade();
        if let Some(inner) = session.as_ref().and_then(|s| s.inner()) {
            received.close_sink(&inner);
        }
        let live = (received.k == Kind::S).then_some(received.owner);
        // Removing the sink waits for a frame in delivery.
        std::thread::spawn(move || drop(received));
        if let (Some(session), Some(owner)) = (session, live) {
            session.live_media_ended(owner);
        }
    }
}

/// Hands a transport's requests to the media server and its connection
/// state to the session, until the transport is freed.
fn forward(
    tp: Weak<Tp>,
    seat: Weak<Seat>,
    runtime: tokio::runtime::Handle,
    events: std::sync::mpsc::Receiver<core::TransportEvent>,
) {
    for event in events {
        let Some(transport) = tp.upgrade() else {
            continue;
        };
        let Some(owner) = seat.upgrade() else {
            if let core::TransportEvent::Connect { request, .. }
            | core::TransportEvent::Produce { request, .. } = event
            {
                transport.refuse(request, "connection_closed");
            }
            continue;
        };
        match event {
            core::TransportEvent::Connect {
                request,
                dtls_parameters,
            } => {
                if !transport.ask(request) {
                    continue;
                }
                runtime.spawn(async move {
                    let answer = owner
                        .sock
                        .request(
                            "connect",
                            json!({ "transportId": transport.native.id(), "dtls": dtls_parameters }),
                        )
                        .await;
                    transport.answer(request, answer.map(|_| json!({})).map_err(|e| e.0));
                });
            }
            core::TransportEvent::Produce {
                request,
                rtp_parameters,
                app_data,
                ..
            } => {
                if !transport.ask(request) {
                    continue;
                }
                runtime.spawn(async move {
                    let mut data = json!({
                        "k": app_data["k"],
                        "rtp": rtp_parameters,
                        "epoch": app_data["epoch"],
                        "paused": app_data["paused"].as_bool().unwrap_or(false),
                    });
                    for field in ["parent", "expectedOldProducerId", "height"] {
                        if !app_data[field].is_null() {
                            data[field] = app_data[field].clone();
                        }
                    }
                    let answer = owner.sock.request("produce", data).await;
                    let answer = match answer {
                        Ok(result) => match result["producerId"].as_str() {
                            Some(id) => Ok(json!({ "id": id })),
                            None => Err("invalid_producer".to_owned()),
                        },
                        Err(e) => Err(e.0),
                    };
                    transport.answer(request, answer);
                });
            }
            core::TransportEvent::ConnectionState(state) => {
                owner
                    .states
                    .lock()
                    .insert(transport.direction, state.clone());
                let direction = transport.direction;
                let generation = owner.generation;
                if let Some(session) = owner.session.upgrade() {
                    runtime.spawn(async move {
                        session.on_transport_state(generation, direction, &state);
                    });
                }
            }
        }
    }
}

/// Stops a capture off the runtime: its end waits for its thread.
fn drop_source(source: core::Source) {
    std::thread::spawn(move || {
        let _ = source.set_video_sink(None);
        drop(source);
    });
}

/// The height of a capture's first picture. `None` when it ended or showed
/// nothing in time: a minimised window may never deliver one.
async fn first_picture(source: &core::Source) -> Option<u32> {
    let deadline = Instant::now() + FIRST_PICTURE;
    loop {
        let state = source.state().ok()?;
        if state["state"] != "live" || Instant::now() > deadline {
            return None;
        }
        if state["frames"].as_u64().is_some_and(|frames| frames > 0) {
            return state["height"].as_u64().map(|h| h as u32);
        }
        tokio::time::sleep(FIRST_PICTURE_POLL).await;
    }
}

#[cfg(test)]
mod tests_consumer;
#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests_rejoin;
#[cfg(test)]
mod tests_seat;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Cue;
    use crate::{Call, LiveLevel};

    pub(super) fn offline() -> Call {
        Call::new(Client::new("http://127.0.0.1:9").expect("client"))
    }

    /// A join that found no audio device keeps no engine, so the next one
    /// tries again (a sound server started meanwhile, GEL-505); a made
    /// engine is kept.
    #[test]
    fn an_engine_that_could_not_start_is_tried_again() {
        let media = Media::default();
        let refused = media.engine_made_by(|| Err(core::Error::NoAudioDevice));
        assert!(matches!(refused, Err(core::Error::NoAudioDevice)));
        let made = media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("the second try makes an engine");
        drop(made);
        let kept = media.engine_made_by(|| panic!("a made engine is kept"));
        assert!(kept.is_ok());
    }

    /// GEL-494: the app's sounds are for the call's output from its start
    /// until it is left, so the sound for leaving is not.
    #[test]
    fn sounds_are_for_the_calls_output_until_it_is_left() {
        let call = offline();
        let media = &call.inner.media;
        media
            .engine_made_by(|| core::Engine::new(core::Audio::Dummy))
            .expect("an engine");
        assert!(media.call_output().is_none(), "an engine without a call");
        let _session = session(&call);
        let output = media.call_output().expect("the call's output");
        assert!(
            output.play(&[0.0; 480], 48_000).is_none(),
            "it plays nobody"
        );
        leave(&call.inner);
        assert!(media.call_output().is_none(), "left");
    }

    /// A session as `join` leaves it, without its media connection.
    pub(super) fn session(call: &Call) -> Arc<Session> {
        let session = Arc::new(Session {
            call: Arc::downgrade(&call.inner),
            server: Uuid::new_v4(),
            channel: Uuid::new_v4(),
            me: Uuid::new_v4(),
            sign_in: 0,
            fake: true,
            fake_silent: false,
            fake_screen: true,
            st: Mutex::new(St::default()),
            stopped: AtomicBool::new(false),
            gating: Mutex::new(()),
            switching: tokio::sync::Mutex::new(()),
            seats: AtomicU64::new(0),
            ducking: Mutex::default(),
        });
        *call.inner.media.session.lock() = Some(session.clone());
        session
    }

    impl ScreenTold for Option<(String, bool)> {
        fn screen(&mut self) -> Option<(&str, &mut bool)> {
            self.as_mut().map(|(id, sharp)| (id.as_str(), sharp))
        }
    }

    /// A screen producer and the mode confirmed for it.
    type Told = Mutex<Option<(String, bool)>>;

    fn told(id: &str) -> Told {
        Mutex::new(Some((id.to_owned(), false)))
    }

    /// [`tell_screen_mode`] for the producer in `state`, wanting `wanted`
    /// when its turn comes; `sent` keeps the producer and mode of each
    /// request, which answers with `answer`.
    async fn tell(
        turn: &tokio::sync::Mutex<()>,
        state: &Told,
        sent: &Mutex<Vec<(String, bool)>>,
        wanted: impl FnOnce() -> bool,
        answer: impl std::future::Future<Output = Result<Value, MediaError>>,
    ) {
        tell_screen_mode(
            turn,
            state,
            || Some(wanted()),
            |frame| {
                let id = frame["producerId"].as_str().expect("producerId").to_owned();
                sent.lock()
                    .push((id, frame["sharp"].as_bool().expect("sharp")));
                answer
            },
        )
        .await;
    }

    fn sent(list: &[(&str, bool)]) -> Vec<(String, bool)> {
        list.iter()
            .map(|(id, sharp)| ((*id).to_owned(), *sharp))
            .collect()
    }

    /// A `screenMode` that failed leaves the mode untold, so the next call
    /// sends it again; once the server answered, the same mode is not sent
    /// again (GEL-415).
    #[test]
    fn a_failed_screen_mode_is_sent_again() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let turn = tokio::sync::Mutex::new(());
        let state = told("p1");
        let log = Mutex::new(Vec::new());
        rt.block_on(async {
            let timeout = async { Err(MediaError::new("timeout")) };
            tell(&turn, &state, &log, || true, timeout).await;
            assert_eq!(
                *state.lock(),
                Some(("p1".into(), false)),
                "a failed request counts as told"
            );
            tell(&turn, &state, &log, || true, async { Ok(Value::Null) }).await;
            tell(&turn, &state, &log, || true, async { Ok(Value::Null) }).await;
        });
        assert_eq!(*log.lock(), sent(&[("p1", true), ("p1", true)]));
        assert_eq!(*state.lock(), Some(("p1".into(), true)));
    }

    /// The switch goes from smooth to sharp and back while sharp's request
    /// is on its way: the next call reads the setting when its turn comes,
    /// after sharp's answer, and sends smooth, so the server ends where the
    /// switch is.
    #[test]
    fn a_screen_mode_waits_for_the_one_on_its_way() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let turn = tokio::sync::Mutex::new(());
        let state = told("p1");
        let log = Mutex::new(Vec::new());
        let setting = std::sync::atomic::AtomicBool::new(true);
        let wanted = || setting.load(Ordering::SeqCst);
        let (open, gate) = tokio::sync::oneshot::channel::<()>();
        rt.block_on(async {
            let sharp = tell(&turn, &state, &log, wanted, async {
                let _ = gate.await;
                Ok(Value::Null)
            });
            // Called while sharp was still the setting, as a produce does.
            let next = tell(&turn, &state, &log, wanted, async { Ok(Value::Null) });
            let answer = async {
                tokio::task::yield_now().await;
                setting.store(false, Ordering::SeqCst);
                let _ = open.send(());
            };
            tokio::join!(sharp, next, answer);
        });
        assert_eq!(*log.lock(), sent(&[("p1", true), ("p1", false)]));
        assert_eq!(*state.lock(), Some(("p1".into(), false)));
    }

    /// A new screen producer replaces the old one while sharp's request for
    /// the old one is on its way: its answer is not the new one's, so the
    /// new producer is told sharp too.
    #[test]
    fn an_answer_for_a_replaced_producer_is_not_the_new_ones() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        let turn = tokio::sync::Mutex::new(());
        let state = told("p1");
        let log = Mutex::new(Vec::new());
        let (open, gate) = tokio::sync::oneshot::channel::<()>();
        rt.block_on(async {
            let old = tell(&turn, &state, &log, || true, async {
                let _ = gate.await;
                Ok(Value::Null)
            });
            let replaced = async {
                tokio::task::yield_now().await;
                *state.lock() = Some(("p2".to_owned(), false));
                let _ = open.send(());
            };
            tokio::join!(old, replaced);
            tell(&turn, &state, &log, || true, async { Ok(Value::Null) }).await;
        });
        assert_eq!(*log.lock(), sent(&[("p1", true), ("p2", true)]));
        assert_eq!(*state.lock(), Some(("p2".into(), true)));
    }

    #[test]
    fn muting_what_is_muted_plays_no_cue() {
        let call = offline();
        let session = session(&call);
        call.set_muted(true);
        call.set_muted(true);
        call.set_muted(false);
        call.set_muted(false);
        assert_eq!(
            call.inner.player.played(),
            vec![Cue::MuteSelf, Cue::UnmuteSelf]
        );
        session.stop();
    }

    #[test]
    fn a_refused_request_of_a_half_built_seat_builds_a_new_one() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        session.on_media_error(1, "unavailable", logic::MediaStage::Building);
        let st = session.st.lock();
        assert!(st.rebuilding, "a rebuild is planned");
        assert_eq!(st.attempts, 1);
        drop(st);
        session.stop();
    }

    /// A call for the notice of a silent microphone: in a channel with a
    /// live microphone on `device`, alone or with someone else.
    struct SilentCall {
        call: Call,
        session: Arc<Session>,
        now: Instant,
    }

    impl SilentCall {
        fn new(device: &str, alone: bool) -> Self {
            let call = offline();
            let session = session(&call);
            let other = Uuid::new_v4();
            let person = |user, me| Participant {
                user,
                me,
                volume: 1.0,
                ..Participant::default()
            };
            call.inner.write(|s| {
                s.channel = Some(session.channel);
                s.mic = MicStatus::Live;
                s.mic_input = Some(device.to_owned());
                s.participants = vec![person(session.me, true)];
                if !alone {
                    s.participants.push(person(other, false));
                }
            });
            Self {
                call,
                session,
                now: Instant::now(),
            }
        }

        /// `time` of a capture at `level`, looked at every 500 ms as
        /// `measure` does; whether the notice shows then. `default` answers
        /// the question for the system's default microphone.
        fn run(
            &mut self,
            time: Duration,
            level: f64,
            default: &dyn Fn() -> Option<String>,
        ) -> bool {
            let mut passed = Duration::ZERO;
            while passed < time {
                passed += Duration::from_millis(500);
                self.now += Duration::from_millis(500);
                self.session
                    .note_silent_mic(&self.call.inner, Some(level), default, self.now);
            }
            self.call
                .inner
                .read(|s| s.mic_silent && !s.mic_silent_dismissed)
        }
    }

    const DEAD: f64 = -100.0;
    const NOT_ASKED: &dyn Fn() -> Option<String> = &|| panic!("the listing was asked");
    const TEN_SECONDS: Duration = Duration::from_secs(10);

    /// GEL-515 (F5): 8 seconds on the clock, alone or with others in the
    /// call, whether anyone speaks; a signal then says so briefly.
    #[test]
    fn a_silent_microphone_is_noticed_after_eight_seconds_whoever_speaks() {
        for alone in [true, false] {
            let mut call = SilentCall::new("headset", alone);
            assert!(!call.run(Duration::from_secs(7), DEAD, NOT_ASKED));
            assert!(call.run(Duration::from_secs(2), DEAD, NOT_ASKED));
            // A signal takes the notice away and says it sends again.
            assert!(!call.run(Duration::from_secs(1), -40.0, NOT_ASKED));
            assert!(call.call.inner.read(|s| s.mic_back && !s.mic_silent));
            assert!(!call.run(Duration::from_secs(4), -40.0, NOT_ASKED));
            assert!(!call.call.inner.read(|s| s.mic_back), "gone after 4 s");
        }
    }

    /// A microphone that is meant to be closed is not a silent one: muted,
    /// deafened, push-to-talk with its key up, or none captured.
    #[test]
    fn a_closed_microphone_is_no_silent_one() {
        let closed = |close: &dyn Fn(&Call)| {
            let mut call = SilentCall::new("headset", true);
            close(&call.call);
            let silent = call.run(TEN_SECONDS, DEAD, NOT_ASKED);
            // Open again, the same silence is noticed: the case above
            // differs in nothing else.
            let mut open = SilentCall::new("headset", true);
            assert!(open.run(TEN_SECONDS, DEAD, NOT_ASKED));
            silent
        };
        assert!(!closed(&|call| call.inner.write(|s| s.muted = true)));
        assert!(!closed(&|call| call.inner.write(|s| s.deafened = true)));
        assert!(!closed(&|call| {
            let mut settings = call.settings();
            settings.push_to_talk = true;
            call.set_settings(settings);
        }));
        assert!(!closed(&|call| call
            .inner
            .write(|s| s.mic = MicStatus::Unavailable)));
        assert!(!closed(&|call| call.inner.write(|s| s.mic_input = None)));
    }

    /// Design review F6: on push-to-talk the time its key holds the
    /// microphone open counts, across presses; the gate tells the session.
    #[test]
    fn push_to_talk_counts_while_its_key_holds_the_microphone_open() {
        let mut call = SilentCall::new("headset", true);
        let mut settings = call.call.settings();
        settings.push_to_talk = true;
        settings.ptt_release_delay_ms = 0;
        call.call.set_settings(settings);
        assert!(!call.run(TEN_SECONDS, DEAD, NOT_ASKED), "the key is up");
        call.call.push_to_talk(true);
        assert!(!call.run(Duration::from_secs(4), DEAD, NOT_ASKED));
        call.call.push_to_talk(false);
        assert!(!call.run(TEN_SECONDS, DEAD, NOT_ASKED));
        call.call.push_to_talk(true);
        assert!(!call.run(Duration::from_secs(3), DEAD, NOT_ASKED));
        assert!(
            call.run(Duration::from_secs(2), DEAD, NOT_ASKED),
            "the holds add up"
        );
        // Let go, it stays: nothing came yet.
        call.call.push_to_talk(false);
        assert!(call.run(TEN_SECONDS, DEAD, NOT_ASKED));
    }

    /// The capture from the system default keeps its name when the user
    /// makes another microphone the default: the listing is asked while the
    /// notice or its mark shows, and a new name there brings a notice that
    /// was put away back after the new default's own 8 s.
    #[test]
    fn a_new_system_default_is_another_microphone() {
        let name = Mutex::new("default: headset");
        let asked = AtomicU64::new(0);
        let default = || {
            asked.fetch_add(1, Ordering::Relaxed);
            Some((*name.lock()).to_owned())
        };
        let mut call = SilentCall::new("", true);
        assert!(!call.run(Duration::from_secs(7), DEAD, NOT_ASKED));
        assert!(call.run(Duration::from_secs(2), DEAD, &default));
        call.session.st.lock().silent_mic.dismiss();
        assert!(
            !call.run(Duration::from_secs(1), DEAD, &default),
            "put away"
        );
        *name.lock() = "default: webcam";
        assert!(!call.run(Duration::from_secs(7), DEAD, &default));
        assert!(
            call.run(Duration::from_secs(7), DEAD, &default),
            "the new default sends nothing either"
        );
        let questions = asked.load(Ordering::Relaxed);
        assert!(
            (2..=4).contains(&questions),
            "{questions} questions in 24 s"
        );
        // Gone with a signal, nothing is asked: a new silent stretch brings
        // the notice back by itself.
        assert!(!call.run(Duration::from_secs(1), -40.0, &default));
        assert!(!call.run(Duration::from_secs(6), DEAD, NOT_ASKED));

        // A chosen microphone has its own name; nothing is asked.
        let mut chosen = SilentCall::new("headset", true);
        assert!(chosen.run(TEN_SECONDS, DEAD, NOT_ASKED));
        assert!(chosen.run(TEN_SECONDS, DEAD, NOT_ASKED));
    }

    /// A call that ended has put its notice away; a look that was under
    /// way does not bring it back.
    #[test]
    fn a_call_that_ended_shows_no_silent_microphone() {
        let mut call = SilentCall::new("headset", true);
        assert!(call.run(TEN_SECONDS, DEAD, NOT_ASKED));
        call.session.stopped.store(true, Ordering::Release);
        call.call.inner.write(|s| s.mic_silent = false);
        assert!(!call.run(Duration::from_secs(1), DEAD, NOT_ASKED));
    }

    #[test]
    fn a_seat_revoked_again_and_again_ends_with_a_retry_offer() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        call.inner.write(|s| s.channel = Some(session.channel));
        let mut settings = call.settings();
        settings.push_to_talk = true;
        call.set_settings(settings);
        assert!(!call.inner.read(|s| s.push_to_talk_open));
        // Each new seat would connect and reset `attempts`; the bound holds.
        for _ in 0..3 {
            session.on_media_error(1, "gone", logic::MediaStage::Seat);
            session.st.lock().attempts = 0;
            assert!(call.inner.media.current().is_some());
        }
        session.on_media_error(1, "unauthorized", logic::MediaStage::Seat);
        assert!(call.inner.media.current().is_none());
        let (status, lost) = call.inner.read(|s| (s.status.clone(), s.lost_call));
        // The servers disagree: no refusal of the person (GEL-237).
        assert_eq!(
            status,
            CallStatus::Failed("Verbindung getrennt. Tritt noch einmal bei.".into())
        );
        assert_eq!(
            lost,
            Some(crate::LostCall {
                server: session.server,
                channel: session.channel,
                cause: logic::LostCause::SeatConflict,
            })
        );
        assert!(
            call.inner.read(|s| s.push_to_talk_open),
            "no gate outside a call"
        );
    }

    #[test]
    fn an_unauthorized_seat_gets_one_new_ticket() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        session.on_media_error(1, "unauthorized", logic::MediaStage::Seat);
        assert!(session.st.lock().rebuilding, "a new seat, not the end");
        assert!(call.inner.media.current().is_some());
        // The seat on the new ticket is refused as well: the call ends.
        session.on_media_error(1, "unauthorized", logic::MediaStage::Join);
        assert!(call.inner.media.current().is_none());
        // The media server's no, not a sign-in error.
        assert_eq!(
            call.inner.read(|s| s.status.clone()),
            CallStatus::Failed("Nicht verbunden. Tritt noch einmal bei.".into())
        );
    }

    #[test]
    fn a_kick_ends_the_call_without_a_sign_in_error() {
        let call = offline();
        let session = session(&call);
        let client = call.client().clone();
        client.voice_join(session.server, session.channel);
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.with_state(|s| s.voice_self.channel) != Some(session.channel) {
            assert!(Instant::now() < deadline, "the client took the seat");
            std::thread::sleep(Duration::from_millis(10));
        }
        call.inner.write(|s| {
            s.status = CallStatus::Connected;
            s.channel = Some(session.channel);
        });
        let mut settings = call.settings();
        settings.push_to_talk = true;
        call.set_settings(settings);
        assert!(!call.inner.read(|s| s.push_to_talk_open), "the key is up");
        // Another server's frame: the call stays.
        let other = GatewayEvent::Frame(ServerFrame::Err {
            e: "kicked".into(),
            r: None,
            s: Some(Uuid::new_v4()),
            c: None,
        });
        call.on_gateway(&other);
        assert!(call.inner.media.current().is_some());
        // The client dropped the seat (`removed_from`): the call leaves.
        client.voice_leave();
        while client.with_state(|s| s.voice_self.channel).is_some() {
            assert!(Instant::now() < deadline, "the client left the seat");
            std::thread::sleep(Duration::from_millis(10));
        }
        let kicked = GatewayEvent::Frame(ServerFrame::Err {
            e: "kicked".into(),
            r: None,
            s: Some(session.server),
            c: None,
        });
        call.on_gateway(&kicked);
        assert!(call.inner.media.current().is_none());
        assert_eq!(call.inner.read(|s| s.status.clone()), CallStatus::default());
        assert!(session.stopped.load(Ordering::Acquire));
        // Out of the call, push-to-talk no longer holds the microphone shut.
        assert!(call.inner.read(|s| s.push_to_talk_open));
    }

    /// GEL-113: the gateway refuses the join for a timeout this client did
    /// not know of yet: the call ends and says so.
    #[test]
    fn a_join_refused_for_a_timeout_ends_the_call() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let call = offline();
        let session = session(&call);
        session.st.lock().awaiting_join = true;
        call.on_gateway(&GatewayEvent::Frame(ServerFrame::Err {
            e: "timed_out".into(),
            r: None,
            s: Some(session.server),
            c: Some(session.channel),
        }));
        assert!(call.inner.media.current().is_none());
        assert!(session.stopped.load(Ordering::Acquire));
        assert_eq!(
            call.take_notices(),
            ["Du hast auf diesem Server eine Auszeit."]
        );
    }

    /// GEL-215: each Live plays at "Live-Ton" times its own level, up to
    /// 400 %, and its person's voice does not move with it.
    #[test]
    fn a_live_has_its_own_level_on_top_of_live_ton() {
        let call = offline();
        let [ada, bea] = [1, 2].map(Uuid::from_u128);
        let level = |volume, muted| LiveLevel { volume, muted };
        let played = |k, user, stream_volume| {
            let settings = CallSettings {
                stream_volume,
                ..CallSettings::default()
            };
            received_volume(k, user, &call.inner, &settings, false)
        };
        call.set_live_levels(HashMap::from([(ada, level(1.5, false))]));
        assert_eq!(played(Kind::Sa, ada, 0.5), 0.75);
        assert_eq!(played(Kind::Sa, bea, 0.5), 0.5);
        assert_eq!(played(Kind::Sa, ada, 4.0), 4.0);
        assert_eq!(played(Kind::A, ada, 0.5), 1.0);
        call.set_live_levels(HashMap::from([(ada, level(1.5, true))]));
        assert_eq!(played(Kind::Sa, ada, 0.5), 0.0);
        assert_eq!(played(Kind::Sa, bea, 0.5), 0.5);
        assert_eq!(played(Kind::A, ada, 0.5), 1.0);
    }

    /// GEL-215: only a voice this person hears lowers the Lives, the own
    /// one only when that is chosen.
    #[test]
    fn the_lives_go_down_only_for_voices_heard_here() {
        let call = offline();
        let [me, ada] = [1, 2].map(Uuid::from_u128);
        let speaks = |user: Uuid| {
            call.inner.write(|s| {
                s.participants = vec![Participant {
                    user,
                    me: user == me,
                    speaking: true,
                    ..Participant::default()
                }];
            });
        };
        let set = |live_ducking, live_ducking_own| {
            call.set_settings(CallSettings {
                live_ducking,
                live_ducking_own,
                ..CallSettings::default()
            });
        };
        let target = || ducking_target(&call.inner);
        speaks(ada);
        assert_eq!(target(), 0.0, "off by default");
        for (strength, db) in [
            (logic::DuckingStrength::Light, -6.0),
            (logic::DuckingStrength::Medium, -12.0),
            (logic::DuckingStrength::Strong, -18.0),
        ] {
            set(Some(strength), false);
            assert_eq!(target(), db);
        }
        call.set_user_muted(ada, true);
        assert_eq!(target(), 0.0, "muted here");
        call.set_user_muted(ada, false);

        speaks(me);
        assert_eq!(target(), 0.0, "the own voice");
        set(Some(logic::DuckingStrength::Medium), true);
        assert_eq!(target(), -12.0);
        call.inner.write(|s| s.moderator_deafened = true);
        assert_eq!(target(), 0.0, "deafened by a moderator");
        speaks(ada);
        assert_eq!(target(), 0.0);
        call.inner.write(|s| s.participants.clear());
        assert_eq!(target(), 0.0, "a pause");
    }

    /// GEL-263: other programs go down for voices heard here, never for the
    /// own one, and stay as they are while deafened or while the own Live
    /// sends every program's sound.
    #[test]
    fn other_programs_go_down_only_for_voices_heard_here() {
        let call = offline();
        let session = session(&call);
        let [me, ada] = [session.me, Uuid::from_u128(2)];
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        let speaks = |user: Option<Uuid>| {
            session.st.lock().speaking_now = user.into_iter().collect();
            session.publish_participants();
        };
        let wants = || call.inner.programs.lock().clone();
        let set = |program_ducking| {
            call.set_settings(CallSettings {
                program_ducking,
                ..CallSettings::default()
            });
            session.apply_volumes();
        };
        let down = |db| Wanted {
            db,
            at_once: false,
            spared: None,
        };
        speaks(Some(ada));
        assert_eq!(wants(), Wanted::NOTHING, "off by default");
        for (strength, db) in [
            (logic::DuckingStrength::Light, 6),
            (logic::DuckingStrength::Strong, 18),
            (logic::DuckingStrength::Medium, 12),
        ] {
            set(Some(strength));
            assert_eq!(wants(), down(db));
        }
        speaks(None);
        assert_eq!(wants(), down(0), "a pause");
        speaks(Some(me));
        assert_eq!(wants(), down(0), "the own voice");
        speaks(Some(ada));
        call.set_user_muted(ada, true);
        session.apply_volumes();
        assert_eq!(wants(), down(0), "muted here");
        call.set_user_muted(ada, false);
        session.apply_volumes();
        assert_eq!(wants(), down(12));
        call.inner.write(|s| s.moderator_deafened = true);
        session.apply_volumes();
        assert_eq!(wants(), Wanted::NOTHING, "deafened");
        call.inner.write(|s| s.moderator_deafened = false);

        let live = |app: &str| programs_wanted(&call.inner, Some(app.into()));
        assert_eq!(live(""), Wanted::NOTHING);
        let spared = Some("game.exe".to_owned());
        assert_eq!(live("game.exe"), Wanted { spared, ..down(12) });

        session.apply_volumes();
        assert_eq!(wants(), down(12));
        session.stop();
        assert_eq!(wants(), Wanted::NOTHING, "the call ended");
        session.lower_programs();
        assert_eq!(wants(), Wanted::NOTHING, "a word that came late");
    }

    /// GEL-263: the settings learn from the running microphone that it does
    /// without the system's sound or its raw mode.
    #[test]
    fn a_microphone_that_cannot_follow_the_settings_says_so() {
        let mut state = CallState::default();
        let mut found = |echo: &str, raw: &str| {
            let levels = json!({ "echoReference": echo, "rawInput": raw });
            note_microphone(&mut state, &levels);
            (state.system_echo_failed, state.raw_microphone_failed)
        };
        assert_eq!(found("playout", "off"), (false, false));
        assert_eq!(found("unavailable", "on"), (true, false));
        assert_eq!(found("system", "unavailable"), (false, true));
        assert_eq!(found("system", "on"), (false, false));
    }

    /// GEL-215: who speaks fades the Lives, without another word from the
    /// interface, and a pause brings them back.
    #[test]
    fn the_lives_fade_while_someone_speaks() {
        let call = offline();
        let session = session(&call);
        call.set_settings(CallSettings {
            live_ducking: Some(logic::DuckingStrength::Medium),
            ..CallSettings::default()
        });
        let ada = Uuid::from_u128(2);
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        let settles_at = |db: f64| {
            let until = Instant::now() + Duration::from_secs(10);
            while session.ducking.lock().db != db || session.ducking.lock().fading {
                assert!(Instant::now() < until, "the Lives never reached {db} dB");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        session.st.lock().speaking_now.insert(ada);
        session.publish_participants();
        settles_at(-12.0);
        session.st.lock().speaking_now.clear();
        session.publish_participants();
        settles_at(0.0);
    }

    /// GEL-194: off, every voice is in the centre, as before; on, a voice
    /// plays from its place and a Live's sound never does.
    #[test]
    fn only_a_voice_has_a_place_and_only_while_spatial_audio_is_on() {
        let call = offline();
        let (ada, bea) = (Uuid::from_u128(1), Uuid::from_u128(2));
        call.place_voices(&[ada, bea], &HashMap::from([(ada, -0.54), (bea, 0.54)]));
        let off = CallSettings::default();
        let on = CallSettings {
            spatial_audio: true,
            ..CallSettings::default()
        };
        let pan = |k, settings| received_pan(k, ada, &call.inner, settings);
        assert_eq!(pan(Kind::A, &off), 0.0);
        assert_eq!(pan(Kind::A, &on), -0.54);
        assert_eq!(pan(Kind::Sa, &on), 0.0);
        let cem = Uuid::from_u128(3);
        assert_eq!(received_pan(Kind::A, cem, &call.inner, &on), 0.0);
    }

    /// GEL-194: a closed stage says no places; they last until their people
    /// leave, over a reconnect of the gateway, and end with the call.
    #[test]
    fn places_last_until_their_people_or_the_call_go() {
        let call = offline();
        let session = session(&call);
        let say = |kind, user| session.on_sig(&sig(&session, kind, user, None));
        let [ada, bea, cem] = [1, 2, 3].map(Uuid::from_u128);
        let places = HashMap::from([(ada, -0.54), (bea, 0.3), (cem, 0.54)]);
        for user in [ada, bea, cem] {
            say(SigKind::J, user);
        }
        call.place_voices(&[ada, bea, cem], &places);
        assert_eq!(call.voice_places(), places);

        // Cem is gone when the gateway is back.
        session.on_ready();
        call.place_voices(&[], &HashMap::new());
        say(SigKind::J, ada);
        say(SigKind::J, bea);
        assert_eq!(call.voice_places(), places, "the room is not said yet");
        say(SigKind::J, session.me);
        assert_eq!(
            call.voice_places(),
            HashMap::from([(ada, -0.54), (bea, 0.3)])
        );

        // A single other person plays from the centre.
        say(SigKind::L, bea);
        assert_eq!(call.voice_places(), HashMap::new());
        say(SigKind::J, bea);
        call.place_voices(&[ada, bea], &places);
        call.leave();
        assert_eq!(call.voice_places(), HashMap::new());
    }

    /// GEL-158: the channel filled up while the join was on its way.
    #[test]
    fn a_join_refused_for_a_full_channel_ends_the_call() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let call = offline();
        let session = session(&call);
        session.st.lock().awaiting_join = true;
        call.on_gateway(&GatewayEvent::Frame(ServerFrame::Err {
            e: "forbidden".into(),
            r: Some("channel_full".into()),
            s: Some(session.server),
            c: Some(session.channel),
        }));
        assert!(call.inner.media.current().is_none());
        assert_eq!(call.take_notices(), ["Dieser Kanal ist voll."]);
    }

    /// GEL-160: likewise for rules the user has to accept first.
    #[test]
    fn a_join_refused_for_the_rules_ends_the_call() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let call = offline();
        let session = session(&call);
        session.st.lock().awaiting_join = true;
        call.on_gateway(&GatewayEvent::Frame(ServerFrame::Err {
            e: "forbidden".into(),
            r: Some("rules_not_accepted".into()),
            s: Some(session.server),
            c: Some(session.channel),
        }));
        assert!(call.inner.media.current().is_none());
        assert_eq!(
            call.take_notices(),
            ["Akzeptiere die Regeln, um mitzumachen."]
        );
    }

    /// GEL-157: the gateway refuses the join for a new member's waiting
    /// period this client did not know of yet: the call ends and says so.
    #[test]
    fn a_join_refused_for_a_waiting_period_ends_the_call() {
        let _de = gelabber_i18n::on_this_thread(gelabber_i18n::Locale::De);
        let call = offline();
        let session = session(&call);
        session.st.lock().awaiting_join = true;
        call.on_gateway(&GatewayEvent::Frame(ServerFrame::Err {
            e: "waiting_period".into(),
            r: None,
            s: Some(session.server),
            c: Some(session.channel),
        }));
        assert!(call.inner.media.current().is_none());
        assert!(session.stopped.load(Ordering::Acquire));
        assert_eq!(
            call.take_notices(),
            ["Du kannst auf diesem Server bald schreiben."]
        );
    }

    /// GEL-304: a move to another device ends the call as "Verlassen"
    /// does, but leaves no seat: the gateway dropped it already.
    #[test]
    fn a_move_to_another_device_ends_the_call_without_a_leave() {
        let call = offline();
        let session = session(&call);
        let client = call.client().clone();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        client.set_frame_tap(Some(Arc::new(
            move |frame: &gelabber_client::ClientFrame| {
                if let gelabber_client::ClientFrame::Sig { t, .. } = frame {
                    tap.lock().push(*t);
                }
            },
        )));
        let wait_for = |count: usize| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while sent.lock().len() < count {
                assert!(Instant::now() < deadline, "{:?}", sent.lock());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        client.voice_join(session.server, session.channel);
        wait_for(1);
        call.inner.write(|s| {
            s.status = CallStatus::Connected;
            s.server = Some(session.server);
            s.channel = Some(session.channel);
        });
        call.on_gateway(&GatewayEvent::Frame(ServerFrame::VoiceMoved {
            s: session.server,
            c: Uuid::new_v4(),
        }));
        assert!(call.inner.media.current().is_none());
        assert!(session.stopped.load(Ordering::Acquire));
        assert_eq!(call.inner.read(|s| s.status.clone()), CallStatus::default());
        // The client still holds its seat here (its own `vm` handling lets
        // it go): a mute is sent on it, after anything the call queued.
        client.set_voice_muted(true);
        wait_for(2);
        assert_eq!(*sent.lock(), [SigKind::J, SigKind::M]);
    }

    #[test]
    fn a_released_video_is_neither_copied_nor_repainted() {
        let call = offline();
        let repaints = Arc::new(AtomicU64::new(0));
        let counted = repaints.clone();
        call.client().set_repaint(Arc::new(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        }));
        let key = VideoKey::camera(Uuid::new_v4());
        let flag = call.inner.open_sink(key);
        let mut sink = frame_sink(&Arc::downgrade(&call.inner), key, flag, None);
        let (y, uv) = ([16u8; 4], [128u8; 1]);
        let picture = core::VideoFrame {
            width: 2,
            height: 2,
            y: &y,
            u: &uv,
            v: &uv,
            stride_y: 2,
            stride_u: 1,
            stride_v: 1,
            rotation: 0,
            timestamp_us: 0,
            source_width: 2,
            source_height: 2,
        };
        let serial = || call.frame(key).map(|f| f.serial);
        let repainted = || repaints.load(Ordering::Relaxed);
        // The first picture repaints, so a view can ask for the key.
        sink(&picture);
        assert_eq!((serial(), repainted()), (Some(1), 1));
        // Nobody asked: the picture is kept current without a repaint.
        sink(&picture);
        assert_eq!((serial(), repainted()), (Some(2), 1));
        call.request_video(key, 640, 360, 30);
        sink(&picture);
        assert_eq!((serial(), repainted()), (Some(3), 2));
        // Released: the last picture stays, no new one is copied.
        call.release_video(key);
        sink(&picture);
        assert_eq!((serial(), repainted()), (Some(3), 2));
        // Asked again: frames flow.
        call.request_video(key, 640, 360, 30);
        sink(&picture);
        assert_eq!((serial(), repainted()), (Some(4), 3));
    }

    #[test]
    fn a_gateway_reconnect_during_the_first_connect_takes_no_second_seat() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        let connecting = Connecting::start(&session, 1);
        session.on_ready();
        {
            let st = session.st.lock();
            assert!(!st.rebuilding, "no rebuild next to the connect");
            assert_eq!(st.attempts, 0);
            // The connect's announcements follow the gateway's new seat.
            assert!(st.republish_on_join);
        }
        drop(connecting);
        assert_eq!(session.st.lock().connecting, None);
        // Without a connect under way, a lost media socket is rebuilt.
        session.on_ready();
        assert_eq!(session.st.lock().attempts, 1);
        session.stop();
    }

    /// GEL-290: a seat that had connected in this join is rebuilt past
    /// seven attempts, until three minutes after the first failure.
    #[test]
    fn a_lost_seat_that_had_connected_is_rebuilt_for_three_minutes() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        call.inner.write(|s| s.channel = Some(session.channel));
        session.st.lock().path.connected = true;
        for _ in 0..logic::SEAT_RETRIES + 3 {
            // Each wait over, as its timer would end it.
            session.st.lock().rebuilding = false;
            session.schedule_rebuild(1);
            assert!(call.inner.media.current().is_some());
            assert_eq!(
                call.inner.read(|s| s.status.clone()),
                CallStatus::Reconnecting
            );
        }
        let first_failure = Instant::now()
            .checked_sub(logic::SEAT_RECONNECT_WINDOW)
            .expect("an instant three minutes ago");
        session.st.lock().failing_since = Some(first_failure);
        session.st.lock().rebuilding = false;
        session.schedule_rebuild(1);
        assert!(call.inner.media.current().is_none(), "the call ends");
        let lost = call.inner.read(|s| s.lost_call.map(|l| l.cause));
        assert_eq!(lost, Some(logic::LostCause::ConnectionLost));
    }

    /// GEL-234: "Neu beitreten" takes a new seat in the same call. When it
    /// does not come, a notice says so once and the menu offers it again.
    #[test]
    fn a_seat_renewed_to_go_live_keeps_the_call_and_says_when_it_fails() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        call.inner.write(|s| {
            s.status = CallStatus::Connected;
            s.server = Some(session.server);
            s.channel = Some(session.channel);
            s.muted = true;
            s.live_seat = LiveSeat::Outdated;
        });
        // The wait before the new seat is about four seconds, longer than
        // this test.
        session.st.lock().attempts = 6;
        call.renew_live_seat();
        let seen = || call.inner.read(|s| (s.status.clone(), s.live_seat));
        assert_eq!(seen(), (CallStatus::Reconnecting, LiveSeat::Renewing));
        // The old seat closing is no failure of the new one.
        session.on_media_error(1, "gone", logic::MediaStage::Seat);
        assert_eq!(seen().1, LiveSeat::Renewing);

        // The media server does not answer, twice.
        for _ in 0..2 {
            session.on_media_error(1, "connect_timeout", logic::MediaStage::Join);
            assert_eq!(seen(), (CallStatus::Reconnecting, LiveSeat::Outdated));
        }
        assert_eq!(call.take_notices(), [texts::live_rejoin_failed()]);
        assert!(call.inner.media.current().is_some(), "the same call");
        assert!(call.inner.read(|s| s.muted));
        session.stop();
    }

    /// GEL-290: the gateway back while a rebuild waits: it goes ahead at
    /// once instead of after its back-off.
    #[test]
    fn a_gateway_reconnect_ends_a_rebuilds_wait() {
        let call = offline();
        let session = session(&call);
        session.seats.store(1, Ordering::Release);
        // The next wait is about four seconds.
        session.st.lock().attempts = 6;
        session.schedule_rebuild(1);
        assert!(session.st.lock().rebuilding);
        session.on_ready();
        let deadline = Instant::now() + Duration::from_secs(2);
        while session.st.lock().rebuilding {
            assert!(Instant::now() < deadline, "the rebuild still waits");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(session.st.lock().attempts, 7, "the same attempt, sooner");
        session.stop();
    }
    /// The `w` requests this client sent on the gateway: waits for `count`
    /// of them, then a little longer for any more.
    fn watch_frames(
        sent: &Mutex<Vec<gelabber_client::ClientFrame>>,
        count: usize,
    ) -> Vec<(Uuid, bool)> {
        let frames = || -> Vec<(Uuid, bool)> {
            sent.lock()
                .iter()
                .filter_map(|frame| match frame {
                    gelabber_client::ClientFrame::Sig {
                        t: SigKind::W,
                        k: Some(gelabber_client::TrackKind::S),
                        o: Some(owner),
                        on: Some(on),
                        ..
                    } => Some((*owner, *on)),
                    _ => None,
                })
                .collect()
        };
        let start = Instant::now();
        while frames().len() < count && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        frames()
    }

    /// GEL-32: the picture quality chosen per Live owner, never for
    /// oneself; `None` goes back to the owner's own setting.
    #[test]
    fn a_view_mode_is_kept_per_owner() {
        let call = offline();
        let session = session(&call);
        let (ada, bea) = (Uuid::from_u128(1), Uuid::from_u128(2));
        call.set_view_mode(ada, Some(true));
        call.set_view_mode(bea, Some(false));
        call.set_view_mode(session.me, Some(true));
        let modes = || {
            let mut modes: Vec<(Uuid, bool)> = session
                .st
                .lock()
                .view_modes
                .iter()
                .map(|(u, s)| (*u, *s))
                .collect();
            modes.sort();
            modes
        };
        assert_eq!(modes(), vec![(ada, true), (bea, false)]);
        call.set_view_mode(ada, None);
        assert_eq!(modes(), vec![(bea, false)]);
        session.stop();
    }

    #[test]
    fn watches_are_announced_on_the_gateway_once_per_change_and_again_on_a_new_seat() {
        let call = offline();
        let session = session(&call);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        call.client().set_frame_tap(Some(Arc::new(
            move |frame: &gelabber_client::ClientFrame| {
                tap.lock().push(frame.clone());
            },
        )));
        call.client().voice_join(session.server, session.channel);
        let (ada, bea) = (Uuid::from_u128(1), Uuid::from_u128(2));
        call.watch(ada, true);
        call.watch(ada, true);
        call.watch(bea, true);
        call.watch(bea, false);
        call.watch(bea, false);
        // Watching oneself is no watch.
        call.watch(session.me, true);
        assert_eq!(
            watch_frames(&sent, 3),
            vec![(ada, true), (bea, true), (bea, false)]
        );

        // The gateway's new seat after a reconnect: the watches again. Its
        // replay comes first and has Ada's Live, which runs on.
        sent.lock().clear();
        session.st.lock().awaiting_join = true;
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(
            &session,
            SigKind::P,
            ada,
            Some(gelabber_client::TrackKind::S),
        ));
        session.on_sig(&sig(&session, SigKind::J, session.me, None));
        assert_eq!(watch_frames(&sent, 1), vec![(ada, true)]);
        // Only the first answer of a seat: an echo later sends nothing.
        sent.lock().clear();
        session.on_sig(&sig(&session, SigKind::J, session.me, None));
        // A marker behind it in the queue: whatever came is in by then.
        let marker = Uuid::from_u128(9);
        call.client().voice_watch(marker, false);
        assert_eq!(watch_frames(&sent, 1), vec![(marker, false)]);
        sent.lock().clear();

        // The media still runs: the publications and the watches.
        session.reannounce();
        assert_eq!(watch_frames(&sent, 1), vec![(ada, true)]);
        session.stop();
    }

    /// GEL-226: what limits a Live at its owner, as the gateway says it.
    #[test]
    fn an_owners_limit_shows_until_they_lift_it_or_the_live_ends() {
        use crate::live_causes::LiveHint;
        let call = offline();
        let session = session(&call);
        let ada = Uuid::from_u128(1);
        let live = Some(gelabber_client::TrackKind::S);
        let hint = || call.with_state(|s| s.live_causes.hint(ada));
        let limited = |limit| {
            let mut frame = sig(&session, SigKind::Q, ada, None);
            frame.r = limit;
            session.on_sig(&frame);
        };
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        limited(Some(LiveLimit::Bw));
        assert_eq!(hint(), Some(LiveHint::OwnerUpload));
        limited(Some(LiveLimit::Cpu));
        assert_eq!(hint(), Some(LiveHint::OwnerCpu));
        limited(None);
        assert_eq!(hint(), None);
        for end in [SigKind::U, SigKind::P, SigKind::L] {
            session.on_sig(&sig(&session, SigKind::P, ada, live));
            limited(Some(LiveLimit::Bw));
            call.close_live_hint(ada, LiveHint::OwnerUpload);
            assert_eq!(hint(), None, "closed for this Live");
            session.on_sig(&sig(&session, end, ada, live));
            assert_eq!(hint(), None);
            session.on_sig(&sig(&session, SigKind::U, ada, live));
        }
        // The next Live says it again; a reconnect waits for the replay.
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        limited(Some(LiveLimit::Bw));
        assert_eq!(hint(), Some(LiveHint::OwnerUpload));
        session.on_ready();
        assert_eq!(hint(), None);
        session.stop();
    }

    /// GEL-226: the call hears once what limits the own Live, at most every
    /// five seconds, and again after a new announcement.
    #[test]
    fn the_own_lives_limit_is_told_when_it_changes() {
        use crate::live_causes::LiveHint;
        let call = offline();
        let session = session(&call);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        call.client().set_frame_tap(Some(Arc::new(
            move |frame: &gelabber_client::ClientFrame| match frame {
                gelabber_client::ClientFrame::Sig {
                    t: SigKind::Q, r, ..
                } => tap.lock().push(Some(*r)),
                gelabber_client::ClientFrame::Sig { t: SigKind::W, .. } => tap.lock().push(None),
                _ => {}
            },
        )));
        call.client().voice_join(session.server, session.channel);
        let start = Instant::now();
        let at = |seconds: u64| {
            session.send_live_limit(&call.inner, start + Duration::from_secs(seconds));
            // A marker behind it in the queue: whatever came is in by then.
            call.client().voice_watch(Uuid::from_u128(9), false);
            let began = Instant::now();
            loop {
                let mut sent = sent.lock();
                if sent.last() == Some(&None) {
                    sent.pop();
                    return std::mem::take(&mut *sent);
                }
                drop(sent);
                assert!(began.elapsed() < Duration::from_secs(5), "no marker");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let cpu = Some(Some(LiveLimit::Cpu));
        call.inner
            .write(|s| s.live_causes.show(session.me, LiveHint::Cpu));
        assert_eq!(at(0), [], "not live");
        session.announce(Kind::S, true);
        assert_eq!(at(0), [cpu]);
        assert_eq!(at(60), [], "no change");
        call.inner.write(|s| s.live_causes.live_ended(session.me));
        assert_eq!(at(3), [], "too soon");
        assert_eq!(at(5), [Some(None)]);
        call.inner
            .write(|s| s.live_causes.show(session.me, LiveHint::Cpu));
        assert_eq!(at(10), [cpu]);
        session.announce(Kind::S, true);
        session.st.lock().awaiting_join = true;
        assert_eq!(at(20), [], "the seat is being taken");
        session.st.lock().awaiting_join = false;
        assert_eq!(at(21), [cpu], "each announcement starts over");
        session.stop();
    }

    /// A gateway event about `user` in the session's room.
    pub(super) fn sig(
        session: &Session,
        t: SigKind,
        user: Uuid,
        k: Option<gelabber_client::TrackKind>,
    ) -> SigFrame {
        SigFrame {
            c: Some(session.channel),
            u: Some(user),
            k,
            ..SigFrame::new(t, session.server)
        }
    }

    /// Whether the call shows `owner` live, and this client watching.
    fn shown(call: &Call, owner: Uuid) -> Option<(bool, bool)> {
        call.with_state(|s| {
            s.participants
                .iter()
                .find(|p| p.user == owner)
                .map(|p| (p.live.is_some(), p.watching))
        })
    }

    /// GEL-175: whoever is live hears a viewer start, stop and leave, but
    /// not what the gateway replays after a reconnect.
    #[test]
    fn the_own_live_sounds_its_viewers() {
        const ADA: Uuid = Uuid::from_u128(4);
        fn watch(session: &Arc<Session>, user: Uuid, on: bool, replay: bool) {
            let mut frame = sig(session, SigKind::W, user, None);
            frame.w = Some(if on { vec![session.me] } else { vec![] });
            frame.replay = replay;
            session.on_sig(&frame);
        }
        // A call of its own for each case: the sounds keep their distance.
        let heard = |live: bool, known: bool, change: &dyn Fn(&Arc<Session>)| {
            let call = offline();
            let session = session(&call);
            call.inner.write(|s| s.live = live);
            if known {
                watch(&session, ADA, true, true);
            }
            change(&session);
            session.stop();
            call.inner.player.played()
        };
        assert_eq!(
            heard(true, false, &|s| watch(s, ADA, true, false)),
            [Cue::ViewerJoin]
        );
        assert_eq!(
            heard(true, true, &|s| watch(s, ADA, false, false)),
            [Cue::ViewerLeave]
        );
        assert_eq!(heard(false, false, &|s| watch(s, ADA, true, false)), []);
        assert_eq!(heard(true, false, &|s| watch(s, s.me, true, false)), []);
        // The gateway is back: its replay, then a viewer who is back later.
        assert_eq!(heard(true, false, &|s| watch(s, ADA, true, true)), []);
        assert_eq!(
            heard(true, true, &|s| {
                s.on_ready();
                s.st.lock().awaiting_join = false;
                watch(s, ADA, true, false);
            }),
            []
        );
        // Leaving the call ends the watch; its own cue comes last.
        assert_eq!(
            heard(true, true, &|s| {
                s.st.lock().pubs.entry(ADA).or_default();
                s.on_sig(&sig(s, SigKind::L, ADA, None));
            }),
            [Cue::ViewerLeave, Cue::LeaveOther]
        );
    }

    /// GEL-454: a Live that ends takes its watch along, and the owner's
    /// next Live asks again ("Zuschauen").
    #[test]
    fn a_live_that_ends_takes_the_watch_along_and_the_next_one_asks_again() {
        let call = offline();
        let session = session(&call);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        call.client().set_frame_tap(Some(Arc::new(
            move |frame: &gelabber_client::ClientFrame| {
                tap.lock().push(frame.clone());
            },
        )));
        call.client().voice_join(session.server, session.channel);
        let ada = Uuid::from_u128(1);
        let live = Some(gelabber_client::TrackKind::S);
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        call.watch(ada, true);
        assert_eq!(shown(&call, ada), Some((true, true)));

        session.on_sig(&sig(&session, SigKind::U, ada, live));
        assert_eq!(shown(&call, ada), Some((false, false)));
        // The gateway keeps a watch across Lives: it hears this one ended.
        assert_eq!(watch_frames(&sent, 2), vec![(ada, true), (ada, false)]);

        session.on_sig(&sig(&session, SigKind::P, ada, live));
        assert_eq!(shown(&call, ada), Some((true, false)), "asks again");
        call.watch(ada, true);
        assert_eq!(shown(&call, ada), Some((true, true)));
        session.stop();
    }

    /// GEL-454: the owner left the room. Without the Live's picture the
    /// Live ended with the leave; with it, the Live runs on until the
    /// picture ends, and a seat that comes back first keeps the watch.
    #[test]
    fn a_live_whose_owner_left_ends_with_its_picture() {
        let call = offline();
        let session = session(&call);
        let (ada, bea) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let live = Some(gelabber_client::TrackKind::S);
        for user in [ada, bea] {
            session.on_sig(&sig(&session, SigKind::J, user, None));
            session.on_sig(&sig(&session, SigKind::P, user, live));
            call.watch(user, true);
        }
        let watching = |user| session.st.lock().watching.contains(&user);
        // No seat here, so no picture arrives: Ada's leave ends her Live.
        session.on_sig(&sig(&session, SigKind::L, ada, None));
        assert!(!watching(ada));
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        assert_eq!(shown(&call, ada), Some((true, false)), "asks again");

        // Bea left while her picture still arrived (as `L` with a consumer
        // of her Live leaves it). She comes back first: the Live ran on.
        session.st.lock().watched_away.insert(bea);
        session.on_sig(&sig(&session, SigKind::J, bea, None));
        session.live_media_ended(bea);
        assert!(watching(bea), "a reconnect is no end");
        // Away again, and this time the picture ends first.
        session.st.lock().watched_away.insert(bea);
        session.live_media_ended(bea);
        assert!(!watching(bea));
        session.stop();
    }

    /// The viewer watches Ada's Live, then its gateway connection comes
    /// back while a media connection is under way (no rebuild here): the
    /// room's replay of `ada_live`, then the own `j`. The `w` frames sent
    /// from the reconnect on.
    fn viewer_reconnects(ada_live: bool) -> (Call, Arc<Session>, Uuid, Vec<(Uuid, bool)>) {
        let call = offline();
        let session = session(&call);
        let sent = Arc::new(Mutex::new(Vec::new()));
        let tap = sent.clone();
        call.client().set_frame_tap(Some(Arc::new(
            move |frame: &gelabber_client::ClientFrame| {
                tap.lock().push(frame.clone());
            },
        )));
        call.client().voice_join(session.server, session.channel);
        let ada = Uuid::from_u128(1);
        let live = Some(gelabber_client::TrackKind::S);
        session.on_sig(&sig(&session, SigKind::J, session.me, None));
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        call.watch(ada, true);
        assert_eq!(watch_frames(&sent, 1), vec![(ada, true)]);
        sent.lock().clear();

        session.seats.store(1, Ordering::Release);
        let connecting = Connecting::start(&session, 1);
        session.on_ready();
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        if ada_live {
            session.on_sig(&sig(&session, SigKind::P, ada, live));
        }
        session.on_sig(&sig(&session, SigKind::J, session.me, None));
        drop(connecting);
        // A marker behind them in the queue: whatever came is in by then.
        let marker = Uuid::from_u128(9);
        call.client().voice_watch(marker, false);
        let start = Instant::now();
        let mut frames = loop {
            let frames = watch_frames(&sent, 0);
            if frames.last() == Some(&(marker, false)) {
                break frames;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{frames:?}");
        };
        frames.pop();
        (call, session, ada, frames)
    }

    /// GEL-454: Ada's Live ended while the viewer's gateway was away, so
    /// no `u` came; the room's replay lacks it. Its watch ends, is not
    /// announced again, and her next Live asks again.
    #[test]
    fn a_live_that_ended_while_the_viewer_was_away_takes_the_watch_along() {
        let (call, session, ada, frames) = viewer_reconnects(false);
        assert_eq!(shown(&call, ada), Some((false, false)));
        assert!(!frames.contains(&(ada, true)), "not announced: {frames:?}");
        session.on_sig(&sig(
            &session,
            SigKind::P,
            ada,
            Some(gelabber_client::TrackKind::S),
        ));
        assert_eq!(shown(&call, ada), Some((true, false)), "asks again");
        session.stop();
    }

    /// GEL-454: a Live that runs on through the viewer's reconnect keeps
    /// its watch, and the gateway's new seat hears of it.
    #[test]
    fn a_live_that_runs_on_keeps_its_watch_through_the_viewers_reconnect() {
        let (call, session, ada, frames) = viewer_reconnects(true);
        assert_eq!(shown(&call, ada), Some((true, true)));
        assert_eq!(frames, vec![(ada, true)]);
        session.stop();
    }

    /// GEL-454: Ada left the room while her Live's picture still arrived;
    /// then the viewer's own media seat is rebuilt without it. Nothing
    /// ends that picture one by one, so the rebuild ends her watch.
    #[test]
    fn a_live_whose_owner_left_ends_when_the_media_seat_is_rebuilt() {
        let call = offline();
        let session = session(&call);
        let ada = Uuid::from_u128(1);
        let live = Some(gelabber_client::TrackKind::S);
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        call.watch(ada, true);
        // No seat here holds her picture: marked as `L` with one marks it.
        session.st.lock().watched_away.insert(ada);
        session.schedule_rebuild(session.seats.load(Ordering::Acquire));
        assert!(!session.st.lock().watching.contains(&ada));
        session.on_sig(&sig(&session, SigKind::J, ada, None));
        session.on_sig(&sig(&session, SigKind::P, ada, live));
        assert_eq!(shown(&call, ada), Some((true, false)), "asks again");
        session.stop();
    }

    /// GEL-222: a call in a room where Ada's Live ran before the join, with
    /// "Neue Lives automatisch ansehen" on.
    fn watching_new_lives() -> (Call, Arc<Session>) {
        let call = offline();
        let session = session(&call);
        session.st.lock().awaiting_join = true;
        begins(&session, ADA, false);
        let me = session.me;
        session.on_sig(&sig(&session, SigKind::J, me, None));
        call.set_settings(CallSettings {
            auto_watch_lives: true,
            ..CallSettings::default()
        });
        (call, session)
    }

    const ADA: Uuid = Uuid::from_u128(1);
    const BEN: Uuid = Uuid::from_u128(2);
    const LIVE: Option<gelabber_client::TrackKind> = Some(gelabber_client::TrackKind::S);

    fn begins(session: &Arc<Session>, owner: Uuid, replay: bool) {
        session.on_sig(&SigFrame {
            replay,
            ..sig(session, SigKind::P, owner, LIVE)
        });
    }

    fn watched(session: &Session, owner: Uuid) -> bool {
        session.st.lock().watching.contains(&owner)
    }

    #[test]
    fn only_a_live_that_begins_during_the_call_is_watched_without_a_click() {
        let (call, session) = watching_new_lives();
        assert!(!watched(&session, ADA), "it ran before the join");
        begins(&session, ADA, false);
        begins(&session, Uuid::from_u128(3), true);
        begins(&session, session.me, false);
        assert!(session.st.lock().watching.is_empty());
        begins(&session, BEN, false);
        assert!(watched(&session, BEN));
        assert_eq!(shown(&call, BEN), Some((true, true)));

        // The gateway back: the room is said again, with a Live that began
        // meanwhile.
        session.on_ready();
        begins(&session, ADA, false);
        begins(&session, BEN, false);
        begins(&session, Uuid::from_u128(4), false);
        let me = session.me;
        session.on_sig(&sig(&session, SigKind::J, me, None));
        assert_eq!(session.st.lock().watching, [BEN].into());

        call.set_settings(CallSettings::default());
        session.on_sig(&sig(&session, SigKind::U, ADA, LIVE));
        begins(&session, ADA, false);
        assert!(!watched(&session, ADA), "switched off");
        session.stop();
    }

    /// A stopped Live stays stopped, also over its owner's short drop; their
    /// next one is watched.
    #[test]
    fn a_live_stopped_by_hand_is_not_watched_again() {
        let (call, session) = watching_new_lives();
        begins(&session, BEN, false);
        call.watch(BEN, false);
        begins(&session, BEN, false);
        assert!(!watched(&session, BEN));
        session.on_sig(&sig(&session, SigKind::L, BEN, None));
        session.on_sig(&sig(&session, SigKind::J, BEN, None));
        begins(&session, BEN, false);
        assert!(!watched(&session, BEN));

        session.on_sig(&sig(&session, SigKind::U, BEN, LIVE));
        begins(&session, BEN, false);
        assert!(watched(&session, BEN));
        session.stop();
    }

    /// Four at once; those watched by hand do not count.
    #[test]
    fn at_most_four_new_lives_are_watched_at_once() {
        let (call, session) = watching_new_lives();
        call.watch(ADA, true);
        let owners: Vec<Uuid> = (11..=16).map(Uuid::from_u128).collect();
        for owner in &owners[..5] {
            begins(&session, *owner, false);
        }
        let all = |owners: &[Uuid]| owners.iter().all(|o| watched(&session, *o));
        assert!(all(&owners[..4]) && !watched(&session, owners[4]));
        session.on_sig(&sig(&session, SigKind::U, owners[0], LIVE));
        begins(&session, owners[5], false);
        assert!(watched(&session, owners[5]));
        session.stop();
    }
}
