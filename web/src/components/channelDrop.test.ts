import { describe, expect, it } from "vitest";

import { foldRows, personalRows, type ListedRow } from "../servers/rows.ts";
import { listed, serverOf } from "../servers/channelMoves.testing.ts";
import { withMove } from "../servers/channelMoves.ts";
import { withPinMoved } from "../servers/listOptions.ts";
import { dropAt } from "./channelDrop.ts";

/** Rows of ten each, so row n lies from 10n to 10n+10. */
const placed = (rows: readonly ListedRow[]) =>
  rows.map((row, n) => ({ row, start: n * 10, end: n * 10 + 10 }));

/** The line's height and the list after `id` is let go at each of `at`. */
function drops(
  line: string,
  id: string,
  at: number[],
  { folded = [] as string[], pinned = [] as string[] } = {},
) {
  const server = serverOf(line);
  const rows = placed(
    foldRows(personalRows(server, pinned, new Set()), folded, new Set()),
  );
  const kind = server.categories.some((c) => c.id === id)
    ? "category"
    : "channel";
  return at.map((y) => {
    if (pinned.includes(id)) {
      const drop = dropAt(server, rows, { kind: "pin", id }, y);
      if (drop?.move.kind !== "pin") return drop;
      return [drop.top, withPinMoved(pinned, drop.move).join(" ")];
    }
    const drop = dropAt(server, rows, { kind, id }, y, new Set(pinned));
    if (!drop || drop.move.kind === "pin") return drop;
    return [drop.top, listed(withMove(server, drop.move))];
  });
}

describe("dropping a channel", () => {
  it("goes to the nearest gap between two rows", () => {
    // t 0, u 10, X 20, a 30, b 40, Y 50, "Leer" 60
    expect(
      drops("t u | X: a b | Y:", "b", [2, 12, 31, 38, 47, 58, 90]),
    ).toEqual([
      [0, "b t u | X: a | Y:"],
      [10, "t b u | X: a | Y:"],
      [30, "t u | X: b a | Y:"],
      null,
      null,
      [60, "t u | X: a | Y: b"],
      [60, "t u | X: a | Y: b"],
    ]);
  });

  it("keeps a text channel above the voice heading", () => {
    // t 0, u 10, heading 20, v 30, w 40, X 50, a 60
    expect(drops("t u v* w* | X: a", "a", [32, 44])).toEqual([
      [20, "t u a v* w* | X:"],
      null,
    ]);
    expect(drops("t u v* w* | X: a", "w", [5])).toEqual([
      [30, "t u w* v* | X: a"],
    ]);
  });

  it("offers a voice channel the place of a heading that is not there", () => {
    // t 0, X 10, v 20
    expect(drops("t | X: v*", "v", [3])).toEqual([[10, "t v* | X:"]]);
  });

  it("goes among the rooms a voice category shows at its top", () => {
    // t 0, Sprachkanäle 10, v 20, w 30, X 40, x 50
    const line = "t v* | Sprachkanäle: w* | X: x*";
    expect(drops(line, "x", [18, 31, 41])).toEqual([
      [20, "t x* v* | Sprachkanäle: w* | X:"],
      [30, "t v* | Sprachkanäle: x* w* | X:"],
      [40, "t v* | Sprachkanäle: w* x* | X:"],
    ]);
    expect(drops(line, "t", [22, 29])).toEqual([
      [30, "v* | Sprachkanäle: t w* | X: x*"],
      [30, "v* | Sprachkanäle: t w* | X: x*"],
    ]);
  });

  it("goes first into a folded category", () => {
    // t 0, X 10, Y 20, c 30
    expect(drops("t | X: a b | Y: c", "c", [19], { folded: ["X"] })).toEqual([
      [20, "t | X: c a b | Y:"],
    ]);
  });
});

// GEL-182: heading 0, p 10, q 20, divider 30, t 40, X 50, a 60, b 70
describe("with pinned channels", () => {
  const line = "t p | X: a q b";
  const pinned = ["p", "q"];

  it("moves a pinned one among them only, in the user's own order", () => {
    expect(drops(line, "p", [2, 14, 28, 35, 44, 75], { pinned })).toEqual([
      null,
      null,
      [30, "q p"],
      [30, "q p"],
      null,
      null,
    ]);
    expect(drops(line, "q", [4], { pinned })).toEqual([[10, "q p"]]);
  });

  it("moves the others below them, from what the list shows there", () => {
    expect(drops(line, "b", [12, 38, 41, 61, 75], { pinned })).toEqual([
      null,
      null,
      [40, "b t p | X: a q"],
      [60, "t p | X: b a q"],
      null,
    ]);
    expect(drops(line, "t", [69, 79], { pinned })).toEqual([
      [70, "p | X: a t q b"],
      [80, "p | X: a q b t"],
    ]);
  });
});

describe("dropping a category", () => {
  it("goes between two others, never above the channels without one", () => {
    // t 0, X 10, a 20, Y 30, b 40, Z 50, "Leer" 60
    expect(drops("t | X: a | Y: b | Z:", "Z", [0, 28, 49, 90])).toEqual([
      [10, "t | Z: | X: a | Y: b"],
      [30, "t | X: a | Z: | Y: b"],
      null,
      null,
    ]);
    expect(drops("t | X: a | Y: b | Z:", "X", [15, 45, 69])).toEqual([
      null,
      [50, "t | Y: b | X: a | Z:"],
      [70, "t | Y: b | Z: | X: a"],
    ]);
  });
});
