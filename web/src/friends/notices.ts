// A friend or message request that comes in, and one of the account's own
// that is accepted (GEL-242), announced like a direct message: the popup
// with its buttons, the system notification and the cue follow the same
// switches and do not disturb (messages/notify.ts `dmNoticeDecision`). The
// server says it in `n` of the frames `fr` and `mr`, only where a push
// would go; someone the account blocks is never announced.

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
import { blocksAuthor } from "../blocks/queries.ts";
import { translate } from "../i18n/catalog.ts";
import { friends } from "../i18n/catalogs/friends.ts";
import { dmNoticeDecision } from "../messages/notify.ts";
import { useMessageToasts } from "../messages/toasts.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway, type Gateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import type { FriendPerson } from "./types.ts";

/** `incoming`: `user` asked the account. `accepted`: `user` accepted the
 * account's request. */
export type RequestEvent = "incoming" | "accepted";

/** What `n` of an `fr` (`friend`) or `mr` (`message`) frame says. A message
 * request is about its direct message, `channelId`. */
export type RequestNotice =
  | { kind: "friend"; event: RequestEvent; user: FriendPerson }
  | {
      kind: "message";
      event: RequestEvent;
      user: FriendPerson;
      channelId: string;
    };

/** Who a notice's frame names; `null` for anything else. */
export function person(value: unknown): FriendPerson | null {
  if (value === null || typeof value !== "object") return null;
  const { id, name, username, avatar_url } = value as Record<string, unknown>;
  if (typeof id !== "string" || !id || typeof name !== "string") return null;
  if (typeof username !== "string") return null;
  if (avatar_url !== null && avatar_url !== undefined) {
    if (typeof avatar_url !== "string") return null;
    return { id, name, username, avatar_url };
  }
  return { id, name, username, avatar_url: null };
}

/** The notice an `fr` or `mr` frame carries; `null` without one, for
 * another frame, or for one that is malformed. */
export function requestNotice(frame: AccountFrame): RequestNotice | null {
  if (frame.op !== "fr" && frame.op !== "mr") return null;
  const n = frame.n;
  if (n === null || typeof n !== "object") return null;
  const { k, u, c } = n as Record<string, unknown>;
  if (k !== "incoming" && k !== "accepted") return null;
  const user = person(u);
  if (!user) return null;
  if (frame.op === "fr") return { kind: "friend", event: k, user };
  if (typeof c !== "string" || !c) return null;
  return { kind: "message", event: k, user, channelId: c };
}

/** Where "View" leads: the friend list, the message requests, or the
 * accepted direct message. The server's push leads to the same place. */
export function requestPath(notice: RequestNotice): string {
  if (notice.kind === "friend") return "/d/friends";
  return notice.event === "incoming" ? "/d/requests" : `/d/${notice.channelId}`;
}

/** "{name} sent you a friend request" and its kin. */
export function requestText(notice: RequestNotice): string {
  const name = notice.user.name;
  if (notice.kind === "friend")
    return notice.event === "incoming"
      ? translate(friends, "notice.friendIncoming", { name })
      : translate(friends, "notice.friendAccepted", { name });
  return notice.event === "incoming"
    ? translate(friends, "notice.messageIncoming", { name })
    : translate(friends, "notice.messageAccepted", { name });
}

/** The conversation its system notification stands for, as the server's
 * push tags it: the direct message, or for a friend request the account
 * itself. A newer one replaces the older. */
function notificationChannel(notice: RequestNotice, me: string): string {
  return notice.kind === "message" ? notice.channelId : me;
}

/** The popup, the system notification and the cue for one notice. */
export function announceRequest(
  notice: RequestNotice,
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
  if (blocksAuthor(client, stamp.userId, stamp.generation, notice.user.id))
    return;
  const path = requestPath(notice);
  const channelId = notificationChannel(notice, stamp.userId);
  const settings = useMediaSettings.getState();
  const decision = dmNoticeDecision({
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewing: context.pathname === path,
    doNotDisturb: isDoNotDisturb(),
    ageMs: 0,
    announcedElsewhere: announcedElsewhere(channelId) !== null,
  });
  const text = requestText(notice);
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound) cue();
  if (decision.toast)
    useMessageToasts.getState().push({
      channelId: `${notice.kind}-request:${notice.user.id}`,
      serverId: "",
      dm: true,
      channelLabel: translate(
        friends,
        notice.kind === "friend" ? "notice.friend" : "notice.message",
      ),
      author: notice.user.name,
      authorId: notice.user.id,
      authorAvatar: notice.user.avatar_url,
      preview: text,
      request: notice,
    });
  if (!decision.desktop) return;
  void showMessageNotification(
    {
      title: text,
      body: "",
      channelId,
      messageId: crypto.randomUUID(),
      createdAt: new Date(context.serverNow).toISOString(),
      path,
      user: stamp.userId,
      icon: notice.user.avatar_url,
    },
    () => context.open(path),
  ).then((shown) => {
    if (shown === "worker" || shown === "page") cue();
  });
}

/** Hands every notice the gateway's `fr` and `mr` carry to `announce`;
 * frames without one only reload (queries.ts `applyFriendFrame`). */
export function attachRequestNotices(
  gateway: Pick<Gateway, "onAccount">,
  announce: (notice: RequestNotice) => void,
): () => void {
  return gateway.onAccount((frame) => {
    const notice = requestNotice(frame);
    if (notice) announce(notice);
  });
}

/** Mounted once in the app shell. */
export function useRequestNoticeBridge(): void {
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
    return attachRequestNotices(getGateway(), (notice) => {
      if (!stampHolds(stamp)) return;
      announceRequest(notice, {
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
