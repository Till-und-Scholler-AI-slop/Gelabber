import { describe, expect, it } from "vitest";

import { initials, personTint, tileInitials, tileTint } from "./initials.ts";

describe("initials", () => {
  it("takes the first letter of up to two words", () => {
    expect(initials("Ada Lovelace")).toBe("AL");
    expect(initials("ada")).toBe("A");
    expect(initials("  Grace Brewster Hopper ")).toBe("GB");
    expect(initials("émile zola")).toBe("ÉZ");
  });

  it("falls back to a question mark", () => {
    expect(initials("")).toBe("?");
    expect(initials("   ")).toBe("?");
  });
});

describe("server tile initials", () => {
  it("keeps two letters of a one-word name", () => {
    expect(tileInitials("Gaming")).toBe("Ga");
    expect(tileInitials("Gilde")).toBe("Gi");
    expect(tileInitials("spieleabend")).toBe("Sp");
    expect(tileInitials("X")).toBe("X");
  });

  it("uses the words' first letters otherwise", () => {
    expect(tileInitials("Freitag Runde")).toBe("FR");
    expect(tileInitials(" ")).toBe("?");
  });
});

describe("server tile tint", () => {
  it("is one of the eight tints and stable per id", () => {
    const tint = tileTint("0b6c3a2e-1d9f-4f55-9a3e-2b1c4d5e6f70");
    expect(tint).toMatch(/^var\(--lr-tile-[1-8]\)$/);
    expect(tileTint("0b6c3a2e-1d9f-4f55-9a3e-2b1c4d5e6f70")).toBe(tint);
  });

  it("spreads ids over the tints", () => {
    const tints = new Set(
      Array.from({ length: 64 }, (_, i) => tileTint(`server-${i}`)),
    );
    expect(tints.size).toBe(8);
  });
});

describe("person tint", () => {
  // The desktop client asserts the same ids and tints: a person has one
  // colour in both clients.
  it("gives each account id the tint both clients agree on", () => {
    const tints: Record<string, number> = {
      "0b8d6a8e-3f1c-4f7e-9a51-2a1c3e4d5f60": 3,
      "3796349f-6f8f-4bcf-826f-d2237e2fe9d3": 6,
      "7cd32018-b2d5-4a9d-af2e-eb2b2a8366ab": 3,
      "b841af64-31ae-4d74-929e-9c4c3525413d": 2,
      "00000000-0000-0000-0000-000000000001": 4,
      "ffffffff-ffff-4fff-bfff-ffffffffffff": 3,
    };
    for (const [id, tone] of Object.entries(tints))
      expect(personTint(id)).toBe(`var(--lr-tile-${tone})`);
  });
});
