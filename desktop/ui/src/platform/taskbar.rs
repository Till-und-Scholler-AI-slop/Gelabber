//! The unread overlay on the Windows taskbar button (GEL-204): a number for
//! what counts, a dot for other unread messages.

use super::tray::{ALERT, UNREAD, Unread};

const WHITE: [u8; 4] = [0xff; 4];
/// Sets the light dot off from a light taskbar.
const OUTLINE: [u8; 4] = [0x1b, 0x1e, 0x1c, 0xff];

const LABELS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "9+"];
/// The pixels of each label, row by row.
const NUMBERS: [&str; 10] = [
    "..##.. .###.. ####.. ..##.. ..##.. ..##.. ..##.. ..##.. ######",
    ".####. ##..## ....## ....## ...##. ..##.. .##... ##.... ######",
    ".####. ##..## ....## ....## ..###. ....## ....## ##..## .####.",
    "...##. ..###. .####. ##.##. ##.##. ###### ...##. ...##. ...##.",
    "###### ##.... ##.... #####. ....## ....## ....## ##..## .####.",
    "..###. .##... ##.... #####. ##..## ##..## ##..## ##..## .####.",
    "###### ....## ....## ...##. ...##. ..##.. ..##.. .##... .##...",
    ".####. ##..## ##..## ##..## .####. ##..## ##..## ##..## .####.",
    ".####. ##..## ##..## ##..## ##..## .##### ....## ...##. .###..",
    ".###..... ##.##.... ##.##..#. .####.### ...##..#. ..##..... .##......",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// Unread messages that nothing counts.
    Dot,
    /// 1 to 9.
    Count(u8),
    /// 10 and more.
    More,
}

impl Overlay {
    pub fn of(unread: Unread) -> Option<Self> {
        match unread.count {
            0 => unread.any.then_some(Self::Dot),
            n @ 1..=9 => Some(Self::Count(n as u8)),
            _ => Some(Self::More),
        }
    }

    /// Its place in [`LABELS`] and [`NUMBERS`].
    fn number(self) -> Option<usize> {
        match self {
            Self::Dot => None,
            Self::Count(n) => Some(usize::from(n.clamp(1, 9)) - 1),
            Self::More => Some(9),
        }
    }

    /// The number as it is written, empty for the dot.
    pub fn label(self) -> &'static str {
        self.number().map_or("", |n| LABELS[n])
    }

    /// RGBA, `size` × `size`, transparent around the shape.
    pub fn picture(self, size: u32) -> Vec<u8> {
        match self.number() {
            Some(n) => number(size, self == Self::More, NUMBERS[n]),
            None => dot(size),
        }
    }
}

/// How far `(x, y)` lies inside a shape in the middle of the picture: a disc
/// of this radius, drawn out sideways to `reach`.
fn depth(size: u32, reach: f32, radius: f32, x: f32, y: f32) -> f32 {
    let middle = size as f32 / 2.0;
    let across = ((x - middle).abs() - (reach - radius)).max(0.0);
    radius - across.hypot(y - middle)
}

/// Paints every pixel: its colour and how much of it the shape covers.
fn paint(size: u32, pixel: impl Fn(u32, u32) -> ([u8; 4], f32)) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let ([r, g, b, _], cover) = pixel(x, y);
            out.extend([r, g, b, (cover.clamp(0.0, 1.0) * 255.0).round() as u8]);
        }
    }
    out
}

fn dot(size: u32) -> Vec<u8> {
    let radius = size as f32 * 0.36;
    let ring = (size as f32 / 12.0).max(2.0);
    paint(size, |x, y| {
        let depth = depth(size, radius, radius, x as f32 + 0.5, y as f32 + 0.5);
        let light = (depth - ring + 0.5).clamp(0.0, 1.0);
        let mix = |i: usize| {
            (f32::from(OUTLINE[i]) * (1.0 - light) + f32::from(UNREAD[i]) * light).round() as u8
        };
        ([mix(0), mix(1), mix(2), 0xff], depth + 0.5)
    })
}

