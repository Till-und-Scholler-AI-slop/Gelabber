// Feeds the gateway's `rg` frames to the rings (ring.ts) and delivers them:
// the notice in the app (components/RingNotices.tsx), the system
// notification, the cue.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { scopeGeneration, stampHolds } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import {
  hidesContent,
  privacyKey,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  closeMessageNotifications,
  oneCue,
  showMessageNotification,
} from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { answerRing } from "../servers/api.ts";
import { ensureServer } from "../servers/queries.ts";
import { getGateway } from "../ws/client.ts";
import { playMessageSound } from "./callSounds.ts";
import { joinCall } from "./joinChannel.ts";
import { createRings, useRings } from "./ring.ts";
import { useVoiceRoster } from "./roster.ts";
import { useMediaSettings } from "./settings.ts";
import { useVoice } from "./voiceStore.ts";

export function useRingNotices(): void {
  const client = useQueryClient();
  const navigate = useNavigate();
  const me = useSession((s) => s.user?.id);

  useEffect(() => {
    if (!me) return undefined;
    const stamp = { userId: me, generation: scopeGeneration() };
    const rings = createRings({
      me,
      server: (serverId) => ensureServer(client, stamp, serverId),
      inside: (serverId, channelId) => {
        const call = useVoice.getState();
        if (call.status === "joined" && call.channelId === channelId)
          return "here";
        const seat = useVoiceRoster.getState().byServer[serverId]?.[me];
        return seat?.channelId === channelId ? "elsewhere" : null;
      },
      device: () => ({
        desktop: useMediaSettings.getState().desktopNotify,
        hidden: document.hidden,
        focused: document.hasFocus(),
        mobile: useInstallation.getState().mobile,
        deafened: useVoice.getState().deafened,
        hideContent: hidesContent(
          client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
        ),
        announcedElsewhere: (channelId) =>
          announcedElsewhere(channelId) !== null,
      }),
      holds: () => stampHolds(stamp),
      notify: showMessageNotification,
      withdraw: closeMessageNotifications,
      sound: () => void oneCue(me, playMessageSound),
      answer: answerRing,
      join: ({ serverId, channelId, channelName }) => {
        window.focus();
        void navigate({
          to: "/s/$serverId/c/$channelId",
          params: { serverId, channelId },
        });
        joinCall({ serverId, channelId, channelName });
      },
    });
    useRings.setState({ answer: rings.answer });
    const offs = [
      getGateway().onAccount((frame) => {
        if (frame.op === "rg") void rings.handle(frame);
      }),
      useVoiceRoster.subscribe(rings.seated),
      useVoice.subscribe(rings.seated),
    ];
    return () => {
      for (const off of offs) off();
      rings.stop();
    };
  }, [client, me, navigate]);
}
