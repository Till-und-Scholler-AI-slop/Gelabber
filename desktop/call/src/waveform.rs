//! The picture of a voice message: 100 bytes, each the loudness of an equal
//! part of the recording, as the web client draws it (GEL-309).

/// Samples behind one value of [`Loudness`]: a millisecond at 48 kHz, so ten
/// minutes stay small and a short recording still fills every bar.
const GRAIN: usize = 48;
const BARS: usize = 100;
/// A recording quieter than this everywhere is not drawn up to full height.
const QUIET: f32 = 0.02;

/// What a recording keeps of its samples for the picture.
#[derive(Default)]
pub(crate) struct Loudness {
    /// The sum of the squares of each [`GRAIN`].
    grains: Vec<f32>,
    /// Samples in the last grain.
    filled: usize,
}

impl Loudness {
    pub(crate) fn add(&mut self, samples: &[f32]) {
        for sample in samples {
            if self.filled == GRAIN || self.grains.is_empty() {
                self.grains.push(0.0);
                self.filled = 0;
            }
            if let Some(grain) = self.grains.last_mut() {
                *grain += sample * sample;
            }
            self.filled += 1;
        }
    }

    /// How loud the last tenth of a second was, 0..1 of full scale.
    pub(crate) fn level(&self) -> f32 {
        rms(&self.grains[self.grains.len().saturating_sub(100)..])
    }

    pub(crate) fn bars(&self) -> Vec<u8> {
        let count = self.grains.len();
        if count == 0 {
            return vec![0; BARS];
        }
        let parts: Vec<f32> = (0..BARS)
            .map(|bar| {
                let from = bar * count / BARS;
                let to = ((bar + 1) * count / BARS).max(from + 1);
                rms(&self.grains[from..to])
            })
            .collect();
        let full = parts.iter().copied().fold(QUIET, f32::max);
        parts
            .iter()
            .map(|part| ((part / full).clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect()
    }
}

fn rms(grains: &[f32]) -> f32 {
    if grains.is_empty() {
        return 0.0;
    }
    (grains.iter().sum::<f32>() / (grains.len() * GRAIN) as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(samples: &[f32]) -> Vec<u8> {
        let mut loudness = Loudness::default();
        for block in samples.chunks(480) {
            loudness.add(block);
        }
        loudness.bars()
    }

    #[test]
    fn the_loudest_part_is_full_height_and_the_others_relative_to_it() {
        // A second at half, then one at full, then one of nothing.
        let mut samples = vec![0.25; 48_000];
        samples.extend(vec![-0.5; 48_000]);
        samples.extend(vec![0.0; 48_000]);
        let bars = bars(&samples);
        assert_eq!(bars.len(), 100);
        assert_eq!((bars[0], bars[50], bars[99]), (128, 255, 0));
    }

    #[test]
    fn silence_is_flat_and_a_whisper_stays_low() {
        assert!(bars(&vec![0.0; 48_000]).iter().all(|bar| *bar == 0));
        assert!(bars(&[]).iter().all(|bar| *bar == 0));
        // 0.01 of full scale is half of the floor.
        let whisper = bars(&vec![0.01; 48_000]);
        assert!(whisper.iter().all(|bar| (127..=128).contains(bar)));
    }

    #[test]
    fn a_recording_of_a_moment_fills_every_bar() {
        assert!(bars(&[0.5; 480]).iter().all(|bar| *bar == 255));
    }
}
