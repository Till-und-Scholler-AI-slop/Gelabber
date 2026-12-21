import { afterEach, describe, expect, it, vi } from "vitest";

import {
  AVATAR_INPUT_MAX,
  AvatarImageError,
  avatarImageMessage,
  cropRect,
  fallbackType,
  loadImage,
  normaliseView,
} from "./avatarImage.ts";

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
