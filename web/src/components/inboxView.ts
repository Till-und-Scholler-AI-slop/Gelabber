// What the inbox (GEL-221) shows, or `null` while it is closed. The rail's
// button, Strg/⌘+I and the overview's "{n} weitere Kanäle" open the same
// one. `serverId` narrows the unread tab to one server.
import { create } from "zustand";

export type InboxView =
  | null
  | { tab: "mentions" | "saved" | "scheduled" }
  | { tab: "unread"; serverId: string | null };

/** `opened` counts the times it opened: each time is a fresh look, also
 * while the dialog still shows its last content on the way out. */
export const useInboxView = create<{ view: InboxView; opened: number }>(() => ({
  view: null,
  opened: 0,
}));

const show = (view: InboxView) =>
  useInboxView.setState((state) => ({
    view,
    opened:
      state.view === null && view !== null ? state.opened + 1 : state.opened,
  }));

export const showInbox = (view: NonNullable<InboxView>) => show(view);
export const closeInbox = () => show(null);
/** Strg/⌘+I and the rail's button: open on the mentions, or close. */
export const toggleInbox = () =>
  show(useInboxView.getState().view === null ? { tab: "mentions" } : null);
