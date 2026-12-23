// The system's request for more contrast (GEL-248). Gelabber answers it with a
// hint in the Themes area and never switches by itself. "Not now" keeps the
// hint away in this browser until the system stops asking and asks again.

import { useEffect, useSyncExternalStore } from "react";
import { create } from "zustand";

import { isHighContrast, type ThemeDefinition } from "./model.ts";
import { builtinTheme } from "./presets.ts";

export const CONTRAST_HINT_KEY = "gelabber.contrastHint.dismissed";
const QUERY = "(prefers-contrast: more)";

function subscribe(onChange: () => void): () => void {
  const media = window.matchMedia(QUERY);
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}

function useMoreContrast(): boolean {
  return useSyncExternalStore(
    subscribe,
    () => window.matchMedia(QUERY).matches,
  );
}

function load(): boolean {
  try {
    return localStorage.getItem(CONTRAST_HINT_KEY) !== null;
  } catch {
    return false;
  }
}

const useDismissed = create<{ dismissed: boolean }>(() => ({
  dismissed: load(),
}));

export function dismissContrastHint(dismissed = true): void {
  useDismissed.setState({ dismissed });
  try {
    if (dismissed) localStorage.setItem(CONTRAST_HINT_KEY, "1");
    else localStorage.removeItem(CONTRAST_HINT_KEY);
  } catch {
    /* Lasts as long as the page then. */
  }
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
  const more = useMoreContrast();
  const dismissed = useDismissed((s) => s.dismissed);
  return more && !dismissed && !isHighContrast(theme)
    ? builtinTheme(`high-contrast-${theme.mode}`)
    : null;
}
