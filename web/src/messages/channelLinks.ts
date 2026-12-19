// Linking a channel in a message (GEL-338): the `#…` suggestions. The wire
// and the `#name` a draft shows are in mentions.ts.

import { inOpenFence } from "../components/composerEnter.ts";
import { isPendingId } from "../servers/queries.ts";
import { channelOrder } from "../servers/rows.ts";
import type { ChannelKind, ServerDetail } from "../servers/types.ts";
import { proseSpans } from "./markdown.ts";
import { matching, type LinkedChannel } from "./mentions.ts";
import type { Typed } from "./typed.ts";

export type ChannelOption = LinkedChannel & {
  kind: ChannelKind;
  /** The category's name, which tells two channels of one name apart. */
  category: string | null;
};

/** The channels of `server` the user sees, as the sidebar orders them. */
export function channelOptions(server: ServerDetail): ChannelOption[] {
  const categories = new Map(server.categories.map((c) => [c.id, c.name]));
  return channelOrder(server)
    .filter((channel) => !isPendingId(channel.id))
    .map(({ id, name, kind, category_id }) => ({
      id,
      name,
      kind,
      category: (category_id && categories.get(category_id)) || null,
    }));
}

/** The `#…` being typed at the caret, with a letter in it: neither the mark
 * of a heading nor "#1" opens the list. None in code and after a
 * backslash, where nothing is converted either. */
export function channelAt(text: string, caret: number): Typed | null {
  const match = /(?:^|[\s(])#([^\s#]{1,32})$/u.exec(text.slice(0, caret));
  if (!match || !/\p{L}/u.test(match[1])) return null;
  const start = caret - match[1].length - 1;
  const prose = proseSpans(text).some(
    ([from, to]) => start >= from && start < to,
  );
  if (!prose || inOpenFence(text, caret)) return null;
  return { start, query: match[1] };
}

/** Up to 8 channels: names that start with `query`, then those that
 * contain it. */
export function channelSuggestions(
  query: string,
  channels: readonly ChannelOption[],
): ChannelOption[] {
  return matching(query, channels).slice(0, 8);
}
