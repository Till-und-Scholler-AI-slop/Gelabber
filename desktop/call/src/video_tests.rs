//! The chat's video player (GEL-271) with the fixtures of
//! tests/fixtures/video, fake speakers and fake decoders: pictures follow
//! the sound, one thing plays at a time, and a row learns what it shows.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::fakes::{self, FakeSpeakers, FakeVideoDecoders, picture_micros};
use crate::pictures::{AHEAD, NoVideoDecoders, VideoDecoders};
use crate::playback::{Fetch, Load, PlaybackPhase, Player, Progress};
use crate::posters::{FetchStart, POSTER_BYTES, Posters};
use crate::video::{Poster, Unplayable, VideoPhase, VideoPlayback};
use crate::video_file::VideoTrack;
use crate::{Frame, synth};

const PATIENCE: Duration = Duration::from_secs(10);

fn fixture(name: &str) -> PathBuf {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/video");
    PathBuf::from(folder).join(name)
}

/// The video as it is in the media cache already.
fn cached(name: &str) -> Load {
    let path = fixture(name);
    Load::Video(Box::new(move |_, _| Ok(path)))
}

/// The times of the fixture's units, in microseconds, in order.
fn times(name: &str) -> Vec<i64> {
    let file = std::fs::File::open(fixture(name)).unwrap();
    let mut track = VideoTrack::open(Box::new(file)).unwrap();
    std::iter::from_fn(|| track.next())
        .map(|u| u.micros)
        .collect()
}

/// The time of the picture on screen at `millis`: the last one by then.
fn at(name: &str, millis: i64) -> i64 {
    let times = times(name);
    *times.iter().filter(|t| **t <= millis * 1000).max().unwrap()
}

struct Bench {
    player: Player,
    speakers: Arc<FakeSpeakers>,
    decoders: Arc<FakeVideoDecoders>,
    changed: mpsc::Receiver<()>,
}

fn bench_with(decoders: Arc<dyn VideoDecoders>) -> (Player, Arc<FakeSpeakers>, mpsc::Receiver<()>) {
    let speakers = Arc::new(FakeSpeakers::default());
    let (change, changed) = mpsc::channel();
    let player = Player::new(speakers.clone(), fakes::opus_decoder, decoders, move || {
        let _ = change.send(());
    });
    (player, speakers, changed)
}

fn bench() -> Bench {
    let decoders = Arc::new(FakeVideoDecoders::default());
    let (player, speakers, changed) = bench_with(decoders.clone());
    Bench {
        player,
        speakers,
        decoders,
        changed,
    }
}

impl Bench {
    #[track_caller]
    fn until(&self, done: impl Fn() -> bool) {
        until(&self.changed, done);
    }

    fn video(&self, id: Uuid) -> VideoPlayback {
        self.player.video(id)
    }

    fn phase(&self, id: Uuid) -> VideoPhase {
        self.video(id).phase
    }

    /// The time of the picture `id` shows.
    fn shown(&self, id: Uuid) -> Option<i64> {
        self.video(id).picture.map(|p| picture_micros(&p))
    }

    /// Plays `id`, until it sounds as the `streams`-th stream.
    #[track_caller]
    fn play(&self, id: Uuid, name: &str, streams: usize) {
        self.player
            .play(id, "Headset".to_owned().into(), cached(name));
        self.wait_playing(id, streams);
    }

    #[track_caller]
    fn wait_playing(&self, id: Uuid, streams: usize) {
        self.until(|| self.phase(id) == VideoPhase::Playing);
        wait_streams(&self.speakers, streams);
    }

    /// The speakers have sounded for `millis`, and the picture at
    /// `file_millis` of the file shows.
    #[track_caller]
    fn hear(&self, id: Uuid, name: &str, millis: u64, file_millis: u64) {
        self.speakers.heard(millis);
        let want = at(name, file_millis as i64);
        self.until(|| self.shown(id) == Some(want));
    }
}

