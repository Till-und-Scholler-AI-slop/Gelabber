import {
  useLayoutEffect,
  useState,
  type PointerEvent,
  type RefObject,
} from "react";

import { pageZoom } from "../../interface/zoom.ts";
import { closesSheet, swipeGesture, type SwipePoint } from "../swipeGesture.ts";

const point = (event: PointerEvent): SwipePoint => ({
  x: event.clientX,
  y: event.clientY,
  at: event.timeStamp,
});

/** The sheet back to its stylesheet, which moves it to where it belongs. */
function letGo(sheet: HTMLElement | null) {
  sheet?.removeAttribute("data-dragged");
  sheet?.style.removeProperty("translate");
}

/**
 * Handlers for a bottom sheet's handle and its title: the sheet follows a
 * finger down and, far or fast enough, does `onClose`; otherwise it goes
 * back up. A mouse drags the handle alone, so the title can be selected.
 * Where the handle is not shown, the dialog is no sheet and stays put.
 */
export function useSheetDrag(
  sheet: RefObject<HTMLElement | null>,
  open: boolean,
  onClose: () => void,
) {
  const [gesture] = useState(() => swipeGesture({ towards: "down" }));
  // Closed another way with the finger still on it.
  useLayoutEffect(() => {
    const element = sheet.current;
    if (!open) return;
    return () => {
      gesture.cancel();
      letGo(element);
    };
  }, [open, sheet, gesture]);
  const cancel = () => {
    gesture.cancel();
    letGo(sheet.current);
  };
  return {
    onPointerDown: (event: PointerEvent<HTMLElement>) => {
      if (!event.isPrimary) return cancel();
      const grip = sheet.current?.querySelector(":scope > .ui-sheet__grip");
      if (
        !open ||
        event.button !== 0 ||
        !grip?.getClientRects().length ||
        (event.pointerType === "mouse" && event.currentTarget !== grip)
      )
        return;
      event.currentTarget.setPointerCapture(event.pointerId);
      gesture.down(point(event));
    },
    onPointerMove: (event: PointerEvent<HTMLElement>) => {
      const element = sheet.current;
      if (!event.isPrimary || !element) return;
      const travel = gesture.move(point(event));
      if (travel === null) return;
      element.setAttribute("data-dragged", "");
      element.style.setProperty(
        "translate",
        `0 ${Math.max(0, travel) / pageZoom(element)}px`,
      );
    },
    onPointerUp: (event: PointerEvent<HTMLElement>) => {
      const element = sheet.current;
      if (!event.isPrimary || !element) return;
      const release = gesture.up(point(event));
      const height = element.getBoundingClientRect().height;
      // Also when it closes: it leaves from where it is, and one that asks
      // about unsaved input first waits in its place.
      letGo(element);
      if (release && closesSheet(release, height)) onClose();
    },
    onPointerCancel: cancel,
  };
}
