//! How an MP4's video is turned for display (GEL-271): phones record
//! upright videos as wide pictures and say in the track header's matrix
//! (`moov/trak/tkhd`) to turn them. Symphonia does not read that matrix,
//! so it is read here, as browsers and the web client do.

use std::io::{Read, Seek, SeekFrom};

/// A `moov` larger than this is not read: no rotation then.
const MOOV_MAX: u64 = 64 * 1024 * 1024;

/// Clockwise degrees to turn the video track's pictures for display: 0,
/// 90, 180 or 270. 0 for any file that is no MP4, has no such matrix or
/// one that is no quarter turn. Reads from where `source` stands.
pub(crate) fn read(source: &mut (impl Read + Seek + ?Sized)) -> u32 {
    moov(source).map_or(0, |moov| video_rotation(&moov))
}

/// The payload of the file's top-level `moov` box.
fn moov(source: &mut (impl Read + Seek + ?Sized)) -> Option<Vec<u8>> {
    loop {
        let mut head = [0u8; 8];
        source.read_exact(&mut head).ok()?;
        let size = u64::from(u32::from_be_bytes(head[..4].try_into().ok()?));
        let payload = match size {
            1 => {
                let mut large = [0u8; 8];
                source.read_exact(&mut large).ok()?;
                u64::from_be_bytes(large).checked_sub(16)?
            }
            // To the end of the file: only the last box, and not a moov
            // worth reading whole.
            0 => return None,
            size => size.checked_sub(8)?,
        };
        if &head[4..] == b"moov" {
            if payload > MOOV_MAX {
                return None;
            }
            let mut moov = vec![0; usize::try_from(payload).ok()?];
            source.read_exact(&mut moov).ok()?;
            return Some(moov);
        }
        source
            .seek(SeekFrom::Current(i64::try_from(payload).ok()?))
            .ok()?;
    }
}

/// The boxes in `data`, as (type, payload).
fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = usize::try_from(u32::from_be_bytes(data.get(..4)?.try_into().ok()?)).ok()?;
        let (start, size) = match size {
            0 => (8, data.len()),
            1 => {
                let large = u64::from_be_bytes(data.get(8..16)?.try_into().ok()?);
                (16, usize::try_from(large).ok()?)
            }
            size => (8, size),
        };
        let kind = data.get(4..8)?;
        let payload = data.get(start..size)?;
        data = &data[size..];
        Some((kind, payload))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(k, _)| *k == kind)
        .map(|(_, payload)| payload)
}

/// The rotation of the first video track in `moov`.
fn video_rotation(moov: &[u8]) -> u32 {
    boxes(moov)
        .filter(|(kind, _)| *kind == b"trak")
        .find(|(_, trak)| is_video(trak))
        .and_then(|(_, trak)| child(trak, b"tkhd"))
        .map_or(0, rotation)
}

/// Whether the track's handler is `vide`.
fn is_video(trak: &[u8]) -> bool {
    child(trak, b"mdia")
        .and_then(|mdia| child(mdia, b"hdlr"))
        .and_then(|hdlr| hdlr.get(8..12))
        .is_some_and(|handler| handler == b"vide")
}

/// The quarter turn a `tkhd` payload's matrix makes, clockwise.
fn rotation(tkhd: &[u8]) -> u32 {
    // Version and flags, the times, the track id and the duration (wider
    // in version 1), then 16 bytes before the matrix.
    let at = if tkhd.first() == Some(&1) { 52 } else { 40 };
    let value = |n: usize| {
        tkhd.get(at + 4 * n..at + 4 * n + 4)
            .and_then(|b| b.try_into().ok())
            .map(i32::from_be_bytes)
    };
    // The matrix is a b u / c d v / x y w; a quarter turn sits in a b c d.
    let (Some(a), Some(b), Some(c), Some(d)) = (value(0), value(1), value(3), value(4)) else {
        return 0;
    };
    match (a.signum(), b.signum(), c.signum(), d.signum()) {
        (0, 1, -1, 0) => 90,
        (-1, 0, 0, -1) => 180,
        (0, -1, 1, 0) => 270,
        _ => 0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use super::*;

    const SILENT: &[u8] = include_bytes!("../tests/fixtures/video/h264-silent.mp4");
    const MOOV_AT_END: &[u8] = include_bytes!("../tests/fixtures/video/moov-at-end.mp4");
    const WEBM: &[u8] = include_bytes!("../tests/fixtures/video/vp8-vorbis.webm");

    /// `file` with the video track header's matrix turned by `degrees`
    /// clockwise, as a phone writes it.
    pub(crate) fn turned(file: &[u8], degrees: u32) -> Vec<u8> {
        let one = 0x1_0000;
        let (a, b, c, d) = match degrees {
            90 => (0, one, -one, 0),
            180 => (-one, 0, 0, -one),
            270 => (0, -one, one, 0),
            _ => (one, 0, 0, one),
        };
        let mut file = file.to_vec();
        let mut from = 0;
        let mut found = 0;
        while let Some(at) = file[from..].windows(4).position(|w| w == b"tkhd") {
            let payload = from + at + 4;
            let matrix = payload + if file[payload] == 1 { 52 } else { 40 };
            for (n, value) in [(0, a), (1, b), (3, c), (4, d)] {
                let i = matrix + 4 * n;
                file[i..i + 4].copy_from_slice(&i32::to_be_bytes(value));
            }
            found += 1;
            from = payload;
        }
        assert!(found > 0, "the file has a track header");
        file
    }

    #[test]
    fn a_turned_video_says_how_far_and_others_stand_upright() {
        for degrees in [0, 90, 180, 270] {
            for file in [SILENT, MOOV_AT_END] {
                let file = turned(file, degrees);
                assert_eq!(read(&mut Cursor::new(file)), degrees);
            }
        }
        assert_eq!(read(&mut Cursor::new(SILENT)), 0);
        assert_eq!(read(&mut Cursor::new(WEBM)), 0);
        assert_eq!(read(&mut Cursor::new(b"garbage bytes".to_vec())), 0);
        assert_eq!(read(&mut Cursor::new(&SILENT[..100])), 0);
    }
}
