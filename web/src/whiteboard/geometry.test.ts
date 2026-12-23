import { describe, expect, it } from "vitest";

import type { Shape } from "./elements.ts";
import {
  boundsOf,
  boxAround,
  noteHeightOf,
  panBy,
  reveal,
  scaleStep,
  showAll,
  splitStroke,
  toBoard,
  touches,
  toView,
  wrapText,
  zoomTo,
  type Point,
  type View,
} from "./geometry.ts";

const look = { color: "text", size: "m" } as const;
const pen = (...points: number[]): Shape => ({
  kind: "pen",
  data: { ...look, points },
});
const rect: Shape = {
  kind: "rect",
  data: { ...look, x: 0, y: 0, w: 100, h: 60 },
};
const note: Shape = {
  kind: "note",
  data: { color: "text", x: 0, y: 0, text: "Hallo" },
};
const bounds = (shape: Shape) => boundsOf(shape, () => noteHeightOf(2));
const at = (x: number, y: number): Point => ({ x, y });

describe("the box of what is drawn", () => {
  it("includes the stroke, an arrow's head and a note's lines", () => {
    expect(bounds(rect)).toEqual({ x: -2.5, y: -2.5, w: 105, h: 65 });
    expect(bounds(note)).toEqual({ x: 0, y: 0, w: 200, h: 56 });
    const arrow = bounds({
      kind: "arrow",
      data: { ...look, x: 0, y: 0, x2: 100, y2: 0 },
    });
    // The head's lines are 20 long, at 30° to the shaft.
    expect(arrow.y).toBeCloseTo(-12.5);
    expect(arrow.h).toBeCloseTo(25);
    expect(boxAround([bounds(rect), bounds(note)])).toEqual({
      x: -2.5,
      y: -2.5,
      w: 202.5,
      h: 65,
    });
  });
});

describe("the eraser", () => {
  const erases = (shape: Shape, from: Point, to = from) =>
    touches(shape, bounds(shape), from, to, 8);

  it("touches a line on its way across, however fast", () => {
    expect(erases(pen(0, 0, 100, 0), at(50, -400), at(50, 400))).toBe(true);
    expect(erases(pen(0, 0, 100, 0), at(120, -400), at(120, 400))).toBe(false);
  });

  it("reaches 8 beyond the stroke", () => {
    expect(erases(pen(0, 0, 100, 0), at(50, 10))).toBe(true);
    expect(erases(pen(0, 0, 100, 0), at(50, 11))).toBe(false);
    expect(erases(pen(20, 20), at(20, 30))).toBe(true);
  });

  it("goes through an empty rectangle, but not over a note", () => {
    expect(erases(rect, at(50, 30))).toBe(false);
    expect(erases(rect, at(50, 55))).toBe(true);
    expect(erases(note, at(50, 30))).toBe(true);
  });
});

describe("the view", () => {
  const view: View = { x: 10, y: -20, scale: 0.5 };

  it("zooms around the pointer, from 25 to 400 %", () => {
    const pointer = at(300, 120);
    const place = toBoard(view, pointer);
    const near = zoomTo(view, 2, pointer);
    expect(near.scale).toBe(2);
    expect(toView(near, place)).toEqual(pointer);
    expect(zoomTo(view, 9, pointer).scale).toBe(4);
    expect(zoomTo(view, 0.01, pointer).scale).toBe(0.25);
  });

  it("goes with the hand that drags it", () => {
    const place = toBoard(view, at(40, 40));
    expect(toView(panBy(view, 25, -10), place)).toEqual(at(65, 30));
  });

  it("steps to the next quarter", () => {
    expect(scaleStep(1, 1)).toBe(1.25);
    expect(scaleStep(0.39, 1)).toBe(0.5);
    expect(scaleStep(0.39, -1)).toBe(0.25);
    expect(scaleStep(4, 1)).toBe(4);
  });

  it("shows everything, at most at 100 %", () => {
    const size = { width: 1000, height: 600 };
    expect(showAll({ x: 0, y: 0, w: 100, h: 100 }, size)).toEqual({
      x: -450,
      y: -250,
      scale: 1,
    });
    const wide = showAll({ x: 0, y: 0, w: 1808, h: 10 }, size);
    expect(wide.scale).toBe(0.5);
    expect(toView(wide, at(0, 0)).x).toBe(48);
    expect(toView(showAll(null, size), at(0, 0))).toEqual(at(500, 300));
  });

  it("moves just as far as a focused note needs", () => {
    const size = { width: 400, height: 300 };
    const still: View = { x: 0, y: 0, scale: 1 };
    expect(reveal(still, { x: 50, y: 50, w: 200, h: 56 }, size)).toEqual(still);
    expect(reveal(still, { x: 300, y: -40, w: 200, h: 56 }, size)).toEqual({
      x: 100,
      y: -40,
      scale: 1,
    });
  });
});

describe("a long stroke", () => {
  it("goes on as a new element from its last point", () => {
    const points = Array.from({ length: 2 * 1500 }, (_, index) => index);
    const [first, second, ...rest] = splitStroke(points);
    expect(rest).toEqual([]);
    expect(first).toHaveLength(2000);
    expect(second!.slice(0, 2)).toEqual(first!.slice(-2));
    expect(second!.at(-1)).toBe(2999);
  });

  it("stays one element up to 1000 points", () => {
    const points = Array.from({ length: 2000 }, (_, index) => index);
    expect(splitStroke(points)).toEqual([points]);
    expect(splitStroke([5, 6])).toEqual([[5, 6]]);
  });
});

it("wraps a note's text between words, and breaks one that is too long", () => {
  const wrap = (text: string) => wrapText(text, 10, (line) => line.length);
  expect(wrap("Karten mischen und so")).toEqual([
    "Karten",
    "mischen",
    "und so",
  ]);
  expect(wrap("ein\n\nabsatz")).toEqual(["ein", "", "absatz"]);
  expect(wrap("ja Schifffahrtsweg")).toEqual(["ja", "Schifffahr", "tsweg"]);
});
