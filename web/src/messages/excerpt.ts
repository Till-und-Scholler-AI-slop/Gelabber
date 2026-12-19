// What the question "Nachricht löschen?" shows of a message (GEL-108).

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

/** The message's first lines as plain text, spoilers masked; what it is
 *  where it has no text, and empty for files alone. */
export function deleteExcerpt(message: Message, names: Names): string {
  const said = plainLine(message);
  const lines =
    said !== null
      ? [said]
      : plainLines(message.content).map((line) =>
          readableMentions(
            line,
            names.members,
            names.roles,
            names.channels,
            names.emoji,
          ),
        );
  if (lines.length === 0) {
    const voice = message.attachments.find((file) => file.voice)?.voice;
    if (voice) return voiceExcerpt(voice.duration_ms);
    return asGif(message.gif) ? "GIF" : ""; // i18n-ok
  }
  const text = lines.slice(0, LINES_MAX).join("\n");
  const cut = Array.from(text).slice(0, CHARS_MAX).join("");
  return cut === text && lines.length <= LINES_MAX ? text : `${cut.trimEnd()}…`;
}
