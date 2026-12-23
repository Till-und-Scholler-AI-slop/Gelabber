// What is sent of a picture that was edited or made smaller (GEL-345), read
// back from the encoded file.
import { afterEach, describe, expect, it, vi } from "vitest";

import { testGif } from "../auth/testImages.ts";
import { noisePicture } from "./noisePicture.testing.ts";
import { squareIn, turnRight, untouched } from "./pictureCrop.ts";
import {
  editPicture,
  isEditable,
  openPicture,
  shrinkPicture,
} from "./pictures.ts";

afterEach(() => {
  vi.restoreAllMocks();
});

/** A picture with a red left and a blue right half. */
async function halves(
  width: number,
  height: number,
  { type = "image/png", name = "foto.png", right = "rgb(0 0 255)" } = {},
) {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d")!;
  context.fillStyle = "rgb(255 0 0)";
  context.fillRect(0, 0, width / 2, height);
  context.fillStyle = right;
  context.fillRect(width / 2, 0, width / 2, height);
  const blob = await canvas.convertToBlob({ type, quality: 1 });
  return new File([blob], name, { type, lastModified: 7 });
}

/** Its size, and the colour a quarter in from each side. */
async function look(file: File) {
  const image = await createImageBitmap(file);
  const { width, height } = image;
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d")!;
  context.drawImage(image, 0, 0);
  const at = (x: number, y: number) => {
    const [r, g, b, a] = context.getImageData(
      Math.floor(x * width),
      Math.floor(y * height),
      1,
      1,
    ).data;
    if (a! < 128) return "clear";
    return r! > 200 && g! < 60 ? "red" : b! > 200 && g! < 60 ? "blue" : "other";
  };
  return {
    size: [width, height],
    left: at(0.25, 0.5),
    right: at(0.75, 0.5),
    top: at(0.5, 0.25),
    bottom: at(0.5, 0.75),
  };
}

async function edited(
  file: File,
  change: (edit: ReturnType<typeof untouched>) => ReturnType<typeof untouched>,
) {
  const { image, edit } = await openPicture(file);
  return editPicture(file, image, change(edit ?? untouched(image)));
}

describe("an edited picture", () => {
  it.each([
    ["image/png", "foto.png"],
    ["image/jpeg", "foto.jpg"],
    ["image/webp", "foto.webp"],
  ])("is turned and cropped and stays %s", async (type, name) => {
    const file = await halves(80, 40, { type, name });
    const turned = await edited(file, (edit) =>
      turnRight({ width: 80, height: 40 }, edit),
    );
    // A quarter turn clockwise: what was on the left is at the top.
    expect(await look(turned)).toMatchObject({
      size: [40, 80],
      top: "red",
      bottom: "blue",
    });
    expect([turned.type, turned.name]).toEqual([type, name]);

    const square = await edited(file, (edit) => ({
      ...edit,
      crop: { x: 40, y: 0, width: 40, height: 40 },
    }));
    expect(await look(square)).toMatchObject({
      size: [40, 40],
      left: "blue",
      right: "blue",
    });
  });

  it("is edited from the original again, which comes back unchanged", async () => {
    const file = await halves(80, 40);
    const small = await edited(file, (edit) => ({
      ...edit,
      square: true,
      crop: squareIn(edit.crop),
    }));
    expect((await look(small)).size).toEqual([40, 40]);
    const { image, edit } = await openPicture(small);
    expect([image.width, image.height]).toEqual([80, 40]);
    expect(edit).toMatchObject({ square: true, crop: { x: 20, width: 40 } });
    expect(await editPicture(small, image, untouched(image))).toBe(file);
  });

  it("becomes a JPEG where it was a HEIC photo", async () => {
    // Chromium reads no HEIC; it goes by the bytes, which are a PNG's here.
    const photo = await halves(80, 40, { name: "IMG_1.HEIC" });
    const heic = new File([photo], "IMG_1.HEIC", { type: "image/heic" });
    expect(await isEditable(heic)).toBe(true);
    const turned = await edited(heic, (edit) =>
      turnRight({ width: 80, height: 40 }, edit),
    );
    expect([turned.type, turned.name]).toEqual(["image/jpeg", "IMG_1.jpg"]);
  });

  it("gets smaller only where the browser cannot draw all its pixels", async () => {
    // As Safari on an iPhone: no more than 4096 × 4096 pixels.
    const toBlob = HTMLCanvasElement.prototype.toBlob;
    vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(
      function (this: HTMLCanvasElement, done, ...rest) {
        if (this.width * this.height > 4096 * 4096) done(null);
        else toBlob.call(this, done, ...rest);
      },
    );
    const file = await halves(6000, 4000, {
      type: "image/jpeg",
      name: "foto.jpg",
    });
    const turned = await edited(file, (edit) =>
      turnRight({ width: 6000, height: 4000 }, edit),
    );
    const { size, top, bottom } = await look(turned);
    expect([top, bottom]).toEqual(["red", "blue"]);
    expect(size[0]! * size[1]!).toBeLessThanOrEqual(4096 * 4096);
    expect(size[0]! / size[1]!).toBeCloseTo(4000 / 6000, 3);
    expect(size[1]).toBeGreaterThan(5000);
  });

  it("is not offered for an animated picture, a GIF or what is no picture", async () => {
    const still = await halves(8, 8);
    const png = new Uint8Array(await still.arrayBuffer());
    // An APNG: its animation chunk follows the 33 bytes up to IHDR's end.
    const animation = new Uint8Array(20);
    animation.set([0, 0, 0, 8, 0x61, 0x63, 0x54, 0x4c]);
    const apng = new File(
      [png.slice(0, 33), animation, png.slice(33)],
      "a.png",
      {
        type: "image/png",
      },
    );
    const gif = new File([testGif({ frames: 1 })], "b.gif", {
      type: "image/gif",
    });
    const heic = new File(["kein Bild"], "c.heic", { type: "image/heic" });
    const text = new File(["Text"], "d.txt", { type: "text/plain" });
    expect(await isEditable(still)).toBe(true);
    expect(await Promise.all([apng, gif, heic, text].map(isEditable))).toEqual([
      false,
      false,
      false,
      false,
    ]);
  });
});

describe("a picture made smaller", () => {
  it("is a JPEG of at most 2048 px on its longer side", async () => {
    const smaller = await shrinkPicture(await noisePicture(1200, 2400));
    expect([smaller.type, smaller.name]).toEqual(["image/jpeg", "foto.jpg"]);
    expect((await look(smaller)).size).toEqual([1024, 2048]);
  });

  it("is a WebP where it is transparent", async () => {
    const smaller = await shrinkPicture(
      await noisePicture(300, 200, { alpha: 100 }),
    );
    expect([smaller.type, smaller.name]).toEqual(["image/webp", "foto.webp"]);
    expect((await look(smaller)).left).toBe("clear");
  });

  it("stays the original where that is smaller, animated or no picture", async () => {
    const plain = await halves(64, 64);
    const gif = new File([testGif({ width: 3000, height: 3000 })], "a.gif", {
      type: "image/gif",
    });
    const video = new File(["Film"], "a.mp4", { type: "video/mp4" });
    const broken = new File(["kein Bild"], "a.jpg", { type: "image/jpeg" });
    for (const file of [plain, gif, video, broken])
      expect(await shrinkPicture(file)).toBe(file);
  });
});
