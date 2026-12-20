//! Replaces the background of I420 camera frames, for the native core.

use crate::{SIDE, Segmenter, backdrop::Backdrop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Blur,
    Backdrop(Backdrop),
}

impl Effect {
    /// As both clients store it; `None` for what is no effect.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "blur" => Some(Self::Blur),
            _ => Backdrop::from_id(id).map(Self::Backdrop),
        }
    }
}

/// One plane of a picture: `stride` bytes from row to row.
#[derive(Clone, Copy)]
pub struct Plane<'a> {
    pub bytes: &'a [u8],
    pub stride: usize,
}

/// A frame: luma at `width` x `height`, both chroma planes at half of that,
/// rounded up. Colours are BT.601 in video range, as in the native core.
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub planes: [Plane<'a>; 3],
}

pub struct PlaneMut<'a> {
    pub bytes: &'a mut [u8],
    pub stride: usize,
}

/// Rows (of an upright picture: columns) of the small picture the blur works
/// on. At that size the box passes below leave nothing of the room to
/// recognise.
const BLUR_ROWS: usize = 90;
/// Three box passes of this radius come close to a Gaussian of 5.5 pixels,
/// 44 pixels of a 720p picture.
const BLUR_RADIUS: usize = 5;
const BLUR_PASSES: usize = 3;

pub struct Compositor {
    segmenter: Segmenter,
    effect: Effect,
    /// The background per plane, drawn once for a size ([`Effect::Backdrop`]).
    backdrop: Option<([usize; 2], [Vec<u8>; 3])>,
    rows: Rows,
}

/// A row of the mask and one of the background, at the size of a plane.
#[derive(Default)]
struct Rows {
    mask: Vec<u8>,
    behind: Vec<u8>,
}

impl Compositor {
    pub fn new(effect: Effect) -> Result<Self, String> {
        Ok(Self {
            segmenter: Segmenter::new()?,
            effect,
            backdrop: None,
            rows: Rows::default(),
        })
    }

    /// Writes `frame` with its background replaced to `output`, planes of the
    /// same size. Fails on planes shorter than the frame.
    pub fn process(&mut self, frame: &Frame, output: [PlaneMut; 3]) -> Result<(), String> {
        let sizes = plane_sizes(frame.width, frame.height);
        let fits = |length: usize, stride: usize, [width, height]: [usize; 2]| {
            width > 0 && height > 0 && stride >= width && length >= stride * (height - 1) + width
        };
        let whole = frame
            .planes
            .iter()
            .zip(&output)
            .zip(sizes)
            .all(|((from, to), size)| {
                fits(from.bytes.len(), from.stride, size) && fits(to.bytes.len(), to.stride, size)
            });
        if !whole {
            return Err("a frame with incomplete planes".to_owned());
        }
        look(frame, self.segmenter.input());
        let mask = self.segmenter.run();
        match self.effect {
            Effect::Blur => {
                // Even, so that the chroma planes shrink to the same size.
                let cell = 2 * frame.width.min(frame.height).div_ceil(2 * BLUR_ROWS);
                for (index, ((from, to), size)) in
                    frame.planes.iter().zip(output).zip(sizes).enumerate()
                {
                    let small =
                        Small::blurred(*from, size, if index == 0 { cell } else { cell / 2 }, mask);
                    let columns = columns(size[0], small.width);
                    replace(*from, to, size, mask, &mut self.rows, |y, row| {
                        small.row(between(y, size[1], small.height), &columns, row);
                    });
                }
            }
            Effect::Backdrop(backdrop) => {
                let size = [frame.width, frame.height];
                if self
                    .backdrop
                    .as_ref()
                    .is_none_or(|(drawn, _)| *drawn != size)
                {
                    self.backdrop = Some((size, draw(backdrop, size)));
                }
                let (_, planes) = self.backdrop.as_ref().expect("drawn above");
                for (((from, to), size), plane) in
                    frame.planes.iter().zip(output).zip(sizes).zip(planes)
                {
                    replace(*from, to, size, mask, &mut self.rows, |y, row| {
                        row.copy_from_slice(&plane[y * size[0]..][..size[0]]);
                    });
                }
            }
        }
        Ok(())
    }
}

fn plane_sizes(width: usize, height: usize) -> [[usize; 2]; 3] {
    let chroma = [width.div_ceil(2), height.div_ceil(2)];
    [[width, height], chroma, chroma]
}

