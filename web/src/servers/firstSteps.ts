// "Erste Schritte" (GEL-115): what the owner of a new server may do next.
// Most of it is told by the server itself; that the settings were opened and
// that the list was hidden is kept in this browser, per account.

import { useState } from "react";
import { create } from "zustand";
import { persist } from "zustand/middleware";

import { useUserId } from "../auth/scope.ts";
import type { ServerDetail } from "./types.ts";

const SHOWN_MS = 30 * 24 * 60 * 60 * 1000;

type Kept = { hidden?: true; openedSettings?: true };

type KeptState = {
  byUser: Record<string, Record<string, Kept>>;
  keep: (userId: string, serverId: string, kept: Kept) => void;
};

export const useKeptSteps = create<KeptState>()(
  persist(
    (set) => ({
      byUser: {},
      keep: (userId, serverId, kept) =>
        set(({ byUser }) => ({
          byUser: {
            ...byUser,
            [userId]: {
              ...byUser[userId],
              [serverId]: { ...byUser[userId]?.[serverId], ...kept },
            },
          },
        })),
    }),
    {
      name: "gelabber.first-steps",
      partialize: ({ byUser }) => ({ byUser }),
    },
  ),
);

export type FirstStep = "invite" | "picture" | "channel" | "settings";

/**
 * The steps and whether each is done; `null` for anyone but the owner, once
 * the server is 30 days old, and when the owner hid the list or has done
 * everything on it.
 */
export function firstSteps(
  server: Pick<
    ServerDetail,
    "role" | "created_at" | "members" | "icon_url" | "channels"
  >,
  kept: Kept | undefined,
  now: number,
): { step: FirstStep; done: boolean }[] | null {
  if (server.role !== "owner" || kept?.hidden) return null;
  if (now - Date.parse(server.created_at) >= SHOWN_MS) return null;
  const steps = [
    { step: "invite", done: server.members.length > 1 },
    { step: "picture", done: Boolean(server.icon_url) },
    {
      step: "channel",
      // The channels a server starts with are as old as the server.
      done: server.channels.some((ch) => ch.created_at !== server.created_at),
    },
    { step: "settings", done: kept?.openedSettings === true },
  ] satisfies { step: FirstStep; done: boolean }[];
  return steps.every(({ done }) => done) ? null : steps;
}

/** The list for the reader of a server's overview. */
export function useFirstSteps(server: ServerDetail) {
  const userId = useUserId();
  const kept = useKeptSteps((s) => s.byUser[userId]?.[server.id]);
  const keep = useKeptSteps((s) => s.keep);
  const [now] = useState(() => Date.now());
  return {
    steps: firstSteps(server, kept, now),
    hidden: kept?.hidden === true,
    hide: () => keep(userId, server.id, { hidden: true }),
  };
}
