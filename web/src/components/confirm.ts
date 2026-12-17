// In-app replacement for `window.confirm`: themed, and the same in the
// browser, the PWA and the desktop webviews. Rendered by `<ConfirmHost />`.

import type { ReactNode } from "react";
import { create } from "zustand";

export type ConfirmRequest = {
  title: string;
  message?: string;
  /** More under the message, such as an address and a checkbox. */
  details?: ReactNode;
  confirmLabel: string;
  tone?: "danger" | "neutral";
  /** A second way to go on, beside the confirm button. */
  alternateLabel?: string;
};

/** The confirm button (`true`), the alternate one, or neither (`false`):
 * cancel, Escape, or a newer question. */
export type ConfirmAnswer = boolean | "alternate";

type Pending = ConfirmRequest & {
  id: number;
  resolve: (answer: ConfirmAnswer) => void;
};

type ConfirmState = {
  pending: Pending | null;
  ask: (request: ConfirmRequest) => Promise<ConfirmAnswer>;
  answer: (id: number, answer: ConfirmAnswer) => void;
};

let nextId = 1;

export const useConfirm = create<ConfirmState>((set, get) => ({
  pending: null,
  ask: (request) =>
    new Promise<ConfirmAnswer>((resolve) => {
      // One question at a time: a new one cancels the one still open.
      get().pending?.resolve(false);
      set({ pending: { ...request, id: nextId++, resolve } });
    }),
  answer: (id, answer) => {
    const pending = get().pending;
    if (!pending || pending.id !== id) return;
    set({ pending: null });
    pending.resolve(answer);
  },
}));

/** Resolves `true` once the user confirms, `false` on cancel or Escape. */
export async function confirmAction(
  request: Omit<ConfirmRequest, "alternateLabel">,
): Promise<boolean> {
  return (await useConfirm.getState().ask(request)) === true;
}

/** A question with two ways to go on: resolves `true` for the confirm
 * button, `"alternate"` for the other, `false` on cancel or Escape. */
export function chooseAction(
  request: ConfirmRequest & { alternateLabel: string },
): Promise<ConfirmAnswer> {
  return useConfirm.getState().ask(request);
}
