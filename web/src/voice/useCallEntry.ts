// The way into a call from outside its server (GEL-241): the button of a
// row in "Gerade aktiv" and of a profile.

import { useNavigate } from "@tanstack/react-router";

import { useT } from "../i18n/catalog.ts";
import { friends as friendTexts } from "../i18n/catalogs/friends.ts";
import { servers as serverTexts } from "../i18n/catalogs/servers.ts";
import { voice as voiceTexts } from "../i18n/catalogs/voice.ts";
import type { ServerDetail } from "../servers/types.ts";
import { canJoinVoice, joinChannel } from "./joinChannel.ts";
import { useVoice } from "./session.ts";
import { currentCall, joinToWatch, watchLabel } from "./watchLive.ts";

export type CallEntry = {
  /** `own`: the call this device is in. `open`: without the right to join. */
  kind: "own" | "open" | "watch" | "join";
  label: string;
  /** Opens the channel's page, and joins for `watch` and `join`. */
  enter: () => void;
  /** Only opens the channel's page. */
  open: () => void;
};

/** The way into `channel`; `watch` are the people whose Lives to watch. */
export function useCallEntry(
  server: ServerDetail,
  channel: { id: string; name: string },
  watch: string[],
): CallEntry {
  const t = useT(friendTexts);
  const ts = useT(serverTexts);
  const tv = useT(voiceTexts);
  const navigate = useNavigate();
  const call = useVoice(currentCall);
  const open = () =>
    void navigate({
      to: "/s/$serverId/c/$channelId",
      params: { serverId: server.id, channelId: channel.id },
    });
  if (call === `${server.id}/${channel.id}`)
    return { kind: "own", label: t("active.toCall"), enter: open, open };
  if (!canJoinVoice(server))
    return { kind: "open", label: ts("overview.open"), enter: open, open };
  if (watch.length > 0)
    return {
      kind: "watch",
      label: watchLabel(call, server.id, channel.id),
      enter: () => {
        open();
        joinToWatch({
          serverId: server.id,
          channelId: channel.id,
          channelName: channel.name,
          people: watch,
        });
      },
      open,
    };
  return {
    kind: "join",
    label: call === null ? ts("overview.join") : tv("room.switchHere"),
    enter: () => {
      open();
      joinChannel(server, channel);
    },
    open,
  };
}
