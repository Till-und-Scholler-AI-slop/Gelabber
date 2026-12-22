// What a member arranges in a server's channel list for themselves
// (GEL-182): per account and server, on this device only. The server never
// learns of it, and nobody else's list changes.

import { create } from "zustand";
import { persist } from "zustand/middleware";

export type ListOptions = {
  hideMuted: boolean;
  /** Who is in a voice channel shows as avatars, however few they are. */
  avatarsOnly: boolean;
  /** The pinned channels in their own order. One the user no longer sees
   * keeps its place, in case they see it again. */
  pinned: readonly string[];
};

type Stored = {
  /** Account, server. */
  byUser: Record<string, Record<string, ListOptions>>;
};

const DEFAULTS: ListOptions = {
  hideMuted: false,
  avatarsOnly: false,
  pinned: [],
};

export const useStoredListOptions = create<Stored>()(
  persist(() => ({ byUser: {} }), {
    name: "gelabber.channel-list-options",
    version: 1,
  }),
);

export const listOptionsIn = (
  { byUser }: Stored,
  userId: string,
  serverId: string,
): ListOptions => byUser[userId]?.[serverId] ?? DEFAULTS;

export const useListOptions = (userId: string, serverId: string) =>
  useStoredListOptions((s) => listOptionsIn(s, userId, serverId));

export function changeListOptions(
  userId: string,
  serverId: string,
  change: (now: ListOptions) => Partial<ListOptions>,
): void {
  useStoredListOptions.setState((state) => {
    const now = listOptionsIn(state, userId, serverId);
    return {
      byUser: {
        ...state.byUser,
        [userId]: {
          ...state.byUser[userId],
          [serverId]: { ...now, ...change(now) },
        },
      },
    };
  });
}

/** Pins the channel below those pinned already, or unpins it. */
export const togglePin = (userId: string, serverId: string, id: string) =>
  changeListOptions(userId, serverId, ({ pinned }) => ({
    pinned: pinned.includes(id)
      ? pinned.filter((other) => other !== id)
      : [...pinned, id],
  }));

/** A pinned channel's new place: after another one, or first. */
export type PinMove = { kind: "pin"; id: string; after: string | null };

/** One place up (-1) or down (1) among the pins the list shows; `null` at
 * their end. */
export function steppedPin(
  shown: readonly string[],
  id: string,
  by: 1 | -1,
): PinMove | null {
  const at = shown.indexOf(id);
  const to = at + by;
  if (at < 0 || to < 0 || to >= shown.length) return null;
  const rest = shown.filter((other) => other !== id);
  return { kind: "pin", id, after: rest[to - 1] ?? null };
}

export function withPinMoved(
  pinned: readonly string[],
  { id, after }: PinMove,
): string[] {
  const rest = pinned.filter((other) => other !== id);
  // -1, so first, without one before it.
  rest.splice(after === null ? 0 : rest.indexOf(after) + 1, 0, id);
  return rest;
}
