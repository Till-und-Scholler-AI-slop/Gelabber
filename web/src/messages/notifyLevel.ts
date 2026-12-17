// What a conversation's unread state and notification settings (#241, #242)
// mean for its badge, the totals outside the page and its notifications.
// The server sends the effective level and mute with every unread row
// (backend/api/src/messages/workflows.rs); nothing here asks for more.
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { ReadState } from "./readState.ts";

export type NotifyLevel = "all" | "mentions" | "none";
type Row = Pick<
  ReadState,
  | "channel_id"
  | "server_id"
  | "unread_count"
  | "mention_count"
  | "level"
  | "muted"
  | "muted_until"
>;

export function levelOf(row: Pick<Row, "level"> | undefined): NotifyLevel {
  return row?.level === "mentions" || row?.level === "none" ? row.level : "all";
}

/** A mute that holds at `now` (server clock): one with an end that has
 * passed is over without waiting for the next snapshot. */
export function isMuted(
  row: Pick<Row, "muted" | "muted_until"> | undefined,
  now: number,
): boolean {
  if (!row?.muted) return false;
  if (!row.muted_until) return true;
  const until = Date.parse(row.muted_until);
  return Number.isNaN(until) || until > now;
}

export type Badge = {
  /** A number in the accent: mentions, or unread direct messages. */
  count: number;
  /** Unread without a number: a plain dot. */
  dot: boolean;
};

/** What a badge marks (GEL-213): a mention where it has a number (in a
 * direct conversation every message counts), else something unread where
 * it has a dot. */
export function unreadKind({ count, dot }: Badge): "mention" | "unread" | null {
  if (count > 0) return "mention";
  return dot ? "unread" : null;
}

/** What a screen reader hears for a badge: always the word "ungelesen",
 * since the dot or the bold row alone says nothing to it. The native app
 * says the same (desktop/ui/src/screens/shell/common.rs). */
export function unreadLabel({ count, dot }: Badge): string | null {
  if (count > 99) return translate(chat, "unread.notificationsMany");
  if (count > 0) return translate(chat, "unread.notifications", { count });
  return dot ? translate(chat, "unread.messages") : null;
}

/**
 * Discord's rules. In a server channel ordinary unread messages are a dot
 * and only mentions get a number; a direct message counts every message. A
 * mute takes the dot and a DM's plain count away; a mention still counts,
 * in a DM too, unless the level is "nothing". The conversation being read
 * shows nothing. The native app keeps the same rules
 * (desktop/client/src/models.rs `ReadState::badge`).
 */
export function badgeOf(row: Row, reading: string | null, now: number): Badge {
  if (row.channel_id === reading) return { count: 0, dot: false };
  const muted = isMuted(row, now);
  const none = levelOf(row) === "none";
  const unread = Math.max(0, row.unread_count);
  const mentions = none ? 0 : Math.max(0, row.mention_count);
  const dot = !muted && !none && unread > 0;
  if (row.server_id === null)
    return { count: none ? 0 : muted ? mentions : unread, dot };
  return { count: mentions, dot };
}

/** What the conversation adds outside the page (tab title, favicon, the
 * app's badge, the tray): its badge, but a conversation on "Only @mentions"
 * stays bold in its list without a dot out there. */
export function outsideBadgeOf(
  row: Row,
  reading: string | null,
  now: number,
): Badge {
  const badge = badgeOf(row, reading, now);
  return levelOf(row) === "mentions" ? { ...badge, dot: false } : badge;
}

export function sumBadges(badges: Iterable<Badge>): Badge {
  let count = 0;
  let dot = false;
  for (const badge of badges) {
    count += badge.count;
    dot ||= badge.dot;
  }
  return { count, dot };
}

/** The servers whose badge has a number at `now`, with that number: a
 * mention waits there. The rail points at those that scrolled out of view
 * (GEL-173). */
export function mentionedServers(
  rows: readonly Row[],
  reading: string | null,
  now: number,
): Map<string, number> {
  const counts = new Map<string, number>();
  for (const row of rows) {
    if (row.server_id === null) continue;
    const { count } = badgeOf(row, reading, now);
    if (count > 0)
      counts.set(row.server_id, (counts.get(row.server_id) ?? 0) + count);
  }
  return counts;
}

/** Whether a new message of the conversation is announced (toast, system
 * notification, sound, push). A conversation without a row yet notifies. */
export function wantsNotification(
  row: Pick<Row, "level" | "muted" | "muted_until"> | undefined,
  message: { dm: boolean; mentioned: boolean },
  now: number,
): boolean {
  if (isMuted(row, now)) return false;
  const level = levelOf(row);
  if (level === "none") return false;
  if (level === "mentions") return message.dm || message.mentioned;
  return true;
}
