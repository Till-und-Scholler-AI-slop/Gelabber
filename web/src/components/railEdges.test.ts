import { describe, expect, it } from "vitest";

import { mentionsOutOfView } from "./railEdges.ts";

// Ten 60px rows under 8px of padding, in a list that shows 180px.
const rail = (top: number, mentions: number[]) =>
  mentionsOutOfView({
    count: 10,
    rowPx: 60,
    padPx: 8,
    top,
    height: 180,
    mentioned: (index) => mentions.includes(index),
  });

describe("mentions outside the rail's visible part", () => {
  it("are none while every mentioned server is in view", () => {
    expect(rail(0, [0, 2])).toEqual({ above: null, below: null });
    expect(rail(0, [])).toEqual({ above: null, below: null });
  });

  it("point below at the first mentioned server past the bottom edge", () => {
    expect(rail(0, [1, 5, 8])).toEqual({ above: null, below: 5 });
  });

  it("point above at the last mentioned server before the top edge", () => {
    expect(rail(300, [0, 2, 6])).toEqual({ above: 2, below: null });
  });

  it("point both ways at once", () => {
    expect(rail(180, [0, 4, 9])).toEqual({ above: 0, below: 9 });
  });

  it("count a tile as gone once its middle has left", () => {
    // Row 0's middle is at 38px.
    expect(rail(37, [0]).above).toBeNull();
    expect(rail(39, [0]).above).toBe(0);
    // Row 3's middle is at 218px: in view from a scroll of 38px on.
    expect(rail(37, [3]).below).toBe(3);
    expect(rail(39, [3]).below).toBeNull();
  });

  it("say nothing before the list is laid out", () => {
    expect(
      mentionsOutOfView({
        count: 3,
        rowPx: 60,
        padPx: 8,
        top: 0,
        height: 0,
        mentioned: () => true,
      }),
    ).toEqual({ above: null, below: null });
  });
});
