export type ScrollPosition = {
  top: number;
  height: number;
  viewport: number;
};

export const endDistance = (position: ScrollPosition) =>
  position.height - position.top - position.viewport;

/** Within this many pixels the list is at its end ("at latest"). */
export const AT_END = 16;

/** Closer than this, the list stands at its very end: scroll positions may
 * be fractional. */
const AT_VERY_END = 1;

/**
 * Whether the list came to stand at its end between `previous` and
 * `current`: it was away from the end and now is at it, by a move of the
 * reader's, a script's or the layout's (a taller window, a closed keyboard,
 * a reply bar that went away). Where the list stands decides, not who moved
 * it: the newest message is on screen, so the list is at its end (GEL-464).
 * It arrives from farther than AT_END to within it, or from above its very
 * end to the very end (AT_VERY_END): a reader a nudge above the end, whose
 * move up unpinned the list (GEL-461), is at the end once a closing
 * keyboard brings the list there. A move up never lands at the very end, so
 * a small one stays the reader's; a move down to it is pinned anyway
 * (scrollEndIntent). A list with no visible height (hidden) stands nowhere.
 */
export function reachesEnd(
  previous: ScrollPosition | null,
  current: ScrollPosition,
): boolean {
  if (
    previous === null ||
    previous.viewport <= AT_END ||
    current.viewport <= AT_END
  )
    return false;
  const before = endDistance(previous),
    after = endDistance(current);
  return (
    (before > AT_END && after <= AT_END) ||
    (before >= AT_VERY_END && after < AT_VERY_END)
  );
}

/**
 * Whether the list is pinned to its end after a scroll from `previous` to
 * `current`. A scroll in which the height or the visible height changed may
 * be the layout's alone (a clamp, a row measured above the reader), and those
 * are no new reading intent: the old value stays, so a picture loading under
 * a reader at the end keeps them there. (A list the layout brings to its end
 * is at the end all the same: reachesEnd, in useMessageScroll.) Two
 * exceptions:
 *
 * - `byReader`: the reader moved the list themselves (the scrollbar), so the
 *   move counts whatever else changed;
 * - moves the layout cannot make. A clamp leaves the list exactly at its
 *   end; a row measured above the reader moves the list and its end alike,
 *   and only while the list is not pinned (useMessageScroll). So a move down
 *   to the end (within AT_END: in the same frame the visible height may
 *   still change) is at the end, however it got there (GEL-456), and a move
 *   up that ends away from the end leaves it (GEL-461).
 */
export function scrollEndIntent(
  pinned: boolean,
  previous: ScrollPosition | null,
  current: ScrollPosition,
  byReader = false,
): boolean {
  if (!previous) return pinned;
  const moved = current.top - previous.top;
  if (
    !byReader &&
    (previous.height !== current.height ||
      previous.viewport !== current.viewport)
  )
    return moved > 0 &&
      endDistance(previous) > AT_END &&
      endDistance(current) <= AT_END
      ? true
      : moved < 0 && endDistance(current) > AT_END
        ? false
        : pinned;
  if (moved < 0) return false;
  if (moved > 0 && endDistance(current) < 96) return true;
  return pinned;
}
