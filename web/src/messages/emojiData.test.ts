import { describe, expect, it } from "vitest";

import { allGlyphs, emojiEntries, findGlyphs } from "./emojiData.ts";
import type { SkinTone } from "./emojiTone.ts";

const TONED = /[\u{1F3FB}-\u{1F3FF}]/u;
const NONE: ReadonlySet<string> = new Set();
const found = (query: string, tone: SkinTone = 0, missing = NONE) =>
  findGlyphs(emojiEntries, query, tone, missing).map(({ emoji }) => emoji);

describe("the emoji data (GEL-347)", () => {
  it("lists each emoji once, its skin tones inside it", () => {
    expect(emojiEntries.filter(({ emoji }) => TONED.test(emoji))).toEqual([]);
    expect(
      emojiEntries.filter(({ group }) => group === "Menschen und Körper"),
    ).toHaveLength(390);
    expect(allGlyphs).toHaveLength(3963);
    expect(new Set(allGlyphs.map(({ emoji }) => emoji)).size).toBe(3963);
  });
});

// The desktop app runs the same cases (chat/emoji.rs `the_search`).
describe("the picker's search", () => {
  it("finds an emoji once, in the chosen tone", () => {
    expect(found("winkende hand")).toEqual(["👋"]);
    expect(found("winkende hand", 4)).toEqual(["👋🏾"]);
    expect(found("konfettibombe", 4)).toEqual(["🎉"]);
    expect(found("winkende hand", 4, new Set(["👋🏾"]))).toEqual(["👋"]);
    expect(found("winkende hand", 4, new Set(["👋"]))).toEqual([]);
  });

  it("finds the variant a skin tone's name asks for, two tones too", () => {
    expect(found("winkende hand dunkle", 2)).toEqual(["👋🏿"]);
    expect(found("👋🏿")).toEqual(["👋🏿"]);
    expect(found("handschlag mittlere dunkle", 2)).toEqual(["🫱🏽‍🫲🏿", "🫱🏿‍🫲🏽"]);
    // A part of "Hautfarbe" on the way to another word asks for none.
    expect(found("ha").some((emoji) => TONED.test(emoji))).toBe(false);
  });
});
