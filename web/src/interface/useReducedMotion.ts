import { useSyncExternalStore } from "react";

import { useInterfacePreferences } from "./preferences.ts";

const QUERY = "(prefers-reduced-motion: reduce)";

function subscribe(onChange: () => void): () => void {
  if (typeof window === "undefined" || !window.matchMedia) return () => {};
  const media = window.matchMedia(QUERY);
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}

function systemPrefers(): boolean {
  return (
    typeof window !== "undefined" &&
    Boolean(window.matchMedia) &&
    window.matchMedia(QUERY).matches
  );
}

/** Whether animations stand still: the person's choice, else the system's. */
export function useReducedMotion(): boolean {
  const motion = useInterfacePreferences((s) => s.motion);
  const system = useSyncExternalStore(subscribe, systemPrefers, () => false);
  return motion === "reduce" || (motion === "system" && system);
}
