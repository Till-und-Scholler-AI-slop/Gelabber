import { describe, expect, it } from "vitest";

import {
  WHOLE,
  coverOf,
  isZoomed,
  keyZoom,
  panBy,
  wheelScale,
  within,
  zoomPercent,
  zoomTo,
  zoomTransform,
  type Cover,
  type Point,
  type Zoom,
} from "./zoom.ts";

const FULL: Cover = { x: 1, y: 1 };
/** A 16:9 picture in a square tile: bars above and below. */
const WIDE = coverOf({ width: 900, height: 900 }, { width: 1600, height: 900 });

/** The point of the picture that shows at `at` in the tile. */
const pictureAt = (zoom: Zoom, at: Point, cover: Cover): Point => ({
  x: zoom.center.x + (at.x - 0.5) / (zoom.scale * cover.x),
  y: zoom.center.y + (at.y - 0.5) / (zoom.scale * cover.y),
});
const key = (name: string, held = {}) => ({
  key: name,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  ...held,
});

describe("zooming into a Live", () => {
  it("keeps the point under the pointer where it is", () => {
    const at = { x: 0.7, y: 0.4 };
    const zoom = zoomTo(WHOLE, 2, at, at, FULL);
    expect(zoom.scale).toBe(2);
    expect(pictureAt(zoom, at, FULL).x).toBeCloseTo(0.7);
    expect(pictureAt(zoom, at, FULL).y).toBeCloseTo(0.4);
    const further = zoomTo(zoom, 3.5, at, at, FULL);
    expect(pictureAt(further, at, FULL).x).toBeCloseTo(0.7);
  });

  it("stays between 100 % and 400 %", () => {
    const at = { x: 0.1, y: 0.9 };
    expect(zoomTo(WHOLE, 9, at, at, FULL).scale).toBe(4);
    expect(zoomTo({ ...WHOLE, scale: 2 }, 0.2, at, at, FULL)).toEqual(WHOLE);
  });

  it("goes by 25 % for a wheel step, and with the fingers on a trackpad", () => {
    expect(wheelScale(1, { deltaY: -100, deltaMode: 0 })).toBe(1.25);
    expect(wheelScale(2, { deltaY: 120, deltaMode: 0 })).toBe(1.75);
    // Firefox counts lines.
    expect(wheelScale(1, { deltaY: -3, deltaMode: 1 })).toBe(1.25);
    expect(wheelScale(1, { deltaY: -5, deltaMode: 0 })).toBeCloseTo(1.051, 3);
    expect(wheelScale(1.5, { deltaY: 0, deltaMode: 0 })).toBe(1.5);
  });
});

describe("moving the visible part", () => {
  it("stops at the picture's edges", () => {
    const zoom = within({ scale: 2, center: { x: 0.5, y: 0.5 } }, FULL);
    expect(panBy(zoom, { x: 9, y: -9 }, FULL).center).toEqual({
      x: 0.75,
      y: 0.25,
    });
  });

  it("keeps a letterboxed side centred until it fills the tile", () => {
    expect(WIDE).toEqual({ x: 1, y: 0.5625 });
    const little = zoomTo(
      WHOLE,
      1.5,
      { x: 0.9, y: 0.6 },
      { x: 0.9, y: 0.6 },
      WIDE,
    );
    expect(little.center.y).toBe(0.5);
    expect(little.center.x).toBeGreaterThan(0.5);
    const far = panBy({ ...WHOLE, scale: 4 }, { x: 0, y: 9 }, WIDE);
    // 1 / (4 × 0.5625) of the height shows.
    expect(far.center.y).toBeCloseTo(1 - 1 / (4 * 0.5625) / 2);
  });

  it("pulls it back inside when the tile takes another shape", () => {
    const corner = { scale: 1.5, center: { x: 0.6, y: 2 / 3 } };
    expect(within(corner, FULL)).toEqual(corner);
    expect(within(corner, WIDE).center.y).toBe(0.5);
  });
});

describe("the keys of a focused picture", () => {
  it("zoom, move and reset", () => {
    let zoom = keyZoom(WHOLE, key("+"), FULL)!;
    zoom = keyZoom(zoom, key("+"), FULL)!;
    expect(zoomPercent(zoom)).toBe(150);
    const right = keyZoom(zoom, key("ArrowRight"), FULL)!;
    expect(right.center.x).toBeGreaterThan(zoom.center.x);
    const up = keyZoom(zoom, key("ArrowUp"), FULL)!;
    expect(up.center.y).toBeLessThan(zoom.center.y);
    expect(zoomPercent(keyZoom(zoom, key("-"), FULL)!)).toBe(125);
    expect(keyZoom(right, key("0"), FULL)).toEqual(WHOLE);
  });

  it("leave everything else alone", () => {
    for (const other of ["k", "m", " ", "Escape", "1"])
      expect(keyZoom(WHOLE, key(other), FULL)).toBeNull();
    // Strg++ is the browser's zoom, an arrow at 100 % the page's.
    expect(keyZoom(WHOLE, key("+", { ctrlKey: true }), FULL)).toBeNull();
    expect(keyZoom(WHOLE, key("0", { metaKey: true }), FULL)).toBeNull();
    expect(keyZoom(WHOLE, key("ArrowDown"), FULL)).toBeNull();
  });
});

describe("the picture's transform", () => {
  it("is none for the whole picture, also a hair above it", () => {
    expect(zoomTransform(WHOLE, FULL)).toBeUndefined();
    const hair = { ...WHOLE, scale: 1.004 };
    expect(isZoomed(hair)).toBe(false);
    expect(zoomTransform(hair, FULL)).toBeUndefined();
  });

  it("moves the visible part into the tile", () => {
    expect(
      zoomTransform({ scale: 2, center: { x: 0.25, y: 0.75 } }, FULL),
    ).toBe("translate(50%, -50%) scale(2)");
  });
});
