// Message markdown (#250): the Discord-flavoured subset, parsed on the client
// into a small tree. The server stores and validates raw text only. Nothing
// here produces HTML from the text, so a tag stays text and only http(s) and
// mailto links become links.
//
// Blocks: ```lang fenced code```, `> quote` lines, `>>> ` (rest of the
// message), `# ` to `### ` headings, `-# ` subtext and `- `, `* ` or `1. `
// lists with one level of indentation (GEL-333), the last three only
// outside quotes. Inline: **bold**, *italic* / _italic_, __underline__,
// ~~strike~~, ||spoiler||, `code`, bare http(s) URLs, <url> (a link without
// preview), [text](url) and [text](<url>), <@user-id> and <@&role-id>
// mentions, @everyone / @here and \-escapes. No tables or images.
//
// The desktop app has the same parser (desktop/ui/src/screens/chat/
// markdown.rs); both are held to the trees in markdown.cases.json.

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
  | { type: "everyone" | "here" };

/** A list's first number as typed; null for bullets. */
type ListStart = number | null;
/** A list inside a list's item; it holds no further list. */
export type SubList = { start: ListStart; items: Inline[][] };
export type ListItem = { children: Inline[]; lists: SubList[] };

export type Block =
  | { type: "paragraph" | "quote" | "subtext"; children: Inline[] }
  | { type: "heading"; level: 1 | 2 | 3; children: Inline[] }
  | { type: "list"; start: ListStart; items: ListItem[] }
  | { type: "codeblock"; lang: string | null; text: string };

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

/** The message as blocks; an empty message has none. */
export function parseMessage(src: string): Block[] {
  const blocks: Block[] = [];
  let text = "";
  let i = 0;
  while (i < src.length) {
    if (src[i] === "\\" && i + 1 < src.length) {
      // Kept for the inline pass, which drops the backslash.
      text += src.slice(i, i + 2);
      i += 2;
      continue;
    }
    if (src.startsWith(FENCE, i)) {
      const close = src.indexOf(FENCE, i + FENCE.length);
      const code = close === -1 ? null : codeBlock(src.slice(i + 3, close));
      if (code) {
        pushText(blocks, text.endsWith("\n") ? text.slice(0, -1) : text);
        blocks.push(code);
        text = "";
        i = close + FENCE.length;
        if (src[i] === "\n") i++;
        continue;
      }
    }
    text += src[i];
    i++;
  }
  pushText(blocks, text);
  return blocks;
}

function codeBlock(body: string): Block | null {
  const lang = LANG.exec(body);
  let text = lang ? body.slice(lang[0].length) : body;
  if (text.startsWith("\n")) text = text.slice(1);
  if (text.endsWith("\n")) text = text.slice(0, -1);
  if (text.trim() === "") return null;
  return { type: "codeblock", lang: lang ? lang[1].toLowerCase() : null, text };
}

