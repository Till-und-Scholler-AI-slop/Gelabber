// Bridge gateway frames into the live stores, plus idle presence + typing.

import { useEffect, useRef } from "react";

import { useSession } from "../auth/session.ts";
import { getGateway } from "./client.ts";
import {
  CLIENT_IDLE_MS,
  PRESENCE_ACTIVITY_EVENTS,
  applyPresence,
  applyPresenceSnap,
  applyTyping,
  createTypingSender,
  pruneTyping,
  TYPING_TTL_MS,
  typingStyleOf,
  resetLiveStores,
} from "./live.ts";
import { createIdlePresence } from "./idlePresence.ts";
import { shareInput } from "./inputShare.ts";
import { useSystemIdle, watchSystemIdle } from "../presence/systemIdle.ts";
import { isInvisible } from "../presence/mode.ts";
import { onStatusRefused } from "../voice/callStatus.ts";
import {
  onLivePreviewFrame,
  renewLivePreviews,
} from "../voice/livePreviews.ts";
import { onSeatRefused } from "../voice/roomSeat.ts";
import {
  applyVoiceSig,
  applyVoiceStatus,
  resetVoiceRoster,
} from "../voice/roster.ts";
import { useSpeakingStore } from "../voice/speaking.ts";
import {
  isAfkChannel,
  knownMembership,
  onServerCacheChange,
} from "../voice/voicePolicy.ts";
import { useVoice } from "../voice/voiceStore.ts";

export function useLiveBridge(): void {
  useEffect(() => {
    const gateway = getGateway();
    const offPresence = gateway.onPresence((frame) => {
      if (frame.snap) {
        applyPresenceSnap(frame.s, frame.snap);
        return;
      }
      if (frame.u && frame.st) {
        applyPresence(frame.s, frame.u, frame.st);
      }
    });
    const offTyping = gateway.onTyping((frame) => {
      applyTyping(
        frame.c,
        frame.u,
        frame.on,
        Date.now(),
        TYPING_TTL_MS,
        typingStyleOf(frame.st),
      );
    });
    const offSig = gateway.onSig((event) => {
      applyVoiceSig(event);
    });
    const offStatus = gateway.onVoiceStatus(applyVoiceStatus);
    const offPreview = gateway.onLivePreview(onLivePreviewFrame);
    const offReady = gateway.onReady(renewLivePreviews);
    const offRefused = gateway.onErr(onStatusRefused);
    const offSeatRefused = gateway.onErr(onSeatRefused);
    const tick = window.setInterval(() => pruneTyping(Date.now()), 400);
    return () => {
      offPresence();
      offTyping();
      offSig();
      offStatus();
      offPreview();
      offReady();
      offRefused();
      offSeatRefused();
      window.clearInterval(tick);
    };
  }, []);
}

/** In a call that keeps its user online without input (#566): not deafened,
 * and not in the server's AFK channel (GEL-198). */
function keepsOnline(): boolean {
  const { status, deafened, serverId, channelId } = useVoice.getState();
  return (
    status === "joined" &&
    !deafened &&
    !isAfkChannel(knownMembership(serverId), channelId)
  );
}

export function useIdlePresence(userId: string | null): void {
  useEffect(() => {
    if (!userId) {
      resetLiveStores();
      resetVoiceRoster();
      return undefined;
    }
    const gateway = getGateway();
    const presence = createIdlePresence((st, active) =>
      gateway.sendPresence(st, active),
    );
    presence.input();
    const followCall = () => presence.setInCall(keepsOnline());
    followCall();
    const offVoice = useVoice.subscribe(followCall);
    const offServers = onServerCacheChange(followCall);
    const offSpeaking = useSpeakingStore.subscribe(({ users }) =>
      presence.setSpeaking(users[userId] === true),
    );
    const offAccount = gateway.onAccount((frame) => {
      if (frame.op === "vr" && frame.r === "afk") presence.movedIdle();
    });
    const share = shareInput(userId, () => presence.otherTabInput());
    const onActivity = () => {
      presence.input();
      share.post();
    };
    for (const type of PRESENCE_ACTIVITY_EVENTS) {
      window.addEventListener(type, onActivity);
    }
    // The system's idle detection, while the user has it turned on.
    let watching: AbortController | null = null;
    const followSystem = (enabled: boolean) => {
      if (enabled === (watching !== null)) return;
      watching?.abort();
      watching = null;
      if (enabled) {
        const current = new AbortController();
        watching = current;
        void watchSystemIdle(
          (state) => presence.setSystem(state),
          current.signal,
        );
      } else {
        presence.setSystem(null);
      }
    };
    followSystem(useSystemIdle.getState().enabled);
    const offSystem = useSystemIdle.subscribe((state) =>
      followSystem(state.enabled),
    );
    return () => {
      offSystem();
      watching?.abort();
      share.close();
      presence.stop();
      offVoice();
      offServers();
      offSpeaking();
      offAccount();
      for (const type of PRESENCE_ACTIVITY_EVENTS) {
        window.removeEventListener(type, onActivity);
      }
    };
  }, [userId]);
}

/**
 * Tell the server while this page is visible and someone uses it: it then
 * holds Web Push back for the account (#243), as the page itself shows or
 * announces what arrives. Visible rather than focused, so a push never
 * reaches a service worker that must stay quiet for a visible window; idle
 * after `CLIENT_IDLE_MS` without input, so a screen nobody sits at does not
 * hold back the phone's pushes.
 */
export function useFocusReport(
  userId: string | null,
  /** The conversation the page shows, said with the focus (GEL-125). */
  channelId: string | null = null,
): void {
  useEffect(() => {
    getGateway().setShowing(userId ? channelId : null);
  }, [userId, channelId]);
  useEffect(() => {
    if (!userId) return undefined;
    const gateway = getGateway();
    let idle = false;
    let idleTimer: ReturnType<typeof setTimeout> | null = null;
    const report = () => gateway.setInFront(!document.hidden && !idle);
    const goIdle = () => {
      idle = true;
      report();
    };
    const onActivity = () => {
      if (idleTimer) window.clearTimeout(idleTimer);
      idleTimer = window.setTimeout(goIdle, CLIENT_IDLE_MS);
      if (idle) {
        idle = false;
        report();
      }
    };
    onActivity();
    report();
    for (const type of PRESENCE_ACTIVITY_EVENTS)
      window.addEventListener(type, onActivity);
    document.addEventListener("visibilitychange", report);
    return () => {
      if (idleTimer) window.clearTimeout(idleTimer);
      for (const type of PRESENCE_ACTIVITY_EVENTS)
        window.removeEventListener(type, onActivity);
      document.removeEventListener("visibilitychange", report);
      gateway.setInFront(false);
    };
  }, [userId]);
}

export function useTypingInput(
  serverId: string,
  channelId: string,
  enabled: boolean,
): {
  onChange: (value: string) => void;
  stop: () => void;
} {
  const me = useSession((s) => s.user?.id);
  const sender = useRef<ReturnType<typeof createTypingSender> | null>(null);
  sender.current ??= createTypingSender((s, c, on) =>
    getGateway().sendTyping(s, c, on),
  );
  const stop = () => sender.current?.stop();

  useEffect(() => () => stop(), [serverId, channelId]);

  return {
    onChange: (value: string) => {
      // Invisible (#590): nobody is to see you type.
      if (!enabled || !me || isInvisible()) return;
      sender.current?.input(serverId, channelId, value);
    },
    stop,
  };
}
