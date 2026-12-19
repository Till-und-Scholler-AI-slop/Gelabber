// A message in short, as plain text: for a question about it (GEL-108), the
// pin list (GEL-116) and a screen reader on the focused message (GEL-104).

import type { ServerEmoji } from "../servers/types.ts";
import { plainLines } from "./markdown.ts";
import {
  readableMentions,
  type LinkedChannel,
  type MentionMember,
} from "./mentions.ts";
import { plainLine } from "./system.ts";
import { asGif, type Message } from "./types.ts";
import { voiceExcerpt } from "./voiceMessage.ts";

/** Lines and characters of the message at most, as in the desktop app. */
const LINES_MAX = 3;
const CHARS_MAX = 200;

/** Whom and what the tokens of a message name, as its reader knows them. */
export type Names = {
  members: readonly MentionMember[];
  roles: readonly MentionMember[];
  channels: readonly LinkedChannel[];
  emoji: readonly ServerEmoji[];
};

/** The message's lines as plain text, spoilers masked; what it is where it
 *  has no text, and none for files alone. */
function plainExcerpt(message: Message, names: Names): string[] {
  const said = plainLine(message);
  if (said !== null) return [said];
  const lines = plainLines(message.content).map((line) =>
    readableMentions(
      line,
      names.members,
      names.roles,
      names.channels,
      names.emoji,
    ),
  );
  if (lines.length > 0) return lines;
  const voice = message.attachments.find((file) => file.voice)?.voice;
  if (voice) return [voiceExcerpt(voice.duration_ms)];
  return asGif(message.gif) ? ["GIF"] : []; // i18n-ok
}

/** `text` in at most CHARS_MAX characters, with "…" where `more` follows
 *  or it was cut. */
function cut(text: string, more = false): string {
  const short = Array.from(text).slice(0, CHARS_MAX).join("");
  return short === text && !more ? text : `${short.trimEnd()}…`;
}

/** The message's first lines, for a question about it and the pin list;
 *  empty for files alone. */
export function messageExcerpt(message: Message, names: Names): string {
  const lines = plainExcerpt(message, names);
  return cut(lines.slice(0, LINES_MAX).join("\n"), lines.length > LINES_MAX);
}

/** What a screen reader says after the message's author and time; a poll's
 *  card says what it is itself. */
export function spokenExcerpt(message: Message, names: Names): string {
  if (message.poll) return cut(message.content);
  return cut(plainExcerpt(message, names).join(" "));
}
