// Emoji in message text (GEL-177): the tokenizer behind the large
// emoji-only messages and the emoji names on hover. An emoji is what the
// engine's `RGI_Emoji` set holds (the same fully-qualified emoji as the
// shipped data, emoji-data.json, which is too large to load for every
// message), without a lone skin-tone modifier, which the data does not
// list. ZWJ sequences, skin tones, flags, keycaps and tag flags are one
// emoji each. The desktop app does the same from the data
// (desktop/ui/src/screens/chat/emoji.rs).

import type { Block } from "./markdown.ts";

/** The most emoji a message may hold and still be drawn large. */
export const JUMBO_MAX = 27;

export type EmojiRun = { text: string; emoji: boolean };

const SOURCE = "(?![\\u{1F3FB}-\\u{1F3FF}])\\p{RGI_Emoji}";
const SPACE_ONLY = /^[ \n\r\t]*$/;

/** The `v` flag is a syntax error in engines before 2023, so the pattern is
 * built at run time: without it no emoji are found, and messages stay at
 * text size without names, but still show. */
function build(source: string | null): RegExp | null {
  if (source === null) return null;
  try {
    return new RegExp(source, "gv");
  } catch {
    return null;
  }
}

let pattern = build(SOURCE);

/** `text` cut into emoji and what lies between them, in order; `[]` for "". */
export function emojiRuns(text: string): EmojiRun[] {
  if (text === "") return [];
  if (!pattern) return [{ text, emoji: false }];
  const runs: EmojiRun[] = [];
  let at = 0;
  for (const match of text.matchAll(pattern)) {
    if (match.index > at)
      runs.push({ text: text.slice(at, match.index), emoji: false });
    runs.push({ text: match[0], emoji: true });
    at = match.index + match[0].length;
  }
  if (at < text.length) runs.push({ text: text.slice(at), emoji: false });
  return runs;
}

/** How many emoji `text` is made of when it holds only emoji and " ", "\n",
 * "\r", "\t"; null when it holds anything else or no emoji at all. */
export function onlyEmojiCount(text: string): number | null {
  let count = 0;
  for (const run of emojiRuns(text)) {
    if (run.emoji) count++;
    else if (!SPACE_ONLY.test(run.text)) return null;
  }
  return count > 0 ? count : null;
}

/** The message is exactly one `paragraph` block of `text` nodes that hold
 * only emoji and of server emoji the reader has (`known`), 1 to JUMBO_MAX in
 * all. Any markup keeps text size. */
export function isJumbo(
  blocks: readonly Block[],
  known: (emojiId: string) => boolean = () => false,
): boolean {
  if (blocks.length !== 1) return false;
  const [block] = blocks;
  if (block.type !== "paragraph") return false;
  let count = 0;
  for (const child of block.children) {
    if (child.type === "emoji" && known(child.id)) count++;
    else if (child.type === "text" && SPACE_ONLY.test(child.text)) continue;
    else {
      const found = child.type === "text" ? onlyEmojiCount(child.text) : null;
      if (found === null) return false;
      count += found;
    }
  }
  return count > 0 && count <= JUMBO_MAX;
}

/** Tests: build the tokenizer from another pattern source (null: as an
 * engine without the `v` flag); `undefined` restores the real one. */
export function setEmojiPatternForTests(
  source: string | null | undefined,
): void {
  pattern = build(source === undefined ? SOURCE : source);
}
