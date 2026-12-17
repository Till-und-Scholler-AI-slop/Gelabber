// Which unread channels lie outside the visible part of the channel list
// (GEL-213): a bar at that edge points at the nearest one. Apart from the
// DOM so it can be tested in node.

/** An unread row of the list, where it lies in the list's scroller. */
export type EdgeRow = {
  id: string;
  mention: boolean;
  top: number;
  bottom: number;
};

/** What a bar at an edge says, and the row it scrolls to. */
export type EdgeHint = { kind: "mention" | "unread"; id: string };

/**
 * The bars for the rows above and below `view`, the visible span. A row
 * counts as out of view only when all of it is; a mention out of view on a
 * side makes that side's bar one for mentions. Each bar leads to the row
 * of its kind closest to the visible span. `rows` are in list order.
 */
export function unreadEdges(
  rows: readonly EdgeRow[],
  view: { top: number; bottom: number },
): { above: EdgeHint | null; below: EdgeHint | null } {
  // Not laid out yet: nothing is known to be out of view.
  if (view.bottom <= view.top) return { above: null, below: null };
  return {
    above: nearest(rows.filter((row) => row.bottom <= view.top).reverse()),
    below: nearest(rows.filter((row) => row.top >= view.bottom)),
  };
}

/** `outward`: the rows of one side, closest to the visible span first. */
function nearest(outward: readonly EdgeRow[]): EdgeHint | null {
  const mention = outward.find((row) => row.mention);
  if (mention) return { kind: "mention", id: mention.id };
  const row = outward[0];
  return row ? { kind: "unread", id: row.id } : null;
}
