// Formatting of the text selected in the composer and the edit field
// (GEL-333): Strg/⌘+B, +I and +U, and the bar with all formats. With a mouse
// the bar stands above the selection; on a touch screen, where the system's
// own selection menu is there, a button opens it above the field.
import { useRef, useState, type KeyboardEvent, type RefObject } from "react";

import {
  FORMATS,
  toggleFormat,
  type Draft,
  type Format,
} from "../messages/formatting.ts";
import { FloatingBar, FormatButtons, FormatToggle } from "./FormattingBar.tsx";
import { FORMAT_KEYS, isMac } from "./shellShortcuts.ts";

const draftOf = (input: HTMLTextAreaElement): Draft => ({
  text: input.value,
  start: input.selectionStart,
  end: input.selectionEnd,
});

/** `docked` goes above the field and `button` beside it, both only on a
 * touch screen; `floating` right after the field, in a box that is its
 * offset parent. */
export function useFormatting(input: RefObject<HTMLTextAreaElement | null>) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [open, setOpen] = useState(false);
  const bar = useRef<HTMLDivElement>(null);

  const apply = (format: Format) => {
    const field = input.current;
    if (!field) return;
    replaceDraft(field, toggleFormat(draftOf(field), format));
    track(field);
  };
  const track = (field: HTMLTextAreaElement) => setDraft(draftOf(field));

  /** True when the key was a formatting shortcut. */
  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>): boolean => {
    const format = formatKey(event);
    if (!format || event.nativeEvent.isComposing) return false;
    const { selectionStart, selectionEnd } = event.currentTarget;
    const selected = selectionStart !== selectionEnd;
    // Without a selection the inbox opens (shellShortcuts.ts).
    if (format === "italic" && !selected) return false;
    // Also without one: no bookmarks bar, no page source.
    event.preventDefault();
    if (selected) apply(format);
    return true;
  };
  const onBlur = (event: { relatedTarget: EventTarget | null }) => {
    if (!bar.current?.contains(event.relatedTarget as Node | null))
      setDraft(null);
  };

  const buttons = <FormatButtons draft={draft} onPick={apply} />;
  return {
    onKeyDown,
    onBlur,
    track,
    /** For a field that goes away without a blur. */
    close: () => setDraft(null),
    floating:
      draft && /\S/.test(draft.text.slice(draft.start, draft.end)) ? (
        <FloatingBar ref={bar} input={input} draft={draft} onBlur={onBlur}>
          {buttons}
        </FloatingBar>
      ) : null,
    docked: open ? <div className="lr-format-dock">{buttons}</div> : null,
    button: <FormatToggle open={open} onToggle={() => setOpen(!open)} />,
  };
}

/** ⌘ on a Mac, where Ctrl+B moves the caret, and Strg elsewhere. */
function formatKey(event: KeyboardEvent): Format | null {
  const mod = isMac()
    ? event.metaKey && !event.ctrlKey
    : event.ctrlKey && !event.metaKey;
  if (!mod || event.altKey || event.shiftKey) return null;
  const key = event.key.toUpperCase();
  return FORMATS.find((format) => FORMAT_KEYS[format] === key) ?? null;
}

/** Writes the draft as typing would, so the field's undo takes it back. */
function replaceDraft(input: HTMLTextAreaElement, next: Draft) {
  const was = input.value;
  input.focus();
  if (was !== next.text) {
    const shorter = Math.min(was.length, next.text.length);
    let from = 0;
    while (from < shorter && was[from] === next.text[from]) from += 1;
    let tail = 0;
    while (
      tail < shorter - from &&
      was[was.length - 1 - tail] === next.text[next.text.length - 1 - tail]
    )
      tail += 1;
    const insert = next.text.slice(from, next.text.length - tail);
    input.setSelectionRange(from, was.length - tail);
    // Deprecated, and still the only way to keep the undo history.
    if (
      !document.execCommand(insert ? "insertText" : "delete", false, insert)
    ) {
      input.setRangeText(insert);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }
  }
  input.setSelectionRange(next.start, next.end);
}
