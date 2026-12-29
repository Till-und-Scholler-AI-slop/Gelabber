import { create } from "zustand";

import { readStored, writeStored } from "../lib/storage.ts";

const KEY = "gelabber.search.conversationOnly";

export const useSearchesWide = create<boolean>(() => readStored(KEY) !== "1");

export function rememberSearchesWide(wide: boolean): void {
  useSearchesWide.setState(wide, true);
  writeStored(KEY, wide ? "0" : "1");
}
