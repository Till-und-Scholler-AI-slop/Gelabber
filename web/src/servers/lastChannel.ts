// Which channel the user last had open per server, so clicking a server in
// the rail lands where they left off. Persisted per browser and per account.

import { create } from "zustand";
import { persist } from "zustand/middleware";

import type { Channel } from "./types.ts";

type LastChannelState = {
  byUser: Record<string, Record<string, string>>;
  remember: (userId: string, serverId: string, channelId: string) => void;
  forget: (userId: string, serverId: string) => void;
};

export const EMPTY_LAST_CHANNELS: Record<string, string> = {};

export const useLastChannel = create<LastChannelState>()(
  persist(
    (set) => ({
      byUser: {},
      remember: (userId, serverId, channelId) =>
        set((state) => {
          const mine = state.byUser[userId] ?? EMPTY_LAST_CHANNELS;
          if (mine[serverId] === channelId) return state;
          return {
            byUser: {
              ...state.byUser,
              [userId]: { ...mine, [serverId]: channelId },
            },
          };
        }),
      forget: (userId, serverId) =>
        set((state) => {
          const mine = state.byUser[userId];
          if (!mine || !(serverId in mine)) return state;
          const next = { ...mine };
          delete next[serverId];
          return { byUser: { ...state.byUser, [userId]: next } };
        }),
    }),
    {
      name: "gelabber.last-channel",
      version: 1,
      // v0 stored byServer for the whole browser. Drop it rather than hand
      // one account's channel map to the next.
      migrate: () => ({ byUser: {} }),
      partialize: (state) => ({ byUser: state.byUser }),
    },
  ),
);

export function lastChannelsFor(
  byUser: Record<string, Record<string, string>>,
  userId: string | null | undefined,
): Record<string, string> {
  if (!userId) return EMPTY_LAST_CHANNELS;
  return byUser[userId] ?? EMPTY_LAST_CHANNELS;
}

/**
 * The channel a server's rail tile opens, or `undefined` for its overview:
 * the overview greets a first visit and shows who is talking while someone
 * sits in one of its voice rooms; otherwise the user goes back to where
 * they left off.
 */
export function railChannel(
  lastChannelId: string | undefined,
  someoneInVoice: boolean,
): string | undefined {
  return someoneInVoice ? undefined : lastChannelId;
}

/** Where a server's rail tile leads: what its link opens and its tooltip
 * says ("Öffnet #allgemein", GEL-173). */
export type RailTarget =
  | { kind: "overview" }
  /** `name` is `null` until the server's channels are known. */
  | { kind: "channel"; id: string; name: string | null; voice: boolean };

/**
 * [`railChannel`] with the server's `channels`, once they are known: a
 * remembered channel that is gone leads to the overview, where its page
 * would send the user anyway.
 */
export function railTarget(
  lastChannelId: string | undefined,
  someoneInVoice: boolean,
  channels: readonly Pick<Channel, "id" | "name" | "kind">[] | undefined,
): RailTarget {
  const id = railChannel(lastChannelId, someoneInVoice);
  if (!id) return { kind: "overview" };
  if (!channels) return { kind: "channel", id, name: null, voice: false };
  const channel = channels.find((c) => c.id === id);
  if (!channel) return { kind: "overview" };
  return {
    kind: "channel",
    id,
    name: channel.name,
    voice: channel.kind === "voice",
  };
}
