// Marks the words of a hit the search matched. Which words those are the
// server says (`matched`), as only it knows the word forms: "Snack" finds
// "Snacks". A word here is a run of letters and digits.

const WORD = /[\p{L}\p{N}]+/gu;

export type MarkedRun = { text: string; match: boolean };

/** `text` in runs, `match` where one of `terms` (lower-cased) stands as a whole
 * word. */
export function markMatches(
  text: string,
  terms: readonly string[],
): MarkedRun[] {
  if (!terms.length) return [{ text, match: false }];
  const wanted = new Set(terms);
  const runs: MarkedRun[] = [];
  let at = 0;
  for (const found of text.matchAll(WORD)) {
    if (!wanted.has(found[0].toLowerCase())) continue;
    const start = found.index;
    if (start > at) runs.push({ text: text.slice(at, start), match: false });
    runs.push({ text: found[0], match: true });
    at = start + found[0].length;
  }
  if (at < text.length) runs.push({ text: text.slice(at), match: false });
  return runs;
}
