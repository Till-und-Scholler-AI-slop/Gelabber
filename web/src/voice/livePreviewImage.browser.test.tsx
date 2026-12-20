import { afterEach, expect, it } from "vitest";

import { livePreviewImage } from "./livePreviewImage.ts";

let stop = () => {};
afterEach(() => stop());

/** A screen of this size that shows noise, the hardest picture to pack. */
function noisyScreen(width: number, height: number): MediaStream {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d")!;
  const image = context.createImageData(width, height);
  for (let at = 0; at < image.data.length; at += 1)
    image.data[at] = at % 4 === 3 ? 255 : Math.random() * 256;
  const stream = canvas.captureStream();
  let next = 0;
  const paint = () => {
    context.putImageData(image, 0, 0);
    next = requestAnimationFrame(paint);
  };
  paint();
  stop = () => {
    cancelAnimationFrame(next);
    stream.getTracks().forEach((track) => track.stop());
  };
  return stream;
}

it.each([
  ["a wide screen", 1920, 1080],
  ["a tall window", 700, 1400],
])("keeps %s within what the server takes", async (_name, width, height) => {
  const image = await livePreviewImage(noisyScreen(width, height));
  expect(image.type).toBe("image/jpeg");
  expect(image.size).toBeLessThanOrEqual(100 * 1024);
  const picture = await createImageBitmap(image);
  expect(Math.max(picture.width, picture.height)).toBeLessThanOrEqual(640);
  expect(picture.width / picture.height).toBeCloseTo(width / height, 1);
});

it("does not blow up a small window", async () => {
  const image = await livePreviewImage(noisyScreen(200, 100));
  const picture = await createImageBitmap(image);
  expect([picture.width, picture.height]).toEqual([200, 100]);
});
