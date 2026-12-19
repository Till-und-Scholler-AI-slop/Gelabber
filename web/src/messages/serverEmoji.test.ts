// A server's own emoji (GEL-349) in drafts, previews and reactions.
import { describe, expect, it } from "vitest";

import type { ServerEmoji } from "../servers/types.ts";
import {
  convertEmoji,
  emojiAt,
  emojiForDraft,
  searchServerEmoji,
} from "./emojiCodes.ts";
import { isJumbo } from "./emojiText.ts";
import { parseMessage } from "./markdown.ts";
import { fromWire, readableMentions } from "./mentions.ts";
import { emojiInWords, emojiToken, reactionKey } from "./serverEmoji.ts";

const ID = "0b9cbb7a-5f10-4a6e-8b1c-1f6f3f0a9d01";
const OTHER = "0b9cbb7a-5f10-4a6e-8b1c-1f6f3f0a9d02";
const emoji = (name: string, id = ID): ServerEmoji => ({
  id,
  name,
  url: `/api/server-emoji/s1/${id}`,
  uploader_id: null,
  created_at: "2026-12-19T10:00:00Z",
});
const party = emoji("Party");
const token = `<:Party:${ID}>`;
const own = new Map([["party", token]]);

describe("a draft with a server's own emoji", () => {
  it("is sent with their tokens, before a Unicode emoji of the same name", () => {
    const names = new Map([
      ["party", "🥳"],
      ["smile", "😄"],
    ]);
    expect(convertEmoji(":PARTY: :smile:", names, false, own)).toBe(
      `${token} 😄`,
    );
    // Also while the Unicode names are not there.
    expect(convertEmoji(":party::party:", undefined, false, own)).toBe(
      token + token,
    );
  });

  it("keeps code, escapes, times and tokens as they are", () => {
    for (const text of [
      "`:party:`",
      "\\:party:",
      "12:party:30",
      token,
      `<:party:${OTHER}>`,
      `x${token}:)`,
    ])
      expect(convertEmoji(text, new Map(), false, own)).toBe(text);
  });

  it("shows `:name:` again in its editor, and is sent the same", () => {
    const back = (content: string) =>
      convertEmoji(
        fromWire(content, [], [], [], [party]),
        undefined,
        false,
        own,
      );
    const old = `<:feier:${ID}>`;
    expect(fromWire(`Hi ${old}!`, [], [], [], [party])).toBe("Hi :Party:!");
    expect(back(`Hi ${old}!`)).toBe(`Hi ${token}!`);
    expect(back(`${token}${token}`)).toBe(`${token}${token}`);
    // Right behind a word `:name:` would be sent as text.
    expect(back(`x${token}`)).toBe(`x${token}`);
    // Another server's stays what it is.
    expect(back(`<:wow:${OTHER}>`)).toBe(`<:wow:${OTHER}>`);
  });

  it("takes a picked one with a space where it would be text", () => {
    expect(emojiForDraft("🔥", "Hi")).toBe("🔥");
    expect(emojiForDraft(token, "")).toBe(":Party:");
    expect(emojiForDraft(token, "Hi ")).toBe(":Party:");
    expect(emojiForDraft(token, "Hi")).toBe(" :Party:");
  });
});

describe("a server's own emoji by name", () => {
  it("opens the list with a digit or an underscore too", () => {
    expect(emojiAt("um :30", 6)).toBeNull();
    expect(emojiAt("um :30", 6, true)).toEqual({ start: 3, query: "30" });
    expect(emojiAt(":_x", 3, true)).toEqual({ start: 0, query: "_x" });
    expect(emojiAt("12:30", 5, true)).toBeNull();
  });

  it("finds the start of a name before the middle, whatever the case", () => {
    const list = [emoji("afterparty", OTHER), party];
    const found = (query: string) =>
      searchServerEmoji(list, query).map(({ name }) => name);
    expect(found("part")).toEqual(["Party", "afterparty"]);
    expect(found(" :PARTY: ")).toEqual(["Party", "afterparty"]);
    expect(found("wow")).toEqual([]);
  });
});

describe("a server's own emoji outside its server", () => {
  it("is `:name:` in previews, under its name of today where it is known", () => {
    const text = `Los <:feier:${ID}>`;
    expect(readableMentions(text, [])).toBe("Los :feier:");
    expect(readableMentions(text, [], [], [], [party])).toBe("Los :Party:");
    expect(emojiInWords(`<:feier:${ID}>`, [])).toBe(":feier:");
    expect(emojiInWords("🔥", [party])).toBe("🔥");
  });
});

it("a message of only emoji is large with the server's own, not with text", () => {
  const large = (content: string) =>
    isJumbo(parseMessage(content), (id) => id === ID);
  expect(large(token)).toBe(true);
  expect(large(`${token} 🔥\n${token}`)).toBe(true);
  expect(large(`<:wow:${OTHER}>`)).toBe(false);
  expect(large(`${token} ja`)).toBe(false);
  expect(large(token.repeat(27))).toBe(true);
  expect(large(token.repeat(28))).toBe(false);
});

it("a renamed emoji reacts as the reaction that is there", () => {
  const given = [{ emoji: `<:feier:${ID}>`, user_ids: ["u1"] }];
  expect(reactionKey(given, emojiToken(party))).toBe(`<:feier:${ID}>`);
  expect(reactionKey(given, "🔥")).toBe("🔥");
  expect(reactionKey([], emojiToken(party))).toBe(token);
});
