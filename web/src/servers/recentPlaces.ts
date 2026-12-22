// The channels and direct messages opened last, newest first, so the quick
// switcher leads back to them (GEL-196). Persisted per browser and per
// account; the router records them on every navigation. A place that is gone
// stays listed here: whoever reads the list skips what it cannot find.

import { create } from "zustand";
import { persist } from "zustand/middleware";

const KEPT = 20;

export const NO_RECENT_PLACES: readonly string[] = [];

type RecentPlacesState = {
  /** Channel ids by user id. */
  byUser: Record<string, readonly string[]>;
  visit: (userId: string, channelId: string) => void;
};

export const useRecentPlaces = create<RecentPlacesState>()(
  persist(
    (set) => ({
      byUser: {},
      visit: (userId, channelId) =>
        set((state) => {
          const mine = state.byUser[userId] ?? NO_RECENT_PLACES;
          if (mine[0] === channelId) return state;
          const others = mine.filter((id) => id !== channelId);
          return {
            byUser: {
              ...state.byUser,
              [userId]: [channelId, ...others].slice(0, KEPT),
            },
          };
        }),
    }),
    {
      name: "gelabber.recent-places",
      version: 1,
      partialize: (state) => ({ byUser: state.byUser }),
    },
  ),
);

const CONVERSATION = /^\/(?:s\/[^/]+\/c|d)\/([0-9a-f-]{36})\/?$/i;

/** The channel or direct message a path opens; `null` for any other page,
 * a server's overview and `/d/friends` included. */
export function conversationFromPath(pathname: string): string | null {
  return CONVERSATION.exec(pathname)?.[1] ?? null;
}
