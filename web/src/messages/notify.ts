// Decide whether a chat create should surface as a toast, and how to
// label / stack it. No DOM here — the hook owns permission + navigation,
// and pwa/notifications.ts the delivery of system notifications.

import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import type { Message } from "./types.ts";
import { voiceExcerpt } from "./voiceMessage.ts";

export type ToastDecision = {
  show: boolean;
  dm: boolean;
};

export function isDmTopic(serverId: string, channelId: string): boolean {
  return serverId === channelId;
}

export function shouldToastMessage(input: {
  enabled: boolean;
  type: "c" | "e" | "d";
  own: boolean;
  channelId: string;
  viewingChannelId: string | undefined;
}): boolean {
  if (!input.enabled) return false;
  if (input.type !== "c") return false;
  if (input.own) return false;
  if (input.viewingChannelId && input.viewingChannelId === input.channelId) {
    return false;
  }
  return true;
}

/** Older messages are replays (a resumed cursor), not news to announce. */
export const LIVE_MESSAGE_MS = 30_000;

/**
 * Desktop delivery has its own preference and includes the open chat while
 * the window is not in front: hidden, or visible but another window has the
 * focus. That is also when a message stays unread (readState.ts `mayMarkRead`).
 */
export function messageNotificationDecision(input: {
  toastEnabled: boolean;
  desktopEnabled: boolean;
  hidden: boolean;
  /** The window has the keyboard focus. Absent counts as focused. */
  focused?: boolean;
  type: "c" | "e" | "d";
  own: boolean;
  channelId: string;
  viewingChannelId: string | undefined;
  /** Since the message was created, on the server clock. Absent is live. */
  ageMs?: number;
  /** Do not disturb (#590): no toast and no notification (so no sound);
   * badges are counted elsewhere and stay. */
  doNotDisturb?: boolean;
}): { toast: boolean; desktop: boolean } {
  if (input.doNotDisturb) return { toast: false, desktop: false };
  const live = input.ageMs === undefined || input.ageMs < LIVE_MESSAGE_MS;
  return {
    toast:
      live && shouldToastMessage({ ...input, enabled: input.toastEnabled }),
    desktop:
      live &&
      input.desktopEnabled &&
      (input.hidden || input.focused === false) &&
      input.type === "c" &&
      !input.own,
  };
}

/**
 * Whether the message cue plays at once, with no system notification
 * (GEL-201). Only while the window is in front. Another window of the
 * account, in the background, may show the notification of the same
 * message and want the cue too: the windows take turns, so one plays it
 * (`oneCue` in pwa/notifications.ts).
 *  - A direct message or a mention in another conversation sounds with its
 *    popup, unless another client of the account announces it
 *    (`announcedElsewhere` in pwa/notifiers.ts) and plays the cue itself.
 *  - The conversation being read sounds only with its own switch on.
 */
export function messageSoundInFront(input: {
  /** The popup shows (`messageNotificationDecision`). */
  toast: boolean;
  hidden: boolean;
  /** The window has the keyboard focus. Absent counts as focused. */
  focused?: boolean;
  type: "c" | "e" | "d";
  own: boolean;
  dm: boolean;
  mentioned: boolean;
  channelId: string;
  viewingChannelId: string | undefined;
  /** The switch "Ton für die geöffnete Unterhaltung". */
  openConversationSound: boolean;
  announcedElsewhere: boolean;
  /** Since the message was created, on the server clock. Absent is live. */
  ageMs?: number;
  doNotDisturb?: boolean;
}): boolean {
  if (input.doNotDisturb || input.type !== "c" || input.own) return false;
  if (input.hidden || input.focused === false) return false;
  if (input.ageMs !== undefined && input.ageMs >= LIVE_MESSAGE_MS) return false;
  if (input.viewingChannelId === input.channelId)
    return input.openConversationSound;
  return (
    input.toast && (input.dm || input.mentioned) && !input.announcedElsewhere
  );
}

/** What the window and the switches say when something comes that is
 * announced like a direct message but has no conversation of its own to
 * set: an official message (GEL-191), a friend or message request
 * (GEL-242). */
