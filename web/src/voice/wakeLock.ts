// Keeps the screen on while a received picture plays (a Live or a camera,
// GEL-152), and on a phone for the whole call. The browser drops the lock
// whenever the page is hidden, so it is requested again when the page comes
// back.

import { useEffect } from "react";

/** Why the screen stays on. A call alone keeps only a touch device awake: a
 * desktop computer may blank its screen during talk. A picture someone
 * watches keeps every device awake. */
export type WakeReason = "call" | "picture";

/** The page's one lock and how many hold it: a call and each picture. */
type Hold = { holders: number; stop: () => void };
const holds = new WeakMap<Window, Hold>();

/** Keeps the screen on for `reason` until the returned function runs. */
export function keepScreenAwake(
  target: Window,
  reason: WakeReason,
): () => void {
  // Missing in older browsers: nothing to hold.
  if (!("wakeLock" in target.navigator)) return () => {};
  if (reason === "call" && !target.matchMedia("(pointer: coarse)").matches)
    return () => {};
  let hold = holds.get(target);
  if (!hold) {
    hold = { holders: 0, stop: requestLock(target) };
    holds.set(target, hold);
  }
  hold.holders += 1;
  const held = hold;
  let done = false;
  return () => {
    if (done) return;
    done = true;
    held.holders -= 1;
    if (held.holders > 0) return;
    holds.delete(target);
    held.stop();
  };
}

/** Holds a screen wake lock while the page is visible. */
function requestLock(target: Window): () => void {
  const page = target.document;
  let lock: WakeLockSentinel | null = null;
  let requesting = false;
  let stopped = false;

  const acquire = () => {
    if (stopped || lock || requesting || page.visibilityState !== "visible")
      return;
    requesting = true;
    target.navigator.wakeLock.request("screen").then(
      (sentinel) => {
        requesting = false;
        if (stopped) {
          void sentinel.release().catch(() => {});
          return;
        }
        lock = sentinel;
        sentinel.addEventListener("release", () => {
          if (lock === sentinel) lock = null;
        });
      },
      () => {
        // Refused, e.g. by a battery saver: the call works without it.
        requesting = false;
      },
    );
  };

  page.addEventListener("visibilitychange", acquire);
  acquire();
  return () => {
    stopped = true;
    page.removeEventListener("visibilitychange", acquire);
    void lock?.release().catch(() => {});
    lock = null;
  };
}

/** A phone's screen stays on for the whole call. */
export function useCallWakeLock(active: boolean): void {
  useEffect(
    () => (active ? keepScreenAwake(window, "call") : undefined),
    [active],
  );
}

/** The screen stays on while a tile plays a picture received from someone
 * else. The own camera or Live is a preview and keeps nothing awake. */
export function usePictureWakeLock(playing: boolean): void {
  useEffect(
    () => (playing ? keepScreenAwake(window, "picture") : undefined),
    [playing],
  );
}
