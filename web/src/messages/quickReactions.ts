// The three quick reactions that lead a message's hover bar (GEL-177): the
// reactions used most on this device (emojiUsage.ts), filled up from
// 👍 ❤️ 😂. The desktop app has the same (chat/row.rs `quick_reactions`).

import { rankEmoji, useEmojiUsage, type EmojiUsage } from "./emojiUsage.ts";

/** The row of a message's menu and of its reaction button. */
export const QUICK_REACTIONS = ["👍", "❤️", "😂", "😮", "😢", "🎉"] as const;

export const QUICK_FALLBACK = ["👍", "❤️", "😂"] as const;
const COUNT = QUICK_FALLBACK.length;

/** The most used reactions, filled up from QUICK_FALLBACK without
 * repeats; always three. */
export function quickReactions(usage: EmojiUsage, now: number): string[] {
  const list = rankEmoji(usage, "reaction", COUNT, now);
  for (const emoji of QUICK_FALLBACK) {
    if (list.length >= COUNT) break;
    if (!list.includes(emoji)) list.push(emoji);
  }
  return list;
}

let kept: { key: string; list: string[] } | null = null;

/**
 * The bar's three for this account and conversation: computed from the
 * store when another pair is asked for, and kept until then. A click on a
 * quick reaction raises its own count; a bar that reordered under the
 * pointer would send the next click to another emoji. Not a subscription:
 * a change of the usage does not draw the bar again.
 */
export function quickReactionsFor(userId: string, channelId: string): string[] {
  const key = `${userId}:${channelId}`;
  if (kept?.key !== key)
    kept = {
      key,
      list: quickReactions(useEmojiUsage.getState().usage, Date.now()),
    };
  return kept.list;
}

export function resetQuickReactionsForTests(): void {
  kept = null;
}
