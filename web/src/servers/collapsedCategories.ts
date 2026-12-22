// The categories folded in the channel list (GEL-171): per account and
// server, on this device only. The server never learns of it.

import { create } from "zustand";
import { persist } from "zustand/middleware";

type Collapsed = {
  /** Account, server, the ids of its folded categories. */
  byUser: Record<string, Record<string, string[]>>;
};

const NONE: readonly string[] = [];

export const useCollapsedCategories = create<Collapsed>()(
  persist(() => ({ byUser: {} }), {
    name: "gelabber.collapsed-categories",
    version: 1,
  }),
);

export function collapsedIn(
  { byUser }: Collapsed,
  userId: string,
  serverId: string,
): readonly string[] {
  return byUser[userId]?.[serverId] ?? NONE;
}

/** Folds the category, or unfolds it. `existing` are the server's
 * categories: those deleted since are forgotten here. */
export function toggleCategory(
  userId: string,
  serverId: string,
  categoryId: string,
  existing: readonly { id: string }[],
): void {
  useCollapsedCategories.setState((state) => {
    const before = collapsedIn(state, userId, serverId);
    const servers = { ...state.byUser[userId] };
    const after = existing
      .map((category) => category.id)
      .filter((id) => before.includes(id) !== (id === categoryId));
    if (after.length) servers[serverId] = after;
    else delete servers[serverId];
    return { byUser: { ...state.byUser, [userId]: servers } };
  });
}
