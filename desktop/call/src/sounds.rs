//! Plays the call cues (web/src/voice/callSounds.ts): one at a time, a new
//! one cuts the previous, on the output device chosen for calls. In a call
//! they play in its own output ([`crate::call_output`]). Where that does not
//! run, Linux pipes the WAV into the sound server's player, told the sink,
//! and Windows plays it through waveOut on the device of the chosen endpoint.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use parking_lot::Mutex;

use crate::Sound;
use crate::call_output::{self, CallOutput, InCall};
use crate::synth::{self, Cue};

/// The groups of call sounds, each with a switch of its own beneath the
/// main one (web/src/voice/callSoundGroups.ts), in the settings' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundGroup {
    Presence,
    Controls,
    OtherMute,
    Live,
    Viewers,
    Ptt,
}

impl SoundGroup {
    pub const ALL: [Self; 6] = [
        Self::Presence,
        Self::Controls,
        Self::OtherMute,
        Self::Live,
        Self::Viewers,
        Self::Ptt,
    ];

    /// Its name in the stored settings (`CallSoundGroup`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Presence => "presence",
            Self::Controls => "controls",
            Self::OtherMute => "otherMute",
            Self::Live => "live",
            Self::Viewers => "viewers",
            Self::Ptt => "ptt",
        }
    }

    /// Its sounds, in the settings' order (`soundsOf`).
    pub fn sounds(self) -> impl Iterator<Item = Sound> {
        Sound::ALL
            .into_iter()
            .filter(move |sound| Cue::of(*sound).group() == Some(self))
    }
}

/// Which groups are heard; all until switched off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundGroups([bool; SoundGroup::ALL.len()]);

impl Default for SoundGroups {
    fn default() -> Self {
        Self([true; SoundGroup::ALL.len()])
    }
}

impl SoundGroups {
    pub fn hears(self, group: SoundGroup) -> bool {
        self.0[group as usize]
    }

    pub fn set(&mut self, group: SoundGroup, on: bool) {
        self.0[group as usize] = on;
    }
}

/// What decides whether and how loud a cue plays (`MediaSettings`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SoundSettings {
    pub enabled: bool,
    pub volume: f64,
    pub output_volume: f64,
    pub groups: SoundGroups,
}

/// `wanted` in callSounds.ts.
pub(crate) fn wanted(settings: SoundSettings, cue: Cue) -> bool {
    settings.enabled
        && settings.volume > 0.0
        && settings.output_volume > 0.0
        && cue.group().is_none_or(|group| settings.groups.hears(group))
}

/// The element volume of the web: the cue volume times the output volume,
/// which an element cannot raise above 100 %.
pub(crate) fn volume(settings: SoundSettings) -> f64 {
    settings.volume * settings.output_volume.min(1.0)
}

#[derive(Default)]
pub(crate) struct Player {
    rendered: Mutex<HashMap<Cue, std::sync::Arc<Vec<f32>>>>,
    deafened: Mutex<bool>,
    output: Mutex<Output>,
    /// Tests: the cues that played, each with the output device it went to.
    #[cfg(test)]
    played: Mutex<Vec<(Cue, String)>>,
}

impl Player {
    fn samples(&self, cue: Cue) -> std::sync::Arc<Vec<f32>> {
        self.rendered
            .lock()
            .entry(cue)
            .or_insert_with(|| std::sync::Arc::new(synth::render(cue, cue.rate())))
            .clone()
    }

    /// A deafened call hears none of the call's events; switching stops
    /// what plays.
    pub(crate) fn set_deafened(&self, deafened: bool) {
        let mut current = self.deafened.lock();
        if *current != deafened {
            self.stop();
        }
        *current = deafened;
    }

    pub(crate) fn stop(&self) {
        self.output.lock().stop();
    }

    #[cfg(test)]
    pub(crate) fn played(&self) -> Vec<Cue> {
        self.played.lock().iter().map(|(cue, _)| *cue).collect()
    }

    /// The output device of each cue that played.
    #[cfg(test)]
    pub(crate) fn played_on(&self) -> Vec<String> {
        self.played
            .lock()
            .iter()
            .map(|(_, device)| device.clone())
            .collect()
    }

    /// `remote`: an event of the call, as [`Cue::remote`] says by default.
    /// `device`: the output device chosen for calls (`CallSettings::output`,
    /// the media core's id), empty for the system's default. `call`: the
    /// output of the call that runs, which comes first.
    pub(crate) fn play(
        &self,
        cue: Cue,
        remote: Option<bool>,
        settings: SoundSettings,
        device: &str,
        call: Option<Arc<dyn CallOutput>>,
    ) {
        let remote = remote.unwrap_or(cue.remote());
        if !wanted(settings, cue) || (*self.deafened.lock() && remote) {
            return;
        }
        #[cfg(test)]
        self.played.lock().push((cue, device.to_owned()));
        let rendered = Rendered {
            samples: self.samples(cue),
            rate: cue.rate(),
            volume: volume(settings),
        };
        self.output.lock().play(rendered, device, call);
    }
}

/// A cue and how loud it plays.
struct Rendered {
    samples: Arc<Vec<f32>>,
    rate: u32,
    volume: f64,
}

