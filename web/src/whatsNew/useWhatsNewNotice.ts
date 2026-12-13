// The one-time notice after an update (GEL-286): "Neu in Gelabber 0.18.0"
// with "Ansehen", which opens "Was ist neu" in Settings → Über. Never while a
// call holds the screen: the notice waits for it to end, and only a notice
// shown counts as seen.

import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";

import { ERROR_MS, notify } from "../components/toasts.ts";
import { translate } from "../i18n/catalog.ts";
import { shell } from "../i18n/catalogs/shell.ts";
import { APP_VERSION } from "../version.ts";
import { hasActiveMedia, useVoice } from "../voice/voiceStore.ts";
import { takeWhatsNewNotice, WHATS_NEW_SECTION } from "./whatsNew.ts";

// After the first screen has settled, as the desktop app's offer.
const NOTICE_DELAY_MS = 3000;

export const WHATS_NEW_ROUTE = {
  to: "/settings/$area",
  params: { area: "about" },
  hash: WHATS_NEW_SECTION,
} as const;

/** Tells this browser what is new in `current`, once; `open` shows it. */
export function offerWhatsNew(
  open: () => void,
  current: string = APP_VERSION,
): boolean {
  if (hasActiveMedia(useVoice.getState())) return false;
  const entry = takeWhatsNewNotice(current);
  if (!entry) return false;
  notify(translate(shell, "whatsNew.notice", { version: entry.version }), {
    action: { label: translate(shell, "whatsNew.view"), onClick: open },
    duration: ERROR_MS,
  });
  return true;
}

export function useWhatsNewNotice(userId: string | null): void {
  const navigate = useNavigate();
  const inCall = useVoice(hasActiveMedia);
  useEffect(() => {
    if (!userId || inCall) return;
    const timer = setTimeout(
      () => offerWhatsNew(() => void navigate(WHATS_NEW_ROUTE)),
      NOTICE_DELAY_MS,
    );
    return () => clearTimeout(timer);
  }, [userId, inCall, navigate]);
}
