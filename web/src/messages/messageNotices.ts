// A notice of one message, which an account frame carries: a reaction to it
// (reactionNotices.ts) or its reminder (bookmarks/reminderNotices.ts). It is
// announced with a popup, a system notification and the cue, by this
// device's switches, and opens its conversation at the message.

import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import { filled } from "../api/shapes.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import { personName } from "../components/personName.ts";
import {
  askForVoiceChat,
  useViewedConversation,
} from "../components/voiceChatState.ts";
import { shownPerson } from "../people/displayName.ts";
import { nicknamesOf } from "../people/nicknames.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway } from "../ws/client.ts";
import type { AccountFrame } from "../ws/protocol.ts";
import {
  hidesContent,
  privacyKey,
  titlePart,
  type NotificationPrivacy,
} from "./notificationPrivacy.ts";
import { conversationPath, type DmNoticeSituation } from "./notify.ts";
import { useMessageToasts, type MessageToast } from "./toasts.ts";
import type { MessageAuthor } from "./types.ts";
import {
  channelLabel,
  channelOf,
  eventLooks,
  serverName,
} from "./useMessageToasts.ts";

export type MessageNotice = {
  message: string;
  channel: string;
  /** `null` for a direct message. */
  server: string | null;
  /** Who it is from, for its picture. */
  from: MessageAuthor;
  /** The message as a push shows it, in the account's language. */
  excerpt: string;
  /** When it came, on the server clock. */
  at: string;
};

/** The fields every notice has, or `null` without one of them. */
export function messageNotice(
  frame: Record<string, unknown>,
): MessageNotice | null {
  const { message, channel, server, from, excerpt, at } = frame;
  if (
    !filled(message) ||
    !filled(channel) ||
    !(server === undefined || server === null || filled(server)) ||
    typeof excerpt !== "string" ||
    !filled(at) ||
    Number.isNaN(Date.parse(at)) ||
    from === null ||
    typeof from !== "object"
  )
    return null;
  const { id, name, avatar_url, deleted } = from as Record<string, unknown>;
  if (
    !filled(id) ||
    // The name of a deleted account is empty (GEL-291).
    !(deleted === true ? name === "" : filled(name)) ||
    !(avatar_url === undefined || avatar_url === null || filled(avatar_url))
  )
    return null;
  return {
    message,
    channel,
    server: server ?? null,
    from: {
      id,
      name: String(name),
      avatar_url: avatar_url ?? null,
      ...(deleted === true ? { deleted } : {}),
    },
    excerpt,
    at,
  };
}

/** What the window and the switches say when a notice comes. */
export type NoticeDevice = Omit<DmNoticeSituation, "viewing" | "ageMs"> & {
  /** The conversation this window shows. */
  viewingChannelId: string | undefined;
  /** The server's clock, now. */
  now: number;
};

/** What differs between the notices. A constant: the listener stays. */
export type NoticeKind<N extends MessageNotice> = {
  name: NonNullable<MessageToast["about"]>["kind"];
  /** The notice of this kind a frame carries. */
  of: (frame: AccountFrame) => N | null;
  decide: (
    notice: N,
    device: NoticeDevice,
  ) => { toast: boolean; desktop: boolean; sound: boolean };
  /** The popup's line of who. */
  sentence: (notice: N) => string;
  /** Title and text of the system notification. */
  text: (notice: N, hide: boolean) => { title: string; body: string };
  /** What its system notification replaces, and which one it is. */
  tag: (notice: N) => { channelId: string; messageId: string };
  /** A notification that outlives the page leads to the message too. */
  opensAtMessage?: boolean;
};

