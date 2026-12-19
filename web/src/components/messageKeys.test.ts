import { describe, expect, it } from "vitest";

import { messageKey } from "./messageKeys.ts";

const press = (
  key: string,
  held: Partial<
    Record<"altKey" | "ctrlKey" | "metaKey" | "shiftKey", boolean>
  > = {},
) =>
  messageKey({
    key,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    ...held,
  });
const shift = { shiftKey: true };

describe("keys on the focused message (GEL-104)", () => {
  it("replies, edits, reacts, copies, deletes and opens the menu", () => {
    expect(press("r")).toEqual({ does: "reply", quiet: false });
    expect(press("e")).toEqual({ does: "edit" });
    expect(press("+")).toEqual({ does: "react" });
    expect(press("c")).toEqual({ does: "copy" });
    for (const key of ["Delete", "Backspace"])
      expect(press(key)).toEqual({ does: "delete", skipConfirm: false });
    expect(press("ContextMenu")).toEqual({ does: "menu" });
    expect(press("F10", shift)).toEqual({ does: "menu" });
  });

  it("takes Shift as the actions' own shortcut", () => {
    expect(press("R", shift)).toEqual({ does: "reply", quiet: true });
    for (const key of ["Delete", "Backspace"])
      expect(press(key, shift)).toEqual({ does: "delete", skipConfirm: true });
    // "+" is Shift+"=" on an English keyboard.
    expect(press("+", shift)).toEqual({ does: "react" });
    expect(press("E", shift)).toBeNull();
    expect(press("C", shift)).toBeNull();
  });

  it("works with Caps Lock", () => {
    expect(press("R")).toEqual({ does: "reply", quiet: false });
    expect(press("E")).toEqual({ does: "edit" });
    expect(press("C")).toEqual({ does: "copy" });
  });

  it("leaves keys with Strg, Alt or ⌘ and all others alone", () => {
    for (const held of [{ ctrlKey: true }, { altKey: true }, { metaKey: true }])
      for (const key of ["r", "e", "c", "+", "Delete", "Backspace"])
        expect(press(key, held)).toBeNull();
    for (const key of ["x", "F10", "Enter", "ArrowUp", " "])
      expect(press(key)).toBeNull();
  });
});
