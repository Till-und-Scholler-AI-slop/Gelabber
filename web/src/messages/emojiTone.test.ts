import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  bindEmojiToneAccount,
  chooseEmojiTone,
  EMOJI_TONE_PREFIX,
  resetEmojiToneForTests,
  useEmojiTone,
} from "./emojiTone.ts";

const tone = () => useEmojiTone.getState().tone;

const saved = new Map<string, string>();

beforeEach(() => {
  saved.clear();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => void saved.set(key, value),
  });
  resetEmojiToneForTests();
});

describe("the chosen skin tone", () => {
  it("is remembered per account", () => {
    bindEmojiToneAccount("a");
    expect(tone()).toBe(0);
    chooseEmojiTone(3);
    bindEmojiToneAccount("b");
    expect(tone()).toBe(0);
    chooseEmojiTone(5);
    bindEmojiToneAccount(null);
    expect(tone()).toBe(0);
    // As after a reload.
    resetEmojiToneForTests();
    bindEmojiToneAccount("a");
    expect(tone()).toBe(3);
  });

  it("is the default where something else is stored", () => {
    for (const value of ["6", "-1", "x", ""]) {
      saved.set(`${EMOJI_TONE_PREFIX}a`, value);
      resetEmojiToneForTests();
      bindEmojiToneAccount("a");
      expect(tone(), value).toBe(0);
    }
  });
});
