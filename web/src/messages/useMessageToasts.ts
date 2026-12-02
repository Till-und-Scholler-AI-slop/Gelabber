import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "@tanstack/react-router";
import { useEffect, useRef } from "react";

import { serverNow } from "../api/client.ts";
import { blocksAuthor, useBlocks } from "../blocks/queries.ts";
import { scopeGeneration, stampHolds } from "../auth/scope.ts";
import { useSession } from "../auth/session.ts";
import { dmKeys } from "../dms/queries.ts";
import type { DirectMessage } from "../dms/types.ts";
import { serverKeys } from "../servers/queries.ts";
import type { Channel, ServerDetail } from "../servers/types.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useVoice } from "../voice/session.ts";
import { useInstallation } from "../pwa/install.ts";
import { getGateway } from "../ws/client.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { ChatEvent } from "../ws/protocol.ts";
import {
  closeMessageNotifications,
  showMessageNotification,
  silenceWhileViewing,
} from "../pwa/notifications.ts";
import {
  conversationPath,
  createNotificationDedupe,
  createNotificationPacing,
  isDmTopic,
  messageNotificationDecision,
  previewText,
} from "./notify.ts";
import {
  mentionsMe,
  readableMentions,
  type MentionMember,
} from "./mentions.ts";
import { plainText } from "./markdown.ts";
import { wantsNotification } from "./notifyLevel.ts";
import {
  messageNotificationText,
  useNotificationPrivacy,
} from "./notificationPrivacy.ts";
import {
  conversationSetting,
  settingsKey,
  useNotificationSettings,
  type NotificationSetting,
} from "./notificationSettings.ts";
import { readKey, type ReadState } from "./readState.ts";
import { useMessageToasts } from "./toasts.ts";
import {
  askForVoiceChat,
  messagePopup,
  showChatPreview,
  useViewedConversation,
  useVoiceChatState,
} from "../components/voiceChatState.ts";
import type { Message } from "./types.ts";
import { isMessage } from "../api/wire.ts";
import { asGif } from "./types.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";

/** The new message of a create event; the message cache reports a malformed
 *  one, and no toast shows for it. */
function asCreated(delta: unknown): Message | null {
  if (!isMessage(delta)) return null;
  return { ...delta, gif: asGif(delta.gif) };
}

/** The server channel of an event, from what is cached. */
function channelOf(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: ChatEvent,
): Channel | undefined {
  return client
    .getQueryData<ServerDetail>(serverKeys.detail(userId, generation, event.s))
    ?.channels.find((row) => row.id === event.c);
}

/** Where a toast says the message landed. */
export function channelLabel(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: ChatEvent,
  dm: boolean,
): string {
  // A DM's author already names the conversation: the place says what it is.
  if (dm) return translate(chat, "toast.directMessage");
  if (!event.c) return translate(chat, "toast.channel");
  const channel = channelOf(client, userId, generation, event);
  if (!channel) return translate(chat, "toast.channel");
  return channel.kind === "voice"
    ? translate(chat, "toast.voiceChat", { voice: channel.name })
    : `#${channel.name}`;
}

/** Names for the mention tokens of a preview, from what is cached. */
function conversationMembers(
  client: ReturnType<typeof useQueryClient>,
  userId: string,
  generation: number,
  event: ChatEvent,
  dm: boolean,
): MentionMember[] {
  const me = useSession.getState().user;
  const own = me ? [{ id: me.id, name: me.name }] : [];
  if (dm) {
    const peer = client
      .getQueryData<DirectMessage[]>(dmKeys.list(userId, generation))
      ?.find((row) => row.id === event.c)?.peer;
    return peer ? [...own, { id: peer.id, name: peer.name }] : own;
  }
  const server = client.getQueryData<ServerDetail>(
    serverKeys.detail(userId, generation, event.s),
  );
  return (server?.members ?? []).map((m) => ({ id: m.user_id, name: m.name }));
}

