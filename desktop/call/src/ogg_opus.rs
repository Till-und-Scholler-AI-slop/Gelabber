//! Writes a voice message's Opus packets into an Ogg file (RFC 7845): a page
//! with the header, one with the tags, then pages of up to a second.

/// Samples per packet at 48 kHz: 20 ms.
pub(crate) const FRAME: usize = 960;
/// Packets per page: a second, so seeking in the file stays close.
const PAGE_PACKETS: usize = 50;
/// A page's segment table holds that many bytes.
const PAGE_SEGMENTS: usize = 255;
/// Any number does: the file has one stream.
const SERIAL: u32 = 1;

const FIRST_PAGE: u8 = 2;
const LAST_PAGE: u8 = 4;

/// A mono file of `samples` at 48 kHz. The packets hold `pre_skip` samples
/// of the encoder's delay before them, and padding behind, which the last
/// page's position cuts off.
pub(crate) fn file(packets: &[Vec<u8>], pre_skip: u16, samples: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(packets.iter().map(|p| p.len() + 2).sum::<usize>() + 128);
    let mut number = 0;
    let mut page = |flags: u8, position: u64, packets: &[&[u8]]| {
        write_page(&mut out, flags, position, number, packets);
        number += 1;
    };

    let mut head = b"OpusHead".to_vec();
    head.extend([1, 1]); // version, channels
    head.extend(pre_skip.to_le_bytes());
    head.extend(48_000u32.to_le_bytes()); // the input's rate
    head.extend([0, 0, 0]); // gain, channel mapping
    page(FIRST_PAGE, 0, &[&head]);

    let vendor = b"Gelabber";
    let mut tags = b"OpusTags".to_vec();
    tags.extend((vendor.len() as u32).to_le_bytes());
    tags.extend(vendor);
    tags.extend(0u32.to_le_bytes()); // no comments
    page(0, 0, &[&tags]);

    let end = u64::from(pre_skip) + samples;
    let mut written = 0;
    while written < packets.len() {
        let mut segments = 0;
        let taken: Vec<&[u8]> = packets[written..]
            .iter()
            .take(PAGE_PACKETS)
            .take_while(|packet| {
                segments += packet.len() / 255 + 1;
                segments <= PAGE_SEGMENTS
            })
            .map(Vec::as_slice)
            .collect();
        written += taken.len();
        if written == packets.len() {
            page(LAST_PAGE, end, &taken);
        } else {
            page(0, (written * FRAME) as u64, &taken);
        }
    }
    out
}

fn write_page(out: &mut Vec<u8>, flags: u8, position: u64, number: u32, packets: &[&[u8]]) {
    let start = out.len();
    out.extend(b"OggS");
    out.extend([0, flags]);
    out.extend(position.to_le_bytes());
    out.extend(SERIAL.to_le_bytes());
    out.extend(number.to_le_bytes());
    let checksum = out.len();
    out.extend([0; 4]);
    let segments: Vec<u8> = packets
        .iter()
        .flat_map(|packet| {
            std::iter::repeat_n(255, packet.len() / 255).chain([(packet.len() % 255) as u8])
        })
        .collect();
    out.push(segments.len() as u8);
    out.extend(&segments);
    for packet in packets {
        out.extend(*packet);
    }
    let crc = crc(&out[start..]);
    out[checksum..checksum + 4].copy_from_slice(&crc.to_le_bytes());
}

/// Ogg's CRC-32: polynomial 0x04c11db7, not reflected, starting at 0.
fn crc(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = (i as u32) << 24;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 0x8000_0000 == 0 {
                    crc << 1
                } else {
                    (crc << 1) ^ 0x04c1_1db7
                };
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    bytes.iter().fold(0, |crc, byte| {
        (crc << 8) ^ TABLE[((crc >> 24) as u8 ^ byte) as usize]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Page {
        flags: u8,
        position: u64,
        number: u32,
        packets: Vec<Vec<u8>>,
    }

    /// Reads the file back, each page's checksum checked.
    fn pages(mut file: &[u8]) -> Vec<Page> {
        let mut pages = Vec::new();
        while !file.is_empty() {
            assert_eq!(&file[..5], b"OggS\0");
            let segments = file[26] as usize;
            let table = &file[27..27 + segments];
            let body = 27 + segments;
            let length = body + table.iter().map(|s| *s as usize).sum::<usize>();
            let (page, rest) = file.split_at(length);
            let mut blank = page.to_vec();
            blank[22..26].fill(0);
            assert_eq!(page[22..26], crc(&blank).to_le_bytes());
            let mut packets = vec![Vec::new()];
            let mut at = body;
            for segment in table {
                let end = at + *segment as usize;
                packets.last_mut().unwrap().extend(&page[at..end]);
                at = end;
                if *segment < 255 {
                    packets.push(Vec::new());
                }
            }
            packets.pop();
            pages.push(Page {
                flags: page[5],
                position: u64::from_le_bytes(page[6..14].try_into().unwrap()),
                number: u32::from_le_bytes(page[18..22].try_into().unwrap()),
                packets,
            });
            file = rest;
        }
        pages
    }

    #[test]
    fn the_checksum_is_oggs() {
        // CRC-32/MPEG-2's polynomial with a zero start: the check value of
        // "123456789" for exactly these parameters.
        assert_eq!(crc(b"123456789"), 0x89a1_897f);
    }

    #[test]
    fn a_file_holds_the_packets_in_order_and_ends_with_the_recording() {
        // 255 bytes fill a segment exactly, 0 and 256 sit around it.
        let packets: Vec<Vec<u8>> = (0..120)
            .map(|n| vec![n as u8; [255, 1, 256, 600][n % 4]])
            .collect();
        let samples = 120 * FRAME as u64 - 312 - 400;
        let pages = pages(&file(&packets, 312, samples));
        assert!(pages.iter().map(|p| p.number).eq(0..pages.len() as u32));

        assert_eq!(pages[0].flags, FIRST_PAGE);
        let head = &pages[0].packets[0];
        assert_eq!(&head[..8], b"OpusHead");
        assert_eq!(head[8..], [1, 1, 56, 1, 0x80, 0xbb, 0, 0, 0, 0, 0]);
        assert_eq!(&pages[1].packets[0][..8], b"OpusTags");

        let read: Vec<_> = pages[2..].iter().flat_map(|p| p.packets.clone()).collect();
        assert_eq!(read, packets);
        let last = pages.last().unwrap();
        assert_eq!(last.flags, LAST_PAGE);
        assert_eq!(last.position, 312 + samples);
        let whole = &pages[2..pages.len() - 1];
        let mut until = 0;
        for page in whole {
            until += (page.packets.len() * FRAME) as u64;
            assert_eq!((page.flags, page.position), (0, until));
        }
    }
}
