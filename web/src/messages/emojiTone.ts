// The skin tone this account chose in the emoji picker, on this device. Kept
// per browser and per own account, like the emoji usage (`emojiUsage.ts`).

import { create } from "zustand";

import type { Glyph } from "./emojiData.ts";

/** 0: the yellow default; 1 to 5: light to dark. */
export const SKIN_TONES = [0, 1, 2, 3, 4, 5] as const;
export type SkinTone = (typeof SKIN_TONES)[number];

export const EMOJI_TONE_PREFIX = "gelabber.emoji-tone:";

/** The one of an emoji's `skins` in `tone`; none for the default tone, an
 * emoji without tones and one this device cannot draw. */
export function skinIn(
  skins: readonly Glyph[] | undefined,
  tone: SkinTone,
  missing: ReadonlySet<string>,
): Glyph | undefined {
  const skin = tone === 0 ? undefined : skins?.[tone - 1];
  return skin && !missing.has(skin.emoji) ? skin : undefined;
}

/** Whose tone the store holds: the signed-in account, or nobody. */
let owner: string | null = null;

function load(account: string | null): SkinTone {
  if (!account) return 0;
  try {
    const saved = localStorage.getItem(EMOJI_TONE_PREFIX + account);
    return SKIN_TONES.find((tone) => String(tone) === saved) ?? 0;
  } catch {
    return 0;
  }
}

export const useEmojiTone = create<{ tone: SkinTone }>(() => ({ tone: 0 }));

/** Switches to the tone of the account that now owns the tab (null:
 * nobody). Called from `releaseUserScope` on every identity change. */
export function bindEmojiToneAccount(account: string | null): void {
  if (account === owner) return;
  owner = account;
  useEmojiTone.setState({ tone: load(account) });
}

export function chooseEmojiTone(tone: SkinTone): void {
  useEmojiTone.setState({ tone });
  if (!owner) return;
  try {
    localStorage.setItem(EMOJI_TONE_PREFIX + owner, String(tone));
  } catch {
    // Storage disabled or full: the tone lasts for this page only.
  }
}

if (typeof window !== "undefined" && window.addEventListener) {
  // Another tab of this browser wrote (null key: storage cleared).
  window.addEventListener("storage", ({ key }) => {
    if (owner && (key === null || key === EMOJI_TONE_PREFIX + owner))
      useEmojiTone.setState({ tone: load(owner) });
  });
}

/** Tests: forget the tone and the account in memory; storage stays. */
export function resetEmojiToneForTests(): void {
  owner = null;
  useEmojiTone.setState({ tone: 0 });
}
