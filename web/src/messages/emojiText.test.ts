import { afterEach, describe, expect, it } from "vitest";
import {
  emojiRuns,
  isJumbo,
  onlyEmojiCount,
  setEmojiPatternForTests,
} from "./emojiText.ts";
import { parseMessage } from "./markdown.ts";

// The shared table of the plan (GEL-177), also run by the desktop client
// (desktop/ui/src/screens/chat/emoji.rs): text, count (null: none, undefined:
// not counted on raw text), drawn large.
const TABLE: [string, number | null | undefined, boolean][] = [
  ["👍", 1, true],
  ["👍 🎉\n😂", 3, true],
  ["  👍\t", 1, true],
  ["👨‍👩‍👧‍👦", 1, true],
  ["👍🏽", 1, true],
  ["🇩🇪🇫🇷", 2, true],
  ["1️⃣", 1, true],
  ["🏴󠁧󠁢󠁥󠁮󠁧󠁿", 1, true],
  ["❤️", 1, true],
  ["👍".repeat(27), 27, true],
  ["👍".repeat(28), 28, false],
  ["👍 ok", null, false],
  ["1", null, false],
  ["", null, false],
  ["   ", null, false],
  ["❤", null, false],
  ["\u{1F3FD}", null, false],
  ["\u{1F1E9}", null, false],
  ["👍‍", null, false],
  ["👍🏽🏽", null, false],
  ["**👍**", undefined, false],
  ["`👍`", undefined, false],
  ["> 👍", undefined, false],
  ["||👍||", undefined, false],
];

afterEach(() => setEmojiPatternForTests(undefined));

describe("emoji in message text (GEL-177)", () => {
  it("counts a message of only emoji", () => {
    for (const [text, count] of TABLE) {
      if (count === undefined) continue;
      expect(onlyEmojiCount(text), JSON.stringify(text)).toBe(count);
    }
  });

  it("takes sequences as one emoji", () => {
    expect(emojiRuns("Hallo 👨‍👩‍👧‍👦 und 👍🏽!")).toEqual([
      { text: "Hallo ", emoji: false },
      { text: "👨‍👩‍👧‍👦", emoji: true },
      { text: " und ", emoji: false },
      { text: "👍🏽", emoji: true },
      { text: "!", emoji: false },
    ]);
    expect(emojiRuns("🇩🇪🇫🇷")).toEqual([
      { text: "🇩🇪", emoji: true },
      { text: "🇫🇷", emoji: true },
    ]);
    expect(emojiRuns("")).toEqual([]);
    expect(emojiRuns("1 # 🏽").some((run) => run.emoji)).toBe(false);
  });

  it("draws only pure emoji messages large", () => {
    for (const [text, , large] of TABLE)
      expect(isJumbo(parseMessage(text)), JSON.stringify(text)).toBe(large);
  });

  it("finds no emoji when the engine cannot", () => {
    for (const source of [null, "("]) {
      setEmojiPatternForTests(source);
      expect(emojiRuns("a 👍")).toEqual([{ text: "a 👍", emoji: false }]);
      expect(onlyEmojiCount("👍")).toBeNull();
      expect(isJumbo(parseMessage("👍"))).toBe(false);
    }
    setEmojiPatternForTests(undefined);
    expect(onlyEmojiCount("👍")).toBe(1);
  });

  it("stays quick on a long message", () => {
    expect(emojiRuns("a".repeat(2000) + "👍")).toHaveLength(2);
    expect(onlyEmojiCount("👍".repeat(1000))).toBe(1000);
  });
});
