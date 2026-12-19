// Spoiler files (GEL-112): which of the files not sent yet are one, by the
// very File as altText.ts, and whether spoilers are shown without a click.

import { createContext, useContext } from "react";

import { useInterfacePreferences } from "../interface/preferences.ts";

const marked = new WeakSet<File>();

export function isSpoiler(file: File): boolean {
  return marked.has(file);
}

export function setSpoiler(file: File, spoiler: boolean): void {
  if (spoiler) marked.add(file);
  else marked.delete(file);
}

/** The messages below are of a server where the reader has `manage_messages`. */
export const ModeratesHere = createContext(false);

/** Whether a spoiler here needs no click (Settings › Chat). */
export function useSpoilersShown(): boolean {
  const spoilers = useInterfacePreferences((state) => state.spoilers);
  const moderates = useContext(ModeratesHere);
  return spoilers === "always" || (spoilers === "moderated" && moderates);
}
