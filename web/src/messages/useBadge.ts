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
import { useReadState, useReadingChannel } from "./readState.ts";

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
  const badge = sumBadges(
    (data ?? [])
      .filter((row) => !except?.has(row.channel_id))
      .filter((row) =>
        channelId
          ? row.channel_id === channelId || row.forum_id === channelId
          : dms
            ? row.server_id === null
            : serverIds
              ? row.server_id !== null && serverIds.has(row.server_id)
              : row.server_id === serverId,
      )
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