/** The popup, the system notification and the cue for one notice. */
function announce<N extends MessageNotice>(
  kind: NoticeKind<N>,
  notice: N,
  context: {
    client: QueryClient;
    stamp: ScopeStamp;
    viewingChannelId: string | undefined;
    open: (voiceChat: boolean) => void;
  },
): void {
  const { client, stamp } = context;
  const settings = useMediaSettings.getState();
  const decision = kind.decide(notice, {
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewingChannelId: context.viewingChannelId,
    doNotDisturb: isDoNotDisturb(),
    now: serverNow(),
    announcedElsewhere: announcedElsewhere(notice.channel) !== null,
  });
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound) cue();
  if (!decision.toast && !decision.desktop) return;
  const dm = notice.server === null;
  // A direct message's topic is its channel (`isDmTopic`).
  const place = { s: notice.server ?? notice.channel, c: notice.channel };
  const { userId, generation } = stamp;
  const where = channelLabel(client, userId, generation, place, dm);
  const server = dm ? undefined : serverName(client, userId, generation, place);
  const voiceChat =
    !dm && channelOf(client, userId, generation, place)?.kind === "voice";
  const picture = shownPerson(
    notice.from,
    nicknamesOf(userId),
    eventLooks(client, userId, generation, place, dm),
  ).avatarUrl;
  if (decision.toast)
    useMessageToasts.getState().push({
      channelId: notice.channel,
      serverId: place.s,
      dm,
      voiceChat,
      channelLabel: server
        ? `${titlePart(where)} · ${titlePart(server)}`
        : titlePart(where),
      author: kind.sentence(notice),
      authorId: notice.from.id,
      authorAvatar: picture,
      preview: notice.excerpt,
      about: {
        kind: kind.name,
        message: notice.message,
        by: personName(notice.from),
      },
    });
  if (!decision.desktop) return;
  const hide = hidesContent(
    client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
  );
  void showMessageNotification(
    {
      ...kind.text(notice, hide),
      ...kind.tag(notice),
      createdAt: notice.at,
      path: conversationPath(
        dm,
        place.s,
        notice.channel,
        voiceChat,
        kind.opensAtMessage ? notice.message : undefined,
      ),
      user: userId,
      icon: picture,
    },
    () => context.open(voiceChat),
  ).then((shown) => {
    // A desktop shows it silently; this window showed it, so it plays the
    // cue, as for a direct message.
    if (shown === "worker" || shown === "page") cue();
  });
}

/** Opens a conversation at one of its messages. */
export function useOpenMessage() {
  const navigate = useNavigate();
  return useCallback(
    (
      at: { channel: string; server: string | null; voiceChat: boolean },
      messageId: string,
    ) => {
      const search = { m: messageId };
      if (at.server === null) {
        void navigate({
          to: "/d/$channelId",
          params: { channelId: at.channel },
          search,
        });
        return;
      }
      if (at.voiceChat) askForVoiceChat(at.channel);
      void navigate({
        to: "/s/$serverId/c/$channelId",
        params: { serverId: at.server, channelId: at.channel },
        search,
      });
    },
    [navigate],
  );
}

/** Announces the notices of one kind; mounted once for each. */
export function useMessageNotices<N extends MessageNotice>(
  kind: NoticeKind<N>,
): void {
  const client = useQueryClient();
  const openMessage = useOpenMessage();
  const userId = useUserId();
  const generation = scopeGeneration();
  // A voice channel whose chat is closed shows no conversation.
  const viewingChannelId = useViewedConversation(
    useParams({ strict: false }).channelId,
  );
  // Asked when a notice comes: moving to another conversation needs no
  // new listener.
  const viewing = useRef(viewingChannelId);
  useLayoutEffect(() => {
    viewing.current = viewingChannelId;
  }, [viewingChannelId]);
  useEffect(() => {
    if (!userId) return;
    const stamp = { userId, generation };
    return getGateway().onAccount((frame) => {
      const notice = stampHolds(stamp) ? kind.of(frame) : null;
      if (!notice) return;
      announce(kind, notice, {
        client,
        stamp,
        viewingChannelId: viewing.current,
        open: (voiceChat) => {
          if (!stampHolds(stamp)) return;
          window.focus();
          openMessage({ ...notice, voiceChat }, notice.message);
        },
      });
    });
  }, [kind, client, userId, generation, openMessage]);
}
