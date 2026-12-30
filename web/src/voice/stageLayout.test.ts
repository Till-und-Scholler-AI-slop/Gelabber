import { describe, expect, it } from "vitest";

import type { Rect } from "./stage.ts";
import {
  stageLayout,
  type PlaceKind,
  type StageContent,
} from "./stageLayout.ts";

const people = (count: number) => Array<PlaceKind>(count).fill("person");
const NOTHING: StageContent = {
  front: null,
  side: 0,
  preview: false,
  places: [],
  plus: false,
};
const layout = (content: Partial<StageContent>, width = 840, height = 540) =>
  stageLayout({ ...NOTHING, ...content }, width, height)!;
const all = (content: Partial<StageContent>, width: number, height: number) => {
  const { front, side, preview, places, plus } = layout(content, width, height);
  return [front, ...side, preview, ...places, plus].filter(
    (rect): rect is Rect => rect !== null,
  );
};
const apart = (a: Rect, b: Rect) =>
  a.x + a.width <= b.x ||
  b.x + b.width <= a.x ||
  a.y + a.height <= b.y ||
  b.y + b.height <= a.y;

describe("the stage of a call", () => {
  it("lets nothing overlap or leave its sides, in a large and a small window", () => {
    const contents: Partial<StageContent>[] = [
      { places: people(1), plus: true },
      { places: people(4), plus: true },
      { places: people(25), plus: true },
      { places: ["picture", "picture", "person"], plus: true },
      { front: "picture", side: 2, preview: true, places: people(5) },
      { front: "picture", places: people(12), plus: true },
      { front: "board", side: 1, places: people(3), plus: true },
      { preview: true, places: people(2) },
    ];
    for (const [width, height] of [
      [1440, 800],
      [840, 540],
      [440, 230],
      [358, 600],
    ] as const)
      for (const content of contents) {
        const rects = all(content, width, height);
        const { height: whole } = layout(content, width, height);
        for (const [index, a] of rects.entries()) {
          expect(a.x).toBeGreaterThanOrEqual(0);
          expect(a.y).toBeGreaterThanOrEqual(0);
          expect(a.x + a.width).toBeLessThanOrEqual(width);
          expect(a.y + a.height).toBeLessThanOrEqual(whole);
          for (const b of rects.slice(index + 1))
            expect(apart(a, b), JSON.stringify({ width, content, a, b })).toBe(
              true,
            );
        }
      }
  });

  it("scrolls when too many people are there to stay readable", () => {
    expect(layout({ places: people(4) }).height).toBe(540);
    expect(layout({ places: people(60) }, 358, 300).height).toBeGreaterThan(
      300,
    );
  });

  it("makes the picture in front the largest thing, in 16:9", () => {
    const { front, places } = layout({ front: "picture", places: people(3) });
    expect(front!.width / front!.height).toBeCloseTo(16 / 9, 1);
    for (const place of places) {
      expect(place.y).toBeGreaterThanOrEqual(front!.y + front!.height);
      expect(front!.height).toBeGreaterThan(2 * place.height);
    }
  });

  it("puts further Lives beside the front picture, or under it on a narrow stage", () => {
    const wide = layout({ front: "picture", side: 1, places: people(2) });
    expect(wide.side[0]!.x).toBeGreaterThanOrEqual(
      wide.front!.x + wide.front!.width,
    );
    const narrow = layout(
      { front: "picture", side: 1, places: people(2) },
      358,
      600,
    );
    expect(narrow.side[0]!.y).toBeGreaterThanOrEqual(
      narrow.front!.y + narrow.front!.height,
    );
  });

  it("gives a board the whole width and, in a low window, the whole height", () => {
    expect(layout({ front: "board" }).front).toEqual({
      x: 0,
      y: 0,
      width: 840,
      height: 540,
    });
    const low = layout({ front: "board", places: people(2) }, 440, 200);
    expect(low.front!.height).toBe(200);
    expect(low.height).toBeGreaterThan(200);
  });

  it("has no layout before it has a size", () => {
    expect(stageLayout(NOTHING, 0, 0)).toBeNull();
  });
});
