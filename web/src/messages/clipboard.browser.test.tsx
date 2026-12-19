import { afterEach, describe, expect, it, vi } from "vitest";

import { canCopyImages, copyImage } from "./clipboard.ts";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

/** What was put on the clipboard, read back as the PNG it must be. */
function catchCopies(): ImageBitmap[] {
  const copied: ImageBitmap[] = [];
  vi.spyOn(navigator.clipboard, "write").mockImplementation(async ([item]) => {
    const png = await item!.getType("image/png");
    expect(png.type).toBe("image/png");
    copied.push(await createImageBitmap(png));
  });
  return copied;
}

async function pictureUrl(type: string, width: number, height: number) {
  const canvas = new OffscreenCanvas(width, height);
  canvas.getContext("2d")!.fillRect(0, 0, width, height);
  return URL.createObjectURL(await canvas.convertToBlob({ type }));
}

describe("copying a picture", () => {
  it.each(["image/png", "image/jpeg", "image/webp"])(
    "puts %s on the clipboard as a PNG of the same size",
    async (type) => {
      const copied = catchCopies();
      expect(await copyImage(await pictureUrl(type, 7, 3))).toBe(true);
      expect(copied.map(({ width, height }) => [width, height])).toEqual([
        [7, 3],
      ]);
    },
  );

  it("asks for the clipboard at once, before the picture has loaded", () => {
    // Safari refuses a write that starts after the click's turn.
    vi.stubGlobal("fetch", () => new Promise(() => {}));
    const write = vi
      .spyOn(navigator.clipboard, "write")
      .mockImplementation(() => new Promise(() => {}));
    void copyImage("/api/attachments/a");
    expect(write).toHaveBeenCalledOnce();
  });

  it("reports a refused clipboard and a file that is gone", async () => {
    vi.spyOn(navigator.clipboard, "write").mockRejectedValue(new Error("no"));
    expect(await copyImage(await pictureUrl("image/png", 1, 1))).toBe(false);
    vi.restoreAllMocks();
    catchCopies();
    vi.stubGlobal("fetch", async () => new Response("", { status: 404 }));
    expect(await copyImage("/api/attachments/gone")).toBe(false);
  });

  it("is not offered without a clipboard for pictures", () => {
    expect(canCopyImages()).toBe(true);
    vi.stubGlobal("ClipboardItem", undefined);
    expect(canCopyImages()).toBe(false);
  });
});
