import { afterEach, beforeEach, expect, it } from "vitest";

import { mayFocusOnOpen, typesIntoComposer } from "./composerFocus.ts";

const dialog = document.createElement("dialog");
beforeEach(() => document.body.append(dialog));
afterEach(() => dialog.remove());

it("leaves the keyboard to an open dialog, not to one beside the page", () => {
  const free = () => {
    // Opening a dialog focuses it; only the dialog itself counts here.
    (document.activeElement as HTMLElement).blur();
    return [mayFocusOnOpen(window), typesIntoComposer(document)];
  };
  expect(free()).toEqual([true, true]);
  dialog.show();
  expect(free()).toEqual([true, true]);
  dialog.close();
  dialog.showModal();
  expect(free()).toEqual([false, false]);
});
