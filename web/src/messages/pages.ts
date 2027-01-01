// Pure helpers for the infinite-query cache: flatten oldest→newest, pick
// the cursor for the next older page, overlay in-flight optimistic rows.

import { replyTo, type Message, type MessagePage } from "./types.ts";
import type { ReadState } from "./readState.ts";

export type MessageChange = {
  id: string;
  message: Message | null;
  /** A create may add a row absent from the snapshot within the loaded range. */
  created: boolean;
  revision?: number;
};

/** Messages' order: by creation time, then by id. Negative when `a` is
 * older. */
export function chronological(
  a: Pick<Message, "id" | "created_at">,
  b: Pick<Message, "id" | "created_at">,
): number {
  return (
    compareTimestamp(a.created_at, b.created_at) || a.id.localeCompare(b.id)
  );
}

function compareTimestamp(a: string, b: string): number {
  const coarse = Date.parse(a) - Date.parse(b);
  if (coarse !== 0) return coarse;
  // Postgres/RFC3339 timestamps retain finer precision than Date.parse.
  const fraction = (value: string) =>
    (value.match(/\.(\d+)(?:Z|[+-]\d{2}:\d{2})$/)?.[1] ?? "").padEnd(9, "0");
  const left = fraction(a),
    right = fraction(b);
  return left === right ? 0 : left > right ? 1 : -1;
}

export function newerMessage(current: Message, incoming: Message): Message {
  const newer = laterMessage(current, incoming);
  return withVotes(newer, newer === current ? incoming : current);
}

/** An event for everyone does not say what the reader chose (GEL-90): the
 *  newest `mine` that is known stays, whichever of the two has it. */
function withVotes(message: Message, other: Message): Message {
  const { poll } = message;
  const mine = other.poll?.mine;
  if (!poll || !mine || votesKnownAt(message) >= votesKnownAt(other))
    return message;
  return { ...message, poll: { ...poll, mine, mine_at: votesKnownAt(other) } };
}

function votesKnownAt({ poll, revision }: Message): number {
  return poll?.mine ? (poll.mine_at ?? revision ?? -1) : -Infinity;
}

function laterMessage(current: Message, incoming: Message): Message {
  if (current.revision !== undefined || incoming.revision !== undefined) {
    const left = current.revision ?? -1,
      right = incoming.revision ?? -1;
    if (left !== right) return left > right ? current : incoming;
  }
  return compareTimestamp(
    current.edited_at ?? current.created_at,
    incoming.edited_at ?? incoming.created_at,
  ) > 0
    ? current
    : incoming;
}

/** Coalesce by immutable id, preserving tombstones and the newest edit. */
export function combineMessageChange(
  previous: MessageChange | undefined,
  next: MessageChange,
): MessageChange {
  if (previous) {
    const left = previous.revision ?? previous.message?.revision;
    // A confirmed HTTP DELETE has no revision body. Its immutable id can
    // still be tombstoned at the highest revision we already observed.
    const right =
      next.revision ??
      next.message?.revision ??
      (next.message === null ? left : undefined);
    if (left !== undefined || right !== undefined) {
      if ((left ?? -1) > (right ?? -1))
        return previous.message && next.message
          ? {
              ...previous,
              message: newerMessage(previous.message, next.message),
            }
          : previous;
      if ((left ?? -1) === (right ?? -1) && previous.message === null)
        return previous;
    }
    // Message ids are immutable; a confirmed delete is never an upsert.
    if (previous.message === null)
      return next.message === null && (right ?? -1) > (left ?? -1)
        ? { ...previous, revision: right }
        : previous;
  }
  return {
    ...next,
    created: next.created || previous?.created === true,
    revision:
      next.revision ??
      next.message?.revision ??
      (next.message === null
        ? (previous?.revision ?? previous?.message?.revision)
        : undefined),
    message:
      previous?.message && next.message
        ? newerMessage(previous.message, next.message)
        : next.message,
  };
}

