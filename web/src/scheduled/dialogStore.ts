// The scheduled messages are a tab of the inbox: the line above the composer
// and the account menu open the same one.

import { closeInbox, showInbox } from "../components/inboxView.ts";

export const openScheduled = () => showInbox({ tab: "scheduled" });
export const closeScheduled = closeInbox;
