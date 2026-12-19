import { describe, expect, it } from "vitest";
import { gridRows, gridStep, rowOfCell } from "./emojiGrid.ts";

const sized = (sizes: number[], heading = false) =>
  sizes.map((size) => ({ heading, size }));

describe("gridRows", () => {
  it("puts a heading over each section and starts it on a new row", () => {
    const rows = gridRows(sized([3, 10], true), 8);
    expect(rows).toEqual([
      { section: 0, kind: "heading" },
      { section: 0, kind: "cells", first: 0, length: 3 },
      { section: 1, kind: "heading" },
      { section: 1, kind: "cells", first: 3, length: 8 },
      { section: 1, kind: "cells", first: 11, length: 2 },
    ]);
    expect([0, 2, 3, 12, 13].map((cell) => rowOfCell(rows, cell))).toEqual([
      1, 1, 3, 4, -1,
    ]);
  });
});

describe("gridStep", () => {
  it.each([
    [[3, 20], "ArrowDown", 1, 4],
    [[3, 20], "ArrowDown", 2, 5],
    [[3, 20], "ArrowUp", 10, 2],
    [[3, 20], "ArrowUp", 3, 0],
    [[3, 20], "ArrowUp", 0, -1],
    [[3, 20], "ArrowDown", 18, 22],
    [[3, 20], "ArrowDown", 20, null],
    [[3, 20], "ArrowRight", 2, 3],
    [[3, 20], "ArrowRight", 22, null],
    [[3, 20], "ArrowLeft", 3, 2],
    [[3, 20], "ArrowLeft", 0, null],
    [[0, 20], "ArrowUp", 5, -1],
    [[0, 20], "ArrowDown", 5, 13],
    [[3, 20], "Enter", 1, null],
    [[0, 0], "ArrowDown", 0, null],
    [[8, 3, 8], "ArrowDown", 7, 10],
    [[8, 3, 8], "ArrowDown", 10, 13],
  ])(
    "moves by rows across the sections: %j %s from %i gives %s",
    (sizes, key, index, result) => {
      for (const heading of [false, true])
        expect(gridStep(key, index, gridRows(sized(sizes, heading), 8))).toBe(
          result,
        );
    },
  );
});
