// Mentions, channels and times as one unit in a text field (GEL-336): the
// caret passes them, and an edit takes them whole. The rules are in
// messages/draftUnits.ts; this listens to the field for them.
import type { Span } from "../messages/draftLook.ts";
import { restOfCut, settled, type Before } from "../messages/draftUnits.ts";
import { writeInField } from "./fieldEdit.ts";

/** The deletions at a unit's edge that take it whole, in one step. */
const BACKWARD = ["deleteContentBackward", "deleteWordBackward"];
const FORWARD = ["deleteContentForward", "deleteWordForward"];

/** `drawn` is the draft as it was drawn last. Returns what stops it. */
export function keepUnits(
  field: HTMLTextAreaElement,
  drawn: () => { text: string; units: readonly Span[] },
): () => void {
  const ended = new AbortController();
  const { signal } = ended;
  /** The moving end before the ArrowLeft or ArrowRight just pressed, or
   * before all of it after typing, which moves on as well. */
  let cameFrom: number | null = null;
  // The pointer may still be dragging a selection.
  let pressed = false;
  let composing = false;
  /** The draft before the edit under way; null for one a script makes. */
  let before: Before | null = null;

  const now = (): Before | null => {
    const { text, units } = drawn();
    const { selectionStart: start, selectionEnd: end } = field;
    return text === field.value ? { text, units, start, end } : null;
  };
  const focus = () =>
    field.selectionDirection === "backward"
      ? field.selectionStart
      : field.selectionEnd;

  const settle = () => {
    if (pressed || composing || document.activeElement !== field) return;
    const units = now()?.units;
    if (!units?.length) return;
    const at = focus();
    const was = {
      anchor: field.selectionStart + field.selectionEnd - at,
      focus: at,
    };
    const is = settled(units, was, cameFrom);
    if (is.anchor === was.anchor && is.focus === was.focus) return;
    field.setSelectionRange(
      Math.min(is.anchor, is.focus),
      Math.max(is.anchor, is.focus),
      is.focus < is.anchor ? "backward" : "forward",
    );
  };
  const removeRest = () => {
    const rest = before && restOfCut(before, field.value, field.selectionEnd);
    before = null;
    if (rest) writeInField(field, rest.from, rest.to, rest.insert);
  };

  // In the capture phase, before React tells the suggestions of the caret.
  window.addEventListener("selectionchange", settle, { capture: true, signal });
  field.addEventListener(
    "keydown",
    (event) => {
      pressed = false;
      settle();
      const arrow = event.key === "ArrowLeft" || event.key === "ArrowRight";
      cameFrom = arrow ? focus() : null;
    },
    { signal },
  );
  field.addEventListener(
    "pointerdown",
    (event) => {
      cameFrom = null;
      pressed = event.button === 0;
    },
    { signal },
  );
  for (const type of ["pointerup", "pointercancel"])
    window.addEventListener(
      type,
      () => {
        if (!pressed) return;
        pressed = false;
        settle();
      },
      { capture: true, signal },
    );

  field.addEventListener(
    "beforeinput",
    (event) => {
      if (composing) return;
      before = now();
      if (!before || before.start !== before.end || event.isComposing) return;
      const { units, start } = before;
      const unit = BACKWARD.includes(event.inputType)
        ? units.find(({ to }) => to === start)
        : FORWARD.includes(event.inputType)
          ? units.find(({ from }) => from === start)
          : undefined;
      if (!unit || !event.cancelable) return;
      event.preventDefault();
      before = null;
      writeInField(field, unit.from, unit.to, "");
    },
    { signal },
  );
  field.addEventListener(
    "input",
    (event) => {
      if (composing) return;
      const type = event instanceof InputEvent ? event.inputType : "";
      if (type.startsWith("history")) before = null;
      if (type.startsWith("insert")) cameFrom = -1;
      removeRest();
    },
    { signal },
  );
  field.addEventListener(
    "compositionstart",
    () => {
      // A phone's keyboard selects the word it composes anew; what it keeps
      // of the word was not edited.
      const start = now();
      before = start && { ...start, start: start.end };
      composing = true;
    },
    { signal },
  );
  field.addEventListener(
    "compositionend",
    () => {
      composing = false;
      removeRest();
      settle();
    },
    { signal },
  );
  return () => ended.abort();
}
