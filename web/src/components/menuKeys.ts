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
