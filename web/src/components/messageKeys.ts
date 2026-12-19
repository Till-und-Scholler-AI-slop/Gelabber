// What single keys do to the focused message (GEL-104). Apart from the DOM,
// so it can be tested in node; MessageRow.tsx runs them with the actions its
// menu offers. How the focus gets to a message: messageListKeys.ts.

import { isMenuKey } from "./rowMenuTrigger.ts";

type Keys = {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
};

export type MessageKey =
  /** `quiet`: Shift starts the reply without mentioning the author. */
  | { does: "reply"; quiet: boolean }
  | { does: "edit" | "react" | "copy" | "menu" }
  /** `skipConfirm`: Shift deletes without asking. */
  | { does: "delete"; skipConfirm: boolean };

/** Letters count as written, so also with Caps Lock; with Strg, Alt or ⌘
 *  the keys are the browser's and the shell's. */
export function messageKey(event: Keys): MessageKey | null {
  if (event.altKey || event.ctrlKey || event.metaKey) return null;
  if (isMenuKey(event)) return { does: "menu" };
  switch (event.key) {
    case "Delete":
    case "Backspace":
      return { does: "delete", skipConfirm: event.shiftKey };
    // On some keyboards with Shift; it is the same key either way.
    case "+":
      return { does: "react" };
    case "r":
    case "R":
      return { does: "reply", quiet: event.shiftKey };
  }
  if (event.shiftKey) return null;
  switch (event.key.toLowerCase()) {
    case "e":
      return { does: "edit" };
    case "c":
      return { does: "copy" };
    default:
      return null;
  }
}