export type DmNoticeSituation = {
  /** The `messageToasts` switch. */
  toasts: boolean;
  /** The `desktopNotify` switch. */
  desktop: boolean;
  /** The `openConversationSound` switch. */
  openConversationSound: boolean;
  hidden: boolean;
  focused: boolean;
  /** This window shows the page the notice leads to. */
  viewing: boolean;
  doNotDisturb: boolean;
  /** Since it was created, on the server clock. */
  ageMs: number;
  /** Another client shows the page in front, or the desktop app announces
   * it (pwa/notifiers.ts `announcedElsewhere`). */
  announcedElsewhere: boolean;
};

/** The rules of a direct message, for a notice: its page stands for the
 * conversation. A conversation's level, mute and message request rules do
 * not apply. */
export function dmNoticeDecision(situation: DmNoticeSituation): {
  toast: boolean;
  desktop: boolean;
  sound: boolean;
} {
  const page = "notice";
  const message = {
    hidden: situation.hidden,
    focused: situation.focused,
    type: "c" as const,
    own: false,
    channelId: page,
    viewingChannelId: situation.viewing ? page : undefined,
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

/**
 * The fragment of a voice channel's address that opens its chat (GEL-511),
 * as the desktop app (`path` in desktop/ui/src/screens/voice/chat.rs) and
 * the server's push (backend/api/src/push) spell it.
 */
export const VOICE_CHAT_FRAGMENT = "chat";

/**
 * The fragment of a voice channel's address that answers a ring into it
 * (GEL-202), and of a conversation's that takes its call (GEL-322): the page
 * joins the call, as long as the ring is open on the
 * server (`deliver_ring` in backend/api/src/push/voice.rs).
 */
export const RING_FRAGMENT = "ring";

/** The account's own requests to join (GEL-150); the server's pushes of a
 * decline name it, too (backend/api/src/push/join_requests.rs). */
export const OWN_REQUESTS_PATH = "/join-requests";

/**
 * The fragment of a server's settings that opens its join requests
 * (GEL-146), a part of the section Verzeichnis, as the server's push spells
 * it (`deliver` in backend/api/src/push/join_requests.rs).
 */
export const JOIN_REQUESTS_FRAGMENT = "server-settings-beitrittsanfragen";

/** The queue of a server's join requests. */
export const joinRequestsPath = (serverId: string) =>
  `/s/${encodeURIComponent(serverId)}/settings#${JOIN_REQUESTS_FRAGMENT}`;

/**
 * Where a tap on a message notification leads, as the router spells it. A
 * message of a voice channel's chat leads to the channel's page with the
 * chat open, a reminder (GEL-120) to its message (`messageId`).
 */
export function conversationPath(
  dm: boolean,
  serverId: string,
  channelId: string,
  voiceChat = false,
  messageId?: string,
): string {
  const at = messageId ? `?m=${encodeURIComponent(messageId)}` : "";
  if (dm) return `/d/${encodeURIComponent(channelId)}${at}`;
  const page = `/s/${encodeURIComponent(serverId)}/c/${encodeURIComponent(channelId)}${at}`;
  return voiceChat ? `${page}#${VOICE_CHAT_FRAGMENT}` : page;
}

/**
 * A notification tap comes back through the service worker as a message.
 * Only an address `conversationPath` or `joinRequestsPath` could have
 * produced, a ring's, or the page of the own requests is navigated to.
 */
export function isConversationPath(value: unknown): value is string {
  return (
    value === OWN_REQUESTS_PATH ||
    (typeof value === "string" &&
      /^\/(?:d\/[^/?#]+(?:\?m=[\w-]+|#ring)?|s\/[^/?#]+\/c\/[^/?#]+(?:\?m=[\w-]+)?(?:#chat|#ring)?|s\/[^/?#]+\/settings#server-settings-beitrittsanfragen)$/.test(
        value,
      ))
  );
}

/**
 * A conversation's address that asks for a voice channel's chat: the
 * channel's page without the fragment, and the channel; `null` for any
 * other address.
 */
export function voiceChatTarget(
  path: string,
): { page: string; channelId: string } | null {
  const match = /^(\/s\/[^/?#]+\/c\/([^/?#]+)(?:\?m=[\w-]+)?)#chat$/.exec(path);
  if (!match) return null;
  try {
    return { page: match[1], channelId: decodeURIComponent(match[2]) };
  } catch {
    return null;
  }
}

export type NotificationPermissionState =
  "granted" | "denied" | "default" | "unsupported";

/**
 * What the permission box in the settings says. The reasons a browser has no
 * notifications differ by device, and "blocked" is the wrong advice where the
 * address itself rules them out.
 */
export function notificationPermissionText(
  state: NotificationPermissionState,
  device: {
    secure: boolean;
    ios: boolean;
    standalone: boolean;
    /** A phone or tablet: a blocked state says how to lift it there. */
    mobile?: boolean;
  },
): string {
  if (state === "granted") return translate(chat, "permission.granted");
  if (state === "default") return translate(chat, "permission.default");
  if (!device.secure) return translate(chat, "permission.insecure");
  if (state === "denied")
    return translate(
      chat,
      device.mobile ? "permission.deniedPhone" : "permission.denied",
    );
  if (device.ios && !device.standalone)
    return translate(chat, "permission.iosBrowser");
  return translate(chat, "permission.unsupported");
}

/** Bound replay suppression to the active account/session listener. */
export function createNotificationDedupe(limit = 2048) {
  const seen = new Set<string>();
  return (channelId: string, messageId: string): boolean => {
    const key = `${channelId}:${messageId}`;
    if (seen.has(key)) return false;
    seen.add(key);
    if (seen.size > limit) seen.delete(seen.values().next().value!);
    return true;
  };
}

/**
 * One system notification per conversation in `gapMs`, however fast the
 * messages come. The turn is taken before the notification is shown, which
 * takes a moment. One that then was not shown is given back, so that the next
 * message is not held back for nothing.
 */
export function createNotificationPacing(gapMs = 5_000) {
  const taken = new Map<string, number>();
  return {
    take(channelId: string, now: number): boolean {
      const last = taken.get(channelId);
      if (last !== undefined && now - last < gapMs) return false;
      taken.set(channelId, now);
      return true;
    },
    giveBack(channelId: string, at: number): void {
      if (taken.get(channelId) === at) taken.delete(channelId);
    },
  };
}

export function previewText(
  content: string,
  hasAttachment: boolean,
  isGif = false,
): string {
  const trimmed = content.trim().replace(/\s+/g, " ");
  if (trimmed) {
    if (trimmed.length <= 140) return trimmed;
    // Not between the two halves of an emoji.
    return `${trimmed.slice(0, 137).replace(/[\uD800-\uDBFF]$/, "")}…`;
  }
  if (isGif) return "GIF";
  return translate(chat, hasAttachment ? "notify.file" : "notify.newMessage");
}

/** `previewText` of a message whose readable text is `content`: a voice
 *  message names its length in place of "Datei", and a spoiler only itself. */
export function messagePreview(
  message: Pick<Message, "attachments" | "gif">,
  content: string,
): string {
  const files = message.attachments ?? [];
  if (!content.trim() && files.some((file) => file.spoiler))
    return translate(chat, "attachment.spoiler");
  const voice = files[0]?.voice;
  if (voice && !content.trim()) return voiceExcerpt(voice.duration_ms);
  return previewText(content, files.length > 0, Boolean(message.gif));
}

export const TOAST_STACK_MS = 1_600;
export const TOAST_HOLD_MS = 6_000;
/** A popup that mentions me stays twice as long (GEL-217). */
export const MENTION_HOLD_MS = 2 * TOAST_HOLD_MS;
export const TOAST_MAX = 4;

export type StackableToast = {
  id: number;
  channelId: string;
  at: number;
  count: number;
};

/** Same channel within the stack window → bump count instead of a new row. */
export function stackOnto(
  open: StackableToast[],
  channelId: string,
  now: number,
  windowMs = TOAST_STACK_MS,
): StackableToast | null {
  const current = open.find((row) => row.channelId === channelId);
  if (!current) return null;
  if (now - current.at > windowMs) return null;
  return current;
}
