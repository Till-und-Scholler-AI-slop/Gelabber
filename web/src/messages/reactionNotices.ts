// Reactions to the account's own messages (GEL-231). Whether a notice goes
// out is the server's call: the account's choice (in direct messages by
// default, everywhere, or never), blocks, mute and level, and at most one
// per message in ten minutes, counting the others. Its frame `rx` is
// announced here like a direct message (`dmNoticeDecision`): the
// popup, the system notification and the cue follow this device's
// switches, do not disturb, the conversation on screen and the account's
// choice to hide what notifications say.

import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import {
  scopeGeneration,
  stampHolds,
  useUserId,
  type ScopeStamp,
} from "../auth/scope.ts";
import {
  askForVoiceChat,
  useViewedConversation,
} from "../components/voiceChatState.ts";
import { translate } from "../i18n/catalog.ts";
import { notifications } from "../i18n/catalogs/notifications.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { getGateway } from "../ws/client.ts";
import {
  hidesContent,
  privacyKey,
  titlePart,
  type NotificationPrivacy,
} from "./notificationPrivacy.ts";
import {
  dmNoticeDecision,
  conversationPath,
  type DmNoticeSituation,
} from "./notify.ts";
import { useMessageToasts } from "./toasts.ts";
import { channelLabel, channelOf, serverName } from "./useMessageToasts.ts";

/** A frame `rx`. */
export type ReactionNotice = {
  /** The account's message that was reacted to. */
  message: string;
  channel: string;
  /** `null` for a direct message. */
  server: string | null;
  /** The emoji just added. */
  emoji: string;
  /** Who added it. */
  from: { id: string; name: string; avatar_url: string | null };
  /** How many others have a reaction on the message, the account and
   * `from` aside. */
  others: number;
  /** The message as a push shows it, in the account's language. */
  excerpt: string;
  /** When the reaction came, on the server clock. */
  at: string;
};

const filled = (value: unknown): value is string =>
  typeof value === "string" && value.length > 0;

/** The notice an `rx` frame carries, or `null` when it carries none this
 * client can show. */
export function reactionNotice(
  frame: Record<string, unknown>,
): ReactionNotice | null {
  const { message, channel, server, emoji, from, others, excerpt, at } = frame;
  if (
    !filled(message) ||
    !filled(channel) ||
    !(server === undefined || server === null || filled(server)) ||
    !filled(emoji) ||
    typeof excerpt !== "string" ||
    !filled(at) ||
    Number.isNaN(Date.parse(at)) ||
    typeof others !== "number" ||
    !Number.isInteger(others) ||
    others < 0 ||
    from === null ||
    typeof from !== "object"
  )
    return null;
  const { id, name, avatar_url } = from as Record<string, unknown>;
  if (
    !filled(id) ||
    !filled(name) ||
    !(avatar_url === undefined || avatar_url === null || filled(avatar_url))
  )
    return null;
  return {
    message,
    channel,
    server: server ?? null,
    emoji,
    from: { id, name, avatar_url: avatar_url ?? null },
    others,
    excerpt,
    at,
  };
}

/** "Ada and 3 others reacted with 👍 to your message": the title of the
 * system notification, and the popup's line of who. */
export function reactionSentence(
  notice: Pick<ReactionNotice, "from" | "emoji" | "others">,
): string {
  const params = { name: notice.from.name, emoji: notice.emoji };
  return notice.others === 0
    ? translate(notifications, "reaction.sentence", params)
    : translate(notifications, "reaction.sentenceOthers", {
        ...params,
        count: notice.others,
      });
}

/** Title and text of its system notification: the sentence, and the
 * message unless the account hides what notifications say. */
export function reactionNotificationText(
  notice: ReactionNotice,
  hide: boolean,
): { title: string; body: string } {
  return { title: reactionSentence(notice), body: hide ? "" : notice.excerpt };
}

/** What the window and the switches say when a notice comes. */
export type ReactionNoticeDevice = Omit<
  DmNoticeSituation,
  "viewing" | "ageMs"
> & {
  /** The conversation this window shows. */
  viewingChannelId: string | undefined;
  /** The server's clock, now. */
  now: number;
};

/** Whether a notice pops up, shows a system notification and plays the
 * cue. */
export function reactionNoticeDecision(
  notice: ReactionNotice,
  device: ReactionNoticeDevice,
): { toast: boolean; desktop: boolean; sound: boolean } {
  const { viewingChannelId, now, ...situation } = device;
  return dmNoticeDecision({
    ...situation,
    viewing: viewingChannelId === notice.channel,
    ageMs: now - Date.parse(notice.at),
  });
}

/** The popup, the system notification and the cue for one notice. */
function announceReaction(
  notice: ReactionNotice,
  context: {
    client: QueryClient;
    stamp: ScopeStamp;
    viewingChannelId: string | undefined;
    open: (voiceChat: boolean) => void;
  },
): void {
  const { client, stamp } = context;
  const settings = useMediaSettings.getState();
  const decision = reactionNoticeDecision(notice, {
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
  if (decision.toast)
    useMessageToasts.getState().push({
      channelId: notice.channel,
      serverId: place.s,
      dm,
      voiceChat,
      channelLabel: server
        ? `${titlePart(where)} · ${titlePart(server)}`
        : titlePart(where),
      author: reactionSentence(notice),
      authorAvatar: notice.from.avatar_url,
      preview: notice.excerpt,
      reaction: { message: notice.message, by: notice.from.name },
    });
  if (!decision.desktop) return;
  const hide = hidesContent(
    client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
  );
  void showMessageNotification(
    {
      ...reactionNotificationText(notice, hide),
      // One notification per message, apart from those of its
      // conversation's messages; a later notice replaces it.
      channelId: notice.message,
      messageId: `${notice.message}@${notice.at}`,
      createdAt: notice.at,
      path: conversationPath(dm, place.s, notice.channel, voiceChat),
      user: userId,
      icon: notice.from.avatar_url,
    },
    () => context.open(voiceChat),
  ).then((shown) => {
    // A desktop shows it silently; this window showed it, so it plays the
    // cue, as for a direct message.
    if (shown === "worker" || shown === "page") cue();
  });
}

/** Mounted once in the app shell. */
export function useReactionNoticeBridge(): void {
  const client = useQueryClient();
  const navigate = useNavigate();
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
      if (frame.op !== "rx" || !stampHolds(stamp)) return;
      const notice = reactionNotice(frame);
      if (!notice) return;
      const search = { m: notice.message };
      announceReaction(notice, {
        client,
        stamp,
        viewingChannelId: viewing.current,
        open: (voiceChat) => {
          if (!stampHolds(stamp)) return;
          window.focus();
          if (notice.server === null) {
            void navigate({
              to: "/d/$channelId",
              params: { channelId: notice.channel },
              search,
            });
            return;
          }
          if (voiceChat) askForVoiceChat(notice.channel);
          void navigate({
            to: "/s/$serverId/c/$channelId",
            params: { serverId: notice.server, channelId: notice.channel },
            search,
          });
        },
      });
    });
  }, [client, userId, generation, navigate]);
}
