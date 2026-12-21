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
 * case; an empty query holds everyone. A leading `@` searches usernames
 * only, as the rows write them; the desktop app does the same. */
export function friendsShown(
  friends: readonly Friend[],
  tab: "online" | "all",
  query: string,
): Friend[] {
  const typed = query.trim().toLocaleLowerCase();
  const byUsername = typed.startsWith("@");
  const needle = byUsername ? typed.slice(1) : typed;
  return friends.filter(
    (friend) =>
      (tab === "all" || isOnline(friend)) &&
      ((!byUsername && friend.user.name.toLocaleLowerCase().includes(needle)) ||
        friend.user.username.toLocaleLowerCase().includes(needle)),
  );
}
