// What is open of the bookmarks (GEL-120): the saved messages, a tab of the
// inbox, and the question when to remind of a message, which its menu and
// its row in the list ask.

import { create } from "zustand";

import { closeInbox, showInbox } from "../components/inboxView.ts";

type Dialogs = {
  /** `at`: the reminder the message has. */
  remind: { messageId: string; at: string | null } | null;
};

const CLOSED: Dialogs = { remind: null };

export const useBookmarkDialogs = create<Dialogs>(() => CLOSED);

export const openSaved = () => showInbox({ tab: "saved" });
export const closeSaved = closeInbox;
export const askReminder = (messageId: string, at: string | null) =>
  useBookmarkDialogs.setState({ remind: { messageId, at } });
export const closeReminder = () => useBookmarkDialogs.setState(CLOSED);
