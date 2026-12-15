// The native desktop app, as the web app knows it: the address that opens
// something in it, and the one-time hint after signing in that points to
// Settings → App.

import { ERROR_MS, notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { pwa } from "../i18n/catalogs/pwa.ts";
import {
  DESKTOP_PLATFORM_LABEL,
  type DesktopPlatform,
} from "./desktopRelease.ts";

/**
 * The address that opens `path` of this instance in the desktop app
 * (GEL-312): the scheme its packages register, then `location.host`, which
 * the app compares with the instance it is on.
 */
export function desktopAppLink(host: string, path: string): string {
  return `gelabber://${host}${path}`;
}

const OFFERED_KEY = "gelabber.desktopApp.offered";

/**
 * Tells this browser once that the desktop app exists; `open` shows it
 * (Settings → App). Where the browser keeps nothing, it stays quiet rather
 * than repeat itself on every visit.
 */
export function offerDesktopApp(
  platform: DesktopPlatform | null,
  open: () => void,
): boolean {
  if (!platform) return false;
  try {
    if (localStorage.getItem(OFFERED_KEY) !== null) return false;
    localStorage.setItem(OFFERED_KEY, "1");
  } catch {
    return false;
  }
  notify(
    translate(pwa, "offer.text", {
      platform: DESKTOP_PLATFORM_LABEL[platform],
    }),
    {
      action: { label: translate(pwa, "offer.view"), onClick: open },
      duration: ERROR_MS,
    },
  );
  return true;
}
