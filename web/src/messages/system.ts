// The messages that are no text someone wrote, as one line of plain text: a
// poll's question and the lines the server writes itself (GEL-90).

import { text, texts } from "../api/shapes.ts";
import { translate } from "../i18n/catalog.ts";
import { chat } from "../i18n/catalogs/chat.ts";
import { formatList } from "../i18n/format.ts";
import { personName } from "../components/personName.ts";
import type { Message, SystemMessage } from "./types.ts";

/** Someone a line of the server names, by their name at that moment. */
export type LinePerson = { id: string; name: string };

/** The name a line shows for someone: their current one where the reader
 *  knows it. By default the one the line stored. */
export type LineNames = (person: LinePerson) => string;

/** What a line of the server says it with. */
export type SystemLineMessage = Pick<Message, "content" | "author"> & {
  system: SystemMessage;
};

const storedName: LineNames = (person) => person.name;

const isPerson = (value: unknown): value is LinePerson =>
  value !== null &&
  typeof value === "object" &&
  "id" in value &&
  "name" in value &&
  text(value.id) &&
  text(value.name);

/** A line of the server in the reader's language. A kind this client does
 *  not know, or cannot read, shows `content`. `viewer`: the reader, whom a
 *  line may call "Du". */
export function systemText(
  { system, content, author }: SystemLineMessage,
  nameOf: LineNames = storedName,
  viewer?: string,
): string {
  switch (system.kind) {
    case "member_joined":
      return translate(chat, "system.memberJoined", {
        name: author.deleted ? personName(author) : nameOf(author),
      });
    case "poll_ended":
      return pollEnded(system.params) ?? content;
    case "group_renamed":
    case "group_added":
    case "group_left":
      return groupLine(system, nameOf) ?? content;
    case "call":
      return callLine(system.params, nameOf, viewer) ?? content;
    default:
      return content;
  }
}

function pollEnded(params: SystemMessage["params"]): string | null {
  const { question, winners } = params;
  if (!text(question) || !texts(winners)) return null;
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

/** A group's renaming, its new members and who left (GEL-311). */
function groupLine(system: SystemMessage, nameOf: LineNames): string | null {
  const { by, name, users, user } = system.params;
  switch (system.kind) {
    case "group_renamed":
      if (!isPerson(by)) return null;
      if (name === null)
        return translate(chat, "system.groupNameRemoved", { by: nameOf(by) });
      return text(name)
        ? translate(chat, "system.groupRenamed", { by: nameOf(by), name })
        : null;
    case "group_added":
      if (!isPerson(by) || !Array.isArray(users) || users.length === 0)
        return null;
      if (!users.every(isPerson)) return null;
      return translate(chat, "system.groupAdded", {
        by: nameOf(by),
        users: formatList(users.map(nameOf)),
      });
    case "group_left":
      return isPerson(user)
        ? translate(chat, "system.groupLeft", { user: nameOf(user) })
        : null;
    default:
      return null;
  }
}

/** A call that ended (GEL-322): who called and how long it lasted, or that
 * nobody took it. */
function callLine(
  { by, seconds }: SystemMessage["params"],
  nameOf: LineNames,
  viewer: string | undefined,
): string | null {
  if (!isPerson(by)) return null;
  const own = by.id === viewer;
  if (seconds === null)
    return own
      ? translate(chat, "system.callOwnMissed")
      : translate(chat, "system.callMissed", { name: nameOf(by) });
  if (typeof seconds !== "number") return null;
  const length = callLength(seconds);
  return own
    ? translate(chat, "system.callOwn", { length })
    : translate(chat, "system.call", { name: nameOf(by), length });
}

/** Hours and minutes; seconds only for a call shorter than a minute, as
 * the server says it (`length` in backend/api/src/i18n/calls.rs). */
function callLength(seconds: number): string {
  if (seconds < 60)
    return translate(chat, "system.callSeconds", { count: seconds });
  const minutes = Math.floor(seconds / 60) % 60;
  const hours = Math.floor(seconds / 3600);
  return [
    ...(hours > 0
      ? [translate(chat, "system.callHours", { count: hours })]
      : []),
    ...(minutes > 0
      ? [translate(chat, "system.callMinutes", { count: minutes })]
      : []),
  ].join(" ");
}

/** "Umfrage: {question}", where a poll stands on one line. */
export const pollLine = (question: string): string =>
  translate(chat, "poll.line", { question });

/** What one-line places say for a poll or a line of the server, plain text;
 *  null for a message someone wrote. */
export function plainLine(
  message: Pick<Message, "content" | "author" | "poll" | "system">,
): string | null {
  const { system } = message;
  if (system) return systemText({ ...message, system });
  return message.poll ? pollLine(message.content) : null;
}
