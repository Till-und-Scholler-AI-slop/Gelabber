// Whether the list of scheduled messages is open: the line above the
// composer and the account menu open the same one.

import { create } from "zustand";

export const useScheduledDialog = create<{ open: boolean }>(() => ({
  open: false,
}));

export const openScheduled = () => useScheduledDialog.setState({ open: true });
export const closeScheduled = () =>
  useScheduledDialog.setState({ open: false });
