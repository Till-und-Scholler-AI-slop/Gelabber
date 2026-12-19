// Colours for code blocks with a language (GEL-334): one small scanner,
// driven by the table in codeLanguages.json. The colouring is rough; the
// tokens joined are always exactly the source.
//
// The desktop app has the same scanner (desktop/ui/src/screens/chat/
// code_tokens.rs) and reads the same table; both are held to
// codeTokens.cases.json.

import table from "./codeLanguages.json";

export type TokenKind =
  | "keyword"
  | "string"
  | "comment"
  | "number"
  | "function"
  | "punctuation"
  | "inserted"
  | "deleted";
/** Text of one colour; null keeps the block's own. */
export type Token = { kind: TokenKind | null; text: string };

type Quote = {
  open: string;
  close: string;
  /** May span lines. */
  multiline?: boolean;
  /** A backslash is a plain character. */
  raw?: boolean;
  /** Holds one character, so that Rust's `'a` stays a lifetime. */
  character?: boolean;
};

/** One language of codeLanguages.json. */
type Entry = {
  names: string[];
  /** Whether the text is tags or changed lines instead of code. */
  syntax?: "markup" | "diff";
  lineComment?: string;
  /** A line comment starts only after white space (`a#b` in a shell). */
  spacedComment?: boolean;
  blockComment?: string[];
  /** Longer marks first. */
  quotes?: Quote[];
  /** Characters that colour the word after them. */
  sigils?: Partial<Record<string, TokenKind>>;
  /** Characters a word holds after its first, besides letters, digits, `_`. */
  wordChars?: string;
  /** What follows the name of something called. */
  calls?: string[];
  /** Words and strings before a colon are keys. */
  keys?: boolean;
  /** Separated by spaces. */
  keywords?: string;
  constants?: string;
  ignoreCase?: boolean;
};
type Language = Entry & { words: Map<string, TokenKind> };

const languages = new Map<string, Language>(
  (table as Entry[]).flatMap((entry) => {
    const words = new Map<string, TokenKind>();
    for (const word of entry.keywords?.split(" ") ?? [])
      words.set(word, "keyword");
    for (const word of entry.constants?.split(" ") ?? [])
      words.set(word, "number");
    return entry.names.map((name) => [name, { ...entry, words }] as const);
  }),
);

