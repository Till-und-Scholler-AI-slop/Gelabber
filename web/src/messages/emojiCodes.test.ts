import { beforeAll, describe, expect, it } from "vitest";

import codes from "./emoji-codes.json";
import {
  convertEmoji,
  emojiAt,
  loadEmojiIndex,
  mayHaveEmojiCode,
  searchEmoji,
  type EmojiIndex,
} from "./emojiCodes.ts";
import {
  inlineRuns,
  parseMessage,
  type Block,
  type Inline,
} from "./markdown.ts";

let index: EmojiIndex;
beforeAll(async () => {
  index = (await loadEmojiIndex())!;
});

const NONE: ReadonlySet<string> = new Set();
const found = (query: string, used: string[] = [], missing = NONE) =>
  searchEmoji(index, query, used, missing).map(({ emoji }) => emoji);

describe("emoji typed after a colon", () => {
  const at = (text: string) => emojiAt(text, text.length);

  it("opens after a space or at the start of a line, with two letters", () => {
    expect(at(":gr")).toEqual({ start: 0, query: "gr" });
    expect(at("Hi :grü")).toEqual({ start: 3, query: "grü" });
    expect(at("Hi\n:daumen_h")).toEqual({ start: 3, query: "daumen_h" });
    expect(at(":g")).toBeNull();
    expect(at("12:30")).toBeNull();
    expect(at("um :30")).toBeNull();
    expect(at("a:gri")).toBeNull();
    expect(at(":gri:")).toBeNull();
    expect(at(":gri n")).toBeNull();
  });

  it("stays closed in code and after a backslash", () => {
    expect(emojiAt("`a :gri`", 7)).toBeNull();
    expect(at("```\n :gri")).toBeNull();
    expect(at("\\:gri")).toBeNull();
    expect(at("`a` :gri")).toEqual({ start: 4, query: "gri" });
  });
});

describe("emoji search", () => {
  it("finds German and English names, search words and common codes", () => {
    expect(found("gri").slice(0, 2)).toEqual(["😀", "😃"]);
    expect(found("daumen_h")).toContain("👍");
    expect(found("thumbs_u")).toContain("👍");
    expect(found("Konfetti")).toContain("🎉");
    expect(found("tad")).toContain("🎉");
    expect(found("gri")).toHaveLength(8);
    expect(found("qqq")).toEqual([]);
  });

  it("ranks the exact name, then the start of a name, then search words", () => {
    // "fire" is 🔥; "fire engine" 🚒 starts with it; others only list it.
    const fire = found("fire");
    expect(fire[0]).toBe("🔥");
    expect(fire.indexOf("🚒")).toBeGreaterThan(0);
    expect(fire.indexOf("🚒")).toBeLessThan(fire.indexOf("🎆"));
  });

  it("puts used emoji first, in their order, and leaves out missing ones", () => {
    const used = ["🧨", "🍎", "🚒"];
    expect(found("fire", used).slice(0, 3)).toEqual(["🧨", "🚒", "🔥"]);
    expect(found("fire", [], new Set(["🔥"]))).not.toContain("🔥");
  });

  it("lists an emoji once, whatever skin tone was used (GEL-347)", () => {
    expect(found("wave").filter((emoji) => emoji.startsWith("👋"))).toEqual([
      "👋",
    ]);
    expect(found("hand", ["👏🏽", "👋🏿", "👏"]).slice(0, 2)).toEqual(["👏", "👋"]);
  });
});

describe("the common codes", () => {
  it("each stand for one emoji in both languages", () => {
    for (const [code, emoji] of Object.entries(codes.codes)) {
      expect(index.byName.de.get(code), code).toBe(emoji);
      expect(index.byName.en.get(code), code).toBe(emoji);
    }
  });
});

