// The messages that are no text someone wrote, as one line of plain text: a
// poll's question and the lines the server writes itself (GEL-90).

import { text, texts } from "../api/shapes.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatList } from "../i18n/format.ts";
import type { Message, SystemMessage } from "./types.ts";

/** A line of the server in the reader's language. A kind this client does
 *  not know, or cannot read, shows `content`. */
export function systemText(system: SystemMessage, content: string): string {
  const { question, winners } = system.params;
  if (system.kind !== "poll_ended" || !text(question) || !texts(winners))
    return content;
  const quoted = winners.map((answer) =>
    translate(chat, "system.quoted", { text: answer }),
  );
  const ended = translate(chat, "system.pollEnded", { question });
  const result =
    quoted.length === 0
      ? translate(chat, "system.pollNoVotes")
      : quoted.length === 1
        ? translate(chat, "system.pollWinner", { answer: quoted[0]! })
        : translate(chat, "system.pollTie", { answers: formatList(quoted) });
  return `${ended} ${result}`;
}

/** "Umfrage: {question}", where a poll stands on one line. */
export const pollLine = (question: string): string =>
  translate(chat, "poll.line", { question });

/** What one-line places say for a poll or a line of the server, plain text;
 *  null for a message someone wrote. */
export function plainLine(
  message: Pick<Message, "content" | "poll" | "system">,
): string | null {
  if (message.system) return systemText(message.system, message.content);
  return message.poll ? pollLine(message.content) : null;
}