impl Rendered {
    /// Plays it in `call`'s output, and returns the WAV of what is left for
    /// the system's players: all of it without a call.
    fn left_by(&self, call: Option<&dyn CallOutput>, stopped: &Receiver<()>) -> Option<Vec<u8>> {
        let played = call.map(|call| {
            let volume = self.volume as f32;
            let samples: Vec<f32> = self.samples.iter().map(|s| s * volume).collect();
            call_output::play(call, &samples, self.rate, stopped, |_| {})
        });
        let from = match played {
            Some(InCall::Finished | InCall::Stopped) => return None,
            Some(InCall::Left(from)) => from,
            None => 0,
        };
        Some(synth::wave(&self.samples[from..], self.rate, self.volume))
    }
}

/// Each cue plays on a thread of its own: it plays in the call's output, or
/// finds the device and plays there, and ends the sound early once [`Output::stop`] drops its sender.
#[derive(Default)]
struct Output {
    waiter: Option<std::sync::mpsc::Sender<()>>,
    #[cfg(unix)]
    programs: Programs,
    /// The first of the players that started, so later cues skip the others.
    #[cfg(unix)]
    player: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Tests: the process of each player that starts.
    #[cfg(all(unix, test))]
    started: Option<std::sync::mpsc::Receiver<u32>>,
    /// Tests: the process of each `pactl` that starts.
    #[cfg(all(unix, test))]
    listing: Option<std::sync::mpsc::Receiver<u32>>,
}

/// What a cue runs on Linux; tests put in stand-ins.
#[cfg(unix)]
#[derive(Clone)]
pub(crate) struct Programs {
    /// [`PLAYERS`].
    pub(crate) players: Vec<Vec<String>>,
    /// Lists the sinks (see [`sink_of`]).
    pactl: String,
    /// How long `pactl` may take before the cue plays on the default.
    pactl_timeout: std::time::Duration,
}

#[cfg(unix)]
impl Default for Programs {
    fn default() -> Self {
        Self {
            players: PLAYERS
                .iter()
                .map(|player| player.iter().map(|arg| (*arg).to_owned()).collect())
                .collect(),
            pactl: "pactl".to_owned(),
            // It answers in tens of milliseconds; longer means a sound
            // server that hangs, where the cue would wait with it.
            pactl_timeout: std::time::Duration::from_secs(1),
        }
    }
}

/// Players that take a WAV on stdin, best first. The first two are told
/// the sink (see [`player_command`]); aplay only reaches ALSA's default.
#[cfg(unix)]
const PLAYERS: &[&[&str]] = &[
    &["paplay", "--client-name=Gelabber"],
    &["pw-play", "-"],
    &["aplay", "-q"],
];

/// The command line of `player` for the sink `sink`, or the sound server's
/// default without one: paplay takes `--device`, pw-play `--target` (both
/// accept the sink's name), each before its other arguments.
#[cfg(unix)]
pub(crate) fn player_command(player: &[impl AsRef<str>], sink: Option<&str>) -> Vec<String> {
    let mut command: Vec<String> = player.iter().map(|arg| arg.as_ref().to_owned()).collect();
    let program = std::path::Path::new(&command[0]).file_name();
    let flag = match program.and_then(|name| name.to_str()) {
        Some("paplay") => "--device",
        Some("pw-play") => "--target",
        _ => return command,
    };
    if let Some(sink) = sink {
        command.insert(1, format!("{flag}={sink}"));
    }
    command
}

/// The longest device name libwebrtc's audio device module keeps,
/// `kAdmMaxDeviceNameSize` less its terminating zero.
#[cfg(unix)]
const ADM_NAME_BYTES: usize = 127;

/// The name of the sink that the media core lists as `device`, out of
/// `pactl list sinks` in the C locale. libwebrtc's PulseAudio module names
/// a sink by its description, and the core numbers repeated names "(2)",
/// "(3)" in the order the sound server lists them
/// (`ListAudioDevices` in native/src/audio_device_list.h); this repeats that.
///
/// The module keeps the first [`ADM_NAME_BYTES`] bytes of a description.
/// Where that cuts through a character, the core drops the broken last
/// character (`AudioDeviceText`, GEL-492), which is the cut at a character
/// boundary this makes too.
#[cfg(unix)]
fn sink_named(listing: &str, device: &str) -> Option<String> {
    if device.is_empty() {
        return None;
    }
    let mut seen: HashMap<&str, u32> = HashMap::new();
    let mut name = None;
    for line in listing.lines() {
        if line.starts_with("Sink #") {
            name = None;
            continue;
        }
        let line = line.trim_start();
        if let Some(sink) = line.strip_prefix("Name: ") {
            name = Some(sink.trim_end());
        } else if let Some(description) = line.strip_prefix("Description: ") {
            let mut description = description.trim_end();
            if description.len() > ADM_NAME_BYTES {
                let mut end = ADM_NAME_BYTES;
                while !description.is_char_boundary(end) {
                    end -= 1;
                }
                description = &description[..end];
            }
            let repeat = seen.entry(description).or_default();
            *repeat += 1;
            let listed = if *repeat > 1 {
                format!("{description} ({repeat})")
            } else {
                description.to_owned()
            };
            if listed == device {
                return name.map(str::to_owned);
            }
        }
    }
    None
}

