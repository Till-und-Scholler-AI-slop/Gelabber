// What the notices of account frames share (requests, events, reactions,
// official messages). Which of them shows where stays with each: their rules
// for do not disturb, hidden content and blocks differ on purpose.

import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useNavigate, useRouterState } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { useInstallation } from "../pwa/install.ts";
import {
  oneCue,
  showMessageNotification,
  type MessageNotification,
} from "../pwa/notifications.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import type { PushKind } from "../voice/settings.ts";
import { useVoice } from "../voice/session.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";

/** The cue of a notice; silent on a phone and while deafened. */
export function noticeCue(userId: string, kind: PushKind | null): void {
  if (useInstallation.getState().mobile || useVoice.getState().deafened) return;
  void oneCue(userId, () => playMessageSound(kind));
}

/** The system notification of a notice. A desktop shows it silently, so the
 * window that showed it plays the cue. */
export function showNoticeNotification(
  notification: MessageNotification,
  open: () => void,
  kind: PushKind | null,
): void {
  void showMessageNotification(notification, open).then((shown) => {
    if (shown === "worker" || shown === "page")
      noticeCue(notification.user, kind);
  });
}

export type NoticeContext = {
  client: QueryClient;
  stamp: ScopeStamp;
  /** The path of the page in front. */
  pathname: string;
  serverNow: number;
  open: (path: string) => void;
};

/** Hands every account frame to `handle` with the page it arrived over.
 * `handle` is a constant: the listener stays. */
export function useNoticeBridge(
  handle: (frame: AccountFrame, context: NoticeContext) => void,
): void {
  const client = useQueryClient();
  const navigate = useNavigate();
  const userId = useUserId();
  const generation = scopeGeneration();
  // Asked when a notice comes: moving to another page needs no new
  // listener.
  const pathname = useRouterState({ select: (s) => s.location.pathname });
  const shown = useRef(pathname);
  useLayoutEffect(() => {
    shown.current = pathname;
  }, [pathname]);
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) => {
      if (!stampHolds(stamp)) return;
      handle(frame, {
        client,
        stamp,
        pathname: shown.current,
        serverNow: serverNow(),
        open: (path) => {
          if (!stampHolds(stamp)) return;
          window.focus();
          void navigate({ to: path });
        },
      });
    });
  }, [handle, client, userId, generation, navigate]);
}
