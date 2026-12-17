import { describe, expect, it } from "vitest";

import { unreadEdges, type EdgeRow } from "./unreadEdges.ts";

/** A row of 36 px at `index` in the list. */
const row = (id: string, index: number, mention = false): EdgeRow => ({
  id,
  mention,
  top: index * 36,
  bottom: (index + 1) * 36,
});
// Rows 5 to 9 are in view.
const view = { top: 180, bottom: 360 };

describe("the bars at the channel list's edges", () => {
  it("shows none while every unread row is in view", () => {
    expect(unreadEdges([row("a", 5), row("b", 9, true)], view)).toEqual({
      above: null,
      below: null,
    });
    expect(unreadEdges([], view)).toEqual({ above: null, below: null });
  });

  it("says new messages and leads to the nearest unread row on each side", () => {
    const rows = [row("a", 0), row("b", 3), row("c", 12), row("d", 20)];
    expect(unreadEdges(rows, view)).toEqual({
      above: { kind: "unread", id: "b" },
      below: { kind: "unread", id: "c" },
    });
  });

  it("says new mentions when one lies on that side, and leads to the nearest mention", () => {
    const rows = [
      row("a", 0, true),
      row("b", 1, true),
      row("c", 3),
      row("d", 12),
      row("e", 15, true),
      row("f", 18, true),
    ];
    expect(unreadEdges(rows, view)).toEqual({
      above: { kind: "mention", id: "b" },
      below: { kind: "mention", id: "e" },
    });
  });

  it("counts a row partly in view as in view", () => {
    // Row 4 ends 1 px into the view, row 10 starts 1 px above its end.
    const rows = [
      { ...row("a", 4, true), bottom: 181 },
      { ...row("b", 10, true), top: 359 },
    ];
    expect(unreadEdges(rows, view)).toEqual({ above: null, below: null });
    // Right at the edge they are out of view.
    expect(unreadEdges([row("a", 4), row("b", 10)], view)).toEqual({
      above: { kind: "unread", id: "a" },
      below: { kind: "unread", id: "b" },
    });
  });

  it("shows none before the list is laid out", () => {
    expect(unreadEdges([row("a", 3)], { top: 0, bottom: 0 })).toEqual({
      above: null,
      below: null,
    });
  });
});
