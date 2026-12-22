// For tests: the presses the shortcut sheet names, so a test drives a
// handler with the key people read there.

import {
  groupRows,
  SHORTCUT_GROUPS,
  type ShortcutId,
} from "./shortcutSheet.ts";

function row(id: ShortcutId) {
  return SHORTCUT_GROUPS.flatMap(groupRows).find((entry) => entry.id === id)!;
}

/** The row's key `n` as an event's fields, on a keyboard without ⌘. */
export function press(id: ShortcutId, n = 0) {
  const { on, with: held = [] } = row(id);
  const key = on[n]!;
  return {
    key: held.includes("shift") ? key : unshifted(key),
    altKey: held.includes("alt"),
    ctrlKey: held.includes("mod") || held.includes("ctrl"),
    metaKey: false,
    shiftKey: held.includes("shift"),
  };
}

/** The same press for `userEvent.keyboard`. */
export function typed(id: ShortcutId, n = 0): string {
  const { key, altKey, ctrlKey, shiftKey } = press(id, n);
  const held = [
    ...(ctrlKey ? ["Control"] : []),
    ...(altKey ? ["Alt"] : []),
    ...(shiftKey ? ["Shift"] : []),
  ];
  return [
    ...held.map((name) => `{${name}>}`),
    key.length === 1 ? key : `{${key}}`,
    ...held.reverse().map((name) => `{/${name}}`),
  ].join("");
}

function unshifted(key: string): string {
  return key.length === 1 ? key.toLowerCase() : key;
}
