// The system's request for more contrast (GEL-248). Gelabber answers it with a
// hint in the Themes area and never switches by itself. "Not now" keeps the
// hint away in this browser until the system stops asking and asks again.

import { useEffect } from "react";
import { create } from "zustand";

import { useMediaQuery } from "../components/useMediaQuery.ts";
import { readStored, writeStored } from "../lib/storage.ts";
import { isHighContrast, type ThemeDefinition } from "./model.ts";
import { builtinTheme } from "./presets.ts";

export const CONTRAST_HINT_KEY = "gelabber.contrastHint.dismissed";
const QUERY = "(prefers-contrast: more)";

const useDismissed = create<{ dismissed: boolean }>(() => ({
  dismissed: readStored(CONTRAST_HINT_KEY) !== null,
}));

export function dismissContrastHint(dismissed = true): void {
  useDismissed.setState({ dismissed });
  writeStored(CONTRAST_HINT_KEY, dismissed ? "1" : null);
}

/** Runs with the app, not with the hint: the system's setting can go off
 * while the Themes area is closed. */
export function useContrastHintReset(): void {
  useEffect(() => {
    const media = window.matchMedia(QUERY);
    const reset = () => {
      if (!media.matches) dismissContrastHint(false);
    };
    reset();
    media.addEventListener("change", reset);
    return () => media.removeEventListener("change", reset);
  }, []);
}

/** The high-contrast preset to offer in place of `theme`, the one this device
 * shows, or null while there is nothing to offer. */
export function useContrastOffer(
  theme: ThemeDefinition,
): ThemeDefinition | null {
  const more = useMediaQuery(QUERY);
  const dismissed = useDismissed((s) => s.dismissed);
  return more && !dismissed && !isHighContrast(theme)
    ? builtinTheme(`high-contrast-${theme.mode}`)
    : null;
}
