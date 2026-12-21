// For tests only: small animated pictures, byte for byte (GEL-330).

/**
 * A looping GIF of `frames` 1×1 frames, the first red and the next ones
 * blue, on a `width`×`height` screen. `comment` puts a comment block before
 * the first frame; `localColors` gives each frame its own color table.
 */
export function testGif({
  width = 1,
  height = 1,
  frames = 2,
  comment,
  localColors = false,
}: {
  width?: number;
  height?: number;
  frames?: number;
  comment?: string;
  localColors?: boolean;
} = {}): Uint8Array<ArrayBuffer> {
  const bytes = [
    ...ascii("GIF89a"),
    ...u16(width),
    ...u16(height),
    // A global color table of 2 colors: red, blue.
    0x80,
    0,
    0,
    ...[0xff, 0, 0, 0, 0, 0xff],
    // Loop for ever.
    ...[0x21, 0xff, 11, ...ascii("NETSCAPE2.0"), 3, 1, 0, 0, 0],
  ];
  if (comment !== undefined) {
    bytes.push(0x21, 0xfe, comment.length, ...ascii(comment), 0);
  }
  for (let frame = 0; frame < frames; frame += 1) {
    // Shown for 0.1 s.
    bytes.push(0x21, 0xf9, 4, 0, 10, 0, 0, 0);
    bytes.push(0x2c, 0, 0, 0, 0, 1, 0, 1, 0, localColors ? 0x80 : 0);
    if (localColors) bytes.push(0xff, 0, 0, 0, 0, 0xff);
    // LZW, code size 2: clear, color 0 (red) or 1 (blue), end.
    bytes.push(2, 2, frame === 0 ? 0x44 : 0x4c, 0x01, 0);
  }
  bytes.push(0x3b);
  return new Uint8Array(bytes);
}

/**
 * An extended WebP of `frames` frames on a `width`×`height` canvas, with
 * the animation flag when `animated`. The frames hold no picture: only the
 * headers are read. An odd-sized chunk before them checks the padding.
 */
export function testWebp({
  width,
  height,
  frames,
  animated = true,
}: {
  width: number;
  height: number;
  frames: number;
  animated?: boolean;
}): Uint8Array<ArrayBuffer> {
  const chunks = [
    chunk("VP8X", [
      animated ? 0x02 : 0,
      0,
      0,
      0,
      ...u24(width - 1),
      ...u24(height - 1),
    ]),
    chunk("ANIM", [0, 0, 0, 0, 0, 0]),
    chunk("XYZW", [1, 2, 3]),
    ...Array.from({ length: frames }, () =>
      chunk("ANMF", [
        ...[0, 0, 0, 0, 0, 0],
        ...u24(width - 1),
        ...u24(height - 1),
        ...[100, 0, 0, 0],
      ]),
    ),
  ].flat();
  return new Uint8Array([
    ...ascii("RIFF"),
    ...u32(4 + chunks.length),
    ...ascii("WEBP"),
    ...chunks,
  ]);
}

function chunk(name: string, data: number[]): number[] {
  return [
    ...ascii(name),
    ...u32(data.length),
    ...data,
    ...(data.length % 2 ? [0] : []),
  ];
}

function ascii(text: string): number[] {
  return [...text].map((char) => char.charCodeAt(0));
}

function u16(value: number): number[] {
  return [value & 0xff, (value >> 8) & 0xff];
}

function u24(value: number): number[] {
  return [...u16(value), (value >> 16) & 0xff];
}

function u32(value: number): number[] {
  return [...u24(value), (value >>> 24) & 0xff];
}
