import { api } from "../api/client.ts";
import { count, texts } from "../api/shapes.ts";
import {
  isMessage,
  isPostCard,
  malformed,
  wholePage,
  wholeRows,
} from "../api/wire.ts";
import { dayStart, type Search } from "./searchFilters.ts";
import type { Message, MessagePage } from "./types.ts";
import { postPlaces } from "../forums/api.ts";
import { type PostCard, type PostPlace } from "../forums/types.ts";

export type MessageContext = {
  target_id: string;
  messages: Message[];
  before: string;
  after: string;
};

export function messageContext(
  channelId: string,
  messageId: string,
  signal?: AbortSignal,
) {
  return api<unknown>(`/channels/${channelId}/messages/${messageId}/context`, {
    signal,
  }).then((value): MessageContext => {
    const context = value as Partial<MessageContext> | null;
    if (
      !context ||
      typeof context.target_id !== "string" ||
      typeof context.before !== "string" ||
      typeof context.after !== "string"
    )
      throw malformed("message context", value);
    return {
      ...context,
      messages: wholeRows(context.messages, isMessage, "message"),
    } as MessageContext;
  });
}

/** Where a search looks: one conversation, the posts of a forum (GEL-272), a
 * server's channels the reader sees, or all their DMs (GEL-137). */
export type SearchScope =
  | { in: "channel" | "forum"; channelId: string }
  | { in: "server"; serverId: string }
  | { in: "dms" };

function searchPath(scope: SearchScope): string {
  switch (scope.in) {
    case "channel":
    case "forum":
      return `/channels/${scope.channelId}/messages/search`;
    case "server":
      return `/servers/${scope.serverId}/messages/search`;
    case "dms":
      return "/dms/messages/search";
  }
}

export type SearchOrder = "newest" | "oldest";

export type SearchPage = MessagePage & {
  /** How many messages the search finds, on its first page; past
   * `TOTAL_MAX` it is not counted on. */
  total?: number;
  /** The words of these messages that matched, lower-cased. */
  matched: string[];
  /** On the first page of a server's or a forum's search: the posts whose
   * title matches (GEL-272). */
  posts: PostCard[];
  /** The post a message is in, by its channel. */
  places: Record<string, PostPlace>;
};

export const TOTAL_MAX = 1000;

/** One page of hits; `messages` runs from old to new in either order. `from`
 * is the last hit of the page before. */
export function searchMessages(
  scope: SearchScope,
  search: Search,
  order: SearchOrder,
  from?: Message,
  signal?: AbortSignal,
) {
  const params = new URLSearchParams({ sort: order, limit: "25" });
  if (search.q) params.set("q", search.q);
  if (search.author) params.set("author", search.author);
  if (search.mentions) params.set("mentions", search.mentions);
  if (search.has.length > 0) params.set("has", search.has.join(","));
  if (search.since) params.set("since", dayStart(search.since).toISOString());
  if (search.until) params.set("until", dayStart(search.until).toISOString());
  if (from)
    params.set(
      order === "newest" ? "before" : "after",
      `${from.created_at}|${from.id}`,
    );
  return api<unknown>(`${searchPath(scope)}?${params}`, { signal }).then(
    (value): SearchPage => {
      const { total, matched, posts, places } = value as Partial<SearchPage>;
      return {
        ...wholePage(value),
        total: count(total) ? total : undefined,
        matched: texts(matched) ? matched : [],
        posts: posts === undefined ? [] : wholeRows(posts, isPostCard, "post"),
        places: postPlaces(places),
      };
    },
  );
}
