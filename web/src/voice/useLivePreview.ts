import { useEffect } from "react";

import { useSession } from "../auth/session.ts";
import { contentNotice } from "../servers/contentWarning.ts";
import type { ServerDetail } from "../servers/types.ts";
import { canJoinVoice } from "./joinChannel.ts";
import {
  livePreviewKey,
  showLivePreview,
  useLivePreviews,
} from "./livePreviews.ts";
import { useVoiceRoster } from "./roster.ts";

/**
 * The preview image of a Live the viewer may join, asked for while this is
 * shown: null without one, for the own Live, before a content notice the
 * viewer has not confirmed (GEL-264), and while `person` is null.
 */
export function useLivePreview(
  server: ServerDetail,
  person: { userId: string; channelId: string } | null,
): string | null {
  const me = useSession((s) => s.user?.id);
  const channelId = person?.channelId ?? "";
  const userId = person?.userId ?? "";
  const live = useVoiceRoster((s) =>
    Boolean(s.live[server.id]?.[channelId]?.[userId]),
  );
  const serverId = server.id;
  const shows =
    live &&
    userId !== me &&
    canJoinVoice(server) &&
    contentNotice(server, channelId) === null &&
    server.channels.some((channel) => channel.id === channelId);
  useEffect(
    () =>
      shows ? showLivePreview({ serverId, channelId, userId }) : undefined,
    [shows, serverId, channelId, userId],
  );
  return useLivePreviews((s) =>
    shows ? (s[livePreviewKey({ serverId, channelId, userId })] ?? null) : null,
  );
}
