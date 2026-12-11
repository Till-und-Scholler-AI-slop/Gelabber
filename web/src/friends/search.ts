// `/d/friends?tab=…`: the open tab lives in the address, so a link (the
// empty DM list, "Neue Nachricht") can open "Hinzufügen" (GEL-261).

export type FriendsTab = "all" | "pending" | "add";

/** "Alle" is the page without a tab in its address. */
export type FriendsSearch = { tab?: Exclude<FriendsTab, "all"> | undefined };

export function validateFriendsSearch(
  search: Record<string, unknown>,
): FriendsSearch {
  // Set even when unknown: the router keeps the raw value otherwise.
  return {
    tab:
      search.tab === "pending" || search.tab === "add" ? search.tab : undefined,
  };
}