/** Overlay changes made while REST was reading, retaining pagination metadata. */
export function applyMessageChanges(
  pages: MessagePage[],
  changes: Iterable<MessageChange>,
): MessagePage[] {
  let result = pages;
  for (const change of changes) {
    let found = false;
    // Copy only the page holding the row; a live event touches one row.
    result = result.map((page) => {
      if (!page.messages.some((row) => row.id === change.id)) return page;
      found = true;
      return {
        ...page,
        messages: page.messages.flatMap((row) => {
          if (row.id !== change.id) return [row];
          return change.message ? [newerMessage(row, change.message)] : [];
        }),
      };
    });
    if (!found && change.created && change.message && result[0]) {
      const message = change.message;
      let index = result.findIndex((page) => {
        const start = snapshotStart(page);
        return start && chronological(message, start) >= 0;
      });
      // A delayed create outside the loaded range is fetched by paging. It
      // cannot extend a snapshot's boundary or claim the missing range exists.
      if (index < 0) {
        if (result.at(-1)?.has_more) continue;
        index = result.length - 1;
      }
      result = result.map((page, i) =>
        i === index
          ? {
              ...page,
              messages: [...page.messages, message].sort(chronological),
            }
          : page,
      );
    }
  }
  return result;
}

/** The oldest row a page may hold. */
export function snapshotStart(
  page: MessagePage,
): Pick<Message, "id" | "created_at"> | undefined {
  if (!page.older) return page.messages[0];
  const split = page.older.lastIndexOf("|");
  return {
    created_at: page.older.slice(0, split),
    id: page.older.slice(split + 1),
  };
}

/** Server `before`/`after`: time + id, so a hard delete of that row still pages. */
export function encodeCursor(
  message: Pick<Message, "id" | "created_at">,
): string {
  return `${message.created_at}|${message.id}`;
}

export function stampOlder(page: MessagePage): MessagePage {
  const oldest = page.messages[0];
  if (!oldest) return page;
  return { ...page, older: page.older ?? encodeCursor(oldest) };
}

/** `pages[0]` is the newest batch; later pages are older. Dedupes by id. */
export function flattenPages(pages: MessagePage[]): Message[] {
  const out: Message[] = [];
  const seen = new Set<string>();
  for (let i = pages.length - 1; i >= 0; i--) {
    const page = pages[i];
    if (!page) continue;
    for (const message of page.messages) {
      if (seen.has(message.id)) continue;
      seen.add(message.id);
      out.push(message);
    }
  }
  return out;
}

/** Preserve the snapshot's boundary when live changes add or remove rows. */
export function olderCursor(page: MessagePage): string | undefined {
  if (!page.has_more) return undefined;
  if (page.older) return page.older;
  const oldest = page.messages[0];
  if (oldest) return encodeCursor(oldest);
  return page.older;
}

/**
 * History (oldest → newest) plus pending sends that are not yet in a page.
 * Dedupes by id so a confirmed overlay row and a GET row cannot both show.
 */
export function visibleMessages(
  pages: MessagePage[],
  pending: Message[],
): Message[] {
  const history = flattenPages(pages);
  if (pending.length === 0) return history;
  const seen = new Set(history.map((m) => m.id));
  const extra = pending.filter((m) => !seen.has(m.id));
  return extra.length === 0 ? history : [...history, ...extra];
}

/** Ids the overlay can drop — they already sit in a fetched page. */
export function confirmedPendingIds(
  pages: MessagePage[],
  pending: Message[],
): string[] {
  if (pending.length === 0) return [];
  const seen = new Set(flattenPages(pages).map((m) => m.id));
  return pending.filter((m) => seen.has(m.id)).map((m) => m.id);
}

/** Messages from others below `id`, the newest row when the reader
 *  scrolled away from the end. */
export function arrivedSince(
  items: readonly Pick<Message, "id" | "author">[],
  id: string,
  me: string | undefined,
): number {
  const at = items.findIndex((message) => message.id === id);
  if (at < 0) return 0;
  return items
    .slice(at + 1)
    .filter(
      (message) => message.author.id !== me && !message.id.startsWith("tmp:"),
    ).length;
}

/** Older pages a conversation fetches to open at its first unread row;
 *  past that it opens at the oldest one fetched. */
export const UNREAD_SEEK_PAGES = 10;

/** How many of them may be cancelled on their way (a reconnect reads the
 *  loaded pages again) and asked for again without counting. */
export const UNREAD_SEEK_RETRIES = 3;