/// The speakers got the `count`-th stream: they get it right after the
/// player says that it sounds.
#[track_caller]
fn wait_streams(speakers: &FakeSpeakers, count: usize) {
    let started = Instant::now();
    while speakers.streams().len() < count {
        assert!(started.elapsed() < PATIENCE, "no stream");
        std::thread::yield_now();
    }
}

#[track_caller]
fn until(changed: &mpsc::Receiver<()>, done: impl Fn() -> bool) {
    while !done() {
        changed.recv_timeout(PATIENCE).expect("the player changes");
    }
}

#[test]
fn a_video_shows_its_pictures_as_its_sound_moves_and_ends_at_its_end() {
    let bench = bench();
    let id = Uuid::new_v4();
    let name = "h264-aac.mp4";
    assert_eq!(bench.phase(id), VideoPhase::Idle);
    bench.play(id, name, 1);
    let stream = &bench.speakers.streams()[0];
    assert_eq!((stream.device.as_str(), stream.rate), ("Headset", 48_000));
    bench.until(|| bench.shown(id) == Some(times(name)[0]));
    let video = bench.video(id);
    assert_eq!((video.size, video.length), (Some((128, 96)), Some(2000)));
    let mut serial = video.picture.unwrap().serial;
    for millis in [300, 1000, 1700] {
        bench.hear(id, name, millis, millis);
        let video = bench.video(id);
        assert_eq!(video.millis, millis);
        let next = video.picture.unwrap().serial;
        assert!(next > serial, "a new picture at {millis}");
        serial = next;
    }
    bench.speakers.finish();
    bench.until(|| bench.phase(id) == VideoPhase::Ended);
    let video = bench.video(id);
    assert_eq!(video.millis, 0);
    assert!(video.picture.is_none());
    bench.decoders.wait_running(0);
    // From its start again.
    bench.play(id, name, 2);
    assert_eq!(bench.video(id).millis, 0);
}

#[test]
fn a_video_without_sound_plays_on_a_silent_clock() {
    let bench = bench();
    let id = Uuid::new_v4();
    let name = "h264-silent.mp4";
    bench.play(id, name, 1);
    let stream = &bench.speakers.streams()[0];
    assert_eq!((stream.rate, stream.channels), (8_000, 1));
    assert_eq!(stream.frames, 16_000, "as long as the pictures");
    bench.hear(id, name, 1200, 1200);
    bench.speakers.finish();
    bench.until(|| bench.phase(id) == VideoPhase::Ended);
}

#[test]
fn a_paused_video_keeps_its_place_and_picture_and_decodes_no_more() {
    let bench = bench();
    let id = Uuid::new_v4();
    let name = "vp9-opus.webm";
    bench.play(id, name, 1);
    bench.hear(id, name, 1000, 1000);
    let picture = bench.video(id).picture.unwrap();
    bench.player.pause(id);
    bench.decoders.wait_running(0);
    let video = bench.video(id);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 1000));
    assert_eq!(video.picture.unwrap().serial, picture.serial);
    // Only a few pictures ahead were decoded.
    let shown = times(name)
        .iter()
        .position(|t| *t == picture_micros(&picture));
    assert!(bench.decoders.units() <= shown.unwrap() + 1 + AHEAD);

    // On from there: the picture of the place first, then the next.
    bench.play(id, name, 2);
    bench.until(|| bench.video(id).picture.unwrap().serial != picture.serial);
    assert_eq!(bench.shown(id), Some(at(name, 1000)));
    bench.hear(id, name, 500, 1500);
    assert_eq!(bench.video(id).millis, 1500);
}

