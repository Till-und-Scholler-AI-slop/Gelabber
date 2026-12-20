//! The camera's background effects (GEL-184), for both clients: finds the
//! person in a picture with MediaPipe's selfie segmentation model
//! (`model/`), and draws the built-in backgrounds.
//!
//! The desktop app runs all of it in the native core's camera source
//! ([`picture::Compositor`] on I420 frames). The web client gets the
//! segmentation and the backgrounds as WebAssembly
//! (`web/scripts/video/segmentation`) and composites with WebGL.

pub mod backdrop;
mod network;
pub mod picture;
mod tflite;

use network::Network;

/// `model/PROVENANCE.json` says where it comes from.
const MODEL: &[u8] = include_bytes!("../model/selfie_segmentation.tflite");

/// Rows and columns of the picture the model looks at, and of the mask. Every
/// camera picture is squeezed to this square, as MediaPipe does it, so that
/// wide and upright pictures go through one model.
pub const SIDE: usize = 256;

/// Below the first probability a pixel is background, above the second it is
/// the person. Doubtful pixels lean to the background: a frayed edge is
/// better than a piece of the room.
const EDGE: [f32; 2] = [0.4, 0.8];
/// How much of a new probability counts against the last picture's, so that
/// edges do not flicker. A pixel that turns into background follows faster.
const APPEAR: f32 = 0.6;
const VANISH: f32 = 0.85;

/// Finds the person in one stream of pictures.
pub struct Segmenter {
    network: Network,
    smoothed: Vec<f32>,
    started: bool,
    mask: Vec<u8>,
}

impl Segmenter {
    pub fn new() -> Result<Self, String> {
        let broken = |tflite::Broken(reason)| format!("the segmentation model: {reason}");
        let network = Network::new(&tflite::parse(MODEL).map_err(broken)?).map_err(broken)?;
        if network.input_size() != [SIDE, SIDE, 3] || network.output_size() != [SIDE, SIDE, 1] {
            return Err("the segmentation model works on another size".to_owned());
        }
        Ok(Self {
            network,
            smoothed: vec![0.0; SIDE * SIDE],
            started: false,
            mask: vec![0; SIDE * SIDE],
        })
    }

    /// The picture to fill before [`Self::run`]: [`SIDE`] rows of as many
    /// pixels of red, green and blue, 0 to 1.
    pub fn input(&mut self) -> &mut [f32] {
        self.network.input()
    }

    /// For every pixel of the input how much of it is the person, 0 to 255.
    pub fn run(&mut self) -> &[u8] {
        let person = self.network.run();
        for ((mask, smoothed), &now) in self.mask.iter_mut().zip(&mut self.smoothed).zip(person) {
            let share = match self.started {
                false => 1.0,
                true if now < *smoothed => VANISH,
                true => APPEAR,
            };
            *smoothed += (now - *smoothed) * share;
            let inside = ((*smoothed - EDGE[0]) / (EDGE[1] - EDGE[0])).clamp(0.0, 1.0);
            *mask = (inside * inside * (3.0 - 2.0 * inside) * 255.0 + 0.5) as u8;
        }
        self.started = true;
        &self.mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawn person before a striped wall.
    fn scene(input: &mut [f32]) {
        for (index, pixel) in input.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let x = ((index % SIDE) as f32 + 0.5) / SIDE as f32;
            let y = ((index / SIDE) as f32 + 0.5) / SIDE as f32;
            let within = |cx: f32, cy: f32, rx: f32, ry: f32| {
                ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) < 1.0
            };
            *pixel = if within(0.5, 0.26, 0.096, 0.12) {
                [0.15, 0.1, 0.08]
            } else if within(0.5, 0.36, 0.085, 0.21) || within(0.5, 0.6, 0.045, 0.1) {
                [0.85, 0.6, 0.5]
            } else if within(0.5, 1.02, 0.27, 0.4) {
                [0.15, 0.2, 0.45]
            } else if (index % SIDE / 16).is_multiple_of(2) {
                [0.35, 0.4, 0.3]
            } else {
                [0.8, 0.75, 0.7]
            };
        }
    }

    /// What LiteRT (ai-edge-litert 2.5.0), TFLite's own runtime, answers for
    /// [`scene`] with the same file, in columns 112, 144 and 176 of every
    /// 32nd row from row 16 on. The other columns of that grid are 0.
    const REFERENCE: [[f32; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.6407, 0.0498, 0.0],
        [0.0532, 0.2455, 0.0],
        [0.3080, 0.3585, 0.0],
        [0.3440, 0.4653, 0.3318],
    ];

    #[test]
    fn the_network_answers_as_tflites_own_runtime_does() {
        let mut segmenter = Segmenter::new().unwrap();
        scene(segmenter.input());
        let person = segmenter.network.run();
        for (row, reference) in REFERENCE.iter().enumerate() {
            for column in 0..8 {
                let wanted = match column {
                    3..6 => reference[column - 3],
                    _ => 0.0,
                };
                let found = person[(16 + 32 * row) * SIDE + 16 + 32 * column];
                assert!(
                    (found - wanted).abs() < 1e-3,
                    "row {row}, column {column}: {found}, not {wanted}"
                );
            }
        }
    }

    /// Someone who leaves must not leave a window to the room behind.
    #[test]
    fn the_mask_lets_go_of_the_person_within_two_pictures() {
        let mut segmenter = Segmenter::new().unwrap();
        scene(segmenter.input());
        assert_eq!(segmenter.run()[SIDE * 100 + 128], 255);
        for _ in 0..2 {
            segmenter.input().fill(0.5);
            segmenter.run();
        }
        assert!(segmenter.mask.iter().all(|&share| share == 0));
    }

    #[test]
    fn a_damaged_model_is_an_error_and_not_a_panic() {
        for length in [0, 7, 100, MODEL.len() / 2, MODEL.len() - 1000] {
            assert!(tflite::parse(&MODEL[..length]).is_err(), "{length} bytes");
        }
        let mut other = MODEL.to_vec();
        other[4] = b'X';
        assert!(tflite::parse(&other).is_err());
    }
}
