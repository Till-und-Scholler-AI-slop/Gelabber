import { expect, it } from "vitest";

import { BANNER_TARGET, loadImage, renderCrop } from "./avatarImage.ts";

/** A `width`×`height` JPEG whose EXIF says to turn it by 90° (orientation 6),
 * as phones store portrait photos. */
async function rotatedJpeg(width: number, height: number) {
  const canvas = new OffscreenCanvas(width, height);
  canvas.getContext("2d")!.fillRect(0, 0, width, height);
  const jpeg = new Uint8Array(
    await (await canvas.convertToBlob({ type: "image/jpeg" })).arrayBuffer(),
  );
  // APP1 "Exif": a big-endian TIFF header and one IFD entry, 0x0112 = 6.
  const exif = [
    [0xff, 0xe1, 0x00, 0x22],
    [0x45, 0x78, 0x69, 0x66, 0x00, 0x00],
    [0x4d, 0x4d, 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08],
    [0x00, 0x01],
    [0x01, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00, 0x00],
    [0x00, 0x00, 0x00, 0x00],
  ].flat();
  return new Blob([jpeg.slice(0, 2), new Uint8Array(exif), jpeg.slice(2)], {
    type: "image/jpeg",
  });
}

it("turns a photo upright as its EXIF orientation says", async () => {
  const image = await loadImage(await rotatedJpeg(40, 20));
  expect([image.width, image.height]).toEqual([20, 40]);
});

it("renders the chosen part at the target's size", async () => {
  const image = await loadImage(await rotatedJpeg(40, 20));
  const blob = await renderCrop(
    image,
    { x: 0, y: 0, width: 20, height: 20 / 3 },
    BANNER_TARGET,
  );
  const rendered = await createImageBitmap(blob);
  expect([rendered.width, rendered.height]).toEqual([960, 320]);
});
