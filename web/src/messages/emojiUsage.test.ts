import { afterEach, describe, expect, it, vi } from "vitest";
import { releaseUserScope } from "../auth/release.ts";
import {
  bindEmojiUsageAccount,
  type EmojiUsage,
  rankEmoji,
  recordedUse,
  recordEmojiUse,
  resetEmojiUsageForTests,
  sanitizeEmojiUsage,
  syncEmojiUsageFromStorage,
  useEmojiUsage,
} from "./emojiUsage.ts";

const T0 = 1_800_000_000_000;
const DAY = 86_400_000;

function memoryStorage(initial: Record<string, string> = {}) {
  const items = new Map(Object.entries(initial));
  return {
    items,
    getItem: (key: string) => items.get(key) ?? null,
    setItem: (key: string, value: string) => void items.set(key, value),
    removeItem: (key: string) => void items.delete(key),
  };
}

/** `usage` after the given uses, all at `now`. */
function used(
  usage: EmojiUsage,
  now: number,
  ...uses: [string, "insert" | "reaction"][]
): EmojiUsage {
  return uses.reduce(
    (next, [emoji, kind]) => recordedUse(next, emoji, kind, now),
    usage,
  );
}

afterEach(() => {
  resetEmojiUsageForTests();
  vi.unstubAllGlobals();
});