/** Text between code blocks, line by line. */
function pushText(blocks: Block[], text: string) {
  if (text === "") return;
  const lines = text.split("\n");
  const held = heldLines(text);
  let plain: string[] = [];
  let quoted: string[] = [];
  let list: Extract<Block, { type: "list" }> | null = null;
  const flush = () => {
    const joined = plain.join("\n");
    if (joined !== "")
      blocks.push({ type: "paragraph", children: parseInline(joined) });
    if (quoted.length)
      blocks.push({ type: "quote", children: parseInline(quoted.join("\n")) });
    plain = [];
    quoted = [];
  };
  for (let n = 0; n < lines.length; n++) {
    const line = lines[n];
    const rest = line.startsWith(">>> ");
    if (rest || line.startsWith("> ")) {
      if (!quoted.length) flush();
      list = null;
      quoted.push(line.slice(rest ? 4 : 2));
      if (!rest) continue;
      quoted.push(...lines.slice(n + 1));
      break;
    }
    if (quoted.length) flush();
    const marked = held.has(n) ? null : markedLine(line);
    if (!marked || (marked.type === "item" && marked.nested && !list)) {
      list = null;
      plain.push(line);
      continue;
    }
    flush();
    const children = parseInline(marked.text);
    if (marked.type !== "item") {
      list = null;
      blocks.push(
        marked.type === "heading"
          ? { type: "heading", level: marked.level, children }
          : { type: "subtext", children },
      );
      continue;
    }
    const { start } = marked;
    if (list && marked.nested) {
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
  flush();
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

/** Inline formatting of one run of text, such as a paragraph. */
export function parseInline(src: string, depth = 0): Inline[] {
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
    if (
      c === "\\" &&
      i + 1 < src.length &&
      !ALNUM.test(src[i + 1]) &&
      !SPACE.test(src[i + 1])
    ) {
      text += src[i + 1];
      i += 2;
      continue;
    }
    if (c === "`") {
      const run = runLength(src, i, "`");
      const end = codeSpanEnd(src, i, run);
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
      i = end;
      continue;
    }
    if (c === "<") {
      const mention = MENTION.exec(src.slice(i));
      if (mention) {
        const id = mention[2].toLowerCase();
        push(
          mention[1]
            ? { type: "role", roleId: id }
            : { type: "mention", userId: id },
        );
        i += mention[0].length;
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
    if (c === "@" && (i === 0 || !KEYWORD_BEFORE.test(src[i - 1]))) {
      const keyword = KEYWORD.exec(src.slice(i, i + 10));
      if (keyword) {
        push({ type: keyword[1] as "everyone" | "here" });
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
        push({
          type,
          children: parseInline(src.slice(from, close), depth + 1),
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
    const tag = MENTION.exec(src.slice(i)) ?? ANGLE_LINK.exec(src.slice(i));
    if (tag) return i + tag[0].length;
  }
  const link = maskedLinkAt(src, i)?.length ?? bareUrlAt(src, i)?.text.length;
  return i + (link ?? 0);
}

function runLength(src: string, i: number, ch: string): number {
  let n = 0;
  while (src[i + n] === ch) n++;
  return n;
}

/** The end of a code span opened by `run` backticks at `i`, or -1. */
function codeSpanEnd(src: string, i: number, run: number): number {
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
 * further brackets, shows something, and holds no mention and no spoiler:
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

/** Where the `)` is that no `(` in `url` opened, or -1. */
function closingBracket(url: string): number {
  let open = 0;
  for (let k = 0; k < url.length; k++) {
    if (url[k] === "(") open++;
    else if (url[k] === ")" && open-- === 0) return k;
  }
  return -1;
}

/** A bare http(s) URL starting at `i`, trailing punctuation left out. */
function bareUrlAt(
  src: string,
  i: number,
): { text: string; href: string } | null {
  const c = src[i];
  if (c !== "h" && c !== "H") return null;
  if (i > 0 && ALNUM.test(src[i - 1])) return null;
  const match = URL_START.exec(src.slice(i, i + 2048));
  if (!match) return null;
  const text = trimUrl(match[0]);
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

/** The runs of inline text a block holds, in reading order; none of code. */
export function inlineRuns(block: Block): Inline[][] {
  switch (block.type) {
    case "codeblock":
      return [];
    case "list":
      return block.items.flatMap((item) => [
        item.children,
        ...item.lists.flatMap((list) => list.items),
      ]);
    default:
      return [block.children];
  }
}

/** Link targets that may get a preview: http(s) links outside code, `<url>`
 *  and spoilers, in order, without duplicates, at most `max`. */
export function previewUrls(blocks: Block[], max = 3): string[] {
  const found: string[] = [];
  const walk = (nodes: Inline[]) => {
    for (const node of nodes) {
      if (found.length >= max) return;
      if (node.type === "link") {
        if (
          !node.suppressed &&
          !node.href.startsWith("mailto:") &&
          !found.includes(node.href)
        )
          found.push(node.href);
      } else if ("children" in node && node.type !== "spoiler")
        walk(node.children);
    }
  };
  for (const block of blocks) inlineRuns(block).forEach(walk);
  return found;
}

/** Inline text without its marks: a spoiler stays hidden as `▒▒▒` and
 *  mentions stay tokens for `readableMentions`. */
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
        case "spoiler":
          return "▒▒▒";
        default:
          return textOf(node.children);
      }
    })
    .join("");
}

/** The message as one line of plain text, for a reply line, a preview or a
 *  notification: the formatting marks go, as `textOf` reads them. */
export function plainText(src: string): string {
  const words = parseMessage(src)
    .flatMap((block) =>
      block.type === "codeblock" ? block.text : inlineRuns(block).map(textOf),
    )
    .join(" ")
    .split(/\s+/)
    .filter(Boolean);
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
