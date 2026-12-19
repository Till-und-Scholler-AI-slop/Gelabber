// Editing a draft whose units (`draftLook`) are passed and removed whole
// (GEL-336).
import type { Span } from "./draftLook.ts";

/** `anchor` stays where a selection began, `focus` moves; a caret has both
 * at one place. */
export type Selection = { anchor: number; focus: number };

/** The selection with neither end inside a unit. `cameFrom` is where the
 * moving end was before ArrowLeft or ArrowRight, null after anything else:
 * an arrow goes on to the unit's far end, a caret set otherwise to the nearer
 * one, and any other selection grows around the unit. */
export function settled(
  units: readonly Span[],
  { anchor, focus }: Selection,
  cameFrom: number | null,
): Selection {
  const around = (at: number) =>
    units.find(({ from, to }) => from < at && at < to);
  const caret = anchor === focus;
  const unit = around(focus);
  if (unit && (caret || cameFrom !== null)) {
    const { from, to } = unit;
    const after =
      cameFrom === null ? focus - from > to - focus : focus > cameFrom;
    const end = after ? to : from;
    return { anchor: caret ? end : anchor, focus: end };
  }
  const first = Math.min(anchor, focus);
  const last = Math.max(anchor, focus);
  const from = around(first)?.from ?? first;
  const to = around(last)?.to ?? last;
  return anchor < focus
    ? { anchor: from, focus: to }
    : { anchor: to, focus: from };
}

/** A draft before an edit, with what was selected in it. */
export type Before = {
  text: string;
  units: readonly Span[];
  start: number;
  end: number;
};

/** What an edit left of the units it cut: `[from, to)` of `text`, the draft
 * after it, and what it wrote there, which stays. Null when it cut none. The
 * text behind the `caret` is as it was; that tells the first "@Ada" of two
 * from the second. */
export function restOfCut(
  before: Before,
  text: string,
  caret: number,
): (Span & { insert: string }) | null {
  const to = before.text.length - (text.length - caret);
  if (to < 0 || before.text.slice(to) !== text.slice(caret)) return null;
  const { start, end } = before;
  const most = Math.min(caret, to, start < end ? start : to);
  let from = 0;
  while (from < most && text[from] === before.text[from]) from++;
  // The edit took out `[from, to)`.
  if (from === to) return null;
  const hit = before.units.filter((unit) => unit.from < to && unit.to > from);
  const first = Math.min(from, hit[0]?.from ?? from);
  const last = Math.max(to, hit.at(-1)?.to ?? to);
  if (first === from && last === to) return null;
  return {
    from: first,
    to: caret + last - to,
    insert: text.slice(from, caret),
  };
}
