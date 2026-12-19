// What is open of the bookmarks (GEL-120): the "Saved" list, and the question
// when to remind of a message, which its menu and its row in the list ask.

import { create } from "zustand";

type Dialogs = {
  list: boolean;
  /** `at`: the reminder the message has. */
  remind: { messageId: string; at: string | null } | null;
};

const CLOSED: Dialogs = { list: false, remind: null };

export const useBookmarkDialogs = create<Dialogs>(() => CLOSED);

export const openSaved = () => useBookmarkDialogs.setState({ list: true });
export const closeSaved = () => useBookmarkDialogs.setState({ list: false });
export const askReminder = (messageId: string, at: string | null) =>
  useBookmarkDialogs.setState({ remind: { messageId, at } });
export const closeReminder = () =>
  useBookmarkDialogs.setState({ remind: null });
export const closeBookmarkDialogs = () => useBookmarkDialogs.setState(CLOSED);
