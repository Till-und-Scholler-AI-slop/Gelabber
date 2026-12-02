import { afterEach, describe, expect, it, vi } from "vitest";

import {
  bindEmojiUsageAccount,
  type EmojiUsage,
  recordedUse,
  recordEmojiUse,
  resetEmojiUsageForTests,
} from "./emojiUsage.ts";
import {
  quickReactions,
  quickReactionsFor,
  resetQuickReactionsForTests,
} from "./quickReactions.ts";

const T0 = 1_800_000_000_000;

/** A usage with `times` uses of each emoji of `kind`, all at T0. */
function usage(
  kind: "insert" | "reaction",
  ...uses: [string, number][]
): EmojiUsage {
  let out: EmojiUsage = {};
  for (const [emoji, times] of uses)
    for (let n = 0; n < times; n++) out = recordedUse(out, emoji, kind, T0);
  return out;
}

function memoryStorage() {
  const items = new Map<string, string>();
  return {
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  };
}

afterEach(() => {
  resetQuickReactionsForTests();
  resetEmojiUsageForTests();
  vi.unstubAllGlobals();
});

describe("quick reactions (GEL-177)", () => {
  it("falls back to 👍 ❤️ 😂", () => {
    expect(quickReactions({}, T0)).toEqual(["👍", "❤️", "😂"]);
  });

  it("leads with the most used reactions and fills up without repeats", () => {
    expect(quickReactions(usage("reaction", ["🎉", 2], ["👍", 1]), T0)).toEqual(
      ["🎉", "👍", "❤️"],
    );
    expect(quickReactions(usage("reaction", ["❤️", 3], ["🎉", 2]), T0)).toEqual(
      ["❤️", "🎉", "👍"],
    );
    expect(
      quickReactions(
        usage("reaction", ["🎉", 4], ["😮", 3], ["😢", 2], ["👀", 1]),
        T0,
      ),
    ).toEqual(["🎉", "😮", "😢"]);
  });

  it("ignores emoji that were only inserted into drafts", () => {
    expect(quickReactions(usage("insert", ["🚀", 5]), T0)).toEqual([
      "👍",
      "❤️",
      "😂",
    ]);
  });

  it("keeps its three while the conversation is open", () => {
    vi.stubGlobal("localStorage", memoryStorage());
    bindEmojiUsageAccount("u1");
    expect(quickReactionsFor("u1", "c1")).toEqual(["👍", "❤️", "😂"]);
    for (let n = 0; n < 3; n++) recordEmojiUse("🎉", "reaction");
    expect(quickReactionsFor("u1", "c1")).toEqual(["👍", "❤️", "😂"]);
    expect(quickReactionsFor("u1", "c2")).toEqual(["🎉", "👍", "❤️"]);
  });
});
