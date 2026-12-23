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
import type { PinMove } from "../servers/listOptions.ts";
import { isPendingId } from "../servers/pendingId.ts";
import { pinnedEnd } from "../servers/rows.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import type { SidebarRow } from "./voiceRows.ts";

/** A row of the list with the heights it lies between. */
export type PlacedRow = { row: SidebarRow; start: number; end: number };

/** What can be dragged: a channel or category in the order for everyone, or
 * a pinned channel in the user's own (GEL-182). */
export type Movable = { kind: ListMove["kind"] | PinMove["kind"]; id: string };

/** The height of the line that marks the drop, and its move. */
export type ListDrop = { top: number; move: ListMove | PinMove };

/** The nearest place to `y` for the dragged row; `null` where that is its
 * own. The pinned channels keep to themselves: they go nowhere else, and
 * nothing else goes there. `unseen` are the channels the user pinned or
 * hid. */
export function dropAt(
  server: ServerDetail,
  rows: readonly PlacedRow[],
  dragged: Movable,
  y: number,
  unseen?: ReadonlySet<string>,
): ListDrop | null {
  const end = pinnedEnd(rows.map(({ row }) => row));
  const pinned = rows.slice(0, end);
  const inPinned = end > 0 && y < pinned.at(-1)!.end;
  if (inPinned !== (dragged.kind === "pin")) return null;
  const shared = rows.slice(end);
  const places =
    dragged.kind === "pin"
      ? pinDrops(pinned, dragged.id)
      : dragged.kind === "category"
        ? categoryDrops(server, shared, dragged.id)
        : channelDrops(server, shared, dragged.id, unseen);
  let nearest: { distance: number; drop: ListDrop | null } | null = null;
  for (const { from, to, move } of places) {
    const distance = Math.max(from - y, y - to, 0);
    if (!nearest || distance < nearest.distance)
      nearest = { distance, drop: move && { top: from, move } };
  }
  return nearest?.drop ?? null;
}

/** A place in the list; without a move it is the dragged row's own. */
type Place = { from: number; to: number; move: ListMove | PinMove | null };

/** The gaps between the pinned channels, below their heading. */
function pinDrops(rows: readonly PlacedRow[], id: string): Place[] {
  const blocks = rows.flatMap(({ row, start }, index) =>
    row.kind === "channel"
      ? [{ id: row.channel.id, start, end: blockEnd(rows, index) }]
      : [],
  );
  const own = blocks.findIndex((block) => block.id === id);
  if (own < 0) return [];
  return [null, ...blocks].flatMap((before, index): Place[] => {
    // The gaps above and below it are its own.
    if (index === own + 1) return [];
    if (index === own)
      return [{ from: blocks[own]!.start, to: blocks[own]!.end, move: null }];
    const from = before?.end ?? blocks[0]!.start;
    const after = before?.id ?? null;
    return [{ from, to: from, move: { kind: "pin", id, after } }];
  });
}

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
  unseen: ReadonlySet<string> | undefined,
): Place[] {
  const moved = server.channels.find((channel) => channel.id === id);
  if (!moved) return [];
  const gaps = gapsFor(server, moved, unseen);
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
    const to = placeIn(gap, moved.category_id, index < own);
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
    if (moved.kind !== "voice") return rows[0]?.start ?? 0;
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
