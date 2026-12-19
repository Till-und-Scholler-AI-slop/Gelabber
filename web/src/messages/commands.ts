// Slash commands in the composer (GEL-85): a draft that starts with "/" and
// a name runs one instead of going out as a message. A new command is one
// entry in COMMANDS here and one in the desktop app's
// desktop/ui/src/screens/chat/commands.rs; both are held to
// commands.cases.json. So are the two text commands (GEL-340): "s/old/new"
// edits my last message, and "+" with an emoji reacts to the newest one.

import type { chat } from "../i18n/catalogs/chat.ts";
import { onlyEmojiCount } from "./emojiText.ts";
import { linePrefix, parseInline, parseMessage } from "./markdown.ts";
import { tokenSpans } from "./mentions.ts";
import { parseEmojiToken } from "./serverEmoji.ts";
import type { Typed } from "./typed.ts";

/** What a draft does when it is sent. */
export type Plan =
  | { kind: "send"; text: string }
  | { kind: "gif"; search: string }
  | { kind: "message"; name: string }
  /** In my last message, `by` takes the place of the first `find`; both as
   * they are sent. */
  | { kind: "replace"; find: string; by: string }
  /** The emoji goes on the newest message. */
  | { kind: "react"; emoji: string }
  | { kind: "poll"; question: string }
  /** A command that lacks the text it needs. */
  | { kind: "incomplete" }
  | { kind: "unknown" };

/** Where the draft is written and what its author may do there. */
export type CommandContext = { gifs: boolean; polls: boolean };

export type Command = {
  name: string;
  /** What it does, in one line of the list. */
  about: Extract<keyof typeof chat.de, `commands.about.${string}`>;
  /** Left out where this is false: not listed, and unknown when typed. */
  available?: (context: CommandContext) => boolean;
  /** `wire` turns the names and emoji codes of `args` into what is sent. */
  run: (args: string, wire: (text: string) => string) => Plan;
};

/** ¯\_(ツ)_/¯ as the message markdown reads it. */
const SHRUG = "¯\\\\\\_(ツ)\\_/¯";

const COMMANDS: readonly Command[] = [
  {
    name: "gif",
    about: "commands.about.gif",
    available: ({ gifs }) => gifs,
    run: (args) => ({ kind: "gif", search: args }),
  },
  {
    name: "poll",
    about: "commands.about.poll",
    available: ({ polls }) => polls,
    run: (args) => ({ kind: "poll", question: args }),
  },
  {
    name: "spoiler",
    about: "commands.about.spoiler",
    run: (args, wire) => formatted(wire(args), "spoiler", ["||"]),
  },
  {
    name: "me",
    about: "commands.about.me",
    run: (args, wire) => formatted(wire(args), "em", ["*", "_"]),
  },
  {
    name: "shrug",
    about: "commands.about.shrug",
    run: (args, wire) => ({
      kind: "send",
      text: args ? `${wire(args)} ${SHRUG}` : SHRUG,
    }),
  },
  {
    name: "msg",
    about: "commands.about.msg",
    run: (args) => ({ kind: "message", name: args.replace(/^@/, "") }),
  },
];

export function commandsIn(context: CommandContext): Command[] {
  return COMMANDS.filter(({ available }) => available?.(context) ?? true);
}

/** The "/" and the letters after it, up to a space or the end. "/home/x" and
 * "/ text" are text. */
const NAME = /^\/(\p{Alphabetic}+)(?=\s|$)/u;

/** The command name `draft` starts with, known or not; empty for a "/" so
 * far. */
export function commandName(draft: string): Typed | null {
  const query = draft === "/" ? "" : NAME.exec(draft)?.[1];
  return query === undefined ? null : { start: 0, query };
}

/** The commands whose name starts with `query`. */
export function commandSuggestions(
  query: string,
  commands: readonly Command[],
): Command[] {
  const typed = query.toLowerCase();
  return commands.filter(({ name }) => name.startsWith(typed));
}

const REPLACE = /^s\/([^/]+)\/([^/]*)$/;

