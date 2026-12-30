// What was pressed last, for a card that opens beside it: whoever opens a
// profile says whose, not where (a row, a mention, a menu's entry).

import { useState, type RefObject } from "react";

let pressed: HTMLElement | null = null;

const FLOATING = '[role="menu"], .ui-popover, .ui-sheet';

function remember(event: Event) {
  const { target } = event;
  if (!(target instanceof Element)) return;
  const element =
    target.closest<HTMLElement>("button, a, [role=button], li") ??
    (target instanceof HTMLElement ? target : null);
  // A menu's entry goes with the menu: the card stands where that opened.
  if (element && !element.closest(FLOATING)) pressed = element;
}

if (typeof document !== "undefined")
  for (const type of ["click", "contextmenu", "keydown"])
    document.addEventListener(type, remember, true);

/** The element pressed as `open` turned true, while it is on the page. */
export function useProfileAnchor(
  open: boolean,
): RefObject<HTMLElement | null> | null {
  const [state, setState] = useState<{
    open: boolean;
    anchor: RefObject<HTMLElement | null> | null;
  }>({ open: false, anchor: null });
  if (state.open !== open)
    setState({
      open,
      anchor: open
        ? pressed?.isConnected
          ? { current: pressed }
          : null
        : state.anchor,
    });
  return state.anchor;
}
