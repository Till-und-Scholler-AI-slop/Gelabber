// Message markdown (#250): the Discord-flavoured subset, parsed on the client
// into a small tree. The server stores and validates raw text only. Nothing
// here produces HTML from the text, so a tag stays text and only http(s) and
// mailto links become links.
//
// Blocks: ```lang fenced code```, `> quote` lines, `>>> ` (rest of the
// message), `# ` to `### ` headings, `-# ` subtext and `- `, `* ` or `1. `
// lists with one level of indentation (GEL-333), the last three only
// outside quotes. Inline: **bold**, *italic* / _italic_, __underline__,
// ~~strike~~, ||spoiler|| (around code blocks a block of its own, GEL-112),
// `code`, bare http(s) URLs, <url> (a link without
// preview), [text](url) and [text](<url>), <@user-id> and <@&role-id>
// mentions, <#channel-id>, times (<t:unix> and <t:unix:style>, GEL-338), a
// server's own emoji (<:name:id>, GEL-349), @everyone / @here and
// \-escapes. No tables or images.
//
// "About me" on a profile card reads the inline formatting and links only
// (`parseProfileText`, GEL-87).
//
// The desktop app has the same parser (desktop/ui/src/screens/chat/
// markdown.rs); both are held to the trees in markdown.cases.json and
// profileText.cases.json.

export type Inline =
  | { type: "text"; text: string }
  | {
      type: "strong" | "em" | "underline" | "strike" | "spoiler";
      children: Inline[];
    }
  | { type: "code"; text: string }
  | { type: "link"; href: string; text: string; suppressed: boolean }
  | { type: "mention"; userId: string }
  | { type: "role"; roleId: string }
  | { type: "everyone" | "here" }
  | { type: "channel"; channelId: string }
  | TimeToken
  | EmojiToken;

/** How a time is written: the time of day, date and time, or the distance
 * from now. */
export type TimeStyle = "t" | "f" | "R";
/** A moment in Unix seconds, which every reader sees in their time zone. */
export type TimeToken = { type: "time"; at: number; style: TimeStyle };

/** A server's own emoji, with the name it had when it was written. */
export type EmojiToken = { type: "emoji"; id: string; name: string };

/** A list's first number as typed; null for bullets. */
type ListStart = number | null;
/** A list inside a list's item; it holds no further list. */
export type SubList = { start: ListStart; items: Inline[][] };
export type ListItem = { children: Inline[]; lists: SubList[] };

export type Block =
  | { type: "paragraph" | "quote" | "subtext"; children: Inline[] }
  | { type: "heading"; level: 1 | 2 | 3; children: Inline[] }
  | { type: "list"; start: ListStart; items: ListItem[] }
  | { type: "codeblock"; lang: string | null; text: string }
  /** `||…||` around a code block; none of `blocks` is another one. */
  | { type: "spoiler"; blocks: Block[] };

