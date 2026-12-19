import { describe, expect, it } from "vitest";

import { restOfCut, settled } from "./draftUnits.ts";

describe("a caret or a selection end inside a unit", () => {
  // "a @Ada b": the unit is 2 to 6.
  const units = [{ from: 2, to: 6 }];

  it.each([
    ["→ goes on behind it", 3, 2, 6],
    ["← goes on before it", 5, 6, 2],
    ["a click goes to the nearer end", 3, null, 2],
    ["a click goes to the nearer end", 5, null, 6],
    ["at its ends it stays", 2, 1, 2],
    ["at its ends it stays", 6, null, 6],
  ])("%s", (_, at, cameFrom, to) => {
    expect(settled(units, { anchor: at, focus: at }, cameFrom)).toEqual({
      anchor: to,
      focus: to,
    });
  });

  it.each([
    ["Shift+→ takes it in", [0, 3], 2, [0, 6]],
    ["Shift+← takes it in from behind", [8, 5], 6, [8, 2]],
    ["Shift+← gives it back", [0, 5], 6, [0, 2]],
    ["Shift+→ over it", [2, 3], 2, [2, 6]],
    ["a drag into it grows", [0, 4], null, [0, 6]],
    ["a drag back into it grows", [8, 4], null, [8, 2]],
    ["a double click in it grows to both ends", [3, 6], null, [2, 6]],
    ["beside it nothing changes", [0, 2], null, [0, 2]],
  ] as const)("%s", (_, [anchor, focus], cameFrom, [a, f]) => {
    expect(settled(units, { anchor, focus }, cameFrom)).toEqual({
      anchor: a,
      focus: f,
    });
  });
});

describe("an edit that cuts a unit", () => {
  /** `was` and `now` with `[units]` and `|` for the caret (twice: what was
   * selected); gives the draft without the rest of the cut units. */
  function edited(was: string, now: string): string {
    const units: { from: number; to: number }[] = [];
    const ends: number[] = [];
    let text = "";
    let open = 0;
    for (const c of was) {
      if (c === "[") open = text.length;
      else if (c === "]") units.push({ from: open, to: text.length });
      else if (c === "|") ends.push(text.length);
      else text += c;
    }
    const caret = now.indexOf("|");
    const after = now.replace("|", "");
    const before = { text, units, start: ends[0], end: ends.at(-1)! };
    const rest = restOfCut(before, after, caret);
    return rest
      ? after.slice(0, rest.from) + rest.insert + after.slice(rest.to)
      : after;
  }

  it.each([
    ["a word before the caret", "a [@Ada Lovelace]| b", "a @Ada | b", "a  b"],
    ["a part of it cut out", "[@Ada] b", "@|a b", " b"],
    ["its start with the text before", "a |[@A|da] b", "|da b", " b"],
    ["two, and what was pasted stays", "[@A|da] [@Be|a]!", "@Ax|a!", "x!"],
  ])("goes as a whole: %s", (_, was, now, result) => {
    expect(edited(was, now)).toBe(result);
  });

  it.each([
    ["the first of two alike", "|[@Ada] |[@Adam]", "|@Adam"],
    ["the second of two alike", "[@Ada] |[@Ada]|", "@Ada |"],
    ["a letter behind it", "[@Ada]x|", "@Ada|"],
    ["its own first letter typed over it", "|[@Ada]|", "@|"],
    ["text typed behind it", "[@Ada]|", "@Adam|"],
    ["another text altogether", "[@Ada]| b", "x|"],
  ])("leaves the others alone: %s", (_, was, now) => {
    expect(edited(was, now)).toBe(now.replace("|", ""));
  });
});
