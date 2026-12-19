//! The computer's loudspeakers for audio attachments: on Linux the sound
//! server's player reads an endless WAV from its stdin, on Windows waveOut
//! takes one buffer after the other. The device is the one chosen for calls,
//! found as for the call sounds ([`crate::sounds`]).

use crate::playback::{Ended, Speakers, Stream};

#[derive(Default)]
pub(crate) struct SystemSpeakers {
    #[cfg(unix)]
    programs: crate::sounds::Programs,
}

#[cfg(unix)]
mod unix {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::TryRecvError;
    use std::time::{Duration, Instant};

    use super::{Ended, Speakers, Stream, SystemSpeakers};
    use crate::sounds::{player_command, sink_of, wait_for};
    use crate::synth;

    /// From a player's start until its first sample sounds, about.
    const LATENCY: Duration = Duration::from_millis(100);

    impl Speakers for SystemSpeakers {
        fn play(&self, stream: Stream) -> Ended {
            let Stream {
                device,
                rate,
                channels,
                mut source,
                progress,
                stopped,
            } = stream;
            let sink = sink_of(&self.programs, &device, &stopped, |_| {});
            for player in &self.programs.players {
                if stopped.try_recv() == Err(TryRecvError::Disconnected) {
                    return Ended::Stopped;
                }
                let command = player_command(player, sink.as_deref());
                let spawned = Command::new(&command[0])
                    .args(&command[1..])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                let Ok(mut child) = spawned else { continue };
                let Some(mut stdin) = child.stdin.take() else {
                    continue;
                };
                let whole = Arc::new(AtomicBool::new(false));
                let read = whole.clone();
                // Writing waits for the player, and ends with it.
                std::thread::spawn(move || {
                    if stdin
                        .write_all(&synth::endless_wave(rate, channels))
                        .is_err()
                    {
                        return;
                    }
                    progress.start_clock(Instant::now() + LATENCY);
                    let (mut samples, mut bytes) = (Vec::new(), Vec::new());
                    let mut frames = 0;
                    while source(&mut samples) {
                        bytes.clear();
                        bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
                        if stdin.write_all(&bytes).is_err() {
                            return;
                        }
                        frames += samples.len() as u64 / u64::from(channels);
                        progress.set(frames);
                    }
                    read.store(true, Ordering::Release);
                });
                return match wait_for(&mut child, &stopped, None) {
                    Some(status) if status.success() && whole.load(Ordering::Acquire) => {
                        Ended::Finished
                    }
                    Some(_) => Ended::Failed,
                    None => Ended::Stopped,
                };
            }
            tracing::debug!("no sound player for audio attachments");
            Ended::Failed
        }
    }
}

#[cfg(windows)]
impl Speakers for SystemSpeakers {
    fn play(&self, stream: Stream) -> Ended {
        crate::sounds::windows_out::stream(stream)
    }
}

#[cfg(not(any(unix, windows)))]
impl Speakers for SystemSpeakers {
    fn play(&self, _stream: Stream) -> Ended {
        Ended::Failed
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::sync::{Arc, mpsc};

    use super::*;
    use crate::sounds::Programs;

    /// Speakers whose player is this shell command, and a stream of
    /// `blocks` times 10 ms for them.
    fn play(player: &str, blocks: usize, stop: bool) -> Ended {
        let mut programs = Programs::default();
        programs.players = vec![vec!["sh".into(), "-c".into(), player.into()]];
        let (stopping, stopped) = mpsc::channel();
        let mut left = blocks;
        let stream = Stream {
            device: String::new(),
            rate: 48_000,
            channels: 2,
            source: Box::new(move |samples| {
                *samples = vec![0; 960];
                left = left.saturating_sub(1);
                left > 0
            }),
            progress: Arc::default(),
            stopped,
        };
        let keep = (!stop).then_some(stopping);
        let ended = SystemSpeakers { programs }.play(stream);
        drop(keep);
        ended
    }

    #[test]
    fn a_stream_ends_once_its_player_has_played_it() {
        assert_eq!(play("cat >/dev/null", 100, false), Ended::Finished);
    }

    #[test]
    fn a_stopped_stream_ends_its_player() {
        assert_eq!(play("sleep 60", usize::MAX, true), Ended::Stopped);
    }

    #[test]
    fn a_player_that_gives_up_is_a_failure() {
        assert_eq!(play("head -c 99 >/dev/null", 1000, false), Ended::Failed);
    }
}
