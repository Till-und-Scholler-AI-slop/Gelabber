// How a draft looks while it is written (GEL-336): its formatting, the marks
// that make it, and each mention as one unit. The message's own parser tells
// what is formatted, so the field cannot show another message than the one
// that is sent. The desktop app has the same (desktop/ui/src/screens/chat/
// draft_look.rs); both are held to draftLook.cases.json.
import { parseMessage, type Style } from "./markdown.ts";
import { CONTENT_MAX } from "./rules.ts";

export type Span = { from: number; to: number };
/** A piece of the draft drawn alike; `look` names its styles, in the order
 * of `LOOKS`, with a space between them. */
export type Run = { look: string; text: string };
/** The runs cover the draft. `units` are its mentions, roles, channels and
 * times, which the caret passes and an edit removes as a whole. */
export type DraftLook = { runs: Run[]; units: Span[] };

const LOOKS = [
  "strong",
  "em",
  "underline",
  "strike",
  "spoiler",
  "code",
  "mark",
  "unit",
] as const;
type Look = (typeof LOOKS)[number];
const bit = (look: Look) => 1 << LOOKS.indexOf(look);
const MARK = bit("mark");
/** The first character of a unit: two side by side stay two. */
const START = 1 << LOOKS.length;

/** Longer is a pasted file, not a message. */
const DRAFT_MAX = 4 * CONTENT_MAX;

/** `named`: the names in the draft that are sent as tokens (`namedIn`).
 * `keywords`: whether the author may use `@everyone` and `@here`. */
export function draftLook(
  draft: string,
  named: readonly Span[],
  keywords: boolean,
): DraftLook {
  if (draft === "") return { runs: [], units: [] };
  if (draft.length > DRAFT_MAX)
    return { runs: [{ look: "", text: draft }], units: [] };

  const flags = new Uint16Array(draft.length);
  const units: Span[] = [];
  const add = (from: number, to: number, look: Look) => {
    for (let i = from; i < to; i++) flags[i] |= bit(look);
    if (look !== "unit") return;
    flags[from] |= START;
    units.push({ from, to });
  };
  const paint = (from: number, to: number, style: Style) => {
    if (style === "keyword" && !keywords) return;
    const token = style === "token" || style === "keyword";
    add(from, to, token ? "unit" : style);
  };
  for (const { from, to } of named) add(from, to, "unit");
  parseMessage(standIns(draft, named), paint);
  units.sort((a, b) => a.from - b.from);

  const runs: Run[] = [];
  let from = 0;
  for (let i = 1; i <= draft.length; i++) {
    const same = flags[i - 1] & MARK ? flags[i] & MARK : sameLook(flags, i);
    if (i < draft.length && same) continue;
    runs.push({ look: lookOf(flags[from]), text: draft.slice(from, i) });
    from = i;
  }
  return { runs, units };
}

const sameLook = (flags: Uint16Array, i: number) =>
  (flags[i - 1] & ~START) === flags[i];

function lookOf(flags: number): string {
  if (flags & MARK) return "mark";
  return LOOKS.filter((look) => flags & bit(look)).join(" ");
}

/** The draft with every name behaving as its token does: no mark, space or
 * word in it, and of the length it has in the draft. */
function standIns(draft: string, named: readonly Span[]): string {
  let out = "";
  let at = 0;
  for (const { from, to } of named) {
    out += draft.slice(at, from) + "<@".padEnd(to - from, "\u0001");
    at = to;
  }
  return out + draft.slice(at);
}
