// A theme tried on: shown across the whole app while the user looks around in
// it, but never written to the account, this device or the first-paint cache
// until they keep it. The editor's draft sits beside it, so that a draft
// tried on follows its edits and is still there after a look at a channel.

import { create } from "zustand";

import type { ThemeDefinition } from "./model.ts";

export type Preview =
  /** From the gallery: a theme's id, or "system". */
  | { kind: "listed"; id: string }
  /** From a file in a chat. */
  | { kind: "file"; theme: ThemeDefinition }
  /** The editor's draft. */
  | { kind: "draft" };

export type Draft = {
  theme: ThemeDefinition;
  /** What it started from; null for a new theme, which always counts as
   * changed. */
  saved: ThemeDefinition | null;
};

export const useThemePreview = create<{
  preview: Preview | null;
  draft: Draft | null;
}>(() => ({ preview: null, draft: null }));

export function previewTheme(preview: Preview): void {
  useThemePreview.setState({ preview });
}

export function endThemePreview(): void {
  useThemePreview.setState({ preview: null });
}

/** Opens `theme` in the editor, in place of a theme tried on. */
export function openDraft(
  theme: ThemeDefinition,
  saved: ThemeDefinition | null,
): void {
  useThemePreview.setState({ preview: null, draft: { theme, saved } });
}

export function editDraft(theme: ThemeDefinition): void {
  useThemePreview.setState(({ draft }) =>
    draft ? { draft: { ...draft, theme } } : {},
  );
}

/** Drops the draft, and the look at the app in it. */
export function closeDraft(): void {
  useThemePreview.setState(({ preview }) => ({
    draft: null,
    preview: preview?.kind === "draft" ? null : preview,
  }));
}

export function draftChanged(draft: Draft | null): boolean {
  return (
    draft !== null &&
    JSON.stringify(draft.theme) !== JSON.stringify(draft.saved)
  );
}

/** Another account, or none: it has nothing to do with either. */
export function forgetThemePreview(): void {
  useThemePreview.setState({ preview: null, draft: null });
}

/** The preview, unless it is the theme in use already: a sync or another
 * device may have made it that. */
export function previewOver(
  preview: Preview | null,
  active: string,
): Preview | null {
  return preview?.kind === "listed" && preview.id === active ? null : preview;
}

/** The theme a preview brings along; null for one of the gallery's. */
export function previewDefinition(
  preview: Preview | null,
  draft: Draft | null,
): ThemeDefinition | null {
  if (preview?.kind === "file") return preview.theme;
  return preview?.kind === "draft" ? (draft?.theme ?? null) : null;
}

/** Whether this Esc press is the preview's, for whoever has the key before the
 * bar's own listener. */
export function previewTakesEscape(event: KeyboardEvent): boolean {
  return (
    useThemePreview.getState().preview !== null &&
    escapeEndsPreview(
      event,
      document.querySelector("dialog:modal, details[open]") !== null,
    )
  );
}

/** Whether an Esc press ends the preview: not when something nearer used it,
 * or a dialog or menu is open. In the message field it does. */
export function escapeEndsPreview(
  event: Pick<
    KeyboardEvent,
    | "key"
    | "defaultPrevented"
    | "isComposing"
    | "shiftKey"
    | "ctrlKey"
    | "metaKey"
    | "altKey"
    | "target"
  >,
  somethingOpen: boolean,
): boolean {
  return (
    event.key === "Escape" &&
    !event.defaultPrevented &&
    !event.isComposing &&
    !event.shiftKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !somethingOpen &&
    (event.target as Partial<Element> | null)?.tagName !== "SELECT"
  );
}
