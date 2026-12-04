import { describe, expect, it } from "vitest";
import { gridStep } from "./emojiGrid.ts";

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
  ])(
    "moves by rows across both sections: %j %s from %i gives %s",
    (sections, key, index, result) => {
      expect(gridStep(key, index, sections, 8)).toBe(result);
    },
  );
});
