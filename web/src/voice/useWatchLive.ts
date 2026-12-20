// "Zuschauen" beside a person who is live: their row in the channel list and
// their profile (GEL-234).

import { useNavigate } from "@tanstack/react-router";

import { useSession } from "../auth/session.ts";
import type { ServerDetail } from "../servers/types.ts";
import { canJoinVoice } from "./joinChannel.ts";
import { useVoice } from "./session.ts";
import { currentCall, joinToWatch, watchLabel } from "./watchLive.ts";

/** The button's word and what it does: the channel's page, joined to watch.
 * Null without a Live, for the own one, without the right to join, and where
 * the Live plays already. */
export function useWatchLive(
  server: ServerDetail,
  person: { userId: string; channelId: string | null; live: boolean },
): { label: string; watch: () => void } | null {
  const { userId, channelId, live } = person;
  const me = useSession((s) => s.user?.id);
  const call = useVoice(currentCall);
  const watching = useVoice((s) => Boolean(s.sourceSubscriptions[userId]?.s));
  const navigate = useNavigate();
  if (!live || !channelId || userId === me || !canJoinVoice(server))
    return null;
  if (watching && call === `${server.id}/${channelId}`) return null;
  return {
    label: watchLabel(call, server.id, channelId),
    watch: () => {
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: server.id, channelId },
      });
      joinToWatch({
        serverId: server.id,
        channelId,
        channelName:
          server.channels.find((channel) => channel.id === channelId)?.name ??
          null,
        people: [userId],
      });
    },
  };
}
