import { useCallback, useSyncExternalStore } from "react";

import {
  getDrawnScale,
  useDrawnScale,
  windowQuery,
} from "../interface/drawnScale.ts";
import { scaleFactor } from "../interface/preferences.ts";

/**
 * Whether a CSS media query matches now; re-renders when that changes.
 * Widths are the page's, as in the stylesheets' `@container app` queries:
 * at a larger text size the page is narrower than the window.
 */
export function useMediaQuery(query: string): boolean {
  const scaled = windowQuery(query, scaleFactor(useDrawnScale()));
  const subscribe = useCallback(
    (onChange: () => void) => {
      const media = window.matchMedia(scaled);
      media.addEventListener("change", onChange);
      return () => media.removeEventListener("change", onChange);
    },
    [scaled],
  );
  return useSyncExternalStore(
    subscribe,
    () => window.matchMedia(scaled).matches,
    () => false,
  );
}

/** `useMediaQuery` for a single read outside a component. */
export function matchesMediaQuery(query: string): boolean {
  return window.matchMedia(windowQuery(query, scaleFactor(getDrawnScale())))
    .matches;
}
