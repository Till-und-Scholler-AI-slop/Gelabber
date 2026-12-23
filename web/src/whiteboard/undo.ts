// The own steps on the open whiteboard that can be undone (§3).

import type { Shape } from "./elements.ts";

/** An element's place and look, to put it back as it was. */
export type Kept = { id: string; shape: Shape; z: number };

export type Step =
  | { kind: "added"; ids: readonly string[] }
  | { kind: "erased"; elements: readonly Kept[] }
  | { kind: "changed"; before: Kept };

/** How an element shall be: like this, or gone. */
export type Write = Kept | { id: string; shape: null };

export const UNDO_STEPS = 50;

export const withStep = (steps: readonly Step[], step: Step): Step[] =>
  [...steps, step].slice(-UNDO_STEPS);

function writesOf(step: Step, there: (id: string) => boolean): Write[] {
  switch (step.kind) {
    case "added":
      return step.ids.filter(there).map((id) => ({ id, shape: null }));
    case "erased":
      return step.elements.filter(({ id }) => !there(id));
    case "changed":
      return there(step.before.id) ? [step.before] : [];
  }
}

/** Undoes the last step that still changes something; those over it, whose
 * elements are gone, go too. */
export function undo(
  steps: readonly Step[],
  there: (id: string) => boolean,
): { steps: readonly Step[]; writes: Write[] } {
  for (let left = steps.length - 1; left >= 0; left -= 1) {
    const writes = writesOf(steps[left], there);
    if (writes.length > 0) return { steps: steps.slice(0, left), writes };
  }
  return { steps: [], writes: [] };
}
