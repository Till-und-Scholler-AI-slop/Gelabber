// One finger dragging something one way: a message to the left to answer it
// (useSwipeToReply.ts), a bottom sheet down to close it (ui/useSheetDrag.ts).
// Only the decisions, apart from the DOM so they can be tested in node.

import { LONG_PRESS_SLOP } from "./longPress.ts";

/** How much further along its own axis than across it a drag has to go. */
const DOMINANCE = 1.5;
/** The last stretch of a drag that says how fast it was let go. */
const RELEASE_MS = 100;

/** Where the finger is, and when (ms). */
export type SwipePoint = { x: number; y: number; at: number };

/** How far a drag went its way when the finger left (px; negative beyond
 * the start), and how fast it still was (px/ms). */
export type Release = { travel: number; speed: number };

type Way = { x: number; y: number };

/** Whether a finger on its way `from` where it landed moves clearly sideways, or null
 * while it went too little to tell. */
export function goesSideways(from: Way, to: Way): boolean | null {
  const dx = Math.abs(to.x - from.x);
  const dy = Math.abs(to.y - from.y);
  if (Math.hypot(dx, dy) <= LONG_PRESS_SLOP) return null;
  return dx >= DOMINANCE * dy;
}

/**
 * Follows one finger. The first `LONG_PRESS_SLOP` px decide: a drag clearly
 * `towards` its side is a swipe, any other is not until the finger lands
 * again. The same distance ends a long press and a tap, so one finger never
 * does two things. With `within`, a finger that rested that long (ms) first
 * starts no swipe either.
 */
export function swipeGesture({
  towards,
  within = Infinity,
}: {
  towards: "left" | "down";
  within?: number;
}) {
  let start: SwipePoint | null = null;
  let swiping = false;
  let recent: { travel: number; at: number }[] = [];
  const cancel = () => {
    start = null;
    swiping = false;
    recent = [];
  };
  /** How far the swipe is, or null while the drag is none. */
  const move = (point: SwipePoint): number | null => {
    if (!start) return null;
    const dx = point.x - start.x;
    const dy = point.y - start.y;
    const [along, across] = towards === "left" ? [-dx, dy] : [dy, dx];
    if (!swiping) {
      if (point.at - start.at >= within) {
        cancel();
        return null;
      }
      if (Math.hypot(dx, dy) <= LONG_PRESS_SLOP) return null;
      if (along < DOMINANCE * Math.abs(across)) {
        cancel();
        return null;
      }
      swiping = true;
    }
    recent = recent.filter(({ at }) => point.at - at <= RELEASE_MS);
    recent.push({ travel: along, at: point.at });
    return along;
  };
  return {
    down(point: SwipePoint) {
      cancel();
      start = point;
    },
    move,
    /** The finger left; null when this was no swipe. */
    up(point: SwipePoint): Release | null {
      const travel = move(point);
      const [first] = recent;
      cancel();
      if (travel === null || !first) return null;
      const time = point.at - first.at;
      return { travel, speed: time > 0 ? (travel - first.travel) / time : 0 };
    },
    /** The browser took over, a second finger came, or what is dragged goes. */
    cancel,
  };
}

/** A sheet dragged this far (px) closes, a low one after a third of it. */
const CLOSE_PX = 120;
/** And after any distance when let go this fast (px/ms). */
const FLICK_SPEED = 0.5;

/** Whether a sheet `height` px high that was dragged down closes. */
export function closesSheet(
  { travel, speed }: Release,
  height: number,
): boolean {
  return (
    travel >= Math.min(CLOSE_PX, height / 3) ||
    (travel > 0 && speed >= FLICK_SPEED)
  );
}
