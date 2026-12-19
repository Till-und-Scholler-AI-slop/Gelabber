import { describe, expect, it } from "vitest";

import { animated, emojiNameFrom } from "./emojiImage.ts";

const bytes = (...parts: (string | number[])[]) =>
  new Uint8Array(
    parts.flatMap((part) =>
      typeof part === "string"
        ? [...part].map((char) => char.charCodeAt(0))
        : part,
    ),
  );

describe("a picture that moves", () => {
  const header = [1, 0, 1, 0, 0x80, 0, 0, ...Array(6).fill(0)];
  const frame = [0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0];
  const pause = [0x21, 0xf9, 4, 0, 0, 0, 0, 0];

  it("is a GIF of more than one frame", () => {
    expect(animated(bytes("GIF89a", header, pause, frame, [0x3b]))).toBe(false);
    expect(
      animated(bytes("GIF89a", header, pause, frame, pause, frame, [0x3b])),
    ).toBe(true);
  });

  it("is an APNG", () => {
    const png = "\x89PNG\r\n\x1a\n";
    const chunk = (kind: string) => bytes([0, 0, 0, 0], kind, [0, 0, 0, 0]);
    const of = (...kinds: string[]) =>
      animated(bytes(png, ...kinds.map((kind) => [...chunk(kind)])));
    expect(of("IHDR", "IDAT", "IEND")).toBe(false);
    expect(of("IHDR", "acTL", "IDAT", "IEND")).toBe(true);
  });

  it("is a WebP that says so", () => {
    const webp = (flags: number) =>
      bytes("RIFF", [0, 0, 0, 0], "WEBPVP8X", [10, 0, 0, 0, flags]);
    expect(animated(webp(0x10))).toBe(false);
    expect(animated(webp(0x12))).toBe(true);
  });

  it("is told only for the four formats", () => {
    expect(animated(bytes([0xff, 0xd8, 0xff, 0xe0]))).toBe(false);
    expect(animated(bytes("<svg/>"))).toBeNull();
    expect(animated(bytes())).toBeNull();
  });
});

it("names an emoji after its file", () => {
  expect(emojiNameFrom("party-time.png")).toBe("party_time");
  expect(emojiNameFrom("Grün (1).webp")).toBe("Gr_n_1");
  expect(emojiNameFrom("a".repeat(40) + ".gif")).toHaveLength(32);
  expect(emojiNameFrom("日本.png")).toBe("");
});
