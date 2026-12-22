// The welcome text on a server's overview (GEL-156): a member may collapse
// it. That is kept in this browser, per account, and holds until the text
// changes.

import { create } from "zustand";
import { persist } from "zustand/middleware";

import { useUserId } from "../auth/scope.ts";

type CollapsedState = {
  /** By account and server: the `updated_at` of the text collapsed there. */
  byUser: Record<string, Record<string, string>>;
  keep: (userId: string, serverId: string, text: string | null) => void;
};

export const useCollapsedWelcome = create<CollapsedState>()(
  persist(
    (set) => ({
      byUser: {},
      keep: (userId, serverId, text) =>
        set(({ byUser }) => {
          const texts = { ...byUser[userId] };
          if (text === null) delete texts[serverId];
          else texts[serverId] = text;
          return { byUser: { ...byUser, [userId]: texts } };
        }),
    }),
    {
      name: "gelabber.welcome-collapsed",
      partialize: ({ byUser }) => ({ byUser }),
    },
  ),
);

/** Whether the reader collapsed the text of `updatedAt`, and the switch. */
export function useWelcomeCollapsed(
  serverId: string,
  updatedAt: string,
): [collapsed: boolean, toggle: () => void] {
  const userId = useUserId();
  const collapsed = useCollapsedWelcome(
    (s) => s.byUser[userId]?.[serverId] === updatedAt,
  );
  const keep = useCollapsedWelcome((s) => s.keep);
  return [
    collapsed,
    () => keep(userId, serverId, collapsed ? null : updatedAt),
  ];
}
