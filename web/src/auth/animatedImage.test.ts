import { describe, expect, it } from "vitest";

import { animatedImage, withinAnimatedLimits } from "./animatedImage.ts";
import { testGif, testWebp } from "./testImages.ts";

// GEL-330: the API stores an animated avatar as it is, so the client tells
// one apart and checks its limits from the headers, without decoding it.
describe("animatedImage", () => {
  it("reads a GIF's size and counts its frames", () => {
    expect(
      animatedImage(testGif({ width: 320, height: 240, frames: 3 })),
    ).toEqual({ format: "gif", width: 320, height: 240, frames: 3 });
  });

  it("counts only frames, not image bytes in other blocks", () => {
    expect(
      animatedImage(testGif({ frames: 2, comment: ",,,,", localColors: true })),
    ).toEqual({ format: "gif", width: 1, height: 1, frames: 2 });
  });

  it("counts the frames before the cut of a cut-off GIF", () => {
    const whole = testGif({ frames: 3 });
    expect(animatedImage(whole.subarray(0, whole.length - 8))?.frames).toBe(2);
  });

  it("reads an animated WebP's canvas and counts its frames", () => {
    expect(
      animatedImage(testWebp({ width: 512, height: 512, frames: 4 })),
    ).toEqual({ format: "webp", width: 512, height: 512, frames: 4 });
  });

  it("takes a picture of one frame, or no animation, as a still one", () => {
    for (const bytes of [
      testGif({ frames: 1 }),
      testWebp({ width: 64, height: 64, frames: 1 }),
      testWebp({ width: 64, height: 64, frames: 3, animated: false }),
      new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      new Uint8Array(),
    ]) {
      expect(animatedImage(bytes)).toBeNull();
    }
  });
});

describe("withinAnimatedLimits", () => {
  const image = {
    format: "gif" as const,
    width: 512,
    height: 512,
    frames: 200,
  };
  const MiB = 1024 * 1024;

  it("takes a square of at most 512 pixels, 2 MiB and 200 frames", () => {
    expect(withinAnimatedLimits(image, 2 * MiB)).toBe(true);
    expect(withinAnimatedLimits({ ...image, width: 64, height: 64 }, 1)).toBe(
      true,
    );
  });

  it("refuses one that is not square, larger, longer or heavier", () => {
    expect(withinAnimatedLimits({ ...image, height: 511 }, MiB)).toBe(false);
    expect(
      withinAnimatedLimits({ ...image, width: 513, height: 513 }, MiB),
    ).toBe(false);
    expect(withinAnimatedLimits({ ...image, frames: 201 }, MiB)).toBe(false);
    expect(withinAnimatedLimits(image, 2 * MiB + 1)).toBe(false);
  });
});
