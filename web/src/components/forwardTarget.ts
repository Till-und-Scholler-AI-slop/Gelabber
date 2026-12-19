// The forward dialog is one for the whole app, drawn by `<ForwardHost />`:
// the row it was opened from can scroll out of the list meanwhile.

import { create } from "zustand";

/** The message being forwarded, as the dialog shows it. */
export type ForwardTarget = {
  id: string;
  /** Its conversation's address (`appLinks.conversationPath`). */
  path: string;
  author: string;
  /** Its text, or the names of its files. */
  excerpt: string;
  /** It has files: a target has to take them. */
  files: boolean;
  /** Nothing but text goes into a message request. */
  textOnly: boolean;
};

export const useForwardTarget = create<{ target: ForwardTarget | null }>(
  () => ({ target: null }),
);

export const openForward = (target: ForwardTarget) =>
  useForwardTarget.setState({ target });

export const closeForward = () => useForwardTarget.setState({ target: null });
