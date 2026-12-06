// Whether the account menu under the avatar (UserPanel) is open. It outlives
// one panel: a sidebar that finishes loading puts its own panel in place of
// the placeholder's (SidebarPlaceholder), and a menu opened meanwhile stays
// open on the new one instead of closing under the pointer (GEL-528). Once
// no panel is left, it closes.

import { useLayoutEffect } from "react";
import { create } from "zustand";

export const useAccountMenu = create<{ open: boolean }>(() => ({
  open: false,
}));

export function toggleAccountMenu(): void {
  useAccountMenu.setState((state) => ({ open: !state.open }));
}

export function closeAccountMenu(): void {
  useAccountMenu.setState({ open: false });
}

let panels = 0;

/** Counts a mounted panel. The old panel leaves and the new one arrives in
 * the same commit, so the menu closes only when, after it, none is left. */
export function useAccountPanel(): void {
  useLayoutEffect(() => {
    panels += 1;
    return () => {
      panels -= 1;
      queueMicrotask(() => {
        if (panels === 0) closeAccountMenu();
      });
    };
  }, []);
}
