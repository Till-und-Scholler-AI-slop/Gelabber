//! The output a call plays its voices on, for the app's own sounds
//! (GEL-494): they share its device, and its echo canceller knows them. It
//! runs only while somebody is received; a sound it does not take, or not to
//! the end, is for the system's players.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How often a sound's thread looks how far it is.
const POLL: Duration = Duration::from_millis(20);
/// An output that takes nothing for this long has stopped. A switch to
/// another device is shorter, as a rule.
const STALLED: Duration = Duration::from_millis(500);
/// What the device may still have ahead of it when it took the last sample:
/// the sound ends this much later, or an output that stops with it would cut
/// its end.
const BUFFERED: Duration = Duration::from_millis(200);

pub(crate) trait CallOutput: Send + Sync {
    /// Plays mono `samples` (-1..1) until the sound is dropped; `None` while
    /// the output does not run.
    fn play(&self, samples: &[f32], rate: u32) -> Option<Box<dyn OutputSound>>;
}

pub(crate) trait OutputSound {
    /// Samples the output has taken, counting on in silence past the last.
    fn position(&self) -> u64;
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum InCall {
    Finished,
    Stopped,
    /// The output took this many samples and then no more; none where it
    /// does not run.
    Left(usize),
}

/// Plays `samples` in `output` until they ended or `stopped`'s sender is
/// gone. `heard` learns how many have sounded.
pub(crate) fn play(
    output: &dyn CallOutput,
    samples: &[f32],
    rate: u32,
    stopped: &Receiver<()>,
    heard: impl Fn(u64),
) -> InCall {
    let Some(sound) = output.play(samples, rate) else {
        return InCall::Left(0);
    };
    let length = samples.len() as u64;
    let end = length + u64::from(rate) * BUFFERED.as_millis() as u64 / 1000;
    let mut taken = 0;
    let mut since = Instant::now();
    loop {
        if stopped.recv_timeout(POLL) != Err(RecvTimeoutError::Timeout) {
            return InCall::Stopped;
        }
        let position = sound.position();
        heard(position.min(length));
        if position >= end {
            return InCall::Finished;
        }
        if position > taken {
            taken = position;
            since = Instant::now();
        } else if since.elapsed() >= STALLED {
            return if taken < length {
                InCall::Left(taken as usize)
            } else {
                InCall::Finished
            };
        }
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use std::sync::Arc;

    use parking_lot::{Condvar, Mutex};

    use super::{CallOutput, Duration, OutputSound};

    #[derive(Clone, Default)]
    pub(crate) struct Heard {
        pub(crate) samples: Vec<f32>,
        pub(crate) rate: u32,
        position: u64,
        /// The sound was dropped.
        pub(crate) over: bool,
    }

    #[derive(Default)]
    struct State {
        runs: bool,
        sounds: Vec<Heard>,
    }

    /// An output that takes as much of a sound as a test says.
    #[derive(Default)]
    pub(crate) struct FakeOutput {
        state: Mutex<State>,
        changed: Condvar,
    }

    /// The call's side of [`FakeOutput`].
    struct Handle(Arc<FakeOutput>);

    struct Sound(Arc<FakeOutput>, usize);

    impl CallOutput for Handle {
        fn play(&self, samples: &[f32], rate: u32) -> Option<Box<dyn OutputSound>> {
            let mut state = self.0.state.lock();
            if !state.runs {
                return None;
            }
            state.sounds.push(Heard {
                samples: samples.to_vec(),
                rate,
                ..Heard::default()
            });
            self.0.changed.notify_all();
            Some(Box::new(Sound(self.0.clone(), state.sounds.len() - 1)))
        }
    }

    impl OutputSound for Sound {
        fn position(&self) -> u64 {
            self.0.state.lock().sounds[self.1].position
        }
    }

    impl Drop for Sound {
        fn drop(&mut self) {
            self.0.state.lock().sounds[self.1].over = true;
            self.0.changed.notify_all();
        }
    }

    impl FakeOutput {
        pub(crate) fn running() -> Arc<Self> {
            let output = Self::default();
            output.state.lock().runs = true;
            Arc::new(output)
        }

        pub(crate) fn of_call(self: &Arc<Self>) -> Arc<dyn CallOutput> {
            Arc::new(Handle(self.clone()))
        }

        /// The last sound goes on to `position`.
        pub(crate) fn take(&self, position: u64) {
            let mut state = self.state.lock();
            state.sounds.last_mut().expect("a sound").position = position;
        }

        /// The sounds so far, once `ready` accepts them.
        #[track_caller]
        pub(crate) fn wait(&self, ready: impl Fn(&[Heard]) -> bool) -> Vec<Heard> {
            let mut state = self.state.lock();
            while !ready(&state.sounds) {
                let waited = self.changed.wait_for(&mut state, Duration::from_secs(10));
                assert!(!waited.timed_out(), "{} sounds", state.sounds.len());
            }
            state.sounds.clone()
        }
    }
}