/// The frame squeezed to the model's square, in red, green and blue.
fn look(frame: &Frame, input: &mut [f32]) {
    let [luma, u, v] = frame.planes;
    let [_, chroma_size, _] = plane_sizes(frame.width, frame.height);
    for (index, pixel) in input.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (column, row) = (index % SIDE, index / SIDE);
        let y = mean(luma, [frame.width, frame.height], column, row) - 16.0;
        let u = mean(u, chroma_size, column, row) - 128.0;
        let v = mean(v, chroma_size, column, row) - 128.0;
        let rgb = [
            1.164 * y + 1.596 * v,
            1.164 * y - 0.392 * u - 0.813 * v,
            1.164 * y + 2.017 * u,
        ];
        *pixel = rgb.map(|value| (value / 255.0).clamp(0.0, 1.0));
    }
}

/// The mean of the bytes one pixel of the model's square covers: at most
/// three by three of them, which is enough against flicker.
fn mean(plane: Plane, [width, height]: [usize; 2], column: usize, row: usize) -> f32 {
    let span = |index: usize, size: usize| {
        let (from, to) = (index * size / SIDE, (index + 1) * size / SIDE);
        (from, (to - from).clamp(1, 3))
    };
    let ((left, across), (top, down)) = (span(column, width), span(row, height));
    let mut sum = 0u32;
    for y in top..top + down {
        let line = &plane.bytes[y * plane.stride + left..][..across];
        sum += line.iter().map(|&byte| u32::from(byte)).sum::<u32>();
    }
    sum as f32 / (across * down) as f32
}

/// For each of `after` pixels the two of `before` around it, and how much of
/// the second (0 to 256).
fn between(index: usize, after: usize, before: usize) -> (usize, usize, u32) {
    let at = ((2 * index + 1) * before * 128 / after).saturating_sub(128);
    let first = (at >> 8).min(before - 1);
    (first, (first + 1).min(before - 1), (at & 0xff) as u32)
}

fn columns(after: usize, before: usize) -> Vec<(usize, usize, u32)> {
    (0..after)
        .map(|index| between(index, after, before))
        .collect()
}

/// Copies the person from `from` to `to` over the rows `behind` gives.
fn replace(
    from: Plane,
    to: PlaneMut,
    [width, height]: [usize; 2],
    mask: &[u8],
    rows: &mut Rows,
    mut behind: impl FnMut(usize, &mut [u8]),
) {
    let columns = columns(width, SIDE);
    rows.mask.resize(width, 0);
    rows.behind.resize(width, 0);
    let mut line = [0u32; SIDE];
    for (y, to) in to.bytes.chunks_mut(to.stride).take(height).enumerate() {
        let (above, below, down) = between(y, height, SIDE);
        let (above, below) = (&mask[above * SIDE..][..SIDE], &mask[below * SIDE..][..SIDE]);
        for (value, (&a, &b)) in line.iter_mut().zip(above.iter().zip(below)) {
            *value = u32::from(a) * (256 - down) + u32::from(b) * down;
        }
        for (value, &(left, right, across)) in rows.mask.iter_mut().zip(&columns) {
            *value = ((line[left] * (256 - across) + line[right] * across + (1 << 15)) >> 16) as u8;
        }
        let from = &from.bytes[y * from.stride..][..width];
        behind(y, &mut rows.behind);
        let pixels = to[..width]
            .iter_mut()
            .zip(from)
            .zip(&rows.behind)
            .zip(&rows.mask);
        for (((to, &person), &behind), &share) in pixels {
            // Sixteen bits are enough, and twice as many fit in a register.
            let share = u16::from(share);
            let sum = u16::from(person) * share + u16::from(behind) * (255 - share) + 128;
            *to = ((sum + (sum >> 8)) >> 8) as u8;
        }
    }
}

fn draw(backdrop: Backdrop, [width, height]: [usize; 2]) -> [Vec<u8>; 3] {
    let chroma = [width.div_ceil(2), height.div_ceil(2)];
    let plane = |[width, height]: [usize; 2], offset: f32, weights: [f32; 3]| {
        let byte = |pixel: [f32; 3]| {
            let sum: f32 = pixel
                .iter()
                .zip(weights)
                .map(|(value, weight)| value * weight)
                .sum();
            (offset + sum + 0.5) as u8
        };
        backdrop.draw(width, height).map(byte).collect()
    };
    [
        plane([width, height], 16.0, [0.257, 0.504, 0.098]),
        plane(chroma, 128.0, [-0.148, -0.291, 0.439]),
        plane(chroma, 128.0, [0.439, -0.368, -0.071]),
    ]
}

