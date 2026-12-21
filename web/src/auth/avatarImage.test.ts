import { afterEach, describe, expect, it, vi } from "vitest";

import {
  AVATAR_INPUT_MAX,
  AvatarImageError,
  avatarImageMessage,
  cropRect,
  fallbackType,
  loadImage,
  normaliseView,
  pickAvatar,
} from "./avatarImage.ts";
import { testGif, testWebp } from "./testImages.ts";

// Node has no canvas: decoding and scaling are covered in the browser only.
describe("loadImage", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("refuses absurd inputs before decoding them", async () => {
    const decode = vi.fn();
    vi.stubGlobal("createImageBitmap", decode);
    const huge = { size: AVATAR_INPUT_MAX + 1 } as Blob;
    const error = await loadImage(huge).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(AvatarImageError);
    expect((error as AvatarImageError).reason).toBe("too_large");
    expect(avatarImageMessage(error as AvatarImageError)).toMatch(/20 MB/);
    expect(decode).not.toHaveBeenCalled();
  });

  it("reports a file the browser cannot decode as unreadable", async () => {
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.reject(new DOMException("bad", "InvalidStateError"))),
    );
    const error = await loadImage(new Blob(["not an image"])).catch(
      (e: unknown) => e,
    );
    expect(error).toBeInstanceOf(AvatarImageError);
    expect((error as AvatarImageError).reason).toBe("unreadable");
  });
});

// GEL-330: an animated avatar is never cropped.
describe("pickAvatar", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("keeps an animated picture within the limits as it was picked", async () => {
    const decode = vi.fn();
    vi.stubGlobal("createImageBitmap", decode);
    for (const bytes of [
      testGif({ width: 128, height: 128, frames: 3 }),
      testWebp({ width: 512, height: 512, frames: 200 }),
    ]) {
      const file = new Blob([bytes]);
      const picked = await pickAvatar(file);
      expect(picked).toEqual({ kind: "animated", file, fits: true });
      if (picked.kind === "animated") expect(picked.file).toBe(file);
    }
    expect(decode).not.toHaveBeenCalled();
  });

  it("marks one outside the limits, for its first frame only", async () => {
    for (const bytes of [
      testGif({ width: 600, height: 600 }),
      testGif({ width: 128, height: 64 }),
      testWebp({ width: 256, height: 256, frames: 201 }),
    ]) {
      expect(await pickAvatar(new Blob([bytes]))).toMatchObject({
        kind: "animated",
        fits: false,
      });
    }
    const heavy = new Blob([
      testGif({ width: 64, height: 64 }),
      new Uint8Array(2 * 1024 * 1024),
    ]);
    expect(await pickAvatar(heavy)).toMatchObject({ fits: false });
  });

  it("decodes a still picture for the crop dialog", async () => {
    const image = { width: 1, height: 1 } as ImageBitmap;
    vi.stubGlobal(
      "createImageBitmap",
      vi.fn(() => Promise.resolve(image)),
    );
    expect(await pickAvatar(new Blob([testGif({ frames: 1 })]))).toEqual({
      kind: "still",
      image,
    });
  });

  it("refuses absurd inputs before reading them", async () => {
    const huge = { size: AVATAR_INPUT_MAX + 1 } as Blob;
    const error = await pickAvatar(huge).catch((e: unknown) => e);
    expect((error as AvatarImageError).reason).toBe("too_large");
  });
});

// GEL-328: the desktop app's crop_rect is tested with the same table.
describe("cropRect", () => {
  it.each([
    [[1200, 400], [960, 320], undefined, [0, 0, 1200, 400]],
    // Tall photo: full width, a centred 3:1 band.
    [[900, 1200], [960, 320], undefined, [0, 450, 900, 300]],
    [[400, 300], [256, 256], undefined, [50, 0, 300, 300]],
    [[400, 300], [256, 256], { zoom: 2, cx: 0, cy: 0 }, [0, 0, 150, 150]],
    [
      [400, 300],
      [256, 256],
      { zoom: 2, cx: 400, cy: 300 },
      [250, 150, 150, 150],
    ],
    // The zoom stops at 4 and at 1.
    [
      [400, 300],
      [256, 256],
      { zoom: 10, cx: 200, cy: 150 },
      [162.5, 112.5, 75, 75],
    ],
    [[400, 300], [256, 256], { zoom: 0.5, cx: 0, cy: 0 }, [0, 0, 300, 300]],
    // Very wide panorama: full height, centred.
    [[3000, 300], [960, 320], undefined, [1050, 0, 900, 300]],
  ] as const)(
    "crops %j for %j at %j to %j",
    ([sw, sh], [tw, th], view, [x, y, width, height]) => {
      expect(cropRect(sw, sh, tw, th, view)).toEqual({ x, y, width, height });
    },
  );

  it("keeps a view inside the picture once normalised", () => {
    expect(
      normaliseView(400, 300, 256, 256, { zoom: 2, cx: 0, cy: 0 }),
    ).toEqual({ zoom: 2, cx: 75, cy: 75 });
    expect(
      normaliseView(400, 300, 256, 256, { zoom: 9, cx: 1e6, cy: -5 }),
    ).toEqual({ zoom: 4, cx: 362.5, cy: 37.5 });
  });
});

describe("fallbackType", () => {
  it("uses JPEG for fully opaque pixels", () => {
    expect(fallbackType([10, 20, 30, 255, 0, 0, 0, 255])).toBe("image/jpeg");
  });

  it("keeps PNG when any pixel is transparent", () => {
    expect(fallbackType([10, 20, 30, 255, 0, 0, 0, 254])).toBe("image/png");
    expect(fallbackType(new Uint8ClampedArray([1, 2, 3, 0]))).toBe("image/png");
  });
});
