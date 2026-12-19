/** Writes `text` over `[from, to)` of the field as typing would: the field's
 * undo takes it back, and its `input` listeners hear of it. */
export function writeInField(
  field: HTMLTextAreaElement,
  from: number,
  to: number,
  text: string,
): void {
  field.setSelectionRange(from, to);
  // Deprecated, and still the only way to keep the undo history.
  if (document.execCommand(text ? "insertText" : "delete", false, text)) return;
  field.setRangeText(text, from, to, "end");
  field.dispatchEvent(new Event("input", { bubbles: true }));
}
