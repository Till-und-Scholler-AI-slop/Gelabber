// A channel's topic (GEL-186): what it is for, written like a message.

import { plainLines } from "../messages/markdown.ts";
import type { Names } from "../messages/excerpt.ts";
import { readableMentions } from "../messages/mentions.ts";
import type { Channel } from "./types.ts";

export const TOPIC_MAX = 1024;

/** Whether the server keeps topics: a v0.30 one sends none with its
 * channels, and would drop what its dialogs send (remove in v0.32). */
export const knowsTopics = (channels: readonly Pick<Channel, "topic">[]) =>
  channels.every((channel) => channel.topic !== undefined);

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
