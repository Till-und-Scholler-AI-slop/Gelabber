// Where a dragged channel or category goes when it is let go at a height of
// the channel list (GEL-174).

import {
  categoryShowing,
  gapsFor,
  ownGap,
  placeIn,
  type ChannelPlace,
  type ListMove,
} from "../servers/channelMoves.ts";
import { isPendingId } from "../servers/pendingId.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import type { SidebarRow } from "./voiceRows.ts";

/** A row of the list with the heights it lies between. */
export type PlacedRow = { row: SidebarRow; start: number; end: number };

/** The height of the line that marks the drop, and its move. */
export type ListDrop = { top: number; move: ListMove };

/** The nearest place to `y` for the dragged row; `null` where that is its
 * own. */
export function dropAt(
  server: ServerDetail,
  rows: readonly PlacedRow[],
  dragged: { kind: ListMove["kind"]; id: string },
  y: number,
): ListDrop | null {
  const places =
    dragged.kind === "category"
      ? categoryDrops(server, rows, dragged.id)
      : channelDrops(server, rows, dragged.id);
  let nearest: { distance: number; drop: ListDrop | null } | null = null;
  for (const { from, to, move } of places) {
    const distance = Math.max(from - y, y - to, 0);
    if (!nearest || distance < nearest.distance)
      nearest = { distance, drop: move && { top: from, move } };
  }
  return nearest?.drop ?? null;
}

/** A place in the list; without a move it is the dragged row's own. */
type Place = { from: number; to: number; move: ListMove | null };

function categoryDrops(
  server: ServerDetail,
  rows: readonly PlacedRow[],
  id: string,
): Place[] {
  const ids = server.categories
    .map((category) => category.id)
    .filter((other) => !isPendingId(other));
  const own = ids.indexOf(id);
  const starts = ids.map(
    (other) =>
      rows.find(
        ({ row }) => row.kind === "category" && row.category.id === other,
      )?.start,
  );
  const end = rows.at(-1)?.end ?? 0;
  return [...starts, end].flatMap((from, index): Place[] => {
    // The gaps above and below it are its own.
    if (from === undefined || index === own + 1) return [];
    if (index === own)
      return [{ from, to: starts[own + 1] ?? end, move: null }];
    const after = ids[index - 1] ?? null;
    return [{ from, to: from, move: { kind: "category", id, after } }];
  });
}

function channelDrops(
  server: ServerDetail,
  rows: readonly PlacedRow[],
  id: string,
): Place[] {
  const moved = server.channels.find((channel) => channel.id === id);
  if (!moved) return [];
  const gaps = gapsFor(server, moved);
  const own = ownGap(gaps, server, moved);
  return gaps.flatMap((gap, index): Place[] => {
    if (index === own) {
      const at = rowOf(rows, id);
      return at < 0
        ? []
        : [{ from: rows[at]!.start, to: blockEnd(rows, at), move: null }];
    }
    const tops = gap.map((place) => topOf(server, rows, moved, place));
    const from = tops.find((top) => top !== null);
    if (from === undefined || from === null) return [];
    const to = placeIn(gap, moved.category_id);
    return [{ from, to: from, move: { kind: "channel", id, to } }];
  });
}

const rowOf = (rows: readonly PlacedRow[], channelId: string) =>
  rows.findIndex(
    ({ row }) => row.kind === "channel" && row.channel.id === channelId,
  );

/** The end of the channel at `index` with the people below its name. */
function blockEnd(rows: readonly PlacedRow[], index: number): number {
  let end = rows[index]!.end;
  for (const { row, end: next } of rows.slice(index + 1)) {
    if (
      row.kind !== "participant" &&
      row.kind !== "crowd" &&
      row.kind !== "status"
    )
      break;
    end = next;
  }
  return end;
}

/** The height of `place`, `null` in a folded part of the list. */
function topOf(
  server: ServerDetail,
  rows: readonly PlacedRow[],
  moved: Channel,
  place: ChannelPlace,
): number | null {
  if (place.after !== null) {
    const at = rowOf(rows, place.after);
    return at < 0 ? null : blockEnd(rows, at);
  }
  const category = categoryShowing(server, moved.kind, place);
  if (category === null) {
    if (moved.kind === "text") return 0;
    const heading = rows.find(({ row }) => row.kind === "section");
    if (heading) return heading.end;
    const first = rows.find(({ row }) => row.kind === "category");
    return first ? first.start : (rows.at(-1)?.end ?? 0);
  }
  const at = rows.findIndex(
    ({ row }) => row.kind === "category" && row.category.id === category,
  );
  if (at < 0) return null;
  let end = rows[at]!.end;
  if (moved.kind === "voice") return end;
  // Below the voice channels without a category, if it shows them.
  rows.slice(at + 1).every(({ row }, offset) => {
    if (row.kind === "category") return false;
    if (row.kind === "channel" && row.channel.category_id !== null)
      return false;
    if (row.kind === "channel") end = blockEnd(rows, at + 1 + offset);
    return true;
  });
  return end;
}
