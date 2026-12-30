// What the owner of a new server sees on its overview while nobody else is
// there: the way into its first voice channel and the invite link. That they
// hid it is kept in this browser, per account.

import { useState } from "react";
import { create } from "zustand";
import { persist } from "zustand/middleware";

import { useUserId } from "../auth/scope.ts";
import { peopleCount } from "./roles.ts";
import type { ServerDetail } from "./types.ts";

const SHOWN_MS = 30 * 24 * 60 * 60 * 1000;

type Kept = { hidden?: true };

type KeptState = {
  byUser: Record<string, Record<string, Kept>>;
  hide: (userId: string, serverId: string) => void;
};

export const useKeptSteps = create<KeptState>()(
  persist(
    (set) => ({
      byUser: {},
      hide: (userId, serverId) =>
        set(({ byUser }) => ({
          byUser: {
            ...byUser,
            [userId]: { ...byUser[userId], [serverId]: { hidden: true } },
          },
        })),
    }),
    {
      name: "gelabber.first-steps",
      partialize: ({ byUser }) => ({ byUser }),
    },
  ),
);

/** Whether the reader owns the server, it is new and nobody else is there. */
export const offersFirstSteps = (
  server: Pick<ServerDetail, "role" | "created_at" | "members">,
  now: number,
): boolean =>
  server.role === "owner" &&
  now - Date.parse(server.created_at) < SHOWN_MS &&
  peopleCount(server) <= 1;

/** The first steps for the reader of a server's overview. */
export function useFirstSteps(server: ServerDetail) {
  const userId = useUserId();
  const hidden = useKeptSteps(
    (s) => s.byUser[userId]?.[server.id]?.hidden === true,
  );
  const hide = useKeptSteps((s) => s.hide);
  const [now] = useState(() => Date.now());
  return {
    shown: !hidden && offersFirstSteps(server, now),
    hidden,
    hide: () => hide(userId, server.id),
  };
}