/// A plane shrunk and blurred.
struct Small {
    width: usize,
    height: usize,
    values: Vec<u8>,
}

impl Small {
    /// The person counts as little as possible, or their colours would
    /// shine around them.
    fn blurred(plane: Plane, [width, height]: [usize; 2], cell: usize, mask: &[u8]) -> Self {
        let (columns, rows) = (width.div_ceil(cell), height.div_ceil(cell));
        let mut sums = vec![0.0f32; columns * rows];
        let mut weights = vec![0.0f32; columns * rows];
        for y in 0..height {
            let line = &plane.bytes[y * plane.stride..][..width];
            let mask = &mask[y * SIDE / height * SIDE..][..SIDE];
            let start = y / cell * columns;
            let cells = sums[start..].iter_mut().zip(&mut weights[start..]);
            for (x, ((sum, weight), pixels)) in cells.zip(line.chunks(cell)).enumerate() {
                let middle = (x * cell + pixels.len() / 2) * SIDE / width;
                let share = 1.0 + f32::from(255 - mask[middle.min(SIDE - 1)]);
                let total: u32 = pixels.iter().map(|&byte| u32::from(byte)).sum();
                *sum += total as f32 * share;
                *weight += pixels.len() as f32 * share;
            }
        }
        for _ in 0..BLUR_PASSES {
            for values in [&mut sums, &mut weights] {
                box_blur(values, columns, rows, BLUR_RADIUS);
            }
        }
        let values = sums
            .iter()
            .zip(&weights)
            .map(|(sum, weight)| (sum / weight + 0.5) as u8);
        Self {
            width: columns,
            height: rows,
            values: values.collect(),
        }
    }

    /// A row of the plane at its full size, between two rows of this one.
    fn row(
        &self,
        (above, below, down): (usize, usize, u32),
        columns: &[(usize, usize, u32)],
        row: &mut [u8],
    ) {
        let line = |row: usize| &self.values[row * self.width..][..self.width];
        let (above, below) = (line(above), line(below));
        for (value, &(left, right, across)) in row.iter_mut().zip(columns) {
            let mix = |line: &[u8]| {
                u32::from(line[left]) * (256 - across) + u32::from(line[right]) * across
            };
            *value = ((mix(above) * (256 - down) + mix(below) * down + (1 << 15)) >> 16) as u8;
        }
    }
}

