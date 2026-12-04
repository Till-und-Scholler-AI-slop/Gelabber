import { describe, expect, it } from "vitest";

import { outOfView } from "./railEdges.ts";

// Ten 60px rows with a 44px tile each, under 8px of padding, in a list
// that shows 180px.
const rail = (top: number, mentions: number[]) =>
  outOfView({
    count: 10,
    rowPx: 60,
    tilePx: 44,
    padPx: 8,
    top,
    height: 180,
    flagged: (index) => mentions.includes(index),
  });

describe("servers outside the rail's visible part", () => {
  it("are none while every mentioned server is in view", () => {
    expect(rail(0, [0, 2])).toEqual({ above: [], below: [] });
    expect(rail(0, [])).toEqual({ above: [], below: [] });
  });

  it("below are those past the bottom edge, the first one nearest", () => {
    expect(rail(0, [1, 5, 8])).toEqual({ above: [], below: [5, 8] });
  });

  it("above are those before the top edge, the last one nearest", () => {
    expect(rail(300, [0, 2, 6])).toEqual({ above: [2, 0], below: [] });
  });

  it("lie both ways at once", () => {
    expect(rail(180, [0, 4, 9])).toEqual({ above: [0], below: [9] });
  });

  it("count a tile above as gone once its middle has left", () => {
    // Row 0's middle is at 38px.
    expect(rail(37, [0]).above).toEqual([]);
    expect(rail(39, [0]).above).toEqual([0]);
  });

  // GEL-508 (F20): its count sits at the bottom corner, so a tile cut
  // anywhere at the bottom has its count hidden.
  it("count a tile below as gone once its bottom edge is cut", () => {
    // Row 3's tile ends at 240px: whole from a scroll of 60px on.
    expect(rail(59, [3]).below).toEqual([3]);
    expect(rail(60, [3]).below).toEqual([]);
    // Cut below its middle (at 218px), it is still below.
    expect(rail(39, [3]).below).toEqual([3]);
  });

  it("say nothing before the list is laid out", () => {
    expect(
      outOfView({
        count: 3,
        rowPx: 60,
        tilePx: 44,
        padPx: 8,
        top: 0,
        height: 0,
        flagged: () => true,
      }),
    ).toEqual({ above: [], below: [] });
  });
});
