// What the friend list shows (GEL-285): who is online, and who matches the
// search field.

import { matchesQuery } from "../people/nameSearch.ts";
import type { Friend } from "./types.ts";

/** Online, idle or "Nicht stören"; invisible friends arrive as offline. */
export function isOnline(friend: Friend): boolean {
  return friend.status !== undefined;
}

/** The friends whose name or username holds `query`, ignoring case and
 * accents; an empty query holds everyone. A leading `@` searches usernames
 * only, as the rows write them, like the desktop app. */
export function friendsMatching(
  friends: readonly Friend[],
  query: string,
): Friend[] {
  const typed = query.trim();
  const byUsername = typed.startsWith("@");
  const needle = byUsername ? typed.slice(1) : typed;
  return friends.filter(
    ({ user }) =>
      (!byUsername && matchesQuery(user.name, needle)) ||
      matchesQuery(user.username, needle),
  );
}
