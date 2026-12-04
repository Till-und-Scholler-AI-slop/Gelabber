// What Enter does in the composer. All of its rules live in `enterSends`
// (GEL-143 the open code block, GEL-185 the on-screen keyboard; keep further
// ones in the same function).

const FENCE = "```";

/**
 * Whether `caret` is inside a ``` code block that is not closed before it,
 * reading the text as the message markdown does (messages/markdown.ts): a
 * backslash outside a block escapes the next character.
 */
export function inOpenFence(text: string, caret: number): boolean {
  let open = false;
  let i = 0;
  while (i < caret) {
    if (!open && text[i] === "\\") {
      i += 2;
      continue;
    }
    if (i + FENCE.length <= caret && text.startsWith(FENCE, i)) {
      open = !open;
      i += FENCE.length;
      continue;
    }
    i += 1;
  }
  return open;
}

export type EnterPress = {
  shiftKey: boolean;
  isComposing: boolean;
  /** KeyboardEvent.code: "" or "Unidentified" from an on-screen keyboard. */
  code: string;
  /** Whether `(pointer: coarse)` matches now. */
  coarsePointer: boolean;
};

/**
 * Whether this Enter came from a touch device's on-screen keyboard, which
 * names no physical key. A keyboard attached to the device always does.
 */
export function fromOnScreenKeyboard(
  press: Pick<EnterPress, "code" | "coarsePointer">,
): boolean {
  return (
    press.coarsePointer && (press.code === "" || press.code === "Unidentified")
  );
}

/**
 * Whether a press of Enter sends the draft. Otherwise the field keeps the
 * key: on an on-screen keyboard, with Shift or inside an open code block it
 * breaks the line, and the Enter that ends an input method's composition
 * only ends that.
 */
export function enterSends(
  press: EnterPress,
  text: string,
  caret: number,
): boolean {
  if (fromOnScreenKeyboard(press)) return false;
  if (press.shiftKey || press.isComposing) return false;
  return !inOpenFence(text, caret);
}