#[test]
fn a_seek_goes_on_from_the_place_with_its_picture() {
    let bench = bench();
    let id = Uuid::new_v4();
    let name = "av1-opus.webm";
    bench.play(id, name, 1);
    bench.hear(id, name, 200, 200);
    let seek = |millis| {
        let output = "Headset".to_owned().into();
        bench.player.seek(id, millis, None, output, cached(name));
    };
    seek(1500);
    bench.wait_playing(id, 2);
    bench.until(|| bench.shown(id) == Some(at(name, 1500)));
    assert_eq!(bench.video(id).millis, 1500);
    // Back, past a keyframe.
    seek(400);
    bench.wait_playing(id, 3);
    bench.until(|| bench.shown(id) == Some(at(name, 400)));
    bench.hear(id, name, 600, 1000);
    // A paused video waits at the place, with the picture of there.
    bench.player.pause(id);
    seek(1800);
    let video = bench.video(id);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 1800));
    bench.until(|| bench.shown(id) == Some(at(name, 1800)));
    bench.decoders.wait_running(0);
    assert_eq!(bench.phase(id), VideoPhase::Paused);
    assert_eq!(bench.speakers.streams().len(), 3, "no sound");
    // While an audio file plays, it keeps playing and the picture waits.
    let song = Uuid::new_v4();
    bench.play_song(song, 4);
    seek(300);
    assert_eq!(bench.video(id).millis, 300);
    assert!(bench.speakers.is_playing());
    assert_eq!(bench.shown(id), Some(at(name, 1800)));
    // Played on, it starts at the place.
    bench.play(id, name, 5);
    bench.until(|| bench.shown(id) == Some(at(name, 300)));
}

/// Ten seconds of an audio file.
fn ten_seconds() -> Fetch {
    Box::new(|_| Ok(synth::wave(&vec![0.5; 80_000], 8_000, 1.0)))
}

impl Bench {
    /// Plays ten seconds of an audio file, until it sounds as the
    /// `streams`-th stream.
    #[track_caller]
    fn play_song(&self, id: Uuid, streams: usize) {
        self.player.play(id, String::new().into(), ten_seconds());
        self.until(|| {
            self.player
                .playback(id)
                .is_some_and(|p| p.phase == PlaybackPhase::Playing)
        });
        wait_streams(&self.speakers, streams);
    }
}

#[test]
fn a_video_pauses_an_audio_file_and_the_other_way_round() {
    let bench = bench();
    let (song, clip) = (Uuid::new_v4(), Uuid::new_v4());
    let audio = |id| bench.player.playback(id).map(|p| (p.phase, p.millis));
    bench.play_song(song, 1);
    bench.speakers.heard(3000);
    bench.play(clip, "vp8-vorbis.webm", 2);
    assert_eq!(audio(song), Some((PlaybackPhase::Paused, 3000)));
    bench.hear(clip, "vp8-vorbis.webm", 700, 700);
    bench.play_song(song, 3);
    let video = bench.video(clip);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 700));
    bench.decoders.wait_running(0);
}

#[test]
fn another_speed_plays_the_sound_at_another_rate_from_the_same_place() {
    let bench = bench();
    let id = Uuid::new_v4();
    let name = "h264-silent.mp4";
    bench.player.set_speed(1.5);
    bench.play(id, name, 1);
    assert_eq!(bench.speakers.streams()[0].rate, 12_000);
    bench.hear(id, name, 400, 600);
    assert_eq!(bench.video(id).millis, 600, "the file's time");
    bench.player.set_speed(0.5);
    bench.wait_playing(id, 2);
    let stream = &bench.speakers.streams()[1];
    assert_eq!(stream.rate, 4_000);
    assert_eq!(stream.frames, 1400 * 8, "the rest of the file");
    assert_eq!(bench.video(id).millis, 600);
    // Half a second of the file in a second.
    bench.hear(id, name, 1000, 1100);
    assert_eq!(bench.video(id).millis, 1100);
}

#[test]
fn the_clock_of_the_speakers_counts_the_files_time_at_any_speed() {
    let progress = Progress::default();
    progress.set_rate(8_000);
    progress.set_speed(2.0);
    // Handed over far ahead; a second has sounded.
    progress.set(80_000);
    progress.start_clock(Instant::now() - Duration::from_secs(1));
    let millis = progress.millis();
    assert!((2000..2500).contains(&millis), "{millis}");
}

