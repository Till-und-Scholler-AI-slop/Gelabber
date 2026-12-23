import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";

import { pageZoom } from "../interface/zoom.ts";
import { EDGE_PX, TRAVEL_PX } from "./edgeSwipe.ts";
import { LONG_PRESS_MS } from "./longPress.ts";
import { swipeGesture, type SwipePoint } from "./swipeGesture.ts";
import { exitFinished } from "./ui/presence.ts";
import { usePinchZoomed } from "./usePinchZoomed.ts";

/** The row goes no further with the finger than this (px). */
const FOLLOW_PX = 96;

/** What takes a sideways drag itself. */
const SLIDES = 'audio, video, input, textarea, [role="slider"]';

/** Whether a drag at `target` moves something inside `row`, such as a code
 * block or a table, or belongs to a dialog opened from the row. */
function movesSideways(target: Element, row: Element): boolean {
  if (target.closest(SLIDES)) return true;
  for (let at: Element | null = target; at && at !== row; at = at.parentElement)
    if (
      at.matches("dialog") ||
      ["auto", "scroll"].includes(getComputedStyle(at).overflowX)
    )
      return true;
  return false;
}

/** Where the row's swipe is, for its `data-swipe` (chat.css): `ready` for
 * one, following the finger, far enough to reply, or on its way back. */
export type SwipePhase = "ready" | "moving" | "armed" | "returning";

/**
 * A finger that swipes `row` to the left runs `onReply`, once it went
 * `TRAVEL_PX` and is let go there. The row follows it by `--lr-swipe`, and
 * `--lr-swipe-share` says how much of the way is done. Without `onReply`,
 * and while the page is pinch-zoomed, there is no swipe.
 */
export function useSwipeToReply(
  row: RefObject<HTMLElement | null>,
  onReply: (() => void) | undefined,
): SwipePhase | undefined {
  const pinchZoomed = usePinchZoomed();
  const enabled = onReply !== undefined && !pinchZoomed;
  const [phase, setPhase] = useState<SwipePhase>("ready");
  const latest = useRef(onReply);
  useLayoutEffect(() => {
    latest.current = onReply;
  });

  useEffect(() => {
    const element = row.current;
    if (!enabled || !element) return;
    const gesture = swipeGesture({ towards: "left", within: LONG_PRESS_MS });
    let reached = false;
    // The time now, not the event's: a long press whose timer ran while the
    // event waited has already opened its menu.
    const point = (event: PointerEvent): SwipePoint => ({
      x: event.clientX,
      y: event.clientY,
      at: performance.now(),
    });
    const goBack = () => {
      gesture.cancel();
      setPhase((now) => (now === "ready" ? now : "returning"));
    };
    const onDown = (event: PointerEvent) => {
      if (!event.isPrimary) return goBack();
      if (
        event.pointerType !== "touch" ||
        event.clientX <= EDGE_PX ||
        !(event.target instanceof Element) ||
        movesSideways(event.target, element)
      )
        return;
      reached = false;
      gesture.down(point(event));
    };
    const onMove = (event: PointerEvent) => {
      if (!event.isPrimary) return;
      const travel = gesture.move(point(event));
      if (travel === null) return;
      const shift = Math.min(Math.max(travel, 0), FOLLOW_PX);
      element.style.setProperty("--lr-swipe", `${shift / pageZoom(element)}px`);
      element.style.setProperty(
        "--lr-swipe-share",
        String(Math.min(shift / TRAVEL_PX, 1)),
      );
      const armed = travel >= TRAVEL_PX;
      if (armed && !reached) {
        reached = true;
        navigator.vibrate?.(10);
      }
      setPhase(armed ? "armed" : "moving");
    };
    const onUp = (event: PointerEvent) => {
      if (!event.isPrimary) return;
      const release = gesture.up(point(event));
      goBack();
      if (release && release.travel >= TRAVEL_PX) latest.current?.();
    };
    element.addEventListener("pointerdown", onDown);
    element.addEventListener("pointermove", onMove);
    element.addEventListener("pointerup", onUp);
    element.addEventListener("pointercancel", goBack);
    element.addEventListener("pointerleave", goBack);
    return () => {
      element.removeEventListener("pointerdown", onDown);
      element.removeEventListener("pointermove", onMove);
      element.removeEventListener("pointerup", onUp);
      element.removeEventListener("pointercancel", goBack);
      element.removeEventListener("pointerleave", goBack);
      setPhase("ready");
    };
  }, [enabled, row]);

  useLayoutEffect(() => {
    if (phase !== "returning") return;
    let current = true;
    void exitFinished(row.current).then(() => {
      if (current) setPhase("ready");
    });
    return () => {
      current = false;
    };
  }, [phase, row]);

  return enabled ? phase : undefined;
}
