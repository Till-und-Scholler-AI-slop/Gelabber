// What the friend list shows (GEL-285): who is online, and who matches the
// search field.

import type { Friend } from "./types.ts";

/** Online, idle or "Nicht stören"; invisible friends arrive as offline. */
export function isOnline(friend: Friend): boolean {
  return friend.status !== undefined;
}

/** The tab an address without one opens: "Online" while anyone is. */
export function defaultTab(friends: readonly Friend[]): "online" | "all" {
  return friends.some(isOnline) ? "online" : "all";
}

/** The friends a tab lists whose name or username holds `query`, in any
 * case; an empty query holds everyone. */
export function friendsShown(
  friends: readonly Friend[],
  tab: "online" | "all",
  query: string,
): Friend[] {
  const needle = query.trim().replace(/^@/, "").toLocaleLowerCase();
  return friends.filter(
    (friend) =>
      (tab === "all" || isOnline(friend)) &&
      (friend.user.name.toLocaleLowerCase().includes(needle) ||
        friend.user.username.toLocaleLowerCase().includes(needle)),
  );
}
