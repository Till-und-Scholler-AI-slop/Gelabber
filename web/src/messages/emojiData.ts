// The shipped emoji (emoji-data.json, by web/scripts/generate-emoji-data.py):
// one entry per emoji, its variants in a skin tone inside it. A large chunk:
// only the picker and what loads it on demand import this.

import data from "./emoji-data.json";
import { skinIn, type SkinTone } from "./emojiTone.ts";

/** An emoji as it is drawn and inserted, with its German name. */
export type Glyph = { emoji: string; label: string };

export type EmojiEntry = Glyph & {
  keywords: string[];
  group: string;
  /** In the five skin tones, light to dark; only where the emoji has them. */
  skins?: Glyph[];
  /** Two people or hands in two different tones. */
  mixed?: Glyph[];
};

export const { version, cldr } = data;
export const emojiEntries: readonly EmojiEntry[] = data.emoji;

export function variantsOf({ skins = [], mixed = [] }: EmojiEntry): Glyph[] {
  return [...skins, ...mixed];
}

/** Every emoji, the toned ones too. */
export const allGlyphs: readonly Glyph[] = emojiEntries.flatMap((entry) => [
  entry,
  ...variantsOf(entry),
]);
export const allEmoji: readonly string[] = allGlyphs.map(({ emoji }) => emoji);

/**
 * What the picker shows for `query`: every emoji whose name and search words
 * hold all its terms, in `tone`. Where a term is a word of a skin tone's name
 * ("winken dunkle"), the variants named so, the ones in two tones too. The
 * desktop app's `find` (desktop/ui/src/screens/chat/emoji.rs) does the same.
 */
export function findGlyphs(
  entries: readonly EmojiEntry[],
  query: string,
  tone: SkinTone,
  missing: ReadonlySet<string>,
): Glyph[] {
  const terms = query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  return entries.flatMap((entry) => {
    if (missing.has(entry.emoji)) return [];
    const words =
      `${entry.emoji} ${entry.label} ${entry.keywords.join(" ")}`.toLocaleLowerCase();
    const others = terms.filter((term) => !words.includes(term));
    if (others.length === 0)
      return [skinIn(entry.skins, tone, missing) ?? entry];
    return variantsOf(entry).filter((variant) => {
      if (missing.has(variant.emoji)) return false;
      const name = `${variant.emoji} ${variant.label}`.toLocaleLowerCase();
      const named = name.split(/[\s,:]+/);
      return (
        others.every((term) => named.some((word) => word.startsWith(term))) &&
        others.some((term) => named.includes(term))
      );
    });
  });
}
