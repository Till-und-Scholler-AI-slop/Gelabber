import { expect, it } from "vitest";

import type { Shape } from "./elements.ts";
import { undo, UNDO_STEPS, withStep, type Step } from "./undo.ts";

const shape: Shape = {
  kind: "note",
  data: { color: "text", x: 0, y: 0, text: "Hallo" },
};
const kept = (id: string) => ({ id, shape, z: 3 });
const on =
  (...ids: string[]) =>
  (id: string) =>
    ids.includes(id);

it("removes what was new, in one step", () => {
  const steps: Step[] = [{ kind: "added", ids: ["a", "b"] }];
  expect(undo(steps, on("a", "b"))).toEqual({
    steps: [],
    writes: [
      { id: "a", shape: null },
      { id: "b", shape: null },
    ],
  });
});

it("puts everything back that one drag erased, in its old place", () => {
  const steps: Step[] = [{ kind: "erased", elements: [kept("a"), kept("b")] }];
  expect(undo(steps, on()).writes).toEqual([kept("a"), kept("b")]);
});

it("restores what an element was before a change", () => {
  const steps: Step[] = [{ kind: "changed", before: kept("a") }];
  expect(undo(steps, on("a")).writes).toEqual([kept("a")]);
});

it("skips steps whose element is gone meanwhile", () => {
  const steps: Step[] = [
    { kind: "added", ids: ["a"] },
    { kind: "changed", before: kept("b") },
  ];
  expect(undo(steps, on("a"))).toEqual({
    steps: [],
    writes: [{ id: "a", shape: null }],
  });
  expect(undo(steps, on())).toEqual({ steps: [], writes: [] });
});

it("keeps the last 50 steps", () => {
  let steps: Step[] = [];
  for (let i = 0; i <= UNDO_STEPS; i += 1)
    steps = withStep(steps, { kind: "added", ids: [String(i)] });
  expect(steps).toHaveLength(50);
  expect(steps[0]).toEqual({ kind: "added", ids: ["1"] });
});
