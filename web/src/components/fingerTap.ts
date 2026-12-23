import type { MouseEvent, PointerEvent } from "react";

// Of the pointer that went down last: Safari's click does not say it.
let finger = false;

/**
 * Runs `onTap` for a finger's or a pen's tap, not for a mouse click (GEL-343).
 * A long press, a swipe and a scroll end without a click, so they are none.
 */
export function fingerTap(onTap: (element: HTMLElement) => void) {
  return {
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      finger = event.pointerType !== "mouse";
    },
    // Not `onClick`: React then marks the element as clickable, and Chrome
    // gives it the taps that land up to a finger's width beside it.
    onClickCapture: (event: MouseEvent<HTMLElement>) => {
      if (!finger) return;
      finger = false;
      onTap(event.currentTarget);
    },
  };
}
