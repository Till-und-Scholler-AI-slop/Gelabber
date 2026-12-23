// News of an event the account is going to (GEL-280), from an `ev` frame:
// it starts, its start moved, or it was cancelled. A popup, with the way
// into the voice channel at the start, a system notification and the cue,
// by this device's switches. In Do not disturb or with the server muted
// (`q`) only the popup.

import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { serverNow } from "../api/client.ts";
import { filled } from "../api/shapes.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import {
  hidesContent,
  privacyKey,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import { conversationPath, dmNoticeDecision } from "../messages/notify.ts";
import { useMessageToasts } from "../messages/toasts.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { formatSendAt } from "../scheduled/times.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";

const NEWS = ["started", "moved", "cancelled"] as const;
export type EventNews = (typeof NEWS)[number];

export type EventNotice = {
  /** This notice's own: its push has the same tag. */
  id: string;
  news: EventNews;
  event: string;
  serverId: string;
  channelId: string;
  title: string;
  serverName: string;
  /** The voice channel's name. */
  voice: string;
  startsAt: string;
  at: string;
  quiet: boolean;
};

/** The notice of an `ev` frame; `null` for any other or a malformed one. */
export function eventNotice(frame: AccountFrame): EventNotice | null {
  if (frame.op !== "ev" || frame.n === null || typeof frame.n !== "object")
    return null;
  const { id, k, event, server, channel, title, server_name, voice, ...rest } =
    frame.n as Record<string, unknown>;
  const news = NEWS.find((known) => known === k);
  if (
    !news ||
    !filled(id) ||
    !filled(event) ||
    !filled(server) ||
    !filled(channel) ||
    !filled(title) ||
    !filled(server_name) ||
    !filled(voice) ||
    !filled(rest.starts_at) ||
    Number.isNaN(Date.parse(rest.starts_at)) ||
    !filled(rest.at)
  )
    return null;
  return {
    id,
    news,
    event,
    serverId: server,
    channelId: channel,
    title,
    serverName: server_name,
    voice,
    startsAt: rest.starts_at,
    at: rest.at,
    quiet: rest.q === true,
  };
}

/** Title and text, as the push has them (backend/api/src/i18n/push.rs); a
 * page knows the reader's time zone and says the new time. */
export function eventNoticeText(
  { news, title, voice, serverName, startsAt }: EventNotice,
  now: Date,
): { title: string; body: string } {
  return {
    title: translate(notifications, `event.${news}`, { title }),
    body:
      news === "started"
        ? `${voice} · ${serverName}`
        : news === "moved"
          ? translate(notifications, "event.newTime", {
              when: formatSendAt(startsAt, now),
            })
          : serverName,
  };
}

/** Where a tap on it leads: into the voice channel, or to the overview. */
export const eventNoticePath = ({ news, serverId, channelId }: EventNotice) =>
  news === "started"
    ? conversationPath(false, serverId, channelId)
    : `/s/${serverId}`;

function announce(
  notice: EventNotice,
  client: QueryClient,
  stamp: ScopeStamp,
  open: (path: string) => void,
): void {
  const settings = useMediaSettings.getState();
  const now = serverNow();
  const decision = dmNoticeDecision({
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify && !notice.quiet,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewing: false,
    doNotDisturb: false,
    ageMs: now - Date.parse(notice.at),
    announcedElsewhere: announcedElsewhere(notice.channelId) !== null,
  });
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound && !notice.quiet) cue();
  const text = eventNoticeText(notice, new Date(now));
  if (decision.toast)
    useMessageToasts.getState().push({
      channelId: `event:${notice.event}`,
      serverId: notice.serverId,
      dm: false,
      channelLabel: notice.serverName,
      author: notice.serverName,
      authorId: notice.serverId,
      preview:
        notice.news === "moved" ? `${text.title}. ${text.body}` : text.title,
      event: {
        news: notice.news,
        channelId: notice.channelId,
        voice: notice.voice,
      },
    });
  if (!decision.desktop) return;
  const path = eventNoticePath(notice);
  const hide = hidesContent(
    client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
  );
  void showMessageNotification(
    {
      ...(hide
        ? {
            title: translate(notifications, `event.${notice.news}Hidden`),
            body: "",
          }
        : text),
      channelId: notice.id,
      messageId: notice.id,
      createdAt: notice.at,
      path,
      user: stamp.userId,
      icon: null,
    },
    () => open(path),
  ).then((shown) => {
    if (shown === "worker" || shown === "page") cue();
  });
}

/** Mounted once in the app shell. */
export function useEventNoticeBridge(): void {
  const client = useQueryClient();
  const navigate = useNavigate();
  const userId = useUserId();
  const generation = scopeGeneration();
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) => {
      const notice = stampHolds(stamp) ? eventNotice(frame) : null;
      if (!notice) return;
      announce(notice, client, stamp, (path) => {
        if (!stampHolds(stamp)) return;
        window.focus();
        void navigate({ to: path });
      });
    });
  }, [client, userId, generation, navigate]);
}
