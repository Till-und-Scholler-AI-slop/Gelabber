// Server settings: the forms with their own "Speichern". Each registers
// while it holds something unsaved (`FormActions` does it), and leaving the
// page, or closing the tab, then asks once for all of them.

import { useBlocker } from "@tanstack/react-router";
import { createContext, useContext, useEffect, useId, useState } from "react";

import { confirmAction, useConfirm } from "../components/confirm.ts";
import { discardChanges } from "../components/modalClose.ts";

export type UnsavedForms = {
  /** Says whether the form `id` holds something unsaved. */
  mark: (id: string, unsaved: boolean) => void;
  any: () => boolean;
  /** Resolves whether the page may go, asking while anything is unsaved. */
  mayLeave: () => Promise<boolean>;
  /** Takes the question back, unanswered: the page is gone. */
  withdraw: () => void;
};

export function unsavedForms(): UnsavedForms {
  const forms = new Set<string>();
  const any = () => forms.size > 0;
  let question: number | undefined;
  return {
    mark: (id, unsaved) => {
      if (unsaved) forms.add(id);
      else forms.delete(id);
    },
    any,
    mayLeave: async () => {
      if (!any()) return true;
      const answer = confirmAction(discardChanges());
      question = useConfirm.getState().pending?.id;
      return answer;
    },
    withdraw: () => {
      if (question !== undefined) useConfirm.getState().answer(question, false);
    },
  };
}

/** The page's register; `null` where a form stands on its own. */
export const UnsavedFormsContext = createContext<UnsavedForms | null>(null);

/** The register for a page, whose unsaved forms keep it open until the user
 * agrees to discard them. A move within the page, such as to a section's
 * address, leaves the forms as they are. Where the app itself has to go, as
 * when the user was removed from the server, it navigates with `ignoreBlocker`. */
export function useUnsavedForms(): UnsavedForms {
  const [forms] = useState(unsavedForms);
  useEffect(() => forms.withdraw, [forms]);
  useBlocker({
    shouldBlockFn: async ({ current, next }) =>
      current.pathname !== next.pathname && !(await forms.mayLeave()),
    enableBeforeUnload: forms.any,
  });
  return forms;
}

/** Registers the calling form with its page while `unsaved`. */
export function useUnsavedForm(unsaved: boolean): void {
  const forms = useContext(UnsavedFormsContext);
  const id = useId();
  useEffect(() => {
    forms?.mark(id, unsaved);
    return () => forms?.mark(id, false);
  }, [forms, id, unsaved]);
}
