import { create } from "zustand";

const KEY = "gelabber.search.conversationOnly";

function load(): boolean {
  try {
    return localStorage.getItem(KEY) !== "1";
  } catch {
    return true;
  }
}

export const useSearchesWide = create<boolean>(() => load());

export function rememberSearchesWide(wide: boolean): void {
  useSearchesWide.setState(wide, true);
  try {
    localStorage.setItem(KEY, wide ? "0" : "1");
  } catch {
    /* Storage can be blocked; the choice still holds for this tab. */
  }
}
