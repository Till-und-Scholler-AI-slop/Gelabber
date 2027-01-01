// Reads the loaded pages of a history again side by side. The query asks for
// one page after the other, each from the cursor of the page before; on a
// slow link that is one round trip per page, and no older page loads
// meanwhile. The cursors of the loaded pages are known, so their reads start
// at once, and each answer ends where the next loaded page begins.

import { chronological, olderCursor, snapshotStart } from "./pages.ts";
import { LIMIT_MAX, PAGE_SIZE } from "./rules.ts";
import type { MessagePage } from "./types.ts";

/** Reads of one history running at once. */
export const REREADS_AT_ONCE = 5;

type Read = (before: string | undefined, limit: number) => Promise<MessagePage>;

/** `page` down to `cursor`, where the next loaded page begins; null when it
 * ends above it. */
function cutAt(page: MessagePage, cursor: string): MessagePage | null {
  const start = snapshotStart({ ...page, older: cursor })!;
  const oldest = page.messages[0];
  // Everything older is gone.
  if (!page.has_more && (!oldest || chronological(oldest, start) > 0))
    return page;
  if (!oldest || chronological(oldest, start) > 0) return null;
  const messages = page.messages.filter(
    (row) => chronological(row, start) >= 0,
  );
  return {
    ...page,
    messages,
    has_more: page.has_more || messages.length < page.messages.length,
    older: cursor,
  };
}

/** Starts the reads of all `loaded` pages. Answers with the page below a
 * cursor, or undefined where no loaded page begins. */
export function startReread(
  loaded: readonly MessagePage[],
  read: Read,
): (before: string | undefined) => Promise<MessagePage> | undefined {
  const again = async (
    before: string | undefined,
    until: string | undefined,
    limit: number,
  ): Promise<MessagePage> => {
    let page = await read(before, limit);
    if (!until) return page;
    // More was missed than one answer holds: read on, so that the loaded
    // pages stay whole, but no more often than there are pages.
    for (let reads = 1; reads < loaded.length; reads++) {
      const cut = cutAt(page, until);
      if (cut) return cut;
      const next = await read(olderCursor(page), LIMIT_MAX);
      page = { ...next, messages: [...next.messages, ...page.messages] };
    }
    return cutAt(page, until) ?? page;
  };
  const answers: Promise<MessagePage>[] = [];
  const byCursor = new Map<string | undefined, Promise<MessagePage>>();
  let before: string | undefined;
  for (const [index, page] of loaded.entries()) {
    const from = before;
    const until = olderCursor(page);
    // The newest page also takes what was missed.
    const limit =
      index === 0
        ? LIMIT_MAX
        : Math.min(LIMIT_MAX, Math.max(PAGE_SIZE, page.messages.length));
    const free = answers[index - REREADS_AT_ONCE];
    const answer = free
      ? free.then(() => again(from, until, limit))
      : again(from, until, limit);
    // The query reports a failure when it gets to that page.
    answer.catch(() => undefined);
    answers.push(answer);
    byCursor.set(from, answer);
    if (!until) break;
    before = until;
  }
  return (cursor) => byCursor.get(cursor);
}
