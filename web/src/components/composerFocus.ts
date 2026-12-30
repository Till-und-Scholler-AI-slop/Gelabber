// Where the keyboard goes for the composer (GEL-143): into it when a
// conversation opens, and with a letter typed while nothing else has focus.
// The one composer on the page registers its field here, so the shell's key
// handler can reach it.

import { modalOpen } from "../voice/stage.ts";
import { typesText } from "./shellShortcuts.ts";

/** What a shortcut opens in the composer: its emoji picker, its GIF search
 * or the file dialog (GEL-210). */
export type ComposerTool = "emoji" | "gif" | "attach";

let field: HTMLTextAreaElement | null = null;
let openTool: ((tool: ComposerTool) => void) | null = null;

/** Registers the composer's field and what opens its tools while it is
 * shown; returns the undo. */
export function registerComposer(
  next: HTMLTextAreaElement,
  open: (tool: ComposerTool) => void,
): () => void {
  field = next;
  openTool = open;
  return () => {
    if (field !== next) return;
    field = null;
    openTool = null;
  };
}

/** Opens a tool of the open conversation's composer; without one, nothing. */
export function openComposerTool(tool: ComposerTool): void {
  openTool?.(tool);
}

/** Moves the keyboard into the composer; false where none is shown. */
export function focusComposer(): boolean {
  if (!field?.isConnected) return false;
  field.focus({ preventScroll: true });
  return document.activeElement === field;
}

/** A field the user writes in: the keyboard is not taken from it. */
function editable(element: Element): boolean {
  return (
    element instanceof HTMLInputElement ||
    element instanceof HTMLTextAreaElement ||
    element instanceof HTMLSelectElement ||
    (element instanceof HTMLElement && element.isContentEditable)
  );
}

/** A field with text in it: keys that select or move the caret there are
 * its own. */
export function holdsText(element: Element | null): boolean {
  if (
    element instanceof HTMLInputElement ||
    element instanceof HTMLTextAreaElement
  )
    return element.value !== "";
  return (
    element instanceof HTMLElement &&
    element.isContentEditable &&
    element.textContent !== ""
  );
}

/**
 * Whether opening a conversation may move the keyboard into its composer:
 * with a mouse or keyboard, not on a touch screen, where the on-screen
 * keyboard would open; and not away from a dialog, an open menu or another
 * field, such as the search.
 */
export function mayFocusOnOpen(target: Window & typeof globalThis): boolean {
  if (target.matchMedia("(pointer: coarse)").matches) return false;
  const doc = target.document;
  if (modalOpen(doc)) return false;
  const active = doc.activeElement;
  // Focus that leaves an open menu closes it.
  if (active?.closest('.ui-popover[data-state="open"]')) return false;
  return !active || active === field || !editable(active);
}

/**
 * Whether a letter typed now belongs to the composer: nothing else has the
 * keyboard, that is the page itself, a link of the sidebars that opened
 * the conversation, or the Live in front. Buttons, rows and fields keep
 * their keys.
 */
export function typesIntoComposer(doc: Document): boolean {
  if (modalOpen(doc)) return false;
  const active = doc.activeElement;
  if (!active || active === doc.body || active === doc.documentElement)
    return true;
  // A call that rings took the focus nothing else had (RingNotices.tsx).
  if (active.matches('.ui-message-toast [role="alertdialog"]')) return true;
  // A Live that was pressed (GEL-218): it uses its zoom keys itself.
  if (active.matches(".voice-video-tile[data-zoomable]"))
    return doc.fullscreenElement === null;
  return (
    active instanceof HTMLAnchorElement && active.closest("nav, aside") !== null
  );
}

/**
 * Hands the composer a letter typed while nothing has the keyboard; the
 * shell listens with it while the workspace is open. A key something else
 * used first (the stage's F, push-to-talk, a row's own keys) stays where it was:
 * the decision waits until the key has passed every listener, like the
 * shell's shortcuts (useShellShortcuts). Moved there before the key is
 * done, the letter lands in the composer. Returns the undo.
 */
export function forwardTypingToComposer(): () => void {
  const onCapture = (event: KeyboardEvent) => {
    if (
      event.repeat ||
      event.isComposing ||
      !typesText({
        key: event.key,
        altKey: event.altKey,
        ctrlKey: event.ctrlKey,
        metaKey: event.metaKey,
        shiftKey: event.shiftKey,
        altGraph: event.getModifierState("AltGraph"),
      })
    )
      return;
    const late = (bubbled: KeyboardEvent) => {
      window.removeEventListener("keydown", late);
      if (bubbled !== event || event.defaultPrevented) return;
      if (typesIntoComposer(document)) focusComposer();
    };
    window.addEventListener("keydown", late);
  };
  window.addEventListener("keydown", onCapture, true);
  return () => window.removeEventListener("keydown", onCapture, true);
}
