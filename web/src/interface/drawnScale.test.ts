import { describe, expect, it } from "vitest";

import { windowQuery } from "./drawnScale.ts";

describe("width queries in scripts at a text size (GEL-259)", () => {
  it("measure the page, which the text size makes narrower than the window", () => {
    expect(windowQuery("(max-width: 800px), (pointer: coarse)", 2)).toBe(
      "(max-width: 1600px), (pointer: coarse)",
    );
    expect(windowQuery("(min-width: 801px)", 1.125)).toBe(
      "(min-width: 901.125px)",
    );
    expect(windowQuery("(max-height: 500px)", 2)).toBe("(max-height: 500px)");
  });
});
