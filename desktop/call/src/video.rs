//! Video attachments on a [`Call`] (GEL-271): the chat's player plays one
//! video at a time on the output device of calls, as it plays audio files
//! and voice messages, and a row shows the video's first picture before
//! anyone plays it.
//!
//! A row reads [`Call::video`] each frame and draws its picture; nothing
//! here blocks the calling thread.

use std::sync::Arc;
use std::time::Duration;

use gelabber_client::media_cache::FetchError;
use uuid::Uuid;

use crate::playback::{FetchFile, Load};
use crate::posters::FetchStart;
use crate::{Call, Frame};

/// The speeds a video plays at, [`Call::set_video_speed`]'s steps.
pub const VIDEO_SPEEDS: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];

/// How often a download looks whether its video is still to be played.
const WANTED_POLL: Duration = Duration::from_millis(200);

/// Why a video does not play here. Its row keeps "Öffnen" and says that it
/// cannot be played here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unplayable {
    /// No decoder on this system for its codec: H.264 where the system has
    /// none, or a codec the app does not decode at all (HEVC, say).
    Codec,
    /// No video track, or not in a container the app reads.
    NoVideo,
    Damaged,
    /// This build has no media core.
    NoMediaCore,
}

/// Where a video stands, as its row shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoPhase {
    /// Not begun: its poster and a play button.
    Idle,
    /// The file comes into the media cache; the share in percent once the
    /// server said how large it is.
    Downloading(Option<u8>),
    /// The file is here, its decoder and its sound start.
    Starting,
    Playing,
    /// Its picture and its place stay.
    Paused,
    /// Played to its end and back at its start.
    Ended,
    Unplayable(Unplayable),
}

/// A video now ([`Call::video`]).
#[derive(Clone, Debug)]
pub struct VideoPlayback {
    pub phase: VideoPhase,
    /// Where it stands, in its own time at any speed.
    pub millis: u64,
    /// How long it plays; `None` until its file was opened.
    pub length: Option<u64>,
    /// Width and height as the file says; `None` until it was opened.
    pub size: Option<(u32, u32)>,
    /// The picture at `millis`, at most 1920 x 1080; `None` before the
    /// first picture, after its end, and for a paused video whose picture
    /// made room for those of a few others played since (the row shows its
    /// poster then). Its `serial` changes with every new picture.
    pub picture: Option<Arc<Frame>>,
}

/// A video's first picture before it is played ([`Call::video_poster`]).
#[derive(Clone, Debug)]
pub enum Poster {
    /// The start of the file is on its way.
    Loading,
    /// Scaled to fit 840 x 472; `size` is the video's own.
    Picture {
        picture: Arc<Frame>,
        size: (u32, u32),
    },
    /// The first 2 MB hold no picture (the file's index at its end) or
    /// could not be loaded: a plain tile with a play button.
    Plain,
    /// Known before play: the row shows "Öffnen" and the note at once.
    Unplayable(Unplayable),
}

impl Call {
    /// Whether this build plays videos at all; where not, every video row
    /// only offers "Öffnen".
    pub fn has_videos(&self) -> bool {
        self.inner.voice_messages.player().has_videos()
    }

    /// Where the video `id` stands, and its picture now. Asks for nothing.
    pub fn video(&self, id: Uuid) -> VideoPlayback {
        self.inner.voice_messages.player().video(id)
    }

    /// Plays the video `id` from where it stands, fetching it into the
    /// media cache as `name` first ([`VideoPhase::Downloading`]). What
    /// plays, a video or an audio file, is paused.
    pub fn play_video(&self, id: Uuid, name: &str) {
        let device = self.inner.settings().output;
        let fetch = Load::Video(self.fetch_video(id, name));
        self.inner
            .voice_messages
            .player()
            .play(id, device.into(), fetch);
    }

    /// Stops its sound and decoding; its place and picture stay. The row
    /// pauses a video that leaves the screen.
    pub fn pause_video(&self, id: Uuid) {
        self.inner.voice_messages.player().pause(id);
    }

    /// Goes to `millis` of the video. One that plays goes on from there,
    /// showing the picture there; a paused one waits there and shows the
    /// picture of there, unless something else plays meanwhile.
    pub fn seek_video(&self, id: Uuid, name: &str, millis: u64) {
        let device = self.inner.settings().output;
        let fetch = Load::Video(self.fetch_video(id, name));
        let player = self.inner.voice_messages.player();
        player.seek(id, millis, None, device.into(), fetch);
    }

    /// The first picture of the video `id`, for a row on screen: the first
    /// ask loads it from the start of the file, at most 2 MB. Posters of
    /// rows not asked for in a while make room for new ones and load again
    /// when asked; one that failed to load is tried again a minute later.
    pub fn video_poster(&self, id: Uuid) -> Poster {
        self.inner
            .voice_messages
            .posters()
            .get(id, || self.fetch_start(id))
    }

    /// The speed of every video, one of [`VIDEO_SPEEDS`] (other values are
    /// held to 0.5 to 2). The sound plays faster or slower and its pitch
    /// goes with it: nothing stretches the time. One that plays goes on
    /// from where it is.
    pub fn set_video_speed(&self, speed: f32) {
        let speed = speed.clamp(VIDEO_SPEEDS[0], VIDEO_SPEEDS[5]);
        self.inner.voice_messages.player().set_speed(speed);
    }

    /// The loudness of every video, 0 to 1, and whether they are muted; at
    /// once for the one that plays.
    pub fn set_video_volume(&self, volume: f32, muted: bool) {
        let gain = if muted { 0.0 } else { volume };
        self.inner.voice_messages.player().set_gain(gain);
    }

    fn fetch_video(&self, id: Uuid, name: &str) -> FetchFile {
        let client = self.inner.client().clone();
        let runtime = self.inner.runtime().handle().clone();
        let name = name.to_owned();
        Box::new(move |wanted, percent| {
            runtime.block_on(async {
                let mut last = None;
                let progress = |now: gelabber_client::http::Progress| {
                    if now.percent() != last {
                        last = now.percent();
                        percent(last);
                    }
                };
                let fetch = client.media().fetch(client.http(), id, &name, progress);
                tokio::pin!(fetch);
                loop {
                    tokio::select! {
                        fetched = &mut fetch => break match fetched {
                            Ok(path) => Ok(path),
                            // A sign-out meanwhile: nothing to tell.
                            Err(FetchError::Cleared) => Err(String::new()),
                            Err(FetchError::Download(error)) => Err(error.to_string()),
                        },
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

    fn fetch_start(&self, id: Uuid) -> FetchStart {
        let client = self.inner.client().clone();
        let runtime = self.inner.runtime().handle().clone();
        Box::new(move |max| {
            let path = format!("/api/attachments/{id}");
            let start = runtime.block_on(client.http().first_bytes(&path, max));
            let start = start.map_err(|error| error.to_string())?;
            Ok((start.bytes, start.length))
        })
    }

    /// Stands in for the speakers and the video decoders (interface tests):
    /// videos play with [`crate::fakes::FakeVideoDecoders`]' pictures.
    #[cfg(feature = "testing")]
    pub fn set_video_devices(
        &self,
        speakers: Arc<crate::fakes::FakeSpeakers>,
        decoders: Arc<crate::fakes::FakeVideoDecoders>,
    ) {
        let messages = &self.inner.voice_messages;
        messages
            .player()
            .set_devices(speakers, crate::fakes::opus_decoder);
        messages.player().set_video_decoders(decoders.clone());
        messages.posters().set_decoders(decoders);
    }
}
