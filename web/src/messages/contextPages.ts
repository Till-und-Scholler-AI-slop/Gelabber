// A message in its context, read on in both directions (GEL-314): the
// context answer, then older pages above it and newer pages below, until
// the newest message is there and the view can join the live list.
import { listMessages } from "./api.ts";
import { encodeCursor } from "./pages.ts";
import { PAGE_SIZE } from "./rules.ts";
import { messageContext } from "./search.ts";
import type { Message, MessagePage } from "./types.ts";

/** What a page of the context is read with. */
export type ContextParam =
  { around: string } | { before: string } | { after: string };

export type ContextPage = {
  /** Oldest → newest. */
  messages: Message[];
  /** The page above this one; absent when nothing is older. */
  older?: ContextParam;
  /** The page below this one; absent when the newest message is in it. */
  newer?: ContextParam;
};

/** The context answer holds at most this many rows before the target, and
 * the target with at most this many after it (backend messages/workflows.rs). */
export const CONTEXT_SIDE = 30;

/** The context answer as a page: fewer rows than the server takes on a
 * side means that side is complete. */
export function aroundPage(
  messages: Message[],
  targetId: string,
  before: string,
  after: string,
): ContextPage {
  const at = messages.findIndex((message) => message.id === targetId);
  const above = at < 0 ? 0 : at;
  const fromTarget = at < 0 ? messages.length : messages.length - at;
  return {
    messages,
    older: above >= CONTEXT_SIDE ? { before } : undefined,
    newer: fromTarget > CONTEXT_SIDE ? { after } : undefined,
  };
}

/** An older page as answered for `before`. Each page names the page below
 * it too, so a refetch, which reads on from the oldest page, comes back
 * whole. An empty page reads on at the row it was asked above. */
export function olderPage(page: MessagePage, before: string): ContextPage {
  const first = page.messages[0],
    last = page.messages.at(-1);
  return {
    messages: page.messages,
    older: page.has_more && first ? { before: encodeCursor(first) } : undefined,
    newer: last
      ? { after: encodeCursor(last) }
      : { around: before.slice(before.lastIndexOf("|") + 1) },
  };
}

/** A newer page as answered for `after`. */
export function newerPage(page: MessagePage, after: string): ContextPage {
  const first = page.messages[0],
    last = page.messages.at(-1);
  return {
    messages: page.messages,
    older: { before: first ? encodeCursor(first) : after },
    newer: page.has_more && last ? { after: encodeCursor(last) } : undefined,
  };
}

export async function contextPage(
  channelId: string,
  param: ContextParam,
  signal?: AbortSignal,
): Promise<ContextPage> {
  if ("before" in param)
    return olderPage(
      await listMessages(
        channelId,
        { before: param.before, limit: PAGE_SIZE },
        signal,
      ),
      param.before,
    );
  if ("after" in param)
    return newerPage(
      await listMessages(
        channelId,
        { after: param.after, limit: PAGE_SIZE },
        signal,
      ),
      param.after,
    );
  const context = await messageContext(channelId, param.around, signal);
  return aroundPage(
    context.messages,
    context.target_id,
    context.before,
    context.after,
  );
}

/** The pages' rows in order, each once: an empty older page reads on
 * around a row the next page holds as well. */
export function contextRows(pages: readonly ContextPage[]): Message[] {
  const seen = new Set<string>();
  const rows: Message[] = [];
  for (const page of pages)
    for (const message of page.messages)
      if (!seen.has(message.id)) {
        seen.add(message.id);
        rows.push(message);
      }
  return rows;
}
