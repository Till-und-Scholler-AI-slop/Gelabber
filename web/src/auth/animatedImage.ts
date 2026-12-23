// Animated GIF and WebP pictures (GEL-330), read from their headers without
// decoding a frame: the API keeps one within the limits below as it is and
// checks them the same way (backend/api/src/avatars.rs).

/** An animated picture: more than one frame. */
export type AnimatedImage = {
  format: "gif" | "webp";
  width: number;
  height: number;
  frames: number;
};

/** What the API takes as an animated avatar. */
export const ANIMATED_AVATAR_LIMITS = {
  side: 512,
  bytes: 2 * 1024 * 1024,
  frames: 200,
};

/** Square, at most 512×512 pixels, 2 MiB and 200 frames. */
export function withinAnimatedLimits(
  image: AnimatedImage,
  bytes: number,
): boolean {
  return (
    image.width === image.height &&
    image.width <= ANIMATED_AVATAR_LIMITS.side &&
    bytes <= ANIMATED_AVATAR_LIMITS.bytes &&
    image.frames <= ANIMATED_AVATAR_LIMITS.frames
  );
}

/**
 * The size and frame count of an animated GIF or WebP; `null` for a picture
 * with one frame and for every other kind of file.
 */
export function animatedImage(bytes: Uint8Array): AnimatedImage | null {
  const image = ascii(bytes, 0, 4) === "GIF8" ? gif(bytes) : webp(bytes);
  return image && image.frames > 1 ? image : null;
}

/** Whether a picture of any format is animated: APNG, and HEIF and AVIF image
 *  sequences, besides what `animatedImage` reads. */
export function isAnimated(bytes: Uint8Array): boolean {
  return animatedImage(bytes) !== null || apng(bytes) || imageSequence(bytes);
}

/** A PNG with an animation chunk, which comes before the picture's data. */
function apng(bytes: Uint8Array): boolean {
  if (ascii(bytes, 1, 3) !== "PNG") return false;
  let at = 8;
  while (at + 8 <= bytes.length) {
    const chunk = ascii(bytes, at + 4, 4);
    if (chunk === "acTL") return true;
    if (chunk === "IDAT") return false;
    // Its length, name and checksum around the data.
    at += 12 + u32be(bytes, at);
  }
  return false;
}

/** HEIF and AVIF name what they hold in the brands of their first box. */
function imageSequence(bytes: Uint8Array): boolean {
  if (ascii(bytes, 4, 4) !== "ftyp") return false;
  const end = Math.min(u32be(bytes, 0), bytes.length);
  for (let at = 8; at + 4 <= end; at += 4)
    if (["avis", "msf1", "hevc", "hevx"].includes(ascii(bytes, at, 4)))
      return true;
  return false;
}

/**
 * The logical screen's size, and the image descriptors counted by walking
 * every block. A cut-off file counts the frames before the cut.
 */
function gif(bytes: Uint8Array): AnimatedImage | null {
  if (bytes.length < 13) return null;
  const width = u16(bytes, 6);
  const height = u16(bytes, 8);
  let at = 13 + colorTable(bytes[10]!);
  let frames = 0;
  while (at < bytes.length) {
    const block = bytes[at];
    if (block === 0x2c) {
      // Image descriptor: position, size, flags, then an optional local
      // color table, the LZW code size and the image data.
      if (at + 10 > bytes.length) break;
      at += 10 + colorTable(bytes[at + 9]!) + 1;
      at = skipSubBlocks(bytes, at);
      frames += 1;
    } else if (block === 0x21) {
      // Extension: its label, then its data.
      at = skipSubBlocks(bytes, at + 2);
    } else {
      // 0x3b ends the file; anything else is not a GIF block.
      break;
    }
  }
  return { format: "gif", width, height, frames };
}

/** Bytes of a global or local color table, from its block's flags. */
function colorTable(flags: number): number {
  return flags & 0x80 ? 3 * 2 ** ((flags & 0x07) + 1) : 0;
}

/** Where the data sub-blocks starting at `at` end (past their terminator). */
function skipSubBlocks(bytes: Uint8Array, at: number): number {
  let next = at;
  while (next < bytes.length) {
    const length = bytes[next]!;
    next += 1 + length;
    if (length === 0) return next;
  }
  return bytes.length;
}

/**
 * An extended WebP (`VP8X`) with its animation flag: the canvas size from
 * that chunk, one frame per `ANMF` chunk.
 */
function webp(bytes: Uint8Array): AnimatedImage | null {
  if (ascii(bytes, 0, 4) !== "RIFF" || ascii(bytes, 8, 4) !== "WEBP")
    return null;
  let width = 0;
  let height = 0;
  let animated = false;
  let frames = 0;
  let at = 12;
  while (at + 8 <= bytes.length) {
    const chunk = ascii(bytes, at, 4);
    const size = u32(bytes, at + 4);
    const data = at + 8;
    if (chunk === "VP8X" && data + 10 <= bytes.length) {
      animated = (bytes[data]! & 0x02) !== 0;
      width = u24(bytes, data + 4) + 1;
      height = u24(bytes, data + 7) + 1;
    } else if (chunk === "ANMF") {
      frames += 1;
    }
    // Chunks are padded to an even length.
    at = data + size + (size % 2);
  }
  return animated ? { format: "webp", width, height, frames } : null;
}

function ascii(bytes: Uint8Array, at: number, length: number): string {
  return String.fromCharCode(...bytes.subarray(at, at + length));
}

function u16(bytes: Uint8Array, at: number): number {
  return bytes[at]! | (bytes[at + 1]! << 8);
}

function u24(bytes: Uint8Array, at: number): number {
  return u16(bytes, at) | (bytes[at + 2]! << 16);
}

function u32(bytes: Uint8Array, at: number): number {
  return u24(bytes, at) + bytes[at + 3]! * 2 ** 24;
}

function u32be(bytes: Uint8Array, at: number): number {
  return new DataView(bytes.buffer, bytes.byteOffset).getUint32(at);
}
