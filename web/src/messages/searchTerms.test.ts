import { describe, expect, it } from "vitest";

import { markMatches } from "./searchTerms.ts";

describe("marking what a search matched", () => {
  it("marks the word forms the server names, whole and in any case", () => {
    expect(
      markMatches("Bringst du die Snacks mit? Snack, snacksalat", [
        "snack",
        "snacks",
      ]),
    ).toEqual([
      { text: "Bringst du die ", match: false },
      { text: "Snacks", match: true },
      { text: " mit? ", match: false },
      { text: "Snack", match: true },
      { text: ", snacksalat", match: false },
    ]);
    expect(markMatches("Äpfel und äpfel", ["äpfel"])).toEqual([
      { text: "Äpfel", match: true },
      { text: " und ", match: false },
      { text: "äpfel", match: true },
    ]);
    expect(markMatches("nichts", [])).toEqual([
      { text: "nichts", match: false },
    ]);
  });
});
