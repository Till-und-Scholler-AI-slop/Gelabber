// The order of a server's channels and categories (GEL-174), which who
// manages channels sets for everyone, one move at a time. The channel list
// shows more groups than there are categories (rows.ts), so a move is
// worked out from what the list shows.

import { isPendingId } from "./pendingId.ts";
import { sidebarRows, voiceHeadingCategory } from "./rows.ts";
import type { Channel, ServerDetail } from "./types.ts";

/** Where a channel goes: into a category or none, after a channel there or
 * first. */
export type ChannelPlace = { category: string | null; after: string | null };

export type ListMove =
  | { kind: "channel"; id: string; to: ChannelPlace }
  /** After another category, or first. */
  | { kind: "category"; id: string; after: string | null };

/** Whether the server keeps an order: a v0.30 server does not, and sends no
 * `rail_folder`, which is as old as the order (remove in v0.32). */
export const keepsOrder = (server: ServerDetail) =>
  server.rail_folder !== undefined;

const inGroup = (moved: Channel, category: string | null) => (other: Channel) =>
  other.id !== moved.id &&
  !isPendingId(other.id) &&
  other.category_id === category &&
  // Without a category, voice channels are listed apart from the others.
  (category !== null || (other.kind === "voice") === (moved.kind === "voice"));

const NONE: ReadonlySet<string> = new Set();

/**
 * The gaps of the list that `moved` can go into, from top to bottom, without
 * `moved` itself. A gap is one place, except where the list shows several as
 * one: around the `unseen` channels, which the user pinned or hid (GEL-182),
 * and where the voice channels without a category end in the category that
 * shows them at its top. There it is the last of those and the first of the
 * category's own.
 */
export function gapsFor(
  server: ServerDetail,
  moved: Channel,
  unseen = NONE,
): ChannelPlace[][] {
  const places = (category: string | null): ChannelPlace[][] => {
    const gaps: ChannelPlace[][] = [[{ category, after: null }]];
    for (const { id } of server.channels.filter(inGroup(moved, category))) {
      const place = { category, after: id };
      if (unseen.has(id)) gaps.at(-1)!.push(place);
      else gaps.push([place]);
    }
    return gaps;
  };
  const home =
    moved.kind === "voice"
      ? voiceHeadingCategory(server.categories)?.id
      : undefined;
  const loose = places(null);
  const gaps = home ? [] : loose;
  for (const { id } of server.categories) {
    if (isPendingId(id)) continue;
    const own = places(id);
    if (id === home) {
      const shared = [...loose.pop()!, ...own.shift()!];
      gaps.push(...loose, shared);
    }
    gaps.push(...own);
  }
  return gaps;
}

/** The place in `gap` for a channel of `category` that goes `up` or down the
 * list: in its own group, if that is one of them, and past as few of the
 * unseen channels as it can. */
export function placeIn(
  gap: readonly ChannelPlace[],
  category: string | null,
  up: boolean,
): ChannelPlace {
  const group = gap.some((place) => place.category === category)
    ? category
    : gap.at(-1)!.category;
  const places = gap.filter((place) => place.category === group);
  return places.at(up ? -1 : 0)!;
}

/** The index of the gap `moved` is in now. */
export function ownGap(
  gaps: readonly ChannelPlace[][],
  server: ServerDetail,
  moved: Channel,
): number {
  const at = server.channels.indexOf(moved);
  const before = server.channels
    .slice(0, at)
    .filter(inGroup(moved, moved.category_id));
  const after = before.at(-1)?.id ?? null;
  return gaps.findIndex((gap) =>
    gap.some(
      (place) => place.category === moved.category_id && place.after === after,
    ),
  );
}

/** One place up (-1) or down (1): past the end of its category a channel
 * goes on into the next one. `null` at the end of the list. */
export function stepped(
  server: ServerDetail,
  kind: ListMove["kind"],
  id: string,
  by: 1 | -1,
  unseen = NONE,
): ListMove | null {
  if (isPendingId(id)) return null;
  if (kind === "category") {
    const ids = server.categories
      .map((category) => category.id)
      .filter((other) => !isPendingId(other));
    const at = ids.indexOf(id);
    const to = at + by;
    if (at < 0 || to < 0 || to >= ids.length) return null;
    const rest = ids.filter((other) => other !== id);
    return { kind, id, after: rest[to - 1] ?? null };
  }
  const moved = server.channels.find((channel) => channel.id === id);
  if (!moved) return null;
  const gaps = gapsFor(server, moved, unseen);
  const gap = gaps[ownGap(gaps, server, moved) + by];
  return gap ? { kind, id, to: placeIn(gap, moved.category_id, by < 0) } : null;
}

function insertAfter<T extends { id: string }>(
  rows: readonly T[],
  row: T,
  after: string | null,
  beside: (other: T) => boolean,
): T[] {
  const rest = rows.filter((other) => other.id !== row.id);
  const at =
    after === null
      ? rest.findIndex(beside)
      : rest.findIndex((other) => other.id === after) + 1;
  // First in an empty group, or after one that just went: the end.
  const index = at < 0 || (after !== null && at === 0) ? rest.length : at;
  return [...rest.slice(0, index), row, ...rest.slice(index)];
}

/** `server` with `move` made. */
export function withMove(server: ServerDetail, move: ListMove): ServerDetail {
  if (move.kind === "category") {
    const row = server.categories.find(({ id }) => id === move.id);
    if (!row) return server;
    return {
      ...server,
      categories: insertAfter(server.categories, row, move.after, () => true),
    };
  }
  const row = server.channels.find(({ id }) => id === move.id);
  if (!row) return server;
  const { category, after } = move.to;
  return {
    ...server,
    channels: insertAfter(
      server.channels,
      { ...row, category_id: category },
      after,
      inGroup(row, category),
    ),
  };
}

/** `server` with the channel after every other: last in its group, where the
 * server puts one whose category changed. */
export function withChannelLast(
  server: ServerDetail,
  id: string,
): ServerDetail {
  const row = server.channels.find((channel) => channel.id === id);
  if (!row || !keepsOrder(server)) return server;
  return {
    ...server,
    channels: [...server.channels.filter((other) => other !== row), row],
  };
}

export type Standing = {
  position: number;
  count: number;
  /** The heading it stands under, `null` above the first. */
  heading: string | null;
};

/** Where the list shows the channel or category `id`, not counting the
 * `unseen` channels. */
export function standing(
  server: ServerDetail,
  kind: ListMove["kind"],
  id: string,
  unseen = NONE,
): Standing | null {
  if (kind === "category") {
    const position = server.categories.findIndex((row) => row.id === id) + 1;
    return position
      ? { position, count: server.categories.length, heading: null }
      : null;
  }
  let heading: string | null = null;
  let ids: string[] = [];
  for (const row of sidebarRows(server)) {
    if (row.kind === "channel" && !unseen.has(row.channel.id))
      ids.push(row.channel.id);
    if (row.kind !== "category" && row.kind !== "section") continue;
    if (ids.includes(id)) break;
    heading = row.kind === "category" ? row.category.name : row.label;
    ids = [];
  }
  const position = ids.indexOf(id) + 1;
  return position ? { position, count: ids.length, heading } : null;
}

/** The category whose rows show a channel of `kind` at `place`. */
export function categoryShowing(
  server: ServerDetail,
  kind: Channel["kind"],
  { category }: ChannelPlace,
): string | null {
  if (category !== null || kind !== "voice") return category;
  return voiceHeadingCategory(server.categories)?.id ?? null;
}