/** The text command `draft` is; null for any other text, one with a space in
 * front too. */
function textCommand(
  draft: string,
  wire: (text: string) => string,
): Plan | null {
  const replace = REPLACE.exec(draft);
  if (replace)
    return { kind: "replace", find: wire(replace[1]), by: wire(replace[2]) };
  if (!draft.startsWith("+")) return null;
  const emoji = wire(draft).slice(1).trimEnd();
  const one = onlyEmojiCount(emoji) === 1 || parseEmojiToken(emoji) !== null;
  return emoji === emoji.trimStart() && one ? { kind: "react", emoji } : null;
}

/** What sending `draft` does; with files or a GIF `attached`, a text command
 * is text. */
export function planDraft(
  draft: string,
  commands: readonly Command[],
  wire: (text: string) => string,
  attached = false,
): Plan {
  const typed = commandName(draft);
  if (!typed?.query) {
    const command = attached ? null : textCommand(draft, wire);
    if (command) return command;
    const text = draft.startsWith("//") ? draft.slice(1) : draft;
    return { kind: "send", text: wire(text) };
  }
  const name = typed.query.toLowerCase();
  const command = commands.find((known) => known.name === name);
  if (!command) return { kind: "unknown" };
  return command.run(draft.slice(1 + typed.query.length).trim(), wire);
}

/** The draft that sends `text` as it is. */
export function literalDraft(text: string): string {
  if (commandName(text)?.query || text.startsWith("//")) return `/${text}`;
  // A `:name:` behind the "+" may become an emoji. The space does not go out:
  // a message is sent trimmed.
  return text.startsWith("+:") || textCommand(text, (typed) => typed)
    ? ` ${text}`
    : text;
}

/** `content` with `by` in the place of the first `find`, compared letter by
 * letter; null without one. What is only part of a mention's, a channel's,
 * a time's or an emoji's token is no match: nobody sees that text. */
export function replaceFirst(
  content: string,
  find: string,
  by: string,
): string | null {
  const tokens = tokenSpans(content);
  for (
    let at = content.indexOf(find);
    at >= 0;
    at = content.indexOf(find, at + 1)
  ) {
    const end = at + find.length;
    const cuts = tokens.some(
      ([from, to]) => at < to && end > from && (at > from || end < to),
    );
    if (!cuts) return content.slice(0, at) + by + content.slice(end);
  }
  return null;
}

/** `text` inside the first of `marks` that formats all of it and leaves the
 * formatting in it as it was; where none does, what is in its way is
 * escaped. */
function formatted(
  text: string,
  type: "em" | "spoiler",
  marks: readonly [string, ...string[]],
): Plan {
  const inner = text.trim();
  if (!inner) return { kind: "incomplete" };
  const whole = [
    [{ type: "paragraph", children: [{ type, children: parseInline(inner) }] }],
    // Around a code block a spoiler holds blocks; nothing else does.
    [{ type, blocks: parseMessage(inner) }],
  ].map((blocks) => JSON.stringify(blocks));
  const mark = marks.find((mark) =>
    whole.includes(JSON.stringify(parseMessage(mark + inner + mark))),
  );
  if (mark) return { kind: "send", text: mark + inner + mark };
  return {
    kind: "send",
    text: marks[0] + escapeMarks(inner, marks[0][0]) + marks[0],
  };
}

/** `text` with a backslash before all that could end a format marked with
 * `char`: the character itself, code, a quote or other marked line, and a
 * backslash that would escape the closing mark. An address holding such a
 * character no longer is a link. */
function escapeMarks(text: string, char: string): string {
  const lines = text
    .split("\n")
    .map((line, n) =>
      n > 0 && linePrefix(line) > 0 ? line.replace(/^[ \t]*\d*/, "$&\\") : line,
    );
  const breaks = `[\\\\\`${char}]`;
  return lines
    .join("\n")
    .replace(
      new RegExp(`\\\\[^\\p{L}\\p{N}\\s]|${breaks}|:(?=//\\S*${breaks})`, "gu"),
      (found) => (found.length > 1 ? found : `\\${found}`),
    );
}