describe("what a draft is sent as", () => {
  const de = (text: string, emoticons = false) =>
    convertEmoji(text, index.byName.de, emoticons);
  const en = (text: string) => convertEmoji(text, index.byName.en, false);

  it("turns a complete name into its emoji", () => {
    expect(de("Hi :smile:")).toBe("Hi 😄");
    expect(de(":smile::heart: :+1:!")).toBe("😄❤️ 👍!");
    expect(de("(:Daumen_Hoch:) :thumbs_up:")).toBe("(👍) 👍");
    expect(en(":thumbs_up:")).toBe("👍");
    expect(en(":waving_hand_light_skin_tone:")).toBe("👋🏻");
    expect(de("> :fire:\n||:fire:||")).toBe("> 🔥\n||🔥||");
  });

  it("reads the line marks and a link's own text as they are drawn (GEL-333)", () => {
    expect(de("# :fire:\n- :tada:\n  1. :+1:\n-# :heart:")).toBe(
      "# 🔥\n- 🎉\n  1. 👍\n-# ❤️",
    );
    // Lines that share a code span are no list.
    expect(de("- a ` b\n- :fire: ` c")).toBe("- a ` b\n- :fire: ` c");
    expect(de("# a ` b\nc\n\n:fire:")).toBe("# a ` b\nc\n\n🔥");
    expect(de("[:fire: `:fire:`](https://a.de/:fire:/b)")).toBe(
      "[🔥 `:fire:`](https://a.de/:fire:/b)",
    );
  });

  it("leaves what names no emoji, or more than one, or only starts a name", () => {
    for (const text of [
      ":gibtsnicht:",
      ":smil:",
      ":smile",
      // A search word, not a name.
      ":fröhlich:",
      // 👨‍🚀 in German, 🧑‍🚀 in English.
      ":astronaut:",
      // "#" and "*" share it.
      ":keycap:",
    ])
      expect(de(text)).toBe(text);
    // German names count only in the German interface.
    expect(en(":daumen_hoch:")).toBe(":daumen_hoch:");
    expect(en(":astronaut:")).toBe("🧑‍🚀");
  });

  it("leaves times, paths and escaped colons", () => {
    for (const text of [
      "10:100:20",
      "std::ring::x",
      "\\:smile:",
      "https://example.org/:smile:/a",
      // No address as typed; with the emoji it would be one, code and all.
      "https://a.de)```:smile:`_`",
    ])
      expect(de(text)).toBe(text);
  });

  it("converts emoticons between spaces, where that is on", () => {
    const text = ":) :D ;) :( <3";
    expect(de(text)).toBe(text);
    expect(de(text, true)).toBe("🙂 😄 😉 🙁 ❤️");
    expect(de("Ja :). Nein :(\nund <3!", true)).toBe("Ja 🙂. Nein 🙁\nund ❤️!");
    for (const kept of ["(siehe 1:)", "x<3", "<30", ":Da", ":))", "\\:)"])
      expect(de(kept, true)).toBe(kept);
  });

  it("works without the names: emoticons still convert", () => {
    expect(convertEmoji(":smile: :)", undefined, true)).toBe(":smile: 🙂");
    expect(convertEmoji(":smile: :)", undefined, false)).toBe(":smile: :)");
  });

  /** The texts of the code in `text`, as it is drawn. */
  function codeIn(text: string): string[] {
    const inline = (nodes: Inline[]): string[] =>
      nodes.flatMap((node) =>
        node.type === "code"
          ? [node.text]
          : "children" in node
            ? inline(node.children)
            : [],
      );
    return parseMessage(text).flatMap((block: Block) =>
      block.type === "codeblock"
        ? [block.text]
        : inlineRuns(block).flatMap(inline),
    );
  }

  it("never touches code, however it is nested, quoted or left open", () => {
    expect(de("`:smile:` ```\n:smile:\n``` :smile:")).toBe(
      "`:smile:` ```\n:smile:\n``` 😄",
    );
    const pieces = [
      "- ",
      "# ",
      "1. ",
      "-# ",
      "[",
      "](https://a.de)",
      "`",
      "``",
      "```",
      "\n",
      "> ",
      ">>> ",
      "\\",
      "**",
      "_",
    ];
    pieces.push(" ", "a", ":smile:", ":)", "||", "https://a.de/`");
    // A fixed sequence (mulberry32), so a failure comes back.
    let seed = 344;
    const next = (below: number) => {
      seed = (seed + 0x6d2b79f5) | 0;
      let bits = Math.imul(seed ^ (seed >>> 15), seed | 1);
      bits ^= bits + Math.imul(bits ^ (bits >>> 7), bits | 61);
      return Math.floor((((bits ^ (bits >>> 14)) >>> 0) / 2 ** 32) * below);
    };
    // Each text once, and only those with a backtick and something to
    // convert: no other can go wrong.
    const texts = new Set<string>();
    while (texts.size < 2000) {
      let text = "";
      for (let i = next(24) + 1; i > 0; i--)
        text += pieces[next(pieces.length)];
      if (text.includes("`") && /:smile:|:\)/.test(text)) texts.add(text);
    }
    let withCode = 0;
    for (const text of texts) {
      const before = codeIn(text);
      if (before.some((code) => /:smile:|:\)/.test(code))) withCode++;
      const converted = de(text, true);
      expect(codeIn(converted), JSON.stringify(text)).toEqual(before);
    }
    expect(withCode).toBeGreaterThan(400);
  });
});

describe("whether a draft needs the names", () => {
  it("only with something between two colons", () => {
    expect(mayHaveEmojiCode("Hi :smile:")).toBe(true);
    expect(mayHaveEmojiCode(":x::y:")).toBe(true);
    expect(mayHaveEmojiCode("12:30:45")).toBe(false);
    expect(mayHaveEmojiCode("Hi :) und :smile")).toBe(false);
  });
});
