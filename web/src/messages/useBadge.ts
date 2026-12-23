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
          ? row.channel_id === channelId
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

/** Every conversation's badge, by channel id. */
export function useBadges(): ReadonlyMap<string, Badge> {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  return new Map(
    (data ?? []).map((row) => [row.channel_id, badgeOf(row, reading, now)]),
  );
}

/** The servers where a mention waits, with their count (notifyLevel.ts
 * `mentionedServers`). */
export function useMentionedServers(): ReadonlyMap<string, number> {
  const reading = useReadingChannel();
  const now = useMuteClock();
  const { data } = useReadState();
  return mentionedServers(data ?? [], reading, now);
}
