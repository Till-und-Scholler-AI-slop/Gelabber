// `/d/friends?tab=add&code=…`: a link (the empty DM list, "Neue Nachricht")
// can open "Freund hinzufügen" (GEL-261), and a friend link fills in its
// code there (GEL-285).

import { parseFriendCode, type FriendCode } from "./code.ts";

export type FriendsSearch = {
  tab?: "add" | undefined;
  /** For the field of the dialog; nothing is sent until asked. */
  code?: FriendCode | undefined;
};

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
    tab: search.tab === "add" ? "add" : undefined,
    code: code ?? undefined,
  };
}
