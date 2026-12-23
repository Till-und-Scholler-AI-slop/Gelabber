// Feeds the gateway's `rg` and `cr` frames to the rings (ring.ts) and
// delivers them:
// the notice in the app (components/RingNotices.tsx), the system
// notification, the cue. And its `cs` frames, how the user's own call rings,
// to callRing.ts.

import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { scopeGeneration, stampHolds } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { notifyError } from "../components/toasts.ts";
import { answerCall } from "../dms/api.ts";
import { conversationName } from "../dms/group.ts";
import { ensureDm } from "../dms/queries.ts";
import {
  hidesContent,
  privacyKey,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { nicknamesOf } from "../people/nicknames.ts";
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
import { playMessageSound, unlockCallSounds } from "./callSounds.ts";
import { applyCallStatus, forgetLeftCallRing } from "./callRing.ts";
import { acceptCall, joinCall } from "./joinChannel.ts";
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
      conversation: async (channelId) => {
        const dm = await ensureDm(client, stamp, channelId);
        return {
          kind: dm.kind,
          name: conversationName(dm, me, nicknamesOf(me)),
        };
      },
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
        announcedElsewhere,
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
      accept: ({ serverId, channelId, channelName }, taken) => {
        window.focus();
        // From the press: the browser grants playback for it.
        unlockCallSounds();
        acceptCall({ serverId, channelId, channelName }, () => {
          taken();
          void navigate({ to: "/d/$channelId", params: { channelId } });
        });
      },
      decline: (channelId) => answerCall(channelId, false).catch(notifyError),
    });
    useRings.setState({ answer: rings.answer });
    const offs = [
      getGateway().onAccount((frame) => {
        if (frame.op === "rg") void rings.handle(frame);
        if (frame.op === "cr") void rings.handleCall(frame);
        if (frame.op === "cs") applyCallStatus(frame);
      }),
      useVoiceRoster.subscribe(rings.seated),
      useVoice.subscribe(rings.seated),
      useVoice.subscribe(forgetLeftCallRing),
    ];
    return () => {
      for (const off of offs) off();
      rings.stop();
    };
  }, [client, me, navigate]);
}