export type UnreadAnchor =
  /** Nothing unread follows a loaded row: open at the newest message. */
  | { kind: "end" }
  /** The first unread row. */
  | { kind: "row"; index: number }
  /** The last read message is not loaded yet, and older history exists. */
  | { kind: "older" };

/** The last message read: its id, its time (`read_at`) and its server order
 *  (`read_order`).
 *  Or, for a conversation without a read position since the user joined,
 *  `since`: when they joined (`membership_at`); everything from then on is
 *  unread, as the server counts it (backend/api/src/messages/workflows.rs). */
export type ReadMark =
  { id: string; at?: string | null; order?: number | null } | { since: string };

export const markKey = (mark: ReadMark | null): string | null =>
  mark === null ? null : "id" in mark ? mark.id : mark.since;

/** Where "Neu" goes for this read state: `null` when nothing is unread. */
export function readMarkOf(
  row:
    | Pick<
        ReadState,
        "read_message_id" | "read_order" | "read_at" | "membership_at"
      >
    | undefined,
  unread: number,
): ReadMark | null {
  if (!row || unread <= 0) return null;
  const readBeforeJoining =
    row.read_at !== null &&
    Date.parse(row.read_at) < Date.parse(row.membership_at);
  if (row.read_message_id && !readBeforeJoining)
    return {
      id: row.read_message_id,
      at: row.read_at,
      order: row.read_order,
    };
  return { since: row.membership_at };
}

/** Where a conversation opens when `read` was the last message read. The
 *  read message may have been deleted since: then the first loaded row
 *  after its order is the first unread one. Without a read position, the
 *  first row since joining is. An own message still being sent is not
 *  unread. */
export function unreadAnchor(
  items: readonly Pick<Message, "id" | "created_order" | "created_at">[],
  read: ReadMark | null,
  hasOlder: boolean,
): UnreadAnchor {
  if (!read) return { kind: "end" };
  let index: number;
  if ("since" in read) {
    const since = Date.parse(read.since);
    const after = (message: Pick<Message, "created_at">) =>
      Date.parse(message.created_at) >= since;
    // The oldest loaded row is already past joining: older ones may be too.
    if (hasOlder && (items.length === 0 || after(items[0]!)))
      return { kind: "older" };
    index = items.findIndex(after);
    if (index < 0) return { kind: "end" };
  } else {
    index = items.findIndex((message) => message.id === read.id) + 1;
    if (index === 0) {
      const order = read.order;
      const after = (message: Pick<Message, "created_order">) =>
        order != null &&
        message.created_order !== undefined &&
        message.created_order > order;
      const reached =
        order != null &&
        items.some(
          (message) =>
            message.created_order !== undefined &&
            message.created_order <= order,
        );
      if (!reached && hasOlder) return { kind: "older" };
      index = items.findIndex(after);
      if (index < 0) return { kind: "end" };
    }
  }
  const first = items[index];
  if (!first || first.id.startsWith("tmp:")) return { kind: "end" };
  return { kind: "row", index };
}

/** Same author, same 5-minute window — compact row, no repeated avatar. A
 *  line the server wrote stands alone (GEL-90). */
export function isContinued(
  previous: Message | undefined,
  message: Message,
): boolean {
  if (!previous) return false;
  if (message.system || previous.system) return false;
  // A reply shows whom it answers above its text, a forward where it is
  // from, so each starts a group.
  if (message.reply || message.forward) return false;
  if (previous.author.id !== message.author.id) return false;
  // A webhook's message can go by a name of its own (GEL-337).
  if (message.author.webhook && previous.author.name !== message.author.name)
    return false;
  const delta =
    Date.parse(message.created_at) - Date.parse(previous.created_at);
  return delta >= 0 && delta < 5 * 60 * 1000;
}

/** The original was edited (`original`) or deleted (`null`): update the
 *  preview of every loaded reply to it. Pages without one stay the same
 *  object. */
export function refreshReplies<Page extends { messages: Message[] }>(
  pages: Page[],
  id: string,
  original: Message | null,
): Page[] {
  const preview = original ? replyTo(original) : { id, deleted: true };
  return pages.map((page) =>
    page.messages.some((row) => row.reply?.id === id)
      ? {
          ...page,
          messages: page.messages.map((row) =>
            row.reply?.id === id ? { ...row, reply: preview } : row,
          ),
        }
      : page,
  );
}
