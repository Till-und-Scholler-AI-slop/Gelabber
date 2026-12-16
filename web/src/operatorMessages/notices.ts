// An official message that arrives is announced like a direct message: the
// popup, the system notification and the cue follow this device's switches,
// do not disturb and the account's choice to hide notification content, and
// stay away while its page is in front. A conversation's level, mute and
// message request rules do not apply: there is no conversation to set.

import type { QueryClient } from "@tanstack/react-query";

import type { ScopeStamp } from "../auth/scope.ts";
import { translate } from "../i18n/catalog.ts";
import { dms } from "../i18n/catalogs/dms.ts";
import { plainText } from "../messages/markdown.ts";
import {
  hidesContent,
  privacyKey,
  type NotificationPrivacy,
} from "../messages/notificationPrivacy.ts";
import {
  messageNotificationDecision,
  messageSoundInFront,
  previewText,
} from "../messages/notify.ts";
import { useMessageToasts } from "../messages/toasts.ts";
import { isDoNotDisturb } from "../presence/mode.ts";
import { useInstallation } from "../pwa/install.ts";
import { oneCue, showMessageNotification } from "../pwa/notifications.ts";
import { announcedElsewhere } from "../pwa/notifiers.ts";
import { playMessageSound } from "../voice/callSounds.ts";
import { useVoice } from "../voice/session.ts";
import { useMediaSettings } from "../voice/settings.ts";
import {
  OPERATOR_CONVERSATION,
  OPERATOR_PATH,
  operatorTitle,
  type ArrivedMessage,
} from "./inbox.ts";

/** What the window and the switches say when an official message comes. */
export type OperatorNoticeSituation = {
  /** The `messageToasts` switch. */
  toasts: boolean;
  /** The `desktopNotify` switch. */
  desktop: boolean;
  /** The `openConversationSound` switch. */
  openConversationSound: boolean;
  hidden: boolean;
  focused: boolean;
  /** This window shows the conversation's page. */
  viewing: boolean;
  doNotDisturb: boolean;
  /** Since the message was created, on the server clock. */
  ageMs: number;
  /** Another client shows the page in front, or the desktop app announces
   * it (pwa/notifiers.ts `announcedElsewhere`). */
  announcedElsewhere: boolean;
};

/** The rules of a direct message (messages/notify.ts), for the
 * conversation of the operators. */
export function operatorNoticeDecision(situation: OperatorNoticeSituation): {
  toast: boolean;
  desktop: boolean;
  sound: boolean;
} {
  const message = {
    hidden: situation.hidden,
    focused: situation.focused,
    type: "c" as const,
    own: false,
    channelId: OPERATOR_CONVERSATION,
    viewingChannelId: situation.viewing ? OPERATOR_CONVERSATION : undefined,
    ageMs: situation.ageMs,
    doNotDisturb: situation.doNotDisturb,
  };
  const decision = messageNotificationDecision({
    ...message,
    toastEnabled: situation.toasts,
    desktopEnabled: situation.desktop,
  });
  const sound = messageSoundInFront({
    ...message,
    toast: decision.toast,
    dm: true,
    mentioned: false,
    openConversationSound: situation.openConversationSound,
    announcedElsewhere: situation.announcedElsewhere,
  });
  return {
    toast: decision.toast,
    desktop: decision.desktop && !situation.announcedElsewhere,
    sound,
  };
}

/** Title and text of its system notification: the conversation's name,
 * and the message unless the account hides what notifications say. */
export function operatorNotificationText(
  instance: string,
  content: string,
  hide: boolean,
): { title: string; body: string; noCount?: boolean } {
  const title = operatorTitle(instance);
  if (hide)
    return {
      title,
      body: translate(dms, "operator.hiddenBody"),
      noCount: true,
    };
  return { title, body: previewText(plainText(content), false) };
}

/** The popup, the system notification and the cue for one message. */
export function announceOperatorMessage(
  message: ArrivedMessage,
  context: {
    client: QueryClient;
    stamp: ScopeStamp;
    instance: string;
    viewing: boolean;
    serverNow: number;
    open: () => void;
  },
): void {
  const { client, stamp } = context;
  const settings = useMediaSettings.getState();
  const decision = operatorNoticeDecision({
    toasts: settings.messageToasts,
    desktop: settings.desktopNotify,
    openConversationSound: settings.openConversationSound,
    hidden: document.hidden,
    focused: document.hasFocus(),
    viewing: context.viewing,
    doNotDisturb: isDoNotDisturb(),
    ageMs: context.serverNow - Date.parse(message.created_at),
    announcedElsewhere: announcedElsewhere(OPERATOR_CONVERSATION) !== null,
  });
  const title = operatorTitle(context.instance);
  const preview = previewText(plainText(message.content), false);
  const cue = () => {
    if (useInstallation.getState().mobile || useVoice.getState().deafened)
      return;
    void oneCue(stamp.userId, playMessageSound);
  };
  if (decision.sound) cue();
  if (decision.toast)
    useMessageToasts.getState().push({
      // A DM's toast leads to `/d/<channelId>`: here the operators' page.
      channelId: OPERATOR_CONVERSATION,
      serverId: OPERATOR_CONVERSATION,
      dm: true,
      channelLabel: translate(dms, "operator.official"),
      author: title,
      authorAvatar: null,
      preview,
    });
  if (!decision.desktop) return;
  const hide = hidesContent(
    client.getQueryState<NotificationPrivacy>(privacyKey(stamp)),
  );
  void showMessageNotification(
    {
      ...operatorNotificationText(context.instance, message.content, hide),
      channelId: OPERATOR_CONVERSATION,
      messageId: message.id,
      createdAt: message.created_at,
      path: OPERATOR_PATH,
      user: stamp.userId,
      icon: null,
      counted: true,
    },
    context.open,
  ).then((shown) => {
    // A desktop shows it silently; this window showed it, so it plays the
    // cue, as for a direct message.
    if (shown === "worker" || shown === "page") cue();
  });
}
