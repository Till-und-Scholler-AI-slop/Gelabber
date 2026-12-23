// "Erste Schritte" (GEL-115): what the owner of a new server may do next.
// Most of it is told by the server itself; that the settings were opened and
// that the list was hidden is kept in this browser, per account.

import { useEffect, useState } from "react";
import { create } from "zustand";
import { persist } from "zustand/middleware";

import { useUserId } from "../auth/scope.ts";
import { peopleCount } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

const SHOWN_MS = 30 * 24 * 60 * 60 * 1000;
/** The API makes a server's first channels within a moment of the server;
 * nobody creates one of their own that fast. */
const FIRST_CHANNELS_MS = 1000;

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

export type FirstStep =
  "invite" | "picture" | "welcome" | "channel" | "settings";

/** Whether the reader owns the server and it is new. */
const offered = (
  server: Pick<ServerDetail, "role" | "created_at">,
  now: number,
): boolean =>
  server.role === "owner" && now - Date.parse(server.created_at) < SHOWN_MS;

/**
 * The steps and whether each is done; `null` for anyone but the owner, once
 * the server is 30 days old, and when the owner hid the list or has done
 * everything on it.
 */
export function firstSteps(
  server: Pick<
    ServerDetail,
    "role" | "created_at" | "members" | "icon_url" | "welcome" | "channels"
  >,
  kept: Kept | undefined,
  now: number,
): { step: FirstStep; done: boolean }[] | null {
  if (kept?.hidden || !offered(server, now)) return null;
  const steps = [
    { step: "invite", done: peopleCount(server) > 1 },
    { step: "picture", done: Boolean(server.icon_url) },
    { step: "welcome", done: Boolean(server.welcome) },
    {
      step: "channel",
      done: server.channels.some(
        (ch) =>
          Date.parse(ch.created_at) - Date.parse(server.created_at) >
          FIRST_CHANNELS_MS,
      ),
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

/** The settings page is open for this server: one step done. */
export function useSettingsOpened(server: ServerDetail): void {
  const userId = useUserId();
  const keep = useKeptSteps((s) => s.keep);
  const [now] = useState(() => Date.now());
  const counts = offered(server, now);
  useEffect(() => {
    if (counts) keep(userId, server.id, { openedSettings: true });
  }, [counts, keep, server.id, userId]);
}
