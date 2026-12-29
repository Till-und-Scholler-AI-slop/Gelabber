import type { KeyboardEvent } from "react";

/** Moves between a menu's entries with the arrow keys, Pos1 and Ende. */
export function moveFocus(event: KeyboardEvent<HTMLElement>) {
  const entries = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitem"]:not(:disabled)',
    ),
  ];
  const at = entries.indexOf(document.activeElement as HTMLElement);
  const next =
    event.key === "ArrowDown" || event.key === "ArrowRight"
      ? (at + 1) % entries.length
      : event.key === "ArrowUp" || event.key === "ArrowLeft"
        ? (at - 1 + entries.length) % entries.length
        : event.key === "Home"
          ? 0
          : event.key === "End"
            ? entries.length - 1
            : null;
  if (next === null || entries.length === 0) return;
  event.preventDefault();
  entries[next]?.focus();
}

/** Up, down, Home and End walk the entries of a voice menu. */
export function walkItems(event: KeyboardEvent<HTMLElement>): void {
  if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
  const items = [
    ...event.currentTarget.querySelectorAll<HTMLElement>(
      '[role="menuitemradio"], [role="menuitem"], [role="menuitemcheckbox"]',
    ),
  ];
  event.preventDefault();
  const at = items.indexOf(document.activeElement as HTMLElement);
  const down = event.key === "ArrowDown";
  // With the focus on no entry, ↓ goes to the first and ↑ to the last.
  const next =
    event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : at === -1
          ? down
            ? 0
            : items.length - 1
          : (at + (down ? 1 : -1) + items.length) % items.length;
  items[next]?.focus();
}
