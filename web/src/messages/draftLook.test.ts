import { describe, expect, it } from "vitest";

import cases from "./draftLook.cases.json";
import { draftLook } from "./draftLook.ts";
import { namedIn } from "./mentions.ts";

/** Every place in `draft` where one of `names` stands. */
function placesOf(names: readonly string[], draft: string) {
  const places: { from: number; to: number }[] = [];
  for (const name of names)
    for (let at = -1; (at = draft.indexOf(name, at + 1)) !== -1;)
      places.push({ from: at, to: at + name.length });
  return places.sort((a, b) => a.from - b.from);
}

// The desktop app is held to the same cases
// (desktop/ui/src/screens/chat/draft_look.rs).
it.each(cases)("$what", ({ runs, names = [], keywords = true }) => {
  const draft = runs.map(([, text]) => text).join("");
  const look = draftLook(draft, placesOf(names, draft), keywords);
  expect(look.runs.map(({ look, text }) => [look, text])).toEqual(runs);
  // What the caret passes as one is what is drawn as one.
  expect(look.units.map(({ from, to }) => draft.slice(from, to))).toEqual(
    runs.filter(([look]) => look.endsWith("unit")).map(([, text]) => text),
  );
});

it("leaves a draft far over the limit plain, as a pasted file", () => {
  const draft = "**a** <t:1:t> ";
  const look = (text: string) => draftLook(text, [], true);
  expect(look(draft.repeat(571)).units).toHaveLength(571);
  const long = draft.repeat(572);
  expect(look(long)).toEqual({ runs: [{ look: "", text: long }], units: [] });
});

describe("the names of a draft", () => {
  const ADA = "0190f7a2-0000-7000-8000-00000000000a";
  const PLANS = "0190f7a2-0000-7000-8000-0000000000c1";

  it("are the ones that are sent, at their place in the draft", () => {
    const draft = "@Ada #pläne `@Ada` https://x.org/#pläne @Ada, #pläne";
    const named = namedIn(draft, [{ id: ADA, name: "Ada" }], [], new Map(), [
      { id: PLANS, name: "pläne" },
    ]);
    expect(
      named.map(({ from, to, token }) => [from, draft.slice(from, to), token]),
    ).toEqual([
      [0, "@Ada", `<@${ADA}>`],
      [5, "#pläne", `<#${PLANS}>`],
      [40, "@Ada", `<@${ADA}>`],
      [46, "#pläne", `<#${PLANS}>`],
    ]);
  });
});
