import { describe, expect, it } from "vitest";

import {
  anyTagChange,
  draftsOf,
  tagChanges,
  tagIssue,
  type TagDraft,
} from "./tagDrafts.ts";

const saved = [
  { id: "t1", name: "Technik", emoji: "🎧" },
  { id: "t2", name: "Regeln", emoji: null },
];
const added = (name: string, emoji = ""): TagDraft => ({
  key: `neu-${name}`,
  id: null,
  name,
  emoji,
});

describe("what the dialog changes about a forum's tags", () => {
  it("is nothing while they stay, a row left empty included", () => {
    const drafts = [...draftsOf(saved, false), added("")];
    expect(anyTagChange(tagChanges(saved, drafts))).toBe(false);
  });

  it("is what was removed, renamed, given another emoji and added", () => {
    const [technik] = draftsOf(saved, false);
    expect(
      tagChanges(saved, [
        { ...technik!, name: " Ton ", emoji: "" },
        added("Mitspieler", "🎲"),
        added("Sonstiges"),
      ]),
    ).toEqual({
      remove: ["t2"],
      update: [{ id: "t1", patch: { name: "Ton", emoji: "" } }],
      create: [
        { name: "Mitspieler", emoji: "🎲" },
        { name: "Sonstiges", emoji: null },
      ],
    });
  });

  /** What the server holds after the changes; it refuses a name that another
   * tag has at that moment. */
  const applied = (names: Record<string, string>) => {
    const tags = [
      { id: "a", name: "A", emoji: null },
      { id: "b", name: "B", emoji: null },
      { id: "c", name: "C", emoji: null },
    ];
    const drafts = draftsOf(tags, false)
      .filter(({ key }) => key in names)
      .map((row) => ({ ...row, name: names[row.key]! }));
    const held = new Map(tags.map(({ id, name }) => [id, name]));
    const { remove, update } = tagChanges(tags, drafts);
    for (const id of remove) held.delete(id);
    for (const { id, patch } of update) {
      const name = patch.name!;
      for (const [other, taken] of held)
        if (other !== id && taken.toLowerCase() === name.toLowerCase())
          throw new Error(`${name} is taken`);
      held.set(id, name);
    }
    return Object.fromEntries(held);
  };

  it.each([
    ["one takes the name another gives up", { a: "B", b: "D", c: "C" }],
    ["a chain of them", { a: "b", b: "c", c: "D" }],
    ["two swap", { a: "B", b: "A", c: "C" }],
    ["all go round", { a: "B", b: "C", c: "A" }],
    ["one takes a removed one's", { a: "B", c: "C" }],
    ["only the case changes", { a: "a", b: "B", c: "C" }],
  ])("gives no tag a name that is still taken: %s", (_, names) => {
    expect(applied(names)).toEqual(names);
  });

  it("is all of them for a copied forum", () => {
    expect(tagChanges([], draftsOf(saved, true)).create).toEqual([
      { name: "Technik", emoji: "🎧" },
      { name: "Regeln", emoji: null },
    ]);
  });
});

it("a tag needs a name no other has, whatever its case", () => {
  const nameless = added("", "🎲");
  const twice = added("technik ");
  const drafts = [...draftsOf(saved, false), nameless, twice, added("")];
  expect(drafts.map((row) => tagIssue(drafts, row))).toEqual([
    null,
    null,
    "required",
    "taken",
    null,
  ]);
});
