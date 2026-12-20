//! What the microphone test records (GEL-170): the same few seconds before
//! and after the processing, to hear the difference. It stays in memory,
//! and goes with the next recording or the end of the test.

use std::time::Duration;

use uuid::Uuid;

use crate::synth;

/// The longest recording, as on the web.
pub const MAX_LENGTH: Duration = Duration::from_secs(8);
const RATE: u32 = 48_000;
const MAX_SAMPLES: usize = RATE as usize * MAX_LENGTH.as_secs() as usize;

/// A finished recording, by the ids [`crate::Call::play_mic_clip`] takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicClips {
    /// As the microphone delivered it.
    pub input: Uuid,
    /// As a call sends it.
    pub processed: Uuid,
    /// How long both are, in milliseconds.
    pub length: u64,
}

/// Takes the recording on the audio thread: mono at 48 kHz, -1..1.
#[derive(Default)]
pub(crate) struct Tape(Option<[Vec<f32>; 2]>);

/// A recording as two audio files, the input first, and its milliseconds.
pub(crate) type Recorded = ([Vec<u8>; 2], u64);

impl Tape {
    /// On: a new recording, unless one runs. Off: what runs is dropped.
    pub(crate) fn run(&mut self, on: bool) {
        if !on {
            self.0 = None;
        } else if self.0.is_none() {
            // All of it now, so the audio thread allocates nothing.
            self.0 = Some([(); 2].map(|()| Vec::with_capacity(MAX_SAMPLES)));
        }
    }

    /// The same block before and after the processing.
    pub(crate) fn add(&mut self, input: &[f32], processed: &[f32]) {
        for (samples, block) in self.0.iter_mut().flatten().zip([input, processed]) {
            let room = MAX_SAMPLES - samples.len();
            samples.extend_from_slice(&block[..block.len().min(room)]);
        }
    }

    pub(crate) fn is_full(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|[input, _]| input.len() == MAX_SAMPLES)
    }

    /// Ends the recording; `None` if the microphone delivered nothing.
    pub(crate) fn finish(&mut self) -> Option<Recorded> {
        let samples = self.0.take()?;
        let length = samples[0].len() as u64 * 1000 / u64::from(RATE);
        (length > 0).then(|| (samples.map(|half| synth::wave(&half, RATE, 1.0)), length))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(file: &[u8]) -> Option<u64> {
        crate::audio_file::millis(std::io::Cursor::new(file.to_vec()))
    }

    #[test]
    fn both_halves_of_a_recording_last_as_long_as_it_ran() {
        let mut tape = Tape::default();
        tape.add(&[0.5; 480], &[0.1; 480]);
        assert!(tape.finish().is_none(), "not recording");
        tape.run(true);
        assert!(tape.finish().is_none(), "nothing delivered");
        tape.run(true);
        for _ in 0..150 {
            tape.run(true);
            tape.add(&[0.5; 480], &[0.1; 480]);
        }
        let ([input, processed], length) = tape.finish().expect("a recording");
        assert_eq!(length, 1500);
        assert_eq!(
            (millis(&input), millis(&processed)),
            (Some(1500), Some(1500))
        );
        assert_ne!(input, processed);
        assert!(tape.finish().is_none(), "taken");
    }

    #[test]
    fn a_recording_ends_at_eight_seconds() {
        let mut tape = Tape::default();
        tape.run(true);
        for _ in 0..799 {
            tape.add(&[0.5; 480], &[0.1; 480]);
        }
        assert!(!tape.is_full());
        for _ in 0..5 {
            tape.add(&[0.5; 480], &[0.1; 480]);
        }
        assert!(tape.is_full());
        let ([input, processed], length) = tape.finish().expect("a recording");
        assert_eq!(length, 8000);
        assert_eq!(
            (millis(&input), millis(&processed)),
            (Some(8000), Some(8000))
        );
    }
}