const FENCE = "```";
/** Nested formatting deeper than this stays literal text. */
const MAX_DEPTH = 8;
const LANG = /^([A-Za-z0-9_+#.-]{1,32})\n/;
const URL_START = /^https?:\/\/[^\s<>"]+/i;
const ANGLE_LINK = /^<((?:https?:\/\/|mailto:)[^\s<>"]+)>/i;
const HEADING = /^(#{1,3}) +([^ ][^]*)$/;
const SUBTEXT = /^-# +([^ ][^]*)$/;
const ITEM = /^([ \t]*)(?:[-*]|(\d{1,9})\.) +([^ ][^]*)$/;
/** `[text](` or `[text](<` before a web or mail address. */
const MASK =
  /\[((?:\\[^\n]|[^[\]\\\n])+)\]\((<?)(?=(?:https?:\/\/|mailto:)[^\s<>"])/iy;
const MASKED_URL = /[^\s<>"]{1,2048}/y;
/** White space and characters that draw nothing. */
export const INVISIBLE = /[\s\u0085\u2800\p{Default_Ignorable_Code_Point}]/gu;
const MENTION =
  /^<@(&?)([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/i;
const CHANNEL =
  /^<#([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/i;
/** Discord's time, with each of its styles. */
const TIME = /^<t:(-?\d{1,12})(?::([tTdDfFR]))?>/;
const EMOJI =
  /^<:([A-Za-z0-9_]{2,32}):([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})>/i;
// The word boundaries the server uses for mentions (#241).
const KEYWORD = /^@(everyone|here)(?![\p{L}\p{N}_@-])/u;
const KEYWORD_BEFORE = /[\p{L}\p{N}_@/-]/u;
const WORD = /[\p{L}\p{N}_]/u;
const ALNUM = /[\p{L}\p{N}]/u;
const SPACE = /\s/;

type Mark = {
  mark: string;
  type: "strong" | "em" | "underline" | "strike" | "spoiler";
};
// Longer marks first, so `**` is bold before it is tried as two italics.
const MARKS: Mark[] = [
  { mark: "**", type: "strong" },
  { mark: "__", type: "underline" },
  { mark: "~~", type: "strike" },
  { mark: "||", type: "spoiler" },
  { mark: "*", type: "em" },
  { mark: "_", type: "em" },
];

/** What `[from, to)` of the source is drawn as: formatted, code, a `mark`
 * the message shows none of, a `token` or an `@everyone` / `@here`. */
export type Style = Mark["type"] | "code" | "mark" | "token" | "keyword";
type Paint = (from: number, to: number, style: Style) => void;

/** A message reads everything; a profile's "About me" only the inline
 * formatting and links, and keeps tokens, `@everyone` and ``` as typed. */
type Reading = "message" | "profile";

/** "About me" on a profile card (GEL-87): one paragraph of bold, italic,
 * underline, strike, code, spoilers and links. Headings, lists, quotes,
 * code blocks, mentions, channels, times and a server's own emoji stay as
 * typed. */
export function parseProfileText(src: string): Block[] {
  if (!src) return [];
  const children = parseInline(src, 0, undefined, "profile");
  return [{ type: "paragraph", children }];
}

/** The message as blocks; an empty message has none. `paint` hears where in
 * `src` each style is, an outer one before those inside it. */
export function parseMessage(src: string, paint?: Paint): Block[] {
  const blocks: Block[] = [];
  for (const part of messageParts(src)) {
    if (part.type === "text") {
      pushText(
        blocks,
        src.slice(part.from, part.to),
        paint && shifted(paint, part.from),
      );
      continue;
    }
    if (part.type === "spoiler") {
      const { from, to } = part.inner;
      paint?.(from - 2, from, "mark");
      paint?.(from, to, "spoiler");
      paint?.(to, to + 2, "mark");
      blocks.push({
        type: "spoiler",
        blocks: parseMessage(
          src.slice(from, to),
          paint && shifted(paint, from),
        ),
      });
      continue;
    }
    blocks.push(part.code);
    if (!paint) continue;
    const start = src.indexOf(FENCE, part.from);
    const open = start + FENCE.length;
    const code = open + (LANG.exec(src.slice(open, part.to))?.[1].length ?? 0);
    const close = part.to - FENCE.length;
    paint(start, code, "mark");
    paint(code, close, "code");
    paint(close, part.to, "mark");
  }
  return blocks;
}

/** `paint` for a piece of its source that starts at `at`. */
const shifted =
  (paint: Paint, at: number): Paint =>
  (from, to, style) =>
    paint(from + at, to + at, style);

/** A stretch of the source: text, a ``` block, or a spoiler around one, whose
 * text without the marks is `inner`. */
type Part = { from: number; to: number } & (
  | { type: "text" }
  | { type: "code"; code: Block }
  | { type: "spoiler"; inner: { from: number; to: number } }
);

/** `src` cut at its ``` blocks and the spoilers that hold some: each one, and
 * the text between them (its line breaks beside a block left out). */
function messageParts(src: string): Part[] {
  const parts: Part[] = [];
  let from = 0;
  let i = 0;
  /** Adds the part from `i` to `to`, after the text before it. */
  const cut = (part: (from: number) => Part, to: number) => {
    const end = i > from && src[i - 1] === "\n" ? i - 1 : i;
    parts.push({ type: "text", from, to: end }, part(end));
    i = src[to] === "\n" ? to + 1 : to;
    from = i;
  };
  /** No `||` from here on closes. */
  let unclosed = !src.includes("||");
  /** Where the code span or link around `i` ends: no spoiler opens in it. */
  let atom = 0;
  while (i < src.length) {
    if (src[i] === "\\") {
      // The inline pass drops the backslash.
      i += 2;
      continue;
    }
    const fence = fenceAt(src, i);
    if (fence) {
      const { code, end } = fence;
      cut((from) => ({ type: "code", code, from, to: end }), end);
      continue;
    }
    if (!unclosed && i >= atom) {
      atom = atomEnd(src, i);
      if (atom === i && src.startsWith("||", i)) {
        const spoiler = spoilerAt(src, i);
        if (!spoiler) unclosed = true;
        else if (spoiler.code) {
          const { end } = spoiler;
          const inner = { from: i + 2, to: end - 2 };
          cut((from) => ({ type: "spoiler", inner, from, to: end }), end);
          continue;
        } else if (spoiler.end > i + 4) {
          // The inline pass hides this one.
          i = spoiler.end;
          continue;
        }
      }
    }
    i++;
  }
  parts.push({ type: "text", from, to: src.length });
  return parts;
}

/** The ``` block at `i` and where it ends. */
function fenceAt(src: string, i: number): { code: Block; end: number } | null {
  if (!src.startsWith(FENCE, i)) return null;
  const close = src.indexOf(FENCE, i + FENCE.length);
  const code = close === -1 ? null : codeBlock(src.slice(i + 3, close));
  return code && { code, end: close + FENCE.length };
}

/** Where the `||…||` that opens at `i` ends, and whether a ``` block is in
 * it; null where nothing closes it. */
function spoilerAt(
  src: string,
  i: number,
): { end: number; code: boolean } | null {
  let code = false;
  let j = i + 2;
  while (j < src.length) {
    const fence = fenceAt(src, j);
    if (fence) {
      code = true;
      j = fence.end;
    } else if (src.startsWith("||", j)) {
      return { end: j + 2, code };
    } else {
      j = Math.max(atomEnd(src, j), j + 1);
    }
  }
  return null;
}

function codeBlock(body: string): Block | null {
  const lang = LANG.exec(body);
  let text = lang ? body.slice(lang[0].length) : body;
  if (text.startsWith("\n")) text = text.slice(1);
  if (text.endsWith("\n")) text = text.slice(0, -1);
  if (text.trim() === "") return null;
  return { type: "codeblock", lang: lang ? lang[1].toLowerCase() : null, text };
}

/** Text between code blocks, run by run. */
function pushText(blocks: Block[], text: string, paint?: Paint) {
  let list: Extract<Block, { type: "list" }> | null = null;
  let at = 0;
  for (const run of lineRuns(text)) {
    const inline = paint && paintRun(paint, run, at);
    at += run.length + 1;
    if (run.type !== "item") {
      list = null;
      if (run.type === "paragraph" && run.text === "") continue;
      const children = parseInline(run.text, 0, inline);
      blocks.push(
        run.type === "heading"
          ? { type: "heading", level: run.level, children }
          : { type: run.type, children },
      );
      continue;
    }
    const { start } = run;
    const children = parseInline(run.text, 0, inline);
    if (list && run.nested) {
      const { lists } = list.items[list.items.length - 1];
      let sub = lists.at(-1);
      if (!sub || !sameKind(sub.start, start)) {
        sub = { start, items: [] };
        lists.push(sub);
      }
      sub.items.push(children);
      continue;
    }
    if (!list || !sameKind(list.start, start)) {
      list = { type: "list", start, items: [] };
      blocks.push(list);
    }
    list.items.push({ children, lists: [] });
  }
}

/** Paints the run at `at` but for its inline marks, and gives what paints
 * those, in its `text`. */
function paintRun(paint: Paint, run: Run, at: number): Paint {
  /** Where each character of the text is in the source. */
  const places: number[] = [];
  for (const [n, line] of run.text.split("\n").entries()) {
    if (n > 0) places.push(at++);
    const mark = run.marks[n] ?? 0;
    if (mark > 0) paint(at, at + mark, "mark");
    at += mark;
    for (let k = 0; k < line.length; k++) places.push(at++);
  }
  if (run.type === "heading") paint(places[0], at, "strong");
  return (from, to, style) => paint(places[from], places[to - 1] + 1, style);
}

/** Lines that inline formatting reads as one: a paragraph, a quote or a
 * single marked line. `text` is without the line marks, `marks` is how long
 * each line's is (none past its end); `length` counts the lines as written,
 * with the line breaks between them. */
type Run = (MarkedLine | { type: "paragraph" | "quote"; text: string }) & {
  length: number;
  marks: number[];
};

function lineRuns(text: string): Run[] {
  if (text === "") return [];
  const runs: Run[] = [];
  const add = (type: "paragraph" | "quote", line: string, length: number) => {
    const last = runs.at(-1);
    const mark = length - line.length;
    if (last?.type === type) {
      last.text += `\n${line}`;
      last.length += 1 + length;
      last.marks.push(mark);
    } else runs.push({ type, text: line, length, marks: [mark] });
  };
  const lines = text.split("\n");
  const held = heldLines(text);
  for (const [n, line] of lines.entries()) {
    if (line.startsWith(">>> ")) {
      const rest = lines.slice(n).join("\n");
      add("quote", rest.slice(4), rest.length);
      break;
    }
    if (line.startsWith("> ")) {
      add("quote", line.slice(2), line.length);
      continue;
    }
    const marked = held.has(n) ? null : markedLine(line);
    const inList = runs.at(-1)?.type === "item";
    if (!marked || (marked.type === "item" && marked.nested && !inList))
      add("paragraph", line, line.length);
    else
      runs.push({
        ...marked,
        length: line.length,
        marks: [line.length - marked.text.length],
      });
  }
  return runs;
}

const sameKind = (a: ListStart, b: ListStart) => (a === null) === (b === null);

type MarkedLine =
  | { type: "heading"; level: 1 | 2 | 3; text: string }
  | { type: "subtext"; text: string }
  | { type: "item"; nested: boolean; start: ListStart; text: string };

/** The line as a heading, subtext or list item; null when it is none. */
function markedLine(line: string): MarkedLine | null {
  const heading = HEADING.exec(line);
  if (heading)
    return {
      type: "heading",
      level: heading[1].length as 1 | 2 | 3,
      text: heading[2],
    };
  const subtext = SUBTEXT.exec(line);
  if (subtext) return { type: "subtext", text: subtext[1] };
  const item = ITEM.exec(line);
  if (!item) return null;
  return {
    type: "item",
    nested: item[1] !== "",
    start: item[2] === undefined ? null : Number(item[2]),
    text: item[3],
  };
}

/** How many characters make a line a quote, a heading, subtext or a list
 * item; 0 for a line of text. */
export function linePrefix(line: string): number {
  const quote = /^>(?:>>)? /.exec(line);
  if (quote) return quote[0].length;
  return line.length - (markedLine(line)?.text.length ?? line.length);
}

/** The lines that share a spoiler or a code span with another line. They
 * stay text: cut into a block of its own, such a line would show what the
 * spoiler hides. */
function heldLines(src: string): Set<number> {
  const held = new Set<number>();
  let line = 0;
  let spoilers = true;
  let i = 0;
  while (i < src.length) {
    let end = atomEnd(src, i);
    if (spoilers && end === i && src.startsWith("||", i)) {
      const close = findCloser(src, i + 2, "||");
      if (close === -1) spoilers = false;
      else if (close > i + 2) end = close + 2;
    }
    if (end === i) end = i + 1;
    const spans = src[i] === "`" || src[i] === "|";
    const first = line;
    for (let k = i; k < end; k++) if (src[k] === "\n") line++;
    if (spans && line > first) for (let n = first; n <= line; n++) held.add(n);
    i = end;
  }
  return held;
}

/** Where `src` is prose: the stretches `[from, to)` outside code blocks,
 * code spans, links and characters escaped with a backslash. The text of a
 * `[text](url)` is prose too. */
export function proseSpans(src: string): [number, number][] {
  const spans: [number, number][] = [];
  for (const part of messageParts(src)) {
    if (part.type === "code") continue;
    if (part.type === "spoiler") {
      const { from, to } = part.inner;
      for (const [start, end] of proseSpans(src.slice(from, to)))
        spans.push([from + start, from + end]);
      continue;
    }
    const { from, to } = part;
    let at = from;
    // A code span ends within its run.
    for (const { length } of lineRuns(src.slice(from, to))) {
      for (const [start, end] of proseInline(src.slice(at, at + length)))
        spans.push([at + start, at + end]);
      at += length + 1;
    }
  }
  return spans;
}

/** `proseSpans` of one run. */
function proseInline(src: string): [number, number][] {
  const spans: [number, number][] = [];
  let from = 0;
  let i = 0;
  /** Nothing from `i` to `end` is prose. */
  const leaveOut = (end: number) => {
    if (i > from) spans.push([from, i]);
    from = Math.max(from, end);
  };
  const skip = (length: number) => {
    leaveOut(i + length);
    i += length;
  };
  while (i < src.length) {
    if (escapes(src, i)) {
      skip(2);
    } else if (src[i] === "`") {
      const run = runLength(src, i, "`");
      const end = codeSpanEnd(src, i, run);
      if (end === -1) i += run;
      else skip(end - i);
    } else {
      const masked = maskedLinkAt(src, i);
      const link = masked?.length ?? linkLengthAt(src, i);
      const at = i + 1;
      const inUrl = i < from;
      if (link) skip(link);
      else {
        // What only looks like an address stays as typed too: a change could
        // make it one.
        const url = urlRunAt(src, i);
        if (url) leaveOut(i + url.length);
        i++;
      }
      if (masked && !inUrl)
        for (const [start, end] of proseInline(masked.label))
          spans.push([at + start, at + end]);
    }
  }
  skip(0);
  return spans;
}

/** Whether the backslash at `i` escapes the character after it. */
function escapes(src: string, i: number): boolean {
  return (
    src[i] === "\\" &&
    i + 1 < src.length &&
    !ALNUM.test(src[i + 1]) &&
    !SPACE.test(src[i + 1])
  );
}

/** Inline formatting of one run of text, such as a paragraph. */
export function parseInline(
  src: string,
  depth = 0,
  paint?: Paint,
  reading: Reading = "message",
): Inline[] {
  const out: Inline[] = [];
  let text = "";
  const push = (node: Inline) => {
    if (text) out.push({ type: "text", text });
    text = "";
    out.push(node);
  };
  // A mark with no closer after one opener has none after a later one
  // either: not searching again keeps `*a *a *a …` linear.
  const unclosed = new Set<string>();
  let i = 0;
  outer: while (i < src.length) {
    const c = src[i];
    if (escapes(src, i)) {
      text += src[i + 1];
      i += 2;
      continue;
    }
    if (c === "`") {
      const run = runLength(src, i, "`");
      const end = codeSpanEnd(src, i, run);
      if (reading === "profile" && run >= 3) {
        const to = end === -1 ? i + run : end;
        text += src.slice(i, to);
        i = to;
        continue;
      }
      if (end === -1) {
        text += src.slice(i, i + run);
        i += run;
        continue;
      }
      let code = src.slice(i + run, end - run);
      if (
        code.length > 2 &&
        code.startsWith(" ") &&
        code.endsWith(" ") &&
        code.trim()
      )
        code = code.slice(1, -1);
      push({ type: "code", text: code });
      paint?.(i, i + run, "mark");
      paint?.(i + run, end - run, "code");
      paint?.(end - run, end, "mark");
      i = end;
      continue;
    }
    if (c === "<") {
      const token = tokenAt(src, i);
      if (token && reading === "profile") {
        text += src.slice(i, i + token.length);
        i += token.length;
        continue;
      }
      if (token) {
        push(token.node);
        paint?.(i, i + token.length, "token");
        i += token.length;
        continue;
      }
      const angle = ANGLE_LINK.exec(src.slice(i));
      const href = angle && safeHref(angle[1]);
      if (angle && href) {
        push({ type: "link", href, text: angle[1], suppressed: true });
        i += angle[0].length;
        continue;
      }
    }
    const masked = maskedLinkAt(src, i);
    if (masked) {
      const { href, label, suppressed } = masked;
      const shown = textOf(parseInline(label, depth + 1));
      push({ type: "link", href, text: shown, suppressed });
      i += masked.length;
      continue;
    }
    if (
      reading === "message" &&
      c === "@" &&
      (i === 0 || !KEYWORD_BEFORE.test(src[i - 1]))
    ) {
      const keyword = KEYWORD.exec(src.slice(i, i + 10));
      if (keyword) {
        push({ type: keyword[1] as "everyone" | "here" });
        paint?.(i, i + keyword[0].length, "keyword");
        i += keyword[0].length;
        continue;
      }
    }
    const url = bareUrlAt(src, i);
    if (url) {
      push({ type: "link", href: url.href, text: url.text, suppressed: false });
      i += url.text.length;
      continue;
    }
    if (depth < MAX_DEPTH) {
      for (const { mark, type } of MARKS) {
        if (unclosed.has(mark)) continue;
        if (!src.startsWith(mark, i) || !opens(src, i, mark)) continue;
        const from = i + mark.length;
        const close = findCloser(src, from, mark);
        if (close === -1) unclosed.add(mark);
        if (close <= from) continue;
        paint?.(i, from, "mark");
        paint?.(from, close, type);
        paint?.(close, close + mark.length, "mark");
        push({
          type,
          children: parseInline(
            src.slice(from, close),
            depth + 1,
            paint && shifted(paint, from),
            reading,
          ),
        });
        i = close + mark.length;
        continue outer;
      }
    }
    text += c;
    i++;
  }
  if (text) out.push({ type: "text", text });
  return out;
}

/** The mention, channel, time or server emoji written in `<…>` at `i`. The
 * server reads the same (backend/api/src/messages/tokens.rs). */
function tokenAt(
  src: string,
  i: number,
): { node: Inline; length: number } | null {
  if (src[i] !== "<") return null;
  // As long as the longest token, `<:name:id>`.
  const rest = src.slice(i, i + 72);
  const mention = MENTION.exec(rest);
  if (mention) {
    const id = mention[2].toLowerCase();
    return {
      node: mention[1]
        ? { type: "role", roleId: id }
        : { type: "mention", userId: id },
      length: mention[0].length,
    };
  }
  const channel = CHANNEL.exec(rest);
  if (channel)
    return {
      node: { type: "channel", channelId: channel[1].toLowerCase() },
      length: channel[0].length,
    };
  const emoji = EMOJI.exec(rest);
  if (emoji)
    return {
      node: { type: "emoji", id: emoji[2].toLowerCase(), name: emoji[1] },
      length: emoji[0].length,
    };
  const time = TIME.exec(rest);
  if (!time) return null;
  // Discord's other styles are dates and times too.
  const style = time[2] === "t" || time[2] === "R" ? time[2] : "f";
  return {
    node: { type: "time", at: Number(time[1]) || 0, style },
    length: time[0].length,
  };
}

function opens(src: string, i: number, mark: string): boolean {
  const next = src[i + mark.length];
  if (next === undefined) return false;
  if (mark === "*") return !SPACE.test(next);
  if (mark === "_")
    return !SPACE.test(next) && (i === 0 || !WORD.test(src[i - 1]));
  return true;
}

/** Where `mark` closes, scanning past escapes, code, links and mentions. */
function findCloser(src: string, from: number, mark: string): number {
  const single = mark.length === 1;
  let j = from;
  // Every step moves at least one character on, whatever a branch adds, so
  // the search ends on every input.
  const step = (to: number) => {
    j = Math.max(to, j + 1);
  };
  while (j < src.length) {
    const atom = atomEnd(src, j);
    if (atom > j) {
      step(atom);
      continue;
    }
    if (src.startsWith(mark, j)) {
      if (single) {
        // A double mark inside an italic is a nested bold or underline.
        if (src[j + 1] === mark) {
          step(j + runLength(src, j, mark));
          continue;
        }
        if (mark === "*" && SPACE.test(src[j - 1])) {
          step(j + 1);
          continue;
        }
        if (mark === "_" && j + 1 < src.length && WORD.test(src[j + 1])) {
          step(j + 1);
          continue;
        }
        return j;
      }
      if (mark === "**" || mark === "__") {
        // `***a***`: the outer bold closes on the run's last two marks.
        return j + runLength(src, j, mark[0]) - 2;
      }
      return j;
    }
    step(j + 1);
  }
  return -1;
}

/** Where an escape, code, link or mention that starts at `i` ends: no mark
 * closes inside one. `i` when none starts there. */
function atomEnd(src: string, i: number): number {
  const c = src[i];
  if (c === "\\") return i + 2;
  if (c === "`") {
    const run = runLength(src, i, "`");
    const end = codeSpanEnd(src, i, run);
    return end === -1 ? i + run : end;
  }
  if (c === "<") {
    const length =
      tokenAt(src, i)?.length ?? ANGLE_LINK.exec(src.slice(i))?.[0].length;
    if (length) return i + length;
  }
  const link = maskedLinkAt(src, i)?.length ?? bareUrlAt(src, i)?.text.length;
  return i + (link ?? 0);
}

function runLength(src: string, i: number, ch: string): number {
  let n = 0;
  while (src[i + n] === ch) n++;
  return n;
}

/** The end of a code span opened by `run` backticks at `i`, or -1: only a
 * run of the same length closes it, as on the server (`code_span_end` in
 * backend/api/src/previews/urls.rs). */
export function codeSpanEnd(src: string, i: number, run: number): number {
  let j = i + run;
  while (j < src.length) {
    const next = src.indexOf("`", j);
    if (next === -1) return -1;
    const len = runLength(src, next, "`");
    if (len === run) return next + len;
    j = next + len;
  }
  return -1;
}

/** The length of the link the parser sees at `i` (bare, `<url>` or
 * `[text](url)`), 0 if none: mentions inside it are part of the link (`mentions.ts`). */
export function linkLengthAt(src: string, i: number): number {
  if (src[i] === "<") {
    const angle = ANGLE_LINK.exec(src.slice(i, i + 2050));
    if (angle && safeHref(angle[1])) return angle[0].length;
  }
  return maskedLinkAt(src, i)?.length ?? bareUrlAt(src, i)?.text.length ?? 0;
}

/** `[text](url)` or `[text](<url>)` at `i`. Its text is one line without
 * further brackets, shows something, and holds no token and no spoiler:
 * those stay what they are, beside a plain link. The server reads the same
 * (`masked_link` in backend/api/src/previews/urls.rs). */
function maskedLinkAt(
  src: string,
  i: number,
): { label: string; href: string; suppressed: boolean; length: number } | null {
  if (src[i] !== "[") return null;
  MASK.lastIndex = i;
  const open = MASK.exec(src);
  if (!open) return null;
  const label = open[1];
  if (label.includes("||") || label.includes("<@")) return null;
  if (holdsToken(label)) return null;
  if (label.replace(INVISIBLE, "") === "") return null;
  const from = i + open[0].length;
  MASKED_URL.lastIndex = from;
  const run = MASKED_URL.exec(src)![0];
  const suppressed = open[2] !== "";
  const length = suppressed ? run.length : closingBracket(run);
  if (length === -1) return null;
  if (suppressed && !src.startsWith(">)", from + length)) return null;
  const href = safeHref(run.slice(0, length));
  if (!href) return null;
  const end = from + length + (suppressed ? 2 : 1);
  return { label, href, suppressed, length: end - i };
}

function holdsToken(text: string): boolean {
  for (let i = text.indexOf("<"); i !== -1; i = text.indexOf("<", i + 1))
    if (tokenAt(text, i)) return true;
  return false;
}

/** Where the `)` is that no `(` in `url` opened, or -1. */
function closingBracket(url: string): number {
  let open = 0;
  for (let k = 0; k < url.length; k++) {
    if (url[k] === "(") open++;
    else if (url[k] === ")" && open-- === 0) return k;
  }
  return -1;
}

/** What starts like a bare http(s) URL at `i`, up to the next space. */
function urlRunAt(src: string, i: number): string | null {
  const c = src[i];
  if (c !== "h" && c !== "H") return null;
  if (i > 0 && ALNUM.test(src[i - 1])) return null;
  return URL_START.exec(src.slice(i, i + 2048))?.[0] ?? null;
}

/** A bare http(s) URL starting at `i`, trailing punctuation left out. */
function bareUrlAt(
  src: string,
  i: number,
): { text: string; href: string } | null {
  const run = urlRunAt(src, i);
  if (!run) return null;
  const text = trimUrl(run);
  const href = safeHref(text);
  return href ? { text, href } : null;
}

function trimUrl(url: string): string {
  // Bracket balance counted once, so trimming stays linear in the URL length.
  const count = (ch: string) => url.split(ch).length - 1;
  const balance: Record<string, number> = {
    ")": count(")") - count("("),
    "]": count("]") - count("["),
  };
  let end = url.length;
  for (;;) {
    const c = url[end - 1];
    if (".,:;!?'\"*_~|".includes(c)) {
      end--;
      continue;
    }
    if ((c === ")" || c === "]") && balance[c] > 0) {
      balance[c]--;
      end--;
      continue;
    }
    return url.slice(0, end);
  }
}

/** The link target when it is http(s) or mailto with somewhere to go. */
export function safeHref(raw: string): string | null {
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return null;
  }
  if (url.protocol === "http:" || url.protocol === "https:")
    return url.hostname ? url.href : null;
  if (url.protocol === "mailto:") return url.pathname ? url.href : null;
  return null;
}

/** The runs of inline text a block holds, in reading order; none of code.
 * Those of a spoiler are inline spoilers, so that they stay hidden. */
export function inlineRuns(block: Block): Inline[][] {
  switch (block.type) {
    case "codeblock":
      return [];
    case "spoiler":
      return block.blocks
        .flatMap(inlineRuns)
        .map((children) => [{ type: "spoiler", children }]);
    case "list":
      return block.items.flatMap((item) => [
        item.children,
        ...item.lists.flatMap((list) => list.items),
      ]);
    default:
      return [block.children];
  }
}

/** Link targets that may get a preview: http(s) links outside code and
 *  `<url>`, in order, without duplicates, at most `max`. `spoiler`: every
 *  place the link stands at is inside a spoiler, and its card is covered
 *  (GEL-112). */
export function previewLinks(
  blocks: Block[],
  max = 3,
): { url: string; spoiler: boolean }[] {
  const found = new Map<string, boolean>();
  const walk = (nodes: Inline[], hidden: boolean) => {
    for (const node of nodes) {
      if (node.type === "link") {
        if (node.suppressed || node.href.startsWith("mailto:")) continue;
        const known = found.get(node.href);
        if (known !== undefined || found.size < max)
          found.set(node.href, hidden && known !== false);
      } else if ("children" in node)
        walk(node.children, hidden || node.type === "spoiler");
    }
  };
  for (const block of blocks)
    for (const run of inlineRuns(block)) walk(run, false);
  return [...found].map(([url, spoiler]) => ({ url, spoiler }));
}

/** What stands for a spoiler in plain text. */
const HIDDEN = "▒▒▒";

/** Inline text without its marks: a spoiler stays hidden as `▒▒▒`, and
 *  mentions, channels, times and server emoji stay tokens for
 *  `readableMentions`. */
function textOf(nodes: Inline[]): string {
  return nodes
    .map((node) => {
      switch (node.type) {
        case "text":
        case "code":
        case "link":
          return node.text;
        case "mention":
          return `<@${node.userId}>`;
        case "role":
          return `<@&${node.roleId}>`;
        case "everyone":
        case "here":
          return `@${node.type}`;
        case "channel":
          return `<#${node.channelId}>`;
        case "time":
          return `<t:${node.at}:${node.style}>`;
        case "emoji":
          return `<:${node.name}:${node.id}>`;
        case "spoiler":
          return HIDDEN;
        default:
          return textOf(node.children);
      }
    })
    .join("");
}

/** The source with each `||…||` as `▒▒▒`, code blocks in it included. */
export function maskSpoilers(src: string): string {
  let out = "";
  let at = 0;
  parseMessage(src, (from, to, style) => {
    if (style !== "spoiler" || from < at) return;
    out += src.slice(at, from - 2) + HIDDEN;
    at = to + 2;
  });
  return out + src.slice(at);
}

/** The message's lines as plain text: the formatting marks go, as `textOf`
 *  reads them, and so do empty lines. */
export function plainLines(src: string): string[] {
  return parseMessage(src)
    .flatMap((block) => {
      if (block.type === "codeblock") return block.text;
      return block.type === "spoiler" ? HIDDEN : inlineRuns(block).map(textOf);
    })
    .flatMap((text) => text.split("\n"))
    .map((line) => line.split(/\s+/).filter(Boolean).join(" "))
    .filter(Boolean);
}

/** The message as one line of plain text, for a reply line, a preview or a
 *  notification. */
export function plainText(src: string): string {
  const words = plainLines(src).flatMap((line) => line.split(" "));
  // The server cuts a reply's excerpt with "…", maybe inside a mark that
  // then stays unclosed ("so **halb…"): what is left of it goes too.
  return (src.endsWith("…") ? words.map(dropCutMarks) : words).join(" ");
}

const CUT_MARK = /^[*_~]{1,3}(?=[^*_~])|[*_~]+(?=…$)/g;

/** A word of a cut excerpt without an unclosed mark run at its start, or
 *  a half closing one before the "…". */
function dropCutMarks(word: string): string {
  return word.replace(CUT_MARK, "");
}
