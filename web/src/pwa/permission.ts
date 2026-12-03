// What the browser allows for notifications, for everything that shows or
// asks for it: the switch and its note in the settings
// (components/MessageAlertSettings.tsx) and the offer to turn them on
// (notificationOffer.ts). One store, so an answer given in one place shows in
// the other at once.
import { useEffect } from "react";
import { create } from "zustand";

import type { NotificationPermissionState } from "../messages/notify.ts";

export function readNotificationPermission(): NotificationPermissionState {
  return typeof Notification === "undefined"
    ? "unsupported"
    : Notification.permission;
}

const usePermission = create<{ state: NotificationPermissionState }>(() => ({
  state: readNotificationPermission(),
}));

/** Read it again: the site settings of the browser change it unannounced. */
export function refreshNotificationPermission(): NotificationPermissionState {
  const state = readNotificationPermission();
  if (usePermission.getState().state !== state)
    usePermission.setState({ state });
  return state;
}

/**
 * Ask the browser. Call it straight from a click: browsers only ask on a
 * user gesture. Throws where the browser cannot ask at all.
 */
export async function requestNotificationPermission(): Promise<NotificationPermissionState> {
  if (typeof Notification === "undefined") return "unsupported";
  try {
    // Older Safari answers through a callback and returns nothing.
    return (
      (await Notification.requestPermission()) ?? readNotificationPermission()
    );
  } finally {
    refreshNotificationPermission();
  }
}

/** The permission, kept current while the page is looked at. */
export function useNotificationPermission(): NotificationPermissionState {
  useEffect(() => {
    refreshNotificationPermission();
    window.addEventListener("focus", refreshNotificationPermission);
    document.addEventListener(
      "visibilitychange",
      refreshNotificationPermission,
    );
    return () => {
      window.removeEventListener("focus", refreshNotificationPermission);
      document.removeEventListener(
        "visibilitychange",
        refreshNotificationPermission,
      );
    };
  }, []);
  return usePermission((store) => store.state);
}

/**
 * What the switch for browser notifications reads. Never "on" while the
 * browser blocks them or has none: the stored choice comes back once the
 * block is lifted.
 */
export function notificationsShownOn(
  enabled: boolean,
  permission: NotificationPermissionState,
): boolean {
  return enabled && permission !== "denied" && permission !== "unsupported";
}