/// White on a disc, or on a pill of the full width.
fn number(size: u32, pill: bool, rows: &str) -> Vec<u8> {
    let rows: Vec<&[u8]> = rows.split(' ').map(str::as_bytes).collect();
    let (width, height) = (rows[0].len() as u32, rows.len() as u32);
    let reach = size as f32 / 2.0;
    let radius = if pill { (size * 5 / 12) as f32 } else { reach };
    let corner = |scale: u32| {
        (
            size.saturating_sub(width * scale) / 2,
            size.saturating_sub(height * scale) / 2,
        )
    };
    // As large as fits: the top left corner lies furthest out.
    let scale = (2..=size / width.max(height))
        .rev()
        .find(|&scale| {
            let (x, y) = corner(scale);
            depth(size, reach, radius, x as f32, y as f32) >= 0.0
        })
        .unwrap_or(1);
    let (left, top) = corner(scale);
    paint(size, |x, y| {
        let lit = x >= left
            && y >= top
            && rows
                .get(((y - top) / scale) as usize)
                .and_then(|row| row.get(((x - left) / scale) as usize))
                == Some(&b'#');
        let cover = depth(size, reach, radius, x as f32 + 0.5, y as f32 + 0.5) + 0.5;
        (if lit { WHITE } else { ALERT }, cover)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [u32; 4] = [16, 20, 24, 32];

    fn numbers() -> Vec<Overlay> {
        (1..=9).map(Overlay::Count).chain([Overlay::More]).collect()
    }

    /// The picture's pixels, row by row.
    fn pixels(overlay: Overlay, size: u32) -> Vec<[u8; 4]> {
        let picture = overlay.picture(size);
        assert_eq!(picture.len(), (size * size * 4) as usize);
        picture.as_chunks().0.to_vec()
    }

    fn opaque(pixels: &[[u8; 4]]) -> usize {
        pixels.iter().filter(|p| p[3] == 0xff).count()
    }

    #[test]
    fn counts_up_to_nine_show_and_others_are_a_dot() {
        let of = |count, any| Overlay::of(Unread { count, any });
        assert_eq!(of(0, false), None);
        assert_eq!(of(0, true), Some(Overlay::Dot));
        for (count, label) in [(1, "1"), (9, "9"), (10, "9+"), (250, "9+")] {
            assert_eq!(of(count, true).map(Overlay::label), Some(label));
        }
    }

    #[test]
    fn a_number_is_white_on_red_and_whole() {
        for size in SIZES {
            for overlay in numbers() {
                let pixels = pixels(overlay, size);
                let at = |x: u32, y: u32| pixels[(y * size + x) as usize];
                let name = format!("{} at {size}", overlay.label());
                let end = size - 1;
                for corner in [at(0, 0), at(end, 0), at(0, end), at(end, end)] {
                    assert_eq!(corner[3], 0, "{name}");
                }
                assert!([ALERT, WHITE].contains(&at(size / 2, size / 2)), "{name}");
                // The shape reaches both sides.
                assert!(at(0, size / 2)[3] > 0 && at(end, size / 2)[3] > 0, "{name}");
                let mut lit = 0;
                for (i, pixel) in (0..).zip(&pixels) {
                    if pixel[..3] == WHITE[..3] {
                        lit += 1;
                        let (x, y) = (i % size, i / size);
                        assert_eq!(pixel[3], 0xff, "{name}: cut off at {x}, {y}");
                        assert!((1..end).contains(&x) && (1..end).contains(&y), "{name}");
                    }
                }
                assert!(lit > 0, "{name}");
            }
        }
    }

    #[test]
    fn every_number_has_its_own_picture() {
        for size in SIZES {
            let pictures: std::collections::HashSet<Vec<u8>> =
                numbers().iter().map(|n| n.picture(size)).collect();
            assert_eq!(pictures.len(), 10, "{size}");
        }
    }

    /// Light on a dark taskbar, its outline dark on a light one.
    #[test]
    fn the_dot_is_light_with_a_dark_outline_and_smaller_than_a_number() {
        for size in SIZES {
            let dot = pixels(Overlay::Dot, size);
            let row = &dot[(size / 2 * size) as usize..][..size as usize];
            assert_eq!(row[(size / 2) as usize], UNREAD, "{size}");
            assert_eq!(row[0][3], 0, "{size}");
            let ring = row.iter().position(|p| *p == OUTLINE).expect("the outline");
            let light = row.iter().position(|p| *p == UNREAD).expect("the dot");
            assert!(ring < light, "{size}");
            assert!(
                opaque(&dot) < opaque(&pixels(Overlay::Count(1), size)),
                "{size}"
            );
        }
    }
}
