// The query keys of what shows a conversation's messages beside its history:
// the searches and the views around one message. A change to a message goes
// to every one of them.

import type { SearchOrder, SearchScope } from "./search.ts";
import type { Search } from "./searchFilters.ts";

type Account = { userId: string; generation: number };

/** In the place of a channel's id: searches across several channels, whose
 * hits can be in any of them. */
const WIDE = "wide";

export function searchKey(
  { userId, generation }: Account,
  scope: SearchScope,
  search: Search,
  order: SearchOrder,
): readonly unknown[] {
  // A forum's hits are in its posts.
  const where =
    scope.in === "channel"
      ? [scope.channelId]
      : scope.in === "forum"
        ? [WIDE, scope.channelId]
        : [WIDE, scope.in === "server" ? scope.serverId : scope.in];
  return [
    "user",
    userId,
    generation,
    "message-search",
    ...where,
    search,
    order,
  ];
}

/** The prefixes of the side views that can show messages of `channelId`, or
 * of any channel. */
export function sideViewKeys(
  { userId, generation }: Account,
  channelId?: string,
): readonly (readonly unknown[])[] {
  const search = ["user", userId, generation, "message-search"];
  const context = ["user", userId, generation, "message-context"];
  return channelId
    ? [
        [...search, channelId],
        [...search, WIDE],
        [...context, channelId],
      ]
    : [search, context];
}