/// Asks the sound server (PulseAudio or PipeWire's pulse server) for the
/// sink of `device`; `None` plays on its default. `pactl` gets
/// [`Programs::pactl_timeout`] and is killed after it, or once `stopped`'s
/// sender is gone. `listing` hears its process id.
#[cfg(unix)]
pub(crate) fn sink_of(
    programs: &Programs,
    device: &str,
    stopped: &std::sync::mpsc::Receiver<()>,
    listing: impl FnOnce(u32),
) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    if device.is_empty() {
        return None;
    }
    let until = std::time::Instant::now() + programs.pactl_timeout;
    let listed = Command::new(&programs.pactl)
        .args(["list", "sinks"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
        .and_then(|mut child| {
            listing(child.id());
            // Read off this thread: a long listing fills the pipe before
            // pactl ends.
            let (sender, read) = std::sync::mpsc::channel();
            if let Some(mut stdout) = child.stdout.take() {
                std::thread::spawn(move || {
                    let mut listing = Vec::new();
                    let _ = stdout.read_to_end(&mut listing);
                    let _ = sender.send(listing);
                });
            }
            let listing = loop {
                if matches!(stopped.try_recv(), Err(TryRecvError::Disconnected)) {
                    break None;
                }
                let left = until.saturating_duration_since(std::time::Instant::now());
                match read.recv_timeout(left.min(POLL)) {
                    Ok(listing) => break Some(listing),
                    Err(RecvTimeoutError::Timeout) if !left.is_zero() => {}
                    Err(_) => break None,
                }
            };
            // The listing ends as pactl does; this reaps it, or kills one
            // that is still there.
            let ended = wait_for(&mut child, stopped, Some(until));
            listing.filter(|_| ended.is_some_and(|status| status.success()))
        });
    let sink = listed.and_then(|listed| sink_named(&String::from_utf8_lossy(&listed), device));
    if sink.is_none() {
        tracing::debug!(
            device,
            "no sink for the call's output device; playing on the default"
        );
    }
    sink
}

/// The waveOut device whose endpoint is `device` (the Core Audio endpoint id
/// that the media core lists), out of each device's endpoint in waveOut
/// order; `None` for the default, or a device that is gone.
#[cfg_attr(not(windows), allow(dead_code))]
fn wave_device(device: &str, endpoints: impl IntoIterator<Item = Option<String>>) -> Option<u32> {
    if device.is_empty() {
        return None;
    }
    let index = endpoints
        .into_iter()
        .position(|endpoint| endpoint.as_deref() == Some(device))?;
    u32::try_from(index).ok()
}

impl Output {
    fn stop(&mut self) {
        self.waiter = None;
    }

    #[cfg(unix)]
    fn play(&mut self, cue: Rendered, device: &str, call: Option<Arc<dyn CallOutput>>) {
        self.stop();
        let programs = self.programs.clone();
        let device = device.to_owned();
        let first = self.player.clone();
        let (waiter, stopped) = std::sync::mpsc::channel();
        self.waiter = Some(waiter);
        #[cfg(test)]
        let (started, listing) = {
            let (started, receiver) = std::sync::mpsc::channel();
            self.started = Some(receiver);
            let (listing, receiver) = std::sync::mpsc::channel();
            self.listing = Some(receiver);
            (started, listing)
        };
        std::thread::spawn(move || {
            use std::io::Write;
            use std::process::{Command, Stdio};
            use std::sync::atomic::Ordering;
            let Some(wav) = cue.left_by(call.as_deref(), &stopped) else {
                return;
            };
            let sink = sink_of(&programs, &device, &stopped, |pid| {
                #[cfg(test)]
                let _ = listing.send(pid);
                let _ = pid;
            });
            for (index, player) in programs
                .players
                .iter()
                .enumerate()
                .skip(first.load(Ordering::Acquire))
            {
                if matches!(
                    stopped.try_recv(),
                    Err(std::sync::mpsc::TryRecvError::Disconnected)
                ) {
                    return;
                }
                let command = player_command(player, sink.as_deref());
                let spawned = Command::new(&command[0])
                    .args(&command[1..])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                let Ok(mut child) = spawned else { continue };
                first.store(index, Ordering::Release);
                if let Some(mut stdin) = child.stdin.take() {
                    // A cue is a few hundred kilobytes at most; the pipe is
                    // written off this thread, which waits for the player.
                    std::thread::spawn(move || stdin.write_all(&wav));
                }
                #[cfg(test)]
                let _ = started.send(child.id());
                wait_for(&mut child, &stopped, None);
                return;
            }
            tracing::debug!("no sound player for call cues");
        });
    }

    /// waveOut rather than PlaySound, which knows the default device only.
    #[cfg(windows)]
    fn play(&mut self, cue: Rendered, device: &str, call: Option<Arc<dyn CallOutput>>) {
        self.stop();
        let device = device.to_owned();
        let (waiter, stopped) = std::sync::mpsc::channel();
        self.waiter = Some(waiter);
        std::thread::spawn(move || {
            if let Some(wav) = cue.left_by(call.as_deref(), &stopped) {
                windows_out::play(&device, &wav, cue.rate, &stopped);
            }
        });
    }

    #[cfg(not(any(unix, windows)))]
    fn play(&mut self, _cue: Rendered, _device: &str, _call: Option<Arc<dyn CallOutput>>) {}
}

/// How often a cue's thread looks whether its process ended or it was
/// stopped.
#[cfg(unix)]
const POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// Reaps `child` as soon as it ends and returns how it ended, or kills it
/// once `stopped`'s sender is gone or `until` has passed. Only this thread
/// waits on it, so the kill never hits a reused PID.
#[cfg(unix)]
pub(crate) fn wait_for(
    child: &mut std::process::Child,
    stopped: &std::sync::mpsc::Receiver<()>,
    until: Option<std::time::Instant>,
) -> Option<std::process::ExitStatus> {
    use std::sync::mpsc::RecvTimeoutError;
    loop {
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => return Some(status),
            Err(_) => return None,
        }
        let left = until.map_or(POLL, |until| {
            until.saturating_duration_since(std::time::Instant::now())
        });
        if left.is_zero() {
            break;
        }
        if !matches!(
            stopped.recv_timeout(left.min(POLL)),
            Err(RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

#[cfg(windows)]
pub(crate) mod windows_out {
    use std::collections::VecDeque;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Media::Audio::{
        CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR,
        WAVERR_STILLPLAYING, WHDR_DONE, waveOutClose, waveOutGetNumDevs, waveOutMessage,
        waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
    };
    use windows_sys::Win32::Media::MMSYSERR_NOERROR;
    use windows_sys::Win32::Media::Multimedia::{
        DRV_QUERYFUNCTIONINSTANCEID, DRV_QUERYFUNCTIONINSTANCEIDSIZE,
    };

    use crate::playback::{Ended, Stream};
    use crate::synth;

    /// The Core Audio endpoint id behind waveOut device `index`.
    fn endpoint(index: u32) -> Option<String> {
        // These messages take the device's index in place of a handle.
        let device = index as usize as HWAVEOUT;
        let mut bytes: u32 = 0;
        // SAFETY: the size message writes one u32, the byte count of the id
        // with its terminating zero.
        let asked = unsafe {
            waveOutMessage(
                device,
                DRV_QUERYFUNCTIONINSTANCEIDSIZE,
                std::ptr::from_mut(&mut bytes) as usize,
                0,
            )
        };
        if asked != MMSYSERR_NOERROR || bytes == 0 {
            return None;
        }
        let mut id = vec![0u16; (bytes as usize).div_ceil(2)];
        // SAFETY: `id` holds `bytes` bytes, the size the driver asked for.
        let asked = unsafe {
            waveOutMessage(
                device,
                DRV_QUERYFUNCTIONINSTANCEID,
                id.as_mut_ptr() as usize,
                bytes as usize,
            )
        };
        if asked != MMSYSERR_NOERROR {
            return None;
        }
        let end = id.iter().position(|unit| *unit == 0).unwrap_or(id.len());
        Some(String::from_utf16_lossy(&id[..end]))
    }

    /// Opens `device`, or the wave mapper (the system's default device) for
    /// none and one that is gone, for 16-bit PCM.
    fn open(device: &str, rate: u32, channels: u16) -> Option<HWAVEOUT> {
        // SAFETY: no arguments.
        let count = unsafe { waveOutGetNumDevs() };
        let target = super::wave_device(device, (0..count).map(endpoint));
        if target.is_none() && !device.is_empty() {
            tracing::debug!(
                device,
                "no waveOut device for the call's output device; playing on the default"
            );
        }
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(channels) * 2,
            nBlockAlign: channels * 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut out: HWAVEOUT = std::ptr::null_mut();
        // SAFETY: `format` is read during the call; no callback.
        let opened = unsafe {
            waveOutOpen(
                &mut out,
                target.unwrap_or(WAVE_MAPPER),
                &format,
                0,
                0,
                CALLBACK_NULL,
            )
        };
        if opened != MMSYSERR_NOERROR {
            tracing::debug!(opened, "waveOutOpen failed");
            return None;
        }
        Some(out)
    }

    /// Plays `wav` on `device` until it ends or `stopped`'s sender is gone.
    pub(super) fn play(device: &str, wav: &[u8], rate: u32, stopped: &Receiver<()>) {
        let Some(out) = open(device, rate, 1) else {
            return;
        };
        let samples = &wav[synth::WAVE_HEADER.min(wav.len())..];
        let mut header = WAVEHDR {
            lpData: samples.as_ptr().cast_mut(),
            dwBufferLength: samples.len() as u32,
            ..WAVEHDR::default()
        };
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        // SAFETY: `header` and the samples it points to outlive the sound:
        // this function returns only after reset and unprepare below.
        let written = unsafe {
            waveOutPrepareHeader(out, &mut header, size) == MMSYSERR_NOERROR
                && waveOutWrite(out, &mut header, size) == MMSYSERR_NOERROR
        };
        if written {
            // Unpreparing succeeds once the buffer has played.
            while let Err(RecvTimeoutError::Timeout) =
                stopped.recv_timeout(Duration::from_millis(100))
            {
                // SAFETY: as above.
                if unsafe { waveOutUnprepareHeader(out, &mut header, size) } != WAVERR_STILLPLAYING
                {
                    break;
                }
            }
        }
        // SAFETY: reset returns the buffer, so unpreparing it cannot fail
        // as still playing; a buffer unprepared already is left as it is.
        unsafe {
            waveOutReset(out);
            waveOutUnprepareHeader(out, &mut header, size);
            waveOutClose(out);
        }
    }

    /// Buffers on their way to the device, and how much sound each holds:
    /// together long enough for a busy moment of this process.
    const BUFFERS: usize = 8;
    const BUFFERS_PER_SECOND: usize = 20;

    /// A piece of a stream. waveOut reads both parts until it is done.
    struct Piece {
        header: WAVEHDR,
        samples: Vec<i16>,
    }

    /// An open device and the pieces it has. It gives them back before their
    /// memory goes, also when a panic ends the stream.
    struct Device {
        out: HWAVEOUT,
        /// Boxed: the device keeps the address of each header.
        playing: VecDeque<Box<Piece>>,
    }

    const HEADER: u32 = std::mem::size_of::<WAVEHDR>() as u32;

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: the reset returns every piece, so that each can be
            // unprepared; they are freed after this.
            unsafe {
                waveOutReset(self.out);
                for piece in &mut self.playing {
                    waveOutUnprepareHeader(self.out, &mut piece.header, HEADER);
                }
                waveOutClose(self.out);
            }
        }
    }

    /// Plays a stream in pieces, each written as another one is done.
    pub(crate) fn stream(stream: Stream) -> Ended {
        let Stream {
            device,
            rate,
            channels,
            mut source,
            progress,
            stopped,
        } = stream;
        let Some(out) = open(&device, rate, channels) else {
            return Ended::Failed;
        };
        let mut device = Device {
            out,
            playing: VecDeque::new(),
        };
        let enough = rate as usize / BUFFERS_PER_SECOND * usize::from(channels);
        let (mut more, mut frames, mut next) = (true, 0, Vec::new());
        loop {
            while more && device.playing.len() < BUFFERS {
                let mut samples = Vec::with_capacity(enough);
                while more && samples.len() < enough {
                    more = source(&mut next);
                    if more {
                        samples.extend_from_slice(&next);
                    }
                }
                if samples.is_empty() {
                    break;
                }
                frames += (samples.len() / usize::from(channels)) as u64;
                let mut piece = Box::new(Piece {
                    header: WAVEHDR::default(),
                    samples,
                });
                piece.header.lpData = piece.samples.as_mut_ptr().cast();
                piece.header.dwBufferLength = (piece.samples.len() * 2) as u32;
                // SAFETY: the piece stays where it is until it is unprepared,
                // here or as the device is dropped.
                let written = unsafe {
                    waveOutPrepareHeader(out, &mut piece.header, HEADER) == MMSYSERR_NOERROR
                        && waveOutWrite(out, &mut piece.header, HEADER) == MMSYSERR_NOERROR
                };
                device.playing.push_back(piece);
                if !written {
                    break;
                }
                progress.start_clock(Instant::now());
                progress.set(frames);
            }
            let Some(oldest) = device.playing.front_mut() else {
                break Ended::Finished;
            };
            // SAFETY: as above; a piece that still plays is left alone.
            match unsafe { waveOutUnprepareHeader(out, &mut oldest.header, HEADER) } {
                WAVERR_STILLPLAYING => {
                    let wait = stopped.recv_timeout(Duration::from_millis(10));
                    if wait != Err(RecvTimeoutError::Timeout) {
                        break Ended::Stopped;
                    }
                }
                MMSYSERR_NOERROR if oldest.header.dwFlags & WHDR_DONE != 0 => {
                    device.playing.pop_front();
                }
                // The device is gone, or refused the piece.
                _ => break Ended::Failed,
            }
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on() -> SoundSettings {
        SoundSettings {
            enabled: true,
            volume: 0.5,
            output_volume: 1.0,
            groups: SoundGroups::default(),
        }
    }

    /// The web's table is the same (callSounds.test.ts).
    #[test]
    fn each_call_sound_is_in_one_group() {
        use Sound::*;
        let table = SoundGroup::ALL.map(|g| (g.key(), g.sounds().collect::<Vec<_>>()));
        assert_eq!(
            table,
            [
                ("presence", vec![JoinSelf, JoinOther, LeaveSelf, LeaveOther]),
                (
                    "controls",
                    vec![Mute, Unmute, Deafen, Undeafen, CameraOn, CameraOff]
                ),
                ("otherMute", vec![OtherMute, OtherUnmute]),
                ("live", vec![LiveStart, LiveEnd]),
                ("viewers", vec![ViewerJoin, ViewerLeave]),
                ("ptt", vec![PttOn, PttOff]),
            ]
        );
    }

    #[test]
    fn each_group_has_a_switch_of_its_own() {
        for off in SoundGroup::ALL {
            let mut settings = on();
            settings.groups.set(off, false);
            for group in SoundGroup::ALL {
                for sound in group.sounds() {
                    assert_eq!(
                        wanted(settings, Cue::of(sound)),
                        group != off,
                        "{sound:?} without {off:?}"
                    );
                }
            }
            assert!(wanted(settings, Cue::Message));
        }
    }

    #[test]
    fn sounds_follow_the_switches() {
        assert!(wanted(on(), Cue::JoinSelf));
        assert!(!wanted(
            SoundSettings {
                output_volume: 0.0,
                ..on()
            },
            Cue::JoinSelf
        ));
        assert!(!wanted(
            SoundSettings {
                enabled: false,
                ..on()
            },
            Cue::JoinSelf
        ));
    }

    #[test]
    fn volume_never_boosts() {
        let settings = SoundSettings {
            output_volume: 3.0,
            ..on()
        };
        assert_eq!(volume(settings), 0.5);
        let quiet = SoundSettings {
            output_volume: 0.5,
            ..on()
        };
        assert_eq!(volume(quiet), 0.25);
    }

    #[test]
    fn remote_cues_are_the_calls_events() {
        assert!(Cue::JoinOther.remote());
        assert!(Cue::LeaveSelf.remote());
        assert!(!Cue::MuteSelf.remote());
        assert!(!Cue::LiveStart.remote());
    }

    /// Whether `pid` is still a child of this process, running or a zombie.
    #[cfg(target_os = "linux")]
    fn our_child(pid: u32) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        // After the parenthesised command name come the state and the parent.
        let after_name = stat.rfind(')').map_or(0, |end| end + 1);
        let parent = stat[after_name..].split_whitespace().nth(1);
        parent.and_then(|parent| parent.parse::<u32>().ok()) == Some(std::process::id())
    }

    /// Waits up to 5 s until `pid` has ended and been reaped.
    #[cfg(target_os = "linux")]
    fn reaped_soon(pid: u32) -> bool {
        use std::time::{Duration, Instant};
        let until = Instant::now() + Duration::from_secs(5);
        while our_child(pid) {
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// The process of the player that `output` started last.
    #[cfg(target_os = "linux")]
    fn started(output: &Output) -> u32 {
        output
            .started
            .as_ref()
            .expect("a cue played")
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the player started")
    }

    /// The process of the `pactl` that `output` started last.
    #[cfg(target_os = "linux")]
    fn listing(output: &Output) -> u32 {
        output
            .listing
            .as_ref()
            .expect("a cue played")
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("pactl started")
    }

    /// An output that runs `players` and `pactl` in place of the real ones.
    #[cfg(target_os = "linux")]
    fn output_with(players: &[&[&str]], pactl: &str) -> Output {
        let mut output = Output::default();
        output.programs = Programs {
            players: players
                .iter()
                .map(|player| player.iter().map(|arg| (*arg).to_owned()).collect())
                .collect(),
            pactl: pactl.to_owned(),
            ..Programs::default()
        };
        output
    }

    #[cfg(target_os = "linux")]
    fn short() -> Rendered {
        Rendered {
            samples: Arc::new(vec![0.0; 10]),
            rate: 48_000,
            volume: 1.0,
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_player_that_ends_is_reaped_without_another_cue() {
        let mut output = output_with(&[&["true"]], "false");
        output.play(short(), "", None);
        let pid = started(&output);
        assert!(reaped_soon(pid), "player {pid} stays a zombie (#431)");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stop_ends_a_running_player() {
        let mut output = output_with(&[&["sleep", "30"]], "false");
        output.play(short(), "", None);
        let pid = started(&output);
        output.stop();
        assert!(reaped_soon(pid), "player {pid} still runs after stop");
    }

    #[cfg(unix)]
    #[test]
    fn the_sound_servers_players_are_told_the_sink() {
        let sink = Some("alsa_output.usb-Headset-00.analog-stereo");
        assert_eq!(
            player_command(PLAYERS[0], sink),
            [
                "paplay",
                "--device=alsa_output.usb-Headset-00.analog-stereo",
                "--client-name=Gelabber"
            ]
        );
        assert_eq!(
            player_command(PLAYERS[1], sink),
            [
                "pw-play",
                "--target=alsa_output.usb-Headset-00.analog-stereo",
                "-"
            ]
        );
        assert_eq!(player_command(PLAYERS[2], sink), ["aplay", "-q"]);
        assert_eq!(
            player_command(PLAYERS[0], None),
            ["paplay", "--client-name=Gelabber"],
            "no sink: the default"
        );
        assert_eq!(player_command(PLAYERS[1], None), ["pw-play", "-"]);
    }

    /// `LC_ALL=C pactl list sinks`, shortened, with two sinks of the same
    /// description as two of one model give.
    #[cfg(unix)]
    const SINKS: &str = "Sink #52
\tState: SUSPENDED
\tName: alsa_output.pci-0000_00_1f.3.analog-stereo
\tDescription: Built-in Audio Analog Stereo
\tDriver: PipeWire
\tProperties:
\t\tdevice.description = \"Built-in Audio\"
\t\tnode.name = \"alsa_output.pci-0000_00_1f.3.analog-stereo\"

Sink #61
\tState: RUNNING
\tName: alsa_output.usb-Plantronics-00.analog-stereo
\tDescription: USB Headset Analog Stereo
\tDriver: PipeWire

Sink #70
\tState: IDLE
\tName: alsa_output.usb-Plantronics-01.analog-stereo
\tDescription: USB Headset Analog Stereo
\tDriver: PipeWire
";

    #[cfg(unix)]
    #[test]
    fn the_chosen_device_is_found_by_the_name_the_core_lists() {
        assert_eq!(
            sink_named(SINKS, "Built-in Audio Analog Stereo").as_deref(),
            Some("alsa_output.pci-0000_00_1f.3.analog-stereo")
        );
        assert_eq!(
            sink_named(SINKS, "USB Headset Analog Stereo").as_deref(),
            Some("alsa_output.usb-Plantronics-00.analog-stereo")
        );
        assert_eq!(
            sink_named(SINKS, "USB Headset Analog Stereo (2)").as_deref(),
            Some("alsa_output.usb-Plantronics-01.analog-stereo"),
            "repeated names are numbered as the core numbers them"
        );
        assert_eq!(sink_named(SINKS, ""), None, "the default");
        assert_eq!(sink_named(SINKS, "Gone"), None, "unplugged");
        assert_eq!(sink_named("", "USB Headset Analog Stereo"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_long_description_is_matched_as_the_core_cuts_it() {
        let long = "x".repeat(140);
        let listing = format!("Sink #1\n\tName: long.sink\n\tDescription: {long}\n");
        // The core keeps 127 bytes of it.
        let listed = "x".repeat(127);
        assert_eq!(sink_named(&listing, &listed).as_deref(), Some("long.sink"));
        assert_eq!(sink_named(&listing, &long), None);
    }

    /// GEL-492: the module's cut at 127 bytes falls inside the 64th "ü";
    /// the core drops that half character, and so does this.
    #[test]
    #[cfg(unix)]
    fn a_description_cut_inside_a_character_is_matched_as_the_core_lists_it() {
        let long = "ü".repeat(70);
        let listing = format!("Sink #1\n\tName: umlaut.sink\n\tDescription: {long}\n");
        let listed = "ü".repeat(63);
        assert_eq!(
            sink_named(&listing, &listed).as_deref(),
            Some("umlaut.sink")
        );
    }

    #[test]
    fn windows_finds_the_wave_device_of_the_endpoint() {
        let endpoints = || {
            [
                Some("{0.0.0.00000000}.{speakers}".to_owned()),
                None,
                Some("{0.0.0.00000000}.{headset}".to_owned()),
            ]
        };
        assert_eq!(
            wave_device("{0.0.0.00000000}.{headset}", endpoints()),
            Some(2)
        );
        assert_eq!(wave_device("", endpoints()), None, "the default");
        assert_eq!(wave_device("{0.0.0.00000000}.{gone}", endpoints()), None);
    }

    /// A new scratch directory for the test on line `line`.
    #[cfg(target_os = "linux")]
    fn scratch(line: u32) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gelabber-sounds-{}-{line}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    /// Installs the shell script `body` as the program `name` in `dir`.
    #[cfg(target_os = "linux")]
    fn program(dir: &std::path::Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        let source = dir.join(format!("{name}.sh"));
        std::fs::write(&source, format!("#!/bin/sh\n{body}")).expect("program written");
        // Another process writes the executable: a write handle of this one
        // could pass into a process another test forks meanwhile and make
        // running the program fail as busy.
        let installed = std::process::Command::new("install")
            .args(["-m", "755"])
            .arg(&source)
            .arg(&path)
            .status()
            .expect("install runs");
        assert!(installed.success(), "program installed");
        path.to_str().expect("utf-8 path").to_owned()
    }

    /// A player that writes its arguments to the file `args` beside it.
    #[cfg(target_os = "linux")]
    fn recording_player(dir: &std::path::Path, name: &str) -> String {
        let args = dir.join("args");
        program(
            dir,
            name,
            &format!(
                "cat >/dev/null\nprintf '%s\\n' \"$@\" > '{}'\n",
                args.display()
            ),
        )
    }

    /// A `pactl` that lists [`SINKS`] as `LC_ALL=C pactl list sinks` does.
    #[cfg(target_os = "linux")]
    fn listing_pactl(dir: &std::path::Path) -> String {
        let sinks = dir.join("sinks");
        std::fs::write(&sinks, SINKS).expect("sinks written");
        program(
            dir,
            "pactl",
            &format!(
                "[ \"$*\" = 'list sinks' ] && [ \"$LC_ALL\" = C ] || exit 1\ncat '{}'\n",
                sinks.display()
            ),
        )
    }

    /// The arguments the recording player in `dir` got.
    #[cfg(target_os = "linux")]
    fn player_args(dir: &std::path::Path, output: &Output) -> Vec<String> {
        let pid = started(output);
        assert!(reaped_soon(pid), "player {pid} did not end");
        let args = std::fs::read_to_string(dir.join("args")).expect("the player ran");
        let _ = std::fs::remove_dir_all(dir);
        args.lines().map(str::to_owned).collect()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_cue_plays_on_the_sink_of_the_chosen_device() {
        let dir = scratch(line!());
        let player = recording_player(&dir, "paplay");
        let mut output = output_with(
            &[&[&player, "--client-name=Gelabber"]],
            &listing_pactl(&dir),
        );
        output.play(short(), "USB Headset Analog Stereo (2)", None);
        assert_eq!(
            player_args(&dir, &output),
            [
                "--device=alsa_output.usb-Plantronics-01.analog-stereo",
                "--client-name=Gelabber"
            ]
        );
        let pactl = listing(&output);
        assert!(reaped_soon(pactl), "pactl {pactl} stays a zombie");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pactl_that_hangs_leaves_the_cue_on_the_default() {
        let dir = scratch(line!());
        let player = recording_player(&dir, "paplay");
        let mut output = output_with(
            &[&[&player, "--client-name=Gelabber"]],
            &program(&dir, "pactl", "exec sleep 60\n"),
        );
        output.programs.pactl_timeout = std::time::Duration::from_millis(50);
        output.play(short(), "USB Headset Analog Stereo", None);
        let pactl = listing(&output);
        assert_eq!(player_args(&dir, &output), ["--client-name=Gelabber"]);
        assert!(reaped_soon(pactl), "pactl {pactl} still runs");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stop_ends_a_pactl_that_hangs() {
        let dir = scratch(line!());
        let mut output = output_with(&[&["true"]], &program(&dir, "pactl", "exec sleep 60\n"));
        output.play(short(), "USB Headset Analog Stereo", None);
        let pactl = listing(&output);
        output.stop();
        assert!(reaped_soon(pactl), "pactl {pactl} still runs after stop");
        let played = output
            .started
            .as_ref()
            .expect("a cue played")
            .recv_timeout(std::time::Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            played,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
            "a stopped cue starts no player"
        );
    }

    /// A player for [`Player`] that writes what it plays to `file`.
    #[cfg(unix)]
    fn writing_player(file: &std::path::Path) -> Player {
        let player = Player::default();
        let script = r#"cat >"$0.part" && mv "$0.part" "$0""#;
        let file = file.to_str().expect("utf-8 path");
        player.output.lock().programs.players =
            vec![vec!["sh".into(), "-c".into(), script.into(), file.into()]];
        player
    }

    /// The samples of the WAV that a [`writing_player`] got.
    #[cfg(unix)]
    fn written(file: &std::path::Path) -> usize {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            if let Ok(wav) = std::fs::read(file) {
                let _ = std::fs::remove_file(file);
                return (wav.len() - synth::WAVE_HEADER) / 2;
            }
            assert!(std::time::Instant::now() < until, "no player ran");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Nothing the last cue started is left, and it started no player.
    #[cfg(unix)]
    fn no_player_ran(player: &Player) -> bool {
        use std::sync::mpsc::RecvTimeoutError::Disconnected;
        let output = player.output.lock();
        let started = output.started.as_ref().expect("a cue played");
        started.recv_timeout(std::time::Duration::from_secs(10)) == Err(Disconnected)
    }

    /// GEL-494: at the cue's level times its volume, until it ended, the
    /// next one comes or the call is deafened.
    #[cfg(unix)]
    #[test]
    fn in_a_call_a_cue_plays_in_its_output() {
        use crate::call_output::fake::FakeOutput;
        let player = Player::default();
        let call = FakeOutput::running();
        let play = |cue| player.play(cue, None, on(), "", Some(call.of_call()));
        play(Cue::JoinOther);
        let heard = call.wait(|sounds| sounds.len() == 1).remove(0);
        assert_eq!(heard.rate, Cue::JoinOther.rate());
        let peak = heard
            .samples
            .iter()
            .fold(0.0f32, |most, s| most.max(s.abs()));
        let wanted = Cue::JoinOther.level() * volume(on());
        assert!((f64::from(peak) - wanted).abs() < 0.01, "{peak}");
        call.take(u64::MAX);
        call.wait(|sounds| sounds[0].over);
        assert!(no_player_ran(&player));

        play(Cue::JoinOther);
        call.wait(|sounds| sounds.len() == 2);
        play(Cue::LeaveOther);
        call.wait(|sounds| sounds.len() == 3 && sounds[1].over && !sounds[2].over);
        player.set_deafened(true);
        call.wait(|sounds| sounds[2].over);
        assert!(no_player_ran(&player));
    }

    /// GEL-494: no cue is lost where the call's output does not run, and
    /// where it stops the system's player has the rest.
    #[cfg(unix)]
    #[test]
    fn what_the_calls_output_does_not_take_goes_to_the_systems_player() {
        use crate::call_output::fake::FakeOutput;
        let name = format!("gelabber-cue-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let player = writing_player(&file);
        let whole = player.samples(Cue::JoinOther).len();
        let silent = Arc::new(FakeOutput::default());
        let play = |call| player.play(Cue::JoinOther, None, on(), "", Some(call));
        play(silent.of_call());
        assert_eq!(written(&file), whole);

        let call = FakeOutput::running();
        play(call.of_call());
        call.wait(|sounds| sounds.len() == 1);
        call.take(1000);
        assert_eq!(written(&file), whole - 1000);
        call.wait(|sounds| sounds[0].over);
    }
}
