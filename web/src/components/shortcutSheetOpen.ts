// Whether the shortcut sheet is open: Strg/⌘+/ and the account menu's
// "Tastenkürzel" open the same one.
import { create } from "zustand";

export const useShortcutSheetOpen = create<{ open: boolean }>(() => ({
  open: false,
}));

export const openShortcutSheet = () =>
  useShortcutSheetOpen.setState({ open: true });
export const closeShortcutSheet = () =>
  useShortcutSheetOpen.setState({ open: false });