/// The loudest sample.
fn peak(samples: &[i16]) -> i32 {
    samples.iter().map(|s| i32::from(*s).abs()).max().unwrap()
}

#[test]
fn volume_and_mute_change_the_sound_that_plays() {
    let bench = bench();
    bench.speakers.hold();
    let id = Uuid::new_v4();
    bench.play(id, "h264-aac.mp4", 1);
    // Past the encoder's start.
    bench.speakers.read(9600);
    let full = peak(&bench.speakers.read(4800));
    assert!(full > 1000, "{full}");
    bench.player.set_gain(0.5);
    let half = peak(&bench.speakers.read(4800));
    assert!(
        (full * 4 / 10..full * 6 / 10).contains(&half),
        "{full} {half}"
    );
    bench.player.set_gain(0.0);
    assert_eq!(peak(&bench.speakers.read(4800)), 0);
}

#[test]
fn a_video_without_a_decoder_here_is_unplayable_and_says_why() {
    let bench = bench();
    bench.decoders.without_h264();
    let id = Uuid::new_v4();
    bench
        .player
        .play(id, String::new().into(), cached("h264-aac.mp4"));
    let codec = VideoPhase::Unplayable(Unplayable::Codec);
    bench.until(|| bench.phase(id) == codec);
    // A sound file is no video.
    let song = Uuid::new_v4();
    let path = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/audio/tone.m4a"));
    let load = Load::Video(Box::new(move |_, _| Ok(path)));
    bench.player.play(song, String::new().into(), load);
    bench.until(|| bench.phase(song) == VideoPhase::Unplayable(Unplayable::NoVideo));
    assert!(bench.speakers.streams().is_empty());
    assert!(bench.player.take_notices().is_empty(), "the row says it");
    // Still so when tried again.
    bench
        .player
        .play(id, String::new().into(), cached("h264-aac.mp4"));
    bench.until(|| bench.phase(id) == codec);

    // A build without the media core.
    let (player, _, changed) = bench_with(Arc::new(NoVideoDecoders));
    assert!(!player.has_videos());
    player.play(id, String::new().into(), cached("vp8-vorbis.webm"));
    let none = VideoPhase::Unplayable(Unplayable::NoMediaCore);
    until(&changed, || player.video(id).phase == none);
}

#[test]
fn a_video_shows_how_far_its_download_is() {
    let bench = bench();
    let id = Uuid::new_v4();
    let (arrive, arrived) = mpsc::channel::<()>();
    let load = Load::Video(Box::new(move |_, percent| {
        percent(None);
        percent(Some(40));
        let _ = arrived.recv();
        Ok(fixture("vp8-vorbis.webm"))
    }));
    bench.player.play(id, String::new().into(), load);
    bench.until(|| bench.phase(id) == VideoPhase::Downloading(Some(40)));
    arrive.send(()).unwrap();
    bench.wait_playing(id, 1);
}

#[test]
fn a_failed_download_says_so_and_the_video_stands_as_before() {
    let bench = bench();
    let id = Uuid::new_v4();
    let text = "Keine Verbindung."; // i18n-ok: a test's
    let offline = Load::Video(Box::new(move |_, _| Err(text.into())));
    bench.player.play(id, String::new().into(), offline);
    bench.until(|| bench.phase(id) == VideoPhase::Idle);
    assert_eq!(bench.player.take_notices(), ["Keine Verbindung."]);
}

#[test]
fn leaving_the_conversation_pauses_a_video_where_it_is_and_forgets_audio_files() {
    let bench = bench();
    let (song, clip) = (Uuid::new_v4(), Uuid::new_v4());
    let name = "vp9-opus.webm";
    bench.play_song(song, 1);
    bench.play(clip, name, 2);
    bench.hear(clip, name, 1400, 1400);
    bench.player.stop();
    let video = bench.video(clip);
    assert_eq!((video.phase, video.millis), (VideoPhase::Paused, 1400));
    assert_eq!(
        video.picture.map(|p| picture_micros(&p)),
        Some(at(name, 1400))
    );
    assert_eq!(bench.player.playback(song), None);
    bench.decoders.wait_running(0);
}

