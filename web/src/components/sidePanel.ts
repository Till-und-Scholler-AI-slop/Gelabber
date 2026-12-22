// The panel beside a page that its shortcut shows and hides (GEL-210): a
// server's member list, or a direct message's profile. The page that has
// one registers it here while it is open.

import { useEffect, useEffectEvent } from "react";

let toggle: (() => void) | null = null;

/** Registers what shows and hides this page's panel; `null` where it has
 * none. */
export function useSidePanel(next: (() => void) | null): void {
  const run = useEffectEvent(() => next?.());
  const present = next !== null;
  useEffect(() => {
    if (!present) return;
    const own = () => run();
    toggle = own;
    return () => {
      if (toggle === own) toggle = null;
    };
  }, [present]);
}

/**
 * Shows or hides the panel of the open page. Nothing without one, nor in
 * Kino, which covers it. Focus inside the panel moves to its button before
 * the panel goes, so it does not fall back to the page.
 */
export function toggleSidePanel(): void {
  if (!toggle || document.documentElement.hasAttribute("data-kino")) return;
  const panel = document.querySelector(".member-panel-drawer");
  if (panel?.contains(document.activeElement))
    document
      .querySelector<HTMLElement>(".member-panel-toggle, .dm-profile-toggle")
      ?.focus({ preventScroll: true });
  toggle();
}
