// A channel's topic (GEL-186): what it is for, written like a message.

import { plainLines } from "../messages/markdown.ts";
import type { Names } from "../messages/excerpt.ts";
import { readableMentions } from "../messages/mentions.ts";

export const TOPIC_MAX = 1024;

/** The first line as plain text, for the header; what the topic starts with
 * where it has no text of its own. */
export function topicLine(topic: string, names: Names): string {
  const [first = topic] = plainLines(topic);
  return readableMentions(
    first,
    names.members,
    names.roles,
    names.channels,
    names.emoji,
  );
}
