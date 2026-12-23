import { describe, expect, it } from "vitest";

import { cropRect } from "../auth/avatarImage.ts";
import {
  fitWithin,
  isUntouched,
  moveEdges,
  PICTURE_ZOOM_MAX,
  squareIn,
  turnRight,
  untouched,
  wholePixels,
  zoomOf,
  type PictureEdit,
} from "./pictureCrop.ts";

const rect = (x: number, y: number, width: number, height: number) => ({
  x,
  y,
  width,
  height,
});
const photo = { width: 400, height: 300 };

describe("a picture's crop (GEL-345)", () => {
  it("keeps showing the same part through its turns, and is back after four", () => {
    const edit: PictureEdit = {
      turns: 0,
      crop: rect(10, 20, 100, 50),
      square: false,
    };
    const once = turnRight(photo, edit);
    // What was at the bottom left, 230 px above the edge, is at the top left.
    expect(once).toEqual({
      turns: 1,
      crop: rect(230, 10, 50, 100),
      square: false,
    });
    const twice = turnRight(photo, once);
    expect(twice.crop).toEqual(rect(290, 230, 100, 50));
    expect(turnRight(photo, turnRight(photo, twice))).toEqual(edit);
  });

  it("knows a picture nobody changed", () => {
    const whole = untouched(photo);
    expect(isUntouched(photo, whole)).toBe(true);
    expect(isUntouched(photo, turnRight(photo, whole))).toBe(false);
    // A turned square has the same size and is another picture.
    const square = { width: 50, height: 50 };
    expect(isUntouched(square, turnRight(square, untouched(square)))).toBe(
      false,
    );
    expect(isUntouched(photo, { ...whole, crop: rect(0, 0, 400, 299) })).toBe(
      false,
    );
  });

  it.each([
    ["the left edge", { x: -1, y: 0 }, 40, 99, rect(140, 100, 60, 100)],
    ["the right edge", { x: 1, y: 0 }, 40, 99, rect(100, 100, 140, 100)],
    ["a corner", { x: 1, y: -1 }, 40, -30, rect(100, 70, 140, 130)],
    [
      "no edge past the picture",
      { x: 1, y: 1 },
      999,
      999,
      rect(100, 100, 300, 200),
    ],
    [
      "no edge past the other",
      { x: -1, y: 0 },
      999,
      0,
      rect(160, 100, 40, 100),
    ],
  ] as const)("moves %s", (_, edges, dx, dy, moved) => {
    expect(moveEdges(photo, rect(100, 100, 100, 100), edges, dx, dy)).toEqual(
      moved,
    );
  });

  it("does not jump when the edge of a small square in a panorama moves", () => {
    const panorama = { width: 10_000, height: 1000 };
    const small = rect(500, 0, 100, 100);
    expect(zoomOf(panorama, small)).toBe(PICTURE_ZOOM_MAX);
    expect(moveEdges(panorama, small, { x: 1, y: 0 }, 5, 0)).toEqual(
      rect(500, 0, 105, 100),
    );
  });

  it("zooms a picture further in than an avatar", () => {
    const view = { zoom: 99, cx: 200, cy: 150 };
    expect(cropRect(400, 300, 400, 300, view).width).toBe(100);
    expect(cropRect(400, 300, 400, 300, view, PICTURE_ZOOM_MAX).width).toBe(40);
  });

  it("takes the square in the middle of a crop", () => {
    expect(squareIn(rect(10, 20, 100, 60))).toEqual(rect(30, 20, 60, 60));
  });

  it("cuts out whole pixels inside the picture", () => {
    expect(wholePixels(photo, rect(10.4, 20.6, 99.5, 0.2))).toEqual(
      rect(10, 21, 100, 1),
    );
    expect(wholePixels(photo, rect(299.6, 199.6, 100.4, 100.4))).toEqual(
      rect(300, 200, 100, 100),
    );
  });

  it.each([
    [4032, 3024, 2048, 1536],
    [3024, 4032, 1536, 2048],
    [2048, 100, 2048, 100],
    [640, 480, 640, 480],
    [9000, 1, 2048, 1],
  ])("fits %i×%i into 2048 px as %i×%i", (width, height, w, h) => {
    expect(fitWithin({ width, height }, 2048)).toEqual({ width: w, height: h });
  });
});
