import { describe, expect, it } from "vitest";

import { foldRows, sidebarRows } from "../servers/rows.ts";
import { listed, serverOf } from "../servers/channelMoves.testing.ts";
import { withMove } from "../servers/channelMoves.ts";
import { dropAt } from "./channelDrop.ts";

/** Rows of ten each, so row n lies from 10n to 10n+10. */
const placed = (rows: ReturnType<typeof sidebarRows>) =>
  rows.map((row, n) => ({ row, start: n * 10, end: n * 10 + 10 }));

/** The line's height and the list after `id` is let go at each of `at`. */
function drops(line: string, id: string, at: number[], folded: string[] = []) {
  const server = serverOf(line);
  const rows = placed(foldRows(sidebarRows(server), folded, new Set()));
  const kind = server.categories.some((c) => c.id === id)
    ? "category"
    : "channel";
  return at.map((y) => {
    const drop = dropAt(server, rows, { kind, id }, y);
    return drop && [drop.top, listed(withMove(server, drop.move))];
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
    expect(drops("t | X: a b | Y: c", "c", [19], ["X"])).toEqual([
      [20, "t | X: c a b | Y:"],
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
