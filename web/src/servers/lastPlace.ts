// The server or DM the user was in last, so "/" (app start, PWA start_url,
// desktop window) reopens it instead of always the first server. Persisted
// per browser and per account; the router records it on every navigation.

import { create } from "zustand";
import { persist } from "zustand/middleware";

export type Place = { kind: "server" | "dm"; id: string };

type LastPlaceState = {
  byUser: Record<string, Place>;
  remember: (userId: string, place: Place) => void;
};

export const useLastPlace = create<LastPlaceState>()(
  persist(
    (set, get) => ({
      byUser: {},
      remember: (userId, place) => {
        const current = get().byUser[userId];
        if (current?.kind === place.kind && current.id === place.id) return;
        set((state) => ({ byUser: { ...state.byUser, [userId]: place } }));
      },
    }),
    {
      name: "gelabber.last-place",
      version: 1,
      partialize: (state) => ({ byUser: state.byUser }),
    },
  ),
);

/** The place a workspace path belongs to; `null` for anything else. */
export function placeFromPath(pathname: string): Place | null {
  const server = /^\/s\/([^/]+)(?:\/(?:c\/[^/]+)?)?$/.exec(pathname);
  if (server) return { kind: "server", id: decodeURIComponent(server[1]) };
  const dm = /^\/d\/([^/]+)\/?$/.exec(pathname);
  if (dm) return { kind: "dm", id: decodeURIComponent(dm[1]) };
  return null;
}

/** `settled`: a row that is missing is gone (`listSettled`, saved/copy.ts). */
export type PlaceList = {
  rows: readonly { id: string }[] | undefined;
  settled: boolean;
};

/**
 * Where "/" should go: the remembered place while its server or DM is still
 * listed, otherwise the first server. `undefined` while the lists needed to
 * decide are still loading; `null` when there is nowhere to go.
 */
export function startPlace(
  remembered: Place | undefined,
  servers: PlaceList,
  dms: PlaceList,
): Place | null | undefined {
  if (!servers.rows) return undefined;
  if (remembered) {
    const list = remembered.kind === "server" ? servers : dms;
    if (list.rows?.some((row) => row.id === remembered.id)) return remembered;
    if (!list.settled) return undefined;
  }
  const first = servers.rows[0];
  if (first) return { kind: "server", id: first.id };
  return servers.settled ? null : undefined;
}