describe("emoji usage", () => {
  it("counts a use and halves it every 30 days", () => {
    const first = recordedUse({}, "👍", "reaction", T0);
    expect(first).toEqual({ "👍": { insert: 0, reaction: 1, at: T0 } });
    const second = recordedUse(first, "👍", "reaction", T0 + 30 * DAY);
    expect(second["👍"]).toEqual({
      insert: 0,
      reaction: 1.5,
      at: T0 + 30 * DAY,
    });
    const third = recordedUse(second, "👍", "insert", T0 + 30 * DAY);
    expect(third["👍"]).toEqual({
      insert: 1,
      reaction: 1.5,
      at: T0 + 30 * DAY,
    });
  });

  it("ranks by use and recency", () => {
    const later = T0 + 60 * DAY;
    const usage = used(
      used({}, T0, ["😂", "insert"], ["😂", "insert"], ["😂", "insert"]),
      later,
      ["❤️", "insert"],
    );
    // Three uses 60 days ago are worth 0.75, one use today 1.
    expect(rankEmoji(usage, "all", 16, later)).toEqual(["❤️", "😂"]);
    const again = used(usage, later, ["😂", "insert"]);
    expect(rankEmoji(again, "all", 16, later)).toEqual(["😂", "❤️"]);
  });

  it("ranks each kind on its own", () => {
    const usage = used(
      {},
      T0,
      ["🎉", "insert"],
      ["🎉", "insert"],
      ["👍", "reaction"],
    );
    expect(rankEmoji(usage, "all", 16, T0)).toEqual(["🎉", "👍"]);
    expect(rankEmoji(usage, "insert", 16, T0)).toEqual(["🎉"]);
    expect(rankEmoji(usage, "reaction", 16, T0)).toEqual(["👍"]);
  });

  it("breaks ties by the later use, then by the emoji", () => {
    const forwards = used({}, T0, ["😀", "insert"], ["😃", "insert"]);
    const backwards = used({}, T0, ["😃", "insert"], ["😀", "insert"]);
    expect(rankEmoji(forwards, "all", 16, T0)).toEqual(["😀", "😃"]);
    expect(rankEmoji(backwards, "all", 16, T0)).toEqual(["😀", "😃"]);
    const usage: EmojiUsage = {
      "😀": { insert: 2, reaction: 0, at: T0 },
      "😃": { insert: 1, reaction: 0, at: T0 + 30 * DAY },
    };
    // Both are worth 1 now; the later use comes first.
    expect(rankEmoji(usage, "all", 16, T0 + 30 * DAY)).toEqual(["😃", "😀"]);
  });

  it("gives at most the limit and nothing for a new user", () => {
    expect(rankEmoji({}, "all", 16, T0)).toEqual([]);
    const many = Array.from({ length: 20 }, (_, n) => `e${n}`);
    const usage = used(
      {},
      T0,
      ...many.map((emoji): [string, "insert"] => [emoji, "insert"]),
    );
    expect(rankEmoji(usage, "all", 16, T0)).toHaveLength(16);
    expect(rankEmoji(usage, "all", 3, T0)).toHaveLength(3);
  });

  it("keeps the 64 most used and always the newest", () => {
    let usage: EmojiUsage = {};
    for (let n = 0; n < 64; n++)
      usage = used(usage, T0, [`e${n}`, "insert"], [`e${n}`, "insert"]);
    usage = recordedUse(usage, "newest", "insert", T0);
    expect(Object.keys(usage)).toHaveLength(64);
    expect(usage).toHaveProperty("newest");
  });

  it("does not decay when the clock went back", () => {
    const usage = used({}, T0, ["👍", "insert"]);
    expect(recordedUse(usage, "👍", "insert", T0 - DAY)["👍"]).toEqual({
      insert: 2,
      reaction: 0,
      at: T0,
    });
  });

  it("drops malformed entries", () => {
    expect(
      sanitizeEmojiUsage({
        "👍": { insert: 1, reaction: 0, at: T0 },
        x: "loud",
        y: { insert: -1, reaction: 0, at: T0 },
        z: { insert: 0, reaction: 0, at: T0 },
        "": { insert: 1, reaction: 0, at: T0 },
      }),
    ).toEqual({ "👍": { insert: 1, reaction: 0, at: T0 } });
    expect(sanitizeEmojiUsage([1])).toEqual({});
    expect(sanitizeEmojiUsage(null)).toEqual({});
  });

  it("survives a reload under the account's key", () => {
    const storage = memoryStorage();
    vi.stubGlobal("localStorage", storage);
    bindEmojiUsageAccount("u-me");
    recordEmojiUse("👍", "reaction", T0);
    expect(JSON.parse(storage.items.get("gelabber.emoji-usage:u-me")!)).toEqual(
      { "👍": { insert: 0, reaction: 1, at: T0 } },
    );
    // A reload: nothing in memory, the account binds again.
    resetEmojiUsageForTests();
    expect(useEmojiUsage.getState().usage).toEqual({});
    bindEmojiUsageAccount("u-me");
    expect(useEmojiUsage.getState().usage).toEqual({
      "👍": { insert: 0, reaction: 1, at: T0 },
    });
  });

  it("keeps each account's history apart", () => {
    const storage = memoryStorage();
    vi.stubGlobal("localStorage", storage);
    bindEmojiUsageAccount("u-a");
    recordEmojiUse("👍", "reaction", T0);
    releaseUserScope("u-b");
    expect(useEmojiUsage.getState().usage).toEqual({});
    recordEmojiUse("🎉", "insert", T0);
    releaseUserScope("u-a");
    expect(useEmojiUsage.getState().usage).toHaveProperty("👍");
    expect(useEmojiUsage.getState().usage).not.toHaveProperty("🎉");
    releaseUserScope(null);
    expect(useEmojiUsage.getState().usage).toEqual({});
    const stored = storage.items.size;
    recordEmojiUse("😀", "insert", T0);
    expect(storage.items.size).toBe(stored);
  });

  it("keeps the history for the page when storage takes no write", () => {
    const storage = {
      ...memoryStorage(),
      setItem: () => {
        throw new DOMException("full", "QuotaExceededError");
      },
    };
    vi.stubGlobal("localStorage", storage);
    bindEmojiUsageAccount("u-me");
    recordEmojiUse("👍", "reaction", T0);
    recordEmojiUse("🎉", "insert", T0);
    expect(Object.keys(useEmojiUsage.getState().usage).sort()).toEqual(
      ["👍", "🎉"].sort(),
    );
  });

  it("starts again from what the page knows when the stored history is broken", () => {
    const storage = memoryStorage();
    vi.stubGlobal("localStorage", storage);
    bindEmojiUsageAccount("u-me");
    recordEmojiUse("👍", "reaction", T0);
    storage.setItem("gelabber.emoji-usage:u-me", "{not json");
    recordEmojiUse("🎉", "insert", T0);
    expect(
      Object.keys(JSON.parse(storage.items.get("gelabber.emoji-usage:u-me")!)),
    ).toEqual(expect.arrayContaining(["👍", "🎉"]));
    // A broken history alone reads as none.
    storage.setItem("gelabber.emoji-usage:u-me", "{not json");
    resetEmojiUsageForTests();
    bindEmojiUsageAccount("u-me");
    expect(useEmojiUsage.getState().usage).toEqual({});
  });

  it("a use in another tab is not lost", () => {
    const storage = memoryStorage();
    vi.stubGlobal("localStorage", storage);
    bindEmojiUsageAccount("u-me");
    recordEmojiUse("👍", "reaction", T0);
    // Another tab of the same account adds 🎉.
    storage.setItem(
      "gelabber.emoji-usage:u-me",
      JSON.stringify({
        "👍": { insert: 0, reaction: 1, at: T0 },
        "🎉": { insert: 1, reaction: 0, at: T0 },
      }),
    );
    recordEmojiUse("😂", "insert", T0);
    expect(
      Object.keys(JSON.parse(storage.items.get("gelabber.emoji-usage:u-me")!)),
    ).toEqual(expect.arrayContaining(["👍", "🎉", "😂"]));

    storage.setItem(
      "gelabber.emoji-usage:u-me",
      JSON.stringify({ "❤️": { insert: 1, reaction: 0, at: T0 } }),
    );
    syncEmojiUsageFromStorage("gelabber.emoji-usage:u-other");
    expect(useEmojiUsage.getState().usage).not.toHaveProperty("❤️");
    syncEmojiUsageFromStorage("gelabber.emoji-usage:u-me");
    expect(useEmojiUsage.getState().usage).toEqual({
      "❤️": { insert: 1, reaction: 0, at: T0 },
    });
  });
});
