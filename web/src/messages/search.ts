import { api } from "../api/client.ts";
import { isMessage, malformed, wholePage, wholeRows } from "../api/wire.ts";
import type { Message } from "./types.ts";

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

/** Where a search looks: one conversation, a server's channels the reader
 * sees, or all their DMs (GEL-137). */
export type SearchScope =
  | { in: "channel"; channelId: string }
  | { in: "server"; serverId: string }
  | { in: "dms" };

function searchPath(scope: SearchScope): string {
  switch (scope.in) {
    case "channel":
      return `/channels/${scope.channelId}/messages/search`;
    case "server":
      return `/servers/${scope.serverId}/messages/search`;
    case "dms":
      return "/dms/messages/search";
  }
}

export function searchMessages(
  scope: SearchScope,
  q: string,
  before?: string,
  signal?: AbortSignal,
) {
  const params = new URLSearchParams({ q, limit: "25" });
  if (before) params.set("before", before);
  return api<unknown>(`${searchPath(scope)}?${params}`, { signal }).then(
    wholePage,
  );
}