#[test]
fn only_the_last_few_paused_videos_keep_their_picture() {
    let bench = bench();
    let ids: Vec<Uuid> = (0..6).map(|_| Uuid::new_v4()).collect();
    for (n, id) in ids.iter().enumerate() {
        bench.play(*id, "vp8-vorbis.webm", n + 1);
        bench.until(|| bench.shown(*id).is_some());
    }
    let kept: Vec<bool> = ids.iter().map(|id| bench.shown(*id).is_some()).collect();
    assert_eq!(kept, [false, false, true, true, true, true]);
    assert!(ids.iter().all(|id| bench.phase(*id) != VideoPhase::Idle));
}

struct PosterBench {
    posters: Posters,
    decoders: Arc<FakeVideoDecoders>,
    changed: mpsc::Receiver<()>,
    fetched: Arc<Mutex<Vec<u64>>>,
}

fn poster_bench() -> PosterBench {
    let decoders = Arc::new(FakeVideoDecoders::default());
    let (change, changed) = mpsc::channel();
    let posters = Posters::new(decoders.clone(), move || {
        let _ = change.send(());
    });
    PosterBench {
        posters,
        decoders,
        changed,
        fetched: Arc::default(),
    }
}

impl PosterBench {
    /// The start of the fixture: its first half, as if that were 2 MB.
    fn start(&self, name: &str) -> FetchStart {
        let data = std::fs::read(fixture(name)).unwrap();
        let fetched = self.fetched.clone();
        Box::new(move |max| {
            fetched.lock().unwrap().push(max);
            let length = data.len() as u64;
            Ok((data[..data.len() / 2].to_vec(), length))
        })
    }

    #[track_caller]
    fn poster(&self, id: Uuid, name: &str) -> Poster {
        loop {
            match self.posters.get(id, || self.start(name)) {
                Poster::Loading => {
                    self.changed.recv_timeout(PATIENCE).expect("a poster");
                }
                poster => return poster,
            }
        }
    }
}

fn picture(poster: Poster) -> Option<(Arc<Frame>, (u32, u32))> {
    match poster {
        Poster::Picture { picture, size } => Some((picture, size)),
        _ => None,
    }
}

#[test]
fn a_poster_is_the_first_picture_in_the_start_of_the_file() {
    let bench = poster_bench();
    let (first, size) = picture(bench.poster(Uuid::new_v4(), "h264-aac.mp4")).unwrap();
    assert_eq!(
        (picture_micros(&first), size),
        (times("h264-aac.mp4")[0], (128, 96))
    );
    // Its index behind the pictures: a plain tile.
    let plain = bench.poster(Uuid::new_v4(), "moov-at-end.mp4");
    assert!(matches!(plain, Poster::Plain), "{plain:?}");
    assert_eq!(*bench.fetched.lock().unwrap(), [POSTER_BYTES; 2]);
    bench.decoders.wait_running(0);
}

#[test]
fn a_poster_in_a_codec_without_a_decoder_says_so_before_play() {
    let bench = poster_bench();
    bench.decoders.without_h264();
    let poster = bench.poster(Uuid::new_v4(), "h264-aac.mp4");
    assert!(
        matches!(poster, Poster::Unplayable(Unplayable::Codec)),
        "{poster:?}"
    );
    let poster = bench.poster(Uuid::new_v4(), "vp8-vorbis.webm");
    assert!(picture(poster).is_some());
}

