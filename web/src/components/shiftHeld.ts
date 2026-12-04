// Whether Shift is held (GEL-177): the hover bar of an own message offers
// "Löschen" then. One set of window listeners for every row that asks.

import { useSyncExternalStore } from "react";

let held = false;
const listeners = new Set<() => void>();

function set(next: boolean) {
  if (next === held) return;
  held = next;
  for (const listener of listeners) listener();
}

const onKey = (event: KeyboardEvent) => set(event.shiftKey);
// A Shift released in another window never reaches this one.
const onBlur = () => set(false);

function subscribe(listener: () => void) {
  if (listeners.size === 0) {
    // Nothing listened before: what was held then is not known.
    held = false;
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKey);
    window.addEventListener("blur", onBlur);
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("keyup", onKey);
    window.removeEventListener("blur", onBlur);
  };
}

const noSubscription = () => () => {};
const snapshot = () => held;
const never = () => false;

/** Whether Shift is down right now; always false while `enabled` is false.
 * Follows keydown/keyup on the window (`event.shiftKey`) and drops to false
 * when the window loses focus. A disabled caller does not subscribe, so
 * rows that can never use it are not drawn again on Shift. */
export function useShiftHeld(enabled: boolean): boolean {
  return useSyncExternalStore(
    enabled ? subscribe : noSubscription,
    enabled ? snapshot : never,
    never,
  );
}
