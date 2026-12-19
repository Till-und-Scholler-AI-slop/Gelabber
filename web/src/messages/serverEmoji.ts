// A server's own emoji (GEL-349). On the wire one is `<:name:id>`, in a
// message's text and as a reaction: the id says which, the name is the one
// it had then, for readers who do not have it. Drafts show `:name:`. The
// server reads the same token (backend/api/src/messages/tokens.rs), and the
// desktop app too.

import type { ServerEmoji } from "../servers/types.ts";
import type { Reaction } from "./types.ts";

const TOKEN =
  /^<:([a-z0-9_]{2,32}):([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>$/i;

export const emojiToken = (emoji: Pick<ServerEmoji, "id" | "name">) =>
  `<:${emoji.name}:${emoji.id}>`;

/** What `<:name:id>` names; null for any other emoji. */
export function parseEmojiToken(
  emoji: string,
): Pick<ServerEmoji, "id" | "name"> | null {
  const match = TOKEN.exec(emoji);
  return match && { name: match[1], id: match[2].toLowerCase() };
}

/** A reaction or a pick in words: `:name:` for a server's own emoji, under
 * its name of today where it is in `known`. */
export function emojiInWords(
  emoji: string,
  known: readonly ServerEmoji[],
): string {
  const named = parseEmojiToken(emoji);
  if (!named) return emoji;
  return `:${known.find(({ id }) => id === named.id)?.name ?? named.name}:`;
}

/** `emoji` as the reactions of a message hold it: one of the server's keeps
 * the name it was first given with. */
export function reactionKey(
  reactions: readonly Reaction[],
  emoji: string,
): string {
  const id = parseEmojiToken(emoji)?.id;
  if (!id) return emoji;
  return (
    reactions.find((reaction) => parseEmojiToken(reaction.emoji)?.id === id)
      ?.emoji ?? emoji
  );
}
