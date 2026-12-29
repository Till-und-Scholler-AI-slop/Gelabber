// The offer to turn notifications on (GEL-201). Browser notifications are
// off until someone allows them, and the permission was only asked for in
// the settings: who never went there got no notification and no Web Push.
// The first direct message or mention while they are off raises a card
// (components/NotificationOffer.tsx) whose button asks the browser and
// turns the switch on together.
//
// Per account in this browser it comes at most twice: "Nicht jetzt" puts it
// off to the first direct message or mention of a later page load, and a
// second "Nicht jetzt" ends it. Turning notifications on, the browser's
// "Block" and setting the switch by hand end it at once. A browser prompt
// that was only closed (the permission still `default`) uses nothing up:
// the card stays. The settings stay either way.
import { create } from "zustand";

import type { NotificationPermissionState } from "../messages/notify.ts";
import { useMediaSettings } from "../voice/settings.ts";
import { useVoice } from "../voice/voiceStore.ts";
import {
  readNotificationPermission,
  requestNotificationPermission,
} from "./permission.ts";
import { syncPush } from "./push.ts";

export const askedKey = (userId: string) =>
  `gelabber.notifications.asked.${userId}`;

// What the key holds: the offer is over, or it was put off at that time.
const DONE = "1";
const LATER = "later:";

// When this page loaded: an offer put off before it may come again here.
let loadedAt = Date.now();
// Accounts whose offer this page has seen answered; where storage is
// blocked that is all there is.
const answered = new Set<string>();

function stored(userId: string): string | null {
  try {
    return localStorage.getItem(askedKey(userId));
  } catch {
    return null;
  }
}

function store(userId: string, value: string): void {
  try {
    localStorage.setItem(askedKey(userId), value);
  } catch {
    /* Storage can be blocked; the answer still holds for this page. */
  }
}

/** Whether the offer has nothing left to ask in this page: it is over, it
 * was answered here, or it was put off and this page loaded before that. */
export function notificationsAsked(userId: string): boolean {
  if (answered.has(userId)) return true;
  const value = stored(userId);
  if (value === DONE) return true;
  if (value?.startsWith(LATER)) {
    const at = Number(value.slice(LATER.length));
    return !(Number.isFinite(at) && at <= loadedAt);
  }
  return false;
}

/** The answer of another tab of this browser (its `storage` event): the
 * card goes here too, and does not come back in this page. */
export function isOfferAnswer(value: string | null): boolean {
  return value === DONE || Boolean(value?.startsWith(LATER));
}

/** The offer is over for good: notifications were turned on or blocked, or
 * the switch was set by hand. */
export function markNotificationsAsked(userId: string): void {
  answered.add(userId);
  store(userId, DONE);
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

/** How long the card says that notifications are on. */
export const OFFER_CONFIRM_MS = 4_000;

/** What the card shows: the offer, that notifications are now on, or that
 * the browser blocks them. */
export type OfferPhase = "offer" | "on" | "blocked";

/** The account the card is up for, if it is, and what it shows. */
export const useNotificationOffer = create<{
  userId: string | null;
  phase: OfferPhase;
}>(() => ({ userId: null, phase: "offer" }));

/** Whether the card is on screen: it waits while a call is joined. */
export function notificationOfferShown(): boolean {
  return (
    useNotificationOffer.getState().userId !== null &&
    useVoice.getState().status !== "joined"
  );
}

/** Takes the card down, whatever it shows. */
export function closeNotificationOffer(userId: string): void {
  if (useNotificationOffer.getState().userId === userId)
    useNotificationOffer.setState({ userId: null, phase: "offer" });
}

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
  useNotificationOffer.setState({ userId, phase: "offer" });
}

/** "Nicht jetzt", or Escape: the first time it comes again in a later page
 * load, the second time never. */
export function deferNotificationOffer(userId: string): void {
  const before = stored(userId);
  answered.add(userId);
  store(userId, before?.startsWith(LATER) ? DONE : `${LATER}${Date.now()}`);
  closeNotificationOffer(userId);
}

/** The switch was set by hand: nothing left to offer. */
export function endNotificationOffer(userId: string): void {
  markNotificationsAsked(userId);
  closeNotificationOffer(userId);
}

/** Another tab answered: the card goes here too. */
export function dropNotificationOffer(userId: string): void {
  answered.add(userId);
  closeNotificationOffer(userId);
}

/**
 * The card's button, called straight from the click. Allowed, the switch
 * goes on with it, this browser subscribes to Web Push and the card says so
 * for a moment. Blocked, the card says where to allow them later. Both end
 * the offer. A prompt that was only closed leaves the card for another try;
 * where the browser could not ask, the error is thrown on.
 */
export async function acceptNotificationOffer(
  userId: string,
): Promise<NotificationPermissionState> {
  const permission = await requestNotificationPermission();
  if (permission === "default") return permission;
  markNotificationsAsked(userId);
  if (permission === "granted") {
    useMediaSettings.getState().patch({ desktopNotify: true });
    void syncPush().catch(() => {
      // Push is extra. The next start tries again (`usePushSubscription`).
    });
    if (useNotificationOffer.getState().userId === userId) {
      useNotificationOffer.setState({ phase: "on" });
      setTimeout(() => {
        const now = useNotificationOffer.getState();
        if (now.userId === userId && now.phase === "on")
          closeNotificationOffer(userId);
      }, OFFER_CONFIRM_MS);
    }
  } else if (permission === "denied") {
    if (useNotificationOffer.getState().userId === userId)
      useNotificationOffer.setState({ phase: "blocked" });
  } else closeNotificationOffer(userId);
  return permission;
}

/** A reload, for tests: the page forgets, the browser's storage does not. */
export function resetNotificationOfferForTests(at = Date.now()): void {
  answered.clear();
  loadedAt = at;
  useNotificationOffer.setState({ userId: null, phase: "offer" });
}
