// The arithmetic of the landing page's scroll scenes (main.ts), apart from
// the page so it can be tested.

/** How long the played progress takes to cover 63 % of the way to the
 * scroll's, in ms: wheel steps play as one fluid motion. */
export const SCROLL_LAG_MS = 120;

/** Closer than this, a followed value is its target: less than half a pixel
 * of the longest scene. */
const SETTLED = 0.0001;

/** How much of the way from `start` to `end` lies behind `at`, 0 to 1. */
export function share(at: number, start: number, end: number): number {
  if (end <= start) return at < start ? 0 : 1;
  return Math.min(1, Math.max(0, (at - start) / (end - start)));
}

/** Starts and ends gently. */
export function ease(t: number): number {
  return t * t * (3 - 2 * t);
}

/**
 * One frame of an exponential lag: `value` moves toward `target` by the
 * share of the way a time constant of `lag` ms covers in `elapsed` ms, and
 * lands on `target` once it is close.
 */
export function follow(
  value: number,
  target: number,
  elapsed: number,
  lag: number,
): number {
  const next =
    target + (value - target) * Math.exp(-Math.max(0, elapsed) / lag);
  return Math.abs(next - target) < SETTLED ? target : next;
}
