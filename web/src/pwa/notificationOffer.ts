// The one-time offer to turn notifications on (GEL-201). Browser
// notifications are off until someone allows them, and the permission was
// only asked for in the settings: who never went there got no notification
// and no Web Push. The first direct message or mention while they are off
// raises a banner (components/NotificationOffer.tsx) whose button asks the
// browser and turns the switch on together.
//
// Once per account in this browser: answered either way, it does not come
// back; the settings stay.
import { create } from "zustand";

import type { NotificationPermissionState } from "../messages/notify.ts";
import { useMediaSettings } from "../voice/settings.ts";
import {
  readNotificationPermission,
  requestNotificationPermission,
} from "./permission.ts";
import { syncPush } from "./push.ts";

export const askedKey = (userId: string) =>
  `gelabber.notifications.asked.${userId}`;

// Where storage is blocked the answer holds for this page at least.
const answered = new Set<string>();

export function notificationsAsked(userId: string): boolean {
  if (answered.has(userId)) return true;
  try {
    return localStorage.getItem(askedKey(userId)) === "1";
  } catch {
    return false;
  }
}

/** The account answered the offer, or set the switch itself. */
export function markNotificationsAsked(userId: string): void {
  answered.add(userId);
  try {
    localStorage.setItem(askedKey(userId), "1");
  } catch {
    /* Storage can be blocked; the answer still holds for this page. */
  }
}

/**
 * Whether the offer has anything to offer: the browser can still be asked,
 * or it allows notifications and only the switch is off. Blocked, or without
 * notifications at all (plain HTTP, an iPhone's browser tab), a button could
 * not turn them on.
 */
export function mayOfferNotifications(input: {
  permission: NotificationPermissionState;
  /** The switch `desktopNotify`. */
  enabled: boolean;
  asked: boolean;
}): boolean {
  if (input.asked) return false;
  if (input.permission === "default") return true;
  return input.permission === "granted" && !input.enabled;
}

/** The account the banner is up for, if it is. */
export const useNotificationOffer = create<{ userId: string | null }>(() => ({
  userId: null,
}));

/** A direct message or a mention arrived for `userId`. */
export function offerNotifications(userId: string): void {
  if (useNotificationOffer.getState().userId === userId) return;
  if (
    !mayOfferNotifications({
      permission: readNotificationPermission(),
      enabled: useMediaSettings.getState().desktopNotify,
      asked: notificationsAsked(userId),
    })
  )
    return;
  useNotificationOffer.setState({ userId });
}

/** "Nicht jetzt", or the answer came from another tab. */
export function dismissNotificationOffer(userId: string): void {
  markNotificationsAsked(userId);
  if (useNotificationOffer.getState().userId === userId)
    useNotificationOffer.setState({ userId: null });
}

/**
 * The banner's button, called straight from the click. Allowed, the switch
 * goes on with it and this browser subscribes to Web Push. Whatever the
 * browser's answer, the offer is done; only where the browser could not ask
 * does the banner stay for another try (the error is thrown on).
 */
export async function acceptNotificationOffer(
  userId: string,
): Promise<NotificationPermissionState> {
  const permission = await requestNotificationPermission();
  if (permission === "granted") {
    useMediaSettings.getState().patch({ desktopNotify: true });
    void syncPush().catch(() => {
      // Push is extra. The next start tries again (`usePushSubscription`).
    });
  }
  dismissNotificationOffer(userId);
  return permission;
}

export function resetNotificationOfferForTests(): void {
  answered.clear();
  useNotificationOffer.setState({ userId: null });
}
