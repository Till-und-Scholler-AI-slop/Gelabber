// Unread badges as the lists show them (notifyLevel.ts), read from the
// read state.
import {
  badgeOf,
  mentionedServers,
  sumBadges,
  type Badge,
} from "./notifyLevel.ts";
import { useOperatorUnread } from "../operatorMessages/queries.ts";
import { useMuteClock } from "./notificationSettings.ts";
import {
  useReadState,
  useReadingChannel,
  type ReadState,
} from "./readState.ts";

type Rows = readonly ReadState[];
const NO_ROWS: Rows = [];

/** The rows of a snapshot by what a badge asks for. */
type BadgeRows = {
  /** A forum's are its own and those of its followed posts. */
  byChannel: ReadonlyMap<string, Rows>;
  /** `null` for the direct messages. */
  byServer: ReadonlyMap<string | null, Rows>;
};
/** Once per snapshot, which is never changed in place: an account has
 * thousands of rows and a badge on every server and channel. */
const badgeRows = new WeakMap<Rows, BadgeRows>();
function badgeRowsOf(snapshot: Rows): BadgeRows {
  const known = badgeRows.get(snapshot);
  if (known) return known;
  const byChannel = new Map<string, ReadState[]>();
  const byServer = new Map<string | null, ReadState[]>();
  for (const row of snapshot) {
    addTo(byChannel, row.channel_id, row);
    if (row.forum_id !== undefined && row.forum_id !== row.channel_id)
      addTo(byChannel, row.forum_id, row);
    addTo(byServer, row.server_id, row);
  }
  const rows = { byChannel, byServer };
  badgeRows.set(snapshot, rows);
  return rows;
}
function addTo<K>(rows: Map<K, ReadState[]>, key: K, row: ReadState): void {
  const list = rows.get(key);
  if (list) list.push(row);
  else rows.set(key, [row]);
}

export type BadgeScope = {
  /** A forum's adds up its followed posts (GEL-272). */
  channelId?: string;
  serverId?: string;
  /** The servers of a folder on the rail (GEL-192), added up. */
  serverIds?: ReadonlySet<string>;
  dms?: boolean;
  /** Conversations left out of the sum: the DM button skips those the rail
   * shows as avatars (GEL-65). */
  except?: ReadonlySet<string>;
};

/** The badge of one conversation, a whole server or all direct messages
 * (notifyLevel.ts): muted ones and the one being read count for nothing.
 * The operators' unread official messages count as direct messages
 * (GEL-191). */
export function useBadge({
  channelId,
  serverId,
  serverIds,
  dms = false,
  except,
}: BadgeScope): Badge {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  const official = useOperatorUnread();
  const { byChannel, byServer } = badgeRowsOf(data ?? NO_ROWS);
  const rows = channelId
    ? byChannel.get(channelId)
    : dms
      ? byServer.get(null)
      : serverIds
        ? [...serverIds].flatMap((id) => byServer.get(id) ?? NO_ROWS)
        : serverId !== undefined
          ? byServer.get(serverId)
          : undefined;
  const badge = sumBadges(
    (rows ?? NO_ROWS)
      .filter((row) => !except?.has(row.channel_id))
      .map((row) => badgeOf(row, reading, now)),
  );
  return dms && !channelId
    ? { ...badge, count: badge.count + official }
    : badge;
}

/** Every conversation's badge, by channel id; a forum's adds up its followed
 * posts (GEL-272). */
export function useBadges(): ReadonlyMap<string, Badge> {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  const badges = new Map<string, Badge>();
  const add = (id: string, badge: Badge) =>
    badges.set(id, sumBadges([badges.get(id) ?? sumBadges([]), badge]));
  for (const row of data ?? []) {
    const badge = badgeOf(row, reading, now);
    add(row.channel_id, badge);
    if (row.forum_id !== undefined) add(row.forum_id, badge);
  }
  return badges;
}

/** The servers where a mention waits, with their count (notifyLevel.ts
 * `mentionedServers`). */
export function useMentionedServers(): ReadonlyMap<string, number> {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  return mentionedServers(data ?? [], reading, now);
}