const SPACE = /^\p{White_Space}+$/u;
const LETTER = /^[\p{Alphabetic}_]$/u;
const WORD = /^[\p{Alphabetic}\p{N}_]$/u;
const DIGIT = /^[0-9]$/;
const PUNCTUATION = /^[!-/:-@[-`{-~]$/;

/** The source in runs of one colour; a single plain one where the language
 * is unknown. `lang` is lower-cased, as the parser gives it. */
export function codeTokens(lang: string | null, source: string): Token[] {
  const language = lang === null ? undefined : languages.get(lang);
  const out: Token[] = [];
  if (!language) push(out, null, source);
  else if (language.syntax === "diff") diff(source, out);
  else if (language.syntax === "markup") markup(language, source, out);
  else
    for (let i = 0; i < source.length;) {
      const { kind, end } = scan(language, source, i);
      push(out, kind, source.slice(i, end));
      i = end;
    }
  return out;
}

/** White space shows no colour, so it joins the run before it. */
function push(out: Token[], kind: TokenKind | null, text: string): void {
  if (!text) return;
  const last = out.at(-1);
  if (last && (last.kind === kind || SPACE.test(text))) last.text += text;
  else out.push({ kind, text });
}

type Scanned = { kind: TokenKind | null; end: number };

/** The token of `src` that starts at `i`. */
function scan(language: Language, src: string, i: number): Scanned {
  const space = run(src, i, (c) => SPACE.test(c));
  if (space > i) return { kind: null, end: space };

  const { lineComment, blockComment } = language;
  if (
    lineComment &&
    src.startsWith(lineComment, i) &&
    (!language.spacedComment || i === 0 || SPACE.test(src[i - 1]))
  )
    return { kind: "comment", end: before(src, "\n", i) };
  if (blockComment && src.startsWith(blockComment[0], i))
    return { kind: "comment", end: blockEnd(src, blockComment, i) };

  for (const quote of language.quotes ?? []) {
    const end = src.startsWith(quote.open, i) ? quoteEnd(src, quote, i) : null;
    if (end === null) continue;
    const key = language.keys && src[end] === ":";
    return { kind: key ? "function" : "string", end };
  }

  const char = charAt(src, i);
  const inWord = (c: string) =>
    WORD.test(c) || !!language.wordChars?.includes(c);
  const sigil = language.sigils?.[char];
  if (sigil) {
    const end = run(src, i + 1, inWord);
    if (end > i + 1) return { kind: sigil, end };
  }
  if (DIGIT.test(char)) return { kind: "number", end: numberEnd(src, i) };
  if (LETTER.test(char)) {
    const end = run(src, i, inWord);
    return { kind: wordKind(language, src, i, end), end };
  }
  // An escaped quote outside a string opens none.
  if (char === "\\")
    return { kind: "punctuation", end: i + 1 + charAt(src, i + 1).length };
  return {
    kind: PUNCTUATION.test(char) ? "punctuation" : null,
    end: i + char.length,
  };
}

function wordKind(
  language: Language,
  src: string,
  start: number,
  end: number,
): TokenKind | null {
  if (
    language.keys &&
    src[end] === ":" &&
    (end + 1 === src.length || SPACE.test(src[end + 1]))
  )
    return "function";
  const word = src.slice(start, end);
  // `map.delete(…)` deletes nothing in the language's own sense.
  const known =
    src[start - 1] !== "." &&
    language.words.get(language.ignoreCase ? word.toLowerCase() : word);
  if (known) return known;
  return language.calls?.some((call) => src.startsWith(call, end))
    ? "function"
    : null;
}

/** Tags with their attributes, entities, and the text between them. */
function markup(language: Language, src: string, out: Token[]): void {
  let inTag = false;
  for (let i = 0; i < src.length;) {
    let { kind, end }: Scanned = { kind: null, end: i + 1 };
    if (inTag) {
      ({ kind, end } = scan(language, src, i));
      kind ??= "function";
      inTag = src[i] !== ">";
    } else if (src.startsWith("<!--", i)) {
      ({ kind, end } = scan(language, src, i));
    } else if (src[i] === "<") {
      const name = i + ("/!?".includes(src[i + 1] ?? " ") ? 2 : 1);
      if (LETTER.test(charAt(src, name))) {
        push(out, "punctuation", src.slice(i, name));
        i = name;
        end = run(src, i, (c) => WORD.test(c) || "-:.".includes(c));
        kind = "keyword";
        inTag = true;
      }
    } else if (src[i] === "&") {
      const name = run(src, i + 1, (c) => WORD.test(c) || c === "#");
      if (name > i + 1 && src[name] === ";") [kind, end] = ["number", name + 1];
    } else {
      end = run(src, i, (c) => c !== "<" && c !== "&");
    }
    push(out, kind, src.slice(i, end));
    i = end;
  }
}

const LINES: [start: string, kind: TokenKind][] = [
  ["+++ ", "comment"],
  ["--- ", "comment"],
  ["diff ", "comment"],
  ["index ", "comment"],
  ["@@", "function"],
  ["+", "inserted"],
  ["-", "deleted"],
];

function diff(src: string, out: Token[]): void {
  for (let i = 0; i < src.length;) {
    const end = before(src, "\n", i) + 1;
    const line = LINES.find(([start]) => src.startsWith(start, i));
    push(out, line?.[1] ?? null, src.slice(i, end));
    i = end;
  }
}

/** The whole character at `i`, empty past the end. */
function charAt(src: string, i: number): string {
  const code = src.codePointAt(i);
  return code === undefined ? "" : String.fromCodePoint(code);
}

/** Where the characters that pass `test` end, from `i` on. */
function run(src: string, i: number, test: (char: string) => boolean): number {
  for (;;) {
    const char = charAt(src, i);
    if (!char || !test(char)) return i;
    i += char.length;
  }
}

/** The next `mark` from `i` on, else the end. */
function before(src: string, mark: string, i: number): number {
  const at = src.indexOf(mark, i);
  return at < 0 ? src.length : at;
}

/** Past the comment's closing mark; an open comment holds the rest. */
function blockEnd(src: string, [open, close]: string[], i: number): number {
  return Math.min(
    before(src, close, i + open.length) + close.length,
    src.length,
  );
}

/** Past the closing mark; null where there is none, so that an apostrophe
 * does not colour the rest. */
function quoteEnd(src: string, quote: Quote, start: number): number | null {
  const { close, multiline, raw, character } = quote;
  let i = start + quote.open.length;
  if (character && src[i] !== "\\") {
    i += charAt(src, i).length;
    return src.startsWith(close, i) ? i + close.length : null;
  }
  while (i < src.length) {
    if (src.startsWith(close, i)) return i + close.length;
    if (src[i] === "\n" && !multiline) return null;
    i += src[i] === "\\" && !raw ? 2 : 1;
  }
  return null;
}

/** `1_000`, `0xff`, `1.5`, `10px`; `1..2` ends at the dots. */
function numberEnd(src: string, i: number): number {
  for (;;) {
    i = run(src, i, (c) => WORD.test(c));
    if (src[i] !== "." || !DIGIT.test(charAt(src, i + 1))) return i;
    i += 1;
  }
}
