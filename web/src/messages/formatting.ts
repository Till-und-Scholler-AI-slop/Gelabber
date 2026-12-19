// The formatting shortcuts and the formatting bar (GEL-333): puts a mark
// around the selected text of a draft, or takes it away. The desktop app's
// twin is desktop/ui/src/screens/chat/formatting.rs; both are held to
// formatting.cases.json.

import { linePrefix } from "./markdown.ts";

export const FORMATS = [
  "bold",
  "italic",
  "underline",
  "strike",
  "spoiler",
  "code",
  "quote",
] as const;
export type Format = (typeof FORMATS)[number];

/** A draft with its selection; a caret where both ends are the same. */
export type Draft = { text: string; start: number; end: number };

const MARKS = {
  bold: "**",
  italic: "*",
  underline: "__",
  strike: "~~",
  spoiler: "||",
  code: "`",
} as const;
type Mark = keyof typeof MARKS;

/** Where a piece of the selection has the mark: around it, as its first and
 * last characters, or not. `width` is the mark's length there. */
type Found = { at: "around" | "inside"; width: number } | null;

/** Whether all of the selected text has the format. */
export function hasFormat(draft: Draft, format: Format): boolean {
  if (format === "quote")
    return quotedLines(draft).every((line) => line.quoted);
  const pieces = piecesOf(draft);
  return (
    pieces.length > 0 &&
    pieces.every(([from, to]) => find(draft.text, from, to, format) !== null)
  );
}

/** The draft with the format set, or taken away where all of the selected
 * text has it. Text stays selected, so a second call undoes the first; at a
 * bare caret the marks go around it. */
export function toggleFormat(draft: Draft, format: Format): Draft {
  if (format === "quote") return toggleQuote(draft);
  const { text } = draft;
  const pieces = piecesOf(draft);
  if (pieces.length === 0) return draft;
  const remove = hasFormat(draft, format);
  // Of several pieces each keeps its own marks inside the selection.
  const several = pieces.length > 1;
  let out = "";
  let done = 0;
  let start = 0;
  let end = 0;
  for (const [n, [from, to]] of pieces.entries()) {
    const found = find(text, from, to, format);
    let [before, after] = ["", ""];
    let [inner, rest] = [from, to];
    let [outer, next] = [from, to];
    if (remove && found?.at === "around") {
      outer -= found.width;
      next += found.width;
    } else if (remove && found) {
      inner += found.width;
      rest -= found.width;
    } else if (!found) {
      before = after = markFor(text.slice(from, to), format);
    }
    out += text.slice(done, outer);
    if (n === 0) start = out.length + (several ? 0 : before.length);
    out += before + text.slice(inner, rest) + after;
    end = out.length - (several ? 0 : after.length);
    done = next;
  }
  return { text: out + text.slice(done), start, end };
}

/** The parts of the selection a mark goes around, without the space at
 * their edges: all of it, or line by line where it holds a heading, a list
 * item or a quote, whose own mark stays at the line's start. */
function piecesOf({ text, start, end }: Draft): [number, number][] {
  if (start === end) return [[start, end]];
  const lines = linesOf(text, start, end).map(
    ([from, to]) =>
      [from + linePrefix(text.slice(from, to)), to, from] as const,
  );
  const pieces: [number, number][] = lines.every(
    ([body, , from]) => body === from,
  )
    ? [[start, end]]
    : lines.map(([body, to]) => [Math.max(start, body), Math.min(end, to)]);
  return pieces.flatMap(([from, to]) => {
    while (from < to && /\s/.test(text[from])) from += 1;
    while (from < to && /\s/.test(text[to - 1])) to -= 1;
    return from < to ? [[from, to] as [number, number]] : [];
  });
}

/** The lines the range touches, without their line breaks. */
function linesOf(text: string, start: number, end: number): [number, number][] {
  const lines: [number, number][] = [];
  let from = text.lastIndexOf("\n", start - 1) + 1;
  if (start === 0) from = 0;
  for (;;) {
    const stop = text.indexOf("\n", from);
    const to = stop === -1 ? text.length : stop;
    lines.push([from, to]);
    // A selection up to a line's first character leaves that line alone.
    if (stop === -1 || stop + 1 >= end) return lines;
    from = stop + 1;
  }
}

function find(text: string, from: number, to: number, format: Mark): Found {
  const char = MARKS[format][0];
  const around = Math.min(
    runBefore(text, from, char),
    runAfter(text, to, char),
  );
  const width = widthIn(around, format);
  if (width > 0) return { at: "around", width };
  const inside = Math.min(
    runAfter(text, from, char),
    runBefore(text, to, char),
  );
  const own = widthIn(inside, format);
  if (own === 0 || to - from <= 2 * inside) return null;
  // Two marked words are not one marked text.
  const between = text.slice(from + inside, to - inside);
  const runs = between.split(
    new RegExp(`[^${char === "|" ? "|" : `\\${char}`}]+`),
  );
  return runs.some((run) => widthIn(run.length, format) > 0)
    ? null
    : { at: "inside", width: own };
}

/** How much of a run of `run` mark characters is the format's own mark; 0
 * where it has none: `*` is italic, `**` bold, `***` both. */
function widthIn(run: number, format: Mark): number {
  if (format === "code") return run;
  if (format === "italic") return run === 1 || run >= 3 ? 1 : 0;
  return run >= 2 ? 2 : 0;
}

/** The mark to put around `inner`: code takes more backticks than it holds
 * in a row. */
function markFor(inner: string, format: Mark): string {
  if (format !== "code") return MARKS[format];
  const longest = Math.max(
    0,
    ...(inner.match(/`+/g) ?? []).map((r) => r.length),
  );
  return "`".repeat(longest + 1);
}

function runBefore(text: string, at: number, char: string): number {
  let n = 0;
  while (at - n > 0 && text[at - n - 1] === char) n += 1;
  return n;
}

function runAfter(text: string, at: number, char: string): number {
  let n = 0;
  while (text[at + n] === char) n += 1;
  return n;
}

const QUOTE = "> ";

function quotedLines({ text, start, end }: Draft) {
  return linesOf(text, start, end).map(([from, to]) => ({
    from,
    to,
    quoted: text.slice(from, to).startsWith(QUOTE),
  }));
}

function toggleQuote(draft: Draft): Draft {
  const { text } = draft;
  const remove = hasFormat(draft, "quote");
  let out = "";
  let done = 0;
  let { start, end } = draft;
  for (const { from, to, quoted } of quotedLines(draft)) {
    out += text.slice(done, from);
    const line = text.slice(from, to);
    const shift = remove ? -QUOTE.length : quoted ? 0 : QUOTE.length;
    const at = out.length;
    out += remove ? line.slice(QUOTE.length) : quoted ? line : QUOTE + line;
    if (draft.start >= from && draft.start <= to)
      start = Math.max(at, at + draft.start - from + shift);
    if (draft.end >= from) end = Math.max(at, at + draft.end - from + shift);
    done = to;
  }
  return { text: out + text.slice(done), start, end };
}
