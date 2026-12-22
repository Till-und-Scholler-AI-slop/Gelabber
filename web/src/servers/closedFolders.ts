// The folders closed on the rail (GEL-192): per account, on this device
// only. The server never learns of it. A folder is open until it is closed.

import { create } from "zustand";
import { persist } from "zustand/middleware";

type Closed = {
  /** Account, the ids of its closed folders. */
  byUser: Record<string, string[]>;
};

const NONE: readonly string[] = [];

export const useClosedFolders = create<Closed>()(
  persist(() => ({ byUser: {} }), {
    name: "gelabber.closed-rail-folders",
    version: 1,
  }),
);

export function closedFolders(
  { byUser }: Closed,
  userId: string,
): readonly string[] {
  return byUser[userId] ?? NONE;
}

/** Closes the folder, or opens it. `existing` are the account's folders:
 * those gone since are forgotten here. */
export function toggleFolder(
  userId: string,
  folderId: string,
  existing: readonly string[],
): void {
  useClosedFolders.setState((state) => {
    const before = closedFolders(state, userId);
    const byUser = { ...state.byUser };
    const after = existing.filter(
      (id) => before.includes(id) !== (id === folderId),
    );
    if (after.length) byUser[userId] = after;
    else delete byUser[userId];
    return { byUser };
  });
}
