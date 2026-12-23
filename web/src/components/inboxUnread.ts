// The inbox's unread tab (GEL-221): the conversations with unread messages,
// grouped by where they are. Apart from the DOM so it can be tested in node.

import type { Conversation } from "../dms/types.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import type { ReadState } from "../messages/readState.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import { channelOrder } from "../servers/rows.ts";
import type { ChannelKind, Server, ServerDetail } from "../servers/types.ts";
import { postName } from "../forums/postName.ts";
import { conversationName, otherMembers } from "../dms/group.ts";
import { holdsPosts } from "../servers/holdsPosts.ts";

export type UnreadEntry = {
  channelId: string;
  name: string;
  /** A forum itself has nothing to read: its followed posts are listed. */
  kind: ChannelKind | "post" | "dm";
  unread: number;
  mentions: number;
  /** A direct message's other person's picture, a group's first other
   *  member's. */
  avatar?: string | null;
  /** A direct message's other person. */
  peerId?: string;
};

/** `server` null: the direct messages. */
export type UnreadGroup = { server: Server | null; entries: UnreadEntry[] };

/**
 * The direct messages first, then the servers in the rail's order, each
 * in the order its list shows. Muted conversations are left out, and so is
 * a conversation whose name is not known yet: a server whose details have
 * not arrived, a direct message the list does not have. `serverId` keeps
 * one server alone.
 */
export function unreadGroups({
  rows,
  servers,
  details,
  dms,
  serverId,
  now,
  viewer,
}: {
  rows: readonly ReadState[];
  /** In the rail's order. */
  servers: readonly Server[];
  details: readonly ServerDetail[];
  dms: readonly Conversation[];
  serverId: string | null;
  /** For mutes that end (notifyLevel.ts `isMuted`). */
  now: number;
  /** The signed-in user: a group without a name is named by its others. */
  viewer: string;
}): UnreadGroup[] {
  const unread = new Map(
    rows
      .filter((row) => row.unread_count > 0 && !isMuted(row, now))
      .map((row) => [row.channel_id, row]),
  );
  const entry = (
    row: ReadState,
    name: string,
    kind: UnreadEntry["kind"],
  ): UnreadEntry => ({
    channelId: row.channel_id,
    name,
    kind,
    unread: row.unread_count,
    mentions: Math.max(0, row.mention_count),
  });
  const groups: UnreadGroup[] = [];
  if (serverId === null) {
    const entries = dms.flatMap((dm) => {
      const row = unread.get(dm.id);
      return row?.server_id === null
        ? [
            {
              ...entry(row, conversationName(dm, viewer), "dm"),
              ...(dm.kind === "dm"
                ? { avatar: dm.peer.avatar_url, peerId: dm.peer.id }
                : {
                    avatar: otherMembers(dm, viewer)[0]?.avatar_url ?? null,
                  }),
            },
          ]
        : [];
    });
    if (entries.length > 0) groups.push({ server: null, entries });
  }
  for (const server of servers) {
    if (serverId !== null && server.id !== serverId) continue;
    const detail = details.find((row) => row.id === server.id);
    const entries = (detail ? channelOrder(detail) : []).flatMap((channel) => {
      if (holdsPosts(channel.kind)) {
        // Someone wrote the titles: they wait for the content notice (GEL-264).
        const hidden = contentNotice(detail!, channel.id) !== null;
        return [...unread.values()]
          .filter((row) => row.forum_id === channel.id)
          .sort((a, b) => (b.latest_order ?? 0) - (a.latest_order ?? 0))
          .map((row) =>
            entry(
              row,
              postName(channel.name, hidden ? "" : (row.title ?? "")),
              "post",
            ),
          );
      }
      const row = unread.get(channel.id);
      return row?.server_id === server.id
        ? [entry(row, channel.name, channel.kind)]
        : [];
    });
    if (entries.length > 0) groups.push({ server, entries });
  }
  return groups;
}

/** The servers with something unread, whose channels the tab must name. */
export function unreadServers(
  rows: readonly ReadState[],
  now: number,
): string[] {
  return [
    ...new Set(
      rows.flatMap((row) =>
        row.server_id !== null && row.unread_count > 0 && !isMuted(row, now)
          ? [row.server_id]
          : [],
      ),
    ),
  ];
}