#[test]
fn a_poster_loads_once_and_a_failed_one_not_again_at_once() {
    let bench = poster_bench();
    let id = Uuid::new_v4();
    bench.poster(id, "vp8-vorbis.webm");
    bench.poster(id, "vp8-vorbis.webm");
    assert_eq!(bench.fetched.lock().unwrap().len(), 1);
    let offline = Uuid::new_v4();
    let tries = Arc::new(Mutex::new(0));
    let fetch = || -> FetchStart {
        let tries = tries.clone();
        Box::new(move |_| {
            *tries.lock().unwrap() += 1;
            Err("offline".into())
        })
    };
    while matches!(bench.posters.get(offline, fetch), Poster::Loading) {
        bench.changed.recv_timeout(PATIENCE).expect("an answer");
    }
    assert!(matches!(bench.posters.get(offline, fetch), Poster::Plain));
    assert_eq!(*tries.lock().unwrap(), 1);
}

/// The media core's own decoders, end to end: libvpx decodes VP8 on every
/// system.
#[cfg(feature = "media")]
#[test]
fn the_media_cores_decoder_shows_a_video_and_its_poster() {
    use crate::pictures::system_decoders;

    let (player, speakers, changed) = bench_with(system_decoders());
    let id = Uuid::new_v4();
    let name = "vp8-vorbis.webm";
    player.play(id, String::new().into(), cached(name));
    let size = |video: &VideoPlayback| video.picture.as_ref().map(|p| (p.width, p.height));
    until(&changed, || size(&player.video(id)) == Some((128, 96)));
    let first = player.video(id).picture.unwrap().serial;
    // The first picture shows before the sound starts.
    wait_streams(&speakers, 1);
    speakers.heard(1500);
    until(&changed, || {
        player.video(id).picture.is_some_and(|p| p.serial != first)
    });
    speakers.finish();
    until(&changed, || player.video(id).phase == VideoPhase::Ended);

    let (change, changed) = mpsc::channel();
    let posters = Posters::new(system_decoders(), move || {
        let _ = change.send(());
    });
    let data = std::fs::read(fixture(name)).unwrap();
    let start = || -> FetchStart {
        let data = data.clone();
        Box::new(move |_| Ok((data.clone(), data.len() as u64)))
    };
    let poster = loop {
        match posters.get(id, start) {
            Poster::Loading => changed.recv_timeout(PATIENCE).expect("a poster"),
            poster => break poster,
        }
    };
    let (picture, size) = picture(poster).expect("a picture");
    assert_eq!(
        ((picture.width, picture.height), size),
        ((128, 96), (128, 96))
    );
}

/// A phone's upright video is stored as a wide picture with a quarter turn
/// in its MP4 header: its poster and its pictures while it plays carry the
/// turn, so the row shows it upright.
#[test]
fn an_upright_phone_video_shows_turned() {
    let turned =
        crate::mp4_rotation::tests::turned(&std::fs::read(fixture("h264-aac.mp4")).unwrap(), 90);
    let folder = std::env::temp_dir().join(format!("gelabber-turned-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("upright.mp4");
    std::fs::write(&path, &turned).unwrap();

    let posters = poster_bench();
    let start = || -> FetchStart {
        let turned = turned.clone();
        Box::new(move |_| Ok((turned.clone(), turned.len() as u64)))
    };
    let poster_id = Uuid::new_v4();
    let poster = loop {
        match posters.posters.get(poster_id, start) {
            Poster::Loading => {
                posters.changed.recv_timeout(PATIENCE).expect("a poster");
            }
            poster => break poster,
        }
    };
    let (first, _) = picture(poster).expect("a poster");
    assert_eq!(first.rotation, 90);

    let bench = bench();
    let id = Uuid::new_v4();
    let load = {
        let path = path.clone();
        Load::Video(Box::new(move |_, _| Ok(path)))
    };
    bench.player.play(id, "Headset".to_owned().into(), load);
    bench.wait_playing(id, 1);
    bench.until(|| bench.video(id).picture.is_some());
    assert_eq!(bench.video(id).picture.unwrap().rotation, 90);
    // The size stays the file's own; the turn is the picture's.
    assert_eq!(bench.video(id).size, Some((128, 96)));
    let _ = std::fs::remove_dir_all(folder);
}