/// The mean of `2 * radius + 1` values along the rows, then along the
/// columns; the edge repeats.
fn box_blur(values: &mut [f32], columns: usize, rows: usize, radius: usize) {
    let mut line = vec![0.0; columns.max(rows)];
    let mut pass = |start: usize, step: usize, count: usize| {
        let line = &mut line[..count];
        for (index, value) in line.iter_mut().enumerate() {
            *value = values[start + index * step];
        }
        let at = |index: isize| line[index.clamp(0, count as isize - 1) as usize];
        let reach = radius as isize;
        let mut sum: f32 = (-reach..=reach).map(at).sum();
        for index in 0..count {
            values[start + index * step] = sum / (2 * radius + 1) as f32;
            sum += at(index as isize + reach + 1) - at(index as isize - reach);
        }
    };
    for row in 0..rows {
        pass(row * columns, 1, columns);
    }
    for column in 0..columns {
        pass(column, columns, rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    /// A drawn person (head, neck, shoulders) before a wall of stripes.
    fn scene(width: usize, height: usize) -> [Vec<u8>; 3] {
        let draw = |width: usize, height: usize, person: [u8; 3], wall: [u8; 2]| {
            let pixel = |index: usize| {
                let x = ((index % width) as f32 + 0.5) / width as f32;
                let y = ((index / width) as f32 + 0.5) / height as f32;
                let aspect = WIDTH as f32 / HEIGHT as f32;
                let within = |cx: f32, cy: f32, rx: f32, ry: f32| {
                    ((x - cx) * aspect / rx).powi(2) + ((y - cy) / ry).powi(2) < 1.0
                };
                if within(0.5, 0.26, 0.17, 0.12) {
                    person[2]
                } else if within(0.5, 0.36, 0.15, 0.21) || within(0.5, 0.6, 0.08, 0.1) {
                    person[0]
                } else if within(0.5, 1.02, 0.48, 0.4) {
                    person[1]
                } else {
                    wall[(x * 24.0) as usize % 2]
                }
            };
            (0..width * height).map(pixel).collect()
        };
        let (columns, rows) = (width.div_ceil(2), height.div_ceil(2));
        [
            draw(width, height, [160, 60, 40], [70, 220]),
            draw(columns, rows, [110, 140, 120], [160, 90]),
            draw(columns, rows, [150, 120, 130], [90, 120]),
        ]
    }

    fn run(effect: &str, width: usize, height: usize) -> ([Vec<u8>; 3], [Vec<u8>; 3]) {
        let input = scene(width, height);
        let mut output = input.each_ref().map(|plane| vec![0; plane.len()]);
        let strides = plane_sizes(width, height).map(|[columns, _]| columns);
        let mut index = 0;
        let frame = Frame {
            width,
            height,
            planes: strides.map(|stride| {
                index += 1;
                Plane {
                    bytes: &input[index - 1],
                    stride,
                }
            }),
        };
        let [y, u, v] = &mut output;
        let planes = [
            PlaneMut {
                bytes: y,
                stride: strides[0],
            },
            PlaneMut {
                bytes: u,
                stride: strides[1],
            },
            PlaneMut {
                bytes: v,
                stride: strides[2],
            },
        ];
        let mut compositor = Compositor::new(Effect::from_id(effect).unwrap()).unwrap();
        compositor.process(&frame, planes).unwrap();
        (input, output)
    }

    /// The luma of a part of the picture, in shares of its size.
    fn part(plane: &[u8], across: [f32; 2], down: [f32; 2]) -> Vec<u8> {
        let range = |[from, to]: [f32; 2], size: usize| {
            (from * size as f32) as usize..(to * size as f32) as usize
        };
        range(down, HEIGHT)
            .flat_map(|y| range(across, WIDTH).map(move |x| plane[y * WIDTH + x]))
            .collect()
    }

    fn spread(values: &[u8]) -> u8 {
        values.iter().max().unwrap() - values.iter().min().unwrap()
    }

    #[test]
    fn the_blur_keeps_the_person_and_hides_the_wall() {
        let (input, output) = run("blur", WIDTH, HEIGHT);
        let person = ([0.45, 0.55], [0.75, 0.95]);
        assert_eq!(
            part(&output[0], person.0, person.1),
            part(&input[0], person.0, person.1)
        );
        for across in [[0.02, 0.2], [0.8, 0.98]] {
            let wall = ([across[0], across[1]], [0.05, 0.5]);
            assert_eq!(spread(&part(&input[0], wall.0, wall.1)), 150);
            // Broad stripes, a thirteenth of the picture's height each; what
            // is finer than that keeps less.
            let left = spread(&part(&output[0], wall.0, wall.1));
            assert!(left < 50, "{left} of 150 steps are left of the stripes");
        }
    }

    #[test]
    fn a_backdrop_leaves_nothing_of_the_wall() {
        for backdrop in Backdrop::ALL {
            let (_, output) = run(backdrop.id(), WIDTH, HEIGHT);
            let drawn = draw(backdrop, [WIDTH, HEIGHT]);
            let wall = ([0.02, 0.2], [0.05, 0.5]);
            assert_eq!(
                part(&output[0], wall.0, wall.1),
                part(&drawn[0], wall.0, wall.1),
                "{}",
                backdrop.id()
            );
        }
    }

    /// Phones turn the picture, and cameras have odd sizes.
    #[test]
    fn every_size_of_frame_is_filled() {
        for (width, height) in [(2, 2), (97, 61), (360, 640), (1920, 1080)] {
            for effect in ["blur", "sand"] {
                let (_, output) = run(effect, width, height);
                assert!(
                    output[1].iter().all(|&byte| byte > 0),
                    "{effect} {width}x{height}"
                );
            }
        }
    }

    #[test]
    fn a_frame_shorter_than_it_says_is_refused() {
        let mut compositor = Compositor::new(Effect::Blur).unwrap();
        let bytes = [0; 16];
        let plane = Plane {
            bytes: &bytes,
            stride: 4,
        };
        let frame = Frame {
            width: 4,
            height: 8,
            planes: [plane; 3],
        };
        let mut output = [[0; 32]; 3];
        let planes = output.each_mut().map(|bytes| PlaneMut { bytes, stride: 4 });
        assert!(compositor.process(&frame, planes).is_err());
    }
}
