// New requests to join a server, announced to those who answer them
// (GEL-146): the popup, the system notification and the cue. The server
// says it in `w` of a `jq` frame, the first request at once and the ones
// after it together (backend/api/src/directory/requests.rs). A server that
// is muted or at "nothing" announces none; do not disturb holds as for a
// message (messages/notify.ts `dmNoticeDecision`).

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
import { person } from "../friends/notices.ts";
import type { FriendPerson } from "../friends/types.ts";
import { translate } from "../i18n/catalog.ts";
import { discovery } from "../i18n/catalogs/discovery.ts";
import {
  hidesContent,
  privacyKey,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import {
  settingOf,
  settingsKey,
  type NotificationSetting,
} from "../messages/notificationSettings.ts";
import { isMuted } from "../messages/notifyLevel.ts";
import { dmNoticeDecision, joinRequestsPath } from "../messages/notify.ts";
import { useMessageToasts } from "../messages/toasts.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Server } from "../servers/types.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";

export type JoinNotice = {
  serverId: string;
  /** How many requests are new. */
  count: number;
  /** Who asked, when it is one person. */
  user: FriendPerson | null;
};

/** The notice a `jq` frame carries; `null` without one or for a malformed
 * one. */
export function joinNotice(frame: AccountFrame): JoinNotice | null {
  if (frame.op !== "jq" || typeof frame.s !== "string") return null;
  if (frame.w === null || typeof frame.w !== "object") return null;
  const { n, u } = frame.w as Record<string, unknown>;
  if (typeof n !== "number" || n < 1) return null;
  return { serverId: frame.s, count: n, user: person(u) };
}

/** "{name} wants to join", or how many requests are new. */
export function joinNoticeText(notice: JoinNotice): string {
  return notice.user
    ? translate(discovery, "joinNotice.one", { name: notice.user.name })
    : translate(discovery, "joinNotice.many", { count: notice.count });
}

/** The popup, the system notification and the cue for one notice. */
export function announceJoinRequests(
  notice: JoinNotice,
  context: {
    client: QueryClient;
    stamp: ScopeStamp;
    /** The path of the page in front. */
    pathname: string;
    serverNow: number;
    open: (path: string) => void;
  },
): void {
  const { client, stamp } = context;
  const server = client
    .getQueryData<Server[]>(serverKeys.list(stamp.userId, stamp.generation))
    ?.find((entry) => entry.id === notice.serverId);
  if (!server) return;
  const setting = settingOf(
    client.getQueryData<NotificationSetting[]>(settingsKey(stamp)),
    "server",
    server.id,
  );
  if (
    isMuted(setting, context.serverNow) ||
    (setting.level ?? server.default_notify_level) === "none"
  )
    return;
  const path = joinRequestsPath(server.id);
  const settings = useMediaSettings.getState();
  const decision = dmNoticeDecision({
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewing: context.pathname === path.split("#")[0],
    doNotDisturb: isDoNotDisturb(),
    ageMs: 0,
    announcedElsewhere: announcedElsewhere(server.id) !== null,
  });
  const text = joinNoticeText(notice);
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound) cue();
  if (decision.toast)
    useMessageToasts.getState().push({
      channelId: `join-requests:${server.id}`,
      serverId: server.id,
      dm: false,
      channelLabel: server.name,
      author: notice.user?.name ?? server.name,
      authorId: notice.user?.id ?? null,
      authorAvatar: notice.user?.avatar_url ?? null,
      preview: text,
      joinRequests: true,
    });
  if (!decision.desktop) return;
  void showMessageNotification(
    {
      title: text,
      body: hidesContent(
        client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
      )
        ? ""
        : server.name,
      channelId: server.id,
      messageId: crypto.randomUUID(),
      createdAt: new Date(context.serverNow).toISOString(),
      path,
      user: stamp.userId,
      icon: notice.user?.avatar_url ?? null,
    },
    () => context.open(path),
  ).then((shown) => {
    if (shown === "worker" || shown === "page") cue();
  });
}

/** Mounted once in the app shell. */
export function useJoinNoticeBridge(): void {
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
      const notice = joinNotice(frame);
      if (!notice || !stampHolds(stamp)) return;
      announceJoinRequests(notice, {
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
  }, [client, userId, generation, navigate]);
}
