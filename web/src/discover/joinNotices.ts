// New requests to join a server, announced to those who answer them
// (GEL-146): the popup, the system notification and the cue. The server
// says it in `w` of a `jq` frame, the first request at once and the ones
// after it together (backend/api/src/directory/requests.rs). A server that
// is muted or at "nothing" announces none; do not disturb holds as for a
// message (messages/notify.ts `dmNoticeDecision`).
//
// And the decline of one's own request (`jd`, GEL-150), which leads to the
// own requests. The account is no member of that server, so only do not
// disturb holds it back.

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
import { formatDate } from "../i18n/format.ts";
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
import {
  dmNoticeDecision,
  joinRequestsPath,
  OWN_REQUESTS_PATH,
} from "../messages/notify.ts";
import { useMessageToasts, type MessageToast } from "../messages/toasts.ts";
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

export type DeclineNotice = {
  serverId: string;
  server: string;
  icon: string | null;
  /** When the account may ask again. */
  retryAt: string;
};

/** The notice of a `jd` frame; `null` for any other or a malformed one. */
export function declineNotice(frame: AccountFrame): DeclineNotice | null {
  if (frame.op !== "jd" || typeof frame.s !== "string") return null;
  const { s, n, i, u } = frame;
  if (typeof n !== "string" || typeof u !== "string") return null;
  if (Number.isNaN(Date.parse(u))) return null;
  return {
    serverId: s,
    server: n,
    icon: typeof i === "string" ? i : null,
    retryAt: u,
  };
}

type Context = {
  client: QueryClient;
  stamp: ScopeStamp;
  /** The path of the page in front. */
  pathname: string;
  serverNow: number;
  open: (path: string) => void;
};

/** The popup, the system notification and the cue for new requests. */
export function announceJoinRequests(
  notice: JoinNotice,
  context: Context,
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
  const text = joinNoticeText(notice);
  present(context, {
    serverId: server.id,
    path: joinRequestsPath(server.id),
    toast: {
      channelId: `join-requests:${server.id}`,
      channelLabel: server.name,
      author: notice.user?.name ?? server.name,
      authorId: notice.user?.id ?? null,
      authorAvatar: notice.user?.avatar_url ?? null,
      preview: text,
      joinRequests: "queue",
    },
    title: text,
    body: server.name,
    icon: notice.user?.avatar_url ?? null,
  });
}

/** The same for the decline of one's own request. */
export function announceDecline(notice: DeclineNotice, context: Context): void {
  const title = translate(discovery, "declineNotice.title");
  const retry = translate(discovery, "actions.declinedUntil", {
    date: formatDate(notice.retryAt),
  });
  present(context, {
    serverId: notice.serverId,
    path: OWN_REQUESTS_PATH,
    toast: {
      channelId: `join-declined:${notice.serverId}`,
      channelLabel: notice.server,
      author: notice.server,
      authorId: notice.serverId,
      authorAvatar: notice.icon,
      preview: `${title}. ${retry}`,
      joinRequests: "own",
    },
    title,
    body: translate(discovery, "declineNotice.body", {
      name: notice.server,
      retry,
    }),
    icon: null,
  });
}

/** Shows a notice where the page and the settings let it show. */
function present(
  { client, stamp, pathname, serverNow, open }: Context,
  notice: {
    serverId: string;
    /** Where it leads. */
    path: string;
    toast: Omit<MessageToast, "id" | "count" | "at" | "serverId" | "dm">;
    title: string;
    /** Left out with the content of notifications hidden. */
    body: string;
    icon: string | null;
  },
): void {
  const { serverId, path } = notice;
  const settings = useMediaSettings.getState();
  const decision = dmNoticeDecision({
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewing: pathname === path.split("#")[0],
    doNotDisturb: isDoNotDisturb(),
    ageMs: 0,
    announcedElsewhere: announcedElsewhere(serverId) !== null,
  });
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound) cue();
  if (decision.toast)
    useMessageToasts.getState().push({ ...notice.toast, serverId, dm: false });
  if (!decision.desktop) return;
  void showMessageNotification(
    {
      title: notice.title,
      body: hidesContent(
        client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
      )
        ? ""
        : notice.body,
      channelId: serverId,
      messageId: crypto.randomUUID(),
      createdAt: new Date(serverNow).toISOString(),
      path,
      user: stamp.userId,
      icon: notice.icon,
    },
    () => open(path),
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
      const requests = joinNotice(frame);
      const decline = declineNotice(frame);
      if (!(requests || decline) || !stampHolds(stamp)) return;
      const context: Context = {
        client,
        stamp,
        pathname: shown.current,
        serverNow: serverNow(),
        open: (path) => {
          if (!stampHolds(stamp)) return;
          window.focus();
          void navigate({ to: path });
        },
      };
      if (requests) announceJoinRequests(requests, context);
      if (decline) announceDecline(decline, context);
    });
  }, [client, userId, generation, navigate]);
}
