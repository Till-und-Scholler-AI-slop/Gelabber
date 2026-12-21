// `/d/friends?tab=…&code=…`: the open tab lives in the address, so a link
// (the empty DM list, "Neue Nachricht") can open "Hinzufügen" (GEL-261),
// and a friend link fills in its code there (GEL-285).

import { parseFriendCode, type FriendCode } from "./code.ts";

export type FriendsTab = "online" | "all" | "pending" | "add";

/** No tab: the page picks "Online" or "Alle" once the list is in. */
export type FriendsSearch = {
  tab?: FriendsTab | undefined;
  /** For the field on "Hinzufügen"; nothing is sent until asked. */
  code?: FriendCode | undefined;
};

const TABS: readonly unknown[] = [
  "online",
  "all",
  "pending",
  "add",
] satisfies FriendsTab[];

export function validateFriendsSearch(
  search: Record<string, unknown>,
): FriendsSearch {
  // The router reads an all-digit value as a number.
  const code =
    typeof search.code === "string" || typeof search.code === "number"
      ? parseFriendCode(String(search.code))
      : null;
  // Set even when unknown: the router keeps the raw value otherwise.
  return {
    tab: TABS.includes(search.tab) ? (search.tab as FriendsTab) : undefined,
    code: code ?? undefined,
  };
}
