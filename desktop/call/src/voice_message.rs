//! Voice messages and audio attachments on a [`Call`] (GEL-309): it has the
//! microphone, the person's device choices and the way to the files.

use std::sync::Arc;
use std::time::Duration;

use gelabber_client::http::Download;
use parking_lot::RwLock;
use uuid::Uuid;

use crate::pictures;
use crate::playback::{Fetch, Playback, Player};
use crate::posters::Posters;
use crate::recorder::{Microphone, Recorder, RecorderState, VoiceRecording};
use crate::speakers::SystemSpeakers;
use crate::{Call, CallState, CallStatus};

/// How often a download looks whether its file is still to be played.
const WANTED_POLL: Duration = Duration::from_millis(200);

pub(crate) struct VoiceMessages {
    recorder: Recorder,
    player: Player,
    /// The first pictures of videos (GEL-271).
    posters: Posters,
    /// The test's microphone in place of the media core's.
    microphone: RwLock<Option<Arc<dyn Microphone>>>,
}

impl VoiceMessages {
    pub(crate) fn new(client: &gelabber_client::Client) -> Self {
        let repaint = || {
            let client = client.clone();
            move || client.repaint()
        };
        Self {
            recorder: Recorder::new(repaint()),
            player: Player::new(
                Arc::new(SystemSpeakers::default()),
                crate::opus_decoder,
                pictures::system_decoders(),
                repaint(),
            ),
            posters: Posters::new(pictures::system_decoders(), repaint()),
            microphone: RwLock::new(None),
        }
    }

    pub(crate) fn take_notices(&self) -> Vec<String> {
        let mut notices = self.recorder.take_notices();
        notices.extend(self.player.take_notices());
        notices
    }

    pub(crate) fn release_microphone(&self) {
        self.recorder.release_microphone();
    }

    pub(crate) fn player(&self) -> &Player {
        &self.player
    }

    pub(crate) fn posters(&self) -> &Posters {
        &self.posters
    }
}

/// A call has, or is about to have, the microphone.
pub fn in_call(state: &CallState) -> bool {
    state.channel.is_some()
        || matches!(
            state.status,
            CallStatus::Connecting | CallStatus::Connected | CallStatus::Reconnecting
        )
}

impl Call {
    /// This build records voice messages, and plays Opus.
    pub fn has_voice_messages(&self) -> bool {
        cfg!(feature = "media") || self.inner.voice_messages.microphone.read().is_some()
    }

    pub fn recorder(&self) -> RecorderState {
        self.inner.voice_messages.recorder.state()
    }

    /// Starts a recording, unless there is one or a call has the microphone.
    /// What plays is paused, so that it is not recorded.
    pub fn start_recording(&self) {
        let Some(microphone) = self.microphone() else {
            return;
        };
        if self.with_state(in_call) {
            return;
        }
        self.stop_mic_test();
        self.inner.voice_messages.player.pause_any();
        self.inner.voice_messages.recorder.start(microphone);
    }

    fn microphone(&self) -> Option<Arc<dyn Microphone>> {
        let set = self.inner.voice_messages.microphone.read().clone();
        #[cfg(feature = "media")]
        let set = set.or_else(|| {
            Some(Arc::new(crate::media::EngineMicrophone::new(&self.inner)) as Arc<dyn Microphone>)
        });
        set
    }

    /// Drops the recording and lets the microphone go.
    pub fn discard_recording(&self) {
        if self.recorder() != RecorderState::Idle {
            self.inner.voice_messages.recorder.discard();
        }
    }

    /// Ends the recording and gives it to `deliver`, on another thread; the
    /// composer is free at once. False if there is none to send.
    pub fn finish_recording(&self, deliver: impl FnOnce(VoiceRecording) + Send + 'static) -> bool {
        self.inner.voice_messages.recorder.finish(deliver)
    }

    /// Where the audio file `id` stands; `None` before it was begun and once
    /// it was heard to its end.
    pub fn playback(&self, id: Uuid) -> Option<Playback> {
        self.inner.voice_messages.player.playback(id)
    }

    /// Whether the file can be played as far as is known: one that failed
    /// cannot, nor can Opus without the media core.
    pub fn can_play(&self, id: Uuid, voice: bool) -> bool {
        (!voice || self.has_voice_messages()) && !self.inner.voice_messages.player.unplayable(id)
    }

    /// Plays the audio attachment `id`, downloaded from `path`, from where it
    /// was paused. What plays is paused.
    pub fn play_audio(&self, id: Uuid, path: &str) {
        let device = self.inner.settings().output;
        let fetch = self.fetch(path);
        self.inner
            .voice_messages
            .player
            .play(id, device.into(), fetch);
    }

    pub fn pause_audio(&self, id: Uuid) {
        self.inner.voice_messages.player.pause(id);
    }

    /// Goes to `millis` of the file; `length` where it is known without it.
    /// What plays goes on from there, another file waits there.
    pub fn seek_audio(&self, id: Uuid, path: &str, millis: u64, length: Option<u64>) {
        let device = self.inner.settings().output;
        let fetch = self.fetch(path);
        let player = &self.inner.voice_messages.player;
        player.seek(id, millis, length, device.into(), fetch);
    }

    /// Stops the sound and forgets where the audio files stand: the
    /// conversation or the account was left. Videos pause and keep their
    /// place until the app closes.
    pub fn stop_audio(&self) {
        self.inner.voice_messages.player.stop();
    }

    fn fetch(&self, path: &str) -> Fetch {
        let client = self.inner.client().clone();
        let runtime = self.inner.runtime().handle().clone();
        let path = path.to_owned();
        Box::new(move |wanted| {
            runtime.block_on(async {
                let load = client.http().bytes(&path, Download::File);
                tokio::pin!(load);
                loop {
                    tokio::select! {
                        loaded = &mut load => break loaded.map_err(|e| e.to_string()),
                        () = tokio::time::sleep(WANTED_POLL) => {
                            if !wanted() {
                                break Err(String::new());
                            }
                        }
                    }
                }
            })
        })
    }

    /// Stands in for the devices of voice messages (interface tests).
    #[cfg(feature = "testing")]
    pub fn set_voice_devices(
        &self,
        microphone: Arc<crate::fakes::FakeMicrophone>,
        speakers: Arc<crate::fakes::FakeSpeakers>,
    ) {
        *self.inner.voice_messages.microphone.write() = Some(microphone);
        self.inner
            .voice_messages
            .player
            .set_devices(speakers, crate::fakes::opus_decoder);
    }
}