/** Toast + optional desktop notification for creates in another chat. */
export function useMessageToastsBridge(): void {
  const client = useQueryClient();
  // Keeps the settings cached for a channel without an unread row yet.
  useNotificationSettings();
  // Whether notifications show the message at all (#268).
  useNotificationPrivacy();
  // Keeps the block list cached: blocked authors raise nothing (#565).
  useBlocks();
  const navigate = useNavigate();
  const me = useSession((s) => s.user?.id);
  // A voice channel whose chat is closed shows no conversation: its
  // messages are announced like those of any other channel (GEL-211).
  const viewingChannelId = useViewedConversation(
    useParams({ strict: false }).channelId,
  );
  // An account takes its notifications with it. A window that only just
  // learns who is signed in closes nothing: they belong to all windows.
  useEffect(() => {
    if (me) return () => void closeMessageNotifications({ user: me });
  }, [me]);
  useEffect(() => {
    if (me && viewingChannelId)
      return silenceWhileViewing(me, viewingChannelId);
  }, [me, viewingChannelId]);
  const deliveries = useRef<{
    userId: string | undefined;
    generation: number;
    first: ReturnType<typeof createNotificationDedupe>;
    pacing: ReturnType<typeof createNotificationPacing>;
    /** One sound for a burst across conversations. */
    sound: ReturnType<typeof createNotificationPacing>;
  } | null>(null);

  useEffect(() => {
    const userId = me;
    const generation = scopeGeneration();
    if (
      deliveries.current?.userId !== userId ||
      deliveries.current?.generation !== generation
    ) {
      deliveries.current = {
        userId,
        generation,
        first: createNotificationDedupe(),
        pacing: createNotificationPacing(),
        sound: createNotificationPacing(),
      };
    }
    const firstDelivery = deliveries.current.first;
    return getGateway().onEvent((event) => {
      if (!userId || !stampHolds({ userId, generation })) return;
      if (event.t !== "c" || !event.c) return;
      const message = asCreated(event.d);
      if (!message) return;
      if (!firstDelivery(event.c, message.id)) return;
      const settings = useMediaSettings.getState();
      const focused = typeof document === "undefined" || document.hasFocus();
      const hidden = typeof document !== "undefined" && document.hidden;
      const own = message.author.id === userId;
      // Someone blocked raises nothing, not even a mention (#565).
      if (!own && blocksAuthor(client, userId, generation, message.author.id))
        return;
      const dm = isDmTopic(event.s, event.c);
      const mentioned = !own && mentionsMe(message, userId);
      // Level and mute of the conversation (#242), from the unread rows.
      // A conversation too new for a row yet follows its own setting and
      // its server's, as the row would (#276).
      const row =
        client
          .getQueryData<ReadState[]>(readKey({ userId, generation }))
          ?.find((current) => current.channel_id === event.c) ??
        conversationSetting(
          client.getQueryData<NotificationSetting[]>(
            settingsKey({ userId, generation }),
          ),
          event.c,
          dm ? null : event.s,
          serverNow(),
        );
      if (!wantsNotification(row, { dm, mentioned }, serverNow())) return;
      // On the page of this voice channel, with its chat closed: the
      // popup is the preview over the stage, with a switch of its own.
      const popup = messagePopup(
        useVoiceChatState.getState().page,
        event.c,
        settings,
      );
      const voiceChat =
        !dm && channelOf(client, userId, generation, event)?.kind === "voice";
      const decision = messageNotificationDecision({
        toastEnabled: popup.enabled,
        desktopEnabled: settings.desktopNotify,
        hidden,
        focused,
        type: event.t,
        own,
        channelId: event.c,
        viewingChannelId,
        // Replays older than the live delivery window do not generate a
        // burst. Measured on the server clock: a fast local clock must not
        // suppress every live notification.
        ageMs: serverNow() - Date.parse(message.created_at),
        doNotDisturb: isDoNotDisturb(),
      });
      if (!decision.toast && !decision.desktop) return;
      const label = channelLabel(client, userId, generation, event, dm);
      const preview = previewText(
        readableMentions(
          plainText(message.content),
          conversationMembers(client, userId, generation, event, dm),
        ),
        message.attachments.length > 0,
        Boolean(message.gif),
      );
      if (decision.toast && popup.place === "stage")
        showChatPreview({
          channelId: event.c,
          author: message.author.name,
          authorAvatar: message.author.avatar_url ?? null,
          text: preview,
          mentioned,
        });
      else if (decision.toast)
        useMessageToasts.getState().push({
          voiceChat,
          channelId: event.c,
          serverId: event.s,
          dm,
          channelLabel: label,
          author: message.author.name,
          authorAvatar: message.author.avatar_url ?? null,
          mentioned,
          preview,
        });
      const now = Date.now();
      const pacing = deliveries.current!.pacing;
      // Shown in front by another client, or the desktop app announces it.
      if (
        decision.desktop &&
        !announcedElsewhere(event.c) &&
        pacing.take(event.c, now)
      ) {
        const channelId = event.c;
        void showMessageNotification(
          {
            // The in-app toast above stays as it is: it shows on an open
            // page, never on a locked screen.
            ...messageNotificationText(
              client,
              { userId, generation },
              { author: message.author.name, mentioned, label, preview },
            ),
            channelId,
            messageId: message.id,
            createdAt: message.created_at,
            path: conversationPath(dm, event.s, channelId),
            user: userId,
          },
          () => {
            if (!stampHolds({ userId, generation })) return;
            window.focus();
            if (dm) {
              void navigate({ to: "/d/$channelId", params: { channelId } });
            } else {
              if (voiceChat) askForVoiceChat(channelId);
              void navigate({
                to: "/s/$serverId/c/$channelId",
                params: { serverId: event.s, channelId },
              });
            }
          },
        ).then((shown) => {
          // Read in another window instead of announced. Should that window
          // be gone a second later, the next message is not held back.
          if (shown === "viewed") pacing.giveBack(channelId, now);
          // A phone's notification sounds as the device is set. On a
          // desktop it is silent; this window showed it, so it plays the
          // cue, once for a burst and never into a deafened call.
          if (
            (shown === "worker" || shown === "page") &&
            !useInstallation.getState().mobile &&
            !useVoice.getState().deafened &&
            stampHolds({ userId, generation }) &&
            deliveries.current?.sound.take("", Date.now())
          )
            playMessageSound();
        });
      }
    });
  }, [client, me, navigate, viewingChannelId]);
}
