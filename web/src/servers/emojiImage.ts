// The picture of a server's own emoji before its upload (GEL-349): a PNG,
// JPEG, WebP or GIF that does not move, scaled to what the server takes.
// The server checks the same (backend/api/src/servers/emoji.rs).

import { encodeCanvas } from "../auth/avatarImage.ts";

export const EMOJI_BYTES_MAX = 256 * 1024;
export const EMOJI_EDGE_MAX = 128;

export class EmojiImageError extends Error {
  constructor(readonly reason: "too_large" | "animated" | "unreadable") {
    super(reason);
    this.name = "EmojiImageError";
  }
}

/** `file` as it is uploaded: whole, and no side above `EMOJI_EDGE_MAX`. */
export async function prepareEmoji(file: Blob): Promise<Blob> {
  if (file.size > EMOJI_BYTES_MAX) throw new EmojiImageError("too_large");
  const moves = animated(new Uint8Array(await file.arrayBuffer()));
  if (moves === null) throw new EmojiImageError("unreadable");
  if (moves) throw new EmojiImageError("animated");
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    throw new EmojiImageError("unreadable");
  }
  try {
    const scale = Math.min(
      1,
      EMOJI_EDGE_MAX / Math.max(bitmap.width, bitmap.height),
    );
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const context = canvas.getContext("2d");
    if (!context) throw new EmojiImageError("unreadable");
    context.imageSmoothingQuality = "high";
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    const image = await encodeCanvas(canvas, context);
    if (!image) throw new EmojiImageError("unreadable");
    return image;
  } finally {
    bitmap.close();
  }
}

const ascii = (bytes: Uint8Array, at: number, length: number) =>
  String.fromCharCode(...bytes.subarray(at, at + length));

/** Whether the picture moves; null when it is none of the four formats. */
export function animated(bytes: Uint8Array): boolean | null {
  if (ascii(bytes, 0, 3) === "\xff\xd8\xff") return false;
  if (ascii(bytes, 0, 8) === "\x89PNG\r\n\x1a\n") return pngMoves(bytes);
  if (ascii(bytes, 0, 4) === "RIFF" && ascii(bytes, 8, 4) === "WEBP")
    return ascii(bytes, 12, 4) === "VP8X" && (bytes[20] & 0x02) !== 0;
  if (/^GIF8[79]a$/.test(ascii(bytes, 0, 6))) return gifMoves(bytes);
  return null;
}

/** An APNG has its `acTL` before the first `IDAT`. */
function pngMoves(bytes: Uint8Array): boolean {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  for (let at = 8; at + 8 <= bytes.length;) {
    const kind = ascii(bytes, at + 4, 4);
    if (kind === "acTL") return true;
    if (kind === "IDAT") return false;
    at += 12 + view.getUint32(at);
  }
  return false;
}

/** More than one picture in its blocks. */
function gifMoves(bytes: Uint8Array): boolean {
  const tableSize = (flags: number) =>
    flags & 0x80 ? 3 * 2 ** ((flags & 0x07) + 1) : 0;
  let at = 13 + tableSize(bytes[10]);
  let frames = 0;
  const skipBlocks = () => {
    while (bytes[at]) at += bytes[at] + 1;
    at += 1;
  };
  while (at < bytes.length) {
    if (bytes[at] === 0x2c) {
      frames += 1;
      if (frames > 1) return true;
      at += 10 + tableSize(bytes[at + 9]) + 1;
    } else if (bytes[at] === 0x21) at += 2;
    else return false;
    skipBlocks();
  }
  return false;
}

/** A name for the emoji from its file's, as far as names allow. */
export function emojiNameFrom(filename: string): string {
  return filename
    .replace(/\.[^.]*$/, "")
    .replace(/[^A-Za-z0-9_]+/g, "_")
    .replace(/^_+|_+$/g, "")
    .slice(0, 32);
}
