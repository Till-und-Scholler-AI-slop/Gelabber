// The text size the page is drawn at now (GEL-259): the chosen one, made
// smaller while the window is too narrow for it. `InterfacePreferences`
// zooms the page by it, and the width queries in scripts follow it.
import { useSyncExternalStore } from "react";

import {
  drawnScale,
  useInterfacePreferences,
  type UiScale,
} from "./preferences.ts";

export function getDrawnScale(): UiScale {
  const chosen = useInterfacePreferences.getState().uiScale;
  return typeof window === "undefined"
    ? chosen
    : drawnScale(chosen, window.innerWidth);
}

/** Calls `listener` whenever the drawn text size may have changed. */
export function subscribeDrawnScale(listener: () => void): () => void {
  window.addEventListener("resize", listener);
  const stop = useInterfacePreferences.subscribe(listener);
  return () => {
    window.removeEventListener("resize", listener);
    stop();
  };
}

export function useDrawnScale(): UiScale {
  return useSyncExternalStore(
    subscribeDrawnScale,
    getDrawnScale,
    getDrawnScale,
  );
}

/**
 * A media query with its widths turned from the page's pixels into the
 * window's: a page zoomed by `factor` is `factor` times narrower than the
 * window, and media queries measure the window. The stylesheets ask
 * `@container app` instead, which measures the page.
 */
export function windowQuery(query: string, factor: number): string {
  return query.replace(
    /\b((?:min|max)-width:\s*)(\d+(?:\.\d+)?)px/g,
    (_, feature: string, px: string) => `${feature}${Number(px) * factor}px`,
  );
}
